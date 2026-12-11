/**
 * Display and touch: no parts are fitted.
 *
 * The product display is a 1.43" 466x466 round AMOLED on QSPI with an
 * integrated touch panel. Its connector is added only when a bare panel has
 * been bought and lit on the bench, because the connector, its pinout and its
 * supply rails all come from that exact panel. Until then the board is not
 * orderable (`src/orderable.ts`).
 *
 * Reserved module pads (`RESERVED_GPIO` in `src/pins.ts`), all unconnected:
 *
 *   TOUCH_INT 7 | LCD_CS 9 | LCD_CLK 10 | LCD_D0..D3 11..14 | LCD_RST 21 | LCD_TE 42
 *   TOUCH_RST 1 | LCD_VCI_EN 2
 *
 * On the candidate panel below, TOUCH_RST goes to FPC pin 3 (TP_RST) and
 * LCD_VCI_EN to FPC pin 11 (VCI_EN). GPIO1 and GPIO2 float from reset until
 * the firmware claims them and are driven low for ~60 us at power-up, so when
 * the connector is drawn:
 *  - VCI_EN needs a pull resistor to its off state, so the panel's VBAT supply
 *    stays off through reset and boot (a pull-down if it is active high);
 *  - TP_RST (expected active low) needs a pull-up, unless the panel has its
 *    own; the power-up low pulse then only resets the touch controller, which
 *    is harmless.
 *
 * The touch controller shares the I2C bus (SDA 47, SCL 48).
 *
 * Confirm on the purchased panel before drawing the connector:
 *  - the controller IC is a CO5300 (the firmware's QSPI AMOLED driver supports
 *    CO5300 and SH8601);
 *  - FPC pin count, pitch, contact side and pinout, from that panel's own
 *    datasheet;
 *  - the touch controller IC, its I2C address, and whether its INT and RST are
 *    separate pins, TP_RST's polarity and whether it has a pull-up on the
 *    panel;
 *  - the supply rails, their currents, and VCI_EN's polarity and whether the
 *    panel pulls it to a default state.
 *
 * Candidate panel: Tailor Pixels TOH143XRT-01C. From its datasheet (rev V0):
 *  - 1.43", 466RGB x 466, AMOLED, active area 36.35 mm diameter, module outline
 *    39.15 x 39.23 x 0.82 mm; interface MIPI/QSPI; driver IC CO5300; touch IC
 *    CST820.
 *  - 31-pin FPC: 1 GND, 2 TP_INT, 3 TP_RST, 4 TP_SDA, 5 TP_SCL, 6 TP_3.3V
 *    (2.8 to 3.3 V), 7 GND, 8 IOVCC (1.8 to 3.3 V), 9 VCI (3.3 V in the pin
 *    table; 2.4 to 3.3 V, 2.8 V typical, in the DC table), 10 VBAT
 *    (3.7 to 4.5 V), 11 VCI_EN ("enable for VBAT"), 12 GND, 13 MTP PWR (leave
 *    open), 14 RESET (active low), 15 CSX, 16 SDI/RDX (serial data 0), 17 DCX
 *    (serial data 1), 18 SCL, 19 D(1) (serial data 3), 20 D(0) (serial data 2),
 *    21 TE, 22 GND, 23..31 MIPI-DSI pairs and grounds.
 *  - The datasheet text does not give the FPC pitch or the mating connector;
 *    take them from the mechanical drawing or the panel in hand.
 */
export const Display = () => null
