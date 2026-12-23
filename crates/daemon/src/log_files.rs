//! The daemon's log: fixed events only, in files that replace the oldest when they are full.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use log::{Level, Log, Metadata, Record};
use sig_comm_core::limits::{LOG_FILE_BYTES, LOG_FILE_COUNT};
use sig_comm_core::log_event::{LogEvent, Severity};
use sig_comm_platform::private_files::{PrivateFileError, open_private_file, verify_private_files};

const EVENT_TARGET: &str = "sig-comm::event";

fn file_name(age: u32) -> String {
    match age {
        0 => "sig-comm.log".to_owned(),
        _ => format!("sig-comm.{age}.log"),
    }
}

const fn level(event: LogEvent) -> Level {
    match event.severity() {
        Severity::Info => Level::Info,
        Severity::Warning => Level::Warn,
    }
}

#[derive(Debug)]
pub struct LogFiles {
    folder: PathBuf,
    owner: u32,
    current: File,
    current_bytes: u64,
}

impl LogFiles {
    /// # Errors
    /// Refuses a folder or a log file that others could use, and anything unexpected in it.
    pub fn open(folder: &Path, owner: u32) -> Result<Self, PrivateFileError> {
        let expected: Vec<String> = (0..LOG_FILE_COUNT).map(file_name).collect();
        verify_private_files(folder, owner, &expected)?;
        let current = open_private_file(&folder.join(file_name(0)), owner)?;
        let current_bytes = current
            .metadata()
            .map_err(|_cause| PrivateFileError::Unavailable)?
            .len();
        Ok(Self {
            folder: folder.to_owned(),
            owner,
            current,
            current_bytes,
        })
    }

    /// # Errors
    /// Fails when the line cannot be written.
    pub fn write(&mut self, event: LogEvent) -> io::Result<()> {
        self.write_line(level(event), format_args!("{event}"))
    }

    fn write_line(&mut self, level: Level, message: fmt::Arguments<'_>) -> io::Result<()> {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let line = format!("{seconds} {level} {message}\n");
        let length = line.len() as u64;
        if self.current_bytes + length > LOG_FILE_BYTES {
            self.rotate()?;
        }
        self.current.write_all(line.as_bytes())?;
        self.current_bytes += length;
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        for age in (0..LOG_FILE_COUNT - 1).rev() {
            let older = self.folder.join(file_name(age + 1));
            match fs::rename(self.folder.join(file_name(age)), older) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        self.current = open_private_file(&self.folder.join(file_name(0)), self.owner)
            .map_err(io::Error::other)?;
        self.current_bytes = 0;
        Ok(())
    }
}

struct EventWriter(Mutex<LogFiles>);

impl Log for EventWriter {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == EVENT_TARGET
    }

    fn log(&self, record: &Record<'_>) {
        // Only `record` below logs from this module, so nothing a library logs gets through.
        if !self.enabled(record.metadata()) || record.module_path() != Some(module_path!()) {
            return;
        }
        let mut files = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // A log that cannot be written has nowhere to report that.
        let _unwritable = files.write_line(record.level(), *record.args());
    }

    fn flush(&self) {}
}

/// Makes this the process's only log. Everything libraries log is dropped.
///
/// # Errors
/// Refuses the same folders and files as [`LogFiles::open`], and a second log.
pub fn install(folder: &Path, owner: u32) -> Result<(), PrivateFileError> {
    let writer = EventWriter(Mutex::new(LogFiles::open(folder, owner)?));
    log::set_boxed_logger(Box::new(writer))
        .map_err(|_already_set| PrivateFileError::Unavailable)?;
    log::set_max_level(log::LevelFilter::Info);
    Ok(())
}

pub fn record(event: LogEvent) {
    log::log!(target: EVENT_TARGET, level(event), "{event}");
}
