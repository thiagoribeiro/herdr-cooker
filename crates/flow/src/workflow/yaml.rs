//! The part of Dagu's own YAML a catalog entry may use, read fail-closed, and the DAG that is made from it. Every key of every level
//! must be on the list below, or the file is refused: no `env`, `params`, `script`, `shell`, `dir`, hooks, `retry_policy`, timeouts,
//! child DAGs, merge keys or anything else, wherever it is. The file the engine reads is never the author's text: it is rendered from
//! what was read (so a reader that differs from Dagu's finds nothing to differ on), with `shell: bash` and an exact `env:`. A `command`
//! is accepted only if it is, byte for byte, the one this module builds for its kind: bash then expands two quoted variables, whose
//! values the renderer checks, and no name, path or text of a person is ever put into a command line.
use crate::err::Res;
use crate::json::*;
use yaml_rust2::{Yaml, YamlLoader};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind { Agent(String), Check, Verify, Human { prompt: String, rewind_to: String } }
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Step { pub name: String, pub kind: Kind, pub depends: Vec<String> }
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Dag { pub name: String, pub steps: Vec<Step> }

/// A name that is also a step id, a role and a file name: lowercase, short.
fn name_ok(what: &str, n: &str) -> Res<()> {
    let ok = (1..=32).contains(&n.len()) && n.as_bytes()[0].is_ascii_lowercase() && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if ok { Ok(()) } else { crate::refuse!("{what} `{n}` must be 1 to 32 of a-z, 0-9, `_`, `-`, starting with a letter") }
}
/// The one command the engine runs for a step of this kind (bash expands `$COOKER_BIN` and `$COOKER_RUN`, nothing else).
pub fn command_of(s: &Step) -> Option<String> {
    let base = "\"$COOKER_BIN\" workflow";
    match &s.kind {
        Kind::Agent(role) => Some(format!("{base} step \"$COOKER_RUN\" {} --role {role}", s.name)),
        Kind::Check => Some(format!("{base} check \"$COOKER_RUN\" {}", s.name)),
        Kind::Verify => Some(format!("{base} verify \"$COOKER_RUN\" {}", s.name)),
        Kind::Human { .. } => None,
    }
}
/// Values the engine can use in a command's environment. Colons separate PATH entries.
pub(super) fn safe_env_value(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"._/+:@=,-".contains(&b))
}
fn map<'a>(y: &'a Yaml, what: &str, allowed: &[&str]) -> Res<Vec<(&'a str, &'a Yaml)>> {
    let Yaml::Hash(h) = y else { crate::refuse!("{what} must be a mapping") };
    let mut out = vec![];
    for (k, v) in h {
        let Some(k) = k.as_str() else { crate::refuse!("{what} has a key that is not plain text") };
        if !allowed.contains(&k) { crate::refuse!("{what}: `{k}` is not accepted (only {}); a workflow that needs more is not run", allowed.join(", ")); }
        out.push((k, v));
    }
    Ok(out)
}
fn text<'a>(v: &'a Yaml, what: &str) -> Res<&'a str> { v.as_str().ok_or_else(|| crate::err::Error::refused(format!("{what} must be text"))) }
fn names(v: &Yaml, what: &str) -> Res<Vec<String>> {
    let Yaml::Array(a) = v else { crate::refuse!("{what} must be a list") };
    a.iter().map(|x| text(x, what).map(String::from)).collect()
}
impl Dag {
    pub fn parse(src: &str) -> Res<Dag> {
        let docs = YamlLoader::load_from_str(src).map_err(|e| crate::err::Error::refused(format!("not YAML: {e}")))?;
        if docs.len() != 1 { crate::refuse!("a workflow is one YAML document, not {}", docs.len()); }
        let (mut name, mut steps) = (None, vec![]);
        for (k, v) in map(&docs[0], "the workflow", &["name", "steps"])? {
            if k == "name" { let n = text(v, "name")?; name_ok("workflow name", n)?; name = Some(n.to_string()); }
            else { let Yaml::Array(list) = v else { crate::refuse!("steps must be a list") }; for s in list { steps.push(step(s)?); } }
        }
        let dag = Dag { name: name.ok_or_else(|| crate::err::Error::refused("the workflow has no name"))?, steps };
        dag.check()?;
        Ok(dag)
    }
    fn check(&self) -> Res<()> {
        let at = |n: &str| self.steps.iter().position(|s| s.name == n);
        if self.steps.is_empty() { crate::refuse!("a workflow has steps"); }
        for (i, s) in self.steps.iter().enumerate() {
            if self.steps[..i].iter().any(|o| o.name == s.name) { crate::refuse!("step `{}` is there twice", s.name); }
            for d in &s.depends { if at(d).is_none() { crate::refuse!("step `{}` depends on `{d}`, which is not a step", s.name); } if d == &s.name { crate::refuse!("step `{d}` depends on itself"); } }
        }
        // acyclic: repeatedly take what has every dependency taken
        let mut done: Vec<&str> = vec![];
        while done.len() < self.steps.len() {
            let Some(next) = self.steps.iter().find(|s| !done.contains(&s.name.as_str()) && s.depends.iter().all(|d| done.contains(&d.as_str()))) else { crate::refuse!("the steps depend on each other in a circle") };
            done.push(&next.name);
        }
        let humans: Vec<&Step> = self.steps.iter().filter(|s| matches!(s.kind, Kind::Human { .. })).collect();
        if humans.len() != 1 { crate::refuse!("a workflow has exactly one human step, not {}", humans.len()); }
        let human = humans[0];
        let Kind::Human { rewind_to, .. } = &human.kind else { unreachable!() };
        match self.steps.iter().find(|s| &s.name == rewind_to) { Some(s) if s.depends.is_empty() && matches!(s.kind, Kind::Agent(_)) => {} _ => crate::refuse!("the human step rewinds to `{rewind_to}`, which must be an agent step with no dependency (the round's first step)") }
        let mut verify = self.steps.iter().filter(|s| s.kind == Kind::Verify);
        let Some(final_step) = verify.next().filter(|s| s.depends.contains(&human.name)) else {
            crate::refuse!("a workflow needs a verify step depending on the human step");
        };
        if verify.next().is_some() { crate::refuse!("a workflow has exactly one verify step"); }
        for s in &self.steps {
            if (s.name != final_step.name && s.depends.contains(&human.name)) || s.depends.contains(&final_step.name) {
                crate::refuse!("step `{}`: only the final verify step may follow the human step", s.name);
            }
        }
        Ok(())
    }
    pub fn step(&self, name: &str) -> Option<&Step> { self.steps.iter().find(|s| s.name == name) }
    /// The first step of every round: the one the human step rewinds to.
    pub fn root(&self) -> &str { self.steps.iter().find_map(|s| if let Kind::Human { rewind_to, .. } = &s.kind { Some(rewind_to.as_str()) } else { None }).unwrap_or("") }
    /// What the workflow is, as data: hashed as the definition, and kept in the run's snapshot for the wrappers to read.
    pub fn json(&self) -> Value { serde_json::to_value(self).unwrap_or(Value::Null) }
    /// The file the engine reads for one run: this definition, named by its hash, with `env` as given (checked).
    pub fn render(&self, hash12: &str, env: &[(String, String)]) -> Res<String> {
        let q = |s: &str| Value::String(s.into()).to_string();
        let mut out = format!("name: {}\ntype: graph\nshell: bash\nenv:\n", q(&format!("{}-{hash12}", self.name)));
        for (k, v) in env {
            let ok = !k.is_empty() && k.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') && safe_env_value(v);
            if !ok { crate::refuse!("`{k}` cannot be handed to the engine: its value has characters a command line does not take safely (letters, digits and . _ / + : @ = , - only)"); }
            out.push_str(&format!("  - {}\n", q(&format!("{k}={v}"))));
        }
        out.push_str("steps:\n");
        for s in &self.steps {
            out.push_str(&format!("  - name: {}\n", q(&s.name)));
            match &s.kind {
                Kind::Human { prompt, rewind_to } => out.push_str(&format!("    id: {}\n    action: human.task\n    with:\n      prompt: {}\n      push_back:\n        rewind_to: {}\n", q(&s.name), q(prompt), q(rewind_to))),
                _ => out.push_str(&format!("    command: {}\n", q(&command_of(s).unwrap_or_default()))),
            }
            if !s.depends.is_empty() { out.push_str(&format!("    depends: [{}]\n", s.depends.iter().map(|d| q(d)).collect::<Vec<_>>().join(", "))); }
        }
        Ok(out)
    }
}
fn step(y: &Yaml) -> Res<Step> {
    let (mut name, mut command, mut depends, mut action, mut id, mut with) = (None, None, vec![], None, None, None);
    for (k, v) in map(y, "a step", &["name", "command", "depends", "action", "id", "with"])? {
        match k { "name" => name = Some(text(v, "a step's name")?.to_string()), "command" => command = Some(text(v, "command")?.to_string()), "depends" => depends = names(v, "depends")?,
            "action" => action = Some(text(v, "action")?.to_string()), "id" => id = Some(text(v, "id")?.to_string()), _ => with = Some(v) }
    }
    let name = name.ok_or_else(|| crate::err::Error::refused("a step has no name"))?;
    name_ok("step name", &name)?;
    for d in &depends { name_ok("a dependency", d)?; }
    if let Some(action) = action {
        if action != "human.task" || command.is_some() { crate::refuse!("step `{name}`: the only action accepted is `human.task`, with no command"); }
        if id.as_deref() != Some(&name) { crate::refuse!("step `{name}`: a human step has `id` equal to its name"); }
        let (mut prompt, mut rewind) = (String::from("Approve?"), None);
        if let Some(w) = with { for (k, v) in map(w, "with", &["prompt", "push_back"])? {
            if k == "prompt" { prompt = text(v, "prompt")?.to_string(); if prompt.len() > 200 || prompt.chars().any(char::is_control) { crate::refuse!("the prompt is one line of up to 200 characters"); } }
            else { for (k, v) in map(v, "push_back", &["rewind_to"])? { if k == "rewind_to" { rewind = Some(text(v, "rewind_to")?.to_string()); } } }
        } }
        let rewind_to = rewind.ok_or_else(|| crate::err::Error::refused(format!("step `{name}`: `with.push_back.rewind_to` is needed (a human's push-back returns to it)")))?;
        name_ok("rewind_to", &rewind_to)?;
        return Ok(Step { name, kind: Kind::Human { prompt, rewind_to }, depends });
    }
    if id.is_some() || with.is_some() { crate::refuse!("step `{name}`: `id` and `with` are for a human step"); }
    let Some(command) = command else { crate::refuse!("step `{name}` has no command") };
    // which kind it is said to be is read from the command's own words, then it must be exactly that kind's command
    let words: Vec<&str> = command.split(' ').collect();
    let kind = match (words.get(2).copied(), words.last().copied()) {
        (Some("step"), _) => Kind::Agent(words.iter().position(|w| *w == "--role").and_then(|i| words.get(i + 1)).map(|r| r.to_string()).unwrap_or_default()),
        (Some("check"), _) => Kind::Check, (Some("verify"), _) => Kind::Verify,
        _ => crate::refuse!("step `{name}`: its command is not one of the Cooker's (try `workflow validate` for what it must be)"),
    };
    if let Kind::Agent(r) = &kind { name_ok("a role", r)?; }
    let s = Step { name, kind, depends };
    if command_of(&s).as_deref() != Some(command.as_str()) { crate::refuse!("step `{}`: its command must be exactly `{}`", s.name, command_of(&s).unwrap_or_default()); }
    Ok(s)
}
