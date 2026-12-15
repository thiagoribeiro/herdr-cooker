//! Waiting for processes in tests, bounded: a wait that can fail is a failed test, never a run that does not end.
use std::process::{Child, Command};
use sw::store::procid::{inspect, Seen};

/// `f` is true within 20 seconds.
pub fn until(mut f: impl FnMut() -> bool) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < end { if f() { return true; } std::thread::sleep(std::time::Duration::from_millis(10)); }
    false
}
/// A child that has ended and that nobody has waited for yet: seen as a zombie.
pub fn zombie() -> Child {
    let c = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
    assert!(until(|| matches!(inspect(c.id() as i64), Seen::Info(i) if i.zombie)), "it did not end");
    c
}
