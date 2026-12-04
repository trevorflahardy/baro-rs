//! Board-independent touch input.
//!
//! Each board wraps its touch controller in a type implementing
//! [`TouchInput`]; the touch task only ever sees "a finger is at this point"
//! or "no finger", and turns that into press / drag / release events.

use baro_core::ui::TouchPoint;

/// A touch controller that can be polled for the current contact.
pub trait TouchInput {
    /// Error reported when the controller cannot be read.
    type Error: core::fmt::Debug;

    /// Position of the finger currently on the panel, if any.
    fn poll(&mut self) -> impl Future<Output = Result<Option<TouchPoint>, Self::Error>>;
}
