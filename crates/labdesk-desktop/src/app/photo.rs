// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! The photo window: photos from a phone or a file, hiding personal details, reading values with an AI model,
//! checking them next to the photo, and filling the result sheet (as a draft: nothing is saved or approved by it).
use super::*;
use crate::{ai_client, phone, AiRow, HideBox};
use labdesk_core::ai;

pub struct PItem { pub id: Option<i64>, pub jpeg: Vec<u8>, pub hides: Vec<(f32, f32, f32, f32)> }
#[derive(Default)]
pub struct PhotoState { pub kind: i32, pub items: Vec<PItem>, pub idx: usize, pub rows: Vec<ai::Proposed>, pub order_id: i64 }
pub struct AiDone { pub kind: i32, pub provider: String, pub mode: String, pub result: Result<String, String>, pub lines: Vec<ai::LineSpec> }

fn slint_image(jpeg: &[u8], max: u32) -> Option<(slint::Image, f32)> {
    let img = image::load_from_memory(jpeg).ok()?;
    let (w, h) = (img.width(), img.height());
    let rgba = if w.max(h) > max {
        let s = max as f32 / w.max(h) as f32;
        image::imageops::resize(&img.to_rgba8(), ((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1), image::imageops::FilterType::Triangle)
    } else { img.to_rgba8() };
    let (rw, rh) = rgba.dimensions();
    Some((slint::Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), rw, rh)), w as f32 / h.max(1) as f32))
}

pub(super) fn qr_image(text: &str) -> Option<slint::Image> {
    let (n, dark) = labdesk_core::photos::qr_modules(text)?;
    let (scale, margin) = (6usize, 3usize);
    let side = (n + 2 * margin) * scale;
    let mut px = vec![255u8; side * side * 4];
    for y in 0..side { for x in 0..side {
        let (mx, my) = (x / scale, y / scale);
        let on = mx >= margin && my >= margin && mx < n + margin && my < n + margin && dark[(my - margin) * n + (mx - margin)];
        let i = (y * side + x) * 4;
        let v = if on { 20 } else { 255 };
        px[i] = v; px[i + 1] = v; px[i + 2] = v; px[i + 3] = 255;
    } }
    Some(slint::Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&px, side as u32, side as u32)))
}

impl Ctl {
    /// Switch the "fill from a photo" buttons on or off to match the settings and the person's role.
    pub(super) fn refresh_ai_flags(&self) {
        let ui = self.ui();
        let st = self.st.borrow();
        let s = st.store.ai_settings().unwrap_or_default();
        let role = st.user.as_ref().map(|u| u.role);
        let ready = s.enabled && s.read_patient && !s.model.is_empty() && role.is_some();
        ui.set_ai_patient_ready(ready);
        ui.set_ai_interp_ready(s.enabled && s.interpretation && !s.model.is_empty() && role == Some(Role::Admin));
    }

    pub(super) fn photo_open(&self, kind: i32) {
        let ui = self.ui();
        let mut items = Vec::new();
        let mut order_id = 0;
        if kind == 0 {
            let st = self.st.borrow();
            let Some(o) = &st.order else { return };
            order_id = o.id;
            for p in st.store.photos(o.id).unwrap_or_default() { items.push(PItem { id: Some(p.id), jpeg: p.jpeg, hides: vec![] }); }
        }
        let idx = items.len().saturating_sub(1);
        *self.ph.borrow_mut() = PhotoState { kind, items, idx, rows: vec![], order_id };
        phone::global().close();
        ui.set_ph_kind(kind); ui.set_ph_stage(0); ui.set_ph_qr_on(false); ui.set_ph_status("".into()); ui.set_ph_nothing(false); ui.set_ph_busy(false);
        ui.set_ai_rows(ModelRc::from(Rc::new(VecModel::<AiRow>::default())));
        self.photo_ai_note(kind);
        self.photo_view();
        ui.set_ph_shown(true);
        let me = self.me.borrow().clone();
        self.ph_timer.start(TimerMode::Repeated, Duration::from_millis(600), move || { if let Some(c) = me.upgrade() { c.photo_poll(); } });
    }

    fn photo_ai_note(&self, kind: i32) {
        let ui = self.ui();
        let s = self.st.borrow().store.ai_settings().unwrap_or_default();
        let ready = s.enabled && !s.model.is_empty() && (kind == 0 || s.read_patient);
        ui.set_ph_ai_ready(ready);
        ui.set_ph_privacy(ready && s.mode == "privacy" && kind == 0);
        let risk = ready && ai::privacy_risk(&s.provider);
        ui.set_ph_ai_risk(risk);
        let note = if !ready {
            "AI reading is off. You can still keep the photo with the report and type the values while looking at it. An Admin can turn AI on in Settings > Photo & AI.".to_string()
        } else {
            let who = if risk { format!("PRIVACY RISK: the photo is sent over the internet to {}.", ai::provider_label(&s.provider)) } else { "The photo goes only to your own model.".to_string() };
            let how = if kind == 1 { "The photo is sent as it is, because it shows the patient's details and any results written on it. Do not photograph ID cards.".to_string() } else if s.mode == "privacy" { "Privacy mode: only what is not covered by a black box is sent.".to_string() } else { "Full photo: everything on the photo is sent, including any name written on it.".to_string() };
            format!("{who} {how}")
        };
        ui.set_ph_ai_note(note.into());
    }

    fn photo_view(&self) {
        let ui = self.ui();
        let ph = self.ph.borrow();
        match ph.items.get(ph.idx) {
            Some(it) => {
                if let Some((img, aspect)) = slint_image(&it.jpeg, 1500) { ui.set_ph_image(img); ui.set_ph_aspect(aspect); }
                ui.set_ph_has_image(true);
                ui.set_ph_counter(format!("Photo {} of {}  ·  {}", ph.idx + 1, ph.items.len(), if it.id.is_some() { "kept with the report" } else { "new, not kept yet" }).into());
                let hides: Vec<HideBox> = it.hides.iter().map(|&(x, y, w, h)| HideBox { x, y, w, h }).collect();
                ui.set_ph_hides(ModelRc::from(Rc::new(VecModel::from(hides))));
            }
            None => { ui.set_ph_has_image(false); ui.set_ph_counter("".into()); ui.set_ph_hides(ModelRc::from(Rc::new(VecModel::<HideBox>::default()))); }
        }
    }

    fn photo_push(&self, jpeg: Vec<u8>) {
        { let mut ph = self.ph.borrow_mut(); ph.items.push(PItem { id: None, jpeg, hides: vec![] }); ph.idx = ph.items.len() - 1; }
        self.ui().set_ph_nothing(false);
        self.photo_view();
    }

    fn photo_poll(&self) {
        let got = phone::global().take();
        if got.is_empty() { return; }
        let n = got.len();
        for g in got { self.photo_push(g); }
        self.ui().set_ph_status(format!("{} photo{} received from the phone. You can send more.", n, if n == 1 { "" } else { "s" }).into());
    }

    pub(super) fn photo_phone(&self) {
        let ui = self.ui();
        match phone::start_session() {
            Ok(url) => {
                if let Some(q) = qr_image(&url) { ui.set_ph_qr(q); }
                ui.set_ph_url(url.into()); ui.set_ph_qr_on(true);
                ui.set_ph_status("Scan the code with the phone's camera, open the link, and take the photo. The code works for 15 minutes.".into());
            }
            Err(e) => self.toast(&e, true),
        }
    }

    pub(super) fn photo_file(&self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Photo", &["jpg", "jpeg", "png"]).pick_file() else { return };
        match std::fs::read(&path).map_err(|_| "That file could not be opened.".to_string()).and_then(|b| ai_client::prepare_jpeg(&b, &[], 2000)) {
            Ok(j) => self.photo_push(j),
            Err(e) => self.toast(&e, true),
        }
    }

    pub(super) fn photo_step(&self, delta: i32) {
        { let mut ph = self.ph.borrow_mut(); if ph.items.is_empty() { return; } let n = ph.items.len() as i32; ph.idx = ((ph.idx as i32 + delta).rem_euclid(n)) as usize; }
        self.photo_view();
    }

    pub(super) fn photo_delete(&self) {
        let id = { let ph = self.ph.borrow(); ph.items.get(ph.idx).and_then(|i| i.id) };
        if let Some(id) = id {
            let actor = self.actor();
            if let Err(e) = self.st.borrow_mut().store.delete_photo(&actor, id) { return self.fail(e); }
        }
        { let mut ph = self.ph.borrow_mut(); let i = ph.idx; if i < ph.items.len() { ph.items.remove(i); } ph.idx = ph.idx.min(ph.items.len().saturating_sub(1)); }
        self.photo_view();
    }

    pub(super) fn photo_hide_add(&self, x: f32, y: f32, w: f32, h: f32) {
        { let mut ph = self.ph.borrow_mut(); let i = ph.idx; if let Some(it) = ph.items.get_mut(i) { it.hides.push((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0), w, h)); } }
        self.photo_view();
    }
    pub(super) fn photo_hide_undo(&self) {
        { let mut ph = self.ph.borrow_mut(); let i = ph.idx; if let Some(it) = ph.items.get_mut(i) { it.hides.pop(); } }
        self.photo_view();
    }

    /// Store the photos that are not yet kept with the report.
    fn photo_store_new(&self) -> usize {
        let (order, jpegs): (i64, Vec<(usize, Vec<u8>)>) = { let ph = self.ph.borrow(); (ph.order_id, ph.items.iter().enumerate().filter(|(_, i)| i.id.is_none()).map(|(n, i)| (n, i.jpeg.clone())).collect()) };
        let actor = self.actor();
        let mut kept = 0;
        for (n, j) in jpegs {
            let r = self.st.borrow_mut().store.add_photo(&actor, order, &j);
            match r { Ok(id) => { if let Some(it) = self.ph.borrow_mut().items.get_mut(n) { it.id = Some(id); } kept += 1; } Err(e) => { self.fail(e); break; } }
        }
        kept
    }
    pub(super) fn photo_keep(&self) {
        if self.ph.borrow().kind != 0 { return; }
        let n = self.photo_store_new();
        self.photo_view();
        if n > 0 { self.toast("The photo is kept with this report.", false); }
    }

    pub(super) fn photo_close(&self) {
        phone::global().close();
        self.ph_timer.stop();
        let ui = self.ui();
        ui.set_ph_shown(false); ui.set_ph_qr_on(false); ui.set_ph_busy(false);
        let n = { let st = self.st.borrow(); st.order.as_ref().map_or(0, |o| st.store.photo_count(o.id).unwrap_or(0)) };
        ui.set_r_photos(n as i32);
        *self.ph.borrow_mut() = PhotoState::default();
        ui.set_ph_has_image(false);
    }

    pub(super) fn photo_back(&self) {
        self.ph.borrow_mut().rows.clear();
        self.ui().set_ai_rows(ModelRc::from(Rc::new(VecModel::<AiRow>::default())));
        self.ui().set_ph_stage(0);
    }

    // ----- reading with the AI -----
    /// Ask the AI for the interpretation text of the test that is open in the test editor (test and line names only).
    pub(super) fn ci_ai(&self) {
        let ui = self.ui();
        if self.ai_rx.borrow().is_some() { return; }
        let s = self.st.borrow().store.ai_settings().unwrap_or_default();
        if !s.enabled || !s.interpretation { return self.toast("AI is off in Settings > Photo & AI.", true); }
        let name = ui.get_te_name().to_string();
        if name.trim().is_empty() { return self.toast("Type the test name first.", true); }
        let lines: Vec<String> = self.st.borrow().tp.iter().filter(|p| p.is_result_field()).map(|p| p.name.clone()).take(40).collect();
        let prompt = ai::prompt_for_interpretation(&name, &lines);
        let key = ai_client::load_key(&self.opts.data_dir);
        let req = match ai::build_request(&s, &key, &prompt, None) { Ok(r) => r, Err(e) => return self.fail(e) };
        let (data, plain_ok, provider, mode) = (self.opts.data_dir.clone(), s.provider == "openai_compat", s.provider.clone(), s.mode.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || { let result = ai_client::send(&data, &req, plain_ok); let _ = tx.send(AiDone { kind: 2, provider, mode, result, lines: vec![] }); });
        *self.ai_rx.borrow_mut() = Some(rx);
        ui.set_ci_ai_busy(true);
        let me = self.me.borrow().clone();
        self.ai_timer.start(TimerMode::Repeated, Duration::from_millis(400), move || { if let Some(c) = me.upgrade() { c.ai_poll(); } });
    }

    pub(super) fn photo_read(&self) {
        let ui = self.ui();
        if self.ai_rx.borrow().is_some() { return; }
        let (s, kind) = (self.st.borrow().store.ai_settings().unwrap_or_default(), self.ph.borrow().kind);
        if !s.enabled || (kind == 1 && !s.read_patient) { return self.toast("AI reading is off in Settings.", true); }
        let (jpeg, hides) = { let ph = self.ph.borrow(); match ph.items.get(ph.idx) { Some(i) => (i.jpeg.clone(), i.hides.clone()), None => return } };
        let privacy = s.mode == "privacy" && kind == 0;
        if privacy && hides.is_empty() && !ui.get_ph_nothing() { return self.toast("Cover the name and other personal details with black boxes first (drag on the photo), or tick that there is nothing personal on it.", true); }
        let lines = if kind == 0 { self.st.borrow().order.as_ref().map(ai::lines_for).unwrap_or_default() } else { vec![] };
        if kind == 0 && lines.is_empty() { return self.toast("This report has no open result lines for the AI to fill.", true); }
        let cat = if kind == 1 { ai::catalogue_lines(&self.st.borrow().store.tests().unwrap_or_default()) } else { vec![] };
        let prompt = if kind == 0 { ai::prompt_for_results(&lines) } else { ai::prompt_for_registration(&cat) };
        let lines = if kind == 0 { lines } else { cat };
        let prepared = match ai_client::prepare_jpeg(&jpeg, if privacy { &hides } else { &[] }, 1800) { Ok(p) => p, Err(e) => return self.toast(&e, true) };
        let key = ai_client::load_key(&self.opts.data_dir);
        let req = match ai::build_request(&s, &key, &prompt, Some(&prepared)) { Ok(r) => r, Err(e) => return self.fail(e) };
        let (data, plain_ok, provider, mode) = (self.opts.data_dir.clone(), s.provider == "openai_compat", s.provider.clone(), s.mode.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || { let result = ai_client::send(&data, &req, plain_ok); let _ = tx.send(AiDone { kind, provider, mode, result, lines }); });
        *self.ai_rx.borrow_mut() = Some(rx);
        ui.set_ph_busy(true);
        let me = self.me.borrow().clone();
        self.ai_timer.start(TimerMode::Repeated, Duration::from_millis(400), move || { if let Some(c) = me.upgrade() { c.ai_poll(); } });
    }

    fn ai_poll(&self) {
        let done = { let rx = self.ai_rx.borrow(); match rx.as_ref().map(|r| r.try_recv()) { Some(Ok(d)) => d, Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => { drop(rx); self.ai_timer.stop(); *self.ai_rx.borrow_mut() = None; self.ui().set_ph_busy(false); return; } _ => return } };
        self.ai_timer.stop();
        *self.ai_rx.borrow_mut() = None;
        let ui = self.ui();
        ui.set_ph_busy(false);
        if done.kind == 2 {
            ui.set_ci_ai_busy(false);
            let text = match done.result.and_then(|b| ai::reply_text(&done.provider, &b).map_err(|e| e.to_string())) { Ok(t) => t, Err(e) => return self.toast(&e, true) };
            if ui.get_ci_shown() { ui.set_ci_text(text.trim().into()); }
            return self.toast("Written by AI. Read it, change what is wrong, then press KEEP THIS TEXT. A doctor must check it.", false);
        }
        if !ui.get_ph_shown() { return; }
        let text = match done.result.and_then(|b| ai::reply_text(&done.provider, &b).map_err(|e| e.to_string())) { Ok(t) => t, Err(e) => return self.toast(&e, true) };
        if done.kind == 1 {
            let (guess, vals) = ai::parse_registration(&text, &done.lines);
            if guess.is_none() && vals.is_empty() { return self.toast("The AI could not read any details from this photo. Try a clearer photo.", true); }
            if let Some(g) = guess {
                ui.set_f_first(g.first_name.as_str().into()); ui.set_f_last(g.last_name.as_str().into()); ui.set_f_age(g.age.as_str().into());
                ui.set_f_age_type(match g.age_unit.as_str() { "Months" => 1, "Days" => 2, _ => 0 });
                if !g.gender.is_empty() { ui.set_f_gender(match g.gender.as_str() { "Female" => 1, "Other" => 2, _ => 0 }); }
                ui.set_f_phone(g.phone.as_str().into());
                if !g.referral.trim().is_empty() { ui.set_f_ref(1); ui.set_f_doctor(g.referral.as_str().into()); }
            }
            let mut tests = std::collections::BTreeSet::new();
            for v in &vals { tests.insert(v.order_test_id); }
            let (nt, nv) = (tests.len(), vals.len());
            { let mut st = self.st.borrow_mut(); for t in tests { st.selected.insert(t); } st.reg_values = vals; }
            self.ai_last.replace((done.provider, done.mode));
            self.refresh_tests(); self.refresh_bill();
            self.photo_close();
            return self.toast(&if nv > 0 { format!("Details filled, {nt} test{} chosen and {nv} value{} read from the photo. They are saved as a draft when you press Register. Check everything: the AI can make mistakes.", if nt == 1 { "" } else { "s" }, if nv == 1 { "" } else { "s" }) } else { "Details filled from the photo. Check every field before you continue: the AI can make mistakes.".to_string() }, false);
        }
        let rows = ai::parse_results(&text, &done.lines);
        if rows.is_empty() { return self.toast("The AI did not find any values it was sure of. Try a clearer, closer photo.", true); }
        let model: Vec<AiRow> = rows.iter().map(|r| AiRow { test: r.test.as_str().into(), name: r.name.as_str().into(), unit: r.unit.as_str().into(), value: r.value.as_str().into(), note: r.note.as_str().into() }).collect();
        { let mut ph = self.ph.borrow_mut(); ph.rows = rows; }
        ui.set_ai_rows(ModelRc::from(Rc::new(VecModel::from(model))));
        ui.set_ph_stage(1);
        // remember who read it, for the audit trail written when the values are placed
        self.ai_last.replace((done.provider, done.mode));
    }

    pub(super) fn photo_row_edited(&self, i: usize, text: &str) {
        if let Some(r) = self.ph.borrow_mut().rows.get_mut(i) { r.value = text.trim().to_string(); }
    }

    /// Put the checked values into the result sheet as typed values. The person still has to SAVE, and a doctor APPROVES.
    pub(super) fn photo_apply(&self) {
        let rows = self.ph.borrow().rows.clone();
        let order = self.ph.borrow().order_id;
        let n = rows.iter().filter(|r| !r.value.trim().is_empty()).count();
        if n == 0 { return; }
        { let mut st = self.st.borrow_mut(); for r in rows.iter().filter(|r| !r.value.trim().is_empty()) { st.entries.insert((r.order_test_id, r.param_id.clone()), r.value.clone()); } }
        self.rebuild_rows();
        let actor = self.actor();
        let (prov, mode) = self.ai_last.borrow().clone();
        let _ = self.st.borrow_mut().store.log_ai_fill(&actor, order, n, &prov, &mode);
        let delete = self.st.borrow().store.ai_settings().map(|s| s.delete_photos).unwrap_or(false);
        let kept = if delete { 0 } else { self.photo_store_new() };
        self.photo_close();
        self.toast(&format!("{n} value{} placed in the sheet{}. Check each one against the photo, then press SAVE.", if n == 1 { "" } else { "s" }, if kept > 0 { " and the photo was kept with the report" } else { "" }), false);
    }
}

// ----- Settings > Photo & AI -----
impl Ctl {
    pub(super) fn refresh_ai(&self) {
        let ui = self.ui();
        let st = self.st.borrow();
        if !st.user.as_ref().is_some_and(|u| u.role == Role::Admin) { return; }
        let s = st.store.ai_settings().unwrap_or_default();
        ui.set_ai_on(s.enabled as i32);
        ui.set_ai_provider(ai::PROVIDERS.iter().position(|p| p.0 == s.provider).unwrap_or(0) as i32);
        ui.set_ai_model(s.model.as_str().into()); ui.set_ai_url(s.url.as_str().into()); ui.set_ai_key("".into());
        ui.set_ai_key_saved(ai_client::has_key(&self.opts.data_dir));
        ui.set_ai_mode((s.mode == "full") as i32); ui.set_ai_read_patient(s.read_patient as i32); ui.set_ai_delete(s.delete_photos as i32); ui.set_ai_interp(s.interpretation as i32);
        ui.set_err_ai("".into());
        ui.set_beta_on(updater::beta_enabled(&self.opts.data_dir) as i32);
    }
    pub(super) fn ai_save(&self) {
        let ui = self.ui();
        ui.set_err_ai("".into());
        let s = ai::AiSettings {
            enabled: ui.get_ai_on() == 1,
            provider: ai::PROVIDERS[ui.get_ai_provider().clamp(0, ai::PROVIDERS.len() as i32 - 1) as usize].0.to_string(),
            model: ui.get_ai_model().to_string(), url: ui.get_ai_url().to_string(),
            mode: if ui.get_ai_mode() == 1 { "full".into() } else { "privacy".into() },
            read_patient: ui.get_ai_read_patient() == 1, delete_photos: ui.get_ai_delete() == 1,
            interpretation: ui.get_ai_interp() == 1,
        };
        let key = ui.get_ai_key().to_string();
        let have_key = ai_client::has_key(&self.opts.data_dir) || !key.trim().is_empty();
        if s.enabled && s.provider != "openai_compat" && !have_key { return ui.set_err_ai("Please paste your API key.".into()); }
        let actor = self.actor();
        let r = self.st.borrow_mut().store.set_ai_settings(&actor, &s);
        if let Err(e) = r { return ui.set_err_ai(friendly(&e).into()); }
        if !key.trim().is_empty() { if let Err(m) = ai_client::save_key(&self.opts.data_dir, &key) { return ui.set_err_ai(m.into()); } }
        self.refresh_ai(); self.refresh_ai_flags();
        self.toast(if s.enabled { "Saved. AI reading is ON: a PHOTO / AI button is on every result sheet." } else { "Saved. AI reading is off." }, false);
    }
    pub(super) fn ai_clear_key(&self) {
        let _ = ai_client::save_key(&self.opts.data_dir, "");
        self.refresh_ai();
        self.toast("The saved key was removed from this computer.", false);
    }
}
