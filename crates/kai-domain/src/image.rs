//! Container images in local cache and registries.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContainerImage {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size_bytes: u64,
    pub created_unix: i64,
}

impl ContainerImage {
    pub fn short_id(&self) -> &str {
        let trimmed = self.id.strip_prefix("sha256:").unwrap_or(&self.id);
        if trimmed.len() >= 12 {
            &trimmed[..12]
        } else {
            trimmed
        }
    }

    pub fn formatted_size(&self) -> String {
        crate::bytes::format_size(self.size_bytes)
    }

    /// `repository:tag`, as `docker images` and `docker run` name it.
    pub fn reference(&self) -> String {
        format!("{}:{}", self.repository, self.tag)
    }

    /// Whether a container created from `image` (as the engine reports it:
    /// `nginx`, `nginx:1.27`, `ghcr.io/o/r:tag` or an image ID) uses this image.
    pub fn is_used_by(&self, image: &str) -> bool {
        if image.is_empty() {
            return false;
        }
        let bare = |s: &str| s.strip_prefix("sha256:").unwrap_or(s).to_owned();
        if !self.id.is_empty()
            && bare(&self.id).starts_with(&bare(image))
            && bare(image).len() >= 12
        {
            return true;
        }
        let (repo, tag) = split_repo_tag(image);
        repo == self.repository && tag == self.tag
    }
}

/// Splits `repository[:tag]` at the tag's colon, not at a registry's port:
/// `localhost:5000/app:1` is (`localhost:5000/app`, `1`), `nginx` is
/// (`nginx`, `latest`). A digest (`app@sha256:…`) stays in the repository.
pub fn split_repo_tag(reference: &str) -> (&str, &str) {
    if reference.contains('@') {
        return (reference, "");
    }
    match reference.rsplit_once(':') {
        Some((repo, tag)) if !tag.contains('/') => (repo, tag),
        _ => (reference, "latest"),
    }
}

/// An image reference or ID that is safe to put in an engine API path.
///
/// Validated on construction, like [`ContainerId`](crate::ContainerId):
/// image references contain `/`, `:` and `@` legitimately, but never `?`,
/// `#`, `%`, whitespace or a `..` segment, which could alter a request.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageRef(String);

/// Why a string is not a valid [`ImageRef`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidImageRef(pub String);

impl fmt::Display for InvalidImageRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not an image reference: {:?}", self.0)
    }
}

impl std::error::Error for InvalidImageRef {}

impl ImageRef {
    pub const MAX_LEN: usize = 512;

    pub fn new(value: impl Into<String>) -> Result<Self, InvalidImageRef> {
        let value = value.into();
        let chars_ok = value.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/' | b':' | b'@')
        });
        let first_ok = value
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric());
        let segments_ok = value
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..");
        if chars_ok && first_ok && segments_ok && value.len() <= Self::MAX_LEN {
            Ok(Self(value))
        } else {
            Err(InvalidImageRef(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ImageRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(id: &str, repo: &str, tag: &str, size: u64) -> ContainerImage {
        ContainerImage {
            id: id.into(),
            repository: repo.into(),
            tag: tag.into(),
            size_bytes: size,
            created_unix: 0,
        }
    }

    #[test]
    fn short_ids_drop_the_digest_algorithm() {
        assert_eq!(
            img("sha256:0123456789abcdef", "a", "b", 0).short_id(),
            "0123456789ab"
        );
        assert_eq!(img("abc", "a", "b", 0).short_id(), "abc");
    }

    #[test]
    fn sizes_are_human() {
        assert_eq!(
            img("x", "nginx", "latest", 142 * 1024 * 1024).formatted_size(),
            "142.0 MB"
        );
        assert_eq!(
            img("x", "big", "1", 3 * 1024 * 1024 * 1024).formatted_size(),
            "3.00 GB"
        );
        assert_eq!(img("x", "tiny", "1", 800).formatted_size(), "800 B");
    }

    #[test]
    fn tags_split_at_the_tag_not_the_registry_port() {
        assert_eq!(split_repo_tag("nginx"), ("nginx", "latest"));
        assert_eq!(split_repo_tag("nginx:1.27"), ("nginx", "1.27"));
        assert_eq!(
            split_repo_tag("localhost:5000/app"),
            ("localhost:5000/app", "latest")
        );
        assert_eq!(
            split_repo_tag("localhost:5000/app:1"),
            ("localhost:5000/app", "1")
        );
        assert_eq!(
            split_repo_tag("ghcr.io/o/r@sha256:abc"),
            ("ghcr.io/o/r@sha256:abc", "")
        );
    }

    #[test]
    fn an_image_knows_which_containers_use_it() {
        let i = img("sha256:4f1c0a5e2b3d4c5e6f708192", "nginx", "latest", 0);
        assert!(i.is_used_by("nginx"));
        assert!(i.is_used_by("nginx:latest"));
        assert!(i.is_used_by("4f1c0a5e2b3d"));
        assert!(i.is_used_by("sha256:4f1c0a5e2b3d4c5e"));
        assert!(!i.is_used_by("nginx:1.27"));
        assert!(
            !i.is_used_by("4f1c"),
            "a too-short ID prefix matches nothing"
        );
        assert!(!i.is_used_by(""));
    }

    #[test]
    fn image_refs_that_could_alter_an_api_path_are_rejected() {
        for ok in [
            "nginx",
            "nginx:1.27",
            "ghcr.io/o/r:tag",
            "localhost:5000/a/b:1",
            "sha256:abc",
            "r@sha256:abc",
        ] {
            assert!(ImageRef::new(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "/nginx",
            "nginx?force=1",
            "a/../b",
            "a//b",
            "a b",
            "a%2F",
            "a#b",
            ":x",
            &"a".repeat(513),
        ] {
            assert!(ImageRef::new(bad).is_err(), "{bad:?}");
        }
    }
}
