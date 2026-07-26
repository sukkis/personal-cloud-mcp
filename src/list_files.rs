// Step 5: network wiring — sends the PROPFIND request built in Step 2,
// feeds a successful response into Step 3's parser, and maps failures to a
// small, fixed set of terse client-facing error variants. The full anyhow
// error chain goes to the local `tracing` log only, never to the caller.
//
// Certificate validation is never disabled anywhere in this file — no
// `danger_accept_invalid_certs` or equivalent. Worth confirming by eye
// whenever this file changes, not just at this step.

use crate::credentials::NextcloudCredentials;
use crate::webdav::{Entry, build_propfind_request, parse_multistatus};
use schemars::JsonSchema;
use serde::Serialize;

/// The `{ path, entries }` envelope returned by the `list_files` tool.
/// Wrapping the entries with the path listed means adding a caller-supplied
/// path later (iteration 2) won't require a schema change.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ListFilesResult {
    pub path: String,
    pub entries: Vec<Entry>,
}

/// The only shapes of failure this server ever reports to an MCP caller.
/// Nothing more detailed than this ever leaves this function — full detail
/// goes to the local `tracing` log via `log_and_classify` instead.
#[derive(Debug, PartialEq)]
pub enum ListFilesError {
    AuthenticationFailed,
    Network,
    UnexpectedResponse,
}

impl std::fmt::Display for ListFilesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            ListFilesError::AuthenticationFailed => "authentication with Nextcloud failed",
            ListFilesError::Network => "could not reach the Nextcloud server",
            ListFilesError::UnexpectedResponse => {
                "received an unexpected response from the Nextcloud server"
            }
        };
        write!(f, "{message}")
    }
}

impl std::error::Error for ListFilesError {}

pub async fn list_sandbox_files(
    creds: &NextcloudCredentials,
) -> Result<Vec<Entry>, ListFilesError> {
    let request = build_propfind_request(&creds.host, &creds.username, &creds.app_password)
        .map_err(|err| {
            log_and_classify(
                "failed to build PROPFIND request",
                err,
                ListFilesError::UnexpectedResponse,
            )
        })?;

    let response = reqwest::Client::new()
        .execute(request)
        .await
        .map_err(|err| {
            log_and_classify(
                "PROPFIND request failed",
                anyhow::Error::from(err),
                ListFilesError::Network,
            )
        })?;

    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        tracing::error!(
            status = %status,
            "Nextcloud rejected the PROPFIND request as unauthenticated/forbidden"
        );
        return Err(ListFilesError::AuthenticationFailed);
    }
    if !status.is_success() {
        tracing::error!(status = %status, "Nextcloud returned an unexpected status for PROPFIND");
        return Err(ListFilesError::UnexpectedResponse);
    }

    let body = response.text().await.map_err(|err| {
        log_and_classify(
            "failed to read PROPFIND response body",
            anyhow::Error::from(err),
            ListFilesError::Network,
        )
    })?;

    parse_multistatus(&body).map_err(|err| {
        log_and_classify(
            "failed to parse PROPFIND response",
            err,
            ListFilesError::UnexpectedResponse,
        )
    })
}

/// Logs the full error chain locally (never returned to the caller) and
/// collapses it to one of the fixed, terse `ListFilesError` variants.
fn log_and_classify(context: &str, err: anyhow::Error, terse: ListFilesError) -> ListFilesError {
    tracing::error!(error = ?err, "{context}");
    terse
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::NextcloudCredentials;
    use crate::webdav::Entry;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    use zeroize::Zeroizing;

    // Captures whatever `tracing` writes during a test, so the redaction
    // test can assert on real log output instead of assuming nothing leaks.
    #[derive(Clone, Default)]
    struct SharedBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for SharedBuffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for SharedBuffer {
        type Writer = SharedBuffer;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    const SUCCESS_BODY: &str = r#"<?xml version="1.0"?>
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
</d:multistatus>"#;

    #[tokio::test]
    async fn returns_parsed_entries_on_success() {
        let mock_server = MockServer::start().await;
        Mock::given(method("PROPFIND"))
            .and(path("/remote.php/dav/files/alice/ai-sandbox"))
            .respond_with(ResponseTemplate::new(207).set_body_string(SUCCESS_BODY))
            .mount(&mock_server)
            .await;

        let creds = NextcloudCredentials {
            host: mock_server.uri(),
            username: Zeroizing::new("alice".to_string()),
            app_password: Zeroizing::new("app-password-123".to_string()),
        };

        let entries = list_sandbox_files(&creds)
            .await
            .expect("mocked success response should parse");

        assert_eq!(
            entries,
            vec![Entry {
                name: "notes.txt".to_string(),
                is_directory: false,
                size_bytes: Some(1024),
                last_modified: "2025-07-15T10:00:00Z".to_string(),
            }]
        );
    }

    #[tokio::test]
    async fn maps_401_to_authentication_failed_without_leaking_credential() {
        const TEST_APP_PASSWORD: &str = "totally-secret-test-password-xyz789";

        let mock_server = MockServer::start().await;
        Mock::given(method("PROPFIND"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&mock_server)
            .await;

        let creds = NextcloudCredentials {
            host: mock_server.uri(),
            username: Zeroizing::new("alice".to_string()),
            app_password: Zeroizing::new(TEST_APP_PASSWORD.to_string()),
        };

        let log_buffer = SharedBuffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log_buffer.clone())
            .with_ansi(false)
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);

        let result = list_sandbox_files(&creds).await;

        drop(guard);

        let Err(err) = &result else {
            panic!("expected an error, got {result:?}");
        };
        assert_eq!(*err, ListFilesError::AuthenticationFailed);
        assert!(!format!("{err}").contains(TEST_APP_PASSWORD));
        assert!(!format!("{err:?}").contains(TEST_APP_PASSWORD));

        let logged = String::from_utf8(log_buffer.0.lock().unwrap().clone())
            .expect("log output should be valid UTF-8");
        assert!(
            !logged.contains(TEST_APP_PASSWORD),
            "log output must never contain the app password, got: {logged}"
        );
    }
}
