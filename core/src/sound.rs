//! The sound diagram and its findings, from a graph (pw.rs) and the stack around it (stack.rs). A pure function: the tests
//! feed it recorded graphs, the broken ones of real days first.
//!
//! Outputs, left to right: Applications → Routing → Effects → Outputs → Cards → Devices. Microphones are a second, smaller
//! diagram: Applications → Inputs → Cards → Devices.
//!
//! Every sentence a user reads goes through `msg("…")` (English, %1 %2 for the arguments): scripts/check-i18n.py collects
//! them for the translation catalogs of the window.
use crate::model::{Action, Column, Diagram, Edge, Finding, Node, Report, State, fill};
use crate::pw::{Graph, PwDevice, PwNode};
use crate::stack::{Stack, matches};
use std::collections::BTreeSet;
use std::{env, fs};

/// A sentence for the user, in English (the window translates it)
pub const fn msg(s: &'static str) -> &'static str {
    s
}

/// How long an error of the log stays a finding
const RECENT: i64 = 10 * 60;

const RESTART_INTERRUPTS: &str = msg("All sound stops for about 2 seconds.");

pub struct Sound<'a> {
    g: &'a Graph,
    s: &'a Stack,
    /// The effect sinks and the stream that carries their sound out (same node.link-group)
    effects: Vec<(&'a PwNode, Option<&'a PwNode>)>,
}

/// A fresh check of the live system. With `PipeWire` itself down the report says so (an empty graph); an error only when
/// pw-dump fails while `PipeWire` runs.
pub fn check() -> Result<Report, String> {
    check_named().map(|(r, _)| r)
}

/// The check, and the names of the cards for the moments of `history` (`history::names`)
pub fn check_named() -> Result<(Report, Vec<(String, String)>), String> {
    let s = Stack::read();
    match Graph::read() {
        Ok(g) => Ok((diagnose(&g, &s), crate::history::names(&g))),
        Err(_) if s.component("pipewire").is_some_and(|c| c.procs.is_empty()) => {
            Ok((diagnose(&Graph::default(), &s), Vec::new()))
        }
        Err(e) => Err(e),
    }
}

pub fn diagnose(g: &Graph, s: &Stack) -> Report {
    let sound = Sound::new(g, s);
    let mut findings = sound.findings();
    findings.sort_by_key(|f| i32::from(f.state != State::Error));
    let mut diagrams = vec![sound.outputs(&findings), sound.inputs()];
    for d in &mut diagrams {
        mark(d, &findings);
        sound.offer(d, &findings);
    }
    let inputs = diagrams.pop();
    Report { diagram: diagrams.remove(0), inputs, findings }
}

// A node that a finding is about takes the finding's state, unless it is already worse
fn mark(d: &mut Diagram, findings: &[Finding]) {
    for f in findings {
        if let Some(n) = d.nodes.iter_mut().find(|n| Some(&n.id) == f.node.as_ref())
            && n.state != State::Error
        {
            n.state = f.state;
            if n.word.is_empty() || f.state == State::Error {
                n.word = word_of(&f.kind).to_string();
            }
        }
    }
}

fn word_of(kind: &str) -> &'static str {
    match kind {
        "default-virtual" => msg("goes nowhere"),
        "default-silent" => msg("muted"),
        "effects-missing" => msg("no effects"),
        "link-nothing" => msg("no destination"),
        "card-busy" => msg("busy"),
        "card-off" => msg("off"),
        "bluetooth-call-mode" => msg("call quality"),
        "remembered-gone" | "remembered-virtual" => msg("remembered"),
        _ => msg("problem"),
    }
}

fn nid(n: &PwNode) -> String {
    format!("node:{}", n.id)
}

fn card_id(d: &PwDevice) -> String {
    format!("card:{}", d.id)
}

/// Every icon a card can have: names of `FiliIcon` in the fili-ui kit (the window checks they exist there)
pub const ICONS: &[&str] = &[
    "grid",
    "branch",
    "sliders-horizontal",
    "speaker",
    "headphones",
    "monitor",
    "bluetooth",
    "cpu",
    "mic",
    "square-dashed",
    "circle-off",
    // Wi-Fi (wifi.rs) and Bluetooth (bluetooth.rs)
    "wifi",
    "globe",
    "router",
    "network",
    "keyboard",
    "mouse",
    "pointer",
    "search",
    // Power and heat (power.rs)
    "plug",
    "battery",
    "gauge",
    "terminal",
    "thermometer",
    "hard-drive",
    "fan",
    // Printing (printing.rs)
    "file-text",
    "list",
    "layers",
    "printer",
    // Calls (calls.rs)
    "video",
    "screen-share",
];

pub(crate) fn node(id: String, column: &str, title: String, subtitle: String, state: State, word: &str, icon: &str) -> Node {
    debug_assert!(ICONS.contains(&icon), "icon {icon:?} missing from sound::ICONS (every domain)");
    Node {
        id,
        column: column.into(),
        title,
        subtitle,
        sub_parts: Vec::new(),
        title_part: None,
        state,
        word: word.into(),
        icon: icon.into(),
        details: Vec::new(),
        actions: Vec::new(),
    }
}

pub(crate) fn edge(from: &str, to: &str, state: State, word: &str) -> Edge {
    Edge { from: from.into(), to: to.into(), state, word: word.into() }
}

fn details(n: &PwNode) -> Vec<(String, String)> {
    let mut out = vec![("PipeWire id".to_string(), n.id.to_string()), ("node.name".into(), n.name.clone())];
    for k in ["media.class", "factory.name", "target.object", "node.link-group", "device.id", "object.path", "api.alsa.path"] {
        if !n.prop(k).is_empty() {
            out.push((k.into(), n.prop(k).into()));
        }
    }
    out.push(("state".into(), n.state.clone()));
    if !n.volumes.is_empty() {
        let v: Vec<String> = n.volumes.iter().map(|v| format!("{:.0} %", v.cbrt() * 100.0)).collect();
        out.push(("volume".into(), v.join(" / ")));
    }
    if n.mute {
        out.push(("mute".into(), "true".into()));
    }
    out
}

fn device_details(d: &PwDevice) -> Vec<(String, String)> {
    let mut out = vec![
        ("PipeWire id".to_string(), d.id.to_string()),
        ("device.name".into(), d.name.clone()),
        ("device.api".into(), d.api.clone()),
    ];
    if let Some(p) = &d.profile {
        out.push(("profile".into(), format!("{} ({})", p.name, p.index)));
    }
    for k in ["api.alsa.card.name", "api.bluez5.address", "api.bluez5.codec", "device.bus"] {
        if !d.prop(k).is_empty() {
            out.push((k.into(), d.prop(k).into()));
        }
    }
    out
}

/// The name an application is known by: the display name of its launcher when there is one ("fili-music" → "Baladeur")
pub fn app_title(n: &PwNode) -> String {
    let raw = [n.prop("application.name"), &n.description, &n.name].into_iter().find(|s| !s.is_empty()).unwrap_or("").to_string();
    // "PipeWire ALSA [fili-music]", "ALSA Playback [fili-music]": the program is in the brackets
    let program = raw.rsplit_once('[').and_then(|(_, r)| r.strip_suffix(']')).map(str::to_string);
    let key = program.clone().unwrap_or_else(|| n.prop("application.process.binary").to_string());
    launcher_name(&key).or(program).unwrap_or(raw)
}

fn launcher_name(program: &str) -> Option<String> {
    if program.is_empty() || program.contains('/') {
        return None;
    }
    let home = env::var("HOME").unwrap_or_default();
    let data = env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let dirs = std::iter::once(format!("{home}/.local/share")).chain(data.split(':').map(String::from));
    for d in dirs {
        if let Ok(text) = fs::read_to_string(format!("{d}/applications/{program}.desktop")) {
            return text.lines().find_map(|l| l.strip_prefix("Name=")).map(str::to_string);
        }
    }
    None
}

impl<'a> Sound<'a> {
    pub fn new(g: &'a Graph, s: &'a Stack) -> Self {
        let effects = g
            .nodes
            .iter()
            .filter(|n| n.is_sink() && !n.prop("node.link-group").is_empty())
            .map(|n| {
                let out = g.nodes.iter().find(|o| o.is_output_stream() && o.prop("node.link-group") == n.prop("node.link-group"));
                (n, out)
            })
            .filter(|(n, out)| out.is_some() || n.name.starts_with("audio_effect."))
            .collect();
        Sound { g, s, effects }
    }

    fn is_effect(&self, n: &PwNode) -> bool {
        self.effects.iter().any(|(e, _)| e.id == n.id)
    }

    fn is_effect_output(&self, n: &PwNode) -> bool {
        self.effects.iter().any(|(_, o)| o.is_some_and(|o| o.id == n.id))
    }

    fn effect_of_output(&self, n: &PwNode) -> Option<&'a PwNode> {
        self.effects.iter().find(|(_, o)| o.is_some_and(|o| o.id == n.id)).map(|(e, _)| *e)
    }

    /// Streams of applications (the outputs of effects are drawn inside their effect)
    fn app_streams(&self) -> impl Iterator<Item = &'a PwNode> + '_ {
        self.g.nodes.iter().filter(|n| n.is_output_stream() && !self.is_effect_output(n))
    }

    /// Real outputs: sinks that are not effects (the internal halves of a split card are another class)
    fn outputs_iter(&self) -> impl Iterator<Item = &'a PwNode> + '_ {
        self.g.nodes.iter().filter(|n| n.is_sink() && !self.is_effect(n))
    }

    /// The output to fall back to: not virtual, not silent, on a route that is not unplugged, highest priority; an effect
    /// in front of a real output counts as that output
    pub fn best_output(&self, except: Option<&str>) -> Option<&'a PwNode> {
        self.g
            .nodes
            .iter()
            .filter(|n| n.is_sink() && !n.is_virtual_sink() && !n.is_silent() && Some(n.name.as_str()) != except)
            .filter(|n| !self.unplugged(n))
            .max_by_key(|n| n.prop("priority.session").parse::<i64>().unwrap_or(0) + if self.is_effect(n) { 1000 } else { 0 })
    }

    // The route of the sink's card says nothing is plugged in (headphones out, screen off)
    fn unplugged(&self, n: &PwNode) -> bool {
        let Some(card) = n.device_id().and_then(|d| self.g.device(d)) else { return false };
        let desc = n.prop("device.profile.description");
        card.routes.iter().any(|r| r.direction == "Output" && r.available == "no" && (desc.is_empty() || r.description == desc))
    }

    fn sink_card(&self, n: &PwNode) -> Option<&'a PwDevice> {
        n.device_id().and_then(|d| self.g.device(d)).or_else(|| self.card_by_name(&n.name))
    }

    // alsa_output.pci-0000_e6_00.3.HiFi__Speaker__sink → alsa_card.pci-0000_e6_00.3, bluez_output.ADDR.1 → bluez_card.ADDR
    fn card_by_name(&self, name: &str) -> Option<&'a PwDevice> {
        let (kind, rest) = name.split_once('.')?;
        let card = match kind {
            "alsa_output" | "alsa_input" => "alsa_card",
            "bluez_output" | "bluez_input" => "bluez_card",
            _ => return None,
        };
        self.g
            .devices
            .iter()
            .filter(|d| d.name.starts_with(card) && rest.starts_with(&d.name[card.len() + 1..]))
            .max_by_key(|d| d.name.len())
    }

    fn plain_output(&self, name: &str) -> String {
        // "…HiFi__Speaker__sink" → "Speaker", with the card's name
        let part = name.split("__").nth(1).unwrap_or(name);
        match self.card_by_name(name) {
            // The route of the card says it in plain words: "[Out] Speaker" is "Internal Speakers"
            Some(c) => match c
                .routes
                .iter()
                .find(|r| r.direction == "Output" && r.name.trim_start_matches("[Out] ") == part && !r.description.is_empty())
            {
                Some(r) => r.description.clone(),
                None => format!("{} {}", c.description, part),
            },
            None => name.to_string(),
        }
    }

    fn title(n: &PwNode) -> String {
        if n.is_output_stream() || n.is_input_stream() {
            return app_title(n);
        }
        if n.description.is_empty() { n.name.clone() } else { n.description.clone() }
    }

    fn services(&self) -> Vec<crate::model::Service> {
        let mut out = Vec::new();
        for c in &self.s.components {
            let p = c.procs.first();
            let (state, word) = match p {
                None => (State::Error, msg("stopped")),
                Some(_) if c.name == "wireplumber" && self.wireplumber_stuck() => (State::Error, msg("stuck")),
                Some(p) if p.stop_pending || p.state == 'Z' || p.state == 'T' => (State::Error, msg("stuck")),
                Some(_) if c.procs.len() > 1 => (State::Warning, msg("twice")),
                Some(_) => (State::Ok, msg("running")),
            };
            out.push(crate::model::Service {
                name: c.name.clone(),
                state,
                word: word.into(),
                pid: p.map(|p| p.pid),
                actions: Vec::new(),
            });
        }
        out
    }

    fn wireplumber_stuck(&self) -> bool {
        let p = self.s.component("wireplumber").and_then(|c| c.procs.first());
        p.is_some()
            && (self.s.wireplumber_answers == Some(false)
                || p.is_some_and(|p| p.stop_pending || p.state == 'Z' || p.state == 'T'))
    }

    // one column of the diagram per pass over the graph (g), its nodes and edges
    #[allow(clippy::many_single_char_names, clippy::too_many_lines)]
    pub fn outputs(&self, findings: &[Finding]) -> Diagram {
        let g = self.g;
        let cols = [
            ("apps", msg("Applications")),
            ("routing", msg("Routing")),
            ("effects", msg("Effects")),
            ("outputs", msg("Outputs")),
            ("cards", msg("Cards")),
            ("devices", msg("Devices")),
        ];
        let mut d = Diagram {
            domain: "sound".into(),
            columns: cols.iter().map(|(id, t)| Column { id: (*id).into(), title: (*t).into() }).collect(),
            nodes: Vec::new(),
            edges: Vec::new(),
            services: self.services(),
        };
        let mut shown: BTreeSet<String> = BTreeSet::new();
        let mut cards: BTreeSet<u32> = BTreeSet::new();
        let push = |d: &mut Diagram, shown: &mut BTreeSet<String>, n: Node| {
            if shown.insert(n.id.clone()) {
                d.nodes.push(n);
            }
        };

        // Applications
        for s in self.app_streams() {
            let playing = s.state == "running" && s.prop("pulse.corked") != "true";
            let (state, word) = if playing { (State::Ok, "") } else { (State::Idle, msg("paused")) };
            let sub = if playing { msg("playing") } else { msg("not playing") };
            let mut n = node(nid(s), "apps", Self::title(s), sub.into(), state, word, "grid");
            n.details = details(s);
            push(&mut d, &mut shown, n);
            let targets = g.targets(s.id);
            for t in &targets {
                d.edges.push(edge(&nid(s), &format!("node:{t}"), State::Ok, ""));
            }
            if targets.is_empty() {
                let want = s.prop("target.object");
                if !want.is_empty() && g.by_name(want).is_none() {
                    let ghost = format!("missing:{want}");
                    let mut n = node(
                        ghost.clone(),
                        "outputs",
                        self.plain_output(want),
                        msg("does not exist").into(),
                        State::Error,
                        msg("gone"),
                        "circle-off",
                    );
                    n.details = vec![("node.name".into(), want.into())];
                    push(&mut d, &mut shown, n);
                    d.edges.push(edge(&nid(s), &ghost, State::Error, msg("no destination")));
                } else {
                    // Follows the default output, not linked yet (nothing playing)
                    d.edges.push(edge(&nid(s), "routing:default", State::Idle, ""));
                }
            }
        }

        // Routing: the default output
        let def = g.by_name(&g.default_sink);
        let (state, sub) = match def {
            None => (State::Error, msg("none").to_string()),
            Some(n) => (if n.is_virtual_sink() || n.is_silent() { State::Warning } else { State::Ok }, Self::title(n)),
        };
        let mut r = node("routing:default".into(), "routing", msg("Default output").into(), sub, state, "", "branch");
        r.details = vec![
            ("default.audio.sink".into(), g.default_sink.clone()),
            ("default.configured.audio.sink".into(), g.configured_sink.clone()),
        ];
        if !self.s.remembered.is_empty() {
            r.details.push(("remembered".into(), self.s.remembered.join(", ")));
        }
        push(&mut d, &mut shown, r);
        if let Some(n) = def {
            d.edges.push(edge("routing:default", &nid(n), state, ""));
        }

        // Effects, and what they send to
        for (e, out) in &self.effects {
            let running = e.state == "running";
            let mut n = node(
                nid(e),
                "effects",
                Self::title(e),
                msg("sound effects").into(),
                if running { State::Ok } else { State::Idle },
                "",
                "sliders-horizontal",
            );
            n.details = details(e);
            if let Some(o) = out {
                n.details.push((msg("carried out by").into(), o.name.clone()));
                n.details.extend(details(o).into_iter().skip(2).map(|(k, v)| (format!("out: {k}"), v)));
            }
            push(&mut d, &mut shown, n);
            let Some(o) = out else { continue };
            let want = o.prop("target.object");
            let targets = g.targets(o.id);
            for t in &targets {
                if let Some(tn) = g.node(*t) {
                    d.edges.push(edge(&nid(e), &nid(tn), State::Ok, ""));
                } else {
                    // Hidden behind the effect (hide-parent): drawn from the name the effect targets
                    let hid = format!("hidden:{want}");
                    let mut h = node(
                        hid.clone(),
                        "outputs",
                        self.plain_output(want),
                        msg("behind its effects").into(),
                        State::Ok,
                        "",
                        "speaker",
                    );
                    h.details = vec![("PipeWire id".into(), t.to_string()), ("node.name".into(), want.into())];
                    push(&mut d, &mut shown, h);
                    d.edges.push(edge(&nid(e), &hid, State::Ok, ""));
                    if let Some(c) = self.card_by_name(want) {
                        d.edges.push(edge(&hid, &card_id(c), State::Ok, ""));
                        cards.insert(c.id);
                    }
                }
            }
            if targets.is_empty() && !want.is_empty() {
                let ghost = format!("missing:{want}");
                let mut h = node(
                    ghost.clone(),
                    "outputs",
                    self.plain_output(want),
                    msg("does not exist").into(),
                    State::Error,
                    msg("gone"),
                    "circle-off",
                );
                h.details = vec![("node.name".into(), want.into())];
                push(&mut d, &mut shown, h);
                d.edges.push(edge(&nid(e), &ghost, State::Error, msg("no destination")));
            }
        }

        // Outputs
        for o in self.outputs_iter() {
            let used = !g.sources_of(o.id).is_empty();
            let (state, word) = if o.is_silent() {
                (State::Warning, msg("muted"))
            } else if self.unplugged(o) {
                (State::Idle, msg("unplugged"))
            } else if used {
                (State::Ok, "")
            } else {
                (State::Idle, "")
            };
            let sub = if o.is_virtual_sink() {
                msg("virtual, goes nowhere")
            } else if g.default_sink == o.name {
                msg("default output")
            } else {
                ""
            };
            let icon = if o.name.starts_with("bluez_") {
                "bluetooth"
            } else if o.name.contains("hdmi") {
                "monitor"
            } else if o.name.contains("Headphones") {
                "headphones"
            } else if o.is_virtual_sink() {
                "square-dashed"
            } else {
                "speaker"
            };
            let mut n = node(nid(o), "outputs", Self::title(o), sub.into(), state, word, icon);
            n.details = details(o);
            push(&mut d, &mut shown, n);
            if let Some(c) = self.sink_card(o) {
                d.edges.push(edge(&nid(o), &card_id(c), State::Ok, ""));
                cards.insert(c.id);
            }
        }

        // Cards, with or without an output in use (a card that is off has none), and what is plugged into them
        for c in &g.devices {
            let used = cards.contains(&c.id);
            let off = c.profile.as_ref().is_some_and(|p| p.name == "off");
            if !used && !off && !findings.iter().any(|f| f.node.as_deref() == Some(&card_id(c))) {
                continue;
            }
            let profile = c
                .profile
                .as_ref()
                .map(|p| if p.description.is_empty() { p.name.clone() } else { p.description.clone() })
                .unwrap_or_default();
            let icon = if c.is_bluetooth() { "bluetooth" } else { "cpu" };
            let (state, word) = if off { (State::Warning, msg("off")) } else { (State::Ok, "") };
            let mut n = node(card_id(c), "cards", c.description.clone(), profile, state, word, icon);
            n.details = device_details(c);
            push(&mut d, &mut shown, n);
            for (i, r) in c.routes.iter().enumerate().filter(|(_, r)| r.direction == "Output") {
                let rid = format!("route:{}:{i}", c.id);
                let title = if r.description.is_empty() { r.name.clone() } else { r.description.clone() };
                let (state, word) = if r.available == "no" { (State::Idle, msg("unplugged")) } else { (State::Ok, "") };
                let icon = if title.to_lowercase().contains("head") {
                    "headphones"
                } else if r.name.contains("hdmi") {
                    "monitor"
                } else {
                    "speaker"
                };
                let mut n = node(rid.clone(), "devices", title, String::new(), state, word, icon);
                n.details = vec![("route".into(), r.name.clone()), ("available".into(), r.available.clone())];
                push(&mut d, &mut shown, n);
                d.edges.push(edge(&card_id(c), &rid, State::Ok, ""));
            }
        }
        d.edges.retain(|e| shown.contains(&e.from) && shown.contains(&e.to));
        d
    }

    pub fn inputs(&self) -> Diagram {
        let g = self.g;
        let cols = [("apps", msg("Applications")), ("inputs", msg("Inputs")), ("cards", msg("Cards"))];
        let mut d = Diagram {
            domain: "microphones".into(),
            columns: cols.iter().map(|(id, t)| Column { id: (*id).into(), title: (*t).into() }).collect(),
            nodes: Vec::new(),
            edges: Vec::new(),
            services: Vec::new(),
        };
        let mut cards = BTreeSet::new();
        for s in g.nodes.iter().filter(|n| n.is_input_stream()) {
            let mut n = node(nid(s), "apps", Self::title(s), msg("recording").into(), State::Ok, "", "grid");
            n.details = details(s);
            d.nodes.push(n);
            for t in g.sources_of(s.id) {
                d.edges.push(edge(&format!("node:{t}"), &nid(s), State::Ok, ""));
            }
        }
        for m in g.nodes.iter().filter(|n| n.is_source()) {
            let sub = if g.default_source == m.name { msg("default input") } else { "" };
            let (state, word) = if m.is_silent() { (State::Warning, msg("muted")) } else { (State::Ok, "") };
            let mut n = node(nid(m), "inputs", Self::title(m), sub.into(), state, word, "mic");
            n.details = details(m);
            d.nodes.push(n);
            if let Some(c) = self.sink_card(m) {
                d.edges.push(edge(&nid(m), &card_id(c), State::Ok, ""));
                cards.insert(c.id);
            }
        }
        for c in g.devices.iter().filter(|c| cards.contains(&c.id)) {
            let mut n = node(
                card_id(c),
                "cards",
                c.description.clone(),
                String::new(),
                State::Ok,
                "",
                if c.is_bluetooth() { "bluetooth" } else { "cpu" },
            );
            n.details = device_details(c);
            d.nodes.push(n);
        }
        let ids: BTreeSet<String> = d.nodes.iter().map(|n| n.id.clone()).collect();
        d.edges.retain(|e| ids.contains(&e.from) && ids.contains(&e.to));
        d
    }

    pub fn findings(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        self.stack_findings(&mut out);
        self.default_findings(&mut out);
        self.effect_findings(&mut out);
        self.link_findings(&mut out);
        self.card_findings(&mut out);
        self.bluetooth_findings(&mut out);
        self.remembered_findings(&mut out);
        out
    }

    fn restart() -> Action {
        Action {
            verb: "restart-sound".into(),
            args: Vec::new(),
            label: msg("Restart the sound service").into(),
            label_template: "Restart the sound service".into(),
            label_args: Vec::new(),
            interrupts: RESTART_INTERRUPTS.into(),
            root: false,
            ..Default::default()
        }
    }

    fn stack_findings(&self, out: &mut Vec<Finding>) {
        let wp = self.s.component("wireplumber");
        if wp.is_some_and(|c| c.procs.is_empty()) {
            out.push(finding(
                "wireplumber-stopped",
                "wireplumber-stopped",
                State::Error,
                None,
                msg("The sound manager (WirePlumber) is not running: no card, no volume."),
                &[],
                Some(Self::restart()),
            ));
        } else if self.wireplumber_stuck() {
            let why = if self.s.wireplumber_answers == Some(false) {
                msg("does not answer")
            } else {
                msg("was asked to stop and is still there")
            };
            out.push(finding(
                "wireplumber-stuck",
                "wireplumber-stuck",
                State::Error,
                None,
                msg("The sound manager (WirePlumber) is stuck: it %1."),
                &[why.into()],
                Some(Self::restart()),
            ));
        }
        // Two stacks for one user: a test or a second session grabbed the cards
        for c in &self.s.components {
            if c.procs.len() > 1 {
                let extra: Vec<String> = c.procs.iter().skip(1).map(|p| p.pid.to_string()).collect();
                let action = Action {
                    verb: "stop-process".into(),
                    args: extra.clone(),
                    label: msg("Stop the extra one").into(),
                    label_template: "Stop the extra one".into(),
                    label_args: Vec::new(),
                    interrupts: msg("Sound may stop for a moment.").into(),
                    root: false,
                    ..Default::default()
                };
                out.push(finding(
                    &format!("twice:{}", c.name),
                    "twice",
                    State::Error,
                    None,
                    msg("%1 runs %2 times: they fight for the sound cards (extra process %3)."),
                    &[c.name.clone(), c.procs.len().to_string(), extra.join(", ")],
                    Some(action),
                ));
            }
        }
    }

    fn default_findings(&self, out: &mut Vec<Finding>) {
        let g = self.g;
        let def = g.by_name(&g.default_sink);
        let best = self.best_output(def.map(|n| n.name.as_str()));
        let switch = |b: &PwNode| Action {
            verb: "set-default".into(),
            args: vec![b.name.clone()],
            label: fill(msg("Play through %1"), &[Self::title(b)]),
            label_template: "Play through %1".into(),
            label_args: vec![Self::title(b)],
            interrupts: String::new(),
            root: false,
            ..Default::default()
        };
        match def {
            None if self.outputs_iter().next().is_some() || !self.effects.is_empty() => {
                out.push(finding(
                    "default-none",
                    "default-none",
                    State::Error,
                    Some("routing:default".into()),
                    msg("There is no default output: applications have nowhere to play."),
                    &[],
                    best.map(switch),
                ));
            }
            Some(n) if n.is_virtual_sink() => {
                out.push(finding(
                    "default-virtual",
                    "default-virtual",
                    State::Error,
                    Some(nid(n)),
                    msg("The default output, %1, is virtual: what plays there reaches no speaker."),
                    &[Self::title(n)],
                    best.map(switch),
                ));
            }
            Some(n) if n.is_silent() => {
                let unmute = Action {
                    verb: "unmute".into(),
                    args: vec![n.name.clone()],
                    label: fill(msg("Turn on the sound of %1"), &[Self::title(n)]),
                    label_template: "Turn on the sound of %1".into(),
                    label_args: vec![Self::title(n)],
                    interrupts: String::new(),
                    root: false,
                    ..Default::default()
                };
                let t = if n.mute {
                    msg("The default output, %1, is muted.")
                } else {
                    msg("The default output, %1, is at volume 0.")
                };
                out.push(finding(
                    "default-silent",
                    "default-silent",
                    State::Warning,
                    Some(nid(n)),
                    t,
                    &[Self::title(n)],
                    Some(unmute),
                ));
            }
            _ => {}
        }
    }

    fn effect_findings(&self, out: &mut Vec<Finding>) {
        for r in &self.s.rules {
            if r.effect_sink.is_empty() || self.g.by_name(&r.effect_sink).is_some() {
                continue;
            }
            // The output the effects belong to: by the rule, or under a name that no longer matches it (".9" added by
            // WirePlumber when it recreated the node before the old one was gone)
            let core = literal_core(&r.pattern);
            let Some(sink) = self.g.nodes.iter().find(|n| n.is_sink() && !core.is_empty() && n.name.contains(&core)) else {
                continue;
            };
            let label = if r.description.is_empty() { Self::title(sink) } else { r.description.clone() };
            let (t, args) = if matches(&r.pattern, &sink.name) {
                (msg("The sound effects of %1 did not load: it plays without them."), vec![label])
            } else {
                (
                    msg("The sound effects of %1 are missing: the output came back as %2, a name their rule does not match."),
                    vec![label, sink.name.clone()],
                )
            };
            out.push(finding(
                &format!("effects-missing:{}", r.effect_sink),
                "effects-missing",
                State::Error,
                Some(nid(sink)),
                t,
                &args,
                Some(Self::restart()),
            ));
        }
    }

    fn link_findings(&self, out: &mut Vec<Finding>) {
        let g = self.g;
        for s in g.nodes.iter().filter(|n| n.is_output_stream()) {
            let want = s.prop("target.object");
            if want.is_empty() || !g.targets(s.id).is_empty() || g.by_name(want).is_some() {
                continue;
            }
            if let Some(e) = self.effect_of_output(s) {
                out.push(finding(
                    &format!("link-nothing:{}", s.id),
                    "link-nothing",
                    State::Error,
                    Some(nid(e)),
                    msg("The effects %1 send their sound to %2, which no longer exists."),
                    &[Self::title(e), self.plain_output(want)],
                    Some(Self::restart()),
                ));
                continue;
            }
            let dest = g.by_name(&g.default_sink).filter(|n| !n.is_virtual_sink()).or_else(|| self.best_output(None));
            let action = dest.map(|d| Action {
                verb: "move-stream".into(),
                args: vec![s.id.to_string(), d.name.clone()],
                label: fill(msg("Send %1 to %2"), &[Self::title(s), Self::title(d)]),
                label_template: "Send %1 to %2".into(),
                label_args: vec![Self::title(s), Self::title(d)],
                interrupts: String::new(),
                root: false,
                ..Default::default()
            });
            out.push(finding(
                &format!("link-nothing:{}", s.id),
                "link-nothing",
                State::Error,
                Some(nid(s)),
                msg("%1 plays to an output that no longer exists (%2)."),
                &[Self::title(s), self.plain_output(want)],
                action,
            ));
        }
    }

    fn card_findings(&self, out: &mut Vec<Finding>) {
        // Busy: the log of the guard says so within the last minutes
        let busy = self
            .s
            .log
            .iter()
            .rev()
            .find(|l| l.text.contains("Device or resource busy") && l.time.is_some_and(|t| self.s.now - t <= RECENT));
        if let Some(l) = busy {
            let ours = self.s.component("pipewire").and_then(|c| c.procs.first()).map(|p| p.pid);
            let other = self.s.holders.iter().find(|h| Some(h.pid) != ours);
            let mins = ((self.s.now - l.time.unwrap_or(self.s.now)) / 60).max(1).to_string();
            let (t, args, action) = match other {
                Some(h) => (
                    msg("A sound card was busy %1 min ago: %2 (process %3) holds it."),
                    vec![mins, h.program.clone(), h.pid.to_string()],
                    Action {
                        verb: "stop-process".into(),
                        args: vec![h.pid.to_string()],
                        label: fill(msg("Stop %1"), std::slice::from_ref(&h.program)),
                        label_template: "Stop %1".into(),
                        label_args: vec![h.program.clone()],
                        interrupts: msg("Sound may stop for a moment.").into(),
                        root: false,
                        ..Default::default()
                    },
                ),
                None => (msg("A sound card was busy %1 min ago: another program held it."), vec![mins], Self::restart()),
            };
            out.push(finding("card-busy", "card-busy", State::Error, None, t, &args, Some(action)));
        }
        for c in &self.g.devices {
            let Some(p) = &c.profile else { continue };
            if p.name != "off" || c.is_bluetooth() {
                continue;
            }
            let best = c
                .profiles
                .iter()
                .filter(|q| q.name != "off" && q.sinks + q.sources > 0 && q.available != "no")
                .max_by_key(|q| q.priority);
            let Some(b) = best else { continue };
            let action = Action {
                verb: "set-profile".into(),
                args: vec![c.id.to_string(), b.index.to_string()],
                label: fill(msg("Turn on %1"), std::slice::from_ref(&c.description)),
                label_template: "Turn on %1".into(),
                label_args: vec![c.description.clone()],
                interrupts: String::new(),
                root: false,
                ..Default::default()
            };
            out.push(finding(
                &format!("card-off:{}", c.id),
                "card-off",
                State::Warning,
                Some(card_id(c)),
                msg("The sound card %1 is turned off (profile \"off\")."),
                std::slice::from_ref(&c.description),
                Some(action),
            ));
        }
    }

    fn bluetooth_findings(&self, out: &mut Vec<Finding>) {
        let g = self.g;
        for c in g.devices.iter().filter(|c| c.is_bluetooth()) {
            let Some(p) = &c.profile else { continue };
            if !(p.name.starts_with("headset-head-unit") || p.name.contains("hsp") || p.name.contains("hfp")) {
                continue;
            }
            // Something records from the headset: call mode is wanted
            let recording = g
                .nodes
                .iter()
                .filter(|n| n.is_source() && n.device_id() == Some(c.id))
                .any(|m| g.targets(m.id).iter().any(|t| g.node(*t).is_some_and(super::pw::PwNode::is_input_stream)));
            if recording {
                continue;
            }
            let best = c.profiles.iter().filter(|q| q.name.starts_with("a2dp") && q.available != "no").max_by_key(|q| q.priority);
            let action = best.map(|b| Action {
                verb: "set-profile".into(),
                args: vec![c.id.to_string(), b.index.to_string()],
                label: msg("Switch to music quality").into(),
                label_template: "Switch to music quality".into(),
                label_args: Vec::new(),
                interrupts: msg("The headset is silent for a second.").into(),
                root: false,
                ..Default::default()
            });
            out.push(finding(
                &format!("bluetooth-call-mode:{}", c.id),
                "bluetooth-call-mode",
                State::Warning,
                Some(card_id(c)),
                msg("%1 is in call mode (low quality) while nothing records from it."),
                std::slice::from_ref(&c.description),
                action,
            ));
        }
    }

    fn remembered_findings(&self, out: &mut Vec<Finding>) {
        let g = self.g;
        let configured = if g.configured_sink.is_empty() {
            self.s.remembered.first().cloned().unwrap_or_default()
        } else {
            g.configured_sink.clone()
        };
        let current = g.by_name(&g.default_sink).filter(|n| !n.is_virtual_sink()).or_else(|| self.best_output(None));
        // The chosen output is gone for good: a name WirePlumber made up when it recreated a node (".9") cannot come back
        if !configured.is_empty() && g.by_name(&configured).is_none() && renamed(&configured) {
            let action = current.map(|c| Action {
                verb: "forget-output".into(),
                args: vec![configured.clone(), c.name.clone()],
                label: fill(msg("Forget it, keep %1"), &[Self::title(c)]),
                label_template: "Forget it, keep %1".into(),
                label_args: vec![Self::title(c)],
                interrupts: String::new(),
                root: false,
                ..Default::default()
            });
            out.push(finding(
                "remembered-gone",
                "remembered-gone",
                State::Warning,
                Some("routing:default".into()),
                msg("The output you chose last, %1, no longer exists under that name."),
                &[self.plain_output(&configured)],
                action,
            ));
        }
        // A virtual output in the memory of WirePlumber: it becomes the default as soon as the real one goes away
        for name in &self.s.remembered {
            let Some(n) = g.by_name(name).filter(|n| n.is_virtual_sink() && g.default_sink != n.name) else { continue };
            let module = n.prop("pulse.module.id");
            let action = (!module.is_empty()).then(|| Action {
                verb: "remove-output".into(),
                args: vec![n.name.clone()],
                label: fill(msg("Remove %1"), std::slice::from_ref(&n.name)),
                label_template: "Remove %1".into(),
                label_args: vec![n.name.clone()],
                interrupts: String::new(),
                root: false,
                ..Default::default()
            });
            out.push(finding(
                &format!("remembered-virtual:{}", n.id),
                "remembered-virtual",
                State::Warning,
                Some(nid(n)),
                msg("The virtual output %1 (\"%2\") is still there and remembered: it becomes the default if your output goes away."),
                &[n.name.clone(), Self::title(n)],
                action,
            ));
        }
    }
}

pub(crate) fn finding(
    id: &str,
    kind: &str,
    state: State,
    node: Option<String>,
    template: &str,
    args: &[String],
    action: Option<Action>,
) -> Finding {
    Finding {
        id: id.into(),
        kind: kind.into(),
        state,
        node,
        template: template.into(),
        args: args.to_vec(),
        text: fill(template, args),
        action: action.map(|mut a| {
            a.fixes = id.into();
            a
        }),
    }
}

/// An action offered on a card, with its label in English (`template`, %1… filled by `args`)
pub(crate) fn act(verb: &str, args: &[String], template: &'static str, label_args: &[String], interrupts: &str) -> Action {
    Action {
        verb: verb.into(),
        args: args.to_vec(),
        label: fill(template, label_args),
        label_template: template.into(),
        label_args: label_args.to_vec(),
        interrupts: interrupts.into(),
        ..Default::default()
    }
}

/// The same action, greyed: why it cannot run now and what would let it run
pub(crate) fn blocked(mut a: Action, template: &'static str, args: &[String]) -> Action {
    a.blocked = fill(template, args);
    a.blocked_template = template.into();
    a.blocked_args = args.to_vec();
    a
}

/// The service a finding about no node is about: the chip of the band it shows on
fn service_of(f: &Finding) -> &str {
    match f.kind.as_str() {
        "wireplumber-stopped" | "wireplumber-stuck" => "wireplumber",
        "twice" => f.id.split_once(':').map_or("", |(_, s)| s),
        "card-busy" => "pipewire",
        _ => "",
    }
}

impl Sound<'_> {
    /// What every card and every service chip can do: the repairs of its findings first (and of the findings of a card
    /// that a broken link joins to it: the gone output shows how to send Chrome elsewhere), then what it offers
    pub fn offer(&self, d: &mut Diagram, findings: &[Finding]) {
        let broken: Vec<(String, String)> =
            d.edges.iter().filter(|e| e.state == State::Error).map(|e| (e.from.clone(), e.to.clone())).collect();
        for n in &mut d.nodes {
            let mut out: Vec<Action> = Vec::new();
            for f in findings {
                let Some(on) = &f.node else { continue };
                let joined = broken.iter().any(|(a, b)| (a == on && *b == n.id) || (b == on && *a == n.id));
                if (*on == n.id || joined)
                    && let Some(a) = &f.action
                    && !out.contains(a)
                {
                    out.push(a.clone());
                }
            }
            for a in self.offered(n) {
                if !out.iter().any(|o| o.verb == a.verb && o.args == a.args) {
                    out.push(a);
                }
            }
            n.actions = out;
        }
        for s in &mut d.services {
            s.actions = findings.iter().filter(|f| service_of(f) == s.name).filter_map(|f| f.action.clone()).collect();
            if s.name == "wireplumber" && !s.actions.iter().any(|a| a.verb == "restart-sound") {
                s.actions.push(Self::restart());
            }
        }
    }

    // What a card offers by what it is, whatever is wrong
    // one block per kind of node, each with its own actions
    #[allow(clippy::too_many_lines)]
    fn offered(&self, n: &Node) -> Vec<Action> {
        let g = self.g;
        let mut out = Vec::new();
        let pw = n.id.strip_prefix("node:").and_then(|i| i.parse::<u32>().ok()).and_then(|i| g.node(i));
        let real: Vec<&PwNode> = self.outputs_iter().filter(|o| !o.is_virtual_sink()).collect();
        match (n.column.as_str(), pw) {
            ("apps", Some(s)) if s.is_output_stream() => {
                let now: Vec<u32> = g.targets(s.id);
                let title = Self::title(s);
                let mut any = false;
                for o in self.effects.iter().map(|(e, _)| *e).chain(real.iter().copied()) {
                    if now.contains(&o.id) || self.effect_hides(o) {
                        continue;
                    }
                    any = true;
                    let a = act("move-stream", &[s.id.to_string(), o.name.clone()], msg("Send to %1"), &[Self::title(o)], "");
                    out.push(if self.unplugged(o) {
                        blocked(a, msg("Nothing is plugged into %1: plug it in first."), &[Self::title(o)])
                    } else {
                        a
                    });
                }
                if !any {
                    out.push(blocked(
                        act("move-stream", &[], msg("Send to another output"), &[], ""),
                        msg("%1 has no other output to go to: plug in headphones or turn on a sound card."),
                        &[title],
                    ));
                }
            }
            ("routing", _) => {
                for o in self.effects.iter().map(|(e, _)| *e).chain(real.iter().copied()) {
                    if self.effect_hides(o) {
                        continue;
                    }
                    let a = act("set-default", std::slice::from_ref(&o.name), msg("Play through %1"), &[Self::title(o)], "");
                    out.push(if g.default_sink == o.name {
                        blocked(a, msg("%1 is already the default output."), &[Self::title(o)])
                    } else if self.unplugged(o) {
                        blocked(a, msg("Nothing is plugged into %1: plug it in first."), &[Self::title(o)])
                    } else {
                        a
                    });
                }
            }
            ("effects", Some(e)) => {
                out.push(self.make_default(e));
                let mut r = Self::restart();
                r.label = msg("Load the effects again").into();
                r.label_template.clone_from(&r.label);
                out.push(r);
            }
            ("outputs", Some(o)) => {
                if let Some((e, _)) = self.effects.iter().find(|(_, out)| out.is_some_and(|x| g.targets(x.id).contains(&o.id))) {
                    out.push(blocked(
                        act("set-default", &[], msg("Play through this output"), &[], ""),
                        msg("It plays through its sound effects: choose %1 instead."),
                        &[Self::title(e)],
                    ));
                } else {
                    out.push(self.make_default(o));
                }
                if o.is_silent() {
                    out.push(act("unmute", std::slice::from_ref(&o.name), msg("Turn the sound on"), &[], ""));
                }
                if o.is_virtual_sink() {
                    let a = act(
                        "remove-output",
                        std::slice::from_ref(&o.name),
                        msg("Remove this virtual output"),
                        &[],
                        msg("Applications that play to it go to the default output."),
                    );
                    out.push(if o.prop("pulse.module.id").is_empty() {
                        blocked(a, msg("A program made it, not the sound service: close that program."), &[])
                    } else {
                        a
                    });
                }
            }
            ("outputs", None) if n.id.starts_with("hidden:") => {
                if let Some((e, _)) = self.effects.iter().find(|(e, _)| n.id == format!("hidden:{}", self.hidden_name(e))) {
                    out.push(blocked(
                        act("set-default", &[], msg("Play through this output"), &[], ""),
                        msg("It plays through its sound effects: choose %1 instead."),
                        &[Self::title(e)],
                    ));
                }
            }
            ("inputs", Some(m)) => {
                let a = act("set-default", std::slice::from_ref(&m.name), msg("Record from this input"), &[], "");
                out.push(if g.default_source == m.name {
                    blocked(a, msg("%1 is already the default input."), &[Self::title(m)])
                } else {
                    a
                });
                if m.is_silent() {
                    out.push(act("unmute", std::slice::from_ref(&m.name), msg("Turn the sound on"), &[], ""));
                }
            }
            ("cards", None) => {
                let Some(c) = n.id.strip_prefix("card:").and_then(|i| i.parse::<u32>().ok()).and_then(|i| g.device(i)) else {
                    return out;
                };
                let current = c.profile.as_ref().map(|p| p.index);
                // Turning the card off is never the first thing offered
                let mut off = None;
                for p in c.profiles.iter().filter(|p| Some(p.index) != current) {
                    let name = if p.description.is_empty() { p.name.clone() } else { p.description.clone() };
                    if p.name == "off" {
                        off = Some(act(
                            "set-profile",
                            &[c.id.to_string(), p.index.to_string()],
                            msg("Turn off %1"),
                            std::slice::from_ref(&c.description),
                            msg("Sound through this card stops."),
                        ));
                    } else if p.sinks + p.sources > 0 {
                        let a = act(
                            "set-profile",
                            &[c.id.to_string(), p.index.to_string()],
                            msg("Use %1"),
                            std::slice::from_ref(&name),
                            msg("Sound through this card stops for a moment."),
                        );
                        out.push(if p.available == "no" {
                            blocked(a, msg("Nothing is plugged in for %1: plug in the screen or the device first."), &[name])
                        } else {
                            a
                        });
                    }
                }
                out.extend(off);
            }
            ("devices", None) if n.word == msg("unplugged") => {
                out.push(blocked(
                    act("set-default", &[], msg("Play through %1"), std::slice::from_ref(&n.title), ""),
                    msg("Nothing is plugged in here: plug in headphones or speakers first."),
                    &[],
                ));
            }
            _ => {}
        }
        out
    }

    // "Play through this output", greyed when it already is the default or nothing is plugged into it
    fn make_default(&self, o: &PwNode) -> Action {
        let a = act("set-default", std::slice::from_ref(&o.name), msg("Play through this output"), &[], "");
        if o.is_virtual_sink() {
            blocked(a, msg("%1 is virtual: no sound comes out of it. Choose a real output."), &[Self::title(o)])
        } else if self.g.default_sink == o.name {
            blocked(a, msg("%1 is already the default output."), &[Self::title(o)])
        } else if self.unplugged(o) {
            blocked(a, msg("Nothing is plugged into %1: plug it in first."), &[Self::title(o)])
        } else {
            a
        }
    }

    // A real output that an effect sends to: choosing it would skip the effects
    fn effect_hides(&self, o: &PwNode) -> bool {
        self.effects.iter().any(|(_, out)| out.is_some_and(|x| self.g.targets(x.id).contains(&o.id)))
    }

    fn hidden_name(&self, e: &PwNode) -> String {
        self.effects
            .iter()
            .find(|(x, _)| x.id == e.id)
            .and_then(|(_, o)| *o)
            .map(|o| o.prop("target.object").to_string())
            .unwrap_or_default()
    }
}

/// A node name `WirePlumber` deduplicated: "…__sink.9"
fn renamed(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(head, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && head.ends_with("_sink"))
}

/// The longest literal piece of a `WirePlumber` pattern: "~`alsa_output`.*`HiFi__Speaker__sink`$" → "`HiFi__Speaker__sink`"
fn literal_core(pattern: &str) -> String {
    let p = pattern.trim_start_matches('~').trim_start_matches('^').trim_end_matches('$');
    p.split(".*").map(|s| s.replace('\\', "")).max_by_key(std::string::String::len).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stack::{Component, DspRule, LogLine, Proc};

    fn graph(text: &str) -> Graph {
        Graph::parse(text).unwrap()
    }

    fn healthy_stack() -> Stack {
        let c = |n: &str, pid| Component { name: n.into(), procs: vec![Proc { pid, state: 'S', stop_pending: false }] };
        Stack {
            components: vec![c("pipewire", 100), c("wireplumber", 101), c("pipewire-pulse", 102)],
            wireplumber_answers: Some(true),
            rules: vec![DspRule {
                pattern: "~alsa_output.*HiFi__Speaker__sink$".into(),
                path: "/usr/share/t2-audio/speakers-j293.json".into(),
                effect_sink: "audio_effect.t2-speakers".into(),
                effect_output: "effect_output.t2-speakers".into(),
                description: "MacBook Pro speakers".into(),
            }],
            remembered: vec!["audio_effect.t2-speakers".into(), "alsa_output.pci-0000_e6_00.3.HiFi__Headphones__sink".into()],
            now: 1_800_000_000,
            ..Stack::default()
        }
    }

    fn kinds(r: &Report) -> Vec<&str> {
        r.findings.iter().map(|f| f.kind.as_str()).collect()
    }

    #[test]
    fn healthy_graph_has_no_finding_and_a_full_chain() {
        let g = graph(include_str!("../tests/fixtures/t2-healthy.json"));
        let r = diagnose(&g, &healthy_stack());
        assert!(r.findings.is_empty(), "{:?}", r.findings);
        let d = &r.diagram;
        let title = |id: &str| d.nodes.iter().find(|n| n.id == id).map(|n| n.title.clone());
        // Chrome → effects of the speakers → speakers (hidden) → the Apple card → its speaker route
        assert_eq!(title("node:179").as_deref(), Some("Google Chrome"));
        assert!(d.edges.iter().any(|e| e.from == "node:179" && e.to == "node:164"));
        let hidden = "hidden:alsa_output.pci-0000_e6_00.3.HiFi__Speaker__sink";
        assert!(d.edges.iter().any(|e| e.from == "node:164" && e.to == hidden));
        assert!(d.edges.iter().any(|e| e.from == hidden && e.to == "card:103"));
        assert!(d.nodes.iter().any(|n| n.column == "devices" && n.id.starts_with("route:103:")));
        assert!(d.edges.iter().any(|e| e.from == "routing:default" && e.to == "node:164"));
        // The internal halves of the split card are not drawn
        assert!(title("node:81").is_none() && title("node:159").is_none());
        assert!(d.services.iter().all(|s| s.state == State::Ok));
        assert!(r.inputs.as_ref().unwrap().nodes.iter().any(|n| n.column == "inputs"));
    }

    // 2026-12-14: a second WirePlumber took the cards; the session's one recreated the speaker as "…Speaker__sink.9",
    // the effects rule no longer matched it, the loopback of the effects pointed at a sink that was gone, and WirePlumber
    // was stuck. Rebuilt from the healthy graph.
    fn broken_graph() -> String {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/t2-healthy.json")).unwrap();
        let arr = v.as_array_mut().unwrap();
        // The effects sink is gone, its out stream stays with no link
        arr.retain(|o| o["id"] != 164);
        arr.retain(|o| !(o["type"].as_str().unwrap().ends_with("Link") && o["info"]["output-node-id"] == 78));
        arr.retain(|o| !(o["type"].as_str().unwrap().ends_with("Link") && o["info"]["input-node-id"] == 164));
        // Chrome remembered the effects as its target, not linked
        for o in arr.iter_mut() {
            if o["id"] == 179 {
                o["info"]["props"]["target.object"] = "audio_effect.t2-speakers".into();
            }
            if o["id"] == 78 {
                o["info"]["props"].as_object_mut().unwrap().remove("node.link-group");
                o["info"]["props"]["node.link-group"] = "filter-chain-old".into();
            }
        }
        // The speaker, visible again under a new name
        arr.push(serde_json::json!({"id": 200, "type": "PipeWire:Interface:Node", "info": {"state": "suspended",
            "props": {"node.name": "alsa_output.pci-0000_e6_00.3.HiFi__Speaker__sink.9", "node.description": "Apple Audio Device Speakers",
                      "media.class": "Audio/Sink", "device.id": 103, "priority.session": 1000},
            "params": {"Props": [{"mute": false, "channelVolumes": [0.3, 0.3]}]}}}));
        v.to_string()
    }

    #[test]
    // short names of the graph and its nodes in a test
    #[allow(clippy::many_single_char_names)]
    fn the_broken_graph_of_2026_12_14() {
        let g = graph(&broken_graph());
        let mut s = healthy_stack();
        s.wireplumber_answers = Some(false);
        let c = s.components.iter_mut().find(|c| c.name == "wireplumber").unwrap();
        c.procs.push(Proc { pid: 90, state: 'S', stop_pending: false });
        s.log =
            vec![LogLine { time: Some(s.now - 120), text: "E 11:41:02.1 spa.alsa: hw:Audio: Device or resource busy".into() }];
        s.holders = vec![crate::stack::Holder { pid: 91, program: "pipewire".into(), device: "pcmC0D2p".into() }];
        s.remembered = vec!["alsa_output.pci-0000_e6_00.3.HiFi__Speaker__sink.9".into()];
        let r = diagnose(&g, &s);
        // FILI_DOCTOR_SAMPLE=FILE keeps this report, for the window (FILI_DOCTOR_REPORT) and its pictures
        if let Some(p) = std::env::var_os("FILI_DOCTOR_SAMPLE") {
            std::fs::write(p, serde_json::to_string(&r).unwrap()).unwrap();
        }
        let k = kinds(&r);
        for want in ["wireplumber-stuck", "twice", "effects-missing", "link-nothing", "card-busy"] {
            assert!(k.contains(&want), "{want} missing in {k:?}");
        }
        let fx = r.findings.iter().find(|f| f.kind == "effects-missing").unwrap();
        assert!(fx.text.contains("HiFi__Speaker__sink.9"), "{}", fx.text);
        assert_eq!(fx.node.as_deref(), Some("node:200"));
        // Chrome is sent back to a real output (the default, the effects, is gone)
        let chrome = r.findings.iter().find(|f| f.id == "link-nothing:179").unwrap();
        let a = chrome.action.as_ref().unwrap();
        assert_eq!(a.verb, "move-stream");
        assert_eq!(a.args[0], "179");
        let busy = r.findings.iter().find(|f| f.kind == "card-busy").unwrap();
        assert!(busy.text.contains("process 91"), "{}", busy.text);
        // Errors first, the broken link drawn as such
        assert_eq!(r.findings[0].state, State::Error);
        assert!(r.diagram.edges.iter().any(|e| e.from == "node:179" && e.state == State::Error && e.word == "no destination"));
        let wp = r.diagram.services.iter().find(|s| s.name == "wireplumber").unwrap();
        assert_eq!(wp.word, "stuck");
        assert_eq!(wp.actions[0].verb, "restart-sound");
        assert_eq!(wp.actions[0].fixes, "wireplumber-stuck");
    }

    // Every card says what can be done to it: its repairs first, then what it offers, greyed with the reason when it
    // cannot run now
    #[test]
    fn every_card_offers_its_actions() {
        let r = diagnose(&graph(&broken_graph()), &healthy_stack());
        // The incident says the most serious finding first, then how many others
        let message = r.incident_message().unwrap();
        assert!(message.starts_with(&r.findings[0].text), "{message}");
        assert!(message.ends_with(&format!("And {} other problems.", r.findings.len() - 1)), "{message}");
        let on = |id: &str| r.diagram.nodes.iter().find(|n| n.id == id).unwrap_or_else(|| panic!("no card {id}")).actions.clone();
        // Chrome: the repair first, and it is marked so
        let chrome = on("node:179");
        assert_eq!(chrome[0].verb, "move-stream");
        assert_eq!(chrome[0].fixes, "link-nothing:179");
        // The gone output carries the repair of what plays to it
        let ghost = r
            .diagram
            .nodes
            .iter()
            .find(|n| n.id.starts_with("missing:") && n.actions.iter().any(|a| a.args.first().map(String::as_str) == Some("179")))
            .is_some();
        assert!(ghost, "the gone output does not show how to send Chrome elsewhere");
        // A card offers its other profiles; a profile with nothing plugged in is greyed with its reason
        for n in r.diagram.nodes.iter().filter(|n| n.column == "cards") {
            assert!(n.actions.iter().all(|a| a.verb == "set-profile" || !a.fixes.is_empty()), "{}", n.id);
        }
        for a in r.diagram.nodes.iter().flat_map(|n| &n.actions) {
            assert!(!a.label.is_empty() && !a.label.contains('%'), "{a:?}");
            assert!(a.blocked.is_empty() || !a.blocked.contains('%'), "{a:?}");
            // A blocked action is never runnable by accident: no repair is ever blocked
            assert!(a.blocked.is_empty() || a.fixes.is_empty(), "{a:?}");
        }
        // The default output cannot be made the default again: greyed, with why
        let def = r.diagram.nodes.iter().find(|n| n.column == "routing").unwrap();
        assert!(def.actions.iter().all(|a| a.verb == "set-default" || !a.fixes.is_empty()));
    }

    fn set_default(text: &str, name: &str) -> String {
        let mut v: serde_json::Value = serde_json::from_str(text).unwrap();
        for o in v.as_array_mut().unwrap() {
            if o["type"].as_str().unwrap().ends_with("Metadata") {
                for m in o["metadata"].as_array_mut().unwrap() {
                    if m["key"] == "default.audio.sink" {
                        m["value"]["name"] = name.into();
                    }
                }
            }
        }
        v.to_string()
    }

    // Same day: the default output had become the muted virtual sink left by the demo recording
    #[test]
    // short names of the graph and its nodes in a test
    #[allow(clippy::many_single_char_names)]
    fn default_output_virtual() {
        let g = graph(&set_default(include_str!("../tests/fixtures/t2-healthy.json"), "fili_film"));
        let mut s = healthy_stack();
        s.remembered.push("fili_film".into());
        let r = diagnose(&g, &s);
        let f = r.findings.iter().find(|f| f.kind == "default-virtual").unwrap();
        let a = f.action.as_ref().unwrap();
        assert_eq!((a.verb.as_str(), a.args[0].as_str()), ("set-default", "audio_effect.t2-speakers"));
        // The default one is reported once, not also as a leftover
        assert!(!kinds(&r).contains(&"remembered-virtual"));
    }

    #[test]
    fn virtual_output_remembered() {
        let g = graph(include_str!("../tests/fixtures/t2-healthy.json"));
        let mut s = healthy_stack();
        s.remembered.push("fili_film".into());
        let r = diagnose(&g, &s);
        let f = r.findings.iter().find(|f| f.kind == "remembered-virtual").unwrap();
        assert_eq!(f.action.as_ref().unwrap().verb, "remove-output");
    }

    #[test]
    fn default_output_muted() {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/t2-healthy.json")).unwrap();
        for o in v.as_array_mut().unwrap() {
            if o["id"] == 164 {
                o["info"]["params"]["Props"][0]["mute"] = true.into();
            }
        }
        let r = diagnose(&graph(&v.to_string()), &healthy_stack());
        let f = r.findings.iter().find(|f| f.kind == "default-silent").unwrap();
        assert_eq!(f.action.as_ref().unwrap().verb, "unmute");
        assert_eq!(f.state, State::Warning);
    }

    #[test]
    fn card_turned_off() {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/t2-healthy.json")).unwrap();
        for o in v.as_array_mut().unwrap() {
            if o["id"] == 47 {
                o["info"]["params"]["Profile"] =
                    serde_json::json!([{"index": 0, "name": "off", "description": "Off", "available": "yes", "priority": 0}]);
            }
        }
        let r = diagnose(&graph(&v.to_string()), &healthy_stack());
        let f = r.findings.iter().find(|f| f.kind == "card-off").unwrap();
        let a = f.action.as_ref().unwrap();
        assert_eq!(a.verb, "set-profile");
        assert_eq!(a.args, vec!["47".to_string(), "1".to_string()]);
        assert!(r.diagram.nodes.iter().any(|n| n.id == "card:47" && n.state == State::Warning));
    }

    #[test]
    fn bluetooth_headset_in_call_mode() {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/t2-healthy.json")).unwrap();
        let arr = v.as_array_mut().unwrap();
        arr.push(serde_json::json!({"id": 300, "type": "PipeWire:Interface:Device", "info": {
            "props": {"media.class": "Audio/Device", "device.name": "bluez_card.00_11_22_33_44_55", "device.description": "Headset", "device.api": "bluez5"},
            "params": {"Profile": [{"index": 2, "name": "headset-head-unit", "description": "Headset Head Unit (HSP/HFP)", "available": "yes", "priority": 30}],
                       "EnumProfile": [{"index": 0, "name": "off", "priority": 0, "available": "yes"},
                                       {"index": 1, "name": "a2dp-sink", "priority": 40, "available": "yes", "classes": [1, ["Audio/Sink", 1, "card.profile.devices", [0]]]},
                                       {"index": 2, "name": "headset-head-unit", "priority": 30, "available": "yes"}],
                       "Route": []}}}));
        arr.push(serde_json::json!({"id": 301, "type": "PipeWire:Interface:Node", "info": {"state": "idle",
            "props": {"node.name": "bluez_input.00_11_22_33_44_55.0", "node.description": "Headset", "media.class": "Audio/Source", "device.id": 300},
            "params": {"Props": [{"mute": false, "channelVolumes": [1.0]}]}}}));
        let r = diagnose(&graph(&v.to_string()), &healthy_stack());
        let f = r.findings.iter().find(|f| f.kind == "bluetooth-call-mode").unwrap();
        assert_eq!(f.action.as_ref().unwrap().args, vec!["300".to_string(), "1".to_string()]);
    }

    #[test]
    fn remembered_output_renamed() {
        let mut v: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/t2-healthy.json")).unwrap();
        for o in v.as_array_mut().unwrap() {
            if o["type"].as_str().unwrap().ends_with("Metadata") {
                for m in o["metadata"].as_array_mut().unwrap() {
                    if m["key"] == "default.configured.audio.sink" {
                        m["value"]["name"] = "alsa_output.pci-0000_e6_00.3.HiFi__Speaker__sink.9".into();
                    }
                }
            }
        }
        let r = diagnose(&graph(&v.to_string()), &healthy_stack());
        let f = r.findings.iter().find(|f| f.kind == "remembered-gone").unwrap();
        let a = f.action.as_ref().unwrap();
        assert_eq!(
            a.args,
            vec!["alsa_output.pci-0000_e6_00.3.HiFi__Speaker__sink.9".to_string(), "audio_effect.t2-speakers".to_string()]
        );
        // An unplugged headset that the user chose stays remembered without a finding
        assert!(!renamed("bluez_output.00_11_22_33_44_55.1"));
        assert!(!renamed("alsa_output.pci-0000_e6_00.3.HiFi__Headphones__sink"));
    }

    #[test]
    fn stopped_wireplumber() {
        let g = graph(include_str!("../tests/fixtures/t2-healthy.json"));
        let mut s = healthy_stack();
        s.components.iter_mut().find(|c| c.name == "wireplumber").unwrap().procs.clear();
        let r = diagnose(&g, &s);
        assert_eq!(kinds(&r), vec!["wireplumber-stopped"]);
    }

    #[test]
    fn plain_names() {
        assert_eq!(literal_core("~alsa_output.*HiFi__Speaker__sink$"), "HiFi__Speaker__sink");
        let n = PwNode {
            props: [("application.name".to_string(), "PipeWire ALSA [no-such-program-x]".to_string())].into(),
            ..PwNode::default()
        };
        assert_eq!(app_title(&n), "no-such-program-x");
    }
}
