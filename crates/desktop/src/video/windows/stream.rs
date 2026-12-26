//! A read-only IStream adapter. CreateRandomAccessStreamOverStream gives
//! MediaSource seekable input without reopening a path or buffering a movie.
use std::{
    ffi::c_void,
    fs::File,
    os::windows::fs::FileExt,
    sync::{Arc, Mutex},
};
use windows::Win32::{Foundation::*, System::Com::*};
use windows_core::{HRESULT, Ref, Result, implement};

#[implement(IStream)]
pub(super) struct Stream {
    file: Arc<File>,
    size: u64,
    offset: Mutex<u64>,
}

impl Stream {
    pub fn from_file(file: &File) -> Option<IStream> {
        Some(
            Self {
                file: Arc::new(file.try_clone().ok()?),
                size: file.metadata().ok()?.len(),
                offset: Mutex::new(0),
            }
            .into(),
        )
    }
}

impl ISequentialStream_Impl for Stream_Impl {
    fn Read(&self, dest: *mut c_void, len: u32, read: *mut u32) -> HRESULT {
        if !read.is_null() {
            unsafe { *read = 0 };
        }
        if len == 0 {
            return S_OK;
        }
        if dest.is_null() {
            return E_POINTER;
        }
        let Ok(mut offset) = self.offset.lock() else {
            return E_FAIL;
        };
        let count = self.size.saturating_sub(*offset).min(u64::from(len)) as usize;
        // SAFETY: IStream supplies a writable buffer of len bytes. Initialize
        // only the requested range before exposing it as a Rust byte slice.
        let bytes = unsafe {
            dest.write_bytes(0, count);
            std::slice::from_raw_parts_mut(dest.cast::<u8>(), count)
        };
        let Ok(n) = self.file.seek_read(bytes, *offset) else {
            return STG_E_READFAULT;
        };
        *offset += n as u64;
        if !read.is_null() {
            unsafe { *read = n as u32 };
        }
        if n == len as usize { S_OK } else { S_FALSE }
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Stream_Impl {
    fn Seek(&self, delta: i64, origin: STREAM_SEEK, position: *mut u64) -> Result<()> {
        let mut offset = self.offset.lock().map_err(|_| E_FAIL)?;
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *offset,
            STREAM_SEEK_END => self.size,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        *offset = base
            .checked_add_signed(delta)
            .ok_or(STG_E_INVALIDFUNCTION)?;
        if !position.is_null() {
            unsafe { *position = *offset };
        }
        Ok(())
    }

    fn Stat(&self, out: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            out.write(STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.size,
                grfMode: STGM_READ,
                ..Default::default()
            });
        }
        Ok(())
    }

    fn Clone(&self) -> Result<IStream> {
        Ok(Stream {
            file: self.file.clone(),
            size: self.size,
            offset: Mutex::new(*self.offset.lock().map_err(|_| E_FAIL)?),
        }
        .into())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_cloned_media_stream_has_an_independent_cursor_and_cannot_write() {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"abcdef").unwrap();
        let stream = Stream::from_file(&file).unwrap();
        drop(file);
        let mut bytes = [0_u8; 2];
        let mut n = 0;
        // SAFETY: The buffer and count outlive all synchronous stream calls.
        unsafe {
            stream.Seek(2, STREAM_SEEK_SET, None).unwrap();
            let copy = stream.Clone().unwrap();
            stream.Seek(-1, STREAM_SEEK_END, None).unwrap();
            assert_eq!(
                stream.Read(bytes.as_mut_ptr().cast(), 2, Some(&mut n)),
                S_FALSE
            );
            assert_eq!((n, bytes[0]), (1, b'f'));
            assert_eq!(copy.Read(bytes.as_mut_ptr().cast(), 2, Some(&mut n)), S_OK);
            assert_eq!(&bytes, b"cd");
            assert_eq!(
                copy.Write(bytes.as_ptr().cast(), 2, None),
                STG_E_ACCESSDENIED
            );
            assert!(copy.Seek(-1, STREAM_SEEK_SET, None).is_err());
        }
    }
}
