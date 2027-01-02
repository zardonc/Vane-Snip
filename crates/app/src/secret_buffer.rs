//! Fixed-capacity secret storage. No reallocation or edit history is retained.
use std::ops::Range;
use zeroize::{Zeroize, Zeroizing};

pub(crate) const MAX_KEY_BYTES: usize = 4096;

pub(crate) struct SecretBuffer {
    bytes: Zeroizing<Vec<u8>>,
    len: usize,
}

impl SecretBuffer {
    pub(crate) fn new() -> Self {
        Self {
            bytes: Zeroizing::new(vec![0; MAX_KEY_BYTES]),
            len: 0,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).expect("secret is valid UTF-8")
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn replace(&mut self, range: Range<usize>, replacement: &str) -> bool {
        if range.start > range.end
            || range.end > self.len
            || !self.as_str().is_char_boundary(range.start)
            || !self.as_str().is_char_boundary(range.end)
        {
            return false;
        }
        let Some(new_len) = (self.len - (range.end - range.start)).checked_add(replacement.len())
        else {
            return false;
        };
        if new_len > MAX_KEY_BYTES {
            return false;
        }
        self.bytes
            .copy_within(range.end..self.len, range.start + replacement.len());
        self.bytes[range.start..range.start + replacement.len()]
            .copy_from_slice(replacement.as_bytes());
        if new_len < self.len {
            self.bytes[new_len..self.len].zeroize();
        }
        self.len = new_len;
        true
    }

    pub(crate) fn clear(&mut self) {
        self.bytes.as_mut_slice().zeroize();
        self.len = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_wipe_deleted_bytes_and_never_reallocate() {
        let mut secret = SecretBuffer::new();
        assert!(secret.is_empty());
        let ptr = secret.bytes.as_ptr();
        assert!(secret.replace(0..0, "abé🙂xyz"));
        assert!(!secret.is_empty());
        assert!(secret.replace(2..8, "Q"));
        assert_eq!(secret.as_str(), "abQxyz");
        assert!(secret.bytes[secret.len..].iter().all(|b| *b == 0));
        // Invalid range or non-char boundary must fail without mutating.
        assert!(!secret.replace(Range { start: 4, end: 2 }, "z"));
        assert!(!secret.replace(0..MAX_KEY_BYTES + 1, "z"));
        assert!(secret.replace(0..0, "é"));
        assert!(!secret.replace(0..1, "x"));
        assert_eq!(secret.as_str(), "éabQxyz");
        assert!(!secret.replace(0..0, &"x".repeat(MAX_KEY_BYTES)));
        assert_eq!(secret.as_str(), "éabQxyz");
        secret.clear();
        assert!(secret.is_empty());
        assert!(secret.bytes.iter().all(|b| *b == 0));
        assert_eq!(ptr, secret.bytes.as_ptr());
    }

    #[test]
    fn exact_capacity_succeeds_and_one_byte_over_fails() {
        let mut secret = SecretBuffer::new();
        let ptr = secret.bytes.as_ptr();
        let exact = "k".repeat(MAX_KEY_BYTES);
        assert!(secret.replace(0..0, &exact));
        assert_eq!(secret.as_str().len(), MAX_KEY_BYTES);
        assert!(!secret.replace(MAX_KEY_BYTES..MAX_KEY_BYTES, "a"));
        assert_eq!(secret.as_str().len(), MAX_KEY_BYTES);
        secret.clear();
        assert!(secret.bytes.iter().all(|b| *b == 0));
        assert_eq!(ptr, secret.bytes.as_ptr());
    }
}
