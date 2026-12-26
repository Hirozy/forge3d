//! A popup owns one decoder thread. Windows' COM apartment and all native
//! players stay on that thread. Dropping the last request sender stops audio
//! and releases the checked file, even if the popup closes during startup.
use super::Decoder;
use image::RgbaImage;
use std::{
    fs::File,
    io::{Read, Seek},
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod native;
#[cfg(windows)]
#[path = "windows.rs"]
mod native;

// Non-desktop build hosts can still use the portable H.264 decoder.
#[cfg(not(any(target_os = "macos", windows)))]
mod native {
    use super::{Container, File, Sample};
    pub enum Player {}
    impl Player {
        pub fn open(_: &File, _: Container, _: u32) -> Option<Self> {
            None
        }
        pub fn poll(&mut self, _: Option<bool>, _: bool, _: Option<f64>) -> Option<Sample> {
            match *self {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(i32)]
enum Container {
    Mp4,
    QuickTime,
    WebM,
}

// Do not hand playlists or URL shortcuts to an OS media framework, even
// when they have a video extension. The portable parser only reads MP4.
fn container(mut file: &File) -> Option<Container> {
    let mut head = [0; 12];
    file.rewind().ok()?;
    file.read_exact(&mut head).ok()?;
    file.rewind().ok()?;
    if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Some(Container::WebM);
    }
    match &head[4..8] {
        b"ftyp" if &head[8..] == b"qt  " => Some(Container::QuickTime),
        b"ftyp" => Some(Container::Mp4),
        b"moov" | b"mdat" | b"wide" | b"free" | b"skip" => Some(Container::QuickTime),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub struct Request {
    pub position: f64,
    pub playing: bool,
    pub muted: bool,
    pub serial: u64,
}

pub struct Sample {
    pub pixels: Option<RgbaImage>,
    pub position: f64,
    pub duration: f64,
    pub audio: bool,
}

pub struct Playback {
    file: File,
    native: Option<native::Player>,
    portable: Option<Decoder>,
    previous: Option<Request>,
    tick: Instant,
    waiting: Option<Instant>,
}

impl Playback {
    pub fn open(file: File) -> Self {
        let native = container(&file).and_then(|kind| native::Player::open(&file, kind, 960));
        Self {
            file,
            native,
            portable: None,
            previous: None,
            tick: Instant::now(),
            waiting: Some(Instant::now()),
        }
    }

    pub fn poll(&mut self, request: Request) -> Option<Sample> {
        let elapsed = self.tick.elapsed().as_secs_f64();
        self.tick = Instant::now();
        let previous = self.previous.replace(request);
        let playing =
            (previous.map(|p| p.playing) != Some(request.playing)).then_some(request.playing);
        let seek = (previous.map_or(0, |p| p.serial) != request.serial).then_some(request.position);
        if let Some(native) = &mut self.native {
            if let Some(sample) = native.poll(playing, request.muted, seek) {
                if sample.pixels.is_some() {
                    self.waiting = None;
                }
                if self
                    .waiting
                    .is_none_or(|start| start.elapsed() < Duration::from_secs(4))
                {
                    return Some(sample);
                }
            }
            // A missing system codec or a headless machine must not prevent
            // users from opening an otherwise supported H.264 clip.
            self.native = None;
        }
        if self.portable.is_none() {
            self.portable = Some(Decoder::open(self.file.try_clone().ok()?).ok()?);
        }
        let decoder = self.portable.as_mut()?;
        let mut position = request.position;
        if request.playing && playing.is_none() && seek.is_none() {
            position += elapsed;
        }
        let duration = decoder.duration();
        Some(Sample {
            pixels: Some(decoder.frame(position).ok()?),
            position: position.min(duration),
            duration,
            audio: false,
        })
    }
}

// Prefer our cheap key-frame extraction when possible. The native fallback
// is always muted, including before the first sample is decoded.
pub fn poster(file: File, side: u32) -> Option<(RgbaImage, f64)> {
    if let Ok(result) = Decoder::poster(file.try_clone().ok()?, side) {
        return Some(result);
    }
    let mut player = native::Player::open(&file, container(&file)?, side)?;
    let start = Instant::now();
    let mut play = Some(false);
    while start.elapsed() < Duration::from_secs(4) {
        let sample = player.poll(play.take(), true, None)?;
        if let Some(frame) = sample.pixels {
            return Some((frame, sample.duration));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reject_playlists_and_identify_local_containers_by_bytes() {
        for (bytes, expected) in [
            (&b"#EXTM3U\nhttps://example.invalid"[..], None),
            (b"\0\0\0\x18ftypisom", Some(Container::Mp4)),
            (b"\0\0\0\x18ftypqt  ", Some(Container::QuickTime)),
            (b"\x1a\x45\xdf\xa3abcdefgh", Some(Container::WebM)),
        ] {
            let mut file = tempfile::tempfile().unwrap();
            file.write_all(bytes).unwrap();
            assert_eq!(container(&file), expected);
        }
    }
}
