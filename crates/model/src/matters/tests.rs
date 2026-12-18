use super::*;

fn linker(url: &str) -> Linker {
    Linker { url: url.into(), user: String::new(), account: None }
}

#[test]
fn the_linkers_addresses() {
    let l = linker(" https://linker.example/ ");
    assert!(l.is_set() && !linker("  ").is_set());
    assert_eq!(l.user(), "deskwork");
    assert_eq!(
        l.lookup_url(Source::Mailflare, &["msg_1".into(), "a b,c".into()]),
        "https://linker.example/lookup?source=mailflare&ids=msg_1,a%20b%2Cc"
    );
    assert_eq!(
        l.lookup_url(Source::Stalwart, &["6b1f.c4@lab.example".into()]),
        "https://linker.example/lookup?source=stalwart&ids=6b1f.c4%40lab.example"
    );
    assert_eq!(l.matters_url(""), "https://linker.example/matters");
    assert_eq!(l.matters_url(" 104&x "), "https://linker.example/matters?q=104%26x");
    assert_eq!(l.links_url(), "https://linker.example/links");
    assert!(linker("http://10.160.2.72:8787").is_local() && !l.is_local());
}

#[test]
fn matter_numbers() {
    assert!(is_matter_ref("M-1042") && is_matter_ref("M-104") && !is_matter_ref("M-10") && !is_matter_ref("m-1042") && !is_matter_ref("M-1042a"));
    assert_eq!(tidy_ref(" m-1042 ").as_deref(), Some("M-1042"));
    assert_eq!(tidy_ref("1188").as_deref(), Some("M-1188"));
    assert_eq!(tidy_ref("Harper"), None);
    assert_eq!(tidy_ref(""), None);
}

#[test]
fn a_lookup_says_each_messages_matters_and_the_strongest_reason() {
    let body = br#"{"results":{
        "msg_1":{"item":"it_1","contact":true,"matters":[{"ref":"M-1042","privileged":false,"how":["person","thread"]}]},
        "msg_2":{"item":"it_2","contact":false,"matters":[{"ref":"M-1043","privileged":true,"how":["manual","tag"],"by":"chris@firm.example"}]},
        "msg_3":{"item":null,"contact":false,"matters":[]}}}"#;
    let r = read_lookup(body).unwrap();
    let get = |id: &str| r.iter().find(|(i, _)| i == id).unwrap().1.clone();
    let one = get("msg_1");
    assert!(one.known && one.contact);
    assert_eq!(
        one.matters,
        vec![OnMatter { reference: "M-1042".into(), privileged: false, how: How::Person, by: None, by_hand: false, title: None }]
    );
    let two = get("msg_2");
    assert_eq!((two.matters[0].how, two.matters[0].by_hand, two.matters[0].by.as_deref()), (How::Manual, true, Some("chris@firm.example")));
    assert!(two.matters[0].privileged);
    assert_eq!(get("msg_3"), Filing::default());
    assert_eq!(How::of(&["mystery".into()]), How::Linked);
    assert!(read_lookup(b"<html>").is_err() && read_lookup(b"{}").is_err());
}

#[test]
fn junk_from_the_linker_is_left_out() {
    let body = br#"{"results":{"msg_1":{"item":5,"matters":[{"privileged":true},{"ref":"M-1042","how":"tag"},7]}}}"#;
    let r = read_lookup(body).unwrap();
    assert_eq!(
        r[0].1.matters,
        vec![OnMatter { reference: "M-1042".into(), privileged: false, how: How::Linked, by: None, by_hand: false, title: None }]
    );
    let ms = read_matters(br#"{"matters":[{"ref":"M-1188","privileged":true},{"ref":"<script>"},{"ref":"M-1042"}]}"#).unwrap();
    assert_eq!(
        ms,
        vec![
            MatterRef { reference: "M-1188".into(), privileged: true, title: None },
            MatterRef { reference: "M-1042".into(), privileged: false, title: None }
        ]
    );
}

#[test]
fn filing_sends_the_message_the_matter_and_who() {
    let v: Value = serde_json::from_slice(&link_body(Source::Mailflare, "msg_1", "M-1042", "riley@studio.example")).unwrap();
    assert_eq!(v, serde_json::json!({"source": "mailflare", "sourceId": "msg_1", "matter": "M-1042", "by": "riley@studio.example"}));
    assert_eq!(refusal(401, b""), "the linker refused the password");
    assert!(refusal(404, br#"{"error":"item_not_found"}"#).contains("hasn't got this message yet"));
    assert_eq!(refusal(500, br#"{"error":"internal"}"#), "the linker answered 500 (internal)");
}

#[test]
fn a_message_known_by_one_name_or_the_other() {
    let known = Filing { known: true, contact: false, matters: Vec::new() };
    let unknown = Filing::default();
    assert!(either(unknown.clone(), known.clone()).known && either(known.clone(), unknown.clone()).known && !either(unknown.clone(), unknown).known);
    assert!(unknown_item(404, br#"{"error":"item_not_found"}"#));
    assert!(
        !unknown_item(404, br#"{"error":"no_manual_link"}"#) && !unknown_item(500, br#"{"error":"item_not_found"}"#) && !unknown_item(404, b"<html>")
    );
    let v: Value = serde_json::from_slice(&link_body(Source::Stalwart, "a@b.example", "M-1042", "r@s.example")).unwrap();
    assert_eq!((v["source"].as_str(), v["sourceId"].as_str()), (Some("stalwart"), Some("a@b.example")));
}

/// The Deskwork shell adds each matter's title (from Twenty) to both answers; an older linker,
/// or Twenty away, gives none, and junk is cut short or left out.
#[test]
fn matters_read_titles() {
    let ms = read_matters(br#"{"matters":[{"ref":"M-1042","privileged":false,"title":"Test Harper - will"},{"ref":"M-1043","privileged":true},{"ref":"M-1044","title":"  "}]}"#).unwrap();
    let titles: Vec<Option<&str>> = ms.iter().map(|m| m.title.as_deref()).collect();
    assert_eq!(titles, vec![Some("Test Harper - will"), None, None]);
    let body = br#"{"results":{"msg_1":{"item":"it_1","matters":[{"ref":"M-1042","how":["tag"],"title":"Test Harper - will"},{"ref":"M-1043","how":["tag"],"title":42}]}}}"#;
    let r = read_lookup(body).unwrap();
    let titles: Vec<Option<&str>> = r[0].1.matters.iter().map(|m| m.title.as_deref()).collect();
    assert_eq!(titles, vec![Some("Test Harper - will"), None]);
    let long = format!(r#"{{"matters":[{{"ref":"M-1042","title":"{}"}}]}}"#, "x".repeat(5000));
    assert_eq!(read_matters(long.as_bytes()).unwrap()[0].title.as_deref().map(str::len), Some(TITLE_MAX));
}
