//! The audio task: plays sounds other tasks ask for with
//! [`baro_core::audio::request_sound`].
//!
//! Playback policy (see `baro_core::audio`): requests that arrive while a
//! sound is playing are dropped, never queued.

use baro_core::audio::{
    Synth, VOICE_SAMPLE_RATE_HZ, Volume, discard_pending_requests, sound_request_receiver,
};
use log::{info, warn};

use crate::drivers::max98357a::Max98357a;

/// Output level of every sound. Kept low: the voice is a character, not an
/// alarm, and a small speaker on a 3.3 V supply distorts near full scale.
const VOICE_VOLUME_PERCENT: u8 = 30;

/// Wait for sound requests and play them one at a time, forever.
pub async fn run(mut speaker: Max98357a) -> ! {
    info!("Audio task started");
    let requests = sound_request_receiver();
    let volume = Volume::from_percent(VOICE_VOLUME_PERCENT);

    loop {
        let sound = requests.receive().await;
        info!("Playing sound: {}", sound.name());
        let synth = Synth::new(sound, VOICE_SAMPLE_RATE_HZ, volume);
        if let Err(e) = speaker.play(synth).await {
            warn!("Sound {} did not play to the end: {}", sound.name(), e);
        }
        discard_pending_requests();
    }
}
