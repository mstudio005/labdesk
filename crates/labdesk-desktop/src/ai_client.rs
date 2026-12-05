// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! The part of the AI feature that touches the outside: keeping the API key, getting a photo ready, and sending the request.
//! Only a person pressing READ WITH AI makes LabDesk send anything, and only the photo and the list of result lines are in it.
use labdesk_core::ai::Request;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn key_file(data: &Path) -> PathBuf { data.join("ai-key.dat") }

#[cfg(windows)]
fn powershell(script: &str, input: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().ok()?;
    c.stdin.take()?.write_all(input.as_bytes()).ok()?;
    let out = c.wait_with_output().ok()?;
    if out.status.success() { Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty()) } else { None }
}

/// Keep the API key on this computer, in its own file (never in the lab database, never in a backup).
/// On Windows it is protected so that only this Windows user on this computer can read it back.
pub fn save_key(data: &Path, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() { let _ = std::fs::remove_file(key_file(data)); return Ok(()); }
    #[cfg(windows)]
    let stored = format!("dpapi:{}", powershell("[Console]::In.ReadToEnd().Trim() | ConvertTo-SecureString -AsPlainText -Force | ConvertFrom-SecureString", key)
        .ok_or("Windows could not protect the key. It was not saved.")?);
    #[cfg(not(windows))]
    let stored = format!("plain:{key}");
    std::fs::write(key_file(data), stored).map_err(|_| "The key could not be saved on this computer.".to_string())
}
pub fn load_key(data: &Path) -> String {
    let Ok(t) = std::fs::read_to_string(key_file(data)) else { return String::new() };
    let t = t.trim();
    if let Some(p) = t.strip_prefix("plain:") { return p.to_string(); }
    #[cfg(windows)]
    if let Some(h) = t.strip_prefix("dpapi:") {
        return powershell("$s = [Console]::In.ReadToEnd().Trim() | ConvertTo-SecureString; [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($s))", h).unwrap_or_default();
    }
    String::new()
}
pub fn has_key(data: &Path) -> bool { key_file(data).exists() }

/// Hide the chosen parts of the photo (fractions of width and height: x, y, w, h), shrink it and save it as a plain JPEG
/// (which also removes the phone's hidden information such as place and time).
pub fn prepare_jpeg(jpeg: &[u8], hide: &[(f32, f32, f32, f32)], max_side: u32) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(jpeg).map_err(|_| "This photo could not be read.".to_string())?;
    let mut rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    for &(x, y, bw, bh) in hide {
        let (x0, y0) = ((x.clamp(0.0, 1.0) * w as f32) as u32, (y.clamp(0.0, 1.0) * h as f32) as u32);
        let (x1, y1) = (((x + bw).clamp(0.0, 1.0) * w as f32).ceil() as u32, ((y + bh).clamp(0.0, 1.0) * h as f32).ceil() as u32);
        for py in y0..y1.min(h) { for px in x0..x1.min(w) { rgb.put_pixel(px, py, image::Rgb([0, 0, 0])); } }
    }
    let rgb = if w.max(h) > max_side { let s = max_side as f32 / w.max(h) as f32; image::imageops::resize(&rgb, ((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1), image::imageops::FilterType::Triangle) } else { rgb };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut Cursor::new(&mut out), 88).encode_image(&rgb).map_err(|_| "The photo could not be prepared.".to_string())?;
    Ok(out)
}

fn cfg_quote(s: &str) -> String { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace(['\r', '\n'], "")) }

/// Send the request with curl (it comes with Windows 10 and 11). The key and the photo go through a temporary file and
/// standard input, never on the command line where other programs could see them.
pub fn send(data: &Path, req: &Request, allow_plain_http: bool) -> Result<String, String> {
    let dir = data.join("ai-tmp");
    std::fs::create_dir_all(&dir).map_err(|_| "LabDesk could not prepare the request.".to_string())?;
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).map_err(|_| "No random numbers".to_string())?;
    let body = dir.join(format!("req-{}.json", raw.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    std::fs::write(&body, &req.body).map_err(|_| "LabDesk could not prepare the request.".to_string())?;
    let mut cfg = format!("url = {}\nrequest = \"POST\"\ndata-binary = {}\nmax-time = 180\nconnect-timeout = 20\nsilent\nshow-error\nwrite-out = \"\\n%{{http_code}}\"\n", cfg_quote(&req.url), cfg_quote(&format!("@{}", body.display())));
    if !allow_plain_http { cfg.push_str("proto = \"=https\"\n"); }
    for (k, v) in &req.headers { cfg.push_str(&format!("header = {}\n", cfg_quote(&format!("{k}: {v}")))); }
    let mut c = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    c.args(["-K", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    let result = (|| {
        let mut child = c.spawn().map_err(|_| "LabDesk cannot reach the internet from here (curl is missing).".to_string())?;
        child.stdin.take().ok_or("curl")?.write_all(cfg.as_bytes()).map_err(|_| "curl".to_string())?;
        let out = child.wait_with_output().map_err(|_| "The request did not finish.".to_string())?;
        if !out.status.success() { return Err(format!("Could not reach the AI service. Check the internet connection and the address. ({})", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("").chars().take(120).collect::<String>())); }
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let (body, code) = text.rsplit_once('\n').unwrap_or((&text, ""));
        let code: u32 = code.trim().parse().unwrap_or(0);
        if (200..300).contains(&code) { Ok(body.to_string()) } else if body.trim_start().starts_with('{') { Ok(body.to_string()) } else { Err(format!("The AI service answered with error {code}.")) }
    })();
    let _ = std::fs::remove_file(&body);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample_jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(400, 200, image::Rgb([200, 200, 200]));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut Cursor::new(&mut out), 90).encode_image(&img).unwrap();
        out
    }
    #[test]
    fn hidden_areas_are_black_and_big_photos_shrink() {
        let out = prepare_jpeg(&sample_jpeg(), &[(0.0, 0.0, 0.5, 0.5)], 200).unwrap();
        let img = image::load_from_memory(&out).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (200, 100));
        assert!(img.get_pixel(20, 20)[0] < 30, "hidden area is black");
        assert!(img.get_pixel(150, 80)[0] > 150, "the rest is untouched");
    }
    #[test]
    fn the_key_is_kept_in_its_own_file_and_can_be_removed() {
        let d = tempfile::tempdir().unwrap();
        assert!(!has_key(d.path()));
        save_key(d.path(), "  sk-test  ").unwrap();
        assert!(has_key(d.path()));
        #[cfg(not(windows))]
        assert_eq!(load_key(d.path()), "sk-test");
        save_key(d.path(), "").unwrap();
        assert!(!has_key(d.path()) && load_key(d.path()).is_empty());
    }
    #[test]
    fn quoting_keeps_a_value_on_one_line() { assert_eq!(cfg_quote("a\"b\\c\nd"), "\"a\\\"b\\\\cd\""); }
}
