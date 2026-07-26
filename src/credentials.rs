// Step 4: credential loading via `getfrompass`. Only `try_get_from_pass` is
// ever called here — never `get_from_pass` (panics) and never any of
// `getfrompass`'s write functions (`store_in_pass`, `force_store_in_pass`,
// `insert_to_pass`, `remove_from_pass`). That absence is the actual
// security property described in ARCHITECTURE.md's trust-anchor section —
// check by eye whenever this file changes, not just at this step.
//
// The lookup is injected as a parameter rather than calling
// `getfrompass::try_get_from_pass` directly, so tests can simulate
// present/missing keys without touching a real `pass` store.

use zeroize::Zeroizing;

pub const HOST_KEY: &str = "personal-cloud-mcp/nextcloud/host";
pub const USERNAME_KEY: &str = "personal-cloud-mcp/nextcloud/username";
pub const APP_PASSWORD_KEY: &str = "personal-cloud-mcp/nextcloud/app_password";

/// Nextcloud host, username, and app password, all sourced via
/// `getfrompass` — never a config file or environment variable. `host`
/// isn't a secret and is unwrapped to a plain `String` for ordinary use;
/// `username`/`app_password` stay in `Zeroizing<String>` so their memory
/// is zeroed on drop, all the way through to where they're used.
pub struct NextcloudCredentials {
    pub host: String,
    pub username: Zeroizing<String>,
    pub app_password: Zeroizing<String>,
}

// Deliberately not `#[derive(Debug)]`: `Zeroizing<String>`'s own `Debug`
// impl forwards to the inner `String`, printing the real secret value.
// Deriving here would mean any accidental `{:?}` on this struct anywhere
// in the codebase leaks the credentials — redact explicitly instead.
impl std::fmt::Debug for NextcloudCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NextcloudCredentials")
            .field("host", &self.host)
            .field("username", &"<redacted>")
            .field("app_password", &"<redacted>")
            .finish()
    }
}

pub fn load_credentials(
    lookup: impl Fn(&str) -> Option<Zeroizing<String>>,
) -> anyhow::Result<NextcloudCredentials> {
    let host = lookup(HOST_KEY)
        .ok_or_else(|| anyhow::anyhow!("missing required credential entry: {HOST_KEY}"))?;
    let username = lookup(USERNAME_KEY)
        .ok_or_else(|| anyhow::anyhow!("missing required credential entry: {USERNAME_KEY}"))?;
    let app_password = lookup(APP_PASSWORD_KEY)
        .ok_or_else(|| anyhow::anyhow!("missing required credential entry: {APP_PASSWORD_KEY}"))?;

    Ok(NextcloudCredentials {
        host: host.to_string(),
        username,
        app_password,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeroize::Zeroizing;

    fn present(
        host: &str,
        username: &str,
        app_password: &str,
    ) -> impl Fn(&str) -> Option<Zeroizing<String>> {
        let host = host.to_string();
        let username = username.to_string();
        let app_password = app_password.to_string();
        move |key: &str| {
            if key == HOST_KEY {
                Some(Zeroizing::new(host.clone()))
            } else if key == USERNAME_KEY {
                Some(Zeroizing::new(username.clone()))
            } else if key == APP_PASSWORD_KEY {
                Some(Zeroizing::new(app_password.clone()))
            } else {
                None
            }
        }
    }

    #[test]
    fn loads_credentials_when_all_keys_present() {
        let lookup = present("https://cloud.example.com", "alice", "app-password-123");

        let creds = load_credentials(lookup).expect("all keys present should succeed");

        assert_eq!(creds.host, "https://cloud.example.com");
        assert_eq!(creds.username.as_str(), "alice");
        assert_eq!(creds.app_password.as_str(), "app-password-123");
    }

    #[test]
    fn errors_naming_missing_host_key() {
        let lookup = |key: &str| -> Option<Zeroizing<String>> {
            if key == HOST_KEY {
                None
            } else {
                Some(Zeroizing::new("placeholder".to_string()))
            }
        };

        let err = load_credentials(lookup).expect_err("missing host should fail");
        assert!(err.to_string().contains(HOST_KEY));
    }

    #[test]
    fn errors_naming_missing_username_key() {
        let lookup = |key: &str| -> Option<Zeroizing<String>> {
            if key == USERNAME_KEY {
                None
            } else {
                Some(Zeroizing::new("placeholder".to_string()))
            }
        };

        let err = load_credentials(lookup).expect_err("missing username should fail");
        assert!(err.to_string().contains(USERNAME_KEY));
    }

    #[test]
    fn errors_naming_missing_app_password_key() {
        let lookup = |key: &str| -> Option<Zeroizing<String>> {
            if key == APP_PASSWORD_KEY {
                None
            } else {
                Some(Zeroizing::new("placeholder".to_string()))
            }
        };

        let err = load_credentials(lookup).expect_err("missing app password should fail");
        assert!(err.to_string().contains(APP_PASSWORD_KEY));
    }
}
