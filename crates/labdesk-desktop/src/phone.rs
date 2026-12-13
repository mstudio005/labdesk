// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Syed Mutaib

//! Photos from a phone on the same Wi-Fi.
//!
//! LabDesk shows a QR code. The phone opens the page behind it, takes a photo with its own camera app and sends it here.
//! Rules that keep it safe:
//! * it only runs while the photo window is open, and a code expires after fifteen minutes;
//! * the address holds a 128-bit random code; without it the server answers "not found";
//! * only computers on the lab's own network (private addresses) are answered;
//! * it takes JPEG photos only, up to 8 MB, a few at a time, and never shows or sends anything out;
//! * the page loads nothing from the internet.
//! The connection is plain HTTP on the lab's Wi-Fi (a phone camera page cannot use the camera over HTTP, so the page asks
//! the phone's camera app for the photo instead). Do not use this on a public Wi-Fi.
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const FIRST_PORT: u16 = 47670;
pub const PORT_COUNT: u16 = 10;
const LIFETIME: Duration = Duration::from_secs(15 * 60);
const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_WAITING: usize = 12;

struct Session { token: String, expires: Instant }
pub struct Phone { session: Mutex<Option<Session>>, inbox: Mutex<Vec<Vec<u8>>>, reports: Mutex<Vec<Vec<u8>>>, port: Mutex<Option<u16>> }

impl Phone {
    pub fn new() -> Phone { Phone { session: Mutex::new(None), inbox: Mutex::new(Vec::new()), reports: Mutex::new(Vec::new()), port: Mutex::new(None) } }
    pub fn open(&self) -> String {
        let mut raw = [0u8; 16];
        getrandom::fill(&mut raw).expect("the system has random numbers");
        let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        *self.session.lock().expect("phone lock") = Some(Session { token: token.clone(), expires: Instant::now() + LIFETIME });
        self.inbox.lock().expect("phone lock").clear(); self.reports.lock().expect("phone lock").clear();
        token
    }
    pub fn close(&self) { *self.session.lock().expect("phone lock") = None; self.inbox.lock().expect("phone lock").clear(); self.reports.lock().expect("phone lock").clear(); }
    pub fn is_open(&self) -> bool { matches!(&*self.session.lock().expect("phone lock"), Some(s) if s.expires > Instant::now()) }
    fn valid(&self, token: &str) -> bool {
        let g = self.session.lock().expect("phone lock");
        match &*g { Some(s) if s.expires > Instant::now() && s.token.len() == token.len() => s.token.bytes().zip(token.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0, _ => false }
    }
    /// The photos that arrived since the last call.
    pub fn take(&self) -> Vec<Vec<u8>> { std::mem::take(&mut *self.inbox.lock().expect("phone lock")) }
    /// Photos of printed reports (to read their QR code) that arrived since the last call.
    pub fn take_reports(&self) -> Vec<Vec<u8>> { std::mem::take(&mut *self.reports.lock().expect("phone lock")) }
}
impl Default for Phone { fn default() -> Self { Phone::new() } }

pub fn global() -> &'static Phone { static P: OnceLock<Phone> = OnceLock::new(); P.get_or_init(Phone::new) }

pub struct Reply { pub status: u16, pub content_type: &'static str, pub body: Vec<u8> }
fn text(status: u16, body: &str) -> Reply { Reply { status, content_type: "text/plain; charset=utf-8", body: body.as_bytes().to_vec() } }

/// This computer's address on the lab network, as far as it can be told without sending anything.
pub fn lan_ip() -> Option<IpAddr> {
    for probe in ["192.168.1.1:80", "192.168.0.1:80", "10.0.0.1:80", "172.16.0.1:80"] {
        if let Ok(s) = UdpSocket::bind("0.0.0.0:0") {
            if s.connect(probe).is_ok() { if let Ok(a) = s.local_addr() { if !a.ip().is_loopback() && !a.ip().is_unspecified() { return Some(a.ip()); } } }
        }
    }
    None
}

pub fn private_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

const PAGE: &str = r##"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>LabDesk photo</title><style>
body{font-family:system-ui,sans-serif;margin:0;padding:22px;background:#faf9f5;color:#14130f}
h1{font-size:20px;margin:0 0 6px}p{color:#5f5b52;line-height:1.45}
label.b{display:block;text-align:center;padding:18px;margin:14px 0;background:#14130f;color:#fff;font-weight:700;letter-spacing:1px;border-radius:2px}
label.o{background:#fff;color:#14130f;border:1px solid #14130f}
input{display:none}#st{font-weight:700;margin-top:12px}#th{max-width:100%;margin-top:10px;border:1px solid #ddd}
</style></head><body><h1>LabDesk: send a photo</h1>
<p>Hold the phone straight above the paper. Make sure all the numbers can be read, then take the photo.</p>
<label class="b" for="cam">TAKE A PHOTO</label><input id="cam" type="file" accept="image/*" capture="environment">
<label class="b o" for="gal">CHOOSE FROM GALLERY</label><input id="gal" type="file" accept="image/*">
<div id="st"></div><img id="th" alt="">
<script>
var sent=0,st=document.getElementById('st'),th=document.getElementById('th');
function go(f){if(!f)return;st.textContent='Sending...';
var u=URL.createObjectURL(f),im=new Image();
im.onload=function(){var m=2000,s=Math.min(1,m/Math.max(im.width,im.height)),c=document.createElement('canvas');
c.width=Math.round(im.width*s);c.height=Math.round(im.height*s);c.getContext('2d').drawImage(im,0,0,c.width,c.height);
c.toBlob(function(b){fetch(location.pathname.replace(/\/$/,'')+'/up',{method:'POST',headers:{'Content-Type':'image/jpeg'},body:b})
.then(function(r){if(!r.ok)throw 0;sent++;st.textContent='Sent ('+sent+'). You can take another photo, or go back to the computer.';th.src=URL.createObjectURL(b);})
.catch(function(){st.textContent='Could not send. Check that the phone is on the lab Wi-Fi and try again.';});},'image/jpeg',0.88);};
im.onerror=function(){st.textContent='This photo could not be read. Try again.';};im.src=u;}
document.getElementById('cam').onchange=function(e){go(e.target.files[0]);e.target.value='';};
document.getElementById('gal').onchange=function(e){go(e.target.files[0]);e.target.value='';};
</script></body></html>"##;

/// The same page, set up for checking a printed report: the photo goes to the report check, not to a result sheet.
fn scan_page() -> String {
    PAGE.replace("/up'", "/rp'")
        .replace("<title>LabDesk photo</title>", "<title>LabDesk report check</title>")
        .replace("<h1>LabDesk: send a photo</h1>", "<h1>LabDesk: check a report</h1>")
        .replace("<p>Hold the phone straight above the paper. Make sure all the numbers can be read, then take the photo.</p>", "<p>Take a photo of the printed report so that the square QR code is sharp and fully in the picture. Or choose a picture or screenshot of the report from the gallery. LabDesk reads the code and shows the patient and the report on the computer.</p>")
        .replace("Sent ('+sent+'). You can take another photo, or go back to the computer.", "Sent ('+sent+'). Look at the computer screen. You can check another report.")
}

const GONE: &str = "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><body style='font-family:system-ui;padding:22px'><h2>This link has finished</h2><p>Scan the QR code on the LabDesk screen again.</p>";

/// Decide the answer. Pure (no network) so it is tested directly.
pub fn handle(p: &Phone, peer: IpAddr, method: &str, target: &str, content_type: &str, body: &[u8]) -> Reply {
    if !private_peer(peer) { return text(403, "Not allowed"); }
    let path = target.split('?').next().unwrap_or("");
    let Some(rest) = path.strip_prefix("/p/") else { return text(404, "Not found") };
    let (token, tail) = rest.split_once('/').unwrap_or((rest, ""));
    if !p.valid(token) {
        return if method == "GET" && tail.is_empty() { Reply { status: 404, content_type: "text/html; charset=utf-8", body: GONE.as_bytes().to_vec() } } else { text(404, "Not found") };
    }
    match (method, tail) {
        ("GET", "") => Reply { status: 200, content_type: "text/html; charset=utf-8", body: PAGE.as_bytes().to_vec() },
        ("GET", "scan") => Reply { status: 200, content_type: "text/html; charset=utf-8", body: scan_page().into_bytes() },
        ("POST", "rp") => {
            if !content_type.starts_with("image/jpeg") { return text(415, "JPEG only"); }
            if body.len() < 1000 || body.len() > MAX_BODY || !body.starts_with(&[0xFF, 0xD8]) { return text(400, "Not a usable photo"); }
            let mut inbox = p.reports.lock().expect("phone lock");
            if inbox.len() >= MAX_WAITING { return text(429, "Too many photos waiting on the computer"); }
            inbox.push(body.to_vec());
            text(200, "ok")
        }
        ("POST", "up") => {
            if !content_type.starts_with("image/jpeg") { return text(415, "JPEG only"); }
            if body.len() < 1000 || body.len() > MAX_BODY || !body.starts_with(&[0xFF, 0xD8]) { return text(400, "Not a usable photo"); }
            let mut inbox = p.inbox.lock().expect("phone lock");
            if inbox.len() >= MAX_WAITING { return text(429, "Too many photos waiting on the computer"); }
            inbox.push(body.to_vec());
            text(200, "ok")
        }
        _ => text(404, "Not found"),
    }
}

fn write_reply(s: &mut TcpStream, r: &Reply) {
    let reason = match r.status { 200 => "OK", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", 408 => "Request Timeout", 413 => "Payload Too Large", 415 => "Unsupported Media Type", 429 => "Too Many Requests", _ => "Error" };
    let csp = if r.content_type.starts_with("text/html") { "Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src blob: data:; connect-src 'self'\r\n" } else { "" };
    let head = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n{}Connection: close\r\n\r\n", r.status, reason, r.content_type, r.body.len(), csp);
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(&r.body);
}

fn serve_one(mut s: TcpStream, p: &Phone) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(20)));
    let Ok(peer) = s.peer_addr() else { return };
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16384];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4; }
        match s.read(&mut chunk) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&chunk[..n]) }
        if buf.len() > 16384 { return write_reply(&mut s, &text(400, "Request too large")); }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
    let header = |n: &str| lines.clone().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(n)).map(|(_, v)| v.trim().to_string()));
    let len: usize = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if len > MAX_BODY { return write_reply(&mut s, &text(413, "Too large")); }
    let ctype = header("content-type").unwrap_or_default();
    let mut body = buf[head_end..].to_vec();
    while body.len() < len {
        match s.read(&mut chunk) { Ok(0) | Err(_) => return write_reply(&mut s, &text(408, "Timed out")), Ok(n) => body.extend_from_slice(&chunk[..n]) }
        if body.len() > MAX_BODY { return write_reply(&mut s, &text(413, "Too large")); }
    }
    body.truncate(len);
    write_reply(&mut s, &handle(p, peer.ip(), &method, &target, &ctype, &body));
}

/// Start listening (once) and open a new session. Returns the address for the QR code, or an explanation.
pub fn start_session() -> Result<String, String> {
    let ph = global();
    {
        let mut port = ph.port.lock().expect("phone lock");
        if port.is_none() {
            let mut bound = None;
            for pt in FIRST_PORT..FIRST_PORT + PORT_COUNT {
                if let Ok(l) = TcpListener::bind(("0.0.0.0", pt)) { bound = Some((pt, l)); break; }
            }
            let Some((pt, l)) = bound else { return Err("LabDesk could not open a door for the phone. Close other copies of LabDesk and try again.".into()) };
            static BUSY: AtomicUsize = AtomicUsize::new(0);
            std::thread::Builder::new().name("labdesk-phone".into()).spawn(move || {
                for conn in l.incoming().flatten() {
                    if BUSY.load(Ordering::Relaxed) >= 6 { continue; }
                    BUSY.fetch_add(1, Ordering::Relaxed);
                    let _ = std::thread::Builder::new().name("labdesk-phone-conn".into()).spawn(move || { serve_one(conn, global()); BUSY.fetch_sub(1, Ordering::Relaxed); });
                }
            }).map_err(|_| "LabDesk could not start the phone door.".to_string())?;
            *port = Some(pt);
        }
    }
    let ip = lan_ip().ok_or_else(|| "This computer does not seem to be on a Wi-Fi or cable network, so a phone cannot reach it.".to_string())?;
    let port = ph.port.lock().expect("phone lock").expect("bound above");
    let token = ph.open();
    Ok(format!("http://{ip}:{port}/p/{token}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    const LAN: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 40));
    const WEB: IpAddr = IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8));
    fn photo() -> Vec<u8> { let mut v = vec![0xFF, 0xD8, 0xFF]; v.extend(std::iter::repeat(1u8).take(2000)); v }

    #[test]
    fn the_page_and_uploads_need_the_right_code_and_a_lab_network_address() {
        let p = Phone::new();
        let t = p.open();
        assert_eq!(handle(&p, LAN, "GET", &format!("/p/{t}"), "", &[]).status, 200);
        assert_eq!(handle(&p, LAN, "GET", "/p/wrong", "", &[]).status, 404);
        assert_eq!(handle(&p, LAN, "POST", "/p/wrong/up", "image/jpeg", &photo()).status, 404);
        assert_eq!(handle(&p, WEB, "GET", &format!("/p/{t}"), "", &[]).status, 403, "the internet is refused even with the code");
        assert_eq!(handle(&p, LAN, "GET", "/", "", &[]).status, 404);
        assert!(p.take().is_empty());
        assert_eq!(handle(&p, LAN, "POST", &format!("/p/{t}/up"), "image/jpeg", &photo()).status, 200);
        assert_eq!(p.take().len(), 1);
        assert!(p.take().is_empty(), "each photo is handed over once");
    }
    #[test]
    fn only_real_jpegs_of_sane_size_are_accepted() {
        let p = Phone::new();
        let t = p.open();
        let up = |ct: &str, b: &[u8]| handle(&p, LAN, "POST", &format!("/p/{t}/up"), ct, b).status;
        assert_eq!(up("text/html", &photo()), 415);
        assert_eq!(up("image/jpeg", b"<html>nope</html>"), 400);
        assert_eq!(up("image/jpeg", &vec![0xFF; 10]), 400);
        let mut big = photo(); big.resize(MAX_BODY + 1, 0);
        assert_eq!(up("image/jpeg", &big), 400);
        for _ in 0..MAX_WAITING { assert_eq!(up("image/jpeg", &photo()), 200); }
        assert_eq!(up("image/jpeg", &photo()), 429);
    }
    #[test]
    fn closing_ends_the_link_and_a_new_code_replaces_the_old() {
        let p = Phone::new();
        let a = p.open();
        let b = p.open();
        assert_eq!(handle(&p, LAN, "GET", &format!("/p/{a}"), "", &[]).status, 404);
        assert_eq!(handle(&p, LAN, "GET", &format!("/p/{b}"), "", &[]).status, 200);
        p.close();
        assert!(!p.is_open());
        assert_eq!(handle(&p, LAN, "GET", &format!("/p/{b}"), "", &[]).status, 404);
    }
    #[test]
    fn private_ranges() {
        assert!(private_peer(LAN) && private_peer("10.1.2.3".parse().unwrap()) && private_peer("172.20.0.1".parse().unwrap()) && private_peer("::1".parse().unwrap()));
        assert!(!private_peer(WEB) && !private_peer("172.32.0.1".parse().unwrap()));
    }
    #[test]
    fn a_real_upload_over_the_network_arrives() {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let p = std::sync::Arc::new(Phone::new());
        let t = p.open();
        let p2 = p.clone();
        let h = std::thread::spawn(move || { let (s, _) = l.accept().unwrap(); serve_one(s, &p2); });
        let data = photo();
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(c, "POST /p/{t}/up HTTP/1.1\r\nHost: x\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", data.len()).unwrap();
        c.write_all(&data).unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        h.join().unwrap();
        assert!(out.starts_with("HTTP/1.1 200 OK"), "{out}");
        assert_eq!(p.take()[0], data);
    }
}
