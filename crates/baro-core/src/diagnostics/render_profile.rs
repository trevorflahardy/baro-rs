//! Where the cycles of a frame go: CPU cycles and calls per named section
//! of rendering.
//!
//! Drawing code marks a section with one line, `let _section =
//! render_profile::enter(Section::Arc);`, which counts from there to the end
//! of the scope (early returns included). The binding must be named: `let _
//! = ...` ends the section at once.
//!
//! With the `render-profile` cargo feature, every section adds its calls and
//! cycles to totals that [`reset`] zeroes and [`snapshot`] reads; the render
//! benchmark reports them per frame. Without the feature, [`enter`] returns
//! a zero-sized guard with no `Drop`, the module holds no statics, and the
//! marks compile to nothing. Release images never turn it on.
//!
//! The platform supplies the clock once, through [`register_cycle_counter`];
//! until it does, sections count calls and no cycles. The firmware reads the
//! Xtensa core's cycle counter, which counts on the core the display task
//! runs on, including any interrupt taken during a section.
//!
//! Sections nest and are inclusive: the arc's edge pixels, solid runs and
//! caps also count in the arc, and caps drawn from a solid run count in the
//! solid run too. A section's own cost (two counter reads and the update of
//! its totals) is in its parent's cycles.

use core::fmt;

/// A named part of rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// Filling the frame with the background colour.
    Clear,
    /// A filled disc.
    Disc,
    /// A whole arc or ring.
    Arc,
    /// Pixels of an arc worked out one by one, on its edges.
    ArcEdgePixels,
    /// Stretches of an arc the ring covers fully, filled whole.
    ArcSolidRuns,
    /// Round caps at the ends of an arc's sweep.
    ArcCaps,
    /// A filled rectangle with rounded corners.
    RoundedRect,
    /// A straight stroke.
    Line,
    /// A line of text.
    Text,
    /// A chart curve or the fill under it.
    Chart,
    /// Comparing a row of the drawn frame with what the panel shows.
    Compare,
    /// Sending pixels to the panel.
    Send,
}

/// Number of [`Section`]s.
pub const SECTION_COUNT: usize = 12;

impl Section {
    /// Every section, in the order reports list them.
    pub const ALL: [Section; SECTION_COUNT] = [
        Section::Clear,
        Section::Disc,
        Section::Arc,
        Section::ArcEdgePixels,
        Section::ArcSolidRuns,
        Section::ArcCaps,
        Section::RoundedRect,
        Section::Line,
        Section::Text,
        Section::Chart,
        Section::Compare,
        Section::Send,
    ];

    /// Name in a report; one word, so a host can parse the line.
    pub const fn name(self) -> &'static str {
        match self {
            Section::Clear => "clear",
            Section::Disc => "disc",
            Section::Arc => "arc",
            Section::ArcEdgePixels => "arc-edge",
            Section::ArcSolidRuns => "arc-solid",
            Section::ArcCaps => "arc-caps",
            Section::RoundedRect => "rounded-rect",
            Section::Line => "line",
            Section::Text => "text",
            Section::Chart => "chart",
            Section::Compare => "compare",
            Section::Send => "send",
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// Calls and cycles one section added up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SectionTotal {
    pub calls: u32,
    pub cycles: u64,
}

/// What every section added up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProfileTotals {
    totals: [SectionTotal; SECTION_COUNT],
}

impl ProfileTotals {
    /// Count one call of `section` that took `cycles`.
    pub fn record(&mut self, section: Section, cycles: u32) {
        let total = &mut self.totals[section.index()];
        total.calls = total.calls.saturating_add(1);
        total.cycles = total.cycles.saturating_add(u64::from(cycles));
    }

    pub fn get(&self, section: Section) -> SectionTotal {
        self.totals[section.index()]
    }

    /// The totals as a report per frame, over `frames` frames of a CPU
    /// clocked at `cpu_mhz`.
    pub fn per_frame(self, frames: u32, cpu_mhz: u32) -> ProfileReport {
        ProfileReport {
            totals: self,
            frames: frames.max(1),
            cpu_mhz,
        }
    }
}

/// Section totals divided over the frames they were taken in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProfileReport {
    totals: ProfileTotals,
    frames: u32,
    cpu_mhz: u32,
}

const NANOS_PER_MICRO: u64 = 1_000;
const MICROS_PER_MILLI: u64 = 1_000;

impl ProfileReport {
    /// Calls of `section` per frame, rounded to the nearest.
    pub fn calls(&self, section: Section) -> u32 {
        let frames = self.frames;
        let calls = self.totals.get(section).calls;
        calls / frames + u32::from(calls % frames >= frames.div_ceil(2))
    }

    /// Cycles of `section` per frame, rounded down.
    pub fn cycles(&self, section: Section) -> u64 {
        self.totals.get(section).cycles / u64::from(self.frames)
    }

    /// Time of `section` per frame in nanoseconds, or `None` when the clock
    /// rate is unknown.
    pub fn nanos(&self, section: Section) -> Option<u64> {
        let mhz = u64::from(self.cpu_mhz);
        (mhz != 0).then(|| self.cycles(section) * NANOS_PER_MICRO / mhz)
    }
}

impl fmt::Display for ProfileReport {
    /// A header, then one line per section: `<name> <calls> calls <cycles>
    /// cycles <ms> ms`, all per frame.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "profile per frame at {} MHz (sections nest; a parent includes its children)",
            self.cpu_mhz
        )?;
        for section in Section::ALL {
            write!(
                f,
                "{:<13}{:>7} calls {:>10} cycles ",
                section.name(),
                self.calls(section),
                self.cycles(section)
            )?;
            match self.nanos(section) {
                Some(nanos) => {
                    let micros = nanos / NANOS_PER_MICRO;
                    writeln!(
                        f,
                        "{:>4}.{:03} ms",
                        micros / MICROS_PER_MILLI,
                        micros % MICROS_PER_MILLI
                    )?;
                }
                None => writeln!(f, "   -- ms")?,
            }
        }
        Ok(())
    }
}

/// The platform's cycle counter: a free-running count that may wrap, and
/// the clock it counts at.
#[derive(Debug, Clone, Copy)]
pub struct CycleCounter {
    pub read: fn() -> u32,
    pub cpu_mhz: u32,
}

/// Marks a section until it is dropped. Zero-sized and inert without the
/// `render-profile` feature.
#[must_use = "a section ends when its guard is dropped; bind it with `let _section = ...`"]
pub struct SectionGuard {
    #[cfg(feature = "render-profile")]
    section: Section,
    #[cfg(feature = "render-profile")]
    started: u32,
}

/// Start counting `section`; it ends when the guard is dropped.
#[inline(always)]
pub fn enter(section: Section) -> SectionGuard {
    #[cfg(feature = "render-profile")]
    {
        SectionGuard {
            section,
            started: enabled::read_cycles(),
        }
    }
    #[cfg(not(feature = "render-profile"))]
    {
        let _ = section;
        SectionGuard {}
    }
}

/// Run `body` as `section`.
#[inline(always)]
pub fn section<R>(section: Section, body: impl FnOnce() -> R) -> R {
    let _section = enter(section);
    body()
}

#[cfg(feature = "render-profile")]
impl Drop for SectionGuard {
    #[inline(always)]
    fn drop(&mut self) {
        let cycles = enabled::read_cycles().wrapping_sub(self.started);
        enabled::record(self.section, cycles);
    }
}

#[cfg(feature = "render-profile")]
pub use enabled::{cpu_mhz, register_cycle_counter, reset, snapshot};

/// The totals the whole firmware adds to. Only rendering, which runs on the
/// display task alone, enters sections, so each counter has one writer and
/// is updated with a plain load and store (no 64-bit or read-modify-write
/// atomics needed). Host tests that draw on several threads at once may
/// lose counts, never memory safety.
#[cfg(feature = "render-profile")]
mod enabled {
    use core::sync::atomic::{AtomicU32, Ordering};

    use embassy_sync::once_lock::OnceLock;

    use super::{CycleCounter, ProfileTotals, SECTION_COUNT, Section, SectionTotal};

    const LOW_WORD_BITS: u32 = u32::BITS;

    /// Calls and a 64-bit cycle count, as 32-bit words.
    struct Counter {
        calls: AtomicU32,
        cycles_low: AtomicU32,
        cycles_high: AtomicU32,
    }

    impl Counter {
        const fn new() -> Self {
            Self {
                calls: AtomicU32::new(0),
                cycles_low: AtomicU32::new(0),
                cycles_high: AtomicU32::new(0),
            }
        }

        fn add(&self, cycles: u32) {
            let calls = self.calls.load(Ordering::Relaxed);
            self.calls.store(calls.saturating_add(1), Ordering::Relaxed);
            let low = self.cycles_low.load(Ordering::Relaxed);
            let (low, carried) = low.overflowing_add(cycles);
            self.cycles_low.store(low, Ordering::Relaxed);
            if carried {
                let high = self.cycles_high.load(Ordering::Relaxed);
                self.cycles_high
                    .store(high.wrapping_add(1), Ordering::Relaxed);
            }
        }

        fn total(&self) -> SectionTotal {
            let high = u64::from(self.cycles_high.load(Ordering::Relaxed));
            let low = u64::from(self.cycles_low.load(Ordering::Relaxed));
            SectionTotal {
                calls: self.calls.load(Ordering::Relaxed),
                cycles: high << LOW_WORD_BITS | low,
            }
        }

        fn clear(&self) {
            self.calls.store(0, Ordering::Relaxed);
            self.cycles_low.store(0, Ordering::Relaxed);
            self.cycles_high.store(0, Ordering::Relaxed);
        }
    }

    /// The totals per section. A fixed name, so a check of the release
    /// image can tell the profiler is not in it.
    #[used]
    #[unsafe(no_mangle)]
    static BARO_RENDER_PROFILE: [Counter; SECTION_COUNT] =
        [const { Counter::new() }; SECTION_COUNT];

    static CYCLE_COUNTER: OnceLock<CycleCounter> = OnceLock::new();

    /// Use `counter` for every section from now on. Only the first call
    /// takes effect.
    pub fn register_cycle_counter(counter: CycleCounter) {
        let _ = CYCLE_COUNTER.init(counter);
    }

    /// The clock rate of the registered counter, if one is.
    pub fn cpu_mhz() -> Option<u32> {
        CYCLE_COUNTER.try_get().map(|counter| counter.cpu_mhz)
    }

    #[inline(always)]
    pub(super) fn read_cycles() -> u32 {
        CYCLE_COUNTER
            .try_get()
            .map_or(0, |counter| (counter.read)())
    }

    pub(super) fn record(section: Section, cycles: u32) {
        BARO_RENDER_PROFILE[section.index()].add(cycles);
    }

    /// Zero every section's totals.
    pub fn reset() {
        BARO_RENDER_PROFILE.iter().for_each(Counter::clear);
    }

    /// Every section's totals since the last [`reset`].
    pub fn snapshot() -> ProfileTotals {
        ProfileTotals {
            totals: core::array::from_fn(|index| BARO_RENDER_PROFILE[index].total()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate alloc;
    use alloc::string::ToString;

    #[test]
    fn every_section_is_listed_once_in_its_own_slot() {
        for (index, section) in Section::ALL.into_iter().enumerate() {
            assert_eq!(section.index(), index);
            assert!(!section.name().contains(' '));
        }
    }

    #[test]
    fn calls_and_cycles_add_up_per_section() {
        let mut totals = ProfileTotals::default();
        totals.record(Section::Arc, 100);
        totals.record(Section::Arc, 250);
        totals.record(Section::Text, 7);
        assert_eq!(
            totals.get(Section::Arc),
            SectionTotal {
                calls: 2,
                cycles: 350
            }
        );
        assert_eq!(totals.get(Section::Text).calls, 1);
        assert_eq!(totals.get(Section::Disc), SectionTotal::default());
    }

    #[test]
    fn cycles_add_up_past_what_32_bits_hold() {
        let mut totals = ProfileTotals::default();
        totals.record(Section::Send, u32::MAX);
        totals.record(Section::Send, u32::MAX);
        assert_eq!(totals.get(Section::Send).cycles, 2 * u64::from(u32::MAX));
    }

    #[test]
    fn a_report_divides_by_the_frames() {
        let mut totals = ProfileTotals::default();
        for _ in 0..4 {
            totals.record(Section::Disc, 240_000);
        }
        totals.record(Section::Clear, 3);
        let report = totals.per_frame(2, 240);
        assert_eq!(report.calls(Section::Disc), 2);
        assert_eq!(report.cycles(Section::Disc), 480_000);
        assert_eq!(report.nanos(Section::Disc), Some(2_000_000));
        // One call over two frames rounds up to one per frame.
        assert_eq!(report.calls(Section::Clear), 1);
    }

    #[test]
    fn a_report_of_no_frames_counts_as_one() {
        let mut totals = ProfileTotals::default();
        totals.record(Section::Line, 10);
        assert_eq!(totals.per_frame(0, 240).cycles(Section::Line), 10);
    }

    #[test]
    fn a_report_without_a_clock_rate_has_no_time() {
        let mut totals = ProfileTotals::default();
        totals.record(Section::Line, 10);
        assert_eq!(totals.per_frame(1, 0).nanos(Section::Line), None);
    }

    #[test]
    fn the_report_reads_as_one_line_per_section() {
        let mut totals = ProfileTotals::default();
        totals.record(Section::Arc, 11_300_000);
        totals.record(Section::ArcEdgePixels, 6_600_000);
        let text = totals.per_frame(1, 240).to_string();
        let lines: alloc::vec::Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 1 + SECTION_COUNT);
        assert_eq!(
            lines[0],
            "profile per frame at 240 MHz (sections nest; a parent includes its children)"
        );
        assert_eq!(
            lines[1],
            "clear              0 calls          0 cycles    0.000 ms"
        );
        assert_eq!(
            lines[3],
            "arc                1 calls   11300000 cycles   47.083 ms"
        );
        assert_eq!(
            lines[4],
            "arc-edge           1 calls    6600000 cycles   27.500 ms"
        );
    }

    #[test]
    fn a_marked_section_costs_nothing_without_the_feature() {
        #[cfg(not(feature = "render-profile"))]
        {
            assert_eq!(core::mem::size_of::<SectionGuard>(), 0);
            assert!(!core::mem::needs_drop::<SectionGuard>());
        }
        assert_eq!(section(Section::Chart, || 42), 42);
    }
}
