//! Opening a file of a tree that somebody else can change, without being led out of it: the path is walked one name at a
//! time from an open folder, each name opened without following a symbolic link, and what is read is the file that was
//! opened (never the path again). So a link put in place between the check and the copy has no effect.
use crate::err::Res;
use std::cell::RefCell;
use std::ffi::CString;
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

thread_local! { static AFTER: RefCell<Option<Box<dyn FnMut(usize)>>> = const { RefCell::new(None) }; }
/// Tests only: `f(i)` runs on this thread after name `i` of a path was opened, which is where a test puts the link that
/// somebody would put there (None: nothing runs).
pub fn after_each(f: Option<Box<dyn FnMut(usize)>>) { AFTER.with(|a| *a.borrow_mut() = f); }
fn step(dir: &OwnedFd, name: &str, flags: i32) -> std::io::Result<OwnedFd> {
    let c = CString::new(name).map_err(|_| std::io::ErrorKind::InvalidInput)?;
    let fd = unsafe { libc::openat(dir.as_raw_fd(), c.as_ptr(), flags | libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    if fd < 0 { Err(std::io::Error::last_os_error()) } else { Ok(unsafe { OwnedFd::from_raw_fd(fd) }) }
}
/// The regular file `rel` under `root`: relative, no `..` or empty name, no symbolic link along it, and a plain file at its
/// end (not a folder, device or pipe).
pub fn open(root: &Path, rel: &str) -> Res<File> {
    let names: Vec<&str> = rel.split('/').collect();
    if rel.is_empty() || names.iter().any(|n| n.is_empty() || *n == "." || *n == "..") { crate::refuse!("`{rel}` is not a path under the folder: use names with no `..`, no empty part, not absolute"); }
    let mut dir: OwnedFd = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open(root)?.into();
    for (i, name) in names.iter().enumerate() {
        let last = i + 1 == names.len();
        let fd = step(&dir, name, if last { libc::O_NONBLOCK } else { libc::O_DIRECTORY }).map_err(|e| crate::err::Error::refused(format!("`{rel}` cannot be opened ({e}); symbolic links are not followed")))?;
        AFTER.with(|a| if let Some(f) = a.borrow_mut().as_mut() { f(i) });
        if last {
            let f = File::from(fd);
            if !f.metadata()?.is_file() { crate::refuse!("`{rel}` is not a plain file"); }
            return Ok(f);
        }
        dir = fd;
    }
    unreachable!("a path has at least one name")
}
