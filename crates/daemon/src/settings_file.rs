//! Reads the administrator's settings file into checked settings.

use std::io::Read;
use std::ops::Range;
use std::path::Path;

use sig_comm_core::host::{HostSystem, ProtectionFault};
use sig_comm_core::limits::SETTINGS_FILE_BYTES;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::settings::{DeclaredApp, DeclaredSettings, Problem, Settings, SettingsProblem};
use toml::{Table, Value};

const FILE_NAME: &str = "settings.toml";
/// Keeps a refusal that names a setting within one answer.
const LONGEST_SETTING_NAME_CHARACTERS: usize = 100;

/// # Errors
/// Reports why the file cannot be used, naming the first thing wrong in it.
pub fn load(path: &Path, host: &dyn HostSystem) -> Result<Settings, BlockReason> {
    let text = read(path, host)?;
    declared(&text)
        .and_then(|declared| Settings::check(&declared, |user_id| host.account(user_id)))
        .map_err(BlockReason::SettingsInvalid)
}

fn read(path: &Path, host: &dyn HostSystem) -> Result<String, BlockReason> {
    let file = host
        .open_protected_file(path)
        .map_err(|fault| match fault {
            ProtectionFault::Missing => BlockReason::SettingsMissing,
            ProtectionFault::Weak => BlockReason::SettingsUnprotected,
            ProtectionFault::Unavailable => BlockReason::SettingsUnreadable,
        })?;
    let mut bytes = Vec::new();
    file.take(SETTINGS_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_cause| BlockReason::SettingsUnreadable)?;
    if bytes.len() as u64 > SETTINGS_FILE_BYTES {
        return Err(invalid_file(Problem::TooLargeFile));
    }
    String::from_utf8(bytes).map_err(|error| {
        let valid_bytes = error.utf8_error().valid_up_to();
        let line = line_of(error.as_bytes(), valid_bytes);
        invalid_file(Problem::NotToml { line })
    })
}

fn invalid_file(problem: Problem) -> BlockReason {
    BlockReason::SettingsInvalid(SettingsProblem::new(FILE_NAME, problem))
}

fn line_of(text: &[u8], position: usize) -> usize {
    let before = &text[..position.min(text.len())];
    before.split(|&byte| byte == b'\n').count()
}

fn declared(text: &str) -> Result<DeclaredSettings, SettingsProblem> {
    let table: Table = toml::from_str(text).map_err(|error| {
        let position = error.span().map_or(0, |Range { start, .. }| start);
        let line = line_of(text.as_bytes(), position);
        SettingsProblem::new(FILE_NAME, Problem::NotToml { line })
    })?;
    let mut settings = DeclaredSettings::default();
    for (name, value) in &table {
        match name.as_str() {
            "data_budget_mb" => settings.data_budget_mb = Some(integer(name, value)?),
            "sender_messages_per_minute" => {
                settings.sender_messages_per_minute = Some(integer(name, value)?);
            }
            "status_max_connections" => {
                settings.status_max_connections = Some(integer(name, value)?);
            }
            "apps" => settings.apps = apps(value)?,
            _ => return Err(problem(name, Problem::Unknown)),
        }
    }
    Ok(settings)
}

fn problem(setting: &str, problem: Problem) -> SettingsProblem {
    let shortened: String = setting
        .chars()
        .take(LONGEST_SETTING_NAME_CHARACTERS)
        .collect();
    SettingsProblem::new(shortened, problem)
}

fn integer(setting: &str, value: &Value) -> Result<i64, SettingsProblem> {
    value
        .as_integer()
        .ok_or_else(|| problem(setting, Problem::WrongType))
}

fn boolean(setting: &str, value: &Value) -> Result<bool, SettingsProblem> {
    value
        .as_bool()
        .ok_or_else(|| problem(setting, Problem::WrongType))
}

fn table<'value>(setting: &str, value: &'value Value) -> Result<&'value Table, SettingsProblem> {
    value
        .as_table()
        .ok_or_else(|| problem(setting, Problem::WrongType))
}

fn apps(value: &Value) -> Result<Vec<DeclaredApp>, SettingsProblem> {
    table("apps", value)?
        .iter()
        .map(|(name, entry)| app(name, entry))
        .collect()
}

fn app(name: &str, entry: &Value) -> Result<DeclaredApp, SettingsProblem> {
    let path = format!("apps.{name}");
    let mut app = DeclaredApp {
        name: name.to_owned(),
        user_id: None,
        chats: Vec::new(),
        receive_own_messages: None,
    };
    for (field, value) in table(&path, entry)? {
        let setting = format!("{path}.{field}");
        match field.as_str() {
            "user_id" => app.user_id = Some(integer(&setting, value)?),
            "chats" => app.chats = names(&setting, value)?,
            "receive_own_messages" => app.receive_own_messages = Some(boolean(&setting, value)?),
            _ => return Err(problem(&setting, Problem::Unknown)),
        }
    }
    Ok(app)
}

fn names(setting: &str, value: &Value) -> Result<Vec<String>, SettingsProblem> {
    let wrong_type = || problem(setting, Problem::WrongType);
    value
        .as_array()
        .ok_or_else(wrong_type)?
        .iter()
        .map(|name| name.as_str().map(str::to_owned).ok_or_else(wrong_type))
        .collect()
}
