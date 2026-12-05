#!/usr/bin/env node
// Refuses a fabrication release unless src/orderable.ts says the board is orderable.
// Usage: node scripts/release-gate.mjs [path/to/orderable.ts]
import { readFileSync } from "node:fs"

const ORDERABLE_PATH = process.argv[2] ?? "src/orderable.ts"
const DECLARATION = /^export const BOARD_ORDERABLE = (true|false)$/m

const match = DECLARATION.exec(readFileSync(ORDERABLE_PATH, "utf8"))
if (!match) {
  console.error(`release-gate: no BOARD_ORDERABLE declaration found in ${ORDERABLE_PATH}`)
  process.exit(1)
}
if (match[1] !== "true") {
  console.error(`release-gate: BOARD_ORDERABLE is false, this board must not be fabricated. See ${ORDERABLE_PATH}.`)
  process.exit(1)
}
console.log("release-gate: OK (BOARD_ORDERABLE is true)")
