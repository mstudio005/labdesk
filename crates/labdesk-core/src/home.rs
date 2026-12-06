// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! Which parts of the Home screen a person has hidden. Kept per person, so one
//! user's changes never change another user's screen.

use crate::error::Result;
use crate::store::Store;
use rusqlite::OptionalExtension;

/// How many parts the Home screen has (see the numbering in the desktop app).
pub const HOME_PARTS: usize = 10;

fn key(user_id: i64) -> String { format!("home:{user_id}") }

/// Turn the saved text ("1,4,7") into one flag per part. Bad or unknown numbers are ignored.
pub fn parse_hidden(text: &str) -> Vec<bool> {
    let mut v = vec![false; HOME_PARTS];
    for n in text.split(',').filter_map(|p| p.trim().parse::<usize>().ok()) {
        if n < HOME_PARTS { v[n] = true; }
    }
    v
}

pub fn hidden_text(flags: &[bool]) -> String {
    flags.iter().enumerate().filter(|(_, h)| **h).map(|(i, _)| i.to_string()).collect::<Vec<_>>().join(",")
}

impl Store {
    /// The parts this person has hidden. Everything is shown until they change it.
    pub fn home_hidden(&self, user_id: i64) -> Result<Vec<bool>> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key=?", [key(user_id)], |r| r.get(0)).optional()?;
        Ok(parse_hidden(&v.unwrap_or_default()))
    }

    /// Save the hidden parts for this person. An empty list puts the screen back to the default.
    pub fn set_home_hidden(&mut self, user_id: i64, flags: &[bool]) -> Result<()> {
        let text = hidden_text(flags);
        if text.is_empty() {
            self.conn.execute("DELETE FROM settings WHERE key=?", [key(user_id)])?;
        } else {
            self.conn.execute("INSERT INTO settings(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [key(user_id), text])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_round_trip() {
        let mut f = vec![false; HOME_PARTS];
        f[1] = true; f[7] = true;
        assert_eq!(hidden_text(&f), "1,7");
        assert_eq!(parse_hidden("1,7"), f);
        assert_eq!(parse_hidden("junk,99,,3"), { let mut g = vec![false; HOME_PARTS]; g[3] = true; g });
        assert!(parse_hidden("").iter().all(|h| !h));
    }
}
