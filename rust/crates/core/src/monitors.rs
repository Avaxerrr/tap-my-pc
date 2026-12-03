use crate::{activity::ActivityFeed, audio::AudioNotice};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorStatus {
    pub id: String,
    pub name: String,
    pub brightness: Option<i32>,
    pub can_set_brightness: bool,
    pub can_set_power: bool,
    pub is_on: Option<bool>,
    pub message: Option<String>,
}
#[derive(Debug)]
pub enum MonitorError {
    InvalidRequest,
    Unavailable,
    Busy,
    TimedOut,
    Failed(String),
}
pub trait MonitorController {
    fn list(&mut self) -> Result<Vec<MonitorStatus>, MonitorError>;
    fn set_brightness(&mut self, id: &str, brightness: i32) -> Result<(), MonitorError>;
    fn set_power(&mut self, id: &str, enabled: bool) -> Result<(), MonitorError>;
    /// Remembered off-state may keep a wake control visible, but cannot confirm a write.
    fn power_state_confirmed(&self, _id: &str) -> bool {
        true
    }
}
pub enum Change {
    Brightness(i32),
    Power(bool),
}
pub fn change(
    controller: &mut impl MonitorController,
    activity: &ActivityFeed,
    id: &str,
    change: Change,
    at: impl Fn() -> String,
) -> Result<AudioNotice, MonitorError> {
    if id.is_empty()
        || id.len() > 2048
        || id.contains('\0')
        || matches!(change, Change::Brightness(value) if !(0..=100).contains(&value))
    {
        return Err(MonitorError::InvalidRequest);
    }
    let monitor = controller
        .list()?
        .into_iter()
        .find(|m| m.id == id)
        .ok_or(MonitorError::InvalidRequest)?;
    let title = match change {
        Change::Brightness(_) if monitor.can_set_brightness => "Brightness",
        Change::Power(_) if monitor.can_set_power => "Monitor power",
        _ => return Err(MonitorError::Unavailable),
    };
    let notice = |message: String, phase: &str| AudioNotice {
        sequence: 0,
        title: title.into(),
        message,
        phase: phase.into(),
        at: at(),
        audio: None,
        due_at: None,
    };
    activity.publish(notice(format!("Updating {}…", monitor.name), "Running"));
    let result = match change {
        Change::Brightness(value) => controller.set_brightness(id, value),
        Change::Power(enabled) => controller.set_power(id, enabled),
    };
    if let Err(error) = result {
        activity.publish(notice(
            format!(
                "{} could not be updated. Refresh devices and check its controls.",
                monitor.name
            ),
            "Failed",
        ));
        return Err(error);
    }
    // A submitted DDC command does not prove that the hardware changed.
    let confirmed = controller
        .list()
        .ok()
        .and_then(|items| items.into_iter().find(|m| m.id == id))
        .is_some_and(|m| match change {
            Change::Brightness(value) => m.brightness == Some(value),
            Change::Power(enabled) => {
                m.is_on == Some(enabled) && controller.power_state_confirmed(id)
            }
        });
    Ok(activity.publish(notice(
        format!(
            "{}: {}",
            monitor.name,
            if confirmed {
                "updated"
            } else {
                "change requested"
            }
        ),
        if confirmed { "Succeeded" } else { "Requested" },
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remembered_off_state_keeps_a_wake_control_without_claiming_hardware_confirmation() {
        struct Remembered;
        impl MonitorController for Remembered {
            fn list(&mut self) -> Result<Vec<MonitorStatus>, MonitorError> {
                Ok(vec![MonitorStatus {
                    id: "one".into(),
                    name: "Panel".into(),
                    brightness: None,
                    can_set_brightness: false,
                    can_set_power: true,
                    is_on: Some(false),
                    message: None,
                }])
            }
            fn set_brightness(&mut self, _: &str, _: i32) -> Result<(), MonitorError> {
                Err(MonitorError::Unavailable)
            }
            fn set_power(&mut self, _: &str, _: bool) -> Result<(), MonitorError> {
                Ok(())
            }
            fn power_state_confirmed(&self, _: &str) -> bool {
                false
            }
        }
        let notice = change(
            &mut Remembered,
            &ActivityFeed::default(),
            "one",
            Change::Power(false),
            String::new,
        )
        .unwrap();
        assert_eq!(notice.phase, "Requested");
    }
    struct Fake {
        lists: usize,
        writes: usize,
        fail_readback: bool,
    }
    impl MonitorController for Fake {
        fn list(&mut self) -> Result<Vec<MonitorStatus>, MonitorError> {
            self.lists += 1;
            if self.fail_readback && self.writes > 0 {
                return Err(MonitorError::Unavailable);
            }
            Ok(vec![MonitorStatus {
                id: "one".into(),
                name: "Panel".into(),
                brightness: Some(50),
                can_set_brightness: true,
                can_set_power: false,
                is_on: None,
                message: None,
            }])
        }
        fn set_brightness(&mut self, _: &str, _: i32) -> Result<(), MonitorError> {
            self.writes += 1;
            Ok(())
        }
        fn set_power(&mut self, _: &str, _: bool) -> Result<(), MonitorError> {
            self.writes += 1;
            Ok(())
        }
    }
    #[test]
    fn validation_and_device_capabilities_precede_mutation_and_activity() {
        let mut fake = Fake {
            lists: 0,
            writes: 0,
            fail_readback: false,
        };
        let activity = ActivityFeed::default();
        assert!(matches!(
            change(
                &mut fake,
                &activity,
                "one",
                Change::Brightness(101),
                String::new
            ),
            Err(MonitorError::InvalidRequest)
        ));
        assert_eq!(fake.lists, 0);
        assert!(matches!(
            change(
                &mut fake,
                &activity,
                "unknown",
                Change::Brightness(50),
                String::new
            ),
            Err(MonitorError::InvalidRequest)
        ));
        assert!(matches!(
            change(
                &mut fake,
                &activity,
                "one",
                Change::Power(false),
                String::new
            ),
            Err(MonitorError::Unavailable)
        ));
        assert_eq!(fake.writes, 0);
        assert!(activity.recent().is_empty());
    }
    #[test]
    fn failed_or_different_readback_never_asserts_hardware_completion() {
        let activity = ActivityFeed::default();
        let mut fake = Fake {
            lists: 0,
            writes: 0,
            fail_readback: false,
        };
        assert_eq!(
            change(
                &mut fake,
                &activity,
                "one",
                Change::Brightness(50),
                String::new
            )
            .unwrap()
            .phase,
            "Succeeded"
        );
        assert_eq!(
            change(
                &mut fake,
                &activity,
                "one",
                Change::Brightness(40),
                String::new
            )
            .unwrap()
            .phase,
            "Requested"
        );
        fake.fail_readback = true;
        fake.writes = 0;
        assert_eq!(
            change(
                &mut fake,
                &activity,
                "one",
                Change::Brightness(40),
                String::new
            )
            .unwrap()
            .phase,
            "Requested"
        );
        assert_eq!(activity.recent()[1].phase, "Running");
    }
}
