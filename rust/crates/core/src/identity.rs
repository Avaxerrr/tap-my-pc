use crate::pairing::{Pairing, PairingError, PairingState, PairingStore};

/// Platform-owned certificate reference and a stable SHA-256 public-key pin.
#[derive(Clone)]
pub struct Binding {
    pub key_pin: String,
    pub certificate_ref: String,
}
impl Binding {
    pub fn valid(&self) -> bool {
        self.key_pin.len() == 64
            && self.key_pin.bytes().all(|b| b.is_ascii_hexdigit())
            && !self.certificate_ref.is_empty()
            && self.certificate_ref.len() <= 256
            && !self.certificate_ref.chars().any(char::is_control)
    }
}
pub trait IdentityStore: PairingStore {
    fn identity(&self) -> Result<Binding, PairingError>;
    /// Atomically publish identity and authorization in one snapshot; failure changes neither.
    fn publish_identity(
        &mut self,
        binding: &Binding,
        state: &PairingState,
    ) -> Result<(), PairingError>;
}
impl<S: IdentityStore> Pairing<S> {
    pub fn identity(&self) -> Result<Binding, PairingError> {
        self.store.identity()
    }
    pub fn renew_identity(&mut self, binding: Binding) -> Result<(), PairingError> {
        if !binding.valid()
            || !binding
                .key_pin
                .eq_ignore_ascii_case(&self.store.identity()?.key_pin)
        {
            return Err(PairingError::InvalidState);
        }
        self.store.publish_identity(&binding, &self.state)
    }
    pub fn reset_identity(&mut self, binding: Binding) -> Result<(), PairingError> {
        if !binding.valid()
            || binding
                .key_pin
                .eq_ignore_ascii_case(&self.store.identity()?.key_pin)
        {
            return Err(PairingError::InvalidState);
        }
        let mut next = self.state.clone();
        next.devices.clear();
        next.protection = Default::default();
        next.protection.automatic_enrollment_used = true;
        self.store.publish_identity(&binding, &next)?;
        self.state = next;
        self.clear_presence(None);
        self.streams.reconcile(|_| (false, false));
        self.close();
        Ok(())
    }
}
