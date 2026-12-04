//! Panel reset and controller identification.
//!
//! Both run before the bus is handed to DMA: the ID read is a one-byte
//! half-duplex transfer on a single data line, which the CPU-driven SPI path
//! handles directly.

use embassy_time::Timer;
use esp_hal::Blocking;
use esp_hal::gpio::Output;
use esp_hal::spi::master::{Address, Command, DataMode, Spi};

use super::AmoledError;
use super::commands::{OPCODE_READ_COMMAND, RDID1, REGISTER_ADDRESS_SHIFT_BITS};
use super::controller::PanelController;

/// Reset pulse and settle time, from `panel_sh8601_reset()` in Waveshare's
/// `esp_lcd_sh8601.c` (active-low reset).
const RESET_PULSE_MS: u64 = 10;
const RESET_SETTLE_MS: u64 = 150;

/// The ID read has no dummy cycles between address and data
/// (`SPI_ReadComm` / `SPI_ReadData_Continue` in Waveshare's `read_lcd_id_bsp.c`).
const ID_READ_DUMMY_CYCLES: u8 = 0;

/// Pulse the panel's reset line and wait until it accepts commands.
///
/// On the Waveshare board this line also resets the touch controller, so
/// touch must be initialized after this.
pub async fn hardware_reset(reset: &mut Output<'static>) {
    reset.set_low();
    Timer::after_millis(RESET_PULSE_MS).await;
    reset.set_high();
    Timer::after_millis(RESET_SETTLE_MS).await;
}

/// Read ID1 and classify the controller.
///
/// The read is framed like Waveshare's bit-banged `read_lcd_id()`: opcode
/// 0x03, then `0x00 DA 00`, then one byte clocked back on data line 0 (three
/// wire mode, [`DataMode::Single`]). The caller should run the bus slowly
/// for this; the panel's read timing is far below its write clock.
pub fn identify_controller(
    spi: &mut Spi<'static, Blocking>,
    cs: &mut Output<'static>,
) -> Result<(u8, PanelController), AmoledError> {
    let mut id1 = [0u8; 1];
    cs.set_low();
    let result = spi.half_duplex_read(
        DataMode::Single,
        Command::_8Bit(u16::from(OPCODE_READ_COMMAND), DataMode::Single),
        Address::_24Bit(
            u32::from(RDID1) << REGISTER_ADDRESS_SHIFT_BITS,
            DataMode::Single,
        ),
        ID_READ_DUMMY_CYCLES,
        &mut id1,
    );
    cs.set_high();
    result.map_err(AmoledError::Spi)?;
    Ok((id1[0], PanelController::from_id1(id1[0])))
}
