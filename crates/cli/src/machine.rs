//! What installing, upgrading and removing the service ask of the computer beyond ordinary files,
//! so that all of it can be tested without administrator rights.

use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use sig_comm_contract::client::{ControlClient, connect_to_daemon};
use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::status::{ReadinessReport, StatusReport};
use sig_comm_core::host::ROOT_USER;
use sig_comm_core::installation::{FoundAccount, System};
use sig_comm_core::layout::{Layout, SERVICE_ACCOUNT, SERVICE_LABEL};
use sig_comm_platform::Host;
use sig_comm_platform::macos::{free_space, launch_service, service_account, system_version};
use sig_comm_platform::private_files::effective_user_id;

use crate::commands::{Outcome, status};

/// Longer than a running daemon takes, and short against the minute an upgrade waits.
const READINESS_ANSWER_LIMIT: Duration = Duration::from_secs(5);

/// What has not yet reached an app or Signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    pub events: u64,
    pub unfinished_parts: u64,
}

pub trait Machine {
    /// The account that owns what only an administrator may change.
    fn administrator(&self) -> u32;
    /// Whether this process acts with that account's rights.
    fn is_administrator(&self) -> bool;
    /// Nothing when it cannot be told.
    fn system(&self) -> Option<System>;
    /// # Errors
    /// Fails when the computer cannot tell.
    fn service_account(&self) -> io::Result<FoundAccount>;
    /// Whether no user has this ID.
    ///
    /// # Errors
    /// Fails when the computer cannot tell.
    fn is_free_user_id(&self, id: u32) -> io::Result<bool>;
    /// Whether no group has this ID.
    ///
    /// # Errors
    /// Fails when the computer cannot tell.
    fn is_free_group_id(&self, id: u32) -> io::Result<bool>;
    /// Creates whatever of the account and its group is missing, and sets each property.
    ///
    /// # Errors
    /// Fails when the account cannot be made.
    fn create_service_account(&self, id: u32) -> io::Result<()>;
    /// # Errors
    /// Fails when the account stays.
    fn remove_service_account(&self) -> io::Result<()>;
    /// Gives a file or folder to an account. A link is given itself, never its target.
    ///
    /// # Errors
    /// Fails when the owner cannot be changed.
    fn give(&self, path: &Path, user: u32, group: u32) -> io::Result<()>;
    /// # Errors
    /// Fails when the service is not loaded.
    fn start_service(&self, start_settings: &Path) -> io::Result<()>;
    /// # Errors
    /// Fails when the service stays.
    fn stop_service(&self) -> io::Result<()>;
    /// What `status` prints, if the daemon answers within `within`.
    fn status(&self, layout: &Layout, service_user: u32, within: Duration) -> Option<String>;
    /// Nothing where the daemon cannot be asked.
    fn waiting(&self, layout: &Layout, service_user: u32) -> Option<Waiting>;
    fn pause(&self, length: Duration);
    /// The time by which a wait is measured.
    fn now(&self) -> Instant;
    /// # Errors
    /// Fails when the volume cannot be asked.
    fn free_bytes(&self, folder: &Path) -> io::Result<u64>;
    /// Nothing until the daemon can be asked, or when it does not answer within `within`.
    fn readiness(
        &self,
        layout: &Layout,
        service_user: u32,
        within: Duration,
    ) -> Option<ReadinessReport>;
    /// # Errors
    /// Fails when the daemon does not take up traffic.
    fn enable_traffic(&self, layout: &Layout, service_user: u32) -> io::Result<()>;
}

/// The daemon's answer on the control socket, if it gives one in time.
fn ask(layout: &Layout, service_user: u32, request: &Request) -> Option<Answer> {
    ask_within(layout, service_user, request, READINESS_ANSWER_LIMIT)
}

fn ask_within(
    layout: &Layout,
    service_user: u32,
    request: &Request,
    within: Duration,
) -> Option<Answer> {
    let socket = layout.control_socket();
    let mut client = ControlClient::connect(&socket, service_user, &Host).ok()?;
    // Refused for no time at all, which would otherwise mean no limit.
    client.set_answer_time_limit(within).ok()?;
    client.request(request).ok()
}

/// The Mac the program is running on.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThisMac;

impl Machine for ThisMac {
    fn administrator(&self) -> u32 {
        ROOT_USER
    }

    fn is_administrator(&self) -> bool {
        effective_user_id() == ROOT_USER
    }

    fn system(&self) -> Option<System> {
        system_version::system()
    }

    fn service_account(&self) -> io::Result<FoundAccount> {
        service_account::find(SERVICE_ACCOUNT)
    }

    fn is_free_user_id(&self, id: u32) -> io::Result<bool> {
        service_account::is_free_user_id(id)
    }

    fn is_free_group_id(&self, id: u32) -> io::Result<bool> {
        service_account::is_free_group_id(id)
    }

    fn create_service_account(&self, id: u32) -> io::Result<()> {
        service_account::create(SERVICE_ACCOUNT, id)
    }

    fn remove_service_account(&self) -> io::Result<()> {
        service_account::remove(SERVICE_ACCOUNT)
    }

    fn give(&self, path: &Path, user: u32, group: u32) -> io::Result<()> {
        std::os::unix::fs::lchown(path, Some(user), Some(group))
    }

    fn start_service(&self, start_settings: &Path) -> io::Result<()> {
        launch_service::start(SERVICE_LABEL, start_settings)
    }

    fn stop_service(&self) -> io::Result<()> {
        launch_service::stop(SERVICE_LABEL)
    }

    fn status(&self, layout: &Layout, service_user: u32, within: Duration) -> Option<String> {
        if within.is_zero() {
            return None;
        }
        let stream = connect_to_daemon(&layout.status_socket(), service_user, &Host).ok()?;
        match status::run(stream, within.min(status::ANSWER_TIME_LIMIT)) {
            Ok(Outcome::Completed(text)) => Some(text),
            _ => None,
        }
    }

    fn waiting(&self, layout: &Layout, service_user: u32) -> Option<Waiting> {
        let Answer::Ok { result } = ask(layout, service_user, &Request::Status {})? else {
            return None;
        };
        let queue = StatusReport::from_result(result)
            .ok()?
            .facts
            .totals?
            .queue?;
        Some(Waiting {
            events: queue.waiting_events,
            unfinished_parts: queue.unfinished_parts,
        })
    }

    fn pause(&self, length: Duration) {
        thread::sleep(length);
    }

    fn now(&self) -> Instant {
        Instant::now()
    }

    fn free_bytes(&self, folder: &Path) -> io::Result<u64> {
        free_space::free_bytes(folder)
    }

    fn readiness(
        &self,
        layout: &Layout,
        service_user: u32,
        within: Duration,
    ) -> Option<ReadinessReport> {
        let within = within.min(READINESS_ANSWER_LIMIT);
        let request = Request::Readiness {};
        let Answer::Ok { result } = ask_within(layout, service_user, &request, within)? else {
            return None;
        };
        ReadinessReport::from_result(result).ok()
    }

    fn enable_traffic(&self, layout: &Layout, service_user: u32) -> io::Result<()> {
        match ask(layout, service_user, &Request::EnableTraffic {}) {
            Some(Answer::Ok { .. }) => Ok(()),
            _ => Err(io::Error::other("the daemon did not take up traffic")),
        }
    }
}
