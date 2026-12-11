import { AO3401A } from "../../imports/AO3401A"
import { AP2112K_3_3TRG1 } from "../../imports/AP2112K_3_3TRG1"
import { B5819W_SL } from "../../imports/B5819W_SL"
import { KT_0603R } from "../../imports/KT_0603R"
import { MCP73831T_2ACI_OT } from "../../imports/MCP73831T_2ACI_OT"
import { S2B_PH_SM4_TB_LF__SN_ } from "../../imports/S2B_PH_SM4_TB_LF__SN_"
import { USBLC6_2SC6 } from "../../imports/USBLC6_2SC6"
import { P } from "../placement"

/**
 * USB-C input, single-cell LiPo charger, load sharing and the 3.3 V rail.
 *
 *   VBUS --D1--> VSYS --LDO--> V3V3
 *   VBAT --Q1--> VSYS   (Q1 conducts only when VBUS is absent)
 *
 * Charge current = 1000 V / R_PROG. 3.3 kOhm gives about 300 mA.
 *
 * J2 orientation, checked against JST's PH catalogue drawing of the S2B-PH-SM4-TB
 * (LCSC C295747) and the part's 3D model: the contact tails leave the back of the
 * housing at signal pads 1 and 2, and the reinforcement tabs (pads 3 and 4) sit at the
 * front beside the mouth, so the plug enters from the tab side. In the footprint's own
 * frame that is -y (`insertionDirection="from_bottom"` in the import). Placed at 270
 * degrees, local -y becomes board -x (tscircuit reports `from_left`): the mouth faces the
 * left board edge, with the tab pads 0.6 mm inside it.
 *
 * J2 polarity: pin1 (VBAT, silkscreen +) is the upper signal pad and pin2 (GND, -) the
 * lower. Looking into the mouth, + is on the left, which is JST's circuit 1 and the side
 * Adafruit's Feather boards put VBAT on (their package JSTPH2_BATT), so a standard JST PH
 * LiPo lead of that polarity plugs in the right way round.
 */
export const Power = () => (
  <>
    <connector
      name="J1" {...P.J1}
      standard="usb_c"
      // Pinned: without a part number the connector is looked up on JLCPCB at
      // build time, and a different search result changes the footprint.
      supplierPartNumbers={{ jlcpcb: ["C2765186"] }}
      connections={{
        VBUS1: "net.VBUS",
        VBUS2: "net.VBUS",
        GND1: "net.GND",
        GND2: "net.GND",
        SHELL1: "net.GND",
        SHELL2: "net.GND",
        DP1: "net.USB_DP",
        DP2: "net.USB_DP",
        DM1: "net.USB_DM",
        DM2: "net.USB_DM",
      }}
    />
    <resistor name="R1" {...P.R1} resistance="5.1k" footprint="0402" connections={{ pin1: "J1.CC1", pin2: "net.GND" }} />
    <resistor name="R2" {...P.R2} resistance="5.1k" footprint="0402" connections={{ pin1: "J1.CC2", pin2: "net.GND" }} />

    <USBLC6_2SC6
      name="U2" {...P.U2}
      connections={{
        pin1: "net.USB_DM",
        pin6: "net.USB_DM",
        pin3: "net.USB_DP",
        pin4: "net.USB_DP",
        pin2: "net.GND",
        pin5: "net.VBUS",
      }}
    />

    <MCP73831T_2ACI_OT
      name="U3" {...P.U3}
      connections={{ VDD: "net.VBUS", VSS: "net.GND", VBAT: "net.VBAT" }}
    />
    <capacitor name="C1" {...P.C1} capacitance="4.7uF" footprint="0603" connections={{ pin1: "net.VBUS", pin2: "net.GND" }} />
    <capacitor name="C2" {...P.C2} capacitance="4.7uF" footprint="0603" connections={{ pin1: "net.VBAT", pin2: "net.GND" }} />
    <resistor name="R3" {...P.R3} resistance="3.3k" footprint="0402" connections={{ pin1: "U3.PROG", pin2: "net.GND" }} />
    <resistor name="R4" {...P.R4} resistance="1k" footprint="0402" connections={{ pin1: "net.VBUS", pin2: "D2.anode" }} />
    <KT_0603R name="D2" {...P.D2} connections={{ cathode: "U3.STAT" }} />

    <S2B_PH_SM4_TB_LF__SN_ name="J2" {...P.J2} connections={{ pin1: "net.VBAT", pin2: "net.GND" }} />

    <B5819W_SL name="D1" {...P.D1} connections={{ anode: "net.VBUS", cathode: "net.VSYS" }} />
    <AO3401A name="Q1" {...P.Q1} connections={{ G: "net.VBUS", S: "net.VSYS", D: "net.VBAT" }} />
    <resistor name="R5" {...P.R5} resistance="100k" footprint="0402" connections={{ pin1: "net.VBUS", pin2: "net.GND" }} />

    <AP2112K_3_3TRG1
      name="U4" {...P.U4}
      connections={{ VIN: "net.VSYS", EN: "net.VSYS", GND: "net.GND", VOUT: "net.V3V3" }}
    />
    <capacitor name="C3" {...P.C3} capacitance="10uF" footprint="0603" connections={{ pin1: "net.VSYS", pin2: "net.GND" }} />
    <capacitor name="C4" {...P.C4} capacitance="10uF" footprint="0603" connections={{ pin1: "net.V3V3", pin2: "net.GND" }} />

    {/* Battery sense: 200k / 100k puts a third of the cell voltage on BAT_SENSE,
        the ratio the firmware's battery divider constant expects. */}
    <resistor name="R6" {...P.R6} resistance="200k" footprint="0402" connections={{ pin1: "net.VBAT", pin2: "net.BAT_SENSE" }} />
    <resistor name="R7" {...P.R7} resistance="100k" footprint="0402" connections={{ pin1: "net.BAT_SENSE", pin2: "net.GND" }} />
    <capacitor name="C5" {...P.C5} capacitance="100nF" footprint="0402" connections={{ pin1: "net.BAT_SENSE", pin2: "net.GND" }} />
  </>
)
