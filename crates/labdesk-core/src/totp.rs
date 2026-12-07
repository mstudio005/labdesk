// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! Optional second step at sign-in: a 6-digit code from an authenticator app (Google Authenticator, Microsoft
//! Authenticator, Aegis, and so on). It works fully offline (RFC 6238, SHA-1, 30 seconds, 6 digits).
//! Eight one-time backup codes are made when it is switched on, in case the phone is lost.

use crate::error::{check, Error, Result};
use crate::model::{Actor, Role};
use crate::store::{allow, audit, Store};
use rusqlite::{params, OptionalExtension};
use serde_json::json;
use sha2::{Digest, Sha256};

// ---------- SHA-1 and HMAC (small, tested against the published test values) ----------

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i { 0..=19 => ((b & c) | (!b & d), 0x5A827999), 20..=39 => (b ^ c ^ d, 0x6ED9EBA1), 40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC), _ => (b ^ c ^ d, 0xCA62C1D6u32) };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d; d = c; c = b.rotate_left(30); b = a; a = t;
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b); h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d); h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for i in 0..5 { out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes()); }
    out
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut k = if key.len() > 64 { sha1(key).to_vec() } else { key.to_vec() };
    k.resize(64, 0);
    let mut inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    inner.extend_from_slice(msg);
    let mut outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    outer.extend_from_slice(&sha1(&inner));
    sha1(&outer)
}

// ---------- base32 (the form authenticator apps expect) ----------

const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn base32_encode(data: &[u8]) -> String {
    let (mut out, mut buf, mut bits) = (String::new(), 0u32, 0u32);
    for &b in data {
        buf = (buf << 8) | b as u32; bits += 8;
        while bits >= 5 { bits -= 5; out.push(B32[((buf >> bits) & 31) as usize] as char); }
    }
    if bits > 0 { out.push(B32[((buf << (5 - bits)) & 31) as usize] as char); }
    out
}

pub fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut buf, mut bits) = (Vec::new(), 0u32, 0u32);
    for c in text.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '=') {
        let v = B32.iter().position(|&x| x as char == c.to_ascii_uppercase())? as u32;
        buf = (buf << 5) | v; bits += 5;
        if bits >= 8 { bits -= 8; out.push(((buf >> bits) & 0xff) as u8); }
    }
    Some(out)
}

// ---------- codes ----------

const STEP: u64 = 30;

/// The 6-digit code for a 30-second step.
pub fn code_for_step(secret: &[u8], step: u64) -> String {
    let mac = hmac_sha1(secret, &step.to_be_bytes());
    let o = (mac[19] & 0x0f) as usize;
    let n = u32::from_be_bytes([mac[o] & 0x7f, mac[o + 1], mac[o + 2], mac[o + 3]]) % 1_000_000;
    format!("{n:06}")
}

/// The step a typed code belongs to (this one, or one step either side for a slow clock), if it is right.
pub fn matching_step(secret: &[u8], code: &str, now_secs: u64) -> Option<u64> {
    let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if code.len() != 6 { return None; }
    let now = now_secs / STEP;
    [now.saturating_sub(1), now, now + 1].into_iter().find(|s| code_for_step(secret, *s) == code)
}

/// What the QR code holds. Apps read it as "add this account".
pub fn otpauth_uri(secret_b32: &str, account: &str) -> String {
    let enc = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c.to_string() } else { format!("%{:02X}", c as u32 & 0xff) }).collect::<String>();
    format!("otpauth://totp/LabDesk:{}?secret={}&issuer=LabDesk&algorithm=SHA1&digits=6&period=30", enc(account), secret_b32)
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn hash_backup(code: &str) -> String {
    let norm: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
    hex(&Sha256::digest(norm.as_bytes()))
}
fn fresh_backup_code() -> Result<String> {
    const A: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut raw = [0u8; 10];
    getrandom::fill(&mut raw).map_err(|e| Error::Rule(format!("The computer could not make a secure random number: {e}")))?;
    let s: String = raw.iter().map(|b| A[(*b as usize) % A.len()] as char).collect();
    Ok(format!("{}-{}", &s[..5], &s[5..]))
}

impl Store {
    pub fn totp_enabled(&self, user_id: i64) -> Result<bool> {
        Ok(self.conn.query_row("SELECT enabled FROM user_totp WHERE user_id=?", [user_id], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0) == 1)
    }

    /// Start the set-up: makes a new secret (not active yet). Returns the secret in groups of letters and the QR text.
    pub fn totp_begin(&mut self, user_id: i64, account: &str) -> Result<(String, String)> {
        check(!self.totp_enabled(user_id)?, "The authenticator app is already on")?;
        let mut raw = [0u8; 20];
        getrandom::fill(&mut raw).map_err(|e| Error::Rule(format!("The computer could not make a secure random number: {e}")))?;
        let b32 = base32_encode(&raw);
        self.conn.execute("INSERT INTO user_totp(user_id,secret,enabled,backup,last_step) VALUES(?,?,0,'',0)
            ON CONFLICT(user_id) DO UPDATE SET secret=excluded.secret,enabled=0,backup='',last_step=0", params![user_id, b32])?;
        let uri = otpauth_uri(&b32, account);
        Ok((b32, uri))
    }

    /// Finish the set-up with a code from the app. Returns the one-time backup codes (shown once, never stored in clear).
    pub fn totp_confirm(&mut self, actor: &Actor, user_id: i64, code: &str, now_secs: u64) -> Result<Vec<String>> {
        let secret: String = self.conn.query_row("SELECT secret FROM user_totp WHERE user_id=? AND enabled=0", [user_id], |r| r.get(0)).optional()?
            .ok_or_else(|| Error::Rule("Start the set-up first".into()))?;
        let key = base32_decode(&secret).ok_or_else(|| Error::Rule("The secret is damaged. Start again.".into()))?;
        let step = matching_step(&key, code, now_secs).ok_or_else(|| Error::Rule("That code is not right. Check the phone's clock and try the newest code.".into()))?;
        let codes = (0..8).map(|_| fresh_backup_code()).collect::<Result<Vec<_>>>()?;
        let stored = codes.iter().map(|c| hash_backup(c)).collect::<Vec<_>>().join(",");
        self.conn.execute("UPDATE user_totp SET enabled=1,backup=?,last_step=? WHERE user_id=?", params![stored, step as i64, user_id])?;
        audit(&self.conn, actor, "totp_on", "user", user_id, json!({}))?;
        Ok(codes)
    }

    pub fn totp_disable(&mut self, actor: &Actor, user_id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM user_totp WHERE user_id=?", [user_id])?;
        audit(&self.conn, actor, "totp_off", "user", user_id, json!({}))?;
        Ok(())
    }

    /// An Admin removes another person's authenticator (for example, their phone was lost and they have no backup codes).
    pub fn totp_admin_reset(&mut self, actor: &Actor, user_id: i64) -> Result<()> {
        allow(actor, &[Role::Admin])?;
        let n = self.conn.execute("DELETE FROM user_totp WHERE user_id=?", [user_id])?;
        check(n > 0, "This person has no authenticator app set up")?;
        self.conn.execute("DELETE FROM sessions WHERE user_id=?", [user_id])?;
        audit(&self.conn, actor, "totp_reset", "user", user_id, json!({}))?;
        Ok(())
    }

    /// Check the second step at sign-in: a code from the app (each code works once) or an unused backup code.
    pub fn totp_check(&mut self, user_id: i64, code: &str, now_secs: u64) -> Result<()> {
        let (secret, backup, last): (String, String, i64) = self.conn.query_row("SELECT secret,backup,last_step FROM user_totp WHERE user_id=? AND enabled=1", [user_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?.ok_or_else(|| Error::Rule("No authenticator app is set up".into()))?;
        let key = base32_decode(&secret).ok_or_else(|| Error::Rule("The authenticator secret is damaged. Ask the Admin to reset it.".into()))?;
        if let Some(step) = matching_step(&key, code, now_secs) {
            check(step as i64 > last, "That code was already used. Wait for the next one.")?;
            self.conn.execute("UPDATE user_totp SET last_step=? WHERE user_id=?", params![step as i64, user_id])?;
            return Ok(());
        }
        let h = hash_backup(code);
        let mut list: Vec<&str> = backup.split(',').filter(|x| !x.is_empty()).collect();
        if let Some(i) = list.iter().position(|x| *x == h) {
            list.remove(i);
            self.conn.execute("UPDATE user_totp SET backup=? WHERE user_id=?", params![list.join(","), user_id])?;
            return Ok(());
        }
        Err(Error::Rule("That code is not right".into()))
    }

    pub fn totp_backup_left(&self, user_id: i64) -> Result<usize> {
        let b: String = self.conn.query_row("SELECT backup FROM user_totp WHERE user_id=?", [user_id], |r| r.get(0)).optional()?.unwrap_or_default();
        Ok(b.split(',').filter(|x| !x.is_empty()).count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha1_known_values() {
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }
    #[test]
    fn rfc6238_test_vectors() {
        // RFC 6238 appendix B (SHA-1, secret "12345678901234567890"), last 6 digits of the 8-digit values
        let key = b"12345678901234567890";
        assert_eq!(code_for_step(key, 59 / 30), "287082");
        assert_eq!(code_for_step(key, 1111111109 / 30), "081804");
        assert_eq!(code_for_step(key, 20000000000 / 30), "353130");
    }
    #[test]
    fn base32_round_trip() {
        assert_eq!(base32_encode(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32_decode("MZXW 6YTB-OI").unwrap(), b"foobar");
        assert!(base32_decode("1!").is_none());
    }
    #[test]
    fn near_codes_pass_far_ones_fail() {
        let key = b"12345678901234567890";
        let now = 1_700_000_000u64;
        let c = code_for_step(key, now / 30);
        assert_eq!(matching_step(key, &c, now), Some(now / 30));
        assert_eq!(matching_step(key, &c, now + 30), Some(now / 30), "one step slow is fine");
        assert!(matching_step(key, &c, now + 300).is_none());
        assert!(matching_step(key, "12345", now).is_none());
    }
}
