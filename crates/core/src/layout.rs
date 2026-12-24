//! Where sig-comm keeps what it needs, under one base folder.

use std::path::PathBuf;

pub const DEFAULT_BASE_FOLDER: &str = "/Library/Application Support/sig-comm";
pub const SERVICE_ACCOUNT: &str = "_sigcomm";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    base: PathBuf,
}

impl Layout {
    #[must_use]
    pub fn new(base: impl Into<PathBuf>) -> Self {
        Self { base: base.into() }
    }

    #[must_use]
    pub fn settings_file(&self) -> PathBuf {
        self.base.join("settings.toml")
    }

    #[must_use]
    pub fn data_folder(&self) -> PathBuf {
        self.base.join("data")
    }

    #[must_use]
    pub fn logs_folder(&self) -> PathBuf {
        self.base.join("logs")
    }

    #[must_use]
    pub fn run_folder(&self) -> PathBuf {
        self.base.join("run")
    }

    #[must_use]
    pub fn control_socket(&self) -> PathBuf {
        self.run_folder().join("control.sock")
    }

    #[must_use]
    pub fn app_socket(&self) -> PathBuf {
        self.run_folder().join("sig-comm.sock")
    }

    #[must_use]
    pub fn status_socket(&self) -> PathBuf {
        self.run_folder().join("status.sock")
    }

    #[must_use]
    pub fn daemon_lock(&self) -> PathBuf {
        self.run_folder().join("daemon.lock")
    }
}
