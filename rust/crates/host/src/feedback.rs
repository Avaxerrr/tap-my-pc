//! Wake only for scheduler changes and the final ten seconds; never render egui here.
pub struct Countdown(tokio::task::JoinHandle<()>);
impl Countdown {
    pub fn start(
        power: crate::power::PowerHandle,
        credentials: crate::pairing::Credentials,
        ui: crate::platform::windows_tray::UiDispatcher,
    ) -> Self {
        let mut changed = power.subscribe();
        Self(tokio::spawn(async move {
            loop {
                let pending = power.state().pending;
                let wait = if let Some(pending) = pending {
                    let remaining = pending.due_at - time::OffsetDateTime::now_utc();
                    if remaining > time::Duration::ZERO
                        && remaining <= time::Duration::seconds(10)
                        && credentials.show_notifications().await
                    {
                        ui.countdown(Some(crate::platform::windows_countdown::State {
                            id: pending.id,
                            action: format!("{:?}", pending.action),
                            seconds: ((remaining.whole_milliseconds() + 999) / 1000).max(1),
                            appearance: credentials.appearance().await,
                            notice: None,
                        }));
                    } else {
                        ui.countdown(None);
                    }
                    Some(if remaining > time::Duration::seconds(10) {
                        (remaining - time::Duration::seconds(10)).unsigned_abs()
                    } else {
                        std::time::Duration::from_secs(1)
                    })
                } else {
                    ui.countdown(None);
                    None
                };
                let timer = async {
                    if let Some(wait) = wait {
                        tokio::time::sleep(wait).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                };
                tokio::select! { _ = timer => {}, result = changed.changed() => { if result.is_err() { break; } } }
            }
        }))
    }
    pub async fn shutdown(mut self) {
        self.0.abort();
        let _ = (&mut self.0).await;
    }
}
impl Drop for Countdown {
    fn drop(&mut self) {
        self.0.abort();
    }
}
