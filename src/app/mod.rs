//! Top-level eframe app: Office-style ribbon chrome, optional panels, settings viewport.

mod actions;
mod layout;
mod settings_modal;

use crate::mqtt::pins::PinBoard;
use crate::mqtt::profile::ProfileStore;
use crate::mqtt::publish::{PublishDraft, PublishHistory};
use crate::mqtt::session::SessionManager;
use crate::mqtt::settings::AppSettings;
use crate::mqtt::window_geom::WinGeom;
use crate::ui::flash;
use crate::ui::icons::{IconSet, CHROME_BG};
use crate::ui::payload_panel::{PayloadSearch, PoppedPayload};
use crate::ui::search_bar::SearchFilter;
use crate::ui::splash::SplashIntro;
use crate::update::{self, ReleaseInfo, UpdateService, UpdateStatus};
use eframe::egui::{self};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Profiles left panel: resize handle cannot drag narrower than this (no see-through gap).
/// Profiles side panel floor — half of the prior 240 so Topic tree can shrink further.
const PROFILES_PANEL_MIN_W: f32 = 120.0;

/// Which optional panels are visible (ribbon toggles).
#[derive(Clone, Debug)]
struct PanelVisibility {
    /// Left profiles side panel (toggle from Profiles ribbon group).
    profiles: bool,
    /// Off by default — doesn't dominate the UI.
    live_traffic: bool,
    stickies: bool,
    topic_tree: bool,
    /// Off by default — only when publishing.
    publish: bool,
    /// Off by default — Value view for the selected tree topic.
    payload: bool,
}

impl Default for PanelVisibility {
    fn default() -> Self {
        Self {
            profiles: true,
            live_traffic: false,
            stickies: true,
            topic_tree: true,
            publish: false,
            payload: false,
        }
    }
}

/// Root UI state for the MQTT Explorer–style monitor.
pub struct MqttMonitorApp {
    pub profiles: ProfileStore,
    pub sessions: SessionManager,
    pub pins: PinBoard,
    pub publish: PublishDraft,
    pub publish_history: PublishHistory,
    pub settings: AppSettings,
    pub search: SearchFilter,
    /// Draft topic filter while editing a profile’s subscriptions.
    pub sub_draft: String,
    pub status: String,
    /// When `status` last changed — right-side strip fades after 1 minute idle.
    status_changed_at: Instant,
    /// Shadow of `status` so we detect mutations from any panel/action.
    status_snap: String,
    /// Topic Bench wordmark (ribbon + About) — hi-res source, integer-scaled per slot.
    tb_logo: layout::TbLogo,
    /// Agile Automation mark for About — hi-res source, integer-scaled per slot.
    aa_about: layout::AaAboutLogo,
    icons: IconSet,
    panels: PanelVisibility,
    settings_open: bool,
    shortcuts_open: bool,
    /// About overlay (opened from the top-left TopicBench logo).
    about_open: bool,
    /// When About last opened — drives the delayed Topic Bench Pro reveal.
    about_opened_at: Option<Instant>,
    focus_search: bool,
    focus_profile_editor: bool,
    /// Profiles panel was opened by New (auto-close on next Save).
    auto_reconnect_done: bool,
    /// Find-in-payload query / match cursor for the Payload side panel.
    payload_search: PayloadSearch,
    /// Profile password field: plain text when true (session UI only; resets on profile switch).
    show_profile_password: bool,
    /// Settings modal draft — applied on Save, discarded on Cancel / Escape / backdrop.
    settings_draft: Option<AppSettings>,
    /// Topic-tree brokers popped out to their own OS windows (profile ids).
    topic_tree_undocked: HashSet<String>,
    /// Payload topics locked into floating windows (each keeps its own topic).
    payload_popped: Vec<PoppedPayload>,
    /// Startup AA logo intro; dropped when finished / skipped.
    splash: Option<SplashIntro>,
    /// Background GitHub Releases check / install.
    update_service: UpdateService,
    update_status: UpdateStatus,
    /// Offer shown in the update modal (also kept while Remind/Skip hides the modal).
    update_offer: Option<ReleaseInfo>,
    update_modal_open: bool,
    /// Session-only Remind me later (also persisted ~24h via settings).
    update_remind_session: bool,
    /// Startup checks stay quiet on failure; manual Check now surfaces in Settings.
    update_check_quiet: bool,
    /// Startup auto-check fired once after splash.
    update_auto_check_done: bool,
    /// Extra note when install fell back to opening the browser.
    update_modal_fallback_note: Option<String>,
    /// Last Pro sidecar update probe (None = Pro not answering; hide Pro lines).
    pro_update_info: Option<crate::pro::update_client::ProUpdateInfo>,
    /// Throttle Settings re-probes while Pro reports `checking` / `installing`.
    last_pro_update_probe: Option<Instant>,
    /// In-flight background probe of the Pro sidecar (never block the UI thread on HTTP).
    pro_probe_rx: Option<std::sync::mpsc::Receiver<Option<crate::pro::update_client::ProUpdateInfo>>>,
    /// In-flight background Pro install request.
    pro_install_rx: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    /// Pro MCP localhost Unix-socket bridge (None when not entitled / failed to bind).
    /// Settings → MCP will start/stop this later; v1 auto-starts when `mcp_server` is licensed.
    pro_bridge: Option<crate::pro::bridge::BridgeHandle>,
    /// Auto-spawned `topicbench-pro` (None when unlicensed / not started). Drop kills child.
    pro_sidecar: Option<crate::pro::sidecar_launch::SidecarLauncher>,
    /// Pro Simulation panel (ribbon → Pro → Simulation).
    simulation_open: bool,
    /// HTTP client state for `topicbench-pro` `/sim`.
    sim_client: crate::pro::sim_client::SimClientState,
    /// Pro UI themes (`/themes`) — None when unlicensed.
    theme_client: Option<crate::pro::theme_client::ThemeClient>,
    /// Pro deep-history forwarder (None when HistoryScrubber not entitled).
    history_fwd: Option<crate::pro::history_client::HistoryForwarder>,
    /// Payload-panel history scrub (session-only).
    payload_scrub: crate::pro::history_client::PayloadScrub,
    /// Pro Combined graph boards (MultiGraph pop-outs).
    combined_boards: crate::pro::combined_boards::CombinedBoardsStore,
    /// Pro topic bookmarks.
    bookmarks: crate::pro::bookmarks::BookmarksStore,
    bookmarks_open: bool,
    pending_bookmark_jump: Option<crate::ui::bookmarks_panel::PendingBookmarkJump>,
    /// Scroll tree to this topic after a bookmark jump.
    scroll_tree_to: Option<(String, String)>,
    /// Pro color rules.
    color_rules: crate::pro::color_rules::ColorRulesStore,
    color_rules_open: bool,
    /// Pro Scenarios panel (authored step scripts).
    scenarios_open: bool,
    /// HTTP client for `topicbench-pro` `/scenario`.
    scenario_client: crate::pro::scenario_client::ScenarioClientState,
    /// Pro connection diagnosis (sidecar `/diagnose`); inert on free installs.
    diagnose: crate::ui::diagnose_panel::DiagnosePanel,
    sparkplug: crate::ui::sparkplug_panel::SparkplugPanel,
    /// Pro live CSV recording (per-broker, tree header controls).
    recordings: crate::pro::recording::RecordingStore,
    /// Topic-tree Export scope modal open.
    tree_export_open: bool,
    /// Topic-tree Import remap modal (Browse / Recent → sidecar).
    tree_import: crate::ui::topic_tree_panel::TreeImportUi,
    /// Live traffic pause / frozen snapshot.
    traffic_view: crate::ui::traffic_panel::TrafficViewState,
    /// Session-frozen ViewportBuilder seeds so patch does not fight live resize/move.
    vp_seeds: ViewportSeeds,
    /// Settings geom/splitter dirty — flushed periodically / on shutdown.
    geometry_dirty: bool,
}

/// Frozen builder geoms for immediate viewports (one seed per open window this session).
#[derive(Default)]
struct ViewportSeeds {
    simulation: Option<WinGeom>,
    bookmarks: Option<WinGeom>,
    color_rules: Option<WinGeom>,
    scenarios: Option<WinGeom>,
    topic_trees: HashMap<String, WinGeom>,
    payload_pops: HashMap<String, WinGeom>,
    combined_boards: HashMap<String, WinGeom>,
}

impl MqttMonitorApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // One-shot: ~/.config/mqtt-monitor → ~/.config/topicbench when needed.
        crate::mqtt::paths::migrate_legacy_config_dir();
        let profiles = ProfileStore::load_or_sample();
        let settings = AppSettings::load();
        let status = profiles.last_io.clone();
        layout::apply_font_zoom(&cc.egui_ctx, settings.font_zoom_factor());
        // Use our font-zoom chords; disable egui’s pixels_per_point zoom.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let splash_logo = layout::load_splash_logo(&cc.egui_ctx);
        let icons = IconSet::load(&cc.egui_ctx);
        // Restore ribbon panel open/closed (incl. Payload) from settings.json.
        let panels = PanelVisibility {
            profiles: settings.show_profiles,
            live_traffic: settings.show_live_traffic,
            publish: settings.show_publish,
            payload: settings.show_payload,
            stickies: settings.show_stickies,
            topic_tree: settings.show_topic_tree,
        };
        // Restore search text + scope so the filter is active as the tree paints.
        let search = SearchFilter::from_settings(
            settings.search_query.clone(),
            settings.search_scope,
            settings.search_apply_to_stickies,
        );
        let sessions = SessionManager::default();
        sessions.bind_egui_ctx(&cc.egui_ctx);
        // Gate bridge listen behind mcp_server entitlement (Pro MCP sidecar talks here).
        let pro_bridge = if crate::pro::has(crate::pro::Entitlement::McpServer) {
            match crate::pro::bridge::BridgeHandle::start(&cc.egui_ctx) {
                Ok(h) => {
                    eprintln!(
                        "topicbench: Pro bridge listening on {}",
                        h.socket_path.display()
                    );
                    Some(h)
                }
                Err(e) => {
                    eprintln!("topicbench: Pro bridge not started: {e}");
                    None
                }
            }
        } else {
            None
        };
        let simulation_open =
            settings.show_simulation || std::env::var_os("TOPICBENCH_OPEN_SIMULATION").is_some();
        let bookmarks_open =
            settings.show_bookmarks || std::env::var_os("TOPICBENCH_OPEN_BOOKMARKS").is_some();
        let color_rules_open =
            settings.show_color_rules || std::env::var_os("TOPICBENCH_OPEN_COLOR_RULES").is_some();
        let scenarios_open =
            settings.show_scenarios || std::env::var_os("TOPICBENCH_OPEN_SCENARIOS").is_some();
        // Recreate pop-outs from last session (topic trees wait until brokers reconnect).
        let topic_tree_undocked: HashSet<String> =
            settings.topic_tree_undocked.iter().cloned().collect();
        let payload_popped: Vec<PoppedPayload> = settings
            .payload_popouts
            .iter()
            .map(|p| {
                let name = if p.profile_name.is_empty() {
                    profiles
                        .profiles
                        .get(&p.profile_id)
                        .map(|pr| pr.name.clone())
                        .unwrap_or_else(|| p.profile_id.clone())
                } else {
                    p.profile_name.clone()
                };
                PoppedPayload {
                    profile_id: p.profile_id.clone(),
                    profile_name: name,
                    topic: p.topic.clone(),
                    search: PayloadSearch::default(),
                }
            })
            .collect();
        let theme_client = if crate::pro::is_licensed() {
            let tc = crate::pro::theme_client::ThemeClient::new();
            tc.set_wanted(&settings.theme_id);
            Some(tc)
        } else {
            None
        };
        // Combined boards: load session + one-shot migrate from docked Combined / in_combined.
        let mut combined_boards = crate::pro::combined_boards::CombinedBoardsStore::load();
        let mut settings = settings;
        combined_boards.migrate_from_legacy(&mut settings, &profiles);
        Self {
            profiles,
            sessions,
            pins: PinBoard::default(),
            publish: PublishDraft::default(),
            publish_history: PublishHistory::load(),
            settings,
            search,
            sub_draft: String::new(),
            status: status.clone(),
            status_changed_at: Instant::now(),
            status_snap: status,
            tb_logo: layout::TbLogo::default(),
            aa_about: layout::AaAboutLogo::default(),
            icons,
            panels,
            settings_open: false,
            shortcuts_open: false,
            // Dev/screenshot: TOPICBENCH_OPEN_ABOUT=1 opens About once at launch.
            about_open: std::env::var_os("TOPICBENCH_OPEN_ABOUT").is_some(),
            about_opened_at: None,
            focus_search: false,
            focus_profile_editor: false,
            auto_reconnect_done: false,
            payload_search: PayloadSearch::default(),
            show_profile_password: false,
            settings_draft: None,
            topic_tree_undocked,
            payload_popped,
            splash: Some(SplashIntro::new(splash_logo)),
            update_service: UpdateService::new(),
            update_status: UpdateStatus::Idle,
            update_offer: None,
            update_modal_open: false,
            update_remind_session: false,
            update_check_quiet: true,
            update_auto_check_done: false,
            update_modal_fallback_note: None,
            pro_update_info: None,
            last_pro_update_probe: None,
            pro_probe_rx: None,
            pro_install_rx: None,
            pro_bridge,
            // Licensed + binary beside GUI → spawn Pro on a worker; free installs skip.
            pro_sidecar: crate::pro::sidecar_launch::SidecarLauncher::start_if_licensed(),
            simulation_open,
            sim_client: crate::pro::sim_client::SimClientState::new(),
            theme_client,
            history_fwd: if crate::pro::has(crate::pro::Entitlement::HistoryScrubber) {
                Some(crate::pro::history_client::HistoryForwarder::start())
            } else {
                None
            },
            payload_scrub: crate::pro::history_client::PayloadScrub::default(),
            combined_boards,
            bookmarks: crate::pro::bookmarks::BookmarksStore::load(),
            bookmarks_open,
            pending_bookmark_jump: None,
            scroll_tree_to: None,
            color_rules: crate::pro::color_rules::ColorRulesStore::load(),
            color_rules_open,
            scenarios_open,
            scenario_client: crate::pro::scenario_client::ScenarioClientState::new(),
            diagnose: crate::ui::diagnose_panel::DiagnosePanel::new(),
            sparkplug: crate::ui::sparkplug_panel::SparkplugPanel::new(),
            recordings: crate::pro::recording::RecordingStore::default(),
            tree_export_open: false,
            tree_import: crate::ui::topic_tree_panel::TreeImportUi::load_recent(),
            traffic_view: crate::ui::traffic_panel::TrafficViewState::default(),
            vp_seeds: ViewportSeeds::default(),
            geometry_dirty: false,
        }
    }
}

impl eframe::App for MqttMonitorApp {
    /// Transparent during splash so the AA logo can float (Linux); opaque chrome after.
    /// Windows splash runs in a decorated opaque window — never clear to glass.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.splash.is_some() {
            #[cfg(windows)]
            {
                CHROME_BG().to_normalized_gamma_f32()
            }
            #[cfg(not(windows))]
            {
                [0.0, 0.0, 0.0, 0.0]
            }
        } else {
            CHROME_BG().to_normalized_gamma_f32()
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        // Apply Pro theme tokens when catalog/fetch updates (sidecar down → Classic).
        if let Some(tc) = self.theme_client.as_mut() {
            tc.pump(ctx);
        }
        // Re-ink glyph icons if a Pro palette (or Classic) just applied.
        self.icons.sync_theme(ctx);
        self.run_auto_reconnect(ctx);

        // Hyprland ANR = missed xdg_wm_base pings (misc:anr_missed_pings=3).
        // `ui_visible` comes from a Hyprland poller — clears before egui Focused(false)
        // so inbox drops to 1 Hz even if keyboard leave is delayed.
        let compositor_visible = self.sessions.ui_visible.load(Ordering::Relaxed);
        let focused = ctx.input(|i| i.focused) && compositor_visible;
        self.sessions.ui_focused.store(focused, Ordering::Relaxed);

        // Always apply a capped inbox batch so Stats/counts stay alive (even off-workspace).
        let combined = crate::pro::has(crate::pro::Entitlement::MultiGraph)
            .then_some(&mut self.combined_boards);
        let poll = self.sessions.poll_events(&mut self.pins, combined);
        let need_repaint = poll.need_repaint();
        if let Some(msg) = poll.status {
            self.status = msg;
        }
        crate::ui::clear_retained::poll(ctx, &mut self.sessions, &mut self.status);
        crate::ui::topic_tree_panel::set_show_rates(self.settings.show_message_rates);
        // Forward topic payloads to Pro deep store (non-blocking; drop if down).
        crate::pro::history_client::set_payload_history_limit(
            self.settings.payload_history_samples,
        );
        let hist_cap = crate::pro::history_client::payload_history_limit();
        if let (Some(fwd), true) = (self.history_fwd.as_ref(), hist_cap > 0) {
            for s in self.pins.drain_history_fwd() {
                fwd.try_enqueue(crate::pro::history_client::FwdSample {
                    cap: hist_cap,
                    series_id: s.series_id,
                    profile: s.profile,
                    topic: s.topic,
                    field: s.field,
                    t_ms: crate::pro::history_client::instant_to_t_ms(s.at),
                    payload: s.payload,
                    v: s.v,
                });
            }
        } else {
            // Unlicensed: discard so the buffer cannot grow forever.
            let _ = self.pins.drain_history_fwd();
        }
        // Capture live traffic into any active per-broker recordings (CSV tape).
        if crate::pro::has(crate::pro::Entitlement::RecordSimulate) {
            for m in &poll.applied {
                self.recordings
                    .on_message(&m.profile_id, &m.topic, &m.payload, m.retain);
            }
        }
        // Fan MQTT applies into the Pro bridge buffer so wait_for_message / GUI stay in sync.
        if let Some(bridge) = self.pro_bridge.as_ref() {
            bridge.bind_egui_ctx(ctx);
            for m in &poll.applied {
                bridge.on_message(
                    &m.profile_id,
                    &m.profile_name,
                    &m.topic,
                    &m.payload,
                    m.retain,
                );
            }
            let max_pkt = crate::mqtt::settings::AppSettings::clamp_max_packet(
                self.settings.max_packet_bytes,
            );
            bridge.poll(
                &self.profiles,
                &mut self.sessions,
                max_pkt,
                ctx,
                &mut self.status,
                &mut crate::pro::bridge::BridgeProState {
                    bookmarks: &mut self.bookmarks,
                    color_rules: &mut self.color_rules,
                    pending_bookmark_jump: &mut self.pending_bookmark_jump,
                },
            );
        }
        // Keep /sim warm for the status strip even when Simulation is closed.
        // poll_if_due only enqueues — never blocks the UI (Windows down-sidecar safe).
        if crate::pro::has(crate::pro::Entitlement::Simulation) {
            self.sim_client.bind_egui_ctx(ctx);
            self.sim_client.poll_if_due(false);
            if self.sim_client.status_strip_label().is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(750));
            }
        }
        // Connection diagnosis: probe the sidecar, run requested diagnoses, draw the window.
        self.diagnose
            .update(ctx, &mut self.profiles, &self.sessions, &self.icons);
        if crate::pro::has(crate::pro::Entitlement::ScenarioPlayer) {
            self.scenario_client.bind_egui_ctx(ctx);
            self.scenario_client.poll_if_due(false);
            if self.scenario_client.status_strip_label().is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(750));
            }
        }
        if let Some(fwd) = self.history_fwd.as_ref() {
            fwd.bind_egui_ctx(ctx);
        }
        // Stats ribbon labels: rebuild frozen snapshot at most once per second.
        let _ = self.sessions.traffic_stats.refresh_display_if_due();

        // Splash owns the first frames — skip ribbon/panels (MQTT poll still runs above).
        let splash_active = if let Some(splash) = self.splash.as_mut() {
            splash.tick_and_paint(root)
        } else {
            false
        };
        if !splash_active {
            self.splash = None;
        }
        if splash_active {
            return;
        }

        // egui idles without input — keep frames flowing while any fade is live.
        // Session/pin flash_until already covers tree pulses (set on the same apply).
        // Do not walk the whole topic tree here — that alone ANRs under large trees.
        let now = Instant::now();
        let flashing = self
            .sessions
            .open
            .values()
            .any(|s| flash::flash_active(s.flash_until, now))
            || self
                .pins
                .items
                .values()
                .any(|p| flash::flash_active(p.flash_until, now))
            || self.payload_search.change_flash_active(now)
            || self
                .payload_popped
                .iter()
                .any(|p| p.search.change_flash_active(now));
        let status_fade = status_strip_fade_alpha(self.status_changed_at, now);
        // About Pro reveal (header + staggered chips) must keep frames flowing —
        // otherwise idle 1 Hz throttling freezes mid-fade with empty chip slots.
        let about_animating = self.about_animation_pending(now);
        // Combined boards do NOT get an idle timer — they repaint when MQTT samples
        // land on a board series (`need_repaint` via poll) or the user interacts.
        let hz = crate::mqtt::session::BACKGROUND_UI_HZ_INTERVAL;
        if focused {
            if need_repaint
                || flashing
                || about_animating
                || (status_fade > 0.0 && status_fade < 1.0)
            {
                ctx.request_repaint();
            } else {
                // 1 Hz Stats refresh and/or wake when status fade is due.
                let mut wait = if self.sessions.traffic_stats.wants_periodic_refresh() {
                    Some(self.sessions.traffic_stats.time_until_display_refresh())
                } else {
                    None
                };
                if let Some(status_wait) = status_strip_repaint_after(self.status_changed_at, now) {
                    wait = Some(wait.map_or(status_wait, |w| w.min(status_wait)));
                }
                if let Some(w) = wait {
                    ctx.request_repaint_after(w);
                }
            }
        } else if about_animating {
            // Keep About fades smooth even when the window is unfocused.
            ctx.request_repaint();
        } else {
            // Unfocused / other workspace: ~1 Hz heartbeat — alive, not ANR-prone.
            ctx.request_repaint_after(hz);
        }

        // Drain update-check / install results (never blocks UI).
        while let Some(ev) = self.update_service.try_recv() {
            self.handle_update_event(ev);
            ctx.request_repaint();
        }
        // Collect background Pro probe / install results.
        if let Some(rx) = self.pro_probe_rx.as_ref() {
            match rx.try_recv() {
                Ok(info) => {
                    self.pro_update_info = info;
                    self.pro_probe_rx = None;
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                Err(_) => self.pro_probe_rx = None,
            }
        }
        if let Some(rx) = self.pro_install_rx.as_ref() {
            match rx.try_recv() {
                Ok(res) => {
                    self.pro_install_rx = None;
                    match res {
                        Ok(()) => {
                            self.status = "Pro update installing…".into();
                            self.refresh_pro_update_info();
                        }
                        Err(e) => self.status = format!("Pro update failed: {e}"),
                    }
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                Err(_) => self.pro_install_rx = None,
            }
        }
        // Re-probe Pro while Settings is open and sidecar is still checking/installing
        // (clients-host check is async; a one-shot probe right after POST stays on “Checking…”).
        if self.settings_open {
            let pro_busy = self
                .pro_update_info
                .as_ref()
                .map(|p| p.checking || p.installing)
                .unwrap_or(false);
            if pro_busy {
                let due = self
                    .last_pro_update_probe
                    .map(|t| t.elapsed() >= Duration::from_millis(450))
                    .unwrap_or(true);
                if due {
                    self.refresh_pro_update_info();
                    self.last_pro_update_probe = Some(Instant::now());
                }
                ctx.request_repaint_after(Duration::from_millis(450));
            }
        }
        // Quiet startup check once after splash (24h cache).
        if !self.update_auto_check_done
            && update::should_auto_check(self.settings.last_update_check)
        {
            self.update_auto_check_done = true;
            self.request_update_check(true);
        } else if !self.update_auto_check_done {
            self.update_auto_check_done = true;
        }

        self.handle_shortcuts(ctx);
        // Suppress tips under Settings / Shortcuts / About / Update overlays.
        let block_tips = self.settings_open
            || self.shortcuts_open
            || self.about_open
            || self.update_modal_open
            || self.bookmarks_open
            || self.color_rules_open
            || self.scenarios_open;
        crate::ui::hover_tip::set_block_hover_tips(ctx, block_tips);
        crate::ui::hover_tip::set_modal_open(
            ctx,
            self.settings_open || self.shortcuts_open || self.about_open || self.update_modal_open,
        );
        if block_tips {
            crate::ui::topic_tree_panel::dismiss_hover_tips(ctx);
        }
        // Apply bookmark jump before any tree paint (expand + scroll_tree_to ready).
        // Pending is often set late in the previous frame (Bookmarks UI / MCP).
        if let Some(jump) = self.pending_bookmark_jump.take() {
            crate::ui::bookmarks_panel::apply_jump(
                ctx,
                &self.sessions,
                &mut self.pins,
                &jump,
                &mut self.scroll_tree_to,
                &mut self.status,
            );
        }
        // Keep painting while a scroll target is waiting for the row to appear.
        if self.scroll_tree_to.is_some() {
            ctx.request_repaint();
        }
        // Reserve top chrome, paint central/sides, then ribbon/status on Middle overlays
        // so sticky/tree scroll cannot draw over the navbar (same pattern as side panels).
        let top_chrome = self.reserve_top_chrome(root);
        self.draw_panels(root);
        self.draw_top_chrome_overlays(ctx, top_chrome);
        self.draw_undocked_topic_trees(ctx);
        self.draw_undocked_payloads(ctx);
        self.draw_combined_boards(ctx);
        self.draw_simulation_panel(ctx);
        self.draw_sparkplug_panel(ctx);
        self.draw_pro_chrome_popups(ctx);
        self.draw_overlays(ctx);

        // Panels/actions may have rewritten `status` — refresh fade clock.
        if self.status != self.status_snap {
            self.status_snap = self.status.clone();
            self.status_changed_at = Instant::now();
        }

        // Capture main-window geometry for settings.json (eframe also persists under eframe/).
        if let Some(g) = crate::mqtt::window_geom::capture(ctx) {
            if crate::mqtt::window_geom::sync_slot(
                &mut self.settings.window_main,
                g,
                crate::mqtt::window_geom::MIN_MAIN,
            ) {
                self.geometry_dirty = true;
            }
        }
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(2)
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        // Flush panel / pop-out / geometry into settings.json on eframe autosave + quit.
        self.geometry_dirty = false;
        self.persist_panels();
        // Profile edits are debounced in the editor — don't lose them on quit / periodic save.
        self.profiles.flush_if_dirty();
        self.combined_boards.save_session_if_dirty();
    }
}

/// Hold ephemeral status 60s, then fade over 2s.
const STATUS_HOLD: Duration = Duration::from_secs(60);
const STATUS_FADE: Duration = Duration::from_secs(2);

pub(super) fn status_strip_fade_alpha(changed_at: Instant, now: Instant) -> f32 {
    let age = now.saturating_duration_since(changed_at);
    if age < STATUS_HOLD {
        1.0
    } else {
        let into = age.saturating_sub(STATUS_HOLD).as_secs_f32();
        (1.0 - into / STATUS_FADE.as_secs_f32()).clamp(0.0, 1.0)
    }
}

/// When to wake for the next status fade step (or hold expiry).
fn status_strip_repaint_after(changed_at: Instant, now: Instant) -> Option<Duration> {
    let age = now.saturating_duration_since(changed_at);
    if age < STATUS_HOLD {
        Some(STATUS_HOLD.saturating_sub(age))
    } else if age < STATUS_HOLD + STATUS_FADE {
        Some(Duration::from_millis(50))
    } else {
        None
    }
}
