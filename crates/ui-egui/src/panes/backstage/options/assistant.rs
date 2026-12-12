//! Options' AI card: the assistant's server (its address, its model and, for one that asks for
//! it, its key, kept in the system keychain), and the person's own prompts for the writing tools
//! and Ask AI. What it's typed is held in the window's memory until it's saved; the key is
//! never shown again once saved.

use super::*;

/// What's being typed in the card.
#[derive(Clone, Default)]
struct Draft {
    url: String,
    model: String,
    language: String,
    key: String,
    name: String,
    prompt: String,
    /// The saved address, model and language it started from: changed elsewhere, it starts again.
    from: (String, String, String),
}

pub(super) fn assistant(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let about = tl!(
        "Summarize conversations, suggest replies, explain text and help with what you write, with an AI server you set up. Any server with the OpenAI chat API works, such as Ollama or LM Studio on this computer, or a hosted one with its key. Nothing is sent until you use one of these, and the server gets only what you use it on."
    );
    card(ui, t, tl!("AI"), Some(about), |ui| {
        let id = egui::Id::unique("options-ai-draft");
        let a = &s.prefs.ai;
        let mut d: Draft = ui.data(|m| m.get_temp(id)).unwrap_or_default();
        let saved = (a.url.clone(), a.model.clone(), a.language.clone());
        if d.from != saved {
            (d.url, d.model, d.language) = saved.clone();
            d.from = saved;
        }
        let address = tl!("Such as http://localhost:11434 for Ollama, or http://localhost:1234/v1 for LM Studio");
        setting(ui, t, true, tl!("Server address"), Some(address), |ui| {
            ui.add(crate::widgets::line_edit(&mut d.url).desired_width(320.0));
        });
        setting(ui, t, false, tl!("Model"), Some(tl!("As the server names it, such as llama3.2")), |ui| {
            ui.add(crate::widgets::line_edit(&mut d.model).desired_width(320.0));
        });
        let language =
            tl!("What it writes in, with its spelling, such as British English or Deutsch. Mail in another language is answered in that language.");
        setting(ui, t, false, tl!("Language"), Some(language), |ui| {
            ui.add(crate::widgets::line_edit(&mut d.language).hint_text(mailcraft_engine::model::ai::DEFAULT_LANGUAGE).desired_width(320.0));
        });
        let key_about = if a.has_key {
            tl!("A key is kept in the system keychain. Type another to change it.")
        } else {
            tl!("Only for a server that asks for one. It's kept in the system keychain.")
        };
        setting(ui, t, false, tl!("Key"), Some(key_about), |ui| {
            ui.set_max_width(320.0);
            crate::widgets::password_field(ui, &mut d.key, "");
        });
        ui.add_space(crate::sizes::GAP_S);
        ui.horizontal(|ui| {
            let changed = d.url.trim() != a.url || d.model.trim() != a.model || d.language.trim() != a.language || !d.key.trim().is_empty();
            if ui.add_enabled(changed, egui::Button::new(tl!("Save"))).clicked() {
                let mut v = json!({"url": d.url.trim(), "model": d.model.trim(), "language": d.language.trim()});
                if !d.key.trim().is_empty() {
                    v["key"] = json!(d.key.trim());
                }
                acts.push(Action::Run("ai.setServer", v));
                d.key.clear();
            }
            if a.has_key && ui.button(tl!("Forget the key")).clicked() {
                acts.push(Action::Run("ai.setServer", json!({"url": a.url, "model": a.model, "key": ""})));
            }
            if a.server().is_set() && ui.button(tl!("Turn off")).on_hover_text(tl!("Forget the server, its model and its key")).clicked() {
                acts.push(Action::Run("ai.setServer", json!({"url": "", "model": "", "key": ""})));
                (d.url, d.model) = (String::new(), String::new());
            }
        });
        let prompts_about = tl!(
            "Each has a name for the menus and what it asks for, such as Shorter: Make it shorter, keeping what matters. They're in the writing tools and in Ask AI."
        );
        setting(ui, t, false, tl!("Your prompts"), Some(prompts_about), |_| {});
        let listed = |p: &mailcraft_engine::AiPrompt| json!({"name": p.name, "prompt": p.prompt});
        for (i, p) in a.prompts.iter().enumerate() {
            ui.horizontal(|ui| {
                if widgets::tiny_icon_button(ui, Icon::Delete, tl!("Delete prompt"), t).clicked() {
                    let rest: Vec<serde_json::Value> = a.prompts.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, p)| listed(p)).collect();
                    acts.push(Action::Run("ai.setPrompts", json!({"prompts": rest})));
                }
                ui.label(RichText::new(&p.name).strong());
                ui.label(RichText::new(widgets::shorten(&p.prompt, 80)).color(t.dim));
            });
        }
        ui.horizontal(|ui| {
            ui.add(crate::widgets::line_edit(&mut d.name).hint_text(tl!("Name")).desired_width(120.0));
            ui.add(crate::widgets::line_edit(&mut d.prompt).hint_text(tl!("What it asks for")).desired_width(300.0));
            let ready = !d.name.trim().is_empty() && !d.prompt.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new(tl!("Add prompt"))).clicked() {
                let mut all: Vec<serde_json::Value> = a.prompts.iter().map(listed).collect();
                all.push(json!({"name": d.name.trim(), "prompt": d.prompt.trim()}));
                acts.push(Action::Run("ai.setPrompts", json!({"prompts": all})));
                (d.name, d.prompt) = (String::new(), String::new());
            }
        });
        ui.data_mut(|m| m.insert_temp(id, d));
    });
}
