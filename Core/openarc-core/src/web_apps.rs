//! Installing a site as a web app: the app's scope and stable identity, and what the install takes from the page
//! and its web app manifest (name, start address, scope, identity, display mode, colors, the best icon). Addresses
//! read as Foundation's `URL` reads them. The platform builds and signs the app itself.

use serde_json::Value;

use crate::import::foundation::{characters, lowercased, trim, url_string};
use crate::sync::json::{self as wire, Keyed};
use crate::sync::text::{has_prefix, has_suffix, same};
use crate::web::components::UrlComponents;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreWebAppDisplayMode {
    Browser,
    Fullscreen,
    MinimalUi,
    Standalone,
    WindowControlsOverlay,
}

/// What installing the page takes from it and its manifest. Addresses are `URL.absoluteString`s.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreWebAppInstallMetadata {
    pub source_page_url: String,
    pub manifest_url: Option<String>,
    pub application_id_url: String,
    pub name: Option<String>,
    pub short_name: Option<String>,
    pub app_description: Option<String>,
    pub start_url: String,
    pub scope_url: String,
    pub display_mode: Option<CoreWebAppDisplayMode>,
    pub theme_color: Option<String>,
    pub background_color: Option<String>,
    pub icon_url: Option<String>,
}

// MARK: - Addresses as Foundation reads them

/// An address `URL(string:)` read, as its parts.
struct Url {
    string: String,
    components: UrlComponents,
}

impl Url {
    fn parse(text: &str) -> Option<Self> {
        let string = url_string(text)?;
        let components = UrlComponents::parse(&string)?;
        Some(Self { string, components })
    }

    fn scheme(&self) -> Option<String> {
        self.components.scheme().map(|scheme| lowercased(&scheme))
    }

    /// `URL.host`: an IP literal without its brackets; none when the authority is empty, but an empty host
    /// beside a port.
    fn host(&self) -> Option<String> {
        if reference(&self.string).authority.is_some_and(str::is_empty) {
            return None;
        }
        let host = self.components.url_host()?;
        Some(host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).map_or(host.clone(), str::to_owned))
    }

    /// `URL.path`: percent-decoded, without a trailing slash except the root's.
    fn path(&self) -> String {
        let mut path = self.components.path();
        while path.len() > 1 && path.ends_with('/') {
            path.pop();
        }
        path
    }

    /// `URL.pathExtension`.
    fn path_extension(&self) -> String {
        let path = self.path();
        let name = path.rsplit('/').next().unwrap_or_default();
        match name.rfind('.') {
            Some(0) | None => String::new(),
            Some(dot) => name[dot + 1..].to_owned(),
        }
    }

    fn effective_port(&self) -> Option<i64> {
        self.components.port().or_else(|| match self.scheme().as_deref() {
            Some("https") => Some(443),
            Some("http") => Some(80),
            _ => None,
        })
    }

    fn same_origin(&self, other: &Self) -> bool {
        self.scheme() == other.scheme()
            && self.host().map(|host| lowercased(&host)) == other.host().map(|host| lowercased(&host))
            && self.effective_port() == other.effective_port()
    }

    /// `URLComponents(url:)` changed by `change`, then `.url`, or the address itself when that fails.
    #[allow(clippy::unwrap_or_default, reason = "`URLComponents()`, empty and changed, not the parsed default")]
    fn rebuilt(&self, change: impl FnOnce(&mut UrlComponents)) -> Self {
        let mut components = UrlComponents::parse(&self.string).unwrap_or_else(UrlComponents::new);
        change(&mut components);
        components.string().and_then(|string| Self::parse(&string)).unwrap_or_else(|| self.clone())
    }

    fn removing_fragment(&self) -> Self {
        self.rebuilt(UrlComponents::clear_fragment)
    }
}

impl Clone for Url {
    fn clone(&self) -> Self {
        Self::parse(&self.string).expect("an address that parsed once parses again")
    }
}

/// The parts of a URI reference (RFC 3986, appendix B).
struct Reference<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

fn reference(text: &str) -> Reference<'_> {
    let (rest, fragment) = match text.split_once('#') {
        Some((rest, fragment)) => (rest, Some(fragment)),
        None => (text, None),
    };
    let (rest, query) = match rest.split_once('?') {
        Some((rest, query)) => (rest, Some(query)),
        None => (rest, None),
    };
    let (scheme, rest) = match rest.find([':', '/']) {
        Some(colon) if colon > 0 && rest.as_bytes()[colon] == b':' => (Some(&rest[..colon]), &rest[colon + 1..]),
        _ => (None, rest),
    };
    let (authority, path) = match rest.strip_prefix("//") {
        Some(rest) => {
            let end = rest.find('/').unwrap_or(rest.len());
            (Some(&rest[..end]), &rest[end..])
        }
        None => (None, rest),
    };
    Reference { scheme, authority, path, query, fragment }
}

/// RFC 3986's `remove_dot_segments`.
fn remove_dot_segments(path: &str) -> String {
    let mut input = path.to_owned();
    let mut output = String::new();
    while !input.is_empty() {
        if let Some(rest) = input.strip_prefix("../").or_else(|| input.strip_prefix("./")) {
            input = rest.to_owned();
        } else if input.starts_with("/./") {
            input.replace_range(..3, "/");
        } else if input == "/." {
            input = "/".to_owned();
        } else if input.starts_with("/../") || input == "/.." {
            input = if input == "/.." { "/".to_owned() } else { input[3..].to_owned() };
            match output.rfind('/') {
                Some(slash) => output.truncate(slash),
                None => output.clear(),
            }
        } else if input == "." || input == ".." {
            input.clear();
        } else {
            let start = usize::from(input.starts_with('/'));
            let end = input[start..].find('/').map_or(input.len(), |slash| slash + start);
            output.push_str(&input[..end]);
            input.replace_range(..end, "");
        }
    }
    output
}

/// `URL(string: text, relativeTo: base)?.absoluteURL`, resolved as RFC 3986 section 5.2 does, except that a
/// reference with its own scheme or host keeps its dot segments, as Foundation leaves them.
fn resolved(text: &str, base: &Url) -> Option<Url> {
    let relative = url_string(text)?;
    let r = reference(&relative);
    let b = reference(&base.string);
    let (scheme, authority, path, query);
    if let Some(own) = r.scheme {
        (scheme, authority, path, query) = (own, r.authority, r.path.to_owned(), r.query);
    } else {
        scheme = b.scheme?;
        if r.authority.is_some() {
            (authority, path, query) = (r.authority, r.path.to_owned(), r.query);
        } else {
            authority = b.authority;
            if r.path.is_empty() {
                path = b.path.to_owned();
                query = r.query.or(b.query);
            } else {
                path = if r.path.starts_with('/') {
                    remove_dot_segments(r.path)
                } else {
                    let merged = if b.authority.is_some() && b.path.is_empty() {
                        format!("/{}", r.path)
                    } else {
                        let directory = b.path.rfind('/').map_or("", |slash| &b.path[..=slash]);
                        format!("{directory}{}", r.path)
                    };
                    remove_dot_segments(&merged)
                };
                query = r.query;
            }
        }
    }
    let mut result = format!("{scheme}:");
    if let Some(authority) = authority {
        result += "//";
        result += authority;
    }
    result += &path;
    if let Some(query) = query {
        result.push('?');
        result += query;
    }
    if let Some(fragment) = r.fragment {
        result.push('#');
        result += fragment;
    }
    Url::parse(&result)
}

/// `URL(string:)`'s lowercased scheme, host and percent-encoded path, or `None` when it reads no address.
pub(crate) fn url_parts(text: &str) -> Option<(Option<String>, Option<String>, String)> {
    let url = Url::parse(text)?;
    Some((url.scheme(), url.host(), url.components.percent_encoded_path()))
}

/// `URL(string:)`'s host and `path` (decoded, without a trailing slash except the root's).
pub(crate) fn url_host_and_path(text: &str) -> Option<(Option<String>, String)> {
    let url = Url::parse(text)?;
    Some((url.host(), url.path()))
}

/// `URL(string: text, relativeTo: base)?.absoluteURL`: its absolute string and lowercased scheme.
pub(crate) fn absolute_url(text: &str, base: Option<&str>) -> Option<(String, Option<String>)> {
    let url = match base {
        Some(base) => resolved(text, &Url::parse(base)?)?,
        None => Url::parse(text)?,
    };
    let scheme = url.scheme();
    Some((url.string, scheme))
}

fn nonempty(text: Option<&str>) -> Option<String> {
    let trimmed = trim(text?);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// An http or https address with a host.
fn validated(text: &str) -> Option<Url> {
    let url = Url::parse(text)?;
    let web = matches!(url.scheme().as_deref(), Some("http" | "https"));
    (web && url.host().is_some_and(|host| !host.is_empty())).then_some(url)
}

fn resolved_web_url(raw: Option<&str>, base: &Url) -> Option<Url> {
    validated(&resolved(&nonempty(raw)?, base)?.string)
}

// MARK: - Scope and identity

fn scope(page: &Url) -> Option<Url> {
    let scheme = page.scheme().filter(|scheme| scheme == "http" || scheme == "https")?;
    let host = lowercased(&page.host()?);
    let mut components = UrlComponents::new();
    components.set_scheme(&scheme);
    components.set_host(Some(&host));
    components.set_port(page.components.port());
    components.set_path("/");
    Url::parse(&components.string()?)
}

/// The site a page's app covers: its scheme, host and port with the root path.
#[uniffi::export(name = "core_web_app_scope_url")]
pub fn scope_url(page_url: String) -> Option<String> {
    scope(&Url::parse(&page_url)?).map(|url| url.string)
}

/// An app's identifier for a profile: an FNV-1a hash of its identity address and the profile's directory. The
/// identity is the manifest's ID, which must share the page's origin, or the page's scope.
#[uniffi::export(name = "core_web_app_stable_identifier")]
pub fn stable_identifier(
    page_url: String,
    profile_directory_name: String,
    application_id_url: Option<String>,
) -> Option<String> {
    let scope = scope(&Url::parse(&page_url)?)?;
    let identity = match application_id_url {
        Some(text) => Url::parse(&text)?,
        None => scope.clone(),
    };
    if !identity.same_origin(&scope) {
        return None;
    }
    let mut hash: u64 = 14_695_981_039_346_656_037;
    for byte in format!("{}|{profile_directory_name}", identity.string).bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    Some(format!("app-{hash:016x}"))
}

/// Whether an address is an http or https one with a host, and whether two share an origin.
#[uniffi::export(name = "core_web_app_validated_url")]
pub fn validated_url(text: String) -> Option<String> {
    validated(&text).map(|url| url.string)
}

#[uniffi::export(name = "core_web_app_same_origin")]
pub fn same_origin(left: String, right: String) -> bool {
    match (Url::parse(&left), Url::parse(&right)) {
        (Some(left), Some(right)) => left.same_origin(&right),
        _ => false,
    }
}

// MARK: - An installed app

/// The argument the app's launcher hands the browser: the installed app's bundle follows it.
pub const BUNDLE_ARGUMENT_PREFIX: &str = "--web-app-bundle=";

/// An installed app as its bundle's `Info.plist` records it (the Mac app's `BrowserWebAppConfiguration`), for an
/// interface that reads the bundle itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebAppConfiguration {
    pub identifier: String,
    pub name: String,
    pub start_url: String,
    pub scope_url: String,
    pub profile_directory_name: String,
    pub profile_name: String,
    pub host_bundle_path: String,
    pub bundle_path: String,
    pub manifest_url: Option<String>,
    pub application_id_url: Option<String>,
    pub app_description: Option<String>,
    pub display_mode: Option<CoreWebAppDisplayMode>,
    pub theme_color: Option<String>,
    pub background_color: Option<String>,
    pub icon_url: Option<String>,
}

impl WebAppConfiguration {
    /// The runtime suffix that keeps the app's browsing data apart from the browser's.
    pub fn isolated_runtime_suffix(&self) -> String {
        format!("web-app-{}", self.identifier)
    }
}

/// The installed app a process was started for: the bundle `--web-app-bundle=` names, read from its `Info.plist`.
pub fn web_app_bundle_configuration(arguments: &[String]) -> Option<WebAppConfiguration> {
    let bundle = arguments.iter().find_map(|argument| argument.strip_prefix(BUNDLE_ARGUMENT_PREFIX))?;
    let data = std::fs::read(std::path::Path::new(bundle).join("Contents/Info.plist")).ok()?;
    web_app_configuration(&data, bundle)
}

/// Reads an installed app's `Info.plist` (XML or binary) as the Mac app does: every required key present and
/// not blank, http or https start and scope addresses of one origin; optional addresses that are not valid drop.
pub fn web_app_configuration(info_plist: &[u8], bundle_path: &str) -> Option<WebAppConfiguration> {
    let value = plist::Value::from_reader(std::io::Cursor::new(info_plist)).ok()?;
    let dictionary = value.as_dictionary()?;
    let text = |key: &str| nonempty(dictionary.get(key).and_then(plist::Value::as_string));
    let address = |key: &str| text(key).and_then(|text| validated(&text)).map(|url| url.string);
    let start_url = address("OpenArcWebAppStartURL")?;
    let scope_url = address("OpenArcWebAppScopeURL")?;
    if !same_origin(start_url.clone(), scope_url.clone()) {
        return None;
    }
    Some(WebAppConfiguration {
        identifier: text("OpenArcWebAppIdentifier")?,
        name: text("OpenArcWebAppName")?,
        start_url,
        scope_url,
        profile_directory_name: text("OpenArcWebAppProfileDirectoryName")?,
        profile_name: text("OpenArcWebAppProfileName")?,
        host_bundle_path: text("OpenArcHostBundlePath")?,
        bundle_path: bundle_path.to_owned(),
        manifest_url: address("OpenArcWebAppManifestURL"),
        application_id_url: address("OpenArcWebAppApplicationIDURL"),
        app_description: text("OpenArcWebAppDescription"),
        display_mode: text("OpenArcWebAppDisplayMode").and_then(|mode| display_mode(&mode)),
        theme_color: text("OpenArcWebAppThemeColor"),
        background_color: text("OpenArcWebAppBackgroundColor"),
        icon_url: address("OpenArcWebAppIconURL"),
    })
}

// MARK: - Names

/// The app's name from the page: the shortest part of its title up to 40 characters, or the host's
/// second-level label capitalized. `None` leaves the platform's default name.
#[uniffi::export(name = "core_web_app_suggested_name")]
pub fn suggested_name(page_title: String, page_url: String) -> Option<String> {
    let mut parts = vec![trim(&page_title).to_owned()];
    for separator in [" \u{2014} ", " \u{2013} ", " | ", " - "] {
        parts = parts.iter().flat_map(|part| part.split(separator).map(str::to_owned).collect::<Vec<_>>()).collect();
    }
    let concise = parts
        .iter()
        .map(|part| trim(part))
        .filter(|part| !part.is_empty() && characters(part).len() <= 40)
        .fold(None::<&str>, |best, part| match best {
            Some(best) if characters(best).len() <= characters(part).len() => Some(best),
            _ => Some(part),
        });
    if let Some(concise) = concise {
        return Some(concise.to_owned());
    }
    let host = Url::parse(&page_url)?.host()?;
    let labels = crate::extensions::manifest::split_characters(&lowercased(&host), ".", usize::MAX, true);
    let brand = if labels.len() > 1 { labels.get(labels.len() - 2) } else { labels.first() }?;
    let mut brand = characters(brand).into_iter();
    let first = brand.next()?;
    Some(crate::import::foundation::uppercased(first) + &brand.collect::<String>())
}

// MARK: - Manifests

fn display_mode(raw: &str) -> Option<CoreWebAppDisplayMode> {
    Some(match lowercased(raw).as_str() {
        "browser" => CoreWebAppDisplayMode::Browser,
        "fullscreen" => CoreWebAppDisplayMode::Fullscreen,
        "minimal-ui" => CoreWebAppDisplayMode::MinimalUi,
        "standalone" => CoreWebAppDisplayMode::Standalone,
        "window-controls-overlay" => CoreWebAppDisplayMode::WindowControlsOverlay,
        _ => return None,
    })
}

struct Candidate {
    url: Url,
    priority: i64,
    pixel_size: i64,
    format_priority: i64,
}

/// Words split at white space, as `split(whereSeparator: \.isWhitespace)` splits them.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    for character in characters(text) {
        if character.chars().next().is_some_and(char::is_whitespace) || character == "\r\n" {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word += character;
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// `Int(text)`: an optional sign, then ASCII digits that fit.
fn parse_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn largest_pixel_size(raw: Option<&str>) -> i64 {
    let Some(raw) = nonempty(raw) else { return 0 };
    let tokens = words(&lowercased(&raw));
    if tokens.iter().any(|token| same(token, "any")) {
        return i64::MAX;
    }
    tokens
        .iter()
        .filter_map(|token| {
            let dimensions: Vec<i64> = crate::extensions::manifest::split_characters(token, "x", 1, true)
                .iter()
                .filter_map(|part| parse_int(part))
                .collect();
            (dimensions.len() == 2).then(|| dimensions[0].min(dimensions[1]))
        })
        .max()
        .unwrap_or(0)
}

fn format_priority(kind: Option<&str>, url: &Url) -> i64 {
    let kind = kind.map(lowercased).unwrap_or_default();
    let extension = lowercased(&url.path_extension());
    if same(&kind, "image/png") || same(&extension, "png") {
        3
    } else if same(&kind, "image/jpeg") || same(&extension, "jpg") || same(&extension, "jpeg") {
        2
    } else {
        1
    }
}

/// The best candidate, the first of equals, as `max(by:)` picks it.
fn best(candidates: Vec<Candidate>) -> Option<Url> {
    let key = |candidate: &Candidate| (candidate.priority, candidate.pixel_size, candidate.format_priority);
    let mut best: Option<Candidate> = None;
    for candidate in candidates {
        if best.as_ref().is_none_or(|current| key(current) < key(&candidate)) {
            best = Some(candidate);
        }
    }
    best.map(|candidate| candidate.url)
}

struct Icon {
    location: Option<String>,
    relation: Option<String>,
    sizes: Option<String>,
    kind: Option<String>,
    purpose: Option<String>,
}

struct Manifest {
    id: Option<String>,
    name: Option<String>,
    short_name: Option<String>,
    description: Option<String>,
    start_url: Option<String>,
    scope: Option<String>,
    display: Option<String>,
    display_override: Option<Vec<String>>,
    theme_color: Option<String>,
    background_color: Option<String>,
    icons: Option<Vec<Icon>>,
}

struct Payload {
    document_url: String,
    document_icons: Option<Vec<Icon>>,
    manifest_url: Option<String>,
    manifest: Option<Manifest>,
}

fn icon(value: &Value, location_key: &str) -> wire::Decoded<Icon> {
    let icon = Keyed::of(value)?;
    let text = |key: &str| icon.decode_if_present(key, wire::string);
    Ok(Icon {
        location: text(location_key)?,
        relation: if location_key == "href" { text("rel")? } else { None },
        sizes: text("sizes")?,
        kind: text("type")?,
        purpose: if location_key == "src" { text("purpose")? } else { None },
    })
}

fn manifest(value: &Value) -> wire::Decoded<Manifest> {
    let manifest = Keyed::of(value)?;
    let text = |key: &str| manifest.decode_if_present(key, wire::string);
    Ok(Manifest {
        id: text("id")?,
        name: text("name")?,
        short_name: text("short_name")?,
        description: text("description")?,
        start_url: text("start_url")?,
        scope: text("scope")?,
        display: text("display")?,
        display_override: manifest.decode_if_present("display_override", |value| wire::array(value, wire::string))?,
        theme_color: text("theme_color")?,
        background_color: text("background_color")?,
        icons: manifest.decode_if_present("icons", |value| wire::array(value, |value| icon(value, "src")))?,
    })
}

/// The page script's answer, as `JSONDecoder` reads it.
fn payload(json: &str) -> wire::Decoded<Payload> {
    let value = crate::foundation_json::parse(json.as_bytes(), true).ok_or_else(|| wire::DecodeError("json".into()))?;
    let payload = Keyed::of(&value)?;
    Ok(Payload {
        document_url: payload.decode("documentURL", wire::string)?,
        document_icons: payload
            .decode_if_present("documentIcons", |value| wire::array(value, |value| icon(value, "href")))?,
        manifest_url: payload.decode_if_present("manifestURL", wire::string)?,
        manifest: payload.decode_if_present("manifest", manifest)?,
    })
}

fn document_icon(icons: &[Icon], document: &Url) -> Option<Url> {
    best(
        icons
            .iter()
            .filter_map(|icon| {
                let url = resolved_web_url(icon.location.as_deref(), document)?;
                let relations = words(&lowercased(icon.relation.as_deref().unwrap_or("")));
                let has = |name: &str| relations.iter().any(|relation| same(relation, name));
                let priority = if has("apple-touch-icon") || has("apple-touch-icon-precomposed") {
                    2
                } else {
                    i64::from(has("icon"))
                };
                (priority > 0).then(|| Candidate {
                    priority,
                    pixel_size: largest_pixel_size(icon.sizes.as_deref()),
                    format_priority: format_priority(icon.kind.as_deref(), &url),
                    url,
                })
            })
            .collect(),
    )
}

fn manifest_icon(icons: &[Icon], manifest_url: &Url) -> Option<Url> {
    best(
        icons
            .iter()
            .filter_map(|icon| {
                let url = resolved_web_url(icon.location.as_deref(), manifest_url)?;
                let purposes =
                    words(&lowercased(&nonempty(icon.purpose.as_deref()).unwrap_or_else(|| "any".to_owned())));
                let has = |name: &str| purposes.iter().any(|purpose| same(purpose, name));
                let priority = if has("maskable") { 2 } else { i64::from(has("any")) };
                Some(Candidate {
                    priority,
                    pixel_size: largest_pixel_size(icon.sizes.as_deref()),
                    format_priority: format_priority(icon.kind.as_deref(), &url),
                    url,
                })
            })
            .collect(),
    )
}

/// The start address's directory, without query or fragment.
fn default_scope(start: &Url) -> Url {
    start.rebuilt(|components| {
        components.clear_query();
        components.clear_fragment();
        let path = components.path();
        if !has_suffix(&path, "/") {
            let directory = crate::extensions::manifest::deleting_last_path_component(&path);
            components.set_path(&if has_suffix(&directory, "/") { directory } else { directory + "/" });
        }
        if components.path().is_empty() {
            components.set_path("/");
        }
    })
}

fn contains(start: &Url, scope: &Url) -> bool {
    start.same_origin(scope) && has_prefix(&start.path(), &scope.path())
}

/// What installing a page takes from the page script's answer (`payload_json`, the document's address, link
/// icons, the manifest's address and the manifest), falling back to the page itself.
#[uniffi::export(name = "core_web_app_install_metadata")]
pub fn install_metadata(
    payload_json: Option<String>,
    fallback_page_url: String,
    fallback_icon_url: Option<String>,
) -> CoreWebAppInstallMetadata {
    let fallback_page = Url::parse(&fallback_page_url);
    let fallback_scope =
        fallback_page.as_ref().and_then(scope).map_or_else(|| fallback_page_url.clone(), |url| url.string);
    let fallback = CoreWebAppInstallMetadata {
        source_page_url: fallback_page_url.clone(),
        manifest_url: None,
        application_id_url: fallback_scope.clone(),
        name: None,
        short_name: None,
        app_description: None,
        start_url: fallback_page_url.clone(),
        scope_url: fallback_scope,
        display_mode: None,
        theme_color: None,
        background_color: None,
        icon_url: fallback_icon_url.clone(),
    };
    let Some(payload) = payload_json.as_deref().and_then(|json| payload(json).ok()) else { return fallback };
    let Some(document) = validated(&payload.document_url) else { return fallback };
    if !fallback_page.as_ref().is_some_and(|page| document.same_origin(page)) {
        return fallback;
    }
    let document_icon = document_icon(payload.document_icons.as_deref().unwrap_or_default(), &document);
    let (Some(raw), Some(manifest_url)) = (payload.manifest, payload.manifest_url.as_deref().and_then(validated))
    else {
        let scope = scope(&document).map_or_else(|| document.string.clone(), |url| url.string);
        return CoreWebAppInstallMetadata {
            source_page_url: document.string.clone(),
            manifest_url: None,
            application_id_url: scope.clone(),
            name: None,
            short_name: None,
            app_description: None,
            start_url: document.string,
            scope_url: scope,
            display_mode: None,
            theme_color: None,
            background_color: None,
            icon_url: document_icon.map(|url| url.string).or(fallback_icon_url),
        };
    };
    let start = resolved_web_url(raw.start_url.as_deref(), &manifest_url)
        .filter(|start| start.same_origin(&document))
        .map_or_else(|| document.removing_fragment(), |start| start.removing_fragment());
    let scope = resolved_web_url(raw.scope.as_deref(), &manifest_url)
        .filter(|scope| scope.same_origin(&start) && contains(&start, scope))
        .map_or_else(|| default_scope(&start), |scope| scope.removing_fragment());
    let application_id = resolved_web_url(raw.id.as_deref(), &start)
        .filter(|id| id.same_origin(&start))
        .map_or_else(|| start.clone(), |id| id.removing_fragment());
    let display_mode =
        raw.display_override.iter().flatten().chain(raw.display.iter()).find_map(|mode| display_mode(mode));
    let icon = manifest_icon(raw.icons.as_deref().unwrap_or_default(), &manifest_url);
    CoreWebAppInstallMetadata {
        source_page_url: document.string,
        manifest_url: Some(manifest_url.string),
        application_id_url: application_id.string,
        name: nonempty(raw.name.as_deref()),
        short_name: nonempty(raw.short_name.as_deref()),
        app_description: nonempty(raw.description.as_deref()),
        start_url: start.string,
        scope_url: scope.string,
        display_mode,
        theme_color: nonempty(raw.theme_color.as_deref()),
        background_color: nonempty(raw.background_color.as_deref()),
        icon_url: icon.or(document_icon).map(|url| url.string).or(fallback_icon_url),
    }
}

pub mod install;

#[cfg(test)]
mod fixture_tests;

#[cfg(test)]
mod configuration_tests {
    use super::*;

    fn plist(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut dictionary = plist::Dictionary::new();
        for (key, value) in entries {
            dictionary.insert((*key).to_owned(), plist::Value::String((*value).to_owned()));
        }
        let mut data = Vec::new();
        plist::Value::Dictionary(dictionary).to_writer_binary(&mut data).unwrap();
        data
    }

    const REQUIRED: [(&str, &str); 7] = [
        ("OpenArcWebAppIdentifier", "app-0123456789abcdef"),
        ("OpenArcWebAppName", " Parity "),
        ("OpenArcWebAppStartURL", "http://openarc-parity.localhost:47731/green.html"),
        ("OpenArcWebAppScopeURL", "http://openarc-parity.localhost:47731/"),
        ("OpenArcWebAppProfileDirectoryName", "Default"),
        ("OpenArcWebAppProfileName", "Personal"),
        ("OpenArcHostBundlePath", "/Applications/OpenArc.app"),
    ];

    #[test]
    fn an_installed_apps_bundle_reads_as_the_mac_app_reads_it() {
        let mut entries = REQUIRED.to_vec();
        entries.push(("OpenArcWebAppDisplayMode", "standalone"));
        entries.push(("OpenArcWebAppIconURL", "not an address"));
        let configuration = web_app_configuration(&plist(&entries), "/Apps/Parity.app").unwrap();
        assert_eq!(configuration.name, "Parity");
        assert_eq!(configuration.scope_url, "http://openarc-parity.localhost:47731/");
        assert_eq!(configuration.display_mode, Some(CoreWebAppDisplayMode::Standalone));
        assert_eq!(configuration.icon_url, None);
        assert_eq!(configuration.isolated_runtime_suffix(), "web-app-app-0123456789abcdef");
    }

    #[test]
    fn an_app_without_a_key_or_across_origins_is_none() {
        let missing: Vec<_> = REQUIRED.iter().copied().filter(|(key, _)| *key != "OpenArcWebAppName").collect();
        assert_eq!(web_app_configuration(&plist(&missing), "/A.app"), None);
        let mut other = REQUIRED.to_vec();
        other[3] = ("OpenArcWebAppScopeURL", "https://example.com/");
        assert_eq!(web_app_configuration(&plist(&other), "/A.app"), None);
        assert_eq!(web_app_configuration(b"not a plist", "/A.app"), None);
    }
}
