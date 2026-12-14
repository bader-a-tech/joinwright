//! Polls the design file the MCP server saves, and rebuilds the scene when it changes.
//! Polling is cheap: a metadata call each time, and the file is read only when its size
//! or modification time moved. The bytes are compared too, so a rewrite of the same
//! design doesn't redraw anything.

use crate::scene::{Scene, build};
use joinwright_core::catalog::Catalog;
use joinwright_core::project::Project;
use joinwright_engine::Engine;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug)]
pub enum Poll {
    /// Nothing new since the last poll.
    Unchanged,
    /// The file doesn't exist. Reported once until it appears.
    Missing,
    /// The file changed and this is the new design.
    Changed(Scene),
    /// The file changed but can't be used; the reason names the file. Reported once per
    /// version of the file. The last good scene stays on screen.
    Invalid(String),
}

pub struct DesignWatcher {
    path: PathBuf,
    catalog: Catalog,
    stamp: Option<(u64, SystemTime)>,
    bytes: Option<Vec<u8>>,
    missing_reported: bool,
}

impl DesignWatcher {
    pub fn new(path: PathBuf, catalog: Catalog) -> Self {
        DesignWatcher {
            path,
            catalog,
            stamp: None,
            bytes: None,
            missing_reported: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn poll(&mut self) -> Poll {
        let Ok(meta) = std::fs::metadata(&self.path) else {
            self.stamp = None;
            self.bytes = None;
            if self.missing_reported {
                return Poll::Unchanged;
            }
            self.missing_reported = true;
            return Poll::Missing;
        };
        self.missing_reported = false;
        let stamp = (
            meta.len(),
            meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        );
        if self.stamp == Some(stamp) {
            return Poll::Unchanged;
        }
        let Ok(bytes) = std::fs::read(&self.path) else {
            // The server may be renaming the file over this one right now; try next poll.
            return Poll::Unchanged;
        };
        self.stamp = Some(stamp);
        if self.bytes.as_deref() == Some(&bytes[..]) {
            return Poll::Unchanged;
        }
        let result = self.load(&bytes);
        self.bytes = Some(bytes);
        match result {
            Ok(scene) => Poll::Changed(scene),
            Err(reason) => Poll::Invalid(format!("{}: {reason}", self.path.display())),
        }
    }

    fn load(&self, bytes: &[u8]) -> Result<Scene, String> {
        let text =
            std::str::from_utf8(bytes).map_err(|_| "the file isn't UTF-8 text".to_string())?;
        let project = Project::from_json(text).map_err(|error| error.to_string())?;
        let mut engine = Engine::new(self.catalog.clone());
        engine
            .load(project)
            .map_err(|rejection| rejection.to_string())?;
        Ok(build(engine.pieces()))
    }
}

/// Where the design lives when nothing else is said: `JOINWRIGHT_DESIGN` if set,
/// otherwise `Documents/Joinwright/design.json` in the home folder. The caller passes
/// the two environment values so this stays a pure function.
pub fn default_design_path(override_path: Option<String>, home: Option<String>) -> PathBuf {
    if let Some(path) = override_path.filter(|p| !p.trim().is_empty()) {
        return PathBuf::from(path);
    }
    let home = home.unwrap_or_else(|| ".".to_string());
    PathBuf::from(home)
        .join("Documents")
        .join("Joinwright")
        .join("design.json")
}

/// `default_design_path` with the real environment: `JOINWRIGHT_DESIGN`, then
/// `USERPROFILE` on Windows or `HOME` elsewhere.
pub fn design_path_from_env() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .ok()
        .or_else(|| std::env::var("HOME").ok());
    default_design_path(std::env::var("JOINWRIGHT_DESIGN").ok(), home)
}
