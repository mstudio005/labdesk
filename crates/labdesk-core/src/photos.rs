// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! Photos kept with a report (a machine slip or a handwritten sheet), and the AI settings.
use crate::ai::AiSettings;
use crate::error::{check, Error, Result};
use crate::model::Role;
use crate::store::{allow, audit, now, Store};
use crate::model::Actor;
use rusqlite::{params, OptionalExtension};
use serde_json::json;

#[derive(Debug, Clone)]
pub struct Photo { pub id: i64, pub created_at: String, pub created_by: String, pub jpeg: Vec<u8> }

const MAX_PHOTO: usize = 6 * 1024 * 1024;
const MAX_PER_REPORT: i64 = 12;

impl Store {
    pub fn ai_settings(&self) -> Result<AiSettings> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key='ai'", [], |r| r.get(0)).optional()?;
        Ok(v.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default())
    }
    /// Admin only. Everything is off until this is saved with `enabled`.
    pub fn set_ai_settings(&mut self, actor: &Actor, s: &AiSettings) -> Result<()> {
        allow(actor, &[Role::Admin])?;
        let clean = s.clean()?;
        self.conn.execute("INSERT INTO settings(key,value) VALUES('ai',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [serde_json::to_string(&clean)?])?;
        audit(&self.conn, actor, "ai_settings", "setting", 0, json!({ "enabled": clean.enabled, "provider": clean.provider, "mode": clean.mode, "read_patient": clean.read_patient, "delete_photos": clean.delete_photos }))?;
        Ok(())
    }

    pub fn add_photo(&mut self, actor: &Actor, order_id: i64, jpeg: &[u8]) -> Result<i64> {
        allow(actor, &[Role::Admin, Role::Technician, Role::Pathologist])?;
        check(jpeg.len() > 100 && jpeg.len() <= MAX_PHOTO, "That photo is too large or not a photo")?;
        check(jpeg.starts_with(&[0xFF, 0xD8]), "Only JPEG photos can be kept")?;
        let live: Option<i64> = self.conn.query_row("SELECT id FROM orders WHERE id=? AND deleted_at IS NULL", [order_id], |r| r.get(0)).optional()?;
        check(live.is_some(), "This report was not found")?;
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM report_photos WHERE order_id=?", [order_id], |r| r.get(0))?;
        check(n < MAX_PER_REPORT, "This report already has the most photos it can keep. Delete one first.")?;
        self.conn.execute("INSERT INTO report_photos(order_id,created_at,created_by,data) VALUES(?,?,?,?)", params![order_id, now(), actor.name, jpeg])?;
        let id = self.conn.last_insert_rowid();
        audit(&self.conn, actor, "photo_add", "order", order_id, json!({ "photo": id, "bytes": jpeg.len() }))?;
        Ok(id)
    }
    pub fn photos(&self, order_id: i64) -> Result<Vec<Photo>> {
        let mut st = self.conn.prepare("SELECT id,created_at,created_by,data FROM report_photos WHERE order_id=? ORDER BY id")?;
        let rows = st.query_map([order_id], |r| Ok(Photo { id: r.get(0)?, created_at: r.get(1)?, created_by: r.get(2)?, jpeg: r.get(3)? }))?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    /// Write into the audit trail that values on this report were filled from a photo by an AI model, and which one.
    pub fn log_ai_fill(&mut self, actor: &Actor, order_id: i64, lines: usize, provider: &str, mode: &str) -> Result<()> {
        allow(actor, &[Role::Admin, Role::Technician, Role::Pathologist])?;
        audit(&self.conn, actor, "ai_fill", "order", order_id, json!({ "lines": lines, "provider": provider, "mode": mode }))
    }
    pub fn photo_count(&self, order_id: i64) -> Result<i64> { Ok(self.conn.query_row("SELECT COUNT(*) FROM report_photos WHERE order_id=?", [order_id], |r| r.get(0))?) }
    pub fn delete_photo(&mut self, actor: &Actor, photo_id: i64) -> Result<()> {
        allow(actor, &[Role::Admin, Role::Technician, Role::Pathologist])?;
        let order: Option<i64> = self.conn.query_row("SELECT order_id FROM report_photos WHERE id=?", [photo_id], |r| r.get(0)).optional()?;
        let order = order.ok_or_else(|| Error::NotFound("Photo not found".into()))?;
        self.conn.execute("DELETE FROM report_photos WHERE id=?", [photo_id])?;
        audit(&self.conn, actor, "photo_delete", "order", order, json!({ "photo": photo_id }))?;
        Ok(())
    }
}

/// A QR code as rows of dark/light squares (`n` x `n`), for drawing on screen.
pub fn qr_modules(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    let n = code.width();
    Some((n, code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

/// Read the text of the first QR code found in a photo (a phone picture of a printed report). Tries a few sizes,
/// because a code that is small in a big photo is read best after the photo is made smaller, and the other way round.
pub fn qr_read(jpeg: &[u8]) -> Option<String> {
    let img = image::load_from_memory(jpeg).ok()?.to_luma8();
    let (w, h) = (img.width(), img.height());
    let mut sizes = vec![0u32, 2400, 1600, 1100, 800];
    sizes.retain(|m| *m == 0 || *m < w.max(h));
    for m in sizes {
        let pic = if m == 0 { img.clone() } else {
            let sc = m as f32 / w.max(h) as f32;
            image::imageops::resize(&img, ((w as f32 * sc) as u32).max(1), ((h as f32 * sc) as u32).max(1), image::imageops::FilterType::Triangle)
        };
        let mut prep = rqrr::PreparedImage::prepare(pic);
        for g in prep.detect_grids() {
            if let Ok((_, text)) = g.decode() { if !text.trim().is_empty() { return Some(text); } }
        }
    }
    None
}
