use serde::{Deserialize, Serialize};
use uuid::Uuid;
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct HostPreferences {
    pub address: String,
    pub port: u16,
    pub show_notifications: bool,
    pub connections_enabled: bool,
    pub tailscale_enabled: bool,
    pub bluetooth_enabled: bool,
}
impl Default for HostPreferences {
    fn default() -> Self {
        Self {
            address: "auto".into(),
            port: 45831,
            show_notifications: true,
            connections_enabled: true,
            tailscale_enabled: false,
            bluetooth_enabled: true,
        }
    }
}
impl HostPreferences {
    pub fn valid(&self) -> bool {
        self.port >= 1024
            && (self.address == "auto" || self.address.parse::<std::net::Ipv4Addr>().is_ok())
    }
}
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Theme {
    Dark,
    Light,
    Midnight,
    Forest,
    Plum,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Accent {
    Blue,
    Mint,
    Purple,
    Teal,
    Amber,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct Appearance {
    pub theme: Theme,
    pub accent: Accent,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            accent: Accent::Blue,
        }
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum ShortcutKind {
    App,
    Website,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct Shortcut {
    pub id: Uuid,
    pub name: String,
    pub kind: ShortcutKind,
    pub target: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutSummary {
    pub id: Uuid,
    pub name: String,
    pub kind: ShortcutKind,
}
impl Shortcut {
    pub fn valid(&self) -> bool {
        if self.id.is_nil()
            || self.name.trim().is_empty()
            || self.name.encode_utf16().count() > 60
            || self.name.chars().any(char::is_control)
            || self.target.is_empty()
            || self.target.encode_utf16().count() > 2048
            || self.target.contains('\0')
        {
            return false;
        }
        if self.kind == ShortcutKind::Website {
            url::Url::parse(&self.target).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.has_host()
                    && url.username().is_empty()
                    && url.password().is_none()
            })
        } else {
            true
        }
    }
}
