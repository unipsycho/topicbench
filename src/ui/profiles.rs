//! Left panel: edit profiles (incl. subscriptions), connect, All vs Connected.

use crate::mqtt::certs;
use crate::mqtt::pins::PinBoard;
use crate::mqtt::profile::{ConnectionProfile, MqttVersion, ProfileStore, ProfileTransport};
use crate::mqtt::publish::Qos;
use crate::mqtt::session::{SessionManager, SessionState};
use crate::mqtt::settings::AppSettings;
use crate::ui::hover_tip;
use crate::ui::shortcuts;
use crate::mqtt::subscribe;
use crate::ui::clipboard;
use crate::ui::flash;
use crate::ui::icons::{
    self, IconSet, CHROME_ACCENT_BORDER, CHROME_ACCENT_SOFT, CHROME_HOVER,
    CHROME_HEADING, CHROME_ROW, CHROME_SECTION, CHROME_TEXT, TINY_ICON,
};
use eframe::egui::{self, Color32, CursorIcon, RichText, Sense};
use std::path::Path;
use std::time::Instant;

/// DnD payload for reordering the Profiles list (profile id only — never mutates ids).
#[derive(Clone)]
struct ProfileDnd(String);

const ROW_H: f32 = 26.0;
const GRIP_W: f32 = 16.0;

/// Id salt for the profile Name field (Ctrl+E / F2 focus).
pub const PROFILE_NAME_ID: &str = "profile_edit_name";

fn session_status_parts(state: Option<SessionState>) -> (&'static str, Color32, bool) {
    let t = crate::ui::theme::chrome();
    match state {
        Some(SessionState::Connected) => ("Connected", crate::ui::theme::success(&t), false),
        Some(SessionState::Connecting) => ("Connecting", crate::ui::theme::warning(&t), true),
        Some(SessionState::Disconnected) => ("Disconnected", crate::ui::theme::danger(&t), false),
        None => ("Closed", icons::CHROME_MUTED(), false),
    }
}

/// Paint name + status chip + count badge into `body_rect` with the painter only
/// (no widgets → no click steal).
fn paint_profile_row_body(
    ui: &mut egui::Ui,
    _icons: &IconSet,
    body_rect: egui::Rect,
    name: &str,
    selected: bool,
    state: Option<SessionState>,
    msg_count: u64,
) {
    let (status_label, status_color, in_progress) = session_status_parts(state);
    let name_color = CHROME_TEXT();
    let z = icons::font_zoom_factor(ui);
    let name_galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        egui::FontId::proportional(14.0 * z),
        name_color,
    );

    let mut x = body_rect.left() + 4.0;
    let mid_y = body_rect.center().y;
    let painter = ui.painter().with_clip_rect(body_rect.intersect(ui.clip_rect()));
    let _ = selected;

    painter.galley(
        egui::pos2(x, mid_y - name_galley.size().y * 0.5),
        name_galley.clone(),
        name_color,
    );
    x += name_galley.size().x + 8.0;

    let pulse = in_progress.then(|| icons::pulse_phase(ui));
    let chip = icons::paint_status_chip(
        &painter,
        egui::pos2(x, mid_y),
        status_label,
        status_color,
        egui::FontId::proportional(11.5 * z),
        pulse,
        // Closed (no session) is outline-only; Connected/Connecting keep the fill.
        state.is_some(),
    );
    x = chip.right() + 6.0;

    if msg_count > 0 {
        icons::paint_count_badge(
            &painter,
            egui::pos2(x, mid_y),
            &format!("{msg_count}"),
            egui::FontId::monospace(11.0 * z),
        );
    }
}

const AUTOSAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

fn delete_pending_id() -> egui::Id {
    egui::Id::unique("profiles_delete_pending")
}

/// Ask for confirmation before deleting `id` (used by the row trash and the Delete shortcut).
pub fn request_delete(ctx: &egui::Context, id: &str) {
    ctx.data_mut(|d| d.insert_temp(delete_pending_id(), id.to_string()));
}

/// Write pending edits to disk now (no-op when nothing changed).
fn flush_autosave(_ctx: &egui::Context, profiles: &mut ProfileStore, status: &mut String) {
    if profiles.dirty_since.take().is_none() {
        return;
    }
    if let Err(e) = profiles.save() {
        *status = format!("Auto-save failed: {e}");
    }
}

fn profiles_base_w_id() -> egui::Id {
    egui::Id::unique("profiles_panel_base_w")
}

/// Collapsible sub-section: clickable header row (arrow + icon + title) over an indented body.
fn collapsible_section(
    ui: &mut egui::Ui,
    icons: &IconSet,
    key: &str,
    icon: &str,
    title: &str,
    default_open: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    let id = ui.make_persistent_id(("profile_section", key));
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, default_open);
    // Width pinned to the panel width captured before any section body ran —
    // an over-wide row in an open body must not widen the bars below it.
    let base_w = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(profiles_base_w_id()))
        .unwrap_or(f32::INFINITY);
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(base_w), 28.0),
        Sense::click(),
    );
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(id.with("hover"), resp.hovered(), 0.12);
    // Blend opaque colors first, then apply alpha (blend() drops alpha).
    let base = crate::ui::theme::blend(CHROME_SECTION(), CHROME_HOVER(), (255.0 * hover_t) as u16);
    if icons::chrome_is_light() {
        // Light: opaque frost bar with an outline, so the four sections read on white.
        ui.painter().rect_filled(rect, crate::ui::theme::radius::CONTROL, base);
        ui.painter().rect_stroke(
            rect,
            crate::ui::theme::radius::CONTROL,
            egui::Stroke::new(1.0_f32, CHROME_ACCENT_BORDER()),
            egui::StrokeKind::Inside,
        );
    } else {
        let fill = crate::ui::theme::with_alpha(base, (110.0 + 145.0 * hover_t) as u8);
        ui.painter()
            .rect_filled(rect, crate::ui::theme::radius::CONTROL, fill);
    }
    // Disclosure triangle.
    let c = egui::pos2(rect.left() + 12.0, rect.center().y);
    let pts = if state.is_open() {
        vec![
            egui::pos2(c.x - 4.0, c.y - 2.5),
            egui::pos2(c.x + 4.0, c.y - 2.5),
            egui::pos2(c.x, c.y + 3.5),
        ]
    } else {
        vec![
            egui::pos2(c.x - 2.5, c.y - 4.0),
            egui::pos2(c.x - 2.5, c.y + 4.0),
            egui::pos2(c.x + 3.5, c.y),
        ]
    };
    ui.painter()
        .add(egui::Shape::convex_polygon(pts, icons::CHROME_MUTED(), egui::Stroke::NONE));
    let mut x = rect.left() + 24.0;
    let gpx = TINY_ICON * 0.85;
    icons.paint_glyph(
        ui,
        icon,
        egui::Rect::from_center_size(
            egui::pos2(x + gpx * 0.5, rect.center().y),
            egui::vec2(gpx, gpx),
        ),
        CHROME_HEADING(),
    );
    x += gpx + 8.0;
    ui.painter().text(
        egui::pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(icons::zoomed_font_size(ui, 14.5)),
        CHROME_TEXT(),
    );
    if resp.clicked() {
        state.toggle(ui);
    }
    // Animated open/close (egui eases the body height over `animation_time`).
    state.show_body_unindented(ui, |ui| {
        // Body must never be wider than the header bar (no sideways drift).
        ui.set_max_width(rect.width());
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 6,
                right: 2,
                top: 4,
                bottom: 4,
            })
            .show(ui, body);
    });
    ui.add_space(4.0);
}

/// Returns true when the header's "New profile" button was clicked.
pub fn draw(
    ui: &mut egui::Ui,
    profiles: &mut ProfileStore,
    sessions: &mut SessionManager,
    pins: &mut PinBoard,
    settings: &mut AppSettings,
    icons: &IconSet,
    draft_filter: &mut String,
    status: &mut String,
    ctx: &egui::Context,
    request_editor_focus: &mut bool,
    show_password: &mut bool,
) -> bool {
    let mut new_clicked = false;
    let base_w = ui.available_width();
    ui.ctx().data_mut(|d| d.insert_temp(profiles_base_w_id(), base_w));
    icons::section_header_bar(ui, |ui| {
        icons::section_icon(ui, icons, "profile");
        icons::section_title(ui, "Profiles");
        icons::section_help(
            ui,
            "Profiles — your broker connections. Add one with New, set the host, port, TLS and \
             credentials, then Connect.\n\nSubscriptions on each profile control which topics \
             feed the Topic tree and Payload panels.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::text_icon_button(
                ui,
                icons,
                "profile_add",
                "New",
                "New profile (Ctrl+N)",
            )
            .clicked()
            {
                new_clicked = true;
            }
        });
    });
    ui.add_space(4.0);

    // Selectable full-width list rows; drag-reorder only from the left grip handle.
    let now = Instant::now();
    let ids: Vec<String> = profiles.ids_in_order();
    let row_bg = CHROME_ROW();
    let row_bg_sel = CHROME_ACCENT_SOFT();
    let mut pending_reorder: Option<(String, String, bool)> = None;
    let mut select_clicked: Option<String> = None;
    let mut menu_pick: Option<(String, ProfileMenu)> = None;
    let row_count = ids.len();
    for (row_i, id) in ids.iter().enumerate() {
        let Some(profile) = profiles.profiles.get(id) else {
            continue;
        };
        let session = sessions.open.get(id);

        let selected = profiles.selected_id.as_deref() == Some(id.as_str());
        let state = session.map(|s| s.state);
        let msg_count = session.map(|s| s.message_count).unwrap_or(0);
        let flash_until = session.and_then(|s| s.flash_until);
        let name = profile.name.clone();
        let _ = row_bg;

        // One layout slot for the row; sub-rects handle grip drag vs body click.
        let (row_rect, drop_response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::hover());
        let row_hovered = ui.rect_contains_pointer(row_rect);
        let hover_t = ui.ctx().animate_bool_with_time(
            egui::Id::unique(("profile_row_hover", id.as_str())),
            row_hovered,
            0.12,
        );
        let radius = crate::ui::theme::radius::CONTROL as f32;
        if selected {
            ui.painter().rect_filled(row_rect, radius, row_bg_sel);
            // Accent bar on the leading edge marks the active profile.
            let bar = egui::Rect::from_min_size(
                row_rect.left_top() + egui::vec2(0.0, 5.0),
                egui::vec2(3.0, ROW_H - 10.0),
            );
            ui.painter().rect_filled(bar, 1.5, CHROME_ACCENT_BORDER());
        } else if hover_t > 0.0 {
            ui.painter().rect_filled(
                row_rect,
                radius,
                crate::ui::theme::with_alpha(CHROME_HOVER(), (200.0 * hover_t) as u8),
            );
        }
        flash::paint_inset(ui, row_rect, flash::flash_stroke(flash_until, now));

        let grip_rect = egui::Rect::from_min_size(
            egui::pos2(row_rect.left() + 2.0, row_rect.top()),
            egui::vec2(GRIP_W, ROW_H),
        );
        let del_w = TINY_ICON + 6.0;
        let del_rect = egui::Rect::from_min_size(
            egui::pos2(row_rect.right() - del_w - 2.0, row_rect.top()),
            egui::vec2(del_w, ROW_H),
        );
        let body_rect = egui::Rect::from_min_max(
            egui::pos2(grip_rect.right() + 2.0, row_rect.top()),
            egui::pos2(del_rect.left() - 2.0, row_rect.bottom()),
        );

        icons::paint_drag_grip(ui, grip_rect);
        let grip_id = egui::Id::unique(("profile_grip", id.as_str()));
        let grip_response = hover_tip::attach(
            ui.interact(grip_rect, grip_id, Sense::drag())
                .on_hover_cursor(CursorIcon::Grab),
            "Drag to reorder",
        );
        // Payload only while the grip is dragged — body clicks never start reorder.
        if grip_response.dragged() {
            grip_response.dnd_set_drag_payload(ProfileDnd(id.clone()));
        }
        if ui.ctx().is_being_dragged(grip_id) {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                let layer = egui::LayerId::new(egui::Order::Tooltip, grip_id);
                let preview = egui::Rect::from_center_size(pos, egui::vec2(GRIP_W, ROW_H));
                ui.ctx()
                    .layer_painter(layer)
                    .rect_filled(preview, 2.0, CHROME_HOVER());
                // Grip dots on the floating preview.
                let color = icons::CHROME_MUTED();
                let r = 1.2_f32;
                let cx = preview.center().x;
                let cy = preview.center().y;
                for col in [-1.0_f32, 1.0] {
                    for row in [-1.0_f32, 0.0, 1.0] {
                        ui.ctx().layer_painter(layer).circle_filled(
                            egui::pos2(cx + col * 3.0, cy + row * 3.5),
                            r,
                            color,
                        );
                    }
                }
            }
        }

        // Painter-only body content — no Labels/Images that steal the select click.
        paint_profile_row_body(ui, icons, body_rect, &name, selected, state, msg_count);
        let body_response = ui.interact(
            body_rect,
            egui::Id::unique(("profile_body", id.as_str())),
            Sense::click(),
        );

        // Delete (red trash) at the right edge → confirmation dialog.
        let del_resp = hover_tip::attach(
            ui.interact(
                del_rect,
                egui::Id::unique(("profile_del", id.as_str())),
                Sense::click(),
            ),
            "Delete profile",
        );
        // Trash only appears on row hover (muted), turning red when aimed at.
        if del_resp.hovered() {
            ui.painter().rect_filled(
                del_rect.shrink2(egui::vec2(0.0, 3.0)),
                crate::ui::theme::radius::CONTROL,
                crate::ui::theme::with_alpha(icons.glyph_color("delete_red"), 40),
            );
        }
        if hover_t > 0.01 || selected {
            let base = if del_resp.hovered() {
                icons.glyph_color("delete_red")
            } else {
                icons::CHROME_MUTED()
            };
            let a = if selected { hover_t.max(0.45) } else { hover_t };
            let px = TINY_ICON * 0.8;
            icons.paint_glyph(
                ui,
                "delete_red",
                egui::Rect::from_center_size(del_rect.center(), egui::vec2(px, px)),
                crate::ui::theme::with_alpha(base, (255.0 * a) as u8),
            );
        }
        if del_resp.clicked() {
            request_delete(ctx, id);
        }

        // Drop target = whole row (insert before/after by pointer Y).
        if let Some(payload) = drop_response.dnd_hover_payload::<ProfileDnd>() {
            if payload.0.as_str() != id.as_str() {
                let after = drop_response
                    .hover_pos()
                    .map(|p| p.y > drop_response.rect.center().y)
                    .unwrap_or(false);
                let y = if after {
                    drop_response.rect.bottom()
                } else {
                    drop_response.rect.top()
                };
                ui.painter().hline(
                    drop_response.rect.x_range(),
                    y,
                    egui::Stroke::new(2.0_f32, CHROME_ACCENT_BORDER()),
                );
                ui.painter().rect_filled(
                    drop_response.rect,
                    2.0,
                    Color32::from_rgba_unmultiplied(
                        CHROME_HOVER().r(),
                        CHROME_HOVER().g(),
                        CHROME_HOVER().b(),
                        80,
                    ),
                );
            }
        }
        if let Some(payload) = drop_response.dnd_release_payload::<ProfileDnd>() {
            if payload.0.as_str() != id.as_str() {
                let after = drop_response
                    .interact_pointer_pos()
                    .or_else(|| drop_response.hover_pos())
                    .map(|p| p.y > drop_response.rect.center().y)
                    .unwrap_or(false);
                pending_reorder = Some((payload.0.clone(), id.clone(), after));
            }
        }

        if body_response.clicked() {
            select_clicked = Some(id.clone());
        }
        body_response.context_menu(|ui| {
            if let Some(p) = profile_menu(ui, ctx, state, row_i, row_count) {
                menu_pick = Some((id.clone(), p));
            }
        });
        // No inter-row gap — tighter Profiles list.
    }
    if let Some((id, pick)) = menu_pick {
        apply_profile_menu(
            ctx, profiles, sessions, pins, settings, status, request_editor_focus, show_password,
            &id, pick,
        );
    }
    if let Some(id) = select_clicked {
        if profiles.selected_id.as_deref() != Some(id.as_str()) {
            // Persist edits to the profile we're leaving before switching.
            flush_autosave(ctx, profiles, status);
            *show_password = false;
        }
        profiles.selected_id = Some(id);
    }
    if let Some((dragged, target, after)) = pending_reorder {
        if profiles.reorder(&dragged, &target, after) {
            match profiles.save() {
                Ok(()) => *status = format!("Reordered profiles ({})", profiles.last_io),
                Err(e) => *status = format!("Reorder saved in memory; disk: {e}"),
            }
        }
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);

    let selected_id = profiles.selected_id.clone();
    match selected_id {
        Some(id) if profiles.profiles.contains_key(&id) => {
            draw_selected(
                ui,
                profiles,
                sessions,
                pins,
                settings,
                icons,
                draft_filter,
                status,
                ctx,
                request_editor_focus,
                show_password,
                &id,
            );
        }
        _ => {
            ui.weak("No profile selected.");
        }
    }

    // Debounced auto-save of edits.
    if let Some(since) = profiles.dirty_since {
        if since.elapsed() >= AUTOSAVE_DELAY {
            flush_autosave(ctx, profiles, status);
        } else {
            ctx.request_repaint_after(AUTOSAVE_DELAY);
        }
    }

    draw_delete_confirm(ctx, profiles, sessions, status, show_password);
    new_clicked
}

/// Profile row right-click choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProfileMenu {
    ToggleConnect,
    Reconnect,
    Duplicate,
    Rename,
    CopyAddress,
    CopyClientId,
    Diagnose,
    ClearTree,
    MoveUp,
    MoveDown,
    Delete,
}

fn profile_menu(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    state: Option<SessionState>,
    row_i: usize,
    row_count: usize,
) -> Option<ProfileMenu> {
    let live = matches!(state, Some(SessionState::Connected) | Some(SessionState::Connecting));
    let connected = state == Some(SessionState::Connected);
    let mut pick = None;
    if ui.button(if live { "Disconnect" } else { "Connect" }).clicked() {
        pick = Some(ProfileMenu::ToggleConnect);
    }
    if live && ui.button("Reconnect").clicked() {
        pick = Some(ProfileMenu::Reconnect);
    }
    ui.separator();
    if ui.button("Duplicate").clicked() {
        pick = Some(ProfileMenu::Duplicate);
    }
    if ui.button("Rename").clicked() {
        pick = Some(ProfileMenu::Rename);
    }
    ui.separator();
    if ui.button("Copy broker address").clicked() {
        pick = Some(ProfileMenu::CopyAddress);
    }
    if ui.button("Copy client ID").clicked() {
        pick = Some(ProfileMenu::CopyClientId);
    }
    if crate::pro::has(crate::pro::Entitlement::Diagnose)
        && crate::ui::diagnose_panel::button_visible(ctx)
        && ui.button("Diagnose connection…").clicked()
    {
        pick = Some(ProfileMenu::Diagnose);
    }
    if ui
        .add_enabled(connected, egui::Button::new("Clear topic tree (local)"))
        .clicked()
    {
        pick = Some(ProfileMenu::ClearTree);
    }
    ui.separator();
    if ui.add_enabled(row_i > 0, egui::Button::new("Move up")).clicked() {
        pick = Some(ProfileMenu::MoveUp);
    }
    if ui
        .add_enabled(row_i + 1 < row_count, egui::Button::new("Move down"))
        .clicked()
    {
        pick = Some(ProfileMenu::MoveDown);
    }
    ui.separator();
    let danger = crate::ui::theme::danger(&crate::ui::theme::chrome());
    if ui.button(RichText::new("Delete…").color(danger)).clicked() {
        pick = Some(ProfileMenu::Delete);
    }
    if pick.is_some() {
        ui.close();
    }
    pick
}

#[allow(clippy::too_many_arguments)]
fn apply_profile_menu(
    ctx: &egui::Context,
    profiles: &mut ProfileStore,
    sessions: &mut SessionManager,
    pins: &mut PinBoard,
    settings: &mut AppSettings,
    status: &mut String,
    request_editor_focus: &mut bool,
    show_password: &mut bool,
    id: &str,
    pick: ProfileMenu,
) {
    // Every action targets this row, so select it first (persisting edits to the old one).
    if profiles.selected_id.as_deref() != Some(id) {
        flush_autosave(ctx, profiles, status);
        *show_password = false;
        profiles.selected_id = Some(id.to_string());
    }
    let Some(profile) = profiles.profiles.get(id).cloned() else {
        return;
    };
    let max_pkt = AppSettings::clamp_max_packet(settings.max_packet_bytes);
    let save = |profiles: &mut ProfileStore, status: &mut String, ok: String| {
        match profiles.save() {
            Ok(()) => *status = ok,
            Err(e) => *status = format!("{ok} (saved in memory; disk: {e})"),
        }
    };
    match pick {
        ProfileMenu::ToggleConnect => {
            let connecting = !matches!(
                sessions.open.get(id).map(|s| s.state),
                Some(SessionState::Connected) | Some(SessionState::Connecting)
            );
            match sessions.toggle(&profile, max_pkt, ctx, pins) {
                Ok(msg) => {
                    settings.remember_connected(id, connecting);
                    if connecting {
                        pins.restore_from_profile(&profile);
                    }
                    *status = msg;
                }
                Err(e) => *status = e,
            }
        }
        ProfileMenu::Reconnect => {
            // connect() bumps the generation and stops the old worker first.
            pins.clear_tree_focus_for(id);
            match sessions.connect(&profile, max_pkt, ctx) {
                Ok(()) => {
                    pins.restore_from_profile(&profile);
                    *status = format!("Reconnecting {}", profile.name);
                }
                Err(e) => *status = e,
            }
        }
        ProfileMenu::Duplicate => {
            if let Some(new_id) = profiles.duplicate(id) {
                let name = profiles.profiles[&new_id].name.clone();
                save(profiles, status, format!("Duplicated profile → {name}"));
                *request_editor_focus = true;
            }
        }
        ProfileMenu::Rename => *request_editor_focus = true,
        ProfileMenu::CopyAddress => {
            let addr = profile.endpoint_label();
            ctx.copy_text(addr.clone());
            *status = format!("Copied broker address: {addr}");
        }
        ProfileMenu::CopyClientId => {
            if profile.unique_client_id {
                *status = "This profile uses a fresh UUID client ID on every connect".into();
            } else {
                ctx.copy_text(profile.client_id.clone());
                *status = format!("Copied client ID: {}", profile.client_id);
            }
        }
        ProfileMenu::Diagnose => crate::ui::diagnose_panel::request_open(ctx, id),
        ProfileMenu::ClearTree => {
            if let Some(session) = sessions.open.get_mut(id) {
                session.topic_tree = Default::default();
                session.traffic.clear();
                pins.clear_tree_focus_for(id);
                *status = format!("Cleared topic tree for {} (local only)", profile.name);
            }
        }
        ProfileMenu::MoveUp | ProfileMenu::MoveDown => {
            let delta = if pick == ProfileMenu::MoveUp { -1 } else { 1 };
            if profiles.move_by(id, delta) {
                save(profiles, status, format!("Moved {}", profile.name));
            }
        }
        ProfileMenu::Delete => request_delete(ctx, id),
    }
}

fn draw_delete_confirm(
    ctx: &egui::Context,
    profiles: &mut ProfileStore,
    sessions: &mut SessionManager,
    status: &mut String,
    show_password: &mut bool,
) {
    let Some(id) = ctx.data_mut(|d| d.get_temp::<String>(delete_pending_id())) else {
        return;
    };
    let Some(name) = profiles.profiles.get(&id).map(|p| p.name.clone()) else {
        ctx.data_mut(|d| d.remove::<String>(delete_pending_id()));
        return;
    };
    let mut confirm = false;
    let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Window::new("Delete profile?")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(format!("Delete profile \"{name}\"?"));
            ui.weak("Its saved password is removed too. This cannot be undone.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Delete").color(crate::ui::theme::danger(&crate::ui::theme::chrome())))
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
        ctx.data_mut(|d| d.remove::<String>(delete_pending_id()));
        sessions.close(&id);
        if profiles.delete(&id) {
            *show_password = false;
            *status = match profiles.save() {
                Ok(()) => format!("Deleted profile {name}"),
                Err(e) => format!("Deleted profile {name}; disk: {e}"),
            };
        }
    } else if cancel {
        ctx.data_mut(|d| d.remove::<String>(delete_pending_id()));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_selected(
    ui: &mut egui::Ui,
    profiles: &mut ProfileStore,
    sessions: &mut SessionManager,
    pins: &mut PinBoard,
    settings: &mut AppSettings,
    icons: &IconSet,
    draft_filter: &mut String,
    status: &mut String,
    ctx: &egui::Context,
    request_editor_focus: &mut bool,
    show_password: &mut bool,
    id: &str,
) {
    let id = id.to_string();

    // Connect / Disconnect sits above the editor.
    let live = sessions.open.get(&id).map(|s| s.state);
    let (label, icon_name) = match live {
        Some(SessionState::Connected) | Some(SessionState::Connecting) => {
            ("Disconnect", "disconnect")
        }
        _ => ("Connect", "connect"),
    };
    let connect_tip = shortcuts::tip(
        if label == "Disconnect" {
            "Disconnect selected profile"
        } else {
            "Connect selected profile"
        },
        "Ctrl+Enter",
    );
    let row_h = 30.0;
    let dx_w = if crate::ui::diagnose_panel::button_visible(ctx) {
        row_h + ui.spacing().item_spacing.x
    } else {
        0.0
    };
    let btn_size = egui::vec2((ui.available_width() - dx_w).max(60.0), row_h);
    let connect_clicked = ui
        .horizontal(|ui| {
            let clicked = if let Some(tex) = icons.get(icon_name) {
                hover_tip::attach(
                    ui.add(
                        connect_style(
                            egui::Button::image_and_text(
                                egui::Image::new(tex)
                                    .fit_to_exact_size(egui::vec2(TINY_ICON, TINY_ICON)),
                                label,
                            ),
                            label == "Connect",
                        )
                        .min_size(btn_size),
                    ),
                    connect_tip,
                )
                .clicked()
            } else {
                hover_tip::attach(
                    ui.add(connect_style(egui::Button::new(label), label == "Connect").min_size(btn_size)),
                    connect_tip,
                )
                .clicked()
            };
            crate::ui::diagnose_panel::draw_button(ui, ctx, icons, &id, row_h);
            clicked
        })
        .inner;
    if connect_clicked {
        flush_autosave(ctx, profiles, status);
        let profile = profiles.profiles.get(&id).cloned();
        if let Some(profile) = profile {
            let connecting = !matches!(
                sessions.open.get(&id).map(|s| s.state),
                Some(SessionState::Connected) | Some(SessionState::Connecting)
            );
            let max_pkt = AppSettings::clamp_max_packet(settings.max_packet_bytes);
            match sessions.toggle(&profile, max_pkt, ctx, pins) {
                Ok(msg) => {
                    settings.remember_connected(&id, connecting);
                    if connecting {
                        if let Some(p) = profiles.profiles.get(&id) {
                            pins.restore_from_profile(p);
                        }
                    }
                    *status = msg;
                }
                Err(e) => *status = e,
            }
        }
    }
    if let Some(session) = sessions.open.get(&id) {
        ui.weak(&session.detail);
    }
    ui.add_space(6.0);

    let Some(profile) = profiles.profiles.get_mut(&id) else {
        return;
    };
    // Snapshot to detect edits for auto-save.
    // `password` is skip_serializing, so track it separately from the JSON snapshot.
    let before = (serde_json::to_string(&*profile).ok(), profile.password.clone());

    collapsible_section(ui, icons, "connection", "broker_server", "Connection", true, |ui| {
        ui.horizontal(|ui| {
            hover_tip::attach(
                ui.label("Name"),
                shortcuts::tip("Focus profile editor", "Ctrl+E / F2"),
            );
            let resp = hover_tip::attach(
                ui.add(
                    egui::TextEdit::singleline(&mut profile.name)
                        .id_salt(PROFILE_NAME_ID)
                        .desired_width(ui.available_width()),
                ),
                shortcuts::tip("Focus profile editor", "Ctrl+E / F2"),
            );
            if *request_editor_focus {
                resp.request_focus();
                *request_editor_focus = false;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Color");
            let mut rgb = profile.color_rgb;
            let color_resp = hover_tip::attach(
                ui.color_edit_button_srgb(&mut rgb),
                "Topic tree + sticky labels",
            );
            if color_resp.changed() {
                profile.color_rgb = rgb;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Host");
            ui.add(egui::TextEdit::singleline(&mut profile.host).desired_width(ui.available_width()));
        });
        // Port + MQTT / WebSocket beside it; TLS turns MQTT→MQTTS and WS→WSS.
        ui.horizontal(|ui| {
            ui.label("Port");
            ui.add(egui::DragValue::new(&mut profile.port).range(1..=65535));
            let prev = profile.transport;
            egui::ComboBox::from_id_salt(("profile_transport", id.as_str()))
                .selected_text(profile.transport.label())
                .width(100.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut profile.transport, ProfileTransport::Mqtt, "MQTT");
                    ui.selectable_value(
                        &mut profile.transport,
                        ProfileTransport::WebSocket,
                        "WebSocket",
                    );
                });
            if profile.transport != prev {
                nudge_port_for_transport(profile, prev);
            }
            ui.weak(profile.protocol_badge());
        });
        if profile.transport == ProfileTransport::WebSocket {
            ui.horizontal(|ui| {
                ui.label("WS path");
                ui.add(
                    egui::TextEdit::singleline(&mut profile.ws_path)
                        .desired_width(ui.available_width().min(160.0))
                        .hint_text("/mqtt"),
                );
            });
        }
        ui.horizontal(|ui| {
            ui.label("MQTT");
            egui::ComboBox::from_id_salt(("profile_mqtt_ver", id.as_str()))
                .selected_text(profile.mqtt_version.label())
                .width(72.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut profile.mqtt_version, MqttVersion::V311, "3.1.1");
                    ui.selectable_value(&mut profile.mqtt_version, MqttVersion::V5, "5");
                });
            if profile.mqtt_version.is_v5() {
                ui.label("Session expiry (s)");
                hover_tip::attach(
                    ui.add(
                        egui::DragValue::new(&mut profile.session_expiry_secs)
                            .range(0..=u32::MAX)
                            .speed(1.0),
                    ),
                    "MQTT 5 session expiry interval. 0 = expire on disconnect (like clean session).",
                );
            }
        });
        let tls_label = if profile.transport == ProfileTransport::WebSocket {
            "Use TLS (WSS)"
        } else {
            "Use TLS"
        };
        hover_tip::attach(
            ui.checkbox(&mut profile.use_tls, tls_label),
            "TLS for MQTT TCP, or WSS for WebSocket (HTTPS-style encryption)",
        );
        // Optional certs folder for AWS IoT–style CA + client cert + key.
        ui.horizontal(|ui| {
            icons::tiny_image(ui, icons, "tls_security");
            ui.label("Certs folder");
            // Fill what's left after the trailing pick/clear icons — a fixed width
            // overflowed narrow panels and let the list scroll sideways.
            let trailing = if profile.certs_dir.trim().is_empty() { 1.0 } else { 2.0 };
            let edit_w = (ui.available_width()
                - trailing * (icons::TINY_ICON + 4.0 + ui.spacing().item_spacing.x))
                .max(40.0);
            ui.add(
                egui::TextEdit::singleline(&mut profile.certs_dir)
                    .desired_width(edit_w)
                    .hint_text("/path/to/certs"),
            );
            // Off-thread native dialog — avoid Linux Wayland "app hung" ANR.
            let certs_dlg = egui::Id::unique("dlg_certs_folder");
            if icons
                .tiny(ui, "certificates", false, "Choose certs folder")
                .clicked()
            {
                crate::ui::native_dialog::begin_path(
                    ui.ctx(),
                    certs_dlg,
                    crate::ui::native_dialog::PathOp::PickFolder,
                    |d| d.set_title("MQTT TLS / WSS certs folder"),
                );
            }
            if let Some(Some(path)) = crate::ui::native_dialog::poll_path(ui.ctx(), certs_dlg) {
                profile.certs_dir = path.display().to_string();
                profile.use_tls = true;
            }
            if !profile.certs_dir.trim().is_empty()
                && icons
                    .tiny(ui, "close_red", false, "Clear certs folder")
                    .clicked()
            {
                profile.certs_dir.clear();
            }
        });
        // Show which three files were auto-detected (or the error).
        let certs_trim = profile.certs_dir.trim().to_string();
        if !certs_trim.is_empty() {
            match certs::discover(Path::new(&certs_trim)) {
                Ok(resolved) => {
                    ui.weak(format!(
                        "CA: {}  ·  Cert: {}  ·  Key: {}",
                        resolved.ca_name(),
                        resolved.cert_name(),
                        resolved.key_name()
                    ));
                    if profile.transport == ProfileTransport::Mqtt && profile.port == 1883 {
                        ui.weak("Tip: AWS IoT typically uses port 8883 with TLS.");
                    }
                }
                Err(e) => {
                    ui.colored_label(crate::ui::theme::danger(&crate::ui::theme::chrome()), e);
                }
            }
        }
    });

    collapsible_section(ui, icons, "credentials", "user_credentials", "Credentials", false, |ui| {
        ui.horizontal(|ui| {
            ui.label("Client ID");
            // Static ID kept when Unique is off; disabled while UUID overrides CONNECT.
            let edit = egui::TextEdit::singleline(&mut profile.client_id);
            if profile.unique_client_id {
                ui.add_enabled(false, edit);
            } else {
                ui.add(edit);
            }
        });
        hover_tip::attach(
            ui.checkbox(&mut profile.unique_client_id, "Unique client ID (UUID)"),
            "Use a fresh UUID as the MQTT client ID on each connect. Avoids \"client already connected\" when multiple TopicBench instances share this profile.",
        );
        ui.horizontal(|ui| {
            ui.label("Username");
            ui.add(egui::TextEdit::singleline(&mut profile.username).desired_width(ui.available_width()));
        });
        // Password + Show/Hide text toggle (masked by default).
        ui.horizontal(|ui| {
            ui.label("Password");
            ui.add(
                egui::TextEdit::singleline(&mut profile.password)
                    .password(!*show_password)
                    .desired_width(ui.available_width().min(160.0)),
            );
            let label = if *show_password { "Hide" } else { "Show" };
            if ui
                .small_button(label)
                .on_hover_text(if *show_password {
                    "Hide password"
                } else {
                    "Show password"
                })
                .clicked()
            {
                *show_password = !*show_password;
            }
        });
    });

    // Last Will — broker publishes on unclean disconnect only.
    let will_open = profile.will_enabled;
    collapsible_section(ui, icons, "last_will", "last_will_security", "Last Will", will_open, |ui| {
        hover_tip::attach(
            ui.checkbox(&mut profile.will_enabled, "Enable Last Will"),
            "Broker publishes this message only if the client disconnects uncleanly (crash / network drop). Graceful Disconnect discards the will.",
        );
        ui.add_enabled_ui(profile.will_enabled, |ui| {
            ui.horizontal(|ui| {
                ui.label("Topic");
                ui.add(
                    egui::TextEdit::singleline(&mut profile.will_topic)
                        .desired_width(ui.available_width().min(200.0))
                        .hint_text("status/topicbench"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Payload");
                ui.add(
                    egui::TextEdit::singleline(&mut profile.will_payload)
                        .desired_width(ui.available_width().min(200.0))
                        .hint_text("offline"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("QoS");
                ui.selectable_value(&mut profile.will_qos, Qos::AtMostOnce, "0");
                ui.selectable_value(&mut profile.will_qos, Qos::AtLeastOnce, "1");
                ui.selectable_value(&mut profile.will_qos, Qos::ExactlyOnce, "2");
                ui.checkbox(&mut profile.will_retain, "Retain");
            });
        });
    });

    // Profile subscriptions (saved with profile; applied on connect)
    let sub_title = if profile.subscriptions.is_empty() {
        "Subscriptions".to_string()
    } else {
        format!("Subscriptions ({})", profile.subscriptions.len())
    };
    collapsible_section(ui, icons, "subscriptions", "subscribe_topic", &sub_title, true, |ui| {

        // Topic filters as a Profiles-style list (row strip + centered red trash).
        let mut remove_at: Option<usize> = None;
        let sub_row_bg = CHROME_ROW();
        if profile.subscriptions.is_empty() {
            ui.weak("No filters yet.");
        } else {
            for (i, sub) in profile.subscriptions.iter().enumerate() {
                // Full-height remove hit target; paint delete_red at its center.
                let row_h = TINY_ICON + 8.0;
                let (rect, _response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), row_h),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(rect, 2.0, sub_row_bg);
                let btn_w = TINY_ICON + 4.0;
                let remove_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.right() - btn_w - 4.0, rect.top()),
                    egui::vec2(btn_w, row_h),
                );
                let text_rect = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 8.0, rect.top()),
                    egui::pos2(remove_rect.left() - 4.0, rect.bottom()),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(text_rect), |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        clipboard::topic_label(ui, sub, status);
                    });
                });
                let rm_id = ui.scope_id().with(("sub_rm", i));
                let rm_resp = hover_tip::attach(
                    ui.interact(remove_rect, rm_id, Sense::click()),
                    "Remove filter",
                );
                if rm_resp.hovered() {
                    ui.painter().rect_filled(remove_rect, 2.0, CHROME_HOVER());
                }
                if let Some(tex) = icons.get("delete_red") {
                    egui::Image::new(tex)
                        .fit_to_exact_size(egui::vec2(TINY_ICON, TINY_ICON))
                        .maintain_aspect_ratio(true)
                        .paint_at(
                            ui,
                            egui::Rect::from_center_size(
                                remove_rect.center(),
                                egui::vec2(TINY_ICON, TINY_ICON),
                            ),
                        );
                }
                if rm_resp.clicked() {
                    remove_at = Some(i);
                }
                ui.add_space(2.0);
            }
        }
        if let Some(i) = remove_at {
            if i < profile.subscriptions.len() {
                let removed = profile.subscriptions.remove(i);
                let filters = profile.subscriptions.clone();
                let _ = sessions.apply_profile_subscriptions(&id, &filters);
                *status = format!("Removed filter {removed}");
            }
        }

        ui.horizontal(|ui| {
            let filter_resp = ui.add(
                egui::TextEdit::singleline(draft_filter)
                    .desired_width(ui.available_width().min(160.0))
                    .hint_text("topic/#")
                    .font(egui::TextStyle::Monospace),
            );
            let _ = hover_tip::attach(filter_resp, "Topic filter for this profile — `+` / `#` wildcards OK");
            if ui.button("Add").clicked() {
                let filter = draft_filter.trim().to_string();
                match subscribe::add_subscription(&mut profile.subscriptions, &filter) {
                    Ok(()) => {
                        let filters = profile.subscriptions.clone();
                        let _ = sessions.apply_profile_subscriptions(&id, &filters);
                        draft_filter.clear();
                        *status = format!("Added filter {filter}");
                    }
                    Err(e) => *status = e,
                }
            }
        });
    });

    sessions.sync_profile_name(&id, &profile.name);

    // Mark dirty when anything changed this frame; the debounced tick in `draw` saves.
    let after = (serde_json::to_string(&*profile).ok(), profile.password.clone());
    if before != after {
        profiles.dirty_since.get_or_insert_with(Instant::now);
        ctx.request_repaint_after(AUTOSAVE_DELAY);
    }
}

/// Soft-nudge common default ports when switching MQTT ↔ WebSocket.
fn nudge_port_for_transport(profile: &mut ConnectionProfile, prev: ProfileTransport) {
    match (prev, profile.transport) {
        (ProfileTransport::Mqtt, ProfileTransport::WebSocket) => {
            if profile.port == 1883 || profile.port == 8883 {
                profile.port = if profile.want_tls() { 8084 } else { 8083 };
            }
        }
        (ProfileTransport::WebSocket, ProfileTransport::Mqtt) => {
            if matches!(profile.port, 8000 | 8083 | 8084 | 9001) {
                profile.port = if profile.want_tls() { 8883 } else { 1883 };
            }
        }
        _ => {}
    }
}

/// Connect is the primary action; Disconnect stays secondary.
fn connect_style(btn: egui::Button<'_>, primary: bool) -> egui::Button<'_> {
    if primary {
        btn.fill(icons::CHROME_ACCENT_SOFT())
            .stroke(egui::Stroke::new(1.0_f32, icons::CHROME_ACCENT_BORDER()))
    } else {
        btn
    }
}
