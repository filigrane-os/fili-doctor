//! Reading `pw-dump --monitor`: which of its changes matter to the diagram.
//!
//! Every program that talks to `PipeWire` is a client: `pw-dump`, `wpctl` and `pactl`, which a check runs, appear as a
//! client and leave again. A change that only concerns clients must not start another check, or the window would check
//! itself in a loop.

use std::collections::HashSet;

/// Splits the output of `pw-dump --monitor` into its JSON arrays and says which ones matter.
#[derive(Default)]
pub struct Follow {
    text: String,
    depth: i32,
    clients: HashSet<u64>,
}

impl Follow {
    /// Takes one line of the output; true when it ends an array that changes something other than clients.
    pub fn line(&mut self, line: &str) -> bool {
        // pw-dump prints each array with "[" and "]" alone on their lines, and its objects indented
        match line.trim_end() {
            "[" if self.depth == 0 => {
                self.depth = 1;
                self.text.clear();
                self.text.push_str("[\n");
                false
            }
            "]" if self.depth == 1 => {
                self.depth = 0;
                self.text.push(']');
                let text = std::mem::take(&mut self.text);
                self.matters(&text)
            }
            other => {
                if self.depth == 1 {
                    self.text.push_str(other);
                    self.text.push('\n');
                }
                false
            }
        }
    }

    fn matters(&mut self, text: &str) -> bool {
        let Ok(serde_json::Value::Array(objects)) = serde_json::from_str::<serde_json::Value>(text) else {
            return true;
        };
        let mut matters = false;
        for o in &objects {
            let id = o.get("id").and_then(serde_json::Value::as_u64);
            let kind = o.get("type").and_then(|v| v.as_str());
            let removed = o.get("info").is_some_and(serde_json::Value::is_null) && kind.is_none();
            match (id, kind) {
                (Some(id), Some("PipeWire:Interface:Client")) => {
                    self.clients.insert(id);
                }
                (Some(id), None) if removed && self.clients.remove(&id) => {}
                _ => matters = true,
            }
        }
        matters
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(f: &mut Follow, text: &str) -> Vec<bool> {
        text.lines().map(|l| f.line(l)).filter(|&m| m).collect()
    }

    #[test]
    fn a_client_that_comes_and_goes_changes_nothing() {
        let mut f = Follow::default();
        let came =
            "[\n  {\n    \"id\": 177,\n    \"type\": \"PipeWire:Interface:Client\",\n    \"info\": { \"props\": {} }\n  }\n]\n";
        let gone = "[\n  {\n    \"id\": 177,\n    \"info\": null\n  }\n]\n";
        assert!(feed(&mut f, came).is_empty());
        assert!(feed(&mut f, came).is_empty());
        assert!(feed(&mut f, gone).is_empty());
    }

    #[test]
    fn a_node_or_an_unknown_removal_matters() {
        let mut f = Follow::default();
        let node = "[\n  {\n    \"id\": 83,\n    \"type\": \"PipeWire:Interface:Node\",\n    \"info\": { \"state\": \"running\" }\n  }\n]\n";
        let gone = "[\n  {\n    \"id\": 83,\n    \"info\": null\n  }\n]\n";
        assert_eq!(feed(&mut f, node), vec![true]);
        assert_eq!(feed(&mut f, gone), vec![true]);
    }

    #[test]
    fn a_change_of_clients_and_a_link_together_matters() {
        let mut f = Follow::default();
        let both = "[\n  {\n    \"id\": 177,\n    \"type\": \"PipeWire:Interface:Client\",\n    \"info\": {}\n  },\n  {\n    \"id\": 198,\n    \"type\": \"PipeWire:Interface:Link\",\n    \"info\": {}\n  }\n]\n";
        assert_eq!(feed(&mut f, both), vec![true]);
    }
}
