//! What a check returns, the same for every domain: a diagram (fixed columns, nodes, links) and the findings drawn on it.
//! `fili-doctor graph DOMAIN --json` prints a `Report`, and the window draws it as is.
use serde::Serialize;

/// The state of a node or a link. Always shown with a word and an icon too, never by colour alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Works and is in use
    Ok,
    /// Works, nothing plays through it
    Idle,
    /// Works, but something about it is wrong (silent, virtual, low quality)
    Warning,
    /// Broken
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct Column {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Node {
    /// Stable within one report: "node:164", "card:103", "app:Google Chrome"
    pub id: String,
    pub column: String,
    /// Plain words: "`MacBook` Pro speakers", "Google Chrome"
    pub title: String,
    /// The title as a template and its arguments (`"Fan %1", ["2"]`) when it is made of words to translate; None: a
    /// name, or one fixed word the window translates whole
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_part: Option<Part>,
    /// One line under the title: "default output", "Bluetooth, music quality"
    pub subtitle: String,
    /// The same in parts joined with " · ", each a template and its arguments, for the translation in the window
    /// (empty: `subtitle` is one fixed sentence)
    pub sub_parts: Vec<Part>,
    pub state: State,
    /// The state in one word when it is not plain "ok": "muted", "stuck", "no destination"
    pub word: String,
    /// Icon name of the Fili.UI icon font
    pub icon: String,
    /// Technical names on demand: the detail panel (`PipeWire` name, id, driver, properties)
    pub details: Vec<(String, String)>,
    /// What can be done to it: first the repairs of its findings, then what it offers (button under the card, right
    /// click, detail panel)
    pub actions: Vec<Action>,
}

/// A piece of a subtitle: "%1 % busy" and its arguments; a template without %1 is a word to translate or a name
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Part {
    pub template: String,
    pub args: Vec<String>,
}

pub fn part(template: &str, args: &[String]) -> Part {
    Part { template: template.into(), args: args.to_vec() }
}

impl Node {
    /// A title of words with arguments, translated in the window
    pub fn titled(&mut self, p: Part) {
        self.title = fill(&p.template, &p.args);
        self.title_part = Some(p);
    }
    /// The subtitle from its parts
    pub fn sub(&mut self, parts: Vec<Part>) {
        self.subtitle =
            parts.iter().map(|p| fill(&p.template, &p.args)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.sub_parts = parts.into_iter().filter(|p| !p.template.is_empty()).collect();
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub state: State,
    /// On a broken link: "no destination", "not linked"
    pub word: String,
}

/// A component of the stack shown as a band above the diagram (`PipeWire`, `WirePlumber`, pipewire-pulse)
#[derive(Clone, Debug, Serialize)]
pub struct Service {
    pub name: String,
    pub state: State,
    /// "running", "stuck", "stopped", "restarting"
    pub word: String,
    pub pid: Option<u32>,
    /// The same as a node's: repairs first, then what it offers
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Diagram {
    pub domain: String,
    pub columns: Vec<Column>,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub services: Vec<Service>,
}

/// What a button does: a named action of `fili-doctor` with its arguments (`fili-doctor ACTION ARGS...`)
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Action {
    pub verb: String,
    pub args: Vec<String>,
    /// The button: "Send Google Chrome to `MacBook` Pro speakers"
    pub label: String,
    /// The same before its %1… are filled, for the translation in the window
    pub label_template: String,
    pub label_args: Vec<String>,
    /// What it interrupts, said before it runs: "All sound stops for about 2 seconds." Empty: nothing.
    pub interrupts: String,
    /// Runs a root command (sv): asks in the window with the exact command, needs --yes on the command line
    pub root: bool,
    /// The root command it runs, shown before it does: "sudo sv restart iwd"
    pub command: String,
    /// The id of the finding it repairs, empty for an action that is only offered
    pub fixes: String,
    /// Why it cannot run now and what would let it run: "Nothing is plugged in here: plug in headphones first." Empty: it
    /// can run. A blocked action is still listed, greyed, so that the user learns what is missing.
    pub blocked: String,
    pub blocked_template: String,
    pub blocked_args: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Finding {
    /// Stable kind: "wireplumber-stuck", "default-virtual"…, followed by the object: "link-nothing:78"
    pub id: String,
    pub kind: String,
    pub state: State,
    /// The node of the diagram it is about
    pub node: Option<String>,
    /// The cause in one sentence, English, with %1, %2 for `args` (the window translates `template` and fills it in)
    pub template: String,
    pub args: Vec<String>,
    /// `template` filled in
    pub text: String,
    pub action: Option<Action>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub diagram: Diagram,
    /// The second, smaller diagram of the same view (microphones for sound)
    pub inputs: Option<Diagram>,
    pub findings: Vec<Finding>,
}

/// `template` with %1, %2… replaced by `args`
pub fn fill(template: &str, args: &[String]) -> String {
    let mut out = template.to_string();
    // From the last one, so that %1 does not eat the start of %10
    for (i, a) in args.iter().enumerate().rev() {
        out = out.replace(&format!("%{}", i + 1), a);
    }
    out
}

impl Report {
    /// The message of an incident (fili-incident system sound): the most serious finding, then how many others; the
    /// notification shows the first line. None when nothing is wrong
    pub fn incident_message(&self) -> Option<String> {
        let first = self.findings.first()?;
        Some(match self.findings.len() {
            1 => first.text.clone(),
            2 => format!("{}\nAnd 1 other problem.", first.text),
            n => format!("{}\nAnd {} other problems.", first.text, n - 1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_replaces_in_order() {
        assert_eq!(fill("%1 plays to %2", &["Chrome".into(), "nothing".into()]), "Chrome plays to nothing");
    }
}
