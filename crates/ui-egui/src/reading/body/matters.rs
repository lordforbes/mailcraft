//! Matters (Deskwork) over a message: the matters the linker says it's on, each with how it
//! came to be (strongest reason first), those filed by hand with a way to take them off; File to
//! matter, picking from the linker's matter numbers or typing one; and what came of the last
//! filing. Shown only once a linker is set up (File › Options › Matters), for a JMAP account's
//! messages; the message is looked up as it's shown.

use mailcraft_engine::model::matters::{self, How, OnMatter};
use mailcraft_engine::{FilingOutcome, MattersView};

use super::*;

/// The row of matters, when there's a linker for this message.
pub(crate) fn matters_row(s: &Session, t: &Tokens, ui: &mut Ui, key: &MessageKey, acts: &mut Vec<Action>) {
    let view = s.matters_on(key);
    if view == MattersView::Off {
        return;
    }
    if view == MattersView::NotAsked {
        acts.push(Action::Run("matters.lookup", json!({"key": key.to_id()})));
    }
    let on: Vec<&OnMatter> = match &view {
        MattersView::Known(f) => f.matters.iter().collect(),
        _ => Vec::new(),
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(crate::sizes::GAP_S, crate::sizes::GAP_S);
        for m in &on {
            chip(s, t, ui, key, m, acts);
        }
        match &view {
            MattersView::Asking | MattersView::NotAsked => {
                ui.spinner();
                ui.label(RichText::new(tl!("Looking up matters…")).size(crate::sizes::CAPTION).color(t.dim));
            }
            MattersView::Failed(e) => {
                ui.label(RichText::new(tf!("Matters unavailable: {error}", error = e)).size(crate::sizes::CAPTION).color(t.warn));
            }
            MattersView::Known(f) if f.matters.is_empty() => {
                let said = if !f.known {
                    tl!("The linker hasn't got this message")
                } else if f.contact {
                    tl!("Known contact · not on a matter yet")
                } else {
                    tl!("Unknown sender · needs review")
                };
                ui.label(RichText::new(said).size(crate::sizes::CAPTION).color(t.dim));
            }
            _ => {}
        }
        let taken: Vec<String> = on.iter().map(|m| m.reference.clone()).collect();
        file_button(s, t, ui, key, &taken, acts);
    });
    if let Some(said) = s.matters_said(key) {
        let (text, failed) = match said {
            FilingOutcome::On(m) => (tf!("Filed to {matter}. Its conversation follows.", matter = m), false),
            FilingOutcome::Off(m) => (tf!("Taken off {matter}.", matter = m), false),
            FilingOutcome::Failed { matter, file: true, error } => (tf!("Couldn't file to {matter}: {error}", matter = matter, error = error), true),
            FilingOutcome::Failed { matter, file: false, error } => {
                (tf!("Couldn't take it off {matter}: {error}", matter = matter, error = error), true)
            }
        };
        ui.label(RichText::new(text).size(crate::sizes::CAPTION).color(if failed { t.warn } else { t.dim }));
    }
    ui.add_space(crate::sizes::GAP_M);
}

/// Why a message is on a matter, in words.
fn how(m: &OnMatter) -> String {
    match (m.how, m.by.as_deref()) {
        (How::Manual, Some(by)) => tf!("filed by hand by {who}", who = by),
        (How::Manual, None) => tl!("filed by hand").to_string(),
        (How::Tag, _) => tl!("matter number in the subject").to_string(),
        (How::Person, _) => tl!("matched by sender address").to_string(),
        (How::Source, _) => tl!("filed by its app").to_string(),
        (How::Thread, _) => tl!("same conversation").to_string(),
        (How::Match, _) => tl!("matched by address").to_string(),
        (How::Agent, _) => tl!("linked by Legwork").to_string(),
        (How::Linked, _) => tl!("linked").to_string(),
    }
}

/// A matter's number, and its title after it when the linker said one.
fn titled(reference: &str, title: Option<&str>) -> String {
    match title {
        Some(t) => format!("{reference} · {t}"),
        None => reference.to_string(),
    }
}

/// One matter: its number (and title) and how, a lock when it's privileged, and × to take off one filed by
/// hand.
fn chip(s: &Session, t: &Tokens, ui: &mut Ui, key: &MessageKey, m: &OnMatter, acts: &mut Vec<Action>) {
    let fill = if m.privileged { t.warn.gamma_multiply(0.16) } else { t.accent.gamma_multiply(0.16) };
    egui::Frame::new().fill(fill).corner_radius(10).inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if m.privileged {
                let (r, resp) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                icons::paint(ui.painter(), r, Icon::Lock, t.text);
                resp.on_hover_text(tl!("Privileged"));
            }
            ui.label(RichText::new(titled(&m.reference, m.title.as_deref())).size(crate::sizes::CAPTION).strong());
            ui.label(RichText::new(format!("· {}", how(m))).size(crate::sizes::CAPTION).color(t.dim));
            if m.by_hand {
                if s.matters_filing(key, &m.reference) {
                    ui.spinner();
                } else if widgets::tiny_icon_button(ui, Icon::Close, &tf!("Take this message off {matter}", matter = m.reference), t).clicked() {
                    acts.push(Action::Run("matters.unfile", json!({"key": key.to_id(), "matter": m.reference})));
                }
            }
        });
    });
}

/// File to matter: what's typed (kept in the window's memory while the picker is open) narrows
/// the linker's matter numbers; one picked, or a number typed, is filed.
fn file_button(s: &Session, t: &Tokens, ui: &mut Ui, key: &MessageKey, taken: &[String], acts: &mut Vec<Action>) {
    let r = widgets::pill_button(ui, Icon::Folder, "File to matter", t);
    let id = egui::Id::unique(("matters-typed", key.to_id()));
    if r.clicked() {
        acts.push(Action::Run("matters.list", json!({"q": ""})));
    }
    crate::menus::drop_down(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(260.0);
        let mut typed: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let edit = ui.add(widgets::line_edit(&mut typed).hint_text(tl!("Matter number, such as M-1042")).desired_width(240.0));
        if edit.changed() {
            acts.push(Action::Run("matters.list", json!({"q": typed.trim()})));
        }
        let mut chosen: Option<String> = None;
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            chosen = matters::tidy_ref(&typed);
        }
        ui.add_space(crate::sizes::GAP_S);
        let m = &s.matters;
        if m.listing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tl!("Looking up matters…")).color(t.dim));
            });
        } else if let Some(e) = &m.list_error {
            ui.label(RichText::new(tf!("Matters unavailable: {error}", error = e)).color(t.warn));
        }
        let shown: Vec<_> = m.list.iter().filter(|x| !taken.contains(&x.reference)).take(12).collect();
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for x in &shown {
                let name = titled(&x.reference, x.title.as_deref());
                let label = if x.privileged { format!("{name} · {}", tl!("Privileged")) } else { name };
                if ui.add(egui::Button::new(label).frame(false)).clicked() {
                    chosen = Some(x.reference.clone());
                }
            }
        });
        if !m.listing && shown.is_empty() && m.list_error.is_none() {
            ui.label(RichText::new(tl!("No matters match")).color(t.dim));
        }
        if let Some(r) = matters::tidy_ref(&typed).filter(|r| !shown.iter().any(|x| &x.reference == r) && !taken.contains(r)) {
            ui.separator();
            if ui.button(tf!("File to {matter}", matter = r)).clicked() {
                chosen = Some(r);
            }
        }
        match chosen {
            Some(matter) => {
                acts.push(Action::Run("matters.file", json!({"key": key.to_id(), "matter": matter})));
                ui.data_mut(|d| d.remove::<String>(id));
                ui.close();
            }
            None => {
                ui.data_mut(|d| d.insert_temp(id, typed));
            }
        }
    });
}
