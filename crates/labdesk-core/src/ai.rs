// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! Reading results from a photo with an AI model (optional, OFF by default).
//!
//! This module holds the rules only: what the settings are, what we ask the model, how each provider wants the
//! request, and how the answer is turned back into result lines. No network code lives here (the desktop crate
//! sends the request). Nothing the model says is trusted: every value is checked, shown to a person next to the
//! photo, and only fills a draft. A doctor still approves the report.
use crate::error::{check, Error, Result};
use crate::model::{Order, Parameter};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The providers a lab can choose from. `privacy_risk` providers are companies' cloud services: whatever is sent leaves the lab.
pub const PROVIDERS: &[(&str, &str, bool)] = &[
    ("openai_compat", "Local or self-hosted model (your own address)", false),
    ("claude", "Claude (Anthropic)", true),
    ("gemini", "Gemini (Google)", true),
    ("openai", "OpenAI", true),
];

pub fn provider_label(id: &str) -> &'static str { PROVIDERS.iter().find(|p| p.0 == id).map_or("", |p| p.1) }
pub fn privacy_risk(id: &str) -> bool { PROVIDERS.iter().find(|p| p.0 == id).is_none_or(|p| p.2) }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiSettings {
    /// Everything is off until an Admin switches it on.
    #[serde(default)] pub enabled: bool,
    #[serde(default = "default_provider")] pub provider: String,
    /// Model name exactly as the provider spells it.
    #[serde(default)] pub model: String,
    /// Address of a local or self-hosted model (OpenAI-compatible), for example http://192.168.1.20:11434/v1
    #[serde(default)] pub url: String,
    /// "full": the whole photo is sent (most accurate, least private). "privacy": the person hides the name and other
    /// details on the photo first and only the rest is sent.
    #[serde(default = "default_mode")] pub mode: String,
    /// Also let the model read the patient's details (name, age, phone) from a photo at registration. Off by default.
    #[serde(default)] pub read_patient: bool,
    /// Delete the photo after the person has confirmed the values. Off by default: the photo stays with the report.
    #[serde(default)] pub delete_photos: bool,
    /// Let the model suggest the interpretation text of a test (only the test and line names are sent, never a patient).
    #[serde(default)] pub interpretation: bool,
}
fn default_provider() -> String { "openai_compat".into() }
fn default_mode() -> String { "privacy".into() }
impl Default for AiSettings {
    fn default() -> Self { AiSettings { enabled: false, provider: default_provider(), model: String::new(), url: String::new(), mode: default_mode(), read_patient: false, delete_photos: false, interpretation: false } }
}
impl AiSettings {
    pub fn clean(&self) -> Result<AiSettings> {
        let mut c = self.clone();
        c.provider = if PROVIDERS.iter().any(|p| p.0 == c.provider) { c.provider } else { default_provider() };
        c.mode = if c.mode == "full" { "full".into() } else { "privacy".into() };
        c.model = c.model.trim().chars().take(120).collect();
        c.url = c.url.trim().chars().take(300).collect();
        if c.enabled {
            check(!c.model.is_empty(), "Please type the model name your provider gave you")?;
            if c.provider == "openai_compat" { check(c.url.starts_with("http://") || c.url.starts_with("https://"), "The address of the model must start with http:// or https://")?; }
        }
        Ok(c)
    }
}

// ---------- what we ask ----------

/// One result line the model may fill. `n` is the short number the model sees ("L3").
#[derive(Debug, Clone)]
pub struct LineSpec { pub n: usize, pub order_test_id: i64, pub test: String, pub p: Parameter }

/// The lines of this report that are still open and typed in by hand (not calculated, not hidden, not approved).
pub fn lines_for(o: &Order) -> Vec<LineSpec> {
    let mut v = Vec::new();
    for t in o.tests.iter().filter(|t| !t.is_approved()) {
        for p in t.config.parameters.iter().filter(|p| p.is_result_field() && p.formula.is_empty() && !p.hidden) {
            v.push(LineSpec { n: v.len() + 1, order_test_id: t.id, test: t.name.clone(), p: p.clone() });
        }
    }
    v
}

pub fn prompt_for_results(lines: &[LineSpec]) -> String {
    let mut s = String::from("You read laboratory test results from a photo. The photo is a machine printout, a report slip or a handwritten sheet.\n\
Below is the list of result lines of ONE patient, each with a short number. Find each line's value in the photo.\n\
Rules:\n\
- Copy the numbers exactly as written, with the same decimal point. Never round, convert units or guess.\n\
- If a line is not visible or you are not sure, leave it out. A missing value is better than a wrong one.\n\
- For lines with options, answer with one of the listed options.\n\
- Ignore the normal ranges and the H/L marks that are printed. Do not copy a range as a value.\n\
- Do not return any patient name or other personal detail.\n\
Answer with JSON only, in this form: {\"results\":[{\"n\":3,\"value\":\"13.5\"}]}\n\nLines:\n");
    for l in lines {
        let kind = match l.p.field.as_str() { "Numeric" | "Multiple ranges" => "number".to_string(), "Dropdown" if !l.p.options.is_empty() => format!("one of: {}", l.p.options.join(" / ")), _ => "text".to_string() };
        s.push_str(&format!("L{} | {} | {} | unit {} | {}\n", l.n, l.test, l.p.name, if l.p.unit.is_empty() { "-" } else { &l.p.unit }, kind));
    }
    s
}

/// Ask for the general interpretation text of one test. Only the test name and its line names go out: no patient, no values.
pub fn prompt_for_interpretation(test: &str, lines: &[String]) -> String {
    let mut s = format!("You help a pathology laboratory write the standard interpretation note that is printed under a test on the report.\n\
Test: {}\nResult lines: {}\n\
Rules:\n\
- Write 3 to 6 short plain sentences that explain, in general, what a high or a low result of this test can mean.\n\
- Use simple words a patient can follow. No diagnosis, no treatment, no drug names or doses.\n\
- End with one sentence saying the result must be read together with the doctor's examination.\n\
- Plain text only. You may start a line with \"- \" for a bullet point. No markdown symbols such as ** or #.\n", test.trim(), if lines.is_empty() { "-".to_string() } else { lines.join(", ") });
    s.truncate(1500);
    s
}

pub fn prompt_for_patient() -> String {
    "You read a patient's details from a photo of a registration slip, a prescription or a handwritten note.\n\
Return only what is clearly written. Leave out anything you are not sure about. Do not guess.\n\
Answer with JSON only, in this form: {\"patient\":{\"first_name\":\"\",\"last_name\":\"\",\"age\":\"\",\"age_unit\":\"Years\",\"gender\":\"Male\",\"phone\":\"\",\"referral\":\"\"}}\n\
age_unit is Years, Months or Days. gender is Male, Female or Other. Do not read any government ID number.".into()
}

/// For the registration photo: every result line of every test the lab offers, so the AI can also say which tests are on the
/// paper and what the values are. `order_test_id` holds the TEST's id here (there is no order yet).
pub fn catalogue_lines(tests: &[crate::model::TestDef]) -> Vec<LineSpec> {
    let mut v = Vec::new();
    for t in tests.iter().filter(|t| !t.disabled) {
        for p in t.config.parameters.iter().filter(|p| p.is_result_field() && p.formula.is_empty() && !p.hidden) {
            v.push(LineSpec { n: v.len() + 1, order_test_id: t.id, test: t.name.clone(), p: p.clone() });
        }
    }
    v
}

/// One question for the registration photo: the patient's details AND any test results that are written on the paper.
pub fn prompt_for_registration(lines: &[LineSpec]) -> String {
    let mut s = String::from("You read a patient's details, and any laboratory results, from a photo of a registration slip, a prescription, a report or a handwritten sheet.\n\
Return only what is clearly written. Leave out anything you are not sure about. Do not guess.\n\
Answer with JSON only, in this form: {\"patient\":{\"first_name\":\"\",\"last_name\":\"\",\"age\":\"\",\"age_unit\":\"Years\",\"gender\":\"Male\",\"phone\":\"\",\"referral\":\"\"},\"results\":[{\"n\":3,\"value\":\"13.5\"}]}\n\
age_unit is Years, Months or Days. gender is Male, Female or Other. Do not read any government ID number.\n\
\"results\" is only for values that are written on the paper. Below is the list of result lines the lab can report, each with a short number. Copy a value exactly as written, with the same decimal point. Never round, convert units or guess. Ignore printed normal ranges and H/L marks. For lines with options answer with one of the listed options. If the paper has no results, leave \"results\" empty.\n\nLines:\n");
    for l in lines {
        let kind = match l.p.field.as_str() { "Numeric" | "Multiple ranges" => "number".to_string(), "Dropdown" if !l.p.options.is_empty() => format!("one of: {}", l.p.options.join(" / ")), _ => "text".to_string() };
        s.push_str(&format!("L{} | {} | {} | unit {} | {}\n", l.n, l.test, l.p.name, if l.p.unit.is_empty() { "-" } else { &l.p.unit }, kind));
    }
    s
}

/// The answer to `prompt_for_registration`: the patient (if any) and the proposed values (each tied to a TEST id).
pub fn parse_registration(reply: &str, lines: &[LineSpec]) -> (Option<PatientGuess>, Vec<Proposed>) {
    (parse_patient(reply), parse_results(reply, lines))
}

// ---------- what comes back ----------

#[derive(Debug, Clone, PartialEq)]
pub struct Proposed { pub order_test_id: i64, pub param_id: String, pub test: String, pub name: String, pub unit: String, pub value: String, pub note: String }

/// The first JSON object in a model's answer (models like to wrap it in words or a code fence).
pub fn extract_json(text: &str) -> Option<Value> {
    let a = text.find('{')?;
    let b = text.rfind('}')?;
    if b <= a { return None; }
    serde_json::from_str(&text[a..=b]).ok()
}

fn clean_value(v: &Value) -> String {
    let t = match v { Value::String(s) => s.clone(), Value::Number(n) => n.to_string(), _ => String::new() };
    t.trim().chars().take(200).collect()
}

/// Turn the model's answer into proposed values. Unknown line numbers are dropped, a line is taken once, and
/// anything odd is kept but carries a note so the person looks at it first.
pub fn parse_results(reply: &str, lines: &[LineSpec]) -> Vec<Proposed> {
    let Some(j) = extract_json(reply) else { return vec![] };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for r in j["results"].as_array().cloned().unwrap_or_default() {
        let n = match &r["n"] { Value::Number(n) => n.as_u64().unwrap_or(0) as usize, Value::String(s) => s.trim_start_matches(['L', 'l']).parse().unwrap_or(0), _ => 0 };
        let Some(l) = lines.iter().find(|l| l.n == n) else { continue };
        if !seen.insert(n) { continue; }
        let mut value = clean_value(&r["value"]);
        if value.is_empty() { continue; }
        let mut note = String::new();
        let p = &l.p;
        if p.is_numeric() {
            let num = value.replace(',', "");
            match num.trim_start_matches(['<', '>']).parse::<f64>() {
                Ok(x) => {
                    value = num;
                    if let (Some(hi), true) = (p.high, x > 0.0) { if x > hi * 3.0 { note = "Far above the normal range. Check the photo.".into(); } }
                    if let (Some(lo), true) = (p.low, x > 0.0) { if lo > 0.0 && x < lo / 3.0 { note = "Far below the normal range. Check the photo.".into(); } }
                    if x < 0.0 { note = "Negative value. Check the photo.".into(); }
                }
                Err(_) => note = "This is not a number. Check the photo.".into(),
            }
        } else if p.field == "Dropdown" && !p.options.is_empty() {
            match p.options.iter().find(|o| o.trim().eq_ignore_ascii_case(value.trim())) {
                Some(o) => value = o.clone(),
                None => note = "Not one of the listed options. Check the photo.".into(),
            }
        }
        out.push(Proposed { order_test_id: l.order_test_id, param_id: p.id.clone(), test: l.test.clone(), name: p.name.clone(), unit: p.unit.clone(), value, note });
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PatientGuess { pub first_name: String, pub last_name: String, pub age: String, pub age_unit: String, pub gender: String, pub phone: String, pub referral: String }

pub fn parse_patient(reply: &str) -> Option<PatientGuess> {
    let j = extract_json(reply)?;
    let p = j.get("patient")?;
    let g = |k: &str| clean_value(&p[k]);
    let gender = match g("gender").to_lowercase().as_str() { "male" | "m" => "Male", "female" | "f" => "Female", "other" | "o" => "Other", _ => "" }.to_string();
    let age_unit = match g("age_unit").to_lowercase().as_str() { "months" | "month" => "Months", "days" | "day" => "Days", "years" | "year" | "" => "Years", _ => "Years" }.to_string();
    let phone: String = g("phone").chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
    let age: String = g("age").chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    let guess = PatientGuess { first_name: g("first_name"), last_name: g("last_name"), age, age_unit, gender, phone, referral: g("referral") };
    if guess.first_name.is_empty() && guess.last_name.is_empty() && guess.age.is_empty() && guess.phone.is_empty() { None } else { Some(guess) }
}

// ---------- what each provider wants ----------

#[derive(Debug, Clone, PartialEq)]
pub struct Request { pub url: String, pub headers: Vec<(String, String)>, pub body: String }

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The request for one photo (JPEG) and one question. `key` is the lab's own API key (empty for a local model without one).
pub fn build_request(s: &AiSettings, key: &str, prompt: &str, jpeg: Option<&[u8]>) -> Result<Request> {
    let s = s.clean()?;
    check(s.enabled, "AI is switched off in Settings")?;
    let b64 = jpeg.map(base64);
    let json_h = ("Content-Type".to_string(), "application/json".to_string());
    match s.provider.as_str() {
        "claude" => {
            check(!key.is_empty(), "Please enter the API key in Settings")?;
            let mut parts = vec![];
            if let Some(b) = &b64 { parts.push(json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": b } })); }
            parts.push(json!({ "type": "text", "text": prompt }));
            let body = json!({ "model": s.model, "max_tokens": 2000, "temperature": 0, "messages": [{ "role": "user", "content": parts }] });
            Ok(Request { url: "https://api.anthropic.com/v1/messages".into(), headers: vec![json_h, ("x-api-key".into(), key.into()), ("anthropic-version".into(), "2023-06-01".into())], body: body.to_string() })
        }
        "gemini" => {
            check(!key.is_empty(), "Please enter the API key in Settings")?;
            let mut parts = vec![json!({ "text": prompt })];
            if let Some(b) = &b64 { parts.push(json!({ "inline_data": { "mime_type": "image/jpeg", "data": b } })); }
            let body = json!({ "contents": [{ "parts": parts }], "generationConfig": { "temperature": 0 } });
            Ok(Request { url: format!("https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent", s.model), headers: vec![json_h, ("x-goog-api-key".into(), key.into())], body: body.to_string() })
        }
        p => {
            let (base, need_key) = if p == "openai" { ("https://api.openai.com/v1".to_string(), true) } else { (s.url.trim_end_matches('/').to_string(), false) };
            if need_key { check(!key.is_empty(), "Please enter the API key in Settings")?; }
            let url = if base.ends_with("/chat/completions") { base } else { format!("{base}/chat/completions") };
            let mut parts = vec![json!({ "type": "text", "text": prompt })];
            if let Some(b) = &b64 { parts.push(json!({ "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{b}") } })); }
            let body = json!({ "model": s.model, "temperature": 0, "messages": [{ "role": "user", "content": parts }] });
            let mut headers = vec![json_h];
            if !key.is_empty() { headers.push(("Authorization".into(), format!("Bearer {key}"))); }
            Ok(Request { url, headers, body: body.to_string() })
        }
    }
}

/// The model's text out of a provider's answer, or the provider's own error message.
pub fn reply_text(provider: &str, body: &str) -> Result<String> {
    let j: Value = serde_json::from_str(body).map_err(|_| Error::Rule("The AI service sent an answer LabDesk could not read.".into()))?;
    if let Some(m) = j["error"]["message"].as_str().or_else(|| j["error"].as_str()) {
        return Err(Error::Rule(format!("The AI service said: {}", m.chars().take(200).collect::<String>())));
    }
    let text = match provider {
        "claude" => j["content"].as_array().map(|a| a.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")),
        "gemini" => j["candidates"][0]["content"]["parts"].as_array().map(|a| a.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")),
        _ => j["choices"][0]["message"]["content"].as_str().map(|s| s.to_string()),
    };
    text.filter(|t| !t.trim().is_empty()).ok_or_else(|| Error::Rule("The AI service did not send any text back.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Parameter;
    fn line(n: usize, id: &str, name: &str, field: &str, low: Option<f64>, high: Option<f64>, options: &[&str]) -> LineSpec {
        LineSpec { n, order_test_id: 7, test: "CBC".into(), p: Parameter { id: id.into(), name: name.into(), field: field.into(), low, high, options: options.iter().map(|s| s.to_string()).collect(), ..Default::default() } }
    }
    #[test]
    fn interpretation_prompt_has_no_patient_data() {
        let p = prompt_for_interpretation("Thyroid Stimulating Hormone", &["TSH".into()]);
        assert!(p.contains("Thyroid Stimulating Hormone") && p.contains("TSH") && p.contains("doctor"));
        assert!(p.len() <= 1500);
    }
    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), ""); assert_eq!(base64(b"f"), "Zg=="); assert_eq!(base64(b"fo"), "Zm8="); assert_eq!(base64(b"foo"), "Zm9v"); assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
    #[test]
    fn answers_are_checked_and_odd_ones_are_marked() {
        let lines = vec![line(1, "hb", "Hb", "Numeric", Some(12.0), Some(16.0), &[]), line(2, "col", "Colour", "Dropdown", None, None, &["Yellow", "Pale yellow"]), line(3, "x", "X", "Numeric", Some(1.0), Some(2.0), &[])];
        let reply = "Here you go:\n```json\n{\"results\":[{\"n\":1,\"value\":\"13.5\"},{\"n\":\"L2\",\"value\":\"yellow\"},{\"n\":3,\"value\":\"abc\"},{\"n\":9,\"value\":\"5\"},{\"n\":1,\"value\":\"99\"}]}\n```";
        let p = parse_results(reply, &lines);
        assert_eq!(p.len(), 3, "unknown line dropped, repeat dropped");
        assert_eq!((p[0].value.as_str(), p[0].note.as_str()), ("13.5", ""));
        assert_eq!(p[1].value, "Yellow");
        assert!(p[2].note.contains("not a number"));
        let far = parse_results("{\"results\":[{\"n\":1,\"value\":\"135\"}]}", &lines);
        assert!(far[0].note.contains("Far above"), "5.6 versus 56 style slips are flagged");
        assert!(parse_results("no json here", &lines).is_empty());
    }
    #[test]
    fn patient_details_are_cleaned() {
        let g = parse_patient("{\"patient\":{\"first_name\":\"Ali\",\"last_name\":\"Khan\",\"age\":\"34 yrs\",\"age_unit\":\"years\",\"gender\":\"male\",\"phone\":\"+91 78894-30207\"}}").unwrap();
        assert_eq!((g.first_name.as_str(), g.age.as_str(), g.age_unit.as_str(), g.gender.as_str(), g.phone.as_str()), ("Ali", "34", "Years", "Male", "+917889430207"));
        assert!(parse_patient("{\"patient\":{}}").is_none());
    }
    #[test]
    fn requests_have_each_providers_shape_and_keys_stay_in_headers() {
        let mut s = AiSettings { enabled: true, model: "m1".into(), ..Default::default() };
        assert!(build_request(&s, "", "q", Some(b"x")).is_err(), "local needs an address");
        s.url = "http://192.168.1.20:11434/v1/".into();
        let r = build_request(&s, "", "q", Some(b"x")).unwrap();
        assert_eq!(r.url, "http://192.168.1.20:11434/v1/chat/completions");
        assert!(!r.headers.iter().any(|h| h.0 == "Authorization"));
        assert!(r.body.contains("data:image/jpeg;base64,eA=="));
        s.provider = "claude".into();
        assert!(build_request(&s, "", "q", Some(b"x")).is_err(), "cloud needs a key");
        let r = build_request(&s, "sk-1", "q", Some(b"x")).unwrap();
        assert!(r.url.starts_with("https://api.anthropic.com/") && r.headers.iter().any(|h| h.0 == "x-api-key" && h.1 == "sk-1") && !r.body.contains("sk-1"));
        s.provider = "gemini".into();
        let r = build_request(&s, "g-1", "q", Some(b"x")).unwrap();
        assert!(r.url.ends_with("/models/m1:generateContent") && !r.url.contains("g-1"));
        s.provider = "openai".into();
        assert!(build_request(&s, "o-1", "q", Some(b"x")).unwrap().headers.iter().any(|h| h.1 == "Bearer o-1"));
        s.enabled = false;
        assert!(build_request(&s, "o-1", "q", Some(b"x")).is_err(), "off means off");
        s.enabled = true;
        let r = build_request(&s, "o-1", "q", None).unwrap();
        assert!(!r.body.contains("image_url"), "a text-only request carries no image");
    }
    #[test]
    fn replies_are_read_per_provider() {
        assert_eq!(reply_text("claude", "{\"content\":[{\"type\":\"text\",\"text\":\"hi\"}]}").unwrap(), "hi");
        assert_eq!(reply_text("gemini", "{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"yo\"}]}}]}").unwrap(), "yo");
        assert_eq!(reply_text("openai", "{\"choices\":[{\"message\":{\"content\":\"ok\"}}]}").unwrap(), "ok");
        assert!(reply_text("openai", "{\"error\":{\"message\":\"bad key\"}}").unwrap_err().to_string().contains("bad key"));
    }
    #[test]
    fn only_clouds_are_tagged_as_privacy_risk() {
        assert!(!privacy_risk("openai_compat") && privacy_risk("claude") && privacy_risk("gemini") && privacy_risk("openai"));
    }
}
