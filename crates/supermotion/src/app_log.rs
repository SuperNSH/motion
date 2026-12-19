use std::{
    collections::{BTreeSet, VecDeque},
    io::Write,
    sync::Mutex,
};

use log::{Level, LevelFilter, Log, Metadata, Record};

const APP_TARGET: &str = "js";

const RECENT_LINES: usize = 200;

struct AppLog {
    shown: Mutex<BTreeSet<String>>,
    recent: Mutex<Recent>,
}

static APP_LOG: AppLog = AppLog { shown: Mutex::new(BTreeSet::new()), recent: Mutex::new(Recent::new()) };

struct Recent {
    lines: VecDeque<(String, u64)>,
    total: u64,
}

impl Recent {
    const fn new() -> Self {
        Self { lines: VecDeque::new(), total: 0 }
    }

    fn push(&mut self, line: &str) {
        self.total += 1;
        if let Some((last, repeats)) = self.lines.back_mut()
            && last == line
        {
            *repeats += 1;
            return;
        }
        if self.lines.len() == RECENT_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back((line.to_owned(), 1));
    }

    fn snapshot(&self) -> (u64, Vec<String>) {
        let lines = self
            .lines
            .iter()
            .map(|(line, repeats)| if *repeats > 1 { format!("{line} (x{repeats})") } else { line.clone() })
            .collect();
        (self.total, lines)
    }
}

pub(crate) fn recent_lines() -> (u64, Vec<String>) {
    APP_LOG.recent.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).snapshot()
}

pub(crate) fn print_to_stderr() {
    if log::set_logger(&APP_LOG).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
}

impl Log for AppLog {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.target() == APP_TARGET && metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = match record.level() {
            Level::Error => format!("error: {}", record.args()),
            Level::Warn => format!("warning: {}", record.args()),
            _ => record.args().to_string(),
        };
        self.recent.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(&line);
        let mut shown = self.shown.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if shown.insert(line.clone()) {
            let _ = writeln!(std::io::stderr(), "{line}");
        }
    }

    fn flush(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_line_counts_up_and_the_total_keeps_growing() {
        let mut recent = Recent::new();
        recent.push("tick");
        recent.push("tick");
        recent.push("tock");
        assert_eq!(recent.snapshot(), (3, vec!["tick (x2)".to_owned(), "tock".to_owned()]));
    }

    #[test]
    fn the_ring_keeps_the_newest_lines_and_the_total_still_grows() {
        let mut recent = Recent::new();
        for index in 0..RECENT_LINES + 5 {
            recent.push(&format!("line {index}"));
        }
        let (total, lines) = recent.snapshot();
        assert_eq!(total, RECENT_LINES as u64 + 5);
        assert_eq!(lines.len(), RECENT_LINES);
        assert_eq!(lines.last().map(String::as_str), Some("line 204"));
    }
}
