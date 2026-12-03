//! Untrusted location hints, restricted to the active trusted LAN interface.
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use std::net::{IpAddr, SocketAddrV4};

#[derive(Clone, PartialEq, Eq)]
pub struct Identity {
    pub certificate_fingerprint: String,
    pub key_pin: String,
    pub pc_name: String,
}
impl Identity {
    fn service(&self, endpoint: SocketAddrV4) -> Result<ServiceInfo, String> {
        let ip = *endpoint.ip();
        if ip.is_loopback()
            || ip.is_unspecified()
            || ip.is_multicast()
            || ip.is_broadcast()
            || endpoint.port() < 1024
            || [&self.certificate_fingerprint, &self.key_pin]
                .iter()
                .any(|v| v.len() != 64 || !v.bytes().all(|c| c.is_ascii_hexdigit()))
            || self.pc_name.is_empty()
            || self.pc_name.len() > 240
            || self.pc_name.chars().any(char::is_control)
        {
            return Err("Invalid discovery identity or LAN endpoint".into());
        }
        let suffix = ip.to_string().replace('.', "-");
        let name = format!(
            "TapMyPC-{}-{suffix}-{}",
            &self.certificate_fingerprint[..12],
            endpoint.port()
        );
        let hostname = format!(
            "tapmypc-{}-{suffix}.local.",
            &self.certificate_fingerprint[..12]
        );
        let properties = [
            ("v", "1"),
            ("fp", self.certificate_fingerprint.as_str()),
            ("pk", self.key_pin.as_str()),
            ("name", self.pc_name.as_str()),
        ];
        let mut service = ServiceInfo::new(
            "_tapmypc._tcp.local.",
            &name,
            &hostname,
            ip.to_string(),
            endpoint.port(),
            &properties[..],
        )
        .map_err(|e| e.to_string())?;
        // No address auto-detection: never add Tailscale or unrelated adapters.
        service.set_interfaces(vec![IfKind::Addr(IpAddr::V4(ip))]);
        Ok(service)
    }
}
pub struct Advertisement {
    pub identity: Identity,
    pub endpoint: SocketAddrV4,
    daemon: ServiceDaemon,
}
impl Advertisement {
    pub fn start(identity: &Identity, endpoint: SocketAddrV4) -> Result<Self, String> {
        let service = identity.service(endpoint)?;
        let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
        // Own shutdown immediately, including any setup-error path.
        let result = Self {
            endpoint,
            daemon,
            identity: identity.clone(),
        };
        result
            .daemon
            .disable_interface(IfKind::All)
            .map_err(|e| e.to_string())?;
        result
            .daemon
            .enable_interface(IfKind::Addr(IpAddr::V4(*endpoint.ip())))
            .map_err(|e| e.to_string())?;
        result
            .daemon
            .accept_unsolicited(false)
            .map_err(|e| e.to_string())?;
        result.daemon.register(service).map_err(|e| e.to_string())?;
        Ok(result)
    }
    pub async fn stop(self) {
        if let Ok(done) = self.daemon.shutdown() {
            // A bounded join during rebind/shutdown; no blocking on the network loop.
            let _ = tokio::task::spawn_blocking(move || {
                done.recv_timeout(std::time::Duration::from_secs(2))
            })
            .await;
        }
    }
}
impl Drop for Advertisement {
    fn drop(&mut self) {
        // The daemon sends goodbye records and releases its sockets before exit.
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    #[test]
    fn metadata_preserves_android_contract_and_only_selected_address() {
        let identity = Identity {
            certificate_fingerprint: "A".repeat(64),
            key_pin: "B".repeat(64),
            pc_name: "Fixture PC".into(),
        };
        let endpoint = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 42), 45832);
        let info = identity.service(endpoint).unwrap();
        assert_eq!(info.get_type(), "_tapmypc._tcp.local.");
        assert_eq!(info.get_port(), 45832);
        assert_eq!(info.get_addresses().len(), 1);
        assert!(info.get_addresses().contains(&IpAddr::V4(*endpoint.ip())));
        assert_eq!(info.get_property_val_str("v"), Some("1"));
        assert_eq!(
            info.get_property_val_str("fp"),
            Some(identity.certificate_fingerprint.as_str())
        );
        assert_eq!(
            info.get_property_val_str("pk"),
            Some(identity.key_pin.as_str())
        );
        assert_eq!(info.get_properties().len(), 4);
        assert!(!info.is_addr_auto());
        assert!(
            identity
                .service(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 45832))
                .is_err()
        );
        assert_ne!(
            info.get_fullname(),
            identity
                .service(SocketAddrV4::new(*endpoint.ip(), 45833))
                .unwrap()
                .get_fullname()
        );
    }
    #[test]
    fn isolated_loopback_daemon_releases_its_thread_and_sockets() {
        let reserve = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = reserve.local_addr().unwrap().port();
        drop(reserve);
        let daemon = ServiceDaemon::new_with_port(port).unwrap();
        daemon.disable_interface(IfKind::All).unwrap();
        daemon.enable_interface(IfKind::LoopbackV4).unwrap();
        let mut service = ServiceInfo::new(
            "_tapmypc._tcp.local.",
            "TapMyPC isolated loopback fixture",
            "tapmypc-fixture.local.",
            "127.0.0.1",
            45832,
            &[("v", "1")][..],
        )
        .unwrap();
        service.set_interfaces(vec![IfKind::LoopbackV4]);
        daemon.register(service).unwrap();
        assert!(matches!(
            daemon
                .shutdown()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(3)),
            Ok(mdns_sd::DaemonStatus::Shutdown)
        ));
        // Exclusive rebind is OS-dependent with mDNS reuse; successful daemon exit is the ownership assertion.
    }
}
