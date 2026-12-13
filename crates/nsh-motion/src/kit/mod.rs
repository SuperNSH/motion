use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use nsh_engine::HostChannel;
use nsh_render::FontRegistry;
use serde_json::Value;

use crate::assets::AssetResolver;

pub(crate) mod audio;
mod code;
mod fonts;
mod lottie;
mod media;
mod tex;
mod text;
mod three;

const KIT_CALL: &str = "nsh-motion:kit";

const SHARED_CALLS: &[&str] = &["audio-data", "audio-waveform", "audio-beats", "audio-silences", "code-tokenize"];

type Answer = Result<Value, String>;

#[derive(Clone, Default)]
pub(crate) struct KitAnswers(Arc<Mutex<HashMap<String, Answer>>>);

impl KitAnswers {
    fn get_or_run(&self, key: String, run: impl FnOnce() -> Answer) -> Answer {
        if let Some(hit) = lock(&self.0).get(&key) {
            return hit.clone();
        }
        let answer = run();
        lock(&self.0).insert(key, answer.clone());
        answer
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
pub(crate) struct Kit {
    pub(crate) assets: Arc<AssetResolver>,
    pub(crate) three: Arc<crate::three::ThreeScenes>,
    pub(crate) fonts: OnceLock<Arc<FontRegistry>>,
    pub(crate) answers: Mutex<KitAnswers>,
}

impl Kit {
    pub(crate) fn register(host: &HostChannel, assets: Arc<AssetResolver>) -> Arc<Self> {
        let three = Arc::new(crate::three::ThreeScenes::new(assets.clone()));
        let kit = Arc::new(Self { assets, fonts: OnceLock::new(), three, answers: Mutex::default() });
        let state = kit.clone();
        host.handle(KIT_CALL, move |mut call| {
            let data = call.take_data();
            let name = data.get("fn").and_then(Value::as_str).unwrap_or_default();
            let answer = state.answer(name, data.get("args").unwrap_or(&Value::Null));
            call.reply(answer);
        });
        kit
    }

    pub(crate) fn share_answers(&self, answers: KitAnswers) {
        *lock(&self.answers) = answers;
    }

    fn answer(&self, name: &str, args: &Value) -> Answer {
        if !SHARED_CALLS.contains(&name) {
            return self.run(name, args);
        }
        let answers = lock(&self.answers).clone();
        answers.get_or_run(format!("{name}\n{args}"), || self.run(name, args))
    }

    fn run(&self, name: &str, args: &Value) -> Result<Value, String> {
        [text::run, audio::run, code::run, media::run, fonts::run, lottie::run, tex::run, three::run]
            .iter()
            .find_map(|module| module(name, args, self))
            .unwrap_or_else(|| Err(format!("nsh-motion has no `{name}`")))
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
        Kit { assets, three, fonts: OnceLock::new(), answers: Mutex::default() }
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
}
