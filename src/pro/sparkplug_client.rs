//! Thin HTTP client for the Pro sidecar's Sparkplug simulator (`/sparkplug/sims`).
//!
//! No Sparkplug logic lives here: the sidecar builds the messages, owns the MQTT connection
//! (so its Last Will is the node's NDEATH) and runs the node. This module only lists,
//! edits and controls definitions. The UI thread never touches the network — a worker
//! thread polls while the window is open and runs queued commands.

use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const BASE: &str = "http://127.0.0.1:7853";
const POLL: Duration = Duration::from_millis(700);
/// Slower poll while the window is closed — just enough to light the ribbon icon.
const IDLE_POLL: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpMetric {
    pub name: String,
    #[serde(default)]
    pub datatype: String,
    #[serde(default)]
    pub generator: Value,
    #[serde(default)]
    pub deadband: f64,
    #[serde(default)]
    pub writable: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpDevice {
    pub device_id: String,
    #[serde(default)]
    pub metrics: Vec<SpMetric>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpDef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub profile: String,
    pub group_id: String,
    pub edge_node_id: String,
    #[serde(default)]
    pub primary_host_id: Option<String>,
    #[serde(default)]
    pub period_ms: u64,
    #[serde(default)]
    pub node_metrics: Vec<SpMetric>,
    #[serde(default)]
    pub devices: Vec<SpDevice>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SpStatus {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub bd_seq: u64,
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub published: u64,
    #[serde(default)]
    pub devices_online: Vec<String>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub last_event: Option<String>,
}

impl SpStatus {
    /// Online or trying to be (connecting / waiting for the primary host).
    pub fn is_running(&self) -> bool {
        matches!(self.state.as_str(), "online" | "connecting" | "waiting_host")
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Preset {
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub presets: Vec<Preset>,
    pub sims: Vec<SpDef>,
    pub statuses: Vec<SpStatus>,
    /// Set while the sidecar can't be reached.
    pub error: Option<String>,
    pub loaded: bool,
}

struct Cmd {
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// Shown in the status bar on success.
    ok_msg: String,
}

pub struct SparkplugClient {
    snap: Arc<Mutex<Snapshot>>,
    tx: Sender<Cmd>,
    results: Receiver<Result<String, String>>,
    active: Arc<AtomicBool>,
}

impl SparkplugClient {
    pub fn new(ctx: Context) -> Self {
        let snap = Arc::new(Mutex::new(Snapshot::default()));
        let active = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Cmd>();
        let (rtx, results) = mpsc::channel();
        let (s2, a2) = (snap.clone(), active.clone());
        let _ = thread::Builder::new().name("tb-sparkplug".into()).spawn(move || {
            let mut token: Option<String> = None;
            let mut last_poll = Instant::now() - POLL;
            let mut need_presets = false;
            loop {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(cmd) => {
                        let r = crate::pro::sim_client::sidecar_call(
                            BASE, &mut token, cmd.method, &cmd.path, cmd.body.as_ref(),
                        )
                        .map(|_| cmd.ok_msg);
                        let _ = rtx.send(r);
                        last_poll = Instant::now() - POLL;
                        ctx.request_repaint();
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                let every = if a2.load(Ordering::Relaxed) { POLL } else { IDLE_POLL };
                if last_poll.elapsed() >= every {
                    last_poll = Instant::now();
                    let r = crate::pro::sim_client::sidecar_call(
                        BASE, &mut token, "GET", "/sparkplug/sims", None,
                    );
                    let mut s = s2.lock().unwrap_or_else(|e| e.into_inner());
                    match r {
                        Ok(v) => {
                            s.sims = serde_json::from_value(v["sims"].clone()).unwrap_or_default();
                            s.statuses =
                                serde_json::from_value(v["statuses"].clone()).unwrap_or_default();
                            s.error = None;
                            s.loaded = true;
                            need_presets = s.presets.is_empty();
                        }
                        Err(e) => s.error = Some(e),
                    }
                    drop(s);
                    if need_presets {
                        if let Ok(v) = crate::pro::sim_client::sidecar_call(
                            BASE, &mut token, "GET", "/sparkplug/presets", None,
                        ) {
                            let list: Vec<Preset> =
                                serde_json::from_value(v["presets"].clone()).unwrap_or_default();
                            if !list.is_empty() {
                                s2.lock().unwrap_or_else(|e| e.into_inner()).presets = list;
                            }
                        }
                    }
                    ctx.request_repaint();
                }
            }
        });
        Self { snap, tx, results, active }
    }

    /// Fast poll while the window is showing; slow background poll otherwise.
    pub fn set_active(&self, on: bool) {
        self.active.store(on, Ordering::Relaxed);
    }

    /// True when any edge node is online or trying to be (ribbon running tint).
    pub fn any_running(&self) -> bool {
        let s = self.snap.lock().unwrap_or_else(|e| e.into_inner());
        s.error.is_none() && s.statuses.iter().any(|st| st.is_running())
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Results of queued commands since the last call (status-bar text).
    pub fn drain_results(&self) -> Vec<Result<String, String>> {
        self.results.try_iter().collect()
    }

    fn queue(&self, method: &'static str, path: String, body: Option<Value>, ok_msg: String) {
        let _ = self.tx.send(Cmd { method, path, body, ok_msg });
    }

    pub fn save(&self, def: &SpDef) {
        self.queue(
            "PUT",
            "/sparkplug/sims".into(),
            serde_json::to_value(def).ok(),
            format!("Saved Sparkplug node {}/{}", def.group_id, def.edge_node_id),
        );
    }

    /// Add a ready-made scenario (the sidecar builds it) bound to `profile`.
    pub fn add_preset(&self, key: &str, title: &str, profile: &str) {
        self.queue(
            "POST",
            format!("/sparkplug/presets/{key}"),
            Some(serde_json::json!({ "profile": profile })),
            format!("Added scenario: {title}"),
        );
    }

    pub fn delete(&self, id: &str) {
        self.queue("DELETE", format!("/sparkplug/sims/{id}"), None, "Deleted Sparkplug node".into());
    }

    pub fn start(&self, id: &str, broker: Value) {
        self.queue(
            "POST",
            format!("/sparkplug/sims/{id}/start"),
            Some(serde_json::json!({ "broker": broker })),
            "Sparkplug node starting".into(),
        );
    }

    pub fn action(&self, id: &str, what: &str, body: Option<Value>, msg: &str) {
        self.queue("POST", format!("/sparkplug/sims/{id}/{what}"), body, msg.to_string());
    }
}
