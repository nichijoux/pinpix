//! PinPix's file formats, image processing and Windows integration.
pub mod diagnostics;
pub mod instance;
pub mod locale;
pub mod settings;
pub mod storage;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ID: &str = "app.pinpix.capture";
