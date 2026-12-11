/**
 * Exact JLCPCB parts for every resistor and capacitor on the board.
 *
 * A passive without `supplierPartNumbers` is looked up by value and package on
 * every build, and a different search result changes the board. Each value used
 * here is pinned once, to a JLCPCB Basic part, and every section takes it from
 * this table, so the same value is always the same part.
 *
 * Resistors: UNI-ROYAL 0402WGF series, 0402, ±1 %, 62.5 mW, 50 V.
 * Capacitors: Samsung CL series. The highest rail is 5 V (VBUS, VSYS); every
 * capacitor is rated at least 16 V, and the 0603 ones are X5R, whose capacitance
 * drops under DC bias, so the bulk caps keep their margin from the 16 V / 25 V
 * ratings rather than from the nominal value.
 */
type SupplierPartNumbers = { jlcpcb: string[] }

const jlcpcb = (partNumber: string): SupplierPartNumbers => ({ jlcpcb: [partNumber] })

export const PASSIVES = {
  /** 0402WGF1001TCE: 1 kΩ ±1 % 0402. */
  R_1K_0402: jlcpcb("C11702"),
  /** 0402WGF3301TCE: 3.3 kΩ ±1 % 0402. */
  R_3K3_0402: jlcpcb("C25890"),
  /** 0402WGF4701TCE: 4.7 kΩ ±1 % 0402. */
  R_4K7_0402: jlcpcb("C25900"),
  /** 0402WGF5101TCE: 5.1 kΩ ±1 % 0402. */
  R_5K1_0402: jlcpcb("C25905"),
  /** 0402WGF1002TCE: 10 kΩ ±1 % 0402. */
  R_10K_0402: jlcpcb("C25744"),
  /** 0402WGF1003TCE: 100 kΩ ±1 % 0402. */
  R_100K_0402: jlcpcb("C25741"),
  /** 0402WGF2003TCE: 200 kΩ ±1 % 0402. */
  R_200K_0402: jlcpcb("C25764"),
  /** CL05B104KB54PNC: 100 nF 50 V X7R ±10 % 0402. */
  C_100N_0402: jlcpcb("C307331"),
  /** CL05A105KA5NQNC: 1 µF 25 V X5R ±10 % 0402. */
  C_1U_0402: jlcpcb("C52923"),
  /** CL10A475KO8NNNC: 4.7 µF 16 V X5R ±10 % 0603. */
  C_4U7_0603: jlcpcb("C19666"),
  /** CL10A106MA8NRNC: 10 µF 25 V X5R ±20 % 0603. */
  C_10U_0603: jlcpcb("C96446"),
} as const
