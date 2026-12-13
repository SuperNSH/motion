use std::f64::consts::PI;

use crate::AudioInput;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoopCurve {
    #[default]
    Extend,
    Repeat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Duck {
    pub depth_db: f64,
    pub attack_s: f64,
    pub hold_s: f64,
    pub release_s: f64,
    pub merge_gap_s: f64,
}

impl Default for Duck {
    fn default() -> Self {
        Self { depth_db: -12.0, attack_s: 0.2, hold_s: 0.3, release_s: 0.8, merge_gap_s: 0.8 }
    }
}

pub(crate) const MIN_RAMP_S: f64 = 1e-6;

pub(crate) struct Ducker {
    spans: Vec<(f64, f64)>,
    depth: f64,
    duck: Duck,
}

impl Ducker {
    pub(crate) fn new(spans: &[(f64, f64)], duck: Duck) -> Self {
        let mut sorted = spans.to_vec();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut merged: Vec<(f64, f64)> = Vec::with_capacity(sorted.len());
        for (start, end) in sorted {
            match merged.last_mut() {
                Some(last) if start - last.1 <= duck.merge_gap_s => last.1 = last.1.max(end),
                _ => merged.push((start, end)),
            }
        }
        Self { spans: merged, depth: 10f64.powf(duck.depth_db / 20.0), duck }
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.spans.is_empty()
    }

    pub(crate) fn gain_at(&self, seconds: f64) -> f64 {
        let Duck { attack_s, hold_s, release_s, .. } = self.duck;
        let first = self.spans.partition_point(|&(_, end)| end + hold_s + release_s <= seconds);
        let last = self.spans.partition_point(|&(start, _)| start - attack_s <= seconds);
        self.spans[first..last.max(first)].iter().map(|&span| self.span_gain(span, seconds)).fold(1.0, f64::min)
    }

    fn span_gain(&self, (start, end): (f64, f64), seconds: f64) -> f64 {
        let Duck { attack_s, hold_s, release_s, .. } = self.duck;
        let dip = 1.0 - self.depth;
        let held = end + hold_s;
        if seconds < start - attack_s {
            1.0
        } else if seconds < start {
            1.0 - dip * raised_cosine((seconds - (start - attack_s)) / attack_s)
        } else if seconds < held {
            self.depth
        } else if seconds < held + release_s {
            self.depth + dip * raised_cosine((seconds - held) / release_s)
        } else {
            1.0
        }
    }

    pub(crate) fn expression(&self) -> String {
        let terms: Vec<String> = self.spans.iter().map(|&span| self.span_expression(span)).collect();
        min_tree(&terms)
    }

    fn span_expression(&self, (start, end): (f64, f64)) -> String {
        let Duck { attack_s, hold_s, release_s, .. } = self.duck;
        let (depth, dip, held) = (self.depth, 1.0 - self.depth, end + hold_s);
        let release = if release_s >= MIN_RAMP_S {
            format!(
                "if(lt(t,{:.6}),{depth:.6}+{dip:.6}*(0.5-0.5*cos(PI*(t-{held:.6})/{release_s:.6})),1)",
                held + release_s
            )
        } else {
            "1".to_owned()
        };
        let hold = format!("if(lt(t,{held:.6}),{depth:.6},{release})");
        if attack_s >= MIN_RAMP_S {
            let from = start - attack_s;
            format!(
                "if(lt(t,{from:.6}),1,if(lt(t,{start:.6}),1-{dip:.6}*(0.5-0.5*cos(PI*(t-{from:.6})/{attack_s:.6})),{hold}))"
            )
        } else {
            format!("if(lt(t,{start:.6}),1,{hold})")
        }
    }
}

fn min_tree(terms: &[String]) -> String {
    match terms {
        [] => "1".to_owned(),
        [one] => one.clone(),
        _ => {
            let (left, right) = terms.split_at(terms.len() / 2);
            format!("min({},{})", min_tree(left), min_tree(right))
        }
    }
}

fn raised_cosine(progress: f64) -> f64 {
    0.5 - 0.5 * (PI * progress.clamp(0.0, 1.0)).cos()
}

pub(crate) fn timeline_length(input: &AudioInput, source_s: Option<f64>) -> Option<f64> {
    if input.looped {
        return input.loop_length_s;
    }
    let end = input.trim_end_s.or(source_s)?;
    Some((end - input.trim_start_s).max(0.0) / input.playback_rate)
}

pub(crate) fn voice_spans(audio: &[AudioInput], source_s: &[Option<f64>], duration_s: f64) -> Vec<(f64, f64)> {
    audio
        .iter()
        .enumerate()
        .filter(|(_, input)| input.voice)
        .map(|(index, input)| {
            let length = timeline_length(input, source_s.get(index).copied().flatten());
            (input.start_s, length.map_or(duration_s, |length| input.start_s + length).min(duration_s))
        })
        .filter(|(start, end)| end > start)
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveClip {
    pub index: usize,
    pub file_seconds: f64,
    pub gain: f64,
    pub duck_gain: f64,
}

pub fn source_seconds(audio: &[AudioInput]) -> Vec<Option<f64>> {
    audio.iter().map(|input| crate::probe::audio_stream(&input.path, input.stream_index).seconds).collect()
}

pub fn active_clips(audio: &[AudioInput], source_s: &[Option<f64>], duration_s: f64, at_s: f64) -> Vec<ActiveClip> {
    let voices = voice_spans(audio, source_s, duration_s);
    audio
        .iter()
        .enumerate()
        .filter_map(|(index, input)| {
            let source = source_s.get(index).copied().flatten();
            let length = timeline_length(input, source).unwrap_or(f64::INFINITY);
            let played = at_s - input.start_s;
            if played < 0.0 || played >= length || at_s >= duration_s {
                return None;
            }
            let pass_s = input.trim_end_s.or(source).map(|end| (end - input.trim_start_s) / input.playback_rate);
            let in_pass = match pass_s {
                Some(pass) if input.looped && pass > 0.0 => (played + input.loop_offset_s) % pass,
                _ => played,
            };
            let curve_at = if input.looped && input.loop_curve == LoopCurve::Repeat { in_pass } else { played };
            let duck_gain = ducker_for(input, &voices).map_or(1.0, |ducker| ducker.gain_at(at_s));
            Some(ActiveClip {
                index,
                file_seconds: input.trim_start_s + in_pass * input.playback_rate,
                gain: input.volume * envelope_gain(&input.envelope, curve_at),
                duck_gain,
            })
        })
        .collect()
}

fn envelope_gain(points: &[(f64, f64)], seconds: f64) -> f64 {
    let Some(at) = points.iter().rposition(|&(time, _)| time <= seconds) else {
        return points.first().map_or(1.0, |&(_, gain)| gain);
    };
    let (time, gain) = points[at];
    match points.get(at + 1) {
        Some(&(next_time, next_gain)) => gain + (next_gain - gain) * (seconds - time) / (next_time - time),
        None => gain,
    }
}

pub(crate) fn ducker_for(input: &AudioInput, spans: &[(f64, f64)]) -> Option<Ducker> {
    match input.duck {
        Some(duck) if !input.voice => Some(Ducker::new(spans, duck)).filter(|ducker| !ducker.is_idle()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_active_clip_reports_its_file_time_gain_and_duck() {
        let mut voice = AudioInput::new("voice.wav");
        voice.start_s = 1.0;
        voice.trim_end_s = Some(2.0);
        voice.voice = true;
        let mut music = AudioInput::new("music.wav");
        music.trim_start_s = 10.0;
        music.playback_rate = 2.0;
        music.envelope = vec![(0.0, 0.0), (4.0, 1.0)];
        music.duck = Some(Duck::default());
        let clips = [voice, music];
        let at = active_clips(&clips, &[None, Some(60.0)], 20.0, 2.0);
        assert_eq!(at.len(), 2, "{at:?}");
        assert_eq!((at[0].index, at[0].file_seconds, at[0].duck_gain), (0, 1.0, 1.0));
        assert_eq!((at[1].file_seconds, at[1].gain), (14.0, 0.5));
        assert!((at[1].duck_gain - 10f64.powf(-12.0 / 20.0)).abs() < 1e-9);
        assert!(active_clips(&clips, &[None, Some(60.0)], 20.0, 3.5).iter().all(|clip| clip.index == 1));
    }

    #[test]
    fn a_ramp_shorter_than_a_microsecond_is_a_step_in_the_expression() {
        let duck = Duck { attack_s: 4e-7, release_s: 4e-7, ..Duck::default() };
        let expression = Ducker::new(&[(1.0, 2.0)], duck).expression();
        assert!(!expression.contains("/0.000000"), "{expression}");
    }

    #[test]
    fn the_duck_ramps_down_before_a_voice_holds_and_releases_after_it() {
        let ducker = Ducker::new(&[(1.0, 2.0), (2.5, 3.0)], Duck::default());
        let depth = 10f64.powf(-12.0 / 20.0);
        assert_eq!(ducker.gain_at(0.5), 1.0);
        assert!((ducker.gain_at(0.9) - (1.0 - (1.0 - depth) * 0.5)).abs() < 1e-9);
        for time in [1.0, 2.2, 3.0, 3.29] {
            assert!((ducker.gain_at(time) - depth).abs() < 1e-9, "{time}: {}", ducker.gain_at(time));
        }
        assert!((ducker.gain_at(3.7) - (depth + (1.0 - depth) * 0.5)).abs() < 1e-9);
        assert_eq!(ducker.gain_at(4.2), 1.0);
        let apart = Ducker::new(&[(1.0, 2.0), (3.0, 4.0)], Duck::default());
        assert!(apart.gain_at(2.65) > depth + 0.1, "spans further apart than mergeGap release between them");
    }
}
