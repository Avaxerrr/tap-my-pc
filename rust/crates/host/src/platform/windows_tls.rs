use schannel::{RawPointer, cert_context::HashAlgorithm, cert_store::CertStoreBuilder};
use std::sync::Arc;
use tokio_rustls::rustls::{
    self,
    sign::{CertifiedKey, SingleCertAndKey},
};

/// Exports the public leaf only, without acquiring the CNG private key.
pub fn export_public(thumbprint: &str) -> Result<Vec<u8>, String> {
    let store = CertStoreBuilder::new()
        .read_only()
        .open_current_user("My")
        .map_err(|_| "Certificate store unavailable")?;
    for cert in store.certs() {
        let locator: String = cert
            .fingerprint(HashAlgorithm::sha1())
            .map_err(|_| "Certificate fingerprint unavailable")?
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        if locator.eq_ignore_ascii_case(thumbprint) {
            return Ok(cert.to_der().to_vec());
        }
    }
    Err("This PC's public certificate is unavailable".into())
}
pub fn viewer_password() -> Result<String, String> {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    let mut bytes = [0u8; 8];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|_| "Password generator unavailable")?;
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    Ok(bytes
        .iter()
        .map(|b| ALPHABET[(b & 63) as usize] as char)
        .collect())
}
pub fn load(
    thumbprint: &str,
) -> Result<(rustls::ServerConfig, String, String), Box<dyn std::error::Error + Send + Sync>> {
    let store = CertStoreBuilder::new()
        .read_only()
        .open_current_user("My")?;
    for cert in store.certs() {
        let locator: String = cert
            .fingerprint(HashAlgorithm::sha1())?
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        if !locator.eq_ignore_ascii_case(thumbprint) {
            continue;
        }
        if !cert.is_time_valid()? {
            return Err("Certificate not currently valid".into());
        }
        // This signer version does not implement rustls public_key(), so its
        // keys_match() returns Unknown. Ask Windows to compare the actual key.
        {
            let _checked_key = cert
                .private_key()
                .silent(true)
                .compare_key(true)
                .acquire()?;
        }
        // SAFETY: cert owns a valid CERT_CONTEXT for this entire scope. The CNG
        // wrapper borrows it only while acquiring an independently owned key.
        let borrowed = rustls_cng::cert::CertContext::new_borrowed(unsafe { cert.as_ptr() }.cast());
        let key = rustls_cng::signer::CngSigningKey::new(borrowed.acquire_key(true)?)?;
        let certified = CertifiedKey::new(vec![cert.to_der().to_vec().into()], Arc::new(key));
        let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SingleCertAndKey::from(certified)));
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        use sha2::{Digest, Sha256};
        let pin = format!("{:X}", Sha256::digest(cert.subject_public_key_info_der()?));
        let leaf = format!("{:X}", Sha256::digest(cert.to_der()));
        return Ok((config, pin, leaf));
    }
    Err("Referenced certificate missing; no identity created".into())
}
