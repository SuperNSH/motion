/// Reads a binary path from an environment variable, falling back to a name on `PATH`.
pub(crate) fn env_binary(variable: &str, default: &str) -> String {
    std::env::var(variable).ok().filter(|value| !value.is_empty()).unwrap_or_else(|| default.to_string())
}

/// Keeps the end of ffmpeg's stderr, where the actual error is.
pub(crate) fn stderr_tail(stderr: &str) -> String {
    const LIMIT: usize = 4096;
    let text = stderr.trim();
    if text.len() <= LIMIT {
        return text.to_string();
    }
    let mut start = text.len() - LIMIT;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("...{}", &text[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_tail_keeps_the_last_four_kib() {
        let text: String = (0..1000).map(|line| format!("line {line:04}\n")).collect();
        assert!(text.len() > 8192);
        let tail = stderr_tail(&text);
        assert_eq!(tail.len(), 4099);
        assert!(tail.starts_with("..."));
        assert!(tail.ends_with("line 0999"));
    }

    #[test]
    fn stderr_tail_does_not_split_a_multibyte_char() {
        let text = format!("{}€{}", "a".repeat(10), "b".repeat(4095));
        assert_eq!(stderr_tail(&text), format!("...{}", "b".repeat(4095)));
    }

    #[test]
    fn short_stderr_is_trimmed() {
        assert_eq!(stderr_tail("  boom\n"), "boom");
    }
}
