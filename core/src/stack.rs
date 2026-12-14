//! The sound stack around the graph: the processes (PipeWire, WirePlumber, pipewire-pulse) of this user and their state,
//! whether WirePlumber answers, the recent errors of the stack (log of fili-audio-guard), who holds the sound cards, and
//! the software effects the machine expects (node.software-dsp.rules of WirePlumber). Read-only.
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proc {
    pub pid: u32,
    /// Letter of /proc/PID/status: R, S, D, Z, T
    pub state: char,
    /// A SIGTERM or SIGKILL is pending: asked to stop, still there
    pub stop_pending: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Component {
    /// "pipewire", "wireplumber", "pipewire-pulse"
    pub name: String,
    /// Every process of this user, newest first: more than one is a second stack fighting for the cards
    pub procs: Vec<Proc>,
}

#[derive(Clone, Debug, Default)]
pub struct LogLine {
    /// Seconds since the epoch, when the line tells it
    pub time: Option<i64>,
    pub text: String,
}

/// A process that has a sound card open (/dev/snd/pcm*)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holder {
    pub pid: u32,
    pub program: String,
    pub device: String,
}

/// Software effects WirePlumber puts in front of a sink: a sink whose name matches `pattern` gets the filter of `path`,
/// which makes the sink `effect_sink` ("audio_effect.t2-speakers") and hides the original one
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DspRule {
    pub pattern: String,
    pub path: String,
    pub effect_sink: String,
    pub effect_output: String,
    pub description: String,
}

#[derive(Clone, Debug, Default)]
pub struct Stack {
    pub components: Vec<Component>,
    /// `wpctl status` answered within 2 s: Some(true); timed out: Some(false); no wpctl: None
    pub wireplumber_answers: Option<bool>,
    pub log: Vec<LogLine>,
    pub holders: Vec<Holder>,
    pub rules: Vec<DspRule>,
    /// The outputs WirePlumber remembers (default-nodes: the chosen one, then the history)
    pub remembered: Vec<String>,
    pub now: i64,
}

impl Stack {
    pub fn component(&self, name: &str) -> Option<&Component> {
        self.components.iter().find(|c| c.name == name)
    }

    /// Everything, from the live system
    pub fn read() -> Stack {
        let now = now();
        Stack {
            components: components(),
            wireplumber_answers: wpctl_answers(Duration::from_secs(2)),
            log: read_log(&state_dir().join("filigrane/logs/audio-guard.log"), now),
            holders: holders(),
            rules: dsp_rules(),
            remembered: remembered(&state_dir().join("wireplumber/default-nodes")),
            now,
        }
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn state_dir() -> PathBuf {
    env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var("HOME").unwrap_or_default()).join(".local/state"))
}

fn uid() -> u32 {
    // SAFETY: getuid cannot fail
    unsafe { libc::getuid() }
}

// The processes of this user: (pid, argv, status text, start time in ticks)
fn own_procs() -> Vec<(u32, Vec<String>, String, u64)> {
    let me = uid();
    let mut out = Vec::new();
    for e in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let dir = e.path();
        let Ok(status) = fs::read_to_string(dir.join("status")) else { continue };
        let owner = field(&status, "Uid:").split_whitespace().next().and_then(|s| s.parse::<u32>().ok());
        if owner != Some(me) {
            continue;
        }
        let argv: Vec<String> = fs::read(dir.join("cmdline"))
            .unwrap_or_default()
            .split(|b| *b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        // Field 22 of stat, after the command name in parentheses (which may hold spaces)
        let start = fs::read_to_string(dir.join("stat"))
            .ok()
            .and_then(|s| s.rsplit_once(')').map(|(_, r)| r.split_whitespace().nth(19).and_then(|v| v.parse().ok()).unwrap_or(0)))
            .unwrap_or(0);
        out.push((pid, argv, status, start));
    }
    out
}

fn field<'a>(status: &'a str, key: &str) -> &'a str {
    status.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").trim()
}

/// Which component a command line is: the program by name or path, or the script of an interpreter; pipewire-pulse is
/// also "pipewire -c pipewire-pulse.conf"
pub fn component_of(argv: &[String]) -> Option<&'static str> {
    let base = |s: &str| s.rsplit('/').next().unwrap_or("").to_string();
    let prog = argv.first().map(|a| base(a))?;
    let prog = if matches!(prog.as_str(), "sh" | "bash" | "dash") { argv.get(1).map(|a| base(a))? } else { prog };
    match prog.as_str() {
        "wireplumber" => Some("wireplumber"),
        "pipewire-pulse" => Some("pipewire-pulse"),
        "pipewire" if argv.iter().any(|a| a.contains("pipewire-pulse.conf")) => Some("pipewire-pulse"),
        "pipewire" if argv.len() == 1 => Some("pipewire"),
        _ => None,
    }
}

pub fn components() -> Vec<Component> {
    let mut found: BTreeMap<&str, Vec<(u64, Proc)>> = BTreeMap::new();
    for (pid, argv, status, start) in own_procs() {
        let Some(name) = component_of(&argv) else { continue };
        let pending = |k: &str| u64::from_str_radix(field(&status, k), 16).unwrap_or(0);
        // SIGKILL is signal 9 (bit 8), SIGTERM signal 15 (bit 14)
        let stop = (pending("SigPnd:") | pending("ShdPnd:")) & (1 << 8 | 1 << 14) != 0;
        let state = field(&status, "State:").chars().next().unwrap_or('?');
        found.entry(name).or_default().push((start, Proc { pid, state, stop_pending: stop }));
    }
    ["pipewire", "wireplumber", "pipewire-pulse"]
        .iter()
        .map(|n| {
            let mut procs = found.remove(n).unwrap_or_default();
            procs.sort_by(|a, b| b.0.cmp(&a.0));
            Component { name: n.to_string(), procs: procs.into_iter().map(|(_, p)| p).collect() }
        })
        .collect()
}

/// Whether WirePlumber answers: `wpctl status` goes through it, a stuck one never replies
pub fn wpctl_answers(limit: Duration) -> Option<bool> {
    let mut child = Command::new("wpctl").arg("status").stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Some(s.success()),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Some(false);
            }
        }
    }
}

/// The last lines of the log of fili-audio-guard (with the stderr of what it restarted), with their time when it can be
/// read: "2026-12-14 11:41:02 …" from the guard, "E 11:41:02.123 …" from WirePlumber and PipeWire (time of day only:
/// taken as today, or yesterday if that would be in the future)
pub fn read_log(path: &Path, now: i64) -> Vec<LogLine> {
    let Ok(mut f) = fs::File::open(path) else { return Vec::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)));
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = text.lines().collect();
    if len > 64 * 1024 && !lines.is_empty() {
        lines.remove(0);
    }
    let start = lines.len().saturating_sub(400);
    lines[start..].iter().map(|l| LogLine { time: line_time(l, now), text: l.to_string() }).collect()
}

pub(crate) fn line_time(line: &str, now: i64) -> Option<i64> {
    let num = |s: &str| s.parse::<i32>().ok();
    let b = line.as_bytes();
    // "YYYY-MM-DD HH:MM:SS"
    if b.len() >= 19 && b[4] == b'-' && b[7] == b'-' && b[10] == b' ' && b[13] == b':' {
        let (y, mo, d) = (num(&line[0..4])?, num(&line[5..7])?, num(&line[8..10])?);
        let (h, mi, s) = (num(&line[11..13])?, num(&line[14..16])?, num(&line[17..19])?);
        return local(y, mo, d, h, mi, s);
    }
    // "E HH:MM:SS.ffffff"
    if b.len() >= 10 && b[1] == b' ' && b[4] == b':' && b[7] == b':' && b"EWNIDT".contains(&b[0]) {
        let (h, mi, s) = (num(&line[2..4])?, num(&line[5..7])?, num(&line[8..10])?);
        let (y, mo, d) = today(now);
        let t = local(y, mo, d, h, mi, s)?;
        return Some(if t > now + 60 { t - 86400 } else { t });
    }
    None
}

fn today(now: i64) -> (i32, i32, i32) {
    // SAFETY: localtime_r writes into the tm we own
    unsafe {
        let t = now as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
    }
}

fn local(y: i32, mo: i32, d: i32, h: i32, mi: i32, s: i32) -> Option<i64> {
    // SAFETY: mktime reads and normalises the tm we own
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = y - 1900;
        tm.tm_mon = mo - 1;
        tm.tm_mday = d;
        tm.tm_hour = h;
        tm.tm_min = mi;
        tm.tm_sec = s;
        tm.tm_isdst = -1;
        let t = libc::mktime(&mut tm);
        if t == -1 { None } else { Some(t as i64) }
    }
}

/// Processes of this user that hold a sound card open (the others cannot be read, and are named "another user" by the
/// finding when the card is busy and none of ours holds it)
pub fn holders() -> Vec<Holder> {
    let mut out = Vec::new();
    for (pid, argv, _, _) in own_procs() {
        let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else { continue };
        for fd in fds.flatten() {
            let Ok(target) = fs::read_link(fd.path()) else { continue };
            let t = target.to_string_lossy();
            if let Some(dev) = t.strip_prefix("/dev/snd/").filter(|d| d.starts_with("pcm")) {
                let program = argv.first().map(|a| a.rsplit('/').next().unwrap_or(a).to_string()).unwrap_or_default();
                let h = Holder { pid, program, device: dev.to_string() };
                if !out.contains(&h) {
                    out.push(h);
                }
            }
        }
    }
    out
}

/// The `node.software-dsp.rules` of the WirePlumber configuration (system, then user), with the names their filter gives
pub fn dsp_rules() -> Vec<DspRule> {
    let mut dirs =
        vec![PathBuf::from("/usr/share/wireplumber/wireplumber.conf.d"), PathBuf::from("/etc/wireplumber/wireplumber.conf.d")];
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var("HOME").unwrap_or_default()).join(".config"));
    dirs.push(config.join("wireplumber/wireplumber.conf.d"));
    let mut out = Vec::new();
    for d in dirs {
        let mut files: Vec<PathBuf> = fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        for f in files {
            let Ok(text) = fs::read_to_string(&f) else { continue };
            for mut r in parse_dsp_rules(&text) {
                let filter = fs::read_to_string(&r.path).unwrap_or_default();
                r.effect_sink = filter_name(&filter, "capture.props");
                r.effect_output = filter_name(&filter, "playback.props");
                r.description = quoted_after(&filter, "\"node.description\"").unwrap_or_default();
                out.push(r);
            }
        }
    }
    out
}

/// The rules of one configuration file (SPA-JSON, read loosely: each `node.name = "~…"` followed by its `filter-path`)
pub fn parse_dsp_rules(text: &str) -> Vec<DspRule> {
    let Some(start) = text.find("node.software-dsp.rules") else { return Vec::new() };
    let body = &text[start..];
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("node.name") {
        rest = &rest[i + "node.name".len()..];
        let Some(pattern) = quoted_after(rest, "") else { break };
        let Some(path) = rest.find("filter-path").and_then(|j| quoted_after(&rest[j..], "filter-path")) else { break };
        out.push(DspRule { pattern, path, ..DspRule::default() });
        let Some(j) = rest.find("filter-path") else { break };
        rest = &rest[j + 1..];
    }
    out
}

// The first "string" after `key` in `text`
fn quoted_after(text: &str, key: &str) -> Option<String> {
    let at = text.find(key)? + key.len();
    let rest = &text[at..];
    let a = rest.find('"')? + 1;
    let b = rest[a..].find('"')? + a;
    Some(rest[a..b].to_string())
}

// node.name inside the `"capture.props": { … }` or `"playback.props"` block of a filter-chain file
fn filter_name(text: &str, block: &str) -> String {
    text.find(block).and_then(|i| quoted_after(&text[i..], "\"node.name\"")).unwrap_or_default()
}

/// Whether a WirePlumber match value accepts a name: "~REGEX" (only ., .*, ^, $ and \x, which is what rules use) or a
/// plain name
pub fn matches(pattern: &str, name: &str) -> bool {
    let Some(re) = pattern.strip_prefix('~') else { return pattern == name };
    let anchored = re.starts_with('^');
    let re = re.trim_start_matches('^');
    let toks = tokens(re);
    if anchored {
        return here(&toks, name.as_bytes());
    }
    (0..=name.len()).any(|i| here(&toks, &name.as_bytes()[i..]))
}

#[derive(Clone, Copy, Debug)]
enum Tok {
    Byte(u8),
    Any,
    AnyRun,
    End,
}

fn tokens(re: &str) -> Vec<Tok> {
    let b = re.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() => {
                out.push(Tok::Byte(b[i + 1]));
                i += 1;
            }
            b'.' if b.get(i + 1) == Some(&b'*') => {
                out.push(Tok::AnyRun);
                i += 1;
            }
            b'.' => out.push(Tok::Any),
            b'$' if i + 1 == b.len() => out.push(Tok::End),
            c => out.push(Tok::Byte(c)),
        }
        i += 1;
    }
    out
}

fn here(toks: &[Tok], s: &[u8]) -> bool {
    match toks.first() {
        None => true,
        Some(Tok::End) => s.is_empty(),
        Some(Tok::Any) => !s.is_empty() && here(&toks[1..], &s[1..]),
        Some(Tok::Byte(c)) => s.first() == Some(c) && here(&toks[1..], &s[1..]),
        Some(Tok::AnyRun) => (0..=s.len()).any(|i| here(&toks[1..], &s[i..])),
    }
}

/// default-nodes of WirePlumber: the chosen output then the history (default.configured.audio.sink, .0, .1…)
pub fn remembered(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    parse_remembered(&text)
}

pub fn parse_remembered(text: &str) -> Vec<String> {
    let mut items: Vec<(i64, String)> = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter_map(|(k, v)| {
            let rest = k.strip_prefix("default.configured.audio.sink")?;
            let rank = if rest.is_empty() { -1 } else { rest.strip_prefix('.')?.parse().ok()? };
            Some((rank, v.trim().to_string()))
        })
        .collect();
    items.sort();
    items.into_iter().map(|(_, v)| v).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wireplumber_patterns() {
        let p = "~alsa_output.*HiFi__Speaker__sink$";
        assert!(matches(p, "alsa_output.pci-0000_e6_00.3.HiFi__Speaker__sink"));
        // Today's renamed node no longer matches: the effects are not put back
        assert!(!matches(p, "alsa_output.pci-0000_e6_00.3.HiFi__Speaker__sink.9"));
        assert!(!matches(p, "bluez_output.x"));
        assert!(matches("fili_film", "fili_film"));
        assert!(matches("~^bluez_", "bluez_output.1"));
        assert!(!matches("~^bluez_", "x.bluez_output"));
    }

    #[test]
    fn reads_the_rule_of_the_mac_t2() {
        let conf = r#"node.software-dsp.rules = [
  { matches = [ { node.name = "~alsa_output.*HiFi__Speaker__sink$" } ]
    actions = { create-filter = { filter-path = "/usr/share/t2-audio/speakers-j293.json" hide-parent = true } } } ]"#;
        let r = parse_dsp_rules(conf);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].pattern, "~alsa_output.*HiFi__Speaker__sink$");
        assert_eq!(r[0].path, "/usr/share/t2-audio/speakers-j293.json");
        let filter = r#"{ "node.description": "MacBook Pro speakers", "capture.props": { "node.name": "audio_effect.t2-speakers" },
            "playback.props": { "node.name": "effect_output.t2-speakers", "target.object": "x" } }"#;
        assert_eq!(filter_name(filter, "capture.props"), "audio_effect.t2-speakers");
        assert_eq!(filter_name(filter, "playback.props"), "effect_output.t2-speakers");
    }

    #[test]
    fn command_lines() {
        let v = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(component_of(&v("/usr/bin/pipewire")), Some("pipewire"));
        assert_eq!(component_of(&v("pipewire -c pipewire-pulse.conf")), Some("pipewire-pulse"));
        assert_eq!(component_of(&v("wireplumber")), Some("wireplumber"));
        assert_eq!(component_of(&v("/usr/bin/pipewire -c other.conf")), None);
        assert_eq!(component_of(&v("vim wireplumber")), None);
    }

    #[test]
    fn remembered_outputs_in_order() {
        let t = "[default-nodes]\ndefault.configured.audio.sink=a\ndefault.configured.audio.sink.1=c\n\
                 default.configured.audio.sink.0=b\ndefault.configured.audio.source=m\n";
        assert_eq!(parse_remembered(t), vec!["a", "b", "c"]);
    }

    #[test]
    fn log_times() {
        let now = local(2026, 12, 14, 12, 0, 0).unwrap();
        assert_eq!(line_time("2026-12-14 11:41:02 restarted wireplumber", now), Some(now - 1138));
        assert_eq!(line_time("E 11:41:02.123456 spa.alsa: hw:Audio: Device or resource busy", now), Some(now - 1138));
        // A time of day later than now is yesterday's
        assert_eq!(line_time("E 13:00:00.000000 x", now), Some(now + 3600 - 86400));
        assert_eq!(line_time("[35:34:10.785] INFO Camera", now), None);
    }
}
