use crate::audio::AudioNotice;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

/// One bounded sequence across all features and clients. No UI/runtime dependency.
type Observer = Arc<dyn Fn(&AudioNotice) + Send + Sync>;
#[derive(Default)]
struct State {
    sequence: u64,
    history: VecDeque<AudioNotice>,
    observer: Option<Observer>,
}
#[derive(Clone, Default)]
pub struct ActivityFeed(Arc<Mutex<State>>);
impl ActivityFeed {
    pub fn publish(&self, mut notice: AudioNotice) -> AudioNotice {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.sequence += 1;
        notice.sequence = state.sequence;
        if state.history.len() == 30 {
            state.history.pop_front();
        }
        state.history.push_back(notice.clone());
        let observer = state.observer.clone();
        drop(state);
        if let Some(observer) = observer {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| observer(&notice)));
        }
        notice
    }
    pub fn recent(&self) -> Vec<AudioNotice> {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .history
            .iter()
            .rev()
            .cloned()
            .collect()
    }
    pub fn observe(&self, observer: impl Fn(&AudioNotice) + Send + Sync + 'static) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).observer = Some(Arc::new(observer));
    }
}
