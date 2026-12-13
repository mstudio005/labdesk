// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! Two things that protect or control the work: the optional authenticator-app sign-in, and putting a report on
//! hold or rejecting it instead of approving it.

use super::*;

#[derive(Default)]
pub struct SecState {
    /// Someone who typed the right password and now has to type the code from their authenticator app.
    pub pending: Option<User>,
    pub keep: bool,
    pub fails: u32,
}

pub(super) fn now_secs() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

/// Groups of four letters are easier to type by hand.
fn grouped(secret: &str) -> String { secret.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).to_string()).collect::<Vec<_>>().join(" ") }

impl Ctl {
    // ---------- sign-in, second step ----------
    pub(super) fn login_need_code(&self, user: User, keep: bool) {
        let ui = self.ui();
        { let mut s = self.sec.borrow_mut(); s.pending = Some(user); s.keep = keep; s.fails = 0; }
        ui.set_l_pass("".into()); ui.set_l_code("".into()); ui.set_err_login("".into()); ui.set_l_stage(1);
    }
    pub(super) fn login_code_back(&self) {
        let ui = self.ui();
        { let mut s = self.sec.borrow_mut(); s.pending = None; s.fails = 0; }
        ui.set_l_code("".into()); ui.set_err_login("".into()); ui.set_l_stage(0);
    }
    pub(super) fn login_code(&self) {
        let ui = self.ui();
        let Some(user) = self.sec.borrow().pending.clone() else { return self.login_code_back() };
        let code = ui.get_l_code().to_string();
        if code.trim().is_empty() { return ui.set_err_login("Please type the 6-digit code from your authenticator app".into()); }
        let r = self.st.borrow_mut().store.totp_check(user.id, &code, now_secs());
        match r {
            Ok(()) => {
                let keep = self.sec.borrow().keep;
                { let mut s = self.sec.borrow_mut(); s.pending = None; s.fails = 0; }
                ui.set_l_code("".into()); ui.set_l_stage(0);
                self.remember(user.id, keep);
                self.enter(user);
            }
            Err(e) => {
                ui.set_l_code("".into());
                let n = { let mut s = self.sec.borrow_mut(); s.fails += 1; s.fails };
                if n >= 5 { self.login_code_back(); ui.set_err_login("Too many wrong codes. Please sign in again.".into()); }
                else { ui.set_err_login(friendly(&e).into()); }
            }
        }
    }

    // ---------- My account: switch the authenticator app on or off ----------
    pub(super) fn refresh_totp(&self) {
        let ui = self.ui();
        let id = self.my_id();
        if id < 0 { return; }
        let on = self.st.borrow().store.totp_enabled(id).unwrap_or(false);
        let left = self.st.borrow().store.totp_backup_left(id).unwrap_or(0);
        ui.set_tw_left(left as i32);
        if ui.get_tw_stage() != 1 && ui.get_tw_stage() != 3 { ui.set_tw_stage(if on { 2 } else { 0 }); }
        ui.set_err_tw("".into());
    }
    pub(super) fn tw_begin(&self) {
        let ui = self.ui();
        ui.set_err_tw("".into());
        let id = self.my_id();
        let pw = ui.get_tw_pass().to_string();
        if pw.is_empty() { return ui.set_err_tw("Please type your password".into()); }
        if let Err(e) = self.st.borrow_mut().store.confirm_password(id, &pw) { ui.set_tw_pass("".into()); return ui.set_err_tw(friendly(&e).into()); }
        let account = self.st.borrow().user.as_ref().map(|u| u.username.clone()).unwrap_or_default();
        match self.st.borrow_mut().store.totp_begin(id, &account) {
            Ok((secret, uri)) => {
                if let Some(q) = super::photo::qr_image(&uri) { ui.set_tw_qr(q); }
                ui.set_tw_secret(grouped(&secret).into()); ui.set_tw_pass("".into()); ui.set_tw_code("".into()); ui.set_tw_stage(1);
            }
            Err(e) => ui.set_err_tw(friendly(&e).into()),
        }
    }
    pub(super) fn tw_confirm(&self) {
        let ui = self.ui();
        ui.set_err_tw("".into());
        let id = self.my_id();
        let actor = self.actor();
        let code = ui.get_tw_code().to_string();
        let r = self.st.borrow_mut().store.totp_confirm(&actor, id, &code, now_secs());
        match r {
            Ok(codes) => { ui.set_tw_codes(codes.join("    ").into()); ui.set_tw_code("".into()); ui.set_tw_stage(3); ui.set_tw_left(codes.len() as i32); }
            Err(e) => ui.set_err_tw(friendly(&e).into()),
        }
    }
    pub(super) fn tw_cancel(&self) {
        let ui = self.ui();
        ui.set_tw_stage(0); ui.set_tw_code("".into()); ui.set_tw_secret("".into()); ui.set_err_tw("".into());
    }
    pub(super) fn tw_done(&self) { let ui = self.ui(); ui.set_tw_codes("".into()); ui.set_tw_stage(2); self.toast("The authenticator app is ON. You will be asked for a code each time you sign in.", false); }
    pub(super) fn tw_disable(&self) {
        let ui = self.ui();
        ui.set_err_tw("".into());
        let pw = ui.get_tw_pass().to_string();
        if pw.is_empty() { return ui.set_err_tw("Please type your password to turn it off".into()); }
        if let Err(e) = self.st.borrow_mut().store.confirm_password(self.my_id(), &pw) { ui.set_tw_pass("".into()); return ui.set_err_tw(friendly(&e).into()); }
        self.totp_disable_mine();
    }
    pub(super) fn totp_disable_mine(&self) {
        let ui = self.ui();
        let (id, actor) = (self.my_id(), self.actor());
        let r = self.st.borrow_mut().store.totp_disable(&actor, id);
        match r { Ok(()) => { ui.set_tw_pass("".into()); ui.set_tw_stage(0); self.toast("The authenticator app is off.", false); } Err(e) => self.fail(e) }
    }

    // ---------- Admin: reset someone else's authenticator ----------
    pub(super) fn ue_totp_ask_reset(&self) {
        let id = self.ui().get_ue_id() as i64;
        if id <= 0 { return; }
        self.ask(Pending::ResetTotp(id), "Reset the authenticator app of this person?", "They will sign in with just their password until they set it up again. Use this when they lost their phone and have no backup codes.\n\nPlease type your own password to confirm.", "YES, RESET", true);
    }
    pub(super) fn totp_reset_for(&self, id: i64) {
        let actor = self.actor();
        let r = self.st.borrow_mut().store.totp_admin_reset(&actor, id);
        match r { Ok(()) => { self.ui().set_ue_totp(false); self.toast("Done. That person can sign in with their password only.", false); } Err(e) => self.fail(e) }
    }

    // ---------- report on hold / rejected ----------
    pub(super) fn review_ask(&self, state: &str) {
        let Some(o) = self.st.borrow().order.clone() else { return };
        let ui = self.ui();
        if state == "Hold" {
            self.ask(Pending::Hold(o.id), "Put this report on hold?", "A report on hold cannot be approved until you release it. Use it when you are waiting, for example, for a repeat sample or a doctor's call.", "YES, PUT ON HOLD", false);
            ui.set_confirm_extra_label("Why is it on hold?".into());
        } else {
            self.ask(Pending::Reject(o.id), "Reject this report?", "A rejected report cannot be approved. Use it when the sample or the results cannot be used, for example a spoiled sample. You can reopen the report later with RELEASE.", "YES, REJECT", false);
            ui.set_confirm_extra_label("Why is it rejected?".into());
        }
    }
    pub(super) fn review_apply(&self, id: i64, state: &str, note: &str) {
        let actor = self.actor();
        let r = self.st.borrow_mut().store.set_review(&actor, id, state, note);
        match r {
            Ok(()) => { self.reload_order(id); self.refresh_orders(); self.refresh_home(); self.toast(if state == "Hold" { "The report is on hold." } else { "The report was rejected." }, false); }
            Err(e) => self.fail(e),
        }
    }
    pub(super) fn review_release(&self) {
        let Some(id) = self.st.borrow().order.as_ref().map(|o| o.id) else { return };
        let actor = self.actor();
        let r = self.st.borrow_mut().store.clear_review(&actor, id);
        match r {
            Ok(()) => { self.reload_order(id); self.refresh_orders(); self.refresh_home(); self.toast("Released. The report can be approved again.", false); }
            Err(e) => self.fail(e),
        }
    }
    fn reload_order(&self, id: i64) {
        let o = self.st.borrow().store.order(id);
        if let Ok(o) = o { self.show_order(o); }
    }
}
