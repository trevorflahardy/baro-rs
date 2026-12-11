/**
 * PCB placement, in millimetres from the board centre (+x right, +y up).
 * Every part sits on the side of the module where its pins are, so no bus crosses another:
 * - top-left: power path, regulator, reset switch, module decoupling, battery divider at IO4;
 * - left: speaker amplifier beside the I2S pins, charger and speaker connector on the left edge;
 * - bottom-left: USB-C under the USB pins, battery connector on the left edge;
 * - bottom-centre and bottom-right: the I2C bus from IO47/IO48 through the IMU and the sensors
 *   to the RTC and its coin cell, away from regulator and charger heat;
 * - right: BOOT switch, UART header, microSD on the right edge beside the SPI pins.
 *
 * Spacing rule: a part moved 1 mm in any direction still clears its neighbours and the outline.
 * The parts mounted on an edge (U1 antenna, J1, J2, J4, J5) and BT1 are the exceptions.
 */
type Placement = { pcbX: number; pcbY: number; pcbRotation?: number }

export const BOARD_WIDTH_MM = 74
export const BOARD_HEIGHT_MM = 55

/** Board cutout under the module PCB antenna (top strip of the ESP32-S3-WROOM-1). */
export const ANTENNA_CUTOUT = { pcbX: 0, pcbY: 24.05, width: 20, height: 6.9 } as const

/** Width of the keep-out strips beside the cutout: no trace or via this close to its left and right sides. */
export const ANTENNA_SIDE_KEEPOUT_MM = 0.8

const SIDE_STRIP_X_MM = (ANTENNA_CUTOUT.width + ANTENNA_SIDE_KEEPOUT_MM) / 2
const SIDE_STRIP = {
  pcbY: ANTENNA_CUTOUT.pcbY - ANTENNA_SIDE_KEEPOUT_MM / 2,
  width: ANTENNA_SIDE_KEEPOUT_MM,
  height: ANTENNA_CUTOUT.height + ANTENNA_SIDE_KEEPOUT_MM,
} as const

/**
 * Keep-out strips beside the antenna cutout, on both layers: the router otherwise drops a via closer to
 * the cutout's lower corners than the board-edge clearance allows. Each runs from the board's top edge to
 * below the corner. Under the cutout there is none: the module's courtyard and its top pads fill that side.
 */
export const ANTENNA_KEEPOUT_LEFT = { pcbX: ANTENNA_CUTOUT.pcbX - SIDE_STRIP_X_MM, ...SIDE_STRIP } as const
export const ANTENNA_KEEPOUT_RIGHT = { pcbX: ANTENNA_CUTOUT.pcbX + SIDE_STRIP_X_MM, ...SIDE_STRIP } as const

export const P = {
  // MCU
  U1: { pcbX: 0, pcbY: 10.6 },
  C6: { pcbX: -12.9, pcbY: 22.9, pcbRotation: 180 },
  C7: { pcbX: -12.3, pcbY: 20.0, pcbRotation: 90 },
  R8: { pcbX: -11.8, pcbY: 16.9, pcbRotation: 270 },
  C8: { pcbX: -14.4, pcbY: 17.2, pcbRotation: 90 },
  SW1: { pcbX: -22, pcbY: 16.5, pcbRotation: 180 },
  SW2: { pcbX: 17.3, pcbY: 2.2 },
  R9: { pcbX: 11.83, pcbY: 5.6 },
  J3: { pcbX: 13.5, pcbY: 17, pcbRotation: 270 },
  // Sensors
  U5: { pcbX: 7, pcbY: -22.5 },
  C9: { pcbX: 10.3, pcbY: -22.8 },
  U8: { pcbX: -2, pcbY: -22.5, pcbRotation: 270 },
  C14: { pcbX: -2, pcbY: -25.5, pcbRotation: 180 },
  U7: { pcbX: -3.5, pcbY: -16 },
  C12: { pcbX: -4.9, pcbY: -13.25, pcbRotation: 180 },
  R12: { pcbX: 0.55, pcbY: -13.6 },
  C13: { pcbX: 0.55, pcbY: -16 },
  U6: { pcbX: 8, pcbY: -13, pcbRotation: 180 },
  C10: { pcbX: 10.4, pcbY: -6.0 },
  C11: { pcbX: 10.4, pcbY: -20.25 },
  R10: { pcbX: 3.3, pcbY: -1.25, pcbRotation: 90 },
  R11: { pcbX: 6.9, pcbY: -1.25, pcbRotation: 90 },
  U9: { pcbX: 28.5, pcbY: -6 },
  C15: { pcbX: 20.5, pcbY: -10.8, pcbRotation: 180 },
  BT1: { pcbX: 25.2, pcbY: -20.3 },
  // Motion
  U10: { pcbX: -3, pcbY: -5.5 },
  C17: { pcbX: -6.5, pcbY: -5.5, pcbRotation: 90 },
  C18: { pcbX: 0.5, pcbY: -5.5, pcbRotation: 90 },
  // Voice
  U11: { pcbX: -19.5, pcbY: 8, pcbRotation: 180 },
  C19: { pcbX: -24.3, pcbY: 9.75, pcbRotation: 180 },
  C20: { pcbX: -23.8, pcbY: 7.05, pcbRotation: 180 },
  R14: { pcbX: -12.5, pcbY: 11.0 },
  J4: { pcbX: -33.6, pcbY: -0.8, pcbRotation: 270 }, // mouth faces the left edge, see Voice.tsx
  // Storage
  J5: { pcbX: 27.2, pcbY: 15, pcbRotation: 90 },
  C16: { pcbX: 17.8, pcbY: 19.7 },
  R13: { pcbX: 17.8, pcbY: 17.4 },
  // Power
  J1: { pcbX: -12, pcbY: -21.9 },
  R1: { pcbX: -13.76, pcbY: -17.4, pcbRotation: 180 },
  R2: { pcbX: -9.74, pcbY: -17.4 },
  U2: { pcbX: -12, pcbY: -13.9 },
  C1: { pcbX: -16.3, pcbY: -12.9 },
  U3: { pcbX: -29.5, pcbY: 10 },
  C2: { pcbX: -28.6, pcbY: 6.0, pcbRotation: 180 },
  R3: { pcbX: -33.8, pcbY: 11.2, pcbRotation: 180 },
  R4: { pcbX: -33.8, pcbY: 6.4, pcbRotation: 180 },
  D2: { pcbX: -33.8, pcbY: 8.9, pcbRotation: 180 },
  J2: { pcbX: -34.5, pcbY: -12, pcbRotation: 90 },
  D1: { pcbX: -31.4, pcbY: 24.4 },
  Q1: { pcbX: -31.4, pcbY: 20.4 },
  R5: { pcbX: -17.5, pcbY: -16.5 },
  U4: { pcbX: -21.6, pcbY: 23.3, pcbRotation: 180 },
  C3: { pcbX: -26.0, pcbY: 24.4, pcbRotation: 180 },
  C4: { pcbX: -17.1, pcbY: 23.6 },
  R6: { pcbX: -16.8, pcbY: 13.4 },
  R7: { pcbX: -11.5, pcbY: 13.6, pcbRotation: 270 },
  C5: { pcbX: -13.6, pcbY: 13.6, pcbRotation: 270 },
} as const satisfies Record<string, Placement>
