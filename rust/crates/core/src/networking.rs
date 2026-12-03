use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Profile {
    Private,
    Domain,
    Public,
    Unknown,
    Tailscale,
    Loopback,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkAddress {
    pub address: Ipv4Addr,
    pub name: String,
    pub adapter_id: String,
    pub is_wifi: bool,
    pub has_gateway: bool,
    pub is_tailscale: bool,
    pub is_virtual: bool,
    pub adapter_kind: Option<String>,
    pub profile: Profile,
    pub network_key: Option<String>,
    pub wake_on_lan: Option<WakeInfo>,
}
impl NetworkAddress {
    pub fn eligible(&self, grant: Option<&str>) -> bool {
        matches!(self.profile, Profile::Private | Profile::Domain)
            || (self.profile == Profile::Public
                && self
                    .network_key
                    .as_deref()
                    .is_some_and(|key| Some(key) == grant))
    }
}
pub fn is_tailscale(address: Ipv4Addr, name: &str, description: &str) -> bool {
    let bytes = address.octets();
    bytes[0] == 100
        && (64..=127).contains(&bytes[1])
        && (name.eq_ignore_ascii_case("tailscale")
            || description.eq_ignore_ascii_case("tailscale")
            || description.eq_ignore_ascii_case("tailscale tunnel"))
}
pub fn select(
    selected: &str,
    available: &[NetworkAddress],
    grant: Option<&str>,
) -> Result<Ipv4Addr, &'static str> {
    if selected == "127.0.0.1" {
        return Ok(Ipv4Addr::LOCALHOST);
    }
    if let Some(manual) = available
        .iter()
        .find(|a| !a.is_tailscale && a.address.to_string() == selected)
    {
        return if manual.eligible(grant) {
            Ok(manual.address)
        } else {
            Err("Selected network requires approval")
        };
    }
    let mut candidates: Vec<_> = available
        .iter()
        .filter(|a| !a.is_tailscale && a.eligible(grant))
        .collect();
    candidates.sort_by_key(|a| {
        (
            a.is_virtual,
            !a.has_gateway,
            a.is_wifi,
            a.name.to_lowercase(),
            a.address.to_string(),
        )
    });
    candidates
        .first()
        .map(|a| a.address)
        .ok_or("No eligible LAN address")
}
pub fn recovery_candidates(
    selected: &str,
    available: &[NetworkAddress],
    grant: Option<&str>,
) -> Vec<String> {
    if selected == "127.0.0.1"
        || selected != "auto" && available.iter().any(|a| a.address.to_string() == selected)
    {
        return vec![];
    }
    let mut candidates: Vec<_> = available
        .iter()
        .filter(|a| {
            !a.is_tailscale && !a.is_virtual && a.eligible(grant) && a.adapter_kind.is_some()
        })
        .collect();
    candidates.sort_by_key(|a| {
        (
            !a.has_gateway,
            a.is_wifi,
            a.name.to_lowercase(),
            a.address.to_string(),
        )
    });
    let mut result = vec![];
    for a in candidates {
        let value = a.address.to_string();
        if !result.contains(&value) {
            result.push(value);
        }
        if result.len() == 3 {
            break;
        }
    }
    result
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WakeInfo {
    pub mac: String,
    pub destination: Ipv4Addr,
    pub port: u16,
}
impl WakeInfo {
    pub fn from_adapter(address: Ipv4Addr, prefix: u8, mac: &[u8]) -> Option<Self> {
        if address.is_loopback()
            || !(1..=30).contains(&prefix)
            || mac.len() != 6
            || mac[0] & 1 != 0
            || mac.iter().all(|b| *b == 0)
        {
            return None;
        }
        Some(Self {
            mac: mac
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(":"),
            destination: (u32::from(address) | (u32::MAX >> prefix)).into(),
            port: 9,
        })
    }
}
pub fn magic_packet(text: &str) -> Result<[u8; 102], &'static str> {
    let normalized: String = text.chars().filter(|c| !matches!(c, ':' | '-')).collect();
    if normalized.len() != 12 || !normalized.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Enter a six-byte MAC address");
    }
    let mut mac = [0u8; 6];
    for (i, b) in mac.iter_mut().enumerate() {
        *b = u8::from_str_radix(&normalized[i * 2..i * 2 + 2], 16).map_err(|_| "Invalid MAC")?;
    }
    if mac[0] & 1 != 0 || mac.iter().all(|b| *b == 0) {
        return Err("MAC must be a nonzero unicast address");
    }
    let mut packet = [0xff; 102];
    for chunk in packet[6..].chunks_mut(6) {
        chunk.copy_from_slice(&mac);
    }
    Ok(packet)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn adapter(ip: &str, name: &str, wifi: bool, profile: Profile) -> NetworkAddress {
        NetworkAddress {
            address: ip.parse().unwrap(),
            name: name.into(),
            adapter_id: name.into(),
            is_wifi: wifi,
            has_gateway: true,
            is_tailscale: false,
            is_virtual: false,
            adapter_kind: Some(if wifi { "wifi" } else { "ethernet" }.into()),
            profile,
            network_key: None,
            wake_on_lan: None,
        }
    }
    #[test]
    fn ranking_public_identity_and_fallback_follow_policy() {
        let wifi = adapter("192.168.2.2", "Wi-Fi", true, Profile::Private);
        let mut cable = adapter("192.168.1.2", "Ethernet", false, Profile::Public);
        cable.network_key = Some("adapter/network".into());
        let available = vec![wifi, cable];
        assert_eq!(
            select("auto", &available, None).unwrap().to_string(),
            "192.168.2.2"
        );
        assert_eq!(
            select("auto", &available, Some("adapter/network"))
                .unwrap()
                .to_string(),
            "192.168.1.2"
        );
        assert!(select("192.168.1.2", &available, None).is_err());
        assert_eq!(
            select("missing", &available, None).unwrap().to_string(),
            "192.168.2.2"
        );
        assert_eq!(
            recovery_candidates("auto", &available, None),
            vec!["192.168.2.2"]
        );
        assert!(recovery_candidates("192.168.2.2", &available, None).is_empty());
        assert!(!is_tailscale(
            "100.64.0.1".parse().unwrap(),
            "Other VPN",
            "Other"
        ));
        assert!(is_tailscale(
            "100.64.0.1".parse().unwrap(),
            "Tailscale",
            "Other"
        ));
    }
    #[test]
    fn broadcast_and_packet_validation_are_bounded_and_deterministic() {
        let info =
            WakeInfo::from_adapter("192.168.7.23".parse().unwrap(), 24, &[0x02, 1, 2, 3, 4, 5])
                .unwrap();
        assert_eq!(info.destination.to_string(), "192.168.7.255");
        assert!(
            WakeInfo::from_adapter("192.168.7.23".parse().unwrap(), 31, &[0x02, 1, 2, 3, 4, 5])
                .is_none()
        );
        for invalid in [
            "00:00:00:00:00:00",
            "FF:FF:FF:FF:FF:FF",
            "01:22:33:44:55:66",
            "bad",
        ] {
            assert!(magic_packet(invalid).is_err());
        }
        let packet = magic_packet("02:01:02:03:04:05").unwrap();
        assert_eq!(&packet[..6], &[255; 6]);
        assert_eq!(&packet[96..], &[2, 1, 2, 3, 4, 5]);
    }
}
