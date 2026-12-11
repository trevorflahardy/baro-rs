import type { ChipProps } from "@tscircuit/props"

const pinLabels = {
  pin1: ["pin1"],
  pin2: ["pin2"],
  pin3: ["pin3"]
} as const

export const M1250RS_02P = (props: ChipProps<typeof pinLabels>) => {
  return (
    <chip
      pinLabels={pinLabels}
      supplierPartNumbers={{
  "jlcpcb": [
    "C481424"
  ]
}}
      manufacturerPartNumber="M1250RS-02P"
      footprint={<footprint insertionDirection="from_bottom">
        <smtpad portHints={["pin3"]} pcbX="3.175mm" pcbY="-1.0999597mm" width="2.0999958mm" height="2.999994mm" shape="rect" />
<smtpad portHints={["pin3"]} pcbX="-3.175mm" pcbY="-1.0999597mm" width="2.0999958mm" height="2.999994mm" shape="rect" />
<smtpad portHints={["pin1"]} pcbX="-0.625094mm" pcbY="1.7999583mm" width="0.7999984mm" height="1.5999968mm" shape="rect" />
<smtpad portHints={["pin2"]} pcbX="0.625094mm" pcbY="1.7999583mm" width="0.7999984mm" height="1.5999968mm" shape="rect" />
<silkscreenpath route={[{"x":1.2561061999999765,"y":1.1499977000000854},{"x":1.3999972000001435,"y":1.1499977000000854}]} />
<silkscreenpath route={[{"x":-2.1499829999999065,"y":0.631177300000104},{"x":-2.1499829999999065,"y":1.1499977000000854},{"x":-1.2561569999998028,"y":1.1499977000000854}]} />
<silkscreenpath route={[{"x":2.1500084000001607,"y":-2.831096699999989},{"x":2.1500084000001607,"y":-3.0499938999998903},{"x":-2.1499829999999065,"y":-3.0499938999998903},{"x":-2.1499829999999065,"y":-2.831096699999989}]} />
<silkscreenpath route={[{"x":1.2561061999999765,"y":1.1499977000000854},{"x":2.1500084000001607,"y":1.1499977000000854},{"x":2.1500084000001607,"y":0.631177300000104}]} />
<silkscreenpath route={[{"x":-1.7900649999999132,"y":2.280069100000105},{"x":-1.7895315999999184,"y":1.690712899999994},{"x":-1.769211599999835,"y":1.690712899999994},{"x":-1.4796515999998974,"y":1.9802729000000454},{"x":-1.7488915999998653,"y":2.249512900000127},{"x":-1.7900649999999132,"y":2.290051300000073}]} />
<silkscreentext text="{NAME}" pcbX="-0.000508mm" pcbY="3.6122503mm" anchorAlignment="center" fontSize="1mm" />
<fabricationnotepath route={[{"x":-1.479651600000011,"y":1.980272900000159},{"x":-1.7895315999999184,"y":2.249512900000127},{"x":-1.7895315999999184,"y":1.690712899999994},{"x":-1.7895315999999184,"y":1.690712899999994},{"x":-1.479651600000011,"y":1.980272900000159}]} strokeWidth="0mm" isFilled hasStroke={false} />
<courtyardoutline outline={[{"x":-4.4749978999999485,"y":2.849956700000007},{"x":4.474997900000062,"y":2.849956700000007},{"x":4.474997900000062,"y":-3.29499009999995},{"x":-4.4749978999999485,"y":-3.29499009999995},{"x":-4.4749978999999485,"y":2.849956700000007}]} />
      </footprint>}
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C481424.obj?uuid=6dcedec613b04279a0f9d6e906fd17f0",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C481424.step?uuid=6dcedec613b04279a0f9d6e906fd17f0",
        pcbRotationOffset: 0,
        modelOriginPosition: { x: -0.6249746000002006, y: 0.9449863999999433, z: 0 },
      }}
      {...props}
    />
  )
}