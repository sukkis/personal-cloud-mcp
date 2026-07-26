// Step 2: PROPFIND request construction, as a pure function — no reqwest
// call is executed here, no network I/O. Just building a `reqwest::Request`
// as data, so it can be inspected directly in tests.
//
// Deliberately takes no path parameter: SANDBOX_DIRECTORY is the only
// directory this server touches in iteration 1, and that must not be
// something a caller (or a test) can override.

use crate::SANDBOX_DIRECTORY;

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8" ?>
<D:propfind xmlns:D="DAV:">
  <D:prop>
    <D:resourcetype/>
    <D:getcontentlength/>
    <D:getlastmodified/>
  </D:prop>
</D:propfind>"#;

pub fn build_propfind_request(
    host: &str,
    username: &str,
    app_password: &str,
) -> anyhow::Result<reqwest::Request> {
    let mut url = reqwest::Url::parse(host)?;
    url.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("host URL cannot be a base: {host}"))?
        .push("remote.php")
        .push("dav")
        .push("files")
        .push(username)
        .push(SANDBOX_DIRECTORY);

    let method = reqwest::Method::from_bytes(b"PROPFIND")?;

    let request = reqwest::Client::new()
        .request(method, url)
        .basic_auth(username, Some(app_password))
        .header("Depth", "1")
        .header("Content-Type", "application/xml")
        .body(PROPFIND_BODY)
        .build()?;

    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SANDBOX_DIRECTORY;

    #[test]
    fn builds_correct_propfind_request() {
        let request =
            build_propfind_request("https://cloud.example.com", "alice", "app-password-123")
                .expect("should build a valid PROPFIND request");

        assert_eq!(request.method().as_str(), "PROPFIND");
        assert_eq!(
            request.url().as_str(),
            format!("https://cloud.example.com/remote.php/dav/files/alice/{SANDBOX_DIRECTORY}")
        );
        assert_eq!(request.headers().get("Depth").unwrap(), "1");
        assert_eq!(
            request.headers().get("Content-Type").unwrap(),
            "application/xml"
        );
        assert_eq!(
            request.headers().get("Authorization").unwrap(),
            "Basic YWxpY2U6YXBwLXBhc3N3b3JkLTEyMw=="
        );

        let body = request.body().expect("PROPFIND request must have a body");
        let body_bytes = body.as_bytes().expect("body should be in-memory bytes");
        let body_str = std::str::from_utf8(body_bytes).unwrap();
        assert!(body_str.contains("resourcetype"));
        assert!(body_str.contains("getcontentlength"));
        assert!(body_str.contains("getlastmodified"));
    }
}
