use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::FilterType,
};
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=resources/icon.png");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut notices = String::new();
    for (name, file) in [
        ("PinPix bitmap font", "resources/fixed-7x13.LICENSE"),
        ("Lucide icons", "resources/notices/lucide.txt"),
        ("GPUI", "resources/notices/gpui.txt"),
        (
            "GPUI Base, Component and Kit Assets",
            "resources/notices/gpui-component.txt",
        ),
    ] {
        println!("cargo:rerun-if-changed={file}");
        let body = fs::read_to_string(file).unwrap();
        notices.push_str(&format!("== {name} ==\n\n{}\n\n", body.trim_end()));
    }
    let notices_path = out.join("notices.txt");
    fs::write(&notices_path, notices).unwrap();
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
    let path = out.join("pinpix.ico");
    IcoEncoder::new(fs::File::create(&path).unwrap())
        .encode_images(&frames)
        .unwrap();
    winresource::WindowsResource::new()
        .set_icon(path.to_str().unwrap())
        .append_rc_content(&format!(
            r#"101 RCDATA "{}""#,
            notices_path.to_str().unwrap().replace('\\', "/")
        ))
        .set("Comments", "GPUI, Lucide and font notices in RCDATA 101")
        .set("ProductName", "PinPix")
        .set("FileDescription", "PinPix")
        .set("InternalName", "PinPix")
        .set("OriginalFilename", "PinPix.exe")
        .set("CompanyName", "nichijoux")
        .compile()
        .expect("compile PinPix Windows resources");
}
