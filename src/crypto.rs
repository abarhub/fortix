use sha2::{Digest, Sha256};

pub fn derive_key(salt: &[u8; 16], password: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(password.as_bytes());
    hasher.finalize().into()
}

pub fn rand_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::getrandom(&mut buf).expect("failed to generate random bytes");
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_derive_key_deterministic() {
        let salt = [1u8; 16];
        let k1 = derive_key(&salt, "test");
        let k2 = derive_key(&salt, "test");
        assert_eq!(k1, k2);
    }

    #[test]
    fn test_derive_key_different_passwords() {
        let salt = [1u8; 16];
        let k1 = derive_key(&salt, "aaa");
        let k2 = derive_key(&salt, "bbb");
        assert_ne!(k1, k2);
    }

    #[test]
    fn test_derive_key_different_salts() {
        let k1 = derive_key(&[0u8; 16], "test");
        let k2 = derive_key(&[1u8; 16], "test");
        assert_ne!(k1, k2);
    }

    #[test]
    fn test_rand_bytes_not_zero() {
        let bytes: [u8; 32] = rand_bytes();
        assert!(bytes.iter().any(|&b| b != 0));
    }
}
