//! Sparkplug B edge-node simulator window (Pro).
//!
//! A control surface only: definitions, start/stop and fault buttons talk to the Pro
//! sidecar, which owns the node's own MQTT connection and builds every message. Viewing
//! Sparkplug traffic needs none of this — the free app decodes it in the tree and payload.

use crate::mqtt::profile::ProfileStore;
use crate::mqtt::session::{SessionManager, SessionState};
use crate::mqtt::window_geom::WinGeom;
use crate::pro::sparkplug_client::{SpDef, SpDevice, SpMetric, SpStatus, SparkplugClient};
use crate::ui::icons::IconSet;
use crate::ui::theme;
use eframe::egui::{self, RichText};
use serde_json::{json, Value};

const TYPES: [&str; 12] = [
    "Int8", "Int16", "Int32", "Int64", "UInt8", "UInt16", "UInt32", "UInt64", "Float", "Double",
    "Boolean", "String",
];

#[derive(Default)]
pub struct SparkplugPanel {
    client: Option<SparkplugClient>,
    open: bool,
    selected: Option<String>,
    draft: Option<SpDef>,
    draft_of: Option<String>,
    dirty: bool,
    geom: Option<WinGeom>,
    geom_dirty: bool,
    skip_n: u64,
    /// Sim ids before an "Add scenario" click; the new one is selected once it appears.
    awaiting: Option<Vec<String>>,
    select_first: bool,
}

impl SparkplugPanel {
    pub fn new() -> Self {
        // Dev / screenshot: TOPICBENCH_OPEN_SPARKPLUG=1 opens the window and selects the first node.
        let dev = std::env::var_os("TOPICBENCH_OPEN_SPARKPLUG").is_some();
        Self { skip_n: 3, open: dev, select_first: dev, ..Default::default() }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Any simulated edge node running (polled in the background while closed).
    pub fn is_running(&self) -> bool {
        self.client.as_ref().is_some_and(|c| c.any_running())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        licensed: bool,
        sessions: &SessionManager,
        profiles: &ProfileStore,
        icons: &IconSet,
        status: &mut String,
    ) {
        if self.client.is_none() && licensed {
            self.client = Some(SparkplugClient::new(ctx.clone()));
        }
        if let Some(c) = &self.client {
            c.set_active(self.open && licensed);
            for r in c.drain_results() {
                *status = r.unwrap_or_else(|e| e);
            }
        }
        if !self.open {
            return;
        }
        let spec = crate::ui::panel_window::PanelSpec {
            key: "sparkplug",
            title: "Sparkplug simulator",
            subtitle: "Edge nodes with their own connection",
            glyph: "data_table",
            min: [820.0, 260.0],
            default_size: [1140.0, 600.0],
        };
        let mut close = false;
        let client = self.client.as_ref();
        let select_first = &mut self.select_first;
        let (selected, draft, draft_of, dirty, skip_n, awaiting) = (
            &mut self.selected,
            &mut self.draft,
            &mut self.draft_of,
            &mut self.dirty,
            &mut self.skip_n,
            &mut self.awaiting,
        );
        crate::ui::panel_window::show(
            ctx,
            &spec,
            icons,
            WinGeom::size(1140.0, 600.0),
            &mut self.geom,
            &mut self.geom_dirty,
            &mut close,
            |ui| {
                let Some(client) = client.filter(|_| licensed) else {
                    ui.add_space(12.0);
                    ui.label(RichText::new("TopicBench Pro required").strong());
                    ui.label(
                        "The Sparkplug simulator runs in the Pro sidecar. Viewing Sparkplug \
                         topics in the tree and payload works in the free app.",
                    );
                    return;
                };
                if *select_first && selected.is_none() {
                    if let Some(f) = client.snapshot().sims.first() {
                        *selected = Some(f.id.clone());
                        *select_first = false;
                    }
                }
                body(ui, icons, client, sessions, profiles, status, selected, draft, draft_of, dirty, skip_n, awaiting);
            },
        );
        if close {
            self.open = false;
        }
    }
}

fn chip(ui: &mut egui::Ui, state: &str) {
    let t = theme::chrome();
    let (txt, col) = match state {
        "online" => ("Online", theme::success(&t)),
        "connecting" => ("Connecting", theme::warning(&t)),
        "waiting_host" => ("Waiting for host", theme::warning(&t)),
        "error" => ("Error", theme::danger(&t)),
        _ => ("Stopped", t.muted),
    };
    ui.label(RichText::new(format!("● {txt}")).color(col).small());
}

fn default_profile(sessions: &SessionManager, profiles: &ProfileStore) -> String {
    profiles
        .profiles
        .values()
        .find(|p| {
            sessions.open.get(&p.id).is_some_and(|s| s.state == SessionState::Connected)
        })
        .or_else(|| profiles.profiles.values().next())
        .map(|p| p.id.clone())
        .unwrap_or_default()
}

fn new_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("sp-{ms:x}")
}

fn metric(name: &str, dt: &str, gen: Value, writable: bool) -> SpMetric {
    SpMetric { name: name.into(), datatype: dt.into(), generator: gen, deadband: 0.0, writable }
}

fn demo_def(profile: String) -> SpDef {
    SpDef {
        id: new_id(),
        name: String::new(),
        profile,
        group_id: "Plant1".into(),
        edge_node_id: "PumpStation".into(),
        primary_host_id: None,
        period_ms: 1000,
        node_metrics: vec![metric("Uptime", "Int64", json!({"type":"counter","step":1}), false)],
        devices: vec![SpDevice {
            device_id: "Pump3".into(),
            metrics: vec![
                metric("Motor/RPM", "Float", json!({"type":"sine","min":1150,"max":1250,"period_s":30}), false),
                metric("Temperature", "Double", json!({"type":"uniform","min":60,"max":75}), false),
                metric("Running", "Boolean", json!({"type":"constant","value":true}), true),
            ],
        }],
    }
}


// Metric table — same geometry, row chrome and generator editors as the Simulation sheet,
// so both read as one style.
use crate::ui::simulation_panel as sim;

const COL_NAME: f32 = 144.0;
const COL_TYPE: f32 = 78.0;
const COL_DEAD: f32 = 58.0;
const COL_WRITE: f32 = 44.0;
/// Generators that make sense for a Sparkplug metric (no formula / timestamp text).
const SP_GENS: [&str; 10] = [
    "bool_toggle", "constant", "counter", "enum_cycle", "gaussian", "ramp", "random_walk", "sine",
    "triangle", "uniform",
];

fn set_kind(m: &mut SpMetric, kind: &str) {
    m.generator = sim::default_generator(kind);
    if kind == "constant" && m.datatype == "Boolean" {
        m.generator = json!({"type": "constant", "value": true, "noise_pct": 0});
    }
}

/// A fixed-size cell: its contents are clipped to it and can never push later columns.
fn clip_cell(ui: &mut egui::Ui, w: f32, f: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, sim::ROW_H), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    f(&mut child);
}

fn header_row(ui: &mut egui::Ui) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 16.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = sim::COL_GAP;
            sim::header_cell(ui, COL_NAME, "Metric");
            sim::header_cell(ui, COL_TYPE, "Type");
            sim::header_cell(ui, sim::COL_GEN, "Generator");
            sim::header_cell(ui, sim::COL_SETTINGS, "Settings");
            sim::header_cell(ui, COL_DEAD, "Deadband");
            sim::header_cell(ui, COL_WRITE, "Write");
            sim::header_cell(ui, sim::COL_DELETE, "");
        },
    );
}

/// One metric row. Returns true when it should be removed.
fn metric_row(ui: &mut egui::Ui, icons: &IconSet, salt: &str, m: &mut SpMetric, changed: &mut bool) -> bool {
    let mut remove = false;
    egui::Frame::NONE
        .fill(crate::ui::icons::CHROME_ROW())
        .corner_radius(2.0)
        .inner_margin(egui::Margin::symmetric(2, 0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(sim::COL_GAP, 0.0);
            ui.horizontal(|ui| {
                clip_cell(ui, COL_NAME, |ui| {
                    *changed |= ui
                        .add(egui::TextEdit::singleline(&mut m.name).desired_width(COL_NAME - 6.0))
                        .changed();
                });
                clip_cell(ui, COL_TYPE, |ui| {
                    egui::ComboBox::from_id_salt((salt, "type"))
                        .width(COL_TYPE - 8.0)
                        .selected_text(m.datatype.clone())
                        .show_ui(ui, |ui| {
                            for ty in TYPES {
                                *changed |=
                                    ui.selectable_value(&mut m.datatype, ty.to_string(), ty).changed();
                            }
                        });
                });
                let kind = crate::pro::sim_client::generator_label(&m.generator);
                let mut k2 = kind.clone();
                clip_cell(ui, sim::COL_GEN, |ui| {
                    egui::ComboBox::from_id_salt((salt, "gen"))
                        .width(sim::COL_GEN - 8.0)
                        .selected_text(crate::pro::sim_client::generator_display_name(&kind))
                        .truncate()
                        .show_ui(ui, |ui| {
                            for g in SP_GENS {
                                ui.selectable_value(
                                    &mut k2,
                                    g.to_string(),
                                    crate::pro::sim_client::generator_display_name(g),
                                );
                            }
                        });
                });
                if k2 != kind {
                    set_kind(m, &k2);
                    *changed = true;
                }
                // Settings band: the Simulation sheet's own slot editor.
                clip_cell(ui, sim::COL_SETTINGS, |ui| {
                    ui.spacing_mut().item_spacing.x = sim::SET_GAP;
                    *changed |= sim::edit_generator_inline(ui, "sp", &k2, &mut m.generator, None);
                });
                clip_cell(ui, COL_DEAD, |ui| {
                    *changed |= ui
                        .add(
                            egui::DragValue::new(&mut m.deadband)
                                .speed(0.05)
                                .range(0.0..=1e9),
                        )
                        .on_hover_text("Report only when the value moves by more than this")
                        .changed();
                });
                clip_cell(ui, COL_WRITE, |ui| {
                    *changed |= ui
                        .checkbox(&mut m.writable, "")
                        .on_hover_text("A host may change this with NCMD / DCMD")
                        .changed();
                });
                clip_cell(ui, sim::COL_DELETE, |ui| {
                    if icons.tiny(ui, "delete_red", false, "Remove this metric").clicked() {
                        remove = true;
                    }
                });
            });
        });
    remove
}

fn metric_list(ui: &mut egui::Ui, icons: &IconSet, list: &str, ms: &mut Vec<SpMetric>, changed: &mut bool) {
    // Rows use the app's standard control sizes (what the Simulation sheet uses), not the
    // roomier form spacing of the rest of this window.
    let saved = ui.spacing().clone();
    theme::apply_spacing(ui.spacing_mut());
    // apply_spacing only raises the minimum; the form above sets it taller than a table row.
    ui.spacing_mut().interact_size.y = 20.0;
    ui.spacing_mut().item_spacing.y = sim::ROW_GAP;
    if !ms.is_empty() {
        header_row(ui);
    }
    let mut del = None;
    for (i, m) in ms.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            if metric_row(ui, icons, &format!("{list}/{i}"), m, changed) {
                del = Some(i);
            }
        });
    }
    if let Some(i) = del {
        ms.remove(i);
        *changed = true;
    }
    ui.add_space(2.0);
    if ui.button("+ Metric").clicked() {
        let mut m = metric(&format!("Metric{}", ms.len() + 1), "Double", Value::Null, false);
        set_kind(&mut m, "sine");
        ms.push(m);
        *changed = true;
    }
    *ui.spacing_mut() = saved;
}

#[allow(clippy::too_many_arguments)]
fn body(
    ui: &mut egui::Ui,
    icons: &IconSet,
    client: &SparkplugClient,
    sessions: &SessionManager,
    profiles: &ProfileStore,
    status: &mut String,
    selected: &mut Option<String>,
    draft: &mut Option<SpDef>,
    draft_of: &mut Option<String>,
    dirty: &mut bool,
    skip_n: &mut u64,
    awaiting: &mut Option<Vec<String>>,
) {
    // Match the other Pro panels, with roomier controls than egui's defaults.
    crate::ui::icons::apply_pro_panel_chrome(ui);
    {
        let sp = ui.spacing_mut();
        sp.button_padding = egui::vec2(10.0, 4.0);
        sp.item_spacing = egui::vec2(8.0, 7.0);
        sp.interact_size.y = 28.0;
    }
    let snap = client.snapshot();
    if let Some(e) = &snap.error {
        ui.colored_label(theme::warning(&theme::chrome()), e);
        ui.label(RichText::new("TopicBench Pro is not running — start it and try again.").small());
        return;
    }
    if !snap.loaded {
        ui.label("Connecting to TopicBench Pro…");
        return;
    }
    // Pull the selected def into the editor when selection changes.
    if *selected != *draft_of {
        *draft = selected.as_ref().and_then(|id| snap.sims.iter().find(|s| &s.id == id).cloned());
        *draft_of = selected.clone();
        *dirty = false;
    }
    if let Some(prev) = awaiting.as_ref() {
        if let Some(n) = snap.sims.iter().find(|x| !prev.contains(&x.id)) {
            *selected = Some(n.id.clone());
            *awaiting = None;
        }
    }
    let status_of = |id: &str| snap.statuses.iter().find(|s| s.id == id).cloned().unwrap_or_default();

    ui.horizontal(|ui| {
        if ui.button("+ New node").clicked() {
            let d = demo_def(default_profile(sessions, profiles));
            *selected = Some(d.id.clone());
            *draft = Some(d);
            *draft_of = selected.clone();
            *dirty = true;
        }
        ui.menu_button("Add scenario", |ui| {
            if snap.presets.is_empty() {
                ui.weak("No scenarios available");
            }
            for p in &snap.presets {
                if ui.button(&p.title).on_hover_text(&p.description).clicked() {
                    *awaiting = Some(snap.sims.iter().map(|s| s.id.clone()).collect());
                    client.add_preset(&p.key, &p.title, &default_profile(sessions, profiles));
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Add a realistic plant with devices and metrics");
        ui.label(
            RichText::new("Each node has its own MQTT connection; its Last Will is the NDEATH.")
                .small()
                .weak(),
        );
    });
    ui.separator();

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(176.0);
            let is_live = |st: &SpStatus| matches!(st.state.as_str(), "online" | "connecting" | "waiting_host");
            let any_idle = snap.sims.iter().any(|x| !is_live(&status_of(&x.id)));
            let any_live = snap.sims.iter().any(|x| is_live(&status_of(&x.id)));
            ui.horizontal(|ui| {
                if ui.add_enabled(any_idle, egui::Button::new("Start all")).clicked() {
                    let mut n = 0;
                    for x in snap.sims.iter().filter(|x| !is_live(&status_of(&x.id))) {
                        let pid = if profiles.profiles.contains_key(&x.profile) {
                            x.profile.clone()
                        } else {
                            default_profile(sessions, profiles)
                        };
                        match profiles.profiles.get(&pid).map(crate::ui::diagnose_panel::build_request) {
                            Some(Ok(req)) => {
                                if let Ok(b) = serde_json::to_value(req) {
                                    client.start(&x.id, b);
                                    n += 1;
                                }
                            }
                            Some(Err(e)) => *status = format!("Sparkplug: {e}"),
                            None => *status = "Pick a connection profile first".into(),
                        }
                    }
                    if n > 0 {
                        *status = format!("Starting {n} Sparkplug node{}", if n == 1 { "" } else { "s" });
                    }
                }
                if ui.add_enabled(any_live, egui::Button::new("Stop all")).clicked() {
                    for x in snap.sims.iter().filter(|x| is_live(&status_of(&x.id))) {
                        client.action(&x.id, "stop", None, "Sparkplug nodes stopping");
                    }
                }
            });
            egui::ScrollArea::vertical().id_salt("sp_list").show(ui, |ui| {
                if snap.sims.is_empty() && draft.is_none() {
                    ui.weak("No Sparkplug nodes yet. Click + New node.");
                }
                for s in &snap.sims {
                    let st = status_of(&s.id);
                    ui.horizontal(|ui| {
                        let sel = selected.as_deref() == Some(&s.id);
                        // Explicit colours: the default selection fill leaves the text unreadable.
                        let t = theme::chrome();
                        let fill = if sel { t.header_selected } else { egui::Color32::TRANSPARENT };
                        let label = RichText::new(format!("{}/{}", s.group_id, s.edge_node_id))
                            .color(t.text);
                        if ui.add(egui::Button::new(label).fill(fill).min_size(egui::vec2(140.0, 24.0))).clicked() {
                            *selected = Some(s.id.clone());
                        }
                        chip(ui, &st.state);
                    });
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            let Some(d) = draft.as_mut() else {
                ui.weak("Select a node to edit it.");
                return;
            };
            let st: SpStatus = status_of(&d.id);
            let known = snap.sims.iter().any(|s| s.id == d.id);
            let running = st.is_running();
            egui::ScrollArea::both().id_salt("sp_edit").show(ui, |ui| {
                // Controls.
                ui.horizontal(|ui| {
                    chip(ui, &st.state);
                    if known && !running && ui.button("Start").clicked() {
                        let pid = if profiles.profiles.contains_key(&d.profile) {
                            d.profile.clone()
                        } else {
                            default_profile(sessions, profiles)
                        };
                        match profiles.profiles.get(&pid).map(crate::ui::diagnose_panel::build_request) {
                            Some(Ok(req)) => match serde_json::to_value(req) {
                                Ok(b) => client.start(&d.id, b),
                                Err(e) => *status = format!("Sparkplug: {e}"),
                            },
                            Some(Err(e)) => *status = format!("Sparkplug: {e}"),
                            None => *status = "Pick a connection profile first".into(),
                        }
                    }
                    if running {
                        if ui.button("Stop").on_hover_text("NDEATH, then disconnect").clicked() {
                            client.action(&d.id, "stop", None, "Sparkplug node stopping");
                        }
                        if ui.button("Kill").on_hover_text("Drop the connection with no DISCONNECT so the broker publishes the will").clicked() {
                            client.action(&d.id, "kill", None, "Sparkplug node killed");
                        }
                        if ui.button("Rebirth").clicked() {
                            client.action(&d.id, "rebirth", None, "Rebirth sent");
                        }
                        ui.label(RichText::new("skip seq").small());
                        ui.add(egui::DragValue::new(skip_n).range(1..=255));
                        if ui.button("Skip").on_hover_text("Jump the sequence number to test the host's gap handling").clicked() {
                            client.action(&d.id, "skip_seq", Some(json!({"n": *skip_n})), "Sequence skipped");
                        }
                    }
                    if known && ui.button("Delete").clicked() {
                        client.delete(&d.id);
                        *selected = None;
                    }
                });
                if running || st.published > 0 {
                    ui.label(
                        RichText::new(format!(
                            "bdSeq {} · seq {} · {} messages{}",
                            st.bd_seq,
                            st.seq,
                            st.published,
                            st.last_event.as_ref().map(|e| format!(" · {e}")).unwrap_or_default()
                        ))
                        .small()
                        .weak(),
                    );
                }
                if let Some(e) = &st.last_error {
                    ui.colored_label(theme::danger(&theme::chrome()), e);
                }
                ui.separator();

                // Identity.
                let mut changed = false;
                egui::Grid::new("sp_ident").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                    ui.label("Group ID");
                    changed |= ui.text_edit_singleline(&mut d.group_id).changed();
                    ui.end_row();
                    ui.label("Edge node ID");
                    changed |= ui.text_edit_singleline(&mut d.edge_node_id).changed();
                    ui.end_row();
                    ui.label("Connection");
                    let cur = profiles.profiles.get(&d.profile).map(|p| p.name.clone()).unwrap_or_else(|| "pick…".into());
                    egui::ComboBox::from_id_salt("sp_profile").selected_text(cur).show_ui(ui, |ui| {
                        for p in profiles.profiles.values() {
                            changed |= ui.selectable_value(&mut d.profile, p.id.clone(), &p.name).changed();
                        }
                    });
                    ui.end_row();
                    ui.label("Primary host");
                    let mut host = d.primary_host_id.clone().unwrap_or_default();
                    if ui.add(egui::TextEdit::singleline(&mut host).hint_text("optional — wait for STATE/<id> online")).changed() {
                        d.primary_host_id = (!host.trim().is_empty()).then_some(host);
                        changed = true;
                    }
                    ui.end_row();
                    ui.label("Period (ms)");
                    changed |= ui.add(egui::DragValue::new(&mut d.period_ms).range(50..=3_600_000).speed(10.0)).changed();
                    ui.end_row();
                });

                ui.add_space(6.0);
                ui.add_space(4.0);
                ui.label(RichText::new("Node metrics").strong());
                metric_list(ui, icons, &format!("{}/node", d.id), &mut d.node_metrics, &mut changed);

                let mut del_dev = None;
                for (i, dev) in d.devices.iter_mut().enumerate() {
                    ui.add_space(6.0);
                    ui.push_id(("dev", i), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Device").strong());
                            changed |= ui.add(egui::TextEdit::singleline(&mut dev.device_id).desired_width(140.0)).changed();
                            if running && known {
                                let online = st.devices_online.contains(&dev.device_id);
                                if online {
                                    if ui.button("Go offline").on_hover_text("Publish DDEATH").clicked() {
                                        client.action(&d_id(&st), &format!("device/{}/offline", dev.device_id), None, "Device offline");
                                    }
                                } else if ui.button("Go online").on_hover_text("Publish DBIRTH").clicked() {
                                    client.action(&d_id(&st), &format!("device/{}/online", dev.device_id), None, "Device online");
                                }
                            }
                            if ui.button("Remove device").clicked() {
                                del_dev = Some(i);
                            }
                        });
                        metric_list(ui, icons, &format!("{}/dev{i}", d_id(&st)), &mut dev.metrics, &mut changed);
                    });
                }
                if let Some(i) = del_dev {
                    d.devices.remove(i);
                    changed = true;
                }
                if ui.button("+ Device").clicked() {
                    d.devices.push(SpDevice { device_id: format!("Device{}", d.devices.len() + 1), metrics: Vec::new() });
                    changed = true;
                }
                if changed {
                    *dirty = true;
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(*dirty, egui::Button::new("Save")).clicked() {
                        client.save(d);
                        *dirty = false;
                    }
                    if running && *dirty {
                        ui.weak("Saving restarts the node (a new birth is required).");
                    } else if *dirty {
                        ui.weak("Unsaved changes");
                    }
                });
            });
        });
    });
}

fn d_id(st: &SpStatus) -> String {
    st.id.clone()
}
