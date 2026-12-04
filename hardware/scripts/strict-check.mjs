#!/usr/bin/env node
// Fails when the built circuit contains any error, or a warning that tscircuit
// treats as non-fatal but that would ship a broken board (e.g. an unconnected pin).
// Usage: node scripts/strict-check.mjs [path/to/circuit.json]
import { readFileSync } from "node:fs"

const CIRCUIT_JSON_PATH = process.argv[2] ?? "dist/index/circuit.json"

/** Warning types that must block a release. */
const BLOCKING_WARNING_TYPES = new Set([
  "source_pin_missing_trace_warning",
  "source_component_misconfigured_warning",
])

/**
 * Pins that are intentionally left unconnected, as "<refdes>.<pin>" patterns.
 * Every entry needs a reason.
 */
const INTENTIONALLY_UNCONNECTED = [
  /^J1\.pin(1[0-2]|[1-9])$/, // USB-C: unnamed duplicate pads of the built-in footprint
  /^J1\.pin(17|23)$/, // USB-C SBU1/SBU2: unused without alternate modes
]

/**
 * The router aims for 0.2 mm between via pads but can land a pair slightly
 * closer. Those are tolerated down to the JLCPCB minimum copper spacing.
 */
const FAB_MIN_COPPER_SPACING_MM = 0.127
const VIA_PAD_DIAMETER_MM = 0.6
const VIA_HOLE_DIAMETER_MM = 0.3
/** tscircuit reports via spacing hole edge to hole edge, so add both annular rings. */
const FAB_MIN_VIA_HOLE_GAP_MM = FAB_MIN_COPPER_SPACING_MM + (VIA_PAD_DIAMETER_MM - VIA_HOLE_DIAMETER_MM)

const elements = JSON.parse(readFileSync(CIRCUIT_JSON_PATH, "utf8"))

const isAllowlisted = (message) => {
  const match = /Port (\S+) on (\S+) is missing a trace/.exec(message ?? "")
  if (!match) return false
  const pinRef = `${match[2]}.${match[1]}`
  return INTENTIONALLY_UNCONNECTED.some((pattern) => pattern.test(pinRef))
}

const isTolerableViaSpacing = (element) => {
  if (element.type !== "pcb_via_clearance_error") return false
  const gapMm = Number(/gap: ([\d.]+)mm/.exec(element.message ?? "")?.[1])
  return gapMm >= FAB_MIN_VIA_HOLE_GAP_MM
}

const tolerated = elements.filter(isTolerableViaSpacing)

const failures = elements.filter((element) => {
  if (element.type.endsWith("_error")) return !isTolerableViaSpacing(element)
  if (!BLOCKING_WARNING_TYPES.has(element.type)) return false
  return !isAllowlisted(element.message)
})

for (const failure of failures) {
  console.error(`${failure.type}: ${failure.message ?? "(no message)"}`)
}

if (failures.length > 0) {
  console.error(`\nstrict-check: ${failures.length} blocking issue(s) in ${CIRCUIT_JSON_PATH}`)
  process.exit(1)
}
for (const element of tolerated) {
  console.log(`strict-check: tolerated (above fab minimum): ${element.message}`)
}
console.log(`strict-check: OK (${elements.length} elements, no blocking issues)`)
