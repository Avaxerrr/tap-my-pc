use std::{
    collections::HashMap,
    net::IpAddr,
    time::{Duration, Instant},
};
#[derive(Default)]
pub struct RateLimits {
    windows: HashMap<(IpAddr, bool), (Instant, u32)>,
}
impl RateLimits {
    pub fn allow(&mut self, peer: IpAddr, pairing: bool) -> bool {
        self.allow_at(peer, pairing, Instant::now())
    }
    pub fn retry_after(&self, peer: IpAddr, pairing: bool) -> u64 {
        self.windows.get(&(peer, pairing)).map_or(60, |(at, _)| {
            Duration::from_secs(60)
                .saturating_sub(at.elapsed())
                .as_secs()
                .saturating_add(1)
                .clamp(1, 60)
        })
    }
    fn allow_at(&mut self, peer: IpAddr, pairing: bool, now: Instant) -> bool {
        self.windows
            .retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(60));
        if self.windows.len() >= 128 && !self.windows.contains_key(&(peer, pairing)) {
            return false;
        }
        let window = self.windows.entry((peer, pairing)).or_insert((now, 0));
        let maximum = if pairing { 10 } else { 120 };
        if window.1 >= maximum {
            return false;
        }
        window.1 += 1;
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_pairing_budget_reset_and_bounded_source_retention() {
        let mut limits = RateLimits::default();
        let peer = "127.0.0.1".parse().unwrap();
        let now = Instant::now();
        for _ in 0..10 {
            assert!(limits.allow_at(peer, true, now));
        }
        assert!(!limits.allow_at(peer, true, now));
        for _ in 0..120 {
            assert!(limits.allow_at(peer, false, now));
        }
        assert!(!limits.allow_at(peer, false, now));
        assert!(limits.allow_at(peer, true, now + Duration::from_secs(60)));
        for n in 1..250 {
            limits.allow_at(
                IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, n)),
                false,
                now + Duration::from_secs(60),
            );
        }
        assert_eq!(limits.windows.len(), 128);
    }
    #[test]
    fn retry_after_reports_remaining_window_instead_of_a_new_minute() {
        let peer = "127.0.0.1".parse().unwrap();
        let mut limits = RateLimits::default();
        let earlier = Instant::now() - Duration::from_secs(55);
        assert!(limits.allow_at(peer, false, earlier));
        let remaining = limits.retry_after(peer, false);
        assert!((1..=5).contains(&remaining));
        assert_eq!(limits.retry_after(peer, true), 60);
    }
}
