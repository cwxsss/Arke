// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Shared startup gate for the JSON stores (adapted from upstream json_store.rs).
//! Never let a temporary read failure enable a writer with an empty snapshot.
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

fn reachable(path: &Path) -> bool {
    for folder in path.ancestors().skip(1) {
        if folder.as_os_str().is_empty() {
            return false;
        }
        match std::fs::metadata(folder) {
            Ok(meta) => return meta.is_dir(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    false
}

fn keep(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::fs::File;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    name.push(format!(".unreadable-{stamp}"));
    let mut copy = File::create_new(path.with_file_name(name))?;
    copy.write_all(bytes)?;
    copy.sync_all()
}

fn read<T: Default>(path: &Path, parse: &impl Fn(&[u8]) -> Option<T>) -> io::Result<(T, bool)> {
    match std::fs::read(path) {
        Ok(bytes) => {
            if let Some(value) = parse(&bytes) {
                return Ok((value, false));
            }
            keep(path, &bytes)?;
            log::warn!(
                "{} could not be decoded; a backup was saved",
                path.display()
            );
            Ok((T::default(), false))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound && reachable(path) => {
            Ok((T::default(), true))
        }
        Err(err) => Err(err),
    }
}

/// On a store's reader thread only. The consumer keeps writes disabled until this succeeds.
pub(crate) fn wait<T: Default>(
    path: &Path,
    parse: impl Fn(&[u8]) -> Option<T>,
    cancelled: impl Fn() -> bool,
) -> Option<(T, bool)> {
    let mut delay = Duration::from_millis(20);
    while !cancelled() {
        match read(path, &parse) {
            Ok(result) => return Some(result),
            Err(err) if delay == Duration::from_millis(20) => log::warn!(
                "holding writes to {} until it can be read: {err}",
                path.display()
            ),
            Err(_) => {}
        }
        std::thread::sleep(delay);
        delay = (delay * 2).min(Duration::from_secs(2));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_file_is_not_a_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("held.json");
        std::fs::create_dir(&path).unwrap();
        let attempts = std::cell::Cell::new(0);
        let loaded = wait(
            &path,
            |b| serde_json::from_slice::<u32>(b).ok(),
            || {
                attempts.set(attempts.get() + 1);
                if attempts.get() == 2 {
                    std::fs::remove_dir(&path).unwrap();
                    std::fs::write(&path, b"42").unwrap();
                }
                attempts.get() > 3
            },
        );
        assert_eq!(loaded, Some((42, false)));
        assert_eq!(std::fs::read(path).unwrap(), b"42");
    }

    #[test]
    fn a_stopped_reader_does_not_return_defaults() {
        assert_eq!(wait(Path::new("missing"), |_| Some(1u32), || true), None);
    }

    #[test]
    fn bad_files_are_backed_up_without_replacing_a_previous_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("held.json");
        let parse = |_: &[u8]| None::<u32>;
        assert_eq!(read(&path, &parse).unwrap(), (0, true));
        for b in [b"abc", b"def"] {
            std::fs::write(&path, b).unwrap();
            assert_eq!(read(&path, &parse).unwrap(), (0, false));
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }
}
