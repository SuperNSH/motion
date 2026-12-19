//! `install.sh` against a stand-in for a release on 127.0.0.1: GitHub's `/releases/latest` redirect, and the archive
//! and its `.sha256` under the tag's download path. `uname` is a fake on PATH, so every machine gets the Linux x86_64
//! archive. Unix only: the installer is a shell script.

#![cfg(unix)]

use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
};

const VERSION: &str = "0.1.0";
const ARCHIVE: &str = "supermotion-0.1.0-x86_64-unknown-linux-gnu.tar.gz";
const CARGO_INSTALL: &str = "cargo install --locked --git https://github.com/SuperNSH/supermotion supermotion";
const NO_RELEASE: &str = "no release has been published yet";

enum Reply {
    Body(Vec<u8>),
    Redirect(String),
}

/// Serves `routes` by their exact request path until the test process ends; any other path is a 404. Returns the base URL.
fn serve(routes: Vec<(String, Reply)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
    let base = format!("http://{}", listener.local_addr().expect("the port's address"));
    let server_base = base.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().expect("a copy of the connection"));
            let mut request = String::new();
            if reader.read_line(&mut request).is_err() {
                continue;
            }
            loop {
                let mut header = String::new();
                match reader.read_line(&mut header) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if header.trim().is_empty() => break,
                    Ok(_) => {}
                }
            }
            let path = request.split_whitespace().nth(1).unwrap_or_default();
            let (status, location, body) = match routes.iter().find(|(route, _)| route.as_str() == path) {
                Some((_, Reply::Body(body))) => ("200 OK", String::new(), body.clone()),
                Some((_, Reply::Redirect(to))) => ("302 Found", format!("Location: {server_base}{to}\r\n"), Vec::new()),
                None => ("404 Not Found", String::new(), Vec::new()),
            };
            let head =
                format!("HTTP/1.1 {status}\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    base
}

/// The routes of a release: `latest` answers `/releases/latest` when given, and the archive and its checksum file are
/// served under the download path of `VERSION`.
fn release_routes(latest: Option<Reply>, archive: Vec<u8>, checksum_file: String) -> Vec<(String, Reply)> {
    let download = format!("/releases/download/v{VERSION}/{ARCHIVE}");
    let mut routes = Vec::new();
    if let Some(latest) = latest {
        routes.push(("/releases/latest".to_owned(), latest));
    }
    routes.push((download.clone(), Reply::Body(archive)));
    routes.push((format!("{download}.sha256"), Reply::Body(checksum_file.into_bytes())));
    routes
}

/// A published release: the latest redirect names `VERSION`'s tag, and the checksum file names the archive.
fn published(archive: Vec<u8>, checksum: &str) -> Vec<(String, Reply)> {
    release_routes(
        Some(Reply::Redirect(format!("/releases/tag/v{VERSION}"))),
        archive,
        format!("{checksum}  {ARCHIVE}\n"),
    )
}

fn installer() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh")
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-install-{name}-")).tempdir().expect("a temp dir")
}

/// A PATH directory with a `uname` that reports Linux and `machine`.
fn fake_uname(dir: &Path, machine: &str) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let uname = bin.join("uname");
    std::fs::write(&uname, format!("#!/bin/sh\ncase \"$1\" in\n  -s) echo Linux ;;\n  -m) echo {machine} ;;\nesac\n"))
        .unwrap();
    std::fs::set_permissions(&uname, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn sha256(path: &Path) -> String {
    let output = Command::new("sha256sum")
        .arg(path)
        .output()
        .or_else(|_| Command::new("shasum").args(["-a", "256"]).arg(path).output())
        .expect("sha256sum or shasum runs");
    String::from_utf8(output.stdout).unwrap().split_whitespace().next().unwrap().to_owned()
}

/// The release archive, holding only a `supermotion` script, and the checksum of its bytes.
fn release(dir: &Path) -> (Vec<u8>, String) {
    let stage = dir.join("stage");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(stage.join("supermotion"), "#!/bin/sh\necho fake supermotion\n").unwrap();
    let archive = dir.join(ARCHIVE);
    let status = Command::new("tar")
        .env("COPYFILE_DISABLE", "1")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&stage)
        .arg("supermotion")
        .status()
        .expect("tar runs");
    assert!(status.success(), "tar failed");
    (std::fs::read(&archive).unwrap(), sha256(&archive))
}

fn installed(home: &Path) -> PathBuf {
    home.join(".local").join("bin").join("supermotion")
}

fn run_installer(home: &Path, bin: &Path, base: &str, version: Option<&str>) -> Output {
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let mut command = Command::new("sh");
    command
        .arg(installer())
        .env("PATH", path)
        .env("HOME", home)
        .env("SUPERMOTION_BASE_URL", base)
        .env("NO_PROXY", "127.0.0.1")
        .env("no_proxy", "127.0.0.1")
        .env_remove("SUPERMOTION_VERSION")
        .env_remove("SUPERMOTION_INSTALL_DIR");
    if let Some(version) = version {
        command.env("SUPERMOTION_VERSION", version);
    }
    command.output().expect("sh runs install.sh")
}

fn text(output: &Output) -> String {
    format!("stdout:\n{}stderr:\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn combined(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

#[test]
fn the_latest_release_is_installed_into_the_home_bin_and_runs() {
    let dir = scratch("latest");
    let (archive, checksum) = release(dir.path());
    let base = serve(published(archive, &checksum));
    let bin = fake_uname(dir.path(), "x86_64");
    let output = run_installer(dir.path(), &bin, &base, None);
    assert!(output.status.success(), "{}", text(&output));
    let program = installed(dir.path());
    assert_ne!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o111, 0, "{}", text(&output));
    let ran = Command::new(&program).output().expect("the installed program runs");
    assert!(ran.status.success(), "{}", text(&ran));
    assert!(String::from_utf8_lossy(&ran.stdout).contains("fake supermotion"), "{}", text(&ran));
}

#[test]
fn a_download_that_fails_its_checksum_installs_nothing() {
    let dir = scratch("checksum");
    let (archive, _) = release(dir.path());
    let base = serve(published(archive, &"0".repeat(64)));
    let bin = fake_uname(dir.path(), "x86_64");
    let output = run_installer(dir.path(), &bin, &base, None);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("does not match"), "{}", text(&output));
    assert!(!installed(dir.path()).exists(), "{}", text(&output));
}

#[test]
fn an_empty_checksum_file_installs_nothing() {
    let dir = scratch("empty-checksum");
    let (archive, _) = release(dir.path());
    let routes = release_routes(Some(Reply::Redirect(format!("/releases/tag/v{VERSION}"))), archive, String::new());
    let base = serve(routes);
    let bin = fake_uname(dir.path(), "x86_64");
    let output = run_installer(dir.path(), &bin, &base, None);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("64-character SHA-256"), "{}", text(&output));
    assert!(!installed(dir.path()).exists(), "{}", text(&output));
}

#[test]
fn a_version_without_a_release_fails_and_names_the_version() {
    let dir = scratch("missing");
    let (archive, checksum) = release(dir.path());
    let base = serve(published(archive, &checksum));
    let bin = fake_uname(dir.path(), "x86_64");
    let output = run_installer(dir.path(), &bin, &base, Some("9.9.9"));
    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("9.9.9"), "{}", text(&output));
    assert!(!installed(dir.path()).exists(), "{}", text(&output));
}

#[test]
fn a_version_that_is_not_a_release_version_is_refused_before_any_request() {
    let dir = scratch("traversal");
    let bin = fake_uname(dir.path(), "x86_64");
    let output = run_installer(dir.path(), &bin, "http://127.0.0.1:1", Some("../x"));
    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("is not a release version"), "{}", text(&output));
    assert!(!installed(dir.path()).exists(), "{}", text(&output));
}

#[test]
fn a_latest_redirect_to_releases_means_no_release_is_published_yet() {
    let dir = scratch("no-release");
    let (archive, checksum) = release(dir.path());
    let routes = release_routes(Some(Reply::Redirect("/releases".to_owned())), archive, checksum);
    let base = serve(routes);
    let bin = fake_uname(dir.path(), "x86_64");
    let output = run_installer(dir.path(), &bin, &base, None);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(combined(&output).contains(NO_RELEASE), "{}", text(&output));
    assert!(combined(&output).contains(CARGO_INSTALL), "{}", text(&output));
    assert!(!installed(dir.path()).exists(), "{}", text(&output));
}

#[test]
fn a_missing_latest_release_is_no_release_and_not_a_connection_problem() {
    let dir = scratch("latest-404");
    let (archive, checksum) = release(dir.path());
    let base = serve(release_routes(None, archive, checksum));
    let bin = fake_uname(dir.path(), "x86_64");
    let output = run_installer(dir.path(), &bin, &base, None);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(combined(&output).contains(NO_RELEASE), "{}", text(&output));
    assert!(!combined(&output).contains("could not reach"), "{}", text(&output));
    assert!(!installed(dir.path()).exists(), "{}", text(&output));
}

#[test]
fn an_unsupported_processor_is_pointed_at_cargo_install() {
    let dir = scratch("processor");
    let (archive, checksum) = release(dir.path());
    let base = serve(published(archive, &checksum));
    let bin = fake_uname(dir.path(), "riscv64");
    let output = run_installer(dir.path(), &bin, &base, None);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(combined(&output).contains(CARGO_INSTALL), "{}", text(&output));
    assert!(!installed(dir.path()).exists(), "{}", text(&output));
}
