//! Which apps each chat reaches, and what ties that app to its computer account.
//!
//! Work is bound to an app's scope and messages to their chat's assignment, so that neither passes
//! to another app or another account, whatever their names and user IDs.

use std::fmt::Write;
use std::time::SystemTime;

use crate::client_request::ScopeId;
use crate::link::AccountId;
use crate::name::Name;

const RANDOM_BYTES: usize = 16;

/// The operating system's permanent identifier of a computer account. A new account gets another
/// one even under the same name and user ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountIdentity([u8; 16]);

impl AccountIdentity {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// One chat's route to one app, for as long as neither changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AssignmentId([u8; 16]);

impl AssignmentId {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// An app and the computer account it was admitted with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppBinding {
    pub name: Name,
    pub user_id: u32,
    pub identity: AccountIdentity,
    pub scope: ScopeId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub chat: AccountId,
    pub app: Name,
    pub id: AssignmentId,
    /// When the chat became this app's, by Signal's time. Nothing for one saved before that was
    /// kept.
    pub since: Option<SystemTime>,
}

impl Assignment {
    /// Whether what was sent at `sent` was sent before the chat became this app's, and so is not
    /// for it (TR-6). A message that does not say cannot be shown to be later.
    #[must_use]
    pub fn began_after(&self, sent: Option<SystemTime>) -> bool {
        self.since
            .is_some_and(|since| sent.is_none_or(|sent| sent < since))
    }
}

/// Every app that has been admitted and every chat that has one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Routes {
    pub apps: Vec<AppBinding>,
    pub assignments: Vec<Assignment>,
}

impl Routes {
    #[must_use]
    pub fn binding(&self, app: &Name) -> Option<&AppBinding> {
        self.apps.iter().find(|binding| binding.name == *app)
    }

    /// Only an unambiguous single assignment can receive legacy events without an owner.
    #[must_use]
    pub fn assignment_of(&self, chat: AccountId) -> Option<&Assignment> {
        let mut matches = self
            .assignments
            .iter()
            .filter(|assignment| assignment.chat == chat);
        let only = matches.next()?;
        matches.next().is_none().then_some(only)
    }

    /// Puts back the binding and the chats that `saved` has for each of `removed`. An app that now
    /// names one of those chats gets it only once the removal is confirmed.
    pub fn keep_apps(&mut self, saved: &Self, removed: &[Name]) {
        for binding in &saved.apps {
            if !removed.contains(&binding.name) || self.binding(&binding.name).is_some() {
                continue;
            }
            self.apps.push(binding.clone());
            for assignment in &saved.assignments {
                if assignment.app == binding.name {
                    // Keep other continuing listeners, but defer a transfer to a new app.
                    self.assignments.retain(|claim| {
                        claim.chat != assignment.chat || saved.assignments.contains(claim)
                    });
                    self.assignments.push(assignment.clone());
                }
            }
        }
    }

    /// Ends the assignment of every chat that is no longer kept. None is added.
    pub fn keep_chats(&mut self, is_kept: impl Fn(AccountId) -> bool) {
        self.assignments
            .retain(|assignment| is_kept(assignment.chat));
    }
}

/// An app as the settings declare it, with what could be found out about it.
#[derive(Debug, Clone)]
pub struct Declared {
    pub name: Name,
    pub user_id: u32,
    /// None when the account cannot be checked.
    pub identity: Option<AccountIdentity>,
    /// The permanent ID of each named chat, or none where no trusted chat has the name.
    pub chats: Vec<Option<AccountId>>,
}

/// Whether the administrator has asked for these settings just now, which approves a changed
/// account, or they are only read again at a start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occasion {
    Start,
    Reload,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteRefusal {
    Unverifiable(Name),
    Untrusted(Name),
    NoRandomness,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub routes: Routes,
    /// The apps that may connect. The others keep what is theirs and get nothing.
    pub admitted: Vec<Name>,
}

fn scope_from(bytes: [u8; RANDOM_BYTES]) -> Option<ScopeId> {
    let mut written = String::with_capacity(2 * RANDOM_BYTES);
    for byte in bytes {
        write!(written, "{byte:02x}").ok()?;
    }
    ScopeId::parse(&written)
}

/// The routes that follow from `declared`, keeping every scope and ID that nothing has changed.
/// A chat that is newly an app's is its from `now` on, by Signal's time.
///
/// # Errors
/// A reload refuses an account that cannot be checked and a chat that is not trusted. A start
/// leaves those out instead, so that they cannot lock the administrator out.
pub fn plan(
    saved: &Routes,
    declared: &[Declared],
    occasion: Occasion,
    now: SystemTime,
    mut random: impl FnMut() -> Option<[u8; RANDOM_BYTES]>,
) -> Result<Plan, RouteRefusal> {
    let mut plan = Plan {
        routes: Routes::default(),
        admitted: Vec::new(),
    };
    for app in declared {
        let before = saved.binding(&app.name);
        let is_same = |binding: &AppBinding| {
            binding.user_id == app.user_id && app.identity == Some(binding.identity)
        };
        let (binding, is_replaced) = match (app.identity, before) {
            (_, Some(binding)) if is_same(binding) => {
                plan.admitted.push(app.name.clone());
                (Some(binding.clone()), false)
            }
            (None, _) if occasion == Occasion::Reload => {
                return Err(RouteRefusal::Unverifiable(app.name.clone()));
            }
            // A changed account waits for the administrator to reload.
            (Some(_), Some(binding)) if occasion == Occasion::Start => {
                (Some(binding.clone()), false)
            }
            (None, binding) => (binding.cloned(), false),
            (Some(identity), binding) => {
                let scope = random()
                    .and_then(scope_from)
                    .ok_or(RouteRefusal::NoRandomness)?;
                plan.admitted.push(app.name.clone());
                let new = AppBinding {
                    name: app.name.clone(),
                    user_id: app.user_id,
                    identity,
                    scope,
                };
                (Some(new), binding.is_some())
            }
        };
        plan.routes.apps.extend(binding);
        for chat in &app.chats {
            let Some(chat) = *chat else {
                if occasion == Occasion::Reload {
                    return Err(RouteRefusal::Untrusted(app.name.clone()));
                }
                continue;
            };
            let kept = saved.assignments.iter().find(|assignment| {
                !is_replaced && assignment.chat == chat && assignment.app == app.name
            });
            let assignment = match kept {
                Some(kept) => kept.clone(),
                None => Assignment {
                    chat,
                    app: app.name.clone(),
                    id: AssignmentId(random().ok_or(RouteRefusal::NoRandomness)?),
                    since: Some(now),
                },
            };
            plan.routes.assignments.push(assignment);
        }
    }
    Ok(plan)
}
