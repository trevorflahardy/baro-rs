/**
 * Fabrication limits (mm) for a standard 2-layer JLCPCB order, with margin.
 * Spread onto <board>; the autorouter and the placement/DRC checks read them.
 */
export const FAB_RULES = {
  minTraceWidth: 0.2,
  nominalTraceWidth: 0.25,
  minTraceClearance: 0.2,
  minTraceToPadEdgeClearance: 0.22,
  minViaEdgeToPadEdgeClearance: 0.22,
  minTraceToHoleEdgeClearance: 0.25,
  minViaHoleEdgeToViaHoleEdgeClearance: 0.5,
  minViaHoleDiameter: 0.3,
  minViaPadDiameter: 0.6,
  minBoardEdgeClearance: 0.5,
} as const

/** Ground pour keeps a little more than the trace clearance so rounding never lands under it. */
export const POUR_CLEARANCE_MM = 0.25
