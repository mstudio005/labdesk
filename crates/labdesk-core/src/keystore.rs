// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! The key that locks the lab database (AES-256 through SQLCipher).
//!
//! The key is 32 random bytes made on this computer. It is never typed by a person and never leaves the computer:
//! it is saved next to the database in `<database>.key`, and on Windows it is wrapped by Windows itself (DPAPI) so only
//! this Windows user on this computer can unwrap it. Copying `lab.db` to another computer, a USB stick or a cloud folder
//! therefore gives nothing readable. Backups are locked separately, with the backup password, so they can be restored anywhere.
use crate::error::{Error, Result};
use std::path::{Path, PathBuf};

const HEAD: &str = "LDKEY1";
/// Extra bytes mixed into the Windows protection so another program cannot ask Windows to unwrap the key by accident.
#[cfg(windows)]
const ENTROPY: &[u8] = b"LabDesk database key v1";

pub fn key_path(db: &Path) -> PathBuf {
    let mut n = db.file_name().map(|n| n.to_os_string()).unwrap_or_else(|| "lab.db".into());
    n.push(".key");
    db.with_file_name(n)
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 { return None; }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

#[cfg(windows)]
mod dpapi {
    use std::ffi::c_void;
    #[repr(C)]
    pub struct Blob { pub len: u32, pub data: *mut u8 }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(inp: *const Blob, desc: *const u16, entropy: *const Blob, reserved: *mut c_void, prompt: *mut c_void, flags: u32, out: *mut Blob) -> i32;
        fn CryptUnprotectData(inp: *const Blob, desc: *mut *mut u16, entropy: *const Blob, reserved: *mut c_void, prompt: *mut c_void, flags: u32, out: *mut Blob) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" { fn LocalFree(h: *mut c_void) -> *mut c_void; }
    fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        let inp = Blob { len: data.len() as u32, data: data.as_ptr() as *mut u8 };
        let ent = Blob { len: super::ENTROPY.len() as u32, data: super::ENTROPY.as_ptr() as *mut u8 };
        let mut out = Blob { len: 0, data: std::ptr::null_mut() };
        // SAFETY: both blobs point at live slices for the whole call; Windows fills `out` with memory it owns, which is copied and then freed.
        unsafe {
            let ok = if protect { CryptProtectData(&inp, std::ptr::null(), &ent, std::ptr::null_mut(), std::ptr::null_mut(), 0, &mut out) }
                     else { CryptUnprotectData(&inp, std::ptr::null_mut(), &ent, std::ptr::null_mut(), std::ptr::null_mut(), 0, &mut out) };
            if ok == 0 || out.data.is_null() { return None; }
            let v = std::slice::from_raw_parts(out.data, out.len as usize).to_vec();
            LocalFree(out.data as *mut c_void);
            Some(v)
        }
    }
    pub fn protect(d: &[u8]) -> Option<Vec<u8>> { run(d, true) }
    pub fn unprotect(d: &[u8]) -> Option<Vec<u8>> { run(d, false) }
}

fn wrap(key: &[u8; 32]) -> Result<String> {
    #[cfg(windows)]
    { let b = dpapi::protect(key).ok_or_else(|| Error::Rule("Windows could not protect the database key, so the data was not locked.".into()))?; Ok(format!("dpapi:{}", hex(&b))) }
    #[cfg(not(windows))]
    { Ok(format!("plain:{}", hex(key))) }
}
fn unwrap_key(text: &str) -> Result<[u8; 32]> {
    let bad = || Error::Rule("The key that opens the lab data cannot be read. This data can only be opened on the computer and Windows user that made it. Restore the newest backup (you need the backup password).".into());
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some(HEAD) { return Err(bad()); }
    let body = lines.next().map(str::trim).ok_or_else(bad)?;
    let raw = if let Some(h) = body.strip_prefix("plain:") { unhex(h).ok_or_else(bad)? }
    else {
        #[cfg(windows)]
        { match body.strip_prefix("dpapi:") { Some(h) => dpapi::unprotect(&unhex(h).ok_or_else(bad)?).ok_or_else(bad)?, None => return Err(bad()) } }
        #[cfg(not(windows))]
        { return Err(bad()); }
    };
    raw.try_into().map_err(|_| bad())
}

/// Load the key for this database file, or make a new one if there is no database yet (or it is still an old unlocked one).
pub fn load_or_create(db: &Path, may_create: bool) -> Result<[u8; 32]> {
    let kp = key_path(db);
    if kp.exists() {
        let t = std::fs::read_to_string(&kp).map_err(|e| Error::Rule(format!("The database key file cannot be read: {e}")))?;
        return unwrap_key(&t);
    }
    if !may_create {
        return Err(Error::Rule("The key file of the lab data is missing, so the data cannot be opened. Restore the newest backup (you need the backup password).".into()));
    }
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| Error::Rule(format!("The computer could not make a secure random number: {e}")))?;
    let text = format!("{HEAD}\n{}\n", wrap(&key)?);
    let part = kp.with_extension("key.part");
    std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, &kp)).map_err(|e| Error::Rule(format!("The database key could not be saved: {e}")))?;
    Ok(key)
}

/// Overwrite a file with zeros and delete it, so a plain copy of the old unlocked data does not stay on the disk.
/// (On an SSD this is best effort; BitLocker is the complete answer for deleted data.)
pub fn shred(path: &Path) {
    use std::io::Write;
    if let Ok(md) = std::fs::metadata(path) {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(path) {
            let zeros = vec![0u8; 1 << 20];
            let mut left = md.len();
            while left > 0 { let n = left.min(zeros.len() as u64) as usize; if f.write_all(&zeros[..n]).is_err() { break; } left -= n as u64; }
            let _ = f.sync_all();
        }
    }
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_key_is_made_once_and_read_back() {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("lab.db");
        assert!(load_or_create(&db, false).is_err(), "no key and not allowed to make one");
        let k = load_or_create(&db, true).unwrap();
        assert_eq!(k, load_or_create(&db, false).unwrap());
        assert_ne!(k, [0u8; 32]);
        std::fs::write(key_path(&db), "garbage").unwrap();
        assert!(load_or_create(&db, true).is_err());
    }
    #[test]
    fn shred_removes_the_file() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x");
        std::fs::write(&f, vec![7u8; 3000]).unwrap();
        shred(&f);
        assert!(!f.exists());
    }
}
