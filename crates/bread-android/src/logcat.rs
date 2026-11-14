//! tracing → logcat bridge.
//!
//! Minimal structured writer: each event becomes one (or more, on embedded
//! newlines) logcat lines tagged `BREAD`. Level mapping:
//! trace→VERBOSE, debug→DEBUG, info→INFO, warn→WARN, error→ERROR.
//! `BREAD-panic` carries the fatal hook's output at FATAL priority.

use std::fmt::Write as _;

use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing::{Event, Level};
use tracing_subscriber::layer::{Context, Layer};

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(
        priority: std::ffi::c_int,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> std::ffi::c_int;
}

const ANDROID_LOG_VERBOSE: std::ffi::c_int = 2;
const ANDROID_LOG_DEBUG: std::ffi::c_int = 3;
const ANDROID_LOG_INFO: std::ffi::c_int = 4;
const ANDROID_LOG_WARN: std::ffi::c_int = 5;
const ANDROID_LOG_ERROR: std::ffi::c_int = 6;
const ANDROID_LOG_FATAL: std::ffi::c_int = 7;

fn priority_for(level: &Level) -> std::ffi::c_int {
    match *level {
        Level::TRACE => ANDROID_LOG_VERBOSE,
        Level::DEBUG => ANDROID_LOG_DEBUG,
        Level::INFO => ANDROID_LOG_INFO,
        Level::WARN => ANDROID_LOG_WARN,
        Level::ERROR => ANDROID_LOG_ERROR,
    }
}

/// Write one line to logcat. Interior NULs are replaced (a NUL would truncate).
pub fn write_logcat(priority: std::ffi::c_int, tag: &str, message: &str) -> std::io::Result<()> {
    let sanitized: String = message
        .chars()
        .map(|c| if c == '\0' { ' ' } else { c })
        .collect();
    let tag_c =
        std::ffi::CString::new(tag).map_err(|_| std::io::Error::other("tag contains NUL"))?;
    for line in sanitized.lines() {
        if line.is_empty() {
            continue;
        }
        let line_c =
            std::ffi::CString::new(line).map_err(|_| std::io::Error::other("line contains NUL"))?;
        // SAFETY: both pointers are valid, NUL-terminated CStrings that
        // outlive the call; liblog copies the strings.
        unsafe {
            __android_log_write(priority, tag_c.as_ptr(), line_c.as_ptr());
        }
    }
    Ok(())
}

struct FieldFormatter<'a> {
    out: &'a mut String,
    first: bool,
}

impl Visit for FieldFormatter<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if !self.first {
            self.out.push_str(", ");
        }
        self.first = false;
        if field.name() == "message" {
            let _ = write!(self.out, "{value:?}");
        } else {
            let _ = write!(self.out, "{}={value:?}", field.name());
        }
    }
}

pub struct LogcatLayer;

impl<S: Subscriber> Layer<S> for LogcatLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let metadata = event.metadata();
        let mut body = String::with_capacity(96);
        let mut formatter = FieldFormatter {
            out: &mut body,
            first: true,
        };
        event.record(&mut formatter);
        let line = format!("{}: {}", metadata.target(), body);
        let _ = write_logcat(priority_for(metadata.level()), "BREAD", &line);
    }

    fn on_new_span(
        &self,
        _attrs: &tracing::span::Attributes<'_>,
        _id: &tracing::span::Id,
        _ctx: Context<'_, S>,
    ) {
        // Span lifecycle events are noise in logcat; enter/exit are not logged.
    }
}

/// Install tracing with the logcat writer. Idempotent; returns false if a
/// global subscriber was already installed.
pub fn init_android_logging(default_level: &str) -> bool {
    let filter = tracing_subscriber::EnvFilter::try_from_env("BREAD_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_level));
    use tracing_subscriber::prelude::*;
    tracing_subscriber::registry()
        .with(filter)
        .with(LogcatLayer)
        .try_init()
        .is_ok()
}

/// Fatal logging for the top-level panic hook.
pub fn write_fatal(tag: &str, message: &str) {
    let _ = write_logcat(ANDROID_LOG_FATAL, tag, message);
}

/// Install a panic hook that logs at FATAL before the process aborts/unwinds.
/// (We still wrap `android_main` in `catch_unwind` for defense in depth;
/// unwinding across the FFI boundary must never escape to NativeActivity.)
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|panic_info| {
        let mut msg = format!("{panic_info}");
        if let Some(location) = panic_info.location() {
            let _ = write!(msg, " @ {}:{}", location.file(), location.line());
        }
        write_fatal("BREAD-panic", &msg);
    }));
}
