//! Options' Matters card: the Deskwork linker, which says which of the firm's matters each
//! message of a JMAP account is on and files them by hand. Its address, who signs in and the
//! password (kept in the system keychain, never shown again once saved).

use super::*;

/// What's being typed in the card.
#[derive(Clone, Default)]
struct Draft {
    url: String,
    user: String,
    password: String,
    /// The saved address and user it started from: changed elsewhere, it starts again.
    from: (String, String),
}

pub(super) fn matters(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let about = tl!(
        "Show which of the firm's matters each message is on, and file messages to matters, with the Deskwork linker. For JMAP accounts. Nothing is asked until a message is shown, and the linker gets only the message's id and the matter."
    );
    card(ui, t, tl!("Matters"), Some(about), |ui| {
        let id = egui::Id::unique("options-matters-draft");
        let m = &s.prefs.matters;
        let mut d: Draft = ui.data(|x| x.get_temp(id)).unwrap_or_default();
        let saved = (m.url.clone(), m.user.clone());
        if d.from != saved {
            (d.url, d.user) = saved.clone();
            d.from = saved;
        }
        setting(ui, t, true, tl!("Linker address"), Some(tl!("Such as https://deskwork-linker.example")), |ui| {
            ui.add(crate::widgets::line_edit(&mut d.url).desired_width(320.0));
        });
        setting(ui, t, false, tl!("User"), Some(tl!("Who signs in to the linker; empty, deskwork")), |ui| {
            ui.add(crate::widgets::line_edit(&mut d.user).hint_text(mailcraft_engine::model::matters::DEFAULT_USER).desired_width(320.0));
        });
        let password_about = if m.has_password {
            tl!("A password is kept in the system keychain. Type another to change it.")
        } else {
            tl!("It's kept in the system keychain.")
        };
        setting(ui, t, false, tl!("Password"), Some(password_about), |ui| {
            ui.set_max_width(320.0);
            crate::widgets::password_field(ui, &mut d.password, "");
        });
        ui.add_space(crate::sizes::GAP_S);
        ui.horizontal(|ui| {
            let changed = d.url.trim() != m.url || d.user.trim() != m.user || !d.password.trim().is_empty();
            if ui.add_enabled(changed, egui::Button::new(tl!("Save"))).clicked() {
                let mut v = json!({"url": d.url.trim(), "user": d.user.trim()});
                if !d.password.trim().is_empty() {
                    v["password"] = json!(d.password.trim());
                }
                acts.push(Action::Run("matters.setLinker", v));
                d.password.clear();
            }
            if m.has_password && ui.button(tl!("Forget the password")).clicked() {
                acts.push(Action::Run("matters.setLinker", json!({"url": m.url, "user": m.user, "password": ""})));
            }
            if m.linker().is_set() && ui.button(tl!("Turn off")).on_hover_text(tl!("Forget the linker and its password")).clicked() {
                acts.push(Action::Run("matters.setLinker", json!({"url": "", "user": "", "password": ""})));
                (d.url, d.user) = (String::new(), String::new());
            }
        });
        ui.data_mut(|x| x.insert_temp(id, d));
    });
}
