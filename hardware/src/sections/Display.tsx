import { P } from "../placement"
/**
 * Headers for a 1.28" round 240x240 GC9A01 SPI display module.
 *
 * J4 carries the display itself; pin order follows the common 8-pin breakout,
 * verify against the module in hand.
 * J6 carries the optional CST816S capacitive touch controller found on the
 * touch variants of the same module. It sits on the shared I2C bus (0x15).
 */
export const Display = () => (
  <>
    <pinheader
      name="J4" {...P.J4}
      pinCount={8}
      pitch="2.54mm"
      pinLabels={["GND", "VCC", "SCL", "SDA", "RES", "DC", "CS", "BLK"]}
      connections={{
        GND: "net.GND",
        VCC: "net.V3V3",
        SCL: "net.SPI_SCK",
        SDA: "net.SPI_MOSI",
        RES: "net.LCD_RST",
        DC: "net.LCD_DC",
        CS: "net.LCD_CS",
        BLK: "net.LCD_BL",
      }}
    />
    <pinheader
      name="J6" {...P.J6}
      pinCount={6}
      pitch="2.54mm"
      pinLabels={["GND", "VCC", "SDA", "SCL", "INT", "RST"]}
      connections={{
        GND: "net.GND",
        VCC: "net.V3V3",
        SDA: "net.I2C_SDA",
        SCL: "net.I2C_SCL",
        INT: "net.TOUCH_INT",
        RST: "net.TOUCH_RST",
      }}
    />
  </>
)
