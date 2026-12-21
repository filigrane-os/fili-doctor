//! The `PipeWire` graph as `pw-dump` prints it (JSON), reduced to what the checks read: nodes, links, devices (cards) and the
//! default metadata. Objects hidden from clients (a speaker sink behind its effects, `hide-parent`) are not in the dump: a
//! link can name a node id that is not there, which is not an error by itself.
use serde_json::Value;
use std::collections::BTreeMap;
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct PwNode {
    pub id: u32,
    pub name: String,
    pub description: String,
    pub nick: String,
    pub media_class: String,
    /// "running", "idle", "suspended", "error", "creating"
    pub state: String,
    pub props: BTreeMap<String, String>,
    pub mute: bool,
    /// Linear volumes per channel (cubic in the user's scale, as wpctl shows them)
    pub volumes: Vec<f64>,
}

impl PwNode {
    pub fn prop(&self, key: &str) -> &str {
        self.props.get(key).map_or("", String::as_str)
    }
    pub fn is_sink(&self) -> bool {
        self.media_class == "Audio/Sink"
    }
    pub fn is_source(&self) -> bool {
        self.media_class == "Audio/Source"
    }
    /// A stream of an application or of a filter (not the internal plumbing of a split card)
    pub fn is_output_stream(&self) -> bool {
        self.media_class == "Stream/Output/Audio"
    }
    pub fn is_input_stream(&self) -> bool {
        self.media_class == "Stream/Input/Audio"
    }
    /// A sink that ends nowhere: a null sink (records or throws away what it gets), or one marked virtual
    pub fn is_virtual_sink(&self) -> bool {
        self.prop("factory.name") == "support.null-audio-sink" || self.prop("node.virtual") == "true"
    }
    /// Silent: muted, or every channel at 0
    pub fn is_silent(&self) -> bool {
        self.mute || (!self.volumes.is_empty() && self.volumes.iter().all(|v| *v <= 0.0001))
    }
    /// The device (card) it belongs to
    pub fn device_id(&self) -> Option<u32> {
        self.prop("device.id").parse().ok()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub index: i64,
    pub name: String,
    pub description: String,
    /// "yes", "no", "unknown"
    pub available: String,
    pub priority: i64,
    /// How many sinks the profile gives (from its classes)
    pub sinks: u32,
    pub sources: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Route {
    pub name: String,
    pub description: String,
    /// "Output" or "Input"
    pub direction: String,
    pub available: String,
}

#[derive(Clone, Debug, Default)]
pub struct PwDevice {
    pub id: u32,
    pub name: String,
    pub description: String,
    /// "alsa", "bluez5", "v4l2"…
    pub api: String,
    pub props: BTreeMap<String, String>,
    pub profile: Option<Profile>,
    pub profiles: Vec<Profile>,
    pub routes: Vec<Route>,
}

impl PwDevice {
    pub fn prop(&self, key: &str) -> &str {
        self.props.get(key).map_or("", String::as_str)
    }
    pub fn is_bluetooth(&self) -> bool {
        self.api == "bluez5"
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PwLink {
    pub output: u32,
    pub input: u32,
    pub active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub nodes: Vec<PwNode>,
    pub links: Vec<PwLink>,
    pub devices: Vec<PwDevice>,
    /// default.audio.sink: what `WirePlumber` uses now
    pub default_sink: String,
    /// default.configured.audio.sink: what the user chose (it may no longer exist)
    pub configured_sink: String,
    pub default_source: String,
    pub configured_source: String,
}

impl Graph {
    pub fn node(&self, id: u32) -> Option<&PwNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn by_name(&self, name: &str) -> Option<&PwNode> {
        self.nodes.iter().find(|n| n.name == name)
    }
    pub fn device(&self, id: u32) -> Option<&PwDevice> {
        self.devices.iter().find(|d| d.id == id)
    }
    /// The nodes a node sends to (several port links count once), visible or not
    pub fn targets(&self, id: u32) -> Vec<u32> {
        let mut out: Vec<u32> = self.links.iter().filter(|l| l.output == id).map(|l| l.input).collect();
        out.dedup();
        out.sort_unstable();
        out.dedup();
        out
    }
    pub fn sources_of(&self, id: u32) -> Vec<u32> {
        let mut out: Vec<u32> = self.links.iter().filter(|l| l.input == id).map(|l| l.output).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Reads the JSON array of `pw-dump`
    pub fn parse(text: &str) -> Result<Graph, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("pw-dump: {e}"))?;
        let arr = v.as_array().ok_or("pw-dump: not a JSON array")?;
        let mut g = Graph::default();
        for o in arr {
            let kind = o["type"].as_str().unwrap_or("").rsplit(':').next().unwrap_or("");
            let id = o["id"].as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            let info = &o["info"];
            match kind {
                "Node" => {
                    let props = props(&info["props"]);
                    let p = &info["params"]["Props"][0];
                    let get = |k: &str| props.get(k).cloned().unwrap_or_default();
                    g.nodes.push(PwNode {
                        id,
                        name: get("node.name"),
                        description: get("node.description"),
                        nick: get("node.nick"),
                        media_class: get("media.class"),
                        state: info["state"].as_str().unwrap_or("").to_string(),
                        mute: p["mute"].as_bool().unwrap_or(false),
                        volumes: p["channelVolumes"]
                            .as_array()
                            .map(|a| a.iter().filter_map(Value::as_f64).collect())
                            .unwrap_or_default(),
                        props,
                    });
                }
                "Link" => g.links.push(PwLink {
                    output: info["output-node-id"].as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or(0),
                    input: info["input-node-id"].as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or(0),
                    active: info["state"].as_str() == Some("active"),
                }),
                "Device" => {
                    let props = props(&info["props"]);
                    if props.get("media.class").is_none_or(|c| c != "Audio/Device") {
                        continue;
                    }
                    let params = &info["params"];
                    let list = |k: &str| params[k].as_array().cloned().unwrap_or_default();
                    g.devices.push(PwDevice {
                        id,
                        name: props.get("device.name").cloned().unwrap_or_default(),
                        description: props.get("device.description").cloned().unwrap_or_default(),
                        api: props.get("device.api").cloned().unwrap_or_default(),
                        profile: list("Profile").first().map(profile),
                        profiles: list("EnumProfile").iter().map(profile).collect(),
                        routes: list("Route")
                            .iter()
                            .map(|r| Route {
                                name: text_of(&r["name"]),
                                description: text_of(&r["description"]),
                                direction: text_of(&r["direction"]),
                                available: text_of(&r["available"]),
                            })
                            .collect(),
                        props,
                    });
                }
                "Metadata" if o["props"]["metadata.name"].as_str() == Some("default") => {
                    for m in o["metadata"].as_array().into_iter().flatten() {
                        let name = m["value"]["name"].as_str().unwrap_or("").to_string();
                        match m["key"].as_str().unwrap_or("") {
                            "default.audio.sink" => g.default_sink = name,
                            "default.configured.audio.sink" => g.configured_sink = name,
                            "default.audio.source" => g.default_source = name,
                            "default.configured.audio.source" => g.configured_source = name,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(g)
    }

    /// The live graph: one run of `pw-dump` (needs `PipeWire`; a stuck `WirePlumber` does not block it)
    pub fn read() -> Result<Graph, String> {
        let out = Command::new("pw-dump").arg("--no-colors").output().map_err(|e| format!("pw-dump: {e}"))?;
        if !out.status.success() {
            return Err(format!("pw-dump: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        Graph::parse(&String::from_utf8_lossy(&out.stdout))
    }
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn props(v: &Value) -> BTreeMap<String, String> {
    v.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), text_of(v))).collect()).unwrap_or_default()
}

// EnumProfile classes: [count, ["Audio/Source", n, "card.profile.devices", [...]], ["Audio/Sink", n, ...]]
fn profile(v: &Value) -> Profile {
    let mut p = Profile {
        index: v["index"].as_i64().unwrap_or(-1),
        name: text_of(&v["name"]),
        description: text_of(&v["description"]),
        available: text_of(&v["available"]),
        priority: v["priority"].as_i64().unwrap_or(0),
        ..Profile::default()
    };
    for c in v["classes"].as_array().into_iter().flatten().skip(1) {
        let n = c[1].as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
        match c[0].as_str() {
            Some("Audio/Sink") => p.sinks = n,
            Some("Audio/Source") => p.sources = n,
            _ => {}
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_recorded_graph() {
        let g = Graph::parse(include_str!("../tests/fixtures/t2-healthy.json")).unwrap();
        assert_eq!(g.default_sink, "audio_effect.t2-speakers");
        let fx = g.by_name("audio_effect.t2-speakers").unwrap();
        assert!(fx.is_sink() && !fx.is_silent());
        let chrome = g.by_name("Google Chrome").unwrap();
        assert_eq!(g.targets(chrome.id), vec![fx.id]);
        // The speaker sink is hidden behind its effects: linked to, not listed
        let out = g.by_name("effect_output.t2-speakers").unwrap();
        let t = g.targets(out.id);
        assert_eq!(t.len(), 1);
        assert!(g.node(t[0]).is_none());
        let card = g.devices.iter().find(|d| d.name == "alsa_card.pci-0000_e6_00.3").unwrap();
        assert_eq!(card.profile.as_ref().unwrap().name, "HiFi");
        assert_eq!(card.profiles.iter().find(|p| p.name == "HiFi").unwrap().sinks, 2);
        assert!(g.by_name("fili_film").unwrap().is_virtual_sink());
    }
}
