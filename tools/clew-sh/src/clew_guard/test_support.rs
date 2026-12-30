use std::ffi::OsString;
use std::path::PathBuf;

pub(super) struct TempDirCleanup(pub(super) PathBuf);

impl Drop for TempDirCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn os_args(a: &[&str]) -> Vec<OsString> {
    a.iter().map(OsString::from).collect()
}

pub(super) fn make_review_dir(tag: &str) -> (TempDirCleanup, PathBuf) {
    let dir = std::env::temp_dir().join(format!("clew_{tag}_{}", std::process::id()));
    let cleanup = TempDirCleanup(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join(".env"), "FAKE=1\n").unwrap();
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    std::fs::write(dir.join("src").join("b.txt"), "b\n").unwrap();
    (cleanup, dir)
}

pub(super) fn make_folder_b(tag: &str) -> (TempDirCleanup, PathBuf) {
    let dir = std::env::temp_dir().join(format!("clew_{tag}_{}", std::process::id()));
    let cleanup = TempDirCleanup(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("ok")).unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    std::fs::write(dir.join("ok").join("b.txt"), "b\n").unwrap();
    std::fs::write(dir.join("sub").join(".env"), "FAKE=1\n").unwrap();
    (cleanup, dir)
}
