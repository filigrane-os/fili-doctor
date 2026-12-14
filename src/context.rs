//! What the window shows, for whoever asks (`fili-context`, Mod+Y: "this application" means something to the assistant). The
//! file `$XDG_RUNTIME_DIR/fili/context/<pid>.json` is written, atomically, on each change and removed on exit
//! (docs/api.md of the distribution).

use serde_json::{Value, json};
use std::{fs, path::PathBuf};

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("fili/context").join(format!("{}.json", std::process::id())))
}

/// `state`: the page, the selected node and the findings
pub fn publish(state: &str) {
    let (Some(p), Ok(Value::Object(mut s))) = (path(), serde_json::from_str::<Value>(state)) else { return };
    s.insert("app".into(), json!("Synoptique"));
    s.insert("pid".into(), json!(std::process::id()));
    s.insert(
        "about".into(),
json!("Synoptique shows the sound of this computer as a diagram, from the applications to the speakers, with what is broken and the action that repairs it. `page` is what is on screen, `selected` the node in the detail panel, `findings` the problems found. Read with `fili-doctor check --json` and `fili-doctor graph --json`; repair with `fili-doctor fix ID` (the user confirms in the window first, or says so)."),
    );
    let text = Value::Object(s).to_string();
    if text.len() > 60_000 {
        return;
    }
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("json.new");
    if fs::write(&tmp, text).is_ok() {
        let _ = fs::rename(&tmp, &p);
    }
}

pub fn clear() {
    if let Some(p) = path() {
        let _ = fs::remove_file(p);
    }
}
