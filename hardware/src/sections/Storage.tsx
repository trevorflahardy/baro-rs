import { TF_01A } from "../../imports/TF_01A"
import { P } from "../placement"

/** microSD socket in SPI mode, sharing the display SPI bus with its own chip select. */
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
        CLK_SCLK: "net.SPI_SCK",
        CMD_DI: "net.SPI_MOSI",
        DAT0_D0: "net.SPI_MISO",
        CDDAT3_CS: "net.SD_CS",
      }}
    />
    <capacitor name="C16" {...P.C16} capacitance="100nF" footprint="0402" connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />
    <resistor name="R13" {...P.R13} resistance="10k" footprint="0402" connections={{ pin1: "net.V3V3", pin2: "net.SD_CS" }} />
  </>
)
