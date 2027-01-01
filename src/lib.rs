//! PinPix's file formats, image processing and Windows integration.
pub mod ai;
pub mod barcode;
pub mod canvas;
pub mod diagnostics;
pub mod documents;
pub mod editor;
pub mod export;
pub mod geometry;
pub mod history;
mod http;
pub mod instance;
pub mod locale;
pub mod native;
pub mod ocr;
pub mod pin;
pub mod record;
pub mod redact;
pub mod scroll;
pub mod settings;
pub mod snap;
pub mod stitch;
pub mod storage;
pub mod task;
pub mod update;

#[cfg(all(test, any(feature = "long-record-test", feature = "performance-test")))]
#[path = "../tests/support/resources.rs"]
mod resources;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ID: &str = "app.pinpix.capture";
