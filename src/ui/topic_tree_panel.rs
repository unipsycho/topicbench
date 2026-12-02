//! Topic hierarchy grouped per connected broker/profile.
//! Per-broker trees can pop out to their own OS window (egui viewport).

use crate::mqtt::pins::PinBoard;
use crate::mqtt::profile::ProfileStore;
use crate::mqtt::publish::PublishFromTree;
use crate::mqtt::session::{SessionManager, SessionState};
use crate::mqtt::settings::TopicTreeExpandMode;
use crate::mqtt::topic_tree::TopicNode;
use crate::ui::flash;
use crate::ui::hover_tip;
use crate::ui::icons::{
    self, IconSet, CHROME_ACCENT_BORDER, CHROME_MUTED, TINY_ICON,
};
use crate::ui::json_view;
use crate::ui::search_bar::SearchFilter;
use crate::ui::shortcuts;
use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, ViewportBuilder, ViewportClass};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Stay on the same row this long before a payload hover popup opens.
const TREE_HOVER_DELAY: Duration = Duration::from_millis(500);

/// Exclusive temp key for the one open tree payload/topic tip.
static SHOW_RATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Mirror of `AppSettings::show_message_rates` (set by the app each frame).
pub fn set_show_rates(on: bool) {
    SHOW_RATES.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `12/s`, `0.3/s`, `1.2k/s` — `None` when idle or rates are hidden.
fn rate_text(rate: f32) -> Option<String> {
    if !SHOW_RATES.load(std::sync::atomic::Ordering::Relaxed)
        || rate < crate::mqtt::topic_tree::RATE_MIN_SHOWN
    {
        return None;
    }
    Some(if rate >= 1000.0 {
        format!("{:.1}k/s", rate / 1000.0)
    } else if rate >= 10.0 {
        format!("{rate:.0}/s")
    } else {
        format!("{rate:.1}/s")
    })
}

/// Muted rate label (RTL slot in leaf rows, inline on folder headers).
fn rate_label(ui: &mut egui::Ui, rate: f32) {
    let Some(text) = rate_text(rate) else {
        return;
    };
    let small = egui::TextStyle::Small.resolve(ui.style());
    let font = FontId::monospace((small.size * 0.95).max(8.0));
    let resp = ui.add(
        egui::Label::new(RichText::new(text).font(font).color(CHROME_MUTED()))
            .selectable(false),
    );
    let _ = hover_tip::attach_at_pointer(
        resp,
        "Messages per second over the last ~5 s, including all subtopics",
    );
}

fn hover_active_key() -> egui::Id {
    egui::Id::unique("topic_tree_hover_active")
}

/// Drop any open tree tip (call when Settings / Shortcuts modal opens).
pub fn dismiss_hover_tips(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<egui::Id>(hover_active_key());
    });
}

/// What a topic-tree right-click menu asked for (applied after the row is drawn).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuChoice {
    CopyTopic,
    CopyFilter,
    CopyPayload,
    ToggleSticky,
    Publish,
    ClearRetained,
    ClearRetainedBranch,
    ExpandAll,
    CollapseAll,
    ToggleBookmark,
    Remove,
}

/// Actions that need `&mut SessionManager`, run after the tree borrow ends.
#[derive(Clone, Debug)]
enum TreeDeferred {
    Remove { profile_id: String, topic: String },
    ClearBranch { profile_id: String, profile_name: String, branch: String },
}

fn deferred_key() -> egui::Id {
    egui::Id::unique("topic_tree_menu_deferred")
}

fn defer(ctx: &egui::Context, action: TreeDeferred) {
    ctx.data_mut(|d| d.insert_temp(deferred_key(), action));
}

/// Apply a deferred menu action for this broker (called after `draw_node`).
fn apply_deferred(
    ctx: &egui::Context,
    profile_id: &str,
    sessions: &mut SessionManager,
    pins: &mut PinBoard,
    status: &mut String,
) {
    let Some(action) = ctx.data(|d| d.get_temp::<TreeDeferred>(deferred_key())) else {
        return;
    };
    let pid = match &action {
        TreeDeferred::Remove { profile_id, .. } | TreeDeferred::ClearBranch { profile_id, .. } => {
            profile_id.clone()
        }
    };
    if pid != profile_id {
        return;
    }
    ctx.data_mut(|d| d.remove::<TreeDeferred>(deferred_key()));
    match action {
        TreeDeferred::Remove { profile_id, topic } => {
            if pins
                .last_tree_focus
                .as_ref()
                .is_some_and(|(p, _, t)| *p == profile_id && (t == &topic || t.starts_with(&format!("{topic}/"))))
            {
                pins.last_tree_focus = None;
            }
            if let Some(session) = sessions.open.get_mut(&profile_id) {
                *status = if session.topic_tree.remove_hierarchy(&topic) {
                    format!("Removed from tree (local only): {topic}")
                } else {
                    format!("Topic not in tree: {topic}")
                };
            }
        }
        TreeDeferred::ClearBranch {
            profile_id,
            profile_name,
            branch,
        } => {
            if let Err(e) = crate::ui::clear_retained::request_branch(
                ctx,
                sessions,
                &profile_id,
                &profile_name,
                &branch,
            ) {
                *status = e;
            }
        }
    }
}

/// Right-click menu for a topic that carries a payload (leaf, or a folder's own value row).
fn leaf_menu(
    ui: &mut egui::Ui,
    sticky: bool,
    retained: bool,
    has_payload: bool,
    bookmarked: Option<bool>,
) -> Option<MenuChoice> {
    dismiss_hover_tips(ui.ctx());
    let mut pick = None;
    if ui.button("Copy topic").clicked() {
        pick = Some(MenuChoice::CopyTopic);
    }
    if ui.add_enabled(has_payload, egui::Button::new("Copy payload")).clicked() {
        pick = Some(MenuChoice::CopyPayload);
    }
    ui.separator();
    if ui.button(if sticky { "Remove sticky" } else { "Pin sticky" }).clicked() {
        pick = Some(MenuChoice::ToggleSticky);
    }
    if let Some(b) = bookmarked {
        if ui.button(if b { "Remove bookmark" } else { "Add bookmark" }).clicked() {
            pick = Some(MenuChoice::ToggleBookmark);
        }
    }
    if ui.button("Publish to this topic…").clicked() {
        pick = Some(MenuChoice::Publish);
    }
    ui.separator();
    let clear = ui.add_enabled(retained, egui::Button::new("Clear retained on broker"));
    let clear = if retained {
        clear
    } else {
        clear.on_disabled_hover_text("Last message on this topic wasn't retained")
    };
    if clear.clicked() {
        pick = Some(MenuChoice::ClearRetained);
    }
    if ui.button("Remove from tree (local only)").clicked() {
        pick = Some(MenuChoice::Remove);
    }
    if pick.is_some() {
        ui.close();
    }
    pick
}

/// Right-click menu for a folder (branch) header.
fn branch_menu(ui: &mut egui::Ui, retained_count: usize, bookmarked: Option<bool>) -> Option<MenuChoice> {
    dismiss_hover_tips(ui.ctx());
    let mut pick = None;
    if ui.button("Copy topic path").clicked() {
        pick = Some(MenuChoice::CopyTopic);
    }
    if ui.button("Copy as filter (path/#)").clicked() {
        pick = Some(MenuChoice::CopyFilter);
    }
    ui.separator();
    if ui.button("Expand all").clicked() {
        pick = Some(MenuChoice::ExpandAll);
    }
    if ui.button("Collapse all").clicked() {
        pick = Some(MenuChoice::CollapseAll);
    }
    if let Some(b) = bookmarked {
        if ui.button(if b { "Remove bookmark" } else { "Add bookmark" }).clicked() {
            pick = Some(MenuChoice::ToggleBookmark);
        }
    }
    ui.separator();
    let label = if retained_count > 0 {
        format!("Clear retained in branch ({retained_count})…")
    } else {
        "Clear retained in branch…".to_string()
    };
    let clear = ui.add_enabled(retained_count > 0, egui::Button::new(label));
    let clear = if retained_count > 0 {
        clear
    } else {
        clear.on_disabled_hover_text("No retained messages seen under this branch")
    };
    if clear.clicked() {
        pick = Some(MenuChoice::ClearRetainedBranch);
    }
    if ui.button("Remove branch from tree (local only)").clicked() {
        pick = Some(MenuChoice::Remove);
    }
    if pick.is_some() {
        ui.close();
    }
    pick
}

/// Soft fill behind the selected tree row (Payload panel target).
fn select_fill() -> Color32 {
    crate::ui::icons::CHROME_SELECT_WASH()
}

/// Row-action glyph visibility at rest (full on row hover / when active).
const QUIET_ICON_VIS: f32 = 0.32;

#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut egui::Ui,
    sessions: &mut SessionManager,
    profiles: &mut ProfileStore,
    pins: &mut PinBoard,
    expand_mode: TopicTreeExpandMode,
    icons: &IconSet,
    filter: &mut SearchFilter,
    focus_search: &mut bool,
    status: &mut String,
    // Set when a leaf/payload row is double-clicked → open Publish and fill form.
    publish_from_tree: &mut Option<PublishFromTree>,
    // Profile ids whose topic tree is shown in a floating OS window.
    undocked: &mut HashSet<String>,
    bookmarks: &mut crate::pro::bookmarks::BookmarksStore,
    color_rules: &crate::pro::color_rules::ColorRulesStore,
    scroll_to: &mut Option<(String, String)>,
    recordings: &mut crate::pro::recording::RecordingStore,
    tree_export_open: &mut bool,
    tree_import: &mut TreeImportUi,
) {
    // Hide Import/Export entirely when unlicensed (same rule as Pro ribbon).
    let export_ok = crate::pro::has(crate::pro::Entitlement::TreeExport);
    icons::section_header_bar(ui, |ui| {
        icons::section_icon(ui, icons, "topic_tree");
        icons::section_title(ui, "Topic tree");
        icons::section_help(
            ui,
            "Topic tree — every topic seen on your connected brokers, nested by path.\n\n\
             Click a topic to select it for the Payload panel. Double-click a parent to \
             expand or collapse it. Double-click a topic or payload row to fill the Publish form.\n\n\
             Pin topics as sticky from their row to keep them in Sticky topics.",
        );
        if export_ok {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // Far right: Import then Export (RTL → Export appears rightmost).
                if icons
                    .tiny_header(ui, "export", false, "Export topic tree JSON")
                    .clicked()
                {
                    *tree_export_open = true;
                }
                if icons
                    .tiny_header(ui, "import", false, "Import topic tree JSON (republish)")
                    .clicked()
                {
                    tree_import.open = true;
                    if tree_import.target_id.is_empty() {
                        tree_import.target_id = default_import_target(sessions, profiles, pins);
                    }
                }
            });
        }
    });
    // Topic filter lives under the section header, above broker/tree rows.
    ui.add_space(4.0);
    crate::ui::search_bar::draw(ui, filter, focus_search);
    ui.add_space(6.0);

    // Only currently connected brokers — disconnected sessions are cleared on Disconnect.
    // Broker roots follow Profiles list order (profiles.json array / ProfileStore.order).
    let connected_ids: Vec<String> = connected_profile_ids(sessions, profiles);
    // Keep undocked flags across disconnect/reconnect (session restore); drop deleted profiles.
    undocked.retain(|id| profiles.profiles.contains_key(id));

    if connected_ids.is_empty() {
        ui.weak("Connect a profile and subscribe to see topics.");
        return;
    }

    let now = Instant::now();

    for profile_id in connected_ids {
        draw_broker_block(
            ui,
            &profile_id,
            sessions,
            profiles,
            pins,
            expand_mode,
            icons,
            filter,
            status,
            publish_from_tree,
            undocked,
            now,
            false, // docked panel: undock button pops out
            bookmarks,
            color_rules,
            scroll_to,
            recordings,
        );
    }
}

/// Floating OS windows for each undocked broker tree (call every frame while any are open).
#[allow(clippy::too_many_arguments)]
pub fn draw_undocked_viewports(
    ctx: &egui::Context,
    sessions: &mut SessionManager,
    profiles: &mut ProfileStore,
    pins: &mut PinBoard,
    expand_mode: TopicTreeExpandMode,
    icons: &IconSet,
    filter: &mut SearchFilter,
    status: &mut String,
    publish_from_tree: &mut Option<PublishFromTree>,
    undocked: &mut HashSet<String>,
    bookmarks: &mut crate::pro::bookmarks::BookmarksStore,
    color_rules: &crate::pro::color_rules::ColorRulesStore,
    scroll_to: &mut Option<(String, String)>,
    recordings: &mut crate::pro::recording::RecordingStore,
    builder_seeds: &mut std::collections::HashMap<String, crate::mqtt::window_geom::WinGeom>,
    saved_geoms: &mut std::collections::BTreeMap<String, crate::mqtt::window_geom::WinGeom>,
    geom_dirty: &mut bool,
) {
    let connected = connected_profile_ids(sessions, profiles);
    // Keep undocked across disconnect so quit+relaunch / reconnect restores pop-outs.
    undocked.retain(|id| profiles.profiles.contains_key(id));
    builder_seeds.retain(|id, _| undocked.contains(id));
    // Only spawn OS windows for brokers that are connected right now.
    let ids: Vec<String> = undocked
        .iter()
        .filter(|id| connected.iter().any(|c| c == *id))
        .cloned()
        .collect();
    let now = Instant::now();
    const MIN: [f32; 2] = [140.0, 200.0];
    const DEFAULT: [f32; 2] = [440.0, 560.0];

    for profile_id in ids {
        let profile_name = sessions
            .open
            .get(&profile_id)
            .map(|s| s.profile_name.clone())
            .or_else(|| {
                profiles
                    .profiles
                    .get(&profile_id)
                    .map(|p| p.name.clone())
            })
            .unwrap_or_else(|| profile_id.clone());
        let title = format!("Topic tree — {profile_name}");
        let vp_id = egui::ViewportId::from_hash_of(("topic_tree_pop", profile_id.as_str()));
        let mut dock_requested = false;
        let seed = *builder_seeds.entry(profile_id.clone()).or_insert_with(|| {
            saved_geoms
                .get(&profile_id)
                .copied()
                .unwrap_or_else(|| crate::mqtt::window_geom::WinGeom::size(DEFAULT[0], DEFAULT[1]))
        });

        ctx.show_viewport_immediate(
            vp_id,
            seed.apply(ViewportBuilder::default().with_title(title.clone()), MIN)
                // Half of prior 280 — matches docked central column shrink goal.
                .with_min_inner_size(MIN),
            |ctx, class| {
                let mut body = |ui: &mut egui::Ui| {
                    draw_broker_block(
                        ui,
                        &profile_id,
                        sessions,
                        profiles,
                        pins,
                        expand_mode,
                        icons,
                        filter,
                        status,
                        publish_from_tree,
                        undocked,
                        now,
                        true, // floating: dock button restores
                        bookmarks,
                        color_rules,
                        scroll_to,
                        recordings,
                    );
                };

                match class {
                    ViewportClass::EmbeddedWindow => {
                        // Backend cannot spawn real windows — fall back to an egui Window.
                        egui::Window::new(&title)
                            .id(egui::Id::unique(("topic_tree_pop_win", profile_id.as_str())))
                            .default_size([440.0, 560.0])
                            .show(ctx, |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt(("topic_tree_pop_scroll", profile_id.as_str()))
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| body(ui));
                            });
                    }
                    _ => {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt(("topic_tree_pop_scroll", profile_id.as_str()))
                                .auto_shrink([false, false])
                                .show(ui, |ui| body(ui));
                        });
                    }
                }

                if ctx.input(|i| i.viewport().close_requested()) {
                    dock_requested = true;
                }
                if let Some(g) = crate::mqtt::window_geom::capture(ctx) {
                    let mut slot = saved_geoms.get(&profile_id).copied();
                    if crate::mqtt::window_geom::sync_slot(&mut slot, g, MIN) {
                        if let Some(g) = slot {
                            saved_geoms.insert(profile_id.clone(), g);
                            *geom_dirty = true;
                        }
                    }
                }
            },
        );

        if dock_requested {
            undocked.remove(&profile_id);
            builder_seeds.remove(&profile_id);
        }
    }
}

fn connected_profile_ids(sessions: &SessionManager, profiles: &ProfileStore) -> Vec<String> {
    profiles
        .ids_in_order()
        .into_iter()
        .filter(|id| {
            sessions
                .open
                .get(id)
                .is_some_and(|s| s.state == SessionState::Connected)
        })
        .collect()
}

/// One broker heading (+ pop/dock control) and its tree, or a “popped out” stub when undocked in-panel.
#[allow(clippy::too_many_arguments)]
fn draw_broker_block(
    ui: &mut egui::Ui,
    profile_id: &str,
    sessions: &mut SessionManager,
    profiles: &mut ProfileStore,
    pins: &mut PinBoard,
    expand_mode: TopicTreeExpandMode,
    icons: &IconSet,
    filter: &SearchFilter,
    status: &mut String,
    publish_from_tree: &mut Option<PublishFromTree>,
    undocked: &mut HashSet<String>,
    now: Instant,
    // True when drawing inside the floating viewport (show dock control).
    in_viewport: bool,
    bookmarks: &mut crate::pro::bookmarks::BookmarksStore,
    color_rules: &crate::pro::color_rules::ColorRulesStore,
    scroll_to: &mut Option<(String, String)>,
    recordings: &mut crate::pro::recording::RecordingStore,
) {
    let Some(session) = sessions.open.get(profile_id) else {
        return;
    };
    let color = profiles
        .profiles
        .get(&session.profile_id)
        .map(|p| p.color())
        .unwrap_or(Color32::from_rgb(90, 190, 120));
    let profile_name = session.profile_name.clone();
    let state_label = session.state.label();
    let tree_empty = session.topic_tree.root.children.is_empty();
    let is_undocked = undocked.contains(profile_id);

    ui.add_space(if in_viewport { 0.0 } else { 6.0 });
    // Icons claim the right edge first (RTL); nested LTR left-justifies name/state in the
    // leftover width and truncates so a long broker label never forces the panel min width.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if in_viewport || is_undocked {
                // Dock back into the main Topic tree panel.
                if icons
                    .tiny(ui, "panel_docked", true, "Dock back into main window")
                    .clicked()
                {
                    undocked.remove(profile_id);
                }
            } else if icons
                .tiny(
                    ui,
                    "panel_undock",
                    false,
                    "Pop out to its own window",
                )
                .clicked()
            {
                undocked.insert(profile_id.to_string());
            }
            // Pro Record — right of broker header next to connected chrome.
            if crate::pro::has(crate::pro::Entitlement::RecordSimulate) {
                let recording = recordings.is_recording(profile_id);
                let tip = if recording {
                    let rem = recordings.remaining_secs(profile_id).unwrap_or(0);
                    let mm = rem / 60;
                    let ss = rem % 60;
                    format!(
                        "Stop recording ({} events, {mm}:{ss:02} left) and save CSV",
                        recordings.event_count(profile_id)
                    )
                } else {
                    format!(
                        "Start recording this broker to CSV (max {} min)",
                        recordings.max_secs / 60
                    )
                };
                let rec_icon = if recording { "record_red" } else { "record" };
                // Off-thread save dialog — cancel keeps recording running.
                let rec_dlg = egui::Id::unique("dlg_tree_record").with(profile_id);
                if icons.tiny_header(ui, rec_icon, false, &tip).clicked() {
                    if recording {
                        let name = crate::pro::recording::RecordingStore::default_filename(
                            profile_name.as_str(),
                        );
                        crate::ui::native_dialog::begin_path(
                            ui.ctx(),
                            rec_dlg,
                            crate::ui::native_dialog::PathOp::SaveFile,
                            move |d| {
                                d.set_title("Save recording CSV")
                                    .set_file_name(&name)
                                    .add_filter("CSV", &["csv"])
                            },
                        );
                    } else {
                        recordings.start(profile_id, profile_name.as_str());
                        *status = format!("Recording {profile_name}…");
                    }
                }
                if let Some(Some(path)) = crate::ui::native_dialog::poll_path(ui.ctx(), rec_dlg) {
                    match recordings.stop_to_file(profile_id, &path) {
                        Ok((_, n, _csv)) => {
                            *status = format!(
                                "Recording saved ({n} events) → {}",
                                path.display()
                            );
                        }
                        Err(e) => *status = format!("Recording save failed: {e}"),
                    }
                }
            }
            // Claim full leftover width so the name stays left (not shrink-wrapped
            // against the icons) and Label::truncate can ellipsize instead of growing the panel.
            let left_w = ui.available_width();
            let row_h = ui
                .text_style_height(&egui::TextStyle::Heading)
                .max(ui.spacing().interact_size.y)
                .max(icons::TINY_ICON);
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, row_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // Broker glyph (the old "▸" text is not in the UI font and drew as a box).
                    icons::tiny_image(ui, icons, "broker_server");
                    ui.add(
                        egui::Label::new(
                            RichText::new(profile_name.as_str())
                                .heading()
                                .color(color)
                                .strong(),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("· {state_label}"))
                                .small()
                                .color(color),
                        )
                        .truncate(),
                    );
                },
            );
        });
    });

    // In the docked panel, hide the tree body while it's floating.
    if !in_viewport && is_undocked {
        ui.weak("  Popped out — dock from this icon or the floating window to restore.");
        return;
    }

    if tree_empty {
        ui.weak("  No traffic yet on this broker.");
        return;
    }

    let Some(session) = sessions.open.get(profile_id) else {
        return;
    };
    draw_node(
        ui,
        &session.topic_tree.root,
        String::new(),
        &session.profile_id,
        &session.profile_name,
        profiles,
        pins,
        now,
        expand_mode,
        None, // no toolbar Expand/Collapse — double-click parents instead
        0,
        icons,
        filter,
        status,
        publish_from_tree,
        bookmarks,
        color_rules,
        scroll_to,
    );
    apply_deferred(ui.ctx(), profile_id, sessions, pins, status);
}

/// Stable id for a tree collapsing node (independent of UI nesting).
fn tree_id(profile_id: &str, path: &str) -> egui::Id {
    egui::Id::unique(("topic-tree", profile_id, path))
}

fn is_selected(pins: &PinBoard, profile_id: &str, topic: &str) -> bool {
    pins.last_tree_focus
        .as_ref()
        .is_some_and(|(pid, _, t)| pid == profile_id && t == topic)
}

fn select_topic(pins: &mut PinBoard, profile_id: &str, profile_name: &str, topic: &str) {
    pins.last_tree_focus = Some((
        profile_id.to_string(),
        profile_name.to_string(),
        topic.to_string(),
    ));
}

/// Recursively set open/closed for every collapsing descendant under `node`.
fn set_subtree_open(ctx: &egui::Context, profile_id: &str, path: &str, node: &TopicNode, open: bool) {
    for (seg, child) in &node.children {
        let child_path = if path.is_empty() {
            seg.clone()
        } else {
            format!("{path}/{seg}")
        };
        if !child.children.is_empty() {
            let id = tree_id(profile_id, &child_path);
            let mut state =
                egui::collapsing_header::CollapsingState::load_with_default_open(ctx, id, open);
            state.set_open(open);
            state.store(ctx);
            set_subtree_open(ctx, profile_id, &child_path, child, open);
        }
    }
}

fn node_matches(node: &TopicNode, path: &str, filter: &SearchFilter, now: Instant) -> bool {
    let window = filter.recent.window();
    if !filter.is_active() && window.is_none() && !filter.retained_only {
        return true;
    }
    let text_ok = !filter.is_active() || filter.matches(path, node.last_payload.as_deref());
    let recent_ok = match window {
        None => true,
        Some(w) => node
            .last_update
            .is_some_and(|t| now.saturating_duration_since(t) <= w),
    };
    // Retained = this leaf's last message carried the RETAIN flag (cleared retains drop out).
    let retained_ok = !filter.retained_only || (node.last_payload.is_some() && node.last_retain);
    if text_ok && recent_ok && retained_ok {
        return true;
    }
    for (seg, child) in &node.children {
        let child_path = if path.is_empty() {
            seg.clone()
        } else {
            format!("{path}/{seg}")
        };
        if node_matches(child, &child_path, filter, now) {
            return true;
        }
    }
    false
}

/// Keep scroll-target path (and its ancestors) visible even when search would hide them.
fn reveal_for_scroll(
    path: &str,
    profile_id: &str,
    scroll_to: &Option<(String, String)>,
) -> bool {
    scroll_to.as_ref().is_some_and(|(pid, topic)| {
        pid == profile_id
            && (path == topic.as_str() || topic.starts_with(&format!("{path}/")))
    })
}

/// Bookmark jump: scroll the matched row into the parent ScrollArea once.
fn scroll_tree_row_into_view(
    ui: &mut egui::Ui,
    profile_id: &str,
    topic: &str,
    row_rect: egui::Rect,
    scroll_to: &mut Option<(String, String)>,
) {
    if scroll_to
        .as_ref()
        .is_some_and(|(pid, t)| pid == profile_id && t == topic)
    {
        ui.scroll_to_rect(row_rect, Some(Align::Center));
        *scroll_to = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_node(
    ui: &mut egui::Ui,
    node: &TopicNode,
    path: String,
    profile_id: &str,
    profile_name: &str,
    profiles: &mut ProfileStore,
    pins: &mut PinBoard,
    now: Instant,
    expand_mode: TopicTreeExpandMode,
    force_open: Option<bool>,
    depth: usize,
    icons: &IconSet,
    filter: &SearchFilter,
    status: &mut String,
    publish_from_tree: &mut Option<PublishFromTree>,
    bookmarks: &mut crate::pro::bookmarks::BookmarksStore,
    color_rules: &crate::pro::color_rules::ColorRulesStore,
    scroll_to: &mut Option<(String, String)>,
) {
    for (segment, child) in &node.children {
        let child_path = if path.is_empty() {
            segment.clone()
        } else {
            format!("{path}/{segment}")
        };
        if !reveal_for_scroll(&child_path, profile_id, scroll_to)
            && !node_matches(child, &child_path, filter, now)
        {
            continue;
        }
        let has_kids = !child.children.is_empty();
        let is_leaf_msg = child.last_payload.is_some();
        // Flash = inset border only (never expands row height when pulsing).
        let flash_stroke = flash::flash_stroke(child.flash_until, now);

        // depth 0 = first segment under broker; Expand N opens depths 0..N-1.
        let default_open = match force_open {
            Some(v) => v,
            None => match expand_mode.levels() {
                None => true,
                Some(n) => depth < n,
            },
        };

        if has_kids {
            let id = tree_id(profile_id, &child_path);
            let mut state =
                egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    id,
                    default_open,
                );
            if let Some(v) = force_open {
                state.set_open(v);
            }
            let was_open = state.is_open();
            let subtree = child.subtree_message_count();
            let selected = is_selected(pins, profile_id, &child_path);

            // Custom header: we own click vs double-click. Do not use show_header —
            // its ▶ button toggles on every clicked(), so a double-click nets zero
            // and header_resp unions the arrow (wrong !was_open path).
            let header_row = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // Disclosure mark tracks the font, same as the leaf-row glyphs.
                let icon_px = icons::tree_row_icon_px(ui);
                let toggle_size = egui::vec2(icon_px, icon_px);
                let (toggle_id, toggle_rect) = ui.allocate_space(toggle_size);
                // Unique id so we don't share interaction with CollapsingState persistence id.
                let toggle_resp =
                    ui.interact(toggle_rect, toggle_id.with("tree_toggle"), egui::Sense::click());
                let openness = state.openness(ui.ctx());
                egui::collapsing_header::paint_default_icon(ui, openness, &toggle_resp);
                // Folder/branch chevron — name the role so operators know it is not a topic glyph.
                let toggle_resp = hover_tip::attach_at_pointer(
                    toggle_resp,
                    if was_open {
                        "Collapse folder"
                    } else {
                        "Expand folder"
                    },
                );

                ui.spacing_mut().item_spacing.x = 4.0;
                let label_resp = egui::Frame::NONE
                    .fill(if selected {
                        select_fill()
                    } else {
                        Color32::TRANSPARENT
                    })
                    .inner_margin(egui::Margin::symmetric(4, 1))
                    .corner_radius(crate::ui::theme::radius::CONTROL)
                    .show(ui, |ui| {
                        // Same mono/size/color as Payload topic path + leaf rows
                        // (was Body+.strong — looked larger/heavier than Payload).
                        ui.add(
                            egui::Label::new(json_view::topic_path_text(segment))
                                .sense(egui::Sense::click())
                                .selectable(false),
                        )
                    })
                    .inner;
                if !was_open && subtree > 0 {
                    revision_count_label(ui, subtree);
                }
                ui.add_space(4.0);
                rate_label(ui, child.rate_ema);
                (toggle_resp, label_resp)
            });
            // Pulse inside the header row rect — layout size stays constant.
            flash::paint_inset(ui, header_row.response.rect, flash_stroke);
            // Parent-path bookmarks: scroll the folder header (no leaf_row).
            scroll_tree_row_into_view(
                ui,
                profile_id,
                &child_path,
                header_row.response.rect,
                scroll_to,
            );
            let (toggle_resp, label_resp) = header_row.inner;

            // Right-click folder → branch actions.
            let bookmarked = crate::pro::has(crate::pro::Entitlement::TopicBookmarks)
                .then(|| bookmarks.is_bookmarked(profile_id, &child_path));
            let mut branch_pick = None;
            label_resp.context_menu(|ui| {
                // Count lazily — only while the menu is open.
                let n = child.clearable_leaves(&child_path).len();
                branch_pick = branch_menu(ui, n, bookmarked);
            });
            match branch_pick {
                Some(MenuChoice::CopyTopic) => {
                    ui.ctx().copy_text(child_path.clone());
                    *status = format!("Copied topic: {child_path}");
                }
                Some(MenuChoice::CopyFilter) => {
                    let f = format!("{child_path}/#");
                    ui.ctx().copy_text(f.clone());
                    *status = format!("Copied filter: {f}");
                }
                Some(MenuChoice::ExpandAll) => {
                    apply_tree_toggle(ui.ctx(), id, true, profile_id, &child_path, child);
                    state.set_open(true);
                }
                Some(MenuChoice::CollapseAll) => {
                    apply_tree_toggle(ui.ctx(), id, false, profile_id, &child_path, child);
                    state.set_open(false);
                }
                Some(MenuChoice::ToggleBookmark) => {
                    let on = bookmarks.toggle(profile_id, &child_path);
                    *status = format!(
                        "{} bookmark: {child_path}",
                        if on { "Added" } else { "Removed" }
                    );
                }
                Some(MenuChoice::ClearRetainedBranch) => defer(
                    ui.ctx(),
                    TreeDeferred::ClearBranch {
                        profile_id: profile_id.to_string(),
                        profile_name: profile_name.to_string(),
                        branch: child_path.clone(),
                    },
                ),
                Some(MenuChoice::Remove) => defer(
                    ui.ctx(),
                    TreeDeferred::Remove {
                        profile_id: profile_id.to_string(),
                        topic: child_path.clone(),
                    },
                ),
                _ => {}
            }

            // Double-click folder row → flip open + whole subtree.
            // ▶ single-click toggles this node; on a double-click the first click already
            // flipped was_open, so target is was_open (not !was_open). Label dbl has no
            // prior flip → target !was_open. Single-click label → select for Payload.
            if label_resp.double_clicked() {
                let target = !was_open;
                apply_tree_toggle(ui.ctx(), id, target, profile_id, &child_path, child);
                state.set_open(target);
            } else if toggle_resp.double_clicked() {
                let target = was_open;
                apply_tree_toggle(ui.ctx(), id, target, profile_id, &child_path, child);
                state.set_open(target);
            } else if toggle_resp.clicked() {
                state.toggle(ui);
                state.store(ui.ctx());
            } else if label_resp.clicked() {
                select_topic(pins, profile_id, profile_name, &child_path);
            }

            state.show_body_indented(&header_row.response, ui, |ui| {
                // Folder's own payload row: single-click = Payload; double-click = Publish.
                // Expand/collapse stays on the folder header (label / ▶).
                if is_leaf_msg {
                    leaf_row(
                        ui,
                        segment,
                        &child_path,
                        child,
                        profile_id,
                        profile_name,
                        profiles,
                        pins,
                        icons,
                        status,
                        None, // folder header owns the flash
                        publish_from_tree,
                        bookmarks,
                        color_rules,
                        scroll_to,
                    );
                }
                draw_node(
                    ui,
                    child,
                    child_path.clone(),
                    profile_id,
                    profile_name,
                    profiles,
                    pins,
                    now,
                    expand_mode,
                    force_open,
                    depth + 1,
                    icons,
                    filter,
                    status,
                    publish_from_tree,
                    bookmarks,
                    color_rules,
                    scroll_to,
                );
            });
        } else {
            leaf_row(
                ui,
                segment,
                &child_path,
                child,
                profile_id,
                profile_name,
                profiles,
                pins,
                icons,
                status,
                flash_stroke,
                publish_from_tree,
                bookmarks,
                color_rules,
                scroll_to,
            );
        }
    }
}

fn apply_tree_toggle(
    ctx: &egui::Context,
    id: egui::Id,
    new_open: bool,
    profile_id: &str,
    path: &str,
    node: &TopicNode,
) {
    let mut st =
        egui::collapsing_header::CollapsingState::load_with_default_open(ctx, id, new_open);
    st.set_open(new_open);
    st.store(ctx);
    set_subtree_open(ctx, profile_id, path, node, new_open);
    ctx.request_repaint();
}

/// Measured `#N` slot (RTL): exact width so payload cannot steal space; right-justify
/// inside the slot with pad so the last digit clears the row/content clip.
fn revision_count_label(ui: &mut egui::Ui, count: u64) {
    if count == 0 {
        return;
    }
    let text = format!("{count}");
    let small = egui::TextStyle::Small.resolve(ui.style());
    let font = FontId::monospace((small.size * 0.95).max(8.0));
    let text_w = ui.fonts_mut(|f| f.layout_no_wrap(text.clone(), font.clone(), CHROME_MUTED()).size().x);
    let pad_r = 5.0_f32; // badge clears the row/content clip
    let pad_l = 4.0_f32;
    let badge_w = text_w + 10.0;
    let slot_w = (badge_w + pad_l + pad_r).ceil().max(16.0);
    let row_h = ui
        .text_style_height(&egui::TextStyle::Small)
        .max(ui.spacing().interact_size.y * 0.45);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(slot_w, row_h), egui::Sense::hover());
    let _ = hover_tip::attach_at_pointer(response, "Message count");
    icons::paint_count_badge(
        ui.painter(),
        egui::pos2(rect.right() - pad_r - badge_w, rect.center().y),
        &text,
        font,
    );
}

/// Dense row: `[copy topic][sticky][bookmark?] gray_topic = [copy payload] highlighted… #n`
/// Each left glyph + copy-payload + `#n` carries an egui hover tip (pointer-anchored).
/// Single-click selects for Payload; double-click fills Publish.
#[allow(clippy::too_many_arguments)]
fn leaf_row(
    ui: &mut egui::Ui,
    label: &str,
    full_topic: &str,
    node: &TopicNode,
    profile_id: &str,
    profile_name: &str,
    profiles: &mut ProfileStore,
    pins: &mut PinBoard,
    icons: &IconSet,
    status: &mut String,
    flash_stroke: Option<egui::Stroke>,
    publish_from_tree: &mut Option<PublishFromTree>,
    bookmarks: &mut crate::pro::bookmarks::BookmarksStore,
    color_rules: &crate::pro::color_rules::ColorRulesStore,
    scroll_to: &mut Option<(String, String)>,
) {
    let mut dbl = false;
    let mut menu_pick: Option<MenuChoice> = None;
    let menu_sticky = pins.is_sticky(profile_id, full_topic);
    let menu_bookmarked = crate::pro::has(crate::pro::Entitlement::TopicBookmarks)
        .then(|| bookmarks.is_bookmarked(profile_id, full_topic));
    let menu_retained =
        node.last_retain && node.last_payload_bytes.as_ref().is_some_and(|b| !b.is_empty());
    let selected = is_selected(pins, profile_id, full_topic);
    let payload = node.last_payload.as_deref().unwrap_or("");
    // Pro color rules: cached first-match style (paint path; not on MQTT ingest).
    let rule_style = if crate::pro::has(crate::pro::Entitlement::ColorRules) && !payload.is_empty()
    {
        color_rules.style_for(profile_id, full_topic, payload)
    } else {
        None
    };
    let row_fill = if let Some(bg) = rule_style.as_ref().and_then(|s| s.row_bg_c32()) {
        bg
    } else if selected {
        select_fill()
    } else {
        Color32::TRANSPARENT
    };
    let topic_color = rule_style.as_ref().and_then(|s| s.topic_c32());
    let value_override = rule_style.as_ref().and_then(|s| s.value_c32());

    // See flash::ITEM_CLIP_CLEAR — not full avail, or right flash/select stroke clips.
    let row_w = (ui.available_width() - flash::ITEM_CLIP_CLEAR).max(32.0);
    // Hover wash goes *under* the row: reserve the shape slot now, fill it after layout.
    let hover_bg = ui.painter().add(egui::Shape::Noop);
    let hover_key = egui::Id::unique(("tree-row-hover", profile_id, full_topic));
    let row_hot = ui.ctx().animate_bool_with_time(
        hover_key,
        ui.ctx().data(|d| d.get_temp::<bool>(hover_key).unwrap_or(false)),
        0.12,
    );
    let icon_vis = QUIET_ICON_VIS + (1.0 - QUIET_ICON_VIS) * row_hot;
    let row = egui::Frame::NONE
        .fill(row_fill)
        .corner_radius(crate::ui::theme::radius::CONTROL) // pill; stroke via paint_inset below
        .show(ui, |ui| {
        ui.set_min_width(row_w);
        ui.horizontal(|ui| {
            ui.set_min_width(row_w);
            // Left action icons track the font (see tree_row_icon_px); 1px gap, no extra pad.
            ui.spacing_mut().item_spacing.x = 1.0;

            // Left: copy-topic + sticky + optional Pro bookmark toggle.
            if icons
                .tiny_tree_quiet(ui, "topic_tags", false, "Copy topic", icon_vis)
                .clicked()
            {
                ui.ctx().copy_text(full_topic.to_string());
                *status = format!("Copied topic: {full_topic}");
            }

            let sticky = pins.is_sticky(profile_id, full_topic);
            let sticky_tip = shortcuts::tip(
                if sticky {
                    "Remove sticky"
                } else {
                    "Pin sticky"
                },
                "Ctrl+Shift+S",
            );
            if icons
                .tiny_tree_quiet(ui, "sticky_topic", sticky, &sticky_tip, icon_vis)
                .clicked()
            {
                select_topic(pins, profile_id, profile_name, full_topic);
                if sticky {
                    pins.unpin(profile_id, full_topic);
                    profiles.set_sticky_and_save(profile_id, full_topic, false);
                } else {
                    pins.pin(profile_id, profile_name, full_topic);
                    profiles.set_sticky_and_save(profile_id, full_topic, true);
                    if let Some(payload) = &node.last_payload {
                        if let Some(s) = pins.items.get_mut(&PinBoard::key(profile_id, full_topic)) {
                            s.last_payload = payload.clone();
                            s.message_count = node.message_count;
                        }
                    }
                }
            }

            if crate::pro::has(crate::pro::Entitlement::TopicBookmarks) {
                crate::ui::bookmarks_panel::bookmark_toggle_icon(
                    ui, icons, bookmarks, profile_id, full_topic, status, true,
                );
            }
            // Restore spacing for the rest of the row (topic / payload).
            ui.spacing_mut().item_spacing.x = 4.0;

            let show_copy_payload = !payload.is_empty();
            let msg_count = node.message_count;

            // Count first from the right (exact slot) so middle width is the true remainder
            // and digits cannot be stolen/clipped by the payload strip.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                revision_count_label(ui, msg_count);
                // A folder's own value row: the folder header already shows the subtree rate.
                if node.children.is_empty() {
                    rate_label(ui, node.rate_ema);
                }

                // Middle: gray topic · = · copy-payload · highlighted data.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    // Clip payload ellipsis only — don't tighten the parent row clip.
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                    ui.spacing_mut().item_spacing.x = 2.0;

                    let topic_label = if let Some(c) = topic_color {
                        RichText::new(label).monospace().color(c)
                    } else {
                        json_view::topic_path_text(label)
                    };
                    let topic_resp = ui.add(
                        egui::Label::new(topic_label)
                            .sense(egui::Sense::click())
                            .selectable(false),
                    );
                    if topic_resp.double_clicked() {
                        dbl = true;
                    } else if topic_resp.clicked() {
                        select_topic(pins, profile_id, profile_name, full_topic);
                    }
                    topic_resp.context_menu(|ui| {
                        menu_pick = leaf_menu(
                            ui,
                            menu_sticky,
                            menu_retained,
                            !payload.is_empty(),
                            menu_bookmarked,
                        );
                    });
                    // No topic-name hover tip — copy-topic button is enough; tip blocked selection.

                    if show_copy_payload {
                        ui.label(RichText::new("=").monospace().color(CHROME_MUTED()));
                        if icons
                            .tiny_tree_quiet(ui, "clipboard_checklist", false, "Copy payload", icon_vis)
                            .clicked()
                        {
                            let copy = json_view::try_pretty_json(payload)
                                .unwrap_or_else(|| payload.to_string());
                            ui.ctx().copy_text(copy);
                            *status = "Copied payload".into();
                        }

                        // Complex JSON → syntax highlight; simple values → profile accent / rule.
                        let accent = value_override.unwrap_or_else(|| {
                            profiles
                                .profiles
                                .get(profile_id)
                                .map(|p| p.color())
                                .unwrap_or(Color32::from_rgb(90, 190, 120))
                        });
                        let font_size = egui::TextStyle::Monospace.resolve(ui.style()).size;
                        let char_w = ui.fonts_mut(|f| {
                            f.glyph_width(&FontId::monospace(font_size), 'M').max(1.0)
                        });
                        let max_chars =
                            ((ui.available_width() / char_w).floor() as usize).max(12);
                        let is_complex = json_view::try_pretty_json(payload).is_some();
                        let data_resp = if is_complex {
                            let mut job =
                                json_view::payload_preview_job(payload, max_chars, font_size);
                            // Preview reads as secondary to the topic name: soften its colors.
                            let muted = CHROME_MUTED();
                            for sec in job.sections.iter_mut() {
                                sec.format.color =
                                    crate::ui::theme::blend(sec.format.color, muted, 110);
                            }
                            ui.add(
                                egui::Label::new(job)
                                    .sense(egui::Sense::click())
                                    .selectable(false),
                            )
                        } else {
                            let line = json_view::preview_line(payload, max_chars);
                            ui.add(
                                egui::Label::new(RichText::new(line).monospace().color(accent))
                                    .sense(egui::Sense::click())
                                    .selectable(false),
                            )
                        };
                        if data_resp.double_clicked() {
                            dbl = true;
                        } else if data_resp.clicked() {
                            select_topic(pins, profile_id, profile_name, full_topic);
                        }
                        data_resp.context_menu(|ui| {
                            if let Some(p) = leaf_menu(
                                ui,
                                menu_sticky,
                                menu_retained,
                                true,
                                menu_bookmarked,
                            ) {
                                menu_pick = Some(p);
                            }
                        });
                        scrollable_hover(
                            ui,
                            &data_resp,
                            egui::Id::unique(("tree-tip", profile_id, full_topic)),
                            |ui| {
                                json_view::hover_payload_body(ui, payload);
                            },
                        );
                    }
                });
            });
        });
    });
    // Bookmark jump: scroll the matched leaf into the topic-tree ScrollArea.
    scroll_tree_row_into_view(ui, profile_id, full_topic, row.response.rect, scroll_to);
    // Flash, or a steady select edge so the right border stays visible when idle.
    let edge = flash_stroke.or_else(|| {
        selected.then_some(egui::Stroke::new(
            1.0_f32,
            crate::ui::theme::with_alpha(crate::ui::icons::CHROME_ACCENT_BORDER(), 150),
        ))
    });
    flash::paint_inset(ui, row.response.rect, edge);
    // Row hover: remember for next frame's quiet-icon fade, and wash the row.
    let hovered_now = ui.rect_contains_pointer(row.response.rect);
    ui.ctx().data_mut(|d| d.insert_temp(hover_key, hovered_now));
    if row_hot > 0.0 && row_fill == Color32::TRANSPARENT {
        ui.painter().set(
            hover_bg,
            egui::Shape::rect_filled(
                row.response.rect,
                crate::ui::theme::radius::CONTROL,
                crate::ui::theme::with_alpha(crate::ui::icons::CHROME_HOVER(), (150.0 * row_hot) as u8),
            ),
        );
    }
    if hovered_now != (row_hot > 0.5) {
        ui.ctx().request_repaint();
    }

    match menu_pick {
        Some(MenuChoice::CopyTopic) => {
            ui.ctx().copy_text(full_topic.to_string());
            *status = format!("Copied topic: {full_topic}");
        }
        Some(MenuChoice::CopyPayload) => {
            let copy = json_view::try_pretty_json(payload).unwrap_or_else(|| payload.to_string());
            ui.ctx().copy_text(copy);
            *status = "Copied payload".into();
        }
        Some(MenuChoice::ToggleSticky) => {
            select_topic(pins, profile_id, profile_name, full_topic);
            if menu_sticky {
                pins.unpin(profile_id, full_topic);
                profiles.set_sticky_and_save(profile_id, full_topic, false);
            } else {
                pins.pin(profile_id, profile_name, full_topic);
                profiles.set_sticky_and_save(profile_id, full_topic, true);
                if let Some(payload) = &node.last_payload {
                    if let Some(s) = pins.items.get_mut(&PinBoard::key(profile_id, full_topic)) {
                        s.last_payload = payload.clone();
                        s.message_count = node.message_count;
                    }
                }
            }
        }
        Some(MenuChoice::ToggleBookmark) => {
            let on = bookmarks.toggle(profile_id, full_topic);
            *status = format!("{} bookmark: {full_topic}", if on { "Added" } else { "Removed" });
        }
        Some(MenuChoice::Publish) => dbl = true,
        Some(MenuChoice::ClearRetained) => {
            crate::ui::clear_retained::request_topic(ui.ctx(), profile_id, profile_name, full_topic);
        }
        Some(MenuChoice::Remove) => defer(
            ui.ctx(),
            TreeDeferred::Remove {
                profile_id: profile_id.to_string(),
                topic: full_topic.to_string(),
            },
        ),
        _ => {}
    }

    // Double-click leaf / payload row → Publish (also select for Payload).
    if dbl {
        select_topic(pins, profile_id, profile_name, full_topic);
        *publish_from_tree = Some(PublishFromTree {
            profile_id: profile_id.to_string(),
            profile_name: profile_name.to_string(),
            topic: full_topic.to_string(),
            payload: node.last_payload.clone().unwrap_or_default(),
            retain: node.last_retain,
        });
    }
}

/// One exclusive hover popup for the topic tree.
/// Stays open under wheel; wheel scrolls popup content; moving a few pixels onto
/// the popup (or the gap) does not open tips for rows underneath.
/// Silent while Settings / Keyboard Shortcuts modal is open (underlay must not tip).
fn scrollable_hover(
    ui: &mut egui::Ui,
    resp: &egui::Response,
    id: egui::Id,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let ctx = ui.ctx();
    let popup_id = id.with("scroll_hover");
    let active_key = hover_active_key();
    let scroll_key = popup_id.with("scroll_y");
    let pending_key = popup_id.with("hover_since");

    // Modal owns the pointer — never open or keep a tree tip underneath.
    if hover_tip::is_blocked(ctx) {
        let active: Option<egui::Id> = ctx.data(|d| d.get_temp(active_key));
        if active == Some(popup_id) {
            ctx.data_mut(|d| {
                d.remove::<egui::Id>(active_key);
                d.remove_temp::<f32>(scroll_key);
                d.remove_temp::<f64>(pending_key);
            });
        }
        return;
    }

    let pointer = ctx
        .pointer_interact_pos()
        .or_else(|| ctx.pointer_hover_pos());
    let popup_rect = egui::AreaState::load(ctx, popup_id).map(|a| a.rect());

    let over_anchor = resp.hovered()
        || pointer.is_some_and(|p| resp.rect.expand2(egui::vec2(2.0, 2.0)).contains(p));
    let over_popup =
        pointer.zip(popup_rect).is_some_and(|(p, r)| r.expand(6.0).contains(p));
    // Bridge the 4px gap between anchor and popup so a small move doesn't dismiss.
    let over_bridge = pointer.zip(popup_rect).is_some_and(|(p, pr)| {
        let left = resp.rect.left().min(pr.left()) - 4.0;
        let right = resp.rect.right().max(pr.right()) + 4.0;
        let top = resp.rect.bottom().min(pr.top()) - 2.0;
        let bottom = resp.rect.bottom().max(pr.top()) + 2.0;
        egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom)).contains(p)
    });

    let active: Option<egui::Id> = ctx.data(|d| d.get_temp(active_key));
    let is_ours = active == Some(popup_id);

    // Click outside the sticky zone (popup / anchor / gap) dismisses.
    let click_outside = is_ours
        && ctx.input(|i| i.pointer.primary_clicked())
        && pointer.is_some_and(|p| {
            let in_anchor = resp.rect.expand2(egui::vec2(2.0, 2.0)).contains(p);
            let in_popup = popup_rect.is_some_and(|r| r.expand(2.0).contains(p));
            let in_bridge = popup_rect.is_some_and(|pr| {
                let left = resp.rect.left().min(pr.left()) - 4.0;
                let right = resp.rect.right().max(pr.right()) + 4.0;
                let top = resp.rect.bottom().min(pr.top()) - 2.0;
                let bottom = resp.rect.bottom().max(pr.top()) + 2.0;
                egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom))
                    .contains(p)
            });
            !(in_anchor || in_popup || in_bridge)
        });

    // ~500ms dwell on the same row before opening (scroll-through doesn't trap tips).
    // Store egui time (f64) — IdTypeMap::remove_temp requires Default (Instant lacks it).
    let now_t = ctx.input(|i| i.time);
    let delay_secs = TREE_HOVER_DELAY.as_secs_f64();
    let delay_elapsed = if over_anchor && active.is_none() {
        let since = ctx
            .data(|d| d.get_temp::<f64>(pending_key))
            .unwrap_or(now_t);
        ctx.data_mut(|d| d.insert_temp(pending_key, since));
        let elapsed = (now_t - since).max(0.0);
        if elapsed < delay_secs {
            ctx.request_repaint_after(Duration::from_secs_f64(delay_secs - elapsed));
            false
        } else {
            true
        }
    } else {
        ctx.data_mut(|d| d.remove_temp::<f64>(pending_key));
        false
    };

    // Only one popup: while another is active, ignore hover on other rows.
    let open = if click_outside {
        false
    } else if is_ours {
        over_anchor || over_popup || over_bridge
    } else if active.is_none() && over_anchor && delay_elapsed {
        true
    } else {
        false
    };

    if open {
        ctx.data_mut(|d| {
            d.insert_temp(active_key, popup_id);
            d.remove_temp::<f64>(pending_key);
        });
    } else if is_ours || click_outside {
        ctx.data_mut(|d| {
            d.remove::<egui::Id>(active_key);
            d.remove_temp::<f32>(scroll_key);
            d.remove_temp::<f64>(pending_key);
        });
        return;
    } else {
        return;
    }

    let mut pos = resp.rect.left_bottom() + egui::vec2(0.0, 4.0);
    if let Some(to_global) = ctx.layer_transform_to_global(resp.layer_id) {
        pos = to_global * pos;
    }

    // Steal wheel from the parent tree ScrollArea; drive our own offset.
    let mut scroll_y = ctx.data(|d| d.get_temp::<f32>(scroll_key).unwrap_or(0.0));
    let delta = ctx.input_mut(|i| {
        let d = i.smooth_scroll_delta;
        if d != egui::Vec2::ZERO {
            i.smooth_scroll_delta = egui::Vec2::ZERO;
        }
        d
    });
    // smooth_scroll_delta.y > 0 → scroll up → smaller offset.
    scroll_y = (scroll_y - delta.y).max(0.0);

    let sa_out = egui::Area::new(popup_id)
        .kind(egui::UiKind::Popup)
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain(true)
        .sense(egui::Sense::click_and_drag())
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(420.0);
                egui::ScrollArea::vertical()
                    .id_salt(popup_id.with("sa"))
                    .max_height(280.0)
                    .auto_shrink([false, true])
                    .vertical_scroll_offset(scroll_y)
                    .show(ui, |ui| {
                        add_contents(ui);
                    })
            })
        });

    let new_y = sa_out
        .inner
        .inner
        .state.clamped_offset().y;
    ctx.data_mut(|d| d.insert_temp(scroll_key, new_y));
    // Keep animating while the user is scrolling the popup.
    if delta != egui::Vec2::ZERO {
        ctx.request_repaint();
    }
}

/// Export scope modal (panel-style header + Settings-style action buttons).
pub fn draw_export_modal(
    ctx: &egui::Context,
    open: &mut bool,
    sessions: &SessionManager,
    pins: &PinBoard,
    icons: &IconSet,
    status: &mut String,
) {
    // Drain off-thread save even after the scope modal closes.
    let export_dlg = egui::Id::unique("dlg_tree_export");
    let export_text_key = egui::Id::unique("dlg_tree_export_text");
    if let Some(path_opt) = crate::ui::native_dialog::poll_path(ctx, export_dlg) {
        if let Some(path) = path_opt {
            if let Some(text) = ctx.data_mut(|d| d.remove_temp::<String>(export_text_key)) {
                match std::fs::write(&path, format!("{text}\n")) {
                    Ok(()) => *status = format!("Exported topic tree → {}", path.display()),
                    Err(e) => *status = format!("Export write failed: {e}"),
                }
            }
        } else {
            let _ = ctx.data_mut(|d| d.remove_temp::<String>(export_text_key));
        }
    }
    if !*open {
        return;
    }
    let mut close = false;
    let mut do_export: Option<crate::pro::topic_tree_io::ExportScope> = None;
    let has_selection = pins.last_tree_focus.is_some();
    let modal = egui::Modal::new(egui::Id::unique("topicbench_tree_export")).show(ctx, |ui| {
        ui.set_min_width(380.0);
        ui.set_max_width(420.0);

        // Same section chrome as Topic tree / Settings panels.
        icons::section_header_bar(ui, |ui| {
            icons::section_icon(ui, icons, "export");
            icons::section_title(ui, "Export topic tree");
        });
        ui.add_space(6.0);
        let bar_w = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(egui::vec2(bar_w, 3.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 1.5, CHROME_ACCENT_BORDER());
        ui.add_space(12.0);

        let mut scope = ui
            .ctx()
            .data(|d| {
                d.get_temp::<crate::pro::topic_tree_io::ExportScope>(egui::Id::unique(
                    "tree_export_scope",
                ))
            })
            .unwrap_or(if has_selection {
                crate::pro::topic_tree_io::ExportScope::Selection
            } else {
                crate::pro::topic_tree_io::ExportScope::Full
            });

        ui.label(RichText::new("Scope").strong());
        ui.add_space(4.0);
        ui.radio_value(
            &mut scope,
            crate::pro::topic_tree_io::ExportScope::Selection,
            "Selected branch",
        );
        if !has_selection {
            ui.label(
                RichText::new("Select a node in the tree")
                    .small()
                    .color(CHROME_MUTED()),
            );
        }
        ui.radio_value(
            &mut scope,
            crate::pro::topic_tree_io::ExportScope::Full,
            "Entire tree",
        );
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::unique("tree_export_scope"), scope);
        });

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let can_sel =
                    has_selection || scope == crate::pro::topic_tree_io::ExportScope::Full;
                // Export — accent fill + icon (mirrors Settings Save).
                let export_btn = if let Some(tex) = icons.get("export") {
                    ui.add_enabled(
                        can_sel,
                        egui::Button::image_and_text(
                            egui::Image::new(tex)
                                .fit_to_exact_size(egui::vec2(TINY_ICON, TINY_ICON)),
                            RichText::new("Export…").strong(),
                        )
                        .min_size(egui::vec2(120.0, 32.0)),
                    )
                } else {
                    ui.add_enabled(
                        can_sel,
                        egui::Button::new(RichText::new("Export…").strong())
                            .min_size(egui::vec2(120.0, 32.0)),
                    )
                };
                if export_btn.clicked() {
                    do_export = Some(scope);
                }
                let cancel_btn = if let Some(tex) = icons.get("close_red") {
                    ui.add(
                        egui::Button::image_and_text(
                            egui::Image::new(tex)
                                .fit_to_exact_size(egui::vec2(TINY_ICON, TINY_ICON)),
                            "Cancel",
                        )
                        .min_size(egui::vec2(104.0, 32.0)),
                    )
                } else {
                    ui.add(egui::Button::new("Cancel").min_size(egui::vec2(104.0, 32.0)))
                };
                if cancel_btn.clicked() {
                    close = true;
                }
            });
        });
    });
    if modal.should_close() {
        close = true;
    }
    if let Some(scope) = do_export {
        let selection = pins
            .last_tree_focus
            .as_ref()
            .map(|(pid, _, topic)| (pid.as_str(), topic.as_str()));
        match crate::pro::topic_tree_io::build_export(sessions, scope, selection) {
            Ok(doc) => match serde_json::to_string_pretty(&doc) {
                Ok(text) => {
                    let name = crate::pro::topic_tree_io::default_export_filename();
                    ctx.data_mut(|d| d.insert_temp(export_text_key, text));
                    crate::ui::native_dialog::begin_path(
                        ctx,
                        export_dlg,
                        crate::ui::native_dialog::PathOp::SaveFile,
                        move |d| {
                            d.set_title("Export topic tree")
                                .set_file_name(&name)
                                .add_filter("JSON", &["json"])
                        },
                    );
                    close = true;
                }
                Err(e) => *status = format!("Export JSON failed: {e}"),
            },
            Err(e) => *status = format!("Export failed: {e}"),
        }
    }
    if close {
        *open = false;
    }
}

/// Modal-first Import UI state (Browse / Recent → map → sidecar republish).
pub struct TreeImportUi {
    pub open: bool,
    file_path: Option<std::path::PathBuf>,
    file_label: String,
    doc: Option<serde_json::Value>,
    rows: Vec<crate::pro::tree_client::MapRow>,
    pub target_id: String,
    error: Option<String>,
    recent: crate::pro::tree_client::ImportRecent,
    /// Background Import — must not block the UI (bridge.sock needs UI poll).
    import_rx: Option<std::sync::mpsc::Receiver<Result<(usize, String), String>>>,
    /// Path to remember in Recent after a successful background import.
    import_recent_path: Option<std::path::PathBuf>,
}

impl Default for TreeImportUi {
    fn default() -> Self {
        Self {
            open: false,
            file_path: None,
            file_label: String::new(),
            doc: None,
            rows: Vec::new(),
            target_id: String::new(),
            error: None,
            recent: crate::pro::tree_client::ImportRecent::default(),
            import_rx: None,
            import_recent_path: None,
        }
    }
}

impl TreeImportUi {
    pub fn load_recent() -> Self {
        Self {
            recent: crate::pro::tree_client::ImportRecent::load(),
            ..Self::default()
        }
    }

    fn importing(&self) -> bool {
        self.import_rx.is_some()
    }

    fn clear_file(&mut self) {
        self.file_path = None;
        self.file_label.clear();
        self.doc = None;
        self.rows.clear();
    }

    fn load_path(&mut self, path: std::path::PathBuf) {
        self.error = None;
        let raw = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.clear_file();
                self.error = Some(format!("Cannot read {}: {e}", path.display()));
                return;
            }
        };
        let doc: serde_json::Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                self.clear_file();
                self.error = Some(format!("Invalid JSON: {e}"));
                return;
            }
        };
        match crate::pro::tree_client::preview(&doc) {
            Ok(rows) => {
                self.file_label = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                self.file_path = Some(path);
                self.doc = Some(doc);
                self.rows = rows.into_iter().map(Into::into).collect();
            }
            Err(e) => {
                self.clear_file();
                self.error = Some(e);
            }
        }
    }

    fn start_import(&mut self) {
        let Some(doc) = self.doc.clone() else {
            return;
        };
        let target = self.target_id.clone();
        let rows = self.rows.clone();
        self.import_recent_path = self.file_path.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.import_rx = Some(rx);
        self.error = None;
        let _ = std::thread::Builder::new()
            .name("tb-tree-import".into())
            .spawn(move || {
                let result = crate::pro::tree_client::import_mapped(&doc, &target, &rows)
                    .map(|n| (n, target));
                let _ = tx.send(result);
            });
    }
}

fn tree_import_browse_dlg() -> egui::Id {
    egui::Id::unique("dlg_tree_import_browse")
}

fn default_import_target(
    sessions: &SessionManager,
    profiles: &ProfileStore,
    pins: &PinBoard,
) -> String {
    let connected = connected_profile_ids(sessions, profiles);
    pins.last_tree_focus
        .as_ref()
        .map(|(pid, _, _)| pid.clone())
        .filter(|pid| connected.iter().any(|c| c == pid))
        .or_else(|| connected.first().cloned())
        .unwrap_or_default()
}

/// Import modal: Browse / Recent, then target broker + top-level remap (Option D).
pub fn draw_import_modal(
    ctx: &egui::Context,
    state: &mut TreeImportUi,
    sessions: &SessionManager,
    profiles: &ProfileStore,
    pins: &PinBoard,
    icons: &IconSet,
    status: &mut String,
) {
    // Drain Browse file picker even if modal closed mid-pick.
    if let Some(path_opt) = crate::ui::native_dialog::poll_path(ctx, tree_import_browse_dlg()) {
        if let Some(path) = path_opt {
            state.load_path(path);
        }
    }
    if !state.open {
        return;
    }

    let connected = connected_profile_ids(sessions, profiles);
    if state.target_id.is_empty()
        || !connected.iter().any(|c| c == &state.target_id)
    {
        state.target_id = default_import_target(sessions, profiles, pins);
    }

    let mut close = false;
    let mut do_import = false;
    let mut browse = false;
    let mut pick_recent: Option<std::path::PathBuf> = None;

    // Finish background import without blocking paint (keeps bridge.sock draining).
    if let Some(rx) = state.import_rx.as_ref() {
        match rx.try_recv() {
            Ok(Ok((n, target))) => {
                state.import_rx = None;
                if let Some(path) = state.import_recent_path.take() {
                    state.recent.push_and_save(&path);
                }
                *status = format!("Imported {n} topics onto {target}");
                state.open = false;
                state.error = None;
                return;
            }
            Ok(Err(e)) => {
                state.import_rx = None;
                state.import_recent_path = None;
                state.error = Some(e.clone());
                *status = format!("Import failed: {e}");
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint();
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                state.import_rx = None;
                state.error = Some("Import worker exited unexpectedly".into());
            }
        }
    }

    let any_included = state.rows.iter().any(|r| r.include);
    let busy = state.importing();
    let can_import = state.doc.is_some()
        && any_included
        && !state.target_id.is_empty()
        && !connected.is_empty()
        && !busy;

    let modal = egui::Modal::new(egui::Id::unique("topicbench_tree_import")).show(ctx, |ui| {
        // Same readable Body size as Simulation / Profiles panels.
        icons::apply_pro_panel_chrome(ui);
        ui.set_min_width(460.0);
        ui.set_max_width(540.0);
        const CTRL_H: f32 = 32.0;

        icons::section_header_bar(ui, |ui| {
            icons::section_icon(ui, icons, "import");
            icons::section_title(ui, "Import topic tree");
        });
        ui.add_space(6.0);
        let bar_w = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(egui::vec2(bar_w, 3.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 1.5, CHROME_ACCENT_BORDER());
        ui.add_space(12.0);

        ui.label(RichText::new("File").strong());
        ui.add_space(4.0);
        if !state.file_label.is_empty() {
            ui.label(RichText::new(&state.file_label).color(CHROME_MUTED()));
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let browse_btn = if let Some(tex) = icons.get("import") {
                ui.add_enabled(
                    !busy,
                    egui::Button::image_and_text(
                        egui::Image::new(tex).fit_to_exact_size(egui::vec2(TINY_ICON, TINY_ICON)),
                        "Browse…",
                    )
                    .min_size(egui::vec2(110.0, CTRL_H)),
                )
            } else {
                ui.add_enabled(
                    !busy,
                    egui::Button::new("Browse…").min_size(egui::vec2(110.0, CTRL_H)),
                )
            };
            if browse_btn.clicked() {
                browse = true;
            }

            let recent_empty = state.recent.paths.is_empty();
            ui.add_enabled_ui(!busy, |ui| {
                egui::ComboBox::from_id_salt("tree_import_recent")
                    .selected_text(if recent_empty { "Recent" } else { "Recent" })
                    .width(160.0)
                    .height(CTRL_H)
                    .show_ui(ui, |ui| {
                        if recent_empty {
                            ui.label(RichText::new("No recent imports").color(CHROME_MUTED()));
                        } else {
                            for p in &state.recent.paths {
                                let path = std::path::PathBuf::from(p);
                                let exists = path.is_file();
                                let label = path
                                    .file_name()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| p.clone());
                                let text = if exists {
                                    RichText::new(label)
                                } else {
                                    RichText::new(format!("{label} (missing)")).color(CHROME_MUTED())
                                };
                                if ui
                                    .add_enabled(exists, egui::Button::new(text).frame(false))
                                    .on_hover_text(p)
                                    .clicked()
                                {
                                    pick_recent = Some(path);
                                }
                            }
                        }
                    });
            });
        });

        if let Some(err) = &state.error {
            ui.add_space(8.0);
            ui.colored_label(crate::ui::theme::danger(&crate::ui::theme::chrome()), err);
        }
        if busy {
            ui.add_space(6.0);
            ui.label(RichText::new("Importing… bridge publishing retained topics.").color(CHROME_MUTED()));
        }

        if state.doc.is_none() {
            ui.add_space(10.0);
            ui.label(
                RichText::new("Choose a topic-tree export JSON to map and republish.")
                    .color(CHROME_MUTED()),
            );
        } else {
            ui.add_space(12.0);
            ui.label(RichText::new("Target broker").strong());
            ui.add_space(4.0);
            if connected.is_empty() {
                ui.label(
                    RichText::new("Connect a broker first to import.").color(CHROME_MUTED()),
                );
            } else {
                let selected_name = profiles
                    .profiles
                    .get(&state.target_id)
                    .map(|p| p.name.clone())
                    .or_else(|| {
                        sessions
                            .open
                            .get(&state.target_id)
                            .map(|s| s.profile_name.clone())
                    })
                    .unwrap_or_else(|| state.target_id.clone());
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("tree_import_target")
                        .selected_text(selected_name)
                        .width(ui.available_width().min(380.0))
                        .height(CTRL_H)
                        .show_ui(ui, |ui| {
                            for id in &connected {
                                let name = profiles
                                    .profiles
                                    .get(id)
                                    .map(|p| p.name.clone())
                                    .or_else(|| {
                                        sessions.open.get(id).map(|s| s.profile_name.clone())
                                    })
                                    .unwrap_or_else(|| id.clone());
                                if ui
                                    .selectable_label(state.target_id == *id, name)
                                    .clicked()
                                {
                                    state.target_id = id.clone();
                                }
                            }
                        });
                });
            }

            ui.add_space(12.0);
            ui.label(RichText::new("Map top-level items").strong());
            ui.add_space(4.0);
            let multi_broker = {
                let mut seen = std::collections::HashSet::new();
                for r in &state.rows {
                    seen.insert(r.broker_index);
                }
                seen.len() > 1
            };
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        for row in &mut state.rows {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut row.include, "");
                                let label = if multi_broker {
                                    format!("[{}] {}", row.source_broker_name, row.segment)
                                } else {
                                    row.segment.clone()
                                };
                                // Same Body size for segment, Under label, and path field.
                                ui.label(RichText::new(label));
                                ui.label(RichText::new("Under").color(CHROME_MUTED()));
                                ui.add(
                                    egui::TextEdit::singleline(&mut row.under_path)
                                        .desired_width(150.0)
                                        .hint_text("optional prefix")
                                        .font(egui::TextStyle::Body),
                                );
                            });
                        }
                    });
                });

            ui.add_space(10.0);
            ui.label(
                RichText::new("Leaves publish with retain (may overwrite on broker).")
                    .color(CHROME_MUTED()),
            );
        }

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let import_label = if busy { "Importing…" } else { "Import…" };
                let import_btn = if let Some(tex) = icons.get("import") {
                    ui.add_enabled(
                        can_import,
                        egui::Button::image_and_text(
                            egui::Image::new(tex)
                                .fit_to_exact_size(egui::vec2(TINY_ICON, TINY_ICON)),
                            RichText::new(import_label).strong(),
                        )
                        .min_size(egui::vec2(128.0, CTRL_H)),
                    )
                } else {
                    ui.add_enabled(
                        can_import,
                        egui::Button::new(RichText::new(import_label).strong())
                            .min_size(egui::vec2(128.0, CTRL_H)),
                    )
                };
                if import_btn.clicked() {
                    do_import = true;
                }
                let cancel_btn = if let Some(tex) = icons.get("close_red") {
                    ui.add_enabled(
                        !busy,
                        egui::Button::image_and_text(
                            egui::Image::new(tex)
                                .fit_to_exact_size(egui::vec2(TINY_ICON, TINY_ICON)),
                            "Cancel",
                        )
                        .min_size(egui::vec2(110.0, CTRL_H)),
                    )
                } else {
                    ui.add_enabled(
                        !busy,
                        egui::Button::new("Cancel").min_size(egui::vec2(110.0, CTRL_H)),
                    )
                };
                if cancel_btn.clicked() {
                    close = true;
                }
            });
        });
    });

    if modal.should_close() && !busy {
        close = true;
    }
    if browse {
        crate::ui::native_dialog::begin_path(
            ctx,
            tree_import_browse_dlg(),
            crate::ui::native_dialog::PathOp::PickFile,
            |d| {
                d.set_title("Import topic tree")
                    .add_filter("JSON", &["json"])
            },
        );
    }
    if let Some(path) = pick_recent {
        state.load_path(path);
    }
    if do_import {
        state.start_import();
        ctx.request_repaint();
    }
    if close && !busy {
        state.open = false;
        state.error = None;
    }
}

#[cfg(test)]
mod recent_filter_tests {
    use super::*;
    use crate::mqtt::topic_tree::TopicTree;
    use crate::ui::search_bar::RecentWindow;
    use std::time::Duration;

    #[test]
    fn recent_window_keeps_only_fresh_leaves_and_their_ancestors() {
        let t0 = Instant::now();
        let mut tree = TopicTree::default();
        tree.observe("plant/old", "1", false, t0);
        let later = t0 + Duration::from_secs(40);
        tree.observe("plant/new", "2", false, later);
        tree.observe("lab/stale", "3", false, t0);

        let f = SearchFilter {
            recent: RecentWindow::S30,
            ..SearchFilter::default()
        };
        let root = &tree.root;
        assert!(node_matches(&root.children["plant"], "plant", &f, later));
        assert!(node_matches(&root.children["plant"].children["new"], "plant/new", &f, later));
        assert!(!node_matches(&root.children["plant"].children["old"], "plant/old", &f, later));
        assert!(!node_matches(&root.children["lab"], "lab", &f, later));
        // Any time → everything shows.
        assert!(node_matches(&root.children["lab"], "lab", &SearchFilter::default(), later));
    }

    #[test]
    fn recent_combines_with_text_search() {
        let t0 = Instant::now();
        let mut tree = TopicTree::default();
        tree.observe("a/temp", "1", false, t0);
        tree.observe("a/hum", "2", false, t0);
        let f = SearchFilter {
            query: "temp".into(),
            recent: RecentWindow::S5,
            ..SearchFilter::default()
        };
        let a = &tree.root.children["a"];
        assert!(node_matches(&a.children["temp"], "a/temp", &f, t0));
        assert!(!node_matches(&a.children["hum"], "a/hum", &f, t0));
    }

    #[test]
    fn retained_only_shows_retained_leaves() {
        let t0 = Instant::now();
        let mut tree = TopicTree::default();
        tree.observe("a/kept", "1", true, t0);
        tree.observe("a/live", "2", false, t0);
        tree.observe("b/live", "3", false, t0);
        let f = SearchFilter {
            retained_only: true,
            ..SearchFilter::default()
        };
        let r = &tree.root;
        assert!(node_matches(&r.children["a"], "a", &f, t0));
        assert!(node_matches(&r.children["a"].children["kept"], "a/kept", &f, t0));
        assert!(!node_matches(&r.children["a"].children["live"], "a/live", &f, t0));
        assert!(!node_matches(&r.children["b"], "b", &f, t0));
    }
}
