use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(with = "time::serde::rfc3339")]
    pub generated_at_utc: OffsetDateTime,
    pub refresh_interval_ms: u32,
    pub metrics: Vec<Metric>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metric {
    pub key: String,
    pub label: String,
    pub group: String,
    pub source_name: Option<String>,
    pub value: Option<String>,
    pub available: bool,
    pub default_visible: bool,
    pub numeric_value: Option<f64>,
    pub unit: Option<String>,
    pub total_value: Option<f64>,
}
impl Snapshot {
    pub fn valid(&self, now: OffsetDateTime) -> bool {
        matches!(self.refresh_interval_ms, 1000 | 2000 | 5000)
            && self.generated_at_utc <= now + Duration::minutes(1)
    }
    pub fn stale(&self, now: OffsetDateTime) -> bool {
        now - self.generated_at_utc
            > Duration::milliseconds(5000i64.max(self.refresh_interval_ms as i64 * 3))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validity_and_staleness_match_collector_contract() {
        let now = OffsetDateTime::UNIX_EPOCH;
        let mut s = Snapshot {
            generated_at_utc: now,
            refresh_interval_ms: 2000,
            metrics: vec![],
        };
        assert!(s.valid(now));
        assert!(!s.stale(now + Duration::seconds(6)));
        assert!(s.stale(now + Duration::seconds(7)));
        s.generated_at_utc = now + Duration::seconds(61);
        assert!(!s.valid(now));
        s.refresh_interval_ms = 1;
        assert!(!s.valid(now));
    }
}
