import type { ChipProps } from "@tscircuit/props"

const pinLabels = {
  pin1: ["VDDIO"],
  pin2: ["SCK"],
  pin3: ["VSS3"],
  pin4: ["SDI"],
  pin5: ["SDO"],
  pin6: ["CSB"],
  pin7: ["INT"],
  pin8: ["VSS2"],
  pin9: ["VSS1"],
  pin10: ["VDD"]
} as const

const pinAttributes = {
  pin3: {requiresGround: true},
  pin8: {requiresGround: true},
  pin9: {requiresGround: true},
  pin10: {requiresPower: true}
} as const

export const BMP388 = (props: ChipProps<typeof pinLabels>) => {
  return (
    <chip
      pinLabels={pinLabels}
      pinAttributes={pinAttributes}
      supplierPartNumbers={{
  "jlcpcb": [
    "C779278"
  ]
}}
      manufacturerPartNumber="BMP388"
      footprint={<footprint>
        <smtpad portHints={["pin10"]} pcbX="0.869188mm" pcbY="0.499872mm" width="0.499999mm" height="0.2999994mm" shape="rect" />
<smtpad portHints={["pin9"]} pcbX="0.869188mm" pcbY="0mm" width="0.499999mm" height="0.2999994mm" shape="rect" />
<smtpad portHints={["pin8"]} pcbX="0.869188mm" pcbY="-0.500126mm" width="0.499999mm" height="0.2999994mm" shape="rect" />
<smtpad portHints={["pin7"]} pcbX="0.249936mm" pcbY="-0.87122mm" width="0.2999994mm" height="0.499999mm" shape="rect" />
<smtpad portHints={["pin6"]} pcbX="-0.249936mm" pcbY="-0.87122mm" width="0.2999994mm" height="0.499999mm" shape="rect" />
<smtpad portHints={["pin5"]} pcbX="-0.869188mm" pcbY="-0.500126mm" width="0.499999mm" height="0.2999994mm" shape="rect" />
<smtpad portHints={["pin4"]} pcbX="-0.869188mm" pcbY="0mm" width="0.499999mm" height="0.2999994mm" shape="rect" />
<smtpad portHints={["pin3"]} pcbX="-0.869188mm" pcbY="0.499872mm" width="0.499999mm" height="0.2999994mm" shape="rect" />
<smtpad portHints={["pin2"]} pcbX="-0.249936mm" pcbY="0.87122mm" width="0.2999994mm" height="0.499999mm" shape="rect" />
<smtpad portHints={["pin1"]} pcbX="0.249936mm" pcbY="0.87122mm" width="0.2999994mm" height="0.499999mm" shape="rect" />
<silkscreenpath route={[{"x":-0.63116459999992,"y":-1.0160253999999895},{"x":-1.0159746000000496,"y":-1.0160253999999895}]} />
<silkscreenpath route={[{"x":1.0160253999999895,"y":-0.8811768000000484},{"x":1.0160253999999895,"y":-1.0160253999999895},{"x":0.6311646000001474,"y":-1.0160253999999895}]} />
<silkscreenpath route={[{"x":0.6311646000001474,"y":1.0159746000000496},{"x":1.0160253999999895,"y":1.0159746000000496},{"x":1.0160253999999895,"y":0.8811259999998811}]} />
<silkscreenpath route={[{"x":-1.0159746000000496,"y":0.8811005999999679},{"x":-1.0159746000000496,"y":1.0159746000000496},{"x":-0.63116459999992,"y":1.0159746000000496}]} />
<silkscreenpath route={[{"x":-1.0159746000000496,"y":-1.0160253999999895},{"x":-1.0159746000000496,"y":-0.8812022000000752}]} />
<silkscreencircle pcbX="0.329692mm" pcbY="0.358902mm" radius="0.056642mm" />
<silkscreentext text="{NAME}" pcbX="-0.006604mm" pcbY="2.124458mm" anchorAlignment="center" fontSize="1mm" />
<fabricationnotepath route={[{"x":0.6550913999999466,"y":0.9951973999999382},{"x":0.9997947999999042,"y":0.7202931999999009},{"x":1.0006837999999334,"y":0.9968992000000299},{"x":0.6550913999999466,"y":0.9951973999999382}]} strokeWidth="0mm" isFilled hasStroke={false} />
<courtyardoutline outline={[{"x":-1.3691874999999527,"y":1.3712194999999383},{"x":1.369187499999839,"y":1.3712194999999383},{"x":1.369187499999839,"y":-1.3712194999999383},{"x":-1.3691874999999527,"y":-1.3712194999999383},{"x":-1.3691874999999527,"y":1.3712194999999383}]} />
      </footprint>}
      cadModel={{
        objUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C779278.obj?uuid=187f2a4b02d74931ae3e2b390d8c31ed",
        stepUrl: "https://modelcdn.tscircuit.com/easyeda_models/assets/C779278.step?uuid=187f2a4b02d74931ae3e2b390d8c31ed",
        pcbRotationOffset: 0,
        modelOriginPosition: { x: 0, y: 0, z: -0.01 },
      }}
      {...props}
    />
  )
}