//! A policy role's denied tool classes (`read`, `edit`, `shell`, `web`, `mcp`) as the program's own arguments. A program takes
//! only what its table entry (kinds.rs `tools`) says: a class it has no flag for cannot be denied there, and that is an error, never
//! a silent pass. Where the program has an allow list (`KEEP`), the tools of every class not denied are all it keeps: a tool it
//! adds later, or one that starts a subagent, is not among them; where it has none, a flag per class denies it.
use super::kinds::kind;

/// The argument of an allow list: its value is the tools of the classes kept.
pub const KEEP: &str = "--tools";
/// "" when the installed program is new enough for its tool arguments, else why not. A version that cannot be read is taken to be new.
pub fn too_old(program: &str) -> String {
    let Some(k) = kind(program).filter(|k| !k.tools_since.is_empty()) else { return String::new() };
    let v = super::installed::version_of(program);
    if v.is_empty() || super::installed::at_least(&v, k.tools_since) { return String::new(); }
    format!("{program} {v} is older than {}, the first version its tool arguments were proved on: update {program}, or let the role keep every class", k.tools_since)
}
/// The arguments that deny `classes` on `program`; an error names the class and the program that cannot.
pub fn deny_args(program: &str, classes: &[&str]) -> Result<Vec<String>, String> {
    let Some(k) = kind(program) else { return Err(format!("{program} is not a program the board knows: it cannot be told to deny {}", classes.join(", "))) };
    let mut out = vec![];
    let mut keep = false;
    for c in classes {
        let Some((_, flag, _)) = k.tools.iter().find(|(class, _, _)| class == c) else { return Err(format!("{program} has no way to deny `{c}`: a role that needs it cannot run on it")) };
        if *flag == KEEP { keep = true } else if !out.contains(&flag.to_string()) { out.push(flag.to_string()); }
    }
    if keep {
        let kept: Vec<&str> = k.tools.iter().filter(|(class, flag, _)| *flag == KEEP && !classes.contains(class)).map(|(_, _, v)| *v).collect();
        out.extend([KEEP.to_string(), kept.join(",")]);
    }
    Ok(out)
}
