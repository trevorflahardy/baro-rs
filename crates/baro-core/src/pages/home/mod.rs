//! Home page variants
//!
//! Three home page implementations for different use cases:
//!
//! - **Outdoor** (`outdoor.rs`): status-first dashboard with a headline and
//!   sensor rows sorted worst first.
//!
//! - **Grid** (`grid.rs`): 2x2 cards, each with a reading and a sparkline;
//!   touching a card opens that sensor's trend page.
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
