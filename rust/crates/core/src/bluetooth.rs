use serde::Serialize;
pub const SERVICE: &str = "8cf69287-4d5e-47f1-97c8-0a4ec3b5d290";
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RadioStatus {
    pub available: bool,
    pub can_control: bool,
    pub state: String,
    pub message: Option<String>,
}
impl Default for RadioStatus {
    fn default() -> Self {
        Self {
            available: false,
            can_control: false,
            state: "Unavailable".into(),
            message: Some("Bluetooth status is unavailable.".into()),
        }
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub available: bool,
    pub address: Option<String>,
    pub service_id: String,
    pub message: Option<String>,
}
impl Default for ConnectionInfo {
    fn default() -> Self {
        Self {
            available: false,
            address: None,
            service_id: SERVICE.into(),
            message: Some("Bluetooth transport is stopped.".into()),
        }
    }
}
