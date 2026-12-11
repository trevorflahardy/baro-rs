import type { ChipProps } from "@tscircuit/props"

const pinLabels = {
  pin1: ["pin1"],
  pin2: ["pin2"],
  pin3: ["pin3"],
  pin4: ["pin4"]
} as const

const pinAttributes = {
  pin1: {isPassive: true},
  pin2: {isPassive: true}
} satisfies NonNullable<ChipProps["pinAttributes"]>

/**
 * The pads are those of the generic footprint this import used to name
 * (`fpc2_p2mm_pw1mm_pl3.8mm_mpx6.7mm_mpy5.85mm_mpw1.5mm_mpl3.4mm`), written out so
 * the footprint can carry its insertion direction. The signal pads (pin1, pin2) sit
 * under the contact tails at the back of the housing; the reinforcement tabs (pin3,
 * pin4) sit at the front beside the mouth, so the plug enters from -y.
 * The silkscreen + is beside pin1 and the - beside pin2. The - is drawn along y so
 * that it reads as a minus on the board with the part turned 90 or 270 degrees, as J2 is.
 */
export const S2B_PH_SM4_TB_LF__SN_ = (props: ChipProps<typeof pinLabels>) => {
  return (
    <chip
      pinLabels={pinLabels}
      pinAttributes={pinAttributes}
      supplierPartNumbers={{
  "jlcpcb": [
    "C295747"
  ]
}}
      manufacturerPartNumber="S2B-PH-SM4-TB(LF)(SN)"
      footprint={<footprint insertionDirection="from_bottom">
        <smtpad portHints={["pin1"]} pcbX="-1mm" pcbY="0mm" width="1mm" height="3.8mm" shape="rect" />
<smtpad portHints={["pin2"]} pcbX="1mm" pcbY="0mm" width="1mm" height="3.8mm" shape="rect" />
<smtpad portHints={["pin3"]} pcbX="3.35mm" pcbY="-5.85mm" width="1.5mm" height="3.4mm" shape="rect" />
<smtpad portHints={["pin4"]} pcbX="-3.35mm" pcbY="-5.85mm" width="1.5mm" height="3.4mm" shape="rect" />
<silkscreenpath route={[{"x":-4,"y":-3.7},{"x":-4,"y":1}]} />
<silkscreenpath route={[{"x":4,"y":-3.7},{"x":4,"y":1}]} />
<silkscreenpath route={[{"x":-1.45,"y":3},{"x":-0.55,"y":3}]} />
<silkscreenpath route={[{"x":-1,"y":2.55},{"x":-1,"y":3.45}]} />
<silkscreenpath route={[{"x":1,"y":2.55},{"x":1,"y":3.45}]} />
<silkscreentext text="{NAME}" pcbX="0mm" pcbY="4.6mm" anchorAlignment="center" fontSize="1mm" />
<courtyardoutline outline={[{"x":-4.35,"y":-7.8},{"x":4.35,"y":-7.8},{"x":4.35,"y":3.75},{"x":-4.35,"y":3.75},{"x":-4.35,"y":-7.8}]} />
      </footprint>}
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C295747.obj?uuid=e009435048914ef2b30a218c3065ed28",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C295747.step?uuid=e009435048914ef2b30a218c3065ed28",
        pcbRotationOffset: 0,
        modelOriginPosition: { x: -0.9999872999999297, y: 2.8499996000001833, z: 0 },
      }}
      {...props}
    />
  )
}
