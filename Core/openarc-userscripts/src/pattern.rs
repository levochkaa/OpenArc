//! Where a userscript runs: match patterns (`@match`, `@exclude-match`) and globs (`@include`, `@exclude`).
//!
//! A match pattern is `<all_urls>` or `scheme://host/path`: the scheme is `*` (http and https), `http`, `https` or
//! `file`; the host is `*`, `*.` and a domain (the domain and every subdomain) or a name, with an optional `:port`
//! (`:*` for any); the path is a glob over the path and query. A glob runs over the whole address: `*` stands for
//! any text, `?` for one character. The same rules run in Rust (`matches`) and in pages (`GUARD_FUNCTION`), so
//! `openarc scripts test` and the browser agree.

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// `*`: http and https.
    Web,
    Http,
    Https,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Any,
    /// `*.example.com`: the domain and its subdomains, lowercased.
    Domain(String),
    /// One host, lowercased.
    Exact(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchPattern {
    AllUrls,
    Url { scheme: Scheme, host: Host, port: Option<String>, path: String },
}

impl MatchPattern {
    pub fn parse(text: &str) -> Result<MatchPattern, String> {
        let text = text.trim();
        if text == "<all_urls>" {
            return Ok(MatchPattern::AllUrls);
        }
        let (scheme, rest) = text.split_once("://").ok_or_else(|| format!("{text:?} has no scheme"))?;
        let scheme = match scheme {
            "*" => Scheme::Web,
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            "file" => Scheme::File,
            other => return Err(format!("{text:?}: the scheme {other:?} isn't one of *, http, https, file")),
        };
        let slash = rest.find('/').ok_or_else(|| format!("{text:?} has no path; end it with /*"))?;
        let (authority, path) = rest.split_at(slash);
        if scheme == Scheme::File {
            if !authority.is_empty() {
                return Err(format!("{text:?}: a file pattern has no host (file:///…)"));
            }
            return Ok(MatchPattern::Url { scheme, host: Host::Any, port: None, path: path.to_owned() });
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !host.ends_with(']') || authority.starts_with('[') => {
                if port != "*" && (port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit())) {
                    return Err(format!("{text:?}: the port {port:?} isn't a number or *"));
                }
                (host, if port == "*" { None } else { Some(port.to_owned()) })
            }
            _ => (authority, None),
        };
        let host = host.to_ascii_lowercase();
        let host = if host == "*" {
            Host::Any
        } else if let Some(domain) = host.strip_prefix("*.") {
            if domain.is_empty() || domain.contains('*') {
                return Err(format!("{text:?}: * may only start the host"));
            }
            Host::Domain(domain.to_owned())
        } else if host.is_empty() || host.contains('*') {
            return Err(format!("{text:?}: * may only start the host"));
        } else {
            Host::Exact(host)
        };
        Ok(MatchPattern::Url { scheme, host, port, path: path.to_owned() })
    }

    pub fn matches(&self, url: &Url) -> bool {
        match self {
            MatchPattern::AllUrls => matches!(url.scheme.as_str(), "http" | "https" | "file"),
            MatchPattern::Url { scheme, host, port, path } => {
                let scheme_ok = match scheme {
                    Scheme::Web => url.scheme == "http" || url.scheme == "https",
                    Scheme::Http => url.scheme == "http",
                    Scheme::Https => url.scheme == "https",
                    Scheme::File => url.scheme == "file",
                };
                let host_ok = match host {
                    Host::Any => true,
                    Host::Domain(domain) => {
                        url.host == *domain
                            || (url.host.len() > domain.len()
                                && url.host.ends_with(domain.as_str())
                                && url.host.as_bytes()[url.host.len() - domain.len() - 1] == b'.')
                    }
                    Host::Exact(exact) => url.host == *exact,
                };
                let port_ok = port.as_ref().is_none_or(|port| *port == url.port);
                scheme_ok && host_ok && port_ok && glob_matches(path, &url.path_and_query)
            }
        }
    }

    /// The pattern as the page guard reads it.
    pub fn guard_value(&self) -> Value {
        match self {
            MatchPattern::AllUrls => json!({ "all": true }),
            MatchPattern::Url { scheme, host, port, path } => {
                let scheme = match scheme {
                    Scheme::Web => "*",
                    Scheme::Http => "http",
                    Scheme::Https => "https",
                    Scheme::File => "file",
                };
                let (kind, name) = match host {
                    Host::Any => ("any", ""),
                    Host::Domain(domain) => ("domain", domain.as_str()),
                    Host::Exact(exact) => ("exact", exact.as_str()),
                };
                json!({ "scheme": scheme, "host": kind, "name": name, "port": port, "path": path })
            }
        }
    }
}

/// The parts of an address the rules read, split as browsers do for match patterns: lowercased scheme and host,
/// the port as written (empty when none), and the path with its query, without the fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub href: String,
    pub scheme: String,
    pub host: String,
    pub port: String,
    pub path_and_query: String,
}

impl Url {
    pub fn parse(href: &str) -> Option<Url> {
        let (scheme, rest) = href.split_once(':')?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme.is_empty() || !scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b)) {
            return None;
        }
        let rest = rest.split('#').next().unwrap_or("");
        let (authority, path) = match rest.strip_prefix("//") {
            Some(rest) => {
                let end = rest.find(['/', '?']).unwrap_or(rest.len());
                (&rest[..end], &rest[end..])
            }
            None => ("", rest),
        };
        let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) && !host.is_empty() => (host, port),
            _ => (authority, ""),
        };
        let path = if path.is_empty() || path.starts_with('?') { format!("/{path}") } else { path.to_owned() };
        Some(Url {
            href: href.to_owned(),
            scheme,
            host: host.to_ascii_lowercase(),
            port: port.to_owned(),
            path_and_query: path,
        })
    }
}

/// `*` for any text, `?` for one character, everything else as itself.
pub fn glob_matches(glob: &str, text: &str) -> bool {
    let glob: Vec<char> = glob.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut g, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if g < glob.len() && (glob[g] == '?' || glob[g] == text[t]) {
            g += 1;
            t += 1;
        } else if g < glob.len() && glob[g] == '*' {
            star = Some((g, t));
            g += 1;
        } else if let Some((star_g, star_t)) = star {
            g = star_g + 1;
            t = star_t + 1;
            star = Some((star_g, star_t + 1));
        } else {
            return false;
        }
    }
    glob[g..].iter().all(|c| *c == '*')
}

/// `function (rules)`: whether `location.href` passes the rules, by the same steps as `RunRules::runs_on`.
pub const GUARD_FUNCTION: &str = r#"function (rules) {
  const glob = (g, t) => {
    let gi = 0, ti = 0, sg = -1, st = 0;
    while (ti < t.length) {
      if (gi < g.length && (g[gi] === '?' || g[gi] === t[ti])) { gi++; ti++; }
      else if (gi < g.length && g[gi] === '*') { sg = gi; st = ti; gi++; }
      else if (sg >= 0) { gi = sg + 1; st++; ti = st; }
      else return false;
    }
    while (gi < g.length && g[gi] === '*') gi++;
    return gi === g.length;
  };
  const href = String(location.href);
  const scheme = location.protocol.replace(/:$/, '').toLowerCase();
  const host = location.hostname.toLowerCase();
  const port = location.port;
  const pathAndQuery = (location.pathname || '/') + location.search;
  const pattern = (p) => {
    if (p.all) return scheme === 'http' || scheme === 'https' || scheme === 'file';
    const schemeOK = p.scheme === '*' ? (scheme === 'http' || scheme === 'https') : scheme === p.scheme;
    const hostOK = p.host === 'any' || (p.host === 'exact' ? host === p.name
      : (host === p.name || host.endsWith('.' + p.name)));
    const portOK = p.port === null || p.port === port;
    return schemeOK && hostOK && portOK && glob(p.path, pathAndQuery);
  };
  const included = rules.matches.some(pattern) || rules.includes.some((g) => glob(g, href));
  return included && !rules.excludeMatches.some(pattern) && !rules.excludes.some((g) => glob(g, href));
}"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn patterns_match_as_browsers_do() {
        let pattern = MatchPattern::parse("*://*.example.com/*").unwrap();
        assert!(pattern.matches(&url("https://example.com/")));
        assert!(pattern.matches(&url("http://a.b.example.com/path?q=1")));
        assert!(!pattern.matches(&url("https://notexample.com/")));
        assert!(!pattern.matches(&url("ftp://example.com/")));

        let pattern = MatchPattern::parse("https://news.ycombinator.com/item*").unwrap();
        assert!(pattern.matches(&url("https://news.ycombinator.com/item?id=1#c")));
        assert!(!pattern.matches(&url("https://news.ycombinator.com/news")));

        let pattern = MatchPattern::parse("http://localhost:8080/*").unwrap();
        assert!(pattern.matches(&url("http://localhost:8080/a")));
        assert!(!pattern.matches(&url("http://localhost:3000/a")));
        assert!(MatchPattern::parse("http://localhost/*").unwrap().matches(&url("http://localhost:3000/a")));

        assert!(MatchPattern::parse("<all_urls>").unwrap().matches(&url("file:///tmp/a.html")));
        assert!(MatchPattern::parse("file:///*").unwrap().matches(&url("file:///tmp/a.html")));
        assert!(!MatchPattern::parse("<all_urls>").unwrap().matches(&url("about:blank")));
    }

    #[test]
    fn bad_patterns_say_why() {
        assert!(MatchPattern::parse("example.com").is_err());
        assert!(MatchPattern::parse("https://example.com").is_err());
        assert!(MatchPattern::parse("https://ex*ample.com/*").is_err());
        assert!(MatchPattern::parse("ftp://example.com/*").is_err());
        assert!(MatchPattern::parse("https://example.com:http/*").is_err());
    }

    #[test]
    fn globs() {
        assert!(glob_matches("*", ""));
        assert!(glob_matches("https://*.example.com/*", "https://a.example.com/x"));
        assert!(glob_matches("http?://x/", "https://x/"));
        assert!(!glob_matches("https://x/", "https://x/y"));
        assert!(glob_matches("*a*b*", "xxaxxbxx"));
        assert!(!glob_matches("*a*b", "xxaxxbxx"));
    }
}
