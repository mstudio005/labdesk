// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! A report can be put ON HOLD (for example: waiting for a repeat sample) or REJECTED (for example: the sample was
//! spoiled) instead of being approved. Both need a short reason, both can be undone by releasing the report, and
//! neither can be used on a report that is already approved. While one is set the report cannot be approved.

use crate::error::{check, Result};
use crate::model::{Actor, Role};
use crate::store::{allow, audit, now, Store};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

#[derive(Debug, Clone, PartialEq)]
pub struct Review { pub state: String, pub note: String, pub by_name: String, pub at: String }

pub const HOLD: &str = "Hold";
pub const REJECTED: &str = "Rejected";

/// The words shown in lists and on the report sheet.
pub fn label(state: &str) -> &'static str { match state { HOLD => "On hold", REJECTED => "Rejected", _ => "" } }

pub(crate) fn state_of(c: &Connection, order_id: i64) -> Result<Option<String>> {
    Ok(c.query_row("SELECT state FROM order_review WHERE order_id=?", [order_id], |r| r.get(0)).optional()?)
}

impl Store {
    pub fn review(&self, order_id: i64) -> Result<Option<Review>> {
        Ok(self.conn.query_row("SELECT state,note,by_name,at FROM order_review WHERE order_id=?", [order_id],
            |r| Ok(Review { state: r.get(0)?, note: r.get(1)?, by_name: r.get(2)?, at: r.get(3)? })).optional()?)
    }

    /// Put a report on hold or reject it. `state` is "Hold" or "Rejected".
    pub fn set_review(&mut self, actor: &Actor, order_id: i64, state: &str, note: &str) -> Result<()> {
        allow(actor, &[Role::Admin, Role::Pathologist])?;
        check(state == HOLD || state == REJECTED, "Choose hold or reject")?;
        let note: String = note.trim().chars().take(500).collect();
        check(note.chars().count() >= 3, "Please write a short reason, for example: waiting for a repeat sample")?;
        let tx = self.conn.transaction()?;
        let o = crate::store::load_order(&tx, order_id)?;
        check(o.deleted_at.is_none(), "This report was deleted")?;
        check(o.status != "Delivered", "This report was already handed to the patient")?;
        check(!o.tests.iter().all(|t| t.is_approved()), "This report is already approved. Use CORRECT first if it must change.")?;
        tx.execute("INSERT INTO order_review(order_id,state,note,by_name,at) VALUES(?,?,?,?,?)
            ON CONFLICT(order_id) DO UPDATE SET state=excluded.state,note=excluded.note,by_name=excluded.by_name,at=excluded.at",
            params![order_id, state, note, actor.name, now()])?;
        audit(&tx, actor, if state == HOLD { "hold" } else { "reject" }, "order", order_id, json!({ "note": note, "patient_code": o.patient.patient_code }))?;
        tx.commit()?;
        Ok(())
    }

    /// Take a report off hold, or reopen a rejected one.
    pub fn clear_review(&mut self, actor: &Actor, order_id: i64) -> Result<()> {
        allow(actor, &[Role::Admin, Role::Pathologist])?;
        let tx = self.conn.transaction()?;
        let n = tx.execute("DELETE FROM order_review WHERE order_id=?", [order_id])?;
        check(n > 0, "This report is not on hold and was not rejected")?;
        audit(&tx, actor, "release", "order", order_id, json!({}))?;
        tx.commit()?;
        Ok(())
    }
}
