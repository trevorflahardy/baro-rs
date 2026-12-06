//! Why the chip last reset, in terms a person debugging the device uses.

/// Cause of the reset that started this boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetCause {
    /// Power was applied. The chip can also report a brownout this way.
    PowerOn,
    /// The firmware asked for a reset.
    Software,
    /// The firmware panicked and rebooted itself.
    Panic,
    /// A watchdog timer expired.
    Watchdog,
    /// The supply voltage dipped below the brownout threshold.
    Brownout,
    /// Wake from deep sleep.
    DeepSleep,
    /// Reset through the USB serial/JTAG port (flashing, a monitor).
    Usb,
    /// A clock or power glitch detector fired.
    Glitch,
    /// A cause the chip reports that fits none of the above.
    Other,
}

impl ResetCause {
    /// A software reset that left a panic record behind was a panic: the
    /// panic handler reboots through the same software reset.
    pub const fn with_panic_record(self, panic_recorded: bool) -> Self {
        match (self, panic_recorded) {
            (Self::Software, true) => Self::Panic,
            (cause, _) => cause,
        }
    }

    /// Short lower-case name for logs and the diagnostics page.
    pub const fn label(self) -> &'static str {
        match self {
            Self::PowerOn => "power-on",
            Self::Software => "software",
            Self::Panic => "panic",
            Self::Watchdog => "watchdog",
            Self::Brownout => "brownout",
            Self::DeepSleep => "deep sleep",
            Self::Usb => "USB",
            Self::Glitch => "glitch",
            Self::Other => "other",
        }
    }

    /// Whether this boot followed a fault rather than a deliberate restart.
    pub const fn is_fault(self) -> bool {
        matches!(
            self,
            Self::Panic | Self::Watchdog | Self::Brownout | Self::Glitch
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_software_reset_with_a_panic_record_is_a_panic() {
        assert_eq!(
            ResetCause::Software.with_panic_record(true),
            ResetCause::Panic
        );
        assert_eq!(
            ResetCause::Software.with_panic_record(false),
            ResetCause::Software
        );
    }

    #[test]
    fn a_stale_panic_record_does_not_relabel_other_resets() {
        for cause in [
            ResetCause::PowerOn,
            ResetCause::Watchdog,
            ResetCause::Brownout,
            ResetCause::Usb,
        ] {
            assert_eq!(cause.with_panic_record(true), cause);
        }
    }

    #[test]
    fn faults_are_told_apart_from_deliberate_restarts() {
        assert!(ResetCause::Panic.is_fault());
        assert!(ResetCause::Brownout.is_fault());
        assert!(!ResetCause::PowerOn.is_fault());
        assert!(!ResetCause::Usb.is_fault());
    }
}
