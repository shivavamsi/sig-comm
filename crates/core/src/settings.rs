//! The administrator's settings. A value of [`Settings`] has passed every check.

use std::collections::HashSet;
use std::fmt;

use crate::host::Account;
use crate::limits::{
    DEFAULT_DATA_BUDGET_BYTES, DEFAULT_SENDER_MESSAGES_PER_MINUTE, DEFAULT_STATUS_CONNECTIONS,
    MAXIMUM_APPS, MAXIMUM_SENDER_MESSAGES_PER_MINUTE, MAXIMUM_STATUS_CONNECTIONS,
};
use crate::name::Name;

const BYTES_PER_MB: u64 = 1_000_000;

/// What a settings file states, before any of it is trusted.
#[derive(Debug, Default)]
pub struct DeclaredSettings {
    pub data_budget_mb: Option<i64>,
    pub sender_messages_per_minute: Option<i64>,
    pub status_max_connections: Option<i64>,
    pub apps: Vec<DeclaredApp>,
}

#[derive(Debug)]
pub struct DeclaredApp {
    pub name: String,
    pub user_id: Option<i64>,
    pub chats: Vec<String>,
    pub receive_own_messages: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    data_budget_bytes: u64,
    sender_messages_per_minute: u32,
    status_max_connections: u32,
    apps: Vec<App>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    name: Name,
    user_id: u32,
    chats: Vec<Name>,
    receive_own_messages: bool,
}

impl App {
    #[must_use]
    pub const fn name(&self) -> &Name {
        &self.name
    }

    #[must_use]
    pub const fn user_id(&self) -> u32 {
        self.user_id
    }

    #[must_use]
    pub fn chats(&self) -> &[Name] {
        &self.chats
    }
}

/// The first thing wrong with a settings file, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsProblem {
    pub setting: String,
    pub problem: Problem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    NotToml { line: usize },
    TooLargeFile,
    Unknown,
    WrongType,
    OutOfRange,
    Missing,
    BadName,
    Repeated,
    TooMany,
    NotAPersonsAccount(Account),
    UntrustedChat,
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotToml { line } => write!(formatter, "is not valid TOML at line {line}"),
            Self::TooLargeFile => formatter.write_str("is larger than 256 KiB"),
            Self::Unknown => formatter.write_str("is not a known setting"),
            Self::WrongType => formatter.write_str("has the wrong type"),
            Self::OutOfRange => formatter.write_str("is out of range"),
            Self::Missing => formatter.write_str("is missing"),
            Self::BadName => formatter.write_str(
                "needs a name of 1 to 32 lowercase letters, digits, hyphens or underscores",
            ),
            Self::Repeated => formatter.write_str("is used more than once"),
            Self::TooMany => formatter.write_str("has more entries than are allowed"),
            Self::UntrustedChat => formatter.write_str("names a chat that is not trusted"),
            Self::NotAPersonsAccount(account) => formatter.write_str(match account {
                Account::Missing => "names a user that does not exist",
                Account::Root => "names root",
                Account::Service => "names a service account",
                Account::Ordinary | Account::Administrator | Account::Unknown => {
                    "names a user that cannot be checked"
                }
            }),
        }
    }
}

impl fmt::Display for SettingsProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.setting, self.problem)
    }
}

impl SettingsProblem {
    #[must_use]
    pub fn new(setting: impl Into<String>, problem: Problem) -> Self {
        Self {
            setting: setting.into(),
            problem,
        }
    }
}

fn number_within(
    setting: &str,
    declared: Option<i64>,
    default: u32,
    maximum: u32,
) -> Result<u32, SettingsProblem> {
    let Some(value) = declared else {
        return Ok(default);
    };
    u32::try_from(value)
        .ok()
        .filter(|value| (1..=maximum).contains(value))
        .ok_or_else(|| SettingsProblem::new(setting, Problem::OutOfRange))
}

fn data_budget_bytes(declared: Option<i64>) -> Result<u64, SettingsProblem> {
    let Some(megabytes) = declared else {
        return Ok(DEFAULT_DATA_BUDGET_BYTES);
    };
    u64::try_from(megabytes)
        .ok()
        .filter(|&megabytes| megabytes >= 1)
        .and_then(|megabytes| megabytes.checked_mul(BYTES_PER_MB))
        .ok_or_else(|| SettingsProblem::new("data_budget_mb", Problem::OutOfRange))
}

fn check_app(
    declared: &DeclaredApp,
    account_of: &impl Fn(u32) -> Account,
) -> Result<App, SettingsProblem> {
    let at = |field: &str| format!("apps.{}.{field}", declared.name);
    let name = Name::parse(&declared.name)
        .ok_or_else(|| SettingsProblem::new("apps", Problem::BadName))?;
    let user_id = declared
        .user_id
        .ok_or_else(|| SettingsProblem::new(at("user_id"), Problem::Missing))?;
    let user_id = u32::try_from(user_id)
        .map_err(|_outside| SettingsProblem::new(at("user_id"), Problem::OutOfRange))?;
    match account_of(user_id) {
        // A person's own login may be an app, also one that may administer the computer.
        Account::Ordinary | Account::Administrator => {}
        other => {
            return Err(SettingsProblem::new(
                at("user_id"),
                Problem::NotAPersonsAccount(other),
            ));
        }
    }
    let chats = declared
        .chats
        .iter()
        .map(|chat| {
            Name::parse(chat).ok_or_else(|| SettingsProblem::new(at("chats"), Problem::BadName))
        })
        .collect::<Result<_, _>>()?;
    Ok(App {
        name,
        user_id,
        chats,
        receive_own_messages: declared.receive_own_messages.unwrap_or(true),
    })
}

fn check_apps(
    declared: &[DeclaredApp],
    account_of: &impl Fn(u32) -> Account,
) -> Result<Vec<App>, SettingsProblem> {
    if declared.len() > MAXIMUM_APPS {
        return Err(SettingsProblem::new("apps", Problem::TooMany));
    }
    let mut names = HashSet::new();
    let mut apps = Vec::with_capacity(declared.len());
    for entry in declared {
        let app = check_app(entry, account_of)?;
        let repeated = |setting: String| SettingsProblem::new(setting, Problem::Repeated);
        if !names.insert(app.name.clone()) {
            return Err(repeated(format!("apps.{}", app.name)));
        }
        let mut chats = HashSet::new();
        if !app.chats.iter().all(|chat| chats.insert(chat)) {
            return Err(repeated(format!("apps.{}.chats", app.name)));
        }
        apps.push(app);
    }
    Ok(apps)
}

impl Settings {
    /// # Errors
    /// Reports the first setting that is out of range, conflicting or names an unusable account.
    pub fn check(
        declared: &DeclaredSettings,
        account_of: impl Fn(u32) -> Account,
    ) -> Result<Self, SettingsProblem> {
        Ok(Self {
            data_budget_bytes: data_budget_bytes(declared.data_budget_mb)?,
            sender_messages_per_minute: number_within(
                "sender_messages_per_minute",
                declared.sender_messages_per_minute,
                DEFAULT_SENDER_MESSAGES_PER_MINUTE,
                MAXIMUM_SENDER_MESSAGES_PER_MINUTE,
            )?,
            status_max_connections: number_within(
                "status_max_connections",
                declared.status_max_connections,
                DEFAULT_STATUS_CONNECTIONS,
                MAXIMUM_STATUS_CONNECTIONS,
            )?,
            apps: check_apps(&declared.apps, &account_of)?,
        })
    }

    #[must_use]
    pub const fn data_budget_bytes(&self) -> u64 {
        self.data_budget_bytes
    }

    #[must_use]
    pub const fn sender_messages_per_minute(&self) -> u32 {
        self.sender_messages_per_minute
    }

    #[must_use]
    pub const fn status_max_connections(&self) -> u32 {
        self.status_max_connections
    }

    #[must_use]
    pub fn apps(&self) -> &[App] {
        &self.apps
    }

    /// Whether `app` is given what its owner writes on other devices. False of an app there is
    /// none of.
    #[must_use]
    pub fn gives_own_messages(&self, app: &Name) -> bool {
        self.apps
            .iter()
            .any(|held| held.name == *app && held.receive_own_messages)
    }
}
