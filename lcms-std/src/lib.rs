//! std layer for `lcms-core`. Module files are stubs owned by later units.
pub mod cgats;
pub mod cli;
pub mod clock;
pub mod io;
pub mod samples;
pub mod threaded;
#[cfg(feature = "threads")]
pub use threaded::{threaded_extensions, RayonScheduler};
