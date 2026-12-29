use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::FilterType,
};
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=resources/icon.png");
    println!("cargo:rerun-if-changed=build.rs");
    let source = image::load_from_memory(include_bytes!("resources/icon.png")).unwrap();
    let frames = [16, 20, 24, 32, 40, 48, 64, 128, 256]
        .into_iter()
        .map(|edge| {
            let pixels = source
                .resize_exact(edge, edge, FilterType::Lanczos3)
                .into_rgba8();
            IcoFrame::as_png(&pixels, edge, edge, ExtendedColorType::Rgba8).unwrap()
        })
        .collect::<Vec<_>>();
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("pinpix.ico");
    IcoEncoder::new(fs::File::create(&path).unwrap())
        .encode_images(&frames)
        .unwrap();
    winresource::WindowsResource::new()
        .set_icon(path.to_str().unwrap())
        .set("ProductName", "PinPix")
        .set("FileDescription", "PinPix")
        .set("InternalName", "PinPix")
        .set("OriginalFilename", "PinPix.exe")
        .set("CompanyName", "nichijoux")
        .compile()
        .expect("compile PinPix Windows resources");
}
