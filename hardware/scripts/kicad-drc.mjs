// Independent DRC: runs KiCad's checker on the exported board and fails on
// anything that is not a known, reviewed exception.
import { execFileSync } from "node:child_process"
import { existsSync, readFileSync } from "node:fs"

const BOARD_PATH = "out/baro-main-board.kicad_pcb"
const REPORT_PATH = "out/kicad-drc.json"
const MAC_KICAD_CLI = "/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli"
/** JLCPCB 2-layer minimum copper spacing. The router targets 0.2 mm but can pack a via pair tighter. */
const FAB_MIN_COPPER_SPACING_MM = 0.127

const kicadCli = process.env.KICAD_CLI ?? (existsSync(MAC_KICAD_CLI) ? MAC_KICAD_CLI : "kicad-cli")

if (!existsSync(BOARD_PATH)) {
  console.error(`kicad-drc: ${BOARD_PATH} missing, run the export first`)
  process.exit(1)
}

execFileSync(
  kicadCli,
  ["pcb", "drc", "--severity-error", "--format", "json", "--output", REPORT_PATH, BOARD_PATH],
  { stdio: "inherit" },
)

const report = JSON.parse(readFileSync(REPORT_PATH, "utf8"))
const items = (v) => v.items.map((i) => i.description)
const measuredMm = (v) => Number(/actual ([\d.]+) mm/.exec(v.description)?.[1])

/** Each exception: why it is acceptable, and how to recognise it. */
const EXCEPTIONS = [
  {
    reason: "USB-C footprint: locating pegs sit close to its own pads by design",
    matches: (v) => v.type === "hole_clearance" && items(v).every((d) => d.includes("of J1")),
  },
  {
    reason: "tact switch pad 2 is bridged to pad 1 inside the switch",
    matches: (v) => v.type === "unconnected_items" && items(v).some((d) => /^Pad 2 .* of SW[12] /.test(d)),
  },
  {
    reason: "isolated ground pour island (no net is left open)",
    matches: (v) => v.type === "unconnected_items" && items(v).every((d) => d.startsWith("Zone [GND]")),
  },
  {
    reason: `via pair under the 0.2 mm target but above the ${FAB_MIN_COPPER_SPACING_MM} mm fab minimum`,
    matches: (v) =>
      v.type === "clearance" &&
      items(v).every((d) => d.startsWith("Via ")) &&
      measuredMm(v) >= FAB_MIN_COPPER_SPACING_MM,
  },
]

const findings = [...(report.violations ?? []), ...(report.unconnected_items ?? [])]
const blocking = []
const accepted = new Map()
for (const finding of findings) {
  const exception = EXCEPTIONS.find((e) => e.matches(finding))
  if (exception) accepted.set(exception.reason, (accepted.get(exception.reason) ?? 0) + 1)
  else blocking.push(finding)
}

for (const [reason, count] of accepted) console.log(`kicad-drc: accepted ${count}x ${reason}`)
for (const finding of blocking) {
  console.error(`kicad-drc: ${finding.type}: ${finding.description}\n    ${items(finding).join("\n    ")}`)
}
if (blocking.length > 0) {
  console.error(`kicad-drc: FAILED, ${blocking.length} blocking finding(s)`)
  process.exit(1)
}
console.log(`kicad-drc: OK (${findings.length} findings, all reviewed exceptions)`)
