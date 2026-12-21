//! The system bus, read with `busctl --json=short` (no D-Bus library): the objects of a service (iwd, `BlueZ`) and their
//! properties, the `{"type": …, "data": …}` wrappers removed. Read-only; a service that is not on the bus gives nothing.
use serde_json::Value;
use std::collections::BTreeMap;
use std::process::{Command, Stdio};

/// Object path → interface → property → value
pub type Objects = BTreeMap<String, BTreeMap<String, BTreeMap<String, Value>>>;

/// The objects of `service` (org.freedesktop.DBus.ObjectManager at /), or None when it is not on the bus
pub fn objects(service: &str) -> Option<Objects> {
    let out = Command::new("busctl")
        .args(["--system", "--json=short", "call", service, "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

/// The answer of `GetManagedObjects`, as busctl prints it
pub fn parse(text: &str) -> Option<Objects> {
    let v: Value = serde_json::from_str(text).ok()?;
    let all = v.get("data")?.get(0)?.as_object()?;
    let mut out = Objects::new();
    for (path, ifaces) in all {
        let mut by_iface = BTreeMap::new();
        for (iface, props) in ifaces.as_object()? {
            let mut p = BTreeMap::new();
            for (k, x) in props.as_object()? {
                p.insert(k.clone(), x.get("data").cloned().unwrap_or(Value::Null));
            }
            by_iface.insert(iface.clone(), p);
        }
        out.insert(path.clone(), by_iface);
    }
    Some(out)
}

/// One method call on the system bus, its answer unwrapped (`data` of busctl)
pub fn call(service: &str, path: &str, iface: &str, method: &str) -> Option<Value> {
    let out = Command::new("busctl")
        .args(["--system", "--json=short", "call", service, path, iface, method])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    v.get("data").cloned()
}

/// The properties of one interface of the objects that have it, with their path
pub fn with<'a>(o: &'a Objects, iface: &str) -> Vec<(&'a str, &'a BTreeMap<String, Value>)> {
    o.iter().filter_map(|(path, i)| i.get(iface).map(|p| (path.as_str(), p))).collect()
}

pub fn text(p: &BTreeMap<String, Value>, key: &str) -> String {
    p.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn flag(p: &BTreeMap<String, Value>, key: &str) -> bool {
    p.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub fn number(p: &BTreeMap<String, Value>, key: &str) -> Option<i64> {
    p.get(key).and_then(Value::as_i64)
}
