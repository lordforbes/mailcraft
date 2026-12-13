use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use super::*;

/// A one-request linker on this computer: answers `status` and `body`, and keeps what it was
/// sent (the request line, headers and body).
fn serve(status: u16, body: &str) -> (Linker, Arc<Mutex<String>>) {
    let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    let seen = Arc::new(Mutex::new(String::new()));
    let (keep, body) = (seen.clone(), body.to_string());
    std::thread::spawn(move || {
        let Ok((s, _)) = l.accept() else { return };
        let mut r = BufReader::new(s.try_clone().unwrap());
        let (mut head, mut len) = (String::new(), 0usize);
        loop {
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap_or(0);
            }
            head.push_str(&line);
        }
        let mut b = vec![0; len];
        r.read_exact(&mut b).unwrap();
        *keep.lock().unwrap() = format!("{head}\n{}", String::from_utf8_lossy(&b));
        let mut s = s;
        let _ =
            write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    });
    (Linker { url: base, user: String::new() }, seen)
}

#[test]
fn a_lookup_signs_in_and_reads_the_answer() {
    let (linker, seen) =
        serve(200, r#"{"results":{"msg_1":{"item":"it_1","contact":true,"matters":[{"ref":"M-1042","privileged":false,"how":["tag"]}]}}}"#);
    let r = lookup(&linker, Some("pw"), &["msg_1".into()]).unwrap();
    assert_eq!((r[0].0.as_str(), r[0].1.matters[0].reference.as_str()), ("msg_1", "M-1042"));
    let seen = seen.lock().unwrap().clone();
    assert!(seen.starts_with("GET /lookup?source=mailflare&ids=msg_1 "), "{seen}");
    let basic = mailcraft_model::base64::encode(b"deskwork:pw");
    assert!(seen.to_ascii_lowercase().contains(&format!("authorization: basic {}", basic.to_ascii_lowercase())), "{seen}");
}

#[test]
fn filing_posts_and_unfiling_deletes() {
    let (linker, seen) = serve(200, r#"{"ok":true,"made":true}"#);
    file(&linker, Some("pw"), "msg_1", "M-1042", "riley@studio.example", true).unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(seen.starts_with("POST /links "), "{seen}");
    assert!(seen.contains(r#""sourceId":"msg_1""#) && seen.contains(r#""by":"riley@studio.example""#), "{seen}");
    let (linker, seen) = serve(404, r#"{"error":"no_manual_link"}"#);
    assert_eq!(file(&linker, Some("pw"), "msg_1", "M-1042", "r@s.example", false).unwrap_err(), "it wasn't filed there by hand");
    assert!(seen.lock().unwrap().starts_with("DELETE /links "));
}

#[test]
fn the_list_and_the_refusals() {
    let (linker, seen) = serve(200, r#"{"matters":[{"ref":"M-1188","privileged":true}]}"#);
    assert_eq!(list(&linker, Some("pw"), "11").unwrap()[0].reference, "M-1188");
    assert!(seen.lock().unwrap().starts_with("GET /matters?q=11 "));
    let (linker, _) = serve(401, r#"{"error":"sign_in_needed"}"#);
    assert_eq!(list(&linker, Some("wrong"), "").unwrap_err(), "the linker refused the password");
    assert!(list(&linker, None, "").unwrap_err().contains("password isn't set"));
    let elsewhere = Linker { url: "http://linker.example.com".into(), user: String::new() };
    assert!(list(&elsewhere, Some("pw"), "").unwrap_err().contains("only sent over HTTPS"), "no password in the clear to the internet");
}
