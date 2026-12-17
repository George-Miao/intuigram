use std::io;
use std::path::{Path, PathBuf};

use snafu::{ResultExt, Snafu};

#[derive(Debug, Snafu)]
pub(crate) enum Error {
    #[cfg(any(unix, windows))]
    #[snafu(display("failed to restrict access to {}", path.display()))]
    Protect { path: PathBuf, source: io::Error },

    #[cfg(windows)]
    #[snafu(display("failed to inspect retained backups in {}", path.display()))]
    InspectBackups { path: PathBuf, source: io::Error },

    #[snafu(display("failed to rename {} to {}", from.display(), path.display()))]
    Rename {
        from: PathBuf,
        path: PathBuf,
        source: io::Error,
    },
}

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(windows)]
impl Error {
    pub(crate) fn path(&self) -> &Path {
        match self {
            Self::Protect { path, .. }
            | Self::InspectBackups { path, .. }
            | Self::Rename { path, .. } => path,
        }
    }
}

impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        let kind = match &error {
            #[cfg(any(unix, windows))]
            Error::Protect { source, .. } => source.kind(),
            #[cfg(windows)]
            Error::InspectBackups { source, .. } => source.kind(),
            Error::Rename { source, .. } => source.kind(),
        };
        Self::new(kind, error)
    }
}

#[cfg(unix)]
pub(crate) fn protect(path: &Path, directory: bool) -> Result<()> {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let mode = if directory { 0o700 } else { 0o600 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).context(ProtectSnafu { path })
}

#[cfg(windows)]
pub(crate) fn protect(path: &Path, directory: bool) -> Result<()> {
    let result = if directory {
        // SQLite sidecars and recovery workspaces inherit this DACL.
        rightkit_fs::ensure_private_dir(path).map_err(io::Error::from)
    } else if path.is_dir() {
        // Never propagate a database ACL through an unexpected directory.
        Err(io::ErrorKind::IsADirectory.into())
    } else {
        rightkit_fs::restrict_owner_only(path).map_err(io::Error::from)
    };
    result.context(ProtectSnafu { path })
}

pub(crate) fn same_name(name: &[u8], expected: &[u8]) -> bool {
    if cfg!(windows) {
        name.eq_ignore_ascii_case(expected)
    } else {
        name == expected
    }
}

pub(crate) fn is_backup(name: &[u8], database: &[u8]) -> bool {
    let Some((base, suffix)) = name.split_at_checked(database.len()) else {
        return false;
    };
    same_name(base, database)
        && suffix.starts_with(b".")
        && suffix
            .last_chunk::<4>()
            .is_some_and(|ext| same_name(ext, b".bak"))
}

#[cfg(windows)]
const SIDECARS: [&str; 3] = ["-journal", "-wal", "-shm"];

#[cfg(windows)]
fn without_sidecar(name: &[u8]) -> &[u8] {
    for suffix in SIDECARS {
        if let Some(end) = name.len().checked_sub(suffix.len())
            && same_name(&name[end..], suffix.as_bytes())
        {
            return &name[..end];
        }
    }
    name
}

// A protected child DACL need not inherit a repaired directory's permissions.
// Restrict existing files before SQLite opens them. Missing files stay absent.
#[cfg(windows)]
pub(crate) fn protect_existing_database(path: &Path) -> Result<()> {
    protect(path, false)?;
    let mut sidecar = std::ffi::OsString::with_capacity(path.as_os_str().len() + 8);
    for suffix in SIDECARS {
        sidecar.clear();
        sidecar.push(path);
        sidecar.push(suffix);
        protect(Path::new(&sidecar), false)?;
    }
    Ok(())
}

// Opening a missing Account must not create its directory. A restored
// directory can still contain salts, backups and uncheckpointed sidecars.
#[cfg(windows)]
pub(crate) fn protect_restored_account(database: &Path) -> Result<()> {
    let directory = database.parent().expect("Account databases have a parent");
    if directory
        .try_exists()
        .context(ProtectSnafu { path: directory })?
    {
        protect(directory, true)?;
        protect_account(database)?;
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn protect_account(database: &Path) -> Result<()> {
    protect(&database.with_extension("local-lock-salt"), false)?;
    protect_store(database)
}

// Restored backups can have protected DACLs independent of the database.
#[cfg(windows)]
pub(crate) fn protect_store(database: &Path) -> Result<()> {
    let directory = database.parent().expect("store databases have a parent");
    let name = database.file_name().expect("store databases have a name");
    let prefix = name.as_encoded_bytes();
    let inspect = || InspectBackupsSnafu { path: directory };
    for entry in std::fs::read_dir(directory).context(inspect())? {
        let entry = entry.context(inspect())?;
        let name = entry.file_name();
        // A sidecar can outlive its primary database or backup.
        let owner = without_sidecar(name.as_encoded_bytes());
        if same_name(owner, prefix) || is_backup(owner, prefix) {
            protect(&entry.path(), false)?;
        }
    }
    Ok(())
}

pub(crate) fn rename_without_replace(from: &Path, to: &Path) -> Result<()> {
    #[cfg(any(unix, target_os = "wasi"))]
    let result = {
        use rustix::fs::{CWD, RenameFlags, renameat_with};

        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(io::Error::from)
    };
    #[cfg(windows)]
    let result = rightkit_fs::rename_exclusive(from, to).map_err(io::Error::from);
    #[cfg(not(any(unix, windows, target_os = "wasi")))]
    let result = std::fs::rename(from, to);
    result.context(RenameSnafu { from, path: to })
}

#[cfg(not(windows))]
pub(crate) fn install(from: &Path, to: &Path) -> Result<()> {
    std::fs::rename(from, to).context(RenameSnafu { from, path: to })
}

#[cfg(windows)]
pub(crate) use rename_without_replace as install;
