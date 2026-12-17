//! Redacted SQLCipher key material for one unlocked Account.

use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

use rusqlite::Connection;
use snafu::{ResultExt, Snafu};
use zeroize::{ZeroizeOnDrop, Zeroizing};

use crate::filesystem::{install, is_backup, same_name};
use crate::{AccountId, StoreLayout};

/// Failure while converting existing Account files to Local Lock.
#[derive(Debug, Snafu)]
#[snafu(visibility(pub))]
pub enum Error {
    /// Local Lock requires encrypted key material.
    #[snafu(display("Local Lock cannot be enabled without an encryption key"))]
    MissingKey,

    /// A stale migration workspace must be inspected rather than overwritten.
    #[snafu(display("Local Lock migration workspace already exists at {}", path.display()))]
    WorkspaceExists { path: PathBuf },

    /// The directory containing the Account database could not be read.
    #[snafu(display("failed to inspect Local Lock data directory {}", path.display()))]
    Inspect { path: PathBuf, source: io::Error },

    /// Owner-only access could not be enforced during Local Lock migration.
    #[snafu(visibility, display("failed to protect Local Lock data path {}", path.display()))]
    Protect {
        path: PathBuf,

        #[snafu(source(from(crate::filesystem::Error, io::Error::from)))]
        source: io::Error,
    },

    /// SQLCipher could not export or validate an Account file.
    #[snafu(display("failed to encrypt Account file {}", path.display()))]
    Encrypt {
        path: PathBuf,
        source: rusqlite::Error,
    },

    /// An encrypted file could not atomically replace its plaintext source.
    #[snafu(display("failed to install encrypted Account file {}", path.display()))]
    Install { path: PathBuf, source: io::Error },
}

/// Result returned by Local Lock storage migration.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Optional encryption applied before any Account database access.
#[derive(Clone, Default, Eq, PartialEq, ZeroizeOnDrop)]
pub struct AccountCipher(Option<[u8; 32]>);

impl AccountCipher {
    /// Leaves an Account database in the compatible unencrypted format.
    #[must_use]
    pub const fn plaintext() -> Self {
        Self(None)
    }

    /// Uses a caller-derived raw SQLCipher key.
    #[must_use]
    pub const fn encrypted(key: [u8; 32]) -> Self {
        Self(Some(key))
    }

    pub(crate) fn key_pragma(&self) -> Option<Zeroizing<String>> {
        self.key_literal().map(|literal| {
            let mut pragma = Zeroizing::new(String::with_capacity(literal.len() + 14));
            pragma.push_str("PRAGMA key = ");
            pragma.push_str(&literal);
            pragma.push(';');
            pragma
        })
    }

    fn key_literal(&self) -> Option<Zeroizing<String>> {
        self.0.as_ref().map(|key| {
            let mut literal = Zeroizing::new(String::with_capacity(68));
            literal.push_str("\"x'");
            for byte in key {
                use std::fmt::Write;

                write!(&mut *literal, "{byte:02x}").expect("writing to a String cannot fail");
            }
            literal.push_str("'\"");
            literal
        })
    }

    /// Reports whether the Account database is encrypted.
    #[must_use]
    pub const fn is_encrypted(&self) -> bool {
        self.0.is_some()
    }
}

/// Encrypts the current Account database and every retained Account backup.
pub fn enable_local_lock(
    layout: &StoreLayout,
    account: AccountId,
    cipher: &AccountCipher,
) -> Result<()> {
    let key = cipher.key_literal().ok_or(Error::MissingKey)?;
    let database = layout.account_database(account);
    let directory = layout.data_directory();
    let name = database.file_name().expect("Account databases have a name");
    let prefix = name.as_encoded_bytes();
    #[cfg(windows)]
    crate::filesystem::protect_restored_account(&database).with_context(|error| ProtectSnafu {
        path: error.path().to_owned(),
    })?;
    let children = fs::read_dir(directory).context(InspectSnafu { path: directory })?;
    let mut primary = None;
    let mut backups = Vec::new();
    for child in children {
        let entry = child.context(InspectSnafu { path: directory })?;
        let name = entry.file_name();
        if same_name(name.as_encoded_bytes(), prefix) {
            primary = Some(entry.path());
        } else if is_backup(name.as_encoded_bytes(), prefix) {
            backups.push(entry.path());
        }
    }
    // SQLite may still need the WAL of an already encrypted or missing
    // database. Only the plaintext source we replaced is obsolete.
    if let Some(primary) = primary
        && encrypt_file(&primary, &key, cipher)?
    {
        remove_plaintext_sidecars(&primary)?;
    }
    backups.sort_unstable();
    for backup in backups {
        encrypt_file(&backup, &key, cipher)?;
    }
    Ok(())
}

fn remove_plaintext_sidecars(primary: &Path) -> Result<()> {
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = primary.as_os_str().to_owned();
        sidecar.push(suffix);
        let sidecar = PathBuf::from(sidecar);
        match fs::remove_file(&sidecar) {
            Ok(()) => {}
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(Error::Install {
                    path: sidecar,
                    source,
                });
            }
        }
    }
    Ok(())
}

/// Reports whether the Account's primary database is already encrypted.
#[must_use]
pub fn local_lock_is_enabled(layout: &StoreLayout, account: AccountId) -> bool {
    let path = layout.account_database(account);
    path.is_file() && !is_plaintext(&path)
}

// Returns true only if this invocation replaced a plaintext database.
fn encrypt_file(path: &Path, key: &str, cipher: &AccountCipher) -> Result<bool> {
    let encrypted = path.with_extension("local-lock-encrypted.tmp");
    let plaintext = path.with_extension("local-lock-plaintext.tmp");
    if plaintext.exists() {
        if !path.exists() && encrypted.exists() {
            install(&encrypted, path)
                .map_err(io::Error::from)
                .context(InstallSnafu { path })?;
        }
        if path.exists() && !is_plaintext(path) && !encrypted.exists() {
            protect(path)?;
            fs::remove_file(&plaintext).context(InstallSnafu { path: plaintext })?;
            return Ok(false);
        }
        return WorkspaceExistsSnafu { path: plaintext }.fail();
    }
    if encrypted.exists() {
        return WorkspaceExistsSnafu { path: encrypted }.fail();
    }
    if !is_plaintext(path) {
        return Ok(false);
    }
    let connection = Connection::open(path).context(EncryptSnafu {
        path: path.to_path_buf(),
    })?;
    let escaped = encrypted.to_string_lossy().replace('\'', "''");
    let mut export = Zeroizing::new(String::with_capacity(escaped.len() + key.len() + 112));
    export.push_str("ATTACH DATABASE '");
    export.push_str(&escaped);
    export.push_str("' AS locked KEY ");
    export.push_str(key);
    export.push_str("; SELECT sqlcipher_export('locked'); DETACH DATABASE locked;");
    connection.execute_batch(&export).context(EncryptSnafu {
        path: path.to_path_buf(),
    })?;
    drop(connection);
    let check = Connection::open(&encrypted).context(EncryptSnafu {
        path: encrypted.clone(),
    })?;
    check
        .execute_batch(
            &cipher
                .key_pragma()
                .expect("Local Lock migration verified an encrypted key"),
        )
        .context(EncryptSnafu {
            path: encrypted.clone(),
        })?;
    check
        .query_row("SELECT count(*) FROM sqlite_master", [], |row| {
            row.get::<_, i64>(0)
        })
        .context(EncryptSnafu {
            path: encrypted.clone(),
        })?;
    drop(check);
    install(path, &plaintext)
        .map_err(io::Error::from)
        .context(InstallSnafu { path })?;
    if let Err(source) = install(&encrypted, path) {
        let _ = install(&plaintext, path);
        return Err(Error::Install {
            path: path.to_path_buf(),
            source: source.into(),
        });
    }
    protect(path)?;
    fs::remove_file(&plaintext).context(InstallSnafu { path: plaintext })?;
    Ok(true)
}

#[cfg(any(unix, windows))]
fn protect(path: &Path) -> Result<()> {
    crate::filesystem::protect(path, false).context(ProtectSnafu { path })
}

#[cfg(not(any(unix, windows)))]
fn protect(_path: &Path) -> Result<()> {
    Ok(())
}

fn is_plaintext(path: &Path) -> bool {
    use std::io::Read;

    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0_u8; 16];
    file.read_exact(&mut header).is_ok() && &header == b"SQLite format 3\0"
}

impl fmt::Debug for AccountCipher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("AccountCipher")
            .field(&if self.is_encrypted() {
                "[REDACTED]"
            } else {
                "plaintext"
            })
            .finish()
    }
}
