//! The one place the engine's version is written: Dagu 2.29.4, a separate program (GPL-3.0-or-later: the Cooker never links it and
//! never ships it). The release's tarball has one hash and the program inside it another; both are checked by whoever installs it
//! and the program's own is checked before every use. A platform with no pinned build has no engine. Moving to another version is
//! editing this file and passing the compatibility suite of herdr-board/47 on it (docs/workflow-engine.md).
pub const VERSION: &str = "2.29.4";
/// `dagu_2.29.4_linux_amd64.tar.gz`, from github.com/dagucloud/dagu/releases/tag/v2.29.4 (equal to the release's checksums.txt).
pub const TARBALL: (&str, &str) = ("linux_amd64", "470cb19329cc6a792a1144363ce33f874ef8af224335393f13234cacd4fa8a39");
/// The `dagu` file inside it, per platform.
pub const BINARIES: [(&str, &str); 1] = [("linux_amd64", "2fbeceb08618bb3585ed4908e5c404bfeeebae9d877f21efcb9d77d633cc451c")];
pub fn platform() -> String {
    let os = if cfg!(target_os = "macos") { "darwin" } else { "linux" };
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" };
    format!("{os}_{arch}")
}
/// The pinned hash of this platform's program, if there is one.
pub fn binary_sha() -> Option<&'static str> { BINARIES.iter().find(|b| b.0 == platform()).map(|b| b.1) }
