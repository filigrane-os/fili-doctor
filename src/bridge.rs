// Objects exposed to QML (module Fili.Doctor): Fili, the environment (live theme, translations, window management, as in
// every fili-* application), and Doctor, which checks the system and runs the actions in a thread and hands the results over as JSON.
#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, light, READ, NOTIFY = theme_changed)]
        #[qproperty(QString, accent, READ, NOTIFY = theme_changed)]
        // Counts the changes of the settings files (fili-doctor.toml, theme.toml): bindings that read it, and the
        // headless header (Main.qml, onThemeChanged), follow a change made while the window is open
        #[qproperty(i32, settings_rev, cxx_name = "settingsRev", READ, NOTIFY = theme_changed)]
        #[qproperty(bool, key_nav, cxx_name = "keyNav")]
        type Fili = super::FiliRust;

        #[qsignal]
        #[cxx_name = "themeChanged"]
        fn theme_changed(self: Pin<&mut Fili>);
        // Command of `fili-doctor ctl` (the menu of the fili-bar, the assistant): number to reply with, verb, argument
        #[qsignal]
        fn command(self: Pin<&mut Fili>, id: i32, verb: &QString, arg: &QString);
        // Answer to a command (see Main.qml, onCommand)
        #[qinvokable]
        fn reply(self: &Fili, id: i32, answer: &QString);

        #[qinvokable]
        #[cxx_name = "themeJson"]
        fn theme_json(self: &Fili) -> QString;
        #[qinvokable]
        fn tr(self: &Fili, text: &QString) -> QString;
        // The language of the window ("fr", "en_GB" when it has no catalog), for the names of days and months
        #[qinvokable]
        fn language(self: &Fili) -> QString;
        #[qinvokable]
        #[cxx_name = "windowControl"]
        fn window_control(self: &Fili) -> bool;
        #[qinvokable]
        #[cxx_name = "windowState"]
        fn window_state(self: &Fili) -> QString;
        #[qinvokable]
        fn header(self: &Fili) -> bool;
        #[qinvokable]
        fn footer(self: &Fili) -> bool;
        #[qinvokable]
        fn attention(self: &Fili) -> bool;
        #[qinvokable]
        #[cxx_name = "windowButtons"]
        fn window_buttons(self: &Fili) -> bool;
        #[qinvokable]
        #[cxx_name = "setWindowButtons"]
        fn set_window_buttons(self: &Fili, on: bool);
        #[qinvokable]
        #[cxx_name = "windowAction"]
        fn window_action(self: &Fili, name: &QString) -> bool;
        // Small interface state kept between two launches, value as text, empty when absent
        #[qinvokable]
        #[cxx_name = "uiState"]
        fn ui_state(self: &Fili, key: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "setUiState"]
        fn set_ui_state(self: &Fili, key: &QString, value: &QString);
        // About card: rows [[label, value]] as JSON
        #[qinvokable]
        #[cxx_name = "aboutRows"]
        fn about_rows(self: &Fili) -> QString;
        #[qinvokable]
        #[cxx_name = "copyText"]
        fn copy_text(self: &Fili, text: &QString);
        // Debug panel (src/logs.rs): the log entries after number `since` as JSON {"seq": last number, "entries": [[level,
        // text], ...]} (level 0 debug, 1 info, 2 warning, 3 error), the file of the log, a way to empty the panel, the file
        // opened by its application, and "Ask Lia": records an incident and asks Lia to look at it (its id, "" on failure)
        #[qinvokable]
        fn logs(self: &Fili, since: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "logFile"]
        fn log_file(self: &Fili) -> QString;
        #[qinvokable]
        #[cxx_name = "clearLogs"]
        fn clear_logs(self: &Fili);
        #[qinvokable]
        #[cxx_name = "openPath"]
        fn open_path(self: &Fili, path: &QString);
        // "Ask Lia" header button: `fili-ai here` shows the small field of Lia scoped to this application; the button
        // shows only where the assistant (`fili-ai-daemon`) is installed
        #[qinvokable]
        #[cxx_name = "askLia"]
        fn ask_lia(self: &Fili);
        // Sismographe (fili-stats) on PipeWire: its memory, processor and restarts over the same days
        #[qinvokable]
        #[cxx_name = "openSismographe"]
        fn open_sismographe(self: &Fili);
        #[qinvokable]
        #[cxx_name = "liaAvailable"]
        fn lia_available(self: &Fili) -> bool;
        #[qinvokable]
        #[cxx_name = "reportProblem"]
        fn report_problem(self: &Fili, text: &QString) -> QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        // The last check (fili_doctor::model::Report as JSON), "null" until the first one is done
        #[qproperty(QString, report, READ, NOTIFY = changed)]
        // The same for the Wi-Fi
        #[qproperty(QString, wifi, READ, NOTIFY = changed)]
        #[qproperty(QString, bluetooth, READ, NOTIFY = changed)]
        #[qproperty(QString, power, READ, NOTIFY = changed)]
        #[qproperty(QString, printing, READ, NOTIFY = changed)]
        #[qproperty(QString, calls, READ, NOTIFY = changed)]
        // The actions log, newest first ([{time, what, said, undo}]), and what "Undo" would undo now ("" when nothing)
        #[qproperty(QString, history, READ, NOTIFY = history_changed)]
        #[qproperty(QString, undoable, READ, NOTIFY = history_changed)]
        // What happened to the sound lately: {days, sismographe, moments: [{t, kind, template, args, text}]}
        #[qproperty(QString, recent, READ, NOTIFY = history_changed)]
        // A check is running; the verb of the action running ("" when none)
        #[qproperty(bool, checking, READ, NOTIFY = checking_changed)]
        #[qproperty(QString, running, READ, NOTIFY = running_changed)]
        // Unix time of the last check
        #[qproperty(i64, checked, READ, NOTIFY = changed)]
        type Doctor = super::DoctorRust;

        #[qsignal]
        fn changed(self: Pin<&mut Doctor>);
        #[qsignal]
        #[cxx_name = "historyChanged"]
        fn history_changed(self: Pin<&mut Doctor>);
        #[qsignal]
        #[cxx_name = "checkingChanged"]
        fn checking_changed(self: Pin<&mut Doctor>);
        #[qsignal]
        #[cxx_name = "runningChanged"]
        fn running_changed(self: Pin<&mut Doctor>);
        // An action ended: what it did, or why it failed
        #[qsignal]
        fn finished(self: Pin<&mut Doctor>, ok: bool, said: &QString);

        // Checks again (in a thread); asked while a check runs, it runs once more after it
        #[qinvokable]
        fn check(self: Pin<&mut Doctor>);
        // Checks again with the tests that send something: one ping of the gateway, one name looked up (Wi-Fi)
        #[qinvokable]
        fn probe(self: Pin<&mut Doctor>);
        // Runs an action of a finding (verb and its arguments as a JSON list), then checks again
        #[qinvokable]
        fn run(self: Pin<&mut Doctor>, verb: &QString, args: &QString);
        // Follows the changes of the sound graph while the window is open (pw-dump --monitor), on or off
        #[qinvokable]
        fn follow(self: Pin<&mut Doctor>, on: bool);
        #[qinvokable]
        #[cxx_name = "logFile"]
        fn log_file(self: &Doctor) -> QString;
        #[qinvokable]
        #[cxx_name = "publishContext"]
        fn publish_context(self: &Doctor, state: &QString);
    }

    impl cxx_qt::Initialize for Fili {}
    impl cxx_qt::Threading for Fili {}
    impl cxx_qt::Threading for Doctor {}
}

use std::{
    path::PathBuf,
    pin::Pin,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::{context, i18n, theme, window};
use fili_doctor::{actions, sound};

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn state_dir() -> PathBuf {
    PathBuf::from(std::env::var("XDG_STATE_HOME").unwrap_or_else(|_| format!("{}/.local/state", home()))).join("filigrane")
}

fn ui_file() -> PathBuf {
    state_dir().join("fili-doctor-ui")
}

// `key=value` lines: reading of a key
fn ui_get(text: &str, key: &str) -> String {
    text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.trim().to_string())).unwrap_or_default()
}

// The same text with the key set (or removed when the value is empty)
fn ui_set(text: &str, key: &str, value: &str) -> String {
    let clean = |s: &str| s.replace(['\n', '\r'], " ");
    let (key, value) = (clean(key).replace('=', "-"), clean(value));
    let mut lines: Vec<String> =
        text.lines().filter(|l| l.split_once('=').is_none_or(|(k, _)| k != key)).map(String::from).collect();
    if !value.trim().is_empty() {
        lines.push(format!("{key}={}", value.trim()));
    }
    lines.sort();
    if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" }
}

fn ui_store(key: &str, value: &str) {
    let path = ui_file();
    let text = ui_set(&std::fs::read_to_string(&path).unwrap_or_default(), key, value);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, text);
}

// State of fili-theme ("light" or "dark"), like FiliTheme.qml of the fili-shell
fn read_light() -> bool {
    std::fs::read_to_string(state_dir().join("theme")).map(|t| t.trim() == "light").unwrap_or(false)
}

fn read_accent() -> String {
    std::fs::read_to_string(state_dir().join("accent")).map(|t| t.trim().to_string()).unwrap_or_else(|_| "default".into())
}

pub fn args() -> Vec<String> {
    std::env::args().skip(1).collect()
}

/// Waits for changes in a directory (inotify, blocked on read: nothing wakes up while nothing changes) and calls `then`
/// until it returns false.
fn watch_dir(dir: PathBuf, then: impl Fn() -> bool + Send + 'static) {
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes()) else { return };
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0
            || unsafe { libc::inotify_add_watch(fd, c.as_ptr(), libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE) } < 0
        {
            return;
        }
        let mut buf = [0u8; 4096];
        loop {
            if unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } <= 0 || !then() {
                return;
            }
        }
    });
}

#[derive(Default)]
pub struct FiliRust {
    light: bool,
    accent: QString,
    settings_rev: i32,
    key_nav: bool,
}

impl cxx_qt::Initialize for qobject::Fili {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().light = read_light();
        self.as_mut().rust_mut().accent = QString::from(&read_accent());
        // The settings directory (fili-doctor.toml, theme.toml written by `fili-theme font|header` or by hand)
        let qt = self.qt_thread();
        if let Some(dir) = theme::path().parent() {
            watch_dir(dir.to_path_buf(), move || {
                qt.queue(|mut f| {
                    let rev = f.settings_rev.wrapping_add(1);
                    f.as_mut().rust_mut().settings_rev = rev;
                    f.as_mut().theme_changed();
                })
                .is_ok()
            });
        }
        // The state directory (light or dark, accent)
        let qt = self.qt_thread();
        watch_dir(state_dir(), move || {
            let (light, accent) = (read_light(), read_accent());
            qt.queue(move |mut f| {
                if f.light != light || f.accent.to_string() != accent {
                    f.as_mut().rust_mut().light = light;
                    f.as_mut().rust_mut().accent = QString::from(&accent);
                    f.as_mut().theme_changed();
                }
            })
            .is_ok()
        });
        // Commands from `fili-doctor ctl`
        let qt = self.qt_thread();
        crate::ctl::serve(move |id, verb, arg| {
            let _ = qt.queue(move |mut f| f.as_mut().command(id, &QString::from(&verb), &QString::from(&arg)));
        });
    }
}

impl qobject::Fili {
    pub fn reply(&self, id: i32, answer: &QString) {
        crate::ctl::reply(id, &answer.to_string());
    }

    pub fn theme_json(&self) -> QString {
        QString::from(&theme::theme_json())
    }

    pub fn language(&self) -> QString {
        // English (day before month) when the language has no catalog
        let l = i18n::lang();
        if i18n::tr("Yesterday %1") == "Yesterday %1" { QString::from("en_GB") } else { QString::from(l.as_str()) }
    }
    pub fn tr(&self, text: &QString) -> QString {
        QString::from(i18n::tr(&text.to_string()))
    }

    pub fn window_control(&self) -> bool {
        window::available()
    }

    pub fn window_state(&self) -> QString {
        QString::from(&window::state())
    }

    // Header of the window (toolbar): false = headless (settings and --no-header)
    pub fn header(&self) -> bool {
        theme::window_part("header", &args())
    }

    // Header and footer take the accent colour while the app needs the user (settings, --attention / --no-attention)
    pub fn attention(&self) -> bool {
        theme::window_part("attention", &args())
    }

    // Footer (status bar): false = hidden until it has something to say (settings and --no-footer)
    pub fn footer(&self) -> bool {
        theme::window_part("footer", &args())
    }

    pub fn window_buttons(&self) -> bool {
        ui_get(&std::fs::read_to_string(ui_file()).unwrap_or_default(), "window_buttons") != "0"
    }

    pub fn set_window_buttons(&self, on: bool) {
        ui_store("window_buttons", if on { "1" } else { "0" });
    }

    pub fn window_action(&self, name: &QString) -> bool {
        window::run(&name.to_string())
    }

    pub fn ui_state(&self, key: &QString) -> QString {
        QString::from(&ui_get(&std::fs::read_to_string(ui_file()).unwrap_or_default(), &key.to_string()))
    }

    pub fn set_ui_state(&self, key: &QString, value: &QString) {
        ui_store(&key.to_string(), &value.to_string());
    }

    pub fn about_rows(&self) -> QString {
        let version = option_env!("FILI_DOCTOR_GIT").map(str::to_string).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        let rows = serde_json::json!([
            [i18n::tr("Also known as"), "fili-doctor"],
            [i18n::tr("Part of"), "Filigrane"],
            [i18n::tr("Version"), version],
            [i18n::tr("Actions log"), actions::log_file().display().to_string()],
        ]);
        QString::from(&rows.to_string())
    }

    pub fn logs(&self, since: i32) -> QString {
        let (seq, entries) = crate::logs::since(since.max(0) as u64);
        QString::from(&serde_json::json!({ "seq": seq, "entries": entries }).to_string())
    }

    pub fn log_file(&self) -> QString {
        QString::from(&crate::logs::path().display().to_string())
    }

    pub fn clear_logs(&self) {
        crate::logs::clear();
    }

    pub fn open_path(&self, path: &QString) {
        let _ = std::process::Command::new("xdg-open")
            .arg(path.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }

    pub fn open_sismographe(&self) {
        let child = std::process::Command::new("fili-stats")
            .args(["--app", "a:pipewire"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            std::thread::spawn(move || child.wait());
        }
    }

    pub fn ask_lia(&self) {
        let child = std::process::Command::new("fili-ai")
            .arg("here")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            std::thread::spawn(move || child.wait());
        }
    }

    pub fn lia_available(&self) -> bool {
        std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("fili-ai-daemon").is_file()))
    }

    pub fn report_problem(&self, text: &QString) -> QString {
        let said = text.to_string();
        let message = if said.trim().is_empty() { "Problem reported from the Debug panel".to_string() } else { said };
        QString::from(&crate::logs::incident("manual", &message, true).unwrap_or_default())
    }

    pub fn copy_text(&self, text: &QString) {
        use std::io::Write;
        if let Ok(mut c) = std::process::Command::new("wl-copy")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            && let Some(mut stdin) = c.stdin.take()
        {
            let _ = stdin.write_all(text.to_string().as_bytes());
        }
    }
}

pub struct DoctorRust {
    report: QString,
    wifi: QString,
    bluetooth: QString,
    power: QString,
    printing: QString,
    calls: QString,
    history: QString,
    undoable: QString,
    recent: QString,
    checking: bool,
    running: QString,
    checked: i64,
    // Asked while a check was running: check once more after it
    again: bool,
    // The next check pings the gateway and looks up a name
    probe_next: bool,
    // The pw-dump --monitor that follows the graph, and its generation (a new follow() stops the reader of the old one)
    monitor: Option<std::process::Child>,
    generation: Arc<AtomicU64>,
}

impl Default for DoctorRust {
    fn default() -> Self {
        Self {
            report: QString::from("null"),
            wifi: QString::from("null"),
            bluetooth: QString::from("null"),
            power: QString::from("null"),
            printing: QString::from("null"),
            calls: QString::from("null"),
            history: QString::from("[]"),
            undoable: QString::default(),
            recent: QString::from("null"),
            checking: false,
            running: QString::default(),
            checked: 0,
            again: false,
            probe_next: false,
            monitor: None,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl Drop for DoctorRust {
    fn drop(&mut self) {
        if let Some(mut c) = self.monitor.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// The "Recently" bands: `moments` for the sound, `wifi`, `bluetooth`, `power`, `printing` and `calls`; `bt_names`: device address → name
fn recent_json(names: &[(String, String)], bt_names: &[(String, String)]) -> String {
    let now = fili_doctor::stack::now();
    serde_json::json!({
        "days": fili_doctor::history::DAYS,
        "sismographe": fili_doctor::history::sismographe(),
        "moments": fili_doctor::history::recent(now, names),
        "wifi": fili_doctor::history::recent_wifi(now),
        "bluetooth": fili_doctor::history::recent_bluetooth(now, bt_names),
        "power": fili_doctor::history::recent_power(now),
        "printing": fili_doctor::history::recent_printing(now),
        "calls": fili_doctor::history::recent_calls(now, names),
    })
    .to_string()
}

fn history_json() -> (String, String) {
    (serde_json::to_string(&actions::history(200)).unwrap_or_else(|_| "[]".into()), actions::undoable().unwrap_or_default())
}

impl qobject::Doctor {
    pub fn check(mut self: Pin<&mut Self>) {
        if self.checking {
            self.as_mut().rust_mut().again = true;
            return;
        }
        self.as_mut().rust_mut().checking = true;
        self.as_mut().checking_changed();
        let probe = std::mem::take(&mut self.as_mut().rust_mut().probe_next);
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            // FILI_DOCTOR_REPORT=FILE: a saved report instead of this computer (pictures of a problem, tests of the window)
            let saved = std::env::var_os("FILI_DOCTOR_REPORT").and_then(|p| std::fs::read_to_string(p).ok());
            let mut names = Vec::new();
            let checked = match saved {
                Some(t) => Ok(t),
                None => sound::check_named().map(|(r, n)| {
                    names = n;
                    serde_json::to_string(&r).unwrap_or_else(|_| "null".into())
                }),
            };
            let text = match checked {
                Ok(t) => t,
                Err(e) => {
                    log::warn!("check: {e}");
                    serde_json::json!({ "error": e }).to_string()
                }
            };
            // FILI_DOCTOR_WIFI=FILE: the same for the Wi-Fi
            let wifi = match std::env::var_os("FILI_DOCTOR_WIFI").and_then(|p| std::fs::read_to_string(p).ok()) {
                Some(t) => t,
                None => serde_json::to_string(&fili_doctor::wifi::check(probe)).unwrap_or_else(|_| "null".into()),
            };
            // FILI_DOCTOR_BLUETOOTH=FILE: the same for the Bluetooth
            let mut bt_names = Vec::new();
            let bluetooth = match std::env::var_os("FILI_DOCTOR_BLUETOOTH").and_then(|p| std::fs::read_to_string(p).ok()) {
                Some(t) => t,
                None => {
                    let (r, n) = fili_doctor::bluetooth::check_named();
                    bt_names = n;
                    serde_json::to_string(&r).unwrap_or_else(|_| "null".into())
                }
            };
            // FILI_DOCTOR_POWER=FILE: the same for the power and heat
            let power = match std::env::var_os("FILI_DOCTOR_POWER").and_then(|p| std::fs::read_to_string(p).ok()) {
                Some(t) => t,
                None => serde_json::to_string(&fili_doctor::power::check()).unwrap_or_else(|_| "null".into()),
            };
            // FILI_DOCTOR_PRINTING=FILE: the same for the printing
            let printing = match std::env::var_os("FILI_DOCTOR_PRINTING").and_then(|p| std::fs::read_to_string(p).ok()) {
                Some(t) => t,
                None => serde_json::to_string(&fili_doctor::printing::check()).unwrap_or_else(|_| "null".into()),
            };
            // FILI_DOCTOR_CALLS=FILE: the same for the calls
            let calls = match std::env::var_os("FILI_DOCTOR_CALLS").and_then(|p| std::fs::read_to_string(p).ok()) {
                Some(t) => t,
                None => serde_json::to_string(&fili_doctor::calls::check()).unwrap_or_else(|_| "null".into()),
            };
            let (history, undoable) = history_json();
            let recent = recent_json(&names, &bt_names);
            let _ = qt.queue(move |mut d| {
                {
                    let mut r = d.as_mut().rust_mut();
                    r.report = QString::from(&text);
                    r.wifi = QString::from(&wifi);
                    r.bluetooth = QString::from(&bluetooth);
                    r.power = QString::from(&power);
                    r.printing = QString::from(&printing);
                    r.calls = QString::from(&calls);
                    r.checked = fili_doctor::stack::now();
                    r.checking = false;
                }
                d.as_mut().changed();
                d.as_mut().checking_changed();
                if d.history.to_string() != history || d.undoable.to_string() != undoable || d.recent.to_string() != recent {
                    d.as_mut().rust_mut().history = QString::from(&history);
                    d.as_mut().rust_mut().undoable = QString::from(&undoable);
                    d.as_mut().rust_mut().recent = QString::from(&recent);
                    d.as_mut().history_changed();
                }
                if std::mem::take(&mut d.as_mut().rust_mut().again) {
                    d.check();
                }
            });
        });
    }

    pub fn probe(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().probe_next = true;
        self.check();
    }

    pub fn run(mut self: Pin<&mut Self>, verb: &QString, args: &QString) {
        if !self.running.is_empty() {
            return;
        }
        let verb = verb.to_string();
        let args: Vec<String> = serde_json::from_str(&args.to_string()).unwrap_or_default();
        self.as_mut().rust_mut().running = QString::from(&verb);
        self.as_mut().running_changed();
        log::info!("action: {verb} {}", args.join(" "));
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let result = actions::run(&verb, &args);
            let (ok, said) = match result {
                Ok(d) => (true, d.said),
                Err(e) => {
                    log::warn!("action {verb} failed: {e}");
                    (false, e)
                }
            };
            let _ = qt.queue(move |mut d| {
                d.as_mut().rust_mut().running = QString::default();
                d.as_mut().running_changed();
                d.as_mut().finished(ok, &QString::from(&said));
                // After a repair of the Wi-Fi, test the connection it gave
                if verb.starts_with("wifi") || verb == "restart-iwd" || verb == "unblock-wifi" {
                    d.as_mut().rust_mut().probe_next = true;
                }
                d.check();
            });
        });
    }

    pub fn follow(mut self: Pin<&mut Self>, on: bool) {
        if let Some(mut c) = self.as_mut().rust_mut().monitor.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if !on {
            return;
        }
        let child = Command::new("pw-dump")
            .args(["--monitor", "--no-colors"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else { return };
        let Some(out) = child.stdout.take() else { return };
        self.as_mut().rust_mut().monitor = Some(child);
        let current = self.generation.clone();
        let qt = self.qt_thread();
        // Every change prints a JSON array; the first one is the whole graph. A burst of changes (a device that comes,
        // WirePlumber that restarts) makes one check, half a second after the last line
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            use std::io::BufRead;
            // The first array (the whole graph) always counts; after it, only what is not a client coming or going
            let mut follow = fili_doctor::monitor::Follow::default();
            let mut first = true;
            for line in std::io::BufReader::new(out).lines() {
                let Ok(line) = line else { return };
                let matters = follow.line(&line);
                if (matters || (first && line.trim_end() == "]")) && tx.send(()).is_err() {
                    return;
                }
                first &= line.trim_end() != "]";
            }
        });
        std::thread::spawn(move || {
            let quiet = std::time::Duration::from_millis(500);
            let _ = rx.recv();
            // The first answer is the graph as it is: nothing changed yet
            while rx.recv_timeout(quiet).is_ok() {}
            while rx.recv().is_ok() {
                while rx.recv_timeout(quiet).is_ok() {}
                if current.load(Ordering::SeqCst) != generation || qt.queue(|d| d.check()).is_err() {
                    return;
                }
            }
        });
    }

    pub fn log_file(&self) -> QString {
        QString::from(&actions::log_file().display().to_string())
    }

    pub fn publish_context(&self, state: &QString) {
        context::publish(&state.to_string());
    }
}
