//! MAX98357A I2S class-D amplifier, streamed from the synthesiser over DMA.
//!
//! Figures below are from the MAX98357A/MAX98357B datasheet (Maxim).
//!
//! # Wiring and format
//!
//! The chip needs BCLK, LRCLK and DIN only: it has no MCLK input. The "A"
//! variant expects standard I2S (data one BCLK after the LRCLK edge, left
//! word while LRCLK is low), which is esp-hal's Philips format. LRCLK must be
//! one of 8, 16, 32, 44.1, 48, 88.2 or 96 kHz and BCLK 32, 48 or 64 times
//! LRCLK; 16 kHz with two 16-bit slots gives BCLK = 32 x LRCLK = 512 kHz.
//!
//! # Channel choice
//!
//! SD_MODE both enables the chip and picks what it plays: below 0.16 V it is
//! shut down; through a large pull-up (0.16-0.77 V) it plays (L+R)/2; through
//! a small one (0.77-1.4 V) the right word; driven high (> 1.4 V) the left
//! word. Breakouts usually set (L+R)/2 with a resistor to Vin, but this
//! driver drives SD from a GPIO so it can power the chip down between sounds,
//! and a GPIO at 3.3 V selects the left word.
//!
//! The I2S unit is therefore configured with [`Channels::MONO`]: DMA carries
//! one 16-bit sample per frame and the peripheral repeats it in the right
//! slot. Both words are identical, so the output is the same whichever mode
//! SD_MODE lands in, and the DMA ring holds half as many bytes as stereo.
//!
//! # Power
//!
//! SD is high only while a sound streams. The datasheet's turn-on time is
//! 7 ms typical, 7.5 ms max, so every sound starts with [`LEAD_SILENCE_MS`]
//! of zeros while clocks run, and ends with [`TAIL_SILENCE_MS`] of zeros so
//! the last value the amplifier holds is silence. SD goes low before the
//! clocks stop, the order the datasheet requires for its 256 kHz BCLK mode
//! and a safe one in general. Shutdown current is 0.6 uA typical.
//!
//! # Streaming
//!
//! esp-hal's [`DmaTxStreamBuf`] is a ring of descriptors: the DMA hands each
//! one back as it drains and [`pump`] refills it from the synthesiser. If the
//! task falls a whole ring behind, the DMA stops (an underrun) and the sound
//! is cut short, reported as [`AmplifierError::Underrun`].

use baro_core::audio::{BYTES_PER_SAMPLE, Synth, VOICE_SAMPLE_RATE_HZ};
use embassy_time::{Duration, with_timeout};
use esp_hal::Async;
use esp_hal::dma::{DmaBufError, DmaError, DmaTxStreamBuf};
use esp_hal::gpio::Output;
use esp_hal::i2s::master::{
    Channels, DataFormat, Error as I2sError, I2sTx, I2sTxDmaTransfer, TdmConfig,
};
use esp_hal::time::Rate;
use thiserror_no_std::Error;

/// Bytes in the DMA ring, in internal RAM. At 16 kHz mono 16-bit this is
/// 256 ms of audio: the longest the audio task may be kept off the CPU by
/// other tasks before the sound underruns.
pub const STREAM_BUFFER_BYTES: usize = 8_192;

/// Bytes per DMA descriptor: 32 ms of audio, so the task wakes about 31
/// times a second while a sound plays.
pub const STREAM_CHUNK_BYTES: usize = 1_024;

/// `DmaTxStreamBuf::new` refuses fewer descriptors than this (esp-hal 1.2.3,
/// working around esp-hal issue 2269).
const MIN_STREAM_DESCRIPTORS: usize = 4;

/// Largest buffer one DMA descriptor can describe.
const MAX_DESCRIPTOR_BYTES: usize = 4_095;

// `dma_tx_stream_buffer!` unwraps `DmaTxStreamBuf::new`, which fails only
// when these hold false; checking them here makes that unwrap infallible.
const _: () = assert!(STREAM_BUFFER_BYTES / STREAM_CHUNK_BYTES >= MIN_STREAM_DESCRIPTORS);
const _: () = assert!(STREAM_CHUNK_BYTES <= MAX_DESCRIPTOR_BYTES);
const _: () = assert!(STREAM_BUFFER_BYTES.is_multiple_of(STREAM_CHUNK_BYTES));

/// Zeros clocked out after SD goes high, covering the 7.5 ms max turn-on.
pub const LEAD_SILENCE_MS: u32 = 10;

/// Zeros clocked out after the sound, before the amplifier is shut down.
pub const TAIL_SILENCE_MS: u32 = 10;

/// Longest wait for the DMA to hand back a descriptor or finish. Far above
/// one descriptor (32 ms) or the whole ring (256 ms): reaching it means the
/// I2S unit stopped clocking, and the amplifier is shut down rather than
/// left powered.
const DMA_PROGRESS_TIMEOUT_MS: u64 = 1_000;

/// Milliseconds per second, for silence lengths in bytes.
const MS_PER_SEC: u32 = 1_000;

/// A playback that did not complete.
#[derive(Debug, Error)]
pub enum AmplifierError {
    #[error("I2S link lost after an earlier failure")]
    Unavailable,

    #[error("DMA stream buffer rejected: {0:?}")]
    Buffer(DmaBufError),

    #[error("I2S transfer did not start: {0:?}")]
    Start(I2sError),

    #[error("DMA ran out of samples before the sound ended")]
    Underrun,

    #[error("DMA made no progress within the timeout")]
    Stalled,

    #[error("DMA reported an error: {0:?}")]
    Dma(DmaError),
}

/// The I2S unit configuration the amplifier needs (see the module docs).
pub fn i2s_config() -> TdmConfig {
    TdmConfig::new_tdm_philips()
        .with_sample_rate(Rate::from_hz(VOICE_SAMPLE_RATE_HZ))
        .with_data_format(DataFormat::Data16Channel16)
        .with_channels(Channels::MONO)
}

type Transfer = I2sTxDmaTransfer<'static, Async, DmaTxStreamBuf>;

/// The I2S transmitter and its DMA ring, handed out to a transfer and back.
struct I2sLink {
    tx: I2sTx<'static, Async>,
    buffer: DmaTxStreamBuf,
}

/// The amplifier: an I2S transmitter, its DMA ring and the SD pin.
pub struct Max98357a {
    /// `None` only if a playback failed in a way that lost the link.
    link: Option<I2sLink>,
    /// SD_MODE: high plays, low shuts the chip down.
    shutdown: Output<'static>,
}

impl Max98357a {
    /// `tx` must be configured with [`i2s_config`] and `shutdown` must
    /// already be low.
    pub fn new(
        tx: I2sTx<'static, Async>,
        buffer: DmaTxStreamBuf,
        shutdown: Output<'static>,
    ) -> Self {
        Self {
            link: Some(I2sLink { tx, buffer }),
            shutdown,
        }
    }

    /// Wake the amplifier, stream `synth` to the end and shut it down again.
    /// The amplifier is off when this returns, whatever the result.
    pub async fn play(&mut self, synth: Synth) -> Result<(), AmplifierError> {
        let I2sLink { tx, buffer } = self.link.take().ok_or(AmplifierError::Unavailable)?;
        let mut buffer = restart_ring(buffer)?;
        let mut source = PcmSource::new(synth);
        buffer.push_with(|bytes| source.fill(bytes));

        self.shutdown.set_high();
        let (result, link) = stream(tx, buffer, &mut source, &mut self.shutdown).await;
        self.link = Some(link);
        result
    }
}

/// A fresh ring over the same memory.
///
/// esp-hal keeps the pre-fill position of a `DmaTxStreamBuf` across
/// transfers and never resets it, so reusing one would replay the previous
/// sound. Rebuilding from the same descriptors and bytes starts empty; it
/// cannot fail here because the sizes already passed at boot.
fn restart_ring(buffer: DmaTxStreamBuf) -> Result<DmaTxStreamBuf, AmplifierError> {
    let (descriptors, bytes) = buffer.split();
    DmaTxStreamBuf::new(descriptors, bytes).map_err(AmplifierError::Buffer)
}

/// Run one transfer to completion. Always returns the link and always
/// leaves the amplifier shut down.
async fn stream(
    tx: I2sTx<'static, Async>,
    buffer: DmaTxStreamBuf,
    source: &mut PcmSource,
    shutdown: &mut Output<'static>,
) -> (Result<(), AmplifierError>, I2sLink) {
    let mut transfer = match tx.write(buffer) {
        Ok(transfer) => transfer,
        Err((e, tx, buffer)) => {
            shutdown.set_low();
            return (Err(AmplifierError::Start(e)), I2sLink { tx, buffer });
        }
    };

    let mut result = pump(&mut transfer, source).await;
    if result.is_ok() {
        result = drain(&mut transfer).await;
    }

    shutdown.set_low();
    let (tx, buffer) = transfer.stop();
    (result, I2sLink { tx, buffer })
}

/// Refill descriptors as the DMA hands them back, until the source is spent.
async fn pump(transfer: &mut Transfer, source: &mut PcmSource) -> Result<(), AmplifierError> {
    while !source.is_exhausted() {
        let pushed = if transfer.available_bytes() > 0 {
            transfer.push_with(|bytes| source.fill(bytes))
        } else {
            0
        };
        if pushed == 0 {
            // The ring is full: wait for the DMA to free a descriptor. A
            // "total EOF" here means it already ran dry.
            with_timeout(
                Duration::from_millis(DMA_PROGRESS_TIMEOUT_MS),
                transfer.wait_for_available_async(),
            )
            .await
            .map_err(|_| AmplifierError::Stalled)?
            .map_err(|_| AmplifierError::Underrun)?;
        }
    }
    Ok(())
}

/// Wait until the DMA has sent everything queued.
async fn drain(transfer: &mut Transfer) -> Result<(), AmplifierError> {
    with_timeout(
        Duration::from_millis(DMA_PROGRESS_TIMEOUT_MS),
        transfer.wait_for_done_async(),
    )
    .await
    .map_err(|_| AmplifierError::Stalled)?
    .map_err(AmplifierError::Dma)
}

/// The byte stream sent to the amplifier: lead silence, the sound as
/// little-endian 16-bit mono, then tail silence.
///
/// The tail is stretched so the stream ends on a descriptor boundary:
/// esp-hal 1.2.3 hands a stream descriptor to the DMA only once it is full,
/// so the bytes of a final partial descriptor would never be sent, cutting
/// off the end of the last note's release.
struct PcmSource {
    synth: Synth,
    lead_bytes: usize,
    tail_bytes: usize,
    sound_finished: bool,
    /// Bytes produced so far; the ring starts at descriptor 0, offset 0.
    emitted: usize,
}

impl PcmSource {
    fn new(synth: Synth) -> Self {
        Self {
            synth,
            lead_bytes: silence_bytes(LEAD_SILENCE_MS),
            tail_bytes: 0,
            sound_finished: false,
            emitted: 0,
        }
    }

    fn is_exhausted(&self) -> bool {
        self.sound_finished && self.tail_bytes == 0
    }

    /// Fill `out` from the start; returns bytes written.
    fn fill(&mut self, out: &mut [u8]) -> usize {
        let mut written = write_silence(out, &mut self.lead_bytes);
        if self.lead_bytes == 0 && !self.sound_finished {
            written += self.synth.fill_le_bytes(&mut out[written..]);
            // The synthesiser stops short of a full buffer only at the end.
            if out.len() - written >= BYTES_PER_SAMPLE {
                self.sound_finished = true;
                self.tail_bytes = tail_to_descriptor_boundary(self.emitted + written);
            }
        }
        if self.sound_finished {
            written += write_silence(&mut out[written..], &mut self.tail_bytes);
        }
        self.emitted += written;
        written
    }
}

/// Tail silence after `sound_end` bytes: at least [`TAIL_SILENCE_MS`], then
/// up to the next [`STREAM_CHUNK_BYTES`] boundary.
fn tail_to_descriptor_boundary(sound_end: usize) -> usize {
    let stream_end =
        (sound_end + silence_bytes(TAIL_SILENCE_MS)).next_multiple_of(STREAM_CHUNK_BYTES);
    stream_end - sound_end
}

/// Bytes of silence lasting `ms` at the voice sample rate.
fn silence_bytes(ms: u32) -> usize {
    let samples = VOICE_SAMPLE_RATE_HZ * ms / MS_PER_SEC;
    usize::try_from(samples).unwrap_or(0) * BYTES_PER_SAMPLE
}

/// Write up to `remaining` zero bytes at the start of `out`.
fn write_silence(out: &mut [u8], remaining: &mut usize) -> usize {
    let count = out.len().min(*remaining);
    out[..count].fill(0);
    *remaining -= count;
    count
}
