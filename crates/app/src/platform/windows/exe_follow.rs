//! Helpers for an installer update that had to keep the running program as `arke.exe.kept`.

use std::path::{Path, PathBuf};

/// The normal executable name that corresponds to an installer-kept executable.
pub(crate) fn name_before_setup(exe: &Path) -> Option<PathBuf> {
    let before = PathBuf::from(exe.to_str()?.strip_suffix(".kept")?);
    before
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        .then_some(before)
}

/// Tries to restore the normal executable name after an installer could not replace it.
/// The installer may have left another copy at the target path, so that path is never overwritten.
pub(crate) fn take_name_back() {
    let Some((exe, before)) = std::env::current_exe()
        .ok()
        .and_then(|exe| name_before_setup(&exe).map(|before| (exe, before)))
    else {
        return;
    };
    crate::platform::spawn_thread("take-name-back", move || {
        let mut wait = std::time::Duration::from_secs(1);
        let restored = take_back(&exe, &before, || {
            std::thread::sleep(wait);
            wait = wait
                .saturating_mul(2)
                .min(std::time::Duration::from_secs(60));
        });
        log::info!("installer fallback restored the original name: {restored}");
    });
}

/// Renames `exe` to `before`, trying again after each `wait`; whether it did. Not when a file is
/// there: an update put in since. One that can't be opened may be going away, as a deleted file
/// is while a program still has it open, and is never replaced.
fn take_back(exe: &Path, before: &Path, mut wait: impl FnMut()) -> bool {
    while std::fs::File::open(before).is_err() {
        match arke_platform::windows::long_path::rename(exe, before) {
            Ok(_) => return true,
            Err(err) => log::info!("arke.exe can't be had: {err}"),
        }
        wait();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installer_kept_exes_have_a_name_to_restore() {
        assert_eq!(
            name_before_setup(Path::new(r"D:\Arke\arke.exe.kept")),
            Some(PathBuf::from(r"D:\Arke\arke.exe"))
        );
        for other in [
            r"D:\Arke\arke.exe",
            r"D:\Arke\arke.exe.old",
            r"D:\notes.kept",
        ] {
            assert_eq!(name_before_setup(Path::new(other)), None);
        }
    }
    #[test]
    fn a_name_that_is_going_away_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        let dir = tempfile::tempdir().unwrap();
        let (kept, exe) = (
            dir.path().join("arke.exe.kept"),
            dir.path().join("arke.exe"),
        );
        std::fs::write(&kept, "old").unwrap();
        std::fs::write(&exe, "going").unwrap();
        let mut held = Some(std::fs::File::open(&exe).unwrap());
        drop(
            std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
                .open(&exe)
                .unwrap(),
        );
        let mut waited = 0;
        assert!(take_back(&kept, &exe, || {
            waited += 1;
            assert!(waited <= 2, "the released name must be reclaimed");
            if waited == 2 {
                held = None;
            }
        }));
        assert_eq!(waited, 2);
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "old");
        assert!(!kept.exists());
    }

    /// #3043: an arke.exe that an update put there since stays.
    #[test]
    fn a_name_another_arke_has_is_left_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let (kept, exe) = (
            dir.path().join("arke.exe.kept"),
            dir.path().join("arke.exe"),
        );
        std::fs::write(&kept, "old").unwrap();
        std::fs::write(&exe, "new").unwrap();
        assert!(!take_back(&kept, &exe, || panic!("nothing to wait for")));
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert!(kept.exists());
    }
}
