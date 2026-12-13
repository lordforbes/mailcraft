//! The Deskwork linker's jobs (File › Options › Matters), each on a thread of its own: a
//! linker that's slow or away never holds up mail.

use mailcraft_model::matters::{self, Filing, Linker, Source};

use super::threads::spawn;
use super::*;

impl Pool {
    fn linker_password(&self) -> Option<String> {
        self.creds.get_secret(&crate::matters::key_account(), crate::matters::KEY_SECRET)
    }

    /// Which matters these messages are on: asked by their server ids, read from the account's
    /// JMAP state (a Mailflare server's mail), and by their `Message-ID`s (a Stalwart server's);
    /// for each, the answer where the linker knows it. Only one way failing still answers.
    pub(super) fn look_up_matters(&mut self, linker: Linker, account: String, keys: Vec<MessageKey>, message_ids: Vec<(MessageKey, String)>) {
        let (sink, store, password) = (self.sink.clone(), self.store.clone(), self.linker_password());
        let asked = keys.clone();
        let spawned = spawn("mail-matters", move || {
            let ids = crate::matters::server_ids(&store, &account, &keys);
            let ask = |source: Source, named: &[(MessageKey, String)]| -> std::result::Result<Vec<(MessageKey, Filing)>, String> {
                let wanted: Vec<String> = named.iter().map(|(_, id)| id.clone()).collect();
                if wanted.is_empty() {
                    return Ok(Vec::new());
                }
                let found = crate::matters::lookup(&linker, password.as_deref(), source, &wanted)?;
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
        let (sink, store, password) = (self.sink.clone(), self.store.clone(), self.linker_password());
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
                crate::matters::file(&linker, password.as_deref(), &names, &matter, &by, file).err()
            };
            sink.emit(Event::MatterFiled { key, matter, file, error });
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::MatterFiled { key: k, matter: m, file, error: Some(e.to_string()) });
        }
    }

    pub(super) fn list_matters(&mut self, linker: Linker, q: String) {
        let (sink, password) = (self.sink.clone(), self.linker_password());
        let asked = q.clone();
        let spawned = spawn("mail-matters", move || {
            let e = match crate::matters::list(&linker, password.as_deref(), &q) {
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
