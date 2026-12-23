#![allow(dead_code, reason = "each test target uses part of this module")]
#![allow(clippy::panic, reason = "a panic is how a test helper fails")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use serde_json::Value;

pub const RECORDS: &str = "docs/dependencies.md";

pub struct Release {
    pub name: String,
    pub version: String,
    pub commit: String,
    pub published: SystemTime,
    pub adopted: SystemTime,
}

impl Release {
    /// What identifies this release and no other: its commit, or its version on crates.io.
    pub fn pin(&self) -> &str {
        if self.commit == "-" {
            &self.version
        } else {
            &self.commit
        }
    }
}

pub struct Exception {
    pub name: String,
    pub release: String,
    pub rule: String,
    pub reason: String,
    pub reviewer: String,
    pub revisit_by: SystemTime,
}

impl Exception {
    pub fn lets_adopt(&self, release: &Release) -> bool {
        self.rule == "age" && self.name == release.name && self.release == release.pin()
    }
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

pub fn exceptions() -> Vec<Exception> {
    table("Exceptions")
        .into_iter()
        .map(|row| {
            assert!(row.iter().all(|cell| !cell.is_empty()), "blank: {row:?}");
            let [name, release, rule, reason, reviewer, revisit_by] = <[String; 6]>::try_from(row)
                .unwrap_or_else(|row| panic!("an exception needs six cells: {row:?}"));
            Exception {
                name,
                release: release.trim_matches('`').to_owned(),
                rule,
                reason,
                reviewer,
                revisit_by: time(&revisit_by),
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

/// A dependency that a crate of this workspace names in its own manifest.
pub struct Dependency {
    pub name: String,
    pub source: String,
    pub requirement: String,
}

impl Dependency {
    /// The one commit or version it can resolve to, unless it is pinned less exactly.
    pub fn pin(&self) -> Option<&str> {
        if self.source.starts_with("git+") {
            let (_, commit) = self.source.split_once("?rev=")?;
            let is_commit = commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit());
            is_commit.then_some(commit)
        } else {
            let version = self.requirement.strip_prefix('=')?;
            let is_exact = version.split('.').count() == 3
                && version.bytes().all(|b| b.is_ascii_digit() || b == b'.');
            is_exact.then_some(version)
        }
    }
}

/// Every direct dependency except our own crates. Cargo reads the manifests, so spelling does not matter.
pub fn direct_dependencies() -> Vec<Dependency> {
    let output = Command::new(std::env::var_os("CARGO").expect("cargo runs the tests"))
        .args(["metadata", "--no-deps", "--offline", "--format-version=1"])
        .arg("--manifest-path")
        .arg(project_path("Cargo.toml"))
        .output()
        .expect("cargo starts");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "cargo metadata failed: {errors}");
    let metadata: Value = serde_json::from_slice(&output.stdout).expect("cargo writes JSON");
    let packages = metadata["packages"].as_array().expect("a package list");
    let our_folders: Vec<_> = packages
        .iter()
        .filter_map(|package| Path::new(package["manifest_path"].as_str()?).parent())
        .collect();
    let is_ours = |dependency: &&Value| {
        let folder = dependency["path"].as_str().map(Path::new);
        folder.is_some_and(|folder| our_folders.contains(&folder))
    };
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    packages
        .iter()
        .flat_map(|package| package["dependencies"].as_array().expect("a list"))
        .filter(|dependency| !is_ours(dependency))
        .map(|dependency| Dependency {
            name: text(&dependency["name"]),
            source: text(&dependency["source"]),
            requirement: text(&dependency["req"]),
        })
        .collect()
}
