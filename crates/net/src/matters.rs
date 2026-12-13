//! The Deskwork linker (File › Options › Matters): which matters a JMAP account's messages are
//! on, filing one by hand, and the matter numbers to file to. Its password is kept in the
//! system keychain; it goes only over HTTPS, or plain HTTP on this computer's network.

use std::time::Duration;

use mailcraft_model::AccountConfig;
use mailcraft_model::MessageKey;
use mailcraft_model::matters::{self, Filing, Linker, MatterRef};
use mailcraft_store::Store;

use crate::http::{self, Request, Url};

pub const KEY_ACCOUNT: &str = "mailcraft-matters";
pub const KEY_SECRET: &str = "linker";
const WAIT: Duration = Duration::from_secs(20);
const MAX_ANSWER: usize = 2 << 20;

pub fn key_account() -> AccountConfig {
    AccountConfig { id: KEY_ACCOUNT.into(), name: "Deskwork linker".into(), ..Default::default() }
}

/// A request to the linker, signed in.
fn signed(linker: &Linker, password: Option<&str>, req: Request) -> Result<Request, String> {
    let url = Url::parse(&req.url).map_err(|_| format!("{} isn't an address MailCraft can use", linker.url.trim()))?;
    let password = password.map(str::trim).filter(|p| !p.is_empty()).ok_or("the linker's password isn't set: add it in File › Options › Matters")?;
    if !url.https && !linker.is_local() {
        return Err("the linker's password is only sent over HTTPS to a linker elsewhere than this computer's network".into());
    }
    let basic = mailcraft_model::base64::encode(format!("{}:{password}", linker.user()).as_bytes());
    Ok(req.header("Authorization", &format!("Basic {basic}")).header("Accept", "application/json"))
}

fn send(req: &Request) -> Result<http::Response, String> {
    let resp = http::send_waiting(req, WAIT).map_err(|e| format!("the linker couldn't be reached: {e}"))?;
    if resp.ok() { Ok(resp) } else { Err(matters::refusal(resp.status, &resp.body)) }
}

/// Which matters each of these messages is on, by the server's ids (asked 100 at a time).
pub fn lookup(linker: &Linker, password: Option<&str>, ids: &[String]) -> Result<Vec<(String, Filing)>, String> {
    let mut out = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(matters::LOOKUP_MAX) {
        let req = signed(linker, password, Request::get(&linker.lookup_url(chunk), MAX_ANSWER))?;
        out.extend(matters::read_lookup(&send(&req)?.body)?);
    }
    Ok(out)
}

/// The matter numbers to file to.
pub fn list(linker: &Linker, password: Option<&str>, q: &str) -> Result<Vec<MatterRef>, String> {
    let req = signed(linker, password, Request::get(&linker.matters_url(q), MAX_ANSWER))?;
    matters::read_matters(&send(&req)?.body)
}

/// File the message (its server id) to the matter by hand, or take it off.
pub fn file(linker: &Linker, password: Option<&str>, id: &str, matter: &str, by: &str, on: bool) -> Result<(), String> {
    let mut req = Request::post(&linker.links_url(), "application/json", matters::link_body(id, matter, by), MAX_ANSWER);
    if !on {
        req.method = "DELETE".into();
    }
    send(&signed(linker, password, req)?).map(|_| ())
}

/// The server's ids for these messages of a JMAP account (those it has given numbers to).
pub fn server_ids(store: &Store, account: &str, keys: &[MessageKey]) -> Vec<(MessageKey, String)> {
    let state = mailcraft_jmap::State::load(store, account);
    keys.iter().filter(|k| k.account == account).filter_map(|k| state.id(k.uid).map(|id| (k.clone(), id.to_string()))).collect()
}

#[cfg(test)]
mod tests;
