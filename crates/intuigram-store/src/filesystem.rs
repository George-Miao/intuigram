use std::io;
use std::path::Path;

#[cfg(unix)]
pub(crate) fn protect(path: &Path, directory: bool) -> io::Result<()> {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let mode = if directory { 0o700 } else { 0o600 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(windows)]
pub(crate) fn protect(path: &Path, directory: bool) -> io::Result<()> {
    if directory {
        // SQLite sidecars and recovery workspaces inherit this DACL.
        rightkit_fs::ensure_private_dir(path)?;
    } else {
        rightkit_fs::restrict_owner_only(path)?;
    }
    Ok(())
}

// A protected child DACL need not inherit a repaired directory's permissions.
// Restrict existing files before SQLite opens them. Missing files stay absent.
#[cfg(windows)]
pub(crate) fn protect_existing_database(path: &Path) -> io::Result<()> {
    rightkit_fs::restrict_owner_only(path)?;
    let mut sidecar = std::ffi::OsString::with_capacity(path.as_os_str().len() + 8);
    for suffix in ["-journal", "-wal", "-shm"] {
        sidecar.clear();
        sidecar.push(path);
        sidecar.push(suffix);
        rightkit_fs::restrict_owner_only(Path::new(&sidecar))?;
    }
    Ok(())
}

#[cfg(any(unix, target_os = "wasi"))]
pub(crate) fn rename_without_replace(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};

    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(io::Error::from)
}

#[cfg(windows)]
pub(crate) fn rename_without_replace(from: &Path, to: &Path) -> io::Result<()> {
    rightkit_fs::rename_exclusive(from, to).map_err(io::Error::from)
}

#[cfg(not(any(unix, windows, target_os = "wasi")))]
pub(crate) use std::fs::rename as rename_without_replace;
#[cfg(not(windows))]
pub(crate) use std::fs::rename as install;

#[cfg(windows)]
pub(crate) use rename_without_replace as install;
