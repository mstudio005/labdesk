// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

use labdesk_core::totp::*;
use labdesk_core::*;

fn admin() -> Actor { Actor::new("Dr Admin", Role::Admin) }
fn desk() -> Actor { Actor::new("Front", Role::Reception) }

fn lab() -> (Store, Order) {
    let mut s = Store::open_in_memory().unwrap();
    let t = s.ensure_analyzer_test(&admin()).unwrap();
    let o = s.register(&desk(), NewOrder {
        patient: NewPatient { designation: "MR.".into(), first_name: "Ali".into(), last_name: "Khan".into(), age: 40.0, age_type: "Year".into(), gender: "Male".into(), address: "Srinagar".into(), ..Default::default() },
        items: vec![OrderItem { test_id: t.id, price_paise: None, discount_paise: 0 }], ..Default::default() }).unwrap();
    (s, o)
}

#[test]
fn hold_and_reject_block_approval_until_released() {
    let (mut s, o) = lab();
    assert!(matches!(s.set_review(&desk(), o.id, "Hold", "waiting"), Err(Error::Forbidden(_))), "only the doctor");
    assert!(s.set_review(&admin(), o.id, "Hold", "").is_err(), "a reason is needed");
    s.set_review(&admin(), o.id, "Hold", "waiting for a repeat sample").unwrap();
    assert_eq!(s.review(o.id).unwrap().unwrap().state, "Hold");
    assert_eq!(s.orders("", 10).unwrap()[0].review, "Hold");
    let err = s.approve(&admin(), o.id, o.version, None);
    assert!(err.is_err(), "a held report cannot be approved");
    s.set_review(&admin(), o.id, "Rejected", "sample was spoiled").unwrap();
    assert_eq!(s.review(o.id).unwrap().unwrap().state, "Rejected");
    s.clear_review(&admin(), o.id).unwrap();
    assert!(s.review(o.id).unwrap().is_none());
    assert!(s.clear_review(&admin(), o.id).is_err(), "nothing to release");
}

#[test]
fn authenticator_set_up_sign_in_backup_and_reset() {
    let (mut s, _) = lab();
    let uid = s.create_first_admin("admin", "Dr Admin", "a-long-enough-password-1").unwrap().id;
    assert!(!s.totp_enabled(uid).unwrap());
    let (b32, uri) = s.totp_begin(uid, "admin").unwrap();
    assert!(uri.starts_with("otpauth://totp/LabDesk:admin?secret="));
    let key = base32_decode(&b32).unwrap();
    let now = 1_800_000_000u64;
    assert!(s.totp_confirm(&admin(), uid, "000000", now).is_err());
    let codes = s.totp_confirm(&admin(), uid, &code_for_step(&key, now / 30), now).unwrap();
    assert_eq!(codes.len(), 8);
    assert!(s.totp_enabled(uid).unwrap());
    // the code used to switch it on cannot be used again at once, the next one can
    assert!(s.totp_check(uid, &code_for_step(&key, now / 30), now).is_err());
    s.totp_check(uid, &code_for_step(&key, now / 30 + 1), now + 30).unwrap();
    // a backup code works once
    s.totp_check(uid, &codes[0], now).unwrap();
    assert!(s.totp_check(uid, &codes[0], now).is_err());
    assert_eq!(s.totp_backup_left(uid).unwrap(), 7);
    assert!(matches!(s.totp_admin_reset(&desk(), uid), Err(Error::Forbidden(_))));
    s.totp_admin_reset(&admin(), uid).unwrap();
    assert!(!s.totp_enabled(uid).unwrap());
}
