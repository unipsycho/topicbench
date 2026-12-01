//! Sparkplug B (Eclipse Tahu) decoding for the viewer.
//!
//! Sparkplug payloads are protobuf. This module reads the wire format directly (no
//! generated code, no protoc) and projects a payload into readable JSON, so the existing
//! JSON tree / payload views work on Sparkplug topics. Decoding only — publishing and
//! simulating Sparkplug nodes is a Pro sidecar feature and does not live here.
//!
//! Topics: `spBv1.0/{group}/{NBIRTH|NDEATH|NDATA|NCMD|DBIRTH|DDEATH|DDATA|DCMD}/{edge}[/{device}]`.
//! `spBv1.0/STATE/{host}` carries plain text / JSON and is passed through untouched.
//!
//! DATA messages usually carry aliases only; the name table comes from the matching BIRTH,
//! kept per (broker, group, edge node, device).

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const NAMESPACE: &str = "spBv1.0";

/// Parsed Sparkplug topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpTopic {
    pub group: String,
    pub message: String,
    pub edge: String,
    pub device: Option<String>,
}

/// Parse a Sparkplug B topic; `None` for non-Sparkplug topics and `STATE`.
pub fn parse_topic(topic: &str) -> Option<SpTopic> {
    let mut it = topic.split('/');
    if it.next()? != NAMESPACE {
        return None;
    }
    let group = it.next()?;
    let message = it.next()?;
    if group == "STATE" {
        return None;
    }
    if !matches!(
        message,
        "NBIRTH" | "NDEATH" | "NDATA" | "NCMD" | "DBIRTH" | "DDEATH" | "DDATA" | "DCMD"
    ) {
        return None;
    }
    let edge = it.next()?;
    let device = it.next().map(str::to_string);
    if it.next().is_some() {
        return None;
    }
    let is_device_msg = message.starts_with('D');
    if is_device_msg != device.is_some() {
        return None;
    }
    Some(SpTopic {
        group: group.to_string(),
        message: message.to_string(),
        edge: edge.to_string(),
        device,
    })
}

// ── Protobuf wire reader ─────────────────────────────────────────────────────

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

enum Field<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut v = 0u64;
        let mut shift = 0;
        loop {
            let b = *self.buf.get(self.pos).ok_or("truncated varint")?;
            self.pos += 1;
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
            if shift > 63 {
                return Err("varint too long".into());
            }
        }
    }

    /// Next `(field_number, value)`, or `None` at the end.
    fn next(&mut self) -> Result<Option<(u32, Field<'a>)>, String> {
        if self.pos >= self.buf.len() {
            return Ok(None);
        }
        let key = self.varint()?;
        let num = (key >> 3) as u32;
        let field = match key & 7 {
            0 => Field::Varint(self.varint()?),
            1 => {
                let b = self.take(8)?;
                Field::Fixed64(u64::from_le_bytes(b.try_into().unwrap()))
            }
            2 => {
                let n = self.varint()? as usize;
                Field::Bytes(self.take(n)?)
            }
            5 => {
                let b = self.take(4)?;
                Field::Fixed32(u32::from_le_bytes(b.try_into().unwrap()))
            }
            w => return Err(format!("unsupported wire type {w}")),
        };
        Ok(Some((num, field)))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).ok_or("length overflow")?;
        let s = self.buf.get(self.pos..end).ok_or("truncated field")?;
        self.pos = end;
        Ok(s)
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Packed or unpacked repeated varints.
fn push_varints(f: Field<'_>, out: &mut Vec<u64>) {
    match f {
        Field::Varint(v) => out.push(v),
        Field::Bytes(b) => {
            let mut r = Reader::new(b);
            while r.pos < b.len() {
                match r.varint() {
                    Ok(v) => out.push(v),
                    Err(_) => break,
                }
            }
        }
        _ => {}
    }
}

// ── Datatypes ────────────────────────────────────────────────────────────────

pub fn datatype_name(t: u32) -> &'static str {
    match t {
        1 => "Int8",
        2 => "Int16",
        3 => "Int32",
        4 => "Int64",
        5 => "UInt8",
        6 => "UInt16",
        7 => "UInt32",
        8 => "UInt64",
        9 => "Float",
        10 => "Double",
        11 => "Boolean",
        12 => "String",
        13 => "DateTime",
        14 => "Text",
        15 => "UUID",
        16 => "DataSet",
        17 => "Bytes",
        18 => "File",
        19 => "Template",
        20 => "PropertySet",
        21 => "PropertySetList",
        22 => "Int8Array",
        23 => "Int16Array",
        24 => "Int32Array",
        25 => "Int64Array",
        26 => "UInt8Array",
        27 => "UInt16Array",
        28 => "UInt32Array",
        29 => "UInt64Array",
        30 => "FloatArray",
        31 => "DoubleArray",
        32 => "BooleanArray",
        33 => "StringArray",
        34 => "DateTimeArray",
        _ => "Unknown",
    }
}

/// Integer values arrive as unsigned wire values; restore the sign for signed types.
fn int_json(datatype: u32, raw: u64) -> Value {
    match datatype {
        1 => json!(raw as u32 as i8),
        2 => json!(raw as u32 as i16),
        3 => json!(raw as u32 as i32),
        4 => json!(raw as i64),
        8 | 13 => json!(raw),
        _ => json!(raw),
    }
}

// ── Message decoding ─────────────────────────────────────────────────────────

fn decode_property_set(buf: &[u8]) -> Result<Value, String> {
    let mut r = Reader::new(buf);
    let mut keys = Vec::new();
    let mut values = Vec::new();
    while let Some((n, f)) = r.next()? {
        match (n, f) {
            (1, Field::Bytes(b)) => keys.push(text(b)),
            (2, Field::Bytes(b)) => values.push(decode_property_value(b)?),
            _ => {}
        }
    }
    let mut m = Map::new();
    for (i, k) in keys.into_iter().enumerate() {
        m.insert(k, values.get(i).cloned().unwrap_or(Value::Null));
    }
    Ok(Value::Object(m))
}

fn decode_property_value(buf: &[u8]) -> Result<Value, String> {
    let mut r = Reader::new(buf);
    let mut ty = 0u32;
    let mut is_null = false;
    let mut val = Value::Null;
    while let Some((n, f)) = r.next()? {
        match (n, f) {
            (1, Field::Varint(v)) => ty = v as u32,
            (2, Field::Varint(v)) => is_null = v != 0,
            (3 | 4, Field::Varint(v)) => val = int_json(ty, v),
            (5, Field::Fixed32(v)) => val = json!(f32::from_bits(v)),
            (6, Field::Fixed64(v)) => val = json!(f64::from_bits(v)),
            (7, Field::Varint(v)) => val = json!(v != 0),
            (8, Field::Bytes(b)) => val = json!(text(b)),
            (9, Field::Bytes(b)) => val = decode_property_set(b)?,
            (10, Field::Bytes(b)) => {
                // PropertySetList: repeated PropertySet (field 1).
                let mut lr = Reader::new(b);
                let mut list = Vec::new();
                while let Some((1, Field::Bytes(pb))) = lr.next()? {
                    list.push(decode_property_set(pb)?);
                }
                val = Value::Array(list);
            }
            _ => {}
        }
    }
    Ok(if is_null { Value::Null } else { val })
}

fn decode_dataset(buf: &[u8]) -> Result<Value, String> {
    let mut r = Reader::new(buf);
    let mut columns = Vec::new();
    let mut types: Vec<u64> = Vec::new();
    let mut rows_raw: Vec<&[u8]> = Vec::new();
    while let Some((n, f)) = r.next()? {
        match (n, f) {
            (2, Field::Bytes(b)) => columns.push(text(b)),
            (3, f) => push_varints(f, &mut types),
            (4, Field::Bytes(b)) => rows_raw.push(b),
            _ => {}
        }
    }
    let mut rows = Vec::new();
    for rb in rows_raw {
        let mut rr = Reader::new(rb);
        let mut row = Vec::new();
        while let Some((1, Field::Bytes(eb))) = rr.next()? {
            let col = row.len();
            let ty = types.get(col).copied().unwrap_or(0) as u32;
            let mut er = Reader::new(eb);
            let mut v = Value::Null;
            while let Some((n, f)) = er.next()? {
                match (n, f) {
                    (1 | 2, Field::Varint(x)) => v = int_json(ty, x),
                    (3, Field::Fixed32(x)) => v = json!(f32::from_bits(x)),
                    (4, Field::Fixed64(x)) => v = json!(f64::from_bits(x)),
                    (5, Field::Varint(x)) => v = json!(x != 0),
                    (6, Field::Bytes(b)) => v = json!(text(b)),
                    _ => {}
                }
            }
            row.push(v);
        }
        rows.push(Value::Array(row));
    }
    Ok(json!({
        "columns": columns,
        "types": types.iter().map(|t| datatype_name(*t as u32)).collect::<Vec<_>>(),
        "rows": rows,
    }))
}

fn decode_template(buf: &[u8], names: &mut AliasTable, depth: usize) -> Result<Value, String> {
    let mut r = Reader::new(buf);
    let mut m = Map::new();
    let mut metrics = Vec::new();
    let mut params = Vec::new();
    while let Some((n, f)) = r.next()? {
        match (n, f) {
            (1, Field::Bytes(b)) => {
                m.insert("version".into(), json!(text(b)));
            }
            (2, Field::Bytes(b)) => metrics.push(decode_metric(b, names, depth + 1)?),
            (3, Field::Bytes(b)) => params.push(decode_parameter(b)?),
            (4, Field::Bytes(b)) => {
                m.insert("template_ref".into(), json!(text(b)));
            }
            (5, Field::Varint(v)) => {
                m.insert("is_definition".into(), json!(v != 0));
            }
            _ => {}
        }
    }
    if !params.is_empty() {
        m.insert("parameters".into(), Value::Array(params));
    }
    m.insert("metrics".into(), Value::Array(metrics));
    Ok(Value::Object(m))
}

fn decode_parameter(buf: &[u8]) -> Result<Value, String> {
    let mut r = Reader::new(buf);
    let mut name = String::new();
    let mut ty = 0u32;
    let mut val = Value::Null;
    while let Some((n, f)) = r.next()? {
        match (n, f) {
            (1, Field::Bytes(b)) => name = text(b),
            (2, Field::Varint(v)) => ty = v as u32,
            (3 | 4, Field::Varint(v)) => val = int_json(ty, v),
            (5, Field::Fixed32(v)) => val = json!(f32::from_bits(v)),
            (6, Field::Fixed64(v)) => val = json!(f64::from_bits(v)),
            (7, Field::Varint(v)) => val = json!(v != 0),
            (8, Field::Bytes(b)) => val = json!(text(b)),
            _ => {}
        }
    }
    Ok(json!({"name": name, "type": datatype_name(ty), "value": val}))
}

/// Alias → name, learned from a BIRTH.
type AliasTable = HashMap<u64, String>;

fn decode_metric(buf: &[u8], names: &mut AliasTable, depth: usize) -> Result<Value, String> {
    if depth > 8 {
        return Err("template nesting too deep".into());
    }
    let mut r = Reader::new(buf);
    let mut name: Option<String> = None;
    let mut alias: Option<u64> = None;
    let mut ts: Option<u64> = None;
    let mut dt = 0u32;
    let (mut hist, mut transient, mut is_null) = (false, false, false);
    let mut props: Option<Value> = None;
    let mut val: Option<Value> = None;
    while let Some((n, f)) = r.next()? {
        match (n, f) {
            (1, Field::Bytes(b)) => name = Some(text(b)),
            (2, Field::Varint(v)) => alias = Some(v),
            (3, Field::Varint(v)) => ts = Some(v),
            (4, Field::Varint(v)) => dt = v as u32,
            (5, Field::Varint(v)) => hist = v != 0,
            (6, Field::Varint(v)) => transient = v != 0,
            (7, Field::Varint(v)) => is_null = v != 0,
            (9, Field::Bytes(b)) => props = Some(decode_property_set(b)?),
            (10 | 11, Field::Varint(v)) => val = Some(int_json(dt, v)),
            (12, Field::Fixed32(v)) => val = Some(json!(f32::from_bits(v))),
            (13, Field::Fixed64(v)) => val = Some(json!(f64::from_bits(v))),
            (14, Field::Varint(v)) => val = Some(json!(v != 0)),
            (15, Field::Bytes(b)) => val = Some(json!(text(b))),
            (16, Field::Bytes(b)) => val = Some(json!(hex(b))),
            (17, Field::Bytes(b)) => val = Some(decode_dataset(b)?),
            (18, Field::Bytes(b)) => val = Some(decode_template(b, names, depth)?),
            _ => {}
        }
    }
    // Learn / resolve names.
    if let (Some(n), Some(a)) = (&name, alias) {
        names.insert(a, n.clone());
    } else if name.is_none() {
        if let Some(a) = alias {
            name = names.get(&a).cloned();
        }
    }
    let mut m = Map::new();
    match (&name, alias) {
        (Some(n), _) => {
            m.insert("name".into(), json!(n));
        }
        (None, Some(a)) => {
            m.insert("name".into(), json!(format!("alias:{a}")));
        }
        _ => {}
    }
    if let Some(a) = alias {
        m.insert("alias".into(), json!(a));
    }
    m.insert("type".into(), json!(datatype_name(dt)));
    m.insert("value".into(), if is_null { Value::Null } else { val.unwrap_or(Value::Null) });
    if let Some(t) = ts {
        m.insert("timestamp".into(), json!(t));
    }
    if hist {
        m.insert("is_historical".into(), json!(true));
    }
    if transient {
        m.insert("is_transient".into(), json!(true));
    }
    if let Some(p) = props {
        m.insert("properties".into(), p);
    }
    Ok(Value::Object(m))
}

/// Decode a Sparkplug payload into JSON, using and updating the alias table.
fn decode_payload(buf: &[u8], names: &mut AliasTable) -> Result<Map<String, Value>, String> {
    let mut r = Reader::new(buf);
    let mut m = Map::new();
    let mut metrics = Vec::new();
    while let Some((n, f)) = r.next()? {
        match (n, f) {
            (1, Field::Varint(v)) => {
                m.insert("timestamp".into(), json!(v));
            }
            (2, Field::Bytes(b)) => metrics.push(decode_metric(b, names, 0)?),
            (3, Field::Varint(v)) => {
                m.insert("seq".into(), json!(v));
            }
            (4, Field::Bytes(b)) => {
                m.insert("uuid".into(), json!(text(b)));
            }
            (5, Field::Bytes(b)) => {
                m.insert("body".into(), json!(hex(b)));
            }
            _ => {}
        }
    }
    m.insert("metrics".into(), Value::Array(metrics));
    Ok(m)
}

// ── Per-broker state + entry point ───────────────────────────────────────────

type StateKey = (String, String, String, String);

fn state() -> &'static Mutex<HashMap<StateKey, AliasTable>> {
    static S: OnceLock<Mutex<HashMap<StateKey, AliasTable>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Forget remembered aliases for a broker (call when its session resets).
pub fn forget_broker(profile_id: &str) {
    if let Ok(mut s) = state().lock() {
        s.retain(|k, _| k.0 != profile_id);
    }
}

/// If `topic` is a Sparkplug B data topic and `bytes` decodes, return a compact JSON
/// rendering; otherwise `None` and the caller shows the raw payload as before.
pub fn project(profile_id: &str, topic: &str, bytes: &[u8]) -> Option<String> {
    let t = parse_topic(topic)?;
    let key = (
        profile_id.to_string(),
        t.group.clone(),
        t.edge.clone(),
        t.device.clone().unwrap_or_default(),
    );
    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    let names = guard.entry(key).or_default();
    if t.message.ends_with("BIRTH") {
        names.clear();
    }
    let mut body = decode_payload(bytes, names).ok()?;
    if t.message.ends_with("DEATH") {
        // NDEATH carries only bdSeq; a later BIRTH rebuilds the alias table.
    }
    let mut out = Map::new();
    out.insert("message".into(), json!(t.message));
    out.insert("group".into(), json!(t.group));
    out.insert("edge_node".into(), json!(t.edge));
    if let Some(d) = &t.device {
        out.insert("device".into(), json!(d));
    }
    out.append(&mut body);
    serde_json::to_string(&Value::Object(out)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Tiny test-only encoder.
    fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }
    fn key(n: u32, wt: u8, out: &mut Vec<u8>) {
        varint(u64::from(n) << 3 | u64::from(wt), out);
    }
    fn bytes(n: u32, b: &[u8], out: &mut Vec<u8>) {
        key(n, 2, out);
        varint(b.len() as u64, out);
        out.extend_from_slice(b);
    }
    fn metric(name: Option<&str>, alias: Option<u64>, dt: u32, value: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut m = Vec::new();
        if let Some(n) = name {
            bytes(1, n.as_bytes(), &mut m);
        }
        if let Some(a) = alias {
            key(2, 0, &mut m);
            varint(a, &mut m);
        }
        key(4, 0, &mut m);
        varint(u64::from(dt), &mut m);
        value(&mut m);
        m
    }
    fn payload(seq: u64, metrics: &[Vec<u8>]) -> Vec<u8> {
        let mut p = Vec::new();
        key(1, 0, &mut p);
        varint(1_700_000_000_000, &mut p);
        for m in metrics {
            bytes(2, m, &mut p);
        }
        key(3, 0, &mut p);
        varint(seq, &mut p);
        p
    }

    #[test]
    fn topic_parsing() {
        let t = parse_topic("spBv1.0/Plant1/DDATA/Edge/Pump3").unwrap();
        assert_eq!((t.group.as_str(), t.message.as_str()), ("Plant1", "DDATA"));
        assert_eq!(t.device.as_deref(), Some("Pump3"));
        assert!(parse_topic("spBv1.0/STATE/host").is_none());
        assert!(parse_topic("spBv1.0/G/NDATA/E/extra").is_none());
        assert!(parse_topic("spBv1.0/G/DDATA/E").is_none());
        assert!(parse_topic("other/G/NDATA/E").is_none());
    }

    #[test]
    fn birth_then_alias_only_data() {
        let birth = payload(
            0,
            &[
                metric(Some("Motor/RPM"), Some(7), 9, |m| {
                    key(12, 5, m);
                    m.extend_from_slice(&1200.5f32.to_le_bytes());
                }),
                metric(Some("Running"), Some(8), 11, |m| {
                    key(14, 0, m);
                    varint(1, m);
                }),
            ],
        );
        let data = payload(
            1,
            &[metric(None, Some(7), 9, |m| {
                key(12, 5, m);
                m.extend_from_slice(&1210.0f32.to_le_bytes());
            })],
        );
        let pid = "test-birth-data";
        let b = project(pid, "spBv1.0/G/DBIRTH/E/D", &birth).unwrap();
        let v: Value = serde_json::from_str(&b).unwrap();
        assert_eq!(v["message"], "DBIRTH");
        assert_eq!(v["metrics"][0]["name"], "Motor/RPM");
        assert_eq!(v["metrics"][0]["type"], "Float");
        assert_eq!(v["metrics"][1]["value"], true);
        let d = project(pid, "spBv1.0/G/DDATA/E/D", &data).unwrap();
        let v: Value = serde_json::from_str(&d).unwrap();
        assert_eq!(v["seq"], 1);
        assert_eq!(v["metrics"][0]["name"], "Motor/RPM");
        assert_eq!(v["metrics"][0]["value"], 1210.0);
        forget_broker(pid);
        let v: Value =
            serde_json::from_str(&project(pid, "spBv1.0/G/DDATA/E/D", &data).unwrap()).unwrap();
        assert_eq!(v["metrics"][0]["name"], "alias:7");
    }

    #[test]
    fn signed_ints_and_strings() {
        let p = payload(
            3,
            &[
                metric(Some("neg"), None, 3, |m| {
                    key(10, 0, m);
                    varint(u64::from((-5i32) as u32), m);
                }),
                metric(Some("neg64"), None, 4, |m| {
                    key(11, 0, m);
                    varint((-9i64) as u64, m);
                }),
                metric(Some("s"), None, 12, |m| bytes(15, b"hi", m)),
            ],
        );
        let v: Value =
            serde_json::from_str(&project("t-ints", "spBv1.0/G/NDATA/E", &p).unwrap()).unwrap();
        assert_eq!(v["metrics"][0]["value"], -5);
        assert_eq!(v["metrics"][1]["value"], -9);
        assert_eq!(v["metrics"][2]["value"], "hi");
    }

    #[test]
    fn dataset_decodes() {
        let mut ds = Vec::new();
        key(1, 0, &mut ds);
        varint(2, &mut ds);
        bytes(2, b"a", &mut ds);
        bytes(2, b"b", &mut ds);
        key(3, 0, &mut ds);
        varint(3, &mut ds);
        key(3, 0, &mut ds);
        varint(12, &mut ds);
        let mut row = Vec::new();
        let mut e1 = Vec::new();
        key(1, 0, &mut e1);
        varint(u64::from((-2i32) as u32), &mut e1);
        let mut e2 = Vec::new();
        bytes(6, b"x", &mut e2);
        bytes(1, &e1, &mut row);
        bytes(1, &e2, &mut row);
        bytes(4, &row, &mut ds);
        let p = payload(0, &[metric(Some("ds"), None, 16, |m| bytes(17, &ds, m))]);
        let v: Value =
            serde_json::from_str(&project("t-ds", "spBv1.0/G/NBIRTH/E", &p).unwrap()).unwrap();
        assert_eq!(v["metrics"][0]["value"]["columns"], json!(["a", "b"]));
        assert_eq!(v["metrics"][0]["value"]["rows"], json!([[-2, "x"]]));
    }

    #[test]
    fn garbage_is_none() {
        assert!(project("t-bad", "spBv1.0/G/NDATA/E", &[0xff, 0xff, 0xff]).is_none());
        assert!(project("t-bad", "plain/topic", b"hello").is_none());
    }
}
