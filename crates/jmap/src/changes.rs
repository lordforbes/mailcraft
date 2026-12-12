//! A folder brought up to date by what changed since its last sync, as the server's
//! `Email/changes` says it (RFC 8620 §5.2): a folder nothing touched isn't listed again, and one
//! something touched gets only that, where every sync listed its newest window again (an
//! `Email/query` of up to the window's ids and the keywords of each).
//!
//! The account's `Email` state is asked before a folder is listed whole, so what changes while
//! it is being listed is said again at the next sync (applied twice, a change is the same). A
//! server that can't say what changed (`cannotCalculateChanges`, a state it no longer knows, or
//! no `Email/changes` at all) has the folder listed whole, as before.

use super::*;

/// Changes one `Email/changes` round asks for, at most.
const CHANGES_MAX: usize = 500;
/// Rounds (`hasMoreChanges`) one sync follows before it lists the folder whole instead.
const CHANGES_ROUNDS: usize = 200;

/// What changed in the account since a state: the ids made or changed (in any mailbox), those
/// gone, and the state it is now.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Changes {
    pub(super) touched: BTreeSet<String>,
    pub(super) gone: BTreeSet<String>,
    pub(super) state: String,
}

/// Whether a refusal of `Email/changes` means the server can't say (the folder is then listed
/// whole), not that something failed.
fn cannot_say(why: &str) -> bool {
    ["cannotCalculateChanges", "unknownMethod", "unsupported"].iter().any(|k| why.starts_with(k))
}

impl<H: Http> Client<H> {
    /// The account's `Email` state now (an `Email/get` of no messages); `None` when the server
    /// doesn't say.
    pub(super) async fn email_state(&self) -> Result<Option<String>> {
        let r = self.mail(vec![("Email/get", json!({"accountId": self.account, "ids": [], "properties": ["id"]}))]).await?;
        Ok(r.first().and_then(|a| a.get("state")).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string))
    }

    /// What changed since `since`, following `hasMoreChanges`; `None` when the server can't say.
    pub(super) async fn changes_since(&self, since: &str) -> Result<Option<Changes>> {
        let mut ch = Changes { state: since.to_string(), ..Default::default() };
        for _ in 0..CHANGES_ROUNDS {
            let args = json!({"accountId": self.account, "sinceState": ch.state, "maxChanges": CHANGES_MAX});
            let r = match self.mail(vec![("Email/changes", args)]).await {
                Ok(r) => r,
                Err(Error::No(why)) if cannot_say(&why) => return Ok(None),
                Err(e) => return Err(e),
            };
            let Some(a) = r.first() else { return Ok(None) };
            let ids = |k: &str| list(Some(a), k).iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>();
            // Later rounds say what happened after earlier ones: the last word on an id counts.
            for id in ids("created").into_iter().chain(ids("updated")) {
                ch.gone.remove(&id);
                ch.touched.insert(id);
            }
            for id in ids("destroyed") {
                ch.touched.remove(&id);
                ch.gone.insert(id);
            }
            let Some(next) = a.get("newState").and_then(Value::as_str).filter(|s| !s.is_empty()) else { return Ok(None) };
            let more = a.get("hasMoreChanges").and_then(Value::as_bool).unwrap_or(false);
            // A server that says there's more but doesn't move on would be asked for ever.
            if more && next == ch.state {
                return Ok(None);
            }
            ch.state = next.to_string();
            if !more {
                return Ok(Some(ch));
            }
        }
        Ok(None)
    }

    /// Of these messages, each one's keywords if it is in `mailbox`, `None` if it isn't (moved
    /// out); one the server no longer has isn't in the answer.
    pub(super) async fn where_now(&self, mailbox: &str, ids: &[String]) -> Result<HashMap<String, Option<Flags>>> {
        let mut out = HashMap::new();
        for chunk in ids.chunks(self.get_chunk()) {
            let r = self
                .mail(vec![("Email/get", json!({"accountId": self.account, "ids": chunk, "properties": ["id", "keywords", "mailboxIds"]}))])
                .await?;
            for e in list(r.first(), "list") {
                let Some(id) = e.get("id").and_then(Value::as_str) else { continue };
                let inside = e.get("mailboxIds").and_then(|m| m.get(mailbox)) == Some(&Value::Bool(true));
                out.insert(id.to_string(), inside.then(|| keywords(e.get("keywords"))));
            }
        }
        Ok(out)
    }

    /// A mailbox's (total, unread) counts.
    pub(super) async fn counts(&self, mailbox: &str) -> Result<Option<(u32, u32)>> {
        let r = self
            .mail(vec![("Mailbox/get", json!({"accountId": self.account, "ids": [mailbox], "properties": ["totalEmails", "unreadEmails"]}))])
            .await?;
        Ok(list(r.first(), "list").first().map(|m| (count(m, "totalEmails"), count(m, "unreadEmails"))))
    }
}
