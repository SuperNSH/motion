use std::sync::{Arc, OnceLock};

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

pub(crate) struct Kit {
    pub(crate) assets: Arc<AssetResolver>,
    pub(crate) three: Arc<crate::three::ThreeScenes>,
    pub(crate) fonts: OnceLock<Arc<FontRegistry>>,
}

impl Kit {
    pub(crate) fn register(host: &HostChannel, assets: Arc<AssetResolver>) -> Arc<Self> {
        let three = Arc::new(crate::three::ThreeScenes::new(assets.clone()));
        let kit = Arc::new(Self { assets, fonts: OnceLock::new(), three });
        let state = kit.clone();
        host.handle(KIT_CALL, move |mut call| {
            let data = call.take_data();
            let name = data.get("fn").and_then(Value::as_str).unwrap_or_default();
            let answer = state.run(name, data.get("args").unwrap_or(&Value::Null));
            call.reply(answer);
        });
        kit
    }

    fn run(&self, name: &str, args: &Value) -> Result<Value, String> {
        [text::run, audio::run, code::run, media::run, fonts::run, lottie::run, tex::run, three::run]
            .iter()
            .find_map(|module| module(name, args, self))
            .unwrap_or_else(|| Err(format!("nsh-motion has no `{name}`")))
    }
}
