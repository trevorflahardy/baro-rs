//! Rasterises the UI typeface into coverage atlases at build time.
//!
//! The firmware never parses a TrueType file: every size the UI uses is
//! rendered here, on the build host, into a packed 4-bit coverage bitmap plus a
//! glyph table. `ui::gfx::font` includes the result and blends it into the
//! framebuffer.
//!
//! Each `FontSpec` below costs flash, so sizes are chosen deliberately: full
//! text sets for the reading sizes, digits only for the large numerals.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use fontdue::{Font, FontSettings};

/// Coverage is stored in 4 bits per pixel: 16 levels are indistinguishable
/// from 256 on glyph edges and halve the atlas.
const COVERAGE_LEVELS: f32 = 15.0;
const FULL_COVERAGE: f32 = 255.0;

/// Printable ASCII, the degree sign and the replacement character (drawn
/// for any other character, such as one in a network's name): everything
/// the UI writes. Figtree has no replacement character, so it is drawn as
/// the face's missing-glyph box.
const TEXT_CHARSET: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~°\u{FFFD}";

/// What a reading needs: digits, sign, separator and the missing marker.
const NUMERAL_CHARSET: &str = " %-.0123456789:°";

/// Glyph whose height defines the cap height stored with each atlas.
const CAP_HEIGHT_GLYPH: char = 'H';
/// Numeral atlases have no capitals; digits are cap-height in this typeface.
const NUMERAL_HEIGHT_GLYPH: char = '0';

#[derive(Clone, Copy)]
enum Face {
    Medium,
    Bold,
}

impl Face {
    const fn file(self) -> &'static str {
        match self {
            Self::Medium => "Figtree-Medium.ttf",
            Self::Bold => "Figtree-Bold.ttf",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Medium => "MEDIUM",
            Self::Bold => "BOLD",
        }
    }
}

struct FontSpec {
    face: Face,
    size_px: u32,
    numerals_only: bool,
}

const fn text(face: Face, size_px: u32) -> FontSpec {
    FontSpec {
        face,
        size_px,
        numerals_only: false,
    }
}

const fn numerals(size_px: u32) -> FontSpec {
    FontSpec {
        face: Face::Bold,
        size_px,
        numerals_only: true,
    }
}

/// Every atlas compiled into the library. `ui::styling::typography` maps
/// these onto roles per panel size.
const FONTS: &[FontSpec] = &[
    text(Face::Medium, 12),
    text(Face::Medium, 14),
    text(Face::Medium, 22),
    text(Face::Medium, 28),
    text(Face::Bold, 16),
    text(Face::Bold, 22),
    text(Face::Bold, 34),
    numerals(18),
    numerals(26),
    numerals(34),
    numerals(48),
    numerals(64),
    numerals(88),
    numerals(124),
];

struct RenderedGlyph {
    ch: char,
    advance: u32,
    width: usize,
    height: usize,
    left: i32,
    top: i32,
    offset: usize,
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("set by cargo"));
    let font_dir = manifest_dir.join("assets").join("fonts");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", font_dir.display());

    let mut source = String::new();
    for spec in FONTS {
        render_font(spec, &font_dir, &out_dir, &mut source);
    }
    fs::write(out_dir.join("font_atlases.rs"), source).expect("OUT_DIR is writable");
}

/// Give every digit the advance of the widest one, centred in it, so a
/// reading keeps its width and position as its digits change.
fn make_digits_tabular(glyphs: &mut [RenderedGlyph]) {
    let widest = glyphs
        .iter()
        .filter(|glyph| glyph.ch.is_ascii_digit())
        .map(|glyph| glyph.advance)
        .max()
        .unwrap_or(0);
    for glyph in glyphs.iter_mut().filter(|glyph| glyph.ch.is_ascii_digit()) {
        let spare = widest - glyph.advance;
        glyph.left += (spare / 2) as i32;
        glyph.advance = widest;
    }
}

fn render_font(spec: &FontSpec, font_dir: &Path, out_dir: &Path, source: &mut String) {
    let bytes = fs::read(font_dir.join(spec.face.file())).expect("font file is checked in");
    let font = Font::from_bytes(bytes, FontSettings::default()).expect("valid TrueType font");
    let size = spec.size_px as f32;

    let (charset, height_glyph, kind) = if spec.numerals_only {
        (NUMERAL_CHARSET, NUMERAL_HEIGHT_GLYPH, "NUMERALS")
    } else {
        (TEXT_CHARSET, CAP_HEIGHT_GLYPH, spec.face.label())
    };
    let name = format!("FIGTREE_{}_{}", kind, spec.size_px);

    let mut chars: Vec<char> = charset.chars().collect();
    chars.sort_unstable();

    let mut coverage: Vec<u8> = Vec::new();
    let mut glyphs: Vec<RenderedGlyph> = Vec::new();
    for ch in chars {
        let (metrics, bitmap) = font.rasterize(ch, size);
        let offset = coverage.len();
        pack_coverage(&bitmap, &mut coverage);
        glyphs.push(RenderedGlyph {
            ch,
            advance: metrics.advance_width.round() as u32,
            width: metrics.width,
            height: metrics.height,
            left: metrics.xmin,
            top: -(metrics.ymin + metrics.height as i32),
            offset,
        });
    }

    if spec.numerals_only {
        make_digits_tabular(&mut glyphs);
    }

    let line = font
        .horizontal_line_metrics(size)
        .expect("font has horizontal metrics");
    let cap_height = font.metrics(height_glyph, size).height;

    let file = format!("{}.bin", name.to_lowercase());
    fs::write(out_dir.join(&file), &coverage).expect("OUT_DIR is writable");

    let _ = writeln!(
        source,
        "/// Figtree {} at {} px ({} bytes of coverage).",
        kind.to_lowercase(),
        spec.size_px,
        coverage.len()
    );
    let _ = writeln!(source, "pub static {name}: Font = Font {{");
    let _ = writeln!(source, "    ascent_px: {},", line.ascent.round() as i32);
    let _ = writeln!(
        source,
        "    descent_px: {},",
        (-line.descent).round() as i32
    );
    let _ = writeln!(source, "    cap_height_px: {cap_height},");
    let _ = writeln!(source, "    glyphs: &[");
    for glyph in &glyphs {
        let _ = writeln!(
            source,
            "        Glyph {{ ch: {:?}, advance_px: {}, width_px: {}, height_px: {}, left_px: {}, top_px: {}, offset: {} }},",
            glyph.ch, glyph.advance, glyph.width, glyph.height, glyph.left, glyph.top, glyph.offset
        );
    }
    let _ = writeln!(source, "    ],");
    let _ = writeln!(
        source,
        "    coverage: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{file}\")),"
    );
    let _ = writeln!(source, "}};\n");
}

/// Append one glyph's 8-bit coverage as 4-bit samples, high nibble first,
/// padded to a whole byte.
fn pack_coverage(bitmap: &[u8], out: &mut Vec<u8>) {
    for pair in bitmap.chunks(2) {
        let high = quantise(pair[0]);
        let low = pair.get(1).copied().map_or(0, quantise);
        out.push(high << 4 | low);
    }
}

fn quantise(coverage: u8) -> u8 {
    (coverage as f32 * COVERAGE_LEVELS / FULL_COVERAGE).round() as u8
}
