//! Small device drivers that have no suitable async crate.

// Only the rev A board fits a CST816S; the CoreS3 prototype has its own
// touch controller.
#[cfg(not(feature = "board-cores3"))]
pub mod cst816s;
