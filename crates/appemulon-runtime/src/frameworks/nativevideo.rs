#[cfg(windows)]
mod imp {
    use windows::core::GUID;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::UI::Shell::SHCreateMemStream;

    pub struct NativeVideo {
        reader: IMFSourceReader,
        pub width: u32,
        pub height: u32,
        stride: i32,
    }

    fn err(what: &str, e: windows::core::Error) -> String {
        format!("Media Foundation {what}: {e}")
    }

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    impl NativeVideo {
        pub fn new(file: &[u8]) -> Result<NativeVideo, String> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| err("startup", e))?;
                let stream = SHCreateMemStream(Some(file)).ok_or("Media Foundation: cannot wrap the movie in a stream")?;
                let bytes = MFCreateMFByteStreamOnStream(&stream).map_err(|e| err("byte stream", e))?;
                let mut attrs: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attrs, 1).map_err(|e| err("attributes", e))?;
                let attrs = attrs.ok_or("Media Foundation: no attribute store")?;
                attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(|e| err("attributes", e))?;
                let reader = MFCreateSourceReaderFromByteStream(&bytes, &attrs).map_err(|e| err("source reader", e))?;
                reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(|e| err("stream selection", e))?;
                reader.SetStreamSelection(VIDEO, true).map_err(|e| err("stream selection", e))?;
                let mt = MFCreateMediaType().map_err(|e| err("media type", e))?;
                mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| err("media type", e))?;
                mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| err("media type", e))?;
                reader.SetCurrentMediaType(VIDEO, None, &mt).map_err(|e| err("output format", e))?;
                let cur = reader.GetCurrentMediaType(VIDEO).map_err(|e| err("output format", e))?;
                let size = cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| err("frame size", e))?;
                let width = (size >> 32) as u32;
                let height = size as u32;
                let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(width as i32 * 4);
                Ok(NativeVideo { reader, width, height, stride })
            }
        }

        pub fn seek(&mut self, t: f64) -> Result<(), String> {
            let pos = PROPVARIANT::from((t.max(0.0) * 10_000_000.0) as i64);
            unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &pos).map_err(|e| err("seek", e)) }
        }

        pub fn next_frame(&mut self, rgba: &mut Vec<u8>) -> Result<bool, String> {
            loop {
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                unsafe {
                    self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample)).map_err(|e| err("decode", e))?;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(false);
                }
                let Some(sample) = sample else { continue };
                let (w, h) = (self.width as usize, self.height as usize);
                rgba.resize(w * h * 4, 0);
                unsafe {
                    let buffer = sample.ConvertToContiguousBuffer().map_err(|e| err("frame buffer", e))?;
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    let mut len = 0u32;
                    buffer.Lock(&mut ptr, None, Some(&mut len)).map_err(|e| err("frame lock", e))?;
                    let pitch = self.stride.unsigned_abs() as usize;
                    let src = std::slice::from_raw_parts(ptr, len as usize);
                    for y in 0..h {
                        let sy = if self.stride < 0 { h - 1 - y } else { y };
                        let Some(row) = src.get(sy * pitch..sy * pitch + w * 4) else { break };
                        let out = &mut rgba[y * w * 4..(y + 1) * w * 4];
                        for x in 0..w {
                            out[x * 4] = row[x * 4 + 2];
                            out[x * 4 + 1] = row[x * 4 + 1];
                            out[x * 4 + 2] = row[x * 4];
                            out[x * 4 + 3] = 255;
                        }
                    }
                    let _ = buffer.Unlock();
                }
                return Ok(true);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct NativeVideo {
        pub width: u32,
        pub height: u32,
    }

    impl NativeVideo {
        pub fn new(_file: &[u8]) -> Result<NativeVideo, String> {
            Err("MPEG-4 Part 2 video decoding is only implemented on Windows (Media Foundation)".into())
        }

        pub fn seek(&mut self, _t: f64) -> Result<(), String> {
            Ok(())
        }

        pub fn next_frame(&mut self, _rgba: &mut Vec<u8>) -> Result<bool, String> {
            Ok(false)
        }
    }
}

pub use imp::NativeVideo;
