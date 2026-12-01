//! One test only: the panic hook is process-global.

use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn hook_logs_code_and_location_but_never_the_payload() {
    let sink = Sink::default();
    let writer = sink.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        unfolding_app::panic_hook::install();
        let _ = std::panic::catch_unwind(|| panic!("sentinel-str-payload-41c7"));
        let owned = format!("lopdf near {}", "sentinel-string-payload-77d2");
        let _ = std::panic::catch_unwind(move || std::panic::panic_any(owned));
    });
    let _ = std::panic::take_hook();
    let out = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    assert!(!out.contains("sentinel"), "payload leaked: {out}");
    assert_eq!(out.matches("panic_caught").count(), 2, "{out}");
    assert!(out.contains("tests/panic_hook.rs"), "{out}");
    assert!(out.contains("\"line\":"), "{out}");
    assert!(out.contains("\"thread\":"), "{out}");
}
