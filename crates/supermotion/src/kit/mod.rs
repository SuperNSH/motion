use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, MutexGuard, OnceLock, PoisonError,
    atomic::{AtomicBool, Ordering},
};

use nsh_engine::HostChannel;
use nsh_render::FontRegistry;
use serde_json::{Value, json};

use crate::assets::AssetResolver;

pub(crate) mod audio;
mod code;
mod fonts;
mod gzip;
mod lottie;
mod media;
mod tex;
mod text;
pub(crate) mod three;

const KIT_CALL: &str = "supermotion:kit";

const SHARED_CALLS: &[&str] = &[
    "audio-data",
    "audio-waveform",
    "audio-beats",
    "audio-silences",
    "code-tokenize",
    "tex-layout",
    "media-info",
    "lottie-load",
    "lottie-info",
    "read-gzip-text",
];

const FONT_SHARED_CALLS: &[&str] = &["measure-text", "text-units", "fit-text", "text-fit"];

type Answer = Result<Value, String>;

#[derive(Clone, Default)]
pub(crate) struct KitAnswers(Arc<Mutex<HashMap<String, Arc<OnceLock<Answer>>>>>);

impl KitAnswers {
    fn get_or_run(&self, key: String, run: impl FnOnce() -> Answer) -> Answer {
        let slot = lock(&self.0).entry(key).or_default().clone();
        slot.get_or_init(run).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
#[derive(Clone)]
pub(crate) struct SharedFonts {
    system_fonts: bool,
    registry: Arc<OnceLock<Arc<FontRegistry>>>,
}

impl SharedFonts {
    pub(crate) fn lazy(system_fonts: bool) -> Self {
        Self { system_fonts, registry: Arc::new(OnceLock::new()) }
    }

    pub(crate) fn from_registry(registry: Arc<FontRegistry>) -> Self {
        let system_fonts = registry.system_fonts();
        let cell = Arc::new(OnceLock::new());
        let _ = cell.set(registry);
        Self { system_fonts, registry: cell }
    }

    pub(crate) fn system_fonts(&self) -> bool {
        self.system_fonts
    }

    pub(crate) fn get(&self) -> &Arc<FontRegistry> {
        self.registry.get_or_init(|| Arc::new(FontRegistry::new(self.system_fonts)))
    }
}

pub(crate) struct Kit {
    pub(crate) assets: Arc<AssetResolver>,
    pub(crate) three: Arc<crate::three::ThreeScenes>,
    pub(crate) sksl: Arc<crate::sksl::SkslShaders>,
    pub(crate) lottie: Arc<crate::lottie::LottieSlots>,
    pub(crate) fonts: OnceLock<SharedFonts>,
    pub(crate) answers: Mutex<KitAnswers>,
    audio_pass: AtomicBool,
}

impl Kit {
    pub(crate) fn register(host: &HostChannel, assets: Arc<AssetResolver>) -> Arc<Self> {
        let three = Arc::new(crate::three::ThreeScenes::new(assets.clone()));
        let sksl = Arc::new(crate::sksl::SkslShaders::new(assets.clone()));
        let lottie = Arc::new(crate::lottie::LottieSlots::new(assets.clone()));
        let kit = Arc::new(Self {
            assets,
            fonts: OnceLock::new(),
            three,
            sksl,
            lottie,
            answers: Mutex::default(),
            audio_pass: AtomicBool::new(false),
        });
        let state = kit.clone();
        host.handle(KIT_CALL, move |mut call| {
            let data = call.take_data();
            let name = data.get("fn").and_then(Value::as_str).unwrap_or_default();
            let answer = state.answer(name, data.get("args").unwrap_or(&Value::Null));
            call.reply(answer);
        });
        kit
    }

    pub(crate) fn set_audio_pass(&self, active: bool) {
        self.audio_pass.store(active, Ordering::Release);
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        assets: Arc<AssetResolver>,
        three: Arc<crate::three::ThreeScenes>,
        fonts: OnceLock<SharedFonts>,
    ) -> Self {
        let sksl = Arc::new(crate::sksl::SkslShaders::new(assets.clone()));
        let lottie = Arc::new(crate::lottie::LottieSlots::new(assets.clone()));
        Self { assets, three, sksl, lottie, fonts, answers: Mutex::default(), audio_pass: AtomicBool::new(false) }
    }

    pub(crate) fn is_audio_pass(&self) -> bool {
        self.audio_pass.load(Ordering::Acquire)
    }

    pub(crate) fn fonts(&self) -> Option<&Arc<FontRegistry>> {
        self.fonts.get().map(SharedFonts::get)
    }

    pub(crate) fn share_answers(&self, answers: KitAnswers) {
        *lock(&self.answers) = answers;
    }

    fn answer(&self, name: &str, args: &Value) -> Answer {
        if self.is_audio_pass() {
            match name {
                "three-scene" => return Ok(Value::String(String::new())),
                "three-text" => return Ok(json!({ "outline": "", "count": 0 })),
                "tex-layout" => return Ok(json!({ "width": 0.0, "height": 0.0, "depth": 0.0, "paths": [] })),
                "lottie-info" => return Ok(Value::Null),
                _ => {}
            }
        }
        if SHARED_CALLS.contains(&name) {
            let answers = lock(&self.answers).clone();
            return answers.get_or_run(format!("{name}\n{args}"), || self.run(name, args));
        }
        if FONT_SHARED_CALLS.contains(&name)
            && let Some(fonts) = self.fonts.get()
        {
            let version = fonts.get().version();
            let sys = u8::from(fonts.system_fonts());
            let answers = lock(&self.answers).clone();
            return answers.get_or_run(format!("{name}@{sys}:{version}\n{args}"), || self.run(name, args));
        }
        self.run(name, args)
    }

    fn run(&self, name: &str, args: &Value) -> Result<Value, String> {
        [text::run, audio::run, code::run, media::run, fonts::run, gzip::run, lottie::run, tex::run, three::run]
            .iter()
            .find_map(|module| module(name, args, self))
            .unwrap_or_else(|| Err(format!("supermotion has no `{name}`")))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{assets::AssetResolver, three::ThreeScenes};

    fn kit(root: &std::path::Path) -> Kit {
        let assets = Arc::new(AssetResolver::new(root, &[]).expect("resolver"));
        let three = Arc::new(ThreeScenes::new(assets.clone()));
        let sksl = Arc::new(crate::sksl::SkslShaders::new(assets.clone()));
        let lottie = Arc::new(crate::lottie::LottieSlots::new(assets.clone()));
        Kit {
            assets,
            three,
            sksl,
            lottie,
            fonts: OnceLock::new(),
            answers: Mutex::default(),
            audio_pass: AtomicBool::new(false),
        }
    }

    #[test]
    fn kits_sharing_answers_analyse_an_audio_file_once() {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(dir.path().join("nsh.json"), "{}").expect("an app file");
        let clip = dir.path().join("clicks.wav");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/audio_data/clicks-120.wav"), &clip)
            .expect("the clip is copied");
        let args = json!({ "src": "clicks.wav" });
        let answers = KitAnswers::default();
        let (first, second, alone) = (kit(dir.path()), kit(dir.path()), kit(dir.path()));
        first.share_answers(answers.clone());
        second.share_answers(answers);
        let analysed = first.answer("audio-beats", &args).expect("the first kit analyses the clip");
        std::fs::remove_file(&clip).expect("the clip is removed");
        assert_eq!(second.answer("audio-beats", &args), Ok(analysed), "the second kit reuses the answer");
        assert!(alone.answer("audio-beats", &args).is_err(), "a kit with its own answers reads the file again");
    }

    #[test]
    fn concurrent_kits_sharing_answers_run_shared_call_once() {
        use std::sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
        };

        let answers = KitAnswers::default();
        let barrier = Arc::new(Barrier::new(2));
        let calls = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let answers = answers.clone();
                let barrier = barrier.clone();
                let calls = calls.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    answers.get_or_run("shared-key".to_owned(), || {
                        calls.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        Ok(json!(42))
                    })
                })
            })
            .collect();
        for handle in handles {
            assert_eq!(handle.join().unwrap(), Ok(json!(42)));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1, "concurrent callers share one execution");
    }

    #[test]
    fn shared_kit_answers_cache_tex_layout_and_measure_text() {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(dir.path().join("nsh.json"), "{}").expect("an app file");
        let answers = KitAnswers::default();
        let (first, second) = (kit(dir.path()), kit(dir.path()));
        let fonts = Arc::new(FontRegistry::new(false));
        let _ = first.fonts.set(SharedFonts::from_registry(fonts.clone()));
        let _ = second.fonts.set(SharedFonts::from_registry(fonts));
        first.share_answers(answers.clone());
        second.share_answers(answers.clone());

        let tex_args = json!({ "source": "x^2 + y^2", "display": false });
        let tex_out = first.answer("tex-layout", &tex_args).expect("tex layout succeeds");
        assert_eq!(second.answer("tex-layout", &tex_args), Ok(tex_out));
        assert!(lock(&answers.0).keys().any(|k| k.starts_with("tex-layout\n")), "tex-layout is cached in KitAnswers");

        let text_args = json!({ "text": "Hello", "fontSize": 24 });
        let text_out = first.answer("measure-text", &text_args).expect("measure-text succeeds");
        assert_eq!(second.answer("measure-text", &text_args), Ok(text_out));
        assert!(
            lock(&answers.0).keys().any(|k| k.starts_with("measure-text@")),
            "measure-text is cached in KitAnswers keyed by font version"
        );
    }

    #[test]
    fn audio_pass_short_circuits_visual_kit_calls() {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(dir.path().join("nsh.json"), "{}").expect("an app file");
        let kit = kit(dir.path());
        kit.set_audio_pass(true);
        assert_eq!(kit.answer("three-scene", &json!({ "scene": "invalid" })), Ok(json!("")));
        assert_eq!(kit.answer("three-text", &json!({ "text": "Hi" })), Ok(json!({ "outline": "", "count": 0 })));
        assert_eq!(
            kit.answer("tex-layout", &json!({ "source": "x^2" })),
            Ok(json!({ "width": 0.0, "height": 0.0, "depth": 0.0, "paths": [] }))
        );
    }

    #[test]
    fn read_gzip_text_decompresses_caches_confines_and_bounds() {
        use std::io::Write;

        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(dir.path().join("nsh.json"), "{}").expect("an app file");
        let outside = tempfile::tempdir().expect("an outside dir");

        let gzip = |data: &[u8]| -> Vec<u8> {
            let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(data).expect("write");
            enc.finish().expect("finish")
        };

        let sample = dir.path().join("world.paths.gz");
        std::fs::write(&sample, gzip(b"M 0 0 L 10 10 Z")).expect("write gz");
        let outside_file = outside.path().join("secret.gz");
        std::fs::write(&outside_file, gzip(b"secret")).expect("write outside");
        let bad_file = dir.path().join("corrupt.gz");
        std::fs::write(&bad_file, b"not gzip at all").expect("write corrupt");
        let bomb_file = dir.path().join("bomb.gz");
        let huge = vec![b'a'; (32 << 20) + 64];
        std::fs::write(&bomb_file, gzip(&huge)).expect("write bomb");
        let non_utf8_file = dir.path().join("binary.gz");
        std::fs::write(&non_utf8_file, gzip(&[0xff, 0xfe, 0xfd])).expect("write binary");

        let answers = KitAnswers::default();
        let (first, second) = (kit(dir.path()), kit(dir.path()));
        first.share_answers(answers.clone());
        second.share_answers(answers);

        let args = json!({ "src": "world.paths.gz" });
        assert_eq!(first.answer("read-gzip-text", &args), Ok(json!("M 0 0 L 10 10 Z")));
        std::fs::remove_file(&sample).expect("remove after cache");
        assert_eq!(second.answer("read-gzip-text", &args), Ok(json!("M 0 0 L 10 10 Z")));

        let escape_rel =
            first.answer("read-gzip-text", &json!({ "src": "../escape.gz" })).expect_err("relative escape");
        assert!(escape_rel.contains("outside") || escape_rel.contains("escapes"), "{escape_rel}");

        let escape_abs = first
            .answer("read-gzip-text", &json!({ "src": outside_file.to_string_lossy() }))
            .expect_err("absolute escape");
        assert!(escape_abs.contains("outside") || escape_abs.contains("escapes"), "{escape_abs}");

        let corrupt_err = first.answer("read-gzip-text", &json!({ "src": "corrupt.gz" })).expect_err("corrupt");
        assert!(corrupt_err.contains("gzip"), "{corrupt_err}");

        let bomb_err = first.answer("read-gzip-text", &json!({ "src": "bomb.gz" })).expect_err("bomb");
        assert!(bomb_err.contains("limit"), "{bomb_err}");

        let utf8_err = first.answer("read-gzip-text", &json!({ "src": "binary.gz" })).expect_err("non-utf8");
        assert!(utf8_err.contains("UTF-8"), "{utf8_err}");
    }
}
