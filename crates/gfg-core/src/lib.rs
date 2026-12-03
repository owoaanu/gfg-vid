pub mod assets;
pub mod audio;
pub mod config;
pub mod gemini;
pub mod media;
pub mod models;
pub mod packager;
pub mod paths;
pub mod render;
pub mod shorts;
pub mod state;
pub mod timeline;
pub mod transcribe;
pub mod vtt;

pub use models::*;
pub use vtt::NormalizedCue;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
