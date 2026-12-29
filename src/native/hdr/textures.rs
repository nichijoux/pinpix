//! Real D3D11 resources. Never enumerate an output or duplicate desktop pixels.
use super::*;

const SIZE: (u32, u32) = (13, 7);
const SOURCE_STRIDE: usize = 21;
const COLORS: [[u16; 4]; 4] = [
    [0x3c00, 0x3800, 0xbc00, 0],
    [0x4000, 0x3c00, 0x3800, 0x3c00],
    [0, 0x3800, 0x3c00, 0x3000],
    [0, 0, 0, 0x3c00],
];
const SRGB: [[u8; 4]; 4] = [
    [255, 188, 0, 255],
    [255, 225, 165, 255],
    [0, 188, 255, 255],
    [0, 0, 0, 255],
];

fn create(device: &ID3D11Device, width: u32, format: DXGI_FORMAT, step: usize) -> ID3D11Texture2D {
    assert!(width as usize <= SOURCE_STRIDE);
    assert!(matches!(
        format,
        HDR_FORMAT | DXGI_FORMAT_R16G16B16A16_UNORM
    ));
    let mut rows = vec![[0x3c00u16; 4]; SOURCE_STRIDE * SIZE.1 as usize];
    for (y, row) in rows.chunks_exact_mut(SOURCE_STRIDE).enumerate() {
        for (x, pixel) in row[..width as usize].iter_mut().enumerate() {
            *pixel = COLORS[(x + 3 * y + step) % 4];
        }
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: SIZE.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        ..Default::default()
    };
    let initial = D3D11_SUBRESOURCE_DATA {
        pSysMem: rows.as_ptr().cast(),
        SysMemPitch: (SOURCE_STRIDE * 8) as u32,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    unsafe {
        device
            .CreateTexture2D(&desc, Some(&initial), Some(&mut texture))
            .unwrap()
    };
    texture.unwrap()
}

#[test]
fn staged_fp16_rows_reuse_the_same_texture_and_unmap_between_frames() {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.unwrap();
    let adapter: IDXGIAdapter = unsafe { factory.EnumAdapters1(0) }.unwrap().cast().unwrap();
    let mut readback = Readback::new(&adapter, SIZE).unwrap();
    assert!(readback.image(80.).is_err());
    let short = create(&readback.device, SIZE.0 - 1, HDR_FORMAT, 0);
    let non_float = create(&readback.device, SIZE.0, DXGI_FORMAT_R16G16B16A16_UNORM, 0);
    assert!(readback.copy(&short).is_err());
    assert!(readback.copy(&non_float).is_err());
    assert!(readback.staging.is_none());

    // Write several frames before mapping, just like the duplication loop.
    let first = create(&readback.device, SIZE.0, HDR_FORMAT, 0);
    readback.copy(&first).unwrap();
    drop(first);
    let staging = readback.staging.clone().unwrap();
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { staging.GetDesc(&mut desc) };
    assert_eq!(desc.Usage, D3D11_USAGE_STAGING);
    assert_eq!(desc.CPUAccessFlags, D3D11_CPU_ACCESS_READ.0 as u32);
    assert_eq!((desc.Width, desc.Height), SIZE);
    assert_eq!(desc.Format, HDR_FORMAT);
    for step in 1..=50 {
        let source = create(&readback.device, SIZE.0, HDR_FORMAT, step);
        readback.copy(&source).unwrap();
        drop(source);
        assert_eq!(readback.staging.as_ref(), Some(&staging));
        assert!(readback.copy(&non_float).is_err());
        let result = readback.image(80.).unwrap();
        for (x, y, pixel) in result.enumerate_pixels() {
            assert_eq!(
                pixel.0,
                SRGB[(x as usize + 3 * y as usize + step) % 4],
                "frame {step} at {x},{y}"
            );
        }
        assert_eq!(readback.image(80.).unwrap(), result);
    }
}
