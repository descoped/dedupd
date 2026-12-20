//! Percent-encoding, as the control API, the Hub API and the provider's
//! URLs use it: one set of rules for a path and one for a query.

/// Whether the address is one of this Mac itself: `127.0.0.1`, `[::1]` or
/// `localhost`, with a port. The daemon listens nowhere else and the client
/// asks nowhere else: the control API asks for no password, removes files
/// and uses the owner's token, so it is not put on a network.
pub fn is_loopback(address: &str) -> bool {
    if let Ok(parsed) = address.parse::<std::net::SocketAddr>() {
        return parsed.ip().is_loopback();
    }
    address
        .strip_prefix("localhost:")
        .is_some_and(|port| port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok())
}

/// The address to connect to, and to listen on: `localhost:port` is
/// `127.0.0.1:port`. The name may resolve to `[::1]` first, where another
/// user's program may be listening; the control API's token must go only to
/// the daemon, which always holds the IPv4 address (`[::1]` only when the
/// owner names it).
pub fn socket_address(address: &str) -> String {
    match address.strip_prefix("localhost:") {
        Some(port) => format!("127.0.0.1:{port}"),
        None => address.to_string(),
    }
}

/// The bytes that are never encoded (RFC 3986's unreserved characters).
fn unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
}

fn encode_where(text: &str, keep: impl Fn(u8) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if keep(b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Encode one value: a query value, or one segment of a path.
pub fn encode_component(text: &str) -> String {
    encode_where(text, unreserved)
}

/// Encode a path such as `org/repo` or `sub/file.gguf`, keeping its `/`.
pub fn encode_path(path: &str) -> String {
    encode_where(path, |b| unreserved(b) || b == b'/')
}

fn decode(text: &str, plus_is_space: bool) -> String {
    let bytes = text.as_bytes();
    let hex = |i: usize| bytes.get(i).and_then(|b| (*b as char).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 2;
            }
            (b'+', _, _) if plus_is_space => out.push(b' '),
            (b, _, _) => out.push(b),
        }
        i += 1;
    }
    // An escape that is not UTF-8 becomes U+FFFD, on purpose: what is
    // decoded here is a name or a search word, which its reader checks
    // (`names::is_repo_name`, `is_file_path`) and refuses in that form.
    String::from_utf8_lossy(&out).into_owned()
}

/// Decode a path: `%XX` only; a `+` is a plus sign.
pub fn decode_path(text: &str) -> String {
    decode(text, false)
}

/// Decode a query value: `%XX`, and `+` is a space.
pub fn decode_query(text: &str) -> String {
    decode(text, true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn localhost_is_the_ipv4_address() {
        assert_eq!(super::socket_address("localhost:8642"), "127.0.0.1:8642");
        assert_eq!(super::socket_address("127.0.0.1:8642"), "127.0.0.1:8642");
        assert_eq!(super::socket_address("[::1]:8642"), "[::1]:8642");
    }

    use super::*;

    #[test]
    fn a_path_keeps_its_slashes_and_its_plus_signs() {
        assert_eq!(encode_path("org/a b+c.gguf"), "org/a%20b%2Bc.gguf");
        assert_eq!(decode_path("a%20b+c.gguf"), "a b+c.gguf");
        assert_eq!(decode_path("org%2Frepo"), "org/repo");
    }

    #[test]
    fn a_query_value_is_encoded_whole_and_plus_is_a_space() {
        assert_eq!(encode_component("base_model:a/b"), "base_model%3Aa%2Fb");
        assert_eq!(decode_query("a+b%2Bc"), "a b+c");
    }

    #[test]
    fn a_broken_escape_is_kept_as_it_is() {
        assert_eq!(decode_path("100%"), "100%");
        assert_eq!(decode_path("%zz"), "%zz");
        assert_eq!(decode_query("%e2%82%ac"), "€");
    }
}
