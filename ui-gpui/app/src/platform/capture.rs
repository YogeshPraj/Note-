//! Capture Screen and Capture Region.
//!
//! A capture is only ever built from the registry command the user ran ([`CaptureRequest::from_command`]), copies one
//! display, keeps the picture in memory and hands it to the application as a [`CaptureOutcome`]. The window steps
//! aside first and returns afterwards (only if it was visible, and without taking focus unless it had it). The work
//! runs on its own thread; the interface polls [`CaptureJob::poll`].
//!
//! Media result API: `CaptureOutcome::Captured(Shot)` carries `x`, `y`, `width`, `height` and opaque RGBA bytes
//! (row-major, top to bottom), and [`encode_png`] turns it into the PNG bytes a new picture tab opens.

mod job;
#[allow(clippy::chunks_exact_to_as_chunks)]
mod png;
mod region;
#[allow(clippy::chunks_exact_to_as_chunks)]
mod shot;

pub(crate) use job::{CaptureJob, CaptureOutcome, CaptureRequest, start};
pub(crate) use png::encode_png;
pub(crate) use region::{Drag, Selection};
pub(crate) use shot::Shot;
