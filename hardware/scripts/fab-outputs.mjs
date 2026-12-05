#!/usr/bin/env node
// Writes a JLCPCB-style BOM and pick-and-place (CPL) CSV from the built circuit.
// Usage: node scripts/fab-outputs.mjs [path/to/circuit.json] [output-dir]
import { mkdirSync, readFileSync, writeFileSync } from "node:fs"
import { join } from "node:path"

const CIRCUIT_JSON_PATH = process.argv[2] ?? "dist/index/circuit.json"
const OUTPUT_DIR = process.argv[3] ?? "out"
const BOM_FILE_NAME = "baro-main-board-bom.csv"
const CPL_FILE_NAME = "baro-main-board-cpl.csv"
const COORDINATE_DECIMALS = 3

const elements = JSON.parse(readFileSync(CIRCUIT_JSON_PATH, "utf8"))
const sourceComponents = elements.filter((e) => e.type === "source_component")
const pcbBySourceId = new Map(
  elements.filter((e) => e.type === "pcb_component").map((e) => [e.source_component_id, e]),
)

const csvCell = (value) => `"${String(value ?? "").replaceAll('"', '""')}"`
const csvRow = (cells) => cells.map(csvCell).join(",")

const describe = (component) =>
  component.manufacturer_part_number ??
  component.display_resistance ??
  component.display_capacitance ??
  component.ftype.replace(/^simple_/, "")

/** First JLCPCB part number is the preferred one; the rest are alternates. */
const jlcPartNumber = (component) => component.supplier_part_numbers?.jlcpcb?.[0] ?? ""

// BOM: one row per (description, part number), designators grouped.
const bomGroups = new Map()
for (const component of sourceComponents) {
  const key = `${describe(component)}|${jlcPartNumber(component)}`
  const group = bomGroups.get(key) ?? { component, designators: [] }
  group.designators.push(component.name)
  bomGroups.set(key, group)
}
const bomRows = [...bomGroups.values()].map(({ component, designators }) =>
  csvRow([describe(component), designators.join(","), component.ftype.replace(/^simple_/, ""), jlcPartNumber(component)]),
)
const bomCsv = [csvRow(["Comment", "Designator", "Footprint", "LCSC Part #"]), ...bomRows].join("\n")

// CPL: component centres relative to the board centre.
const cplRows = sourceComponents.flatMap((component) => {
  const pcb = pcbBySourceId.get(component.source_component_id)
  if (!pcb || pcb.do_not_place) return []
  return [
    csvRow([
      component.name,
      `${pcb.center.x.toFixed(COORDINATE_DECIMALS)}mm`,
      `${pcb.center.y.toFixed(COORDINATE_DECIMALS)}mm`,
      pcb.layer === "bottom" ? "Bottom" : "Top",
      pcb.rotation ?? 0,
    ]),
  ]
})
const cplCsv = [csvRow(["Designator", "Mid X", "Mid Y", "Layer", "Rotation"]), ...cplRows].join("\n")

mkdirSync(OUTPUT_DIR, { recursive: true })
writeFileSync(join(OUTPUT_DIR, BOM_FILE_NAME), `${bomCsv}\n`)
writeFileSync(join(OUTPUT_DIR, CPL_FILE_NAME), `${cplCsv}\n`)

const missingPartNumbers = sourceComponents.filter((c) => !jlcPartNumber(c)).map((c) => c.name)
console.log(`fab-outputs: ${bomRows.length} BOM lines, ${cplRows.length} placements -> ${OUTPUT_DIR}/`)
if (missingPartNumbers.length > 0) {
  console.warn(`fab-outputs: no JLCPCB part number for: ${missingPartNumbers.join(", ")}`)
}
