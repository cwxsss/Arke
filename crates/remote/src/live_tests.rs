//! End to end over real SSH and FTP: the test servers in [`crate::testing`] and
//! [`crate::testing_ftp`] serve a temp folder and `Remotes` browses and changes it through the
//! public API.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use arke_core::EntryKind;
use arke_core::remote::{RemoteUrl, Scheme};
use russh::keys::PrivateKey;

use crate::testing::{PASSWORD, USER, serve_sftp as serve};
use crate::testing_ftp::{FtpOptions, Hostile, ListFormat, serve_ftp};
use crate::{HostKey, NoProgress, RemoteError, Remotes, RemotesConfig, TransferSink};

/// A folder of its own, and the guard that deletes it when dropped (also when a test panics).
fn temp_dir(tag: &str) -> (PathBuf, tempfile::TempDir) {
    let guard = tempfile::Builder::new()
        .prefix(&format!("arke-sftp-{tag}-"))
        .tempdir()
        .unwrap();
    (guard.path().to_path_buf(), guard)
}

struct NoHttp;

impl crate::dav::Transport for NoHttp {
    fn send(
        &self,
        _: crate::dav::Request<'_>,
        _: &mut dyn std::io::Write,
        _: crate::dav::Progress<'_>,
    ) -> crate::RemoteResult<u16> {
        Err(RemoteError::Timeout)
    }
}

fn remotes(cache: &Path) -> Arc<Remotes> {
    Remotes::new(RemotesConfig {
        known_hosts: None,
        cache_dir: cache.to_path_buf(),
        secrets: Arc::new(crate::creds::NoSecrets),
        transport: Arc::new(NoHttp),
        portable: Arc::new(crate::mtp::NoDevices),
    })
}

/// #1030: an RSA key file signs in to a real OpenSSH server, which the test server can't check
/// (russh without RSA). `ARKE_TEST_SFTP` is the server (`sftp://user@host/`), `ARKE_TEST_KEY` a key
/// file it takes.
#[test]
#[ignore = "needs an OpenSSH server and a key it takes; run by hand"]
fn an_rsa_key_signs_in_to_openssh() {
    let (cache, _cache) = temp_dir("rsa");
    let hub = remotes(&cache);
    let url =
        RemoteUrl::from_path(Path::new(&std::env::var_os("ARKE_TEST_SFTP").unwrap())).unwrap();
    hub.set_key_file(&url, std::env::var_os("ARKE_TEST_KEY").map(PathBuf::from));
    match hub.list(&url) {
        Err(RemoteError::HostKeyUnknown(key)) => hub.trust(&key).unwrap(),
        other => panic!("expected an unknown host key, got {other:?}"),
    }
    hub.sign_in(&url, None, false).unwrap();
    assert!(!hub.list(&url).unwrap().is_empty());
}

/// #1628: with the password left empty the SSH agent's keys are tried, and when the server takes
/// none the failure says so, instead of the bare "sign in" that reads as if an empty password
/// weren't allowed. The button stays the sign-in one.
#[test]
fn an_empty_password_says_when_no_agent_key_was_taken() {
    let (root, _root) = temp_dir("agent-root");
    let (cache, _cache) = temp_dir("agent-cache");
    let port = serve(root, 7);
    let hub = remotes(&cache);
    let url = RemoteUrl::from_path(Path::new(&format!("sftp://{USER}@127.0.0.1:{port}/"))).unwrap();
    match hub.list(&url) {
        Err(RemoteError::HostKeyUnknown(key)) => hub.trust(&key).unwrap(),
        other => panic!("expected an unknown host key, got {other:?}"),
    }
    let bare = RemoteError::NeedsLogin.to_string();
    for err in [
        hub.list(&url).unwrap_err(),
        hub.sign_in(&url, None, false).unwrap_err(),
    ] {
        assert_ne!(err.to_string(), bare, "{err:?}");
        assert_eq!(err.fail_kind(), arke_core::net::FailKind::NeedsLogin);
    }
}

#[test]
fn browses_and_changes_a_real_sftp_server() {
    let (root, _root) = temp_dir("root");
    let (cache, _cache) = temp_dir("cache");
    std::fs::create_dir(root.join("docs")).unwrap();
    std::fs::write(root.join("docs").join("readme.txt"), b"hello over ssh").unwrap();
    std::fs::write(root.join("報告.txt"), vec![b'x'; 300_000]).unwrap();
    let port = serve(root.clone(), 7);
    let hub = remotes(&cache);
    let url = RemoteUrl::from_path(Path::new(&format!("sftp://{USER}@127.0.0.1:{port}/"))).unwrap();

    // First contact: the key must be confirmed.
    let key = match hub.list(&url) {
        Err(RemoteError::HostKeyUnknown(key)) => key,
        other => panic!("expected an unknown host key, got {other:?}"),
    };
    assert_eq!(key.host, format!("[127.0.0.1]:{port}"));
    assert!(key.fingerprint.starts_with("SHA256:"));
    hub.trust(&key).unwrap();

    // No password yet (and no agent key the test server accepts).
    assert!(matches!(
        hub.list(&url),
        Err(RemoteError::NoAgentKey | RemoteError::AgentRefused)
    ));
    assert!(matches!(
        hub.sign_in(&url, Some("wrong".into()), false),
        Err(RemoteError::LoginFailed)
    ));
    hub.sign_in(&url, Some(PASSWORD.into()), false).unwrap();

    let mut names: Vec<(String, EntryKind)> = hub
        .list(&url)
        .unwrap()
        .into_iter()
        .map(|e| (e.name.to_string(), e.kind))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            ("docs".to_owned(), EntryKind::Dir),
            ("報告.txt".to_owned(), EntryKind::File)
        ]
    );
    let report = url.join("報告.txt");
    assert_eq!(hub.stat(&report).unwrap().size, 300_000);
    assert_eq!(
        hub.read_head(&url.join("docs/readme.txt"), 5).unwrap(),
        b"hello"
    );
    assert!(matches!(
        hub.stat(&url.join("missing")),
        Err(RemoteError::NotFound)
    ));

    // Cached copy for previews: fetched once, reused while unchanged.
    let local = hub.fetch(&report, u64::MAX).unwrap();
    assert!(local.starts_with(&cache));
    assert_eq!(std::fs::metadata(&local).unwrap().len(), 300_000);
    assert!(matches!(
        hub.fetch(&report, 1000),
        Err(RemoteError::TooLarge)
    ));

    // Upload, new folder, rename (never over an existing name), delete.
    let mut data: &[u8] = b"uploaded bytes";
    hub.upload_file(
        Path::new("up.bin"),
        &url.join("docs/up.bin"),
        &mut data,
        14,
        &NoProgress,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(root.join("docs").join("up.bin")).unwrap(),
        b"uploaded bytes"
    );
    hub.mkdir(&url.join("new")).unwrap();
    assert!(root.join("new").is_dir());
    assert!(matches!(
        hub.rename(&url.join("docs/up.bin"), &url.join("docs/readme.txt")),
        Err(RemoteError::Exists)
    ));
    hub.rename(&url.join("docs/up.bin"), &url.join("new/moved.bin"))
        .unwrap();
    assert!(root.join("new").join("moved.bin").is_file());
    let down = cache.join("down.bin");
    hub.download_file(&url.join("new/moved.bin"), &down, &NoProgress)
        .unwrap();
    assert_eq!(std::fs::read(&down).unwrap(), b"uploaded bytes");
    hub.delete(&url.join("new"), &NoProgress).unwrap();
    assert!(
        !root.join("new").exists(),
        "folders are deleted with their contents"
    );

    // A dropped connection is reopened transparently.
    hub.disconnect(&url);
    assert_eq!(hub.list(&url).unwrap().len(), 2);
}

#[test]
fn a_changed_host_key_is_refused() {
    let (root, _root) = temp_dir("changed");
    let (cache, _cache) = temp_dir("changed-cache");
    let port = serve(root, 9);
    let hub = remotes(&cache);
    let url = RemoteUrl::from_path(Path::new(&format!("sftp://{USER}@127.0.0.1:{port}/"))).unwrap();
    // Pretend another key was trusted for this server earlier.
    let other = PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(
        &[1; 32],
    ));
    let openssh = other.public_key().to_openssh().unwrap();
    hub.trust(&HostKey {
        host: format!("[127.0.0.1]:{port}"),
        algorithm: "ssh-ed25519".into(),
        fingerprint: String::new(),
        key: openssh.split_whitespace().nth(1).unwrap().into(),
    })
    .unwrap();
    hub.sign_in(&url, Some(PASSWORD.into()), false).unwrap_err();
    assert!(matches!(
        hub.list(&url),
        Err(RemoteError::HostKeyChanged(_))
    ));
}

#[test]
fn unreachable_servers_fail_fast() {
    let (cache, _cache) = temp_dir("down");
    let hub = remotes(&cache);
    // Bind and drop: nothing listens on this port now.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let url = RemoteUrl::from_path(Path::new(&format!("sftp://u@127.0.0.1:{port}/"))).unwrap();
    let started = std::time::Instant::now();
    assert!(matches!(hub.list(&url), Err(RemoteError::Unreachable(_))));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let bad = RemoteUrl::from_path(Path::new("sftp://u@arke-test.invalid/")).unwrap();
    assert!(matches!(hub.list(&bad), Err(RemoteError::NoSuchHost(_))));
}

/// WebDAV through the real WinHTTP transport against the local test server.
#[cfg(windows)]
#[test]
fn browses_and_changes_a_webdav_server_over_winhttp() {
    let (root, _root) = temp_dir("dav-root");
    let (cache, _cache) = temp_dir("dav-cache");
    std::fs::create_dir(root.join("My Docs")).unwrap();
    std::fs::write(root.join("My Docs").join("報告 #1.txt"), b"dav says hi").unwrap();
    let port = crate::testing_dav::serve_dav(root.clone());
    let hub = Remotes::new(RemotesConfig {
        known_hosts: None,
        cache_dir: cache,
        secrets: Arc::new(crate::creds::NoSecrets),
        transport: Arc::new(crate::http::WinHttp::new().unwrap()),
        portable: Arc::new(crate::mtp::NoDevices),
    });
    let anonymous = RemoteUrl::from_path(Path::new(&format!("http://127.0.0.1:{port}/"))).unwrap();
    assert!(matches!(hub.list(&anonymous), Err(RemoteError::NeedsLogin)));
    let url = RemoteUrl::from_path(Path::new(&format!("http://{USER}@127.0.0.1:{port}/"))).unwrap();
    assert!(matches!(
        hub.sign_in(&url, Some("nope".into()), false),
        Err(RemoteError::LoginFailed)
    ));
    hub.sign_in(&url, Some(PASSWORD.into()), false).unwrap();
    let names: Vec<_> = hub
        .list(&url)
        .unwrap()
        .into_iter()
        .map(|e| (e.name.to_string(), e.kind))
        .collect();
    assert_eq!(names, [("My Docs".to_owned(), EntryKind::Dir)]);
    let docs = url.join("My Docs");
    let file = docs.join("報告 #1.txt");
    assert_eq!(hub.stat(&file).unwrap().size, 11);
    assert_eq!(hub.read_head(&file, 3).unwrap(), b"dav");
    let local = hub.fetch(&file, u64::MAX).unwrap();
    assert_eq!(std::fs::read(local).unwrap(), b"dav says hi");

    let mut data: &[u8] = b"put me";
    hub.upload_file(
        Path::new("x"),
        &docs.join("new.txt"),
        &mut data,
        6,
        &NoProgress,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(root.join("My Docs").join("new.txt")).unwrap(),
        b"put me"
    );
    hub.mkdir(&url.join("Sub")).unwrap();
    assert!(matches!(
        hub.mkdir(&url.join("Sub")),
        Err(RemoteError::Exists)
    ));
    assert!(matches!(
        hub.rename(&docs.join("new.txt"), &file),
        Err(RemoteError::Exists)
    ));
    hub.rename(&docs.join("new.txt"), &url.join("Sub/moved.txt"))
        .unwrap();
    assert!(root.join("Sub").join("moved.txt").is_file());
    hub.delete(&url.join("Sub"), &NoProgress).unwrap();
    assert!(!root.join("Sub").exists());
}

/// A WebDAV server that hands its downloads to another server (#381, #1404), through the real
/// WinHTTP transport: the download stops at the other server until it is allowed for the
/// location, then comes from there, and the sign-in never goes along.
#[cfg(windows)]
#[test]
fn a_download_sent_to_another_server_waits_to_be_allowed_over_winhttp() {
    use crate::testing_dav::{DavOptions, serve_dav_with};
    let (root, _root) = temp_dir("dav-front");
    let (blobs, _blobs) = temp_dir("dav-blobs");
    let (cache, _cache) = temp_dir("dav-hop-cache");
    std::fs::write(root.join("a.txt"), b"front copy!!").unwrap();
    std::fs::write(blobs.join("a.txt"), b"from the cdn").unwrap();
    let cdn = DavOptions {
        open: true,
        ..DavOptions::default()
    };
    let cdn_saw_auth = Arc::clone(&cdn.saw_auth);
    let cdn_port = serve_dav_with(blobs, cdn);
    // "localhost" is another server than "127.0.0.1", as a cloud drive's download host is.
    let other = format!("http://localhost:{cdn_port}");
    let front_port = serve_dav_with(
        root,
        DavOptions {
            redirect_gets: Some(other.clone()),
            ..DavOptions::default()
        },
    );
    let hub = Remotes::new(RemotesConfig {
        known_hosts: None,
        cache_dir: cache,
        secrets: Arc::new(crate::creds::NoSecrets),
        transport: Arc::new(crate::http::WinHttp::new().unwrap()),
        portable: Arc::new(crate::mtp::NoDevices),
    });
    let url =
        RemoteUrl::from_path(Path::new(&format!("http://{USER}@127.0.0.1:{front_port}/"))).unwrap();
    hub.sign_in(&url, Some(PASSWORD.into()), false).unwrap();
    let file = url.join("a.txt");
    match hub.fetch(&file, u64::MAX) {
        Err(RemoteError::Elsewhere(server)) => assert_eq!(server, other),
        other => panic!("expected the other server to be asked about, got {other:?}"),
    }
    hub.set_redirect_allowed(&file, &other, true);
    let local = hub.fetch(&file, u64::MAX).unwrap();
    assert_eq!(std::fs::read(local).unwrap(), b"from the cdn");
    assert!(
        !cdn_saw_auth.load(std::sync::atomic::Ordering::SeqCst),
        "the sign-in went to the other server"
    );
}

fn ftp_url(port: u16, user: Option<&str>) -> RemoteUrl {
    let at = user.map_or_else(String::new, |user| format!("{user}@"));
    RemoteUrl::from_path(Path::new(&format!("ftp://{at}127.0.0.1:{port}/"))).unwrap()
}

/// Cancels once `limit` bytes have moved.
struct StopAfter {
    limit: u64,
    moved: AtomicU64,
}

impl StopAfter {
    fn new(limit: u64) -> Self {
        Self {
            limit,
            moved: AtomicU64::new(0),
        }
    }
}

impl TransferSink for StopAfter {
    fn cancelled(&self) -> bool {
        self.moved.load(Ordering::SeqCst) >= self.limit
    }

    fn add_bytes(&self, n: u64) {
        self.moved.fetch_add(n, Ordering::SeqCst);
    }
}

/// The names and sizes of a folder's items, in order.
fn listed(hub: &Remotes, at: &RemoteUrl) -> Vec<(String, u64)> {
    let mut items: Vec<(String, u64)> = hub
        .list(at)
        .unwrap()
        .into_iter()
        .map(|e| (e.name.to_string(), e.size))
        .collect();
    items.sort();
    items
}

/// Waits (a moment) until no file of the folder is one of an upload's own.
fn no_upload_leftovers(dir: &Path) -> bool {
    for _ in 0..100 {
        let left = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .any(|item| item.file_name().to_string_lossy().contains(".arke-"));
        if !left {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one tour of a server, read and write, for each of the listing layouts"
)]
fn browses_and_changes_an_ftp_server_in_every_listing_layout() {
    for format in [ListFormat::Mlsd, ListFormat::Unix, ListFormat::Dos] {
        let (root, _root) = temp_dir("ftp-root");
        let (cache, _cache) = temp_dir("ftp-cache");
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::write(root.join("docs").join("readme.txt"), b"hello over ftp").unwrap();
        std::fs::write(root.join("報告.txt"), vec![b'x'; 300_000]).unwrap();
        let server = serve_ftp(
            root.clone(),
            FtpOptions {
                format,
                ..FtpOptions::default()
            },
        );
        let hub = remotes(&cache);
        let url = ftp_url(server.port, Some(USER));

        // No password yet; a wrong one; then the right one.
        assert!(
            matches!(hub.list(&url), Err(RemoteError::NeedsLogin)),
            "{format:?}"
        );
        assert!(matches!(
            hub.sign_in(&url, Some("wrong".into()), false),
            Err(RemoteError::LoginFailed)
        ));
        hub.sign_in(&url, Some(PASSWORD.into()), false).unwrap();

        let mut names: Vec<(String, EntryKind)> = hub
            .list(&url)
            .unwrap()
            .into_iter()
            .map(|e| (e.name.to_string(), e.kind))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                ("docs".to_owned(), EntryKind::Dir),
                ("報告.txt".to_owned(), EntryKind::File)
            ],
            "{format:?}"
        );
        let report = url.join("報告.txt");
        assert_eq!(hub.stat(&report).unwrap().size, 300_000);
        assert_eq!(
            hub.read_head(&url.join("docs/readme.txt"), 5).unwrap(),
            b"hello"
        );
        assert!(matches!(
            hub.stat(&url.join("missing")),
            Err(RemoteError::NotFound)
        ));
        let local = hub.fetch(&report, u64::MAX).unwrap();
        assert_eq!(std::fs::metadata(local).unwrap().len(), 300_000);
        assert!(matches!(
            hub.fetch(&report, 1000),
            Err(RemoteError::TooLarge)
        ));

        // An upload goes to a name of its own and is renamed when whole; one over a file replaces it.
        let mut data: &[u8] = b"uploaded bytes";
        hub.upload_file(
            Path::new("up.bin"),
            &url.join("docs/up.bin"),
            &mut data,
            14,
            &NoProgress,
        )
        .unwrap();
        let commands = server.commands();
        assert!(commands.iter().any(|c| c.starts_with("STOR /docs/.arke-")));
        assert!(commands.iter().any(|c| c == "RNTO /docs/up.bin"));
        assert!(!commands.iter().any(|c| c == "STOR /docs/up.bin"));
        let mut data: &[u8] = b"second";
        hub.upload_file(
            Path::new("up.bin"),
            &url.join("docs/up.bin"),
            &mut data,
            6,
            &NoProgress,
        )
        .unwrap();
        assert_eq!(
            std::fs::read(root.join("docs").join("up.bin")).unwrap(),
            b"second"
        );
        assert!(no_upload_leftovers(&root.join("docs")));
        hub.create_empty(&url.join("docs/empty")).unwrap();
        assert!(matches!(
            hub.create_empty(&url.join("docs/empty")),
            Err(RemoteError::Exists)
        ));

        // New folder, rename (never over an existing name), download, delete with what is in it.
        hub.mkdir(&url.join("new")).unwrap();
        assert!(matches!(
            hub.mkdir(&url.join("new")),
            Err(RemoteError::Exists)
        ));
        assert!(matches!(
            hub.rename(&url.join("docs/up.bin"), &url.join("docs/readme.txt")),
            Err(RemoteError::Exists)
        ));
        assert_eq!(
            std::fs::read(root.join("docs").join("readme.txt")).unwrap(),
            b"hello over ftp"
        );
        hub.rename(&url.join("docs/up.bin"), &url.join("new/moved.bin"))
            .unwrap();
        hub.mkdir(&url.join("new/deeper")).unwrap();
        let mut data: &[u8] = b"deep";
        hub.upload_file(
            Path::new("d"),
            &url.join("new/deeper/d.txt"),
            &mut data,
            4,
            &NoProgress,
        )
        .unwrap();
        let down = cache.join("down.bin");
        hub.download_file(&url.join("new/moved.bin"), &down, &NoProgress)
            .unwrap();
        assert_eq!(std::fs::read(&down).unwrap(), b"second");
        hub.delete(&url.join("new"), &NoProgress).unwrap();
        assert!(!root.join("new").exists(), "{format:?}");

        // A connection the server dropped is replaced, and so is one closed on our side.
        server.drop_connections();
        assert_eq!(hub.list(&url).unwrap().len(), 2);
        hub.disconnect(&url);
        assert_eq!(hub.list(&url).unwrap().len(), 2);
    }
}

#[test]
fn an_ftp_server_that_asks_nobody_is_browsed_without_an_account() {
    let (root, _root) = temp_dir("ftp-anon");
    let (cache, _cache) = temp_dir("ftp-anon-cache");
    std::fs::write(root.join("a.txt"), b"a").unwrap();
    let server = serve_ftp(
        root,
        FtpOptions {
            anonymous: true,
            ..FtpOptions::default()
        },
    );
    let hub = remotes(&cache);
    let names: Vec<_> = hub
        .list(&ftp_url(server.port, None))
        .unwrap()
        .into_iter()
        .map(|e| e.name.to_string())
        .collect();
    assert_eq!(names, ["a.txt"]);
    // A server that wants an account says so, for the sign-in to ask.
    let (closed, _closed) = temp_dir("ftp-closed");
    let strict = serve_ftp(closed, FtpOptions::default());
    assert!(matches!(
        hub.list(&ftp_url(strict.port, None)),
        Err(RemoteError::NeedsLogin)
    ));
}

/// Plain FTP is told apart from the user's own network only by the user: before anything is sent
/// (the address does not even answer here) the sign-in says it would not be encrypted, and goes on
/// only for the location the user allowed.
#[test]
fn a_password_for_ftp_goes_out_only_where_it_was_allowed() {
    let (cache, _cache) = temp_dir("ftp-insecure");
    let hub = remotes(&cache);
    let nas = RemoteUrl::from_path(Path::new("ftp://u@10.0.0.5/pub")).unwrap();
    let started = std::time::Instant::now();
    assert!(matches!(hub.list(&nas), Err(RemoteError::Insecure)));
    assert!(matches!(
        hub.sign_in(&nas, Some("pw".into()), false),
        Err(RemoteError::Insecure)
    ));
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    assert_eq!(
        RemoteError::Insecure.fail_kind(),
        arke_core::net::FailKind::NeedsLogin,
        "the sign-in dialog is where it is allowed"
    );
    hub.set_insecure_allowed(&nas, true);
    assert!(hub.insecure_allowed(&nas.with_path("/other")));
    assert!(!hub.insecure_allowed(&RemoteUrl::from_path(Path::new("ftp://v@10.0.0.5/")).unwrap()));
    // Allowed, and no password yet: that is what is asked next.
    assert!(matches!(hub.list(&nas), Err(RemoteError::NeedsLogin)));
}

#[test]
fn an_ftp_upload_that_is_cut_off_leaves_no_half_file() {
    let (root, _root) = temp_dir("ftp-cut");
    let (cache, _cache) = temp_dir("ftp-cut-cache");
    let server = serve_ftp(root.clone(), FtpOptions::default());
    let hub = remotes(&cache);
    let url = ftp_url(server.port, Some(USER));
    hub.sign_in(&url, Some(PASSWORD.into()), false).unwrap();
    std::fs::write(root.join("big.bin"), b"the old one").unwrap();
    let big = vec![5u8; 1024 * 1024];
    let mut reader: &[u8] = &big;
    let sink = StopAfter::new(200_000);
    let result = hub.upload_file(
        Path::new("big.bin"),
        &url.join("big.bin"),
        &mut reader,
        1024 * 1024,
        &sink,
    );
    assert!(matches!(result, Err(RemoteError::Cancelled)), "{result:?}");
    // The file that was there is as it was, and what came is not under any name.
    assert_eq!(std::fs::read(root.join("big.bin")).unwrap(), b"the old one");
    assert!(no_upload_leftovers(&root));
    // A new file that is cut off is not there at all.
    let mut reader: &[u8] = &big;
    let sink = StopAfter::new(200_000);
    let result = hub.upload_file(
        Path::new("new.bin"),
        &url.join("new.bin"),
        &mut reader,
        1024 * 1024,
        &sink,
    );
    assert!(matches!(result, Err(RemoteError::Cancelled)), "{result:?}");
    assert!(!root.join("new.bin").exists());
    assert!(no_upload_leftovers(&root));
    // And the server is still used after it.
    assert_eq!(hub.list(&url).unwrap().len(), 1);
}

#[test]
fn an_ftp_download_stops_at_a_cancel_and_leaves_nothing() {
    let (root, _root) = temp_dir("ftp-stop");
    let (cache, _cache) = temp_dir("ftp-stop-cache");
    std::fs::write(root.join("big.bin"), vec![1u8; 400_000]).unwrap();
    let server = serve_ftp(
        root,
        FtpOptions {
            slow: true,
            ..FtpOptions::default()
        },
    );
    let hub = remotes(&cache);
    let url = ftp_url(server.port, Some(USER));
    hub.sign_in(&url, Some(PASSWORD.into()), false).unwrap();
    let dest = cache.join("big.bin");
    let started = std::time::Instant::now();
    let result = hub.download_file(&url.join("big.bin"), &dest, &StopAfter::new(8_000));
    assert!(matches!(result, Err(RemoteError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < std::time::Duration::from_millis(1500));
    assert!(!dest.exists(), "a download that stopped is not kept");
}

/// What a server lists is data from outside: names that are paths never become a command.
#[test]
fn hostile_names_in_an_ftp_listing_never_reach_a_command() {
    let (root, _root) = temp_dir("ftp-evil");
    let (cache, _cache) = temp_dir("ftp-evil-cache");
    std::fs::create_dir(root.join("docs")).unwrap();
    std::fs::write(root.join("docs").join("real.txt"), b"x").unwrap();
    let server = serve_ftp(
        root,
        FtpOptions {
            hostile: Some(Hostile::EvilNames),
            ..FtpOptions::default()
        },
    );
    let hub = remotes(&cache);
    let url = ftp_url(server.port, Some(USER));
    hub.sign_in(&url, Some(PASSWORD.into()), false).unwrap();
    let names: Vec<String> = hub
        .list(&url.join("docs"))
        .unwrap()
        .into_iter()
        .map(|e| e.name.to_string())
        .collect();
    assert!(names.contains(&"real.txt".to_owned()) && names.contains(&"ok.txt".to_owned()));
    assert_eq!(names.len(), 2, "{names:?}");
    // Deleting walks the listing: it only ever names what is in the folder.
    let _ = hub.delete(&url.join("docs"), &NoProgress);
    for command in server.commands() {
        assert!(!command.contains(".."), "{command:?}");
        assert!(!command.contains("evil"), "{command:?}");
        assert!(!command.contains("inner"), "{command:?}");
        assert!(!command.contains("ev\ril"), "{command:?}");
    }
}

/// #1169 against a real FTP server (the one in a VM): `ARKE_TEST_FTP` is a folder of it that may be
/// written to (`ftp://user@host[:port]/some/folder`), `ARKE_TEST_FTP_PASSWORD` the user's
/// password. A folder `arke-test-<pid>` is made inside it, used and deleted again; if a step
/// fails, it is left there. The names with Chinese characters come last, and fail on a server that
/// can't take them in UTF-8 or GBK.
#[test]
#[ignore = "needs an FTP server and an account on it; run by hand"]
fn works_against_a_real_ftp_server() {
    let (cache, _cache) = temp_dir("ftp-live");
    let hub = remotes(&cache);
    let base =
        RemoteUrl::from_path(Path::new(&std::env::var_os("ARKE_TEST_FTP").unwrap())).unwrap();
    assert_eq!(base.scheme, Scheme::Ftp);
    let password = std::env::var("ARKE_TEST_FTP_PASSWORD").ok();
    // A server that is not this computer is allowed first, as the dialog's button does.
    if matches!(hub.list(&base), Err(RemoteError::Insecure)) {
        hub.set_insecure_allowed(&base, true);
    }
    hub.sign_in(&base, password, false).unwrap();
    let dir = base.join(&format!("arke-test-{}", std::process::id()));
    hub.mkdir(&dir).unwrap();
    assert!(matches!(hub.mkdir(&dir), Err(RemoteError::Exists)));
    let upload = |name: &str, bytes: &[u8]| {
        let mut data = bytes;
        hub.upload_file(
            Path::new(name),
            &dir.join(name),
            &mut data,
            bytes.len() as u64,
            &NoProgress,
        )
        .unwrap();
    };
    upload("a b.txt", b"hello");
    assert_eq!(listed(&hub, &dir), [("a b.txt".to_owned(), 5)]);
    let file = dir.join("a b.txt");
    let stat = hub.stat(&file).unwrap();
    assert_eq!((stat.kind, stat.size), (EntryKind::File, 5));
    assert!(stat.modified.is_some(), "the server's time of the file");
    assert_eq!(hub.read_head(&file, 2).unwrap(), b"he");
    let local = hub.fetch(&file, u64::MAX).unwrap();
    assert_eq!(std::fs::read(local).unwrap(), b"hello");
    // Over a file that is there; nothing of the upload's own is left beside it.
    upload("a b.txt", b"hello world");
    assert_eq!(listed(&hub, &dir), [("a b.txt".to_owned(), 11)]);
    // Renaming over a name is refused, to a free name works.
    upload("taken.txt", b"t");
    assert!(matches!(
        hub.rename(&file, &dir.join("taken.txt")),
        Err(RemoteError::Exists)
    ));
    hub.rename(&file, &dir.join("renamed.txt")).unwrap();
    assert!(matches!(hub.stat(&file), Err(RemoteError::NotFound)));
    assert_eq!(hub.stat(&dir.join("renamed.txt")).unwrap().size, 11);
    hub.mkdir(&dir.join("sub")).unwrap();
    hub.rename(&dir.join("taken.txt"), &dir.join("sub/moved.txt"))
        .unwrap();
    // Names with Chinese characters, written and read back.
    upload("報告 2024.txt", b"unicode");
    upload("报告.txt", b"gbk");
    let names: Vec<String> = listed(&hub, &dir).into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"報告 2024.txt".to_owned()), "{names:?}");
    assert!(names.contains(&"报告.txt".to_owned()), "{names:?}");
    assert_eq!(hub.stat(&dir.join("报告.txt")).unwrap().size, 3);
    // All of it goes, folders with what is in them.
    hub.delete(&dir, &NoProgress).unwrap();
    assert!(matches!(hub.stat(&dir), Err(RemoteError::NotFound)));
}
