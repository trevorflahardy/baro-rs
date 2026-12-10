//! The sections of the diagnostics page and their order.

/// One screenful of the diagnostics page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    /// Live reading of every sensor.
    Sensors,
    /// Live accelerometer and gyroscope readings.
    Motion,
    /// Firmware, uptime, reset reason, battery.
    Device,
    /// Which expected I2C devices answered the boot scan.
    Bus,
    /// SD card, Wi-Fi and time.
    Links,
    /// Frame timing and memory.
    Performance,
    /// Message of the panic behind the last reboot.
    LastPanic,
}

impl Section {
    pub(super) const ALL: [Self; 7] = [
        Self::Sensors,
        Self::Motion,
        Self::Device,
        Self::Bus,
        Self::Links,
        Self::Performance,
        Self::LastPanic,
    ];

    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Sensors => "Sensors",
            Self::Motion => "Motion",
            Self::Device => "Device",
            Self::Bus => "I2C bus",
            Self::Links => "Storage and network",
            Self::Performance => "Performance",
            Self::LastPanic => "Last panic",
        }
    }

    /// Position in [`Self::ALL`].
    pub(super) fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|section| *section == self)
            .unwrap_or(0)
    }

    /// The section after this one; the last leads back to the first.
    pub(super) fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepping_visits_every_section_and_wraps() {
        let mut section = Section::Sensors;
        for expected in Section::ALL.iter().skip(1) {
            section = section.next();
            assert_eq!(section, *expected);
        }
        assert_eq!(section.next(), Section::Sensors);
    }
}
