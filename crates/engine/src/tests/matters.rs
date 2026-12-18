//! Matters (Deskwork): nothing asked until a linker is set up and a JMAP account's message is
//! shown, each message asked about once, filing by hand and taking it off, and the linker's
//! password in the keychain, never the settings.

use mailcraft_model::Job;
use mailcraft_model::summary::MessageKey;

use crate::{FilingOutcome, MattersView};
use mailcraft_model::matters::{Filing, How, MatterRef, OnMatter};

use super::*;

/// The sample session with its first account made a JMAP one, and a message of it with a body.
fn jmap_sample(name: &str) -> (Session, MessageKey) {
    let mut s = sample_session(name);
    let key = s.list[0].key.clone();
    let a = s.accounts.iter_mut().find(|a| a.config.id == key.account).unwrap();
    a.config.jmap = Some("https://mail.example/.well-known/jmap".into());
    a.config.email = "riley@studio.example".into();
    (s, key)
}

fn lookups(s: &mut Session) -> Vec<(String, Vec<MessageKey>)> {
    s.take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::MattersLookup { account, keys, .. } => Some((account, keys)),
            _ => None,
        })
        .collect()
}

fn on(reference: &str, how: How, by_hand: bool) -> OnMatter {
    OnMatter { reference: reference.into(), privileged: false, how, by: by_hand.then(|| "riley@studio.example".into()), by_hand, title: None }
}

#[test]
fn nothing_is_asked_until_a_linker_is_set_up_and_only_for_jmap_accounts() {
    let (mut s, key) = jmap_sample("matters-off");
    assert_eq!(s.matters_on(&key), MattersView::Off);
    assert_eq!(s.run("matters.lookup", &json!({"key": key.to_id()})).unwrap()["asked"], 0);
    assert!(s.run("matters.file", &json!({"key": key.to_id(), "matter": "M-1042"})).unwrap_err().to_string().contains("File › Options › Matters"));
    s.run("matters.setLinker", &json!({"url": "https://linker.example", "password": "pw"})).unwrap();
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::LinkerPassword { password: Some(p) } if p.0 == "pw")), "the password goes to the keychain");
    let saved = serde_json::to_string(&s.prefs).unwrap();
    assert!(saved.contains("linker.example") && !saved.contains("\"pw\""), "never into the settings: {saved}");
    let mut local = sample_session("matters-local");
    local.run("matters.setLinker", &json!({"url": "https://linker.example"})).unwrap();
    let k = local.list[0].key.clone();
    assert_eq!(local.matters_on(&k), MattersView::Off, "a local account's messages have no matters");
}

#[test]
fn each_message_is_asked_about_once_and_the_answer_kept() {
    let (mut s, key) = jmap_sample("matters-ask");
    s.run("matters.setLinker", &json!({"url": "https://linker.example"})).unwrap();
    s.take_jobs();
    assert_eq!(s.matters_on(&key), MattersView::NotAsked);
    assert_eq!(s.run("matters.lookup", &json!({"key": key.to_id()})).unwrap()["asked"], 1);
    assert_eq!(lookups(&mut s), vec![(key.account.clone(), vec![key.clone()])]);
    assert_eq!(s.matters_on(&key), MattersView::Asking);
    assert_eq!(s.matters_want(std::slice::from_ref(&key)), 0, "not asked twice");
    let filing = Filing { known: true, contact: true, matters: vec![on("M-1042", How::Person, false)] };
    s.apply(Event::MattersFound { asked: vec![key.clone()], found: vec![(key.clone(), filing.clone())], error: None });
    assert_eq!(s.matters_on(&key), MattersView::Known(&filing));
    let r = s.run("matters.of", &json!({"key": key.to_id()})).unwrap();
    assert_eq!((r["state"].as_str(), r["filing"]["matters"][0]["ref"].as_str()), (Some("known"), Some("M-1042")));

    let other = s.list[1].key.clone();
    s.matters_want(std::slice::from_ref(&other));
    s.apply(Event::MattersFound { asked: vec![other.clone()], found: Vec::new(), error: Some("the linker refused the password".into()) });
    assert_eq!(s.matters_on(&other), MattersView::Failed("the linker refused the password"));
}

#[test]
fn filing_and_taking_off_ask_again_after() {
    let (mut s, key) = jmap_sample("matters-file");
    s.run("matters.setLinker", &json!({"url": "https://linker.example"})).unwrap();
    s.matters_want(std::slice::from_ref(&key));
    s.apply(Event::MattersFound { asked: vec![key.clone()], found: vec![(key.clone(), Filing { known: true, ..Default::default() })], error: None });
    s.take_jobs();
    assert!(s.run("matters.file", &json!({"key": key.to_id(), "matter": "Harper"})).is_err(), "a matter number, such as M-1042");
    s.run("matters.file", &json!({"key": key.to_id(), "matter": "m-1042"})).unwrap();
    let jobs = s.take_jobs();
    assert!(
        jobs.iter().any(|j| matches!(j, Job::FileToMatter { matter, by, file: true, .. } if matter == "M-1042" && by == "riley@studio.example")),
        "filed by the account's own address: {jobs:?}"
    );
    assert!(s.matters_filing(&key, "M-1042"));
    s.apply(Event::MatterFiled { key: key.clone(), matter: "M-1042".into(), file: true, error: None });
    assert!(!s.matters_filing(&key, "M-1042"));
    assert_eq!(s.matters_said(&key), Some(&FilingOutcome::On("M-1042".into())));
    assert_eq!(s.matters_on(&key), MattersView::NotAsked, "asked again: the conversation follows it");

    s.run("matters.unfile", &json!({"key": key.to_id(), "matter": "M-1042"})).unwrap();
    s.apply(Event::MatterFiled { key: key.clone(), matter: "M-1042".into(), file: false, error: Some("it wasn't filed there by hand".into()) });
    assert_eq!(
        s.matters_said(&key),
        Some(&FilingOutcome::Failed { matter: "M-1042".into(), file: false, error: "it wasn't filed there by hand".into() })
    );
}

#[test]
fn the_matters_to_file_to_are_asked_for_once_per_query() {
    let (mut s, _) = jmap_sample("matters-list");
    s.run("matters.setLinker", &json!({"url": "https://linker.example"})).unwrap();
    s.take_jobs();
    assert_eq!(s.run("matters.list", &json!({"q": "10"})).unwrap()["listing"], true);
    s.run("matters.list", &json!({"q": " 10 "})).unwrap();
    assert_eq!(s.take_jobs().iter().filter(|j| matches!(j, Job::ListMatters { .. })).count(), 1);
    s.apply(Event::MattersListed { q: "1".into(), matters: Vec::new(), error: None });
    assert!(s.matters.listing, "an answer to an older query is left");
    let m = vec![MatterRef { reference: "M-1042".into(), privileged: false, title: None }];
    s.apply(Event::MattersListed { q: "10".into(), matters: m.clone(), error: None });
    let r = s.run("matters.list", &json!({"q": "10"})).unwrap();
    assert_eq!((r["listing"].as_bool(), r["matters"][0]["ref"].as_str()), (Some(false), Some("M-1042")));
}

#[test]
fn the_linker_is_asked_by_message_id_too_for_a_stalwart_servers_mail() {
    let (mut s, key) = jmap_sample("matters-msgid");
    let mid = s.summary(&key).map(|m| m.message_id.clone()).unwrap_or_default();
    assert!(!mid.is_empty(), "the sample message has a Message-ID");
    s.run("matters.setLinker", &json!({"url": "https://linker.example"})).unwrap();
    s.take_jobs();
    s.run("matters.lookup", &json!({"key": key.to_id()})).unwrap();
    let ids: Vec<(MessageKey, String)> = s
        .take_jobs()
        .into_iter()
        .find_map(|j| match j {
            Job::MattersLookup { message_ids, .. } => Some(message_ids),
            _ => None,
        })
        .unwrap();
    assert_eq!(ids, vec![(key.clone(), mid.clone())]);
    s.run("matters.file", &json!({"key": key.to_id(), "matter": "M-1042"})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::FileToMatter { message_id, .. } if *message_id == mid)));
}

/// The linker can take a Deskwork account's sign-in instead of a password: only a Deskwork
/// account's, and the jobs say whose.
#[test]
fn the_linker_signs_in_with_a_deskwork_account() {
    let (mut s, key) = jmap_sample("matters-deskwork");
    let err = s.run("matters.setLinker", &json!({"url": "https://linker.example", "account": key.account})).unwrap_err();
    assert!(err.to_string().contains("Deskwork"), "not a Deskwork account: {err}");
    let a = s.accounts.iter_mut().find(|a| a.config.id == key.account).unwrap();
    a.config.oauth = Some("deskwork".into());
    let r = s.run("matters.setLinker", &json!({"url": "https://linker.example", "account": key.account})).unwrap();
    assert_eq!(r["account"].as_str(), Some(key.account.as_str()));
    assert_eq!(s.prefs.matters.linker().account.as_deref(), Some(key.account.as_str()));
    s.take_jobs();
    s.run("matters.lookup", &json!({"key": key.to_id()})).unwrap();
    let jobs = s.take_jobs();
    assert!(
        jobs.iter().any(|j| matches!(j, Job::MattersLookup { linker, .. } if linker.account.as_deref() == Some(key.account.as_str()))),
        "{jobs:?}"
    );
    // Left out, or empty: the user and password again.
    s.run("matters.setLinker", &json!({"url": "https://linker.example", "account": ""})).unwrap();
    assert_eq!(s.prefs.matters.linker().account, None);
}
