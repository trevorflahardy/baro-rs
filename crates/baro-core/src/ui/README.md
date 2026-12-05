# Baro UI kit

Pages draw themselves with anti-aliased text and shapes onto a `Canvas`, laid
out relative to a `DisplayProfile`. The design target is the 466 px round
AMOLED: true black, large type, one accent colour per reading that carries its
quality.

## Modules

| Module | Holds |
|--------|-------|
| `core.rs` | `Action`, `PageEvent`, `PageId`, `SensorData`, `TouchEvent` |
| `gfx/` | Rendering: `Canvas`, fonts, shapes, charts, blending, trig |
| `kit.rs` | `Look` (type scale and scaling for a panel) and shared pieces: header, chip, pager, chevrons |
| `layouts/` | `ScrollableContainer`: a scrolling viewport |
| `reading.rs` | How a reading is written, including a missing one |
| `styling/` | Palette, `TypeScale`, container styles |

## Rendering

`Canvas` is an `embedded-graphics` `DrawTarget` that can also blend a colour
into a pixel at a coverage. `FrameBuffer` implements it, so pages always draw
into RAM and the framebuffer sends the panel only what changed.

- **Text** comes from glyph atlases with 4-bit coverage, rasterised at build
  time by `build.rs` from the Figtree fonts in `assets/fonts/`. Nothing is
  rasterised on the device. `Font::draw` takes an anchor (`CENTERED`,
  `LEFT_MIDDLE`, ...), so text is positioned by its box, not its baseline.
- **Shapes** (`fill_circle`, `stroke_arc`, `fill_rounded_rect`, `stroke_line`)
  are signed distance functions evaluated in 1/16 px with integer math.
- **Charts** (`stroke_curve`, `fill_under_curve`) take one sub-pixel height
  per column.

No drawing call allocates.

## Layout

There is no fixed display size. `Look::new(profile)` picks a `TypeScale` and
scales reference dimensions, which are written for a 466 px panel
(`look.px(116)`), to the panel in use. On round panels,
`DisplayProfile::safe_band(top, height, margin)` gives the widest rectangle
that stays inside the glass for a row, which is how rows and controls follow
the circle.

A page clears its area and redraws; it does not track dirty sub-regions.

## Adding a page

1. Implement `Page` (`draw_page<D: Canvas>`, `handle_touch`, `on_event`,
   `is_dirty` / `mark_clean`).
2. Hold a `Look` and name every dimension as a `*_REF_PX` constant.
3. Draw the header with `kit::draw_header` and treat `look.header_zone()` as
   the back target.
4. Write readings through `reading::write_reading` so a missing sensor reads
   the same everywhere.
5. Check it with `make sim-shots` on `round-466`, `round-240` and `320x240`,
   and with `SIM_ARGS="--missing co2"`.
