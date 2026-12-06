//! Type scale: which atlas each text role uses on a given panel.
//!
//! Pages ask for a role ("caption", "title", "hero numeral"), never a pixel
//! size, so one layout reads correctly on a 466 px AMOLED and stays usable on
//! a 240 px panel. Every size here exists as an atlas built by `build.rs`.

use crate::display_profile::DisplayProfile;
use crate::ui::gfx::Font;
use crate::ui::gfx::font::{
    FIGTREE_BOLD_16, FIGTREE_BOLD_22, FIGTREE_BOLD_34, FIGTREE_MEDIUM_12, FIGTREE_MEDIUM_14,
    FIGTREE_MEDIUM_22, FIGTREE_MEDIUM_28, FIGTREE_NUMERALS_18, FIGTREE_NUMERALS_26,
    FIGTREE_NUMERALS_34, FIGTREE_NUMERALS_48, FIGTREE_NUMERALS_64, FIGTREE_NUMERALS_88,
    FIGTREE_NUMERALS_124,
};

/// Shortest panel side, in pixels, that gets the large type scale. The
/// 466 px AMOLED is ~326 ppi; below this the panels in use are ~130-200 ppi.
const LARGE_TYPE_MIN_SIDE_PX: u32 = 400;

/// Fonts for each text role on one panel.
#[derive(Debug, Clone, Copy)]
pub struct TypeScale {
    /// Quiet supporting text: units, axis labels, hints.
    pub caption: &'static Font,
    /// Running text and list subtitles.
    pub body: &'static Font,
    /// Emphasised short text: chips, buttons, row titles.
    pub strong: &'static Font,
    /// Page titles.
    pub title: &'static Font,
    /// Secondary readings: statistics, tiles, list values.
    pub value: &'static Font,
    /// Readings inside small round gauges.
    pub gauge: &'static Font,
    /// The one reading a page is about, largest first; use the first that
    /// fits (see [`crate::ui::gfx::fit_font`]).
    pub hero: &'static [&'static Font],
}

static LARGE_HERO: [&Font; 4] = [
    &FIGTREE_NUMERALS_124,
    &FIGTREE_NUMERALS_88,
    &FIGTREE_NUMERALS_64,
    &FIGTREE_NUMERALS_48,
];

static SMALL_HERO: [&Font; 3] = [
    &FIGTREE_NUMERALS_64,
    &FIGTREE_NUMERALS_48,
    &FIGTREE_NUMERALS_26,
];

impl TypeScale {
    /// For dense panels viewed at arm's length (the 466 px AMOLED).
    pub const LARGE: Self = Self {
        caption: &FIGTREE_MEDIUM_22,
        body: &FIGTREE_MEDIUM_28,
        strong: &FIGTREE_BOLD_22,
        title: &FIGTREE_BOLD_34,
        value: &FIGTREE_NUMERALS_48,
        gauge: &FIGTREE_NUMERALS_34,
        hero: &LARGE_HERO,
    };

    /// For 240-320 px panels.
    pub const SMALL: Self = Self {
        caption: &FIGTREE_MEDIUM_12,
        body: &FIGTREE_MEDIUM_14,
        strong: &FIGTREE_BOLD_16,
        title: &FIGTREE_BOLD_16,
        value: &FIGTREE_NUMERALS_26,
        gauge: &FIGTREE_NUMERALS_18,
        hero: &SMALL_HERO,
    };

    /// The scale that suits `profile`.
    pub const fn for_profile(profile: &DisplayProfile) -> Self {
        if profile.diameter_px() >= LARGE_TYPE_MIN_SIDE_PX {
            Self::LARGE
        } else {
            Self::SMALL
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amoled_gets_large_type_and_small_panels_do_not() {
        let large = TypeScale::for_profile(&DisplayProfile::ROUND_466);
        let small = TypeScale::for_profile(&DisplayProfile::ROUND_240);
        let rect = TypeScale::for_profile(&DisplayProfile::rectangular(320, 240));
        assert!(large.body.cap_height_px > small.body.cap_height_px);
        assert_eq!(rect.body.cap_height_px, small.body.cap_height_px);
    }

    #[test]
    fn roles_grow_in_order() {
        for scale in [TypeScale::LARGE, TypeScale::SMALL] {
            assert!(scale.caption.cap_height_px <= scale.body.cap_height_px);
            assert!(scale.body.cap_height_px <= scale.title.cap_height_px);
            assert!(
                scale
                    .hero
                    .windows(2)
                    .all(|pair| { pair[0].cap_height_px > pair[1].cap_height_px })
            );
        }
    }
}
