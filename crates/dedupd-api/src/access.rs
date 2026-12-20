//! Who may call the control API: the caller token.
//!
//! The daemon writes a random token to a file in its home each time it
//! starts, readable by its owner alone. A caller that can read that file is
//! the owner's (or runs as the owner); one that cannot, such as another
//! user's process or a sandboxed app, cannot. Every route under
//! `/dedupd/v1` asks for the token in [`HEADER`] and answers 401 without
//! it. This is the one place that says where the file is and what a token
//! looks like, because the daemon writes it and the client reads it, and
//! the two share only this crate.

/// The name of the token's file in the daemon's home.
pub const FILE: &str = "control-token";

/// The request header that carries the token. Not `Authorization`, which
/// dedupd forwards (with the owner's Hugging Face token) on other routes.
pub const HEADER: &str = "x-dedupd-token";

/// Bytes of randomness in a token.
pub const BYTES: usize = 32;

/// Whether `text` is a token: `BYTES` bytes as lower-case hexadecimal. A
/// file that holds anything else is not sent, so a half-written or edited
/// file never becomes a header.
pub fn is_token(text: &str) -> bool {
    text.len() == BYTES * 2 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether two tokens are equal, in a time that does not depend on where
/// they first differ.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_sixty_four_lower_case_hex_digits() {
        assert!(is_token(&"a".repeat(64)));
        assert!(is_token(&"0123456789abcdef".repeat(4)));
        assert!(!is_token(&"a".repeat(63)));
        assert!(!is_token(&"a".repeat(65)));
        assert!(!is_token(&"A".repeat(64)));
        assert!(!is_token(&"g".repeat(64)));
        assert!(!is_token(""));
        assert!(!is_token(&format!("{}\n", "a".repeat(64))));
    }

    #[test]
    fn tokens_are_compared_whole() {
        let a = "a".repeat(64);
        assert!(same(&a, &a.clone()));
        assert!(!same(&a, &format!("{}b", "a".repeat(63))));
        assert!(!same(&a, &"a".repeat(63)));
        assert!(!same(&a, ""));
    }
}
