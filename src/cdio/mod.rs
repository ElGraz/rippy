use anyhow::{Result, anyhow};
use libcdio_sys::{
    cdio_cddap_close, cdio_cddap_find_a_cdrom, cdio_cddap_identify, cdio_cddap_open,
    cdio_cddap_track_audiop, cdio_cddap_track_firstsector, cdio_cddap_track_lastsector,
    cdio_cddap_tracks, cdio_paranoia_free, cdio_paranoia_init, cdio_paranoia_modeset,
    cdrom_drive_t, cdrom_paranoia_t, track_t,
};
use std::ffi::CString;

/// Represents a CD drive handle without opening it.
pub struct CdDrive {
    pub(crate) drive: *mut cdrom_drive_t,
}

impl CdDrive {
    /// Find the first available CD-ROM drive. Returns `None` if no drive is found
    /// or if no disc is inserted.
    pub fn new() -> Option<Self> {
        let drive = unsafe { cdio_cddap_find_a_cdrom(0, std::ptr::null_mut()) };
        if drive.is_null() {
            None
        } else {
            Some(Self { drive })
        }
    }

    /// Identify a specific CD-ROM device by path (e.g. `/dev/sr1`).
    pub fn from_path(path: &str) -> Result<Self> {
        let c_path = CString::new(path)
            .map_err(|_| anyhow!("Invalid CD device path (contains interior NUL byte)."))?;
        let drive = unsafe { cdio_cddap_identify(c_path.as_ptr(), 0, std::ptr::null_mut()) };
        if drive.is_null() {
            Err(anyhow!(
                "Could not identify CD drive at '{}'. Is the device path correct and accessible?",
                path
            ))
        } else {
            Ok(Self { drive })
        }
    }

    /// Open the configured device path if provided, otherwise autodetect the first CD drive.
    pub fn open_or_autodetect(device: Option<&str>) -> Result<Self> {
        match device.map(str::trim).filter(|s| !s.is_empty()) {
            Some(path) => Self::from_path(path),
            None => Self::new()
                .ok_or_else(|| anyhow!("No CD drive found. Is the drive connected?")),
        }
    }

    pub fn get_path(&self) -> String {
        let name_ptr = unsafe { (*self.drive).cdda_device_name };
        if name_ptr.is_null() {
            return "<unknown>".to_string();
        }
        unsafe { std::ffi::CStr::from_ptr(name_ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

impl Drop for CdDrive {
    fn drop(&mut self) {
        unsafe {
            // Only close if it hasn't been moved into a CdDevice
            if !self.drive.is_null() {
                cdio_cddap_close(self.drive);
            }
        }
    }
}

/// Represents an initialized CD drive with paranoia support.
/// Implements `Drop` to ensure resources are always cleaned up.
pub struct CdDevice {
    drive: *mut cdrom_drive_t,
    paranoia: *mut cdrom_paranoia_t,
    is_open: bool,
}

impl CdDevice {
    /// Create a `CdDevice` from a found drive without opening it yet.
    pub fn from_drive(mut drive: CdDrive) -> Self {
        let paranoia = std::ptr::null_mut();
        let drive_ptr = drive.drive;
        drive.drive = std::ptr::null_mut(); // Prevent Drop from closing it
        Self {
            drive: drive_ptr,
            paranoia,
            is_open: false,
        }
    }

    /// Open the underlying CD-DA device and initialize paranoia support.
    #[must_use]
    pub fn open(&mut self) -> Result<()> {
        if self.is_open {
            return Ok(());
        }
        if self.drive.is_null() {
            return Err(anyhow!("CD drive handle is already closed."));
        }

        let open_result = unsafe { cdio_cddap_open(self.drive) };
        if open_result != 0 {
            unsafe { cdio_cddap_close(self.drive) };
            self.drive = std::ptr::null_mut();
            let hint = if cfg!(target_os = "macos") {
                " On macOS, if Finder mounted the CD, try `diskutil unmount <device>` (without ejecting) first."
            } else {
                ""
            };
            return Err(anyhow!(
                "Could not open drive for CD-DA (error {}). Is a CD-DA disc inserted?{}",
                open_result,
                hint
            ));
        }

        let paranoia = unsafe { cdio_paranoia_init(self.drive) };
        if paranoia.is_null() {
            unsafe { cdio_cddap_close(self.drive) };
            self.drive = std::ptr::null_mut();
            return Err(anyhow!("Failed to initialize the cdio paranoia engine."));
        }

        // Full paranoia (overlap + verify + repair) WITHOUT PARANOIA_MODE_NEVERSKIP (0x20),
        // which would otherwise retry unreadable scratched sectors indefinitely.
        const PARANOIA_MODE_FULL_SKIP: i32 = 0xff ^ 0x20;
        unsafe { cdio_paranoia_modeset(paranoia, PARANOIA_MODE_FULL_SKIP) };

        self.paranoia = paranoia;
        self.is_open = true;
        Ok(())
    }

    #[must_use]
    pub fn track_count(&mut self) -> Result<u32> {
        self.ensure_open()?;
        let total = unsafe { cdio_cddap_tracks(self.drive) };
        if total == 0xFF || total == 0 {
            return Err(anyhow!(
                "No audio tracks found on disc (cdio_cddap_tracks returned {})",
                total
            ));
        }
        Ok(total as u32)
    }

    /// Returns whether the given 1-based track contains audio data.
    #[must_use]
    pub fn is_audio_track(&mut self, track: track_t) -> Result<bool> {
        self.ensure_open()?;
        let res = unsafe { cdio_cddap_track_audiop(self.drive, track) };
        if res < 0 {
            return Err(anyhow!(
                "Could not inspect track type for track {} (libcdio error {}).",
                track,
                res
            ));
        }
        Ok(res != 0)
    }

    /// Returns `(first_audio_track, audio_track_count, has_trailing_data_track)`.
    /// Excludes trailing data tracks (e.g. Enhanced CD / CD-Extra session 2).
    #[must_use]
    pub fn audio_track_info(&mut self) -> Result<(u32, u32, bool)> {
        let total = self.track_count()?;
        let mut last_audio = total;
        let mut has_trailing_data = false;

        while last_audio > 0 && !self.is_audio_track(last_audio as track_t)? {
            has_trailing_data = true;
            last_audio -= 1;
        }

        if last_audio == 0 {
            return Err(anyhow!(
                "No audio tracks found on disc ({} non-audio track(s) detected).",
                total
            ));
        }

        let mut first_audio = 1u32;
        while first_audio <= last_audio && !self.is_audio_track(first_audio as track_t)? {
            first_audio += 1;
        }

        if first_audio > last_audio {
            return Err(anyhow!(
                "No audio tracks found on disc ({} non-audio track(s) detected).",
                total
            ));
        }

        let count = last_audio - first_audio + 1;
        Ok((first_audio, count, has_trailing_data))
    }

    /// Wrapper around a CDIO LBA call that returns an error for negative results.
    fn read_lba(
        &self,
        track: track_t,
        kind: &str,
        f: unsafe extern "C" fn(*mut cdrom_drive_t, track_t) -> i32,
    ) -> Result<i32> {
        let lba = unsafe { f(self.drive, track) };
        if lba < 0 {
            return Err(anyhow!(
                "Could not read {} sector offset for track {} (libcdio error {}).",
                kind,
                track,
                lba
            ));
        }
        Ok(lba)
    }

    #[must_use]
    pub fn track_first_sector(&mut self, track: track_t) -> Result<i32> {
        self.ensure_open()?;
        Self::read_lba(self, track, "first", cdio_cddap_track_firstsector)
    }

    #[must_use]
    pub fn track_last_sector(&mut self, track: track_t) -> Result<i32> {
        self.ensure_open()?;
        Self::read_lba(self, track, "last", cdio_cddap_track_lastsector)
    }

    /// Returns a raw pointer to the underlying paranoia engine.
    /// This is needed for FFI calls that the ripper makes directly.
    pub(crate) fn paranoia_ptr(&self) -> *mut cdrom_paranoia_t {
        self.paranoia
    }

    fn ensure_open(&mut self) -> Result<()> {
        if !self.is_open {
            self.open()?;
        }
        Ok(())
    }
}

impl Drop for CdDevice {
    fn drop(&mut self) {
        unsafe {
            // Only free paranoia if it was successfully initialized.
            if !self.paranoia.is_null() {
                cdio_paranoia_free(self.paranoia);
            }
            if !self.drive.is_null() {
                cdio_cddap_close(self.drive);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_cd_device_open_returns_err_and_drops_safely() {
        let mut device = CdDevice {
            drive: std::ptr::null_mut(),
            paranoia: std::ptr::null_mut(),
            is_open: false,
        };
        assert!(device.open().is_err());
        drop(device);
    }

    #[test]
    fn cd_drive_null_ptr_drops_safely() {
        let drive = CdDrive {
            drive: std::ptr::null_mut(),
        };
        drop(drive);
    }

    #[test]
    fn cd_drive_from_path_rejects_interior_nul_and_missing_device() {
        assert!(CdDrive::from_path("bad\0path").is_err());
        assert!(CdDrive::from_path("/nonexistent/rippy_no_such_cd_device").is_err());
    }
}
