//! What a caller asked a reply to list: bodies, groups of them, tags.

use serde_json::{json, Map, Value};

use super::{name, spelled};

/// What the caller asked to see in full: the `bodies` and `tags` arguments.
/// A group among the bodies is every body in it.
#[derive(Debug, Default, Clone)]
pub struct Focus {
    pub bodies: Vec<String>,
    pub tags: Vec<String>,
}

impl Focus {
    pub fn new(bodies: Option<Vec<String>>, tags: Option<Vec<String>>) -> Self {
        Self { bodies: bodies.unwrap_or_default(), tags: tags.unwrap_or_default() }
    }

    pub(super) fn body(&self, name: &str) -> bool {
        self.bodies.iter().any(|b| b == name)
    }

    pub(super) fn tag(&self, name: &str) -> bool {
        self.tags.iter().any(|t| t == name)
    }

    /// Refuse a name the part does not have, naming the ones it does, before
    /// anything is drawn or written: a filter on a misspelt body would list
    /// nothing and read as a part with nothing to say about it.
    pub fn check(&self, bodies: &[&str], groups: &[&str], tags: &[&str]) -> Result<(), String> {
        if !self.bodies.is_empty() && bodies.is_empty() {
            return Err("`bodies` names bodies of a part that returns several, `return { base, lid }`; \
                        this part is one solid, so leave `bodies` out"
                .to_string());
        }
        if let Some(missing) = self.bodies.iter().find(|b| !bodies.contains(&b.as_str()) && !groups.contains(&b.as_str())) {
            let grouped = if groups.is_empty() { String::new() } else { format!(", in the groups {}", spelled(groups)) };
            return Err(format!("this part has no body named `{missing}`; its bodies are {}{grouped}", spelled(bodies)));
        }
        if let Some(missing) = self.tags.iter().find(|t| !tags.contains(&t.as_str())) {
            return Err(if tags.is_empty() {
                format!("this part has no tags, so none is named `{missing}`; leave `tags` out")
            } else {
                format!("this part has no tag named `{missing}`; its tags are {}", spelled(tags))
            });
        }
        Ok(())
    }

    /// [`Focus::check`] against a part's measured snapshot.
    pub fn check_snapshot(&self, snapshot: &parcad_evaluation::EvaluationSnapshot) -> Result<(), String> {
        let bodies: Vec<&str> = snapshot.named_bodies.iter().map(|b| b.name.as_str()).collect();
        let mut groups: Vec<&str> = Vec::new();
        for name in snapshot.named_bodies.iter().flat_map(|b| &b.group) {
            if !groups.contains(&name.as_str()) {
                groups.push(name);
            }
        }
        let tags: Vec<&str> = snapshot.tags.iter().chain(&snapshot.unlocated_tags).map(String::as_str).collect();
        self.check(&bodies, &groups, &tags)
    }

    /// The same, each group among the bodies replaced by the bodies in it.
    pub(super) fn in_bodies(&self, named_bodies: &[Value]) -> Self {
        let is_body = |asked: &str| named_bodies.iter().any(|b| b["name"] == asked);
        let bodies = self
            .bodies
            .iter()
            .flat_map(|asked| {
                let under: Vec<String> = named_bodies.iter().filter(|b| above(b).any(|g| g == asked)).map(|b| name(b, "name").to_string()).collect();
                if is_body(asked) || under.is_empty() { vec![asked.clone()] } else { under }
            })
            .collect();
        Self { bodies, tags: self.tags.clone() }
    }
}

/// The groups a body is in.
fn above(body: &Value) -> impl Iterator<Item = &str> {
    body["group"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// How many bodies are under each name that stands for several, in the script's order.
pub(super) fn group_sizes(bodies: &[Value]) -> Map<String, Value> {
    let mut sizes = Map::new();
    for group in bodies.iter().flat_map(above) {
        let n = sizes.get(group).and_then(Value::as_u64).unwrap_or(0);
        sizes.insert(group.to_string(), json!(n + 1));
    }
    sizes
}

#[cfg(test)]
mod tests {
    use super::super::{hold, tests::reply};
    use super::*;

    #[test]
    fn a_group_is_named_for_the_bodies_in_it() {
        let grouped = || {
            let mut reply = reply(31);
            for body in reply["named_bodies"].as_array_mut().unwrap().iter_mut().skip(20) {
                body["group"] = json!(["wires"]);
            }
            reply["named_bodies"][30]["group"] = json!(["wires", "power"]);
            reply
        };
        let mut held = grouped();
        hold(&mut held, &Focus::default());
        let unlisted = &held["named_bodies_unlisted"];
        assert_eq!(unlisted["groups"], json!({ "wires": 11, "power": 1 }));
        assert_eq!(unlisted["ask"], "evaluate_part with bodies: [\"wires\"] lists the bodies of that group");

        let mut asked = grouped();
        hold(&mut asked, &Focus::new(Some(vec!["wires".into()]), None));
        let left_out = &asked["named_bodies_unlisted"];
        assert!(left_out["groups"].is_null() && left_out["names"].as_array().is_some_and(|names| !names.is_empty()), "{left_out}");
        assert!(!left_out["ask"].as_str().unwrap().contains("wires"), "asking for the same again answers nothing: {left_out}");

        let mut power = grouped();
        hold(&mut power, &Focus::new(Some(vec!["power".into(), "body4".into()]), None));
        let names: Vec<&str> = power["named_bodies"].as_array().unwrap().iter().map(|b| b["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["body4", "body30"]);

        let refused = Focus::new(Some(vec!["wire".into()]), None).check(&["red", "black"], &["wires"], &[]).unwrap_err();
        assert_eq!(refused, "this part has no body named `wire`; its bodies are `red`, `black`, in the groups `wires`");
    }
}
