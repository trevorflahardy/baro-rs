//! Tells a debug probe where the frame on the panel is stored.
//!
//! `scripts/device_shot.py` (`make device-shot`) looks up [`BARO_FRAME_DUMP`]
//! in the firmware ELF, reads its three words from the running device, then
//! reads the pixels they describe and writes a PNG. Nothing here costs
//! anything at run time beyond three stores at boot.

use baro_core::framebuffer::FrameLocation;
use portable_atomic::{AtomicU32, Ordering};

/// Address, width and height of the shown frame; all zero until published.
///
/// The name and the word order are read by `scripts/device_shot.py`.
#[used]
#[unsafe(no_mangle)]
static BARO_FRAME_DUMP: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];

/// Publish where the display manager keeps the frame the panel shows.
pub fn publish(location: FrameLocation) {
    let [address, width_px, height_px] = &BARO_FRAME_DUMP;
    // Addresses are 32 bits wide on this chip.
    address.store(location.address as u32, Ordering::SeqCst);
    width_px.store(location.width_px, Ordering::SeqCst);
    height_px.store(location.height_px, Ordering::SeqCst);
}
