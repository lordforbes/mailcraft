use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use super::*;

/// A one-request linker on this computer: answers `status` and `body`, and keeps what it was
/// sent (the request line, headers and body).
fn serve(status: u16, body: &str) -> (Linker, Arc<Mutex<String>>) {
    serve_all(&[(status, body)])
}

/// A linker answering these requests in turn; it keeps every request, one after another.
fn serve_all(answers: &[(u16, &str)]) -> (Linker, Arc<Mutex<String>>) {
    let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    let seen = Arc::new(Mutex::new(String::new()));
    let keep = seen.clone();
    let answers: Vec<(u16, String)> = answers.iter().map(|(s, b)| (*s, b.to_string())).collect();
    std::thread::spawn(move || {
        for (status, body) in answers {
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
            keep.lock().unwrap().push_str(&format!("{head}\n{}\n---\n", String::from_utf8_lossy(&b)));
            let mut s = s;
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (Linker { url: base, user: String::new(), account: None }, seen)
}

fn pw(p: &str) -> SignIn<'_> {
    SignIn::Password(Some(p))
}

#[test]
fn a_lookup_signs_in_and_reads_the_answer() {
    let (linker, seen) =
        serve(200, r#"{"results":{"msg_1":{"item":"it_1","contact":true,"matters":[{"ref":"M-1042","privileged":false,"how":["tag"]}]}}}"#);
    let r = lookup(&linker, &pw("pw"), Source::Mailflare, &["msg_1".into()]).unwrap();
    assert_eq!((r[0].0.as_str(), r[0].1.matters[0].reference.as_str()), ("msg_1", "M-1042"));
    let seen = seen.lock().unwrap().clone();
    assert!(seen.starts_with("GET /lookup?source=mailflare&ids=msg_1 "), "{seen}");
    let basic = mailcraft_model::base64::encode(b"deskwork:pw");
    assert!(seen.to_ascii_lowercase().contains(&format!("authorization: basic {}", basic.to_ascii_lowercase())), "{seen}");
}

#[test]
fn filing_posts_and_unfiling_deletes() {
    let (linker, seen) = serve(200, r#"{"ok":true,"made":true}"#);
    file(&linker, &pw("pw"), &[(Source::Mailflare, "msg_1")], "M-1042", "riley@studio.example", true).unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(seen.starts_with("POST /links "), "{seen}");
    assert!(seen.contains(r#""sourceId":"msg_1""#) && seen.contains(r#""by":"riley@studio.example""#), "{seen}");
    let (linker, seen) = serve(404, r#"{"error":"no_manual_link"}"#);
    assert_eq!(
        file(&linker, &pw("pw"), &[(Source::Mailflare, "msg_1")], "M-1042", "r@s.example", false).unwrap_err(),
        "it wasn't filed there by hand"
    );
    assert!(seen.lock().unwrap().starts_with("DELETE /links "));
}

#[test]
fn the_list_and_the_refusals() {
    let (linker, seen) = serve(200, r#"{"matters":[{"ref":"M-1188","privileged":true}]}"#);
    assert_eq!(list(&linker, &pw("pw"), "11").unwrap()[0].reference, "M-1188");
    assert!(seen.lock().unwrap().starts_with("GET /matters?q=11 "));
    let (linker, _) = serve(401, r#"{"error":"sign_in_needed"}"#);
    assert_eq!(list(&linker, &pw("wrong"), "").unwrap_err(), "the linker refused the password");
    assert!(list(&linker, &SignIn::Password(None), "").unwrap_err().contains("password isn't set"));
    let elsewhere = Linker { url: "http://linker.example.com".into(), user: String::new(), account: None };
    assert!(list(&elsewhere, &pw("pw"), "").unwrap_err().contains("only sent over HTTPS"), "no password in the clear to the internet");
}

#[test]
fn filing_by_message_id_falls_back_to_the_server_id_when_the_linker_hasnt_it_so() {
    let (linker, seen) = serve_all(&[(404, r#"{"error":"item_not_found"}"#), (200, r#"{"ok":true}"#)]);
    file(&linker, &pw("pw"), &[(Source::Stalwart, "a.1@lab.example"), (Source::Mailflare, "msg_1")], "M-1042", "r@s.example", true).unwrap();
    let seen = seen.lock().unwrap().clone();
    let (first, second) = seen.split_once("---").unwrap();
    assert!(first.contains(r#""source":"stalwart""#) && first.contains(r#""sourceId":"a.1@lab.example""#), "{first}");
    assert!(second.contains(r#""source":"mailflare""#) && second.contains(r#""sourceId":"msg_1""#), "{second}");
    // A refusal other than not having it is not tried again under another name.
    let (linker, seen) = serve_all(&[(404, r#"{"error":"matter_not_found"}"#), (200, r#"{"ok":true}"#)]);
    let e =
        file(&linker, &pw("pw"), &[(Source::Stalwart, "a.1@lab.example"), (Source::Mailflare, "msg_1")], "M-9999", "r@s.example", true).unwrap_err();
    assert_eq!(e, "the linker has no such matter");
    assert_eq!(seen.lock().unwrap().matches("POST /links").count(), 1);
}

/// A linker set to sign in with a Deskwork account carries its access token, never a password,
/// and only over HTTPS to one elsewhere.
#[test]
fn matters_send_bearer_for_deskwork_account() {
    let (linker, seen) = serve(200, r#"{"matters":[{"ref":"M-1042","privileged":false,"title":"Test Harper - will"}]}"#);
    let token = |_fresh: bool| Ok::<String, String>("tok-1".into());
    let ms = list(&linker, &SignIn::Token(&token), "").unwrap();
    assert_eq!(ms[0].title.as_deref(), Some("Test Harper - will"));
    let seen = seen.lock().unwrap().to_ascii_lowercase();
    assert!(seen.contains("authorization: bearer tok-1") && !seen.contains("basic"), "{seen}");
    let elsewhere = Linker { url: "http://linker.example.com".into(), user: String::new(), account: Some("a1".into()) };
    assert!(list(&elsewhere, &SignIn::Token(&token), "").unwrap_err().contains("only sent over HTTPS"), "no token in the clear");
    let refused = |_fresh: bool| Err::<String, String>("sign in to the Deskwork account again".into());
    let (linker, _) = serve(200, r#"{"matters":[]}"#);
    assert_eq!(list(&linker, &SignIn::Token(&refused), "").unwrap_err(), "sign in to the Deskwork account again");
}

/// A token the linker refuses (401) is asked for afresh once and the request sent again; a
/// second refusal is said, with no third try.
#[test]
fn matters_retry_once_after_401() {
    let (linker, seen) = serve_all(&[(401, r#"{"error":"invalid_token"}"#), (200, r#"{"matters":[{"ref":"M-1043","privileged":true}]}"#)]);
    let asked = Mutex::new(Vec::new());
    let token = |fresh: bool| {
        asked.lock().unwrap().push(fresh);
        Ok::<String, String>(if fresh { "new".into() } else { "old".into() })
    };
    assert_eq!(list(&linker, &SignIn::Token(&token), "").unwrap()[0].reference, "M-1043");
    assert_eq!(*asked.lock().unwrap(), vec![false, true]);
    let seen = seen.lock().unwrap().to_ascii_lowercase();
    let (first, second) = seen.split_once("---").unwrap();
    assert!(first.contains("bearer old") && second.contains("bearer new"), "{seen}");
    let (linker, seen) = serve_all(&[(401, "{}"), (401, "{}"), (200, r#"{"matters":[]}"#)]);
    assert_eq!(list(&linker, &SignIn::Token(&token), "").unwrap_err(), "the linker refused the Deskwork sign-in: sign in to the account again");
    assert_eq!(seen.lock().unwrap().matches("GET /matters").count(), 2);
    // Filing tries again the same way.
    let (linker, seen) = serve_all(&[(401, "{}"), (200, r#"{"ok":true}"#)]);
    file(&linker, &SignIn::Token(&token), &[(Source::Stalwart, "a.1@lab.example")], "M-1042", "r@s.example", true).unwrap();
    assert_eq!(seen.lock().unwrap().matches("POST /links").count(), 2);
}

/// Found in review: a Deskwork account's token (which opens the whole mailbox) went over plain
/// HTTP to a linker on the local network, as the password may. Only this computer may have it
/// unencrypted (the tests' linker); anywhere else, HTTPS.
#[test]
fn a_deskwork_token_never_goes_over_plain_http_to_the_network() {
    let token = |_fresh: bool| Ok::<String, String>("tok-1".into());
    for url in ["http://10.160.2.72:8787", "http://linker.lan", "http://192.168.1.5"] {
        let lan = Linker { url: url.into(), user: String::new(), account: Some("a1".into()) };
        assert!(list(&lan, &SignIn::Token(&token), "").unwrap_err().contains("only sent over HTTPS"), "{url}");
        let pw = Linker { account: None, ..lan };
        assert!(!list(&pw, &SignIn::Password(Some("pw")), "").unwrap_err().contains("only sent over HTTPS"), "{url}: a password still may");
    }
    let (linker, _) = serve(200, r#"{"matters":[]}"#);
    assert!(list(&linker, &SignIn::Token(&token), "").is_ok(), "this computer's own linker");
}
