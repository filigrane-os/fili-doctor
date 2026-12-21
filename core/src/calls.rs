//! Calls as a diagram, from the devices to the call: Driver → Device → Path → Applications, one row each for the
//! camera, the microphone and the screen sharing.
//!
//! The camera from /sys/class/video4linux and `PipeWire` (its camera node), the applications that hold it from /proc (this
//! user's programs only); the microphone from `PipeWire` (the default input, its card, the programs that record from
//! it); the screen sharing from the portal (xdg-desktop-portal and the backend that answers `ScreenCast`, by the
//! preferences of the desktop) and the compositor. Reading changes nothing and opens no device.

use crate::model::{Action, Column, Diagram, Finding, Node, Report, Service, State, part};
use crate::pw::Graph;
use crate::sound::{act, edge, finding, msg, node};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Camera {
    pub name: String,
    /// /dev/video0
    pub path: String,
    pub driver: String,
    /// This user can open it (the video group or a seat ACL)
    pub allowed: bool,
    /// `PipeWire`'s node for it, if any (name, state)
    pub node: Option<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct User {
    pub name: String,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mic {
    pub name: String,
    pub title: String,
    pub card: String,
    /// usb, pci, bluetooth
    pub bus: String,
    /// `snd_hda_intel`, Bluetooth…
    pub driver: String,
    pub muted: bool,
    /// %, None when `PipeWire` does not say
    pub volume: Option<f64>,
    /// A monitor of an output (what plays), not a microphone
    pub monitor: bool,
    pub state: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Calls {
    /// `PipeWire` answers
    pub pipewire: bool,
    pub cameras: Vec<Camera>,
    pub camera_users: Vec<User>,
    pub mic: Option<Mic>,
    /// Other inputs, to offer when the default is not a microphone
    pub other_mics: Vec<(String, String)>,
    pub mic_users: Vec<User>,
    pub portal: Option<u32>,
    /// The backend that answers `ScreenCast` (gnome, wlr, kde, hyprland…), whether installed, its pid
    pub backend: Option<(String, bool, Option<u32>)>,
    /// What the portal believes the desktop is (`XDG_CURRENT_DESKTOP` of its process)
    pub portal_desktop: Option<String>,
    pub desktop: String,
    pub compositor: Option<(String, u32)>,
    pub screen_users: Vec<User>,
}

pub fn check() -> Report {
    diagnose(&Calls::read())
}

// ---- Reading ---------------------------------------------------------------------------------------------------------

impl Calls {
    pub fn read() -> Calls {
        let mut c = Calls { desktop: std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(), ..Default::default() };
        let graph = Graph::read().ok();
        c.pipewire = graph.is_some();
        c.cameras = cameras(graph.as_ref());
        c.camera_users = holders(&c.cameras);
        if let Some(g) = &graph {
            read_pipewire(&mut c, g);
        }
        c.portal = crate::wifi::pid_of("xdg-desktop-por");
        c.portal_desktop = c.portal.and_then(|p| environ(p, "XDG_CURRENT_DESKTOP"));
        let desktop = c.portal_desktop.clone().unwrap_or_else(|| c.desktop.clone());
        c.backend = screencast_backend(&desktop).map(|b| {
            let installed = Path::new("/usr/share/xdg-desktop-portal/portals").join(format!("{b}.portal")).exists();
            let pid = crate::wifi::pid_of(&comm_of(&format!("xdg-desktop-portal-{b}")));
            (b, installed, pid)
        });
        for comp in ["niri", "sway", "Hyprland", "gnome-shell", "kwin_wayland", "river", "labwc", "wayfire"] {
            if let Some(pid) = crate::wifi::pid_of(comp) {
                c.compositor = Some((comp.to_string(), pid));
                break;
            }
        }
        c
    }
}

/// /proc/PID/comm keeps 15 characters
fn comm_of(prog: &str) -> String {
    prog.chars().take(15).collect()
}

fn environ(pid: u32, key: &str) -> Option<String> {
    let text = fs::read(format!("/proc/{pid}/environ")).ok()?;
    text.split(|b| *b == 0).find_map(|kv| {
        let kv = String::from_utf8_lossy(kv);
        kv.strip_prefix(&format!("{key}=")).map(str::to_string)
    })
}

/// The cameras: one per device (a camera often has a second node for its metadata, index 1)
fn cameras(g: Option<&Graph>) -> Vec<Camera> {
    let mut out: Vec<Camera> = Vec::new();
    let Ok(dir) = fs::read_dir("/sys/class/video4linux") else { return out };
    let mut entries: Vec<_> = dir.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in entries {
        let read = |f: &str| fs::read_to_string(e.path().join(f)).unwrap_or_default().trim().to_string();
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with("video") || read("index") != "0" {
            continue;
        }
        let path = format!("/dev/{name}");
        let driver = fs::read_link(e.path().join("device/driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let node = g.and_then(|g| {
            g.nodes.iter().find(|n| n.media_class == "Video/Source" && n.prop("api.v4l2.path") == path).or_else(|| {
                g.nodes.iter().find(|n| {
                    n.media_class == "Video/Source"
                        && n.device_id().and_then(|d| g.device(d)).is_some_and(|d| d.prop("api.v4l2.path") == path)
                })
            })
        });
        out.push(Camera {
            name: read("name").trim_end_matches(':').trim().to_string(),
            allowed: access(&path),
            node: node.map(|n| (n.name.clone(), n.state.clone())),
            path,
            driver,
        });
    }
    out
}

fn access(path: &str) -> bool {
    let Ok(c) = std::ffi::CString::new(path) else { return false };
    crate::sys::access(&c, libc::R_OK | libc::W_OK)
}

/// This user's programs that hold a camera open, `PipeWire`'s own processes left out (they hold it for the others)
fn holders(cams: &[Camera]) -> Vec<User> {
    let mut out: Vec<User> = Vec::new();
    if cams.is_empty() {
        return out;
    }
    let Ok(proc) = fs::read_dir("/proc") else { return out };
    for e in proc.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|p| p.parse::<u32>().ok()) else { continue };
        let Ok(fds) = fs::read_dir(e.path().join("fd")) else { continue };
        let holds = fds
            .flatten()
            .any(|fd| fs::read_link(fd.path()).is_ok_and(|t| t.to_str().is_some_and(|t| t.starts_with("/dev/video"))));
        if !holds {
            continue;
        }
        let comm = fs::read_to_string(e.path().join("comm")).unwrap_or_default().trim().to_string();
        if ["pipewire", "wireplumber", "pipewire-pulse"].contains(&comm.as_str()) {
            continue;
        }
        if !out.iter().any(|u| u.name == comm) {
            out.push(User { name: comm, pid: Some(pid) });
        }
    }
    out
}

fn app_name(n: &crate::pw::PwNode) -> String {
    for k in ["application.name", "application.process.binary", "node.description", "node.name"] {
        let v = n.prop(k);
        if !v.is_empty() {
            return v.to_string();
        }
    }
    n.name.clone()
}

fn read_pipewire(c: &mut Calls, g: &Graph) {
    // Camera through PipeWire: the streams that read a camera node
    for cam in &c.cameras {
        let Some((name, _)) = &cam.node else { continue };
        let Some(src) = g.by_name(name) else { continue };
        for id in g.targets(src.id) {
            if let Some(s) = g.node(id) {
                let n = app_name(s);
                if !c.camera_users.iter().any(|u| u.name == n) {
                    c.camera_users.push(User { name: n, pid: s.prop("application.process.id").parse().ok() });
                }
            }
        }
    }
    // Microphone: the default input
    let wanted = if g.default_source.is_empty() { g.configured_source.as_str() } else { g.default_source.as_str() };
    if let Some(n) = g.by_name(wanted).or_else(|| g.nodes.iter().find(|n| n.is_source())) {
        let dev = n.device_id().and_then(|d| g.device(d));
        let api = dev.map_or("", |d| d.prop("device.api"));
        let driver = if api.starts_with("bluez") {
            msg("Bluetooth").to_string()
        } else {
            dev.map(|d| d.prop("alsa.driver_name").to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| api.to_string())
        };
        c.mic = Some(Mic {
            name: n.name.clone(),
            title: if n.description.is_empty() { n.name.clone() } else { n.description.clone() },
            card: dev.map(|d| d.prop("device.description").to_string()).unwrap_or_default(),
            bus: if api.starts_with("bluez") {
                "bluetooth".into()
            } else {
                dev.map(|d| d.prop("device.bus").to_string()).unwrap_or_default()
            },
            driver,
            muted: n.mute,
            volume: (!n.volumes.is_empty()).then(|| n.volumes.iter().copied().fold(0.0, f64::max).cbrt() * 100.0),
            monitor: n.name.ends_with(".monitor") || n.media_class == "Audio/Sink",
            state: n.state.clone(),
        });
        for id in g.targets(n.id) {
            if let Some(s) = g.node(id).filter(|s| s.is_input_stream()) {
                let name = app_name(s);
                if !c.mic_users.iter().any(|u| u.name == name) {
                    c.mic_users.push(User { name, pid: s.prop("application.process.id").parse().ok() });
                }
            }
        }
    }
    c.other_mics = g
        .nodes
        .iter()
        .filter(|n| n.is_source() && !n.name.ends_with(".monitor") && Some(&n.name) != c.mic.as_ref().map(|m| &m.name))
        .map(|n| (n.name.clone(), if n.description.is_empty() { n.name.clone() } else { n.description.clone() }))
        .collect();
    // Screen sharing: the streams that read a video source that is not a camera (the compositor's screen cast)
    for src in g.nodes.iter().filter(|n| n.media_class == "Video/Source") {
        let camera = src.name.starts_with("v4l2_") || src.name.starts_with("libcamera") || !src.prop("api.v4l2.path").is_empty();
        if camera {
            continue;
        }
        for id in g.targets(src.id) {
            if let Some(s) = g.node(id) {
                let name = app_name(s);
                if !c.screen_users.iter().any(|u| u.name == name) {
                    c.screen_users.push(User { name, pid: s.prop("application.process.id").parse().ok() });
                }
            }
        }
    }
}

/// The backend the portal uses for `ScreenCast`: the preferences of the desktop (`<desktop>-portals.conf`, the user's
/// first), else the first installed backend that names this desktop in `UseIn`
pub fn screencast_backend(desktop: &str) -> Option<String> {
    let desk = desktop.split(':').next().unwrap_or("").to_lowercase();
    let home = std::env::var("HOME").unwrap_or_default();
    let config = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{home}/.config"));
    let mut files = Vec::new();
    for dir in [format!("{config}/xdg-desktop-portal"), "/etc/xdg-desktop-portal".into(), "/usr/share/xdg-desktop-portal".into()]
    {
        if !desk.is_empty() {
            files.push(format!("{dir}/{desk}-portals.conf"));
        }
        files.push(format!("{dir}/portals.conf"));
    }
    for f in files {
        if let Ok(text) = fs::read_to_string(&f)
            && let Some(b) = preferred(&text, "org.freedesktop.impl.portal.ScreenCast")
        {
            return Some(b);
        }
    }
    let dir = fs::read_dir("/usr/share/xdg-desktop-portal/portals").ok()?;
    let mut found: Vec<(String, String)> = dir
        .flatten()
        .filter_map(|e| {
            let text = fs::read_to_string(e.path()).ok()?;
            text.contains("impl.portal.ScreenCast")
                .then(|| (e.path().file_stem().unwrap_or_default().to_string_lossy().into_owned(), text.to_lowercase()))
        })
        .collect();
    found.sort();
    found.iter().find(|(_, t)| !desk.is_empty() && t.contains(&desk)).or(found.first()).map(|(n, _)| n.clone())
}

/// In a portals.conf: the first backend for an interface, else the default; "*" or "none" say nothing
pub fn preferred(text: &str, interface: &str) -> Option<String> {
    let mut default = None;
    let mut chosen = None;
    for l in text.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let first = v.split(';').map(str::trim).find(|b| !b.is_empty()).map(str::to_string);
        match k.trim() {
            "default" => default = first,
            k if k == interface => chosen = first,
            _ => {}
        }
    }
    chosen.or(default).filter(|b| b != "*" && b != "none")
}

// ---- Diagnosis -------------------------------------------------------------------------------------------------------

const COLUMNS: [(&str, &str); 4] =
    [("driver", msg("Driver")), ("device", msg("Device")), ("path", msg("Path")), ("apps", msg("Applications"))];

fn restart_sound() -> Action {
    act("restart-sound", &[], msg("Restart the sound service"), &[], msg("All sound stops for about 2 seconds."))
}

pub fn diagnose(c: &Calls) -> Report {
    let mut findings = findings(c);
    findings.sort_by_key(|f| i32::from(f.state != State::Error));
    let mut d = diagram(c, &findings);
    for x in &mut d.nodes {
        x.actions = findings.iter().filter(|f| f.node.as_ref() == Some(&x.id)).filter_map(|f| f.action.clone()).collect();
    }
    Report { diagram: d, inputs: None, findings }
}

// one block per finding, in the order they are reported
#[allow(clippy::too_many_lines)]
fn findings(c: &Calls) -> Vec<Finding> {
    let mut out = Vec::new();
    if !c.pipewire {
        out.push(finding(
            "pipewire-down",
            "pipewire-down",
            State::Error,
            None,
            msg("PipeWire does not answer: no microphone, and no screen to share."),
            &[],
            Some(restart_sound()),
        ));
    }
    // Camera
    if c.cameras.is_empty() {
        out.push(finding("no-camera", "no-camera", State::Idle, None, msg("No camera is connected."), &[], None));
    }
    for cam in &c.cameras {
        let id = format!("call:device:{}", cam.path);
        if !cam.allowed {
            let user = std::env::var("USER").unwrap_or_default();
            out.push(finding(
                &format!("camera-denied:{}", cam.path),
                "camera-denied",
                State::Error,
                Some(id.clone()),
                msg("You cannot open %1: no application can film. Join the video group (%2), then log in again."),
                &[cam.name.clone(), format!("sudo usermod -aG video {user}")],
                None,
            ));
        }
    }
    // Microphone
    match &c.mic {
        None if c.pipewire => out.push(finding(
            "no-mic",
            "no-mic",
            State::Error,
            None,
            msg("No microphone: plug one in, or connect a headset."),
            &[],
            None,
        )),
        Some(m) if m.monitor => {
            let a = c.other_mics.first().map(|(name, title)| {
                act("set-default", std::slice::from_ref(name), msg("Record from %1"), std::slice::from_ref(title), "")
            });
            out.push(finding(
                "mic-is-monitor",
                "mic-is-monitor",
                State::Warning,
                Some("call:path:mic".into()),
                msg("The default input is %1, what an output plays, not a microphone: calls hear the computer, not you."),
                std::slice::from_ref(&m.title),
                a,
            ));
        }
        Some(m) if m.muted || m.volume.is_some_and(|v| v < 1.0) => out.push(finding(
            "mic-muted",
            "mic-muted",
            State::Error,
            Some("call:path:mic".into()),
            if m.muted { msg("%1 is muted: calls do not hear you.") } else { msg("%1 is at 0 %: calls do not hear you.") },
            std::slice::from_ref(&m.title),
            Some(act("unmute", std::slice::from_ref(&m.name), msg("Turn the microphone on"), &[], "")),
        )),
        Some(m) if m.volume.is_some_and(|v| v < 20.0) => out.push(finding(
            "mic-low",
            "mic-low",
            State::Warning,
            Some("call:path:mic".into()),
            msg("%1 is at %2 %: calls may hear you faintly."),
            &[m.title.clone(), format!("{:.0}", m.volume.unwrap_or(0.0))],
            None,
        )),
        _ => {}
    }
    // Screen sharing
    match &c.backend {
        None => out.push(finding(
            "no-screencast",
            "no-screencast",
            State::Error,
            Some("call:device:screen".into()),
            msg("No portal backend can share the screen: install xdg-desktop-portal-gnome (niri) or -wlr (sway)."),
            &[],
            None,
        )),
        Some((b, false, _)) => out.push(finding(
            "backend-missing",
            "backend-missing",
            State::Error,
            Some("call:device:screen".into()),
            msg("The portal is set to share the screen with %1, which is not installed: install xdg-desktop-portal-%1."),
            std::slice::from_ref(b),
            None,
        )),
        _ => {}
    }
    if let (Some(p), Some(desk)) = (&c.portal, &c.portal_desktop)
        && desk.is_empty()
        && *p > 0
    {
        out.push(finding(
            "portal-no-desktop",
            "portal-no-desktop",
            State::Warning,
            Some("call:path:screen".into()),
            msg("The portal started without knowing the desktop: it may pick a backend that cannot share this screen."),
            &[],
            None,
        ));
    }
    if c.compositor.is_none() {
        out.push(finding(
            "no-compositor",
            "no-compositor",
            State::Idle,
            None,
            msg("No Wayland compositor found: sharing the screen needs one."),
            &[],
            None,
        ));
    }
    out
}

fn word_of(kind: &str) -> &'static str {
    match kind {
        "camera-denied" => msg("no access"),
        "mic-muted" => msg("muted"),
        "mic-low" => msg("low"),
        "mic-is-monitor" => msg("not a microphone"),
        "no-screencast" | "backend-missing" => msg("missing"),
        "portal-no-desktop" => msg("unsure"),
        _ => msg("problem"),
    }
}

fn users(nodes: &mut Vec<Node>, edges: &mut Vec<crate::model::Edge>, row: &str, from: &str, list: &[User]) {
    for u in list {
        let id = format!("call:app:{row}:{}", u.name);
        let mut n = node(id.clone(), "apps", u.name.clone(), String::new(), State::Ok, "", "terminal");
        n.sub(vec![part(
            match row {
                "camera" => msg("films"),
                "mic" => msg("listens"),
                _ => msg("shares the screen"),
            },
            &[],
        )]);
        if let Some(pid) = u.pid {
            n.details.push(("PID".into(), pid.to_string()));
        }
        nodes.push(n);
        edges.push(edge(from, &id, State::Ok, ""));
    }
}

// builds the whole diagram, column by column
#[allow(clippy::too_many_lines)]
fn diagram(c: &Calls, findings: &[Finding]) -> Diagram {
    let mut nodes: Vec<Node> = Vec::new();
    let mut edges = Vec::new();
    // Camera
    for cam in &c.cameras {
        let did = format!("call:driver:{}", cam.path);
        let mut n = node(did.clone(), "driver", cam.driver.clone(), String::new(), State::Ok, "", "cpu");
        n.sub(vec![part(msg("kernel driver"), &[])]);
        nodes.push(n);
        let vid = format!("call:device:{}", cam.path);
        let mut n = node(vid.clone(), "device", cam.name.clone(), String::new(), State::Ok, "", "video");
        let busy = !c.camera_users.is_empty();
        n.sub(vec![part("%1", std::slice::from_ref(&cam.path)), part(if busy { msg("in use") } else { msg("free") }, &[])]);
        nodes.push(n);
        edges.push(edge(&did, &vid, State::Ok, ""));
        let pid = format!("call:path:{}", cam.path);
        let mut n = node(pid.clone(), "path", String::new(), String::new(), State::Ok, "", "branch");
        if let Some((name, state)) = &cam.node {
            n.titled(part(msg("PipeWire"), &[]));
            n.sub(vec![part(if state == "running" { msg("streaming") } else { msg("ready") }, &[])]);
            n.details.push(("Node".into(), name.clone()));
        } else {
            n.titled(part(msg("Direct"), &[]));
            n.sub(vec![part(msg("not in PipeWire"), &[])]);
            n.state = State::Idle;
        }
        nodes.push(n);
        edges.push(edge(&vid, &pid, State::Ok, ""));
        users(&mut nodes, &mut edges, "camera", &pid, &c.camera_users);
    }
    // Microphone
    if let Some(m) = &c.mic {
        let did = "call:driver:mic".to_string();
        let mut n = node(did.clone(), "driver", m.driver.clone(), String::new(), State::Ok, "", "cpu");
        n.sub(vec![part(msg("sound driver"), &[])]);
        nodes.push(n);
        let vid = "call:device:mic".to_string();
        let mut n = node(vid.clone(), "device", m.card.clone(), String::new(), State::Ok, "", "speaker");
        let bus = match m.bus.as_str() {
            "usb" => msg("USB"),
            "pci" | "platform" => msg("built in"),
            "bluetooth" => msg("Bluetooth"),
            _ => "",
        };
        n.sub(vec![part(bus, &[])]);
        nodes.push(n);
        edges.push(edge(&did, &vid, State::Ok, ""));
        let pid = "call:path:mic".to_string();
        // "Scarlett Solo 4th Gen Input 1" next to the card "Scarlett Solo 4th Gen": "Input 1"
        let short = m.title.strip_prefix(&m.card).map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&m.title);
        let mut n = node(pid.clone(), "path", short.to_string(), String::new(), State::Ok, "", "mic");
        let mut sub = vec![part(msg("default"), &[])];
        if let Some(v) = m.volume.filter(|_| !m.muted) {
            sub.push(part("%1 %", &[format!("{v:.0}")]));
        }
        n.sub(sub);
        n.details.push(("Node".into(), m.name.clone()));
        nodes.push(n);
        edges.push(edge(&vid, &pid, State::Ok, ""));
        users(&mut nodes, &mut edges, "mic", &pid, &c.mic_users);
    }
    // Screen sharing
    {
        let did = "call:driver:screen".to_string();
        let (title, state) = match &c.compositor {
            Some((name, _)) => (name.clone(), State::Ok),
            None => (String::new(), State::Idle),
        };
        let mut n = node(did.clone(), "driver", title, String::new(), state, "", "monitor");
        if c.compositor.is_none() {
            n.titled(part(msg("No compositor"), &[]));
        }
        n.sub(vec![part(msg("compositor"), &[])]);
        nodes.push(n);
        let vid = "call:device:screen".to_string();
        let mut n = node(vid.clone(), "device", String::new(), String::new(), State::Ok, "", "screen-share");
        n.titled(part(msg("Screen capture"), &[]));
        match &c.backend {
            Some((b, _, pid)) => {
                n.sub(vec![
                    part("%1", &[format!("portal-{b}")]),
                    part(if pid.is_some() { msg("running") } else { msg("on demand") }, &[]),
                ]);
                n.details.push(("Backend".into(), format!("xdg-desktop-portal-{b}")));
            }
            None => n.sub(vec![part(msg("no backend"), &[])]),
        }
        nodes.push(n);
        edges.push(edge(&did, &vid, State::Ok, ""));
        let pid = "call:path:screen".to_string();
        let mut n = node(pid.clone(), "path", String::new(), String::new(), State::Ok, "", "layers");
        n.titled(part(msg("Portal"), &[]));
        n.sub(vec![part(if c.portal.is_some() { msg("running") } else { msg("on demand") }, &[])]);
        if let Some(d) = &c.portal_desktop {
            n.details.push(("Desktop".into(), d.clone()));
        }
        nodes.push(n);
        edges.push(edge(&vid, &pid, State::Ok, ""));
        users(&mut nodes, &mut edges, "screen", &pid, &c.screen_users);
    }

    for f in findings {
        let Some(nid) = &f.node else { continue };
        if let Some(x) = nodes.iter_mut().find(|x| &x.id == nid)
            && x.state != State::Error
        {
            x.state = f.state;
            x.word = word_of(&f.kind).into();
        }
    }
    let state_of = |i: &str| nodes.iter().find(|x| x.id == i).map_or(State::Idle, |x| x.state);
    for e in &mut edges {
        e.state = match (state_of(&e.from), state_of(&e.to)) {
            (State::Error, _) | (_, State::Error) => State::Error,
            (State::Idle, _) | (_, State::Idle) => State::Idle,
            _ => State::Ok,
        };
    }
    let mut services = Vec::new();
    if let Some(pid) = c.portal {
        services.push(Service {
            name: "xdg-desktop-portal".into(),
            state: State::Ok,
            word: msg("running").into(),
            pid: Some(pid),
            actions: Vec::new(),
        });
    }
    if let Some((b, _, Some(pid))) = &c.backend {
        services.push(Service {
            name: format!("xdg-desktop-portal-{b}"),
            state: State::Ok,
            word: msg("running").into(),
            pid: Some(*pid),
            actions: Vec::new(),
        });
    }
    Diagram {
        domain: "calls".into(),
        columns: COLUMNS.iter().map(|(i, t)| Column { id: (*i).into(), title: (*t).into() }).collect(),
        nodes,
        edges,
        services,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Calls {
        Calls {
            pipewire: true,
            cameras: vec![Camera {
                name: "Webcam".into(),
                path: "/dev/video0".into(),
                driver: "uvcvideo".into(),
                allowed: true,
                node: Some(("v4l2_input.cam".into(), "suspended".into())),
            }],
            mic: Some(Mic {
                name: "alsa_input.mic".into(),
                title: "Internal Microphone".into(),
                card: "Built-in Audio".into(),
                driver: "snd_hda_intel".into(),
                bus: "pci".into(),
                volume: Some(80.0),
                state: "suspended".into(),
                ..Default::default()
            }),
            other_mics: vec![("alsa_input.usb".into(), "USB Mic".into())],
            portal: Some(10),
            backend: Some(("gnome".into(), true, Some(11))),
            portal_desktop: Some("niri".into()),
            desktop: "niri".into(),
            compositor: Some(("niri".into(), 12)),
            ..Default::default()
        }
    }

    fn kinds(c: &Calls) -> Vec<String> {
        diagnose(c).findings.into_iter().map(|f| f.kind).collect()
    }

    #[test]
    fn healthy_has_nothing_to_say() {
        let r = diagnose(&healthy());
        assert!(r.findings.is_empty(), "{:?}", r.findings);
        let mic = r.diagram.nodes.iter().find(|n| n.id == "call:path:mic").unwrap();
        assert_eq!(mic.subtitle, "default · 80 %");
        assert!(mic.actions.is_empty());
    }

    #[test]
    fn a_muted_or_wrong_microphone() {
        let mut c = healthy();
        c.mic.as_mut().unwrap().muted = true;
        let r = diagnose(&c);
        assert_eq!(r.findings[0].text, "Internal Microphone is muted: calls do not hear you.");
        assert_eq!(r.findings[0].action.as_ref().unwrap().verb, "unmute");
        let mut c = healthy();
        c.mic.as_mut().unwrap().volume = Some(10.0);
        assert_eq!(kinds(&c), vec!["mic-low"]);
        let mut c = healthy();
        c.mic.as_mut().unwrap().monitor = true;
        let r = diagnose(&c);
        assert_eq!(r.findings[0].kind, "mic-is-monitor");
        assert_eq!(r.findings[0].action.as_ref().unwrap().args, vec!["alsa_input.usb"]);
        let mut c = healthy();
        c.mic = None;
        assert_eq!(kinds(&c), vec!["no-mic"]);
    }

    #[test]
    fn a_camera_out_of_reach() {
        let mut c = healthy();
        c.cameras[0].allowed = false;
        let r = diagnose(&c);
        assert_eq!(r.findings[0].kind, "camera-denied");
        assert!(r.findings[0].text.contains("usermod -aG video"));
        let mut c = healthy();
        c.cameras.clear();
        assert_eq!(kinds(&c), vec!["no-camera"]);
    }

    #[test]
    fn screen_sharing_backend() {
        let mut c = healthy();
        c.backend = Some(("wlr".into(), false, None));
        let r = diagnose(&c);
        assert_eq!(
            r.findings[0].text,
            "The portal is set to share the screen with wlr, which is not installed: install xdg-desktop-portal-wlr."
        );
        c.backend = None;
        assert_eq!(kinds(&c), vec!["no-screencast"]);
        let mut c = healthy();
        c.portal_desktop = Some(String::new());
        assert_eq!(kinds(&c), vec!["portal-no-desktop"]);
    }

    #[test]
    fn users_hang_off_their_path() {
        let mut c = healthy();
        c.camera_users.push(User { name: "chromium".into(), pid: Some(5) });
        c.screen_users.push(User { name: "chromium".into(), pid: Some(5) });
        let r = diagnose(&c);
        assert!(r.diagram.edges.iter().any(|e| e.from == "call:path:/dev/video0" && e.to == "call:app:camera:chromium"));
        assert!(r.diagram.edges.iter().any(|e| e.from == "call:path:screen" && e.to == "call:app:screen:chromium"));
        let dev = r.diagram.nodes.iter().find(|n| n.id == "call:device:/dev/video0").unwrap();
        assert_eq!(dev.subtitle, "/dev/video0 · in use");
    }

    #[test]
    fn portal_preferences() {
        let conf = "[preferred]\ndefault=gnome;gtk;\norg.freedesktop.impl.portal.FileChooser=gtk;\n";
        assert_eq!(preferred(conf, "org.freedesktop.impl.portal.ScreenCast"), Some("gnome".into()));
        let conf = "[preferred]\ndefault=*\norg.freedesktop.impl.portal.ScreenCast=wlr\n";
        assert_eq!(preferred(conf, "org.freedesktop.impl.portal.ScreenCast"), Some("wlr".into()));
        assert_eq!(preferred("[preferred]\ndefault=*\n", "org.freedesktop.impl.portal.ScreenCast"), None);
    }

    /// `FILI_DOCTOR_CALLS_SAMPLE=FILE`: writes a report with a call going on and a muted microphone, for a picture
    #[test]
    fn sample_for_pictures() {
        let Some(path) = std::env::var_os("FILI_DOCTOR_CALLS_SAMPLE") else { return };
        let mut c = healthy();
        c.mic.as_mut().unwrap().muted = true;
        c.camera_users.push(User { name: "Chromium".into(), pid: Some(5) });
        c.mic_users.push(User { name: "Chromium".into(), pid: Some(5) });
        c.screen_users.push(User { name: "Chromium".into(), pid: Some(5) });
        std::fs::write(path, serde_json::to_string(&diagnose(&c)).unwrap()).unwrap();
    }

    #[test]
    fn every_icon_is_known() {
        for i in ["cpu", "video", "branch", "terminal", "speaker", "mic", "monitor", "screen-share", "layers"] {
            assert!(crate::sound::ICONS.contains(&i), "{i}");
        }
    }
}
