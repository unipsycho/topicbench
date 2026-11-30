//! Browsable topic hierarchy built from live subscribed traffic.

use crate::mqtt::publish::MqttMsgProps;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

/// Update-flash duration: full-on border, then fade out (resets on each new value).
pub const FLASH_MS: u64 = 500;

/// Explorer-style per-leaf ring: drop oldest when either bound is exceeded.
const PAYLOAD_HISTORY_CAP: usize = 100;
/// Total payload UTF-8 bytes retained per leaf (MQTT Explorer ≈20 KB).
const PAYLOAD_HISTORY_BYTES: usize = 20 * 1024;

/// Trim oldest samples until under count and byte budgets (keep ≥1).
fn trim_payload_history(history: &mut VecDeque<(Instant, String)>) {
    while history.len() > PAYLOAD_HISTORY_CAP {
        history.pop_front();
    }
    while history.len() > 1 {
        let bytes: usize = history.iter().map(|(_, p)| p.len()).sum();
        if bytes <= PAYLOAD_HISTORY_BYTES {
            break;
        }
        history.pop_front();
    }
}

#[derive(Clone, Debug, Default)]
pub struct TopicNode {
    /// Child segment → node.
    pub children: BTreeMap<String, TopicNode>,
    /// Set when a full topic ending here has been seen (UTF-8 display / lossy).
    pub last_payload: Option<String>,
    /// Raw last payload bytes (for Hex view). Empty vec after broker clear-retain.
    pub last_payload_bytes: Option<Vec<u8>>,
    /// False when `last_payload_bytes` were not valid UTF-8.
    pub last_payload_utf8: bool,
    /// MQTT RETAIN flag from the last message on this leaf.
    pub last_retain: bool,
    /// Delivered QoS of the last message on this leaf.
    pub last_qos: crate::mqtt::publish::Qos,
    /// MQTT 5 properties from the last message (empty when none / MQTT 3.1.1).
    pub last_props: MqttMsgProps,
    pub message_count: u64,
    pub flash_until: Option<Instant>,
    /// When this leaf last received a message (drives the “updated within …” tree filter).
    pub last_update: Option<Instant>,
    /// Timed full payloads for Payload scrub (oldest → newest).
    pub payload_history: VecDeque<(Instant, String)>,
    /// Smoothed messages/second for this node and everything under it (see `tick_rates`).
    pub rate_ema: f32,
    /// Subtree message total at the previous rate tick.
    pub count_at_tick: u64,
}

impl TopicNode {
    /// Walk `topic` path and return the node at that path, if it exists.
    pub fn node_at(&self, topic: &str) -> Option<&TopicNode> {
        let mut node = self;
        for part in topic.split('/').filter(|p| !p.is_empty()) {
            node = node.children.get(part)?;
        }
        Some(node)
    }

    /// Insert/update `topic` with `payload` and MQTT `retain` flag.
    pub fn observe(&mut self, topic: &str, payload: &str, retain: bool, now: Instant) {
        self.observe_n(topic, payload, retain, now, 1, None, None, true);
    }

    /// Like [`observe`], but bumps the leaf count by `n` (coalesced UI-frame batch).
    #[allow(clippy::too_many_arguments)]
    pub fn observe_n(
        &mut self,
        topic: &str,
        payload: &str,
        retain: bool,
        now: Instant,
        n: u64,
        props: Option<&MqttMsgProps>,
        raw_bytes: Option<&[u8]>,
        utf8: bool,
    ) {
        let flash = now + Duration::from_millis(FLASH_MS);
        let n = n.max(1);
        let parts: Vec<&str> = topic.split('/').collect();
        let mut node = self;
        for (i, part) in parts.iter().enumerate() {
            node = node.children.entry((*part).to_string()).or_default();
            if i + 1 == parts.len() {
                node.last_payload = Some(payload.to_string());
                node.last_payload_bytes = Some(match raw_bytes {
                    Some(b) => b.to_vec(),
                    None => payload.as_bytes().to_vec(),
                });
                node.last_payload_utf8 = utf8;
                node.last_retain = retain;
                node.last_props = props.cloned().unwrap_or_default();
                node.message_count = node.message_count.saturating_add(n);
                node.flash_until = Some(flash);
                node.last_update = Some(now);
            }
        }
    }

    /// After a successful broker clear-retain: empty payload, not retained.
    pub fn mark_cleared_retained(&mut self, topic: &str) -> bool {
        let Some(node) = self.node_at_mut(topic) else {
            return false;
        };
        node.last_payload = Some(String::new());
        node.last_payload_bytes = Some(Vec::new());
        node.last_payload_utf8 = true;
        node.last_retain = false;
        true
    }

    /// Full topics of retained, non-empty leaves at or under `branch` (exact segment walk,
    /// so topics with empty segments like `/a` resolve the same way `observe_n` built them).
    pub fn clearable_leaves_under(&self, branch: &str) -> Vec<String> {
        let mut node = self;
        for part in branch.split('/') {
            match node.children.get(part) {
                Some(n) => node = n,
                None => return Vec::new(),
            }
        }
        node.clearable_leaves(branch)
    }

    pub fn retained_leaves_under(&self, branch: &str) -> Vec<String> {
        let mut node = self;
        for part in branch.split('/') {
            match node.children.get(part) {
                Some(n) => node = n,
                None => return Vec::new(),
            }
        }
        node.retained_leaves(branch)
    }

    /// Full topics of retained, non-empty leaves at or under this node, whose own full
    /// topic is `path`.
    pub fn retained_leaves(&self, path: &str) -> Vec<String> {
        self.leaves_with_body(path, true)
    }

    /// Every topic at or under this node that currently shows a value, whether or not the
    /// broker flagged it retained. Brokers deliver live publishes with RETAIN=false even when
    /// a retained copy is stored, so the flag alone misses topics a publisher keeps refreshing.
    pub fn clearable_leaves(&self, path: &str) -> Vec<String> {
        self.leaves_with_body(path, false)
    }

    fn leaves_with_body(&self, path: &str, retained_only: bool) -> Vec<String> {
        let mut out = Vec::new();
        fn walk(node: &TopicNode, path: &str, only: bool, out: &mut Vec<String>) {
            let has_body = node.last_payload_bytes.as_ref().is_some_and(|b| !b.is_empty());
            if has_body && (node.last_retain || !only) {
                out.push(path.to_string());
            }
            for (seg, child) in &node.children {
                walk(child, &format!("{path}/{seg}"), only, out);
            }
        }
        walk(self, path, retained_only, &mut out);
        out
    }

    /// Mutable walk to a topic path.
    pub fn node_at_mut(&mut self, topic: &str) -> Option<&mut TopicNode> {
        let mut node = self;
        for part in topic.split('/').filter(|p| !p.is_empty()) {
            node = node.children.get_mut(part)?;
        }
        Some(node)
    }

    /// Replay timed samples into the leaf payload history (Payload scrub / Pro forward).
    pub fn push_payload_samples(&mut self, topic: &str, samples: &[(Instant, String)]) {
        if samples.is_empty() {
            return;
        }
        let parts: Vec<&str> = topic.split('/').collect();
        let mut node = self;
        for (i, part) in parts.iter().enumerate() {
            node = node.children.entry((*part).to_string()).or_default();
            if i + 1 == parts.len() {
                for (at, payload) in samples {
                    node.payload_history
                        .push_back((*at, payload.clone()));
                }
                trim_payload_history(&mut node.payload_history);
            }
        }
    }

    /// Total messages in this node and all descendants (keeps growing while collapsed).
    pub fn subtree_message_count(&self) -> u64 {
        let mut total = self.message_count;
        for child in self.children.values() {
            total = total.saturating_add(child.subtree_message_count());
        }
        total
    }

    /// Remove `topic` and its entire descendant hierarchy from the in-memory tree.
    /// Returns true if a node was removed. Empty / root path clears all children.
    pub fn remove_hierarchy(&mut self, topic: &str) -> bool {
        let parts: Vec<&str> = topic.split('/').filter(|p| !p.is_empty()).collect();
        if parts.is_empty() {
            let had = !self.children.is_empty();
            self.children.clear();
            self.last_payload = None;
            self.last_payload_bytes = None;
            self.last_payload_utf8 = true;
            self.last_retain = false;
            self.last_props = MqttMsgProps::default();
            self.message_count = 0;
            self.flash_until = None;
            self.payload_history.clear();
            return had;
        }
        let mut node = self;
        for part in &parts[..parts.len() - 1] {
            match node.children.get_mut(*part) {
                Some(child) => node = child,
                None => return false,
            }
        }
        node.children.remove(parts[parts.len() - 1]).is_some()
    }
}

/// How often subtree message rates are recomputed.
pub const RATE_TICK: Duration = Duration::from_secs(1);
/// EMA time constant for tree message rates (reacts faster than the ribbon's 20 s).
pub const RATE_TAU_SECS: f32 = 5.0;
/// Rates below this read as idle (no label, snapped to 0).
pub const RATE_MIN_SHOWN: f32 = 0.05;

/// Root of the topic tree for one profile/session.
#[derive(Clone, Debug, Default)]
pub struct TopicTree {
    pub root: TopicNode,
    /// When rates were last ticked (`None` until the first tick seeds the baselines).
    last_rate_tick: Option<Instant>,
}

impl TopicNode {
    /// Post-order walk: update each node's subtree total baseline and rate EMA.
    /// Returns this node's subtree message total.
    fn tick_rates(&mut self, dt_secs: f32, alpha: f32, seed: bool) -> u64 {
        let mut total = self.message_count;
        for child in self.children.values_mut() {
            total = total.saturating_add(child.tick_rates(dt_secs, alpha, seed));
        }
        if seed {
            self.rate_ema = 0.0;
        } else {
            // Pruned subtrees shrink the total — treat as zero new traffic, not negative.
            let inst = total.saturating_sub(self.count_at_tick) as f32 / dt_secs;
            self.rate_ema += alpha * (inst - self.rate_ema);
            if self.rate_ema < RATE_MIN_SHOWN * 0.5 {
                self.rate_ema = 0.0;
            }
        }
        self.count_at_tick = total;
        total
    }
}

impl TopicTree {
    /// Recompute per-node message rates at most once per [`RATE_TICK`]. Returns true when a
    /// tick ran (callers may repaint).
    pub fn tick_rates(&mut self, now: Instant) -> bool {
        match self.last_rate_tick {
            None => {
                self.root.tick_rates(1.0, 0.0, true);
                self.last_rate_tick = Some(now);
                true
            }
            Some(last) => {
                let dt = now.saturating_duration_since(last);
                if dt < RATE_TICK {
                    return false;
                }
                let dt_secs = dt.as_secs_f32().max(0.001);
                let alpha = 1.0 - (-dt_secs / RATE_TAU_SECS).exp();
                self.root.tick_rates(dt_secs, alpha, false);
                self.last_rate_tick = Some(now);
                true
            }
        }
    }

    pub fn observe(&mut self, topic: &str, payload: &str, retain: bool, now: Instant) {
        self.root.observe(topic, payload, retain, now);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn observe_n(
        &mut self,
        topic: &str,
        payload: &str,
        retain: bool,
        now: Instant,
        n: u64,
        props: Option<&MqttMsgProps>,
        raw_bytes: Option<&[u8]>,
        utf8: bool,
    ) {
        self.root
            .observe_n(topic, payload, retain, now, n, props, raw_bytes, utf8);
    }

    /// Drop a topic path and all descendants from the session display tree (not the broker).
    pub fn remove_hierarchy(&mut self, topic: &str) -> bool {
        self.root.remove_hierarchy(topic)
    }

    /// Local follow-up after clearing a retained message on the broker.
    pub fn mark_cleared_retained(&mut self, topic: &str) -> bool {
        self.root.mark_cleared_retained(topic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_hierarchy() {
        let mut tree = TopicTree::default();
        let now = Instant::now();
        tree.observe("sensors/lab/temp", "21.5", true, now);
        tree.observe("sensors/lab/humidity", "40", false, now);
        assert!(tree.root.children.contains_key("sensors"));
        let lab = &tree.root.children["sensors"].children["lab"];
        assert_eq!(lab.children["temp"].last_payload.as_deref(), Some("21.5"));
        assert!(lab.children["temp"].last_retain);
        assert!(!lab.children["humidity"].last_retain);
        assert_eq!(lab.children["humidity"].message_count, 1);
        assert_eq!(lab.subtree_message_count(), 2);
        assert_eq!(tree.root.children["sensors"].subtree_message_count(), 2);
        assert_eq!(
            tree.root.node_at("sensors/lab/temp").and_then(|n| n.last_payload.as_deref()),
            Some("21.5")
        );
        assert!(tree.root.node_at("missing").is_none());
    }

    #[test]
    fn retained_leaves_under_collects_branch() {
        let mut root = TopicNode::default();
        let now = Instant::now();
        root.observe("a/b/c", "1", true, now);
        root.observe("a/b/d", "2", false, now);
        root.observe("a/b", "3", true, now);
        root.observe("a/x/y", "4", true, now);
        root.observe("a/b/e", "", true, now);
        let mut got = root.retained_leaves_under("a/b");
        got.sort();
        assert_eq!(got, vec!["a/b".to_string(), "a/b/c".to_string()]);
        assert!(root.retained_leaves_under("nope").is_empty());
    }

    /// `cargo test --release tick_rates_100k -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn tick_rates_100k_nodes_timing() {
        let mut tree = TopicTree::default();
        let t0 = Instant::now();
        for i in 0..100_000u32 {
            let topic = format!("site{}/line{}/dev{}/m{}", i % 10, i % 100, i % 1000, i);
            tree.observe_n(&topic, "1", false, t0, 1, None, None, true);
        }
        tree.tick_rates(t0);
        let start = Instant::now();
        tree.tick_rates(t0 + RATE_TICK);
        let took = start.elapsed();
        eprintln!("tick_rates over 100k leaves: {took:?}");
    }

    #[test]
    fn tick_rates_converge_sum_and_decay() {
        let mut tree = TopicTree::default();
        let t0 = Instant::now();
        tree.observe_n("a/x", "1", false, t0, 1, None, None, true);
        tree.observe_n("a/y", "1", false, t0, 1, None, None, true);
        assert!(tree.tick_rates(t0));
        assert!(!tree.tick_rates(t0 + Duration::from_millis(500)));
        // 10 msg/s on a/x and 5 msg/s on a/y for 30 s.
        for s in 1..=30u64 {
            let t = t0 + Duration::from_secs(s);
            tree.observe_n("a/x", "1", false, t, 10, None, None, true);
            tree.observe_n("a/y", "1", false, t, 5, None, None, true);
            tree.tick_rates(t);
        }
        let a = &tree.root.children["a"];
        let x = a.children["x"].rate_ema;
        let y = a.children["y"].rate_ema;
        assert!((x - 10.0).abs() < 0.5, "x={x}");
        assert!((y - 5.0).abs() < 0.5, "y={y}");
        assert!((a.rate_ema - (x + y)).abs() < 0.01);
        // Idle for a minute → decays to 0.
        for s in 31..=90u64 {
            tree.tick_rates(t0 + Duration::from_secs(s));
        }
        assert_eq!(tree.root.children["a"].rate_ema, 0.0);
    }

    #[test]
    fn observe_n_keeps_latest_payload_and_count() {
        let mut tree = TopicTree::default();
        let now = Instant::now();
        tree.observe_n("sensors/lab/temp", "21.5", false, now, 7, None, None, true);
        let leaf = tree.root.node_at("sensors/lab/temp").unwrap();
        assert_eq!(leaf.last_payload.as_deref(), Some("21.5"));
        assert_eq!(leaf.message_count, 7);
        tree.observe_n("sensors/lab/temp", "22.0", true, now, 3, None, None, true);
        let leaf = tree.root.node_at("sensors/lab/temp").unwrap();
        assert_eq!(leaf.last_payload.as_deref(), Some("22.0"));
        assert!(leaf.last_retain);
        assert_eq!(leaf.message_count, 10);
    }

    #[test]
    fn mark_cleared_retained_empties_leaf() {
        let mut tree = TopicTree::default();
        let now = Instant::now();
        tree.observe("a/b", "keep", true, now);
        assert!(tree.mark_cleared_retained("a/b"));
        let leaf = tree.root.node_at("a/b").unwrap();
        assert_eq!(leaf.last_payload.as_deref(), Some(""));
        assert_eq!(leaf.last_payload_bytes.as_deref(), Some(&[][..]));
        assert!(!leaf.last_retain);
        assert!(leaf.last_payload_utf8);
    }

    #[test]
    fn payload_history_caps_count_and_bytes() {
        let mut tree = TopicTree::default();
        let now = Instant::now();
        // Count cap: 100 messages, tiny payloads.
        let samples: Vec<_> = (0..150)
            .map(|i| (now, format!("v{i}")))
            .collect();
        tree.root.push_payload_samples("sensors/temp", &samples);
        let leaf = tree.root.node_at("sensors/temp").unwrap();
        assert_eq!(leaf.payload_history.len(), PAYLOAD_HISTORY_CAP);
        assert_eq!(leaf.payload_history.front().unwrap().1, "v50");

        // Byte cap: few oversized payloads shrink below count cap (keep ≥1).
        let mut tree = TopicTree::default();
        let big = "x".repeat(8 * 1024);
        let big_samples: Vec<_> = (0..5).map(|_| (now, big.clone())).collect();
        tree.root.push_payload_samples("sensors/blob", &big_samples);
        let leaf = tree.root.node_at("sensors/blob").unwrap();
        assert!(leaf.payload_history.len() <= 2);
        assert!(!leaf.payload_history.is_empty());
        let bytes: usize = leaf.payload_history.iter().map(|(_, p)| p.len()).sum();
        // May exceed budget with a single large sample; never with two oversize ones.
        if leaf.payload_history.len() > 1 {
            assert!(bytes <= PAYLOAD_HISTORY_BYTES);
        }
    }

    #[test]
    fn remove_hierarchy_drops_descendants() {
        let mut tree = TopicTree::default();
        let now = Instant::now();
        tree.observe("sensors/lab/temp", "21.5", true, now);
        tree.observe("sensors/lab/humidity", "40", false, now);
        tree.observe("sensors/yard/light", "1", false, now);
        assert!(tree.remove_hierarchy("sensors/lab"));
        assert!(tree.root.node_at("sensors/lab").is_none());
        assert!(tree.root.node_at("sensors/lab/temp").is_none());
        assert_eq!(
            tree.root
                .node_at("sensors/yard/light")
                .and_then(|n| n.last_payload.as_deref()),
            Some("1")
        );
        assert!(!tree.remove_hierarchy("sensors/lab"));
        assert!(tree.remove_hierarchy("sensors"));
        assert!(tree.root.children.is_empty());
    }
}
