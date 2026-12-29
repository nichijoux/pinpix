//! Screen recording, shared lossless frame storage and streaming exports.
mod clip;
pub use clip::{CACHE_BYTES, Cache, Clip, DISK_RESERVE, Reader};
