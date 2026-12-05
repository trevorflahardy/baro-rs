//! Voice: a small vocabulary of character sounds and the synthesiser that
//! turns them into PCM.
//!
//! The device is silent unless something matters. Sounds are rare, short and
//! described as note sequences ([`Sound`]) rather than recorded samples, so
//! they cost a few bytes of flash each. [`Synth`] renders one into signed
//! 16-bit mono PCM incrementally, into whatever buffer the caller provides,
//! so the firmware can stream it through a small DMA ring.
//!
//! Any task asks for a sound with [`request_sound`]; the firmware's audio
//! task owns the speaker and plays it. See [`request`] for the policy when a
//! sound is already playing.

mod request;
mod sine;
mod sound;
mod synth;

pub use request::{
    SOUND_REQUEST_CAPACITY, SoundRequestReceiver, discard_pending_requests, request_sound,
    sound_request_receiver,
};
pub use sound::{Note, Sound};
pub use synth::{BYTES_PER_SAMPLE, Synth, Volume};

/// Sample rate every sound is rendered at.
///
/// Chime fundamentals stay below 1.1 kHz, well inside the 8 kHz Nyquist
/// limit, and 16 kHz is one of the rates the MAX98357A accepts.
pub const VOICE_SAMPLE_RATE_HZ: u32 = 16_000;
