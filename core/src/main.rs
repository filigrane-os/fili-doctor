// Synoptique (fili-doctor): the system as live diagrams, the broken link marked in plain words, and the action that
// repairs it (README.md).
// fili-doctor [--domain sound] | ctl ...         the window, or a command to it: fili-doctor-window, next to this program
// fili-doctor check [DOMAIN] [--json]             the findings; exit 0 healthy, 1 finding, 2 cannot check
//                     [--incident]               and the most serious one as an incident (fili-incident system sound),
//                                                with "Repair" (shell/incident/fili-doctor.toml); fili-audio-guard
// fili-doctor graph [DOMAIN] [--json]             the diagram the window draws (nodes, columns, links, states)
// fili-doctor fix FINDING [--yes]                runs the action of a finding (its id or kind, from check)
// fili-doctor ACTION ARGS...                     set-default NAME | unmute NAME | move-stream ID SINK | restart-sound
//                                                | stop-process PID... | set-profile DEVICE INDEX | forget-output OLD KEEP
//                                                | remove-output NAME | undo
// fili-doctor log                                the actions run, with how to undo them
// fili-doctor recent [DOMAIN] [--json]           what happened in the last 7 days (restarts, drops, wake-ups, changes)
use fili_doctor::model::{Report, State};
use fili_doctor::{actions, bluetooth, calls, history, power, printing, sound, wifi};
use std::os::unix::process::CommandExt;
use std::{env, fs, process};

const USAGE: &str = "usage: fili-doctor [--domain sound] [--no-header] [--no-footer]     open the window
       fili-doctor ctl [--pid PID] action NAME [ARG] | state | actions
       fili-doctor check [DOMAIN] [--json] [--incident]  what is wrong (exit 0 healthy, 1 finding); --incident: notify it
       fili-doctor graph [DOMAIN] [--json]       the diagram
       fili-doctor fix FINDING [--yes]          run the action of a finding
       fili-doctor set-default NAME | unmute NAME | move-stream STREAM-ID SINK | restart-sound | stop-process PID...
                   | set-profile DEVICE-ID INDEX | forget-output OLD KEEP | remove-output NAME | undo
                   | power-limit MICROWATTS | quit-process PID | restart-fans SERVICE
                   | printer-resume|printer-accept|printer-default|printer-test QUEUE | job-cancel|job-release ID
                   | restart-print-service SERVICE
       fili-doctor log                          the actions run, and how to undo them
       fili-doctor recent [DOMAIN] [--json]     the last 7 days: restarts, drops, connections, wake-ups, changes
domains: sound (default), wifi, bluetooth, power, printing, calls";

fn main() {
    // `fili-doctor check | head` ends quietly
    // SAFETY: default disposition, before any thread
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    let code = match args.first().map(String::as_str) {
        None | Some("ctl") => window(&args),
        Some("-V" | "--version") => {
            println!("fili-doctor {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("check") => check(&rest),
        Some("recent") => recent(&rest),
        Some("graph") => graph(&rest),
        Some("fix") => fix(&rest),
        Some("log") => {
            let path = actions::log_file();
            print!("{}", fs::read_to_string(path).unwrap_or_default());
            0
        }
        Some(v) if actions::VERBS.contains(&v) => {
            let a: Vec<String> = rest.iter().filter(|a| *a != "--yes").cloned().collect();
            if !allowed(v, &rest, &a) {
                process::exit(2);
            }
            act(v, &a)
        }
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            0
        }
        Some(a) if a.starts_with("--") => window(&args),
        _ => {
            eprintln!("{USAGE}");
            2
        }
    };
    process::exit(code);
}

// The window is another program: this one never loads Qt. Only returns on failure
fn window(args: &[String]) -> i32 {
    let here = env::current_exe().ok().map(|p| p.with_file_name("fili-doctor-window")).filter(|p| p.exists());
    let e = process::Command::new(here.unwrap_or_else(|| "fili-doctor-window".into())).args(args).exec();
    eprintln!("fili-doctor: cannot open the window (fili-doctor-window): {e}");
    1
}

/// The domain named on the command line (sound by default), and --json
fn domain(args: &[String]) -> Result<(&'static str, bool), i32> {
    let json = args.iter().any(|a| a == "--json");
    match args.iter().find(|a| !a.starts_with("--")).map(String::as_str) {
        None | Some("sound") => Ok(("sound", json)),
        Some("wifi") => Ok(("wifi", json)),
        Some("bluetooth" | "bt") => Ok(("bluetooth", json)),
        Some("power" | "heat") => Ok(("power", json)),
        Some("printing" | "print" | "printer") => Ok(("printing", json)),
        Some("calls" | "call" | "camera" | "mic" | "screen") => Ok(("calls", json)),
        Some(d) => {
            eprintln!("fili-doctor: unknown domain {d}\n{USAGE}");
            Err(2)
        }
    }
}

/// A check of one domain; the command line always runs the tests that send something (ping, name lookup)
fn report(domain: &str) -> Result<Report, i32> {
    match domain {
        "wifi" => Ok(wifi::check(true)),
        "bluetooth" => Ok(bluetooth::check()),
        "power" => Ok(power::check()),
        "printing" => Ok(printing::check()),
        "calls" => Ok(calls::check()),
        _ => sound::check().map_err(|e| {
            eprintln!("fili-doctor: {e}");
            2
        }),
    }
}

fn check(args: &[String]) -> i32 {
    let (domain, json) = match domain(args) {
        Ok(j) => j,
        Err(c) => return c,
    };
    let r = match report(domain) {
        Ok(r) => r,
        Err(c) => return c,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&r.findings).unwrap_or_default());
    } else if r.findings.is_empty() {
        println!("{domain}: nothing wrong found");
    } else {
        for f in &r.findings {
            let mark = if f.state == State::Error { "✗" } else { "!" };
            println!("{mark} {}", f.text);
            if let Some(a) = &f.action {
                let warn = if a.interrupts.is_empty() { String::new() } else { format!(" ({})", a.interrupts) };
                if a.blocked.is_empty() {
                    println!("    → {}{warn}: fili-doctor fix {}", a.label, f.id);
                } else {
                    println!("    → {}", a.blocked);
                }
            }
        }
    }
    if args.iter().any(|a| a == "--incident") {
        incident(domain, &r);
    }
    if r.findings.is_empty() { 0 } else { 1 }
}

/// Hands what is wrong to fili-incident, which notifies it once an hour at most (nothing when it is not installed)
fn incident(domain: &str, r: &Report) {
    let Some(message) = r.incident_message() else { return };
    let _ = process::Command::new("fili-incident")
        .args(["system", domain, &message])
        .stdin(process::Stdio::null())
        .stdout(process::Stdio::null())
        .stderr(process::Stdio::null())
        .status();
}

fn recent(args: &[String]) -> i32 {
    let (domain, json) = match domain(args) {
        Ok(j) => j,
        Err(c) => return c,
    };
    let now = fili_doctor::stack::now();
    let m = match domain {
        "wifi" => history::recent_wifi(now),
        "bluetooth" => history::recent_bluetooth(now, &fili_doctor::bluetooth::check_named().1),
        "power" => history::recent_power(now),
        "printing" => history::recent_printing(now),
        "calls" => {
            let names = fili_doctor::pw::Graph::read().map(|g| history::names(&g)).unwrap_or_default();
            history::recent_calls(now, &names)
        }
        _ => {
            let names = fili_doctor::pw::Graph::read().map(|g| history::names(&g)).unwrap_or_default();
            history::recent(now, &names)
        }
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&m).unwrap_or_default());
    } else if m.is_empty() {
        println!("nothing happened in the last {} days", history::DAYS);
    } else {
        for x in &m {
            println!("{}  {}", fili_doctor::actions::stamp(x.t), x.text);
        }
    }
    0
}

fn graph(args: &[String]) -> i32 {
    let (domain, json) = match domain(args) {
        Ok(j) => j,
        Err(c) => return c,
    };
    let r = match report(domain) {
        Ok(r) => r,
        Err(c) => return c,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
        return 0;
    }
    for s in &r.diagram.services {
        println!("{} {} {}", s.name, s.word, s.pid.map(|p| p.to_string()).unwrap_or_default());
    }
    for c in &r.diagram.columns {
        println!("\n{}", c.title);
        for n in r.diagram.nodes.iter().filter(|n| n.column == c.id) {
            let word = if n.word.is_empty() { String::new() } else { format!(" [{}]", n.word) };
            let to: Vec<String> = r
                .diagram
                .edges
                .iter()
                .filter(|e| e.from == n.id)
                .filter_map(|e| {
                    r.diagram
                        .nodes
                        .iter()
                        .find(|m| m.id == e.to)
                        .map(|m| if e.word.is_empty() { m.title.clone() } else { format!("{} ({})", m.title, e.word) })
                })
                .collect();
            let to = if to.is_empty() { String::new() } else { format!(" → {}", to.join(", ")) };
            println!("  {}{word}{to}", n.title);
        }
    }
    0
}

fn fix(args: &[String]) -> i32 {
    let Some(id) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let a = match actions::repair_of(id) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("fili-doctor: {e}");
            return 1;
        }
    };
    if !allowed(&a.verb, args, &a.args) {
        return 2;
    }
    act(&a.verb, &a.args)
}

/// A root action runs only with --yes, after saying what it runs
fn allowed(verb: &str, args: &[String], cmd_args: &[String]) -> bool {
    match actions::root_command(verb, cmd_args) {
        Some(cmd) if !args.iter().any(|a| a == "--yes") => {
            eprintln!("fili-doctor: {verb} runs `{cmd}` as root: add --yes to run it");
            false
        }
        _ => true,
    }
}

fn act(verb: &str, args: &[String]) -> i32 {
    match actions::run(verb, args) {
        Ok(d) => {
            println!("{}", d.said);
            if !d.undo.is_empty() {
                println!("fili-doctor undo to put it back");
            }
            0
        }
        Err(e) => {
            eprintln!("fili-doctor: {e}");
            1
        }
    }
}
