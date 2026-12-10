//! In-house driver for QSPI AMOLED panels on the SH8601 / CO5300 controllers.
//!
//! The panel is written in two kinds of frames, each framed by a software
//! chip-select so a long pixel stream can span several DMA transfers:
//!
//! - register writes: opcode 0x02, `0x00 RR 00` address, parameters, all on
//!   one data line;
//! - pixel writes: opcode 0x32 and `0x00 2C 00` on one line, then RGB565
//!   big-endian pixel data on four lines.
//!
//! Pixels are staged into DMA buffers in internal RAM (the framebuffer lives
//! in PSRAM, which this DMA path does not read), one transfer per
//! [`QspiAmoled::chunk_bytes`] bytes. There are two buffers: while one is on
//! the wire the next chunk is byte-swapped into the other, so a flush takes
//! about as long as the slower of the wire and the staging, not their sum.
//!
//! The framebuffer writes whole rows through [`PanelRows`]. `DrawTarget` is
//! implemented through `fill_contiguous` only. Drawing single pixels is
//! refused: every caller goes through the PSRAM framebuffer, and the CO5300
//! cannot address a one-pixel window anyway.
//!
//! # Use on the main board (`hardware/`)
//!
//! The main board reserves the same GPIOs for a bare 1.43" 466x466 panel but
//! carries no display connector (`hardware/src/sections/Display.tsx`). Before
//! this driver serves that board, confirm on the panel in hand:
//!
//! - the controller answers the ID read as a CO5300 (or pin it, as
//!   `AMOLED_CONTROLLER` does in the board module);
//! - the column offset and the even-aligned window rule match this panel's
//!   glass, not only the controller;
//! - which supply rails need sequencing or an enable GPIO before reset is
//!   released; this driver only toggles reset;
//! - orientation and brightness range, by eye on the bench.

mod commands;
mod controller;
mod identify;

use alloc::vec;
use core::iter::repeat_n;

use baro_core::display_manager::PanelBrightness;
use baro_core::framebuffer::PanelRows;
use embassy_time::Timer;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use esp_hal::Blocking;
use esp_hal::dma::DmaTxBuf;
use esp_hal::gpio::Output;
use esp_hal::spi::master::{Address, Command, DataMode, SpiDma, SpiDmaTransfer};
use thiserror_no_std::Error;

use commands::{
    CASET, MADCTL, MADCTL_RGB, OPCODE_WRITE_COMMAND, OPCODE_WRITE_PIXELS, PASET, PIXFMT,
    PIXFMT_RGB565, RAMWR, REGISTER_ADDRESS_SHIFT_BITS, WDBRIGHTNESSVALNOR,
};
pub use controller::{ControllerChoice, PanelController};
pub use identify::{hardware_reset, identify_controller};

/// RGB565 pixels take two bytes on the wire.
const BYTES_PER_PIXEL: usize = 2;

/// Brightness level at which the panel emits no light.
const BRIGHTNESS_OFF: u8 = 0;

/// Neither frame kind uses dummy cycles.
const NO_DUMMY_CYCLES: u8 = 0;

/// Failure while talking to the panel.
#[derive(Debug, Error)]
pub enum AmoledError {
    #[error("QSPI transfer failed: {0:?}")]
    Spi(esp_hal::spi::Error),

    #[error("window does not start and end on the controller's pixel alignment")]
    UnalignedWindow,

    #[error("window extends past the panel")]
    OutOfBounds,

    #[error("drawing single pixels is not supported; draw through a framebuffer")]
    PixelDrawUnsupported,

    #[error("the bus or a pixel buffer was lost by an earlier failed transfer")]
    BusUnavailable,
}

/// A pixel transfer on the wire; it owns the bus and its buffer until done.
type PixelTransfer = SpiDmaTransfer<'static, Blocking, DmaTxBuf>;

/// A QSPI AMOLED panel on a DMA-capable SPI bus.
pub struct QspiAmoled {
    /// The bus; taken out while a pixel transfer owns it.
    spi: Option<SpiDma<'static, Blocking>>,
    cs: Output<'static>,
    controller: PanelController,
    size: Size,
    /// The two pixel buffers; each is taken out while it is being filled or
    /// is on the wire.
    pixel_buffers: [Option<DmaTxBuf>; 2],
    /// Pixel bytes per transfer: what both buffers hold, in whole pixels.
    chunk_bytes: usize,
}

impl QspiAmoled {
    /// Wrap an already reset panel.
    ///
    /// `spi` needs its own buffers for register writes, which carry a few
    /// parameter bytes. Pixels go through `pixel_buffers`, in transfers of
    /// the smaller one's size rounded down to whole pixels.
    pub fn new(
        spi: SpiDma<'static, Blocking>,
        cs: Output<'static>,
        controller: PanelController,
        size: Size,
        pixel_buffers: [DmaTxBuf; 2],
    ) -> Self {
        let capacity = pixel_buffers
            .iter()
            .map(DmaTxBuf::capacity)
            .min()
            .unwrap_or_default();
        Self {
            spi: Some(spi),
            cs,
            controller,
            size,
            pixel_buffers: pixel_buffers.map(Some),
            chunk_bytes: capacity / BYTES_PER_PIXEL * BYTES_PER_PIXEL,
        }
    }

    /// Run the pixel-format setup and the controller's init sequence, blank
    /// the panel, then set `brightness`.
    ///
    /// Panel memory holds arbitrary pixels after power-up, so it is cleared
    /// with the brightness at zero rather than shown until the first frame.
    pub async fn init(&mut self, brightness: u8) -> Result<(), AmoledError> {
        // Sent ahead of the vendor table by `panel_sh8601_init()` in
        // Waveshare's `esp_lcd_sh8601.c`.
        self.write_register(MADCTL, &[MADCTL_RGB])?;
        self.write_register(PIXFMT, &[PIXFMT_RGB565])?;

        for step in self.controller.init_sequence() {
            self.write_register(step.command, step.params)?;
            Timer::after_millis(step.delay_ms).await;
        }
        self.set_brightness(BRIGHTNESS_OFF)?;
        self.clear_to_black()?;
        self.set_brightness(brightness)
    }

    /// Fill the whole panel with black.
    fn clear_to_black(&mut self) -> Result<(), AmoledError> {
        let whole_panel = Rectangle::new(Point::zero(), self.size);
        let black_row = vec![Rgb565::BLACK.into_storage(); self.size.width as usize];
        self.write_rows(
            &whole_panel,
            repeat_n(black_row.as_slice(), self.size.height as usize),
        )
    }

    /// Controller this panel was initialized as.
    pub fn controller(&self) -> PanelController {
        self.controller
    }

    /// Largest pixel payload sent in one DMA transfer.
    pub fn chunk_bytes(&self) -> usize {
        self.chunk_bytes
    }

    /// Set the panel brightness, from 0 (off) to 255 (full).
    pub fn set_brightness(&mut self, level: u8) -> Result<(), AmoledError> {
        self.write_register(WDBRIGHTNESSVALNOR, &[level])
    }

    /// Open the window for `area` and stream into it the pixel bytes `stage`
    /// produces.
    ///
    /// `area` must lie on the panel and respect the controller's window
    /// alignment (2 px for the CO5300). `stage` fills the slice it is given
    /// with big-endian RGB565 pixels and returns how many bytes it wrote;
    /// zero ends the stream. Fewer pixels than the area holds leave the rest
    /// of the window untouched.
    fn write_window(
        &mut self,
        area: &Rectangle,
        stage: impl FnMut(&mut [u8]) -> usize,
    ) -> Result<(), AmoledError> {
        let Some(window) = self.window_for(area)? else {
            return Ok(());
        };
        self.set_address_window(&window)?;

        self.cs.set_low();
        let result = self.stream_pixels(stage);
        self.cs.set_high();
        result
    }

    /// Validate `area` and convert it to controller RAM coordinates.
    /// `None` for an empty area, which needs no transfer.
    fn window_for(&self, area: &Rectangle) -> Result<Option<RamWindow>, AmoledError> {
        let Some(bottom_right) = area.bottom_right() else {
            return Ok(None);
        };
        if area.intersection(&self.bounding_box()) != *area {
            return Err(AmoledError::OutOfBounds);
        }
        let alignment = i32::from(self.controller.window_alignment_px());
        let aligned = |value: i32| value % alignment == 0;
        let top_left = area.top_left;
        if !aligned(top_left.x)
            || !aligned(top_left.y)
            || !aligned(bottom_right.x + 1)
            || !aligned(bottom_right.y + 1)
        {
            return Err(AmoledError::UnalignedWindow);
        }
        let offset = i32::from(self.controller.column_offset_px());
        Ok(Some(RamWindow {
            first_column: clamp_to_u16(top_left.x + offset),
            last_column: clamp_to_u16(bottom_right.x + offset),
            first_row: clamp_to_u16(top_left.y),
            last_row: clamp_to_u16(bottom_right.y),
        }))
    }

    fn set_address_window(&mut self, window: &RamWindow) -> Result<(), AmoledError> {
        self.write_register(
            CASET,
            &address_range(window.first_column, window.last_column),
        )?;
        self.write_register(PASET, &address_range(window.first_row, window.last_row))
    }

    /// Send what `stage` produces in buffer-sized transfers while CS is held
    /// low. Only the first transfer carries the memory-write command; the
    /// rest continue the same frame.
    ///
    /// The next chunk is staged while the one before is on the wire.
    fn stream_pixels(
        &mut self,
        mut stage: impl FnMut(&mut [u8]) -> usize,
    ) -> Result<(), AmoledError> {
        let mut in_flight: Option<PixelTransfer> = None;
        let mut header = Some(memory_write_header());

        let result = loop {
            let Some(mut staging) = self.idle_buffer() else {
                break Err(AmoledError::BusUnavailable);
            };
            let filled = stage(&mut staging.as_mut_slice()[..self.chunk_bytes]);
            // The transfer before used the bus while this chunk was staged;
            // it has to be off the wire before the next one starts.
            self.finish(in_flight.take());
            if filled == 0 {
                self.return_buffer(staging);
                break Ok(());
            }
            let Some(spi) = self.spi.take() else {
                self.return_buffer(staging);
                break Err(AmoledError::BusUnavailable);
            };
            staging.set_length(filled);
            let (command, address) = header.take().unwrap_or((Command::None, Address::None));
            match spi.half_duplex_write_buffer(
                DataMode::Quad,
                command,
                address,
                NO_DUMMY_CYCLES,
                filled,
                staging,
            ) {
                Ok(transfer) => in_flight = Some(transfer),
                Err((error, spi, unsent)) => {
                    self.spi = Some(spi);
                    self.return_buffer(unsent);
                    break Err(AmoledError::Spi(error));
                }
            }
        };
        self.finish(in_flight);
        result
    }

    /// Wait for a pixel transfer to leave the wire and take back the bus
    /// and the buffer it held.
    fn finish(&mut self, transfer: Option<PixelTransfer>) {
        if let Some(transfer) = transfer {
            let (spi, sent) = transfer.wait();
            self.spi = Some(spi);
            self.return_buffer(sent);
        }
    }

    /// A pixel buffer that is not on the wire.
    fn idle_buffer(&mut self) -> Option<DmaTxBuf> {
        self.pixel_buffers.iter_mut().find_map(Option::take)
    }

    fn return_buffer(&mut self, buffer: DmaTxBuf) {
        if let Some(slot) = self.pixel_buffers.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(buffer);
        }
    }

    /// Write one register with its parameters in its own CS frame.
    fn write_register(&mut self, register: u8, params: &[u8]) -> Result<(), AmoledError> {
        let Some(spi) = self.spi.as_mut() else {
            return Err(AmoledError::BusUnavailable);
        };
        self.cs.set_low();
        let result = spi.half_duplex_write(
            DataMode::SingleTwoDataLines,
            Command::_8Bit(
                u16::from(OPCODE_WRITE_COMMAND),
                DataMode::SingleTwoDataLines,
            ),
            register_address(register),
            NO_DUMMY_CYCLES,
            params,
        );
        self.cs.set_high();
        result.map_err(AmoledError::Spi)
    }
}

/// An address window in controller RAM coordinates (inclusive bounds).
struct RamWindow {
    first_column: u16,
    last_column: u16,
    first_row: u16,
    last_row: u16,
}

/// The 24-bit address phase that carries `register`.
fn register_address(register: u8) -> Address {
    Address::_24Bit(
        u32::from(register) << REGISTER_ADDRESS_SHIFT_BITS,
        DataMode::SingleTwoDataLines,
    )
}

/// Command and address phases that open a pixel write.
fn memory_write_header() -> (Command, Address) {
    (
        Command::_8Bit(u16::from(OPCODE_WRITE_PIXELS), DataMode::SingleTwoDataLines),
        register_address(RAMWR),
    )
}

/// CASET / PASET parameters: start and end, each big-endian.
fn address_range(first: u16, last: u16) -> [u8; 4] {
    let [first_high, first_low] = first.to_be_bytes();
    let [last_high, last_low] = last.to_be_bytes();
    [first_high, first_low, last_high, last_low]
}

/// Window coordinates are checked against the panel first, so this never
/// actually clamps.
fn clamp_to_u16(value: i32) -> u16 {
    u16::try_from(value.max(0)).unwrap_or(u16::MAX)
}

/// Copy as many pixels as fit into `staging`, big-endian; returns the number
/// of bytes filled.
fn stage_pixels(staging: &mut [u8], pixels: &mut impl Iterator<Item = Rgb565>) -> usize {
    let mut filled = 0;
    let (slots, _) = staging.as_chunks_mut::<BYTES_PER_PIXEL>();
    for slot in slots {
        let Some(pixel) = pixels.next() else {
            break;
        };
        *slot = pixel.into_storage().to_be_bytes();
        filled += BYTES_PER_PIXEL;
    }
    filled
}

/// Rows of native RGB565 words on their way into transfer buffers: a row
/// may end in one buffer and go on in the next.
struct RowStager<'a, I> {
    rows: I,
    /// What is left of the row being staged.
    rest: &'a [u16],
}

impl<'a, I> RowStager<'a, I>
where
    I: Iterator<Item = &'a [u16]>,
{
    fn new(rows: I) -> Self {
        Self { rows, rest: &[] }
    }

    /// Copy as many pixels as fit into `staging`, big-endian; returns the
    /// number of bytes filled.
    fn stage(&mut self, staging: &mut [u8]) -> usize {
        let (slots, _) = staging.as_chunks_mut::<BYTES_PER_PIXEL>();
        let mut filled_pixels = 0;
        while filled_pixels < slots.len() {
            if self.rest.is_empty() {
                match self.rows.next() {
                    Some(row) => self.rest = row,
                    None => break,
                }
                continue;
            }
            let count = self.rest.len().min(slots.len() - filled_pixels);
            let (now, later) = self.rest.split_at(count);
            for (slot, pixel) in slots[filled_pixels..filled_pixels + count]
                .iter_mut()
                .zip(now)
            {
                *slot = pixel.to_be_bytes();
            }
            filled_pixels += count;
            self.rest = later;
        }
        filled_pixels * BYTES_PER_PIXEL
    }
}

impl PanelRows for QspiAmoled {
    type Error = AmoledError;

    fn write_rows<'a, I>(&mut self, area: &Rectangle, rows: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = &'a [u16]>,
    {
        let mut stager = RowStager::new(rows);
        self.write_window(area, |staging| stager.stage(staging))
    }
}

impl PanelBrightness for QspiAmoled {
    fn set_panel_brightness(&mut self, value: u8) -> Result<(), Self::Error> {
        self.set_brightness(value)
    }
}

impl OriginDimensions for QspiAmoled {
    fn size(&self) -> Size {
        self.size
    }
}

impl DrawTarget for QspiAmoled {
    type Color = Rgb565;
    type Error = AmoledError;

    fn draw_iter<I>(&mut self, _pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        Err(AmoledError::PixelDrawUnsupported)
    }

    fn fill_contiguous<I>(&mut self, area: &Rectangle, colors: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Self::Color>,
    {
        let visible = area.intersection(&self.bounding_box());
        if visible == *area {
            let mut colors = colors.into_iter();
            return self.write_window(area, |staging| stage_pixels(staging, &mut colors));
        }
        // Partly off the panel: keep only the colours that land on it.
        let mut on_panel = area
            .points()
            .zip(colors)
            .filter(|(point, _)| visible.contains(*point))
            .map(|(_, color)| color);
        self.write_window(&visible, |staging| stage_pixels(staging, &mut on_panel))
    }
}
