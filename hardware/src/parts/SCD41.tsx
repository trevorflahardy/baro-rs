import type { ChipProps } from "tscircuit"

/**
 * Sensirion SCD41 CO2 sensor (LGA-20 + exposed pad).
 * Pin map taken from the KiCad symbol SCD40-D-R2 / Sensirion datasheet:
 * all pins not named below are "do not connect".
 */
const pinLabels = {
  pin6: ["GND1"],
  pin7: ["VDD"],
  pin9: ["SCL"],
  pin10: ["SDA"],
  pin19: ["VDDH"],
  pin20: ["GND2"],
  pin21: ["EP"],
} as const

const pinAttributes = {
  VDD: { requiresPower: true, mustBeConnected: true },
  VDDH: { requiresPower: true, mustBeConnected: true },
  GND1: { requiresGround: true, mustBeConnected: true },
  GND2: { requiresGround: true, mustBeConnected: true },
  EP: { requiresGround: true, mustBeConnected: true },
} as const

export const SCD41 = (props: ChipProps<typeof pinLabels>) => (
  <chip
    pinLabels={pinLabels}
    pinAttributes={pinAttributes}
    manufacturerPartNumber="SCD41-D-R2"
    supplierPartNumbers={{ jlcpcb: ["C3659294"] }}
    footprint="kicad:Sensor/Sensirion_SCD4x-1EP_10.1x10.1mm_P1.25mm_EP4.8x4.8mm"
    schPinArrangement={{
      leftSide: ["SDA", "SCL"],
      rightSide: ["VDD", "VDDH", "GND1", "GND2", "EP"],
    }}
    {...props}
  />
)
