//! WinRT MediaPlayer renders audio and provides synchronized video frames.
//! The ordinary GPUI widget draws the resulting image on both platforms.
#[path = "windows/stream.rs"]
mod stream;
use super::{Container, Sample};
use image::RgbaImage;
use std::{
    fs::File,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::DirectX::Direct3D11::IDirect3DSurface,
    Media::{
        Core::MediaSource,
        Playback::{MediaPlaybackItem, MediaPlayer},
    },
    Storage::Streams::IRandomAccessStream,
    Win32::{
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            Dxgi::{Common::*, IDXGISurface},
        },
        System::WinRT::{
            BSOS_DEFAULT, CreateRandomAccessStreamOverStream,
            Direct3D11::CreateDirect3D11SurfaceFromDXGISurface, RO_INIT_MULTITHREADED,
            RoInitialize, RoUninitialize,
        },
    },
};
use windows_core::{HSTRING, Interface};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The decoder is created and dropped on a single worker.
        unsafe { RoUninitialize() };
    }
}

#[derive(Default)]
struct Signals {
    frame: AtomicBool,
    failed: AtomicBool,
    ended: AtomicBool,
}

pub(super) struct Player {
    player: MediaPlayer,
    item: MediaPlaybackItem,
    signals: Arc<Signals>,
    target: Option<Target>,
    side: u32,
    // Drop the apartment last, after all WinRT references.
    _apartment: Apartment,
}

impl Player {
    pub fn open(file: &File, kind: Container, side: u32) -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        let apartment = Apartment;
        let bytes = stream::Stream::from_file(file)?;
        let stream: IRandomAccessStream =
            unsafe { CreateRandomAccessStreamOverStream(&bytes, BSOS_DEFAULT) }.ok()?;
        let mime = HSTRING::from(match kind {
            Container::Mp4 => "video/mp4",
            Container::QuickTime => "video/quicktime",
            Container::WebM => "video/webm",
        });
        let source = MediaSource::CreateFromStream(&stream, &mime).ok()?;
        let item = MediaPlaybackItem::Create(&source).ok()?;
        let player = MediaPlayer::new().ok()?;
        player.SetAutoPlay(false).ok()?;
        player.SetIsVideoFrameServerEnabled(true).ok()?;
        let signals = Arc::new(Signals::default());
        let state = signals.clone();
        player
            .VideoFrameAvailable(&TypedEventHandler::new(move |_, _| {
                state.frame.store(true, Ordering::Release);
                Ok(())
            }))
            .ok()?;
        let state = signals.clone();
        player
            .MediaFailed(&TypedEventHandler::new(move |_, _| {
                state.failed.store(true, Ordering::Release);
                Ok(())
            }))
            .ok()?;
        let state = signals.clone();
        player
            .MediaEnded(&TypedEventHandler::new(move |_, _| {
                state.ended.store(true, Ordering::Release);
                Ok(())
            }))
            .ok()?;
        player.SetSource(&item).ok()?;
        Some(Self {
            player,
            item,
            side,
            signals,
            target: None,
            _apartment: apartment,
        })
    }

    pub fn poll(
        &mut self,
        playing: Option<bool>,
        muted: bool,
        seek: Option<f64>,
    ) -> Option<Sample> {
        if self.signals.failed.load(Ordering::Acquire) {
            return None;
        }
        let session = self.player.PlaybackSession().ok()?;
        if self.player.IsMuted().ok()? != muted {
            self.player.SetIsMuted(muted).ok()?;
        }
        if playing == Some(false) {
            self.player.Pause().ok()?;
        }
        if let Some(position) = seek {
            self.signals.ended.store(false, Ordering::Release);
            session
                .SetPosition(TimeSpan {
                    Duration: (position * 1e7) as i64,
                })
                .ok()?;
        }
        if playing == Some(true) {
            self.player.Play().ok()?;
        }
        let duration = session.NaturalDuration().ok()?.Duration as f64 / 1e7;
        let position = if self.signals.ended.load(Ordering::Acquire) {
            duration
        } else {
            session.Position().ok()?.Duration as f64 / 1e7
        };
        let pixels = if duration > 0. && self.signals.frame.swap(false, Ordering::AcqRel) {
            if self.target.is_none() {
                self.target = Some(Target::new(
                    session.NaturalVideoWidth().ok()?,
                    session.NaturalVideoHeight().ok()?,
                    self.side,
                )?);
            }
            Some(self.target.as_ref()?.read(&self.player)?)
        } else {
            None
        };
        let audio = self
            .item
            .AudioTracks()
            .and_then(|list| list.Size())
            .unwrap_or(0)
            > 0;
        Some(Sample {
            pixels,
            duration,
            position,
            audio,
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.player.Close();
    }
}

// A single reusable, bounded-size D3D surface and staging texture. The
// presentation surface may live on the GPU, so Map only the staging copy.
struct Target {
    context: ID3D11DeviceContext,
    surface: IDirect3DSurface,
    texture: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    width: u32,
    height: u32,
}

impl Target {
    fn new(width: u32, height: u32, side: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let scale = (side as f64 / width.max(height) as f64).min(1.);
        let width = ((scale * width as f64).round() as u32).max(1);
        let height = ((scale * height as f64).round() as u32).max(1);
        let (mut device, mut context) = (None, None);
        // SAFETY: D3D writes owned interfaces to initialized out parameters.
        // No pointers into the caller's stack are retained.
        unsafe {
            for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                if D3D11CreateDevice(
                    None,
                    driver,
                    Default::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
                .is_ok()
                {
                    break;
                }
            }
            let device = device?;
            let context = context?;
            let mut desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                ..Default::default()
            };
            let mut texture = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut texture))
                .ok()?;
            let texture = texture?;
            let dxgi = texture.cast::<IDXGISurface>().ok()?;
            let surface = CreateDirect3D11SurfaceFromDXGISurface(&dxgi)
                .ok()?
                .cast()
                .ok()?;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .ok()?;
            Some(Self {
                context,
                surface,
                texture,
                staging: staging?,
                width,
                height,
            })
        }
    }

    fn read(&self, player: &MediaPlayer) -> Option<RgbaImage> {
        player.CopyFrameToVideoSurface(&self.surface).ok()?;
        let mut result = RgbaImage::new(self.width, self.height);
        // SAFETY: The two textures share a BGRA8 layout. Read width*4 bytes
        // per row, respecting the driver's pitch and unmapping before return.
        unsafe {
            self.context.CopyResource(&self.staging, &self.texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .ok()?;
            for (y, row) in result.chunks_exact_mut(self.width as usize * 4).enumerate() {
                let src = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                std::ptr::copy_nonoverlapping(src, row.as_mut_ptr(), row.len());
                for pixel in row.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                    pixel[3] = 255;
                }
            }
            self.context.Unmap(&self.staging, 0);
        }
        Some(result)
    }
}
