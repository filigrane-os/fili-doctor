//! The Wi-Fi as a diagram, from what reaches a name down to the card: Name resolution → Gateway → Address → Network → Card.
//! The connection works when every box from right to left works, so the first broken one, from the card up, is the cause
//! and what is left of it only waits.
//!
//! Read without root: iwd on the system bus (busctl), `ip -j`, /etc/resolv.conf, /sys/class/rfkill, `iw` for the power
//! saving. The two tests that send something (one ping of the gateway, one name looked up) run only when asked
//! (`check(true)`: the command line, the Wi-Fi page opened, "Test the connection"); a window that follows the changes
//! shows the last answer for two minutes.
//!
//! `diagnose` is a pure function of `Net`: the tests build broken states by hand.
use crate::dbus;
use crate::model::{Action, Column, Diagram, Finding, Node, Part, Report, Service, State, part};
use crate::sound::{act, blocked, edge, finding, msg, node};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::{fs, path::Path};

/// The name looked up by the test of name resolution
const PROBE_NAME: &str = "voidlinux.org";
/// How long the answer of a test is shown without testing again
const PROBE_KEEP: i64 = 120;
/// Below this signal (dBm), a Wi-Fi connection is slow and drops
const WEAK: i64 = -78;

const DROPS: &str = msg("The Wi-Fi drops for a few seconds.");
const IWD_RESTART: &str = msg("The Wi-Fi drops for a few seconds while iwd starts again.");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Radio {
    /// Blocked by software (rfkill, a key): can be lifted
    pub soft: bool,
    /// Blocked by a switch of the computer
    pub hard: bool,
    /// This user may lift it (/dev/rfkill writable)
    pub writable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Card {
    pub name: String,
    pub model: String,
    pub vendor: String,
    pub powered: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Device {
    /// The interface: "wlp229s0"
    pub name: String,
    pub address: String,
    pub powered: bool,
    pub mode: String,
}

#[derive(Clone, Debug, Default)]
pub struct Station {
    /// iwd's word: connected, disconnected, connecting, disconnecting, roaming
    pub state: String,
    /// The network it is on (or joining), by name
    pub network: String,
    pub security: String,
    /// dBm
    pub rssi: Option<i64>,
    /// MHz
    pub frequency: Option<i64>,
    /// Seconds
    pub connected_time: Option<i64>,
    /// Link speeds, kbit/s
    pub tx_kbit: Option<i64>,
    pub rx_kbit: Option<i64>,
    pub channel: Option<i64>,
}

/// A network in range
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub name: String,
    /// dBm
    pub signal: i64,
    pub known: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Address {
    pub ip: String,
    pub prefix: u8,
    /// From the network (DHCP), not set by hand
    pub dynamic: bool,
    /// Seconds left on the lease
    pub valid: Option<i64>,
}

/// The answer of the tests that send something
#[derive(Clone, Debug, Default)]
pub struct Probe {
    pub t: i64,
    pub gateway: String,
    /// Milliseconds of the gateway's answer, None: no answer
    pub gateway_ms: Option<f64>,
    /// A name was found (`PROBE_NAME`)
    pub names: bool,
    /// Milliseconds to open a connection to `PROBE_NAME` (port 443), None: no answer or not tried
    pub internet_ms: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Net {
    /// iwd is on the system bus
    pub iwd: bool,
    pub iwd_pid: Option<u32>,
    pub radio: Option<Radio>,
    pub card: Option<Card>,
    pub device: Option<Device>,
    pub station: Option<Station>,
    /// Strongest first
    pub nearby: Vec<Seen>,
    pub driver: String,
    pub power_save: Option<bool>,
    /// IPv4 addresses of the Wi-Fi interface
    pub addresses: Vec<Address>,
    /// Its global IPv6 addresses ("2a01:…/64")
    pub ipv6: Vec<String>,
    /// The gateway of the default route through the Wi-Fi
    pub gateway: Option<String>,
    /// The default route goes through another interface (a cable): the Wi-Fi is not what carries the traffic
    pub other_route: Option<String>,
    /// Name servers of /etc/resolv.conf
    pub dns: Vec<String>,
    /// A Bluetooth headset is connected (its name): with power saving on, its sound skips
    pub bt_audio: Option<String>,
    pub probe: Option<Probe>,
    pub now: i64,
}

static LAST_PROBE: Mutex<Option<Probe>> = Mutex::new(None);

/// A fresh check of the live system; `probe`: ping the gateway and look up a name now, else show the last answers
pub fn check(probe: bool) -> Report {
    let mut n = Net::read();
    if let Some(gw) = n.gateway.clone() {
        let mut last = LAST_PROBE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let fresh = last.as_ref().filter(|p| p.gateway == gw && n.now - p.t < PROBE_KEEP).cloned();
        n.probe = if probe {
            let p = Probe::run(&gw, n.now);
            *last = Some(p.clone());
            Some(p)
        } else {
            fresh
        };
    }
    diagnose(&n)
}

impl Net {
    pub fn read() -> Net {
        let mut n = Net { now: crate::stack::now(), ..Default::default() };
        n.radio = radio("wlan");
        n.iwd_pid = pid_of("iwd");
        if let Some(o) = dbus::objects("net.connman.iwd") {
            n.iwd = true;
            n.read_iwd(&o);
        }
        let dev = n.device.as_ref().map(|d| d.name.clone()).or_else(wireless_interface);
        if let Some(dev) = dev {
            n.driver = fs::read_link(format!("/sys/class/net/{dev}/device/driver"))
                .ok()
                .and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned()))
                .unwrap_or_default();
            n.power_save = output("iw", &["dev", &dev, "get", "power_save"])
                .map(|t| t.contains("Power save: on"))
                .filter(|_| !n.driver.is_empty());
            n.addresses = addresses(&output("ip", &["-j", "-4", "addr", "show", "dev", &dev]).unwrap_or_default());
            n.ipv6 = addresses6(&output("ip", &["-j", "-6", "addr", "show", "dev", &dev, "scope", "global"]).unwrap_or_default());
            let (gw, other) = default_route(&output("ip", &["-j", "route", "show", "default"]).unwrap_or_default(), &dev);
            n.gateway = gw;
            n.other_route = other;
        }
        n.dns = nameservers(&fs::read_to_string("/etc/resolv.conf").unwrap_or_default());
        n.bt_audio = dbus::objects("org.bluez").and_then(|o| {
            dbus::with(&o, "org.bluez.Device1")
                .into_iter()
                .find(|(_, p)| dbus::flag(p, "Connected") && dbus::text(p, "Icon").starts_with("audio"))
                .map(|(_, p)| dbus::text(p, "Alias"))
        });
        n
    }

    fn read_iwd(&mut self, o: &dbus::Objects) {
        if let Some((_, p)) = dbus::with(o, "net.connman.iwd.Adapter").first() {
            self.card = Some(Card {
                name: dbus::text(p, "Name"),
                model: dbus::text(p, "Model"),
                vendor: dbus::text(p, "Vendor"),
                powered: dbus::flag(p, "Powered"),
            });
        }
        let Some((path, p)) =
            dbus::with(o, "net.connman.iwd.Device").into_iter().find(|(_, p)| dbus::text(p, "Mode") == "station")
        else {
            return;
        };
        self.device = Some(Device {
            name: dbus::text(p, "Name"),
            address: dbus::text(p, "Address"),
            powered: dbus::flag(p, "Powered"),
            mode: dbus::text(p, "Mode"),
        });
        let known_name = |net: &str| -> (String, bool) {
            o.get(net)
                .and_then(|i| i.get("net.connman.iwd.Network"))
                .map(|p| (dbus::text(p, "Name"), p.get("KnownNetwork").is_some_and(|k| k.as_str().is_some_and(|s| s != "/"))))
                .unwrap_or_default()
        };
        if let Some(s) = o.get(path).and_then(|i| i.get("net.connman.iwd.Station")) {
            let network = s.get("ConnectedNetwork").and_then(|v| v.as_str()).map(|p| known_name(p).0).unwrap_or_default();
            let mut st = Station { state: dbus::text(s, "State"), network, ..Default::default() };
            if st.state == "connected"
                && let Some(d) = dbus::call("net.connman.iwd", path, "net.connman.iwd.StationDiagnostic", "GetDiagnostics")
                    .and_then(|v| v.get(0).cloned())
            {
                let get = |k: &str| d.get(k).and_then(|x| x.get("data")).cloned();
                st.rssi = get("RSSI").and_then(|v| v.as_i64());
                st.frequency = get("Frequency").and_then(|v| v.as_i64());
                st.connected_time = get("ConnectedTime").and_then(|v| v.as_i64());
                // iwd counts in 100 kbit/s
                st.tx_kbit = get("TxBitrate").and_then(|v| v.as_i64()).map(|b| b * 100);
                st.rx_kbit = get("RxBitrate").and_then(|v| v.as_i64()).map(|b| b * 100);
                st.channel = get("Channel").and_then(|v| v.as_i64());
                st.security = get("Security").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            }
            self.station = Some(st);
            if let Some(list) = dbus::call("net.connman.iwd", path, "net.connman.iwd.Station", "GetOrderedNetworks")
                .and_then(|v| v.get(0).cloned())
                .and_then(|v| v.as_array().cloned())
            {
                for e in list {
                    let (Some(p), Some(sig)) = (e.get(0).and_then(|x| x.as_str()), e.get(1).and_then(serde_json::Value::as_i64))
                    else {
                        continue;
                    };
                    let (name, known) = known_name(p);
                    if !name.is_empty() {
                        self.nearby.push(Seen { name, signal: sig / 100, known });
                    }
                }
            }
        }
    }
}

impl Probe {
    fn run(gateway: &str, now: i64) -> Probe {
        let gateway_ms = output("ping", &["-n", "-c", "1", "-W", "1", gateway]).and_then(|t| {
            let i = t.find("time=")?;
            t[i + 5..].split_whitespace().next()?.parse::<f64>().ok()
        });
        let names = Command::new("timeout")
            .args(["3", "getent", "ahostsv4", PROBE_NAME])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        // One connection opened and closed, no byte sent: the way out answers
        let internet_ms = if names {
            use std::net::ToSocketAddrs;
            (PROBE_NAME, 443).to_socket_addrs().ok().and_then(|mut a| a.find(std::net::SocketAddr::is_ipv4)).and_then(|a| {
                let t = std::time::Instant::now();
                std::net::TcpStream::connect_timeout(&a, std::time::Duration::from_secs(3))
                    .ok()
                    .map(|_| t.elapsed().as_secs_f64() * 1000.0)
            })
        } else {
            None
        };
        Probe { t: now, gateway: gateway.into(), gateway_ms, names, internet_ms }
    }
}

fn output(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The radio of `kind` (wlan, bluetooth) in /sys/class/rfkill: blocked by software or by a switch
pub fn radio(kind: &str) -> Option<Radio> {
    let mut found: Option<Radio> = None;
    for e in fs::read_dir("/sys/class/rfkill").ok()?.flatten() {
        let read = |f: &str| fs::read_to_string(e.path().join(f)).unwrap_or_default().trim().to_string();
        if read("type") != kind {
            continue;
        }
        let r = found.get_or_insert_with(Radio::default);
        r.soft |= read("soft") == "1";
        r.hard |= read("hard") == "1";
    }
    if let Some(r) = &mut found {
        r.writable = crate::sys::access(c"/dev/rfkill", libc::W_OK);
    }
    found
}

/// The process id of a program running as `comm` (any user): iwd, bluetoothd
pub fn pid_of(comm: &str) -> Option<u32> {
    fs::read_dir("/proc").ok()?.flatten().find_map(|e| {
        let pid: u32 = e.file_name().to_str()?.parse().ok()?;
        (fs::read_to_string(e.path().join("comm")).ok()?.trim() == comm).then_some(pid)
    })
}

/// A wireless interface iwd does not show (iwd stopped): the first that has a wireless/ directory
fn wireless_interface() -> Option<String> {
    fs::read_dir("/sys/class/net")
        .ok()?
        .flatten()
        .find_map(|e| Path::new(&e.path()).join("wireless").exists().then(|| e.file_name().to_string_lossy().into_owned()))
}

/// `ip -j -4 addr show dev X`
pub fn addresses(json: &str) -> Vec<Address> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out = Vec::new();
    for i in v.as_array().into_iter().flatten() {
        for a in i.get("addr_info").and_then(|x| x.as_array()).into_iter().flatten() {
            if a.get("family").and_then(|x| x.as_str()) != Some("inet") {
                continue;
            }
            out.push(Address {
                ip: a.get("local").and_then(|x| x.as_str()).unwrap_or("").into(),
                prefix: a.get("prefixlen").and_then(serde_json::Value::as_u64).and_then(|v| u8::try_from(v).ok()).unwrap_or(0),
                dynamic: a.get("dynamic").and_then(serde_json::Value::as_bool).unwrap_or(false),
                valid: a.get("valid_life_time").and_then(serde_json::Value::as_i64).filter(|&s| s < i64::from(u32::MAX)),
            });
        }
    }
    out
}

/// `ip -j -6 addr show … scope global`: "address/prefix", the temporary ones (privacy) after the stable one
pub fn addresses6(json: &str) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out: Vec<(bool, String)> = Vec::new();
    for i in v.as_array().into_iter().flatten() {
        for a in i.get("addr_info").and_then(|x| x.as_array()).into_iter().flatten() {
            if a.get("family").and_then(|x| x.as_str()) != Some("inet6")
                || a.get("scope").and_then(|x| x.as_str()) == Some("link")
            {
                continue;
            }
            let ip = a.get("local").and_then(|x| x.as_str()).unwrap_or("");
            let prefix = a.get("prefixlen").and_then(serde_json::Value::as_u64).unwrap_or(0);
            if !ip.is_empty() {
                out.push((a.get("temporary").and_then(serde_json::Value::as_bool).unwrap_or(false), format!("{ip}/{prefix}")));
            }
        }
    }
    out.sort_by_key(|(t, _)| *t);
    out.into_iter().map(|(_, a)| a).collect()
}

/// `ip -j route show default`: the gateway through `dev`, and the interface of a default route that goes elsewhere
pub fn default_route(json: &str, dev: &str) -> (Option<String>, Option<String>) {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let routes: Vec<&serde_json::Value> = v.as_array().into_iter().flatten().collect();
    let metric = |r: &serde_json::Value| r.get("metric").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let ours = routes.iter().filter(|r| r.get("dev").and_then(|d| d.as_str()) == Some(dev)).min_by_key(|r| metric(r));
    let other = routes.iter().filter(|r| r.get("dev").and_then(|d| d.as_str()) != Some(dev)).min_by_key(|r| metric(r));
    let gw = ours.and_then(|r| r.get("gateway")).and_then(|g| g.as_str()).map(String::from);
    let other = other
        .filter(|o| ours.is_none_or(|r| metric(o) < metric(r)))
        .and_then(|r| r.get("dev"))
        .and_then(|d| d.as_str())
        .map(String::from);
    (gw, other)
}

pub fn nameservers(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn v4(ip: &str) -> Option<u32> {
    let p: Vec<u32> = ip.split('.').filter_map(|x| x.parse().ok()).collect();
    (p.len() == 4).then(|| p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3])
}

/// `ip` is inside `net/prefix`
fn within(ip: &str, net: &str, prefix: u8) -> bool {
    match (v4(ip), v4(net)) {
        (Some(a), Some(b)) if prefix > 0 => {
            let mask = u32::MAX << (32 - u32::from(prefix.min(32)));
            a & mask == b & mask
        }
        _ => true,
    }
}

pub fn signal_word(dbm: i64) -> &'static str {
    match dbm {
        s if s >= -60 => msg("strong"),
        s if s >= -70 => msg("good"),
        s if s >= WEAK => msg("fair"),
        _ => msg("weak"),
    }
}

/// "21 h", "35 min", "50 s"
fn span(s: i64) -> String {
    match s {
        s if s >= 2 * 3600 => format!("{} h", s / 3600),
        s if s >= 120 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

const COLUMNS: [(&str, &str); 6] = [
    ("internet", msg("Internet")),
    ("dns", msg("Name resolution")),
    ("gateway", msg("Gateway")),
    ("address", msg("Address")),
    ("network", msg("Network")),
    ("card", msg("Card")),
];

fn id(c: &str) -> String {
    format!("wifi:{c}")
}

pub fn diagnose(n: &Net) -> Report {
    let mut findings = findings(n);
    findings.sort_by_key(|f| i32::from(f.state != State::Error));
    let mut d = diagram(n, &findings);
    offer(n, &mut d, &findings);
    Report { diagram: d, inputs: None, findings }
}

/// The networks in range that this computer knows, strongest first
fn known_nearby(n: &Net) -> Vec<&Seen> {
    n.nearby.iter().filter(|s| s.known).collect()
}

fn reconnect(n: &Net) -> Action {
    let net = n.station.as_ref().map(|s| s.network.clone()).unwrap_or_default();
    act("wifi-reconnect", &[], msg("Reconnect"), &[net], DROPS)
}

fn restart_iwd() -> Action {
    let mut a = act("restart-iwd", &[], msg("Restart iwd"), &[], IWD_RESTART);
    a.root = true;
    a.command = "sudo sv restart iwd".into();
    a
}

fn unblock(n: &Net) -> Action {
    let a = act("unblock-wifi", &[], msg("Turn the Wi-Fi radio on"), &[], "");
    if n.radio.as_ref().is_some_and(|r| r.writable) {
        a
    } else {
        blocked(
            a,
            msg("Only an administrator can lift the block: run %1 in a terminal, or press the Wi-Fi key."),
            &["sudo rfkill unblock wlan".into()],
        )
    }
}

// one block per finding, in the order they are reported
#[allow(clippy::too_many_lines)]
fn findings(n: &Net) -> Vec<Finding> {
    let mut out = Vec::new();
    let card = Some(id("card"));
    let network = Some(id("network"));
    if !n.iwd {
        out.push(finding(
            "iwd-stopped",
            "iwd-stopped",
            State::Error,
            card,
            msg("iwd, the program that runs the Wi-Fi, is not running: nothing can connect."),
            &[],
            Some(restart_iwd()),
        ));
        return out;
    }
    if let Some(r) = &n.radio {
        if r.hard {
            out.push(finding(
                "radio-switch",
                "radio-switch",
                State::Error,
                card,
                msg("The Wi-Fi radio is off by a switch or a key of the computer: turn it back on there."),
                &[],
                None,
            ));
            return out;
        }
        if r.soft {
            out.push(finding(
                "radio-blocked",
                "radio-blocked",
                State::Error,
                card,
                msg("The Wi-Fi radio is blocked (airplane mode or rfkill): the card cannot see any network."),
                &[],
                Some(unblock(n)),
            ));
            return out;
        }
    }
    let Some(dev) = &n.device else {
        if n.other_route.is_none() {
            out.push(finding(
                "no-card",
                "no-card",
                State::Warning,
                card,
                msg("iwd sees no Wi-Fi card: its driver may not be loaded."),
                &[],
                None,
            ));
        }
        return out;
    };
    if !dev.powered || n.card.as_ref().is_some_and(|c| !c.powered) {
        out.push(finding(
            "wifi-off",
            "wifi-off",
            State::Error,
            card,
            msg("The Wi-Fi is turned off."),
            &[],
            Some(act("wifi-power", &["on".into()], msg("Turn the Wi-Fi on"), &[], "")),
        ));
        return out;
    }
    let st = n.station.clone().unwrap_or_default();
    match st.state.as_str() {
        "connected" => {}
        "connecting" | "roaming" => {
            out.push(finding(
                "connecting",
                "connecting",
                State::Warning,
                network,
                msg("Joining %1…"),
                std::slice::from_ref(&st.network),
                None,
            ));
            return out;
        }
        _ => {
            let known = known_nearby(n);
            match known.first() {
                Some(best) => out.push(finding(
                    "disconnected",
                    "disconnected",
                    State::Error,
                    network,
                    msg("The Wi-Fi is not connected, though %1, a network it knows, is in range."),
                    std::slice::from_ref(&best.name),
                    Some(act(
                        "wifi-connect",
                        std::slice::from_ref(&best.name),
                        msg("Connect to %1"),
                        std::slice::from_ref(&best.name),
                        "",
                    )),
                )),
                None => out.push(finding(
                    "no-known-network",
                    "no-known-network",
                    State::Warning,
                    network,
                    msg("No network this computer knows is in range: choose one in the network panel of the bar."),
                    &[],
                    None,
                )),
            }
            return out;
        }
    }
    let Some(addr) = n.addresses.first() else {
        out.push(finding(
            "no-address",
            "no-address",
            State::Error,
            Some(id("address")),
            msg("Connected to %1, but the network gave no address: nothing can go through."),
            std::slice::from_ref(&st.network),
            Some(reconnect(n)),
        ));
        return out;
    };
    let Some(gw) = &n.gateway else {
        if n.other_route.is_none() {
            out.push(finding(
                "no-route",
                "no-route",
                State::Error,
                Some(id("gateway")),
                msg("The computer has an address but no way out to the Internet (no gateway)."),
                &[],
                Some(reconnect(n)),
            ));
            return out;
        }
        return out;
    };
    if !within(gw, &addr.ip, addr.prefix) {
        out.push(finding(
            "stale-address",
            "stale-address",
            State::Error,
            Some(id("address")),
            msg("The address %1 does not belong to the network of the gateway %2: it is left over from another network."),
            &[addr.ip.clone(), gw.clone()],
            Some(reconnect(n)),
        ));
        return out;
    }
    if let Some(p) = &n.probe {
        if p.gateway_ms.is_none() {
            out.push(finding(
                "gateway-silent",
                "gateway-silent",
                State::Error,
                Some(id("gateway")),
                msg("The gateway %1 does not answer: the connection is stuck (often an old address after a move or a sleep)."),
                std::slice::from_ref(gw),
                Some(reconnect(n)),
            ));
            return out;
        }
        if !p.names {
            out.push(finding(
                "names-failing",
                "names-failing",
                State::Error,
                Some(id("dns")),
                msg("The gateway answers, but names are not found: pages do not open though the network works."),
                &[],
                Some(reconnect(n)),
            ));
        } else if p.internet_ms.is_none() {
            out.push(finding(
                "no-internet",
                "no-internet",
                State::Error,
                Some(id("internet")),
                msg("Names are found, but %1 does not answer: the box has no Internet, or a login page of the network waits in the browser."),
                &[PROBE_NAME.into()],
                Some(reconnect(n)),
            ));
        }
    }
    if n.dns.is_empty() {
        out.push(finding(
            "no-dns",
            "no-dns",
            State::Error,
            Some(id("dns")),
            msg("No name server is set: pages do not open though the network works."),
            &[],
            Some(reconnect(n)),
        ));
    }
    if let Some(rssi) = st.rssi.filter(|&r| r < WEAK) {
        out.push(finding(
            "weak-signal",
            "weak-signal",
            State::Warning,
            network.clone(),
            msg("The signal of %1 is weak (%2 dBm): the connection is slow and drops. Move closer to the box."),
            &[st.network.clone(), rssi.to_string()],
            None,
        ));
    }
    if let (Some(true), Some(headset)) = (n.power_save, &n.bt_audio) {
        let a = act("wifi-power-save", &["off".into()], msg("Turn off Wi-Fi power saving"), &[], "");
        out.push(finding(
            "power-save",
            "power-save",
            State::Warning,
            card,
            msg("Wi-Fi power saving is on while %1 plays: on this card the Bluetooth sound can skip."),
            std::slice::from_ref(headset),
            Some(blocked(
                a,
                msg("Only an administrator can change it: run %1 in a terminal."),
                &[format!("sudo iw dev {} set power_save off", dev.name)],
            )),
        ));
    }
    out
}

fn word_of(kind: &str) -> &'static str {
    match kind {
        "iwd-stopped" => msg("stopped"),
        "radio-switch" | "radio-blocked" => msg("blocked"),
        "wifi-off" => msg("off"),
        "connecting" => msg("joining"),
        "disconnected" | "no-known-network" => msg("not connected"),
        "no-address" => msg("no address"),
        "stale-address" => msg("left over"),
        "no-route" | "no-dns" => msg("none"),
        "gateway-silent" | "no-internet" => msg("no answer"),
        "names-failing" => msg("failing"),
        "weak-signal" => msg("weak"),
        "power-save" => msg("power saving"),
        _ => msg("problem"),
    }
}

// builds the whole diagram, column by column; a frequency in MHz is far below 2^52
#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
fn diagram(n: &Net, findings: &[Finding]) -> Diagram {
    let st = n.station.clone().unwrap_or_default();
    let connected = st.state == "connected";
    let addr = n.addresses.first();
    let mut nodes = Vec::new();

    // The card
    // "BCM4364 802.11ac Wireless Network Adapter": the model alone
    let model =
        n.card.as_ref().map(|c| c.model.split(" 802.11").next().unwrap_or("").trim().to_string()).filter(|m| !m.is_empty());
    let mut card =
        node(id("card"), "card", model.unwrap_or_else(|| msg("Wi-Fi card").into()), String::new(), State::Ok, "", "cpu");
    match st.tx_kbit.filter(|_| connected) {
        Some(k) => card.sub(vec![part(msg("%1 Mbit/s"), &[(k / 1000).to_string()])]),
        None => card.sub(vec![part("%1", std::slice::from_ref(&n.driver))]),
    }
    if let Some(c) = &n.card {
        card.details =
            vec![("Adapter".into(), c.name.clone()), ("Model".into(), c.model.clone()), ("Vendor".into(), c.vendor.clone())];
    }
    if let Some(d) = &n.device {
        card.details.push(("Interface".into(), d.name.clone()));
        card.details.push(("MAC".into(), d.address.clone()));
    }
    card.details.push(("Driver".into(), n.driver.clone()));
    if let Some(p) = n.power_save {
        card.details.push(("Power save".into(), if p { "on" } else { "off" }.into()));
    }
    if let Some(r) = &n.radio {
        card.details.push((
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
    card.details.retain(|(_, v)| !v.is_empty());
    nodes.push(card);

    // The network
    let (title, sub) = if connected || !st.network.is_empty() {
        let mut s: Vec<Part> = Vec::new();
        if let Some(r) = st.rssi {
            s.push(part(signal_word(r), &[]));
        }
        if let Some(f) = st.frequency {
            s.push(part("%1 GHz", &[format!("{:.1}", f as f64 / 1000.0)]));
        }
        (st.network.clone(), s)
    } else {
        (msg("Not connected").to_string(), Vec::new())
    };
    let mut net =
        node(id("network"), "network", title, String::new(), if connected { State::Ok } else { State::Idle }, "", "wifi");
    net.sub(sub);
    net.details = vec![("State".into(), st.state.clone()), ("Security".into(), st.security.clone())];
    if let Some(r) = st.rssi {
        net.details.push(("Signal".into(), format!("{r} dBm")));
    }
    if let Some(f) = st.frequency {
        let band = format!("{:.1} GHz", f as f64 / 1000.0);
        net.details.push(("Channel".into(), st.channel.map_or(band.clone(), |c| format!("{c} ({band})"))));
    }
    if let (Some(rx), Some(tx)) = (st.rx_kbit, st.tx_kbit) {
        net.details.push(("Speed".into(), format!("↓ {} · ↑ {} Mbit/s", rx / 1000, tx / 1000)));
    }
    if let Some(t) = st.connected_time {
        net.details.push(("Connected for".into(), span(t)));
    }
    let around: Vec<String> =
        n.nearby.iter().take(6).map(|s| format!("{}{} ({} dBm)", s.name, if s.known { " *" } else { "" }, s.signal)).collect();
    if !around.is_empty() {
        net.details.push(("In range".into(), around.join(", ")));
    }
    net.details.retain(|(_, v)| !v.is_empty());
    nodes.push(net);

    // The address
    let (title, sub) = match addr {
        Some(a) => (
            // The prefix stays in the details: on the card it pushed the address out of sight
            a.ip.clone(),
            match a.valid {
                Some(v) if a.dynamic => part(msg("lease: %1 left"), &[span(v)]),
                _ if !a.dynamic => part(msg("set by hand"), &[]),
                _ => part("", &[]),
            },
        ),
        None => (msg("No address").to_string(), part("", &[])),
    };
    let mut address =
        node(id("address"), "address", title, String::new(), if addr.is_some() { State::Ok } else { State::Idle }, "", "network");
    address.sub(vec![sub]);
    address.details = n.addresses.iter().map(|a| ("IPv4".to_string(), format!("{}/{}", a.ip, a.prefix))).collect();
    address.details.extend(n.ipv6.iter().map(|a| ("IPv6".to_string(), a.clone())));
    nodes.push(address);

    // The gateway
    let (title, sub, state) = match (&n.gateway, &n.other_route) {
        (Some(g), _) => {
            let sub = match &n.probe {
                Some(p) => match p.gateway_ms {
                    Some(ms) => part(msg("answers in %1 ms"), &[format!("{ms:.0}")]),
                    None => part(msg("no answer"), &[]),
                },
                None => part(msg("not tested"), &[]),
            };
            (g.clone(), sub, State::Ok)
        }
        (None, Some(other)) => {
            (msg("Through another connection").to_string(), part("%1", std::slice::from_ref(other)), State::Idle)
        }
        (None, None) => (msg("No gateway").to_string(), part("", &[]), State::Idle),
    };
    let mut gateway = node(id("gateway"), "gateway", title, String::new(), state, "", "router");
    gateway.sub(vec![sub]);
    if let Some(g) = &n.gateway {
        gateway.details = vec![("Default route".into(), g.clone())];
    }
    nodes.push(gateway);

    // Name resolution
    let sub = match &n.probe {
        Some(p) if p.gateway_ms.is_some() => if p.names { msg("works") } else { msg("names not found") }.to_string(),
        _ => n.dns.first().cloned().unwrap_or_default(),
    };
    let mut dns = node(
        id("dns"),
        "dns",
        msg("Names").to_string(),
        sub,
        if n.dns.is_empty() { State::Idle } else { State::Ok },
        "",
        "search",
    );
    dns.details = n.dns.iter().map(|s| ("nameserver".to_string(), s.clone())).collect();
    dns.details.push(("Tested with".into(), PROBE_NAME.into()));
    nodes.push(dns);

    // The Internet: a connection opened to PROBE_NAME
    let (sub, state) = match &n.probe {
        Some(p) if p.names => match p.internet_ms {
            Some(ms) => (part(msg("answers in %1 ms"), &[format!("{ms:.0}")]), State::Ok),
            None => (part(msg("no answer"), &[]), State::Ok),
        },
        _ => (part(msg("not tested"), &[]), State::Idle),
    };
    let mut internet = node(id("internet"), "internet", msg("Internet").to_string(), String::new(), state, "", "globe");
    internet.sub(vec![sub]);
    internet.details = vec![("Tested with".into(), format!("{PROBE_NAME}:443"))];
    nodes.push(internet);

    // A finding marks its box; everything to the left of the first broken box only waits for it
    let order = ["card", "network", "address", "gateway", "dns", "internet"];
    let mut broken_at: Option<usize> = None;
    for f in findings {
        let Some(nid) = &f.node else { continue };
        if let Some(x) = nodes.iter_mut().find(|x| &x.id == nid)
            && x.state != State::Error
        {
            x.state = f.state;
            x.word = word_of(&f.kind).into();
        }
        if f.state == State::Error {
            let i = order.iter().position(|c| id(c) == *nid).unwrap_or(0);
            broken_at = Some(broken_at.map_or(i, |b: usize| b.min(i)));
        }
    }
    if let Some(b) = broken_at {
        for c in &order[b + 1..] {
            if let Some(x) = nodes.iter_mut().find(|x| x.id == id(c))
                && x.state != State::Error
            {
                x.state = State::Idle;
                x.word = msg("waiting").into();
            }
        }
    }
    if n.other_route.is_some() && n.gateway.is_none() {
        for c in ["gateway", "dns", "internet"] {
            if let Some(x) = nodes.iter_mut().find(|x| x.id == id(c)) {
                x.state = State::Idle;
            }
        }
    }

    let state_of = |c: &str| nodes.iter().find(|x| x.id == id(c)).map_or(State::Idle, |x| x.state);
    let link = |a: &str, b: &str| {
        let s = match (state_of(a), state_of(b)) {
            (State::Error, _) | (_, State::Error) => State::Error,
            (State::Idle, _) | (_, State::Idle) => State::Idle,
            _ => State::Ok,
        };
        edge(&id(a), &id(b), s, "")
    };
    let edges = vec![
        link("internet", "dns"),
        link("dns", "gateway"),
        link("gateway", "address"),
        link("address", "network"),
        link("network", "card"),
    ];

    let services = vec![Service {
        name: "iwd".into(),
        state: if n.iwd { State::Ok } else { State::Error },
        word: if n.iwd { msg("running") } else { msg("stopped") }.into(),
        pid: n.iwd_pid,
        actions: vec![restart_iwd()],
    }];
    Diagram {
        domain: "wifi".into(),
        columns: COLUMNS.iter().map(|(i, t)| Column { id: (*i).into(), title: (*t).into() }).collect(),
        nodes: nodes_in_order(nodes),
        edges,
        services,
    }
}

fn nodes_in_order(mut nodes: Vec<Node>) -> Vec<Node> {
    nodes.sort_by_key(|x| COLUMNS.iter().position(|(c, _)| *c == x.column).unwrap_or(9));
    nodes
}

/// What each box can do: the repairs of its findings, then what it offers
fn offer(n: &Net, d: &mut Diagram, findings: &[Finding]) {
    let connected = n.station.as_ref().is_some_and(|s| s.state == "connected");
    for x in &mut d.nodes {
        let mut out: Vec<Action> =
            findings.iter().filter(|f| f.node.as_ref() == Some(&x.id)).filter_map(|f| f.action.clone()).collect();
        let mut add = |a: Action| {
            if !out.iter().any(|o| o.verb == a.verb && o.args == a.args) {
                out.push(a);
            }
        };
        match x.column.as_str() {
            "network" | "address" | "gateway" | "dns" | "internet" if connected => add(reconnect(n)),
            _ => {}
        }
        if x.column == "network" {
            let current = n.station.as_ref().map_or("", |s| s.network.as_str());
            for s in known_nearby(n).into_iter().filter(|s| s.name != current).take(3) {
                add(act(
                    "wifi-connect",
                    std::slice::from_ref(&s.name),
                    msg("Connect to %1"),
                    std::slice::from_ref(&s.name),
                    if connected { DROPS } else { "" },
                ));
            }
        }
        if x.column == "card" {
            if n.device.as_ref().is_some_and(|d| d.powered) {
                add(act(
                    "wifi-power",
                    &["off".into()],
                    msg("Turn the Wi-Fi off"),
                    &[],
                    msg("The Wi-Fi stops until it is turned on again."),
                ));
            }
            add(restart_iwd());
        }
        x.actions = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Net {
        Net {
            iwd: true,
            iwd_pid: Some(612),
            radio: Some(Radio { writable: false, ..Default::default() }),
            card: Some(Card { name: "phy0".into(), model: "BCM4364".into(), vendor: "Broadcom".into(), powered: true }),
            device: Some(Device { name: "wlp229s0".into(), address: "aa".into(), powered: true, mode: "station".into() }),
            station: Some(Station {
                state: "connected".into(),
                network: "home".into(),
                security: "WPA2-Personal".into(),
                rssi: Some(-61),
                frequency: Some(5500),
                connected_time: Some(93143),
                tx_kbit: Some(866_700),
                rx_kbit: Some(780_000),
                channel: Some(100),
            }),
            nearby: vec![
                Seen { name: "home".into(), signal: -41, known: true },
                Seen { name: "neighbour".into(), signal: -93, known: false },
            ],
            driver: "brcmfmac".into(),
            power_save: Some(false),
            addresses: addresses(
                r#"[{"ifname":"wlp229s0","addr_info":[{"family":"inet","local":"192.168.1.14","prefixlen":24,"dynamic":true,"valid_life_time":77001},{"family":"inet6","local":"fe80::1","prefixlen":64}]}]"#,
            ),
            gateway: default_route(
                r#"[{"dst":"default","gateway":"192.168.1.1","dev":"wlp229s0","protocol":"dhcp","metric":303}]"#,
                "wlp229s0",
            )
            .0,
            other_route: None,
            ipv6: vec![],
            dns: nameservers("# resolv.conf from wlp229s0\nnameserver 192.168.1.1\nnameserver fe80::1%wlp229s0\n"),
            bt_audio: None,
            probe: Some(Probe {
                t: 0,
                gateway: "192.168.1.1".into(),
                gateway_ms: Some(3.2),
                names: true,
                internet_ms: Some(41.0),
            }),
            now: 100,
        }
    }

    fn kinds(r: &Report) -> Vec<&str> {
        r.findings.iter().map(|f| f.kind.as_str()).collect()
    }

    fn state(r: &Report, c: &str) -> State {
        r.diagram.nodes.iter().find(|n| n.id == id(c)).unwrap().state
    }

    #[test]
    fn a_working_connection_has_nothing_to_say() {
        let r = diagnose(&healthy());
        assert!(r.findings.is_empty(), "{:?}", kinds(&r));
        assert_eq!(r.diagram.nodes.len(), 6);
        assert_eq!(r.diagram.nodes[0].column, "internet");
        assert_eq!(r.diagram.nodes[0].subtitle, "answers in 41 ms");
        assert_eq!(r.diagram.nodes.iter().find(|n| n.id == "wifi:card").unwrap().subtitle, "866 Mbit/s");
        assert!(r.diagram.nodes.iter().all(|n| n.state == State::Ok));
        assert_eq!(r.diagram.nodes.iter().find(|n| n.id == "wifi:address").unwrap().subtitle, "lease: 21 h left");
        assert_eq!(r.diagram.nodes.iter().find(|n| n.id == "wifi:gateway").unwrap().subtitle, "answers in 3 ms");
        assert_eq!(r.diagram.nodes.iter().find(|n| n.id == "wifi:network").unwrap().subtitle, "good · 5.5 GHz");
        // every box can reconnect, the card restarts iwd as root and says so
        let card = r.diagram.nodes.iter().find(|n| n.id == "wifi:card").unwrap();
        let iwd = card.actions.iter().find(|a| a.verb == "restart-iwd").unwrap();
        assert!(iwd.root && iwd.command == "sudo sv restart iwd");
        assert!(
            r.diagram.nodes.iter().filter(|n| n.column != "card").all(|n| n.actions.iter().any(|a| a.verb == "wifi-reconnect"))
        );
    }

    #[test]
    fn names_found_but_no_way_out_is_the_internet() {
        let mut n = healthy();
        n.probe = Some(Probe { t: 0, gateway: "192.168.1.1".into(), gateway_ms: Some(2.0), names: true, internet_ms: None });
        let r = diagnose(&n);
        assert_eq!(kinds(&r), ["no-internet"]);
        assert_eq!(state(&r, "internet"), State::Error);
        assert_eq!(state(&r, "dns"), State::Ok);
    }

    #[test]
    fn global_ipv6_addresses_stable_first() {
        let a = addresses6(
            r#"[{"addr_info":[{"family":"inet6","local":"2001:db8::aa","prefixlen":64,"scope":"global","temporary":true},{"family":"inet6","local":"2001:db8::1","prefixlen":64,"scope":"global"},{"family":"inet6","local":"fe80::1","prefixlen":64,"scope":"link"}]}]"#,
        );
        assert_eq!(a, ["2001:db8::1/64", "2001:db8::aa/64"]);
    }

    #[test]
    fn the_first_broken_box_is_the_cause_and_the_rest_waits() {
        let mut n = healthy();
        n.addresses.clear();
        let r = diagnose(&n);
        assert_eq!(kinds(&r), ["no-address"]);
        assert_eq!(state(&r, "address"), State::Error);
        assert_eq!(state(&r, "gateway"), State::Idle);
        assert_eq!(state(&r, "dns"), State::Idle);
        assert_eq!(state(&r, "internet"), State::Idle);
        assert_eq!(state(&r, "network"), State::Ok);
        assert_eq!(r.findings[0].action.as_ref().unwrap().verb, "wifi-reconnect");
        assert_eq!(r.findings[0].text, "Connected to home, but the network gave no address: nothing can go through.");
    }

    #[test]
    fn an_address_of_another_network_is_left_over() {
        let mut n = healthy();
        n.addresses[0].ip = "10.0.0.7".into();
        let r = diagnose(&n);
        assert_eq!(kinds(&r), ["stale-address"]);
        assert!(r.findings[0].text.contains("10.0.0.7") && r.findings[0].text.contains("192.168.1.1"));
    }

    #[test]
    fn a_silent_gateway_or_failing_names_are_found_only_by_the_test() {
        let mut n = healthy();
        n.probe = None;
        assert!(diagnose(&n).findings.is_empty());
        assert_eq!(diagnose(&n).diagram.nodes.iter().find(|x| x.id == "wifi:gateway").unwrap().subtitle, "not tested");
        n.probe = Some(Probe { t: 0, gateway: "192.168.1.1".into(), gateway_ms: None, names: false, internet_ms: None });
        assert_eq!(kinds(&diagnose(&n)), ["gateway-silent"]);
        n.probe = Some(Probe { t: 0, gateway: "192.168.1.1".into(), gateway_ms: Some(2.0), names: false, internet_ms: None });
        let r = diagnose(&n);
        assert_eq!(kinds(&r), ["names-failing"]);
        assert_eq!(state(&r, "dns"), State::Error);
        assert_eq!(state(&r, "gateway"), State::Ok);
    }

    #[test]
    fn the_radio_and_the_service_come_first() {
        let mut n = healthy();
        n.radio = Some(Radio { soft: true, hard: false, writable: false });
        let r = diagnose(&n);
        assert_eq!(kinds(&r), ["radio-blocked"]);
        let a = r.findings[0].action.as_ref().unwrap();
        assert!(a.blocked.contains("sudo rfkill unblock wlan"));
        n.radio = Some(Radio { soft: true, hard: false, writable: true });
        assert!(diagnose(&n).findings[0].action.as_ref().unwrap().blocked.is_empty());
        n.iwd = false;
        let r = diagnose(&n);
        assert_eq!(kinds(&r), ["iwd-stopped"]);
        assert!(r.findings[0].action.as_ref().unwrap().root);
        assert_eq!(r.diagram.services[0].word, "stopped");
    }

    #[test]
    fn disconnected_offers_the_known_network_in_range() {
        let mut n = healthy();
        n.station = Some(Station { state: "disconnected".into(), ..Default::default() });
        n.addresses.clear();
        n.gateway = None;
        let r = diagnose(&n);
        assert_eq!(kinds(&r), ["disconnected"]);
        let a = r.findings[0].action.as_ref().unwrap();
        assert_eq!((a.verb.as_str(), a.args.as_slice()), ("wifi-connect", ["home".to_string()].as_slice()));
        n.nearby.retain(|s| !s.known);
        assert_eq!(kinds(&diagnose(&n)), ["no-known-network"]);
        n.device.as_mut().unwrap().powered = false;
        assert_eq!(kinds(&diagnose(&n)), ["wifi-off"]);
    }

    #[test]
    fn weak_signal_and_power_saving_with_a_headset_are_warnings() {
        let mut n = healthy();
        n.station.as_mut().unwrap().rssi = Some(-84);
        n.power_save = Some(true);
        assert_eq!(kinds(&diagnose(&n)), ["weak-signal"]);
        n.bt_audio = Some("WH-1000XM4".into());
        let r = diagnose(&n);
        assert_eq!(kinds(&r), ["weak-signal", "power-save"]);
        assert!(r.findings[1].action.as_ref().unwrap().blocked.contains("sudo iw dev wlp229s0 set power_save off"));
    }

    #[test]
    fn a_cable_carries_the_traffic() {
        let (gw, other) = default_route(
            r#"[{"dst":"default","gateway":"10.0.0.1","dev":"eth0","metric":100},{"dst":"default","gateway":"192.168.1.1","dev":"wlp229s0","metric":303}]"#,
            "wlp229s0",
        );
        assert_eq!((gw.as_deref(), other.as_deref()), (Some("192.168.1.1"), Some("eth0")));
        let mut n = healthy();
        n.gateway = None;
        n.other_route = Some("eth0".into());
        assert!(diagnose(&n).findings.is_empty());
    }

    #[test]
    fn within_a_network() {
        assert!(within("192.168.1.1", "192.168.1.14", 24));
        assert!(!within("192.168.2.1", "192.168.1.14", 24));
        assert!(within("10.1.2.3", "10.200.0.1", 8));
    }
}
