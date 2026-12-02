//! Clearing retained messages on the broker.
//!
//! - A single topic clears immediately (no dialog).
//! - A whole branch asks first, in an in-app window styled like the rest of the UI; very
//!   large branches also require typing the count.
//!
//! UI code calls [`request_topic`] / [`request_branch`]; the app loop calls [`poll`] once
//! per frame (it draws the confirmation and runs the queued work).

use crate::mqtt::session::{SessionManager, SessionState};
use crate::ui::theme;
use eframe::egui::{self, RichText};

/// Branch clears above this many topics get a stronger warning.
const WARN_BRANCH: usize = 100;
/// Branch clears above this many topics require typing the count.
const LARGE_BRANCH: usize = 1000;
/// Topics listed by name in the confirmation.
const LIST_MAX: usize = 10;

#[derive(Clone, Debug)]
struct BranchConfirm {
    profile_id: String,
    profile_name: String,
    branch: String,
    topics: Vec<String>,
    typed: String,
}

#[derive(Clone, Debug)]
struct TopicNow {
    profile_id: String,
    profile_name: String,
    topic: String,
}

fn branch_key() -> egui::Id {
    egui::Id::unique("clear_retained_branch_confirm")
}

fn topic_key() -> egui::Id {
    egui::Id::unique("clear_retained_topic_now")
}

fn is_connected(sessions: &SessionManager, profile_id: &str) -> bool {
    sessions
        .open
        .get(profile_id)
        .is_some_and(|s| s.state == SessionState::Connected)
}

/// Clear one retained topic right away (runs on the next frame's [`poll`]).
pub fn request_topic(ctx: &egui::Context, profile_id: &str, profile_name: &str, topic: &str) {
    ctx.data_mut(|d| {
        d.insert_temp(
            topic_key(),
            TopicNow {
                profile_id: profile_id.to_string(),
                profile_name: profile_name.to_string(),
                topic: topic.to_string(),
            },
        )
    });
    ctx.request_repaint();
}

/// Ask to clear every retained topic at or under `branch`. Returns an error message when
/// there is nothing to clear or the broker isn't connected.
pub fn request_branch(
    ctx: &egui::Context,
    sessions: &SessionManager,
    profile_id: &str,
    profile_name: &str,
    branch: &str,
) -> Result<(), String> {
    if !is_connected(sessions, profile_id) {
        return Err("Connect to the broker first".into());
    }
    if sessions.clear_job_running(profile_id) {
        return Err("A clear-retained job is already running for this broker".into());
    }
    let topics = sessions
        .open
        .get(profile_id)
        .map(|s| s.topic_tree.root.clearable_leaves_under(branch))
        .unwrap_or_default();
    if topics.is_empty() {
        return Err(format!("No topics with a value under {branch}/#"));
    }
    ctx.data_mut(|d| {
        d.insert_temp(
            branch_key(),
            BranchConfirm {
                profile_id: profile_id.to_string(),
                profile_name: profile_name.to_string(),
                branch: branch.to_string(),
                topics,
                typed: String::new(),
            },
        )
    });
    ctx.request_repaint();
    Ok(())
}

/// Run queued single-topic clears and draw / resolve the branch confirmation.
pub fn poll(ctx: &egui::Context, sessions: &mut SessionManager, status: &mut String) {
    if let Some(t) = ctx.data(|d| d.get_temp::<TopicNow>(topic_key())) {
        ctx.data_mut(|d| d.remove::<TopicNow>(topic_key()));
        *status = match sessions.clear_retained(&t.profile_id, &t.topic) {
            Ok(()) => format!("Cleared retained → {} {}", t.profile_name, t.topic),
            Err(e) => format!("Clear retained failed: {e}"),
        };
    }

    let Some(mut c) = ctx.data(|d| d.get_temp::<BranchConfirm>(branch_key())) else {
        return;
    };
    let n = c.topics.len();
    let large = n > LARGE_BRANCH;
    let t = theme::chrome();
    let danger = theme::danger(&t);

    let mut confirm = false;
    let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Window::new("Clear retained in branch")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(
                RichText::new(format!(
                    "Clear retained on {n} topic{} under {}/# on {}?",
                    if n == 1 { "" } else { "s" },
                    c.branch,
                    c.profile_name,
                ))
                .strong(),
            );
            ui.add_space(4.0);
            for topic in c.topics.iter().take(LIST_MAX) {
                ui.label(RichText::new(topic).monospace().small());
            }
            if n > LIST_MAX {
                ui.weak(format!("…and {} more", n - LIST_MAX));
            }
            ui.add_space(6.0);
            if n > WARN_BRANCH {
                ui.label(
                    RichText::new("Large clear — retained values can't be recovered.")
                        .color(danger),
                );
            }
            ui.weak(
                "Publishes an empty retained message to each topic TopicBench has seen. If a \
                 device keeps republishing, the values will come back.",
            );
            if large {
                ui.add_space(6.0);
                ui.label(format!("Type {n} to confirm:"));
                ui.add(egui::TextEdit::singleline(&mut c.typed).desired_width(120.0));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = !large || c.typed.trim() == n.to_string();
                if ui
                    .add_enabled(
                        ready,
                        egui::Button::new(RichText::new("Clear").color(danger)),
                    )
                    .clicked()
                {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });

    if confirm {
        ctx.data_mut(|d| d.remove::<BranchConfirm>(branch_key()));
        *status = match sessions.clear_retained_branch(&c.profile_id, &c.branch, c.topics) {
            Ok(n) => format!(
                "Clearing {n} retained under {}/# on {}…",
                c.branch, c.profile_name
            ),
            Err(e) => format!("Clear retained failed: {e}"),
        };
    } else if cancel {
        ctx.data_mut(|d| d.remove::<BranchConfirm>(branch_key()));
    } else {
        // Persist typed text between frames.
        ctx.data_mut(|d| d.insert_temp(branch_key(), c));
    }
}
