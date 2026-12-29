//! Local QR and industrial code tools. Input is never passed to the AI client.
use anyhow::{Result, ensure};
use image::{Rgba, RgbaImage};
use rxing::{
    BarcodeFormat, DecodeHints, EncodeHints, Writer, helpers::detect_in_luma_with_hints,
    qrcode::QRCodeWriter,
};

#[derive(Debug, PartialEq, Eq)]
pub struct Code {
    pub format: String,
    pub text: String,
}
pub fn decode(img: &RgbaImage) -> Result<Code> {
    use BarcodeFormat::*;
    let (w, h) = img.dimensions();
    ensure!(w > 0 && h > 0, "barcode: nil image");
    let pixels = img
        .pixels()
        .map(|c| {
            let [r, g, b, a] = c.0;
            if a == 0 {
                255
            } else {
                ((r as u16 + 2 * g as u16 + b as u16) / 4) as u8
            }
        })
        .collect();
    let mut hints = DecodeHints {
        PossibleFormats: Some(
            [
                QR_CODE, EAN_8, EAN_13, UPC_E, UPC_A, CODE_128, CODE_39, ITF, CODABAR,
            ]
            .into_iter()
            .collect(),
        ),
        TryHarder: Some(true),
        ..Default::default()
    };
    let result = detect_in_luma_with_hints(pixels, w, h, None, &mut hints).map_err(|_| {
        anyhow::anyhow!("未检测到二维码或工业条码（支持 QR / Code 128 / EAN / UPC）")
    })?;
    let mut text = result.getText().to_string();
    let format = if *result.getBarcodeFormat() == UPC_A {
        // The previous multi-format reader did not collapse leading-zero EAN-13.
        if text.len() == 12 {
            text.insert(0, '0')
        }
        "EAN_13".into()
    } else {
        format!("{:?}", result.getBarcodeFormat())
    };
    Ok(Code { format, text })
}
pub fn qr(content: &str, size: i32) -> Result<RgbaImage> {
    ensure!(!content.is_empty(), "请输入要生成二维码的内容");
    let size = if size < 128 { 256 } else { size };
    let hints = EncodeHints {
        CharacterSet: Some("UTF-8".into()),
        ..Default::default()
    };
    let code = QRCodeWriter
        .encode_with_hints(content, &BarcodeFormat::QR_CODE, size, size, &hints)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(RgbaImage::from_fn(
        code.getWidth(),
        code.getHeight(),
        |x, y| {
            if code.get(x, y) {
                Rgba([15, 23, 42, 255])
            } else {
                Rgba([255; 4])
            }
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(serde::Deserialize)]
    struct Sample {
        bits: String,
        format: String,
        source: String,
        text: String,
    }
    #[test]
    fn linear_codes_from_modules() {
        let samples: Vec<Sample> =
            serde_json::from_str(include_str!("../testdata/behavior/barcodes.json")).unwrap();
        assert_eq!(samples.len(), 8);
        for s in samples {
            let img = RgbaImage::from_fn(s.bits.len() as u32 * 3, 96, |x, _| {
                match s.bits.as_bytes()[x as usize / 3] {
                    b'0' => Rgba([255; 4]),
                    b'1' => Rgba([0, 0, 0, 255]),
                    _ => panic!("bad module"),
                }
            });
            assert_eq!(
                decode(&img).unwrap_or_else(|e| panic!("{}: {e}", s.source)),
                Code {
                    format: s.format,
                    text: s.text
                },
                "{}",
                s.source
            );
        }
    }
    #[test]
    fn qr_size_palette_and_text() {
        for (size, n, content) in [
            (127, 256, "abc"),
            (128, 128, "  0123  "),
            (220, 220, "截图 PinPix 2026"),
        ] {
            let img = qr(content, size).unwrap();
            assert_eq!(img.dimensions(), (n, n));
            assert!(
                img.pixels()
                    .all(|c| c.0 == [255; 4] || c.0 == [15, 23, 42, 255])
            );
            assert_eq!(
                decode(&img).unwrap(),
                Code {
                    format: "QR_CODE".into(),
                    text: content.into()
                }
            );
        }
        assert!(qr("", 220).unwrap_err().to_string().contains("请输入"));
        assert!(
            decode(&RgbaImage::new(0, 0))
                .unwrap_err()
                .to_string()
                .contains("nil image")
        );
        assert!(
            decode(&RgbaImage::new(128, 100))
                .unwrap_err()
                .to_string()
                .contains("未检测到")
        );
    }
}
