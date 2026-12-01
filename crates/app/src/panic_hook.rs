//! Process-wide panic hook that never writes the panic payload.
//!
//! Payloads can carry fragments of untrusted input (for example parser panic
//! messages), so the log gets only a stable code, the thread name and the
//! source location. Replacing the default hook also removes its backtrace
//! output, so `RUST_BACKTRACE` has no effect on panics in this process.

/// Installs the hook. Call after the tracing subscriber is initialised.
pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        let (file, line) = info
            .location()
            .map_or(("unknown", 0), |l| (l.file(), l.line()));
        tracing::error!(
            thread = thread.name().unwrap_or("unnamed"),
            file,
            line,
            "panic_caught"
        );
    }));
}
