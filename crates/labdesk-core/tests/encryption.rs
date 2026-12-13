// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib
//! The lab data file is locked on disk, an older open file is locked on the first start, and nothing readable is left behind.
use labdesk_core::*;

fn has(bytes: &[u8], needle: &[u8]) -> bool { bytes.windows(needle.len()).any(|w| w == needle) }
fn admin() -> Actor { Actor::new("Dr Admin", Role::Admin) }

#[test]
fn the_data_file_is_locked_and_reopens_with_the_key() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("lab.db");
    {
        let mut s = Store::open(&db).unwrap();
        s.create_first_admin("boss", "Boss Khan Zubaida", "secret12").unwrap();
        s.save_profile(&admin(), &Profile { name: "Zubaida Diagnostics".into(), ..Default::default() }).ok();
    }
    let raw = std::fs::read(&db).unwrap();
    assert!(!raw.starts_with(b"SQLite format 3"), "the file does not look like an open database");
    assert!(!has(&raw, b"Zubaida") && !has(&raw, b"boss"), "no readable name inside the file");
    assert!(d.path().join("lab.db.key").exists());
    // another computer has the file but not the key
    let other = tempfile::tempdir().unwrap();
    std::fs::copy(&db, other.path().join("lab.db")).unwrap();
    let err = Store::open(other.path().join("lab.db")).err().expect("must refuse").to_string();
    assert!(err.contains("key") || err.contains("backup"), "{err}");
    // and the same computer opens it again
    let mut s = Store::open(&db).unwrap();
    s.authenticate("boss", "secret12").unwrap();
}

#[test]
fn an_older_open_file_is_locked_on_the_first_start_and_the_open_copy_is_wiped() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("lab.db");
    {
        // what an older LabDesk left behind: a normal, readable SQLite file
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(include_str!("../src/schema.sql")).unwrap();
        c.execute("INSERT INTO settings(key,value) VALUES('marker','Zubaida-the-patient')", []).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
    }
    assert!(has(&std::fs::read(&db).unwrap(), b"Zubaida-the-patient"), "the old file really is readable");
    let s = Store::open(&db).unwrap();
    let raw = std::fs::read(&db).unwrap();
    assert!(!has(&raw, b"Zubaida-the-patient") && !raw.starts_with(b"SQLite format 3"));
    assert!(!d.path().join("lab.db.plain-old").exists() && !d.path().join("lab.db.enc-tmp").exists());
    drop(s);
    // nothing else in the folder holds the marker either
    for e in std::fs::read_dir(d.path()).unwrap().flatten() {
        assert!(!has(&std::fs::read(e.path()).unwrap(), b"Zubaida-the-patient"), "{:?} still readable", e.path());
    }
    let s = Store::open(&db).unwrap();
    assert!(s.backup_settings().unwrap().encrypt && !s.backup_settings().unwrap().password.is_empty(), "a backup password was made");
}

#[test]
fn old_open_backups_get_locked_and_a_restore_leaves_the_file_locked() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("lab.db");
    let bk = d.path().join("backups");
    std::fs::create_dir_all(&bk).unwrap();
    let mut s = Store::open(&db).unwrap();
    s.create_first_admin("boss", "Boss", "secret12").unwrap();
    s.save_backup_settings(&admin(), &BackupSettings { folder: bk.to_string_lossy().into(), ..Default::default() }).unwrap();
    // an open backup from an older LabDesk (a plain SQLite file)
    let old = bk.join("labdesk-backup-20250101-000000.ldbk");
    {
        let c = rusqlite::Connection::open(&old).unwrap();
        c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES('Zubaida-old-backup');").unwrap();
    }
    assert!(!is_encrypted_backup(&old));
    let made = s.backup_now(&admin()).unwrap().0[0].clone();
    assert!(is_encrypted_backup(&old), "the old backup was locked too");
    assert!(!has(&std::fs::read(&old).unwrap(), b"Zubaida-old-backup"));
    // restore into the live file: it stays locked and the key still opens it
    let pw = s.backup_password(&admin()).unwrap();
    s.restore_from(&admin(), &made, Some(&pw), &d.path().join("safety")).unwrap();
    drop(s);
    assert!(!std::fs::read(&db).unwrap().starts_with(b"SQLite format 3"));
    let mut again = Store::open(&db).unwrap();
    again.authenticate("boss", "secret12").unwrap();
    assert!(std::fs::read_dir(d.path()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".restore-tmp")));
}
