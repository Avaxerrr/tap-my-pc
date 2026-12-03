use std::{collections::HashMap, net::Ipv4Addr};
use tapmypc_core::networking::{NetworkAddress, Profile, WakeInfo, is_tailscale};
use windows::Win32::{
    Foundation::ERROR_BUFFER_OVERFLOW,
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_DNS_SERVER, GetAdaptersAddresses,
            IP_ADAPTER_ADDRESSES_LH,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::{
        NetworkListManager::{INetworkListManager, NLM_ENUM_NETWORK_CONNECTED, NetworkListManager},
        WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS},
    },
    System::Com::{CLSCTX_ALL, CoCreateInstance},
};

/// Read-only native inventory. COM interfaces and aligned API buffers never escape.
pub fn read() -> Result<Vec<NetworkAddress>, String> {
    let _apartment =
        super::windows_audio::ComApartment::initialize().map_err(|_| "Network COM unavailable")?;
    let profiles = profiles().unwrap_or_default(); // Missing profile evidence stays Unknown.
    let mut size = 16384u32;
    for _ in 0..3 {
        if size > 1024 * 1024 {
            return Err("Adapter table exceeds bound".into());
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let result = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_DNS_SERVER,
                None,
                Some(first),
                &mut size,
            )
        };
        if result == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if result != 0 {
            return Err("Windows adapter inventory unavailable".into());
        }
        let mut result = vec![];
        let mut cursor = first;
        // SAFETY: Windows returned a successful adapter table inside our aligned
        // allocation. All linked pointers are consumed before releasing that buffer.
        unsafe {
            while !cursor.is_null() {
                let adapter = &*cursor;
                cursor = adapter.Next;
                if adapter.OperStatus != IfOperStatusUp || adapter.IfType == 24 {
                    continue;
                }
                let name = adapter.FriendlyName.to_string().unwrap_or_default();
                let description = adapter.Description.to_string().unwrap_or_default();
                let id = adapter
                    .AdapterName
                    .to_string()
                    .unwrap_or_default()
                    .trim_matches(['{', '}'])
                    .to_lowercase();
                let wifi = adapter.IfType == 71;
                let physical = matches!(adapter.IfType, 6 | 62 | 69 | 71 | 117);
                let virtual_adapter = matches!(adapter.IfType, 23 | 131)
                    || [
                        "virtual",
                        "hyper-v",
                        "wireguard",
                        "tap-windows",
                        "vpn",
                        "wintun",
                    ]
                    .iter()
                    .any(|marker| description.to_lowercase().contains(marker));
                let mut gateway = adapter.FirstGatewayAddress;
                let mut has_gateway = false;
                while !gateway.is_null() {
                    if ipv4((*gateway).Address).is_some_and(|ip| !ip.is_unspecified()) {
                        has_gateway = true;
                    }
                    gateway = (*gateway).Next;
                }
                let mut unicast = adapter.FirstUnicastAddress;
                while !unicast.is_null() {
                    let entry = &*unicast;
                    unicast = entry.Next;
                    let Some(address) = ipv4(entry.Address) else {
                        continue;
                    };
                    let tailscale = is_tailscale(address, &name, &description);
                    if !address.is_private() && !tailscale {
                        continue;
                    }
                    let (profile, key) = if tailscale {
                        (Profile::Tailscale, None)
                    } else {
                        profiles
                            .get(&id)
                            .cloned()
                            .unwrap_or((Profile::Unknown, None))
                    };
                    let mac =
                        &adapter.PhysicalAddress[..(adapter.PhysicalAddressLength as usize).min(8)];
                    result.push(NetworkAddress {
                        address,
                        name: name.clone(),
                        adapter_id: id.clone(),
                        is_wifi: wifi,
                        has_gateway,
                        is_tailscale: tailscale,
                        is_virtual: virtual_adapter,
                        adapter_kind: if physical && !tailscale {
                            Some(if wifi { "wifi" } else { "ethernet" }.into())
                        } else {
                            None
                        },
                        profile,
                        network_key: key,
                        wake_on_lan: if physical && !tailscale {
                            WakeInfo::from_adapter(address, entry.OnLinkPrefixLength, mac)
                        } else {
                            None
                        },
                    });
                }
            }
        }
        result.sort_by_key(|a| a.address);
        result.dedup_by_key(|a| a.address);
        return Ok(result);
    }
    Err("Adapter inventory changed repeatedly; retry later".into())
}
unsafe fn ipv4(address: SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    if address.lpSockaddr.is_null()
        || address.iSockaddrLength < std::mem::size_of::<SOCKADDR_IN>() as i32
    {
        return None;
    }
    unsafe {
        let address = &*address.lpSockaddr.cast::<SOCKADDR_IN>();
        if address.sin_family != AF_INET {
            return None;
        }
        Some(Ipv4Addr::from(address.sin_addr.S_un.S_addr.to_ne_bytes()))
    }
}
fn profiles() -> Result<HashMap<String, (Profile, Option<String>)>, String> {
    let mut result = HashMap::new();
    unsafe {
        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)
            .map_err(|_| "Network profile manager unavailable")?;
        let networks = manager
            .GetNetworks(NLM_ENUM_NETWORK_CONNECTED)
            .map_err(|_| "Network profiles unavailable")?;
        loop {
            let mut item = [None];
            let mut fetched = 0;
            networks
                .Next(&mut item, Some(&mut fetched))
                .map_err(|_| "Network profile enumeration failed")?;
            let Some(network) = item[0].take().filter(|_| fetched == 1) else {
                break;
            };
            let category = network
                .GetCategory()
                .map_err(|_| "Network category unavailable")?;
            let id = network
                .GetNetworkId()
                .map_err(|_| "Network identity unavailable")?;
            let connections = network
                .GetNetworkConnections()
                .map_err(|_| "Network connections unavailable")?;
            loop {
                let mut item = [None];
                let mut fetched = 0;
                connections
                    .Next(&mut item, Some(&mut fetched))
                    .map_err(|_| "Network connection enumeration failed")?;
                let Some(connection) = item[0].take().filter(|_| fetched == 1) else {
                    break;
                };
                let adapter = format!(
                    "{:?}",
                    connection
                        .GetAdapterId()
                        .map_err(|_| "Adapter identity unavailable")?
                )
                .to_lowercase();
                let profile = match category.0 {
                    0 => Profile::Public,
                    1 => Profile::Private,
                    2 => Profile::Domain,
                    _ => Profile::Unknown,
                };
                let key = if profile == Profile::Public && id != windows::core::GUID::zeroed() {
                    Some(format!("{adapter}/{id:?}").to_lowercase())
                } else {
                    None
                };
                result.insert(adapter, (profile, key));
            }
        }
    }
    Ok(result)
}
