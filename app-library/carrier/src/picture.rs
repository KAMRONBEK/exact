//! The direct call made on the image worker, independent of the session's turns.
use crate::{abi, Library};

#[derive(Clone, Copy)]
pub struct ImageDecoder {
    call: abi::DirectFn,
    release: unsafe extern "C" fn(u64),
}

#[derive(Debug, PartialEq)]
pub struct Picture {
    pub natural: (u32, u32),
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
}

impl Library {
    pub fn image_decoder(&self) -> Option<ImageDecoder> {
        let address = self.function(abi::IMAGE_DECODER, abi::IMAGE_DIGEST)?;
        // SAFETY: Library::new requires static code. Only the binary decoder
        // signature matches this digest, including when a name is reused.
        Some(ImageDecoder {
            call: unsafe { std::mem::transmute::<*const std::ffi::c_void, abi::DirectFn>(address) },
            release: self.drop_view()?,
        })
    }
}

impl ImageDecoder {
    pub fn decode(&self, file: &[u8], cover: (u32, u32)) -> Option<Result<Picture, String>> {
        let args = [
            abi::DirectArg {
                bytes: abi::Bytes {
                    data: file.as_ptr(),
                    length: file.len(),
                },
            },
            abi::DirectArg {
                number: cover.0.into(),
            },
            abi::DirectArg {
                number: cover.1.into(),
            },
        ];
        let mut result = std::mem::MaybeUninit::<abi::View>::uninit();
        // SAFETY: the call borrows file and initializes one view on success.
        let code = unsafe { (self.call)(args.as_ptr(), result.as_mut_ptr().cast()) };
        if code == -1 {
            return Some(Err("The image decoder panicked".into()));
        }
        if code != 0 {
            return Some(Err(format!("The image decoder failed with code {code}")));
        }
        // SAFETY: the library lends this immutable view up to the release below.
        let view = unsafe { result.assume_init() };
        let bytes = view.bytes;
        let answer = if bytes.length == 0 {
            None
        } else if bytes.data.is_null() || bytes.length > (64 << 20) + 16 {
            Some(Err("Invalid image decoder view".into()))
        } else {
            Some(picture(unsafe {
                std::slice::from_raw_parts(bytes.data, bytes.length)
            }))
        };
        if view.handle != 0 {
            // SAFETY: the call gave us one reference. No borrow escapes.
            unsafe { (self.release)(view.handle) };
        }
        answer
    }
}

fn picture(bytes: &[u8]) -> Result<Picture, String> {
    let mut fields = bytes
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let mut next = || fields.next().ok_or("Missing image dimensions");
    let w = next()?;
    if w == 0 {
        return Err(String::from_utf8_lossy(&bytes[4..]).into_owned());
    }
    let (h, width, height) = (next()?, next()?, next()?);
    if width == 0
        || height == 0
        || width > w
        || height > h
        || width > 8192
        || height > 8192
        || width * height > 16_777_216
        || bytes.len() - 16 != (width * height * 4) as usize
    {
        return Err("The decoder returned the wrong size for its picture".into());
    }
    Ok(Picture {
        natural: (w, h),
        size: (width, height),
        rgba: bytes[16..].to_vec(),
    })
}

#[test]
fn the_original_and_raster_can_have_different_sizes() {
    let mut b = [400u32, 300, 1, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    assert!(picture(&b).is_err());
    b.extend([255, 2, 3, 128]);
    let image = picture(&b).unwrap();
    assert_eq!(image.natural, (400, 300));
    assert_eq!(image.size, (1, 1));
    assert_eq!(image.rgba, [255, 2, 3, 128]);
    b[8] = 2;
    assert!(picture(&b).is_err());
    assert_eq!(picture(b"\0\0\0\0damaged").unwrap_err(), "damaged");
}
