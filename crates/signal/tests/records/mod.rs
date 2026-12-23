#![allow(dead_code, reason = "each test target uses part of this module")]
#![allow(clippy::panic, reason = "a panic is how a test helper fails")]

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

pub const RECORDS: &str = "docs/dependencies.md";

pub struct Release {
    pub name: String,
    pub version: String,
    pub commit: String,
    pub published: SystemTime,
    pub adopted: SystemTime,
}

// Found at run time: a copy of the project may reuse a test program built somewhere else.
fn project_path(file: &str) -> PathBuf {
    let package = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs the tests");
    PathBuf::from(package).join("../..").join(file)
}

pub fn exists(file: &str) -> bool {
    project_path(file).exists()
}

pub fn read(file: &str) -> String {
    fs::read_to_string(project_path(file))
        .unwrap_or_else(|error| panic!("cannot read {file}: {error}"))
}

/// The rows of the first table under a `## heading`, without its two header lines.
pub fn table(heading: &str) -> Vec<Vec<String>> {
    let document = read(RECORDS);
    let section = document
        .split("\n## ")
        .find(|section| section.lines().next() == Some(heading))
        .unwrap_or_else(|| panic!("{RECORDS} has no section named {heading}"));
    section
        .lines()
        .skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'))
        .skip(2)
        .map(|line| {
            let inner = line.trim_matches('|');
            inner
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect()
        })
        .collect()
}

pub fn releases() -> Vec<Release> {
    table("Releases")
        .into_iter()
        .map(|row| {
            let [name, version, commit, published, adopted] = <[String; 5]>::try_from(row)
                .unwrap_or_else(|row| panic!("a release needs five cells: {row:?}"));
            Release {
                name,
                version,
                commit: commit.trim_matches('`').to_owned(),
                published: time(&published),
                adopted: time(&adopted),
            }
        })
        .collect()
}

/// Reads a UTC time written as `2026-12-02T03:28:14Z`.
pub fn time(text: &str) -> SystemTime {
    let numbers: Vec<u64> = text
        .strip_suffix('Z')
        .unwrap_or_default()
        .split(['-', 'T', ':'])
        .filter_map(|number| number.parse().ok())
        .collect();
    let [year, month, day, hour, minute, second] = numbers[..] else {
        panic!("not a UTC time: {text}");
    };
    let days = days_since_1970(year, month, day);
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second;
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// Howard Hinnant's `days_from_civil`, for dates from 1970 on.
fn days_since_1970(year: u64, month: u64, day: u64) -> u64 {
    let year = if month <= 2 { year - 1 } else { year };
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let year_of_era = year % 400;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    year / 400 * 146_097 + day_of_era - 719_468
}

/// Name and requirement of each workspace dependency that is not one of our own crates.
pub fn external_dependencies() -> Vec<(String, String)> {
    read("Cargo.toml")
        .lines()
        .skip_while(|line| *line != "[workspace.dependencies]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(" = "))
        .filter(|(_, requirement)| !requirement.contains("path = "))
        .map(|(name, requirement)| (name.to_owned(), requirement.to_owned()))
        .collect()
}

/// The text in quotes after `key = `, or the whole requirement when it is one quoted version.
pub fn quoted<'line>(requirement: &'line str, key: &str) -> Option<&'line str> {
    let start = match requirement.split_once(&format!("{key} = \"")) {
        Some((_, after)) => after,
        None if key == "version" => requirement.strip_prefix('"')?,
        None => return None,
    };
    start.split_once('"').map(|(value, _)| value)
}
