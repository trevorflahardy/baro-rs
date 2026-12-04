//! Command set shared by the SH8601 and CO5300 AMOLED controllers.
//!
//! Command names and values follow Arduino_GFX `src/display/Arduino_CO5300.h`
//! and `Arduino_SH8601.h` (moononournation/Arduino_GFX); the QSPI framing
//! opcodes follow Waveshare's `esp_lcd_sh8601.c` from the
//! ESP32-S3-Touch-AMOLED-1.43 examples (`examples/arduino/examples/07_LVGL_Test`).

/// QSPI frame opcode: write a register, parameters on one data line.
pub(super) const OPCODE_WRITE_COMMAND: u8 = 0x02;

/// QSPI frame opcode: read a register, data returned on one data line.
pub(super) const OPCODE_READ_COMMAND: u8 = 0x03;

/// QSPI frame opcode: write pixel data on all four data lines.
pub(super) const OPCODE_WRITE_PIXELS: u8 = 0x32;

/// The register is sent as the middle byte of the 24-bit address phase
/// (`0x00 RR 00`), so it is shifted left by one byte.
pub(super) const REGISTER_ADDRESS_SHIFT_BITS: u32 = 8;

/// Sleep out.
pub(super) const SLPOUT: u8 = 0x11;
/// Display on.
pub(super) const DISPON: u8 = 0x29;
/// Column address set.
pub(super) const CASET: u8 = 0x2A;
/// Page (row) address set.
pub(super) const PASET: u8 = 0x2B;
/// Memory write start.
pub(super) const RAMWR: u8 = 0x2C;
/// Tearing effect line on.
pub(super) const TEARON: u8 = 0x35;
/// Memory data access control (scan direction, colour order).
pub(super) const MADCTL: u8 = 0x36;
/// Interface pixel format.
pub(super) const PIXFMT: u8 = 0x3A;
/// Tearing effect scan line.
pub(super) const SETTSL: u8 = 0x44;
/// Display brightness in normal mode, 0x00 (off) to 0xFF (full).
pub(super) const WDBRIGHTNESSVALNOR: u8 = 0x51;
/// Display control 1 (brightness control block on/off).
pub(super) const WCTRLD1: u8 = 0x53;
/// Display brightness in high-brightness mode.
pub(super) const WDBRIGHTNESSVALHBM: u8 = 0x63;
/// SPI mode control.
pub(super) const SPIMODECTL: u8 = 0xC4;
/// Read ID1; Waveshare tells the two controllers apart with it.
pub(super) const RDID1: u8 = 0xDA;

/// MADCTL value: default scan direction, RGB colour order.
pub(super) const MADCTL_RGB: u8 = 0x00;

/// PIXFMT value: 16 bits per pixel (RGB565), as `esp_lcd_sh8601.c` sends it.
pub(super) const PIXFMT_RGB565: u8 = 0x55;
