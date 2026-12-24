//! Who may enter the folder that holds the sockets. Its owner and mode stay as they are. An
//! access list adds search permission, which opens what is known by name and shows nothing else.

use std::path::Path;

/// Lets exactly the named accounts and the administrators search `folder`, in place of whoever
/// could before. Says whether it did.
#[cfg(target_os = "macos")]
#[must_use]
pub fn admit(folder: &Path, account_names: &[String]) -> bool {
    use std::time::Duration;

    let is_plain = |name: &String| {
        !name.is_empty()
            && !name.starts_with('-')
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    };
    let (true, Some(folder)) = (account_names.iter().all(is_plain), folder.to_str()) else {
        return false;
    };
    let change = |arguments: &[&str]| {
        crate::command::answer_of(Path::new("/bin/chmod"), arguments, Duration::from_secs(5))
            .is_some()
    };
    let mut entries: Vec<String> = account_names
        .iter()
        .map(|name| format!("user:{name} allow search"))
        .collect();
    entries.push("group:admin allow search".to_owned());
    change(&["-N", folder]) && entries.iter().all(|entry| change(&["+a", entry, folder]))
}

/// Only macOS is served. Elsewhere the folder stays closed to every other account.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn admit(_folder: &Path, _account_names: &[String]) -> bool {
    false
}
