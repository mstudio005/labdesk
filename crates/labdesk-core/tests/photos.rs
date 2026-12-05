// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

use labdesk_core::*;

fn admin() -> Actor { Actor::new("Dr Admin", Role::Admin) }
fn desk() -> Actor { Actor::new("Front", Role::Reception) }
fn jpeg() -> Vec<u8> { let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0]; v.extend(std::iter::repeat(7u8).take(300)); v }

fn lab() -> (Store, Order) {
    let mut s = Store::open_in_memory().unwrap();
    let t = s.ensure_analyzer_test(&admin()).unwrap();
    let o = s.register(&desk(), NewOrder {
        patient: NewPatient { designation: "MR.".into(), first_name: "Ali".into(), last_name: "Khan".into(), age: 40.0, age_type: "Year".into(), gender: "Male".into(), address: "Srinagar".into(), ..Default::default() },
        items: vec![OrderItem { test_id: t.id, price_paise: None, discount_paise: 0 }], ..Default::default() }).unwrap();
    (s, o)
}

#[test]
fn ai_is_off_until_an_admin_turns_it_on_and_only_an_admin_can() {
    let (mut s, _) = lab();
    let d = s.ai_settings().unwrap();
    assert!(!d.enabled && !d.read_patient && !d.delete_photos, "everything off, photos kept, by default");
    assert_eq!(d.mode, "privacy");
    let on = AiSettings { enabled: true, provider: "claude".into(), model: "m".into(), ..Default::default() };
    assert!(matches!(s.set_ai_settings(&Actor::new("Tech", Role::Technician), &on), Err(Error::Forbidden(_))));
    assert!(s.set_ai_settings(&admin(), &AiSettings { enabled: true, ..Default::default() }).is_err(), "needs a model name");
    s.set_ai_settings(&admin(), &on).unwrap();
    assert!(s.ai_settings().unwrap().enabled);
}

#[test]
fn photos_stay_with_the_report_and_can_be_deleted() {
    let (mut s, o) = lab();
    assert!(s.add_photo(&desk(), o.id, &jpeg()).is_err(), "front desk does not enter results");
    assert!(s.add_photo(&admin(), o.id, b"not a jpeg at all, just text. ......................................................................................................").is_err());
    let id = s.add_photo(&admin(), o.id, &jpeg()).unwrap();
    assert_eq!(s.photo_count(o.id).unwrap(), 1);
    assert_eq!(s.photos(o.id).unwrap()[0].jpeg.len(), jpeg().len());
    s.delete_photo(&Actor::new("Tech", Role::Technician), id).unwrap();
    assert_eq!(s.photo_count(o.id).unwrap(), 0);
    s.delete_order(&admin(), o.id, "mistake").unwrap();
    assert!(s.add_photo(&admin(), o.id, &jpeg()).is_err(), "not on a deleted report");
}

#[test]
fn qr_code_is_square() {
    let (n, m) = labdesk_core::photos::qr_modules("http://192.168.1.5:47670/p/abc").unwrap();
    assert_eq!(m.len(), n * n);
}
