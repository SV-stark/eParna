#[cfg(debug_assertions)]
mod inner {
    use std::fs::{File, OpenOptions};
    use std::io::Write as _;
    use std::sync::{Mutex, OnceLock};
    use std::time::{SystemTime, UNIX_EPOCH};

    static LOG_FILE: OnceLock<Mutex<File>> = OnceLock::new();
    static START_INSTANT: OnceLock<std::time::Instant> = OnceLock::new();

    fn log_path() -> std::path::PathBuf {
        crate::config::state_dir().join("eparna-dev.log")
    }

    pub fn init() {
        START_INSTANT.get_or_init(std::time::Instant::now);
        let path = log_path();
        let truncate = std::fs::metadata(&path)
            .map(|m| m.len() > 1024 * 1024)
            .unwrap_or(false);
        let mut opts = OpenOptions::new();
        opts.create(true).write(true);
        if truncate {
            opts.truncate(true);
        } else {
            opts.append(true);
        }
        if let Ok(file) = opts.open(&path) {
            let _ = LOG_FILE.set(Mutex::new(file));
        }

        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_string());
            write_line("PANIC", &format!("at {loc}: {info}"));
            prev_hook(info);
        }));

        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        write_line(
            "INFO",
            &format!("=== eParna dev session started (epoch={epoch}) ==="),
        );
        write_line("INFO", &format!("log file: {}", path.display()));
    }

    pub fn write_line(level: &str, msg: &str) {
        let elapsed = START_INSTANT
            .get()
            .map(|t| t.elapsed().as_secs_f32())
            .unwrap_or(0.0);
        let line = format!("[{elapsed:8.3}s] [{level}] {msg}");
        eprintln!("{line}");
        if let Some(lock) = LOG_FILE.get() {
            let mut f = lock.lock().unwrap_or_else(|e| e.into_inner());
            let _ = writeln!(f, "{line}");
            let _ = f.flush();
        }
    }
}

#[cfg(debug_assertions)]
pub use inner::{init, write_line};

#[cfg(not(debug_assertions))]
pub fn init() {}

#[cfg(not(debug_assertions))]
pub fn write_line(_level: &str, _msg: &str) {}

#[macro_export]
macro_rules! dev_log {
    ($($arg:tt)*) => {
        #[cfg(debug_assertions)]
        $crate::dev_log::write_line("INFO", &format!($($arg)*));
    };
}
