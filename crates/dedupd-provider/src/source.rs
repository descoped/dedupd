use crate::cache::ToolCache;
use crate::names;
use dedupd_api::hub::SearchSort;
use dedupd_api::source::{ModelSource, UnsupportedSite};

/// A site models come from.
#[derive(Debug, PartialEq, Eq)]
pub struct Source {
    /// The word for it in a request and in `config.toml`.
    pub id: &'static str,
    pub title: &'static str,
    /// What stands in front of `org/name` in the name of a model from here.
    /// Empty for Hugging Face, whose models are named by `org/name` alone.
    pub host: &'static str,
    /// The address its API is asked at, unless the settings give another.
    pub endpoint: &'static str,
    /// The hosts whose addresses are pages of this site, the first one the
    /// site's own.
    pub web_hosts: &'static [&'static str],
    /// The part of a model's address before `org/name`; empty for none.
    pub models_under: &'static str,
    /// The orders it can list a search in, as a menu shows them.
    pub sorts: &'static [SearchSort],
    /// What its own order (`SearchSort::Trending`) is called.
    pub own_order: &'static str,
    /// Hosts that are near this site and are not supported, with their names.
    pub unsupported: &'static [(&'static str, &'static str)],
    /// The cache its own tools read, when that is not the Hugging Face cache.
    pub cache: Option<&'static ToolCache>,
}

impl Source {
    /// The name in the library of this site's model `org/name`.
    pub fn named(&self, name: &str) -> String {
        match self.host {
            "" => name.to_string(),
            host => format!("{host}/{name}"),
        }
    }

    /// What follows the address of this site in `text`, if it starts with
    /// it: `host/org/name`, or `https://host/org/name` with the part its
    /// models are under and the page's last part.
    fn after_address<'a>(&self, text: &'a str) -> Option<&'a str> {
        let https = text.strip_prefix("https://");
        let rest = https.unwrap_or(text);
        let mut hosts = self.web_hosts.iter();
        let rest = hosts.find_map(|h| rest.strip_prefix(h)?.strip_prefix('/'))?;
        if https.is_none() {
            return Some(rest);
        }
        let rest = match self.models_under {
            "" => rest,
            under => rest.strip_prefix(under)?.strip_prefix('/')?,
        };
        let rest = rest.strip_suffix("/summary").unwrap_or(rest);
        Some(rest.trim_end_matches('/'))
    }
}

impl From<&Source> for ModelSource {
    fn from(s: &Source) -> Self {
        Self {
            id: s.id.into(),
            title: s.title.into(),
            host: s.host.into(),
            web_hosts: s.web_hosts.iter().copied().map(String::from).collect(),
            models_under: s.models_under.into(),
            sorts: s.sorts.to_vec(),
            own_order: s.own_order.into(),
            unsupported: s
                .unsupported
                .iter()
                .map(|(host, title)| UnsupportedSite {
                    host: host.to_string(),
                    title: title.to_string(),
                })
                .collect(),
            cache: s.cache.map(|c| dedupd_api::source::ToolCache {
                title: c.title.into(),
                short_title: c.short_title.into(),
                tools: c.tools.into(),
            }),
        }
    }
}

/// The sites a dedupd downloads from, in the order the app lists them. Made
/// from the providers that are built in; none by default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources(Vec<&'static Source>);

impl FromIterator<&'static Source> for Sources {
    fn from_iter<I: IntoIterator<Item = &'static Source>>(sites: I) -> Self {
        Self(sites.into_iter().collect())
    }
}

impl Sources {
    pub fn iter(&self) -> impl Iterator<Item = &'static Source> {
        self.0.iter().copied()
    }

    /// The site a model comes from, by its name in the library, and its name
    /// there. `None` when that is none of these.
    pub fn of<'a>(&self, repo: &'a str) -> Option<(&'static Source, &'a str)> {
        let (host, name) = names::split_host(repo);
        let site = self.iter().find(|s| s.host == host.unwrap_or_default())?;
        Some((site, name))
    }

    /// The site whose tools read a cache of their own, and that cache.
    pub fn with_cache(&self) -> Option<(&'static Source, &'static ToolCache)> {
        self.iter().find_map(|s| Some((s, s.cache?)))
    }

    /// Whether `repo` is a name in the library of a model from one of these.
    pub fn has_name(&self, repo: &str) -> bool {
        self.of(repo)
            .is_some_and(|(_, name)| names::is_repo_name(name))
    }

    /// What the site of `repo` is called. When it is none of these: Ollama's
    /// own library by its name, any other by its host.
    pub fn title<'a>(&self, repo: &'a str) -> &'a str {
        match self.of(repo) {
            Some((site, _)) => site.title,
            None => match names::host(repo) {
                Some("registry.ollama.ai") => "Ollama library",
                host => host.unwrap_or("its source"),
            },
        }
    }

    /// The site whose address `text` starts with, the address of a page or
    /// the host alone, and what follows it. That is not checked to be a name.
    pub fn at_address<'a>(&self, text: &'a str) -> Option<(&'static Source, &'a str)> {
        self.iter().find_map(|s| Some((s, s.after_address(text)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Source = Source {
        id: "here",
        title: "Here",
        host: "",
        endpoint: "https://here.example",
        web_hosts: &["here.example", "h.example"],
        models_under: "",
        sorts: &SearchSort::ALL,
        own_order: "Trending",
        unsupported: &[],
        cache: None,
    };
    const THERE: Source = Source {
        id: "there",
        title: "There",
        host: "there.example",
        endpoint: "https://there.example",
        web_hosts: &["there.example", "www.there.example"],
        models_under: "models",
        sorts: &[SearchSort::Trending],
        own_order: "Default order",
        unsupported: &[("there.test", "There's other site")],
        cache: None,
    };

    #[test]
    fn a_model_is_found_by_its_name() {
        let both: Sources = [&HERE, &THERE].into_iter().collect();
        assert_eq!(both.of("org/name"), Some((&HERE, "org/name")));
        let there = both.of("there.example/org/name");
        assert_eq!(there, Some((&THERE, "org/name")));
        assert_eq!(both.of("other.example/org/name"), None);
        assert!(both.has_name("there.example/org/name") && !both.has_name("a/b/c/d"));
        // An empty host is no host, and not Hugging Face's.
        assert!(!both.has_name("/org/name"));
        assert!(!both.has_name("there.example/org/na..me") && !both.has_name("org"));

        assert_eq!(both.title("org/name"), "Here");
        assert_eq!(both.title("there.example/org/name"), "There");
        let one: Sources = [&HERE].into_iter().collect();
        assert_eq!(one.title("there.example/org/name"), "there.example");
        assert!(!one.has_name("there.example/org/name"));
        // Ollama's own library by its name, any other registry by its host.
        let library = one.title("registry.ollama.ai/library/tiny");
        assert_eq!(library, "Ollama library");
        assert_eq!(one.title("127.0.0.1:8643/org/name"), "127.0.0.1:8643");
        assert_eq!(Sources::default().title("org/name"), "its source");
    }

    #[test]
    fn an_address_is_told_from_a_name() {
        let both: Sources = [&HERE, &THERE].into_iter().collect();
        let at = |text| both.at_address(text);
        let here = at("https://h.example/org/name");
        assert_eq!(here, Some((&HERE, "org/name")));
        for text in [
            "there.example/org/name",
            "www.there.example/org/name",
            "https://there.example/models/org/name/summary",
        ] {
            assert_eq!(at(text), Some((&THERE, "org/name")), "{text}");
        }
        assert_eq!(at("there.example/name"), Some((&THERE, "name")));
        for text in [
            "https://there.example/datasets/org/name",
            "http://there.example/models/org/name",
            "there.example.org/org/name",
            "org/name",
        ] {
            assert_eq!(at(text), None, "{text}");
        }
    }

    #[test]
    fn the_app_is_told_what_a_site_is() {
        let told = ModelSource::from(&THERE);
        assert_eq!(
            (told.id.as_str(), told.host.as_str()),
            ("there", "there.example")
        );
        assert_eq!(told.unsupported[0].host, "there.test");
        assert_eq!(told.sorts, [SearchSort::Trending]);
    }
}
