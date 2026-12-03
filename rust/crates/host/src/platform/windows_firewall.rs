//! Read-only COM inventory plus explicit, narrowly scoped elevated changes.
use crate::firewall::{Rule, Scope};
use windows::{
    Win32::{
        NetworkManagement::WindowsFirewall::{
            INetFwPolicy2, INetFwRule, NET_FW_PROFILE_TYPE2, NetFwPolicy2,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Ole::{
                IEnumVARIANT, SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetLBound,
                SafeArrayGetUBound, SafeArrayGetVartype,
            },
            Variant::{VT_ARRAY, VT_BSTR, VT_DISPATCH, VT_EMPTY, VT_NULL, VT_UNKNOWN, VT_VARIANT},
        },
    },
    core::{BSTR, IUnknown, Interface, VARIANT},
};
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub coverage: &'static str,
    pub owned: Vec<Rule>,
}
pub fn inspect(target: Option<&Rule>, journal: &[Rule]) -> Result<Report, String> {
    let _com =
        super::windows_audio::ComApartment::initialize().map_err(|_| "Firewall COM unavailable")?;
    unsafe { inventory(target, journal) }.map_err(|error| {
        format!(
            "Windows firewall inventory is unavailable ({}); no allowance or ownership assumed",
            error.code()
        )
    })
}
unsafe fn inventory(target: Option<&Rule>, journal: &[Rule]) -> windows::core::Result<Report> {
    unsafe {
        let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
        let mut coverage = match target {
            None => "Unavailable",
            Some(target) => {
                let profile = NET_FW_PROFILE_TYPE2(target.profile);
                if !policy.get_FirewallEnabled(profile)?.as_bool() {
                    "FirewallOff"
                } else if policy.get_BlockAllInboundTraffic(profile)?.as_bool()
                    || policy.LocalPolicyModifyState()?.0 != 0
                {
                    "PolicyRestricted"
                } else {
                    "Missing"
                }
            }
        };
        let enumerate: IEnumVARIANT = policy.Rules()?._NewEnum()?.cast()?;
        let mut found = Vec::new();
        let mut allowed = false;
        let mut blocked = false;
        let mut exhausted = false;
        for _ in 0..65536 {
            let mut values = [VARIANT::default()];
            let mut fetched = 0;
            enumerate.Next(&mut values, &mut fetched).ok()?;
            if fetched == 0 {
                exhausted = true;
                break;
            }
            // Firewall enumeration uses VT_DISPATCH. windows-core's TryFrom<VARIANT>
            // for IUnknown accepts only VT_UNKNOWN. Borrow the owned VARIANT's
            // interface pointer, then QueryInterface obtains our independent reference.
            let raw = values[0].as_raw().Anonymous.Anonymous;
            if raw.vt != VT_DISPATCH.0 && raw.vt != VT_UNKNOWN.0 {
                return Err(windows::core::Error::from_win32());
            }
            let pointer = raw.Anonymous.punkVal;
            let rule: INetFwRule = IUnknown::from_raw_borrowed(&pointer)
                .ok_or_else(windows::core::Error::from_win32)?
                .cast()?;
            let name = rule.Name()?.to_string();
            let candidates: Vec<_> = journal
                .iter()
                .filter(|r| r.name.eq_ignore_ascii_case(&name))
                .collect();
            if target.is_none() && candidates.is_empty() {
                continue;
            }
            let scope = Scope {
                enabled: rule.Enabled()?.as_bool(),
                direction: rule.Direction()?.0,
                action: rule.Action()?.0,
                profiles: rule.Profiles()?,
                protocol: rule.Protocol()?,
                program: rule.ApplicationName()?.to_string(),
                service: rule.ServiceName()?.to_string(),
                interface_types: rule.InterfaceTypes()?.to_string(),
                interfaces: interfaces(&rule.Interfaces()?)?,
                local_addresses: rule.LocalAddresses()?.to_string(),
                remote_addresses: rule.RemoteAddresses()?.to_string(),
                local_ports: rule.LocalPorts()?.to_string(),
                remote_ports: rule.RemotePorts()?.to_string(),
                edge_traversal: rule.EdgeTraversal()?.as_bool(),
            };
            if !candidates.is_empty() {
                let group = rule.Grouping()?.to_string();
                let description = rule.Description()?.to_string();
                let owned: Vec<_> = candidates
                    .into_iter()
                    .filter(|r| r.owns(&name, &group, &description, &scope))
                    .collect();
                if owned.is_empty() {
                    return Err(windows::core::Error::from_win32());
                }
                for item in owned {
                    if !found.contains(item) {
                        found.push(item.clone());
                    }
                }
            }
            if target.is_some_and(|target| scope.applies(target)) {
                blocked |= scope.action == 0;
                allowed |= scope.allows_local_subnet();
            }
        }
        if !exhausted {
            return Err(windows::core::Error::from_win32());
        }
        if coverage == "Missing" {
            coverage = if blocked {
                "Blocked"
            } else if allowed {
                "Allowed"
            } else {
                "Missing"
            };
        }
        Ok(Report {
            coverage,
            owned: found,
        })
    }
}
unsafe fn interfaces(value: &VARIANT) -> windows::core::Result<Vec<String>> {
    unsafe {
        let raw = value.as_raw().Anonymous.Anonymous;
        if raw.vt == VT_EMPTY.0 || raw.vt == VT_NULL.0 {
            return Ok(Vec::new());
        }
        if raw.vt & VT_ARRAY.0 == 0 {
            return Err(windows::core::Error::from_win32());
        }
        let array: *mut windows::Win32::System::Com::SAFEARRAY = raw.Anonymous.parray.cast();
        if array.is_null() || SafeArrayGetDim(array) != 1 {
            return Err(windows::core::Error::from_win32());
        }
        let first = SafeArrayGetLBound(array, 1)?;
        let last = SafeArrayGetUBound(array, 1)?;
        if i64::from(last) - i64::from(first) > 127 {
            return Err(windows::core::Error::from_win32());
        }
        let kind = SafeArrayGetVartype(array)?;
        let mut result = Vec::new();
        for index in first..=last {
            let text = if kind == VT_BSTR {
                let mut text = BSTR::new();
                SafeArrayGetElement(array, &index, (&mut text as *mut BSTR).cast())?;
                text
            } else if kind == VT_VARIANT {
                let mut item = VARIANT::default();
                SafeArrayGetElement(array, &index, (&mut item as *mut VARIANT).cast())?;
                BSTR::try_from(&item)?
            } else {
                return Err(windows::core::Error::from_win32());
            };
            result.push(text.to_string());
        }
        Ok(result)
    }
}
const CHANGE: &str = include_str!("firewall_change.ps1");
pub async fn apply(target: Option<Rule>, obsolete: Vec<Rule>) -> Result<bool, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let data = STANDARD.encode(
        serde_json::to_vec(&serde_json::json!({"Target":target,"Obsolete":obsolete}))
            .map_err(|_| "Cannot encode firewall request")?,
    );
    let script = format!(
        "$ErrorActionPreference='Stop'\ntry {{\n$request=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{data}')) | ConvertFrom-Json\n{CHANGE}"
    );
    let encoded = STANDARD.encode(
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    if encoded.len() > 30000 {
        return Err("Firewall change exceeds the safe helper command bound; review the journal before continuing".into());
    }
    let process =
        tokio::task::spawn_blocking(move || super::windows_elevation::Process::launch(&encoded))
            .await
            .map_err(|_| "Firewall launcher failed")??;
    let Some(process) = process else {
        return Ok(false);
    };
    if process.wait().await? != 0 {
        return Err("Windows could not finish the managed firewall change. Refresh to check remaining rules.".into());
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn elevated_ownership_script_matches_the_existing_regression_tested_script() {
        // Frozen reference: C# v0.19.16 build 56, commit 260c46d.
        // Rust tests must not require the retained C# source tree.
        let original = include_str!("../../tests/fixtures/csharp-v0.19.16-firewall-change.ps1");
        let normalized = original
            .lines()
            .map(|s| s.trim())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            CHANGE
                .lines()
                .map(|s| s.trim())
                .collect::<Vec<_>>()
                .join("\n")
                .trim(),
            normalized.trim()
        );
    }
    #[test]
    fn read_only_com_inventory_succeeds_without_a_target_or_journal() {
        assert!(inspect(None, &[]).unwrap().owned.is_empty());
        let target = Rule {
            name: "TapMyPC managed (read-only fixture)".into(),
            program: std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            adapter: "Read-only fixture".into(),
            address: "127.0.0.1".into(),
            port: 65432,
            profile: 2,
            network_key: None,
            session_id: None,
        };
        assert!(inspect(Some(&target), &[]).unwrap().owned.is_empty());
    }
}
