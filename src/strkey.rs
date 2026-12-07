//! Throwaway Stellar account IDs for probing SEP-10 challenge endpoints.

use stellar_strkey::ed25519::PublicKey;

pub fn encode_account_id(raw: [u8; 32]) -> String {
    PublicKey(raw).to_string()
}

pub fn random_account_id() -> String {
    encode_account_id(rand::random())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vector() {
        assert_eq!(
            encode_account_id([0; 32]),
            "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF"
        );
    }

    #[test]
    fn random_is_valid_shape() {
        let key = random_account_id();
        assert_eq!(key.len(), 56);
        assert!(key.starts_with('G'));
    }
}
