use std::fmt;
use std::sync::{Arc, Mutex};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

#[derive(Clone, Default)]
struct CaptureSubscriber(Arc<Mutex<Vec<String>>>);

struct CaptureVisitor(Vec<String>);

impl Visit for CaptureVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.push(format!("{}={:?}", field.name(), value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.push(format!("{}={}", field.name(), value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.push(format!("{}={}", field.name(), value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.push(format!("{}={}", field.name(), value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.push(format!("{}={}", field.name(), value));
    }
}

impl Subscriber for CaptureSubscriber {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = CaptureVisitor(Vec::new());
        event.record(&mut visitor);
        let metadata = event.metadata();
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(format!(
                "{} {} {}",
                metadata.target(),
                metadata.level(),
                visitor.0.join(" ")
            ));
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

pub fn capture_tracing() -> (Arc<Mutex<Vec<String>>>, tracing::subscriber::DefaultGuard) {
    let subscriber = CaptureSubscriber::default();
    let events = Arc::clone(&subscriber.0);
    let guard = tracing::subscriber::set_default(subscriber);
    (events, guard)
}

impl fmt::Debug for CaptureSubscriber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CaptureSubscriber").finish_non_exhaustive()
    }
}
