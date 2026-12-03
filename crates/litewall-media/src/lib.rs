//! Native Media Foundation / Direct3D 11 playback with hardware-native NV12
//! zero-copy presentation, bounded BGRA/GIF/image fallback, and WASAPI audio.

pub mod audio;
pub mod capability;
pub mod d3d;
pub mod session;

pub use d3d::{configure_reader, AdapterDomain, VideoFormat, VideoPresenter};
pub use session::{
    Binding, Counters, VideoSession, VIDEO_FAILED_MESSAGE, VIDEO_READY_MESSAGE,
    VIDEO_RETIRED_MESSAGE, VIDEO_WAITING_MESSAGE,
};
