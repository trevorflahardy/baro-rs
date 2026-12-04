//! Wall-clock time source for the FAT filesystem layer.

/// Time source for embedded-sdmmc backed by a Unix timestamp.
pub struct SimpleTimeSource {
    /// Unix timestamp (seconds since 1970-01-01)
    unix_time: core::cell::RefCell<u32>,
}

impl SimpleTimeSource {
    pub fn new(initial_time: u32) -> Self {
        Self {
            unix_time: core::cell::RefCell::new(initial_time),
        }
    }

    /// Update the current Unix time
    pub fn set_time(&self, unix_time: u32) {
        *self.unix_time.borrow_mut() = unix_time;
    }

    /// Get current Unix time
    pub fn get_unix_time(&self) -> u32 {
        *self.unix_time.borrow()
    }
}

impl embedded_sdmmc::TimeSource for SimpleTimeSource {
    fn get_timestamp(&self) -> embedded_sdmmc::Timestamp {
        let unix_time = *self.unix_time.borrow();

        // Convert Unix timestamp to FAT timestamp
        // This is a simplified conversion - for production use a proper datetime library
        const SECONDS_PER_DAY: u32 = 86400;
        const SECONDS_PER_HOUR: u32 = 3600;
        const SECONDS_PER_MINUTE: u32 = 60;

        // Days since Unix epoch (1970-01-01)
        let days_since_epoch = unix_time / SECONDS_PER_DAY;
        let seconds_today = unix_time % SECONDS_PER_DAY;

        // Approximate year calculation (ignoring leap years for simplicity)
        let years_since_1970 = (days_since_epoch / 365).min(255) as u8;
        let days_this_year = days_since_epoch % 365;
        let month = (days_this_year / 30).min(11) as u8;
        let day = (days_this_year % 30) as u8;

        let hours = (seconds_today / SECONDS_PER_HOUR) as u8;
        let minutes = ((seconds_today % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE) as u8;
        let seconds = (seconds_today % SECONDS_PER_MINUTE) as u8;

        embedded_sdmmc::Timestamp {
            year_since_1970: years_since_1970,
            zero_indexed_month: month,
            zero_indexed_day: day,
            hours,
            minutes,
            seconds,
        }
    }
}
