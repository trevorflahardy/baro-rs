/**
 * Whether this board may be released for fabrication.
 *
 * false: the board has no display connector (`sections/Display.tsx`), so a
 * fabricated board could not carry its display. Set to true in the same change
 * that adds the connector for a panel that has been lit on the bench.
 *
 * `scripts/release-gate.mjs` reads this line; the hardware release workflow
 * runs it first and stops when the value is not `true`.
 */
export const BOARD_ORDERABLE = false
