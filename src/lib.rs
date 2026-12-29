//! PinPix's file formats, image processing and Windows integration.
pub mod canvas;
pub mod diagnostics;
pub mod editor;
pub mod export;
pub mod geometry;
pub mod history;
pub mod instance;
pub mod locale;
pub mod native;
pub mod pin;
pub mod settings;
pub mod snap;
pub mod storage;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ID: &str = "app.pinpix.capture";
