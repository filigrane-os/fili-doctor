//! The repair actions. Each one is a command of `fili-doctor` and a `ctl` verb of the window, runs only when asked, and is
//! written to ~/.local/state/filigrane/fili-doctor/actions.log with what it changed and the command that undoes it
//! (`fili-doctor undo` runs the last one). The root actions (`ROOT`: sudo sv restart) need --yes on the command line and
//! a confirmation in the window.
use crate::pw::Graph;
use crate::stack::{self, Stack};
use std::io::Write;
use std::path::{Path, PathBuf};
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

pub const VERBS: [&str; 31] = [
    "set-default",
    "unmute",
    "move-stream",
    "restart-sound",
    "stop-process",
    "set-profile",
    "forget-output",
    "remove-output",
    "undo",
    "wifi-connect",
    "wifi-reconnect",
    "wifi-power",
    "wifi-power-save",
    "unblock-wifi",
    "restart-iwd",
    "bt-connect",
    "bt-disconnect",
    "bt-reconnect",
    "bt-power",
    "unblock-bluetooth",
    "restart-bluetoothd",
    "power-limit",
    "quit-process",
    "restart-fans",
    "printer-resume",
    "printer-accept",
    "printer-default",
    "printer-test",
    "job-cancel",
    "job-release",
    "restart-print-service",
];

/// The actions that run a command as root, with that command
pub fn root_command(verb: &str, args: &[String]) -> Option<String> {
    let first = args.first().map(String::as_str).unwrap_or("?");
    match verb {
        "restart-iwd" => Some("sudo sv restart iwd".into()),
        "restart-bluetoothd" => Some("sudo sv restart bluetoothd".into()),
        "restart-print-service" if crate::printing::PRINT_SERVICES.contains(&first) => Some(format!("sudo sv restart {first}")),
        // Another name is refused before sudo (restart_fans)
        "restart-fans" if crate::power::FAN_SERVICES.contains(&first) => Some(format!("sudo sv restart {first}")),
        "power-limit" => Some(format!(
            "echo {first} | sudo tee {}",
            crate::power::limit_file().map(|p| p.display().to_string()).unwrap_or_else(|| "(no power limit)".into())
        )),
        _ => None,
    }
}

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
        "wifi-connect" => wifi_connect(arg(args, 0)?),
        "wifi-reconnect" => wifi_reconnect(),
        "wifi-power" => wifi_power(arg(args, 0)?),
        "wifi-power-save" => wifi_power_save(arg(args, 0)?),
        "unblock-wifi" => unblock("wlan", "wifi"),
        "restart-iwd" => restart_service("iwd"),
        "bt-connect" => bt_connect(arg(args, 0)?),
        "bt-disconnect" => bt_disconnect(arg(args, 0)?),
        "bt-reconnect" => bt_reconnect(arg(args, 0)?),
        "bt-power" => bt_power(arg(args, 0)?),
        "unblock-bluetooth" => unblock("bluetooth", "Bluetooth"),
        "restart-bluetoothd" => restart_service("bluetoothd"),
        "power-limit" => power_limit(arg(args, 0)?),
        "quit-process" => quit_process(arg(args, 0)?),
        "restart-fans" => restart_fans(arg(args, 0)?),
        "printer-resume" => printer(arg(args, 0)?, "cupsenable", &[], "resumed"),
        "printer-accept" => printer(arg(args, 0)?, "cupsaccept", &[], "takes jobs again"),
        "printer-default" => printer_default(arg(args, 0)?),
        "printer-test" => printer_test(arg(args, 0)?),
        "job-cancel" => job(arg(args, 0)?, "cancel", &[], "canceled"),
        "job-release" => job(arg(args, 0)?, "lp", &["-H", "resume"], "released"),
        "restart-print-service" => {
            let name = arg(args, 0)?;
            if !crate::printing::PRINT_SERVICES.contains(&name) {
                return Err(format!("{name} is not a print service"));
            }
            restart_service(name)
        }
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

// ---- Wi-Fi (iwd, through iwctl) ------------------------------------------------------------------------------------

/// The Wi-Fi interface iwd runs, and the network it is on
fn station() -> Result<(String, String), String> {
    let o = crate::dbus::objects("net.connman.iwd").ok_or("iwd is not running")?;
    let (path, d) = crate::dbus::with(&o, "net.connman.iwd.Device")
        .into_iter()
        .find(|(_, p)| crate::dbus::text(p, "Mode") == "station")
        .ok_or("iwd sees no Wi-Fi card")?;
    let net = o
        .get(path)
        .and_then(|i| i.get("net.connman.iwd.Station"))
        .and_then(|s| s.get("ConnectedNetwork"))
        .and_then(|v| v.as_str())
        .and_then(|n| o.get(n))
        .and_then(|i| i.get("net.connman.iwd.Network"))
        .map(|p| crate::dbus::text(p, "Name"))
        .unwrap_or_default();
    Ok((crate::dbus::text(d, "Name"), net))
}

/// Waits until the Wi-Fi is on `net` and has an address
fn wait_connected(net: &str, start: Instant) -> Res {
    while start.elapsed() < Duration::from_secs(20) {
        thread::sleep(Duration::from_millis(500));
        let n = crate::wifi::Net::read();
        let on = n.station.as_ref().is_some_and(|s| s.state == "connected" && s.network == net);
        if let (true, Some(a)) = (on, n.addresses.first()) {
            return Ok(Done {
                said: format!("connected to {net} in {:.1} s, address {}", start.elapsed().as_secs_f32(), a.ip),
                undo: Vec::new(),
            });
        }
    }
    Err(format!("not connected to {net} after 20 s"))
}

fn wifi_connect(net: &str) -> Res {
    let (dev, _) = station()?;
    let start = Instant::now();
    sh("timeout", &["20", "iwctl", "station", &dev, "connect", net])?;
    wait_connected(net, start)
}

/// Leaves the network and joins it again: a new address (lease) and new name servers
fn wifi_reconnect() -> Res {
    let (dev, net) = station()?;
    let net = if net.is_empty() {
        crate::wifi::Net::read().nearby.into_iter().find(|s| s.known).map(|s| s.name).ok_or("no known network in range")?
    } else {
        net
    };
    let start = Instant::now();
    let _ = sh("timeout", &["10", "iwctl", "station", &dev, "disconnect"]);
    sh("timeout", &["20", "iwctl", "station", &dev, "connect", &net])?;
    wait_connected(&net, start)
}

fn wifi_power(on: &str) -> Res {
    if on != "on" && on != "off" {
        return Err("wifi-power on|off".into());
    }
    let (dev, _) = station()?;
    sh("timeout", &["10", "iwctl", "device", &dev, "set-property", "Powered", on])?;
    let back = if on == "on" { "off" } else { "on" };
    Ok(Done { said: format!("Wi-Fi turned {on}"), undo: vec!["wifi-power".into(), back.into()] })
}

fn wifi_power_save(on: &str) -> Res {
    let (dev, _) = station()?;
    sh("iw", &["dev", &dev, "set", "power_save", on])?;
    Ok(Done { said: format!("Wi-Fi power saving {on}"), undo: Vec::new() })
}

/// Lifts the software block of a radio (rfkill): wlan or bluetooth
fn unblock(kind: &str, name: &str) -> Res {
    sh("rfkill", &["unblock", kind])?;
    Ok(Done { said: format!("{name} radio unblocked"), undo: Vec::new() })
}

/// Restarts a system service through sudo sv (iwd, bluetoothd): root, asked first
fn restart_service(sv: &str) -> Res {
    let start = Instant::now();
    sh("sudo", &["-n", "sv", "restart", sv])?;
    Ok(Done { said: format!("{sv} restarted in {:.1} s", start.elapsed().as_secs_f32()), undo: Vec::new() })
}

/// Writes the long-term power limit (µW) through sudo tee: root, asked first; lasts until the next start
fn power_limit(uw: &str) -> Res {
    let to: u64 = uw.parse().map_err(|_| format!("not a power in µW: {uw}"))?;
    let file = crate::power::limit_file().ok_or("this computer has no power limit to set")?;
    let max = fs::read_to_string(
        file.with_file_name(file.file_name().and_then(|n| n.to_str()).unwrap_or("").replace("_power_limit_uw", "_max_power_uw")),
    )
    .ok()
    .and_then(|t| t.trim().parse::<u64>().ok())
    .filter(|m| *m > 0);
    if to < 1_000_000 || max.is_some_and(|m| to > m) {
        return Err(format!("{uw} µW is outside what this processor takes"));
    }
    let before = fs::read_to_string(&file).unwrap_or_default().trim().to_string();
    let mut child = Command::new("sudo")
        .args(["-n", "tee", &file.to_string_lossy()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("sudo: {e}"))?;
    if let Some(mut i) = child.stdin.take() {
        let _ = writeln!(i, "{to}");
    }
    let out = child.wait_with_output().map_err(|e| format!("sudo: {e}"))?;
    if !out.status.success() {
        return Err(format!("sudo tee: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let w = |v: &str| v.parse::<u64>().map(|v| format!("{} W", v / 1_000_000)).unwrap_or_else(|_| v.to_string());
    Ok(Done {
        said: format!("power limit: {} (was {}), until the next start", w(&to.to_string()), w(&before)),
        undo: if before.is_empty() { Vec::new() } else { vec!["power-limit".into(), before] },
    })
}

/// Closes a program of this user (SIGTERM, then SIGKILL after 3 s)
fn quit_process(pid: &str) -> Res {
    use std::os::unix::fs::MetadataExt;
    let pid: u32 = pid.parse().map_err(|_| format!("not a process id: {pid}"))?;
    let dir = PathBuf::from(format!("/proc/{pid}"));
    let meta = fs::metadata(&dir).map_err(|_| format!("no process {pid}"))?;
    // SAFETY: getuid has no failure mode
    if meta.uid() != unsafe { libc::getuid() } || pid <= 1 {
        return Err(format!("process {pid} belongs to another user"));
    }
    let name = fs::read_to_string(dir.join("comm")).unwrap_or_default().trim().to_string();
    // SAFETY: a signal to a process of this user that was just checked
    unsafe { libc::kill(pid as i32, libc::SIGTERM) };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) && dir.exists() {
        thread::sleep(Duration::from_millis(100));
    }
    if dir.exists() {
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    }
    Ok(Done { said: format!("{name} ({pid}) closed"), undo: Vec::new() })
}

/// Restarts the program that drives the fans (one of power::FAN_SERVICES, never another service)
fn restart_fans(name: &str) -> Res {
    if !crate::power::FAN_SERVICES.contains(&name) {
        return Err(format!("{name} is not a fan service"));
    }
    restart_service(name)
}

/// A queue CUPS knows (never a name made up)
fn known_queue(name: &str) -> Result<(), String> {
    if crate::printing::queue_names().iter().any(|q| q == name) { Ok(()) } else { Err(format!("no printer named {name}")) }
}

/// cupsenable / cupsaccept NAME: as the user (CUPS lets the lpadmin group do it)
fn printer(name: &str, prog: &str, extra: &[&str], said: &str) -> Res {
    known_queue(name)?;
    let mut a: Vec<&str> = extra.to_vec();
    a.push(name);
    sh(prog, &a)?;
    Ok(Done { said: format!("{name} {said}"), undo: Vec::new() })
}

/// The default printer of this user (lpoptions -d), undone back to the one before
fn printer_default(name: &str) -> Res {
    known_queue(name)?;
    let before = sh("lpstat", &["-d"]).ok().and_then(|t| crate::printing::default_of(&t));
    sh("lpoptions", &["-d", name])?;
    Ok(Done {
        said: format!("default printer: {name}{}", before.as_ref().map(|b| format!(" (was {b})")).unwrap_or_default()),
        undo: before.filter(|b| b != name).map(|b| vec!["printer-default".into(), b]).unwrap_or_default(),
    })
}

/// CUPS's own test page, one sheet
fn printer_test(name: &str) -> Res {
    known_queue(name)?;
    let page = ["/usr/share/cups/data/testprint", "/usr/local/share/cups/data/testprint"]
        .into_iter()
        .find(|p| Path::new(p).exists())
        .ok_or("CUPS's test page is not installed")?;
    let out = sh("lp", &["-d", name, "-t", "Synoptique test page", page])?;
    Ok(Done { said: format!("test page sent to {name}: {}", out.trim()), undo: Vec::new() })
}

/// cancel ID / lp -i ID -H resume
fn job(id: &str, prog: &str, extra: &[&str], said: &str) -> Res {
    let n: u32 = id.parse().map_err(|_| format!("not a job number: {id}"))?;
    let n = n.to_string();
    let mut a: Vec<&str> = if prog == "lp" { vec!["-i", &n] } else { vec![&n] };
    a.extend_from_slice(extra);
    sh(prog, &a)?;
    Ok(Done { said: format!("job {n} {said}"), undo: Vec::new() })
}

/// A Bluetooth address as bluetoothctl takes it (never an option or a path)
fn bt_address(a: &str) -> Result<&str, String> {
    let ok = a.len() == 17 && a.split(':').all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()));
    if ok { Ok(a) } else { Err(format!("not a Bluetooth address: {a}")) }
}

fn bt_name(addr: &str) -> String {
    crate::bluetooth::Bt::read().devices.into_iter().find(|d| d.address == addr).map(|d| d.name).unwrap_or_else(|| addr.into())
}

fn bt_connect(addr: &str) -> Res {
    let addr = bt_address(addr)?;
    sh("timeout", &["20", "bluetoothctl", "connect", addr])?;
    Ok(Done { said: format!("{} connected", bt_name(addr)), undo: vec!["bt-disconnect".into(), addr.into()] })
}

fn bt_disconnect(addr: &str) -> Res {
    let addr = bt_address(addr)?;
    sh("timeout", &["10", "bluetoothctl", "disconnect", addr])?;
    Ok(Done { said: format!("{} disconnected", bt_name(addr)), undo: vec!["bt-connect".into(), addr.into()] })
}

fn bt_reconnect(addr: &str) -> Res {
    let addr = bt_address(addr)?;
    let _ = sh("timeout", &["10", "bluetoothctl", "disconnect", addr]);
    thread::sleep(Duration::from_secs(2));
    sh("timeout", &["20", "bluetoothctl", "connect", addr])?;
    Ok(Done { said: format!("{} connected again", bt_name(addr)), undo: Vec::new() })
}

fn bt_power(on: &str) -> Res {
    if on != "on" && on != "off" {
        return Err("bt-power on|off".into());
    }
    sh("timeout", &["10", "bluetoothctl", "power", on])?;
    let back = if on == "on" { "off" } else { "on" };
    Ok(Done { said: format!("Bluetooth turned {on}"), undo: vec!["bt-power".into(), back.into()] })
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
    let a = repair_of(id)?;
    run(&a.verb, &a.args)
}

/// The action of the finding `id` (or kind) of a fresh check of every domain
pub fn repair_of(id: &str) -> Result<crate::model::Action, String> {
    let mut all = crate::wifi::check(true).findings;
    all.extend(crate::bluetooth::check().findings);
    all.extend(crate::power::check().findings);
    all.extend(crate::printing::check().findings);
    all.extend(crate::calls::check().findings);
    if let Ok(g) = Graph::read() {
        all.extend(crate::sound::diagnose(&g, &Stack::read()).findings);
    }
    let f = all.iter().find(|f| f.id == id || f.kind == id).ok_or_else(|| format!("no finding {id} now"))?;
    let a = f.action.clone().ok_or_else(|| format!("{id}: no action for this finding"))?;
    if !a.blocked.is_empty() {
        return Err(a.blocked);
    }
    Ok(a)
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
