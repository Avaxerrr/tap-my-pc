//! New persisted CNG identity, with compensating cleanup until its state is published.
use schannel::{
    RawPointer,
    cert_context::{CertContext, HashAlgorithm},
    cert_store::{CertAdd, CertStore},
};
use sha2::{Digest, Sha256};
use tapmypc_core::identity::Binding;
use windows::{
    Win32::Security::Cryptography::*,
    core::{PCWSTR, PSTR, PWSTR},
};
type Error = Box<dyn std::error::Error + Send + Sync>;
struct Provider(NCRYPT_PROV_HANDLE);
impl Drop for Provider {
    fn drop(&mut self) {
        unsafe {
            let _ = NCryptFreeObject(NCRYPT_HANDLE(self.0.0));
        }
    }
}
struct Key {
    handle: NCRYPT_KEY_HANDLE,
    keep: bool,
}
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            if self.keep || NCryptDeleteKey(self.handle, NCRYPT_SILENT_FLAG.0).is_err() {
                let _ = NCryptFreeObject(NCRYPT_HANDLE(self.handle.0));
            }
        }
    }
}
pub struct PendingIdentity {
    certificate: Option<CertContext>,
    _store: CertStore,
    key: Key,
    _provider: Provider,
    pub key_name: String,
    pub binding: Binding,
    committed: bool,
}
impl PendingIdentity {
    /// Call only after the binding/state has been durably published.
    pub fn commit(mut self) -> Binding {
        self.committed = true;
        self.key.keep = true;
        self.binding.clone()
    }
}
impl Drop for PendingIdentity {
    fn drop(&mut self) {
        if !self.committed
            && let Some(certificate) = self.certificate.take()
        {
            let _ = certificate.delete();
        }
    }
}
struct Extension {
    oid: Vec<u8>,
    value: Vec<u8>,
    critical: bool,
}
impl Extension {
    fn new(oid: &str, value: &[u8], critical: bool) -> Self {
        Self {
            oid: oid.bytes().chain(Some(0)).collect(),
            value: value.into(),
            critical,
        }
    }
}
pub fn create(
    address: std::net::Ipv4Addr,
    requested_name: Option<&str>,
) -> Result<PendingIdentity, Error> {
    let key_name = requested_name
        .map(str::to_owned)
        .unwrap_or_else(|| format!("TapMyPC-Rust-{}", uuid::Uuid::new_v4()));
    let suffix = key_name
        .strip_prefix("TapMyPC-Rust-")
        .ok_or("Invalid new identity name")?;
    uuid::Uuid::parse_str(suffix).map_err(|_| "Invalid new identity name")?;
    let mut name: Vec<u16> = key_name.encode_utf16().chain(Some(0)).collect();
    let mut provider_name: Vec<u16> = "Microsoft Software Key Storage Provider"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut provider = NCRYPT_PROV_HANDLE::default();
    unsafe {
        NCryptOpenStorageProvider(&mut provider, MS_KEY_STORAGE_PROVIDER, 0)?;
    }
    let provider = Provider(provider);
    let mut key = NCRYPT_KEY_HANDLE::default();
    unsafe {
        NCryptCreatePersistedKey(
            provider.0,
            &mut key,
            NCRYPT_RSA_ALGORITHM,
            PCWSTR(name.as_ptr()),
            CERT_KEY_SPEC(0),
            NCRYPT_SILENT_FLAG,
        )?;
    }
    let key = Key {
        handle: key,
        keep: false,
    };
    unsafe {
        NCryptSetProperty(
            NCRYPT_HANDLE(key.handle.0),
            NCRYPT_LENGTH_PROPERTY,
            &2048u32.to_le_bytes(),
            NCRYPT_FLAGS(0),
        )?;
        NCryptSetProperty(
            NCRYPT_HANDLE(key.handle.0),
            NCRYPT_EXPORT_POLICY_PROPERTY,
            &0u32.to_le_bytes(),
            NCRYPT_FLAGS(0),
        )?;
        NCryptSetProperty(
            NCRYPT_HANDLE(key.handle.0),
            NCRYPT_KEY_USAGE_PROPERTY,
            &(NCRYPT_ALLOW_SIGNING_FLAG | NCRYPT_ALLOW_DECRYPT_FLAG).to_le_bytes(),
            NCRYPT_FLAGS(0),
        )?;
        NCryptFinalizeKey(key.handle, NCRYPT_SILENT_FLAG)?;
    }
    let subject_text: Vec<u16> = format!("CN={key_name}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut length = 0;
    unsafe {
        CertStrToNameW(
            X509_ASN_ENCODING,
            PCWSTR(subject_text.as_ptr()),
            CERT_X500_NAME_STR,
            None,
            None,
            &mut length,
            None,
        )?;
    }
    if length > 4096 {
        return Err("Subject exceeds bound".into());
    }
    let mut subject = vec![0u8; length as usize];
    unsafe {
        CertStrToNameW(
            X509_ASN_ENCODING,
            PCWSTR(subject_text.as_ptr()),
            CERT_X500_NAME_STR,
            None,
            Some(subject.as_mut_ptr()),
            &mut length,
            None,
        )?;
    }
    let subject = CRYPT_INTEGER_BLOB {
        cbData: length,
        pbData: subject.as_mut_ptr(),
    };
    let mut san = vec![0x30, 0x11, 0x82, 0x09];
    san.extend_from_slice(b"localhost");
    san.extend_from_slice(&[0x87, 0x04]);
    san.extend_from_slice(&address.octets());
    let mut extensions = [
        Extension::new("2.5.29.17", &san, false),
        Extension::new("2.5.29.19", &[0x30, 0x00], true),
        Extension::new("2.5.29.15", &[0x03, 0x02, 0x05, 0xA0], true),
        Extension::new(
            "2.5.29.37",
            &[
                0x30, 0x0A, 0x06, 0x08, 0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01,
            ],
            false,
        ),
    ];
    let mut native: Vec<_> = extensions
        .iter_mut()
        .map(|ext| CERT_EXTENSION {
            pszObjId: PSTR(ext.oid.as_mut_ptr()),
            fCritical: ext.critical.into(),
            Value: CRYPT_INTEGER_BLOB {
                cbData: ext.value.len() as u32,
                pbData: ext.value.as_mut_ptr(),
            },
        })
        .collect();
    let extensions = CERT_EXTENSIONS {
        cExtension: native.len() as u32,
        rgExtension: native.as_mut_ptr(),
    };
    let provider_info = CRYPT_KEY_PROV_INFO {
        pwszContainerName: PWSTR(name.as_mut_ptr()),
        pwszProvName: PWSTR(provider_name.as_mut_ptr()),
        dwKeySpec: CERT_NCRYPT_KEY_SPEC.0,
        ..Default::default()
    };
    let mut oid = b"1.2.840.113549.1.1.11\0".to_vec();
    let algorithm = CRYPT_ALGORITHM_IDENTIFIER {
        pszObjId: PSTR(oid.as_mut_ptr()),
        ..Default::default()
    };
    let now = time::OffsetDateTime::now_utc();
    let start = super::windows_certificate::systemtime(now - time::Duration::minutes(5));
    let end = super::windows_certificate::systemtime(now + time::Duration::days(365));
    let raw = unsafe {
        CertCreateSelfSignCertificate(
            HCRYPTPROV_OR_NCRYPT_KEY_HANDLE(key.handle.0),
            &subject,
            CERT_CREATE_SELFSIGN_FLAGS(0),
            Some(&provider_info),
            Some(&algorithm),
            Some(&start),
            Some(&end),
            Some(&extensions),
        )
    };
    if raw.is_null() {
        return Err(windows::core::Error::from_win32().into());
    }
    let certificate: CertContext = unsafe { RawPointer::from_ptr(raw.cast()) };
    let _checked = certificate
        .private_key()
        .silent(true)
        .compare_key(true)
        .acquire()?;
    let mut store = CertStore::open_current_user("My")?;
    let certificate = store.add_cert(&certificate, CertAdd::New)?;
    let mut pending = PendingIdentity {
        certificate: Some(certificate),
        _store: store,
        key,
        _provider: provider,
        key_name,
        binding: Binding {
            key_pin: String::new(),
            certificate_ref: String::new(),
        },
        committed: false,
    };
    let certificate = pending.certificate.as_ref().unwrap();
    pending.binding.certificate_ref = certificate
        .fingerprint(HashAlgorithm::sha1())?
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    pending.binding.key_pin = Sha256::digest(certificate.subject_public_key_info_der()?)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    Ok(pending)
}
