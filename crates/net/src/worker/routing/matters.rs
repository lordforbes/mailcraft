//! The Deskwork linker's jobs (File › Options › Matters), each on a thread of its own: a
//! linker that's slow or away never holds up mail. Signed in to with the password from the
//! keychain, or a Deskwork account's sign-in (shared with that account's connections).

use std::sync::{Arc, Mutex};

use mailcraft_model::AccountConfig;
use mailcraft_model::matters::{self, Filing, Linker, Source};

use crate::worker::Credentials;

use super::threads::spawn;
use super::*;

/// How a job signs in to the linker, taken to its thread: the password from the keychain, or a
/// Deskwork account's sign-in.
enum Signer {
    Password(Option<String>),
    Account {
        acc: Box<AccountConfig>,
        auth: Arc<Mutex<Auth>>,
        creds: Arc<dyn Credentials>,
    },
    /// The account named isn't one this copy has, or doesn't sign in with Deskwork.
    Missing,
}

impl Signer {
    /// `f` with the linker's sign-in.
    fn with<R>(&self, f: impl FnOnce(&crate::matters::SignIn<'_>) -> R) -> R {
        match self {
            Signer::Password(p) => f(&crate::matters::SignIn::Password(p.as_deref())),
            Signer::Account { acc, auth, creds } => {
                let token = |fresh: bool| account_token(acc, auth, creds.as_ref(), fresh);
                f(&crate::matters::SignIn::Token(&token))
            }
            Signer::Missing => {
                let token =
                    |_| Err("the Deskwork account the linker signs in with isn't here: choose another in File › Options › Matters".to_string());
                f(&crate::matters::SignIn::Token(&token))
            }
        }
    }
}

/// A Deskwork account's access token for the linker: the one its connections hold while it
/// lasts, else (or `fresh`) a new one from its refresh token, kept for its connections too.
fn account_token(acc: &AccountConfig, auth: &Mutex<Auth>, creds: &dyn Credentials, fresh: bool) -> std::result::Result<String, String> {
    let mut auth = Auth::held(auth);
    if !fresh && let Some(t) = auth.access.as_ref().filter(|t| !t.expired()) {
        return Ok(t.access.clone());
    }
    if auth.secret.is_empty() {
        auth.secret = creds.get(acc).unwrap_or_default();
    }
    if auth.secret.is_empty() {
        return Err(format!("sign in to {} first: the linker takes its Deskwork sign-in", acc.email));
    }
    let p = crate::oauth::provider_for_account(acc).ok_or("signing in with Deskwork isn't set up in this copy of MailCraft")?;
    let t = crate::oauth::refresh(&p, &auth.secret).map_err(|e| format!("the Deskwork sign-in couldn't be renewed: {e}"))?;
    if let Some(r) = t.refresh.clone().filter(|r| *r != auth.secret) {
        // Kept, or the account's next start would refresh with one already spent.
        if let Err(e) = creds.set(acc, &r) {
            log::warn!("{}: the renewed Deskwork sign-in couldn't be kept in the keychain: {e}", acc.id);
        }
        auth.secret = r;
    }
    let access = t.access.clone();
    auth.access = Some(t);
    Ok(access)
}

impl Pool {
    /// How the linker is signed in to: `linker.account`'s Deskwork sign-in (shared with its
    /// connections, when it's running), else the password from the keychain.
    fn linker_signer(&self, linker: &Linker) -> Signer {
        let Some(id) = linker.account.as_deref() else {
            return Signer::Password(self.creds.get_secret(&crate::matters::key_account(), crate::matters::KEY_SECRET));
        };
        let Some(acc) = self.configs.get(id).filter(|c| c.oauth.as_deref() == Some("deskwork")) else { return Signer::Missing };
        let auth = self.workers.get(id).map_or_else(|| Auth::shared(String::new()), |h| h.auth.clone());
        Signer::Account { acc: Box::new(acc.clone()), auth, creds: self.creds.clone() }
    }

    /// Which matters these messages are on: asked by their server ids, read from the account's
    /// JMAP state (a Mailflare server's mail), and by their `Message-ID`s (a Stalwart server's);
    /// for each, the answer where the linker knows it. Only one way failing still answers.
    pub(super) fn look_up_matters(&mut self, linker: Linker, account: String, keys: Vec<MessageKey>, message_ids: Vec<(MessageKey, String)>) {
        let (sink, store, signer) = (self.sink.clone(), self.store.clone(), self.linker_signer(&linker));
        let asked = keys.clone();
        let spawned = spawn("mail-matters", move || {
            let ids = crate::matters::server_ids(&store, &account, &keys);
            let ask = |source: Source, named: &[(MessageKey, String)]| -> std::result::Result<Vec<(MessageKey, Filing)>, String> {
                let wanted: Vec<String> = named.iter().map(|(_, id)| id.clone()).collect();
                if wanted.is_empty() {
                    return Ok(Vec::new());
                }
                let found = signer.with(|sign| crate::matters::lookup(&linker, sign, source, &wanted))?;
                Ok(found.into_iter().filter_map(|(id, f)| named.iter().find(|(_, i)| *i == id).map(|(k, _)| (k.clone(), f))).collect())
            };
            let e = match (ask(Source::Stalwart, &message_ids), ask(Source::Mailflare, &ids)) {
                (Err(e), Err(_)) => Event::MattersFound { asked: keys, found: Vec::new(), error: Some(e) },
                (by_message_id, by_server_id) => {
                    let (a, b) = (by_message_id.unwrap_or_default(), by_server_id.unwrap_or_default());
                    let of = |found: &[(MessageKey, Filing)], k: &MessageKey| found.iter().find(|(f, _)| f == k).map(|(_, f)| f.clone());
                    let found = keys
                        .iter()
                        .filter_map(|k| match (of(&a, k), of(&b, k)) {
                            (Some(x), Some(y)) => Some((k.clone(), matters::either(x, y))),
                            (Some(x), None) | (None, Some(x)) => Some((k.clone(), x)),
                            (None, None) => None,
                        })
                        .collect();
                    Event::MattersFound { asked: keys, found, error: None }
                }
            };
            sink.emit(e);
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::MattersFound { asked, found: Vec::new(), error: Some(e.to_string()) });
        }
    }

    /// File a message by hand, or take it off: by its `Message-ID` where the linker has it so
    /// (a Stalwart server's), else by its server id (a Mailflare server's).
    pub(super) fn file_to_matter(&mut self, linker: Linker, key: MessageKey, message_id: String, matter: String, by: String, file: bool) {
        let (sink, store, signer) = (self.sink.clone(), self.store.clone(), self.linker_signer(&linker));
        let (k, m) = (key.clone(), matter.clone());
        let spawned = spawn("mail-matters", move || {
            let server_id = crate::matters::server_ids(&store, &key.account, std::slice::from_ref(&key)).pop().map(|(_, id)| id);
            let mut names: Vec<(Source, &str)> = Vec::new();
            if !message_id.trim().is_empty() {
                names.push((Source::Stalwart, message_id.trim()));
            }
            if let Some(id) = server_id.as_deref() {
                names.push((Source::Mailflare, id));
            }
            let error = if names.is_empty() {
                Some("this message isn't on the server yet".to_string())
            } else {
                signer.with(|sign| crate::matters::file(&linker, sign, &names, &matter, &by, file)).err()
            };
            sink.emit(Event::MatterFiled { key, matter, file, error });
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::MatterFiled { key: k, matter: m, file, error: Some(e.to_string()) });
        }
    }

    pub(super) fn list_matters(&mut self, linker: Linker, q: String) {
        let (sink, signer) = (self.sink.clone(), self.linker_signer(&linker));
        let asked = q.clone();
        let spawned = spawn("mail-matters", move || {
            let e = match signer.with(|sign| crate::matters::list(&linker, sign, &q)) {
                Ok(matters) => Event::MattersListed { q, matters, error: None },
                Err(e) => Event::MattersListed { q, matters: Vec::new(), error: Some(e) },
            };
            sink.emit(e);
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::MattersListed { q: asked, matters: Vec::new(), error: Some(e.to_string()) });
        }
    }

    /// Keep the linker's password in the keychain, or forget it.
    pub(super) fn keep_linker_password(&mut self, password: Option<mailcraft_model::job::Secret>) {
        let account = crate::matters::key_account();
        match password.filter(|p| !p.0.trim().is_empty()) {
            Some(p) => {
                if let Err(e) = self.creds.set_secret(&account, crate::matters::KEY_SECRET, p.0.trim()) {
                    self.sink.not_kept("", "the linker's password", &e);
                }
            }
            None => self.creds.delete_secret(&account, crate::matters::KEY_SECRET),
        }
    }
}
