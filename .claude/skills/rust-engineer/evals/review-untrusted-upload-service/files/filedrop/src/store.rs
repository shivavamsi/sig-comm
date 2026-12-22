//! Stores uploaded files on disk and remembers who owns them.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

struct FileMeta {
    owner: String,
    path: PathBuf,
}

/// File storage.
pub struct Store {
    root: PathBuf,
    files: Mutex<HashMap<u64, FileMeta>>,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            files: Mutex::new(HashMap::new()),
        }
    }

    /// Saves `body` as `name` and returns the new file's id.
    pub async fn save(&self, owner: &str, name: &str, body: &[u8]) -> io::Result<u64> {
        let path = self.root.join(name);
        std::fs::write(&path, body)?;
        let mut files = self.files.lock().unwrap();
        let id = files.len() as u64 + 1;
        files.insert(
            id,
            FileMeta {
                owner: owner.to_string(),
                path,
            },
        );
        self.audit(id).await;
        Ok(id)
    }

    /// Returns the contents of a file the user owns.
    pub fn read(&self, user: &str, id: u64) -> io::Result<Vec<u8>> {
        let files = self.files.lock().unwrap();
        match files.get(&id) {
            Some(meta) if meta.owner == user => std::fs::read(&meta.path),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// Deletes a file.
    pub fn delete(&self, user: &str, id: u64) -> io::Result<()> {
        let removed = self.files.lock().unwrap().remove(&id);
        if let Some(meta) = removed {
            println!("{user} deleted {}", meta.path.display());
            std::fs::remove_file(meta.path)?;
        }
        Ok(())
    }

    async fn audit(&self, id: u64) {
        println!("stored file {id}");
    }
}
