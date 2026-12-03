//! Small session-only connection summary. No bodies, addresses, names, tokens, or free-form errors.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use time::OffsetDateTime;
#[derive(Clone, Default)]
pub struct Diagnostics(Arc<Mutex<State>>);
#[derive(Default)]
struct State {
    verbose_until: Option<OffsetDateTime>,
    events: VecDeque<Event>,
}
struct Event {
    at: OffsetDateTime,
    route: &'static str,
    operation: &'static str,
    id: uuid::Uuid,
    status: Option<u16>,
    elapsed_ms: u128,
}
impl Diagnostics {
    pub fn record(
        &self,
        route: &'static str,
        operation: &'static str,
        id: uuid::Uuid,
        status: u16,
        elapsed_ms: u128,
    ) {
        let now = OffsetDateTime::now_utc();
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let verbose = state.verbose_until.is_some_and(|until| until > now);
        if status < 400 && operation == "Status" && !verbose {
            return;
        }
        if state.events.len() == 128 {
            state.events.pop_front();
        }
        state.events.push_back(Event {
            at: now,
            route,
            operation,
            id,
            status: Some(status),
            elapsed_ms,
        });
    }
    pub fn received(&self, route: &'static str, operation: &'static str, id: uuid::Uuid) {
        let now = OffsetDateTime::now_utc();
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.verbose_until.is_none_or(|until| until <= now) {
            return;
        }
        if state.events.len() == 128 {
            state.events.pop_front();
        }
        state.events.push_back(Event {
            at: now,
            route,
            operation,
            id,
            status: None,
            elapsed_ms: 0,
        });
    }
    pub fn transport(&self, operation: &'static str, failed: bool) {
        let now = OffsetDateTime::now_utc();
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !failed && state.verbose_until.is_none_or(|until| until <= now) {
            return;
        }
        if state.events.len() == 128 {
            state.events.pop_front();
        }
        state.events.push_back(Event {
            at: now,
            route: "Bluetooth",
            operation,
            id: uuid::Uuid::nil(),
            status: None,
            elapsed_ms: 0,
        });
    }
    pub fn snapshot(&self) -> serde_json::Value {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::json!({"events":state.events.len(),"verbose":state.verbose_until.is_some_and(|until|until>OffsetDateTime::now_utc()),"sessionOnly":true})
    }
    pub fn toggle_verbose(&self) {
        let now = OffsetDateTime::now_utc();
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.verbose_until = if state.verbose_until.is_some_and(|until| until > now) {
            None
        } else {
            Some(now + time::Duration::minutes(15))
        };
    }
    pub fn clear(&self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .events
            .clear();
    }
    pub fn report(&self) -> String {
        use std::fmt::Write;
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut text = String::from(
            "Connection event summary (current session, at most 128 events). Addresses, names, credentials and free-form details omitted. HTTP status reflects a prepared response, not proof of delivery.\n",
        );
        for event in &state.events {
            let at = event
                .at
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default();
            if let Some(status) = event.status {
                let _ = writeln!(
                    text,
                    "{at} {} {} HTTP {} request={} elapsedMs={}",
                    event.route,
                    event.operation,
                    status,
                    event.id.simple(),
                    event.elapsed_ms
                );
            } else if !event.id.is_nil() {
                let _ = writeln!(
                    text,
                    "{at} {} {} received request={}",
                    event.route,
                    event.operation,
                    event.id.simple()
                );
            } else {
                let _ = writeln!(text, "{at} {} {} (transport)", event.route, event.operation);
            }
        }
        text
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arrival_is_verbose_only_and_survives_without_a_prepared_response() {
        let log = Diagnostics::default();
        let id = uuid::Uuid::new_v4();
        log.received("Bluetooth", "Status", id);
        assert_eq!(log.snapshot()["events"], 0);
        log.toggle_verbose();
        log.received("Bluetooth", "Status", id);
        let report = log.report();
        assert!(report.contains(&format!("Status received request={}", id.simple())));
        assert!(!report.contains("HTTP 200"));
    }
    #[test]
    fn successful_polling_is_quiet_verbose_is_bounded_and_expiry_needs_no_timer() {
        let log = Diagnostics::default();
        log.record("WiFi", "Status", uuid::Uuid::nil(), 200, 0);
        assert_eq!(log.snapshot()["events"], 0);
        log.toggle_verbose();
        for _ in 0..300 {
            log.record("Bluetooth", "Status", uuid::Uuid::new_v4(), 200, 3);
        }
        assert_eq!(log.snapshot()["events"], 128);
        assert!(log.report().len() < 32768);
        log.0.lock().unwrap().verbose_until =
            Some(OffsetDateTime::now_utc() - time::Duration::seconds(1));
        log.record("WiFi", "Status", uuid::Uuid::nil(), 200, 0);
        assert_eq!(log.snapshot()["verbose"], false);
        log.clear();
        log.record("Tailscale", "Pairing", uuid::Uuid::nil(), 401, 2);
        assert_eq!(log.snapshot()["events"], 1);
    }
    #[test]
    fn transport_failures_are_bounded_and_distinct_from_http_responses() {
        let log = Diagnostics::default();
        log.transport("RFCOMM accepted", false);
        assert_eq!(log.snapshot()["events"], 0);
        for _ in 0..300 {
            log.transport("Listener unavailable", true);
        }
        assert_eq!(log.snapshot()["events"], 128);
        let report = log.report();
        assert!(report.contains("Listener unavailable (transport)"));
        assert!(!report.contains("HTTP 0"));
    }
}
