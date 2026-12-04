//! The vocabulary: each sound is a short sequence of notes.

/// Equal-temperament pitches (A4 = 440 Hz), rounded to whole hertz.
const NOTE_A4_HZ: u16 = 440;
const NOTE_C5_HZ: u16 = 523;
const NOTE_E5_HZ: u16 = 659;
const NOTE_G5_HZ: u16 = 784;
const NOTE_A5_HZ: u16 = 880;
const NOTE_C6_HZ: u16 = 1047;

/// Happy chime: a quick rising C major arpeggio that rings on the top note.
const CHIME_STEP_MS: u16 = 90;
const CHIME_FINAL_MS: u16 = 260;

/// Acknowledge: one short, soft blip.
const BLIP_MS: u16 = 50;

/// Sad tone: a slow falling A minor triad with small gaps, like a sigh.
const SAD_STEP_MS: u16 = 180;
const SAD_GAP_MS: u16 = 60;
const SAD_FINAL_MS: u16 = 420;

const HAPPY_CHIME: &[Note] = &[
    Note::tone(NOTE_C5_HZ, CHIME_STEP_MS),
    Note::tone(NOTE_E5_HZ, CHIME_STEP_MS),
    Note::tone(NOTE_G5_HZ, CHIME_STEP_MS),
    Note::tone(NOTE_C6_HZ, CHIME_FINAL_MS),
];

const ACKNOWLEDGE: &[Note] = &[Note::tone(NOTE_A5_HZ, BLIP_MS)];

const SAD_TONE: &[Note] = &[
    Note::tone(NOTE_E5_HZ, SAD_STEP_MS),
    Note::rest(SAD_GAP_MS),
    Note::tone(NOTE_C5_HZ, SAD_STEP_MS),
    Note::rest(SAD_GAP_MS),
    Note::tone(NOTE_A4_HZ, SAD_FINAL_MS),
];

/// Milliseconds per second, for duration to sample-count conversion.
const MS_PER_SEC: u64 = 1_000;

/// One note: a pitch held for a duration. A frequency of 0 is a rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Note {
    pub frequency_hz: u16,
    pub duration_ms: u16,
}

impl Note {
    /// A sounding note.
    pub const fn tone(frequency_hz: u16, duration_ms: u16) -> Self {
        Self {
            frequency_hz,
            duration_ms,
        }
    }

    /// Silence for `duration_ms`.
    pub const fn rest(duration_ms: u16) -> Self {
        Self {
            frequency_hz: 0,
            duration_ms,
        }
    }

    pub const fn is_rest(&self) -> bool {
        self.frequency_hz == 0
    }

    /// Samples this note lasts at `sample_rate_hz`.
    pub fn sample_count(&self, sample_rate_hz: u32) -> u32 {
        let samples = u64::from(self.duration_ms) * u64::from(sample_rate_hz) / MS_PER_SEC;
        u32::try_from(samples).unwrap_or(u32::MAX)
    }
}

/// Every sound the device can make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// Short happy chime, for a rare moment worth celebrating.
    HappyChime,
    /// Soft blip confirming an action.
    Acknowledge,
    /// Low, falling tone for something gone wrong.
    SadTone,
}

impl Sound {
    /// Every sound, for tools and tests that enumerate them.
    pub const ALL: &'static [Sound] = &[Sound::HappyChime, Sound::Acknowledge, Sound::SadTone];

    pub const fn notes(self) -> &'static [Note] {
        match self {
            Sound::HappyChime => HAPPY_CHIME,
            Sound::Acknowledge => ACKNOWLEDGE,
            Sound::SadTone => SAD_TONE,
        }
    }

    /// Short name for logs.
    pub const fn name(self) -> &'static str {
        match self {
            Sound::HappyChime => "happy chime",
            Sound::Acknowledge => "acknowledge",
            Sound::SadTone => "sad tone",
        }
    }

    /// Total length, rests included.
    pub fn duration_ms(self) -> u32 {
        self.notes()
            .iter()
            .map(|note| u32::from(note.duration_ms))
            .sum()
    }

    /// Samples the synthesiser produces for this sound at `sample_rate_hz`.
    pub fn sample_count(self, sample_rate_hz: u32) -> u32 {
        self.notes()
            .iter()
            .map(|note| note.sample_count(sample_rate_hz))
            .sum()
    }
}
