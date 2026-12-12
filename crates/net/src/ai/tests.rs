use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use super::*;

/// A one-request OpenAI-style server on this computer: answers `status` and `body`, and keeps
/// what it was sent (the request line, headers and body).
fn serve(status: u16, body: &str) -> (String, Arc<Mutex<String>>) {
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
    (base, seen)
}

fn ask() -> AiChat {
    AiChat { system: "Be brief.".into(), user: "<<<TEXT>>> hi".into(), max_tokens: 50 }
}

#[test]
fn a_chat_completion_is_asked_and_its_text_taken() {
    let (base, seen) = serve(200, r#"{"choices":[{"message":{"role":"assistant","content":"<think>hmm</think>Hello there."}}]}"#);
    let server = AiServer { url: base, model: "llama3.2".into() };
    assert_eq!(chat(&server, Some("sk-local"), &ask()).unwrap(), "Hello there.");
    let seen = seen.lock().unwrap().clone();
    assert!(seen.starts_with("POST /v1/chat/completions "), "{seen}");
    assert!(seen.to_ascii_lowercase().contains("authorization: bearer sk-local"), "a key goes to a server on this computer");
    let body: Value = serde_json::from_str(seen.split_once("\n\n").unwrap().1).unwrap();
    assert_eq!(body["model"], "llama3.2");
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["content"], "<<<TEXT>>> hi");
    assert_eq!(body["stream"], false);
}

#[test]
fn refusals_are_said_in_words() {
    let (base, _) = serve(401, r#"{"error":{"message":"bad key"}}"#);
    assert_eq!(chat(&AiServer { url: base, model: "m".into() }, Some("x"), &ask()).unwrap_err(), "the AI server refused the key");
    let (base, _) = serve(404, "{}");
    assert!(chat(&AiServer { url: base, model: "nope".into() }, None, &ask()).unwrap_err().contains("no model nope"));
    let (base, _) = serve(200, r#"{"choices":[]}"#);
    assert_eq!(chat(&AiServer { url: base, model: "m".into() }, None, &ask()).unwrap_err(), "the AI server gave no answer");
    assert_eq!(chat(&AiServer::default(), None, &ask()).unwrap_err(), "no AI server is set up");
}

#[test]
fn a_key_never_goes_unencrypted_to_a_server_elsewhere() {
    let elsewhere = AiServer { url: "http://ai.example.com/v1".into(), model: "m".into() };
    assert!(chat(&elsewhere, Some("sk-secret"), &ask()).unwrap_err().contains("only sent over HTTPS"));
}

#[test]
fn thinking_is_left_out() {
    assert_eq!(without_thinking("<think>a\nb</think>\n\nAnswer"), "Answer");
    assert_eq!(without_thinking("A <think>x</think>B"), "A B");
    assert_eq!(without_thinking("<think>never ends"), "");
}
