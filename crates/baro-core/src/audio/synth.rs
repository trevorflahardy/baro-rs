//! Incremental sine synthesiser with a linear attack/release envelope.
//!
//! All run-time arithmetic is integer: a 32-bit phase accumulator indexes
//! the compile-time [`SINE_TABLE`], and volume and envelope are Q15 factors.

use super::sine::{PHASE_TO_INDEX_SHIFT, SINE_PEAK, SINE_TABLE};
use super::sound::{Note, Sound};

/// Bytes per rendered sample (signed 16-bit).
pub const BYTES_PER_SAMPLE: usize = core::mem::size_of::<i16>();

/// Fade-in at the start of every note, so it does not click.
const ATTACK_MS: u32 = 5;

/// Fade-out at the end of every note; slightly longer than the attack so
/// notes ring off rather than stop.
const RELEASE_MS: u32 = 12;

/// Fixed-point unit for volume and envelope factors.
const Q15_SHIFT: u32 = 15;
const Q15_ONE: i32 = 1 << Q15_SHIFT;

/// Milliseconds per second, for envelope lengths in samples.
const MS_PER_SEC: u32 = 1_000;

/// Output level as a percentage of full scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume(u8);

impl Volume {
    pub const MAX_PERCENT: u8 = 100;

    /// `percent` is clamped to [`Self::MAX_PERCENT`].
    pub const fn from_percent(percent: u8) -> Self {
        if percent > Self::MAX_PERCENT {
            Self(Self::MAX_PERCENT)
        } else {
            Self(percent)
        }
    }

    pub const fn percent(self) -> u8 {
        self.0
    }

    /// Peak sample magnitude this volume allows.
    pub const fn peak_amplitude(self) -> i32 {
        SINE_PEAK * self.0 as i32 / Self::MAX_PERCENT as i32
    }
}

/// Renders a [`Sound`] into PCM a chunk at a time.
pub struct Synth {
    notes: &'static [Note],
    next_note: usize,
    current: NoteVoice,
    sample_rate_hz: u32,
    peak_amplitude: i32,
}

impl Synth {
    pub fn new(sound: Sound, sample_rate_hz: u32, volume: Volume) -> Self {
        Self {
            notes: sound.notes(),
            next_note: 0,
            current: NoteVoice::FINISHED,
            sample_rate_hz,
            peak_amplitude: volume.peak_amplitude(),
        }
    }

    /// The next sample, or `None` once the sound is over.
    pub fn next_sample(&mut self) -> Option<i16> {
        while self.current.is_finished() {
            let note = self.notes.get(self.next_note)?;
            self.next_note += 1;
            self.current = NoteVoice::new(*note, self.sample_rate_hz);
        }
        Some(self.current.next_sample(self.peak_amplitude))
    }

    /// Fill `out` from the start; returns how many samples were written
    /// (fewer than `out.len()` only when the sound ends).
    pub fn fill(&mut self, out: &mut [i16]) -> usize {
        let mut written = 0;
        for slot in out.iter_mut() {
            let Some(sample) = self.next_sample() else {
                break;
            };
            *slot = sample;
            written += 1;
        }
        written
    }

    /// Fill `out` with little-endian samples; returns bytes written, always
    /// a multiple of [`BYTES_PER_SAMPLE`]. A trailing odd byte is left alone.
    pub fn fill_le_bytes(&mut self, out: &mut [u8]) -> usize {
        let mut written = 0;
        for slot in out.as_chunks_mut::<BYTES_PER_SAMPLE>().0 {
            let Some(sample) = self.next_sample() else {
                break;
            };
            *slot = sample.to_le_bytes();
            written += BYTES_PER_SAMPLE;
        }
        written
    }
}

/// Playback state of the note being rendered.
struct NoteVoice {
    position: u32,
    length: u32,
    attack: u32,
    release: u32,
    phase: u32,
    phase_step: u32,
    is_rest: bool,
}

impl NoteVoice {
    const FINISHED: Self = Self {
        position: 0,
        length: 0,
        attack: 0,
        release: 0,
        phase: 0,
        phase_step: 0,
        is_rest: true,
    };

    fn new(note: Note, sample_rate_hz: u32) -> Self {
        let length = note.sample_count(sample_rate_hz);
        // Short notes split their length between attack and release.
        let attack = ms_to_samples(ATTACK_MS, sample_rate_hz).min(length / 2);
        let release = ms_to_samples(RELEASE_MS, sample_rate_hz).min(length - attack);
        Self {
            position: 0,
            length,
            attack,
            release,
            phase: 0,
            phase_step: phase_step(note.frequency_hz, sample_rate_hz),
            is_rest: note.is_rest(),
        }
    }

    fn is_finished(&self) -> bool {
        self.position >= self.length
    }

    /// Only called while `!is_finished()`.
    fn next_sample(&mut self, peak_amplitude: i32) -> i16 {
        let envelope = self.envelope_q15();
        let wave = if self.is_rest {
            0
        } else {
            i32::from(SINE_TABLE[(self.phase >> PHASE_TO_INDEX_SHIFT) as usize])
        };
        self.phase = self.phase.wrapping_add(self.phase_step);
        self.position += 1;

        // |wave| and peak are both <= i16::MAX, so every product fits an i32
        // and the result fits an i16.
        let scaled = (wave * peak_amplitude) >> Q15_SHIFT;
        let shaped = (scaled * envelope) >> Q15_SHIFT;
        shaped.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    }

    /// Linear ramp up over the attack and down over the release, reaching
    /// exactly zero on the first and last sample of the note.
    fn envelope_q15(&self) -> i32 {
        let samples_after_this = self.length - 1 - self.position;
        let rising = ramp_q15(self.position, self.attack);
        let falling = ramp_q15(samples_after_this, self.release);
        rising.min(falling)
    }
}

/// `step / steps` as a Q15 factor, saturating at one.
fn ramp_q15(step: u32, steps: u32) -> i32 {
    if steps == 0 || step >= steps {
        return Q15_ONE;
    }
    // step < steps, and ramps are a few hundred samples at most.
    i32::try_from(u64::from(step) * Q15_ONE as u64 / u64::from(steps)).unwrap_or(Q15_ONE)
}

fn ms_to_samples(ms: u32, sample_rate_hz: u32) -> u32 {
    ms * sample_rate_hz / MS_PER_SEC
}

/// Phase increment per sample for `frequency_hz`: one full 32-bit wrap is
/// one cycle. Frequencies at or above the sample rate are silenced.
fn phase_step(frequency_hz: u16, sample_rate_hz: u32) -> u32 {
    if sample_rate_hz == 0 {
        return 0;
    }
    let step = (u64::from(frequency_hz) << u32::BITS) / u64::from(sample_rate_hz);
    u32::try_from(step).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec;
    use std::vec::Vec;

    use super::*;
    use crate::audio::VOICE_SAMPLE_RATE_HZ;

    /// Chunk size for the incremental-rendering tests; deliberately not a
    /// divisor of any note length.
    const CHUNK_SAMPLES: usize = 97;

    /// Largest sample magnitude still counted as "near zero" at a note edge.
    const EDGE_TOLERANCE: i32 = 64;

    /// Share of the volume's peak a sounding note must reach. The table is
    /// sampled, so the true crest can fall between entries.
    const MIN_PEAK_PERCENT_OF_VOLUME: i32 = 90;

    fn render(sound: Sound, volume: Volume) -> Vec<i16> {
        let mut synth = Synth::new(sound, VOICE_SAMPLE_RATE_HZ, volume);
        let mut samples = Vec::new();
        let mut chunk = [0i16; CHUNK_SAMPLES];
        loop {
            let written = synth.fill(&mut chunk);
            if written == 0 {
                return samples;
            }
            samples.extend_from_slice(&chunk[..written]);
        }
    }

    #[test]
    fn sample_count_matches_duration() {
        for &sound in Sound::ALL {
            let samples = render(sound, Volume::from_percent(Volume::MAX_PERCENT));
            let expected = u64::from(sound.duration_ms()) * u64::from(VOICE_SAMPLE_RATE_HZ)
                / u64::from(MS_PER_SEC);
            assert_eq!(samples.len() as u64, expected, "{}", sound.name());
            assert_eq!(
                samples.len() as u32,
                sound.sample_count(VOICE_SAMPLE_RATE_HZ)
            );
        }
    }

    #[test]
    fn output_stays_within_volume_bounds() {
        for percent in [0, 25, 60, Volume::MAX_PERCENT] {
            let volume = Volume::from_percent(percent);
            let peak = volume.peak_amplitude();
            for &sound in Sound::ALL {
                let loudest = render(sound, volume)
                    .iter()
                    .map(|&s| i32::from(s).abs())
                    .max()
                    .unwrap_or(0);
                assert!(loudest <= peak, "{} at {percent}%", sound.name());
            }
        }
        assert_eq!(Volume::from_percent(u8::MAX).percent(), Volume::MAX_PERCENT);
        assert!(
            render(Sound::HappyChime, Volume::from_percent(0))
                .iter()
                .all(|&s| s == 0)
        );
    }

    #[test]
    fn every_note_starts_and_ends_near_zero() {
        let volume = Volume::from_percent(Volume::MAX_PERCENT);
        for &sound in Sound::ALL {
            let samples = render(sound, volume);
            let mut start = 0usize;
            for note in sound.notes() {
                let len = note.sample_count(VOICE_SAMPLE_RATE_HZ) as usize;
                let first = i32::from(samples[start]);
                let last = i32::from(samples[start + len - 1]);
                assert!(first.abs() <= EDGE_TOLERANCE, "{} note start", sound.name());
                assert!(last.abs() <= EDGE_TOLERANCE, "{} note end", sound.name());
                start += len;
            }
        }
    }

    #[test]
    fn notes_reach_their_volume_between_the_edges() {
        let volume = Volume::from_percent(Volume::MAX_PERCENT);
        let loudest = render(Sound::HappyChime, volume)
            .iter()
            .map(|&s| i32::from(s).abs())
            .max()
            .unwrap_or(0);
        let floor =
            volume.peak_amplitude() * MIN_PEAK_PERCENT_OF_VOLUME / i32::from(Volume::MAX_PERCENT);
        assert!(loudest > floor);
    }

    #[test]
    fn rests_are_silent() {
        let samples = render(Sound::SadTone, Volume::from_percent(Volume::MAX_PERCENT));
        let mut start = 0usize;
        let mut rests_seen = 0;
        for note in Sound::SadTone.notes() {
            let len = note.sample_count(VOICE_SAMPLE_RATE_HZ) as usize;
            if note.is_rest() {
                assert!(samples[start..start + len].iter().all(|&s| s == 0));
                rests_seen += 1;
            }
            start += len;
        }
        assert!(rests_seen > 0);
    }

    #[test]
    fn byte_output_is_little_endian_and_matches_samples() {
        let volume = Volume::from_percent(Volume::MAX_PERCENT);
        let samples = render(Sound::Acknowledge, volume);

        let mut synth = Synth::new(Sound::Acknowledge, VOICE_SAMPLE_RATE_HZ, volume);
        let mut bytes = vec![0u8; samples.len() * BYTES_PER_SAMPLE + 1];
        let written = synth.fill_le_bytes(&mut bytes);
        assert_eq!(written, samples.len() * BYTES_PER_SAMPLE);
        for (sample, pair) in samples.iter().zip(bytes.as_chunks::<BYTES_PER_SAMPLE>().0) {
            assert_eq!(*sample, i16::from_le_bytes(*pair));
        }
        assert_eq!(synth.fill_le_bytes(&mut bytes), 0);
    }
}
