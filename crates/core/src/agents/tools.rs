//! A policy role's denied tool classes (`read`, `edit`, `shell`, `web`, `mcp`) as the program's own arguments. A program takes
//! only what its table entry (kinds.rs `tools`) says: a class it has no flag for cannot be denied there, and that is an error, never
//! a silent pass. Values of one flag are joined with a comma (`--disallowedTools Bash,WebFetch`).
use super::kinds::kind;

/// The arguments that deny `classes` on `program`; an error names the class and the program that cannot.
pub fn deny_args(program: &str, classes: &[&str]) -> Result<Vec<String>, String> {
    let Some(k) = kind(program) else { return Err(format!("{program} is not a program the board knows: it cannot be told to deny {}", classes.join(", "))) };
    let mut flags: Vec<(&str, Vec<&str>)> = vec![];
    for c in classes {
        let Some((_, flag, value)) = k.tools.iter().find(|(class, _, _)| class == c) else { return Err(format!("{program} has no way to deny `{c}`: a role that needs it cannot run on it")) };
        match flags.iter_mut().find(|(f, _)| f == flag) { Some((_, v)) => if !value.is_empty() { v.push(value) }, None => flags.push((flag, if value.is_empty() { vec![] } else { vec![value] })) }
    }
    Ok(flags.into_iter().flat_map(|(f, v)| std::iter::once(f.to_string()).chain((!v.is_empty()).then(|| v.join(",")))).collect())
}
