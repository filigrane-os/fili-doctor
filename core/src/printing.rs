//! Printing as a diagram, from a job to the printer: Jobs → Queue → Driver → Connection → Printer, one row per queue.
//!
//! Everything comes from CUPS through its commands, as the user: `lpstat` (the scheduler, the queues and their message,
//! the jobs), `lpoptions -p` (the state, its reasons, the device, the driver, the ink or toner). A network printer is
//! pinged at most every 30 seconds, and only to tell "off or away" from "answers": a printer that sleeps with nothing
//! to print is not a problem.

use crate::model::{Action, Column, Diagram, Finding, Node, Report, Service, State, part};
use crate::sound::{act, blocked, edge, finding, msg, node};
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The services printing needs, the only ones its action restarts
pub const PRINT_SERVICES: [&str; 3] = ["cupsd", "avahi-daemon", "cups-browsed"];
/// A job that waits longer than this while nothing prints is stuck (seconds)
const STUCK_WAITING: i64 = 120;
/// A job printing for longer than this is stuck (seconds)
const STUCK_PRINTING: i64 = 600;
/// Ink or toner at or below this share is low (%)
const LOW_MARKER: i64 = 10;
/// How long the answer of a ping holds (a check runs every 5 seconds while the page is open)
const PING_HOLDS: Duration = Duration::from_secs(30);
/// Parts of a subtitle that only repeat a state the word of a finding says better
const REPEATS: [&str; 4] = [msg("stopped"), msg("held"), msg("no answer"), msg("not plugged in")];

const CANCEL_LOSES: &str = msg("The job is removed: print it again from its application.");
const TEST_PAGE_USES: &str = msg("Prints one page.");
const SERVICE_PAUSES: &str = msg("Printing stops for a few seconds.");

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Job {
    pub id: u32,
    pub queue: String,
    pub user: String,
    pub size: u64,
    /// When it was sent (seconds since 1970)
    pub sent: i64,
    pub alerts: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Marker {
    pub name: String,
    pub kind: String,
    /// %, None when the printer does not say
    pub level: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Queue {
    pub name: String,
    pub default: bool,
    /// 3 idle, 4 printing, 5 stopped
    pub state: u8,
    pub accepting: bool,
    pub reasons: Vec<String>,
    /// What CUPS says about it: "Paused", "Unable to locate printer"
    pub message: String,
    pub uri: String,
    pub make_model: String,
    pub markers: Vec<Marker>,
    /// The job printing now
    pub printing: Option<u32>,
    /// A program of the driver that is missing ("foo2hbpl1")
    pub missing: Option<String>,
    /// Answer of the printer to a ping in ms; Some(None): no answer; None: not asked (USB, a name not resolved)
    pub ping: Option<Option<f64>>,
    /// A USB printer: whether it is plugged in
    pub plugged: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Printing {
    /// CUPS is installed
    pub installed: bool,
    pub running: bool,
    /// (service, enabled, pid)
    pub services: Vec<(String, bool, Option<u32>)>,
    pub queues: Vec<Queue>,
    pub jobs: Vec<Job>,
    pub now: i64,
    pub user: String,
}

pub fn check() -> Report {
    diagnose(&Printing::read())
}

// ---- Reading ---------------------------------------------------------------------------------------------------------

fn run(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog).args(args).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

impl Printing {
    pub fn read() -> Printing {
        let mut p = Printing { now: crate::stack::now(), user: user(), ..Default::default() };
        p.installed = Path::new("/usr/bin/lpstat").exists() || run("lpstat", &["-r"]).is_some();
        for name in PRINT_SERVICES {
            let enabled = Path::new("/var/service").join(name).exists();
            let pid = crate::wifi::pid_of(name);
            if name == "cupsd" || enabled || pid.is_some() {
                p.services.push((name.to_string(), enabled, pid));
            }
        }
        p.running = p.services.iter().any(|(n, _, pid)| n == "cupsd" && pid.is_some())
            || run("lpstat", &["-r"]).is_some_and(|t| t.contains("scheduler is running"));
        if !p.installed || !p.running {
            return p;
        }
        let default = run("lpstat", &["-d"]).and_then(|t| default_of(&t));
        let listing = run("lpstat", &["-l", "-p"]).unwrap_or_default();
        for (name, printing, message) in queues_of(&listing) {
            let attrs = run("lpoptions", &["-p", &name]).map(|t| attributes(&t)).unwrap_or_default();
            let mut q = queue_from(&name, &attrs);
            q.default = default.as_deref() == Some(name.as_str());
            q.printing = printing;
            q.message = message;
            q.missing = missing_driver(&q.make_model);
            q.plugged = plugged(&q.uri);
            q.ping = host_of(&q.uri).and_then(|h| ping(&h));
            p.queues.push(q);
        }
        p.jobs = jobs_of(&run("lpstat", &["-l", "-o"]).unwrap_or_default());
        p
    }
}

fn user() -> String {
    std::env::var("USER").unwrap_or_default()
}

/// "system default destination: Dell" → "Dell"
pub fn default_of(text: &str) -> Option<String> {
    text.lines().find_map(|l| l.strip_prefix("system default destination: ")).map(|s| s.trim().to_string())
}

/// `lpstat -l -p`: (name, job printing now, the message under it)
pub fn queues_of(text: &str) -> Vec<(String, Option<u32>, String)> {
    let mut out: Vec<(String, Option<u32>, String)> = Vec::new();
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("printer ") {
            let name = rest.split_whitespace().next().unwrap_or("").to_string();
            let printing = rest
                .split("now printing ")
                .nth(1)
                .and_then(|r| r.split(|c: char| c == '.' || c.is_whitespace()).next())
                .and_then(|j| j.rsplit('-').next()?.parse().ok());
            out.push((name, printing, String::new()));
        } else if let Some(last) = out.last_mut() {
            // The first indented line that is not "Key: value" is the message ("Paused", "Unable to locate printer")
            let t = l.trim();
            let known = [
                "Form mounted",
                "Content types",
                "Printer types",
                "Description",
                "Alerts",
                "Location",
                "Connection",
                "Interface",
                "On fault",
                "After fault",
                "Users allowed",
                "Users denied",
                "Forms allowed",
                "Banner required",
                "Charset sets",
                "Default pitch",
                "Default page size",
                "Default port settings",
            ];
            if last.2.is_empty() && !t.is_empty() && !known.iter().any(|k| t.starts_with(k)) && l.starts_with('\t') {
                last.2 = t.to_string();
            }
        }
    }
    out
}

/// `lpoptions -p NAME`: name=value pairs, values quoted the shell's way
pub fn attributes(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut word = String::new();
    let mut words = Vec::new();
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\\') | (Some('"'), '\\') => {
                if let Some(n) = chars.next() {
                    word.push(n);
                }
            }
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, c) if c.is_whitespace() => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            (_, c) => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    for w in words {
        if let Some((k, v)) = w.split_once('=') {
            out.insert(k.to_string(), v.to_string());
        }
    }
    out
}

pub fn queue_from(name: &str, a: &HashMap<String, String>) -> Queue {
    let get = |k: &str| a.get(k).cloned().unwrap_or_default();
    let list = |k: &str| -> Vec<String> {
        let v = get(k);
        if v.is_empty() { Vec::new() } else { v.split(',').map(|s| s.trim().to_string()).collect() }
    };
    let names = list("marker-names");
    let kinds = list("marker-types");
    let levels = list("marker-levels");
    let markers = names
        .iter()
        .enumerate()
        .map(|(i, n)| Marker {
            name: n.clone(),
            kind: kinds.get(i).cloned().unwrap_or_default(),
            level: levels.get(i).and_then(|l| l.parse::<i64>().ok()).filter(|l| (0..=100).contains(l)),
        })
        .collect();
    Queue {
        name: name.to_string(),
        state: get("printer-state").parse().unwrap_or(3),
        accepting: get("printer-is-accepting-jobs") != "false",
        reasons: list("printer-state-reasons").into_iter().filter(|r| r != "none" && !r.is_empty()).collect(),
        uri: get("device-uri"),
        make_model: get("printer-make-and-model"),
        markers,
        ..Default::default()
    }
}

/// `lpstat -l -o`: the jobs not finished
pub fn jobs_of(text: &str) -> Vec<Job> {
    let mut out: Vec<Job> = Vec::new();
    for l in text.lines() {
        if !l.starts_with(char::is_whitespace) && !l.is_empty() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 4 {
                continue;
            }
            let Some((queue, id)) = f[0].rsplit_once('-') else { continue };
            let Ok(id) = id.parse() else { continue };
            out.push(Job {
                id,
                queue: queue.to_string(),
                user: f[1].to_string(),
                size: f[2].parse().unwrap_or(0),
                sent: when(&f[3..].join(" ")).unwrap_or(0),
                ..Default::default()
            });
        } else if let Some(j) = out.last_mut() {
            let t = l.trim();
            if let Some(a) = t.strip_prefix("Alerts:") {
                j.alerts = a.trim().to_string();
            } else if let Some(s) = t.strip_prefix("Status:") {
                j.status = s.trim().to_string();
            }
        }
    }
    out
}

/// "Sun Dec  6 08:53:13 2026", local time, as seconds since 1970
pub fn when(s: &str) -> Option<i64> {
    let f: Vec<&str> = s.split_whitespace().collect();
    let (mon, day, time, year) = match f.as_slice() {
        [_, m, d, t, y, ..] => (*m, *d, *t, *y),
        _ => return None,
    };
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mon = months.iter().position(|m| *m == mon)? as i32;
    let t: Vec<i32> = time.split(':').filter_map(|x| x.parse().ok()).collect();
    if t.len() != 3 {
        return None;
    }
    // SAFETY: a zeroed tm is a valid input for mktime, which fills the rest
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year.parse::<i32>().ok()? - 1900;
    tm.tm_mon = mon;
    tm.tm_mday = day.parse().ok()?;
    tm.tm_hour = t[0];
    tm.tm_min = t[1];
    tm.tm_sec = t[2];
    tm.tm_isdst = -1;
    // SAFETY: tm is initialised above
    let at = unsafe { libc::mktime(&mut tm) };
    (at > 0).then_some(at as i64)
}

/// The program a Foomatic driver needs ("Dell 1350cnw Foomatic/foo2hbpl1 (recommended)" → foo2hbpl1), when it is not
/// installed. Other drivers run inside CUPS's own filters, which come with it.
pub fn missing_driver(make_model: &str) -> Option<String> {
    let prog = driver_program(make_model)?;
    let found = ["/usr/bin", "/usr/local/bin", "/usr/lib/cups/filter", "/usr/libexec/cups/filter"]
        .iter()
        .any(|d| Path::new(d).join(&prog).exists() || Path::new(d).join(format!("{prog}-wrapper")).exists());
    if found { None } else { Some(prog) }
}

fn driver_program(make_model: &str) -> Option<String> {
    let rest = make_model.split("Foomatic/").nth(1)?;
    let prog = rest.split(|c: char| c.is_whitespace() || c == ',').next()?.trim();
    (!prog.is_empty()).then(|| prog.to_string())
}

/// The driver in a few words: "foo2hbpl1", "IPP Everywhere", "hpcups 3.23"
pub fn driver_name(make_model: &str) -> String {
    if let Some(p) = driver_program(make_model) {
        return p;
    }
    for known in ["IPP Everywhere", "driverless", "AirPrint", "Gutenprint", "Generic PostScript", "Generic PCL"] {
        if make_model.contains(known) {
            return known.to_string();
        }
    }
    match make_model.rsplit_once(", ") {
        Some((_, d)) => d.replace(" (recommended)", ""),
        None => make_model.replace(" (recommended)", ""),
    }
}

/// The printer's name without its driver: "Dell 1350cnw Foomatic/foo2hbpl1 (recommended)" → "Dell 1350cnw"
pub fn model_name(make_model: &str) -> String {
    let s = make_model.split(" Foomatic/").next().unwrap_or(make_model);
    let s = s.split(", ").next().unwrap_or(s);
    s.replace(" (recommended)", "").trim().to_string()
}

/// The host of a network printer ("socket://192.0.2.20:9100" → 192.0.2.20); not for a dnssd name (found by Avahi)
pub fn host_of(uri: &str) -> Option<String> {
    let (scheme, rest) = uri.split_once("://")?;
    if !matches!(scheme, "socket" | "ipp" | "ipps" | "http" | "https" | "lpd") {
        return None;
    }
    let host = rest.split(['/', '?']).next()?;
    let host = if let Some(h) = host.strip_prefix('[') { h.split(']').next()? } else { host.split(':').next()? };
    (!host.is_empty()).then(|| host.to_string())
}

/// What carries the jobs, in words: "network", "USB"…
pub fn link_kind(uri: &str) -> &'static str {
    match uri.split("://").next().unwrap_or("") {
        "usb" => msg("USB"),
        "socket" => msg("Network (raw)"),
        "ipp" | "ipps" | "http" | "https" => msg("Network (IPP)"),
        "lpd" => msg("Network (LPD)"),
        "dnssd" | "mdns" => msg("Network (found)"),
        "implicitclass" => msg("Found on the network"),
        _ => msg("Connection"),
    }
}

static PINGS: Mutex<Vec<(String, Instant, Option<f64>)>> = Mutex::new(Vec::new());

/// Pings a printer at most every 30 seconds; Some(None) when it does not answer
fn ping(host: &str) -> Option<Option<f64>> {
    let mut cache = PINGS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, at, ms)) = cache.iter().find(|(h, ..)| h == host)
        && at.elapsed() < PING_HOLDS
    {
        return Some(*ms);
    }
    let ms = run("ping", &["-n", "-c", "1", "-W", "1", host]).and_then(|t| {
        let i = t.find("time=")?;
        t[i + 5..].split_whitespace().next()?.parse::<f64>().ok()
    });
    cache.retain(|(h, ..)| h != host);
    cache.push((host.to_string(), Instant::now(), ms));
    Some(ms)
}

/// A USB printer ("usb://Dell/1350cnw?serial=X"): whether a USB device of that maker and model is plugged in
fn plugged(uri: &str) -> Option<bool> {
    let rest = uri.strip_prefix("usb://")?;
    let path = rest.split('?').next()?;
    let (make, model) = path.split_once('/')?;
    let decode = |s: &str| s.replace("%20", " ").to_lowercase();
    let (make, model) = (decode(make), decode(model));
    let found = std::fs::read_dir("/sys/bus/usb/devices").ok()?.flatten().any(|d| {
        let read = |f: &str| std::fs::read_to_string(d.path().join(f)).unwrap_or_default().trim().to_lowercase();
        let product = read("product");
        !product.is_empty() && (product.contains(&model) || model.contains(&product)) && {
            let m = read("manufacturer");
            m.is_empty() || m.contains(&make) || make.contains(&m)
        }
    });
    Some(found)
}

// ---- Diagnosis -------------------------------------------------------------------------------------------------------

const COLUMNS: [(&str, &str); 5] = [
    ("jobs", msg("Jobs")),
    ("queue", msg("Queue")),
    ("driver", msg("Driver")),
    ("link", msg("Connection")),
    ("printer", msg("Printer")),
];

fn id(kind: &str, name: &str) -> String {
    format!("print:{kind}:{name}")
}

fn resume(q: &Queue) -> Action {
    act("printer-resume", std::slice::from_ref(&q.name), msg("Resume %1"), std::slice::from_ref(&q.name), "")
}

fn accept(q: &Queue) -> Action {
    act("printer-accept", std::slice::from_ref(&q.name), msg("Let %1 take jobs"), std::slice::from_ref(&q.name), "")
}

fn make_default(q: &Queue) -> Action {
    act("printer-default", std::slice::from_ref(&q.name), msg("Make %1 the default printer"), std::slice::from_ref(&q.name), "")
}

fn test_page(q: &Queue) -> Action {
    act("printer-test", std::slice::from_ref(&q.name), msg("Test page"), &[], TEST_PAGE_USES)
}

fn cancel(j: &Job, me: &str) -> Action {
    let a = act("job-cancel", &[j.id.to_string()], msg("Cancel job %1"), &[j.id.to_string()], CANCEL_LOSES);
    if j.user == me || me.is_empty() {
        a
    } else {
        blocked(
            a,
            msg("Job %1 was sent by %2: only that user or an administrator can cancel it."),
            &[j.id.to_string(), j.user.clone()],
        )
    }
}

fn release(j: &Job) -> Action {
    act("job-release", &[j.id.to_string()], msg("Release"), &[], "")
}

fn restart_service(name: &str) -> Action {
    let mut a = act("restart-print-service", &[name.to_string()], msg("Restart %1"), &[name.to_string()], SERVICE_PAUSES);
    a.root = true;
    a.command = format!("sudo sv restart {name}");
    a
}

pub fn diagnose(p: &Printing) -> Report {
    let mut findings = findings(p);
    findings.sort_by_key(|f| if f.state == State::Error { 0 } else { 1 });
    let mut d = diagram(p, &findings);
    offer(p, &mut d, &findings);
    Report { diagram: d, inputs: None, findings }
}

fn held(j: &Job) -> bool {
    j.alerts.contains("job-hold-until-specified") || j.status.to_lowercase().contains("held")
}

/// A reason of a printer as a sentence and how bad it is; None: nothing to tell
fn reason(r: &str) -> Option<(State, &'static str)> {
    let base = r.trim_end_matches("-error").trim_end_matches("-warning").trim_end_matches("-report");
    let bad = if r.ends_with("-warning") || r.ends_with("-report") { State::Warning } else { State::Error };
    Some(match base {
        "media-empty" | "media-needed" | "input-tray-missing" => (bad, msg("%1 is out of paper.")),
        "media-jam" | "jam" => (State::Error, msg("Paper is jammed in %1.")),
        "toner-empty" | "marker-supply-empty" | "ink-empty" => (bad, msg("%1 is out of ink or toner.")),
        "toner-low" | "marker-supply-low" | "ink-low" => (State::Warning, msg("%1 is low on ink or toner.")),
        "door-open" | "cover-open" | "interlock-open" => (State::Error, msg("A door or a cover of %1 is open.")),
        "offline" | "shutdown" => (State::Warning, msg("%1 says it is offline.")),
        "cups-missing-filter" => (State::Error, msg("A program of the driver of %1 is missing: CUPS cannot prepare the pages.")),
        "cups-insecure-filter" => {
            (State::Error, msg("CUPS refuses a program of the driver of %1: its file rights are not safe."))
        }
        "paused" | "connecting-to-device" | "none" | "cups-waiting-for-job-completed" | "moving-to-paused" => return None,
        "other" if bad == State::Warning => return None,
        _ if bad == State::Error && r.ends_with("-error") => (State::Error, msg("%1 reports a problem.")),
        _ => return None,
    })
}

fn findings(p: &Printing) -> Vec<Finding> {
    let mut out = Vec::new();
    if !p.installed {
        out.push(finding(
            "no-cups",
            "no-cups",
            State::Idle,
            None,
            msg("Printing is not installed: the cups package is missing."),
            &[],
            None,
        ));
        return out;
    }
    if !p.running {
        let enabled = p.services.iter().any(|(n, e, _)| n == "cupsd" && *e);
        let a = restart_service("cupsd");
        let a = if enabled {
            a
        } else {
            blocked(
                a,
                msg("CUPS is not enabled: %1 starts it now and at every start."),
                &["sudo ln -s /etc/sv/cupsd /var/service/".into()],
            )
        };
        out.push(finding(
            "cups-stopped",
            "cups-stopped",
            State::Error,
            None,
            msg("CUPS, the print service, is not running: nothing can print."),
            &[],
            Some(a),
        ));
        return out;
    }
    for (name, enabled, pid) in &p.services {
        if name == "avahi-daemon" && *enabled && pid.is_none() && p.queues.iter().any(|q| q.uri.starts_with("dnssd://")) {
            out.push(finding(
                "avahi-stopped",
                "avahi-stopped",
                State::Error,
                None,
                msg("Avahi is not running: the printers found on the network cannot be reached."),
                &[],
                Some(restart_service(name)),
            ));
        }
    }
    if p.queues.is_empty() {
        out.push(finding(
            "no-printer",
            "no-printer",
            State::Idle,
            None,
            msg("No printer is set up. Add one on the CUPS page: %1"),
            &["http://localhost:631/admin".into()],
            None,
        ));
        return out;
    }
    if p.queues.len() > 1 && !p.queues.iter().any(|q| q.default) {
        out.push(finding(
            "no-default",
            "no-default",
            State::Warning,
            None,
            msg("No printer is the default: applications may print nowhere."),
            &[],
            Some(make_default(&p.queues[0])),
        ));
    }
    for q in &p.queues {
        let waiting: Vec<&Job> = p.jobs.iter().filter(|j| j.queue == q.name).collect();
        if q.state == 5 {
            let why = if q.message.is_empty() || q.message == "Paused" { String::new() } else { format!(" ({})", q.message) };
            out.push(finding(
                &format!("stopped:{}", q.name),
                "queue-stopped",
                State::Error,
                Some(id("queue", &q.name)),
                msg("%1 is stopped%2: its jobs wait."),
                &[q.name.clone(), why],
                Some(resume(q)),
            ));
        }
        if !q.accepting {
            out.push(finding(
                &format!("rejecting:{}", q.name),
                "queue-rejecting",
                State::Error,
                Some(id("queue", &q.name)),
                msg("%1 refuses new jobs."),
                std::slice::from_ref(&q.name),
                Some(accept(q)),
            ));
        }
        if let Some(prog) = &q.missing {
            out.push(finding(
                &format!("driver:{}", q.name),
                "driver-missing",
                State::Error,
                Some(id("driver", &q.name)),
                msg("The driver of %1 needs %2, which is not installed: install the package that provides it."),
                &[q.name.clone(), prog.clone()],
                None,
            ));
        }
        let mut told = false;
        for r in &q.reasons {
            if let Some((state, text)) = reason(r) {
                let on = if text.contains("driver") { id("driver", &q.name) } else { id("printer", &q.name) };
                if text.contains("driver") && q.missing.is_some() {
                    continue;
                }
                told |= text.contains("ink or toner");
                out.push(finding(&format!("{r}:{}", q.name), r, state, Some(on), text, std::slice::from_ref(&q.name), None));
            }
        }
        if !told {
            for m in q.markers.iter().filter(|m| m.level.is_some_and(|l| l <= LOW_MARKER)) {
                out.push(finding(
                    &format!("low:{}:{}", q.name, m.name),
                    "marker-low",
                    State::Warning,
                    Some(id("printer", &q.name)),
                    msg("%1 of %2 is at %3 %."),
                    &[m.name.clone(), q.name.clone(), m.level.unwrap_or(0).to_string()],
                    None,
                ));
            }
        }
        // A printer that is off or away matters only when something waits for it
        let unreachable = matches!(q.ping, Some(None)) || q.plugged == Some(false);
        if unreachable && !waiting.is_empty() {
            let (template, args) = if q.plugged == Some(false) {
                (
                    msg("%1 jobs wait but %2 is not plugged in: plug it in and turn it on."),
                    vec![waiting.len().to_string(), q.name.clone()],
                )
            } else {
                (
                    msg("%1 jobs wait but %2 does not answer at %3: is it on, and on the same network?"),
                    vec![waiting.len().to_string(), q.name.clone(), host_of(&q.uri).unwrap_or_default()],
                )
            };
            out.push(finding(
                &format!("away:{}", q.name),
                "printer-away",
                State::Error,
                Some(id("link", &q.name)),
                template,
                &args,
                None,
            ));
        }
        for j in waiting {
            let age = p.now - j.sent;
            if held(j) {
                out.push(finding(
                    &format!("held:{}", j.id),
                    "job-held",
                    State::Warning,
                    Some(id("job", &j.id.to_string())),
                    msg("Job %1 is held: it waits until someone lets it print."),
                    &[j.id.to_string()],
                    Some(release(j)),
                ));
            } else if q.state != 5 && !unreachable {
                let printing = q.printing == Some(j.id);
                if (printing && age > STUCK_PRINTING) || (!printing && q.printing.is_none() && age > STUCK_WAITING) {
                    out.push(finding(
                        &format!("stuck:{}", j.id),
                        "job-stuck",
                        State::Warning,
                        Some(id("job", &j.id.to_string())),
                        if printing {
                            msg("Job %1 has been printing for %2.")
                        } else {
                            msg("Job %1 has waited %2 while %3 prints nothing.")
                        },
                        &[j.id.to_string(), crate::history::duration(age), q.name.clone()],
                        Some(cancel(j, &p.user)),
                    ));
                }
            }
        }
    }
    out
}

fn word_of(kind: &str) -> &'static str {
    match kind {
        "queue-stopped" => msg("stopped"),
        "queue-rejecting" => msg("refuses jobs"),
        "driver-missing" => msg("missing"),
        "printer-away" => msg("no answer"),
        "job-held" => msg("held"),
        "job-stuck" => msg("stuck"),
        "marker-low" | "toner-low" | "marker-supply-low" | "ink-low" => msg("low"),
        "media-empty" | "media-needed" | "media-empty-error" | "media-needed-error" => msg("no paper"),
        "media-jam" | "media-jam-error" => msg("jammed"),
        "door-open" | "cover-open" | "door-open-error" | "cover-open-error" => msg("open"),
        _ if kind.contains("toner") || kind.contains("marker") || kind.contains("ink") => msg("empty"),
        _ => msg("problem"),
    }
}

fn diagram(p: &Printing, findings: &[Finding]) -> Diagram {
    let mut nodes: Vec<Node> = Vec::new();
    let mut edges = Vec::new();
    for q in &p.queues {
        let qid = id("queue", &q.name);
        // Jobs
        for j in p.jobs.iter().filter(|j| j.queue == q.name) {
            let jid = id("job", &j.id.to_string());
            let mut n = node(jid.clone(), "jobs", String::new(), String::new(), State::Ok, "", "file-text");
            n.titled(part(msg("Job %1"), &[j.id.to_string()]));
            let state = if q.printing == Some(j.id) {
                part(msg("printing"), &[])
            } else if held(j) {
                part(msg("held"), &[])
            } else {
                part(msg("waits %1"), &[crate::history::duration(p.now - j.sent)])
            };
            n.sub(vec![state, part(msg("%1 KB"), &[(j.size / 1024).max(1).to_string()])]);
            n.details.push(("Sent by".into(), j.user.clone()));
            if !j.alerts.is_empty() {
                n.details.push(("Alerts".into(), j.alerts.clone()));
            }
            if !j.status.is_empty() {
                n.details.push(("Status".into(), j.status.clone()));
            }
            nodes.push(n);
            edges.push(edge(&jid, &qid, State::Ok, ""));
        }
        // Queue
        let mut n = node(qid.clone(), "queue", q.name.clone(), String::new(), State::Ok, "", "list");
        let mut sub = vec![match q.state {
            4 => part(msg("printing"), &[]),
            5 => part(msg("stopped"), &[]),
            _ => part(msg("ready"), &[]),
        }];
        if q.default {
            sub.push(part(msg("default"), &[]));
        }
        n.sub(sub);
        n.details.push(("Accepts jobs".into(), if q.accepting { "yes" } else { "no" }.into()));
        if !q.message.is_empty() {
            n.details.push(("Message".into(), q.message.clone()));
        }
        if !q.reasons.is_empty() {
            n.details.push(("Reasons".into(), q.reasons.join(", ")));
        }
        nodes.push(n);
        // Driver
        let did = id("driver", &q.name);
        let mut n = node(did.clone(), "driver", msg("Driver").into(), String::new(), State::Ok, "", "layers");
        n.sub(vec![part("%1", &[driver_name(&q.make_model)])]);
        n.details.push(("Driver".into(), q.make_model.clone()));
        nodes.push(n);
        edges.push(edge(&qid, &did, State::Ok, ""));
        // Connection
        let lid = id("link", &q.name);
        let usb = q.uri.starts_with("usb:");
        let mut n = node(lid.clone(), "link", String::new(), String::new(), State::Ok, "", if usb { "plug" } else { "network" });
        n.titled(part(link_kind(&q.uri), &[]));
        let mut sub = Vec::new();
        if let Some(h) = host_of(&q.uri).filter(|_| q.ping != Some(None)) {
            sub.push(part("%1", &[h]));
        }
        match (q.ping, q.plugged) {
            (Some(Some(ms)), _) => sub.push(part(msg("answers in %1 ms"), &[format!("{ms:.0}")])),
            (Some(None), _) => {
                sub.push(part(msg("no answer"), &[]));
                n.state = State::Idle;
            }
            (_, Some(true)) => sub.push(part(msg("plugged in"), &[])),
            (_, Some(false)) => {
                sub.push(part(msg("not plugged in"), &[]));
                n.state = State::Idle;
            }
            _ => {}
        }
        n.sub(sub);
        n.details.push(("Device".into(), q.uri.clone()));
        nodes.push(n);
        edges.push(edge(&did, &lid, State::Ok, ""));
        // Printer
        let pid = id("printer", &q.name);
        let model = model_name(&q.make_model);
        let mut n = node(
            pid.clone(),
            "printer",
            if model.is_empty() { q.name.clone() } else { model },
            String::new(),
            State::Ok,
            "",
            "printer",
        );
        if q.ping == Some(None) || q.plugged == Some(false) {
            n.state = State::Idle;
            n.sub(vec![part(msg("off or away"), &[])]);
        } else {
            let known: Vec<&Marker> = q.markers.iter().filter(|m| m.level.is_some()).collect();
            if let Some(low) = known.iter().min_by_key(|m| m.level) {
                n.sub(vec![part(msg("%1 % left"), &[low.level.unwrap_or(0).to_string()])]);
            }
        }
        for m in &q.markers {
            n.details.push((m.name.clone(), m.level.map(|l| format!("{l} %")).unwrap_or_else(|| "?".into())));
        }
        nodes.push(n);
        edges.push(edge(&lid, &pid, State::Ok, ""));
    }

    for f in findings {
        let Some(nid) = &f.node else { continue };
        if let Some(x) = nodes.iter_mut().find(|x| &x.id == nid)
            && x.state != State::Error
        {
            x.state = f.state;
            x.word = word_of(&f.kind).into();
            // The card shows the word first: a part that says the same, or the state again, goes
            let parts: Vec<_> =
                x.sub_parts.iter().filter(|p| p.template != x.word && !REPEATS.contains(&p.template.as_str())).cloned().collect();
            x.sub(parts);
        }
    }
    let state_of = |i: &str| nodes.iter().find(|x| x.id == i).map(|x| x.state).unwrap_or(State::Idle);
    for e in &mut edges {
        e.state = match (state_of(&e.from), state_of(&e.to)) {
            (State::Error, _) | (_, State::Error) => State::Error,
            (State::Idle, _) | (_, State::Idle) => State::Idle,
            _ => State::Ok,
        };
    }
    let services = p
        .services
        .iter()
        .map(|(name, _, pid)| Service {
            name: name.clone(),
            state: if pid.is_some() { State::Ok } else { State::Error },
            word: if pid.is_some() { msg("running") } else { msg("stopped") }.into(),
            pid: *pid,
            actions: vec![restart_service(name)],
        })
        .collect();
    Diagram {
        domain: "printing".into(),
        columns: COLUMNS.iter().map(|(i, t)| Column { id: (*i).into(), title: (*t).into() }).collect(),
        nodes,
        edges,
        services,
    }
}

/// What each box can do: the repairs of its findings, then what it offers
fn offer(p: &Printing, d: &mut Diagram, findings: &[Finding]) {
    for x in &mut d.nodes {
        let mut out: Vec<Action> =
            findings.iter().filter(|f| f.node.as_ref() == Some(&x.id)).filter_map(|f| f.action.clone()).collect();
        let mut add = |a: Action| {
            if !out.iter().any(|o| o.verb == a.verb && o.args == a.args) {
                out.push(a);
            }
        };
        if let Some(jid) = x.id.strip_prefix("print:job:")
            && let Some(j) = p.jobs.iter().find(|j| j.id.to_string() == jid)
        {
            if held(j) {
                add(release(j));
            }
            add(cancel(j, &p.user));
        } else if let Some(name) = x.id.strip_prefix("print:queue:")
            && let Some(q) = p.queues.iter().find(|q| q.name == name)
        {
            if q.state == 5 {
                add(resume(q));
            }
            if !q.accepting {
                add(accept(q));
            }
            add(test_page(q));
            if !q.default {
                add(make_default(q));
            }
        } else if let Some(name) = x.id.strip_prefix("print:printer:")
            && let Some(q) = p.queues.iter().find(|q| q.name == name)
            && q.ping != Some(None)
            && q.plugged != Some(false)
        {
            add(test_page(q));
        }
        x.actions = out;
    }
}

/// The queues CUPS knows, for the actions that name one (never another name)
pub fn queue_names() -> Vec<String> {
    queues_of(&run("lpstat", &["-l", "-p"]).unwrap_or_default()).into_iter().map(|(n, ..)| n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LPSTAT_P: &str = "printer Office is idle.  enabled since Mon Nov  9 08:15:49 2026\n\tForm mounted:\n\tAlerts: none\n\tDescription: Office\nprinter Lab is now printing Lab-12.  enabled since Mon Nov  9 08:15:49 2026\n\tAlerts: job-printing\nprinter Old disabled since Mon Nov  9 08:15:49 2026 -\n\tUnable to locate printer \"old.local\".\n\tAlerts: none\n";

    fn queue(name: &str) -> Queue {
        Queue {
            name: name.into(),
            default: true,
            state: 3,
            accepting: true,
            uri: "socket://192.0.2.20:9100".into(),
            make_model: "Acme 100 Foomatic/sh (recommended)".into(),
            ping: Some(Some(2.0)),
            ..Default::default()
        }
    }

    fn healthy() -> Printing {
        Printing {
            installed: true,
            running: true,
            services: vec![("cupsd".into(), true, Some(10))],
            queues: vec![queue("Office")],
            jobs: Vec::new(),
            now: 10_000,
            user: "me".into(),
        }
    }

    fn kinds(p: &Printing) -> Vec<String> {
        diagnose(p).findings.into_iter().map(|f| f.kind).collect()
    }

    #[test]
    fn reads_lpstat_and_lpoptions() {
        let q = queues_of(LPSTAT_P);
        assert_eq!(q.len(), 3);
        assert_eq!(q[0], ("Office".into(), None, String::new()));
        assert_eq!(q[1].1, Some(12));
        assert_eq!(q[2].2, "Unable to locate printer \"old.local\".");
        let a = attributes(
            "copies=1 marker-names=Cartouche\\ cyan,Cartouche\\ noire marker-levels=-1,7 printer-make-and-model='Acme 100 Foomatic/sh (recommended)' printer-state=5 printer-state-reasons=paused,media-empty-error printer-is-accepting-jobs=false",
        );
        let q = queue_from("X", &a);
        assert_eq!(q.state, 5);
        assert!(!q.accepting);
        assert_eq!(q.reasons, vec!["paused", "media-empty-error"]);
        assert_eq!(q.markers[0].name, "Cartouche cyan");
        assert_eq!(q.markers[0].level, None);
        assert_eq!(q.markers[1].level, Some(7));
        assert_eq!(default_of("system default destination: Office\n"), Some("Office".into()));
    }

    #[test]
    fn reads_jobs() {
        let j = jobs_of(
            "Office-6          me           41984   Sun Dec  6 08:53:13 2026\n\tStatus: \n\tAlerts: job-hold-until-specified\n\tqueued for Office\n",
        );
        assert_eq!(j.len(), 1);
        assert_eq!((j[0].id, j[0].queue.as_str(), j[0].size), (6, "Office", 41984));
        assert!(held(&j[0]));
        assert!(j[0].sent > 1_700_000_000);
    }

    #[test]
    fn names_of_drivers_and_hosts() {
        assert_eq!(driver_name("Dell 1350cnw Foomatic/foo2hbpl1 (recommended)"), "foo2hbpl1");
        assert_eq!(model_name("Dell 1350cnw Foomatic/foo2hbpl1 (recommended)"), "Dell 1350cnw");
        assert_eq!(driver_name("HP LaserJet 1020, hpcups 3.23.3"), "hpcups 3.23.3");
        assert_eq!(model_name("HP LaserJet 1020, hpcups 3.23.3"), "HP LaserJet 1020");
        assert_eq!(driver_name("Brother HL-L2350DW - IPP Everywhere"), "IPP Everywhere");
        assert_eq!(host_of("socket://192.0.2.20:9100"), Some("192.0.2.20".into()));
        assert_eq!(host_of("ipp://printer.lan:631/ipp/print"), Some("printer.lan".into()));
        assert_eq!(host_of("dnssd://Acme._ipp._tcp.local/"), None);
        assert_eq!(host_of("usb://Acme/100?serial=1"), None);
        assert_eq!(missing_driver("Acme Foomatic/sh (recommended)"), None);
        assert_eq!(missing_driver("Acme Foomatic/no-such-driver-x (recommended)"), Some("no-such-driver-x".into()));
    }

    #[test]
    fn healthy_has_nothing_to_say() {
        let r = diagnose(&healthy());
        assert!(r.findings.is_empty(), "{:?}", r.findings);
        let q = r.diagram.nodes.iter().find(|n| n.id == "print:queue:Office").unwrap();
        assert_eq!(q.subtitle, "ready · default");
        assert!(q.actions.iter().any(|a| a.verb == "printer-test" && a.label == "Test page"));
    }

    #[test]
    fn a_stopped_queue_is_resumed() {
        let mut p = healthy();
        p.queues[0].state = 5;
        p.queues[0].message = "Paused".into();
        let r = diagnose(&p);
        assert_eq!(r.findings[0].kind, "queue-stopped");
        assert_eq!(r.findings[0].text, "Office is stopped: its jobs wait.");
        assert_eq!(r.findings[0].action.as_ref().unwrap().verb, "printer-resume");
        p.queues[0].message = "Unable to connect".into();
        assert_eq!(diagnose(&p).findings[0].text, "Office is stopped (Unable to connect): its jobs wait.");
    }

    #[test]
    fn a_printer_away_matters_only_with_jobs() {
        let mut p = healthy();
        p.queues[0].ping = Some(None);
        assert!(kinds(&p).is_empty());
        let r = diagnose(&p);
        let printer = r.diagram.nodes.iter().find(|n| n.id == "print:printer:Office").unwrap();
        assert_eq!((printer.state, printer.subtitle.as_str()), (State::Idle, "off or away"));
        p.jobs.push(Job { id: 3, queue: "Office".into(), user: "me".into(), sent: 9_000, ..Default::default() });
        let r = diagnose(&p);
        assert_eq!(kinds(&p), vec!["printer-away"]);
        assert_eq!(
            r.findings[0].text,
            "1 jobs wait but Office does not answer at 192.0.2.20: is it on, and on the same network?"
        );
    }

    #[test]
    fn stuck_and_held_jobs() {
        let mut p = healthy();
        p.jobs.push(Job { id: 3, queue: "Office".into(), user: "me".into(), sent: 9_000, ..Default::default() });
        p.jobs.push(Job { id: 4, queue: "Office".into(), user: "other".into(), sent: 9_950, ..Default::default() });
        p.jobs.push(Job {
            id: 5,
            queue: "Office".into(),
            user: "me".into(),
            sent: 9_000,
            alerts: "job-hold-until-specified".into(),
            ..Default::default()
        });
        let r = diagnose(&p);
        let k: Vec<&str> = r.findings.iter().map(|f| f.kind.as_str()).collect();
        assert_eq!(k, vec!["job-stuck", "job-held"]);
        assert_eq!(r.findings[0].text, "Job 3 has waited 16 min while Office prints nothing.");
        assert_eq!(r.findings[1].action.as_ref().unwrap().verb, "job-release");
        let other = r.diagram.nodes.iter().find(|n| n.id == "print:job:4").unwrap();
        assert!(!other.actions[0].blocked.is_empty(), "another user's job");
    }

    #[test]
    fn reasons_and_markers() {
        let mut p = healthy();
        p.queues[0].reasons = vec!["media-empty-error".into(), "toner-low-report".into()];
        assert_eq!(kinds(&p), vec!["media-empty-error", "toner-low-report"]);
        p.queues[0].reasons.clear();
        p.queues[0].markers = vec![Marker { name: "Black".into(), kind: "toner".into(), level: Some(5) }];
        let r = diagnose(&p);
        assert_eq!(r.findings[0].text, "Black of Office is at 5 %.");
    }

    #[test]
    fn missing_cups_or_printer() {
        let mut p = healthy();
        p.running = false;
        p.services[0].2 = None;
        let r = diagnose(&p);
        assert_eq!(r.findings[0].kind, "cups-stopped");
        assert!(r.findings[0].action.as_ref().unwrap().root);
        p.services[0].1 = false;
        assert!(!diagnose(&p).findings[0].action.as_ref().unwrap().blocked.is_empty());
        let mut p = healthy();
        p.queues.clear();
        assert_eq!(kinds(&p), vec!["no-printer"]);
        let mut p = healthy();
        p.queues = vec![queue("A"), queue("B")];
        p.queues.iter_mut().for_each(|q| q.default = false);
        assert_eq!(kinds(&p), vec!["no-default"]);
    }

    /// FILI_DOCTOR_PRINT_SAMPLE=FILE: writes a report with stuck and held jobs, for a picture of the page
    #[test]
    fn sample_for_pictures() {
        let Some(path) = std::env::var_os("FILI_DOCTOR_PRINT_SAMPLE") else { return };
        let mut p = healthy();
        p.queues[0].ping = Some(None);
        p.queues[0].state = 5;
        p.queues[0].message = "Unable to connect".into();
        p.jobs.push(Job { id: 31, queue: "Office".into(), user: "me".into(), size: 48_000, sent: 9_000, ..Default::default() });
        p.jobs.push(Job {
            id: 32,
            queue: "Office".into(),
            user: "other".into(),
            size: 2_000,
            sent: 9_900,
            alerts: "job-hold-until-specified".into(),
            ..Default::default()
        });
        let mut q = queue("Lab");
        q.default = false;
        q.uri = "usb://Acme/Laser%20200?serial=1".into();
        q.make_model = "Acme Laser 200, driverless, cups-filters 2.0".into();
        q.ping = None;
        q.plugged = Some(true);
        q.markers = vec![Marker { name: "Black toner".into(), kind: "toner".into(), level: Some(6) }];
        p.queues.push(q);
        std::fs::write(path, serde_json::to_string(&diagnose(&p)).unwrap()).unwrap();
    }

    #[test]
    fn every_icon_is_known() {
        for i in ["file-text", "list", "layers", "network", "plug", "printer"] {
            assert!(crate::sound::ICONS.contains(&i), "{i}");
        }
    }
}
