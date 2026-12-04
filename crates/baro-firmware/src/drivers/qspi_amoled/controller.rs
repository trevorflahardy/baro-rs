//! The two controller ICs fitted to Waveshare's 1.43" AMOLED panel.
//!
//! Which one a board carries depends on its production lot. Both speak the
//! same QSPI framing and command set; they differ in the vendor init sequence,
//! a 6 px column offset, and the CO5300's rule that address windows start on
//! an even pixel and span an even number of pixels.
//!
//! Init sequences and the offset are copied from Waveshare's
//! `examples/esp-idf/07_LVGL_Test/main/example_qspi_with_ram.c` (identical
//! tables in `examples/arduino/examples/07_LVGL_Test/lcd_bsp.c`) in
//! waveshareteam/ESP32-S3-Touch-AMOLED-1.43.

use super::commands::{
    DISPON, SETTSL, SLPOUT, SPIMODECTL, TEARON, WCTRLD1, WDBRIGHTNESSVALHBM, WDBRIGHTNESSVALNOR,
};

/// Value Waveshare's `read_lcd_id()` gets back from [`RDID1`](super::commands::RDID1)
/// on an SH8601; any other value is treated as a CO5300.
const SH8601_ID1: u8 = 0x86;

/// Columns the CO5300's RAM is shifted by relative to the glass
/// (`area->x1 + 0x06` in Waveshare's flush callback).
const CO5300_COLUMN_OFFSET_PX: u16 = 6;

/// Window granularity the CO5300 requires (Waveshare's LVGL rounder).
const CO5300_WINDOW_ALIGNMENT_PX: u16 = 2;

/// Any start / size is accepted by the SH8601.
const SH8601_WINDOW_ALIGNMENT_PX: u16 = 1;

/// One register write of an init sequence, followed by a settle delay.
#[derive(Debug, Clone, Copy)]
pub struct InitStep {
    pub command: u8,
    pub params: &'static [u8],
    pub delay_ms: u64,
}

const fn step(command: u8, params: &'static [u8], delay_ms: u64) -> InitStep {
    InitStep {
        command,
        params,
        delay_ms,
    }
}

/// `sh8601_lcd_init_cmds` from Waveshare's example. Brightness is held at
/// zero until the panel is on, then raised; the driver applies the caller's
/// level afterwards.
const SH8601_INIT: &[InitStep] = &[
    step(SLPOUT, &[], 120),
    step(SETTSL, &[0x01, 0xD1], 0),
    step(TEARON, &[0x00], 0),
    step(WCTRLD1, &[0x20], 10),
    step(WDBRIGHTNESSVALNOR, &[0x00], 10),
    step(DISPON, &[], 10),
    step(WDBRIGHTNESSVALNOR, &[0xFF], 0),
];

/// `co5300_lcd_init_cmds` from Waveshare's example.
const CO5300_INIT: &[InitStep] = &[
    step(SLPOUT, &[], 80),
    step(SPIMODECTL, &[0x80], 0),
    step(WCTRLD1, &[0x20], 1),
    step(WDBRIGHTNESSVALHBM, &[0xFF], 1),
    step(WDBRIGHTNESSVALNOR, &[0x00], 1),
    step(DISPON, &[], 10),
    step(WDBRIGHTNESSVALNOR, &[0xFF], 0),
];

/// AMOLED controller IC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelController {
    Sh8601,
    Co5300,
}

impl PanelController {
    /// Classify the panel from its ID1 register, exactly as Waveshare's
    /// example does: 0x86 is an SH8601, anything else a CO5300.
    pub const fn from_id1(id1: u8) -> Self {
        if id1 == SH8601_ID1 {
            Self::Sh8601
        } else {
            Self::Co5300
        }
    }

    /// Vendor register writes that follow the pixel-format setup.
    pub const fn init_sequence(self) -> &'static [InitStep] {
        match self {
            Self::Sh8601 => SH8601_INIT,
            Self::Co5300 => CO5300_INIT,
        }
    }

    /// Offset added to every column address.
    pub const fn column_offset_px(self) -> u16 {
        match self {
            Self::Sh8601 => 0,
            Self::Co5300 => CO5300_COLUMN_OFFSET_PX,
        }
    }

    /// Granularity window starts and sizes must respect.
    pub const fn window_alignment_px(self) -> u16 {
        match self {
            Self::Sh8601 => SH8601_WINDOW_ALIGNMENT_PX,
            Self::Co5300 => CO5300_WINDOW_ALIGNMENT_PX,
        }
    }
}

/// How the board decides which controller it drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerChoice {
    /// Read ID1 after reset and classify it (Waveshare's own approach).
    Detect,
    /// Skip detection; use when the ID read proves unreliable on a lot.
    Fixed(PanelController),
}
