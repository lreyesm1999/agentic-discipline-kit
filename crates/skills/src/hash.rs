//! Content hashes, equal to the ones SkillMesh writes in its lockfiles.

use sha2::{Digest, Sha256};

/// `sha256:<hex>` of the exact bytes.
pub fn raw_hash(bytes: &[u8]) -> String {
    let mut text = String::from("sha256:");
    for byte in Sha256::digest(bytes) {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

/// Hash that ignores CRLF, because Git may check text out with either line ending.
///
/// Bytes with a NUL are binary and hashed as they are. The original decodes anything else
/// as UTF-8 with replacement characters, so two different invalid sequences can share a
/// hash: use [`raw_hash`] to decide whether a file is still the one that was read.
pub fn content_hash(bytes: &[u8]) -> String {
    if bytes.contains(&0) {
        return raw_hash(bytes);
    }
    raw_hash(
        String::from_utf8_lossy(bytes)
            .replace("\r\n", "\n")
            .as_bytes(),
    )
}

/// Whether `text` has the form both functions return.
pub fn is_hash(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings_matter_only_in_binary_files() {
        assert_eq!(content_hash(b"a\r\nb"), content_hash(b"a\nb"));
        assert_ne!(content_hash(b"a\rb"), content_hash(b"a\nb"));
        assert_ne!(content_hash(b"a\r\n\0"), content_hash(b"a\n\0"));
        assert_ne!(raw_hash(b"a\r\nb"), raw_hash(b"a\nb"));
    }

    #[test]
    fn only_the_canonical_form_is_a_hash() {
        let hash = raw_hash(b"");
        assert!(is_hash(&hash));
        assert!(!is_hash(&hash.to_uppercase()));
        assert!(!is_hash(&format!("sha256:{}", hash[7..].to_uppercase())));
        assert!(!is_hash(&hash[..70]) && !is_hash(&hash[7..]) && !is_hash(""));
    }
}
