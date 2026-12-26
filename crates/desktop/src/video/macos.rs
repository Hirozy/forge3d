use super::{Container, Sample};
use image::RgbaImage;
use std::{ffi::c_void, fs::File, os::fd::AsRawFd, ptr::NonNull};

unsafe extern "C" {
    fn forge_movie_open(
        fd: i32,
        size: i64,
        kind: i32,
        duration: *mut f64,
        audio: *mut bool,
    ) -> *mut c_void;
    fn forge_movie_tick(
        movie: *mut c_void,
        playing: i32,
        muted: bool,
        seek: f64,
        position: *mut f64,
        side: u32,
        width: *mut u32,
        height: *mut u32,
        rgba: *mut u8,
    ) -> bool;
    fn forge_movie_close(movie: *mut c_void);
}

pub(super) struct Player {
    movie: NonNull<c_void>,
    duration: f64,
    audio: bool,
    side: u32,
    pixels: Vec<u8>,
}

impl Player {
    pub fn open(file: &File, kind: Container, side: u32) -> Option<Self> {
        let (mut duration, mut audio) = (0., false);
        let size = i64::try_from(file.metadata().ok()?.len()).ok()?;
        // SAFETY: AVFoundation's loader duplicates fd before this borrow ends.
        // Its retained object is private to this worker until Drop.
        let movie = NonNull::new(unsafe {
            forge_movie_open(
                file.as_raw_fd(),
                size,
                kind as i32,
                &mut duration,
                &mut audio,
            )
        })?;
        Some(Self {
            movie,
            duration,
            audio,
            side,
            pixels: vec![0; (side * side * 4) as usize],
        })
    }

    pub fn poll(
        &mut self,
        playing: Option<bool>,
        muted: bool,
        seek: Option<f64>,
    ) -> Option<Sample> {
        let (mut width, mut height, mut position) = (0, 0, 0.);
        // SAFETY: forge_movie_tick writes at most side² pixels. It retains
        // neither the buffer nor the pointers to output parameters.
        let ok = unsafe {
            forge_movie_tick(
                self.movie.as_ptr(),
                playing.map_or(-1, i32::from),
                muted,
                seek.unwrap_or(-1.),
                &mut position,
                self.side,
                &mut width,
                &mut height,
                self.pixels.as_mut_ptr(),
            )
        };
        if !ok {
            return None;
        }
        let pixels = if width == 0 {
            None
        } else {
            let len = (width * height * 4) as usize;
            RgbaImage::from_raw(width, height, self.pixels[..len].to_vec())
        };
        Some(Sample {
            pixels,
            position: position.max(0.).min(self.duration),
            duration: self.duration,
            audio: self.audio,
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: Only this owner can release the retained player.
        unsafe { forge_movie_close(self.movie.as_ptr()) }
    }
}
