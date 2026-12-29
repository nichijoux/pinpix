//! Screen recording, shared lossless frame storage and streaming exports.
mod clip;
pub use clip::{CACHE_BYTES, Cache, Clip, DISK_RESERVE, Reader};

mod inputs;
mod recorder;
pub use inputs::Input;
pub use recorder::{Options, Outcome, Recorder, Source, Status};

mod animation;
mod mp4;
pub use animation::Format;
pub(crate) use animation::webp::still;
