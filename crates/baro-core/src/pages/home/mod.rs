//! Home screens.
//!
//! - **Face** (`face.rs`): every reading at once, as round complications
//!   around a verdict. This is the home page.
//! - **Dial** (`dial.rs`): one sensor, with a gauge ring that follows the
//!   bezel. Opened from the face; swipe to move between sensors.

mod complication;
pub mod dial;
pub mod face;
mod face_layout;
mod gauge;
mod verdict;

pub use dial::DialPage;
pub use face::FacePage;
