//! The Deskwork linker (File › Options › Matters): which matters a JMAP account's messages are
//! on, filing one by hand, and the matter numbers to file to. A message is asked about by its
//! server id (a Mailflare server's mail) and by its `Message-ID` (a Stalwart server's). It's
//! signed in to with a password kept in the system keychain, or a Deskwork account's sign-in;
//! either goes only over HTTPS, or plain HTTP on this computer's network.

use std::time::Duration;

use mailcraft_model::AccountConfig;
use mailcraft_model::MessageKey;
use mailcraft_model::matters::{self, Filing, Linker, MatterRef, Source};
use mailcraft_store::Store;

use crate::http::{self, Request, Url};

pub const KEY_ACCOUNT: &str = "mailcraft-matters";
pub const KEY_SECRET: &str = "linker";
const WAIT: Duration = Duration::from_secs(20);
const MAX_ANSWER: usize = 2 << 20;

pub fn key_account() -> AccountConfig {
    AccountConfig { id: KEY_ACCOUNT.into(), name: "Deskwork linker".into(), ..Default::default() }
}

/// How the linker is signed in to: with the password from the keychain, or with a Deskwork
/// account's access token (`token(fresh)`: the one held, or with `fresh` one asked for anew, after
/// the linker refused the one before).
pub enum SignIn<'a> {
    Password(Option<&'a str>),
    Token(&'a (dyn Fn(bool) -> Result<String, String> + 'a)),
}

/// A request to the linker, signed in (`fresh`: with a token asked for anew).
fn signed(linker: &Linker, sign: &SignIn<'_>, req: Request, fresh: bool) -> Result<Request, String> {
    let url = Url::parse(&req.url).map_err(|_| format!("{} isn't an address MailCraft can use", linker.url.trim()))?;
    // A password may go over plain HTTP on this computer's network; a Deskwork sign-in, which
    // opens the person's whole mailbox, only to this computer itself.
    let token = matches!(sign, SignIn::Token(_));
    let this_computer = matches!(url.host.trim_matches(['[', ']']).to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "::1");
    if !url.https && token && !this_computer {
        return Err("the Deskwork sign-in is only sent over HTTPS to a linker elsewhere than this computer".into());
    }
    if !url.https && !token && !linker.is_local() {
        return Err("the linker's password is only sent over HTTPS to a linker elsewhere than this computer's network".into());
    }
    let authorization = match sign {
        SignIn::Password(password) => {
            let password =
                password.map(str::trim).filter(|p| !p.is_empty()).ok_or("the linker's password isn't set: add it in File › Options › Matters")?;
            format!("Basic {}", mailcraft_model::base64::encode(format!("{}:{password}", linker.user()).as_bytes()))
        }
        SignIn::Token(token) => format!("Bearer {}", token(fresh)?),
    };
    Ok(req.header("Authorization", &authorization).header("Accept", "application/json"))
}

/// The linker's answer to `req`, whatever its status. A token it refused is asked for anew and
/// the request sent once more.
fn exchange(linker: &Linker, sign: &SignIn<'_>, req: &Request) -> Result<http::Response, String> {
    let reach = |e| format!("the linker couldn't be reached: {e}");
    let resp = http::send_waiting(&signed(linker, sign, req.clone(), false)?, WAIT).map_err(reach)?;
    if resp.status == 401 && matches!(sign, SignIn::Token(_)) {
        return http::send_waiting(&signed(linker, sign, req.clone(), true)?, WAIT).map_err(reach);
    }
    Ok(resp)
}

/// A refusal in words: a Deskwork sign-in refused even when fresh asks for signing in again.
fn refused(sign: &SignIn<'_>, resp: &http::Response) -> String {
    if resp.status == 401 && matches!(sign, SignIn::Token(_)) {
        return "the linker refused the Deskwork sign-in: sign in to the account again".into();
    }
    matters::refusal(resp.status, &resp.body)
}

fn send(linker: &Linker, sign: &SignIn<'_>, req: &Request) -> Result<http::Response, String> {
    let resp = exchange(linker, sign, req)?;
    if resp.ok() { Ok(resp) } else { Err(refused(sign, &resp)) }
}

/// Which matters each of these messages is on, by what the linker knows them by from `source`
/// (asked 100 at a time).
pub fn lookup(linker: &Linker, sign: &SignIn<'_>, source: Source, ids: &[String]) -> Result<Vec<(String, Filing)>, String> {
    let mut out = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(matters::LOOKUP_MAX) {
        let req = Request::get(&linker.lookup_url(source, chunk), MAX_ANSWER);
        out.extend(matters::read_lookup(&send(linker, sign, &req)?.body)?);
    }
    Ok(out)
}

/// The matter numbers to file to.
pub fn list(linker: &Linker, sign: &SignIn<'_>, q: &str) -> Result<Vec<MatterRef>, String> {
    let req = Request::get(&linker.matters_url(q), MAX_ANSWER);
    matters::read_matters(&send(linker, sign, &req)?.body)
}

/// File the message to the matter by hand, or take it off, by the first of `names` (where it came
/// from, and its id there) that the linker has: a linker that hasn't got it by one name is asked
/// by the next.
pub fn file(linker: &Linker, sign: &SignIn<'_>, names: &[(Source, &str)], matter: &str, by: &str, on: bool) -> Result<(), String> {
    let mut last = "this message isn't on the server yet".to_string();
    for (i, (source, id)) in names.iter().enumerate() {
        let mut req = Request::post(&linker.links_url(), "application/json", matters::link_body(*source, id, matter, by), MAX_ANSWER);
        if !on {
            req.method = "DELETE".into();
        }
        let resp = exchange(linker, sign, &req)?;
        if resp.ok() {
            return Ok(());
        }
        last = refused(sign, &resp);
        if !(matters::unknown_item(resp.status, &resp.body) && i + 1 < names.len()) {
            break;
        }
    }
    Err(last)
}

/// The server's ids for these messages of a JMAP account (those it has given numbers to).
pub fn server_ids(store: &Store, account: &str, keys: &[MessageKey]) -> Vec<(MessageKey, String)> {
    let state = mailcraft_jmap::State::load(store, account);
    keys.iter().filter(|k| k.account == account).filter_map(|k| state.id(k.uid).map(|id| (k.clone(), id.to_string()))).collect()
}

#[cfg(test)]
mod tests;
