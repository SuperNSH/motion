use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use supermotion::{
    StillJob,
    remote::{self, RemoteAccess},
    render::Cancel,
    render_still,
};

static POLICY: Mutex<()> = Mutex::new(());

fn policy(network: bool, private_network: bool, cache: &Path) -> MutexGuard<'static, ()> {
    policy_with(RemoteAccess::new(network, private_network).with_cache(cache))
}

fn policy_with(access: RemoteAccess) -> MutexGuard<'static, ()> {
    let guard = POLICY.lock().unwrap_or_else(PoisonError::into_inner);
    remote::install(access);
    guard
}

fn fixture(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)
}

type Reply = (u16, Vec<(String, String)>, Vec<u8>);

struct Server {
    base: String,
    hits: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<String>>>,
}

fn serve(reply: impl Fn(&str, usize) -> Reply + Send + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
    let base = format!("http://{}", listener.local_addr().expect("an address"));
    let hits = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let counter = hits.clone();
    let seen = requests.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                continue;
            };
            let Ok(clone) = stream.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(clone);
            let mut head = String::new();
            if reader.read_line(&mut head).is_err() {
                continue;
            }
            loop {
                let mut header = String::new();
                match reader.read_line(&mut header) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if header == "\r\n" || header == "\n" => break,
                    Ok(_) => head.push_str(&header),
                }
            }
            let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
            seen.lock().unwrap_or_else(PoisonError::into_inner).push(head);
            let index = counter.fetch_add(1, Ordering::SeqCst);
            let (status, headers, body) = reply(&path, index);
            let mut response = format!("HTTP/1.1 {status} Reply\r\nConnection: close\r\n");
            if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-length")) {
                response.push_str(&format!("Content-Length: {}\r\n", body.len()));
            }
            for (name, value) in headers {
                response.push_str(&format!("{name}: {value}\r\n"));
            }
            response.push_str("\r\n");
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    Server { base, hits, requests }
}

fn png_server() -> Server {
    let image = std::fs::read(fixture("../../examples/features/assets/orb.png")).expect("the orb image");
    serve(move |path, _| match path {
        "/orb.png" => (200, vec![("Content-Type".into(), "image/png".into())], image.clone()),
        "/start" => (302, vec![("Location".into(), "/orb.png".into())], Vec::new()),
        _ => (404, Vec::new(), b"not here".to_vec()),
    })
}

fn still_pixels(entry: &str, props: serde_json::Value) -> Result<Vec<u8>, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("still.png");
    let mut job = StillJob::new(fixture(entry), &out);
    job.props = Some(props);
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Ok(pixels)
}

fn lit(pixels: &[u8]) -> usize {
    pixels.chunks(4).filter(|pixel| pixel[0].max(pixel[1]).max(pixel[2]) > 16).count()
}

#[test]
fn a_remote_source_without_the_flag_is_refused_before_anything_is_sent() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(false, false, cache.path());
    let server = png_server();
    let url = format!("{}/orb.png", server.base);
    let error = remote::fetch(&url).expect_err("no network");
    assert!(error.to_string().contains(&format!("remote media needs --allow-network: {url}")), "{error}");
    assert_eq!(server.hits.load(Ordering::SeqCst), 0);
}

#[test]
fn a_remote_file_downloads_once_and_later_reads_come_from_the_cache() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let server = png_server();
    let url = format!("{}/orb.png", server.base);
    let first = remote::fetch(&url).expect("downloads");
    let second = remote::fetch(&url).expect("the cache answers");
    assert_eq!(first, second);
    assert!(first.starts_with(cache.path().join("media")), "{}", first.display());
    assert_eq!(first.extension().and_then(|ext| ext.to_str()), Some("png"));
    assert_eq!(
        std::fs::read(&first).expect("the file"),
        std::fs::read(fixture("../../examples/features/assets/orb.png")).expect("the orb")
    );
    assert_eq!(server.hits.load(Ordering::SeqCst), 1, "one request for two reads");
}

#[test]
fn concurrent_requests_for_one_url_share_one_download() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let server = png_server();
    let url = format!("{}/orb.png", server.base);
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let url = url.clone();
            thread::spawn(move || remote::fetch(&url))
        })
        .collect();
    for worker in workers {
        worker.join().expect("a worker").expect("the file");
    }
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn a_missing_remote_file_fails_with_its_status() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let server = png_server();
    let url = format!("{}/missing.png", server.base);
    let error = remote::fetch(&url).expect_err("404").to_string();
    assert!(error.contains("HTTP 404") && error.contains("missing.png"), "{error}");
}

#[test]
fn a_server_error_is_retried_and_a_later_success_is_used() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let image = std::fs::read(fixture("../../examples/features/assets/orb.png")).expect("the orb image");
    let server = serve(move |_, index| {
        if index == 0 {
            (503, Vec::new(), Vec::new())
        } else {
            (200, vec![("Content-Type".into(), "image/png".into())], image.clone())
        }
    });
    let url = format!("{}/orb.png", server.base);
    remote::fetch(&url).expect("the retry succeeds");
    assert_eq!(server.hits.load(Ordering::SeqCst), 2);
}

#[test]
fn a_redirect_is_followed_to_its_file() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let server = png_server();
    let path = remote::fetch(&format!("{}/start", server.base)).expect("follows the redirect");
    assert_eq!(server.hits.load(Ordering::SeqCst), 2);
    assert_eq!(
        std::fs::read(path).expect("the file"),
        std::fs::read(fixture("../../examples/features/assets/orb.png")).expect("the orb")
    );
}

#[test]
fn a_relative_cache_folder_gives_an_absolute_file_path() {
    let name = format!(".supermotion-test-cache-{}", std::process::id());
    let _policy = policy(true, true, Path::new(&name));
    let server = png_server();
    let fetched = remote::fetch(&format!("{}/orb.png", server.base));
    let _ = std::fs::remove_dir_all(&name);
    let path = fetched.expect("downloads");
    assert!(path.is_absolute(), "{}", path.display());
}

#[test]
fn the_request_carries_only_the_supermotion_user_agent() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let server = png_server();
    remote::fetch(&format!("{}/orb.png", server.base)).expect("downloads");
    let requests = server.requests.lock().unwrap_or_else(PoisonError::into_inner);
    let head = requests[0].to_ascii_lowercase();
    assert!(head.contains(&format!("user-agent: supermotion/{}\r\n", env!("CARGO_PKG_VERSION"))), "{head}");
    assert!(!head.contains("referer:") && !head.contains("cookie:"), "{head}");
}

#[test]
fn a_private_address_is_refused_without_the_private_network_flag() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, false, cache.path());
    let server = png_server();
    let url = format!("{}/orb.png", server.base);
    let error = remote::fetch(&url).expect_err("loopback is private").to_string();
    assert!(error.contains("private"), "{error}");
    assert_eq!(server.hits.load(Ordering::SeqCst), 0);
}

#[test]
fn a_declared_size_over_the_limit_is_refused_before_the_body_is_read() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let server = serve(|_, _| (200, vec![("Content-Length".into(), "600000000".into())], b"short".to_vec()));
    let url = format!("{}/big.bin", server.base);
    let error = remote::fetch(&url).expect_err("too large").to_string();
    assert!(error.contains("larger than"), "{error}");
}

#[test]
fn a_cancelled_download_stores_nothing() {
    let cache = tempfile::tempdir().expect("a cache");
    let cancel = Cancel::new();
    cancel.cancel();
    let _policy = policy_with(RemoteAccess::new(true, true).with_cache(cache.path()).with_cancel(cancel));
    let server = png_server();
    let error = remote::fetch(&format!("{}/orb.png", server.base)).expect_err("cancelled").to_string();
    assert!(error.contains("cancelled"), "{error}");
    assert_eq!(remote::cache_info(cache.path()).expect("reads").files, 0);
}

#[test]
fn the_cache_reports_and_clears_what_was_downloaded() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let server = png_server();
    let url = format!("{}/orb.png", server.base);
    remote::fetch(&url).expect("downloads");
    let info = remote::cache_info(cache.path()).expect("reads");
    assert_eq!(info.files, 1);
    assert!(info.bytes > 0);
    assert_eq!(remote::clear_cache(cache.path()).expect("clears"), 1);
    assert_eq!(remote::cache_info(cache.path()).expect("reads").files, 0);
}

#[test]
fn a_remote_image_renders_from_its_download() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let server = png_server();
    let pixels = still_pixels(
        "tests/fixtures/remote/image.tsx",
        serde_json::json!({ "src": format!("{}/orb.png", server.base) }),
    )
    .expect("renders");
    assert!(lit(&pixels) > 1000, "the image is drawn");
}

#[test]
fn a_remote_image_without_the_flag_fails_the_render_naming_the_url() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(false, false, cache.path());
    let server = png_server();
    let url = format!("{}/orb.png", server.base);
    let error = still_pixels("tests/fixtures/remote/image.tsx", serde_json::json!({ "src": url.clone() }))
        .expect_err("refused");
    assert!(error.to_string().contains(&format!("remote media needs --allow-network: {url}")), "{error}");
    assert_eq!(server.hits.load(Ordering::SeqCst), 0);
}

#[test]
fn a_remote_video_is_probed_through_its_download_like_a_local_one() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(true, true, cache.path());
    let tone = std::fs::read(fixture("../../examples/showcase/assets/tone.wav")).expect("the tone");
    let server = serve(move |path, _| match path {
        "/tone.wav" => (200, vec![("Content-Type".into(), "audio/wav".into())], tone.clone()),
        _ => (404, Vec::new(), Vec::new()),
    });
    let local = fixture("../../examples/showcase/assets/tone.wav");
    let from_file =
        still_pixels("tests/fixtures/render/kit.tsx", serde_json::json!({ "src": local.to_string_lossy() }))
            .expect("renders");
    let from_url = still_pixels(
        "tests/fixtures/render/kit.tsx",
        serde_json::json!({ "src": format!("{}/tone.wav", server.base) }),
    )
    .expect("renders");
    assert_eq!(lit(&from_file), lit(&from_url));
    assert!(lit(&from_url) > 0);
}

#[test]
fn a_font_from_the_apps_fonts_directory_changes_the_pixels() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(false, false, cache.path());
    let plain = still_pixels("tests/fixtures/remote/text.tsx", serde_json::json!({ "load": false })).expect("renders");
    let loaded = still_pixels("tests/fixtures/remote/text.tsx", serde_json::json!({ "load": true })).expect("renders");
    assert_ne!(plain, loaded, "the registered Custom face draws the text");
}

#[test]
fn a_font_file_draws_the_same_pixels_as_the_same_font_by_name() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(false, false, cache.path());
    let by_name = still_pixels("tests/fixtures/remote/text.tsx", serde_json::json!({ "load": true })).expect("renders");
    let by_file = still_pixels("tests/fixtures/remote/font-file.tsx", serde_json::json!({ "src": "fonts/Custom.ttf" }))
        .expect("renders");
    assert_eq!(by_name, by_file);
}

#[test]
fn a_font_that_is_nowhere_fails_the_render_naming_the_family_and_where_it_looked() {
    let cache = tempfile::tempdir().expect("a cache");
    let _policy = policy(false, false, cache.path());
    let error = still_pixels(
        "tests/fixtures/remote/text.tsx",
        serde_json::json!({ "load": true, "family": "NoSuchFamilyForSuperMotion" }),
    )
    .expect_err("no such font");
    let message = error.to_string();
    assert!(message.contains("NoSuchFamilyForSuperMotion"), "{message}");
    assert!(message.contains("looked in") && message.contains("fonts"), "{message}");
    assert!(message.contains("--allow-network"), "{message}");
}

#[test]
fn every_export_of_the_font_module_is_in_the_reference_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let page = std::fs::read_to_string(root.join("skills/supermotion/reference/review.md")).expect("the page");
    let source = std::fs::read_to_string(root.join("tsx/fonts.ts")).expect("the module");
    for line in source.lines() {
        let Some(rest) = line.strip_prefix("export ") else { continue };
        let Some(rest) = rest
            .strip_prefix("function ")
            .or_else(|| rest.strip_prefix("const "))
            .or_else(|| rest.strip_prefix("type "))
        else {
            continue;
        };
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        assert!(
            page.contains(&format!("`{name}`")),
            "tsx/fonts.ts exports `{name}`, which the reference page does not name"
        );
    }
}
