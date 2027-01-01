//! DisplayConfig supplies the SDR white level. DXGI duplication is optional:
//! a protected display, unsupported format or timeout falls back to GDI.
use super::capture::Monitor;
use anyhow::{Result, anyhow, ensure};
use image::RgbaImage;
use std::{sync::LazyLock, time::Instant};
use windows::{
    Win32::{
        Devices::Display::*,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::Interface,
};

fn display_paths() -> Option<Vec<DISPLAYCONFIG_PATH_INFO>> {
    let (mut count, mut modes) = (0, 0);
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut count, &mut modes)
            .ok()
            .ok()?;
        if count == 0 {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); count as usize];
        let mut info = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut count,
            paths.as_mut_ptr(),
            &mut modes,
            info.as_mut_ptr(),
            None,
        )
        .ok()
        .ok()?;
        paths.truncate(count as usize);
        Some(paths)
    }
}

pub(super) fn white_level(device: &str) -> Option<f64> {
    lookup_white(&display_paths()?, device)
}

pub(super) fn white_levels(displays: &[Monitor]) -> Vec<Option<f64>> {
    let paths = display_paths().unwrap_or_default();
    displays
        .iter()
        .map(|m| lookup_white(&paths, &m.name))
        .collect()
}

fn lookup_white(paths: &[DISPLAYCONFIG_PATH_INFO], device: &str) -> Option<f64> {
    unsafe {
        for p in paths {
            let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: p.sourceInfo.adapterId,
                    id: p.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut name.header) != 0
                || super::from_wide(&name.viewGdiDeviceName) != device
            {
                continue;
            }
            let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                    size: size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                    adapterId: p.targetInfo.adapterId,
                    id: p.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut color.header) != 0 || color.Anonymous.value & 2 == 0
            {
                continue;
            }
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                    adapterId: p.targetInfo.adapterId,
                    id: p.targetInfo.id,
                },
                ..Default::default()
            };
            return Some(
                if DisplayConfigGetDeviceInfo(&mut white.header) == 0 && white.SDRWhiteLevel > 0 {
                    (white.SDRWhiteLevel as f32 * 80. / 1000.) as f64
                } else {
                    80.
                },
            );
        }
        None
    }
}

fn white_scale(white: f64) -> f64 {
    80. / if (80.0..=1000.0).contains(&white) {
        white
    } else {
        240.
    }
}
fn srgb(value: f64) -> u8 {
    let x = value.clamp(0., 1.);
    let s = if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    };
    (s * 255. + 0.5) as u8
}
pub fn tone_pixel(channels: [u16; 3], white: f64) -> [u8; 4] {
    tone(channels, white_scale(white), srgb)
}

// An interval with equal rounded endpoints has a single sRGB byte.
// Retain the exact transfer function for intervals crossing a threshold.
fn lookup(x: f64) -> u8 {
    const N: usize = 8192;
    static TABLE: LazyLock<[u8; N + 1]> =
        LazyLock::new(|| std::array::from_fn(|i| srgb(i as f64 / N as f64)));
    if x >= 1. {
        return 255;
    }
    if x <= 0. {
        return 0;
    }
    let i = (x * N as f64) as usize;
    let lut = &*TABLE;
    if lut[i] == lut[i + 1] {
        lut[i]
    } else {
        srgb(x)
    }
}

fn tone(channels: [u16; 3], scale: f64, encode: impl Fn(f64) -> u8) -> [u8; 4] {
    let rgb = channels.map(|v| half::f16::from_bits(v).to_f64() * scale);
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let ratio = if max > 1. {
        (1. + (max - 1.) / max) / max
    } else {
        1.
    };
    let [r, g, b] = rgb.map(|v| encode(v * ratio));
    [r, g, b, 255]
}

struct ToneMap {
    scale: f64,
    limit: i16,
    bytes: Box<[u8; 1 << 16]>,
}
impl ToneMap {
    fn new(white: f64) -> Self {
        let scale = white_scale(white);
        let mut bytes = Box::new([0; 1 << 16]);
        // Positive half-floats are ordered by their bit patterns. Test the
        // original f64 product so even a non-representable white is exact.
        let mut limit = 0;
        for bits in 0..=0x7bff {
            let x = half::f16::from_bits(bits).to_f64() * scale;
            if x > 1. {
                break;
            }
            bytes[bits as usize] = lookup(x);
            limit = bits as i16;
        }
        Self {
            scale,
            limit,
            bytes,
        }
    }
    fn convert(&self, [r, g, b, _]: [u16; 4]) -> [u8; 4] {
        // Negative channels clamp to zero. If any channel is above white,
        // the rolloff depends on the peak of all three channels.
        if (r as i16).max(g as i16).max(b as i16) > self.limit {
            return tone([r, g, b], self.scale, lookup);
        }
        [
            self.bytes[r as usize],
            self.bytes[g as usize],
            self.bytes[b as usize],
            255,
        ]
    }
}

fn tone_rows<'a>(
    width: u32,
    height: u32,
    white: f64,
    rows: impl Iterator<Item = &'a [u16]>,
) -> Result<RgbaImage> {
    ensure!(width > 0 && height > 0, "empty HDR frame");
    let stride = width as usize * 4;
    let rows = rows
        .take(height as usize)
        .map(|row| row.get(..stride).ok_or_else(|| anyhow!("short HDR frame")))
        .collect::<Result<Vec<_>>>()?;
    ensure!(rows.len() == height as usize, "short HDR frame");
    let mut img = RgbaImage::new(width, height);
    let pixels = img.len() / 4;
    let map = (pixels >= 65536).then(|| ToneMap::new(white));
    // All workers finish while the texture is still mapped. Only the
    // calling thread touches D3D or releases the mapping.
    let workers = (pixels / (512 * 1024)).clamp(1, 8);
    crate::canvas::draw_rows(&mut img, workers, |start, out| {
        for (words, row) in rows[start..]
            .iter()
            .zip(out.chunks_exact_mut(width as usize))
        {
            for (&pixel, dest) in words.as_chunks::<4>().0.iter().zip(row) {
                *dest = match &map {
                    Some(map) => map.convert(pixel),
                    None => tone_pixel([pixel[0], pixel[1], pixel[2]], white),
                }
            }
        }
    });
    Ok(img)
}

struct Frame<'a>(&'a IDXGIOutputDuplication);
impl Drop for Frame<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.ReleaseFrame();
        }
    }
}
struct Mapping<'a>(&'a ID3D11DeviceContext, &'a ID3D11Texture2D);
impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        unsafe { self.0.Unmap(self.1, 0) }
    }
}
const HDR_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const TIMING: log::Level = if cfg!(feature = "performance-test") {
    log::Level::Info
} else {
    log::Level::Debug
};

/// One staging texture per capture. The duplication frame is released
/// immediately after CopyResource. Only the final copy needs a CPU map.
struct Readback {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    size: (u32, u32),
    staging: Option<ID3D11Texture2D>,
}
impl Readback {
    fn new(adapter: &IDXGIAdapter, size: (u32, u32)) -> Result<Self> {
        let (mut device, mut immediate) = (None, None);
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut immediate),
            )?;
        }
        Ok(Self {
            device: device.ok_or_else(|| anyhow!("D3D11 device"))?,
            context: immediate.ok_or_else(|| anyhow!("D3D11 context"))?,
            size,
            staging: None,
        })
    }

    fn copy(&mut self, texture: &ID3D11Texture2D) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        ensure!(
            desc.Format == HDR_FORMAT && (desc.Width, desc.Height) == self.size,
            "unexpected HDR surface"
        );
        if self.staging.is_none() {
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            unsafe {
                self.device
                    .CreateTexture2D(&desc, None, Some(&mut self.staging))?
            };
        }
        let stage = self
            .staging
            .as_ref()
            .ok_or_else(|| anyhow!("no staging surface"))?;
        unsafe { self.context.CopyResource(stage, texture) };
        Ok(())
    }

    fn image(&self, white: f64) -> Result<RgbaImage> {
        let stage = self
            .staging
            .as_ref()
            .ok_or_else(|| anyhow!("HDR capture timed out"))?;
        let mut data = D3D11_MAPPED_SUBRESOURCE::default();
        let start = Instant::now();
        unsafe {
            self.context
                .Map(stage, 0, D3D11_MAP_READ, 0, Some(&mut data))?
        };
        let _map = Mapping(&self.context, stage);
        let (w, h) = self.size;
        ensure!(
            data.RowPitch as usize >= w as usize * 8
                && !data.pData.is_null()
                && data.pData.cast::<u16>().is_aligned()
                && data.RowPitch.is_multiple_of(2),
            "invalid HDR row"
        );
        // The mapped texture stays pinned until tone_rows returns. Never
        // include driver padding (which need not be initialized) in a slice.
        let mapped = start.elapsed();
        let image = tone_rows(
            w,
            h,
            white,
            (0..h as usize).map(|y| unsafe {
                let src = data.pData.cast::<u8>().add(y * data.RowPitch as usize);
                std::slice::from_raw_parts(src.cast::<u16>(), w as usize * 4)
            }),
        )?;
        drop(_map);
        log::log!(
            TIMING,
            "HDR map {mapped:?}, tone mapping {:?}",
            start.elapsed() - mapped
        );
        Ok(image)
    }
}

fn duplicate(
    adapter: IDXGIAdapter,
    output: IDXGIOutput5,
    m: &Monitor,
    white: f64,
) -> Result<RgbaImage> {
    let start = Instant::now();
    let mut readback = Readback::new(&adapter, (m.bounds.w() as u32, m.bounds.h() as u32))?;
    let dup = unsafe { output.DuplicateOutput1(&readback.device, 0, &[HDR_FORMAT])? };
    let setup = start.elapsed();
    for timeout in [80, 25, 25] {
        let mut res = None;
        match unsafe { dup.AcquireNextFrame(timeout, &mut Default::default(), &mut res) } {
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT && readback.staging.is_none() => continue,
            Err(_) if readback.staging.is_some() => break,
            Err(e) => return Err(e.into()),
            Ok(()) => (),
        }
        let _frame = Frame(&dup);
        let tex: ID3D11Texture2D = res.ok_or_else(|| anyhow!("no desktop resource"))?.cast()?;
        readback.copy(&tex)?;
    }
    log::log!(
        TIMING,
        "HDR setup {setup:?}, acquire and copy {:?}",
        start.elapsed() - setup
    );
    readback.image(white)
}

#[cfg(test)]
mod textures;

fn acquire(m: &Monitor, white: f64) -> Result<RgbaImage> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for i in 0..8 {
            let Ok(adapter) = factory.EnumAdapters1(i) else {
                break;
            };
            for j in 0..16 {
                let Ok(output) = adapter.EnumOutputs(j) else {
                    break;
                };
                if output.GetDesc()?.Monitor.0 as usize == m.id {
                    return duplicate(adapter.cast()?, output.cast()?, m, white);
                }
            }
        }
    }
    Err(anyhow!("no matching DXGI output"))
}
pub(super) fn frame(m: &Monitor, white: f64) -> Option<RgbaImage> {
    match acquire(m, white) {
        Ok(image) => Some(image),
        Err(e) => {
            log::warn!("DXGI HDR unavailable, using GDI: {e}");
            None
        }
    }
}
#[cfg(test)]
mod contract;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fp16_white_point_and_rolloff() {
        let f = |x: f32| half::f16::from_f32(x).to_bits();
        assert_eq!(tone_pixel([f(0.), f(1.), f(0.5)], 80.), [0, 255, 188, 255]);
        assert_eq!(tone_pixel([f(-1.), f(2.), f(1.)], 80.), [0, 255, 225, 255]);
        assert_eq!(tone_pixel([f(3.), f(1.5), 0], 0.), [255, 188, 0, 255]);
        assert_eq!(tone_pixel([f(2.), f(1.), 0], 160.), [255, 188, 0, 255]);
    }
}
