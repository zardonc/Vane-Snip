//! Secret access port. Platform adapters own encryption and filesystem policy.
use zeroize::Zeroizing;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialStatus {
    Configured,
    Missing,
    Unreadable,
}
pub trait SecretStore {
    fn read(&self, slot: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String>;
}
