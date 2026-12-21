//! Plugin HTTP policy. The transport must send exactly one request without cookies,
//! ambient credentials or automatic redirects. The caller checks each next URL first.
use url::Url;

const REFUSED: &str = "refused: outside permissions.network";

pub fn allowed(hosts: &[String], url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| super::host_allowed(hosts, host))
}

pub type Headers = Vec<(String, String)>;
pub type Response = (u16, Headers, Vec<u8>);

fn valid_header((name, value): &(String, String)) -> bool {
    !name.is_empty()
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
        && !value.chars().any(char::is_control)
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "host"
                | "content-length"
                | "transfer-encoding"
                | "connection"
                | "proxy-authorization"
                | "proxy-connection"
                | "te"
                | "trailer"
                | "upgrade"
        )
}

pub fn request(
    hosts: &[String],
    address: &str,
    mut method: &str,
    mut headers: Headers,
    mut body: Option<&[u8]>,
    mut send: impl FnMut(&str, &str, &[(String, String)], Option<&[u8]>) -> Option<Response>,
) -> Result<Response, &'static str> {
    if !matches!(method, "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS")
        || (matches!(method, "GET" | "HEAD") && body.is_some())
        || !headers.iter().all(valid_header)
    {
        return Err("Invalid plugin HTTP method or headers.");
    }
    let mut url = Url::parse(address).map_err(|_| REFUSED)?;
    for _ in 0..=5 {
        url.set_fragment(None);
        if !allowed(hosts, &url) {
            return Err(REFUSED);
        }
        let response = send(method, url.as_str(), &headers, body).ok_or("No answer or response too large.")?;
        let (status, fields, _) = &response;
        if !matches!(status, 301 | 302 | 303 | 307 | 308) {
            return Ok(response);
        }
        let mut locations = fields.iter().filter(|(k, _)| k.eq_ignore_ascii_case("location"));
        let Some((_, location)) = locations.next() else { return Ok(response) };
        let next = url.join(location).map_err(|_| REFUSED)?;
        if locations.next().is_some() || (url.scheme() == "https" && next.scheme() != "https") {
            return Err(REFUSED);
        }
        if (*status == 303 && method != "HEAD") || (matches!(status, 301 | 302) && method == "POST") {
            method = "GET";
            body = None;
            headers.retain(|(k, _)| !k.to_ascii_lowercase().starts_with("content-"));
        }
        if next.origin() != url.origin() {
            if body.is_some() || !matches!(method, "GET" | "HEAD") {
                return Err(REFUSED);
            }
            headers.clear();
        }
        url = next;
    }
    Err("Too many redirects.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hop_requires_consent_and_cross_origin_requests_drop_private_headers() {
        let hosts = ["*.example.test".to_owned()];
        let mut sent = Vec::new();
        let result = request(
            &hosts,
            "https://a.example.test/",
            "POST",
            vec![("X-Key".into(), "fixture".into())],
            Some(b"data"),
            |method, address, headers, body| {
                sent.push((method.to_owned(), address.to_owned(), headers.len(), body.is_some()));
                let target = ["/next", "https://b.example.test/", "https://unlisted.test/"][sent.len() - 1];
                Some((302, vec![("Location".into(), target.into())], vec![]))
            },
        );
        assert_eq!(result.unwrap_err(), REFUSED);
        assert_eq!(
            sent,
            vec![
                ("POST".into(), "https://a.example.test/".into(), 1, true),
                ("GET".into(), "https://a.example.test/next".into(), 1, false),
                ("GET".into(), "https://b.example.test/".into(), 0, false),
            ]
        );
    }

    #[test]
    fn malformed_requests_and_redirect_loops_are_bounded() {
        let hosts = ["a.example.test".to_owned()];
        let url = "https://a.example.test";
        for (address, key, value) in
            [(url, "Host", "other.test"), (url, "X-Key", "invalid\nvalue"), ("https://u@a.example.test", "X-Key", "v")]
        {
            assert!(
                request(&hosts, address, "GET", vec![(key.into(), value.into())], None, |_, _, _, _| panic!()).is_err()
            );
        }
        let mut count = 0;
        assert!(
            request(&hosts, url, "GET", vec![], None, |_, _, _, _| {
                count += 1;
                Some((307, vec![("location".into(), "/".into())], vec![]))
            })
            .is_err()
        );
        assert_eq!(count, 6);
    }
}
