//! Power and heat as a diagram: Power source → Limits → Processor → Heat → Cooling. What comes in (the charger, the
//! battery), what the processor may draw (its power limit, its energy preference), what it does with it (its speed, its
//! load, the program that keeps it busy), how hot it gets and how the fans answer.
//!
//! Read without root from /sys: `power_supply`, powercap (Intel RAPL), hwmon (temperatures, fans), cpufreq,
//! `thermal_throttle`, `suspend_stats`; /proc for the load. The load and the time spent slowed down are differences between
//! two reads: the first check samples for half a second, the next ones compare with the previous check.
//!
//! `diagnose` is a pure function of `Power`: the tests build broken states by hand.
// Readings in watts, percentages and kHz: far from the limits of the float and integer casts below
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use crate::model::{Action, Column, Diagram, Finding, Node, Part, Report, Service, State, part};
use crate::sound::{act, blocked, edge, finding, msg, node};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The programs that drive the fans or the heat, as runit services
pub const FAN_SERVICES: [&str; 6] = ["t2fanrd", "mbpfan", "thinkfan", "fancontrol", "thermald", "nbfc_service"];
/// Below this share of the time slowed down (between two checks), a slowdown is a blip
const THROTTLE_SHARE: f64 = 0.05;
/// A program using this much of one core is named on the diagram
const BUSY_SHOWN: f64 = 25.0;
/// … and blamed when the processor is hot or slowed down
const BUSY_BLAMED: f64 = 60.0;
/// Hot: this close to the temperature where the processor stops itself
const HOT_MARGIN: f64 = 10.0;
/// Warm enough that the fans should be turning faster than their slowest
const WARM_MARGIN: f64 = 20.0;
/// A battery that holds less than this share of what it held new
const WORN: f64 = 60.0;
const LOW_BATTERY: i64 = 20;
const EMPTY_BATTERY: i64 = 8;

const PROGRAM_CLOSES: &str = msg("The program closes: what is not saved in it is lost.");
const FANS_STOP: &str = msg("The fans run at a fixed speed for a few seconds.");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Battery {
    /// "Charging", "Discharging", "Full", "Not charging"
    pub status: String,
    pub capacity: i64,
    /// What it holds now against what it held new, in %
    pub health: Option<f64>,
    pub cycles: Option<i64>,
    pub model: String,
    /// Watts going in or out, when the battery says
    pub watts: Option<f64>,
    /// The charge stops at this % (`charge_control_end_threshold`)
    pub limit: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    /// Long-term limit (PL1) and the most the processor is made for, in W
    pub long_w: f64,
    pub chip_w: Option<f64>,
    /// Short-term limit (PL2)
    pub short_w: Option<f64>,
    /// The sysfs file of the long-term limit
    pub file: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Busy {
    pub pid: u32,
    pub name: String,
    /// % of one core between the two reads
    pub percent: f64,
    /// Runs as this user: can be closed without root
    pub mine: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fan {
    pub label: String,
    pub rpm: i64,
    pub min: Option<i64>,
    pub max: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Power {
    /// The charger: None when this computer has none (a desktop has no `power_supply` at all)
    pub mains: Option<bool>,
    pub battery: Option<Battery>,
    pub limits: Option<Limits>,
    pub governor: String,
    /// Energy performance preference: "`balance_performance`"
    pub epp: String,
    pub driver: String,
    pub turbo: Option<bool>,
    pub model: String,
    pub mhz: Option<f64>,
    pub max_mhz: Option<f64>,
    /// % of the whole processor busy between the two reads
    pub load: Option<f64>,
    pub busy: Option<Busy>,
    /// Processor temperature and where it stops itself, in °C
    pub temp: Option<f64>,
    pub crit: f64,
    pub disk_temp: Option<f64>,
    pub fans: Vec<Fan>,
    /// Share of the time the processor slowed itself down between the two reads (0..1)
    pub throttle: Option<f64>,
    /// Fan services: (name, enabled in runit, pid)
    pub services: Vec<(String, bool, Option<u32>)>,
    pub suspend_fails: i64,
    pub suspend_failed_dev: String,
}

pub fn check() -> Report {
    diagnose(&Power::read())
}

// ---- Reading ---------------------------------------------------------------------------------------------------------

fn text(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn int(p: impl AsRef<Path>) -> Option<i64> {
    text(p).parse().ok()
}

/// One read of what changes between two checks
struct Sample {
    at: Instant,
    total: u64,
    idle: u64,
    throttle_ms: Option<u64>,
    procs: HashMap<u32, u64>,
}

static LAST: Mutex<Option<Sample>> = Mutex::new(None);

fn sample() -> Sample {
    let stat = text("/proc/stat");
    let cpu: Vec<u64> =
        stat.lines().next().unwrap_or("").split_whitespace().skip(1).take(8).filter_map(|v| v.parse().ok()).collect();
    let total = cpu.iter().sum();
    let idle = cpu.get(3).copied().unwrap_or(0) + cpu.get(4).copied().unwrap_or(0);
    let mut procs = HashMap::new();
    for e in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if let Some(t) = proc_ticks(&text(e.path().join("stat"))) {
            procs.insert(pid, t);
        }
    }
    Sample {
        at: Instant::now(),
        total,
        idle,
        throttle_ms: int("/sys/devices/system/cpu/cpu0/thermal_throttle/package_throttle_total_time_ms")
            .and_then(|v| u64::try_from(v).ok()),
        procs,
    }
}

/// utime + stime of a /proc/PID/stat line (fields 14 and 15, counted after the name in parentheses)
fn proc_ticks(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
}

/// The name a person knows a process by: its program file, not the 15 letters of `comm`
fn proc_name(pid: u32) -> String {
    let cmd = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let argv0 = String::from_utf8_lossy(cmd.split(|b| *b == 0).next().unwrap_or_default()).into_owned();
    let base = argv0.rsplit('/').next().unwrap_or("").to_string();
    if base.is_empty() { text(format!("/proc/{pid}/comm")) } else { base }
}

fn mine(pid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: getuid has no failure mode
    fs::metadata(format!("/proc/{pid}")).is_ok_and(|m| m.uid() == crate::sys::uid())
}

impl Power {
    pub fn read() -> Power {
        let mut p = Power { crit: 100.0, ..Default::default() };
        p.read_supplies(Path::new("/sys/class/power_supply"));
        p.read_limits();
        p.read_cpu();
        p.read_hwmon();
        p.read_changes();
        for s in FAN_SERVICES {
            let enabled = Path::new("/var/service").join(s).exists();
            let pid = crate::wifi::pid_of(s);
            if enabled || pid.is_some() {
                p.services.push((s.into(), enabled, pid));
            }
        }
        p.suspend_fails = int("/sys/power/suspend_stats/fail").unwrap_or(0);
        p.suspend_failed_dev = text("/sys/power/suspend_stats/last_failed_dev");
        p
    }

    fn read_supplies(&mut self, root: &Path) {
        for e in fs::read_dir(root).into_iter().flatten().flatten() {
            let d = e.path();
            let kind = text(d.join("type"));
            // The batteries of a mouse or a keyboard are "Device" batteries: not this computer's
            if text(d.join("scope")) == "Device" {
                continue;
            }
            match kind.as_str() {
                "Mains" | "USB" => {
                    if let Some(on) = int(d.join("online")) {
                        self.mains = Some(self.mains.unwrap_or(false) || on == 1);
                    }
                }
                "Battery" if self.battery.is_none() && text(d.join("present")) != "0" => {
                    let full = int(d.join("charge_full")).or_else(|| int(d.join("energy_full")));
                    let design = int(d.join("charge_full_design")).or_else(|| int(d.join("energy_full_design")));
                    let watts = int(d.join("power_now"))
                        .map(|w| w as f64 / 1e6)
                        .or_else(|| Some(int(d.join("current_now"))? as f64 * int(d.join("voltage_now"))? as f64 / 1e12));
                    self.battery = Some(Battery {
                        status: text(d.join("status")),
                        capacity: int(d.join("capacity")).unwrap_or(0),
                        health: match (full, design) {
                            (Some(f), Some(d)) if d > 0 => Some(f as f64 * 100.0 / d as f64),
                            _ => None,
                        },
                        cycles: int(d.join("cycle_count")).filter(|c| *c > 0),
                        model: text(d.join("model_name")),
                        watts: watts.map(f64::abs).filter(|w| *w > 0.05),
                        limit: int(d.join("charge_control_end_threshold")),
                    });
                }
                _ => {}
            }
        }
    }

    fn read_limits(&mut self) {
        let d = Path::new("/sys/class/powercap/intel-rapl:0");
        let mut l = Limits::default();
        let mut found = false;
        for i in 0..3 {
            let name = text(d.join(format!("constraint_{i}_name")));
            let w = int(d.join(format!("constraint_{i}_power_limit_uw"))).map(|v| v as f64 / 1e6);
            match (name.as_str(), w) {
                ("long_term", Some(w)) => {
                    found = true;
                    l.long_w = w;
                    l.chip_w = int(d.join(format!("constraint_{i}_max_power_uw"))).filter(|v| *v > 0).map(|v| v as f64 / 1e6);
                    l.file = d.join(format!("constraint_{i}_power_limit_uw")).to_string_lossy().into_owned();
                }
                ("short_term", Some(w)) => l.short_w = Some(w),
                _ => {}
            }
        }
        if found && text(d.join("enabled")) != "0" {
            self.limits = Some(l);
        }
    }

    fn read_cpu(&mut self) {
        let c = Path::new("/sys/devices/system/cpu/cpu0/cpufreq");
        self.governor = text(c.join("scaling_governor"));
        self.epp = text(c.join("energy_performance_preference"));
        self.driver = text(c.join("scaling_driver"));
        self.max_mhz = int(c.join("cpuinfo_max_freq")).map(|k| k as f64 / 1000.0);
        self.turbo = int("/sys/devices/system/cpu/intel_pstate/no_turbo").map(|v| v == 0);
        let freqs: Vec<f64> = fs::read_dir("/sys/devices/system/cpu")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().strip_prefix("cpu").is_some_and(|n| n.parse::<u32>().is_ok()))
            .filter_map(|e| int(e.path().join("cpufreq/scaling_cur_freq")))
            .map(|k| k as f64 / 1000.0)
            .collect();
        if !freqs.is_empty() {
            self.mhz = Some(freqs.iter().sum::<f64>() / freqs.len() as f64);
        }
        let info = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        self.model = info
            .lines()
            .find_map(|l| l.strip_prefix("model name").and_then(|r| r.split_once(':')).map(|(_, v)| cpu_name(v)))
            .unwrap_or_default();
    }

    fn read_hwmon(&mut self) {
        let mut seen = Vec::new();
        for e in fs::read_dir("/sys/class/hwmon").into_iter().flatten().flatten() {
            let h = e.path();
            let name = text(h.join("name"));
            match name.as_str() {
                "coretemp" | "k10temp" | "zenpower" => {
                    // Intel: the label "Package id 0"; AMD: Tctl, the first one
                    let i = (1..=64).find(|i| text(h.join(format!("temp{i}_label"))).starts_with("Package")).unwrap_or(1);
                    if let Some(t) = int(h.join(format!("temp{i}_input"))) {
                        self.temp = Some(t as f64 / 1000.0);
                        if let Some(c) = int(h.join(format!("temp{i}_crit"))).filter(|c| *c > 0) {
                            self.crit = c as f64 / 1000.0;
                        }
                    }
                }
                "nvme" | "drivetemp" if self.disk_temp.is_none() => {
                    self.disk_temp = int(h.join("temp1_input")).map(|t| t as f64 / 1000.0);
                }
                _ => {}
            }
            // The fans: on the hwmon itself or on its device (applesmc)
            for dir in [h.clone(), h.join("device")] {
                let real = fs::canonicalize(&dir).unwrap_or(dir.clone());
                if seen.contains(&real) {
                    continue;
                }
                seen.push(real);
                self.fans.extend(fans_in(&dir));
            }
        }
        if self.temp.is_none() {
            // No known sensor: the thermal zone of the package
            for e in fs::read_dir("/sys/class/thermal").into_iter().flatten().flatten() {
                if text(e.path().join("type")) == "x86_pkg_temp" {
                    self.temp = int(e.path().join("temp")).map(|t| t as f64 / 1000.0);
                }
            }
        }
    }

    fn read_changes(&mut self) {
        let now = sample();
        let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = match last.take() {
            Some(b) if b.at.elapsed() >= Duration::from_millis(300) && b.at.elapsed() < Duration::from_secs(120) => b,
            _ => {
                let b = now;
                std::thread::sleep(Duration::from_millis(500));
                let n = sample();
                self.compare(&b, &n);
                *last = Some(n);
                return;
            }
        };
        self.compare(&before, &now);
        *last = Some(now);
    }

    fn compare(&mut self, a: &Sample, b: &Sample) {
        let secs = b.at.duration_since(a.at).as_secs_f64().max(0.001);
        let total = b.total.saturating_sub(a.total);
        if total > 0 {
            self.load = Some(100.0 * (1.0 - b.idle.saturating_sub(a.idle) as f64 / total as f64));
        }
        if let (Some(x), Some(y)) = (a.throttle_ms, b.throttle_ms) {
            self.throttle = Some((y.saturating_sub(x) as f64 / 1000.0 / secs).min(1.0));
        }
        let hz = crate::sys::clock_ticks() as f64;
        let top = b
            .procs
            .iter()
            // Not Synoptique itself: it works hardest while it starts and looks
            .filter(|(pid, _)| **pid != std::process::id())
            .filter_map(|(pid, t)| Some((*pid, t.saturating_sub(*a.procs.get(pid)?))))
            .max_by_key(|(_, d)| *d);
        if let Some((pid, d)) = top {
            let percent = d as f64 / hz / secs * 100.0;
            if percent >= BUSY_SHOWN {
                self.busy = Some(Busy { pid, name: proc_name(pid), percent, mine: mine(pid) });
            }
        }
    }
}

/// "Intel(R) Core(TM) i5-1038NG7 CPU @ 2.00GHz" → "Intel Core i5-1038NG7"
pub fn cpu_name(raw: &str) -> String {
    let s = raw.split('@').next().unwrap_or(raw).replace("(R)", "").replace("(TM)", "").replace(" CPU", "");
    let s = s.split(" with ").next().unwrap_or(&s).to_string();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fans_in(dir: &Path) -> Vec<Fan> {
    let mut out = Vec::new();
    for i in 1..=8 {
        let Some(rpm) = int(dir.join(format!("fan{i}_input"))) else { continue };
        let label = text(dir.join(format!("fan{i}_label")));
        out.push(Fan {
            label: if label.is_empty() { format!("{i}") } else { label },
            rpm,
            min: int(dir.join(format!("fan{i}_min"))).filter(|v| *v > 0),
            max: int(dir.join(format!("fan{i}_max"))).filter(|v| *v > 0),
        });
    }
    out
}

// ---- Diagnosis -------------------------------------------------------------------------------------------------------

const COLUMNS: [(&str, &str); 5] = [
    ("source", msg("Power source")),
    ("limits", msg("Limits")),
    ("processor", msg("Processor")),
    ("heat", msg("Heat")),
    ("cooling", msg("Cooling")),
];

fn id(c: &str) -> String {
    format!("power:{c}")
}

fn fan_id(i: usize) -> String {
    format!("power:fan:{i}")
}

fn watts(w: f64) -> String {
    if w.fract().abs() < 0.05 { format!("{w:.0} W") } else { format!("{w:.1} W") }
}

fn degrees(t: f64) -> String {
    format!("{t:.0} °C")
}

/// The energy preference (or the governor) as words: "`balance_performance`" → "balanced, fast"
fn words(s: &str) -> Part {
    let known = match s {
        "performance" => msg("fastest"),
        "balance_performance" => msg("balanced, fast"),
        "balance_power" => msg("balanced, saving"),
        "power" | "powersave" => msg("saving power"),
        "default" => msg("default"),
        "schedutil" | "ondemand" | "conservative" => msg("follows the load"),
        _ => "",
    };
    if known.is_empty() { part("%1", &[s.replace('_', " ")]) } else { part(known, &[]) }
}

/// Where the fan is between its slowest and its fastest, in %
fn fan_share(f: &Fan) -> Option<f64> {
    let (lo, hi) = (f.min?, f.max?);
    (hi > lo).then(|| ((f.rpm - lo) as f64 * 100.0 / (hi - lo) as f64).clamp(0.0, 100.0))
}

fn power_limit(l: &Limits, to: f64) -> Action {
    let mut a = act("power-limit", &[format!("{}", (to * 1e6) as i64)], msg("Set the power limit to %1"), &[watts(to)], "");
    a.root = true;
    a.command = format!("echo {} | sudo tee {}", (to * 1e6) as i64, l.file);
    a
}

fn restart_fans(name: &str) -> Action {
    let mut a = act("restart-fans", &[name.to_string()], msg("Restart %1"), &[name.to_string()], FANS_STOP);
    a.root = true;
    a.command = format!("sudo sv restart {name}");
    a
}

fn quit(b: &Busy) -> Action {
    let a = act("quit-process", &[b.pid.to_string()], msg("Quit %1"), std::slice::from_ref(&b.name), PROGRAM_CLOSES);
    if b.mine {
        a
    } else {
        blocked(a, msg("%1 runs as another user: only that user or root can close it."), std::slice::from_ref(&b.name))
    }
}

pub fn diagnose(p: &Power) -> Report {
    let mut findings = findings(p);
    findings.sort_by_key(|f| i32::from(f.state != State::Error));
    let mut d = diagram(p, &findings);
    offer(p, &mut d, &findings);
    Report { diagram: d, inputs: None, findings }
}

fn hot(p: &Power) -> bool {
    p.temp.is_some_and(|t| t >= p.crit - HOT_MARGIN)
}

fn throttling(p: &Power) -> bool {
    p.throttle.is_some_and(|t| t >= THROTTLE_SHARE)
}

// one block per finding, in the order they are reported
#[allow(clippy::too_many_lines)]
fn findings(p: &Power) -> Vec<Finding> {
    let mut out = Vec::new();
    // Slowed down: the symptom everyone feels (sound that skips, a slow computer)
    if let Some(t) = p.throttle.filter(|_| throttling(p)) {
        out.push(finding(
            "throttling",
            "throttling",
            State::Warning,
            Some(id("cpu")),
            msg("The processor slows itself down to cool off (%1 % of the time just now): everything is slower and the sound can skip."),
            &[format!("{:.0}", t * 100.0)],
            None,
        ));
    }
    if let Some(t) = p.temp {
        if t >= p.crit - 3.0 {
            out.push(finding(
                "too-hot",
                "too-hot",
                State::Error,
                Some(id("temp")),
                msg("The processor is at %1, close to %2 where it stops itself."),
                &[degrees(t), degrees(p.crit)],
                None,
            ));
        } else if hot(p) {
            out.push(finding(
                "hot",
                "hot",
                State::Warning,
                Some(id("temp")),
                msg("The processor is hot: %1."),
                &[degrees(t)],
                None,
            ));
        }
    }
    // A limit above what the chip is made for: it heats until it slows itself down, instead of holding a steady speed
    if let Some(l) = &p.limits
        && let Some(chip) = l.chip_w
        && l.long_w > chip + 0.5
    {
        out.push(finding(
            "limit-above-chip",
            "limit-above-chip",
            State::Warning,
            Some(id("limit")),
            msg("The power limit is %1, above the %2 this processor is made for: it heats up until it slows itself down."),
            &[watts(l.long_w), watts(chip)],
            Some(power_limit(l, chip)),
        ));
    }
    if let Some(b) = &p.busy
        && b.percent >= BUSY_BLAMED
        && (hot(p) || throttling(p))
    {
        out.push(finding(
            &format!("busy:{}", b.pid),
            "busy",
            State::Warning,
            Some(id("busy")),
            msg("%1 keeps the processor busy (%2 % of a core) and heats it up."),
            &[b.name.clone(), format!("{:.0}", b.percent)],
            Some(quit(b)),
        ));
    }
    for (name, enabled, pid) in &p.services {
        if *enabled && pid.is_none() {
            out.push(finding(
                &format!("fans-stopped:{name}"),
                "fans-stopped",
                State::Error,
                p.fans.first().map(|_| fan_id(0)),
                msg("%1, the program that drives the fans, is not running: they stay at one speed however hot it gets."),
                std::slice::from_ref(name),
                Some(restart_fans(name)),
            ));
        }
    }
    if p.temp.is_some_and(|t| t >= p.crit - WARM_MARGIN)
        && !p.fans.is_empty()
        && p.fans.iter().all(|f| f.min.is_some_and(|m| f.rpm <= m + m / 10))
    {
        out.push(finding(
            "fans-slow",
            "fans-slow",
            State::Warning,
            Some(fan_id(0)),
            msg("The processor is at %1 but the fans turn at their slowest: what drives them may not see the heat."),
            &[degrees(p.temp.unwrap_or(0.0))],
            None,
        ));
    }
    if let Some(b) = &p.battery {
        let plugged = p.mains == Some(true);
        // A battery at its limit says "Discharging" for a moment now and then, with no current: only a real draw counts
        if plugged && b.status == "Discharging" && b.watts.is_some_and(|w| w >= 1.0) {
            out.push(finding(
                "running-down",
                "running-down",
                State::Warning,
                Some(id("battery")),
                msg("The charger is plugged in but the battery runs down: the charger gives less than the computer uses."),
                &[],
                None,
            ));
        } else if plugged && b.status == "Not charging" && b.capacity + 5 < b.limit.unwrap_or(100) {
            out.push(finding(
                "not-charging",
                "not-charging",
                State::Warning,
                Some(id("battery")),
                msg("The charger is plugged in but the battery does not charge (%1 %)."),
                &[b.capacity.to_string()],
                None,
            ));
        }
        if !plugged && b.capacity <= LOW_BATTERY {
            out.push(finding(
                "battery-low",
                "battery-low",
                if b.capacity <= EMPTY_BATTERY { State::Error } else { State::Warning },
                Some(id("battery")),
                msg("The battery is at %1 %: plug in the charger."),
                &[b.capacity.to_string()],
                None,
            ));
        }
        if let Some(h) = b.health.filter(|h| *h < WORN) {
            out.push(finding(
                "battery-worn",
                "battery-worn",
                State::Warning,
                Some(id("battery")),
                msg("The battery holds %1 % of what it held new: it empties faster, and only a new battery helps."),
                &[format!("{h:.0}")],
                None,
            ));
        }
    }
    if p.suspend_fails > 0 {
        let (t, mut args) = if p.suspend_failed_dev.is_empty() {
            (msg("Sleep failed %1 times since the computer started."), vec![])
        } else {
            (
                msg("Sleep failed %1 times since the computer started; the last time %2 would not sleep."),
                vec![p.suspend_failed_dev.clone()],
            )
        };
        args.insert(0, p.suspend_fails.to_string());
        out.push(finding("sleep-failed", "sleep-failed", State::Warning, None, t, &args, None));
    }
    out
}

fn word_of(kind: &str) -> &'static str {
    match kind {
        "throttling" => msg("slowed down"),
        "too-hot" | "hot" => msg("hot"),
        "limit-above-chip" => msg("too high"),
        "busy" => msg("busy"),
        "fans-stopped" => msg("not driven"),
        "fans-slow" => msg("slowest"),
        "running-down" => msg("running down"),
        "not-charging" => msg("not charging"),
        "battery-low" => msg("low"),
        "battery-worn" => msg("worn"),
        _ => msg("problem"),
    }
}

fn battery_word(status: &str) -> &'static str {
    match status {
        "Charging" => msg("charging"),
        "Discharging" => msg("in use"),
        "Full" => msg("full"),
        "Not charging" => msg("not charging"),
        _ => msg("unknown"),
    }
}

// builds the whole diagram, column by column
#[allow(clippy::too_many_lines)]
fn diagram(p: &Power, findings: &[Finding]) -> Diagram {
    let mut nodes: Vec<Node> = Vec::new();
    let mut edges = Vec::new();

    // Power source
    if let Some(on) = p.mains {
        let mut n = node(
            id("charger"),
            "source",
            msg("Charger").into(),
            if on { msg("plugged in") } else { msg("unplugged") }.into(),
            if on { State::Ok } else { State::Idle },
            "",
            "plug",
        );
        n.details.push(("Online".into(), if on { "yes" } else { "no" }.into()));
        nodes.push(n);
    }
    if let Some(b) = &p.battery {
        let mut n = node(id("battery"), "source", msg("Battery").into(), String::new(), State::Ok, "", "battery");
        let blip = p.mains == Some(true) && b.status == "Discharging" && !b.watts.is_some_and(|w| w >= 1.0);
        let word = if blip { msg("on the charger") } else { battery_word(&b.status) };
        // The health stays in the details (and in a finding once worn): the card keeps to what changes
        n.sub(vec![part("%1 %", &[b.capacity.to_string()]), part(word, &[])]);
        n.details.push(("Charge".into(), format!("{} %", b.capacity)));
        n.details.push(("Status".into(), b.status.clone()));
        if let Some(h) = b.health {
            n.details.push(("Health".into(), format!("{h:.0} %")));
        }
        if let Some(c) = b.cycles {
            n.details.push(("Cycles".into(), c.to_string()));
        }
        if let Some(w) = b.watts {
            n.details.push(("Power".into(), watts(w)));
        }
        if let Some(l) = b.limit {
            n.details.push(("Charges up to".into(), format!("{l} %")));
        }
        if !b.model.is_empty() {
            n.details.push(("Model".into(), b.model.clone()));
        }
        nodes.push(n);
    }
    if p.mains.is_some() && p.battery.is_some() {
        edges.push(edge(&id("charger"), &id("battery"), State::Ok, ""));
    }

    // Limits
    if let Some(l) = &p.limits {
        let mut n = node(id("limit"), "limits", msg("Power limit").into(), String::new(), State::Ok, "", "gauge");
        n.sub(vec![match l.chip_w {
            Some(c) => part("%1 / %2", &[watts(l.long_w), watts(c)]),
            None => part("%1", &[watts(l.long_w)]),
        }]);
        n.details.push(("Long term".into(), watts(l.long_w)));
        if let Some(s) = l.short_w {
            n.details.push(("Short term".into(), watts(s)));
        }
        if let Some(c) = l.chip_w {
            n.details.push(("Made for".into(), watts(c)));
        }
        n.details.push(("File".into(), l.file.clone()));
        nodes.push(n);
    }
    if !p.governor.is_empty() {
        let mut n =
            node(id("profile"), "limits", msg("Energy preference").into(), String::new(), State::Ok, "", "sliders-horizontal");
        n.sub(vec![if p.epp.is_empty() { words(&p.governor) } else { words(&p.epp) }]);
        n.details.push(("Governor".into(), p.governor.clone()));
        if !p.epp.is_empty() {
            n.details.push(("Energy preference".into(), p.epp.clone()));
        }
        if !p.driver.is_empty() {
            n.details.push(("Driver".into(), p.driver.clone()));
        }
        if let Some(t) = p.turbo {
            n.details.push(("Turbo".into(), if t { "on" } else { "off" }.into()));
        }
        nodes.push(n);
    }

    // Processor
    // "Core i5-1038NG7": the maker is in the details, the card stays narrow
    let short = p.model.trim_start_matches("Intel ").trim_start_matches("AMD ");
    let title = if p.model.is_empty() { msg("Processor").to_string() } else { short.to_string() };
    let mut cpu = node(id("cpu"), "processor", title, String::new(), State::Ok, "", "cpu");
    let mut sub: Vec<Part> = Vec::new();
    if let Some(m) = p.mhz {
        sub.push(part("%1 GHz", &[format!("{:.1}", m / 1000.0)]));
    }
    if let Some(l) = p.load {
        sub.push(part(msg("%1 % busy"), &[format!("{l:.0}")]));
    }
    cpu.sub(sub);
    if let Some(m) = p.mhz {
        cpu.details.push(("Speed".into(), format!("{m:.0} MHz")));
    }
    if let Some(m) = p.max_mhz {
        cpu.details.push(("Fastest".into(), format!("{m:.0} MHz")));
    }
    if let Some(l) = p.load {
        cpu.details.push(("Busy".into(), format!("{l:.0} %")));
    }
    if let Some(t) = p.throttle {
        cpu.details.push(("Slowed down".into(), format!("{:.0} % of the time", t * 100.0)));
    }
    nodes.push(cpu);
    for s in ["limit", "profile"] {
        if nodes.iter().any(|n| n.id == id(s)) {
            edges.push(edge(&id(s), &id("cpu"), State::Ok, ""));
        }
    }
    if p.battery.is_some() {
        edges.push(edge(&id("battery"), &id(if p.limits.is_some() { "limit" } else { "cpu" }), State::Ok, ""));
    } else if p.mains.is_some() {
        edges.push(edge(&id("charger"), &id(if p.limits.is_some() { "limit" } else { "cpu" }), State::Ok, ""));
    }
    if let Some(b) = &p.busy {
        let mut n = node(id("busy"), "processor", b.name.clone(), String::new(), State::Ok, "", "terminal");
        n.sub(vec![part(msg("%1 % of a core"), &[format!("{:.0}", b.percent)])]);
        n.details.push(("Process id".into(), b.pid.to_string()));
        nodes.push(n);
        edges.push(edge(&id("busy"), &id("cpu"), State::Ok, ""));
    }

    // Heat
    if let Some(t) = p.temp {
        let mut n = node(id("temp"), "heat", msg("Processor").into(), degrees(t), State::Ok, "", "thermometer");
        n.details.push(("Now".into(), format!("{t:.1} °C")));
        n.details.push(("Stops itself at".into(), degrees(p.crit)));
        nodes.push(n);
        edges.push(edge(&id("cpu"), &id("temp"), State::Ok, ""));
    }
    if let Some(t) = p.disk_temp {
        nodes.push(node(id("disk"), "heat", msg("Disk").into(), degrees(t), State::Ok, "", "hard-drive"));
    }

    // Cooling
    let many = p.fans.len() > 1;
    for (i, f) in p.fans.iter().enumerate() {
        let title = if f.label.parse::<u32>().is_ok() {
            if many { part(msg("Fan %1"), std::slice::from_ref(&f.label)) } else { part(msg("Fan"), &[]) }
        } else {
            part("%1", std::slice::from_ref(&f.label))
        };
        let mut n =
            node(fan_id(i), "cooling", String::new(), String::new(), if f.rpm > 0 { State::Ok } else { State::Idle }, "", "fan");
        n.titled(title);
        let mut sub = vec![part("%1 rpm", &[f.rpm.to_string()])];
        if let Some(s) = fan_share(f) {
            sub.push(part("%1 %", &[format!("{s:.0}")]));
        }
        n.sub(sub);
        n.details.push(("Speed".into(), format!("{} rpm", f.rpm)));
        if let Some(s) = fan_share(f) {
            n.details.push(("Share of its range".into(), format!("{s:.0} %")));
        }
        if let Some(m) = f.min {
            n.details.push(("Slowest".into(), format!("{m} rpm")));
        }
        if let Some(m) = f.max {
            n.details.push(("Fastest".into(), format!("{m} rpm")));
        }
        nodes.push(n);
        if p.temp.is_some() {
            edges.push(edge(&id("temp"), &fan_id(i), State::Ok, ""));
        }
    }

    // The findings on their boxes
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

    let services = p
        .services
        .iter()
        .map(|(name, _, pid)| Service {
            name: name.clone(),
            state: if pid.is_some() { State::Ok } else { State::Error },
            word: if pid.is_some() { msg("running") } else { msg("stopped") }.into(),
            pid: *pid,
            actions: vec![restart_fans(name)],
        })
        .collect();
    nodes.sort_by_key(|x| COLUMNS.iter().position(|(c, _)| *c == x.column).unwrap_or(9));
    Diagram {
        domain: "power".into(),
        columns: COLUMNS.iter().map(|(i, t)| Column { id: (*i).into(), title: (*t).into() }).collect(),
        nodes,
        edges,
        services,
    }
}

/// What each box can do: the repairs of its findings, then what it offers
fn offer(p: &Power, d: &mut Diagram, findings: &[Finding]) {
    for x in &mut d.nodes {
        let mut out: Vec<Action> =
            findings.iter().filter(|f| f.node.as_ref() == Some(&x.id)).filter_map(|f| f.action.clone()).collect();
        let mut add = |a: Action| {
            if !out.iter().any(|o| o.verb == a.verb && o.args == a.args) {
                out.push(a);
            }
        };
        if x.id == id("busy")
            && let Some(b) = &p.busy
        {
            add(quit(b));
        } else if x.column == "cooling" {
            for (name, ..) in &p.services {
                add(restart_fans(name));
            }
        }
        x.actions = out;
    }
}

/// The file of the long-term power limit, for the action that writes it (never another file)
pub fn limit_file() -> Option<PathBuf> {
    let mut p = Power::default();
    p.read_limits();
    p.limits.map(|l| PathBuf::from(l.file))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Power {
        Power {
            mains: Some(true),
            battery: Some(Battery {
                status: "Full".into(),
                capacity: 100,
                health: Some(90.0),
                cycles: Some(300),
                model: "bq20z451".into(),
                watts: None,
                limit: None,
            }),
            limits: Some(Limits { long_w: 25.0, chip_w: Some(28.0), short_w: Some(30.0), file: "/x".into() }),
            governor: "powersave".into(),
            epp: "balance_performance".into(),
            driver: "intel_pstate".into(),
            turbo: Some(true),
            model: "Intel Core i5-1038NG7".into(),
            mhz: Some(1800.0),
            max_mhz: Some(3800.0),
            load: Some(8.0),
            busy: None,
            temp: Some(55.0),
            crit: 100.0,
            disk_temp: Some(30.0),
            fans: vec![Fan { label: "1".into(), rpm: 1300, min: Some(1250), max: Some(6336) }],
            throttle: Some(0.0),
            services: vec![("t2fanrd".into(), true, Some(1))],
            suspend_fails: 0,
            suspend_failed_dev: String::new(),
        }
    }

    fn kinds(p: &Power) -> Vec<String> {
        diagnose(p).findings.into_iter().map(|f| f.kind).collect()
    }

    #[test]
    fn healthy_has_nothing_to_say() {
        let r = diagnose(&healthy());
        assert!(r.findings.is_empty(), "{:?}", r.findings);
        assert!(r.diagram.nodes.iter().all(|n| n.state == State::Ok));
        assert_eq!(r.diagram.columns.len(), 5);
    }

    #[test]
    fn a_limit_above_the_chip_offers_the_chip_limit_as_root() {
        let mut p = healthy();
        p.limits.as_mut().unwrap().long_w = 100.0;
        let r = diagnose(&p);
        let f = r.findings.iter().find(|f| f.kind == "limit-above-chip").unwrap();
        let a = f.action.as_ref().unwrap();
        assert!(a.root && a.command.contains("tee /x"), "{a:?}");
        assert_eq!(a.args, vec!["28000000"]);
        assert_eq!(a.label, "Set the power limit to 28 W");
    }

    #[test]
    fn slowed_down_and_hot_blames_the_busy_program() {
        let mut p = healthy();
        p.throttle = Some(0.4);
        p.temp = Some(96.0);
        p.busy = Some(Busy { pid: 42, name: "cargo".into(), percent: 380.0, mine: true });
        let k = kinds(&p);
        assert!(k.contains(&"throttling".into()) && k.contains(&"hot".into()) && k.contains(&"busy".into()), "{k:?}");
        let r = diagnose(&p);
        let busy = r.diagram.nodes.iter().find(|n| n.id == "power:busy").unwrap();
        assert_eq!(busy.actions[0].verb, "quit-process");
        assert!(busy.actions[0].blocked.is_empty());
    }

    #[test]
    fn a_busy_program_of_another_user_cannot_be_closed() {
        let mut p = healthy();
        p.busy = Some(Busy { pid: 1, name: "root-thing".into(), percent: 90.0, mine: false });
        let r = diagnose(&p);
        assert!(r.findings.is_empty(), "busy but cool: nothing to blame");
        let busy = r.diagram.nodes.iter().find(|n| n.id == "power:busy").unwrap();
        assert!(!busy.actions[0].blocked.is_empty());
    }

    #[test]
    fn fans_at_their_slowest_while_warm() {
        let mut p = healthy();
        p.temp = Some(85.0);
        assert!(kinds(&p).contains(&"fans-slow".into()));
        p.fans[0].rpm = 4000;
        assert!(!kinds(&p).contains(&"fans-slow".into()));
    }

    #[test]
    fn a_stopped_fan_service_is_an_error_with_its_restart() {
        let mut p = healthy();
        p.services[0].2 = None;
        let r = diagnose(&p);
        let f = &r.findings[0];
        assert_eq!((f.kind.as_str(), f.state), ("fans-stopped", State::Error));
        assert_eq!(f.action.as_ref().unwrap().command, "sudo sv restart t2fanrd");
    }

    #[test]
    fn battery_states() {
        let mut p = healthy();
        p.battery.as_mut().unwrap().status = "Discharging".into();
        assert!(kinds(&p).is_empty(), "no current: a blip of the firmware");
        p.battery.as_mut().unwrap().watts = Some(6.5);
        assert_eq!(kinds(&p), vec!["running-down"]);
        p.mains = Some(false);
        p.battery.as_mut().unwrap().capacity = 5;
        let r = diagnose(&p);
        assert_eq!((r.findings[0].kind.as_str(), r.findings[0].state), ("battery-low", State::Error));
        // Stopped at its charge limit: not a problem
        let mut p = healthy();
        let b = p.battery.as_mut().unwrap();
        b.status = "Not charging".into();
        b.capacity = 79;
        b.limit = Some(80);
        assert!(kinds(&p).is_empty());
        p.battery.as_mut().unwrap().capacity = 50;
        assert_eq!(kinds(&p), vec!["not-charging"]);
        p.battery.as_mut().unwrap().health = Some(55.0);
        assert!(kinds(&p).contains(&"battery-worn".into()));
    }

    #[test]
    fn sleep_failures_name_the_device() {
        let mut p = healthy();
        p.suspend_fails = 2;
        p.suspend_failed_dev = "0000:00:14.0".into();
        let f = &diagnose(&p).findings[0];
        assert_eq!(f.text, "Sleep failed 2 times since the computer started; the last time 0000:00:14.0 would not sleep.");
    }

    #[test]
    fn names_of_processors() {
        assert_eq!(cpu_name(" Intel(R) Core(TM) i5-1038NG7 CPU @ 2.00GHz"), "Intel Core i5-1038NG7");
        assert_eq!(cpu_name(" AMD Ryzen 7 7840U w/ Radeon  780M Graphics"), "AMD Ryzen 7 7840U w/ Radeon 780M Graphics");
        assert_eq!(proc_ticks("42 (a (b) c) R 1 2 3 4 5 6 7 8 9 10 100 50 0"), Some(150));
    }

    #[test]
    fn every_icon_is_known() {
        let mut p = healthy();
        p.busy = Some(Busy { pid: 42, name: "cargo".into(), percent: 90.0, mine: true });
        for n in diagnose(&p).diagram.nodes {
            assert!(crate::sound::ICONS.contains(&n.icon.as_str()), "{}", n.icon);
        }
    }
}
