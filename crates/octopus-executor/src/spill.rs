//! The directory where DataFusion's operators spill (design D7).
//!
//! Every executor writes to its own `data.spill_dir/<executor id>/`. A crash
//! leaves files there that nobody else removes, so the executor empties the
//! directory when it starts. That works only with a configured `id`: without
//! one the executor gets a new id, and so a new directory, at every start, and
//! what a crash left in the old directory stays.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Where the operators spill, and how much they may write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpillSpace {
    /// `data.spill_dir/<executor id>/`: exists and is empty at start-up.
    pub dir: PathBuf,
    /// The space that was free on the file system of `data.spill_dir`, in
    /// bytes. It goes to Ballista as `max_temp_directory_size`; without it
    /// Ballista would measure the file system of `work_dir`.
    pub limit: u64,
}

/// Why the spill directory cannot be used. The executor does not start then.
#[derive(Debug, thiserror::Error)]
#[error("configuration key `data.spill_dir`: cannot {action} `{}`: {cause}", path.display())]
pub struct SpillError {
    /// What was tried: "empty", "create", or "measure the free space of".
    action: &'static str,
    /// The path it was tried on.
    path: PathBuf,
    /// The error of the operating system. Not named `source`, so that it is
    /// not also reported as the error's source and printed twice.
    cause: io::Error,
}

impl SpillSpace {
    /// Empties the executor's own directory, or creates it, and then measures
    /// the free space with `free_space`, which in production is
    /// [`free_space`]. Runs before the executor takes any task.
    ///
    /// The directory is removed and created again, so the process must be able
    /// to write to `spill_dir`, and the directory cannot be a mount point.
    ///
    /// Nothing else in `spill_dir` is touched: it may be shared with other
    /// executors, or be the wrong directory. Two running executors must never
    /// share an id and a `spill_dir`: the second one to start would delete the
    /// files of the first, and nothing here detects that. `executor_id` must
    /// be a plain name, which `octopus-config` checks.
    pub fn prepare(
        spill_dir: &Path,
        executor_id: &str,
        free_space: impl Fn(&Path) -> io::Result<u64>,
    ) -> Result<Self, SpillError> {
        let dir = spill_dir.join(executor_id);
        let failed = |action, path: &Path| {
            let path = path.to_owned();
            move |cause| SpillError {
                action,
                path,
                cause,
            }
        };
        // For a symlink this removes the link and not what it points to.
        match fs::remove_dir_all(&dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(failed("empty", &dir)(error));
            }
            _ => {}
        }
        fs::create_dir_all(&dir).map_err(failed("create", &dir))?;
        let limit =
            free_space(spill_dir).map_err(failed("measure the free space of", spill_dir))?;
        Ok(Self { dir, limit })
    }
}

/// The directories in `spill_dir` that do not belong to `executor_id`, sorted:
/// other executors use them, or a crash left them behind. This process cannot
/// tell which, so it only logs them.
pub fn other_directories(spill_dir: &Path, executor_id: &str) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(spill_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() && entry.file_name() != executor_id {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

/// The bytes that a process without special rights can still write to the file
/// system of `path`. Asks the operating system about this very path, so it
/// also works on tmpfs and network file systems, which Ballista's own
/// measurement skips.
pub fn free_space(path: &Path) -> io::Result<u64> {
    let stat = rustix::fs::statvfs(path)?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(test)]
mod tests;
