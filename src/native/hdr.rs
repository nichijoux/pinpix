//! DisplayConfig supplies the SDR white level. DXGI duplication is optional:
//! a protected display, unsupported format or timeout falls back to GDI.
use super::capture::Monitor;
use anyhow::{Result, anyhow, ensure};
use image::{Rgba, RgbaImage};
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

fn white_level(device: &str) -> Option<f64> {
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
        for p in paths.into_iter().take(count as usize) {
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

pub fn tone_pixel(channels: [u16; 3], white: f64) -> [u8; 4] {
    let scale = 80.
        / if (80.0..=1000.0).contains(&white) {
            white
        } else {
            240.
        };
    let rgb = channels.map(|v| half::f16::from_bits(v).to_f64() * scale);
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let ratio = if max > 1. {
        (1. + (max - 1.) / max) / max
    } else {
        1.
    };
    let [r, g, b] = rgb.map(|v| {
        let x = (v * ratio).clamp(0., 1.);
        let s = if x <= 0.0031308 {
            12.92 * x
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        (s * 255. + 0.5) as u8
    });
    [r, g, b, 255]
}
fn tone_rows<'a>(
    width: u32,
    height: u32,
    white: f64,
    mut rows: impl Iterator<Item = &'a [u16]>,
) -> Result<RgbaImage> {
    ensure!(width > 0 && height > 0, "empty HDR frame");
    let mut img = RgbaImage::new(width, height);
    for row in img.rows_mut() {
        let words = rows
            .next()
            .and_then(|s| s.get(..width as usize * 4))
            .ok_or_else(|| anyhow!("short HDR frame"))?;
        for (pixel, p) in row.zip(words.as_chunks::<4>().0) {
            *pixel = Rgba(tone_pixel([p[0], p[1], p[2]], white));
        }
    }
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
        tone_rows(
            w,
            h,
            white,
            (0..h as usize).map(|y| unsafe {
                let src = data.pData.cast::<u8>().add(y * data.RowPitch as usize);
                std::slice::from_raw_parts(src.cast::<u16>(), w as usize * 4)
            }),
        )
    }
}

fn duplicate(
    adapter: IDXGIAdapter,
    output: IDXGIOutput5,
    m: &Monitor,
    white: f64,
) -> Result<RgbaImage> {
    let mut readback = Readback::new(&adapter, (m.bounds.w() as u32, m.bounds.h() as u32))?;
    let dup = unsafe { output.DuplicateOutput1(&readback.device, 0, &[HDR_FORMAT])? };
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
pub(super) fn frame(m: &Monitor) -> Option<RgbaImage> {
    let white = white_level(&m.name)?;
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
