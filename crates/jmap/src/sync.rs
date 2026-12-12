//! Bringing a folder's cache up to date from the JMAP server: by what changed since its last
//! sync when the server can say (`Email/changes`, see [`changes`](super::changes)), else by
//! listing its newest window.

use super::*;

/// Bring one folder's cache up to date.
pub async fn sync_folder<H: Http>(
    c: &Client<H>,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
) -> Result<SyncReport> {
    sync_folder_as(c, st, store, account, folder, opts, store.removals(account)).await
}

/// A change to `account`'s cache, unless the account was removed since [`Store::removals`] said
/// `seen` ([`Store::while_kept`]): an error then, which ends the sync.
pub(crate) fn if_kept<T>(store: &Store, account: &str, seen: u64, write: impl FnOnce() -> mailcraft_store::Result<T>) -> Result<T> {
    Ok(store.while_kept(account, seen, write).ok_or_else(|| Error::Closed("the account was removed".into()))??)
}

/// [`sync_folder`] for a worker that started when its account had been removed `seen` times: a
/// removal since, while the sync talks to the server, has it write nothing of the account again.
pub async fn sync_folder_as<H: Http>(
    c: &Client<H>,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
    seen: u64,
) -> Result<SyncReport> {
    if let Some(r) = sync_changes(c, st, store, (account, seen), folder, opts).await? {
        return Ok(r);
    }
    let mailbox = st.mailbox(folder)?.to_string();
    // Asked first: what changes while the folder is listed is said again at the next sync. A
    // server that doesn't say has its folders listed whole each time, as before.
    let state = c.email_state().await.ok().flatten();
    let (newest, counts) = c.newest(&mailbox, opts.window).await?;
    let mut fs = store.load_folder(account, folder)?;
    let mut report = SyncReport::default();
    if fs.validity != VALIDITY && (fs.validity != 0 || !fs.messages.is_empty()) {
        if_kept(store, account, seen, || store.clear_folder(account, folder))?;
        fs = FolderState::default();
        report.reset = true;
    }
    fs.validity = VALIDITY;
    fs.window = opts.window;
    let mut wanted: HashMap<u32, Flags> = newest.iter().map(|(id, f)| (st.number(id), f.clone())).collect();
    // Found by a search of the server past the window: kept while still in the mailbox.
    let extra = st.found_outside(folder, &fs.messages, &wanted);
    for (id, f) in c.still_in(&mailbox, &extra).await? {
        wanted.insert(st.number(&id), f);
    }
    st.keep_found(folder, |n| wanted.contains_key(&n));
    // Gone (or out of the window), and flag changes.
    let (kept, gone): (Vec<SharedSummary>, Vec<SharedSummary>) =
        std::mem::take(&mut fs.messages).into_iter().partition(|m| wanted.contains_key(&m.key.uid));
    if_kept(store, account, seen, || {
        gone.iter().for_each(|m| store.remove_body(&m.key));
        Ok(())
    })?;
    report.removed = gone.len();
    fs.messages = kept;
    for m in &mut fs.messages {
        if let Some(f) = wanted.get(&m.key.uid)
            && m.flags != *f
        {
            SharedSummary::make_mut(m).flags = f.clone();
            report.changed += 1;
        }
    }
    // New. (The numbers kept, in a set: looked up in the list, each of the window's messages
    // was a pass over the folder.)
    let mut kept: HashSet<u32> = fs.messages.iter().map(|m| m.key.uid).collect();
    let missing: Vec<String> = newest.iter().filter(|(id, _)| st.ids.get(id).is_some_and(|n| !kept.contains(n))).map(|(id, _)| id.clone()).collect();
    for e in c.headers(&missing).await? {
        let Some(id) = e.get("id").and_then(Value::as_str) else { continue };
        let key = MessageKey { account: account.to_string(), folder: folder.to_string(), validity: VALIDITY, uid: st.number(id) };
        if !kept.insert(key.uid) {
            continue;
        }
        fs.messages.push(email_summary(&e, key).into());
        report.new += 1;
    }
    sort_newest_first(&mut fs.messages);
    fs.uid_next = fs.messages.iter().map(|m| m.key.uid).max().unwrap_or(0).saturating_add(1);
    if_kept(store, account, seen, || store.save_folder(account, folder, &fs))?;
    report.fetched = prefetch(c, st, store, (account, seen), folder, &mut fs, opts).await?;
    let (total, unread) = counts.unwrap_or((u32::try_from(fs.messages.len()).unwrap_or(u32::MAX), fs.unread()));
    report.total = total;
    report.unread = unread;
    match state {
        Some(s) => st.email_states.insert(folder.to_string(), s),
        None => st.email_states.remove(folder),
    };
    Ok(report)
}

/// The newest messages' sources brought into the cache, unless `account` was removed since it
/// had been removed `seen` times ([`if_kept`]).
pub(super) async fn prefetch<H: Http>(
    c: &Client<H>,
    st: &State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    fs: &mut FolderState,
    opts: &SyncOptions,
) -> Result<usize> {
    let wanted: Vec<(u32, String)> = fs
        .messages
        .iter()
        .take(opts.prefetch)
        .filter(|m| m.size <= opts.prefetch_max_bytes && !store.has_body(&m.key))
        .filter_map(|m| Some((m.key.uid, st.id(m.key.uid)?.to_string())))
        .collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let blobs = c.blobs(&wanted.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>()).await?;
    // Each message's place by its number (the first under it, as a search of the list found).
    let at: HashMap<u32, usize> = fs.messages.iter().enumerate().rev().map(|(i, m)| (m.key.uid, i)).collect();
    let mut fetched = 0;
    for (n, id) in &wanted {
        let Some(blob) = blobs.get(id) else { continue };
        let raw = c.download(blob).await?;
        let Some(m) = at.get(n).and_then(|&i| fs.messages.get_mut(i)).map(SharedSummary::make_mut) else { continue };
        if_kept(store, account, seen, || store.write_body(&m.key, &raw))?;
        fill_from_source(m, &raw);
        fetched += 1;
    }
    if_kept(store, account, seen, || store.save_folder(account, folder, fs))?;
    Ok(fetched)
}

/// [`sync_folder_as`]'s work when the server can say what changed since the folder's last sync:
/// `None` when it can't (or the list kept isn't one to bring up to date), and the folder is
/// listed whole.
async fn sync_changes<H: Http>(
    c: &Client<H>,
    st: &mut State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    opts: &SyncOptions,
) -> Result<Option<SyncReport>> {
    let Some(since) = st.email_states.get(folder).cloned() else { return Ok(None) };
    let mailbox = st.mailbox(folder)?.to_string();
    let mut fs = store.load_folder(account, folder)?;
    // Only a list this server filled with the window wanted now: a folder asked to keep more is
    // listed again, so the older mail comes in, and one asked to keep less, so it lets go.
    if fs.validity != VALIDITY || fs.window != opts.window {
        st.email_states.remove(folder);
        return Ok(None);
    }
    let Some(ch) = c.changes_since(&since).await? else {
        st.email_states.remove(folder);
        return Ok(None);
    };
    let mut report = SyncReport::default();
    if !ch.touched.is_empty() || !ch.gone.is_empty() {
        let touched: Vec<String> = ch.touched.iter().cloned().collect();
        let now = c.where_now(&mailbox, &touched).await?;
        apply(c, st, store, (account, seen), folder, opts, &mut fs, &ch, &now, &mut report).await?;
    }
    report.fetched = prefetch(c, st, store, (account, seen), folder, &mut fs, opts).await?;
    let (total, unread) = c.counts(&mailbox).await?.unwrap_or((u32::try_from(fs.messages.len()).unwrap_or(u32::MAX), fs.unread()));
    report.total = total;
    report.unread = unread;
    st.email_states.insert(folder.to_string(), ch.state);
    Ok(Some(report))
}

/// The changes to one folder's list: what left it (gone from the server, moved out, or no longer
/// to be had), keywords changed, what came in, and what fell out of the window.
#[allow(clippy::too_many_arguments)]
async fn apply<H: Http>(
    c: &Client<H>,
    st: &mut State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    opts: &SyncOptions,
    fs: &mut FolderState,
    ch: &changes::Changes,
    now: &HashMap<String, Option<Flags>>,
    report: &mut SyncReport,
) -> Result<()> {
    // Left: gone, moved out (`None`), or changed and then not found.
    let leaving: HashSet<u32> =
        ch.gone.iter().chain(ch.touched.iter().filter(|id| now.get(*id).is_none_or(Option::is_none))).filter_map(|id| st.number_of(id)).collect();
    let (kept, left): (Vec<SharedSummary>, Vec<SharedSummary>) =
        std::mem::take(&mut fs.messages).into_iter().partition(|m| !leaving.contains(&m.key.uid));
    fs.messages = kept;
    // Keywords changed.
    for m in &mut fs.messages {
        if let Some(Some(f)) = st.id(m.key.uid).and_then(|id| now.get(id))
            && m.flags != *f
        {
            SharedSummary::make_mut(m).flags = f.clone();
            report.changed += 1;
        }
    }
    // Came in: in the mailbox now and not in the list.
    let mut listed: HashSet<u32> = fs.messages.iter().map(|m| m.key.uid).collect();
    let mut new: Vec<&String> =
        now.iter().filter(|(id, f)| f.is_some() && st.number_of(id).is_none_or(|n| !listed.contains(&n))).map(|(id, _)| id).collect();
    new.sort();
    let new: Vec<String> = new.into_iter().cloned().collect();
    for e in c.headers(&new).await? {
        let Some(id) = e.get("id").and_then(Value::as_str) else { continue };
        let key = MessageKey { account: account.to_string(), folder: folder.to_string(), validity: VALIDITY, uid: st.number(id) };
        if !listed.insert(key.uid) {
            continue;
        }
        fs.messages.push(email_summary(&e, key).into());
        report.new += 1;
    }
    sort_newest_first(&mut fs.messages);
    // Past the window: out of the cache, unless a search of the server found it (kept while the
    // mailbox has it, as a whole listing keeps it).
    let found: HashSet<u32> = st.found.get(folder).map(|f| f.iter().copied().collect()).unwrap_or_default();
    let mut place = 0usize;
    let (kept, past): (Vec<SharedSummary>, Vec<SharedSummary>) = std::mem::take(&mut fs.messages).into_iter().partition(|m| {
        place += 1;
        place <= opts.window || found.contains(&m.key.uid)
    });
    fs.messages = kept;
    let out: Vec<&SharedSummary> = left.iter().chain(past.iter()).collect();
    report.removed = out.len();
    if_kept(store, account, seen, || {
        out.iter().for_each(|m| store.remove_body(&m.key));
        Ok(())
    })?;
    st.keep_found(folder, |n| listed.contains(&n) && !leaving.contains(&n));
    fs.uid_next = fs.messages.iter().map(|m| m.key.uid).max().unwrap_or(0).saturating_add(1);
    if_kept(store, account, seen, || store.save_folder(account, folder, fs))?;
    Ok(())
}
