/**
 * Single source of truth for the ESP32-S3 GPIO assignment on the rev A board.
 * Firmware pin constants must match this table.
 *
 * Avoided on purpose:
 *  - GPIO0, 3, 45, 46: boot strapping pins (GPIO0 is the BOOT button only).
 *  - GPIO35, 36, 37: used internally by the octal PSRAM on the N16R8 module.
 *  - GPIO19, 20: native USB D-/D+.
 */
export const GPIO = {
  BAT_SENSE: 4,
  TOUCH_INT: 2,
  TOUCH_RST: 1,
  I2C_SDA: 8,
  I2C_SCL: 9,
  LCD_CS: 10,
  SPI_MOSI: 11,
  SPI_SCK: 12,
  SPI_MISO: 13,
  SD_CS: 14,
  LCD_DC: 15,
  LCD_RST: 16,
  LCD_BL: 17,
  USB_DM: 19,
  USB_DP: 20,
} as const

export type SignalName = keyof typeof GPIO

/** Maps module pin labels (e.g. "IO8") to nets (e.g. "net.I2C_SDA"). */
export const mcuSignalConnections = Object.fromEntries(
  Object.entries(GPIO).map(([signal, gpio]) => [`IO${gpio}`, `net.${signal}`]),
) as Record<string, string>
