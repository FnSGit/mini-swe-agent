use std::io::Write;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Width Rich's `Console` uses when stdout is not a terminal (`COLUMNS`, else 80).
pub fn console_width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|width| *width > 0)
        .unwrap_or(80)
}

/// Wraps console text the way Rich does: break at the last space within the width, keeping that
/// space at the end of the line; hard-break words longer than the width.
pub fn wrap_console(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.split('\n') {
        let chars: Vec<char> = line.chars().collect();
        if chars.len() <= width {
            out.push(line.to_string());
            continue;
        }
        let mut start = 0;
        while start < chars.len() {
            if chars.len() - start <= width {
                out.push(chars[start..].iter().collect());
                break;
            }
            let mut split = start + width;
            if let Some(pos) = (start..start + width).rev().find(|&i| chars[i] == ' ') {
                split = pos + 1;
            }
            out.push(chars[start..split].iter().collect());
            start = split;
        }
    }
    out
}

/// Greedy word wrap matching Rich's line breaking closely enough for log lines: break at
/// spaces, hard-break words longer than the width.
fn wrap_text(line: &str, width: usize) -> Vec<String> {
    if width == 0 || line.chars().count() <= width {
        return vec![line.to_string()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    for word in line.split(' ') {
        let mut word = word.to_string();
        loop {
            let current_len = current.chars().count();
            let word_len = word.chars().count();
            if current_len == 0 {
                if word_len <= width {
                    current.push_str(&word);
                    break;
                }
                let split: String = word.chars().take(width).collect();
                out.push(split);
                word = word.chars().skip(width).collect();
            } else if current_len + 1 + word_len <= width {
                current.push(' ');
                current.push_str(&word);
                break;
            } else {
                out.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Writes a log line the way `rich.logging.RichHandler` renders the minisweagent logger in a
/// non-terminal: `minisweagent: LEVEL: message`, wrapped and padded to the console width.
pub fn print_rich_log(level: &str, message: &str) {
    let width = console_width();
    let line = format!("minisweagent: {level}: {message}");
    for part in line.split('\n') {
        for wrapped in wrap_text(part, width) {
            let padded = format!("{wrapped:<width$}");
            println!("{padded}");
        }
    }
}

/// Python logging's default `%(asctime)s`: local time with millisecond precision.
fn asctime() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let millis = now.subsec_millis();
    let seconds = now.as_secs() as libc::time_t;
    // SAFETY: `libc::tm` is a plain C struct whose zeroed value is valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `localtime_r` writes into the provided `tm` and only reads `seconds`.
    let ok = unsafe { !libc::localtime_r(&seconds, &mut tm).is_null() };
    if !ok {
        return format!("{}.{:03}", now.as_secs(), millis);
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02},{:03}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        millis
    )
}

/// The minisweagent logger: Rich-formatted lines on stdout, and the same records in the file
/// handler when `add_file_handler` was called.
pub struct Logger {
    file: Mutex<Option<std::fs::File>>,
}

impl Default for Logger {
    fn default() -> Self {
        Self::new()
    }
}

impl Logger {
    pub fn new() -> Self {
        Self {
            file: Mutex::new(None),
        }
    }

    pub fn add_file_handler(&self, path: &std::path::Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            Ok(file) => {
                *self.file.lock().unwrap() = Some(file);
                println!("Logging to '{}'", path.display());
            }
            Err(error) => eprintln!("failed to open log file {}: {error}", path.display()),
        }
    }

    pub fn info(&self, message: &str) {
        self.log("INFO", message);
    }

    pub fn error(&self, message: &str) {
        self.log("ERROR", message);
    }

    fn log(&self, level: &str, message: &str) {
        print_rich_log(level, message);
        if let Some(file) = self.file.lock().unwrap().as_mut() {
            let _ = writeln!(
                file,
                "{} - minisweagent - {} - {}",
                asctime(),
                level,
                message
            );
        }
    }
}
