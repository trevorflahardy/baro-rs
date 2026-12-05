/**
 * PCB placement, in millimetres from the board centre (+x right, +y up).
 * Zones: antenna top-centre, sensors left (away from regulator and charger heat),
 * power and connectors along the bottom, IMU below the module's left edge, microSD on the right edge.
 */
type Placement = { pcbX: number; pcbY: number; pcbRotation?: number }

export const BOARD_WIDTH_MM = 70
export const BOARD_HEIGHT_MM = 55

/** Board cutout under the module PCB antenna (top strip of the ESP32-S3-WROOM-1). */
export const ANTENNA_CUTOUT = { pcbX: 0, pcbY: 24.05, width: 20, height: 6.9 } as const

export const P = {
  // MCU
  U1: { pcbX: 0, pcbY: 10.6 },
  C6: { pcbX: -14.2, pcbY: 19.5 },
  C7: { pcbX: -11.5, pcbY: 19.5 },
  R8: { pcbX: -11.5, pcbY: 16.5 },
  C8: { pcbX: -13.5, pcbY: 16.5 },
  SW1: { pcbX: -15, pcbY: 24 },
  SW2: { pcbX: 17, pcbY: 24 },
  R9: { pcbX: 12, pcbY: 3.5, pcbRotation: 180 },
  J3: { pcbX: 14, pcbY: 13, pcbRotation: 90 },
  // Sensors
  U5: { pcbX: -31, pcbY: 22 },
  C9: { pcbX: -31, pcbY: 19.5 },
  U8: { pcbX: -26, pcbY: 22 },
  C14: { pcbX: -26, pcbY: 19.5 },
  U7: { pcbX: -21, pcbY: 22 },
  C12: { pcbX: -21, pcbY: 19.5, pcbRotation: 180 },
  R12: { pcbX: -20, pcbY: 17 },
  C13: { pcbX: -23, pcbY: 17, pcbRotation: 180 },
  U6: { pcbX: -27, pcbY: 8 },
  C10: { pcbX: -19.5, pcbY: 10 },
  C11: { pcbX: -19.5, pcbY: 6.5 },
  R10: { pcbX: -14, pcbY: 6 },
  R11: { pcbX: -14, pcbY: 3 },
  U9: { pcbX: -24, pcbY: -6.2 },
  C15: { pcbX: -17, pcbY: -6.2, pcbRotation: 180 },
  BT1: { pcbX: -24.6, pcbY: -18.3 },
  // Motion
  U10: { pcbX: -10, pcbY: -4 },
  C17: { pcbX: -10, pcbY: -1, pcbRotation: 180 },
  C18: { pcbX: -10, pcbY: -7 },
  // Voice
  U11: { pcbX: -7, pcbY: -18, pcbRotation: 180 },
  C19: { pcbX: -11.5, pcbY: -17 },
  C20: { pcbX: -11.5, pcbY: -19 },
  R14: { pcbX: -3, pcbY: -19.5 },
  J4: { pcbX: -6, pcbY: -23.9 },
  // Storage
  J5: { pcbX: 25.2, pcbY: 0, pcbRotation: 90 },
  C16: { pcbX: 16.8, pcbY: -3 },
  R13: { pcbX: 16.8, pcbY: 0.5 },
  // Power
  J1: { pcbX: 13.5, pcbY: -21.9 },
  R1: { pcbX: 11.74, pcbY: -18.4, pcbRotation: 180 },
  R2: { pcbX: 15.76, pcbY: -18.4 },
  U2: { pcbX: 13.5, pcbY: -15.5 },
  C1: { pcbX: 17, pcbY: -14.5 },
  U3: { pcbX: 22, pcbY: -14 },
  C2: { pcbX: 26.5, pcbY: -15 },
  R3: { pcbX: 22, pcbY: -10.5 },
  R4: { pcbX: 16, pcbY: -11, pcbRotation: 180 },
  D2: { pcbX: 12.5, pcbY: -11 },
  J2: { pcbX: 26.5, pcbY: -25.0, pcbRotation: 180 },
  D1: { pcbX: 6, pcbY: -14.5 },
  Q1: { pcbX: 6, pcbY: -10.5 },
  R5: { pcbX: 9.5, pcbY: -13 },
  U4: { pcbX: 0, pcbY: -12 },
  C3: { pcbX: 3, pcbY: -17.5, pcbRotation: 180 },
  C4: { pcbX: -4, pcbY: -12 },
  R6: { pcbX: 30.5, pcbY: -14.5 },
  R7: { pcbX: 30.5, pcbY: -11.5 },
  C5: { pcbX: 33.2, pcbY: -14.5, pcbRotation: 90 },
} as const satisfies Record<string, Placement>
