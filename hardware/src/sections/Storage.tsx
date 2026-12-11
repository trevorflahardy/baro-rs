import { TF_01A } from "../../imports/TF_01A"
import { PASSIVES } from "../passives"
import { P } from "../placement"

/** microSD socket in SPI mode, on its own SPI bus. */
export const Storage = () => (
  <>
    <TF_01A
      name="J5" {...P.J5}
      connections={{
        VDD: "net.V3V3",
        VSS: "net.GND",
        GND1: "net.GND",
        GND2: "net.GND",
        GND3: "net.GND",
        GND4: "net.GND",
        CLK_SCLK: "net.SD_SCK",
        CMD_DI: "net.SD_MOSI",
        DAT0_D0: "net.SD_MISO",
        CDDAT3_CS: "net.SD_CS",
      }}
    />
    <capacitor name="C16" {...P.C16} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />
    <resistor name="R13" {...P.R13} resistance="10k" footprint="0402" supplierPartNumbers={PASSIVES.R_10K_0402} connections={{ pin1: "net.V3V3", pin2: "net.SD_CS" }} />
  </>
)
