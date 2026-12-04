//! Home page variants
//!
//! Three home page implementations for different use cases:
//!
//! - **Outdoor** (`outdoor.rs`): Compact status-first dashboard with a quality
//!   banner and priority-sorted sensor rows. Designed for backpack glanceability
//!   on the trail.
//!
//! - **Grid** (`grid.rs`): 2×2 mini-graph grid with auto-cycling through
//!   full-page trend views. Designed for stationary indoor use where the
//!   device sits on a shelf and cycles through data automatically.
//!
//! - **Dial** (`dial.rs`): One sensor at a time with a bezel-following gauge.
//!   Used on compact and round displays, where a dashboard does not fit.

pub mod dial;
pub mod grid;
pub mod outdoor;
mod status_icon;

pub use dial::DialPage;
pub use grid::HomeGridPage;
pub use outdoor::HomePage;
