//! The profiler's global totals, with the `render-profile` feature.
//!
//! An integration test runs in a process of its own, so no other test draws
//! into the totals while these run. The tests share them, so they run as
//! one.
#![cfg(feature = "render-profile")]

use std::sync::atomic::{AtomicU32, Ordering};

use baro_core::diagnostics::render_profile::{
    self, CycleCounter, Section, SectionTotal, enter, register_cycle_counter, reset, snapshot,
};

/// Cycles the fake counter moves on at every read.
const CYCLES_PER_READ: u32 = 10;
const FAKE_CPU_MHZ: u32 = 240;

static FAKE_CYCLES: AtomicU32 = AtomicU32::new(u32::MAX - CYCLES_PER_READ);

/// A counter that moves on a fixed step per read and starts just short of
/// wrapping.
fn fake_counter() -> u32 {
    FAKE_CYCLES.fetch_add(CYCLES_PER_READ, Ordering::Relaxed)
}

#[test]
fn sections_add_their_calls_and_cycles_to_the_global_totals() {
    register_cycle_counter(CycleCounter {
        read: fake_counter,
        cpu_mhz: FAKE_CPU_MHZ,
    });
    assert_eq!(render_profile::cpu_mhz(), Some(FAKE_CPU_MHZ));
    reset();

    // The first section reads the counter on both sides of its wrap.
    {
        let _outer = enter(Section::Arc);
        let _inner = enter(Section::ArcEdgePixels);
    }
    assert_eq!(render_profile::section(Section::Text, || 7), 7);

    let totals = snapshot();
    // Reads: arc start, edge start, edge end, arc end.
    assert_eq!(
        totals.get(Section::ArcEdgePixels),
        SectionTotal {
            calls: 1,
            cycles: u64::from(CYCLES_PER_READ)
        }
    );
    assert_eq!(
        totals.get(Section::Arc),
        SectionTotal {
            calls: 1,
            cycles: u64::from(3 * CYCLES_PER_READ)
        }
    );
    assert_eq!(totals.get(Section::Text).calls, 1);
    assert_eq!(totals.get(Section::Disc), SectionTotal::default());

    reset();
    assert_eq!(snapshot().get(Section::Arc), SectionTotal::default());
}
