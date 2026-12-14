//! What happened to the sound lately, newest first, for the "Recently" band under the diagram and `fili-doctor recent`:
//! the restarts of the sound guard (fili-audio-guard's log), the wake-ups after sleep (Sismographe's events, the first
//! suspect when the sound goes after a lid was closed) and the changes made by Synoptique (its actions log).
use crate::stack;
use serde::Serialize;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::{fs, path::Path};

/// How far back the band looks
pub const DAYS: i64 = 7;
/// At most this many moments: the band stays one glance
pub const MAX: usize = 12;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Moment {
    /// Unix time
    pub t: i64,
    /// "restart" | "crash-loop" | "wake" | "action"
    pub kind: String,
    /// English, with %1, %2 for `args` (the window translates it and fills it in)
    pub template: String,
    pub args: Vec<String>,
    /// `template` filled in
    pub text: String,
}

// A sentence the window translates (scripts/check-i18n.py collects them)
const fn msg(s: &'static str) -> &'static str {
    s
}

fn moment(t: i64, kind: &str, template: &str, args: Vec<String>) -> Moment {
    let text = crate::model::fill(template, &args);
    Moment { t, kind: kind.into(), template: template.into(), args, text }
}

/// The PipeWire names of the graph and the names shown on the cards ("alsa_output.usb-…" → "Scarlett Solo 4th Gen"),
/// longest first so that a name is not replaced inside a longer one
pub fn names(g: &crate::pw::Graph) -> Vec<(String, String)> {
    let mut n: Vec<(String, String)> = g
        .nodes
        .iter()
        .map(|n| (n.name.clone(), if n.description.is_empty() { n.nick.clone() } else { n.description.clone() }))
        .chain(g.devices.iter().map(|d| (d.name.clone(), d.description.clone())))
        .filter(|(a, b)| !a.is_empty() && !b.is_empty() && a != b)
        .collect();
    n.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    n
}

/// A sentence of the actions log with the names of the cards in place of the PipeWire names
pub fn readable(said: &str, names: &[(String, String)]) -> String {
    let mut out = said.to_string();
    for (raw, shown) in names {
        if out.contains(raw.as_str()) {
            out = out.replace(raw.as_str(), shown);
        }
    }
    out
}

/// The moments of the last `DAYS` days, newest first; `names` from `names()` (empty: the PipeWire names stay)
pub fn recent(now: i64, names: &[(String, String)]) -> Vec<Moment> {
    let since = now - DAYS * 86400;
    let state = stack::state_dir();
    let guard = fs::read_to_string(state.join("filigrane/logs/audio-guard.log")).unwrap_or_default();
    let actions = fs::read_to_string(state.join("filigrane/fili-doctor/actions.log")).unwrap_or_default();
    let mut all = from_guard(&guard, now);
    all.extend(from_actions(&actions, now).into_iter().map(|mut m| {
        m.args = m.args.iter().map(|a| readable(a, names)).collect();
        m.text = crate::model::fill(&m.template, &m.args);
        m
    }));
    all.extend(wakes(now));
    merge(all, since)
}

/// Newest first, the window kept, at most `MAX`
pub fn merge(mut all: Vec<Moment>, since: i64) -> Vec<Moment> {
    all.retain(|m| m.t >= since);
    all.sort_by(|a, b| b.t.cmp(&a.t));
    all.truncate(MAX);
    all
}

/// "2026-12-14 12:28:18 wireplumber was not running: starting it again", "… keeps stopping (3 restarts in 60s): …"
/// ("stopped" lines come with the end of the session: not a problem of the sound)
pub fn from_guard(text: &str, now: i64) -> Vec<Moment> {
    text.lines()
        .filter_map(|l| {
            let t = stack::line_time(l, now)?;
            let rest = l.get(20..)?;
            let name = rest.split(' ').next()?.to_string();
            if rest.contains(" was not running: ") {
                Some(moment(t, "restart", msg("%1 had stopped: the sound guard started it again"), vec![name]))
            } else if rest.contains(" keeps stopping ") {
                Some(moment(t, "crash-loop", msg("%1 kept stopping: the sound guard waited before trying again"), vec![name]))
            } else {
                None
            }
        })
        .collect()
}

/// The actions log: "2026-12-14 12:00:00\tset-default x\tdefault output: x (was y)\tundo: set-default y"
pub fn from_actions(text: &str, now: i64) -> Vec<Moment> {
    text.lines()
        .filter_map(|l| {
            let t = stack::line_time(l, now)?;
            let said = l.split('\t').nth(2)?.trim();
            (!said.is_empty()).then(|| moment(t, "action", msg("Synoptique changed: %1"), vec![said.to_string()]))
        })
        .collect()
}

/// Sismographe's events (`fili-stats events --json`): {"t":…,"event":"sleep","detail":"SECONDS"}, t being the wake-up
pub fn from_events(text: &str) -> Vec<Moment> {
    text.lines()
        .filter_map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            if v["event"] != "sleep" {
                return None;
            }
            let t = v["t"].as_i64()?;
            let secs: i64 = v["detail"].as_str()?.trim().parse().ok()?;
            Some(moment(t, "wake", msg("The computer woke up after %1 of sleep"), vec![duration(secs)]))
        })
        .collect()
}

pub fn duration(secs: i64) -> String {
    match secs {
        s if s < 3600 => format!("{} min", (s / 60).max(1)),
        s if s < 86400 => format!("{} h {:02}", s / 3600, s % 3600 / 60),
        s => format!("{} d", s / 86400),
    }
}

// fili-stats answers in about half a second: asked again at most every ten minutes, not at every check of the window
static WAKES: Mutex<Option<(i64, Vec<Moment>)>> = Mutex::new(None);

fn wakes(now: i64) -> Vec<Moment> {
    let mut cache = WAKES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, w)) = cache.as_ref()
        && now - at < 600
    {
        return w.clone();
    }
    let w = Command::new("fili-stats")
        .args(["events", "--since", &format!("{DAYS}d"), "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| from_events(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    *cache = Some((now, w.clone()));
    w
}

/// Whether Sismographe is there to open on the same days
pub fn sismographe() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| Path::new(&d).join("fili-stats").is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guard_log_gives_its_restarts_and_nothing_of_the_session_end() {
        let log = "2026-12-14 12:28:18 wireplumber was not running: starting it again\n\
                   Some(stderr) of wireplumber\n\
                   2026-12-14 12:29:00 wireplumber keeps stopping (3 restarts in 60s): one try every 30s\n\
                   2026-12-14 18:00:00 pipewire stopped\n";
        let now = stack::line_time("2026-12-14 20:00:00", 0).unwrap();
        let m = from_guard(log, now);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].kind, "restart");
        assert_eq!(m[0].text, "wireplumber had stopped: the sound guard started it again");
        assert_eq!(m[1].kind, "crash-loop");
    }

    #[test]
    fn actions_wakes_and_the_window_of_seven_days() {
        let now = stack::line_time("2026-12-14 20:00:00", 0).unwrap();
        let actions = "2026-12-14 15:09:58\tset-default a\tdefault input: a (was b)\tundo: set-default b\n";
        let events = format!(
            "{{\"t\":{},\"event\":\"sleep\",\"detail\":\"5230\"}}\n{{\"t\":{},\"event\":\"version\",\"detail\":\"a:pipewire 1.6.12\"}}\n\
             {{\"t\":{},\"event\":\"sleep\",\"detail\":\"60\"}}\n",
            now - 3600,
            now - 60,
            now - 30 * 86400
        );
        let mut all = from_actions(actions, now);
        all.extend(from_events(&events));
        let m = merge(all, now - DAYS * 86400);
        assert_eq!(m.len(), 2, "{m:?}");
        assert_eq!(m[0].text, "The computer woke up after 1 h 27 of sleep");
        assert_eq!(m[1].text, "Synoptique changed: default input: a (was b)");
        // The names of the cards, not those of PipeWire, and not inside a longer name
        let names =
            vec![("alsa_input.mic.x".to_string(), "Scarlett".to_string()), ("alsa_input.mic".to_string(), "Mic".to_string())];
        assert_eq!(readable("default input: alsa_input.mic.x (was alsa_input.mic)", &names), "default input: Scarlett (was Mic)");
    }
}
