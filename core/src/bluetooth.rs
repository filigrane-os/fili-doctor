//! The Bluetooth as a diagram: Sound (for a headset: its profile, its codec, what plays) → Devices → Controller. A device
//! works when its controller works, so a broken controller is the cause and every device only waits for it.
//!
//! Read without root: `BlueZ` on the system bus (busctl), /sys/class/rfkill, the sound graph (pw-dump) for the headsets,
//! and the log of the sound guard for the Bluetooth sound that broke off (`Failure in Bluetooth audio transport`).
//!
//! `diagnose` is a pure function of `Bt`: the tests build broken states by hand.
use crate::dbus;
use crate::model::{Action, Column, Diagram, Finding, Node, Report, Service, State, part};
use crate::pw::Graph;
use crate::sound::{act, app_title, blocked, edge, finding, msg, node};
use crate::wifi::{Radio, pid_of, radio};

/// How far back the log of the sound guard counts the sound that broke off
const BREAKS_WINDOW: i64 = 3600;
/// After a wake-up, a paired keyboard or mouse that is still disconnected within this long is worth saying
const WAKE_WINDOW: i64 = 1800;
/// ... but not in the first seconds: devices take a moment to come back
const WAKE_GRACE: i64 = 60;
/// Below this charge (%), a device is said to be low
const LOW_BATTERY: i64 = 15;
/// The most paired devices shown (connected ones first)
const MOST_DEVICES: usize = 8;

const COLUMNS: [(&str, &str); 3] = [("sound", msg("Sound")), ("devices", msg("Devices")), ("controller", msg("Controller"))];

const BT_RESTART: &str = msg("Every Bluetooth device disconnects for a moment and joins again.");
const DEVICE_DROPS: &str = msg("The device disconnects for a few seconds.");
const DEVICE_STOPS: &str = msg("The device stays disconnected until it is connected again.");
const ALL_STOP: &str = msg("Every Bluetooth device disconnects.");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controller {
    pub name: String,
    pub address: String,
    pub powered: bool,
    pub discovering: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    /// AA:BB:CC:DD:EE:FF
    pub address: String,
    pub name: String,
    /// The freedesktop icon `BlueZ` gives: audio-headset, input-keyboard, input-mouse…
    pub icon: String,
    pub paired: bool,
    pub connected: bool,
    pub battery: Option<i64>,
    /// Connects by itself, without asking
    pub trusted: bool,
    /// The services it offers (Bluetooth UUIDs)
    pub uuids: Vec<String>,
}

/// A Bluetooth sound card of `PipeWire`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audio {
    pub address: String,
    pub card: u32,
    /// The profile in use (its description) and its name (a2dp-sink, headset-head-unit, off)
    pub profile: String,
    pub profile_name: String,
    pub codec: String,
    /// The applications that play to it
    pub playing: Vec<String>,
    /// The other profiles: (index, description, available)
    pub others: Vec<(i64, String, bool)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bt {
    pub bluetoothd: bool,
    pub pid: Option<u32>,
    pub radio: Option<Radio>,
    pub controller: Option<Controller>,
    pub devices: Vec<Device>,
    /// None: the sound graph could not be read (then nothing is said about the sound of a device)
    pub audio: Option<Vec<Audio>>,
    /// When the Bluetooth sound broke off, by device address
    pub breaks: Vec<(String, i64)>,
    /// When the computer last woke up from sleep (Sismographe's events)
    pub wake: Option<i64>,
    pub now: i64,
}

pub fn check() -> Report {
    diagnose(&Bt::read())
}

/// The report, and the names of the devices by address (for the moments of `history::recent_bluetooth`)
pub fn check_named() -> (Report, Vec<(String, String)>) {
    let b = Bt::read();
    let names = b.devices.iter().map(|d| (d.address.clone(), name_of(d))).collect();
    (diagnose(&b), names)
}

impl Bt {
    pub fn read() -> Bt {
        let now = crate::stack::now();
        let mut b = Bt { now, pid: pid_of("bluetoothd"), radio: radio("bluetooth"), ..Default::default() };
        if let Some(o) = dbus::objects("org.bluez") {
            b.bluetoothd = true;
            if let Some((_, p)) = dbus::with(&o, "org.bluez.Adapter1").into_iter().next() {
                b.controller = Some(Controller {
                    name: dbus::text(p, "Alias"),
                    address: dbus::text(p, "Address"),
                    powered: dbus::flag(p, "Powered"),
                    discovering: dbus::flag(p, "Discovering"),
                });
            }
            for (path, p) in dbus::with(&o, "org.bluez.Device1") {
                let battery = o.get(path).and_then(|i| i.get("org.bluez.Battery1")).and_then(|p| dbus::number(p, "Percentage"));
                b.devices.push(Device {
                    address: dbus::text(p, "Address"),
                    name: dbus::text(p, "Alias"),
                    icon: dbus::text(p, "Icon"),
                    paired: dbus::flag(p, "Paired"),
                    connected: dbus::flag(p, "Connected"),
                    battery,
                    trusted: dbus::flag(p, "Trusted"),
                    uuids: p
                        .get("UUIDs")
                        .and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|u| u.as_str().map(String::from)).collect())
                        .unwrap_or_default(),
                });
            }
        }
        b.audio = Graph::read().ok().map(|g| audio_of(&g));
        let log = crate::stack::state_dir().join("filigrane/logs/audio-guard.log");
        b.breaks = breaks(&crate::stack::read_log(&log, now));
        b.wake = crate::history::last_wake(now);
        b
    }
}

/// The Bluetooth sound cards of the sound graph
pub fn audio_of(g: &Graph) -> Vec<Audio> {
    let mut out = Vec::new();
    for d in g.devices.iter().filter(|d| d.api == "bluez5") {
        let address = d.prop("api.bluez5.address").to_string();
        let sinks: Vec<_> = g.nodes.iter().filter(|n| n.device_id() == Some(d.id) && n.is_sink()).collect();
        let codec = sinks.iter().map(|s| s.prop("api.bluez5.codec")).find(|c| !c.is_empty()).unwrap_or("").to_string();
        let mut playing: Vec<String> = g
            .nodes
            .iter()
            .filter(|n| n.is_output_stream() && g.targets(n.id).iter().any(|t| sinks.iter().any(|s| s.id == *t)))
            .map(app_title)
            .collect();
        playing.sort();
        playing.dedup();
        let current = d.profile.as_ref().map(|p| p.index);
        let others = d
            .profiles
            .iter()
            .filter(|p| Some(p.index) != current && p.name != "off" && p.sinks + p.sources > 0)
            .map(|p| {
                (p.index, if p.description.is_empty() { p.name.clone() } else { p.description.clone() }, p.available != "no")
            })
            .collect();
        out.push(Audio {
            address,
            card: d.id,
            profile: d
                .profile
                .as_ref()
                .map(|p| if p.description.is_empty() { p.name.clone() } else { p.description.clone() })
                .unwrap_or_default(),
            profile_name: d.profile.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
            codec,
            playing,
            others,
        });
    }
    out
}

/// "Failure in Bluetooth audio transport /`org/bluez/hci0/dev_00_1A_7D_DA_71_13/sep1/fd0"`: (00:1A:7D:DA:71:13, time)
pub fn breaks(lines: &[crate::stack::LogLine]) -> Vec<(String, i64)> {
    lines
        .iter()
        .filter(|l| l.text.contains("Failure in Bluetooth audio transport"))
        .filter_map(|l| {
            let i = l.text.find("/dev_")? + 5;
            let addr: String = l.text[i..].chars().take(17).collect();
            (addr.len() == 17).then(|| (addr.replace('_', ":"), l.time.unwrap_or(0)))
        })
        .collect()
}

fn id(c: &str) -> String {
    format!("bt:{c}")
}
fn dev_id(d: &Device) -> String {
    id(&format!("dev:{}", d.address))
}
fn sound_id(d: &Device) -> String {
    id(&format!("sound:{}", d.address))
}

fn is_audio(d: &Device) -> bool {
    d.icon.starts_with("audio")
}

fn icon_of(d: &Device) -> &'static str {
    match d.icon.as_str() {
        "input-keyboard" => "keyboard",
        "input-mouse" => "mouse",
        "input-tablet" => "pointer",
        i if i.starts_with("audio-headphones") || i.starts_with("audio-headset") => "headphones",
        i if i.starts_with("audio") => "speaker",
        _ => "bluetooth",
    }
}

/// What the device is, in a word
fn kind_of(d: &Device) -> &'static str {
    match d.icon.as_str() {
        "input-keyboard" => msg("keyboard"),
        "input-mouse" => msg("mouse"),
        "input-tablet" => msg("trackpad"),
        "input-gaming" => msg("game controller"),
        i if i.starts_with("audio-headphones") || i.starts_with("audio-headset") => msg("headphones"),
        i if i.starts_with("audio") => msg("speaker"),
        i if i.starts_with("phone") => msg("phone"),
        i if i.starts_with("computer") => msg("computer"),
        _ => "",
    }
}

/// The services of a device that matter, by their usual names: A2DP (music), HFP (calls), AVRCP (play/pause)…
pub fn profiles(uuids: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for u in uuids {
        let short = u.get(4..8).unwrap_or("").to_ascii_lowercase();
        let p = match short.as_str() {
            "110a" | "110b" | "110d" => "A2DP",
            "111e" | "111f" => "HFP",
            "1108" | "1112" => "HSP",
            "110c" | "110e" | "110f" => "AVRCP",
            "1124" | "1812" => "HID",
            "180f" => "Battery",
            "184e" | "184f" | "1850" | "1853" => "LE Audio",
            _ => continue,
        };
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn name_of(d: &Device) -> String {
    if d.name.is_empty() { d.address.clone() } else { d.name.clone() }
}

/// The devices shown: the connected ones, then the paired ones, by name
fn shown(b: &Bt) -> Vec<&Device> {
    let mut v: Vec<&Device> = b.devices.iter().filter(|d| d.connected || d.paired).collect();
    v.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    v.truncate(MOST_DEVICES);
    v
}

fn restart_bluetoothd() -> Action {
    let mut a = act("restart-bluetoothd", &[], msg("Restart bluetoothd"), &[], BT_RESTART);
    a.root = true;
    a.command = "sudo sv restart bluetoothd".into();
    a
}

fn reconnect(d: &Device) -> Action {
    act("bt-reconnect", std::slice::from_ref(&d.address), msg("Reconnect %1"), &[name_of(d)], DEVICE_DROPS)
}

fn connect(d: &Device) -> Action {
    act("bt-connect", std::slice::from_ref(&d.address), msg("Connect %1"), &[name_of(d)], "")
}

pub fn diagnose(b: &Bt) -> Report {
    let mut findings = findings(b);
    findings.sort_by_key(|f| i32::from(f.state != State::Error));
    let mut d = diagram(b, &findings);
    offer(b, &mut d, &findings);
    Report { diagram: d, inputs: None, findings }
}

// one block per finding, in the order they are reported
#[allow(clippy::too_many_lines)]
fn findings(b: &Bt) -> Vec<Finding> {
    let mut out = Vec::new();
    let ctl = Some(id("controller"));
    if !b.bluetoothd {
        out.push(finding(
            "bluetoothd-stopped",
            "bluetoothd-stopped",
            State::Error,
            ctl,
            msg("bluetoothd, the program that runs the Bluetooth, is not running: no device can connect."),
            &[],
            Some(restart_bluetoothd()),
        ));
        return out;
    }
    if let Some(r) = &b.radio {
        if r.hard {
            out.push(finding(
                "bt-radio-switch",
                "bt-radio-switch",
                State::Error,
                ctl,
                msg("The Bluetooth radio is off by a switch or a key of the computer: turn it back on there."),
                &[],
                None,
            ));
            return out;
        }
        if r.soft {
            let a = act("unblock-bluetooth", &[], msg("Turn the Bluetooth radio on"), &[], "");
            let a = if r.writable {
                a
            } else {
                blocked(
                    a,
                    msg("Only an administrator can lift the block: run %1 in a terminal."),
                    &["sudo rfkill unblock bluetooth".into()],
                )
            };
            out.push(finding(
                "bt-radio-blocked",
                "bt-radio-blocked",
                State::Error,
                ctl,
                msg("The Bluetooth radio is blocked (airplane mode or rfkill): no device can connect."),
                &[],
                Some(a),
            ));
            return out;
        }
    }
    let Some(c) = &b.controller else {
        out.push(finding(
            "no-controller",
            "no-controller",
            State::Error,
            ctl,
            msg("bluetoothd sees no Bluetooth controller: its driver or its firmware may not be loaded."),
            &[],
            None,
        ));
        return out;
    };
    if !c.powered {
        out.push(finding(
            "bt-off",
            "bt-off",
            State::Error,
            ctl,
            msg("The Bluetooth is turned off."),
            &[],
            Some(act("bt-power", &["on".into()], msg("Turn the Bluetooth on"), &[], "")),
        ));
        return out;
    }
    // A keyboard or a mouse that does not come back after the computer woke up
    if let Some(w) = b.wake.filter(|w| (WAKE_GRACE..WAKE_WINDOW).contains(&(b.now - w))) {
        for d in b.devices.iter().filter(|d| d.paired && d.trusted && !d.connected && d.icon.starts_with("input")) {
            out.push(finding(
                &format!("bt-input-lost:{}", d.address),
                "bt-input-lost",
                State::Warning,
                Some(dev_id(d)),
                msg("%1 did not come back after the computer woke up (%2 ago): move it or reconnect it."),
                &[name_of(d), crate::history::duration(b.now - w)],
                Some(connect(d)),
            ));
        }
    }
    for d in b.devices.iter().filter(|d| d.connected) {
        let name = name_of(d);
        if is_audio(d)
            && let Some(audio) = &b.audio
            && !audio.iter().any(|a| a.address.eq_ignore_ascii_case(&d.address))
        {
            out.push(finding(
                &format!("bt-no-sound:{}", d.address),
                "bt-no-sound",
                State::Error,
                Some(dev_id(d)),
                msg("%1 is connected but the sound does not see it: nothing can play through it."),
                std::slice::from_ref(&name),
                Some(reconnect(d)),
            ));
            continue;
        }
        let n = b.breaks.iter().filter(|(a, t)| a.eq_ignore_ascii_case(&d.address) && b.now - t < BREAKS_WINDOW).count();
        if n > 0 {
            out.push(finding(
                &format!("bt-sound-breaks:{}", d.address),
                "bt-sound-breaks",
                State::Warning,
                Some(dev_id(d)),
                msg("The sound to %1 broke off in the last hour (%2 times): the connection is unsteady."),
                &[name.clone(), n.to_string()],
                Some(reconnect(d)),
            ));
        }
        if let Some(p) = d.battery.filter(|p| *p < LOW_BATTERY) {
            out.push(finding(
                &format!("bt-battery:{}", d.address),
                "bt-battery",
                State::Warning,
                Some(dev_id(d)),
                msg("The battery of %1 is low (%2%): charge it soon."),
                &[name.clone(), p.to_string()],
                None,
            ));
        }
    }
    out
}

fn word_of(kind: &str) -> &'static str {
    match kind {
        "bluetoothd-stopped" => msg("stopped"),
        "bt-radio-switch" | "bt-radio-blocked" => msg("blocked"),
        "no-controller" => msg("missing"),
        "bt-off" => msg("off"),
        "bt-no-sound" => msg("no sound"),
        "bt-sound-breaks" => msg("unsteady"),
        "bt-battery" => msg("battery low"),
        "bt-input-lost" => msg("not back"),
        _ => "",
    }
}

// builds the whole diagram, column by column
#[allow(clippy::too_many_lines)]
fn diagram(b: &Bt, findings: &[Finding]) -> Diagram {
    let mut nodes: Vec<Node> = Vec::new();
    let mut edges = Vec::new();

    // The controller
    let (title, sub, state) = match &b.controller {
        Some(c) => (
            // BlueZ names the controller after itself ("BlueZ 5.88") until the user names it
            if c.name.is_empty() || c.name.starts_with("BlueZ") {
                msg("Bluetooth controller").to_string()
            } else {
                c.name.clone()
            },
            if c.powered { c.address.clone() } else { msg("off").to_string() },
            if c.powered { State::Ok } else { State::Idle },
        ),
        None => (msg("No controller").to_string(), String::new(), State::Idle),
    };
    let paired = b.devices.iter().filter(|d| d.paired || d.connected).count();
    let mut ctl = node(id("controller"), "controller", title, sub, state, "", "bluetooth");
    if state == State::Ok && paired > 0 {
        let on = b.devices.iter().filter(|d| d.connected).count();
        ctl.sub(vec![part(msg("%1 of %2 connected"), &[on.to_string(), paired.to_string()])]);
    }
    if let Some(c) = &b.controller {
        ctl.details = vec![
            ("Address".into(), c.address.clone()),
            ("Powered".into(), if c.powered { "yes" } else { "no" }.into()),
            ("Discovering".into(), if c.discovering { "yes" } else { "no" }.into()),
        ];
    }
    if let Some(r) = &b.radio {
        ctl.details.push((
            "rfkill".into(),
            if r.hard {
                "hard"
            } else if r.soft {
                "soft"
            } else {
                "unblocked"
            }
            .into(),
        ));
    }
    nodes.push(ctl);

    // The devices, and the sound of the headsets
    let ready = b.controller.as_ref().is_some_and(|c| c.powered) && b.bluetoothd;
    for d in shown(b) {
        let mut sub = Vec::new();
        if !d.connected {
            sub.push(part(msg("not connected"), &[]));
        } else if !kind_of(d).is_empty() {
            sub.push(part(kind_of(d), &[]));
        }
        if let Some(p) = d.battery {
            sub.push(part("%1%", &[p.to_string()]));
        }
        let state = if d.connected && ready { State::Ok } else { State::Idle };
        let mut n = node(dev_id(d), "devices", name_of(d), String::new(), state, "", icon_of(d));
        n.sub(sub);
        n.details = vec![
            ("Address".into(), d.address.clone()),
            ("Kind".into(), d.icon.clone()),
            ("Paired".into(), if d.paired { "yes" } else { "no" }.into()),
            ("Connected".into(), if d.connected { "yes" } else { "no" }.into()),
            ("Trusted".into(), if d.trusted { "yes" } else { "no" }.into()),
            ("Profiles".into(), profiles(&d.uuids).join(", ")),
        ];
        if let Some(p) = d.battery {
            n.details.push(("Battery".into(), format!("{p}%")));
        }
        n.details.retain(|(_, v)| !v.is_empty());
        nodes.push(n);
        edges.push(edge(&dev_id(d), &id("controller"), state, ""));

        let audio = b.audio.as_ref().and_then(|v| v.iter().find(|a| a.address.eq_ignore_ascii_case(&d.address)));
        if let (true, Some(a)) = (d.connected, audio) {
            let mut sub = Vec::new();
            if !a.codec.is_empty() {
                sub.push(part("%1", &[a.codec.to_uppercase()]));
            }
            match a.playing.len() {
                0 => {}
                1 => sub.push(part("%1", std::slice::from_ref(&a.playing[0]))),
                k => sub.push(part(msg("%1 playing"), &[k.to_string()])),
            }
            let call = a.profile_name.starts_with("headset") || a.profile_name.contains("hfp") || a.profile_name.contains("hsp");
            let mut s = node(
                sound_id(d),
                "sound",
                if a.profile.is_empty() { msg("Sound").to_string() } else { a.profile.clone() },
                String::new(),
                if a.profile_name == "off" { State::Idle } else { State::Ok },
                if call { msg("call mode") } else { "" },
                "speaker",
            );
            s.sub(sub);
            s.details = vec![("Profile".into(), a.profile_name.clone()), ("Codec".into(), a.codec.clone())];
            if !a.playing.is_empty() {
                s.details.push(("Playing".into(), a.playing.join(", ")));
            }
            s.details.retain(|(_, v)| !v.is_empty());
            nodes.push(s);
            edges.push(edge(&sound_id(d), &dev_id(d), State::Ok, ""));
        } else if !d.connected && is_audio(d) {
            // Its sound is there, waiting: the column says what the headset will do once connected
            let mut s = node(
                sound_id(d),
                "sound",
                msg("Sound").to_string(),
                msg("plays when connected").to_string(),
                State::Idle,
                "",
                "speaker",
            );
            s.details = vec![("Profiles".into(), profiles(&d.uuids).join(", "))];
            s.details.retain(|(_, v)| !v.is_empty());
            nodes.push(s);
            edges.push(edge(&sound_id(d), &dev_id(d), State::Idle, ""));
        }
    }

    // A finding marks its box; a broken controller leaves every device waiting
    for f in findings {
        let Some(nid) = &f.node else { continue };
        if let Some(x) = nodes.iter_mut().find(|x| &x.id == nid)
            && x.state != State::Error
        {
            x.state = f.state;
            x.word = word_of(&f.kind).into();
        }
    }
    if findings.iter().any(|f| f.state == State::Error && f.node.as_deref() == Some(id("controller").as_str())) {
        for x in nodes.iter_mut().filter(|x| x.column != "controller") {
            x.state = State::Idle;
            x.word = msg("waiting").into();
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

    let services = vec![Service {
        name: "bluetoothd".into(),
        state: if b.bluetoothd { State::Ok } else { State::Error },
        word: if b.bluetoothd { msg("running") } else { msg("stopped") }.into(),
        pid: b.pid,
        actions: vec![restart_bluetoothd()],
    }];
    nodes.sort_by_key(|x| COLUMNS.iter().position(|(c, _)| *c == x.column).unwrap_or(9));
    Diagram {
        domain: "bluetooth".into(),
        columns: COLUMNS.iter().map(|(i, t)| Column { id: (*i).into(), title: (*t).into() }).collect(),
        nodes,
        edges,
        services,
    }
}

/// What each box can do: the repairs of its findings, then what it offers
fn offer(b: &Bt, d: &mut Diagram, findings: &[Finding]) {
    let ready = b.bluetoothd && b.controller.as_ref().is_some_and(|c| c.powered);
    for x in &mut d.nodes {
        let mut out: Vec<Action> =
            findings.iter().filter(|f| f.node.as_ref() == Some(&x.id)).filter_map(|f| f.action.clone()).collect();
        let mut add = |a: Action| {
            if !out.iter().any(|o| o.verb == a.verb && o.args == a.args) {
                out.push(a);
            }
        };
        if x.column == "controller" {
            if b.controller.as_ref().is_some_and(|c| c.powered) {
                add(act("bt-power", &["off".into()], msg("Turn the Bluetooth off"), &[], ALL_STOP));
            }
            add(restart_bluetoothd());
        } else if let Some(dev) = shown(b).into_iter().find(|dv| dev_id(dv) == x.id) {
            if dev.connected {
                add(reconnect(dev));
                add(act(
                    "bt-disconnect",
                    std::slice::from_ref(&dev.address),
                    msg("Disconnect %1"),
                    &[name_of(dev)],
                    DEVICE_STOPS,
                ));
            } else {
                let a = connect(dev);
                add(if ready { a } else { blocked(a, msg("The Bluetooth must be on first."), &[]) });
            }
        } else if let Some(dev) = shown(b).into_iter().find(|dv| sound_id(dv) == x.id) {
            let audio = b.audio.as_ref().and_then(|v| v.iter().find(|a| a.address.eq_ignore_ascii_case(&dev.address)));
            for (index, name, available) in audio.map(|a| a.others.clone()).unwrap_or_default() {
                let card = audio.map_or(0, |a| a.card);
                let a = act(
                    "set-profile",
                    &[card.to_string(), index.to_string()],
                    msg("Use %1"),
                    std::slice::from_ref(&name),
                    msg("Sound through this card stops for a moment."),
                );
                add(if available {
                    a
                } else {
                    blocked(a, msg("Nothing is plugged in for %1: plug in the screen or the device first."), &[name])
                });
            }
        }
        x.actions = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stack::LogLine;

    fn headset(connected: bool) -> Device {
        Device {
            address: "00:1A:7D:DA:71:13".into(),
            name: "WH-1000XM4".into(),
            icon: "audio-headset".into(),
            paired: true,
            connected,
            battery: None,
            trusted: true,
            uuids: vec!["0000110b-0000-1000-8000-00805f9b34fb".into(), "0000111e-0000-1000-8000-00805f9b34fb".into()],
        }
    }

    fn healthy() -> Bt {
        Bt {
            bluetoothd: true,
            pid: Some(930),
            radio: Some(Radio::default()),
            controller: Some(Controller {
                name: "BlueZ".into(),
                address: "00:11:22:33:44:55".into(),
                powered: true,
                discovering: false,
            }),
            devices: vec![
                headset(true),
                Device {
                    address: "AA:AA:AA:AA:AA:01".into(),
                    name: "Magic Keyboard".into(),
                    icon: "input-keyboard".into(),
                    paired: true,
                    connected: true,
                    battery: Some(80),
                    ..Default::default()
                },
            ],
            audio: Some(vec![Audio {
                address: "00:1A:7D:DA:71:13".into(),
                card: 70,
                profile: "High Fidelity Playback (A2DP Sink)".into(),
                profile_name: "a2dp-sink".into(),
                codec: "ldac".into(),
                playing: vec!["Firefox".into()],
                others: vec![(2, "Headset Head Unit (HSP/HFP)".into(), true)],
            }]),
            breaks: Vec::new(),
            wake: None,
            now: 10_000,
        }
    }

    #[test]
    fn healthy_has_no_finding_and_draws_the_chain() {
        let r = diagnose(&healthy());
        assert!(r.findings.is_empty(), "{:?}", r.findings);
        let ids: Vec<&str> = r.diagram.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids[0], "bt:sound:00:1A:7D:DA:71:13");
        assert!(ids.contains(&"bt:controller"));
        assert!(r.diagram.nodes.iter().all(|n| n.state == State::Ok));
        let s = r.diagram.nodes.iter().find(|n| n.column == "sound").unwrap();
        assert_eq!(s.subtitle, "LDAC · Firefox");
        assert!(s.actions.iter().any(|a| a.verb == "set-profile" && a.args == ["70", "2"]));
    }

    #[test]
    fn stopped_daemon_is_the_only_cause() {
        let mut b = healthy();
        b.bluetoothd = false;
        let r = diagnose(&b);
        assert_eq!(r.findings.len(), 1);
        let a = r.findings[0].action.as_ref().unwrap();
        assert!(a.root);
        assert_eq!(a.command, "sudo sv restart bluetoothd");
        assert!(r.diagram.nodes.iter().filter(|n| n.column != "controller").all(|n| n.state == State::Idle));
    }

    #[test]
    fn blocked_radio_says_how_to_unblock() {
        let mut b = healthy();
        b.radio = Some(Radio { soft: true, hard: false, writable: false });
        let r = diagnose(&b);
        assert_eq!(r.findings[0].kind, "bt-radio-blocked");
        assert!(r.findings[0].action.as_ref().unwrap().blocked.contains("sudo rfkill unblock bluetooth"));
    }

    #[test]
    fn powered_off_offers_power_on() {
        let mut b = healthy();
        b.controller.as_mut().unwrap().powered = false;
        let r = diagnose(&b);
        assert_eq!(r.findings[0].kind, "bt-off");
        assert_eq!(r.findings[0].action.as_ref().unwrap().args, ["on"]);
    }

    #[test]
    fn headset_the_sound_does_not_see() {
        let mut b = healthy();
        b.audio = Some(Vec::new());
        let r = diagnose(&b);
        assert_eq!(r.findings[0].kind, "bt-no-sound");
        assert_eq!(r.findings[0].action.as_ref().unwrap().verb, "bt-reconnect");
        // Without a sound graph, nothing is said
        b.audio = None;
        assert!(diagnose(&b).findings.is_empty());
    }

    #[test]
    fn an_input_device_that_does_not_come_back_after_a_wake_up_is_a_warning() {
        let mut b = healthy();
        b.devices.push(Device {
            address: "F3:1C:BE:85:F9:F7".into(),
            name: "MX Master".into(),
            icon: "input-mouse".into(),
            paired: true,
            trusted: true,
            ..Default::default()
        });
        // Woke up 5 minutes ago
        b.wake = Some(b.now - 300);
        let r = diagnose(&b);
        assert_eq!(r.findings.len(), 1, "{:?}", r.findings);
        assert_eq!(r.findings[0].kind, "bt-input-lost");
        // Just woke up (it is still on its way), long ago, or never slept: nothing to say
        for w in [Some(b.now - 10), Some(b.now - 7200), None] {
            b.wake = w;
            assert!(diagnose(&b).findings.is_empty(), "{w:?}");
        }
        // A headset that is off is not a keyboard or a mouse
        b.wake = Some(b.now - 300);
        b.devices.last_mut().unwrap().icon = "audio-headset".into();
        assert!(diagnose(&b).findings.is_empty());
    }

    #[test]
    fn recent_breaks_count_and_old_ones_do_not() {
        let mut b = healthy();
        b.breaks =
            vec![("00:1A:7D:DA:71:13".into(), 9_000), ("00:1A:7D:DA:71:13".into(), 9_500), ("00:1A:7D:DA:71:13".into(), 1_000)];
        let r = diagnose(&b);
        assert_eq!(r.findings[0].kind, "bt-sound-breaks");
        assert_eq!(r.findings[0].args[1], "2");
    }

    #[test]
    fn low_battery_and_disconnected_device() {
        let mut b = healthy();
        b.devices[1].battery = Some(9);
        b.devices[0].connected = false;
        let r = diagnose(&b);
        assert_eq!(r.findings.len(), 1);
        assert_eq!(r.findings[0].kind, "bt-battery");
        let dev = r.diagram.nodes.iter().find(|n| n.id == "bt:dev:00:1A:7D:DA:71:13").unwrap();
        assert_eq!(dev.state, State::Idle);
        assert!(dev.actions.iter().any(|a| a.verb == "bt-connect"));
        let s = r.diagram.nodes.iter().find(|n| n.column == "sound").unwrap();
        assert_eq!((s.state, s.subtitle.as_str()), (State::Idle, "plays when connected"));
        assert_eq!(profiles(&b.devices[0].uuids), ["A2DP", "HFP"]);
    }

    #[test]
    fn breaks_read_from_the_guard_log() {
        let lines = vec![
            LogLine {
                time: Some(5),
                text: "E 09:14:01.372217 spa.bluez5 bluez5-dbus.c:3368:spa_bt_transport_set_state: Failure in Bluetooth audio transport /org/bluez/hci0/dev_00_1A_7D_DA_71_13/sep1/fd0".into(),
            },
            LogLine { time: Some(6), text: "something else".into() },
        ];
        assert_eq!(breaks(&lines), vec![("00:1A:7D:DA:71:13".to_string(), 5)]);
    }
}
