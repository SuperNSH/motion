use std::{collections::BTreeSet, io::Write, sync::Mutex};

use log::{Level, LevelFilter, Log, Metadata, Record};

const APP_TARGET: &str = "js";

struct AppLog {
    shown: Mutex<BTreeSet<String>>,
}

static APP_LOG: AppLog = AppLog { shown: Mutex::new(BTreeSet::new()) };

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
        let mut shown = self.shown.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if shown.insert(line.clone()) {
            let _ = writeln!(std::io::stderr(), "{line}");
        }
    }

    fn flush(&self) {}
}
