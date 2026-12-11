import { ESP32_S3_WROOM_1_N16R8 } from "../../imports/ESP32_S3_WROOM_1_N16R8"
import { TS_1187A_B_A_B } from "../../imports/TS_1187A_B_A_B"
import { PASSIVES } from "../passives"
import { mcuSignalConnections } from "../pins"
import { P } from "../placement"

/** ESP32-S3 module with reset/boot buttons and a UART debug header. */
export const Mcu = () => (
  <>
    <ESP32_S3_WROOM_1_N16R8
      name="U1" {...P.U1}
      connections={{
        "3V3": "net.V3V3",
        GND1: "net.GND",
        GND2: "net.GND",
        GND3: "net.GND",
        EN: "net.EN",
        IO0: "net.BOOT",
        TXD0: "net.UART_TX",
        RXD0: "net.UART_RX",
        ...mcuSignalConnections,
      }}
    />
    <capacitor name="C6" {...P.C6} capacitance="10uF" footprint="0603" supplierPartNumbers={PASSIVES.C_10U_0603} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />
    <capacitor name="C7" {...P.C7} capacitance="100nF" footprint="0402" supplierPartNumbers={PASSIVES.C_100N_0402} connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />

    <resistor name="R8" {...P.R8} resistance="10k" footprint="0402" supplierPartNumbers={PASSIVES.R_10K_0402} connections={{ pin1: "net.V3V3", pin2: "net.EN" }} />
    <capacitor name="C8" {...P.C8} capacitance="1uF" footprint="0402" supplierPartNumbers={PASSIVES.C_1U_0402} connections={{ pin1: "net.EN", pin2: "net.GND" }} />
    <TS_1187A_B_A_B name="SW1" {...P.SW1} connections={{ A: "net.EN", D: "net.GND" }} />

    <resistor name="R9" {...P.R9} resistance="10k" footprint="0402" supplierPartNumbers={PASSIVES.R_10K_0402} connections={{ pin1: "net.V3V3", pin2: "net.BOOT" }} />
    <TS_1187A_B_A_B name="SW2" {...P.SW2} connections={{ A: "net.BOOT", D: "net.GND" }} />

    <pinheader
      name="J3" {...P.J3}
      pinCount={3}
      pitch="2.54mm"
      // BOOMELE 2.54-1*3P: 1x3 straight male THT header (Extended; no Basic one found).
      supplierPartNumbers={{ jlcpcb: ["C49257"] }}
      pinLabels={["GND", "TX", "RX"]}
      connections={{ GND: "net.GND", TX: "net.UART_TX", RX: "net.UART_RX" }}
    />
  </>
)
