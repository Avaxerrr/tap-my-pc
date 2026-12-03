//! CNG-backed certificate renewal. Never exports or replaces the identity key.
use schannel::{
    RawPointer,
    cert_context::{CertContext, HashAlgorithm},
    cert_store::{CertAdd, CertStore, CertStoreBuilder},
};
use windows::{
    Win32::{
        Foundation::SYSTEMTIME,
        Security::Cryptography::{
            CERT_CONTEXT, CERT_CREATE_SELFSIGN_FLAGS, CERT_EXTENSIONS, CERT_KEY_PROV_INFO_PROP_ID,
            CRYPT_ALGORITHM_IDENTIFIER, CRYPT_KEY_PROV_INFO, CertCreateSelfSignCertificate,
            CertGetCertificateContextProperty, HCRYPTPROV_OR_NCRYPT_KEY_HANDLE,
        },
    },
    core::PSTR,
};

type Error = Box<dyn std::error::Error + Send + Sync>;
pub struct PendingRenewal {
    certificate: Option<CertContext>,
    pub thumbprint: String,
    _store: CertStore,
}
impl PendingRenewal {
    pub fn commit(mut self) -> String {
        self.certificate.take();
        self.thumbprint.clone()
    }
}
impl Drop for PendingRenewal {
    fn drop(&mut self) {
        if let Some(certificate) = self.certificate.take() {
            // Delete this newly inserted leaf only; the shared key and old leaf survive.
            let _ = certificate.delete();
        }
    }
}
pub fn renewal_needed(thumbprint: &str) -> Result<bool, Error> {
    let store = CertStoreBuilder::new()
        .read_only()
        .open_current_user("My")?;
    let certificate = store
        .certs()
        .find(|cert| {
            cert.fingerprint(HashAlgorithm::sha1()).is_ok_and(|hash| {
                hash.iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<String>()
                    .eq_ignore_ascii_case(thumbprint)
            })
        })
        .ok_or("Saved certificate missing; automatic replacement refused")?;
    let info = unsafe { &*(*certificate.as_ptr().cast::<CERT_CONTEXT>()).pCertInfo };
    let ticks = |value: windows::Win32::Foundation::FILETIME| {
        ((value.dwHighDateTime as u64) << 32) | value.dwLowDateTime as u64
    };
    let now = time::OffsetDateTime::now_utc().unix_timestamp() as i128;
    let unix = |value| (ticks(value) as i128 / 10_000_000) - 11_644_473_600;
    if unix(info.NotBefore) > now {
        return Err("Certificate is not valid yet; check the PC clock".into());
    }
    Ok(unix(info.NotAfter) <= now + 30 * 86400)
}
pub fn public_key_pin(thumbprint: &str) -> Result<String, Error> {
    use sha2::{Digest, Sha256};
    if thumbprint.len() != 40 || !thumbprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid identity reference".into());
    }
    let store = CertStoreBuilder::new()
        .read_only()
        .open_current_user("My")?;
    let certificate = store
        .certs()
        .find(|cert| {
            cert.fingerprint(HashAlgorithm::sha1()).is_ok_and(|hash| {
                hash.iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<String>()
                    .eq_ignore_ascii_case(thumbprint)
            })
        })
        .ok_or("Saved PC certificate missing; local recovery required")?;
    Ok(Sha256::digest(certificate.subject_public_key_info_der()?)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect())
}
pub(super) fn systemtime(time: time::OffsetDateTime) -> SYSTEMTIME {
    SYSTEMTIME {
        wYear: time.year() as u16,
        wMonth: time.month() as u16,
        wDay: time.day() as u16,
        wHour: time.hour() as u16,
        wMinute: time.minute() as u16,
        wSecond: time.second() as u16,
        wMilliseconds: time.millisecond(),
        wDayOfWeek: 0,
    }
}
pub fn prepare_renewal(thumbprint: &str) -> Result<PendingRenewal, Error> {
    if thumbprint.len() != 40 || !thumbprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid identity reference".into());
    }
    let read = CertStoreBuilder::new()
        .read_only()
        .open_current_user("My")?;
    let original = read
        .certs()
        .find(|cert| {
            cert.fingerprint(HashAlgorithm::sha1()).is_ok_and(|hash| {
                hash.iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<String>()
                    .eq_ignore_ascii_case(thumbprint)
            })
        })
        .ok_or("Saved identity missing; local recovery required")?;
    unsafe {
        let context = original.as_ptr().cast::<CERT_CONTEXT>();
        let info = &*(*context).pCertInfo;
        let now = time::OffsetDateTime::now_utc();
        // A future-dated identity is a clock/recovery error, never silently renewed.
        let not_before =
            ((info.NotBefore.dwHighDateTime as u64) << 32) | info.NotBefore.dwLowDateTime as u64;
        let unix_ticks = (now.unix_timestamp() as i128 + 11644473600) * 10000000;
        if not_before as i128 > unix_ticks {
            return Err("Certificate is not valid yet; check the PC clock".into());
        }
        let borrowed = rustls_cng::cert::CertContext::new_borrowed(context.cast());
        let key = borrowed.acquire_key(true)?;
        let mut size = 0;
        CertGetCertificateContextProperty(context, CERT_KEY_PROV_INFO_PROP_ID, None, &mut size)?;
        if (size as usize) < std::mem::size_of::<CRYPT_KEY_PROV_INFO>() || size as usize > 16384 {
            return Err("Certificate provider metadata exceeds bound".into());
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        CertGetCertificateContextProperty(
            context,
            CERT_KEY_PROV_INFO_PROP_ID,
            Some(buffer.as_mut_ptr().cast()),
            &mut size,
        )?;
        let provider = buffer.as_ptr().cast::<CRYPT_KEY_PROV_INFO>();
        let mut algorithm_oid = b"1.2.840.113549.1.1.11\0".to_vec();
        let algorithm = CRYPT_ALGORITHM_IDENTIFIER {
            pszObjId: PSTR(algorithm_oid.as_mut_ptr()),
            ..Default::default()
        };
        let extensions = CERT_EXTENSIONS {
            cExtension: info.cExtension,
            rgExtension: info.rgExtension,
        };
        let start = systemtime(now - time::Duration::minutes(5));
        let end = systemtime(now + time::Duration::days(365));
        let certificate = CertCreateSelfSignCertificate(
            HCRYPTPROV_OR_NCRYPT_KEY_HANDLE(key.inner()),
            &info.Subject,
            CERT_CREATE_SELFSIGN_FLAGS(0),
            Some(provider),
            Some(&algorithm),
            Some(&start),
            Some(&end),
            Some(&extensions),
        );
        if certificate.is_null() {
            return Err(windows::core::Error::from_win32().into());
        }
        let renewed: CertContext = RawPointer::from_ptr(certificate.cast());
        if original.subject_public_key_info_der()? != renewed.subject_public_key_info_der()? {
            return Err("Renewal unexpectedly changed the PC identity key".into());
        }
        // Verify key association before publishing a certificate-store entry.
        let _checked = renewed
            .private_key()
            .silent(true)
            .compare_key(true)
            .acquire()?;
        let mut store = CertStore::open_current_user("My")?;
        let certificate = store.add_cert(&renewed, CertAdd::New)?;
        let mut pending = PendingRenewal {
            certificate: Some(certificate),
            thumbprint: String::new(),
            _store: store,
        };
        pending.thumbprint = pending
            .certificate
            .as_ref()
            .unwrap()
            .fingerprint(HashAlgorithm::sha1())?
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        Ok(pending)
    }
}
