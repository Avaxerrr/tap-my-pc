//! Ephemeral authenticated traffic, never a persistent connection claim.
use std::collections::BTreeMap;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Transport {
    WiFi,
    Bluetooth,
    Tailscale,
}
#[derive(Default)]
pub(crate) struct Presence(BTreeMap<Uuid, (Transport, OffsetDateTime)>);
impl Presence {
    pub fn seen(&mut self, id: Uuid, transport: Transport, now: OffsetDateTime) {
        // Pairing validates membership first; this independent cap bounds misuse.
        if self.0.contains_key(&id) || self.0.len() < 20 {
            self.0.insert(id, (transport, now));
        }
    }
    pub fn active(&self, id: Uuid, now: OffsetDateTime) -> Option<Transport> {
        self.0.get(&id).and_then(|(transport, seen)| {
            let elapsed = now - *seen;
            (elapsed >= Duration::ZERO && elapsed < Duration::seconds(10)).then_some(*transport)
        })
    }
    pub fn clear(&mut self, transport: Option<Transport>) {
        self.0
            .retain(|_, (active, _)| transport.is_some_and(|t| t != *active));
    }
    pub fn retain(&mut self, allowed: impl Fn(&Uuid) -> bool) {
        self.0.retain(|id, _| allowed(id));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traffic_expires_without_a_polling_task_and_transport_clear_is_specific() {
        let now = OffsetDateTime::UNIX_EPOCH;
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let mut p = Presence::default();
        p.seen(a, Transport::WiFi, now);
        p.seen(b, Transport::Bluetooth, now);
        assert!(p.active(a, now - Duration::seconds(1)).is_none());
        assert!(p.active(a, now + Duration::seconds(9)) == Some(Transport::WiFi));
        assert!(p.active(a, now + Duration::seconds(10)).is_none());
        p.clear(Some(Transport::Bluetooth));
        assert!(p.active(b, now).is_none());
        assert!(p.active(a, now).is_some());
        p.clear(None);
        assert!(p.active(a, now).is_none());
    }
}
