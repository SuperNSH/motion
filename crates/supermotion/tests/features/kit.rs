use std::path::PathBuf;

use supermotion::{StillJob, render_still};

fn still(props: Option<serde_json::Value>) -> Result<Vec<u8>, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("kit.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/kit.tsx");
    let mut job = StillJob::new(entry, &out);
    job.props = props;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Ok(pixels)
}

#[test]
fn the_first_frame_already_has_the_answer() {
    let tone = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/showcase/assets/tone.wav");
    let pixels = still(Some(serde_json::json!({ "src": tone }))).expect("renders");
    let lit = pixels[..320 * 4].chunks(4).filter(|pixel| pixel[0] > 128).count();
    assert!(lit > 0, "the bar's width comes from the sound's length");
}

#[test]
fn a_question_that_fails_fails_the_render() {
    let error = still(Some(serde_json::json!({ "src": "missing.wav" }))).expect_err("there is no such file");
    assert!(error.to_string().contains("missing.wav"), "{error}");
}

#[test]
fn read_gzip_text_loads_compressed_asset_in_composition() {
    use std::io::Write;

    let dir = tempfile::tempdir().expect("a temp dir");
    std::fs::write(dir.path().join("nsh.json"), "{}").expect("nsh.json");
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(br##"{"color":"#10e050"}"##).expect("write");
    let gz = enc.finish().expect("finish");
    std::fs::write(dir.path().join("palette.json.gz"), gz).expect("write gz");

    let entry = dir.path().join("video.tsx");
    std::fs::write(
        &entry,
        r##"import { mount, View, signal } from "nsh";
import { Composition, continueRender, delayRender, readGzipText, useGzipText } from "supermotion";

function Comp() {
  const fromHook = useGzipText("palette.json.gz");
  const fromAsync = signal<string | null>(null);
  const handle = delayRender("gzip");
  readGzipText("palette.json.gz").then((text) => {
    fromAsync.set(text);
    continueRender(handle);
  });
  const color = () => {
    const a = fromHook();
    const b = fromAsync();
    if (!a || !b || a !== b) return "#000000";
    return JSON.parse(a).color as string;
  };
  return <View style={{ width: 64, height: 64, backgroundColor: color() }} />;
}

mount(() => <Composition id="gz" width={64} height={64} fps={30} durationInFrames={1} component={Comp} />);
"##,
    )
    .expect("write entry");

    let out = dir.path().join("out.png");
    render_still(&StillJob::new(&entry, &out)).expect("renders gzip composition");
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(out).expect("open png")));
    let mut reader = decoder.read_info().expect("info");
    let mut pixels = vec![0u8; reader.output_buffer_size().expect("size")];
    reader.next_frame(&mut pixels).expect("frame");
    assert!(pixels[0] < 30 && pixels[1] > 200 && pixels[2] < 100, "got {:?}", &pixels[..4]);
}
