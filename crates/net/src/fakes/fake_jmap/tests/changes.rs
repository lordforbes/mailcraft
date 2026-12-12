//! A JMAP folder brought up to date by what changed since its last sync (`Email/changes`): a
//! folder nothing touched isn't listed again, and one something touched ends as a whole listing
//! would leave it.

use super::*;

const WINDOW: usize = 100;

fn opts(window: usize) -> crate::sync::SyncOptions {
    crate::sync::SyncOptions { window, prefetch: 0, ..Default::default() }
}

/// A server with an Inbox of `n` messages and an empty Archive; a client with the Inbox synced.
fn synced(name: &str, n: usize, window: usize) -> (Server, crate::jmap::Client, crate::jmap::State, Store) {
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    d.mailbox("Archive", None, Some("archive"));
    for i in 1..=n {
        d.deliver(&inbox, &mail(&format!("Message {i}"), &format!("m{i}")), &[], &format!("2024-05-01T09:{:02}:00Z", i % 60));
    }
    let server = serve(d);
    let store = Store::open(crate::data_files::scratch::scratch(name)).unwrap();
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(window)).unwrap();
    (server, c, st, store)
}

/// The folder's list as subjects and read flags, newest first.
fn listed(store: &Store, folder: &str) -> Vec<(String, bool)> {
    store.load_folder("a1", folder).unwrap().messages.iter().map(|m| (m.subject.clone(), m.flags.seen)).collect()
}

/// What a fresh client syncing the folder whole would list.
fn listed_whole(server: &Server, name: &str, folder: &str, window: usize) -> Vec<(String, bool)> {
    let store = Store::open(crate::data_files::scratch::scratch(name)).unwrap();
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    crate::jmap::sync_folder(&c, &mut st, &store, "a1", folder, &opts(window)).unwrap();
    listed(&store, folder)
}

fn calls_since(server: &Server, from: usize) -> Vec<String> {
    server.data.lock().unwrap().calls[from..].to_vec()
}

fn calls_now(server: &Server) -> usize {
    server.data.lock().unwrap().calls.len()
}

/// Nothing changed: the second sync asks what changed and lists nothing.
#[test]
fn an_unchanged_folder_is_not_listed_again() {
    let (server, c, mut st, store) = synced("jmap-changes-none", 30, WINDOW);
    assert!(st.email_states.contains_key("INBOX"), "the state is kept after a whole listing");
    let before = calls_now(&server);
    let r = crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(WINDOW)).unwrap();
    let calls = calls_since(&server, before);
    assert!(calls.contains(&"Email/changes".to_string()), "{calls:?}");
    assert!(!calls.contains(&"Email/query".to_string()), "listed again: {calls:?}");
    assert!(!r.touched(), "{r:?}");
    assert_eq!((r.total, listed(&store, "INBOX").len()), (30, 30));
}

/// New mail, a message read, one moved out, one destroyed: only those are asked about, and the
/// list ends as a whole listing would.
#[test]
fn changes_end_as_a_whole_listing_would() {
    let (server, c, mut st, store) = synced("jmap-changes-some", 20, WINDOW);
    {
        let mut d = server.data.lock().unwrap();
        let inbox = d.by_name("Inbox").unwrap().id.clone();
        let archive = d.by_name("Archive").unwrap().id.clone();
        d.deliver(&inbox, &mail("Fresh news", "new1"), &[], "2024-06-01T09:00:00Z");
        let ids: Vec<String> = d.emails.iter().map(|e| e.id.clone()).collect();
        d.emails.iter_mut().find(|e| e.id == ids[0]).unwrap().keywords.insert("$seen".into());
        let moved = d.emails.iter_mut().find(|e| e.id == ids[1]).unwrap();
        moved.mailboxes = [archive].into();
        let gone = ids[2].clone();
        d.emails.retain(|e| e.id != gone);
    }
    let before = calls_now(&server);
    let r = crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(WINDOW)).unwrap();
    assert!(!calls_since(&server, before).contains(&"Email/query".to_string()));
    assert_eq!((r.new, r.changed, r.removed, r.total), (1, 1, 2, 19), "{r:?}");
    assert_eq!(listed(&store, "INBOX"), listed_whole(&server, "jmap-changes-some-whole", "INBOX", WINDOW));
    assert_eq!(listed(&store, "INBOX").first().map(|m| m.0.as_str()), Some("Fresh news"));
}

/// More changes than one answer says (`hasMoreChanges`): followed to the end.
#[test]
fn more_changes_than_one_answer_are_followed() {
    let (server, c, mut st, store) = synced("jmap-changes-more", 10, WINDOW);
    {
        let mut d = server.data.lock().unwrap();
        d.max_changes = Some(2);
        let inbox = d.by_name("Inbox").unwrap().id.clone();
        for i in 1..=5 {
            d.deliver(&inbox, &mail(&format!("Later {i}"), &format!("l{i}")), &["$seen"], &format!("2024-07-0{i}T09:00:00Z"));
        }
    }
    let before = calls_now(&server);
    let r = crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(WINDOW)).unwrap();
    let rounds = calls_since(&server, before).iter().filter(|c| *c == "Email/changes").count();
    assert!(rounds >= 3, "{rounds} rounds");
    assert_eq!(r.new, 5);
    assert_eq!(listed(&store, "INBOX"), listed_whole(&server, "jmap-changes-more-whole", "INBOX", WINDOW));
}

/// A server without `Email/changes`, or one that no longer knows the state kept: the folder is
/// listed whole, as before, and right.
#[test]
fn a_server_that_cannot_say_has_the_folder_listed_whole() {
    let (server, c, mut st, store) = synced("jmap-changes-cannot", 10, WINDOW);
    // A state the server doesn't know (`cannotCalculateChanges`).
    st.email_states.insert("INBOX".into(), "e999".into());
    {
        let mut d = server.data.lock().unwrap();
        let inbox = d.by_name("Inbox").unwrap().id.clone();
        d.deliver(&inbox, &mail("After", "a1"), &[], "2024-08-01T09:00:00Z");
    }
    let before = calls_now(&server);
    let r = crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(WINDOW)).unwrap();
    assert!(calls_since(&server, before).contains(&"Email/query".to_string()));
    assert_eq!(r.new, 1);
    assert_ne!(st.email_states.get("INBOX").map(String::as_str), Some("e999"), "a fresh state is kept");
    // No `Email/changes` at all.
    server.data.lock().unwrap().no_changes = true;
    {
        let mut d = server.data.lock().unwrap();
        let inbox = d.by_name("Inbox").unwrap().id.clone();
        d.deliver(&inbox, &mail("Later still", "a2"), &[], "2024-08-02T09:00:00Z");
    }
    let r = crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(WINDOW)).unwrap();
    assert_eq!(r.new, 1);
    assert_eq!(listed(&store, "INBOX"), listed_whole(&server, "jmap-changes-cannot-whole", "INBOX", WINDOW));
}

/// New mail in a full window: the oldest leave the list, as a whole listing of the window
/// would leave them.
#[test]
fn new_mail_in_a_full_window_lets_the_oldest_go() {
    let (server, c, mut st, store) = synced("jmap-changes-window", 8, 5);
    assert_eq!(listed(&store, "INBOX").len(), 5);
    {
        let mut d = server.data.lock().unwrap();
        let inbox = d.by_name("Inbox").unwrap().id.clone();
        d.deliver(&inbox, &mail("Newest A", "w1"), &[], "2024-09-01T09:00:00Z");
        d.deliver(&inbox, &mail("Newest B", "w2"), &[], "2024-09-02T09:00:00Z");
    }
    let r = crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(5)).unwrap();
    assert_eq!((r.new, r.removed), (2, 2), "{r:?}");
    assert_eq!(listed(&store, "INBOX"), listed_whole(&server, "jmap-changes-window-whole", "INBOX", 5));
}

/// The state is kept with the account (`jmap.json`): a client started again asks what changed.
#[test]
fn the_state_survives_a_restart() {
    let (server, c, st, store) = synced("jmap-changes-restart", 5, WINDOW);
    st.save(&store, "a1").unwrap();
    let mut again = crate::jmap::State::load(&store, "a1");
    assert_eq!(again.email_states, st.email_states);
    let before = calls_now(&server);
    crate::jmap::sync_folder(&c, &mut again, &store, "a1", "INBOX", &opts(WINDOW)).unwrap();
    assert!(!calls_since(&server, before).contains(&"Email/query".to_string()));
}
