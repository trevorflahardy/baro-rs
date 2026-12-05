import { M1250RS_02P } from "../../imports/M1250RS_02P"
import { MAX98357AETE_T } from "../../imports/MAX98357AETE_T"
import { P } from "../placement"

/**
 * MAX98357A I2S class-D amplifier and the speaker connector.
 *
 * Supply: VSYS, not the 3.3 V rail. The AP2112K gives 600 mA; the ESP32-S3
 * alone peaks at roughly 350 mA while transmitting Wi-Fi and the SCD41 at
 * roughly 200 mA while measuring, so a speaker peak (3.3 V into 8 ohm is about
 * 400 mA) would brown the rail out. VSYS is 3.0 to 4.2 V on battery and about
 * 4.6 V on USB, inside the amplifier's 2.5 to 5.5 V range. V3V3 is regulated
 * from VSYS, so the 3.3 V logic on SD_MODE never exceeds the amplifier's VDD.
 *
 * SD_MODE: driven by AMP_SD (high = play, left channel; low = shutdown).
 * R14 with the chip's internal 100k pull-down holds it low while the ESP32 is
 * in reset and its pin floats.
 *
 * GAIN_SLOT is left open, which the datasheet defines as 9 dB.
 * The output is filterless; keep the speaker lead short.
 *
 * J4 is a 1.25 mm pitch connector so the 2.0 mm pitch battery plug (J2) cannot
 * be inserted into the amplifier output.
 */
export const Voice = () => (
  <>
    <MAX98357AETE_T
      name="U11" {...P.U11}
      connections={{
        VDD1: "net.VSYS",
        VDD2: "net.VSYS",
        GND1: "net.GND",
        GND2: "net.GND",
        GND3: "net.GND",
        EP: "net.GND",
        BCLK: "net.I2S_BCLK",
        LRCLK: "net.I2S_LRCLK",
        DIN: "net.I2S_DIN",
        N_SD_MODE: "net.AMP_SD",
        OUTP: "net.SPK_P",
        OUTN: "net.SPK_N",
      }}
    />
    <capacitor name="C19" {...P.C19} capacitance="10uF" footprint="0603" connections={{ pin1: "net.VSYS", pin2: "net.GND" }} />
    <capacitor name="C20" {...P.C20} capacitance="100nF" footprint="0402" connections={{ pin1: "net.VSYS", pin2: "net.GND" }} />
    <resistor name="R14" {...P.R14} resistance="100k" footprint="0402" connections={{ pin1: "net.AMP_SD", pin2: "net.GND" }} />
    <M1250RS_02P name="J4" {...P.J4} connections={{ pin1: "net.SPK_P", pin2: "net.SPK_N", pin3: "net.GND" }} />
  </>
)
