use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub audio: bool,
    pub media: bool,
    pub display: bool,
    pub sleep: bool,
    pub hibernate: bool,
}

impl Capabilities {
    /// Scaffold advertises no native controls until their adapters exist.
    pub fn unavailable() -> Self {
        Self {
            audio: false,
            media: false,
            display: false,
            sleep: false,
            hibernate: false,
        }
    }
}
