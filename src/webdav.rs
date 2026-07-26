// Step 2: PROPFIND request construction, as a pure function — no reqwest
// call is executed here, no network I/O. Just building a `reqwest::Request`
// as data, so it can be inspected directly in tests.
//
// Deliberately takes no path parameter: SANDBOX_DIRECTORY is the only
// directory this server touches in iteration 1, and that must not be
// something a caller (or a test) can override.

use crate::SANDBOX_DIRECTORY;
use schemars::JsonSchema;
use serde::Serialize;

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

/// One entry in a directory listing. `size_bytes` is `None` for
/// directories — Nextcloud's `getcontentlength` isn't meaningful for
/// collections and typically comes back as a separate 404 propstat.
#[derive(Debug, PartialEq, Serialize, JsonSchema)]
pub struct Entry {
    pub name: String,
    pub is_directory: bool,
    pub size_bytes: Option<u64>,
    pub last_modified: String,
}

struct RawResponse {
    href: String,
    is_directory: bool,
    size_bytes: Option<u64>,
    last_modified_raw: Option<String>,
}

/// Parses a WebDAV multistatus response body (from a `Depth: 1` PROPFIND)
/// into a flat, sorted list of entries. Filters out the self-entry (the
/// requested collection itself, always present as one of the `<response>`
/// elements) and reformats `getlastmodified` from RFC 1123 to RFC 3339.
pub fn parse_multistatus(xml: &str) -> anyhow::Result<Vec<Entry>> {
    let responses = parse_responses(xml)?;

    let self_segment_count = responses
        .iter()
        .map(|r| segment_count(&r.href))
        .min()
        .ok_or_else(|| anyhow::anyhow!("multistatus response contained no <response> entries"))?;

    let mut entries = Vec::new();
    for response in &responses {
        // The self-entry (the sandbox directory itself) always has one
        // fewer path segment than every child inside it — using the
        // minimum segment count, rather than matching on the directory's
        // name, avoids misidentifying a child that happens to share that
        // name (e.g. a file literally named "ai-sandbox") as the self-entry.
        if segment_count(&response.href) == self_segment_count {
            continue;
        }

        let name = decode_last_segment(&response.href)?;
        let last_modified_raw = response
            .last_modified_raw
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("entry '{name}' is missing getlastmodified"))?;

        entries.push(Entry {
            name,
            is_directory: response.is_directory,
            size_bytes: response.size_bytes,
            last_modified: reformat_timestamp(last_modified_raw)?,
        });
    }

    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

fn parse_responses(xml: &str) -> anyhow::Result<Vec<RawResponse>> {
    use quick_xml::events::Event;

    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut responses = Vec::new();

    // Accumulator for the <response> currently being read.
    let mut href: Option<String> = None;
    let mut is_directory = false;
    let mut size_bytes: Option<u64> = None;
    let mut last_modified_raw: Option<String> = None;

    // Accumulator for the <propstat> currently being read. Only merged
    // into the <response> accumulator above if this propstat's <status>
    // is 2xx — Nextcloud returns a separate, non-2xx propstat for
    // properties that don't apply (e.g. getcontentlength on a directory),
    // and those must not overwrite a real value from another propstat.
    let mut propstat_status: Option<String> = None;
    let mut propstat_is_directory = false;
    let mut propstat_size_bytes: Option<u64> = None;
    let mut propstat_last_modified_raw: Option<String> = None;

    let mut current_text_target: Option<Vec<u8>> = None;

    loop {
        match reader.read_event()? {
            Event::Eof => break,
            Event::Start(e) => {
                let name = e.local_name().as_ref().to_vec();
                if matches!(
                    name.as_slice(),
                    b"href" | b"getcontentlength" | b"getlastmodified" | b"status"
                ) {
                    current_text_target = Some(name);
                }
            }
            Event::Empty(e) => {
                if e.local_name().as_ref() == b"collection" {
                    propstat_is_directory = true;
                }
            }
            Event::Text(e) => {
                if let Some(target) = &current_text_target {
                    let decoded = e.decode()?;
                    let text = quick_xml::escape::unescape(&decoded)?.into_owned();
                    match target.as_slice() {
                        b"href" => href = Some(text),
                        b"getcontentlength" => {
                            let parsed = text.parse().map_err(|_| {
                                anyhow::anyhow!("getcontentlength '{text}' is not a valid number")
                            })?;
                            propstat_size_bytes = Some(parsed);
                        }
                        b"getlastmodified" => propstat_last_modified_raw = Some(text),
                        b"status" => propstat_status = Some(text),
                        _ => {}
                    }
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"href" | b"getcontentlength" | b"getlastmodified" | b"status" => {
                    current_text_target = None;
                }
                b"propstat" => {
                    if propstat_status.as_deref().is_some_and(is_ok_status) {
                        if propstat_is_directory {
                            is_directory = true;
                        }
                        if propstat_size_bytes.is_some() {
                            size_bytes = propstat_size_bytes;
                        }
                        if propstat_last_modified_raw.is_some() {
                            last_modified_raw = propstat_last_modified_raw.clone();
                        }
                    }
                    propstat_status = None;
                    propstat_is_directory = false;
                    propstat_size_bytes = None;
                    propstat_last_modified_raw = None;
                }
                b"response" => {
                    let href = href
                        .take()
                        .ok_or_else(|| anyhow::anyhow!("<response> element is missing <href>"))?;
                    responses.push(RawResponse {
                        href,
                        is_directory,
                        size_bytes,
                        last_modified_raw: last_modified_raw.take(),
                    });
                    is_directory = false;
                    size_bytes = None;
                }
                _ => {}
            },
            _ => {}
        }
    }

    Ok(responses)
}

fn is_ok_status(status: &str) -> bool {
    status
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .is_some_and(|code| (200..300).contains(&code))
}

fn segment_count(href: &str) -> usize {
    href.split('/').filter(|s| !s.is_empty()).count()
}

fn decode_last_segment(href: &str) -> anyhow::Result<String> {
    let raw_segment = href
        .split('/')
        .rfind(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("href '{href}' has no path segments"))?;
    let decoded = percent_encoding::percent_decode_str(raw_segment)
        .decode_utf8()
        .map_err(|e| anyhow::anyhow!("href segment '{raw_segment}' is not valid UTF-8: {e}"))?;
    Ok(decoded.into_owned())
}

fn reformat_timestamp(raw: &str) -> anyhow::Result<String> {
    use time::OffsetDateTime;
    use time::format_description::well_known::{Rfc2822, Rfc3339};

    let parsed = OffsetDateTime::parse(raw, &Rfc2822)?;
    Ok(parsed.format(&Rfc3339)?)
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

    // Realistic shape: multiple <d:propstat> blocks per <d:response>, since
    // Nextcloud returns a separate 404 propstat for getcontentlength on
    // collections (that property doesn't apply to directories). Includes a
    // percent-encoded filename to exercise href decoding.
    const FILES_AND_SUBDIRECTORY_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/remote.php/dav/files/alice/ai-sandbox/</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype><d:collection/></d:resourcetype>
        <d:getlastmodified>Tue, 15 Jul 2025 08:00:00 GMT</d:getlastmodified>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
    <d:propstat>
      <d:prop><d:getcontentlength/></d:prop>
      <d:status>HTTP/1.1 404 Not Found</d:status>
    </d:propstat>
  </d:response>
  <d:response>
    <d:href>/remote.php/dav/files/alice/ai-sandbox/notes.txt</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype/>
        <d:getcontentlength>1024</d:getcontentlength>
        <d:getlastmodified>Tue, 15 Jul 2025 10:00:00 GMT</d:getlastmodified>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
  <d:response>
    <d:href>/remote.php/dav/files/alice/ai-sandbox/my%20notes.txt</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype/>
        <d:getcontentlength>42</d:getcontentlength>
        <d:getlastmodified>Wed, 16 Jul 2025 11:15:00 GMT</d:getlastmodified>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
  <d:response>
    <d:href>/remote.php/dav/files/alice/ai-sandbox/photos/</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype><d:collection/></d:resourcetype>
        <d:getlastmodified>Mon, 14 Jul 2025 09:30:00 GMT</d:getlastmodified>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
    <d:propstat>
      <d:prop><d:getcontentlength/></d:prop>
      <d:status>HTTP/1.1 404 Not Found</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    #[test]
    fn parses_files_and_subdirectory_response() {
        let entries = parse_multistatus(FILES_AND_SUBDIRECTORY_RESPONSE)
            .expect("well-formed multistatus should parse");

        assert_eq!(
            entries,
            vec![
                Entry {
                    name: "my notes.txt".to_string(),
                    is_directory: false,
                    size_bytes: Some(42),
                    last_modified: "2025-07-16T11:15:00Z".to_string(),
                },
                Entry {
                    name: "notes.txt".to_string(),
                    is_directory: false,
                    size_bytes: Some(1024),
                    last_modified: "2025-07-15T10:00:00Z".to_string(),
                },
                Entry {
                    name: "photos".to_string(),
                    is_directory: true,
                    size_bytes: None,
                    last_modified: "2025-07-14T09:30:00Z".to_string(),
                },
            ]
        );
    }

    const EMPTY_DIRECTORY_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/remote.php/dav/files/alice/ai-sandbox/</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype><d:collection/></d:resourcetype>
        <d:getlastmodified>Tue, 15 Jul 2025 08:00:00 GMT</d:getlastmodified>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    #[test]
    fn parses_empty_directory_as_empty_vec() {
        let entries = parse_multistatus(EMPTY_DIRECTORY_RESPONSE)
            .expect("well-formed multistatus should parse");
        assert!(entries.is_empty());
    }

    // Mismatched close tag (</d:multistatus> while <d:response> is still
    // open) — quick-xml's default end-tag checking must reject this.
    const MALFORMED_RESPONSE: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/remote.php/dav/files/alice/ai-sandbox/</d:href>
</d:multistatus>"#;

    #[test]
    fn errors_on_malformed_xml() {
        let result = parse_multistatus(MALFORMED_RESPONSE);
        assert!(result.is_err(), "expected malformed XML to be rejected");
    }
}
