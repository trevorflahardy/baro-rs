import type { ChipProps } from "@tscircuit/props"

const pinLabels = {
  pin1: ["VCC"],
  pin2: ["ADDR"],
  pin3: ["GND"],
  pin4: ["SDA"],
  pin5: ["DVI"],
  pin6: ["SCL"],
  pin7: ["EP"]
} as const

const pinAttributes = {
  pin1: {requiresPower: true, mustBeConnected: true, shouldHaveDecouplingCapacitor: true},
  pin3: {requiresGround: true, mustBeConnected: true},
  pin2: {isInput: true},
  pin4: {isInput: true, isOutput: true, isBidirectional: true, capabilities: ["i2c_sda"], canUseOpenDrain: true},
  pin5: {isInput: true, requiresPower: true, mustBeConnected: true},
  pin6: {isInput: true, capabilities: ["i2c_scl"]}
} satisfies NonNullable<ChipProps["pinAttributes"]>

const footprinterPinLabels = {
  ...pinLabels,
  "pin7": [...pinLabels["pin7"], "thermalpad"],
} as const

export const BH1750FVI_TR = (props: ChipProps<typeof pinLabels>) => {
  return (
    <chip
      pinLabels={footprinterPinLabels}
      pinAttributes={pinAttributes}
      supplierPartNumbers={{
  "jlcpcb": [
    "C78960"
  ]
}}
      manufacturerPartNumber="BH1750FVI-TR"
      footprint="dfn6_thermalpad1.5mmx1.2mm_p0.5mm_w3.36mm_pw0.28mm_pl0.51mm"
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C78960.obj?uuid=e21d3a486dbd42a8aaf26eddc53ed2bf",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C78960.step?uuid=e21d3a486dbd42a8aaf26eddc53ed2bf",
        pcbRotationOffset: 0,
        modelOriginPosition: { x: 0, y: -0.00012700000002041634, z: 0 },
      }}
      {...props}
    />
  )
}