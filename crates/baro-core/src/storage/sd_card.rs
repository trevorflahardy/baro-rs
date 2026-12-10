// cSpell: disable
use embedded_sdmmc::{DirEntry, Mode, SdCard, TimeSource, VolumeIdx, VolumeManager};

use crate::config::{
    CONFIG_FILE_MAX_BYTES, DeviceConfig, saved_device_config, saved_network, with_device_config,
    with_network,
};
use crate::storage::Rollup;
use crate::wifi::Credentials;
use log::{debug, error};
use thiserror_no_std::Error;

pub const CONFIG_FILE: &str = "config.bin";
pub const ROLLUP_FILE_1H: &str = "roll_1h.bin";
pub const ROLLUP_FILE_5M: &str = "roll_5m.bin";
pub const ROLLUP_FILE_DAILY: &str = "roll_day.bin";
pub const ROLLUP_FILE_LIFETIME: &str = "lifetime.bin";

#[derive(Debug, Error)]
pub enum SdCardManagerError {
    #[error("SDMMC (SD Card Manager) error: {0:?}")]
    SdmmcError(#[from] embedded_sdmmc::Error<embedded_sdmmc::SdCardError>),

    #[error("Error when parsing postcard data (configuration): {0}")]
    PostcardParseError(#[from] postcard::Error),
}

/// A piece of a file, and how long the whole file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileChunk {
    /// Bytes copied into the caller's buffer.
    pub bytes_read: usize,
    /// Length of the whole file.
    pub file_bytes: u32,
}

/// For NOW, these SD card operations are blocking (as are also the display operations on the same SPI bus),
/// BUT we're going to raw dog it and see if it works okay in practice.
///
/// In the future, we may want to implement async SD card operations, but to do this, the dual mode pin
/// would need to be async, and the embedded_sdmmc would need to be rewritten to be async-compatible.
pub struct SdCardManager<S, D, T>
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: TimeSource,
{
    volume_mgr: VolumeManager<SdCard<S, D>, T, 4, 4, 1>,
}

impl<S, D, T> SdCardManager<S, D, T>
where
    S: embedded_hal::spi::SpiDevice<u8>,
    D: embedded_hal::delay::DelayNs,
    T: TimeSource,
{
    /// Create a new SD card storage manager
    pub fn new(sd_card: SdCard<S, D>, ts: T) -> Self {
        let volume_mgr = VolumeManager::new(sd_card, ts);

        Self { volume_mgr }
    }

    /// The device configuration saved on the card, or `None` when the card
    /// holds none that can be read. Never creates or changes a file.
    pub fn load_device_config(&self) -> Result<Option<DeviceConfig>, SdCardManagerError> {
        let mut buffer = [0u8; CONFIG_FILE_MAX_BYTES];
        let length = self.read_saved_config(&mut buffer)?;
        Ok(saved_device_config(&buffer[..length]))
    }

    /// Save `device` in the configuration file, keeping whatever else the
    /// file holds.
    pub fn save_device_config(&self, device: DeviceConfig) -> Result<(), SdCardManagerError> {
        let mut saved = [0u8; CONFIG_FILE_MAX_BYTES];
        let saved_length = self.read_saved_config(&mut saved)?;
        let mut buffer = [0u8; CONFIG_FILE_MAX_BYTES];
        let contents = with_device_config(&saved[..saved_length], device, &mut buffer)?;
        self.write_config(contents)
    }

    /// The Wi-Fi network saved on the card, or `None` when it holds none.
    /// Never creates or changes a file.
    pub fn load_network(&self) -> Result<Option<Credentials>, SdCardManagerError> {
        let mut buffer = [0u8; CONFIG_FILE_MAX_BYTES];
        let length = self.read_saved_config(&mut buffer)?;
        Ok(saved_network(&buffer[..length]))
    }

    /// Save `network` as the one to join by itself, or forget the saved one
    /// when `None`, keeping the device configuration the file holds.
    pub fn save_network(&self, network: Option<&Credentials>) -> Result<(), SdCardManagerError> {
        let mut saved = [0u8; CONFIG_FILE_MAX_BYTES];
        let saved_length = self.read_saved_config(&mut saved)?;
        let mut buffer = [0u8; CONFIG_FILE_MAX_BYTES];
        let contents = with_network(&saved[..saved_length], network, &mut buffer)?;
        self.write_config(contents)
    }

    fn write_config(&self, contents: &[u8]) -> Result<(), SdCardManagerError> {
        self.file_operation(CONFIG_FILE, Mode::ReadWriteCreateOrTruncate, move |file| {
            file.write(contents)?;
            file.flush()?;
            debug!("Wrote {} bytes of configuration", contents.len());
            Ok(())
        })
    }

    /// Copy the configuration file into `buffer` and give its length; a
    /// card without the file gives 0.
    fn read_saved_config(
        &self,
        buffer: &mut [u8; CONFIG_FILE_MAX_BYTES],
    ) -> Result<usize, SdCardManagerError> {
        match self.read_file_chunk(CONFIG_FILE, 0, buffer) {
            Ok(chunk) => Ok(chunk.bytes_read),
            Err(SdCardManagerError::SdmmcError(embedded_sdmmc::Error::NotFound)) => Ok(0),
            Err(error) => Err(error),
        }
    }

    /// Performs a generic file operation on the SD card, opening the file, passing the file handle to the operation, and then closing the file when the operation is completed.
    fn file_operation<OpRes>(
        &self,
        file_name: &str,
        mode: Mode,
        operation: impl FnOnce(
            &mut embedded_sdmmc::File<'_, SdCard<S, D>, T, 4, 4, 1>,
        ) -> Result<OpRes, SdCardManagerError>,
    ) -> Result<OpRes, SdCardManagerError> {
        debug!("Performing file operation on SD card: {}", file_name);
        // Open volume
        let volume0 = self
            .volume_mgr
            .open_volume(VolumeIdx(0))
            .map_err(SdCardManagerError::SdmmcError)?;

        // Open root directory
        let root_dir = volume0
            .open_root_dir()
            .map_err(SdCardManagerError::SdmmcError)?;

        // Open file
        let mut file = match mode {
            Mode::ReadOnly => {
                // If we open in read only we want to ensure that this file is created if it doesn't exist.
                match root_dir.open_file_in_dir(file_name, mode) {
                    Ok(f) => Ok(f),
                    Err(embedded_sdmmc::Error::NotFound) => {
                        // ! This file does not exist but we wanted to read from it, so create it first
                        // ! SAFETY: Every portion of this application is built to handle the case where any file is empty.
                        // ! This includes rollup files, config, files, etc.
                        Ok(root_dir
                            .open_file_in_dir(file_name, Mode::ReadWriteCreateOrAppend)
                            .map_err(SdCardManagerError::SdmmcError)?)
                    }
                    Err(e) => Err(SdCardManagerError::SdmmcError(e)),
                }
            }
            _ => root_dir
                .open_file_in_dir(file_name, mode)
                .map_err(SdCardManagerError::SdmmcError),
        }?;

        // Perform operation
        let result = operation(&mut file)?;

        debug!("File operation on SD card completed: {}", file_name);

        // Explicitly close resources in reverse order (file -> dir -> volume)
        debug!("Closing file: {}", file_name);
        file.close().map_err(|e| {
            error!("Failed to close file {}: {:?}", file_name, e);
            SdCardManagerError::SdmmcError(e)
        })?;

        debug!("Closing root directory");
        root_dir.close().map_err(|e| {
            error!("Failed to close root directory: {:?}", e);
            SdCardManagerError::SdmmcError(e)
        })?;

        debug!("Closing volume");
        volume0.close().map_err(|e| {
            error!("Failed to close volume: {:?}", e);
            SdCardManagerError::SdmmcError(e)
        })?;

        debug!(
            "File and volume closed successfully on SD card: {}",
            file_name
        );

        Ok(result)
    }

    /// Appends to a rollup file the data provided
    pub fn append_rollup_data(
        &self,
        file_name: &str,
        data: &Rollup,
    ) -> Result<(), SdCardManagerError> {
        self.file_operation(file_name, Mode::ReadWriteCreateOrAppend, move |file| {
            debug!(
                "Writing {} bytes to {}",
                core::mem::size_of::<Rollup>(),
                file_name
            );

            // Write the data
            file.write(data.as_ref())
                .map_err(SdCardManagerError::SdmmcError)?;

            debug!("Successfully wrote data to {}", file_name);

            // Explicitly flush to ensure data is written to the SD card
            file.flush().map_err(SdCardManagerError::SdmmcError)?;

            debug!("Flushed data to {}", file_name);

            Ok(())
        })
    }

    /// Call `visit` for every entry of the card's root directory.
    pub fn list_root(&self, mut visit: impl FnMut(&DirEntry)) -> Result<(), SdCardManagerError> {
        let volume = self.volume_mgr.open_volume(VolumeIdx(0))?;
        let root_dir = volume.open_root_dir()?;
        root_dir.iterate_dir(|entry| visit(entry))?;
        Ok(())
    }

    /// Copy a file's bytes from `offset` on into `buffer`, as many as fit.
    /// Unlike the storage files' own readers this never creates the file.
    pub fn read_file_chunk(
        &self,
        file_name: &str,
        offset: u32,
        buffer: &mut [u8],
    ) -> Result<FileChunk, SdCardManagerError> {
        let volume = self.volume_mgr.open_volume(VolumeIdx(0))?;
        let root_dir = volume.open_root_dir()?;
        let file = root_dir.open_file_in_dir(file_name, Mode::ReadOnly)?;
        let file_bytes = file.length();
        file.seek_from_start(offset.min(file_bytes))?;

        let mut bytes_read = 0;
        while bytes_read < buffer.len() {
            let count = file.read(&mut buffer[bytes_read..])?;
            if count == 0 {
                break;
            }
            bytes_read += count;
        }
        Ok(FileChunk {
            bytes_read,
            file_bytes,
        })
    }

    pub fn read_rollup_data(
        &self,
        file_name: &str,
        buffer: &mut [Rollup],
        within_window: (u32, u32),
    ) -> Result<usize, SdCardManagerError> {
        self.file_operation(file_name, Mode::ReadOnly, move |file| {
            let mut count = 0;
            let mut temp_rollup = Rollup::default();

            // Read rollups into buffer
            while count < buffer.len() {
                match file.read(temp_rollup.as_mut()) {
                    Ok(bytes_read) => {
                        if bytes_read == 0 {
                            break; // EOF
                        }

                        // Check if within time window
                        let timestamp = temp_rollup.start_ts;
                        if timestamp >= within_window.0 && timestamp <= within_window.1 {
                            buffer[count] = temp_rollup;
                            count += 1;
                        }
                    }
                    Err(e) => {
                        // Handle read error
                        return Err(e.into());
                    }
                }
            }

            Ok(count)
        })
    }

    pub fn read_lifetime_data(&self, buffer: &mut [u8]) -> Result<usize, SdCardManagerError> {
        self.file_operation(ROLLUP_FILE_LIFETIME, Mode::ReadOnly, move |file| {
            let bytes_read = file.read(buffer).map_err(SdCardManagerError::SdmmcError)?;

            Ok(bytes_read)
        })
    }

    pub fn overwrite_lifetime_data(&self, data: &[u8]) -> Result<(), SdCardManagerError> {
        self.file_operation(
            ROLLUP_FILE_LIFETIME,
            Mode::ReadWriteCreateOrTruncate,
            move |file| {
                debug!("Writing {} bytes to {}", data.len(), ROLLUP_FILE_LIFETIME);

                // Write the data
                file.write(data).map_err(SdCardManagerError::SdmmcError)?;

                debug!("Successfully wrote data to {}", ROLLUP_FILE_LIFETIME);

                // Explicitly flush to ensure data is written to the SD card
                file.flush().map_err(SdCardManagerError::SdmmcError)?;

                debug!("Flushed data to {}", ROLLUP_FILE_LIFETIME);

                Ok(())
            },
        )
    }
}
