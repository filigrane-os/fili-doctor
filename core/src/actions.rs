//! The repair actions. Each one is a command of `fili-doctor` and a `ctl` verb of the window, runs only when asked, and is
//! written to ~/.local/state/filigrane/fili-doctor/actions.log with what it changed and the command that undoes it
//! (`fili-doctor undo` runs the last one). Nothing here needs root; the root actions of later domains (sv restart) need
//! --yes on the command line.
use crate::pw::Graph;
use crate::stack::{self, Stack};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

/// What an action did, for the user and for the log
#[derive(Debug, Default)]
pub struct Done {
    pub said: String,
    /// The command line (arguments of fili-doctor) that puts things back, when there is one
    pub undo: Vec<String>,
}

type Res = Result<Done, String>;

pub const VERBS: [&str; 9] = [
    "set-default",
    "unmute",
    "move-stream",
    "restart-sound",
    "stop-process",
    "set-profile",
    "forget-output",
    "remove-output",
    "undo",
];

pub fn run(verb: &str, args: &[String]) -> Res {
    if verb == "undo" {
        return undo();
    }
    let done = exec(verb, args)?;
    log(verb, args, &done);
    Ok(done)
}

// The action alone, not logged
fn exec(verb: &str, args: &[String]) -> Res {
    match verb {
        "set-default" => set_default(arg(args, 0)?),
        "unmute" => unmute(arg(args, 0)?),
        "move-stream" => move_stream(arg(args, 0)?, arg(args, 1)?),
        "restart-sound" => restart_sound(),
        "stop-process" => stop_process(args),
        "set-profile" => set_profile(arg(args, 0)?, arg(args, 1)?),
        "forget-output" => forget_output(arg(args, 0)?, arg(args, 1)?),
        "remove-output" => remove_output(arg(args, 0)?),
        _ => Err(format!("unknown action: {verb}")),
    }
}

fn arg(args: &[String], i: usize) -> Result<&str, String> {
    args.get(i).map(String::as_str).ok_or_else(|| "missing argument".to_string())
}

fn sh(prog: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(prog).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{prog}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("{prog} {}: {}", args.join(" "), if err.is_empty() { out.status.to_string() } else { err }));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn node_id(g: &Graph, name: &str) -> Result<u32, String> {
    g.by_name(name).map(|n| n.id).ok_or_else(|| format!("no output named {name}"))
}

fn set_default(name: &str) -> Res {
    let g = Graph::read()?;
    let id = node_id(&g, name)?;
    // A microphone is the default input, the rest the default output
    let input = g.by_name(name).is_some_and(|n| n.is_source());
    let (what, before) = if input { ("input", g.default_source.clone()) } else { ("output", g.default_sink.clone()) };
    sh("wpctl", &["set-default", &id.to_string()])?;
    let undo = if before.is_empty() || before == name { Vec::new() } else { vec!["set-default".into(), before.clone()] };
    Ok(Done { said: format!("default {what}: {name} (was {})", if before.is_empty() { "none" } else { &before }), undo })
}

fn unmute(name: &str) -> Res {
    let g = Graph::read()?;
    let n = g.by_name(name).ok_or_else(|| format!("no output named {name}"))?;
    let id = n.id.to_string();
    sh("wpctl", &["set-mute", &id, "0"])?;
    let mut said = format!("{name}: sound on");
    // At 0 it stays silent: a third of the way up, what wpctl calls 30 %
    if !n.volumes.is_empty() && n.volumes.iter().all(|v| *v <= 0.0001) {
        sh("wpctl", &["set-volume", &id, "0.3"])?;
        said.push_str(", volume 30 %");
    }
    Ok(Done { said, undo: Vec::new() })
}

fn move_stream(stream: &str, sink: &str) -> Res {
    let g = Graph::read()?;
    let sid: u32 = stream.parse().map_err(|_| format!("not a stream id: {stream}"))?;
    g.node(sid).filter(|n| n.is_output_stream()).ok_or_else(|| format!("no stream {stream}"))?;
    let d = g.by_name(sink).ok_or_else(|| format!("no output named {sink}"))?;
    // As pipewire-pulse does when an application is moved: the target by serial
    let serial = d.prop("object.serial");
    if serial.is_empty() {
        sh("pw-metadata", &["-n", "default", stream, "target.object", sink, "Spa:String"])?;
    } else {
        sh("pw-metadata", &["-n", "default", stream, "target.object", serial, "Spa:Id"])?;
    }
    Ok(Done { said: format!("stream {stream} sent to {sink}"), undo: Vec::new() })
}

fn guard_running() -> bool {
    fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        fs::read(e.path().join("cmdline")).is_ok_and(|c| c.split(|b| *b == 0).take(3).any(|a| a.ends_with(b"fili-audio-guard")))
    })
}

/// Kills WirePlumber (a stuck one ignores SIGTERM): fili-audio-guard starts it again, or this does when the guard is not
/// running. Waits for the new one to answer.
fn restart_sound() -> Res {
    let before: Vec<u32> =
        stack::components().into_iter().filter(|c| c.name == "wireplumber").flat_map(|c| c.procs).map(|p| p.pid).collect();
    for pid in &before {
        // SAFETY: a signal to a process of this user
        unsafe { libc::kill(*pid as i32, libc::SIGKILL) };
    }
    let guard = guard_running();
    let start = Instant::now();
    if !guard {
        thread::sleep(Duration::from_millis(300));
        Command::new("setsid")
            .args(["-f", "wireplumber"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("wireplumber: {e}"))?;
    }
    while start.elapsed() < Duration::from_secs(10) {
        thread::sleep(Duration::from_millis(250));
        let wp = stack::components().into_iter().find(|c| c.name == "wireplumber").map(|c| c.procs).unwrap_or_default();
        if wp.iter().any(|p| !before.contains(&p.pid)) && stack::wpctl_answers(Duration::from_secs(1)) == Some(true) {
            let by = if guard { "fili-audio-guard" } else { "fili-doctor" };
            return Ok(Done {
                said: format!("WirePlumber restarted (by {by}) in {:.1} s", start.elapsed().as_secs_f32()),
                undo: Vec::new(),
            });
        }
    }
    Err("WirePlumber did not come back within 10 s (see ~/.local/state/filigrane/logs/audio-guard.log)".into())
}

/// Stops processes of this user that are part of a sound stack or hold a sound card, nothing else
fn stop_process(args: &[String]) -> Res {
    if args.is_empty() {
        return Err("missing argument".into());
    }
    let comps = stack::components();
    let holders = stack::holders();
    let mut stopped = Vec::new();
    for a in args {
        let pid: u32 = a.parse().map_err(|_| format!("not a process id: {a}"))?;
        let sound = comps.iter().any(|c| c.procs.iter().any(|p| p.pid == pid)) || holders.iter().any(|h| h.pid == pid);
        if !sound {
            return Err(format!("process {pid} is not part of the sound stack"));
        }
        // SAFETY: signals to a process of this user that was just checked
        unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) && PathBuf::from(format!("/proc/{pid}")).exists() {
            thread::sleep(Duration::from_millis(100));
        }
        if PathBuf::from(format!("/proc/{pid}")).exists() {
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        }
        stopped.push(pid.to_string());
    }
    Ok(Done { said: format!("stopped process {}", stopped.join(", ")), undo: Vec::new() })
}

fn set_profile(device: &str, index: &str) -> Res {
    let g = Graph::read()?;
    let id: u32 = device.parse().map_err(|_| format!("not a device id: {device}"))?;
    let d = g.device(id).ok_or_else(|| format!("no sound device {device}"))?;
    let before = d.profile.as_ref().map(|p| p.index.to_string());
    sh("wpctl", &["set-profile", device, index])?;
    let name = d.profiles.iter().find(|p| p.index.to_string() == index).map(|p| p.name.clone()).unwrap_or_else(|| index.into());
    let undo = before.filter(|b| b != index).map(|b| vec!["set-profile".into(), device.into(), b]).unwrap_or_default();
    Ok(Done { said: format!("{}: profile {name}", d.description), undo })
}

/// The chosen output is gone for good: choose `keep` again so that WirePlumber remembers it instead, and forget the old
/// one in the memory of the output switch prompt of the shell
fn forget_output(old: &str, keep: &str) -> Res {
    let g = Graph::read()?;
    let id = node_id(&g, keep)?;
    sh("wpctl", &["set-default", &id.to_string()])?;
    let path = stack::state_dir().join("filigrane/audio-switch.json");
    let mut said = format!("forgot {old}, default output {keep}");
    if let Ok(text) = fs::read_to_string(&path)
        && let Ok(serde_json::Value::Object(mut m)) = serde_json::from_str::<serde_json::Value>(&text)
        && m.remove(old).is_some()
    {
        fs::write(&path, serde_json::Value::Object(m).to_string()).map_err(|e| format!("{}: {e}", path.display()))?;
        said.push_str(" (and its switch prompt choice)");
    }
    Ok(Done { said, undo: Vec::new() })
}

/// Unloads the module that made a virtual output (pipewire-pulse: `pactl load-module module-null-sink`)
fn remove_output(name: &str) -> Res {
    let g = Graph::read()?;
    let n = g.by_name(name).ok_or_else(|| format!("no output named {name}"))?;
    if !n.is_virtual_sink() {
        return Err(format!("{name} is not a virtual output"));
    }
    let module = n.prop("pulse.module.id");
    if module.is_empty() {
        return Err(format!("{name} was not made by a module of pipewire-pulse: close the program that made it"));
    }
    sh("pactl", &["unload-module", module])?;
    Ok(Done { said: format!("removed {name}"), undo: Vec::new() })
}

fn log_path() -> PathBuf {
    stack::state_dir().join("filigrane/fili-doctor/actions.log")
}

/// One line per action: "2026-12-14 12:00:00\tset-default x\tdefault output: x (was y)\tundo: set-default y"
fn log(verb: &str, args: &[String], d: &Done) {
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let line = format!("{}\t{} {}\t{}\tundo: {}\n", stamp(stack::now()), verb, args.join(" "), d.said, d.undo.join(" "));
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// The last action that can still be undone: what it was and the command that undoes it
fn pending_undo(text: &str) -> Option<(String, Vec<String>)> {
    let mut undone = 0;
    for line in text.lines().rev() {
        let mut f = line.split('\t');
        let (_, what, _, undo) = (f.next(), f.next().unwrap_or(""), f.next(), f.next().unwrap_or(""));
        if what.starts_with("undo") {
            undone += 1;
            continue;
        }
        let cmd: Vec<String> = undo.strip_prefix("undo:").unwrap_or("").split_whitespace().map(String::from).collect();
        if cmd.is_empty() {
            continue;
        }
        if undone > 0 {
            undone -= 1;
            continue;
        }
        return Some((what.trim().to_string(), cmd));
    }
    None
}

/// Runs the undo of the last action that has one (and that was not itself undone)
fn undo() -> Res {
    let (what, cmd) = pending_undo(&fs::read_to_string(log_path()).unwrap_or_default()).ok_or("nothing to undo")?;
    let d = exec(&cmd[0], &cmd[1..])?;
    let done = Done { said: format!("undid \"{what}\": {}", d.said), undo: Vec::new() };
    log("undo", &[], &done);
    Ok(done)
}

/// What `undo` would undo now, if anything
pub fn undoable() -> Option<String> {
    pending_undo(&fs::read_to_string(log_path()).unwrap_or_default()).map(|(what, _)| what)
}

/// One line of the actions log
#[derive(Clone, Debug, serde::Serialize)]
pub struct Entry {
    pub time: String,
    pub what: String,
    pub said: String,
    pub undo: String,
}

/// The last `n` actions, newest first
pub fn history(n: usize) -> Vec<Entry> {
    let text = fs::read_to_string(log_path()).unwrap_or_default();
    text.lines()
        .rev()
        .take(n)
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let get = |i: usize| f.get(i).copied().unwrap_or("").trim().to_string();
            Entry { time: get(0), what: get(1), said: get(2), undo: get(3).trim_start_matches("undo:").trim().to_string() }
        })
        .collect()
}

pub fn log_file() -> PathBuf {
    log_path()
}

pub fn stamp(t: i64) -> String {
    // SAFETY: localtime_r writes into the tm we own
    let tm = unsafe {
        let t = t as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// The finding `id` of a fresh check, and its action run
pub fn fix(id: &str) -> Res {
    let g = Graph::read()?;
    let s = Stack::read();
    let r = crate::sound::diagnose(&g, &s);
    let f = r.findings.iter().find(|f| f.id == id || f.kind == id).ok_or_else(|| format!("no finding {id} now"))?;
    let a = f.action.as_ref().ok_or_else(|| format!("{id}: no action for this finding"))?;
    run(&a.verb, &a.args)
}

#[cfg(test)]
mod tests {
    use super::pending_undo;

    #[test]
    fn undo_skips_what_was_undone() {
        let log = "t\tset-default a\tdefault a\tundo: set-default x\n\
                   t\tset-default b\tdefault b\tundo: set-default a\n\
                   t\trestart-sound \trestarted\tundo: \n\
                   t\tundo \tundid\tundo: \n";
        let (what, cmd) = pending_undo(log).unwrap();
        assert_eq!(what, "set-default a");
        assert_eq!(cmd, ["set-default", "x"]);
        assert!(pending_undo("t\tset-default a\td\tundo: set-default x\nt\tundo \tu\tundo: \n").is_none());
    }
}
