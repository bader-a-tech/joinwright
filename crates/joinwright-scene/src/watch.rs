//! Polls the design file the MCP server saves, and rebuilds the scene when it changes.
//! Polling is cheap: a metadata call each time, and the file is read only when its size
//! or modification time moved, or when it changed so recently that the time can't be
//! trusted. The bytes are compared too, so a rewrite of the same design doesn't redraw
//! anything.

use crate::scene::{Scene, build};
use joinwright_core::catalog::Catalog;
use joinwright_core::project::Project;
use joinwright_engine::Engine;
use std::fs::Metadata;
use std::io::{ErrorKind, Read};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The largest design file I read. A real design is a few kilobytes; anything near this
/// is not one, and reading it every poll would stall FreeCAD.
pub const MAX_DESIGN_BYTES: u64 = 64 * 1024 * 1024;

/// A modification time younger than this may not have ticked since the last write, so
/// a same-size rewrite could share it. Until a file is this old, I compare bytes.
const SETTLE: Duration = Duration::from_secs(2);

/// What one poll found.
#[derive(Debug)]
pub enum Poll {
    /// Nothing new since the last poll.
    Unchanged,
    /// The file doesn't exist. Reported once until it appears.
    Missing,
    /// The file changed and this is the new design.
    Changed(Scene),
    /// The file can't be used: it can't be read, is too big, or doesn't hold a valid
    /// design. The text names the file and the reason. Each problem is reported once.
    /// Nothing is drawn, so the caller keeps showing the last good scene.
    Invalid(String),
}

/// Watches one design file. Call [`DesignWatcher::poll`] on a timer.
pub struct DesignWatcher {
    path: PathBuf,
    catalog: Catalog,
    /// Size and modification time of the last file read, once that time had settled.
    stamp: Option<(u64, SystemTime)>,
    /// The last file read, kept while the file is missing so its return isn't a change.
    bytes: Option<Vec<u8>>,
    missing_reported: bool,
    /// The last problem reported, so the same one isn't reported every poll.
    last_error: Option<String>,
    /// One failure to reach the file was let pass; the next is reported.
    retried: bool,
}

impl DesignWatcher {
    /// Watches `path`, building designs with `catalog`.
    pub fn new(path: PathBuf, catalog: Catalog) -> Self {
        DesignWatcher {
            path,
            catalog,
            stamp: None,
            bytes: None,
            missing_reported: false,
            last_error: None,
            retried: false,
        }
    }

    /// The file being watched.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Looks at the file once and says what changed since the last poll.
    #[must_use]
    pub fn poll(&mut self) -> Poll {
        let meta = match std::fs::metadata(&self.path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                self.stamp = None;
                self.last_error = None;
                self.retried = false;
                if self.missing_reported {
                    return Poll::Unchanged;
                }
                self.missing_reported = true;
                return Poll::Missing;
            }
            Err(error) => return self.retry_or_report(error),
        };
        self.missing_reported = false;
        if meta.is_dir() {
            return self.problem("this is a folder, not a design file".to_string());
        }
        if meta.len() > MAX_DESIGN_BYTES {
            return self.too_big(meta.len());
        }
        let stamp = settled_stamp(&meta);
        if stamp.is_some() && self.stamp == stamp {
            return Poll::Unchanged;
        }
        let bytes = match read_at_most(&self.path, MAX_DESIGN_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => return self.retry_or_report(error),
        };
        self.retried = false;
        // The file may have grown since the size check.
        if bytes.len() as u64 > MAX_DESIGN_BYTES {
            return self.too_big(bytes.len() as u64);
        }
        self.stamp = stamp;
        if self.bytes.as_deref() == Some(&bytes[..]) {
            self.last_error = None;
            return Poll::Unchanged;
        }
        // Kept before loading, so a file that crashes the engine is reported only once.
        self.bytes = Some(bytes);
        let loaded = self.load(self.bytes.as_deref().unwrap_or_default());
        match loaded {
            Ok(scene) => {
                self.last_error = None;
                Poll::Changed(scene)
            }
            Err(reason) => {
                let message = self.message(&reason);
                self.last_error = Some(message.clone());
                Poll::Invalid(message)
            }
        }
    }

    /// The first failure to reach the file may be the server replacing it: Windows
    /// refuses to open a file mid-rename, sometimes as "access denied". So any error
    /// gets one quiet retry on the next poll, and is reported if it happens again.
    fn retry_or_report(&mut self, error: std::io::Error) -> Poll {
        if !self.retried {
            self.retried = true;
            return Poll::Unchanged;
        }
        self.problem(error.to_string())
    }

    fn too_big(&mut self, len: u64) -> Poll {
        self.problem(format!(
            "the file is {len} bytes or more, over the limit of {MAX_DESIGN_BYTES}"
        ))
    }

    /// Reports a problem with reaching the file, once until it changes or goes away.
    fn problem(&mut self, reason: String) -> Poll {
        let message = self.message(&reason);
        if self.last_error.as_deref() == Some(message.as_str()) {
            return Poll::Unchanged;
        }
        // The file couldn't be read, so its next good version must count as a change.
        self.stamp = None;
        self.last_error = Some(message.clone());
        Poll::Invalid(message)
    }

    fn message(&self, reason: &str) -> String {
        format!("{}: {reason}", self.path.display())
    }

    fn load(&self, bytes: &[u8]) -> Result<Scene, String> {
        let text =
            std::str::from_utf8(bytes).map_err(|_| "the file isn't UTF-8 text".to_string())?;
        // Some editors save UTF-8 with a byte order mark in front.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let project = Project::from_json(text).map_err(|error| error.to_string())?;
        // A panic here would unwind into FreeCAD's timer, so it becomes a report instead.
        let built = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let mut engine = Engine::new(self.catalog.clone());
            engine
                .load(project)
                .map_err(|rejection| rejection.to_string())?;
            Ok(build(engine.pieces()))
        }));
        built.unwrap_or_else(|panic| {
            let what = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".to_string());
            Err(format!("the design crashed the engine: {what}"))
        })
    }
}

/// Reads up to one byte past `limit`, so a file that grew past it shows as too long.
fn read_at_most(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The file's size and modification time, or `None` when the time is unknown or too
/// recent to tell two writes apart.
fn settled_stamp(meta: &Metadata) -> Option<(u64, SystemTime)> {
    let modified = meta.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    (age > SETTLE).then_some((meta.len(), modified))
}

/// Where the design lives when nothing else is said: `JOINWRIGHT_DESIGN` if set,
/// otherwise `Documents/Joinwright/design.json` in the home folder. The caller passes
/// the two environment values so this stays a pure function. With neither, there is no
/// sensible place, so this says how to name one.
pub fn default_design_path(
    override_path: Option<String>,
    home: Option<String>,
) -> Result<PathBuf, String> {
    if let Some(path) = override_path.filter(|p| !p.trim().is_empty()) {
        return Ok(PathBuf::from(path));
    }
    let home = home.filter(|h| !h.trim().is_empty()).ok_or_else(|| {
        "I can't find your home folder, so I don't know where the design is. \
         Set JOINWRIGHT_DESIGN to the design file's path."
            .to_string()
    })?;
    Ok(PathBuf::from(home)
        .join("Documents")
        .join("Joinwright")
        .join("design.json"))
}

/// `default_design_path` with the real environment: `JOINWRIGHT_DESIGN`, then
/// `USERPROFILE` on Windows or `HOME` elsewhere, skipping any that are empty. A relative
/// path is made absolute against the current folder, so the Report view shows where
/// the file really is.
pub fn design_path_from_env() -> Result<PathBuf, String> {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let home = set("USERPROFILE").or_else(|| set("HOME"));
    let path = default_design_path(set("JOINWRIGHT_DESIGN"), home)?;
    std::path::absolute(&path)
        .map_err(|error| format!("I can't tell where {} is: {error}", path.display()))
}
