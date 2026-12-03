//! Exact, journaled firewall ownership. Display names and executable paths alone never authorize removal.
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    net::Ipv4Addr,
    path::Path,
};

pub const GROUP: &str = "TapMyPC managed firewall v1";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Rule {
    pub name: String,
    pub program: String,
    pub adapter: String,
    pub address: String,
    pub port: u16,
    pub profile: i32,
    #[serde(default)]
    pub network_key: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
}
#[derive(Clone, Default)]
pub struct Scope {
    pub enabled: bool,
    pub direction: i32,
    pub action: i32,
    pub profiles: i32,
    pub protocol: i32,
    pub program: String,
    pub service: String,
    pub interface_types: String,
    pub interfaces: Vec<String>,
    pub local_addresses: String,
    pub remote_addresses: String,
    pub local_ports: String,
    pub remote_ports: String,
    pub edge_traversal: bool,
}
impl Scope {
    pub fn applies(&self, target: &Rule) -> bool {
        self.enabled
            && self.direction == 1
            && self.profiles & target.profile != 0
            && matches!(self.protocol, 6 | 256)
            && (self.program.is_empty() || self.program.eq_ignore_ascii_case(&target.program))
            && (self.service.is_empty() || self.service == "*")
            && (self.interfaces.is_empty()
                || self
                    .interfaces
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(&target.adapter)))
            && (self.protocol == 256 || includes_port(&self.local_ports, target.port))
            && includes_address(&self.local_addresses, &target.address)
    }
    pub fn allows_local_subnet(&self) -> bool {
        self.action == 1
            && !self.program.is_empty()
            && self
                .remote_addresses
                .split(',')
                .any(|a| a.trim() == "*" || a.trim().eq_ignore_ascii_case("LocalSubnet"))
            && matches!(self.remote_ports.as_str(), "" | "*")
            && self.interface_types.eq_ignore_ascii_case("All")
    }
}
impl Rule {
    pub fn same_listener(&self, other: &Self) -> bool {
        self.program.eq_ignore_ascii_case(&other.program)
            && self.adapter == other.adapter
            && self.address == other.address
            && self.port == other.port
            && self.profile == other.profile
            && self.network_key == other.network_key
            && self.session_id == other.session_id
    }
    pub fn owns(&self, name: &str, group: &str, description: &str, scope: &Scope) -> bool {
        !scope.edge_traversal
            && name == self.name
            && group == GROUP
            && description == format!("TapMyPC-owned-v1:{}", self.name)
            && scope.direction == 1
            && scope.action == 1
            && scope.protocol == 6
            && scope.profiles == self.profile
            && scope.program.eq_ignore_ascii_case(&self.program)
            && scope.service.is_empty()
            && scope.interface_types.eq_ignore_ascii_case("All")
            && scope.interfaces == [self.adapter.clone()]
            && (scope.local_addresses == self.address
                || scope.local_addresses == format!("{}/255.255.255.255", self.address))
            && scope.local_ports == self.port.to_string()
            && scope.remote_addresses.eq_ignore_ascii_case("LocalSubnet")
            && matches!(scope.remote_ports.as_str(), "" | "*")
    }
}
pub fn includes_port(value: &str, port: u16) -> bool {
    value.is_empty() || value == "*" || value.split(',').any(|s| {
        let (first, last) = s.trim().split_once('-').map_or((s.trim(), s.trim()), |v| v);
        matches!((first.trim().parse::<u16>(), last.trim().parse::<u16>()), (Ok(a), Ok(b)) if a <= port && port <= b)
    })
}
pub fn includes_address(value: &str, address: &str) -> bool {
    let Ok(candidate) = address.parse::<Ipv4Addr>().map(u32::from) else {
        return false;
    };
    value.split(',').any(|entry| {
        let entry = entry.trim();
        if entry == "*" { return true; }
        if let Some((a, b)) = entry.split_once('-') {
            return matches!((a.trim().parse::<Ipv4Addr>(), b.trim().parse::<Ipv4Addr>()), (Ok(a),Ok(b)) if u32::from(a) <= candidate && candidate <= u32::from(b));
        }
        let (host, suffix) = entry.split_once('/').map_or((entry, None), |(h,s)| (h,Some(s)));
        let Ok(host) = host.trim().parse::<Ipv4Addr>().map(u32::from) else { return false; };
        let mask = match suffix {
            None => u32::MAX,
            Some(suffix) => match suffix.parse::<u8>() {
                Ok(0) => 0,
                Ok(prefix @ 1..=32) => u32::MAX << (32-prefix),
                _ => match suffix.parse::<Ipv4Addr>() { Ok(mask) => u32::from(mask), Err(_) => return false },
            },
        };
        candidate & mask == host & mask
    })
}
pub fn decode(bytes: &[u8]) -> Result<Vec<Rule>, String> {
    if bytes.len() > 131072 {
        return Err("Firewall ownership journal exceeds bound".into());
    }
    let rules: Vec<Rule> =
        serde_json::from_slice(bytes).map_err(|_| "Firewall ownership journal is invalid")?;
    if rules.len() > 128
        || rules.iter().any(|r| {
            !r.name.starts_with("TapMyPC managed (")
                || r.program.trim().is_empty()
                || r.adapter.trim().is_empty()
                || r.address.parse::<Ipv4Addr>().is_err()
                || r.port < 1024
                || !matches!(r.profile, 1 | 2 | 4)
        })
    {
        return Err("Firewall ownership journal has invalid scope".into());
    }
    Ok(rules)
}
pub fn load(directory: &Path) -> Result<Vec<Rule>, String> {
    let mut file = match std::fs::File::open(directory.join("firewall-rules.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("Cannot read firewall ownership journal".into()),
    };
    let mut bytes = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take(131073)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read firewall ownership journal")?;
    decode(&bytes)
}
pub fn save(directory: &Path, rules: &[Rule]) -> Result<(), String> {
    let bytes =
        serde_json::to_vec_pretty(rules).map_err(|_| "Cannot encode firewall ownership journal")?;
    decode(&bytes)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)
        .map_err(|_| "Cannot stage firewall ownership journal")?;
    file.write_all(&bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| "Cannot flush firewall ownership journal")?;
    file.persist(directory.join("firewall-rules.json"))
        .map_err(|_| "Cannot publish firewall ownership journal")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evidence_requires_executable_and_ownership_requires_the_entire_record() {
        let target = Rule {
            name: "TapMyPC managed (fixture) 123".into(),
            program: r"C:\fixture\TapMyPC.exe".into(),
            adapter: "Ethernet".into(),
            address: "192.168.1.2".into(),
            port: 45831,
            profile: 2,
            network_key: None,
            session_id: None,
        };
        let mut scope = Scope {
            enabled: true,
            direction: 1,
            action: 1,
            profiles: 2,
            protocol: 6,
            program: target.program.clone(),
            interface_types: "All".into(),
            interfaces: vec![target.adapter.clone()],
            local_addresses: target.address.clone(),
            remote_addresses: "LocalSubnet".into(),
            local_ports: "45831".into(),
            remote_ports: "*".into(),
            ..Scope::default()
        };
        assert!(scope.applies(&target) && scope.allows_local_subnet());
        let marker = format!("TapMyPC-owned-v1:{}", target.name);
        assert!(target.owns(&target.name, GROUP, &marker, &scope));
        let mut equivalent = target.clone();
        equivalent.name = "TapMyPC managed (different serializer)".into();
        assert!(target.same_listener(&equivalent));
        equivalent.session_id = Some("another-public-session".into());
        assert!(!target.same_listener(&equivalent));
        scope.enabled = false;
        assert!(target.owns(&target.name, GROUP, &marker, &scope));
        scope.edge_traversal = true;
        assert!(!target.owns(&target.name, GROUP, &marker, &scope));
        scope.edge_traversal = false;
        scope.program.clear();
        assert!(!scope.allows_local_subnet());
        assert!(!target.owns(&target.name, GROUP, &marker, &scope));
        scope.program = target.program.clone();
        scope.service = "some-service".into();
        assert!(!scope.applies(&target));
        scope.service.clear();
        scope.remote_ports = "443".into();
        assert!(!scope.allows_local_subnet());
        assert!(includes_port("80, 45800-45900", 45831));
        assert!(!includes_port("443,invalid", 45831));
        for address in [
            "192.168.1.0/24",
            "192.168.1.0/255.255.255.0",
            "192.168.1.1-192.168.1.10",
            "*",
        ] {
            assert!(includes_address(address, "192.168.1.2"));
        }
        assert!(!includes_address("192.168.2.0/24", "192.168.1.2"));
        assert!(!includes_address("::1", "192.168.1.2"));
        let root = tempfile::tempdir().unwrap();
        save(root.path(), std::slice::from_ref(&target)).unwrap();
        assert_eq!(load(root.path()).unwrap(), vec![target]);
        std::fs::write(root.path().join("firewall-rules.json"), b"corrupt").unwrap();
        assert!(load(root.path()).is_err());
    }
}
