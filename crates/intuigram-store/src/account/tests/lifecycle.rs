use std::fs;

use rusqlite::Connection;
use tempfile::tempdir;

use super::sync_batch;
use crate::account::{
    AccountCipher, AccountDatabase, SessionMaterial, StoredDraft, enable_local_lock,
};
use crate::{AccountId, StoreLayout};

#[test]
fn local_lock_encrypts_new_and_existing_account_records() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let first = AccountId::new(41).expect("fixture ID should be positive");
    let second = AccountId::new(42).expect("fixture ID should be positive");
    let cipher = AccountCipher::encrypted([7; 32]);

    let encrypted = AccountDatabase::begin_login_with_cipher(&layout, cipher.clone())
        .expect("encrypted pending database should open")
        .finish_login(&layout, first)
        .expect("encrypted Account should promote");
    encrypted
        .save_draft(StoredDraft {
            chat_id: 9,
            thread_root: None,
            saved_peer: None,
            text: "private draft".to_owned(),
            reply_to: None,
            modified_at: 1,
        })
        .expect("encrypted draft should save");
    drop(encrypted);
    assert_ne!(
        &fs::read(layout.account_database(first)).expect("database should be readable")[..16],
        b"SQLite format 3\0"
    );
    assert!(AccountDatabase::open(&layout, first).is_err());
    assert_eq!(
        AccountDatabase::open_with_cipher(&layout, first, cipher.clone())
            .expect("correct key should open")
            .cached_account()
            .expect("encrypted cache should load")
            .drafts[0]
            .text,
        "private draft"
    );

    let plaintext = AccountDatabase::begin_login(&layout)
        .expect("plaintext pending database should open")
        .finish_login(&layout, second)
        .expect("plaintext Account should promote");
    plaintext
        .commit_sync(sync_batch())
        .expect("plaintext cache should save");
    drop(plaintext);
    enable_local_lock(&layout, second, &cipher).expect("existing Account should encrypt");
    let reopened = AccountDatabase::open_with_cipher(&layout, second, cipher)
        .expect("migrated Account should open");
    assert_eq!(
        reopened
            .cached_account()
            .expect("migrated cache should load")
            .messages[0]
            .body,
        "hello"
    );
}

#[test]
fn local_lock_finishes_removing_plaintext_after_an_interrupted_install() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let account = AccountId::new(43).expect("fixture ID should be positive");
    let cipher = AccountCipher::encrypted([8; 32]);
    let database = AccountDatabase::begin_login(&layout)
        .expect("plaintext pending database should open")
        .finish_login(&layout, account)
        .expect("plaintext Account should promote");
    drop(database);
    let database_path = layout.account_database(account);
    let plaintext = database_path.with_extension("local-lock-plaintext.tmp");

    enable_local_lock(&layout, account, &cipher).expect("Account should encrypt");
    fs::write(&plaintext, b"sensitive plaintext workspace")
        .expect("interruption fixture should be written");

    enable_local_lock(&layout, account, &cipher).expect("cleanup should resume");

    assert!(!plaintext.exists());
    AccountDatabase::open_with_cipher(&layout, account, cipher)
        .expect("encrypted Account should remain readable");
}

#[test]
fn pending_login_is_promoted_to_a_persistent_account_database() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let account = AccountId::new(4_242).expect("fixture ID should be positive");

    let pending =
        AccountDatabase::begin_login(&layout).expect("pending login database should open");
    assert_eq!(pending.account_id().expect("identity should be read"), None);

    let authorized = pending
        .finish_login(&layout, account)
        .expect("pending database should be promoted");
    assert_eq!(
        authorized.account_id().expect("identity should persist"),
        Some(account)
    );
    drop(authorized);

    let reopened =
        AccountDatabase::open(&layout, account).expect("promoted account database should reopen");
    assert_eq!(
        reopened.account_id().expect("identity should persist"),
        Some(account)
    );
    assert!(!layout.pending_database().exists());
    assert!(layout.account_database(account).exists());
}

#[test]
fn mtproto_session_round_trips_without_appearing_in_debug_output() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let database =
        AccountDatabase::begin_login(&layout).expect("pending login database should open");
    let session = SessionMaterial::new(2, "149.154.167.40:443".to_owned(), [0xa5; 256], -2, 42);

    database
        .save_session(session.clone())
        .expect("session should persist");

    assert_eq!(
        database.session().expect("session should load"),
        Some(session.clone())
    );
    assert!(!format!("{session:?}").contains("a5"));
    assert!(format!("{session:?}").contains("[REDACTED]"));
}

#[test]
fn opening_a_missing_account_does_not_create_a_database() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let account = AccountId::new(7).expect("fixture ID should be positive");

    assert!(AccountDatabase::open(&layout, account).is_err());
    assert!(!layout.account_database(account).exists());
}

#[test]
fn promotion_never_replaces_an_existing_account_database() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    fs::create_dir_all(layout.data_directory()).expect("data directory should be created");
    let account = AccountId::new(8).expect("fixture ID should be positive");
    let target = layout.account_database(account);
    fs::write(&target, b"existing account").expect("existing account fixture should be written");
    let pending =
        AccountDatabase::begin_login(&layout).expect("pending login database should open");

    assert!(matches!(
        pending.finish_login(&layout, account),
        Err(crate::Error::AccountAlreadyExists { .. })
    ));
    assert_eq!(
        fs::read(target).expect("existing account fixture should remain"),
        b"existing account"
    );
    assert!(layout.pending_database().exists());
}

#[cfg(windows)]
#[test]
fn windows_stores_protect_existing_files_and_sidecars() {
    use rightkit_fs::private::{is_owner_only, is_owner_only_strict};

    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let directory = layout.data_directory();
    fs::create_dir(directory).expect("fixture directory should be created");
    let global = layout.global_database();
    let pending = layout.pending_database();
    for path in [&global, &pending] {
        fs::File::create(path).expect("existing database should be reserved");
    }

    let _global = crate::GlobalDatabase::open(&layout).expect("global database should open");
    let _pending = AccountDatabase::begin_login(&layout).expect("pending database should open");
    assert!(is_owner_only_strict(directory).expect("directory DACL should be readable"));
    for path in [&global, &pending] {
        assert!(is_owner_only_strict(path).expect("database DACL should be readable"));
    }

    let mut writer = Connection::open(pending).expect("pending database should reopen");
    let transaction = writer.transaction().expect("transaction should start");
    transaction
        .pragma_update(None, "user_version", 1)
        .expect("SQLite should create a rollback journal");
    let journal = directory.join(".pending.db-journal");
    assert!(is_owner_only(&journal).expect("journal DACL should be readable"));
}

#[cfg(windows)]
#[test]
fn restored_backups_lose_independent_access_grants() {
    use rightkit_fs::private::{is_owner_only, is_owner_only_strict};

    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let account = AccountId::new(7).expect("fixture ID should be positive");
    let database = AccountDatabase::begin_login(&layout)
        .expect("pending database should open")
        .finish_login(&layout, account)
        .expect("Account should promote");
    drop(database);
    let directory = layout.data_directory();
    let account_backup = directory.join("7.db.recovery-1.bak");
    let global_backup = directory.join("global.db.pre-migration-1.bak");
    let other_backup = directory.join("70.db.recovery-1.bak");
    let orphan = directory.join("global.db.pre-migration-2.BAK-shm");
    let account_salt = directory.join("7.local-lock-salt");
    let pending_salt = directory.join(".pending.local-lock-salt");
    let restored = [
        &account_backup,
        &global_backup,
        &orphan,
        &account_salt,
        &pending_salt,
    ];
    for path in restored.into_iter().chain([&other_backup]) {
        fs::write(path, b"fixture").expect("backup fixture should be written");
        super::grant_read(path);
    }

    let _global = crate::GlobalDatabase::open(&layout).expect("global database should open");
    let _account = AccountDatabase::open(&layout, account).expect("Account should reopen");
    let _pending = AccountDatabase::begin_login(&layout).expect("pending database should open");

    for path in restored {
        assert!(is_owner_only_strict(path).expect("backup DACL should be readable"));
        assert_eq!(fs::read(path).expect("backup should remain"), b"fixture");
    }
    assert!(!is_owner_only(&other_backup).expect("other Account should remain unchanged"));
}

#[cfg(windows)]
#[test]
fn local_lock_converts_mixed_case_restores() {
    use rightkit_fs::private::is_owner_only_strict;

    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let account = AccountId::new(7).expect("fixture ID should be positive");
    let cipher = AccountCipher::encrypted([8; 32]);
    let database = AccountDatabase::begin_login(&layout)
        .expect("pending database should open")
        .finish_login(&layout, account)
        .expect("Account should promote");
    drop(database);
    let primary = layout.data_directory().join("7.DB");
    let backup = layout.data_directory().join("7.db.recovery-1.BAK");
    fs::rename(layout.account_database(account), &backup).expect("backup should be retained");
    fs::copy(&backup, &primary).expect("primary should be restored");

    enable_local_lock(&layout, account, &cipher).expect("restored files should encrypt");

    for path in [&primary, &backup] {
        assert!(is_owner_only_strict(path).expect("database DACL should be readable"));
        assert_ne!(
            &fs::read(path).expect("file should remain")[..16],
            b"SQLite format 3\0"
        );
        let connection = Connection::open(path).expect("encrypted file should open");
        connection
            .execute_batch(&cipher.key_pragma().expect("fixture cipher has a key"))
            .expect("database should accept the key");
        assert_eq!(
            crate::account::migration::read_account_id(&connection).expect("identity should load"),
            Some(account)
        );
    }
}

#[test]
fn missing_primary_preserves_recovery_sidecars() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path());
    let account = AccountId::new(7).expect("fixture ID should be positive");
    let sidecars = [
        temporary.path().join("7.db-wal"),
        temporary.path().join("7.db.recovery-1.bak-shm"),
    ];
    for path in &sidecars {
        fs::write(path, b"recovery").expect("orphan sidecar should be written");
        #[cfg(windows)]
        super::grant_read(path);
    }

    enable_local_lock(&layout, account, &AccountCipher::encrypted([8; 32]))
        .expect("no database needs conversion");

    for path in &sidecars {
        assert_eq!(fs::read(path).expect("sidecar should remain"), b"recovery");
        #[cfg(windows)]
        assert!(rightkit_fs::private::is_owner_only_strict(path).expect("DACL should be readable"));
    }
    assert!(!layout.account_database(account).exists());
}

#[cfg(windows)]
#[test]
fn invalid_sidecar_blocks_database_creation() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let sidecar = layout.data_directory().join(".pending.db-wal");
    fs::create_dir_all(&sidecar).expect("invalid sidecar fixture should be created");

    assert!(matches!(
        AccountDatabase::begin_login(&layout),
        Err(crate::Error::ProtectDataPath { path, source })
            if path == sidecar && source.kind() == std::io::ErrorKind::IsADirectory
    ));
    assert!(!layout.pending_database().exists());
    assert!(sidecar.is_dir());
}

#[cfg(windows)]
#[test]
fn inaccessible_backup_blocks_registry_and_local_lock() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    let directory = layout.data_directory();
    let global_backup = directory.join("global.db.pre-migration-1.bak");
    fs::create_dir_all(&global_backup).expect("invalid backup fixture should be created");

    assert!(matches!(
        crate::GlobalDatabase::open(&layout),
        Err(crate::GlobalError::ProtectDataPath { path, .. }) if path == global_backup
    ));
    assert!(!layout.global_database().exists());

    let account = AccountId::new(7).expect("fixture ID should be positive");
    let backup = directory.join("7.db.recovery-1.bak");
    let journal = directory.join("7.db.recovery-1.bak-journal");
    fs::write(&backup, b"fixture").expect("backup fixture should be written");
    fs::create_dir(&journal).expect("invalid journal fixture should be created");

    assert!(matches!(
        enable_local_lock(&layout, account, &AccountCipher::encrypted([1; 32])),
        Err(crate::SecurityError::Protect { path, .. }) if path == journal
    ));
    assert_eq!(fs::read(backup).expect("backup should remain"), b"fixture");
}

#[test]
fn an_existing_unmigrated_database_is_backed_up_before_migration() {
    let temporary = tempdir().expect("temporary directory should be created");
    let layout = StoreLayout::new(temporary.path().join("intuigram"));
    fs::create_dir_all(layout.data_directory()).expect("data directory should be created");
    let pending_path = layout.pending_database();
    let connection = Connection::open(&pending_path).expect("fixture database should open");
    connection
        .execute("CREATE TABLE legacy(value TEXT NOT NULL)", [])
        .expect("legacy schema should be created");
    drop(connection);

    let database =
        AccountDatabase::begin_login(&layout).expect("legacy database should migrate safely");
    drop(database);

    let backups = fs::read_dir(layout.data_directory())
        .expect("data directory should be readable")
        .filter_map(std::result::Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("pre-migration")
        })
        .count();
    assert_eq!(backups, 1);
}
