import { BH1750FVI_TR } from "../../imports/BH1750FVI_TR"
import { BMP388 } from "../../imports/BMP388"
import { DS3231SN_T_R } from "../../imports/DS3231SN_T_R"
import { MY_1220_03 } from "../../imports/MY_1220_03"
import { SHT40_AD1B_R3 } from "../../imports/SHT40_AD1B_R3"
import { SCD41 } from "../parts/SCD41"
import { PASSIVES } from "../passives"
import { P } from "../placement"

const I2C = { SDA: "net.I2C_SDA", SCL: "net.I2C_SCL" } as const

/**
 * All sensors share one I2C bus directly, each at its own address:
 *   SHT40 0x44, SCD41 0x62, BH1750 0x23 (ADDR low), BMP388 0x76 (SDO low), DS3231 0x68.
 */
export const Sensors = () => (
  <>
    <resistor name="R10" {...P.R10} resistance="4.7k" footprint="0402" supplierPartNumbers={PASSIVES.R_4K7_0402} connections={{ pin1: "net.V3V3", pin2: I2C.SDA }} />
    <resistor name="R11" {...P.R11} resistance="4.7k" footprint="0402" supplierPartNumbers={PASSIVES.R_4K7_0402} connections={{ pin1: "net.V3V3", pin2: I2C.SCL }} />

    <SHT40_AD1B_R3 name="U5" {...P.U5} connections={{ VDD: "net.V3V3", VSS: "net.GND", ...I2C }} />
    <capacitor name="C9" {...P.C9} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />

    <SCD41
      name="U6" {...P.U6}
      connections={{
        VDD: "net.V3V3",
        VDDH: "net.V3V3",
        GND1: "net.GND",
        GND2: "net.GND",
        EP: "net.GND",
        ...I2C,
      }}
    />
    <capacitor name="C10" {...P.C10} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />
    <capacitor name="C11" {...P.C11} capacitance="10uF" footprint="0603" supplierPartNumbers={PASSIVES.C_10U_0603} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />

    <BH1750FVI_TR
      name="U7" {...P.U7}
      connections={{
        VCC: "net.V3V3",
        GND: "net.GND",
        EP: "net.GND",
        ADDR: "net.GND",
        DVI: "net.LUX_DVI",
        ...I2C,
      }}
    />
    <capacitor name="C12" {...P.C12} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />
    {/* DVI must stay low briefly after power-up: RC delay from the rail. */}
    <resistor name="R12" {...P.R12} resistance="1k" footprint="0402" supplierPartNumbers={PASSIVES.R_1K_0402} connections={{ pin1: "net.V3V3", pin2: "net.LUX_DVI" }} />
    <capacitor name="C13" {...P.C13} capacitance="1uF" footprint="0402" supplierPartNumbers={PASSIVES.C_1U_0402} connections={{ pin1: "net.LUX_DVI", pin2: "net.GND" }} />

    <BMP388
      name="U8" {...P.U8}
      connections={{
        VDD: "net.V3V3",
        VDDIO: "net.V3V3",
        VSS1: "net.GND",
        VSS2: "net.GND",
        VSS3: "net.GND",
        CSB: "net.V3V3",
        SDO: "net.GND",
        SDI: I2C.SDA,
        SCK: I2C.SCL,
      }}
    />
    <capacitor name="C14" {...P.C14} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />

    <DS3231SN_T_R
      name="U9" {...P.U9}
      connections={{
        VCC: "net.V3V3",
        GND: "net.GND",
        VBAT: "net.RTC_VBAT",
        pin5: "net.GND",
        pin6: "net.GND",
        pin7: "net.GND",
        pin8: "net.GND",
        pin9: "net.GND",
        pin10: "net.GND",
        pin11: "net.GND",
        pin12: "net.GND",
        ...I2C,
      }}
    />
    <capacitor name="C15" {...P.C15} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />
    <MY_1220_03
      name="BT1" {...P.BT1}
      connections={{ _POS1: "net.RTC_VBAT", _POS2: "net.RTC_VBAT", _NEG: "net.GND" }}
    />
  </>
)
