use display::Picture;
use exact_plan::Value;
use std::sync::{Arc, Mutex};

#[cfg(all(windows, feature = "system-codecs"))]
mod wic;

#[derive(Default)]
struct Pending {
    preview: Option<(String, Picture)>,
    owner: Option<u64>,
    thumbnails: Vec<(String, Picture)>,
}

/// Bound the longer side, keeping the aspect ratio.
fn scaled(size: (u32, u32), limit: u16) -> (u32, u32) {
    let (limit, edge) = (u32::from(limit), size.0.max(size.1));
    if edge <= limit {
        return size;
    }
    let fit = |n: u32| ((n * limit + edge / 2) / edge).max(1);
    (fit(size.0), fit(size.1))
}

pub(crate) fn fit(raster: exact_linux_api::Raster, limit: u16) -> Result<Picture, String> {
    let size = (raster.width, raster.height);
    let image = image::RgbaImage::from_raw(size.0, size.1, raster.rgba).ok_or("Invalid raster")?;
    let (w, h) = scaled(size, limit);
    let image = if (w, h) == size {
        image
    } else {
        image::imageops::thumbnail(&image, w, h)
    };
    Ok(Picture {
        width: image.width(),
        height: image.height(),
        pixels: image.pixels().map(|p| u32::from_be_bytes(p.0)).collect(),
    })
}

/// The `ftyp` box names the brand at byte eight. A JPEG segment can hold the
/// same bytes, so refuse its marker.
#[cfg(any(feature = "local-photos", feature = "web-pictures"))]
fn heif(bytes: &[u8]) -> bool {
    !bytes.starts_with(&[0xff, 0xd8])
        && matches!(
            bytes.get(4..12),
            Some(b"ftypheic" | b"ftypheix" | b"ftypmif1" | b"ftypavif")
        )
}

/// The pixels of a HEIC or AVIF still, its longer side no longer than asked, and the
/// upright size of the file.
#[cfg(feature = "web-pictures")]
pub type Decode = fn(&[u8], u16) -> Result<(exact_linux_api::Raster, u32, u32), String>;

/// The codec that the person installed in Windows. A window decodes one still at a time,
/// because the codec holds whole frames, some 80 MB for 16 megapixels.
#[cfg(feature = "web-pictures")]
#[derive(Clone, Debug)]
pub struct Codec(pub Arc<Mutex<Decode>>);

#[cfg(feature = "web-pictures")]
impl Default for Codec {
    fn default() -> Self {
        #[cfg(all(windows, feature = "system-codecs"))]
        let decode: Decode = wic::installed;
        #[cfg(not(all(windows, feature = "system-codecs")))]
        let decode: Decode = |_, _| Err("this system has no codec for it".into());
        Self(Arc::new(Mutex::new(decode)))
    }
}

/// Decode a still with `raster` or `codec`, and bound its longer side. Answers its natural
/// size too.
#[cfg(feature = "web-pictures")]
pub(crate) fn still(
    bytes: &[u8],
    raster: fn(&[u8]) -> Result<exact_linux_api::Raster, String>,
    codec: &Codec,
    limit: u16,
) -> Result<(Picture, (f32, f32)), String> {
    let (raster, width, height) = if heif(bytes) {
        let decode = codec.0.lock().unwrap();
        decode(bytes, limit)?
    } else {
        let raster = raster(bytes)?;
        let (width, height) = (raster.width, raster.height);
        (raster, width, height)
    };
    Ok((fit(raster, limit)?, (width as f32, height as f32)))
}

/// A window's serial worker publishes one preview and a separate group of
/// thumbnails. Only a resource reply can mount their keys in the painter.
#[derive(Clone, Default)]
pub struct PicturePreview {
    pending: Arc<Mutex<Pending>>,
    #[cfg(feature = "local-photos")]
    granted_file: bool,
}

impl PicturePreview {
    /// Allow reduced decoding of large sequential JPEGs and the installed HEIF
    /// codecs for pictures read through a file grant.
    #[cfg(feature = "local-photos")]
    pub fn local_files() -> Self {
        Self {
            granted_file: true,
            ..Self::default()
        }
    }

    /// The Contract record shared by file and embedded image resources.
    pub fn record(&self, bytes: &[u8]) -> Result<Value, String> {
        let (key, width, height) = self.publish(bytes)?;
        Ok(Value::record(vec![
            key.into(),
            Value::Number(width as f64),
            Value::Number(height as f64),
        ]))
    }

    #[cfg(feature = "embedded-pictures")]
    pub fn embedded(&self, encoded: &str) -> Result<Value, String> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        if encoded.len() > 1 << 20 {
            return Err("Encoded image exceeds 1 MiB".into());
        }
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| "Invalid base64 image")?;
        #[cfg(feature = "local-photos")]
        if self.granted_file {
            return Self {
                pending: self.pending.clone(),
                granted_file: false,
            }
            .record(&bytes);
        }
        self.record(&bytes)
    }

    /// Decode authorized bytes on a serial worker. Return the opaque image
    /// source and the oriented dimensions before scaling.
    pub fn publish(&self, bytes: &[u8]) -> Result<(String, u32, u32), String> {
        let (picture, width, height) = self.decode(bytes, 1024)?;
        let key = Self::key()?;
        self.pending.lock().unwrap().preview = Some((key.clone(), picture));
        Ok((key, width, height))
    }

    fn key() -> Result<String, String> {
        Ok(format!(
            "{:016x}",
            getrandom::u64().map_err(|e| e.to_string())?
        ))
    }

    fn decode(&self, bytes: &[u8], limit: u16) -> Result<(Picture, u32, u32), String> {
        let (raster, width, height) = match exact_linux_api::raster(bytes) {
            Ok(r) => {
                let (width, height) = (r.width, r.height);
                (r, width, height)
            }
            #[cfg(all(windows, feature = "local-photos"))]
            Err(_) if self.granted_file && bytes.len() <= 8 << 20 && heif(bytes) => {
                wic::installed(bytes, limit)?
            }
            #[cfg(feature = "local-photos")]
            Err(error) if self.granted_file => {
                exact_linux_api::Raster::reduced_jpeg(bytes, limit).ok_or(error)?
            }
            Err(error) => return Err(error),
        };
        Ok((fit(raster, limit)?, width, height))
    }

    /// Replace the window's pending thumbnails before queueing a call.
    pub fn begin_thumbnails(&self, key: u64) {
        let mut pending = self.pending.lock().unwrap();
        pending.owner = Some(key);
        pending.thumbnails.clear();
    }

    /// Pass the retired call key, or None when closing the window.
    pub fn cancel_thumbnails(&self, key: Option<u64>) {
        let mut pending = self.pending.lock().unwrap();
        if key.is_none() || key == pending.owner {
            pending.owner = None;
            pending.thumbnails.clear();
        }
    }

    /// Read authorized bytes on the serial worker. A failed picture keeps
    /// its position as an empty source. Cancellation stops the next read.
    pub fn thumbnails(
        &self,
        key: u64,
        ids: &[String],
        mut read: impl FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<Value, String> {
        if !(1..=4).contains(&ids.len())
            || ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
        {
            return Err("Choose one to four distinct pictures.".into());
        }
        let current = || {
            let pending = self.pending.lock().unwrap();
            (pending.owner == Some(key))
                .then_some(pending)
                .ok_or("Retired thumbnails")
        };
        let mut sources = Vec::new();
        let mut pictures = Vec::new();
        for id in ids {
            drop(current()?);
            let source = match read(id).and_then(|bytes| self.decode(&bytes, 192)) {
                Ok((picture, ..)) => {
                    let source = Self::key()?;
                    pictures.push((source.clone(), picture));
                    source
                }
                Err(_) => String::new(),
            };
            sources.push(source.into());
        }
        current()?.thumbnails = pictures;
        Ok(Value::list(sources))
    }

    pub(crate) fn take(&self, source: &str) -> Option<Picture> {
        let mut pending = self.pending.lock().unwrap();
        if pending
            .preview
            .as_ref()
            .is_some_and(|(key, _)| key == source)
        {
            return pending.preview.take().map(|(_, picture)| picture);
        }
        let index = pending
            .thumbnails
            .iter()
            .position(|(key, _)| key == source)?;
        Some(pending.thumbnails.swap_remove(index).1)
    }
}
