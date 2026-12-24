//! Where sig-comm keeps what it needs, under one base folder.

use std::path::{Path, PathBuf};

pub const DEFAULT_BASE_FOLDER: &str = "/Library/Application Support/sig-comm";
pub const SERVICE_ACCOUNT: &str = "_sigcomm";
/// The name macOS knows the service by.
pub const SERVICE_LABEL: &str = "com.sig-comm.daemon";

/// Where an installation puts things, under the root of a file system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPaths {
    root: PathBuf,
}

impl InstallPaths {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn base_folder(&self) -> PathBuf {
        self.root.join(DEFAULT_BASE_FOLDER.trim_start_matches('/'))
    }

    #[must_use]
    pub fn layout(&self) -> Layout {
        Layout::new(self.base_folder())
    }

    #[must_use]
    pub fn command(&self) -> PathBuf {
        self.root.join("usr/local/bin/sig-comm")
    }

    #[must_use]
    pub fn daemon(&self) -> PathBuf {
        self.base_folder().join("bin/sig-commd")
    }

    #[must_use]
    pub fn start_settings(&self) -> PathBuf {
        self.root
            .join("Library/LaunchDaemons")
            .join(format!("{SERVICE_LABEL}.plist"))
    }

    #[must_use]
    pub fn record(&self) -> PathBuf {
        self.base_folder().join("installation.json")
    }

    /// Held by the command that is changing the installation.
    #[must_use]
    pub fn lock_file(&self) -> PathBuf {
        self.base_folder().join("lifecycle.lock")
    }

    /// Where an upgrade keeps what it needs until it is over.
    #[must_use]
    pub fn upgrade_folder(&self) -> PathBuf {
        self.base_folder().join("upgrade")
    }

    /// Makes macOS finish an upgrade that a restart interrupted.
    #[must_use]
    pub fn recovery_settings(&self) -> PathBuf {
        self.root
            .join("Library/LaunchDaemons/com.sig-comm.upgrade.plist")
    }
}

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

    /// While it is there, the daemon takes no traffic.
    #[must_use]
    pub fn hold_marker(&self) -> PathBuf {
        self.base.join("hold")
    }
}
