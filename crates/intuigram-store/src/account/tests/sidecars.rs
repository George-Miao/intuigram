use std::fs;

use rusqlite::Connection;
use tempfile::tempdir;

#[cfg(windows)]
use crate::AccountDatabase;
use crate::{AccountCipher, AccountId, StoreLayout, enable_local_lock};

#[test]
fn encrypted_restore_keeps_uncheckpointed_wal_changes() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    fs::create_dir(layout.data_directory()).expect("data directory should be created");
    let account = AccountId::new(7).expect("fixture ID should be positive");
    let cipher = AccountCipher::encrypted([8; 32]);
    let key = cipher
        .key_pragma()
        .expect("fixture cipher should have a key");
    let source = temporary.path().join("source.db");
    let writer = Connection::open(&source).expect("fixture should open");
    writer.execute_batch(&key).expect("fixture should be keyed");
    writer
        .pragma_update(None, "user_version", 1)
        .expect("original version should be written");
    writer
        .pragma_update(None, "journal_mode", "WAL")
        .expect("fixture should use the WAL");
    writer
        .pragma_update(None, "wal_autocheckpoint", 0)
        .expect("WAL should not checkpoint");
    writer
        .pragma_update(None, "user_version", 2)
        .expect("latest version should commit to the WAL");

    // Copy while the last connection is still open, before SQLite checkpoints.
    let primary = layout.account_database(account);
    fs::copy(source, &primary).expect("primary should be restored");
    fs::copy(
        temporary.path().join("source.db-wal"),
        layout.data_directory().join("7.db-wal"),
    )
    .expect("WAL should be restored");
    drop(writer);

    enable_local_lock(&layout, account, &cipher).expect("encrypted restore should stay intact");

    let restored = Connection::open(primary).expect("restored database should open");
    restored
        .execute_batch(&key)
        .expect("restored database should be keyed");
    let version: i64 = restored
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("restored version should load");
    assert_eq!(version, 2);
}

#[cfg(windows)]
#[test]
fn missing_account_still_protects_orphaned_sidecars() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path());
    let account = AccountId::new(7).expect("fixture ID should be positive");
    let wal = temporary.path().join("7.db-wal");
    fs::write(&wal, b"recovery").expect("orphan WAL should be written");
    super::grant_read(&wal);

    assert!(matches!(
        AccountDatabase::open(&layout, account),
        Err(crate::Error::MissingDatabase { .. })
    ));
    assert!(rightkit_fs::private::is_owner_only_strict(&wal).expect("DACL should be readable"));
    assert_eq!(fs::read(wal).expect("WAL should remain"), b"recovery");
    assert!(!layout.account_database(account).exists());
}

#[cfg(windows)]
#[test]
fn invalid_orphan_prevents_unlock_and_recovery() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path());
    let account = AccountId::new(7).expect("fixture ID should be positive");
    let sidecar = temporary.path().join("7.db.recovery-1.BAK-journal");
    fs::create_dir(&sidecar).expect("invalid sidecar fixture should be created");

    assert!(matches!(
        enable_local_lock(&layout, account, &AccountCipher::encrypted([8; 32])),
        Err(crate::SecurityError::Protect { path, .. }) if path == sidecar
    ));
    assert!(matches!(
        AccountDatabase::open_recoverable(&layout, account),
        Err(crate::Error::ProtectDataPath { path, .. }) if path == sidecar
    ));
    assert!(sidecar.is_dir());
    assert!(!layout.account_database(account).exists());
}
