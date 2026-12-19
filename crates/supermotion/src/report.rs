use std::{io::Write, path::Path};

use nsh_media::ProbeInfo;
use serde_json::{Map, Value, json};

use crate::{
    AudioSummary, CompositionMeta, FramesSummary, Progress, RenderSummary, StillSummary,
    batch::{Outcome, Status, Summary},
    doctor::Check,
};

pub(crate) fn emit(value: &Value) {
    let _ = writeln!(std::io::stdout(), "{value}");
}

pub(crate) fn progress(progress: &Progress) -> Value {
    json!({
        "type": "progress",
        "done": progress.done(),
        "total": progress.total,
        "painted": progress.painted,
        "held": progress.deduped,
    })
}

pub(crate) fn left_out(left_out: &[(String, u64)]) -> Value {
    Value::Array(left_out.iter().map(|(kind, count)| json!({ "kind": kind, "count": count })).collect())
}

pub(crate) fn render(summary: &RenderSummary) -> Value {
    json!({
        "type": "result",
        "command": "render",
        "output": summary.output.display().to_string(),
        "frames": summary.frames,
        "painted": summary.painted,
        "held": summary.deduped,
        "seconds": summary.elapsed.as_secs_f64(),
        "fps": summary.fps,
        "leftOut": left_out(&summary.left_out),
        "audioLeftOut": summary.audio_left_out,
    })
}

pub(crate) fn audio(summary: &AudioSummary) -> Value {
    json!({
        "type": "result",
        "command": "render",
        "output": summary.output.display().to_string(),
        "frames": summary.frames,
        "audioSeconds": summary.duration_s,
        "seconds": summary.elapsed.as_secs_f64(),
    })
}

pub(crate) fn still(summary: &StillSummary) -> Value {
    json!({
        "type": "result",
        "command": "still",
        "output": summary.path.display().to_string(),
        "frame": summary.frame,
        "width": summary.width,
        "height": summary.height,
        "seconds": summary.elapsed.as_secs_f64(),
    })
}

pub(crate) fn frames(summary: &FramesSummary) -> Value {
    json!({
        "type": "result",
        "command": "frames",
        "dir": summary.dir.display().to_string(),
        "frames": summary.frames,
        "seconds": summary.elapsed.as_secs_f64(),
    })
}

pub(crate) fn compositions(entry: &Path, list: &[CompositionMeta]) -> Value {
    json!({
        "type": "result",
        "command": "compositions",
        "entry": entry.display().to_string(),
        "compositions": list.iter().map(composition).collect::<Vec<Value>>(),
    })
}

pub(crate) fn composition(meta: &CompositionMeta) -> Value {
    json!({
        "id": meta.id,
        "width": meta.width,
        "height": meta.height,
        "fps": meta.fps,
        "durationInFrames": meta.duration_in_frames,
        "seconds": f64::from(meta.duration_in_frames) / meta.fps,
        "schema": meta.schema,
    })
}

pub(crate) fn inspect(video: &Path, info: &ProbeInfo) -> Value {
    json!({
        "type": "result",
        "command": "inspect",
        "video": video.display().to_string(),
        "codec": info.codec,
        "width": info.width,
        "height": info.height,
        "pixFmt": info.pix_fmt,
        "fps": info.fps.as_f64(),
        "frames": info.frames,
        "seconds": info.duration,
        "hasAudio": info.has_audio,
        "colorSpace": info.color_space,
        "colorPrimaries": info.color_primaries,
        "colorTransfer": info.color_transfer,
        "colorRange": info.color_range,
    })
}

pub(crate) fn outcome(outcome: &Outcome) -> Value {
    let mut fields = Map::new();
    fields.insert("type".into(), json!("row"));
    fields.insert("index".into(), json!(outcome.index));
    fields.insert("total".into(), json!(outcome.total));
    fields.insert("id".into(), json!(outcome.id));
    fields.insert("output".into(), json!(outcome.output.display().to_string()));
    let status = match &outcome.status {
        Status::Rendered { frames, seconds } => {
            json!({ "status": "rendered", "frames": frames, "seconds": seconds })
        }
        Status::Skipped => json!({ "status": "skipped" }),
        Status::Failed { code, message } => {
            json!({ "status": "failed", "error": { "code": code, "message": message } })
        }
    };
    if let Value::Object(extra) = status {
        fields.extend(extra);
    }
    Value::Object(fields)
}

pub(crate) fn batch(summary: &Summary) -> Value {
    json!({
        "type": "result",
        "command": "batch",
        "rows": summary.rows,
        "rendered": summary.rendered,
        "skipped": summary.skipped,
        "failed": summary.failed,
        "notRun": summary.not_run,
        "seconds": summary.elapsed.as_secs_f64(),
    })
}

pub(crate) fn schema_summary(schema: &Value) -> String {
    let Some(fields) = schema.get("fields").and_then(Value::as_object) else {
        return String::new();
    };
    fields
        .iter()
        .map(|(name, field)| {
            let kind = field.get("type").and_then(Value::as_str).unwrap_or("value");
            let required = field.get("required").and_then(Value::as_bool).unwrap_or(false);
            if required { format!("{name}: {kind}") } else { format!("{name}?: {kind}") }
        })
        .collect::<Vec<String>>()
        .join(", ")
}

pub(crate) fn check(check: &Check) -> Value {
    json!({ "type": "check", "name": check.name, "status": check.status.as_str(), "detail": check.detail })
}
