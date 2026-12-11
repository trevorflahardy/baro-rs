/**
 * Single source of truth for the ESP32-S3 GPIO assignment on the main board.
 * It is the same assignment the firmware uses on the Waveshare
 * ESP32-S3-Touch-AMOLED-1.43 (`crates/baro-firmware/src/board/waveshare_amoled_143.rs`),
 * so one firmware pin map serves both boards. Change both together.
 *
 * Avoided on purpose:
 *  - GPIO0, 3, 45, 46: boot strapping pins (GPIO0 is the BOOT button only).
 *  - GPIO35, 36, 37: used internally by the octal PSRAM on the N16R8 module.
 *  - GPIO19, 20: native USB D-/D+.
 */
export const GPIO = {
  BAT_SENSE: 4,
  /** MAX98357A SD_MODE: low = amplifier shut down. */
  AMP_SD: 6,
  /** QMI8658A INT1 (wake-on-motion). */
  IMU_INT: 8,
  I2S_BCLK: 16,
  I2S_LRCLK: 17,
  /** I2S data from the ESP32 into the amplifier's DIN. */
  I2S_DIN: 18,
  USB_DM: 19,
  USB_DP: 20,
  /** microSD on its own SPI bus. */
  SD_CS: 38,
  SD_MOSI: 39,
  SD_MISO: 40,
  SD_SCK: 41,
  I2C_SDA: 47,
  I2C_SCL: 48,
} as const

/**
 * RESERVED for the 1.43" 466x466 QSPI AMOLED and its touch controller.
 *
 * These module pads are left unconnected: the board carries no display
 * connector. Nothing else may use them. They are deliberately not part of
 * `GPIO`, so no net is created for them. The connector is added once a bare
 * panel has been bought and lit on the bench.
 *
 * Confirm on that panel first (details and the candidate panel's datasheet
 * facts are in `sections/Display.tsx`):
 *  - the controller IC is a CO5300;
 *  - FPC pin count and pinout, from the panel's own datasheet;
 *  - the touch controller IC and its INT and RST pins;
 *  - the supply rails, and the polarity of the supply enable.
 *
 * GPIO1 and GPIO2 are not strapping pins. They float (input, no pull) from
 * reset until the firmware claims them, and are driven low for ~60 us at
 * power-up (ESP32-S3 datasheet, table 2-2). The board must therefore pull
 * VCI_EN to the panel supply's off state and TP_RST up (unless the panel
 * already does): see `sections/Display.tsx`.
 */
export const RESERVED_GPIO = {
  /** Touch controller interrupt. */
  TOUCH_INT: 7,
  /** QSPI chip select. */
  LCD_CS: 9,
  /** QSPI clock. */
  LCD_CLK: 10,
  /** QSPI data 0..3. */
  LCD_D0: 11,
  LCD_D1: 12,
  LCD_D2: 13,
  LCD_D3: 14,
  /** Panel reset. */
  LCD_RST: 21,
  /** Panel tearing-effect output. */
  LCD_TE: 42,
  /** Touch controller reset (candidate panel FPC pin 3, TP_RST, expected active low). */
  TOUCH_RST: 1,
  /** Panel supply enable (candidate panel FPC pin 11, VCI_EN, "enable for VBAT"). */
  LCD_VCI_EN: 2,
} as const

export type SignalName = keyof typeof GPIO

/** Maps module pin labels (e.g. "IO47") to nets (e.g. "net.I2C_SDA"). */
export const mcuSignalConnections = Object.fromEntries(
  Object.entries(GPIO).map(([signal, gpio]) => [`IO${gpio}`, `net.${signal}`]),
) as Record<string, string>
