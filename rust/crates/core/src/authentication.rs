use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// A stored credential hash; pairing/revocation ownership lives in the pairing module.
pub struct CredentialHash([u8; 32]);

impl CredentialHash {
    pub fn from_hex(value: &str) -> Result<Self, &'static str> {
        if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Expected 64 hexadecimal hash characters");
        }
        let mut bytes = [0; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)
                .map_err(|_| "Invalid hash")?;
        }
        Ok(Self(bytes))
    }

    pub fn verifies(&self, token: &str) -> bool {
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        // Hash the exact token text, matching the existing C# credential format.
        let actual: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        bool::from(self.0.ct_eq(&actual))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_exact_token_text_and_rejects_invalid_credentials() {
        let token = "aB".repeat(32);
        let digest = format!("{:x}", Sha256::digest(token.as_bytes()));
        let hash = CredentialHash::from_hex(&digest).unwrap();
        assert!(hash.verifies(&token));
        assert!(!hash.verifies(&token.to_lowercase()));
        assert!(!hash.verifies(&"0".repeat(64)));
        assert!(!hash.verifies(""));
        assert!(CredentialHash::from_hex(&"é".repeat(32)).is_err());
    }
}
