//! The assistant's panel over a message (File › Options › AI): its summary of the conversation,
//! with what to do next and a reply to start from; replies to pick from; or its answer about text
//! picked in the message. It says it's written by AI, says when a message tries to instruct an
//! AI, and lists what the summary has that the messages don't, not to be trusted.

use mailcraft_engine::AiOutcome;

use super::*;

/// The panel, when one is shown over the message `key`.
pub(crate) fn assistant_panel(s: &Session, t: &Tokens, ui: &mut Ui, key: &MessageKey, acts: &mut Vec<Action>) {
    let Some((_, ask)) = s.ai_panel(key) else { return };
    egui::Frame::new()
        .fill(t.chrome)
        .stroke(egui::Stroke::new(1.0, t.border))
        .corner_radius(crate::sizes::SURFACE_RADIUS)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                icons::paint(ui.painter(), r, Icon::Info, t.dim);
                ui.label(RichText::new(tl!("Written by AI")).size(crate::sizes::CAPTION).color(t.dim));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::tiny_icon_button(ui, Icon::Close, tl!("Close"), t).clicked() {
                        acts.push(Action::Run("ai.closePanel", json!({})));
                    }
                });
            });
            ui.add_space(crate::sizes::GAP_S);
            outcome(t, ui, &ask.outcome, acts);
        });
    ui.add_space(crate::sizes::GAP_M);
}

fn outcome(t: &Tokens, ui: &mut Ui, outcome: &AiOutcome, acts: &mut Vec<Action>) {
    match outcome {
        AiOutcome::Asking => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tl!("Asking the AI server…")).color(t.dim));
            });
        }
        AiOutcome::Failed { error } => warning(t, ui, &tf!("The AI server couldn't answer: {error}", error = error)),
        AiOutcome::Summary { summary } => {
            if summary.instructs {
                warning(t, ui, tl!("A message here tries to give instructions to an AI. Check anything it asks for before acting on it."));
                ui.add_space(crate::sizes::GAP_S);
            }
            ui.add(egui::Label::new(&summary.summary).selectable(true));
            if !summary.to_do.is_empty() {
                ui.add_space(crate::sizes::GAP_S);
                ui.label(RichText::new(tl!("What to do next")).strong());
                ui.add(egui::Label::new(&summary.to_do).selectable(true));
            }
            if !summary.reply.is_empty() {
                ui.add_space(crate::sizes::GAP_S);
                ui.label(RichText::new(tl!("A reply you could send")).strong());
                ui.add(egui::Label::new(RichText::new(&summary.reply).italics()).selectable(true));
                if ui.button(tl!("Reply with this")).clicked() {
                    acts.push(Action::Run("ai.replyWith", json!({"text": summary.reply})));
                }
            }
            if summary.left_out > 0 {
                ui.add_space(crate::sizes::GAP_S);
                let n = summary.left_out.to_string();
                ui.label(
                    RichText::new(tf!("Summarized from the newest messages: {count} older ones left out.", count = n))
                        .size(crate::sizes::CAPTION)
                        .color(t.dim),
                );
            }
            if !summary.unsupported.is_empty() {
                ui.add_space(crate::sizes::GAP_S);
                warning(t, ui, tl!("The summary has these, and the messages don't. Don't trust them:"));
                for d in &summary.unsupported {
                    ui.label(RichText::new(format!("• {d}")).color(t.warn));
                }
            }
        }
        AiOutcome::Replies { replies } => {
            if replies.is_empty() {
                ui.label(RichText::new(tl!("The AI server suggested no replies.")).color(t.dim));
            } else {
                ui.label(RichText::new(tl!("Pick a reply to start from")).strong());
                for r in replies {
                    if ui.button(r).on_hover_text(tl!("Reply with this")).clicked() {
                        acts.push(Action::Run("ai.replyWith", json!({"text": r})));
                    }
                }
            }
        }
        AiOutcome::Answer { text } => {
            ui.add(egui::Label::new(text).selectable(true));
        }
        // The writing tools' answers go into the message being written, not here.
        AiOutcome::Rewritten { .. } => {}
    }
}

/// A line with the warning sign.
fn warning(t: &Tokens, ui: &mut Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        icons::paint(ui.painter(), r, Icon::Warning, t.warn);
        ui.label(RichText::new(text).color(t.text));
    });
}
