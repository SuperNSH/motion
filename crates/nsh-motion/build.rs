use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let package = webgpu_package(&manifest.join("Cargo.toml"));
    let mut files = Vec::new();
    collect(&package.join("tsx"), &mut files);
    files.push(package.join("nsh.json"));
    files.sort();
    let entries: String = files
        .iter()
        .map(|path| {
            let relative =
                path.strip_prefix(&package).expect("a file of the package").to_string_lossy().replace('\\', "/");
            format!("    ({relative:?}, include_str!({:?})),\n", path.to_string_lossy())
        })
        .collect();
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("webgpu_tsx.rs");
    fs::write(out, format!("pub(crate) const WEBGPU_TSX: &[(&str, &str)] = &[\n{entries}];\n"))
        .expect("writing the nsh-webgpu module list");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", package.join("tsx").display());
    studio_page(&manifest.join("src"));
}

// why: the page is one HTML document, so the studio's CSS and JS are inlined at build time in name order.
fn studio_page(src: &Path) {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("studio_page.rs");
    let page = src.join("exact.html");
    let mut html = fs::read_to_string(&page).unwrap_or_else(|error| panic!("reading {}: {error}", page.display()));
    for (marker, extension) in [("<!-- studio:css -->", "css"), ("<!-- studio:js -->", "js")] {
        let directory = src.join("studio");
        let mut files: Vec<PathBuf> = fs::read_dir(&directory)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|ext| ext == extension))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        let mut parts = Vec::with_capacity(files.len());
        for file in &files {
            println!("cargo:rerun-if-changed={}", file.display());
            parts.push(fs::read_to_string(file).unwrap_or_else(|error| panic!("reading {}: {error}", file.display())));
        }
        println!("cargo:rerun-if-changed={}", directory.display());
        html = html.replace(marker, &parts.join("\n"));
    }
    fs::write(out, format!("pub(crate) const PAGE: &str = {:?};\n", html)).expect("writing the studio page");
    println!("cargo:rerun-if-changed={}", page.display());
}

fn webgpu_package(manifest: &Path) -> PathBuf {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let target = env::var("TARGET").expect("cargo sets TARGET");
    // why: without --filter-platform, cargo metadata --offline tries to fetch crates for other OS targets.
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--offline", "--filter-platform", &target, "--manifest-path"])
        .arg(manifest)
        .output()
        .expect("running cargo metadata");
    assert!(output.status.success(), "cargo metadata failed: {}", String::from_utf8_lossy(&output.stderr));
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).expect("cargo metadata prints JSON");
    let path = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|package| package["name"] == "nsh-webgpu")
        .and_then(|package| package["manifest_path"].as_str())
        .expect("nsh-webgpu is a dependency");
    Path::new(path).parent().expect("a manifest has a directory").to_path_buf()
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("reading {}: {error}", dir.display())) {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "ts" || extension == "tsx") {
            files.push(path);
        }
    }
}
