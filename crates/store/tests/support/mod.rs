#![allow(dead_code, reason = "each test target uses part of this module")]

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use sig_comm_core::limits::{Collection, MAXIMUM_STORED_VALUE_BYTES};
use sig_comm_store::{Purpose, Store, StoreError};

pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "sig-comm-store-{}-{number}-{name}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("a temporary folder");
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// The bytes of every file in the folder.
    pub fn contents(&self) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(&self.0)
            .expect("the folder is readable")
            .map(|entry| entry.expect("an entry"))
            .filter(|entry| entry.path().is_file())
            .map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                (name, fs::read(entry.path()).expect("a readable file"))
            })
            .collect()
    }

    pub fn size_on_disk(&self) -> u64 {
        fs::read_dir(&self.0)
            .expect("the folder is readable")
            .filter_map(|entry| entry.ok()?.metadata().ok())
            .map(|metadata| metadata.len())
            .sum()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ignored = fs::remove_dir_all(&self.0);
    }
}

/// Sends a line to the parent test. The leading break separates it from the test harness's output,
/// and one write keeps a stopped child from sending half a line.
pub fn report(line: &str) {
    std::io::stdout()
        .write_all(format!("\n{line}\n").as_bytes())
        .expect("reported");
}

/// This test program again, running only the test `name`.
pub fn run_again(name: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().expect("the test program"));
    command.args([name, "--exact", "--nocapture", "--test-threads=1"]);
    command
}

/// The same, allowed to grow no file beyond `blocks` blocks of 512 bytes, as on a full disk.
pub fn run_again_with_file_size_limit(name: &str, blocks: u64) -> Command {
    let script = format!("trap '' XFSZ; ulimit -f {blocks}; exec \"$0\" \"$@\"");
    let mut command = Command::new("sh");
    command
        .args(["-c", &script])
        .arg(std::env::current_exe().expect("the test program"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"]);
    command
}

/// Fills the store with large values until new work is refused.
#[expect(clippy::panic, reason = "a test fails by panicking")]
pub fn fill(store: &mut Store, first_key: u32) -> u32 {
    let value = vec![7_u8; MAXIMUM_STORED_VALUE_BYTES];
    let mut key = first_key;
    loop {
        let outcome = store.write(Purpose::NewWork, |transaction| {
            transaction.put_record(Collection::ClientIds, &key.to_be_bytes(), &value)
        });
        match outcome {
            Ok(()) => key += 1,
            Err(StoreError::Full) => return key,
            Err(other) => panic!("filling failed: {other:?}"),
        }
    }
}

/// `fill` stops at the first large value that does not fit, which leaves room for small ones.
pub fn fill_to_the_last_page(store: &mut Store) {
    let first_small = fill(store, 0);
    for key in first_small..first_small + 10_000 {
        let outcome = store.write(Purpose::NewWork, |transaction| {
            transaction.put_record(Collection::ClientIds, &key.to_be_bytes(), &[7; 1_000])
        });
        if outcome == Err(StoreError::Full) {
            return;
        }
        outcome.expect("saved");
    }
}
