import { QMI8658A } from "../../imports/QMI8658A"
import { PASSIVES } from "../passives"
import { P } from "../placement"

/**
 * QMI8658A 6-axis IMU on the shared I2C bus at 0x6A, the address the firmware
 * driver probes first.
 *
 * Strapping per the datasheet:
 *  - SA0 high selects 0x6A (low selects 0x6B).
 *  - CS high selects I2C.
 *  - SDx and SCx (auxiliary bus, unused) to ground.
 *  - RESV (pin 10) to VDDIO; RESV-NC (pin 11) and INT2 left open.
 * INT1 drives IMU_INT for wake-on-motion. VDD and VDDIO each get 100 nF.
 */
export const Motion = () => (
  <>
    <QMI8658A
      name="U10" {...P.U10}
      connections={{
        VDD: "net.V3V3",
        VDDIO: "net.V3V3",
        GND1: "net.GND",
        GND2: "net.GND",
        SA0: "net.V3V3",
        CS: "net.V3V3",
        CS_AUX: "net.V3V3",
        SDX: "net.GND",
        SCX: "net.GND",
        SDA: "net.I2C_SDA",
        SCL: "net.I2C_SCL",
        INT1: "net.IMU_INT",
      }}
    />
    <capacitor name="C17" {...P.C17} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />
    <capacitor name="C18" {...P.C18} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />
  </>
)
