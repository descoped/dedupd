//! What a name, a path or a hash from outside may be, before it goes into an
//! address or becomes a file name on this Mac. A model's name follows Hugging
//! Face's own rule for a repository name, whichever source it is from.

/// The host in front of a model's name in the library, if it has one, and
/// the name at the source: `org/name` as its publisher gave it.
///
/// A model from Hugging Face is named `org/name`, one from another site
/// `host/org/name`.
pub fn split_host(repo: &str) -> (Option<&str>, &str) {
    match repo.split_once('/') {
        Some((host, name)) if !host.is_empty() && name.split('/').count() == 2 => {
            (Some(host), name)
        }
        _ => (None, repo),
    }
}

/// The host in front of a model's name, if it has one.
pub fn host(repo: &str) -> Option<&str> {
    split_host(repo).0
}

/// `org/name` of a model of any source: the name its publisher gave it.
pub fn without_host(repo: &str) -> &str {
    split_host(repo).1
}

/// One half of `org/name`, by Hugging Face's own rule: up to 96 letters,
/// digits, `-`, `_` and `.`; it starts and ends with a letter, a digit or
/// `_`; no `--`, no `..`, and it does not end in `.git`.
pub fn is_name_part(part: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !part.is_empty()
        && part.len() <= 96
        && part.starts_with(word)
        && part.ends_with(word)
        && part.chars().all(|c| word(c) || c == '-' || c == '.')
        && !part.contains("--")
        && !part.contains("..")
        && !part.ends_with(".git")
}

/// Whether the text is the name of a repository, `org/name`, and nothing
/// else. A name that came from outside (a request, a pasted address) is
/// checked with this before it is put into a path or sent to the provider:
/// such a name can hold nothing that climbs out of a folder or changes the
/// meaning of an address.
pub fn is_repo_name(repo: &str) -> bool {
    let mut parts = repo.split('/');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(org), Some(name), None) if is_name_part(org) && is_name_part(name)
    )
}

/// Whether the text names a model as the provider's own API takes it:
/// `org/name`, or a single name from before Hugging Face had organisations
/// (`gpt2`). The check for a name that goes into an address of the API;
/// what a person types or a client names in a path is `is_repo_name`.
pub fn is_model_name(repo: &str) -> bool {
    is_repo_name(repo) || is_name_part(repo)
}

/// Whether the text is a revision: a branch, a tag, a commit or a ref such
/// as `refs/pr/3`, with nothing in it that climbs out of a path or changes
/// the meaning of an address.
pub fn is_revision(revision: &str) -> bool {
    !revision.is_empty()
        && revision.len() <= 200
        && !revision.contains("..")
        && !revision.contains("//")
        && !revision.starts_with(['/', '-', '.'])
        && !revision.ends_with('/')
        && revision
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
}

/// Whether the text is a quantization or a registry tag (`Q4_K_M`,
/// `latest`): one word of up to 64 letters, digits, `-`, `_` and `.`, with
/// no `..` in it. A tag from a request is checked with this before it goes
/// into an address or the database.
pub fn is_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && !tag.contains("..")
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// Whether the text is a sha256 as dedupd names files by it: 64 lower-case
/// hex digits. A hash from outside (the provider's listing, a request) is
/// checked with this before it names a file.
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether the text is a git object id: 40 lower-case hex digits.
pub fn is_git_oid(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether the text is the path of a file inside a repository, as a git tree
/// can hold it: relative, with `/` between its parts, and no part that is
/// empty, `.` or `..`. Joined to a folder, such a path stays inside it.
pub fn is_file_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && !path.contains(['\\', '\0'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_told_from_an_organisation() {
        assert_eq!(split_host("org/name"), (None, "org/name"));
        assert_eq!(split_host("gpt2"), (None, "gpt2"));
        let there = split_host("hub.example/org/name");
        assert_eq!(there, (Some("hub.example"), "org/name"));
        assert_eq!(split_host("a/b/c/d"), (None, "a/b/c/d"));
        assert_eq!(split_host("/org/name"), (None, "/org/name"));
    }

    #[test]
    fn file_paths_and_hashes_from_outside_are_checked() {
        for good in [
            "model.gguf",
            "sub/config.json",
            "a/b/c.d",
            ".gitattributes",
            "a..b/c",
        ] {
            assert!(is_file_path(good), "{good}");
        }
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../../x",
            "a/./b",
            "a//b",
            "a/",
            "a\\b",
            "a\0b",
            "..",
        ] {
            assert!(!is_file_path(bad), "{bad:?}");
        }
        let sha = "ab".repeat(32);
        assert!(is_sha256(&sha));
        assert!(is_git_oid(&sha[..40]));
        for bad in [
            "",
            "../../x",
            &sha[..63],
            &sha.to_uppercase(),
            &format!("/{}", &sha[1..]),
        ] {
            assert!(!is_sha256(bad), "{bad:?}");
            assert!(!is_git_oid(bad), "{bad:?}");
        }
    }
}
