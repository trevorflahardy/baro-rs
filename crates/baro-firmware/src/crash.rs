//! What survives a crash: the panic message, kept across the reboot, and the
//! chip's reset reason in the terms `baro-core` uses.
//!
//! The record lives in RTC fast memory, which a software reset leaves alone
//! and esp-hal zeroes only on power-on. It is made of atomics, so storing and
//! reading it needs no lock and no `unsafe`, and works from a panic handler.
//! What the bytes mean is decided by `baro_core::diagnostics::panic_record`.

use baro_core::diagnostics::{
    PANIC_MESSAGE_CAPACITY, PANIC_RECORD_MAGIC, PanicMessage, PanicText, ResetCause, panic_record,
};
use esp_hal::ram;
use esp_hal::rtc_cntl::SocResetReason;
use portable_atomic::{AtomicU8, AtomicU32, Ordering};

/// Value of the marker while no complete record is stored.
const NO_RECORD: u32 = 0;

#[ram(unstable(rtc_fast, persistent))]
static RECORD_MAGIC: AtomicU32 = AtomicU32::new(NO_RECORD);

#[ram(unstable(rtc_fast, persistent))]
static RECORD_LEN: AtomicU32 = AtomicU32::new(0);

#[ram(unstable(rtc_fast, persistent))]
static RECORD_TEXT: [AtomicU8; PANIC_MESSAGE_CAPACITY] =
    [const { AtomicU8::new(0) }; PANIC_MESSAGE_CAPACITY];

/// Keep `text` for the next boot. The marker is written last, so a reset in
/// the middle leaves no record instead of half of one.
pub fn store_panic(text: &PanicText) {
    RECORD_MAGIC.store(NO_RECORD, Ordering::SeqCst);
    let bytes = text.as_bytes();
    for (slot, byte) in RECORD_TEXT.iter().zip(bytes) {
        slot.store(*byte, Ordering::Relaxed);
    }
    let len = u32::try_from(bytes.len()).unwrap_or(0);
    RECORD_LEN.store(len, Ordering::SeqCst);
    RECORD_MAGIC.store(PANIC_RECORD_MAGIC, Ordering::SeqCst);
}

/// The panic message stored before the last reset, if there is one. The
/// record is cleared, so each panic is reported by one boot only.
pub fn take_panic() -> Option<PanicMessage> {
    let magic = RECORD_MAGIC.swap(NO_RECORD, Ordering::SeqCst);
    let len = RECORD_LEN.load(Ordering::SeqCst);
    let bytes = RECORD_TEXT.iter().map(|slot| slot.load(Ordering::Relaxed));
    panic_record::decode(magic, len, bytes)
}

/// Translate the chip's reset reason. `panic_recorded` tells a reboot by the
/// panic handler apart from any other software reset.
pub fn reset_cause(reason: Option<SocResetReason>, panic_recorded: bool) -> Option<ResetCause> {
    let cause = match reason? {
        SocResetReason::ChipPowerOn => ResetCause::PowerOn,
        SocResetReason::CoreSw | SocResetReason::CpuSw => ResetCause::Software,
        SocResetReason::CoreDeepSleep => ResetCause::DeepSleep,
        SocResetReason::CoreMwdt0
        | SocResetReason::CoreMwdt1
        | SocResetReason::CoreRtcWdt
        | SocResetReason::CpuMwdt0
        | SocResetReason::CpuMwdt1
        | SocResetReason::CpuRtcWdt
        | SocResetReason::SysRtcWdt
        | SocResetReason::SysSuperWdt => ResetCause::Watchdog,
        SocResetReason::SysBrownOut => ResetCause::Brownout,
        SocResetReason::CoreUsbUart | SocResetReason::CoreUsbJtag => ResetCause::Usb,
        SocResetReason::SysClkGlitch | SocResetReason::CorePwrGlitch => ResetCause::Glitch,
        SocResetReason::CoreEfuseCrc => ResetCause::Other,
    };
    Some(cause.with_panic_record(panic_recorded))
}
