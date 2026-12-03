use serde::Deserialize;
use std::{ffi::OsStr, io::Read};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FixtureConfig {
    #[serde(default)]
    pub identity_fixture: bool,
    #[serde(default)]
    pub new_identity_name: Option<String>,
    #[serde(default)]
    pub viewer_audio: bool,
    #[serde(default)]
    pub simulated_viewer_audio: bool,
    #[serde(default)]
    pub viewer_port: Option<u16>,
    #[serde(default)]
    pub discovery: bool,
    #[serde(default)]
    pub windows_monitors: bool,
    #[serde(default)]
    pub use_saved_preferences: bool,
    #[serde(default)]
    pub network: crate::network::Options,
    #[serde(default)]
    pub tray: bool,
    #[serde(default)]
    pub windows_controls: bool,
    #[serde(default)]
    pub simulated_controls: bool,
    #[serde(default)]
    pub windows_audio: bool,
    #[serde(default)]
    pub pairing_directory: Option<std::path::PathBuf>,
    #[serde(default)]
    pub initialize_pairing: bool,
    pub fixture_only: bool,
    pub certificate_thumbprint: String,
    #[serde(default)]
    pub token_hash: Option<String>,
    pub run_seconds: u64,
}

impl FixtureConfig {
    pub fn load(path: &OsStr) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(4097)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 4096 {
            return Err("Fixture config exceeds size limit".into());
        }
        let config: Self = serde_json::from_slice(&bytes)?;
        if !config.fixture_only
            || !(5..=300).contains(&config.run_seconds)
            || config.certificate_thumbprint.len() != 40
            || !config
                .certificate_thumbprint
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        {
            return Err("Invalid isolated fixture configuration".into());
        }
        if config.pairing_directory.is_some() == config.token_hash.is_some()
            || (config.initialize_pairing && config.pairing_directory.is_none())
        {
            return Err("Select either isolated pairing storage or a fixture hash".into());
        }
        if config.identity_fixture && config.pairing_directory.is_none() {
            return Err("Bound identity fixture requires isolated pairing storage".into());
        }
        if config.windows_controls && config.simulated_controls {
            return Err("Choose real or simulated Windows controls".into());
        }
        if config.viewer_audio && config.simulated_viewer_audio
            || (config.viewer_audio || config.simulated_viewer_audio)
                && config.viewer_port.is_none()
        {
            return Err("Choose one viewer-audio source with a viewer backend".into());
        }
        if config.viewer_port.is_some_and(|port| port < 1024) {
            return Err("Invalid fixed loopback viewer port".into());
        }
        if config.network.port < 1024
            || (config.network.selected != "auto"
                && config
                    .network
                    .selected
                    .parse::<std::net::Ipv4Addr>()
                    .is_err())
        {
            return Err("Invalid network options".into());
        }
        Ok(config)
    }
}
