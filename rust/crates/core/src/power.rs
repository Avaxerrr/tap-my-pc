use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerAction {
    Lock,
    Sleep,
    Hibernate,
    Shutdown,
    Restart,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerError {
    InvalidDelay,
    Unavailable,
    Busy,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPower {
    pub id: Uuid,
    pub action: PowerAction,
    #[serde(with = "time::serde::rfc3339")]
    pub due_at: OffsetDateTime,
}
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchedulerState {
    pub pending: Option<PendingPower>,
    pub last_error: Option<String>,
}

/// The host serializes this state machine with dispatch. No native calls/timers here.
#[derive(Default)]
pub struct PowerScheduler {
    stopping: bool,
    state: SchedulerState,
    immediate: Option<(Uuid, PowerAction)>,
    dispatching: bool,
}
impl PowerScheduler {
    pub fn begin_exit(&mut self) -> bool {
        if self.available().is_err() {
            return false;
        }
        self.stopping = true;
        true
    }
    pub fn state(&self) -> SchedulerState {
        self.state.clone()
    }
    pub fn validate(
        action: PowerAction,
        delay: i32,
        sleep: bool,
        hibernate: bool,
    ) -> Result<(), PowerError> {
        if (action == PowerAction::Sleep && !sleep)
            || (action == PowerAction::Hibernate && !hibernate)
        {
            return Err(PowerError::Unavailable);
        }
        let minimum = if matches!(action, PowerAction::Shutdown | PowerAction::Restart) {
            10
        } else {
            3
        };
        if delay < minimum || delay > 86400 {
            return Err(PowerError::InvalidDelay);
        }
        Ok(())
    }
    pub fn schedule(
        &mut self,
        action: PowerAction,
        delay: i32,
        now: OffsetDateTime,
        sleep: bool,
        hibernate: bool,
    ) -> Result<PendingPower, PowerError> {
        Self::validate(action, delay, sleep, hibernate)?;
        self.available()?;
        let pending = PendingPower {
            id: Uuid::new_v4(),
            action,
            due_at: now + Duration::seconds(delay as i64),
        };
        self.state.pending = Some(pending.clone());
        self.state.last_error = None;
        Ok(pending)
    }
    pub fn prepare_immediate(
        &mut self,
        action: PowerAction,
        sleep: bool,
        hibernate: bool,
    ) -> Result<Uuid, PowerError> {
        if matches!(action, PowerAction::Shutdown | PowerAction::Restart) {
            return Err(PowerError::InvalidDelay);
        }
        Self::validate(action, 3, sleep, hibernate)?;
        self.available()?;
        let id = Uuid::new_v4();
        self.immediate = Some((id, action));
        self.state.last_error = None;
        Ok(id)
    }
    pub fn take_immediate(&mut self, id: Uuid) -> Option<PowerAction> {
        if self.immediate.is_some_and(|(current, _)| current == id) {
            self.dispatching = true;
            self.immediate.take().map(|(_, action)| action)
        } else {
            None
        }
    }
    pub fn cancel(&mut self, id: Uuid) -> bool {
        if self.state.pending.as_ref().is_some_and(|p| p.id == id) {
            self.state.pending = None;
            true
        } else {
            false
        }
    }
    pub fn take_due(&mut self, id: Uuid, now: OffsetDateTime) -> Option<PowerAction> {
        if self
            .state
            .pending
            .as_ref()
            .is_some_and(|p| p.id == id && p.due_at <= now)
        {
            self.dispatching = true;
            self.state.pending.take().map(|p| p.action)
        } else {
            None
        }
    }
    pub fn failed(&mut self, message: String) {
        self.dispatching = false;
        self.state.last_error = Some(message);
    }
    pub fn clear(&mut self) {
        self.stopping = true;
        self.state.pending = None;
        self.immediate = None;
        self.dispatching = false;
    }
    pub fn dispatch_completed(&mut self) {
        self.dispatching = false;
    }
    pub fn abandon_immediate(&mut self, id: Uuid) {
        if self.immediate.is_some_and(|(current, _)| current == id) {
            self.immediate = None;
        }
    }
    fn available(&self) -> Result<(), PowerError> {
        if self.stopping {
            return Err(PowerError::Unavailable);
        }
        if self.state.pending.is_some() || self.immediate.is_some() || self.dispatching {
            Err(PowerError::Busy)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exit_is_atomic_with_reservation_and_never_accepts_a_timer_after_shutdown() {
        let now = OffsetDateTime::UNIX_EPOCH;
        let mut scheduler = PowerScheduler::default();
        let pending = scheduler
            .schedule(PowerAction::Lock, 3, now, true, true)
            .unwrap();
        assert!(!scheduler.begin_exit());
        scheduler.cancel(pending.id);
        let id = scheduler
            .prepare_immediate(PowerAction::Lock, true, true)
            .unwrap();
        assert!(!scheduler.begin_exit());
        scheduler.take_immediate(id);
        assert!(!scheduler.begin_exit());
        scheduler.dispatch_completed();
        assert!(scheduler.begin_exit());
        assert!(
            scheduler
                .schedule(PowerAction::Lock, 3, now, true, true)
                .is_err()
        );
        assert!(
            scheduler
                .prepare_immediate(PowerAction::Lock, true, true)
                .is_err()
        );
        scheduler.clear();
        assert!(
            scheduler
                .schedule(PowerAction::Lock, 3, now, true, true)
                .is_err()
        );
    }
    #[test]
    fn validation_cancellation_and_stale_timer_cannot_dispatch() {
        let now = OffsetDateTime::UNIX_EPOCH;
        let mut s = PowerScheduler::default();
        assert!(matches!(
            s.schedule(PowerAction::Shutdown, 9, now, true, true),
            Err(PowerError::InvalidDelay)
        ));
        assert!(matches!(
            s.schedule(PowerAction::Sleep, 3, now, false, true),
            Err(PowerError::Unavailable)
        ));
        let p = s
            .schedule(PowerAction::Shutdown, 10, now, true, true)
            .unwrap();
        assert!(matches!(
            s.prepare_immediate(PowerAction::Lock, true, true),
            Err(PowerError::Busy)
        ));
        assert!(s.take_due(p.id, now + Duration::seconds(9)).is_none());
        assert!(s.cancel(p.id));
        let next = s
            .schedule(PowerAction::Restart, 10, now, true, true)
            .unwrap();
        assert!(s.take_due(p.id, now + Duration::seconds(10)).is_none());
        assert_eq!(
            s.take_due(next.id, now + Duration::seconds(10)),
            Some(PowerAction::Restart)
        );
        assert!(s.take_due(next.id, now + Duration::seconds(10)).is_none());
        s.dispatch_completed();
        assert!(matches!(
            s.prepare_immediate(PowerAction::Restart, true, true),
            Err(PowerError::InvalidDelay)
        ));
        let id = s.prepare_immediate(PowerAction::Lock, true, true).unwrap();
        assert_eq!(s.take_immediate(id), Some(PowerAction::Lock));
        assert!(s.take_immediate(id).is_none());
    }
}
