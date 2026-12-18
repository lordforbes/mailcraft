//! Matters (Deskwork): which of a firm's matters each message is on, from the Deskwork linker,
//! and filing a message to one by hand. The linker knows a message by where it came from
//! ([`Source`]): a Mailflare server's messages by their JMAP `Email.id`, a Stalwart server's by
//! their `Message-ID`. MailCraft asks for both, so a JMAP account at either works without a
//! setting. What's here is pure: the linker's addresses and what its answers say; the requests
//! are made by `mailcraft-net`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mailto::percent_encode;

/// Where the linker is and who signs in to it: `user` with the password in the system keychain,
/// or, with `account`, that Deskwork account's sign-in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linker {
    pub url: String,
    pub user: String,
    /// The Deskwork account whose sign-in the linker takes (its id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

/// Where the linker's record of a message came from, and so what it knows the message by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// A Mailflare server's webhook: the message's JMAP `Email.id`.
    Mailflare,
    /// The Deskwork shell following a Stalwart server: the `Message-ID`, without angle brackets.
    Stalwart,
}

impl Source {
    /// The linker's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Source::Mailflare => "mailflare",
            Source::Stalwart => "stalwart",
        }
    }
}
/// The most messages one lookup asks about (the linker's own limit).
pub const LOOKUP_MAX: usize = 100;
/// The user name when none is set (the linker's development sign-in).
pub const DEFAULT_USER: &str = "deskwork";

impl Linker {
    pub fn is_set(&self) -> bool {
        !self.base().is_empty()
    }

    fn base(&self) -> &str {
        self.url.trim().trim_end_matches('/')
    }

    pub fn user(&self) -> &str {
        let u = self.user.trim();
        if u.is_empty() { DEFAULT_USER } else { u }
    }

    /// The matters each of these messages (known to the linker from `source` by these ids) is on.
    pub fn lookup_url(&self, source: Source, ids: &[String]) -> String {
        let ids: Vec<String> = ids.iter().map(|i| percent_encode(i)).collect();
        format!("{}/lookup?source={}&ids={}", self.base(), source.name(), ids.join(","))
    }

    /// The matter numbers to file to, narrowed to those containing `q`.
    pub fn matters_url(&self, q: &str) -> String {
        let q = q.trim();
        if q.is_empty() { format!("{}/matters", self.base()) } else { format!("{}/matters?q={}", self.base(), percent_encode(q)) }
    }

    /// Filing by hand (POST) and taking it off (DELETE).
    pub fn links_url(&self) -> String {
        format!("{}/links", self.base())
    }

    /// Whether the address is on this computer or its network, where a password may go over
    /// plain HTTP (as the AI server's key may).
    pub fn is_local(&self) -> bool {
        crate::ai::AiServer { url: self.url.clone(), ..Default::default() }.is_local()
    }
}

/// A matter number as the firm writes them: `M-1042`.
pub fn is_matter_ref(s: &str) -> bool {
    s.strip_prefix("M-").is_some_and(|n| (3..=6).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A typed matter number tidied: `m-1042` and ` 1042 ` both `M-1042`; anything else, none.
pub fn tidy_ref(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_uppercase();
    let r = if s.bytes().all(|b| b.is_ascii_digit()) { format!("M-{s}") } else { s };
    is_matter_ref(&r).then_some(r)
}

/// How a message came to be on a matter, strongest evidence first (as the shell orders them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum How {
    /// Filed by a person.
    Manual,
    /// The matter number is in it.
    Tag,
    /// Through the sender's contact record.
    Person,
    /// Its own app named the matter.
    Source,
    /// Another message of its conversation is on the matter.
    Thread,
    /// Matched by an address.
    Match,
    /// Linked by Legwork.
    Agent,
    /// Some other way.
    Linked,
}

impl How {
    /// The strongest of the linker's reasons.
    pub fn of(how: &[String]) -> How {
        let order = [
            ("manual", How::Manual),
            ("tag", How::Tag),
            ("person", How::Person),
            ("source", How::Source),
            ("thread", How::Thread),
            ("match", How::Match),
            ("agent", How::Agent),
        ];
        order.iter().find(|(k, _)| how.iter().any(|h| h == k)).map_or(How::Linked, |(_, h)| *h)
    }
}

/// One matter a message is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnMatter {
    #[serde(rename = "ref")]
    pub reference: String,
    pub privileged: bool,
    pub how: How,
    /// Filed by hand: by whom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Filed by hand, so it can be taken off again.
    pub by_hand: bool,
    /// The matter's title, when the linker said it (the Deskwork shell does).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// What the linker knows of a message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filing {
    /// The linker has it (its mail reached the linker).
    pub known: bool,
    /// It's linked to a contact (a known sender).
    pub contact: bool,
    pub matters: Vec<OnMatter>,
}

/// A matter to file to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatterRef {
    #[serde(rename = "ref")]
    pub reference: String,
    pub privileged: bool,
    /// Its title, when the linker said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// The longest title kept, in characters.
pub const TITLE_MAX: usize = 200;

/// A matter's title from an answer: a string with something in it, cut to [`TITLE_MAX`]
/// characters, its line breaks and other control characters as spaces.
fn title_of(m: &Value) -> Option<String> {
    let t = m.get("title").and_then(Value::as_str)?;
    let t: String = t.chars().map(|c| if c.is_control() { ' ' } else { c }).take(TITLE_MAX).collect();
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// The linker's answer to a lookup, by JMAP id; ids it didn't answer for are left out.
pub fn read_lookup(body: &[u8]) -> Result<Vec<(String, Filing)>, String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "the linker's answer wasn't JSON".to_string())?;
    let results = v.get("results").and_then(Value::as_object).ok_or("the linker's answer had no results")?;
    let mut out = Vec::with_capacity(results.len().min(LOOKUP_MAX));
    for (id, r) in results.iter().take(LOOKUP_MAX) {
        let matters = r
            .get("matters")
            .and_then(Value::as_array)
            .map(|ms| {
                ms.iter()
                    .take(50)
                    .filter_map(|m| {
                        let reference = m.get("ref").and_then(Value::as_str).filter(|r| r.len() <= 20)?.to_string();
                        let how: Vec<String> = m
                            .get("how")
                            .and_then(Value::as_array)
                            .map(|h| h.iter().filter_map(Value::as_str).map(str::to_string).collect())
                            .unwrap_or_default();
                        let by =
                            m.get("by").and_then(Value::as_str).map(|b| b.chars().take(200).collect::<String>()).filter(|b| !b.trim().is_empty());
                        Some(OnMatter {
                            reference,
                            privileged: m.get("privileged").and_then(Value::as_bool).unwrap_or(false),
                            how: How::of(&how),
                            by,
                            by_hand: how.iter().any(|h| h == "manual"),
                            title: title_of(m),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let filing = Filing {
            known: r.get("item").is_some_and(|i| !i.is_null()),
            contact: r.get("contact").and_then(Value::as_bool).unwrap_or(false),
            matters,
        };
        out.push((id.clone(), filing));
    }
    Ok(out)
}

/// The linker's list of matters to file to.
pub fn read_matters(body: &[u8]) -> Result<Vec<MatterRef>, String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "the linker's answer wasn't JSON".to_string())?;
    let ms = v.get("matters").and_then(Value::as_array).ok_or("the linker's answer had no matters")?;
    Ok(ms
        .iter()
        .take(500)
        .filter_map(|m| {
            let reference = m.get("ref").and_then(Value::as_str).filter(|r| is_matter_ref(r))?.to_string();
            Some(MatterRef { reference, privileged: m.get("privileged").and_then(Value::as_bool).unwrap_or(false), title: title_of(m) })
        })
        .collect())
}

/// What a filing (or taking off) sends: the message, the matter and who did it.
pub fn link_body(source: Source, id: &str, matter: &str, by: &str) -> Vec<u8> {
    serde_json::json!({"source": source.name(), "sourceId": id, "matter": matter, "by": by}).to_string().into_bytes()
}

/// The linker hasn't got the message by the name it was asked by (it may have it by another).
pub fn unknown_item(status: u16, body: &[u8]) -> bool {
    status == 404
        && serde_json::from_slice::<Value>(body)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(|c| c == "item_not_found"))
            .unwrap_or(false)
}

/// Of what the linker said for a message by two names, the one where it knows the message.
pub fn either(first: Filing, second: Filing) -> Filing {
    if first.known || !second.known { first } else { second }
}

/// A refusal of the linker's in words: its error code, or the status.
pub fn refusal(status: u16, body: &[u8]) -> String {
    let code =
        serde_json::from_slice::<Value>(body).ok().and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string)).unwrap_or_default();
    match (status, code.as_str()) {
        (401, _) => "the linker refused the password".into(),
        (403, _) => "the linker doesn't let this sign-in file mail".into(),
        (404, "item_not_found") => "the linker hasn't got this message yet: try again in a moment".into(),
        (404, "matter_not_found") => "the linker has no such matter".into(),
        (404, "no_manual_link") => "it wasn't filed there by hand".into(),
        (404, _) => "the linker has no such address: check it in File › Options › Matters".into(),
        (s, "") => format!("the linker answered {s}"),
        (s, c) => format!("the linker answered {s} ({c})"),
    }
}

#[cfg(test)]
mod tests;
