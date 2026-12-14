// Synoptique (fili-doctor): the system as live diagrams, the broken link marked in plain words, and the action that
// repairs it (README.md).
// fili-doctor [--domain sound] | ctl ...         the window, or a command to it: fili-doctor-window, next to this program
// fili-doctor check [sound] [--json]             the findings; exit 0 healthy, 1 finding, 2 cannot check
// fili-doctor graph [sound] [--json]             the diagram the window draws (nodes, columns, links, states)
// fili-doctor fix FINDING [--yes]                runs the action of a finding (its id or kind, from check)
// fili-doctor ACTION ARGS...                     set-default NAME | unmute NAME | move-stream ID SINK | restart-sound
//                                                | stop-process PID... | set-profile DEVICE INDEX | forget-output OLD KEEP
//                                                | remove-output NAME | undo
// fili-doctor log                                the actions run, with how to undo them
use fili_doctor::model::{Report, State};
use fili_doctor::{actions, sound};
use std::os::unix::process::CommandExt;
use std::{env, fs, process};

const USAGE: &str = "usage: fili-doctor [--domain sound] [--no-header] [--no-footer]     open the window
       fili-doctor ctl [--pid PID] action NAME [ARG] | state | actions
       fili-doctor check [sound] [--json]       what is wrong (exit 0 healthy, 1 finding)
       fili-doctor graph [sound] [--json]       the diagram
       fili-doctor fix FINDING [--yes]          run the action of a finding
       fili-doctor set-default NAME | unmute NAME | move-stream STREAM-ID SINK | restart-sound | stop-process PID...
                   | set-profile DEVICE-ID INDEX | forget-output OLD KEEP | remove-output NAME | undo
       fili-doctor log                          the actions run, and how to undo them
domains: sound (Wi-Fi and Bluetooth come next)";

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
        Some("graph") => graph(&rest),
        Some("fix") => fix(&rest),
        Some("log") => {
            let path = actions::log_file();
            print!("{}", fs::read_to_string(path).unwrap_or_default());
            0
        }
        Some(v) if actions::VERBS.contains(&v) => {
            let a: Vec<String> = rest.into_iter().filter(|a| a != "--yes").collect();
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

fn domain(args: &[String]) -> Result<bool, i32> {
    let json = args.iter().any(|a| a == "--json");
    match args.iter().find(|a| !a.starts_with("--")).map(String::as_str) {
        None | Some("sound") => Ok(json),
        Some("wifi" | "bluetooth") => {
            eprintln!("fili-doctor: this domain is not there yet (sound only)");
            Err(2)
        }
        Some(d) => {
            eprintln!("fili-doctor: unknown domain {d}\n{USAGE}");
            Err(2)
        }
    }
}

fn report() -> Result<Report, i32> {
    sound::check().map_err(|e| {
        eprintln!("fili-doctor: {e}");
        2
    })
}

fn check(args: &[String]) -> i32 {
    let json = match domain(args) {
        Ok(j) => j,
        Err(c) => return c,
    };
    let r = match report() {
        Ok(r) => r,
        Err(c) => return c,
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&r.findings).unwrap_or_default());
    } else if r.findings.is_empty() {
        println!("sound: nothing wrong found");
    } else {
        for f in &r.findings {
            let mark = if f.state == State::Error { "✗" } else { "!" };
            println!("{mark} {}", f.text);
            if let Some(a) = &f.action {
                let warn = if a.interrupts.is_empty() { String::new() } else { format!(" ({})", a.interrupts) };
                println!("    → {}{warn}: fili-doctor fix {}", a.label, f.id);
            }
        }
    }
    if r.findings.is_empty() { 0 } else { 1 }
}

fn graph(args: &[String]) -> i32 {
    let json = match domain(args) {
        Ok(j) => j,
        Err(c) => return c,
    };
    let r = match report() {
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
    match actions::fix(id) {
        Ok(d) => {
            println!("{}", d.said);
            0
        }
        Err(e) => {
            eprintln!("fili-doctor: {e}");
            1
        }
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
