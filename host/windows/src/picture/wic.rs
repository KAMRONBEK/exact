//! Decode one HEIC or AVIF still with the codecs installed in Windows.
use exact_linux_api::Raster;
use windows::{
    core::{Error, Result, GUID, HRESULT},
    Win32::{
        Foundation::{E_INVALIDARG, RPC_E_CHANGED_MODE},
        Graphics::Imaging::*,
        System::Com::*,
    },
};

/// Decode with the codecs that this computer has.
pub(super) fn installed(
    bytes: &[u8],
    limit: u16,
) -> std::result::Result<(Raster, u32, u32), String> {
    decode(bytes, limit, &GUID_ContainerFormatHeif).map_err(|e| {
        let needs = "A HEIC needs the HEIF Image and HEVC Video Extensions from the Microsoft \
                     Store, an AVIF the HEIF Image and AV1 Video Extensions.";
        format!("Windows cannot decode this image: {e} {needs}")
    })
}

/// The size to scale the first frame to. Refuse a frame outside the limits.
fn target((w, h): (u32, u32), limit: u16) -> Option<(u32, u32)> {
    let side = 1..=8192;
    (side.contains(&w) && side.contains(&h) && w * h <= 1 << 24)
        .then(|| super::scaled((w, h), limit))
}

/// Whether the thread entered an apartment, which it must then leave.
fn entered(started: HRESULT) -> Result<bool> {
    if started == RPC_E_CHANGED_MODE {
        return Ok(false);
    }
    let named = |e: Error| Error::new(e.code(), format!("COM did not start: {}", e.message()));
    started.ok().map(|()| true).map_err(named)
}

/// The scaled pixels and the upright size of the frame before scaling.
fn decode(bytes: &[u8], limit: u16, format: &GUID) -> Result<(Raster, u32, u32)> {
    // SAFETY: `frame` releases every interface before CoUninitialize, and its
    // stream borrows `bytes` only until then. A thread already in another
    // apartment can use the codecs from there.
    unsafe {
        let entered = entered(CoInitializeEx(None, COINIT_MULTITHREADED))?;
        let result = frame(bytes, limit, format);
        if entered {
            CoUninitialize();
        }
        result
    }
}

unsafe fn frame(bytes: &[u8], limit: u16, format: &GUID) -> Result<(Raster, u32, u32)> {
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let stream = factory.CreateStream()?;
    stream.InitializeFromMemory(bytes)?;
    let decoder = factory.CreateDecoder(format, std::ptr::null())?;
    decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand)?;
    let frame = decoder.GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    let (width, height) = target((w, h), limit).ok_or(E_INVALIDARG)?;
    let scaler = factory.CreateBitmapScaler()?;
    scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)?;
    let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &scaler)?;
    let mut rgba = vec![0; (width * height * 4) as usize];
    source.CopyPixels(std::ptr::null(), width * 4, &mut rgba)?;
    let raster = Raster {
        width,
        height,
        rgba,
    };
    Ok((raster, w, h))
}

#[cfg(all(test, feature = "local-photos"))]
#[path = "../../tests/files/wic.rs"]
mod tests;
