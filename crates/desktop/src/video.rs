//! Portable H.264 decoder for posters and fallback playback. Decode from the core's checked file handle,
//! never from a path or a URL. Compressed samples are read individually.
pub mod playback;

use image::{RgbaImage, imageops};
use mp4::{BoxHeader, BoxType, MoovBox, ReadBox};
use openh264::{
    decoder::{DecodeOptions, DecodedYUV, Decoder as H264, Flush},
    formats::YUVSource,
};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
};

const INVALID: &str = "Invalid or unsupported MP4. Choose a non-fragmented H.264 video.";
const MAX_PACKET: usize = 16 * 1024 * 1024;
const START: &[u8] = &[0, 0, 0, 1];

struct Packet {
    offset: u64,
    size: usize,
}

pub struct Decoder {
    source: BufReader<File>,
    packets: Vec<Packet>,
    times: Vec<f64>,
    sync: Vec<usize>,
    duration: f64,
    prefix: Vec<u8>,
    length_size: usize,
    rotation: u16,
    codec: H264,
    input: usize,
    output: usize,
    last: Option<RgbaImage>,
    tail: VecDeque<RgbaImage>,
}

fn invalid(_: impl std::fmt::Display) -> String {
    INVALID.into()
}

// MP4 stores length-prefixed NAL units. OpenH264 expects Annex B start codes.
fn annex_b(mut bytes: &[u8], length_size: usize, out: &mut Vec<u8>) -> Result<(), String> {
    while !bytes.is_empty() {
        let (len, rest) = bytes.split_at_checked(length_size).ok_or(INVALID)?;
        let size = len.iter().fold(0usize, |acc, &n| (acc << 8) | n as usize);
        if size == 0 || out.len() + START.len() + size > MAX_PACKET {
            return Err(INVALID.into());
        }
        let (nal, rest) = rest.split_at_checked(size).ok_or(INVALID)?;
        out.extend_from_slice(START);
        out.extend_from_slice(nal);
        bytes = rest;
    }
    Ok(())
}

fn rgba(frame: &DecodedYUV<'_>, rotation: u16, max_side: usize) -> Result<RgbaImage, String> {
    let (w, h) = frame.dimensions();
    if !(2..=4096).contains(&w)
        || !(2..=4096).contains(&h)
        || !w.is_multiple_of(2)
        || !h.is_multiple_of(2)
    {
        return Err(INVALID.into());
    }
    // Scale while sampling I420. No full-resolution RGBA allocation for 4K
    // videos, and seeking skips this conversion entirely until the target.
    let divisor = w.max(h).max(max_side);
    let width = (w * max_side / divisor).max(1);
    let height = (h * max_side / divisor).max(1);
    let mut image = RgbaImage::new(width as u32, height as u32);
    let (sy, su, sv) = frame.strides();
    let (y, u, v) = (frame.y(), frame.u(), frame.v());
    let clamp = |value: i32| ((value + 128) >> 8).clamp(0, 255) as u8;
    for (row, pixels) in image.chunks_exact_mut(width * 4).enumerate() {
        let dy = row * h / height;
        for (col, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let dx = col * w / width;
            let luma = 298 * (i32::from(y[dy * sy + dx]) - 16);
            let cb = i32::from(u[(dy / 2) * su + dx / 2]) - 128;
            let cr = i32::from(v[(dy / 2) * sv + dx / 2]) - 128;
            *pixel = [
                clamp(luma + 409 * cr),
                clamp(luma - 100 * cb - 208 * cr),
                clamp(luma + 516 * cb),
                255,
            ];
        }
    }
    Ok(match rotation {
        90 => imageops::rotate90(&image),
        180 => imageops::rotate180(&image),
        270 => imageops::rotate270(&image),
        _ => image,
    })
}

// MP4 metadata occasionally uses lookahead. Limit rewinds so a malformed
// zero-length nested box cannot keep the MP4 parser reading the same header.
struct Metadata<'a> {
    reader: &'a mut BufReader<File>,
    rewinds: usize,
}

impl Read for Metadata<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf)
    }
}

impl Seek for Metadata<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let before = self.reader.stream_position()?;
        let after = self.reader.seek(pos)?;
        if after < before {
            self.rewinds = self
                .rewinds
                .checked_sub(1)
                .ok_or(io::ErrorKind::InvalidData)?;
        }
        Ok(after)
    }
}

impl Decoder {
    pub fn open(file: File) -> Result<Self, String> {
        let size = file.metadata().map_err(invalid)?.len();
        let mut source = BufReader::new(file);
        source.rewind().map_err(invalid)?;
        // Skip media payloads, even when the metadata comes at the end.
        let movie = loop {
            let atom = BoxHeader::read(&mut source).map_err(invalid)?;
            let end = source
                .stream_position()
                .map_err(invalid)?
                .checked_add(atom.size.checked_sub(8).ok_or(INVALID)?)
                .filter(|n| *n <= size)
                .ok_or(INVALID)?;
            if atom.name == BoxType::MoovBox {
                if atom.size > 32 * 1024 * 1024 {
                    return Err(INVALID.into());
                }
                let mut metadata = Metadata {
                    reader: &mut source,
                    rewinds: 64,
                };
                break MoovBox::read_box(&mut metadata, atom.size).map_err(invalid)?;
            }
            source.seek(SeekFrom::Start(end)).map_err(invalid)?;
        };
        let track = movie
            .traks
            .into_iter()
            .find(|t| t.mdia.minf.stbl.stsd.avc1.is_some())
            .ok_or(INVALID)?;
        // Phone cameras often store portrait footage in a landscape buffer.
        let matrix = track.tkhd.matrix;
        let rotation = match (matrix.a.signum(), matrix.b.signum()) {
            (0, 1) => 90,
            (-1, 0) => 180,
            (0, -1) => 270,
            _ => 0,
        };
        let scale = track.mdia.mdhd.timescale as f64;
        let table = track.mdia.minf.stbl;
        let count = table.stsz.sample_count as usize;
        let avc = table.stsd.avc1.ok_or(INVALID)?;
        if scale == 0.0
            || !(1..=1_000_000).contains(&count)
            || !(2..=4096).contains(&avc.width)
            || !(2..=4096).contains(&avc.height)
        {
            return Err(INVALID.into());
        }
        let mut prefix = vec![];
        for nal in avc
            .avcc
            .sequence_parameter_sets
            .iter()
            .chain(&avc.avcc.picture_parameter_sets)
        {
            prefix.extend_from_slice(START);
            prefix.extend_from_slice(&nal.bytes);
        }

        // Expand the compact MP4 tables once, so seeking doesn't read all
        // preceding samples. Chunk offsets remain 64-bit for large assets.
        let mut packets = Vec::with_capacity(count);
        let chunks = table
            .stco
            .into_iter()
            .flat_map(|s| s.entries)
            .map(u64::from)
            .chain(table.co64.into_iter().flat_map(|s| s.entries));
        let mut mapping = table.stsc.entries.into_iter().peekable();
        let mut per_chunk = 0;
        for (i, mut offset) in chunks.enumerate() {
            if let Some(entry) = mapping.next_if(|m| m.first_chunk as usize == i + 1) {
                per_chunk = entry.samples_per_chunk;
            }
            if per_chunk == 0 {
                return Err(INVALID.into());
            }
            for _ in 0..per_chunk {
                let len = if table.stsz.sample_size == 0 {
                    *table.stsz.sample_sizes.get(packets.len()).ok_or(INVALID)?
                } else {
                    table.stsz.sample_size
                } as usize;
                if packets.len() >= count || !(1..=MAX_PACKET).contains(&len) {
                    return Err(INVALID.into());
                }
                packets.push(Packet { offset, size: len });
                offset = offset
                    .checked_add(len as u64)
                    .filter(|n| *n <= size)
                    .ok_or(INVALID)?;
            }
        }
        if packets.len() != count {
            return Err(INVALID.into());
        }
        // B frames arrive in decoding order, but OpenH264 emits in display
        // order. Normalize presentation times and preserve variable frame rates.
        let mut times = Vec::with_capacity(count);
        let mut offsets = table
            .ctts
            .into_iter()
            .flat_map(|s| s.entries)
            .flat_map(|s| std::iter::repeat_n(s.sample_offset, s.sample_count as usize));
        let mut decode_time = 0i64;
        let mut display_end = 0i64;
        for run in table.stts.entries {
            if times.len() + run.sample_count as usize > count {
                return Err(INVALID.into());
            }
            for _ in 0..run.sample_count {
                let pts = decode_time + i64::from(offsets.next().unwrap_or(0));
                times.push(pts);
                display_end = display_end.max(pts + i64::from(run.sample_delta));
                decode_time += i64::from(run.sample_delta);
            }
        }
        if times.len() != count || decode_time == 0 {
            return Err(INVALID.into());
        }
        times.sort_unstable();
        let start = times[0];
        // Subtract in media ticks so an initial offset does not cause the
        // displayed duration to round down by a second.
        let times = times
            .into_iter()
            .map(|t| (t - start) as f64 / scale)
            .collect();
        let sync: Vec<usize> = match table.stss {
            Some(s) => s
                .entries
                .into_iter()
                .map(|id| (id as usize).saturating_sub(1))
                .collect(),
            None => (0..count).collect(),
        };
        if sync.first() != Some(&0) || !sync.is_sorted() {
            return Err(INVALID.into());
        }
        Ok(Self {
            source,
            packets,
            times,
            sync,
            duration: (display_end - start) as f64 / scale,
            prefix,
            length_size: avc.avcc.length_size_minus_one as usize + 1,
            rotation,
            codec: H264::new().map_err(invalid)?,
            input: 0,
            output: 0,
            last: None,
            tail: VecDeque::new(),
        })
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    // Seek straight to a sync sample near the middle. For single-GOP clips
    // skip a few opening frames, without decoding half of a long recording.
    pub fn poster(file: File, max_side: u32) -> Result<(RgbaImage, f64), String> {
        let mut decoder = Self::open(file)?;
        let middle = decoder.times.len() / 2;
        let key = decoder.sync_sample(middle);
        let target = if key == 0 { middle.min(8) } else { key };
        let pixels = decoder.frame_at(target, max_side as usize)?;
        Ok((pixels, decoder.duration()))
    }

    fn sync_sample(&self, target: usize) -> usize {
        self.sync[self.sync.partition_point(|&i| i <= target) - 1]
    }

    pub fn frame(&mut self, seconds: f64) -> Result<RgbaImage, String> {
        if !seconds.is_finite() {
            return Err(INVALID.into());
        }
        let at = seconds.clamp(0.0, self.duration);
        let target = self
            .times
            .partition_point(|&time| time <= at + 1e-9)
            .saturating_sub(1);
        self.frame_at(target, 960)
    }

    fn frame_at(&mut self, target: usize, max_side: usize) -> Result<RgbaImage, String> {
        if target + 1 == self.output
            && let Some(frame) = &self.last
        {
            return Ok(frame.clone());
        }
        let key = self.sync_sample(target);
        if target < self.output || key > self.input {
            self.codec = H264::new().map_err(invalid)?;
            self.input = key;
            self.output = key;
            self.last = None;
            self.tail.clear();
        }
        let options = DecodeOptions::new().flush_after_decode(Flush::NoFlush);
        let mut data = Vec::new();
        let mut packet = Vec::new();
        while self.output <= target {
            if let Some(sample) = self.packets.get(self.input) {
                data.resize(sample.size, 0);
                self.source
                    .seek(SeekFrom::Start(sample.offset))
                    .map_err(invalid)?;
                self.source.read_exact(&mut data).map_err(invalid)?;
                packet.clear();
                if self.input == key {
                    packet.extend_from_slice(&self.prefix);
                }
                annex_b(&data, self.length_size, &mut packet)?;
                self.input += 1;
                if let Some(yuv) = self
                    .codec
                    .decode_with_options(&packet, options.clone())
                    .map_err(invalid)?
                {
                    if self.output == target {
                        self.last = Some(rgba(&yuv, self.rotation, max_side)?);
                    }
                    self.output += 1;
                }
            } else {
                if self.tail.is_empty() {
                    for yuv in self.codec.flush_remaining().map_err(invalid)? {
                        self.tail.push_back(rgba(&yuv, self.rotation, max_side)?);
                    }
                }
                self.last = Some(self.tail.pop_front().ok_or(INVALID)?);
                self.output += 1;
            }
        }
        self.last.clone().ok_or_else(|| INVALID.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_and_poster_use_the_expected_samples_without_external_fixtures() {
        use mp4::{AvcConfig, Mp4Config, Mp4Sample, Mp4Writer};
        use openh264::{encoder::Encoder, formats::YUVBuffer, nal_units};

        let config = Mp4Config {
            major_brand: "isom".parse().unwrap(),
            minor_version: 0,
            compatible_brands: vec![],
            timescale: 1000,
        };
        let mut mp4 = Mp4Writer::write_start(tempfile::tempfile().unwrap(), &config).unwrap();
        for (i, gray) in [32, 225].into_iter().enumerate() {
            let mut pixels = vec![128; 96 * 64 * 3 / 2];
            pixels[..96 * 64].fill(gray);
            let yuv = YUVBuffer::from_vec(pixels, 96, 64);
            let mut encoder = Encoder::new().unwrap();
            let bits = encoder.encode(&yuv).unwrap().to_vec();
            let mut nals = nal_units(&bits).map(|n| &n[3..]);
            let avc = AvcConfig {
                width: 96,
                height: 64,
                seq_param_set: nals.next().unwrap().to_vec(),
                pic_param_set: nals.next().unwrap().to_vec(),
            };
            if i == 0 {
                mp4.add_track(&avc.into()).unwrap();
            }
            let mut bytes = vec![];
            for nal in nals {
                bytes.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                bytes.extend_from_slice(nal);
            }
            mp4.write_sample(
                1,
                &Mp4Sample {
                    start_time: i as u64 * 500,
                    duration: 500,
                    rendering_offset: 1,
                    is_sync: true,
                    bytes: bytes.into(),
                },
            )
            .unwrap();
        }
        mp4.write_end().unwrap();
        let file = mp4.into_writer();
        let mut player = Decoder::open(file.try_clone().unwrap()).unwrap();
        assert_eq!(player.duration(), 1.);
        assert!(player.frame(0.0).unwrap()[(0, 0)][0] < 40);
        assert!(player.frame(0.5).unwrap()[(0, 0)][0] > 210);
        assert!(player.frame(1.1).unwrap()[(0, 0)][0] > 210);
        assert!(player.frame(0.1).unwrap()[(0, 0)][0] < 40);
        assert!(player.frame(f64::NAN).is_err());
        let (poster, duration) = Decoder::poster(file, 48).unwrap();
        assert_eq!(duration, 1.);
        assert_eq!(poster.dimensions(), (48, 32));
        assert!(poster[(0, 0)][0] > 210);
    }

    #[test]
    fn malformed_nested_box_cannot_loop_indefinitely() {
        use std::io::Write;
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"\0\0\0\x10moov\0\0\0\0free").unwrap();
        assert!(Decoder::open(file).is_err());
    }

    #[test]
    fn split_packet_checks_lengths_and_preserves_all_nals() {
        let mut bytes = Vec::new();
        annex_b(&[0, 2, 1, 2, 0, 1, 3], 2, &mut bytes).unwrap();
        assert_eq!(bytes, [0, 0, 0, 1, 1, 2, 0, 0, 0, 1, 3]);
        for bad in [&[0][..], &[0, 0], &[0, 2, 1]] {
            assert!(annex_b(bad, 2, &mut vec![]).is_err());
        }
    }
}
