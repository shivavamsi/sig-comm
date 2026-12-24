//! The start of a daemon that an upgrade has asked to wait. It can be asked about, and takes no
//! message and no app until it is allowed to.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use tokio::sync::{oneshot, watch};

/// Whether the daemon has to stay without traffic. A marker that cannot be checked counts.
#[must_use]
pub fn is_marked(marker: &Path) -> bool {
    !matches!(fs::symlink_metadata(marker), Err(error) if error.kind() == ErrorKind::NotFound)
}

/// What a held daemon opens once it is allowed to, or nothing when it is stopped first.
pub(crate) async fn released<Opened>(
    release: oneshot::Receiver<Opened>,
    stopped: &mut watch::Receiver<bool>,
) -> Option<Opened> {
    tokio::select! {
        opened = release => opened.ok(),
        _ = stopped.wait_for(|is_stopping| *is_stopping) => None,
    }
}
