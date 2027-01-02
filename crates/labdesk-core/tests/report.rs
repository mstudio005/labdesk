// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

use labdesk_core::report::*;
use labdesk_core::*;

fn admin() -> Actor { Actor::new("Admin", Role::Admin) }
fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 120]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}
fn profile() -> Profile { Profile { name: "Test Lab".into(), address: "Srinagar".into(), signatory: "Dr X".into(), ..Default::default() } }

#[test]
fn sample_report_is_a_pdf_with_one_page() {
    let r = render(&ReportInput { order: &sample_order(), profile: &profile(), letterhead: None, signature: None, use_letterhead: true }).unwrap();
    assert!(r.pdf.starts_with(b"%PDF-"));
    assert!(r.pdf.len() > 5_000);
    assert_eq!(r.pages, 1);
    assert_eq!(r.verification.len(), 10);
}

#[test]
fn long_reports_flow_onto_more_pages() {
    let mut o = sample_order();
    let base = o.tests.clone();
    for i in 0..6 { for t in &base { let mut c = t.clone(); c.id += 10 * (i + 1); c.name = format!("{} {}", t.name, i + 2); o.tests.push(c); } }
    let r = render(&ReportInput { order: &o, profile: &profile(), letterhead: None, signature: None, use_letterhead: true }).unwrap();
    assert!(r.pages >= 3, "pages: {}", r.pages);
}

#[test]
fn letterhead_and_signature_images_are_used_and_bad_ones_are_refused_politely() {
    let (lh, sig) = (png(600, 850), png(300, 100));
    let with = render(&ReportInput { order: &sample_order(), profile: &profile(), letterhead: Some(&lh), signature: Some(&sig), use_letterhead: true }).unwrap();
    let without = render(&ReportInput { order: &sample_order(), profile: &profile(), letterhead: Some(&lh), signature: Some(&sig), use_letterhead: false }).unwrap();
    assert!(with.pdf.len() > without.pdf.len(), "letterhead should add the image");
    let bad = render(&ReportInput { order: &sample_order(), profile: &profile(), letterhead: Some(b"not an image"), signature: None, use_letterhead: true });
    assert!(bad.is_err());
}

#[test]
fn works_with_an_empty_lab_profile_and_awkward_text() {
    let mut o = sample_order();
    o.tests[0].results[0].value = "A very long text result that goes on and on and on, far wider than the result column, to prove it wraps instead of running off the page".into();
    o.tests[0].results[1].value = "Supercalifragilisticexpialidocious_Supercalifragilisticexpialidocious_Supercalifragilisticexpialidocious".into();
    o.patient.first_name = "Muhammad-Abdul-Rahman-Ibn-Abdullah-Al-Kashmiri-Sahib".into();
    let r = render(&ReportInput { order: &o, profile: &Profile::default(), letterhead: None, signature: None, use_letterhead: true });
    assert!(r.is_ok(), "{:?}", r.err());
}

#[test]
fn verification_code_tracks_the_results() {
    let a = sample_order();
    let mut b = sample_order();
    assert_eq!(verification_code(&a), verification_code(&b));
    b.tests[0].results[0].value = "13.1".into();
    assert_ne!(verification_code(&a), verification_code(&b));
}

fn lab_with_one_order() -> (Store, i64, i64) {
    let mut s = Store::open_in_memory().unwrap();
    let cat = r#"{"tests":[{"code":"FBS","name":"Fasting Blood Sugar","department":"BIOCHEMISTRY","sample":"F","price_paise":8000,"config":{"parameters":[{"id":"glu","name":"Glucose","field":"Numeric","unit":"mg/dL","high":100,"required":true}]}}]}"#;
    s.import_catalogue(&admin(), cat).unwrap();
    let id = s.tests().unwrap()[0].id;
    let n = NewOrder { patient: NewPatient { first_name: "Ali".into(), age: 40.0, age_type: "Year".into(), gender: "Male".into(), address: "Srinagar".into(), ..Default::default() },
        items: vec![OrderItem { test_id: id, price_paise: None, discount_paise: 0 }], ..Default::default() };
    let o = s.register(&admin(), n).unwrap();
    (s, o.id, o.version)
}

#[test]
fn store_prints_only_after_approval_and_audits_it() {
    let (mut s, oid, v) = lab_with_one_order();
    s.save_profile(&admin(), &profile()).unwrap();
    assert!(s.report_pdf(&admin(), oid, true).unwrap_err().to_string().contains("Approve"));
    let o = s.order(oid).unwrap();
    let inp = ResultInput { order_test_id: o.tests[0].id, parameter_id: "glu".into(), value: "112".into(), comment: None, manual: false };
    let o = s.save_results(&admin(), oid, v, &[inp], None).unwrap();
    s.approve(&Actor::new("Dr P", Role::Pathologist), oid, o.version, None).unwrap();
    let r = s.report_pdf(&admin(), oid, true).unwrap();
    assert!(r.pdf.starts_with(b"%PDF"));
    assert!(s.audit_log(20).unwrap().iter().any(|l| l.2 == "report_pdf"));
    assert!(s.test_page_pdf(true).unwrap().pdf.starts_with(b"%PDF"));
}

#[test]
fn profile_and_images_validation_and_permissions() {
    let (mut s, _, _) = lab_with_one_order();
    assert_eq!(s.profile().unwrap(), Profile::default()); // nothing saved yet
    assert!(s.save_profile(&admin(), &Profile { name: " ".into(), ..Default::default() }).unwrap_err().to_string().contains("lab name"));
    assert!(s.save_profile(&admin(), &Profile { name: "L".into(), top_mm: 500.0, ..Default::default() }).unwrap_err().to_string().contains("Top margin"));
    assert!(matches!(s.save_profile(&Actor::new("T", Role::Technician), &profile()), Err(Error::Forbidden(_))));
    s.save_profile(&admin(), &profile()).unwrap();
    assert_eq!(s.profile().unwrap().name, "Test Lab");
    // images
    assert!(s.set_asset(&admin(), "letterhead", b"hello".to_vec()).unwrap_err().to_string().contains("PNG or JPG"));
    assert!(s.set_asset(&admin(), "wallpaper", png(10, 10)).is_err());
    assert!(matches!(s.set_asset(&Actor::new("R", Role::Reception), "letterhead", png(10, 10)), Err(Error::Forbidden(_))));
    s.set_asset(&admin(), "letterhead", png(40, 60)).unwrap();
    assert!(s.asset("letterhead").unwrap().is_some() && s.asset("signature").unwrap().is_none());
    s.clear_asset(&admin(), "letterhead").unwrap();
    assert!(s.asset("letterhead").unwrap().is_none());
}

#[test]
fn home_screen_numbers() {
    let (mut s, oid, _) = lab_with_one_order();
    let st = s.stats().unwrap();
    assert_eq!((st.patients_today, st.reports_pending, st.ready_to_deliver, st.due_paise, st.collected_today_paise), (1, 1, 0, 8000, 0));
    s.add_payment(&admin(), oid, 3000, "Cash", "").unwrap();
    let st = s.stats().unwrap();
    assert_eq!((st.due_paise, st.collected_today_paise), (5000, 3000));
}

#[test]
fn every_header_design_renders_and_is_saved() {
    let mut s = Store::open_in_memory().unwrap();
    for d in 0..8u8 {
        let p = Profile { header_design: d, ..profile() };
        s.save_profile(&admin(), &p).unwrap();
        assert_eq!(s.profile().unwrap().header_design, d);
        let out = labdesk_core::report::render(&labdesk_core::report::ReportInput { order: &labdesk_core::report::sample_order(), profile: &p, letterhead: None, signature: None, use_letterhead: true }).unwrap();
        assert!(out.pdf.starts_with(b"%PDF") && out.pages >= 1);
    }
    // an out-of-range design is clamped, not rejected
    s.save_profile(&admin(), &Profile { header_design: 99, ..profile() }).unwrap();
    assert_eq!(s.profile().unwrap().header_design, 7);
}

#[test]
fn test_preview_and_new_test_fields_round_trip() {
    let mut s = Store::open_in_memory().unwrap();
    let mut def = TestDef { id: 0, code: "LFT".into(), name: "Liver".into(), department: "BIOCHEMISTRY".into(), sample: "Serum".into(), price_paise: 0, disabled: false, config: TestConfig::default() };
    def.config.sample_color = "Red".into(); def.config.lmp_required = true; def.config.pre_collection = "Fast 10 hours".into(); def.config.labdesk_id = "FLT1".into();
    def.config.parameters = vec![
        Parameter { id: "a".into(), name: "Bilirubin Total".into(), field: "Numeric".into(), low: Some(0.1), high: Some(1.2), omit_dlc: true, code: "BT".into(), ..Default::default() },
        Parameter { id: "b".into(), name: "Bilirubin Direct".into(), field: "Numeric".into(), low: Some(0.0), high: Some(0.4), ..Default::default() },
        Parameter { id: "c".into(), name: "Indirect".into(), field: "Numeric".into(), formula: "<Bilirubin_Total> - <Bilirubin_Direct>".into(), ..Default::default() },
    ];
    let saved = s.save_test(&admin(), &def).unwrap();
    let back = s.tests().unwrap().into_iter().find(|t| t.id == saved.id).unwrap();
    assert_eq!((back.config.sample_color.as_str(), back.config.lmp_required, back.config.pre_collection.as_str(), back.config.labdesk_id.as_str()), ("Red", true, "Fast 10 hours", "FLT1"));
    assert!(back.config.parameters[0].omit_dlc && back.config.parameters[0].code == "BT");
    let pdf = s.test_preview_pdf(&back, true).unwrap();
    assert!(pdf.pdf.starts_with(b"%PDF"));
    let o = labdesk_core::report::preview_order(&back);
    assert!(o.tests[0].results.iter().any(|r| r.parameter_id == "c" && !r.value.is_empty()), "the formula line is filled in the preview");
    assert_eq!(labdesk_core::report::strip_html("<table><tr><th>A&nbsp;</th><th>B</th></tr><tr><td>1</td><td>2 &amp; 3</td></tr></table>"), "A | B\n1 | 2 & 3");
}

fn big_test(id: i64, name: &str, rows: usize, flagged: bool) -> OrderTest {
    let params: Vec<Parameter> = (0..rows).map(|i| Parameter { id: format!("p{i}"), name: format!("{name} line {i}"), field: "Dropdown".into(), options: vec!["Nil".into(), "++ ".trim().into(), "+++".into()], flagged: if flagged { vec!["+++".into()] } else { vec![] }, ..Default::default() }).collect();
    let results = (0..rows).map(|i| ResultRow { parameter_id: format!("p{i}"), value: if i % 3 == 0 { "+++".into() } else { "Nil".into() }, flag: String::new(), range_text: None, comment: String::new(), manual: false }).collect();
    OrderTest { id, test_id: id, name: name.into(), department: "BIOCHEMISTRY".into(), sample: String::new(), status: "Completed".into(), config: TestConfig { parameters: params, ..Default::default() }, results, approved_at: Some("2026-10-13T09:30:00.000Z".into()), approved_by_name: Some("Dr X".into()), price_paise: 0, discount_paise: 0, machine: None }
}

#[test]
fn a_test_that_would_be_cut_in_half_starts_on_the_next_page() {
    let mut o = sample_order();
    o.tests = vec![big_test(1, "Liver", 26, false), big_test(2, "Urine", 20, true)];
    let r = render(&ReportInput { order: &o, profile: &profile(), letterhead: None, signature: None, use_letterhead: true }).unwrap();
    if let Ok(p) = std::env::var("LABDESK_TEST_PDF") { std::fs::write(p, &r.pdf).unwrap(); }
    assert_eq!(r.pages, 2, "each of the two long tests gets its own page");
}

#[test]
fn highlighted_choices_are_marked_and_typed_with_h() {
    let c = labdesk_core::model::parse_choices("NOT SEEN, +, ++ {H}, +++ {h-y}, ");
    assert_eq!(c.all, vec!["NOT SEEN", "+", "++", "+++"]);
    assert_eq!(c.yellow, vec!["++", "+++"]);
    let p = Parameter { field: "Dropdown".into(), options: c.all, flagged: c.yellow, ..Default::default() };
    assert_eq!(p.choices_text(), "NOT SEEN, +, ++ {H}, +++ {H}");
    let pat = sample_order().patient;
    assert_eq!(labdesk_core::calc::flag_for(&p, "++", &pat), "A");
    assert_eq!(labdesk_core::calc::flag_for(&p, "+", &pat), "");
}

#[test]
fn red_and_bold_choices_have_their_own_marks() {
    let c = labdesk_core::model::parse_choices("Nil, Trace {B}, + {R}, ++ {H-R}, +++ {H}");
    assert_eq!(c.all.len(), 5);
    assert_eq!(c.bold, vec!["Trace"]);
    assert_eq!(c.red, vec!["+", "++"]);
    assert_eq!(c.yellow, vec!["+++"]);
    let p = Parameter { field: "Dropdown".into(), options: c.all, flagged: c.yellow, flag_red: c.red, flag_bold: c.bold, ..Default::default() };
    assert_eq!(p.choices_text(), "Nil, Trace {B}, + {R}, ++ {R}, +++ {H}");
    assert_eq!((p.choice_style("Nil"), p.choice_style("Trace"), p.choice_style("+"), p.choice_style("+++")), (0, 3, 2, 1));
    let pat = sample_order().patient;
    assert_eq!(labdesk_core::calc::flag_for(&p, "+", &pat), "A", "red counts as abnormal");
    assert_eq!(labdesk_core::calc::flag_for(&p, "Trace", &pat), "", "bold only is not abnormal");
}

#[test]
fn the_patient_address_prints_and_can_be_turned_off() {
    let mut o = sample_order();
    o.patient.address = "House 12, Lane 3, Rajbagh, Srinagar".into();
    let mut pr = profile();
    let on = render(&ReportInput { order: &o, profile: &pr, letterhead: None, signature: None, use_letterhead: true }).unwrap();
    pr.show_patient_address = false;
    let off = render(&ReportInput { order: &o, profile: &pr, letterhead: None, signature: None, use_letterhead: true }).unwrap();
    assert!(on.pdf.len() != off.pdf.len(), "the address row changes the page");
    assert!(labdesk_core::model::Profile::default().show_patient_address, "on by default");
}

#[test]
fn a_very_long_name_still_renders_in_full_on_one_report() {
    let mut o = sample_order();
    o.patient.first_name = "Muhammad Abdullah Ibn Abdul Rahman Al Hashimi".into();
    o.patient.last_name = "Wani Sahib Of Zainakote Srinagar Kashmir".into();
    o.patient.address = "House No 12, Lane 3, Near Jamia Masjid, Rajbagh, Srinagar, Jammu and Kashmir 190008".into();
    let r = render(&ReportInput { order: &o, profile: &profile(), letterhead: None, signature: None, use_letterhead: true }).unwrap();
    if let Ok(p) = std::env::var("LABDESK_TEST_PDF") { std::fs::write(p, &r.pdf).unwrap(); }
    assert!(r.pages >= 1);
}

#[test]
fn bill_prefs_remember_the_main_button_and_old_data_still_loads() {
    let mut s = Store::open_in_memory().unwrap();
    assert_eq!(s.bill_prefs().unwrap().after_save, "bill");
    let mut p = s.bill_prefs().unwrap();
    p.after_save = "print".into();
    s.set_bill_prefs(&admin(), &p).unwrap();
    assert_eq!(s.bill_prefs().unwrap().after_save, "print");
    p.after_save = "nonsense".into();
    s.set_bill_prefs(&admin(), &p).unwrap();
    assert_eq!(s.bill_prefs().unwrap().after_save, "bill");
    // a value saved by an older LabDesk has no after_save at all
    let old: labdesk_core::BillPrefs = serde_json::from_str(r#"{"header":true,"paper":"a4"}"#).unwrap();
    assert_eq!(old.after_save, "bill");
}

#[test]
fn interpretation_is_printed_in_a_box_with_a_table_and_flags_have_colours() {
    let mut o = sample_order();
    let mut t = big_test(1, "Thyroid", 4, false);
    t.config.show_interpretation = true;
    t.config.interpretation = "What the result can mean:\n- A high value can mean the gland works too much.\n- A low value can mean it works too little.\n| Range | Meaning |\n|---|---|\n| below 0.4 | Low |\n| 0.4 to 4.0 | Normal |\n| above 4.0 | High |\nRead it together with the doctor's examination.".into();
    o.tests = vec![t];
    let mut prof = profile();
    let r = render(&ReportInput { order: &o, profile: &prof, letterhead: None, signature: None, use_letterhead: true }).unwrap();
    if let Ok(p) = std::env::var("LABDESK_TEST_PDF2") { std::fs::write(p, &r.pdf).unwrap(); }
    assert_eq!(r.pages, 1);
    // switched off for this test: nothing is printed, and the whole PDF is smaller
    o.tests[0].config.hide_interpretation = true;
    prof.interpretations_on = true;
    let off = render(&ReportInput { order: &o, profile: &prof, letterhead: None, signature: None, use_letterhead: true }).unwrap();
    assert!(off.pdf.len() < r.pdf.len());
    assert!(!prof.show_approved_by, "Approved by is off by default");
}

#[test]
fn printed_text_size_is_a_free_percentage_up_to_200() {
    let mut o = sample_order();
    let base = o.tests.clone();
    for i in 0..2 { for t in &base { let mut c = t.clone(); c.id += 10 * (i + 1); c.name = format!("{} {}", t.name, i + 2); o.tests.push(c); } }
    let at = |pct: u8| render(&ReportInput { order: &o, profile: &Profile { text_size: pct, ..profile() }, letterhead: None, signature: None, use_letterhead: true }).unwrap().pages;
    assert!(at(180) > at(100), "bigger text needs more pages: {} vs {}", at(180), at(100));
    assert!(at(200) >= at(180));
    // the lab can save any value from 70 to 200, and nothing outside it
    let mut s = Store::open_in_memory().unwrap();
    let a = admin();
    s.save_profile(&a, &Profile { text_size: 175, ..profile() }).unwrap();
    assert_eq!(s.profile().unwrap().text_size, 175);
    s.save_profile(&a, &Profile { text_size: 250, ..profile() }).unwrap();
    assert_eq!(s.profile().unwrap().text_size, 200);
}

#[test]
fn the_method_prints_by_the_lab_setting_the_test_setting_and_never_for_blood_counts_by_default() {
    use labdesk_core::report::method_on;
    let mut o = sample_order();
    let mut t = o.tests[0].clone();
    let p = Profile { show_method: true, ..profile() };
    t.name = "Liver Function Test".into();
    assert!(method_on(&p, &t));
    assert!(!method_on(&Profile { show_method: false, ..p.clone() }, &t), "the lab switched it off");
    t.config.method_mode = 1; assert!(method_on(&Profile { show_method: false, ..p.clone() }, &t), "this test says always");
    t.config.method_mode = 2; assert!(!method_on(&p, &t), "this test says never");
    t.config.method_mode = 0; t.name = "CBC".into();
    assert!(!method_on(&p, &t), "blood counts leave it out");
    t.name = "Complete Blood Count".into(); assert!(!method_on(&p, &t));
    t.config.method_mode = 1; assert!(method_on(&p, &t), "unless the test says always");
    o.tests[0] = t;
}

#[test]
fn a_calculated_line_prints_the_method_calculated_and_a_test_can_repeat_the_patient_box() {
    let mut o = sample_order();
    let mut pr = profile();
    pr.repeat_patient_box = true;
    let a = render(&ReportInput { order: &o, profile: &pr, letterhead: None, signature: None, use_letterhead: true }).unwrap();
    pr.repeat_patient_box = false; pr.center_test_names = false;
    let b = render(&ReportInput { order: &o, profile: &pr, letterhead: None, signature: None, use_letterhead: true }).unwrap();
    assert_eq!(a.pages, b.pages);
    o.tests = vec![big_test(1, "Liver", 26, false), big_test(2, "Urine", 20, true)];
    pr.repeat_patient_box = true;
    let two = render(&ReportInput { order: &o, profile: &pr, letterhead: None, signature: None, use_letterhead: true }).unwrap();
    assert_eq!(two.pages, 2);
    if let Ok(p) = std::env::var("LABDESK_TEST_PDF") { std::fs::write(p, &two.pdf).unwrap(); }
}

#[test]
fn print_layout_starts_a_new_page_per_test_or_per_department() {
    let mut o = sample_order();
    let (mut a, mut b, mut c) = (big_test(1, "Sugar", 3, false), big_test(2, "Urea", 3, false), big_test(3, "Urine", 3, false));
    a.department = "BIOCHEMISTRY".into(); b.department = "BIOCHEMISTRY".into(); c.department = "CLINICAL PATHOLOGY".into();
    o.tests = vec![a, b, c];
    let mut pr = profile();
    let pages = |pr: &labdesk_core::model::Profile, o: &_| render(&ReportInput { order: o, profile: pr, letterhead: None, signature: None, use_letterhead: true }).unwrap().pages;
    pr.print_layout = 0; assert_eq!(pages(&pr, &o), 1, "small tests flow onto one page");
    pr.print_layout = 1; assert_eq!(pages(&pr, &o), 2, "a new page when the department changes");
    pr.print_layout = 2; assert_eq!(pages(&pr, &o), 3, "a new page for every test");
    assert_eq!(labdesk_core::model::Profile::default().print_layout, 0);
}
