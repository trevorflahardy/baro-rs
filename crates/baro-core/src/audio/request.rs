//! How tasks ask for a sound.
//!
//! Policy: **drop, never queue.** A sound is only meaningful at the moment
//! it is asked for, so a backlog of chimes playing late would be worse than
//! silence. A request made while the speaker is idle is played; a request
//! made while a sound is playing is discarded when that sound ends (the
//! audio task calls [`discard_pending_requests`] after every playback).

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, Receiver};
use log::debug;

use super::sound::Sound;

/// Requests held for the audio task: one, the next sound to play.
pub const SOUND_REQUEST_CAPACITY: usize = 1;

/// The receiving end the audio task listens on.
pub type SoundRequestReceiver =
    Receiver<'static, CriticalSectionRawMutex, Sound, SOUND_REQUEST_CAPACITY>;

static SOUND_REQUESTS: Channel<CriticalSectionRawMutex, Sound, SOUND_REQUEST_CAPACITY> =
    Channel::new();

/// Ask the audio task to play `sound`. Never blocks.
///
/// On boards without a speaker nobody listens and the request is ignored.
pub fn request_sound(sound: Sound) {
    if SOUND_REQUESTS.try_send(sound).is_err() {
        debug!("Sound {} dropped: another request is pending", sound.name());
    }
}

/// The receiver the audio task waits on.
pub fn sound_request_receiver() -> SoundRequestReceiver {
    SOUND_REQUESTS.receiver()
}

/// Forget requests made while a sound was playing (the drop policy).
pub fn discard_pending_requests() {
    SOUND_REQUESTS.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_beyond_capacity_are_dropped_and_discard_clears() {
        discard_pending_requests();
        request_sound(Sound::HappyChime);
        request_sound(Sound::SadTone);

        let receiver = sound_request_receiver();
        assert_eq!(receiver.try_receive().ok(), Some(Sound::HappyChime));
        assert!(receiver.try_receive().is_err());

        request_sound(Sound::Acknowledge);
        discard_pending_requests();
        assert!(receiver.try_receive().is_err());
    }
}
