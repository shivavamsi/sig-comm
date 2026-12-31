//! The apps: who they are, which chats are theirs and what they are told.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use sig_comm_contract::notification::{BlockedReason, Connection, Health};
use sig_comm_contract::rejection::Rejection;
use sig_comm_contract::reload::{Removal, RemovedApp};
use sig_comm_contract::request::SendRequest;
use sig_comm_core::assignment::{
    AccountIdentity, AssignmentId, Declared, Occasion, Plan, RouteRefusal, Routes, plan,
};
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::client_request::ScopeId;
use sig_comm_core::fair_share::{self, Usage};
use sig_comm_core::group::Group;
use sig_comm_core::host::{Account, HostSystem};
use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::name::Name;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::replay::Replay;
use sig_comm_core::send_state::SendId;
use sig_comm_core::settings::{App, Problem, Settings, SettingsProblem};
use sig_comm_core::withdrawal::Withdrawn;
use sig_comm_platform::random::random_bytes;
use sig_comm_store::{LinkRecord, Owner, Store, StoreError, WaitingText};
use tokio::sync::{oneshot, watch};

use super::delivering::Line;
use super::{Condition, DaemonState, Operation};
use crate::log_files::record;

/// What the sockets go by: who may connect, and what each connected app still has.
#[derive(Debug, Default)]
pub struct Directory {
    pub apps: Vec<Admitted>,
    /// Every account the settings name for an app, whether or not it is admitted.
    pub configured_users: Vec<u32>,
    pub status_connections: usize,
    /// False while no settings are in force, when only root is told anything.
    pub has_settings: bool,
}

impl Directory {
    /// The apps that run as `user_id`, which may be several.
    pub fn apps_of(&self, user_id: u32) -> impl Iterator<Item = &Admitted> {
        self.apps.iter().filter(move |app| app.user_id == user_id)
    }

    #[must_use]
    pub fn app_of(&self, user_id: u32, name: &Name) -> Option<&Admitted> {
        self.apps_of(user_id).find(|app| app.name == *name)
    }
}

/// An app that may connect.
#[derive(Debug)]
pub struct Admitted {
    pub name: Name,
    pub user_id: u32,
    /// The account's name when it was admitted, which a removed or reused account no longer has.
    pub account_name: String,
    /// What a new account gets anew, even under the same name and user ID.
    pub identity: AccountIdentity,
    pub scope: ScopeId,
    pub chats: Vec<(ChatId, AssignmentId)>,
    /// Set while the app is given its owner's texts: how often it has been told to take none, so
    /// that a line chosen before that is not written after it.
    pub own_messages: Option<u64>,
}

/// What a connection was opened as. It ends once the directory no longer holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionKey {
    pub app: Name,
    pub scope: ScopeId,
    /// The one chat of a connection that asked for one.
    pub chat: Option<(ChatId, AssignmentId)>,
}

impl SessionKey {
    #[must_use]
    pub fn is_in(&self, directory: &Directory) -> bool {
        directory.apps.iter().any(|app| {
            app.name == self.app
                && app.scope == self.scope
                && self.chat.is_none_or(|chat| app.chats.contains(&chat))
        })
    }
}

#[derive(Debug)]
pub struct Welcome {
    pub session: Arc<SessionKey>,
    pub health: Health,
    /// What waited when the app introduced itself.
    pub replay: Replay,
}

/// How far a connection has come, and the next line it is to be written.
pub type Delivered = (Replay, Option<Line>);

#[derive(Debug)]
pub enum AppCommand {
    /// Whether anything that an app is told of has changed.
    Condition(SessionKey, oneshot::Sender<Condition>),
    /// The caller with this user ID introduces itself.
    Hello {
        user_id: u32,
        app: Name,
        chat: Option<Name>,
        reply: oneshot::Sender<Result<Welcome, Rejection>>,
    },
    Health(SessionKey, oneshot::Sender<Result<Health, Rejection>>),
    /// The next line owed to a connection, with how far it has then come.
    Next {
        session: SessionKey,
        replay: Replay,
        reply: oneshot::Sender<Result<Delivered, Rejection>>,
    },
    /// The app takes over an event, which is named as it was told.
    Acknowledge {
        session: SessionKey,
        event: String,
        reply: oneshot::Sender<Result<(), Rejection>>,
    },
    /// What became of the connection to Signal.
    Connection(Connection),
    /// The app asks to have something sent.
    Send {
        session: SessionKey,
        request: SendRequest,
        reply: oneshot::Sender<Result<SendId, Rejection>>,
    },
}

/// How a reload ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reloaded {
    Done(Withdrawn),
    /// Nothing changed, because it would discard what the administrator has not accepted to lose.
    Unconfirmed(Removal),
    /// Done, and sending is still held until the administrator allows one attempt.
    Challenged(Withdrawn),
}

/// What the settings lead to, worked out before anything is changed.
pub(super) struct Planned {
    pub(super) plan: Plan,
    account_names: Vec<(Name, String)>,
    /// The apps that a reload would take their waiting events from.
    pub(super) removed: Vec<RemovedApp>,
}

/// The apps of `saved` whose scope `planned` no longer has and that something still waits for.
fn removed_apps(
    store: &Store,
    link: &LinkRecord,
    saved: &Routes,
    planned: &Routes,
) -> Result<Vec<(Name, RemovedApp)>, StoreError> {
    let mut removed = Vec::new();
    for binding in &saved.apps {
        if planned.apps.iter().any(|kept| kept.scope == binding.scope) {
            continue;
        }
        let assignments: Vec<AssignmentId> = saved
            .assignments
            .iter()
            .filter(|assignment| assignment.app == binding.name)
            .map(|assignment| assignment.id)
            .collect();
        let owner = Owner {
            scope: &binding.scope,
            assignments: &assignments,
            chat: None,
        };
        let waiting = store.owed(link.number, &owner)?.len();
        if waiting > 0 {
            let app = RemovedApp {
                app: binding.name.to_string(),
                waiting_events: u64::try_from(waiting).unwrap_or(u64::MAX),
            };
            removed.push((binding.name.clone(), app));
        }
    }
    Ok(removed)
}

fn refusal(refused: RouteRefusal) -> BlockReason {
    let (app, field, problem) = match refused {
        RouteRefusal::Unverifiable(app) => (
            app,
            "user_id",
            Problem::NotAPersonsAccount(Account::Unknown),
        ),
        RouteRefusal::Untrusted(app) => (app, "chats", Problem::UntrustedChat),
        RouteRefusal::NoRandomness => return BlockReason::DataUnavailable,
    };
    BlockReason::SettingsInvalid(SettingsProblem::new(format!("apps.{app}.{field}"), problem))
}

/// The permanent ID of each chat an app names, where a trusted chat has the name.
fn declared(app: &App, host: &dyn HostSystem, trusted: &[(Name, ChatId)]) -> Declared {
    // An account whose name cannot be had cannot be checked before each request.
    let identity = host
        .account_name(app.user_id())
        .and_then(|_named| host.account_identity(app.user_id()));
    let chats = app
        .chats()
        .iter()
        .map(|chat| {
            trusted
                .iter()
                .find(|(name, _)| name == chat)
                .map(|&(_, chat)| chat)
        })
        .collect();
    Declared {
        name: app.name().clone(),
        user_id: app.user_id(),
        identity,
        chats,
    }
}

/// Every chat that is trusted on `link`, under its name.
fn trusted_chats(store: &Store, link: LinkNumber) -> Result<Vec<(Name, ChatId)>, StoreError> {
    let contacts = store
        .contacts(link)?
        .into_iter()
        .map(|contact| (contact.name, contact.account.into()));
    let groups = store
        .groups(link)?
        .into_iter()
        .map(|group| (group.name, group.id.chat()));
    Ok(contacts.chain(groups).collect())
}

/// Takes back the owner's texts that wait for apps that are no longer given them, saving the
/// assignments of `link` in the same change, and returns how many there were.
pub(super) fn retire_own_messages(
    store: &mut Store,
    link: Option<&LinkRecord>,
    settings: &Settings,
    routes: &Routes,
    now: SystemTime,
) -> Result<u64, BlockReason> {
    let Some(link) = link else {
        return Ok(0);
    };
    store
        .retire_own(
            link.number,
            routes,
            link.credentials.account,
            |app| !settings.gives_own_messages(app),
            now,
        )
        .map_err(|_cause| BlockReason::DataUnavailable)
}

/// Saves the assignments of `link`: the one step of a change that may still refuse it.
pub(super) fn keep_routes(
    store: &mut Store,
    link: LinkNumber,
    routes: &Routes,
) -> Result<(), BlockReason> {
    let data = |_cause: StoreError| BlockReason::DataUnavailable;
    if store.routes(link).map_err(data)? != *routes {
        store.save_routes(link, routes).map_err(data)?;
    }
    Ok(())
}

/// The scope of each app that `routes` has.
pub(super) fn scopes_of(routes: &Routes) -> Vec<ScopeId> {
    routes
        .apps
        .iter()
        .map(|binding| binding.scope.clone())
        .collect()
}

/// Takes away what `routes` no longer cover, and adds to `withdrawn` what that took back.
fn clear_unrouted(
    store: &mut Store,
    link: LinkNumber,
    routes: &Routes,
    apps: &[Name],
    now: SystemTime,
    withdrawn: &mut Withdrawn,
) -> Result<(), StoreError> {
    // In this order, a stop in between leaves only what no app can be given.
    store.tie_events(link, routes)?;
    withdrawn.discarded_messages = store.withdraw_unrouted(link, routes, now)?;
    // Before the results, so that those of a removed app go with the others.
    withdrawn.add(store.stop_unrouted_sends(link, routes)?);
    store.discard_results_outside(link, &scopes_of(routes))?;
    store.forget_counts_outside(apps)
}

pub(super) fn plan_routes(
    host: &dyn HostSystem,
    settings: &Settings,
    store: &Store,
    link: Option<&LinkRecord>,
    occasion: Occasion,
    now: SystemTime,
) -> Result<Planned, BlockReason> {
    let data = |_cause: StoreError| BlockReason::DataUnavailable;
    let saved = match link {
        Some(link) => store.routes(link.number).map_err(data)?,
        None => Routes::default(),
    };
    // Read only when a chat is named: a daemon whose apps have none needs no trust to start.
    let names_a_chat = settings.apps().iter().any(|app| !app.chats().is_empty());
    let trusted = match link {
        Some(link) if names_a_chat => trusted_chats(store, link.number).map_err(data)?,
        Some(_) | None => Vec::new(),
    };
    let declared: Vec<Declared> = settings
        .apps()
        .iter()
        .map(|app| {
            let mut declared = declared(app, host, &trusted);
            // Before there is a link no chat can be trusted, and none is asked for.
            if link.is_none() {
                declared.chats.clear();
            }
            declared
        })
        .collect();
    let mut plan =
        plan(&saved, &declared, occasion, now, || random_bytes().ok()).map_err(refusal)?;
    let removed = match link {
        Some(link) => removed_apps(store, link, &saved, &plan.routes).map_err(data)?,
        None => Vec::new(),
    };
    let (names, mut removed): (Vec<Name>, Vec<RemovedApp>) = removed.into_iter().unzip();
    // A start discards nothing: the next reload asks about these.
    if occasion == Occasion::Start {
        plan.routes.keep_apps(&saved, &names);
        removed.clear();
    }
    let account_names = settings
        .apps()
        .iter()
        .filter_map(|app| Some((app.name().clone(), host.account_name(app.user_id())?)))
        .collect();
    Ok(Planned {
        plan,
        account_names,
        removed,
    })
}

impl DaemonState {
    /// What the sockets go by. It changes as settings, trust or the link change.
    #[must_use]
    pub fn directory(&self) -> watch::Receiver<Arc<Directory>> {
        self.directory.subscribe()
    }

    /// Saves what was planned, ends what it no longer covers, tells the sockets and returns what
    /// was taken back.
    pub(super) fn install_routes(&mut self, planned: Planned) -> Result<Withdrawn, BlockReason> {
        let now = self.clock.now();
        let mut withdrawn = Withdrawn::default();
        let Operation::Running {
            settings,
            store,
            link,
        } = &mut self.operation
        else {
            return Ok(withdrawn);
        };
        let Planned {
            plan,
            account_names,
            removed: _accepted,
        } = planned;
        if let Some(link) = link {
            let number = link.number;
            keep_routes(store, number, &plan.routes)?;
            let apps: Vec<Name> = settings
                .apps()
                .iter()
                .map(|app| app.name().clone())
                .collect();
            // The change stands from here on. What cannot be cleared now, no app can be given
            // or send, and the next start or reload clears it.
            let cleared = clear_unrouted(store, number, &plan.routes, &apps, now, &mut withdrawn);
            if cleared.is_err() {
                record(LogEvent::ClearingPostponed);
            }
            self.routes = plan.routes;
            self.admitted = plan.admitted;
        } else {
            // An app's scope belongs to a link, so without one none is admitted.
            self.routes = Routes::default();
            self.admitted = Vec::new();
        }
        self.account_names = account_names;
        // Configured apps alone, so that reloads cannot grow this past the limit on apps.
        self.own_disabled
            .retain(|name, _| settings.apps().iter().any(|app| app.name() == name));
        for app in settings.apps() {
            if !settings.gives_own_messages(app.name()) {
                let told = self.own_disabled.entry(app.name().clone()).or_default();
                *told = told.saturating_add(1);
            }
        }
        self.held_apps.clear();
        self.warnings.record_app_queue_full(false);
        self.admit_to_run_folder();
        self.publish_directory();
        Ok(withdrawn)
    }

    /// Plans and installs the routes of the settings in force, as a new link needs.
    pub(super) fn renew_routes(&mut self) {
        let now = self.signal_now();
        let Operation::Running {
            settings,
            store,
            link,
        } = &self.operation
        else {
            return;
        };
        let planned = plan_routes(
            self.host.as_ref(),
            settings,
            store,
            link.as_ref(),
            Occasion::Start,
            now,
        );
        // Without routes no app is admitted, and the next reload tries again.
        if planned
            .and_then(|planned| self.install_routes(planned))
            .is_err()
        {
            self.forget_routes();
        }
    }

    /// Ends the assignment of every chat that is no longer trusted. None is added, so that trust
    /// given again opens nothing until the administrator reloads.
    pub(super) fn prune_routes(&mut self) {
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &mut self.operation
        else {
            return;
        };
        let number = link.number;
        let Ok(trusted) = trusted_chats(store, number) else {
            self.forget_routes();
            return;
        };
        let mut routes = self.routes.clone();
        routes.keep_chats(|chat| trusted.iter().any(|&(_, kept)| kept == chat));
        if routes != self.routes {
            // What is not saved is pruned again at the next start.
            let _saved_later = store.save_routes(number, &routes);
            self.routes = routes;
            // What waited for the chat is now discarded, and what still waits says so again.
            self.held_apps.clear();
            self.warnings.record_app_queue_full(false);
            self.publish_directory();
        }
    }

    /// Keeps whether a message of `app` waits at Signal for want of room, and warns while one does.
    pub(super) fn note_queue(&mut self, app: Name, is_full: bool) {
        if is_full {
            self.held_apps.insert(app);
        } else {
            self.held_apps.remove(&app);
        }
        self.warnings
            .record_app_queue_full(!self.held_apps.is_empty());
    }

    /// Admits no app, as when nothing is known about any.
    pub(super) fn forget_routes(&mut self) {
        self.routes = Routes::default();
        self.admitted = Vec::new();
        self.publish_directory();
    }

    /// Lets the accounts of the configured apps reach the sockets, and nobody who no longer is one.
    pub(super) fn admit_to_run_folder(&mut self) {
        let names: Vec<String> = self
            .account_names
            .iter()
            .map(|(_, account)| account.clone())
            .collect();
        let is_done = self.host.admit_to_folder(&self.layout.run_folder(), &names);
        self.warnings.record_app_access(is_done || names.is_empty());
    }

    fn publish_directory(&mut self) {
        let mut directory = Directory::default();
        if let Operation::Running { settings, .. } = &self.operation {
            directory.has_settings = true;
            directory.status_connections =
                usize::try_from(settings.status_max_connections()).unwrap_or(1);
            directory.configured_users = settings.apps().iter().map(App::user_id).collect();
            directory.apps = settings
                .apps()
                .iter()
                .filter(|app| self.admitted.contains(app.name()))
                .filter_map(|app| self.admitted_app(app))
                .collect();
        }
        self.directory.send_replace(Arc::new(directory));
    }

    fn gives_own_messages(&self, app: &Name) -> bool {
        self.settings()
            .is_some_and(|settings| settings.gives_own_messages(app))
    }

    fn admitted_app(&self, app: &App) -> Option<Admitted> {
        let binding = self.routes.binding(app.name())?;
        let (_, account_name) = self
            .account_names
            .iter()
            .find(|(name, _)| name == app.name())?;
        let chats = self
            .routes
            .assignments
            .iter()
            .filter(|assignment| assignment.app == binding.name)
            .map(|assignment| (assignment.chat, assignment.id))
            .collect();
        Some(Admitted {
            name: binding.name.clone(),
            user_id: binding.user_id,
            account_name: account_name.clone(),
            identity: binding.identity,
            scope: binding.scope.clone(),
            chats,
            own_messages: self
                .gives_own_messages(app.name())
                .then(|| self.own_disabled.get(app.name()).copied().unwrap_or(0)),
        })
    }

    pub(super) fn handle_app(&mut self, command: AppCommand) {
        // A reply that nobody waits for any more is dropped.
        match command {
            AppCommand::Hello {
                user_id,
                app,
                chat,
                reply,
            } => {
                let _nobody_waits = reply.send(self.welcome(user_id, &app, chat.as_ref()));
            }
            AppCommand::Health(session, reply) => {
                let answer = if session.is_in(&self.directory.borrow()) {
                    Ok(self.health_of(&session))
                } else {
                    Err(Rejection::Unavailable)
                };
                let _nobody_waits = reply.send(answer);
            }
            AppCommand::Next {
                session,
                mut replay,
                reply,
            } => {
                let line = self.next_delivery(&session, &mut replay);
                let _nobody_waits = reply.send(line.map(|line| (replay, line)));
            }
            AppCommand::Acknowledge {
                session,
                event,
                reply,
            } => {
                let _nobody_waits = reply.send(self.acknowledge(&session, &event));
            }
            AppCommand::Connection(connection) => self.note_connection(connection),
            AppCommand::Condition(session, reply) => {
                let _nobody_waits = reply.send(self.condition(&session));
            }
            AppCommand::Send {
                session,
                request,
                reply,
            } => {
                let _nobody_waits = reply.send(self.accept_send(&session, request));
            }
        }
    }

    /// Whether the caller is the app it says it is, and what it may use.
    fn welcome(
        &mut self,
        user_id: u32,
        app: &Name,
        chat: Option<&Name>,
    ) -> Result<Welcome, Rejection> {
        let directory = Arc::clone(&self.directory.borrow());
        let admitted = directory.app_of(user_id, app).filter(|admitted| {
            let identity = self
                .routes
                .binding(&admitted.name)
                .map(|bound| bound.identity);
            self.host.account_identity(user_id) == identity
        });
        let Some(admitted) = admitted else {
            return Err(Rejection::WrongApp);
        };
        let chat = match chat {
            None => None,
            // The same answer whether the name is unknown, unassigned or another app's.
            Some(name) => Some(self.chat_of(admitted, name).ok_or(Rejection::DeniedChat)?),
        };
        self.listeners.retain(|listener| {
            listener
                .upgrade()
                .is_some_and(|session| session.is_in(&directory))
        });
        if self
            .listeners
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .any(|session| session.app == *app)
        {
            return Err(Rejection::AlreadyConnected);
        }
        let session = Arc::new(SessionKey {
            app: admitted.name.clone(),
            scope: admitted.scope.clone(),
            chat,
        });
        let health = self.health_of(&session);
        let replay = self.replay_of(&session)?;
        self.listeners.push(Arc::downgrade(&session));
        Ok(Welcome {
            session,
            health,
            replay,
        })
    }

    pub(super) fn chat_of(&self, app: &Admitted, name: &Name) -> Option<(ChatId, AssignmentId)> {
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return None;
        };
        let (_, named) = trusted_chats(store, link.number)
            .ok()?
            .into_iter()
            .find(|(trusted, _)| trusted == name)?;
        app.chats.iter().copied().find(|&(chat, _)| chat == named)
    }

    /// The app's chats that nothing can be sent to, by name.
    pub(super) fn blocked_chats(
        &self,
        is_mine: impl Fn(&Name, ChatId) -> bool,
    ) -> BTreeMap<String, BlockedReason> {
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return BTreeMap::new();
        };
        let ours = link.credentials.account;
        let blocked = |account: AccountId| {
            if store.is_suspended(ours, account).unwrap_or(true) {
                return Some(BlockedReason::Suspended);
            }
            match store.chat_timer(link.number, account) {
                Ok(Some(timer)) if timer.seconds == 0 => None,
                Ok(Some(_)) => Some(BlockedReason::TimerActive),
                Ok(None) | Err(_) => Some(BlockedReason::TimerUnknown),
            }
        };
        let contacts = store.contacts(link.number).unwrap_or_default();
        let groups = store.groups(link.number).unwrap_or_default();
        self.routes
            .assignments
            .iter()
            .filter(|assignment| is_mine(&assignment.app, assignment.chat))
            .filter_map(|assignment| {
                let contact = contacts
                    .iter()
                    .find(|contact| ChatId::from(contact.account) == assignment.chat);
                if let Some(contact) = contact {
                    return Some((contact.name.to_string(), blocked(contact.account)?));
                }
                let group = groups
                    .iter()
                    .find(|group| group.id.chat() == assignment.chat)?;
                let is_suspended = store.has_suspended_member(ours, group).unwrap_or(true);
                let blocked = self.blocked_group(group, is_suspended)?;
                Some((group.name.to_string(), blocked))
            })
            .collect()
    }

    /// A group's timer comes with its members, so it is known whenever they are.
    fn blocked_group(&self, group: &Group, is_suspended: bool) -> Option<BlockedReason> {
        if group.has_left {
            Some(BlockedReason::LeftGroup)
        } else if is_suspended {
            Some(BlockedReason::Suspended)
        } else if group.membership.timer_seconds > 0 {
            Some(BlockedReason::TimerActive)
        } else if group.audience.is_paused {
            Some(BlockedReason::AudienceChanged)
        } else if self.memberships.is_unconfirmable(group.id) {
            Some(BlockedReason::MembershipUnconfirmed)
        } else {
            None
        }
    }
}

/// How the room for waiting texts is shared at this moment.
#[derive(Debug, Clone, Copy)]
pub(super) struct Shares<'state> {
    pub routes: &'state Routes,
    apps: usize,
    capacity: Usage,
}

impl<'state> Shares<'state> {
    pub fn new(routes: &'state Routes, settings: &Settings) -> Self {
        Self {
            routes,
            apps: settings.apps().len(),
            capacity: Usage {
                places: Collection::IncomingMessages.limit(),
                bytes: fair_share::incoming_bytes(settings.data_budget_bytes()),
            },
        }
    }

    /// Whether one more text of `bytes` bytes fits for `app`, beside what `waiting` holds.
    pub fn have_room(&self, app: &Name, waiting: &[WaitingText], bytes: usize) -> bool {
        let owner = |text: &WaitingText| {
            let id = text.assignment?;
            let assignment = self.routes.assignments.iter().find(|held| held.id == id)?;
            Some(&assignment.app)
        };
        let mut held: BTreeMap<Option<&Name>, Usage> = BTreeMap::new();
        for text in waiting {
            let usage = held.entry(owner(text)).or_default();
            usage.places += 1;
            usage.bytes += text.bytes;
        }
        let mine = held.remove(&Some(app)).unwrap_or_default();
        let unowned = held.remove(&None).unwrap_or_default();
        let others: Vec<Usage> = held.into_values().collect();
        fair_share::has_room(
            self.capacity,
            self.apps,
            mine,
            &others,
            unowned,
            u64::try_from(bytes).unwrap_or(u64::MAX),
        )
    }
}
