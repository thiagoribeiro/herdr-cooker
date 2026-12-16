//! SHA-256 for an execution: the hash of its identity (canonical JSON: keys sorted, no spaces) and of the artifacts it
//! publishes (taken while the file is copied). A hash is written `sha256:<64 hex>`; the hex part is a file's name.
use crate::err::Res;
use crate::json::*;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

pub const PREFIX: &str = "sha256:";
/// A running hash that also passes on what is written to it, so a file is hashed in the one pass that copies it.
pub struct Tee<W: Write> { pub out: W, sum: Sha256, pub len: u64 }
impl<W: Write> Tee<W> {
    pub fn new(out: W) -> Self { Tee { out, sum: Sha256::new(), len: 0 } }
    pub fn done(self) -> (String, u64) { (named(self.sum), self.len) }
}
impl<W: Write> Write for Tee<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> { let n = self.out.write(b)?; self.sum.update(&b[..n]); self.len += n as u64; Ok(n) }
    fn flush(&mut self) -> io::Result<()> { self.out.flush() }
}
fn named(sum: Sha256) -> String {
    sum.finalize().iter().fold(String::from(PREFIX), |mut s, b| { s.push_str(&format!("{b:02x}")); s })
}
/// The hash of a reader's whole content, read once.
pub fn of_reader(r: &mut impl io::Read) -> io::Result<String> { let mut t = Tee::new(io::sink()); io::copy(r, &mut t)?; Ok(t.done().0) }
/// The hash of some bytes.
pub fn of_bytes(b: &[u8]) -> String { let mut s = Sha256::new(); s.update(b); named(s) }
/// The hash of a JSON value as written canonically.
pub fn of_value(v: &Value) -> String { let mut s = Sha256::new(); canon(v, &mut |p| s.update(p.as_bytes())); named(s) }
/// A JSON value as text with every object's keys in order: the same value is always the same bytes.
pub fn canon(v: &Value, out: &mut impl FnMut(&str)) {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect(); keys.sort();
            out("{");
            for (i, k) in keys.into_iter().enumerate() { if i > 0 { out(","); } out(&Value::String(k.clone()).to_string()); out(":"); canon(&o[k], out); }
            out("}");
        }
        Value::Array(a) => { out("["); for (i, x) in a.iter().enumerate() { if i > 0 { out(","); } canon(x, out); } out("]"); }
        other => out(&other.to_string()),
    }
}
/// The hex part of a hash, checked: it names a file, so nothing else may pass for one.
pub fn hex_of(hash: &str) -> Res<&str> {
    match hash.strip_prefix(PREFIX) {
        Some(h) if h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) => Ok(h),
        _ => crate::refuse!("`{hash}` is not a {PREFIX}<64 hex> hash"),
    }
}
