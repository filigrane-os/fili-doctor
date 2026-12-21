//! What happened lately, newest first, for the "Recently" band under each diagram and `fili-doctor recent [DOMAIN]`.
//! The sound: the restarts of the sound guard (fili-audio-guard's log). The Wi-Fi: its drops and the networks it joined
//! (iwd in the system log). The Bluetooth: the devices that connected and the ones that were lost, and what the
//! reconnection after a wake-up did (the hooks of Filigrane in the system log, the kernel before them), the sound of a headset that started
//! or broke off (bluetoothd, the sound guard), the restarts of bluetoothd. All three: the wake-ups after sleep
//! (Sismographe's events, the first suspect when something goes after a lid was closed) and the changes made by
//! Synoptique (its actions log).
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
    /// "restart" | "crash-loop" | "wake" | "action" | "drop" | "join" | "connect" | "lost" | "play" | "break"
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

/// The `PipeWire` names of the graph and the names shown on the cards ("`alsa_output.usb`-…" → "Scarlett Solo 4th Gen"),
/// longest first so that a name is not replaced inside a longer one
pub fn names(g: &crate::pw::Graph) -> Vec<(String, String)> {
    let mut n: Vec<(String, String)> = g
        .nodes
        .iter()
        .map(|n| (n.name.clone(), if n.description.is_empty() { n.nick.clone() } else { n.description.clone() }))
        .chain(g.devices.iter().map(|d| (d.name.clone(), d.description.clone())))
        .filter(|(a, b)| !a.is_empty() && !b.is_empty() && a != b)
        .collect();
    n.sort_by_key(|b| std::cmp::Reverse(b.0.len()));
    n
}

/// A sentence of the actions log with the names of the cards in place of the `PipeWire` names
pub fn readable(said: &str, names: &[(String, String)]) -> String {
    let mut out = said.to_string();
    for (raw, shown) in names {
        if out.contains(raw.as_str()) {
            out = out.replace(raw.as_str(), shown);
        }
    }
    out
}

/// The moments of the last `DAYS` days, newest first; `names` from `names()` (empty: the `PipeWire` names stay)
pub fn recent(now: i64, names: &[(String, String)]) -> Vec<Moment> {
    let since = now - DAYS * 86400;
    let state = stack::state_dir();
    let guard = fs::read_to_string(state.join("filigrane/logs/audio-guard.log")).unwrap_or_default();
    let actions = fs::read_to_string(state.join("filigrane/fili-doctor/actions.log")).unwrap_or_default();
    let mut all = from_guard(&guard, now);
    all.extend(from_actions(&actions, now, "sound").into_iter().map(|mut m| {
        m.args = m.args.iter().map(|a| readable(a, names)).collect();
        m.text = crate::model::fill(&m.template, &m.args);
        m
    }));
    all.extend(wakes(now));
    merge(all, since)
}

/// The moments of the Wi-Fi in the last `DAYS` days, newest first
pub fn recent_wifi(now: i64) -> Vec<Moment> {
    let since = now - DAYS * 86400;
    let actions = fs::read_to_string(stack::state_dir().join("filigrane/fili-doctor/actions.log")).unwrap_or_default();
    let mut all = from_iwd(&crate::syslog::lines("daemon", " iwd: ", since, now));
    all.extend(from_actions(&actions, now, "wifi"));
    all.extend(wakes(now));
    merge(all, since)
}

/// The moments of the Bluetooth in the last `DAYS` days, newest first; `names`: device address → name
pub fn recent_bluetooth(now: i64, names: &[(String, String)]) -> Vec<Moment> {
    let since = now - DAYS * 86400;
    let state = stack::state_dir();
    let actions = fs::read_to_string(state.join("filigrane/fili-doctor/actions.log")).unwrap_or_default();
    let guard = stack::read_log(&state.join("filigrane/logs/audio-guard.log"), now);
    let mut all = from_bluetoothd(&crate::syslog::lines("daemon", "bluetoothd[", since, now), names);
    let hook = crate::syslog::lines("daemon", "fili-bt", since, now);
    let links = from_btlog(&hook, names);
    // The hook (fili-bt-log) sees every device and every loss; the kernel only the input devices that connect: the
    // kernel's moments count only before the hook's first line
    let hook_from = hook.iter().find(|(_, l)| l.contains(" fili-bt: ")).map(|(t, _)| *t);
    all.extend(
        from_kernel(&crate::syslog::lines("kernel", "BLUETOOTH HID", since, now), names)
            .into_iter()
            .filter(|m| hook_from.is_none_or(|h| m.t < h)),
    );
    all.extend(links);
    all.extend(from_autoconnect(&hook, names));
    all.extend(
        crate::bluetooth::breaks(&guard)
            .into_iter()
            .map(|(a, t)| moment(t, "break", msg("The Bluetooth sound of %1 broke off"), vec![name_of(&a, names)])),
    );
    all.extend(from_actions(&actions, now, "bluetooth").into_iter().map(|mut m| {
        m.args = m.args.iter().map(|a| readable(a, names)).collect();
        m.text = crate::model::fill(&m.template, &m.args);
        m
    }));
    all.extend(wakes(now));
    merge(all, since)
}

/// The moments of power and heat in the last `DAYS` days, newest first: the processor slowed down (Sismographe), sleep
/// that failed (the kernel), the wake-ups and the changes made by Synoptique
pub fn recent_power(now: i64) -> Vec<Moment> {
    let since = now - DAYS * 86400;
    let actions = fs::read_to_string(stack::state_dir().join("filigrane/fili-doctor/actions.log")).unwrap_or_default();
    let mut all = from_sleep(&crate::syslog::lines("kernel", "PM: ", since, now));
    all.extend(throttles(now));
    all.extend(from_actions(&actions, now, "power"));
    all.extend(wakes(now));
    merge(all, since)
}

/// The changes made to the inputs (the microphones) in the last `DAYS` days, newest first: the Calls page repairs them
/// with the sound's actions
pub fn recent_calls(now: i64, names: &[(String, String)]) -> Vec<Moment> {
    let actions = fs::read_to_string(stack::state_dir().join("filigrane/fili-doctor/actions.log")).unwrap_or_default();
    let changes = from_actions(&inputs_only(&actions), now, "sound").into_iter().map(|mut m| {
        m.args = m.args.iter().map(|a| readable(a, names)).collect();
        m.text = crate::model::fill(&m.template, &m.args);
        m
    });
    merge(changes.collect(), now - DAYS * 86400)
}

/// The lines of the actions log about an input (a source: `_input.`, `.monitor`)
fn inputs_only(text: &str) -> String {
    text.lines().filter(|l| l.split('\t').nth(1).is_some_and(|c| c.contains("_input.") || c.contains(".monitor"))).fold(
        String::with_capacity(text.len()),
        |mut out, l| {
            out.push_str(l);
            out.push('\n');
            out
        },
    )
}

/// The moments of printing in the last `DAYS` days, newest first: the jobs that printed, were canceled or failed
/// (CUPS keeps the finished jobs) and the changes made by Synoptique
pub fn recent_printing(now: i64) -> Vec<Moment> {
    let since = now - DAYS * 86400;
    let actions = fs::read_to_string(stack::state_dir().join("filigrane/fili-doctor/actions.log")).unwrap_or_default();
    let done = Command::new("lpstat")
        .args(["-W", "completed", "-l", "-o"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let mut all = finished_jobs(&crate::printing::jobs_of(&done));
    all.extend(from_actions(&actions, now, "printing"));
    merge(all, since)
}

/// A finished job as a moment, by how it ended ("job-completed-successfully", "job-canceled-by-user"…)
pub fn finished_jobs(jobs: &[crate::printing::Job]) -> Vec<Moment> {
    jobs.iter()
        .filter(|j| j.sent > 0)
        .map(|j| {
            let (id, q) = (j.id.to_string(), j.queue.clone());
            if j.alerts.contains("canceled") {
                moment(j.sent, "canceled", msg("Job %1 on %2 was canceled"), vec![id, q])
            } else if j.alerts.contains("aborted") || j.alerts.contains("stopped") {
                moment(j.sent, "failed", msg("Job %1 on %2 failed"), vec![id, q])
            } else {
                moment(j.sent, "printed", msg("Job %1 printed on %2"), vec![id, q])
            }
        })
        .collect()
}

/// "PM: Some devices failed to suspend, or early wake event detected", "PM: Device X failed to suspend async: error -16"
pub fn from_sleep(lines: &[(i64, String)]) -> Vec<Moment> {
    let mut out: Vec<Moment> = Vec::new();
    for (t, l) in lines {
        if !l.contains("failed to suspend") {
            continue;
        }
        // One moment per failed sleep: its lines come within a few seconds
        if out.last().is_some_and(|m| (t - m.t).abs() < 30) {
            continue;
        }
        let dev = l.split("Device ").nth(1).and_then(|r| r.split(" failed").next()).filter(|d| !d.is_empty());
        out.push(match dev {
            Some(d) => moment(*t, "sleep-failed", msg("Sleep failed: %1 would not sleep"), vec![d.to_string()]),
            None => moment(*t, "sleep-failed", msg("Sleep failed"), vec![]),
        });
    }
    out
}

/// The times the processor slowed itself down: Sismographe's "throttle" series (% of the time, every 5 minutes) cut
/// into episodes, with the hottest temperature of each from its "temp" series
pub fn episodes(throttle: &[(i64, f64)], temp: &[(i64, f64)], step: i64) -> Vec<Moment> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < throttle.len() {
        if throttle[i].1 < 1.0 {
            i += 1;
            continue;
        }
        let start = throttle[i].0;
        let mut end = start;
        let mut most: f64 = 0.0;
        while i < throttle.len() && throttle[i].1 >= 1.0 {
            end = throttle[i].0;
            most = most.max(throttle[i].1);
            i += 1;
        }
        let hottest = temp.iter().filter(|(t, _)| *t >= start && *t <= end).map(|(_, v)| *v).fold(f64::NAN, f64::max);
        let span = duration(end - start + step);
        out.push(if hottest.is_nan() {
            moment(
                start,
                "throttle",
                msg("The processor slowed itself down for %1 (up to %2 % of the time)"),
                vec![span, format!("{most:.0}")],
            )
        } else {
            moment(
                start,
                "throttle",
                msg("The processor slowed itself down for %1 (up to %2 % of the time, %3 °C)"),
                vec![span, format!("{most:.0}"), format!("{hottest:.0}")],
            )
        });
    }
    out
}

fn series(metric: &str) -> (Vec<(i64, f64)>, i64) {
    let out = Command::new("fili-stats")
        .args(["series", "machine", metric, "--since", &format!("{DAYS}d"), "--step", "5m"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success());
    let v: serde_json::Value = out.and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    let points = v["points"]
        .as_array()
        .map(|a| a.iter().filter_map(|p| Some((p[0].as_i64()?, p[1].as_f64()?))).collect())
        .unwrap_or_default();
    (points, v["step"].as_i64().unwrap_or(300))
}

static THROTTLES: Mutex<Option<(i64, Vec<Moment>)>> = Mutex::new(None);

fn throttles(now: i64) -> Vec<Moment> {
    let mut cache = THROTTLES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((at, w)) = cache.as_ref()
        && now - at < 600
    {
        return w.clone();
    }
    let (throttle, step) = series("throttle");
    let w = if throttle.iter().any(|(_, v)| *v >= 1.0) { episodes(&throttle, &series("temp").0, step) } else { Vec::new() };
    *cache = Some((now, w.clone()));
    w
}

fn name_of(address: &str, names: &[(String, String)]) -> String {
    names.iter().find(|(a, _)| a.eq_ignore_ascii_case(address)).map_or_else(|| address.into(), |(_, n)| n.clone())
}

/// The domain of an action of the log, by its verb
pub fn domain_of(verb: &str) -> &'static str {
    match verb {
        v if v.starts_with("wifi-") || v == "restart-iwd" || v == "unblock-wifi" => "wifi",
        v if v.starts_with("bt-") || v == "restart-bluetoothd" || v == "unblock-bluetooth" => "bluetooth",
        "power-limit" | "quit-process" | "restart-fans" => "power",
        v if v.starts_with("printer-") || v.starts_with("job-") || v == "restart-print-service" => "printing",
        _ => "sound",
    }
}

/// What a reason code of a Wi-Fi disconnection (802.11) means, in a few words
pub fn reason(code: i64) -> &'static str {
    match code {
        1 => msg("no reason given"),
        2 => msg("the box no longer knew this computer"),
        3 => msg("left by this computer, often to sleep"),
        4 => msg("nothing was sent for too long"),
        5 => msg("the box has too many devices"),
        6 | 7 => msg("the box lost track of this computer"),
        8 => msg("this computer left"),
        14..=16 => msg("the password exchange failed"),
        23 => msg("the box refused the password"),
        34 => msg("too many lost packets"),
        _ => msg("code %1"),
    }
}

/// iwd's lines ("… iwd: event: disconnect-info, reason: 3", "… iwd: event: connect-info, ssid: home, bss: …",
/// "… iwd: event: state, old: …, new: connected"): a drop and the reconnection after it make one moment, a join of
/// another network another
pub fn from_iwd(lines: &[(i64, String)]) -> Vec<Moment> {
    let mut out = Vec::new();
    let mut ssid = String::new();
    let mut last_net = String::new();
    // When it dropped, and why
    let mut dropped: Option<(i64, String)> = None;
    for (t, l) in lines {
        let Some(i) = l.find(" iwd: ") else { continue };
        let rest = &l[i + 6..];
        if let Some(r) = rest.strip_prefix("event: disconnect-info, reason: ") {
            let code: i64 = r.trim().parse().unwrap_or(0);
            let why = crate::model::fill(reason(code), &[code.to_string()]);
            if let Some((t0, w)) = dropped.take() {
                out.push(moment(t0, "drop", msg("The Wi-Fi dropped (%1) and did not come back"), vec![w]));
            }
            dropped = Some((*t, why));
        } else if let Some(r) = rest.strip_prefix("event: connect-info, ssid: ") {
            ssid = r.split(", bss:").next().unwrap_or("").trim().to_string();
        } else if rest.starts_with("event: state,") && rest.trim_end().ends_with("new: connected") {
            if let Some((t0, w)) = dropped.take() {
                let gap = duration(t - t0);
                if !last_net.is_empty() && ssid != last_net {
                    out.push(moment(
                        t0,
                        "drop",
                        msg("The Wi-Fi dropped (%1); %2 later it joined %3"),
                        vec![w, gap, ssid.clone()],
                    ));
                } else {
                    out.push(moment(t0, "drop", msg("The Wi-Fi dropped for %1 (%2)"), vec![gap, w]));
                }
            } else if ssid != last_net {
                out.push(moment(*t, "join", msg("The Wi-Fi joined %1"), vec![ssid.clone()]));
            }
            last_net.clone_from(&ssid);
        }
    }
    if let Some((t0, w)) = dropped {
        out.push(moment(t0, "drop", msg("The Wi-Fi dropped (%1) and did not come back"), vec![w]));
    }
    out
}

/// bluetoothd's lines: its start ("Bluetooth daemon 5.88") and the sound of a device that starts
/// (".../`dev_AA_BB`_…/sep1/fd0: fd(39) ready")
pub fn from_bluetoothd(lines: &[(i64, String)], names: &[(String, String)]) -> Vec<Moment> {
    let mut out: Vec<Moment> = Vec::new();
    for (t, l) in lines.iter().filter(|(_, l)| l.contains("daemon.info:")) {
        if l.contains("]: Bluetooth daemon ") {
            out.push(moment(*t, "restart", msg("bluetoothd started"), vec![]));
        } else if l.contains(") ready")
            && let Some(i) = l.find("/dev_")
        {
            let addr: String = l[i + 5..].chars().take(17).collect::<String>().replace('_', ":");
            // One moment per start, not one per stream of the same start
            if out.last().is_some_and(|m| m.kind == "play" && t - m.t < 30 && m.args.first() == Some(&name_of(&addr, names))) {
                continue;
            }
            out.push(moment(*t, "play", msg("The sound of %1 started"), vec![name_of(&addr, names)]));
        }
    }
    out
}

/// The kernel's lines of a Bluetooth input device that connects: "… BLUETOOTH HID v0.05 Keyboard [MX Master] on …"
/// (two drivers can take the same device one after the other: one moment); the name `BlueZ` gives when the kernel's
/// contains it ("Logitech Wireless Mouse MX Master" → "MX Master")
pub fn from_kernel(lines: &[(i64, String)], names: &[(String, String)]) -> Vec<Moment> {
    let mut out: Vec<Moment> = Vec::new();
    let mut last: Option<(i64, String)> = None;
    for (t, l) in lines {
        let hid = l.split_whitespace().find(|w| w.starts_with("0005:")).unwrap_or("").trim_end_matches(':').to_string();
        let Some(b) = l.rfind("] on ") else { continue };
        let Some(a) = l[..b].rfind(" [") else { continue };
        let raw = &l[a + 2..b];
        let name = names
            .iter()
            .map(|(_, n)| n)
            .filter(|n| !n.is_empty() && raw.contains(n.as_str()))
            .max_by_key(|n| n.len())
            .cloned()
            .unwrap_or_else(|| raw.to_string());
        if last.as_ref().is_some_and(|(t0, h)| *h == hid && t - t0 < 30) {
            continue;
        }
        last = Some((*t, hid));
        out.push(moment(*t, "connect", msg("%1 connected"), vec![name]));
    }
    out
}

/// What fili-bt-log wrote when a Bluetooth link came or went ("… fili-bt: connected F3:1C:… MX Master",
/// "… fili-bt: disconnected F3:1C:… MX Master"): a device that is back is one moment, "lost for 25 s"; one that
/// is not back yet, another; one that only connected, a plain connection
pub fn from_btlog(lines: &[(i64, String)], names: &[(String, String)]) -> Vec<Moment> {
    let mut out = Vec::new();
    // address → when it was lost, and its name
    let mut lost: Vec<(String, i64, String)> = Vec::new();
    for (t, l) in lines.iter().filter(|(_, l)| l.contains("daemon.info:")) {
        let Some(i) = l.find(" fili-bt: ") else { continue };
        let mut w = l[i + 10..].trim().splitn(3, ' ');
        let (Some(what), Some(addr)) = (w.next(), w.next()) else { continue };
        let name = w.next().map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| name_of(addr, names), String::from);
        match what {
            "disconnected" => {
                lost.retain(|(a, _, _)| a != addr);
                lost.push((addr.to_string(), *t, name));
            }
            "connected" => match lost.iter().position(|(a, _, _)| a == addr) {
                Some(k) => {
                    let (_, t0, _) = lost.remove(k);
                    out.push(moment(t0, "lost", msg("%1 disconnected for %2"), vec![name, duration(t - t0)]));
                }
                None => out.push(moment(*t, "connect", msg("%1 connected"), vec![name])),
            },
            _ => {}
        }
    }
    for (_, t0, name) in lost {
        out.push(moment(t0, "lost", msg("%1 disconnected"), vec![name]));
    }
    out
}

/// What fili-bt-autoconnect wrote when it called the paired devices back after a wake-up or a login ("… try 2:
/// F3:1C:… connected", "… try 1: F3:1C:… failed", "… giving up after 6 tries"): a device that came back at the first
/// try is not worth a line (its connection is one already); one that took several tries, or never came back, is
pub fn from_autoconnect(lines: &[(i64, String)], names: &[(String, String)]) -> Vec<Moment> {
    let mut out = Vec::new();
    // address → (first failure, failures so far)
    let mut failing: Vec<(String, i64, u32)> = Vec::new();
    let flush = |failing: &mut Vec<(String, i64, u32)>, out: &mut Vec<Moment>| {
        for (a, t0, n) in failing.drain(..) {
            out.push(moment(
                t0,
                "break",
                msg("%1 did not come back (%2 failed tries to reconnect it)"),
                vec![name_of(&a, names), n.to_string()],
            ));
        }
    };
    for (t, l) in lines.iter().filter(|(_, l)| l.contains("daemon.info:")) {
        let Some(i) = l.find(" fili-bt-autoconnect: ") else { continue };
        let rest = l[i + 22..].trim();
        if rest.starts_with("start") || rest.starts_with("giving up") || rest.starts_with("adapter never") {
            flush(&mut failing, &mut out);
        } else if let Some(r) = rest.strip_prefix("try ")
            && let Some((_, r)) = r.split_once(": ")
            && let Some((addr, outcome)) = r.rsplit_once(' ')
        {
            let k = failing.iter().position(|(a, _, _)| a == addr);
            match (outcome, k) {
                ("failed", Some(k)) => failing[k].2 += 1,
                ("failed", None) => failing.push((addr.to_string(), *t, 1)),
                ("connected", Some(k)) => {
                    let (a, t0, n) = failing.remove(k);
                    out.push(moment(
                        t0,
                        "lost",
                        msg("%1 came back after %2 failed tries"),
                        vec![name_of(&a, names), n.to_string()],
                    ));
                }
                _ => {}
            }
        }
    }
    flush(&mut failing, &mut out);
    out
}

/// Newest first, the window kept, at most `MAX`
pub fn merge(mut all: Vec<Moment>, since: i64) -> Vec<Moment> {
    all.retain(|m| m.t >= since);
    all.sort_by_key(|a| std::cmp::Reverse(a.t));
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

/// The actions log of one domain: "2026-12-14 12:00:00\tset-default x\tdefault output: x (was y)\tundo: …"
pub fn from_actions(text: &str, now: i64, domain: &str) -> Vec<Moment> {
    text.lines()
        .filter_map(|l| {
            let t = stack::line_time(l, now)?;
            let verb = l.split('\t').nth(1)?.split_whitespace().next()?;
            if domain_of(verb) != domain {
                return None;
            }
            let said = l.split('\t').nth(2)?.trim();
            (!said.is_empty()).then(|| said_moment(t, said))
        })
        .collect()
}

/// The sentence of an action in the user's language when its shape is known ("default input: A (was B)",
/// "A: sound on"), else the log's own words
fn said_moment(t: i64, said: &str) -> Moment {
    for (head, template) in [
        ("default input: ", msg("Synoptique made %1 the default input (before: %2)")),
        ("default output: ", msg("Synoptique made %1 the default output (before: %2)")),
    ] {
        if let Some((now, before)) =
            said.strip_prefix(head).and_then(|r| r.strip_suffix(')')).and_then(|r| r.rsplit_once(" (was "))
        {
            return moment(t, "action", template, vec![now.to_string(), before.to_string()]);
        }
    }
    if let Some(name) = said.strip_suffix(": sound on, volume 30 %") {
        return moment(t, "action", msg("Synoptique turned %1 on, at 30 %"), vec![name.to_string()]);
    }
    if let Some(name) = said.strip_suffix(": sound on") {
        return moment(t, "action", msg("Synoptique turned %1 on"), vec![name.to_string()]);
    }
    moment(t, "action", msg("Synoptique changed: %1"), vec![said.to_string()])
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
        s if s < 60 => format!("{} s", s.max(1)),
        s if s < 3600 => format!("{} min", s / 60),
        s if s < 86400 => format!("{} h {:02}", s / 3600, s % 3600 / 60),
        s => format!("{} d", s / 86400),
    }
}

// fili-stats answers in about half a second: asked again at most every ten minutes, not at every check of the window
static WAKES: Mutex<Option<(i64, Vec<Moment>)>> = Mutex::new(None);

fn wakes(now: i64) -> Vec<Moment> {
    let mut cache = WAKES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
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

/// When the computer last woke up from sleep, within the days the history looks back
pub fn last_wake(now: i64) -> Option<i64> {
    wakes(now).into_iter().map(|m| m.t).max()
}

/// Whether Sismographe is there to open on the same days
pub fn sismographe() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| Path::new(&d).join("fili-stats").is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_series_cut_into_episodes() {
        let th = [(0, 0.0), (300, 12.0), (600, 40.0), (900, 0.0), (1200, 3.0)];
        let temp = [(300, 88.0), (600, 99.4), (1200, 80.0)];
        let e = episodes(&th, &temp, 300);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].text, "The processor slowed itself down for 10 min (up to 40 % of the time, 99 °C)");
        assert_eq!(e[1].t, 1200);
        assert!(episodes(&th, &[], 300)[1].text.ends_with("(up to 3 % of the time)"));
    }

    #[test]
    fn calls_keep_the_changes_of_inputs() {
        let log = "2026-12-14 15:09:58\tset-default alsa_input.pci.Mic\tdefault input: Mic\t\n2026-12-14 15:10:00\tset-default alsa_output.pci.Speaker\tdefault output\t\n";
        assert_eq!(inputs_only(log).lines().count(), 1);
    }

    #[test]
    fn finished_jobs_by_how_they_ended() {
        let j = crate::printing::jobs_of(
            "Office-6  me  41984   Sun Dec  6 08:53:13 2026\n\tAlerts: job-canceled-by-user\nOffice-5  me  24576   Mon Nov  9 08:15:49 2026\n\tAlerts: job-completed-successfully\nOffice-4  me  1   Mon Nov  9 08:15:49 2026\n\tAlerts: job-aborted-by-system\n",
        );
        let m: Vec<String> = finished_jobs(&j).into_iter().map(|m| format!("{} {}", m.kind, m.text)).collect();
        assert_eq!(
            m,
            vec!["canceled Job 6 on Office was canceled", "printed Job 5 printed on Office", "failed Job 4 on Office failed"]
        );
        assert_eq!(domain_of("job-cancel"), "printing");
    }

    #[test]
    fn failed_sleeps_once_each_with_the_device() {
        let l = vec![
            (100, "kern.err: [1.0] PM: Device 0000:00:14.0 failed to suspend async: error -16".to_string()),
            (101, "kern.err: [1.1] PM: Some devices failed to suspend, or early wake event detected".to_string()),
            (900, "kern.err: [9.0] PM: Some devices failed to suspend, or early wake event detected".to_string()),
            (950, "kern.info: [9.5] PM: suspend exit".to_string()),
        ];
        let m = from_sleep(&l);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].text, "Sleep failed: 0000:00:14.0 would not sleep");
        assert_eq!(m[1].text, "Sleep failed");
        assert_eq!(domain_of("quit-process"), "power");
    }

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
        let mut all = from_actions(actions, now, "sound");
        assert!(from_actions(actions, now, "wifi").is_empty());
        all.extend(from_events(&events));
        let m = merge(all, now - DAYS * 86400);
        assert_eq!(m.len(), 2, "{m:?}");
        assert_eq!(m[0].text, "The computer woke up after 1 h 27 of sleep");
        assert_eq!(m[1].text, "Synoptique made a the default input (before: b)");
        // The names of the cards, not those of PipeWire, and not inside a longer name
        let names =
            vec![("alsa_input.mic.x".to_string(), "Scarlett".to_string()), ("alsa_input.mic".to_string(), "Mic".to_string())];
        assert_eq!(readable("default input: alsa_input.mic.x (was alsa_input.mic)", &names), "default input: Scarlett (was Mic)");
    }

    fn at(t: i64, l: &str) -> (i64, String) {
        (t, l.to_string())
    }

    #[test]
    fn a_drop_and_its_reconnection_make_one_moment() {
        let p = "daemon.notice: Dec 13 14:23:30 iwd: ";
        let lines = vec![
            at(100, &format!("{p}event: connect-info, ssid: home, bss: f4:f9, signal: -41, load: 3/255")),
            at(101, &format!("{p}event: state, old: connecting (netconfig), new: connected")),
            at(1000, &format!("{p}event: disconnect-info, reason: 3")),
            at(1001, &format!("{p}event: state, old: connected, new: disconnected")),
            at(1002, &format!("{p}event: connect-info, ssid: home, bss: f4:f9, signal: -41, load: 3/255")),
            at(1003, &format!("{p}event: state, old: connecting (netconfig), new: connected")),
            at(2000, &format!("{p}event: disconnect-info, reason: 15")),
            at(2100, &format!("{p}event: connect-info, ssid: cafe, bss: ac:00, signal: -60, load: 0/255")),
            at(2102, &format!("{p}event: state, old: connecting (netconfig), new: connected")),
            at(3000, &format!("{p}event: disconnect-info, reason: 99")),
        ];
        let m: Vec<String> = from_iwd(&lines).into_iter().map(|m| m.text).collect();
        assert_eq!(
            m,
            vec![
                "The Wi-Fi joined home",
                "The Wi-Fi dropped for 3 s (left by this computer, often to sleep)",
                "The Wi-Fi dropped (the password exchange failed); 1 min later it joined cafe",
                "The Wi-Fi dropped (code 99) and did not come back",
            ]
        );
    }

    #[test]
    fn bluetooth_starts_devices_and_sound() {
        let names = vec![("00:1A:7D:DA:71:13".to_string(), "WH-1000XM4".to_string())];
        let d = vec![
            at(10, "daemon.info: Dec 14 12:28:20 bluetoothd[930]: Bluetooth daemon 5.88"),
            at(11, "daemon.notice: Dec 14 12:28:20 bluetoothd: bluetoothd[930]: Bluetooth daemon 5.88"),
            at(50, "daemon.info: x bluetoothd[930]: /org/bluez/hci0/dev_00_1A_7D_DA_71_13/sep1/fd0: fd(39) ready"),
            at(52, "daemon.info: x bluetoothd[930]: /org/bluez/hci0/dev_00_1A_7D_DA_71_13/sep2/fd1: fd(40) ready"),
        ];
        let m: Vec<String> = from_bluetoothd(&d, &names).into_iter().map(|m| m.text).collect();
        assert_eq!(m, vec!["bluetoothd started", "The sound of WH-1000XM4 started"]);
        let k = vec![
            at(
                5,
                "kern.info: [1] hid-generic 0005:046D:B01E.003A: input,hidraw9: BLUETOOTH HID v0.05 Keyboard [MX Master] on 90:9c",
            ),
            at(
                6,
                "kern.info: [1] logitech-hidpp-device 0005:046D:B01E.003A: input,hidraw9: BLUETOOTH HID v0.05 Keyboard [Logitech Wireless Mouse MX Master] on 90:9c",
            ),
            at(
                500,
                "kern.info: [2] apple 0005:004C:026C.0039: input,hidraw8: BLUETOOTH HID v2.06 Keyboard [Magic Keyboard with Numeric Keypad] on 90:9c",
            ),
        ];
        let m: Vec<String> = from_kernel(&k, &names).into_iter().map(|m| m.text).collect();
        assert_eq!(m, vec!["MX Master connected", "Magic Keyboard with Numeric Keypad connected"]);
        let names = vec![("F3".to_string(), "MX Master".to_string())];
        let m: Vec<String> = from_kernel(&k[1..2], &names).into_iter().map(|m| m.text).collect();
        assert_eq!(m, vec!["MX Master connected"]);
        let log = vec![
            at(10, "daemon.info: Dec 15 08:00:10 fili-bt: disconnected F3:1C MX Master"),
            at(35, "daemon.info: Dec 15 08:00:35 fili-bt: connected F3:1C MX Master"),
            at(40, "daemon.info: Dec 15 08:00:40 fili-bt: connected 10:94 Magic Keyboard"),
            at(900, "daemon.info: Dec 15 08:15:00 fili-bt: disconnected F3:1C MX Master"),
        ];
        let m: Vec<String> = from_btlog(&log, &names).into_iter().map(|m| m.text).collect();
        assert_eq!(m, vec!["MX Master disconnected for 25 s", "Magic Keyboard connected", "MX Master disconnected"]);
        let ac = vec![
            at(1, "daemon.info: Dec 15 start fili-bt-autoconnect: start (user root)"),
            at(2, "daemon.info: Dec 15 x fili-bt-autoconnect: try 1: F3:1C failed"),
            at(20, "daemon.info: Dec 15 x fili-bt-autoconnect: try 2: F3:1C failed"),
            at(40, "daemon.info: Dec 15 x fili-bt-autoconnect: try 3: F3:1C connected"),
            at(41, "daemon.info: Dec 15 x fili-bt-autoconnect: try 1: 10:94 connected"),
            at(60, "daemon.info: Dec 15 x fili-bt-autoconnect: try 1: 94:DB failed"),
            at(90, "daemon.info: Dec 15 x fili-bt-autoconnect: giving up after 6 tries"),
        ];
        let names = vec![("F3:1C".to_string(), "MX Master".to_string())];
        let m: Vec<String> = from_autoconnect(&ac, &names).into_iter().map(|m| m.text).collect();
        assert_eq!(
            m,
            vec!["MX Master came back after 2 failed tries", "94:DB did not come back (1 failed tries to reconnect it)"]
        );
        assert_eq!(domain_of("bt-connect"), "bluetooth");
        assert_eq!(domain_of("restart-iwd"), "wifi");
        assert_eq!(domain_of("set-profile"), "sound");
    }
}
