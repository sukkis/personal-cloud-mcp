# Architecture

Design decisions for maintainers/contributors. Updated as each increment's
design is settled (see `docs/` for the in-progress planning/discussion that
led to each decision — that directory is local-only, not part of this repo).

## Overview

An MCP server, launched over stdio by an MCP client, exposing tools that
operate on a self-hosted Nextcloud instance over WebDAV. The server talks to
exactly one Nextcloud account, scoped to a sandbox directory.

## Dependencies

| Crate | Role | Why |
|---|---|---|
| `rmcp` | MCP protocol (handshake, JSON-RPC framing, tool schemas) | Officially maintained by the MCP org. Hand-rolling the protocol would relocate ongoing spec-compliance maintenance onto us for no security or simplicity benefit. |
| `reqwest` (`rustls` backend) | HTTP client for WebDAV requests | Standard async HTTP client in the Rust ecosystem; matches `rmcp`'s `tokio` runtime. Avoids hand-rolling HTTP/TLS/redirect handling, which would be a security liability rather than a simplicity win. `rustls`, not system OpenSSL, for a consistent, pure-Rust, easier-to-audit TLS stack — no explicit feature override needed: reqwest 0.13's own `default-tls` feature is defined as `default-tls = ["rustls"]` upstream, verified via `cargo tree`. `native-tls`/OpenSSL is a separate, non-default feature we never enable. If a future reqwest upgrade changes this default, revisit and pin explicitly. |
| `quick-xml` | Parses WebDAV multistatus XML responses | `PROPFIND` request bodies are small and written by hand; dedicated Rust WebDAV client crates are thin, small-community wrappers with a worse supply-chain profile than a few hand-written request lines plus a well-established XML parser. |
| `percent-encoding` | Decodes percent-encoded filenames in `<d:href>` values | WebDAV hrefs are URIs, so filenames with spaces/non-ASCII characters arrive percent-encoded; hand-rolling percent-decoding (correctly reassembling multi-byte UTF-8 across `%XX` sequences) is exactly the kind of easy-to-get-wrong utility not worth reinventing. Already transitively present via `reqwest → url → percent-encoding`; maintained by "The rust-url developers" (same repo/team as `url` itself), released as recently as August 2025, ~774M downloads — about as foundational and low-risk as a crate gets. Its missing crates.io README is a deliberate `readme = false` in its own `Cargo.toml`, not a maintenance red flag — verified against the crate's actual source rather than assumed. |
| `anyhow` | Internal error plumbing | See "Error handling" below for the boundary rule that keeps this from leaking secrets to callers. |
| `getfrompass` | Sanctioned secrets retrieval (host/username/app-password) | Mandated by `CLAUDE.md`'s Security & Privacy section; only `try_get_from_pass` is ever called, never the panicking `get_from_pass` or any write function. See "Authentication & the trust anchor" below. |
| `zeroize` | Names `Zeroizing<String>`, the type `getfrompass::try_get_from_pass` actually returns | Not optional once `getfrompass` is a dependency: our own code needs to name this type to hold the value it returns. Pinned to `1.8.2` (not the newer `1.9.0`) because `getfrompass` itself requires `zeroize = "=1.8.2"` exactly — using a different version here would resolve to two incompatible copies of the crate, and `getfrompass`'s `Zeroizing<String>` wouldn't type-match ours. Tracked in `SECURITY.md` as a version constraint to revisit once `getfrompass` is updated upstream. |
| `time` | Parses Nextcloud's RFC 1123 `getlastmodified`, reformats to RFC 3339 | `time` has no distinct "RFC 1123" well-known format, but `format_description::well_known::Rfc2822` explicitly documents parsing the legacy `GMT` zone name (e.g. `"Sat, 12 Jun 1993 13:25:19 GMT"`), which is exactly the shape Nextcloud's `getlastmodified` produces — verified against `time`'s source, not assumed. `well_known::Rfc3339` covers the output side. No hand-built format strings either way. |
| `serde` (`derive`) | `Serialize` for `Entry`/`ListFilesResult` | Needed to serialize the tool's JSON output. Already transitively present via `rmcp`. Pinned to the actual resolved version (`1.0.229`) as a stated minimum rather than a vague `"1"`, with a normal caret range (not exact) — `serde`'s high patch count reflects backward-compatibility discipline, not instability, unlike `zeroize`'s exact pin above which is a real type-compatibility constraint. |
| `schemars` (`JsonSchema`) | Required by `rmcp::Json<T>` for structured tool output | `Json<T>` (used to return the `{path, entries}` envelope) requires `T: Serialize + JsonSchema + 'static` — verified directly in rmcp's source (`src/handler/server/wrapper/json.rs`). Not optional once `Json<T>` is used; generates the tool's advertised MCP `outputSchema`. Already transitively present via `rmcp`'s default `server` feature. Same versioning rationale as `serde`: pinned to the resolved `1.2.1` as a minimum, no exact pin. |
| `tracing` + `tracing-subscriber` | Structured logging | `tracing` was already transitively present via `rmcp`'s `hyper`/`h2` dependencies. Chosen over the plainer `log` facade because its structured, span-based model keeps a future OpenTelemetry/Langfuse export a pure addition (see "Future work"), not a rework. |
| `wiremock` (dev-only) | Local mock HTTP server for tests | Never ships in the compiled binary, so it carries a much lower supply-chain bar than a production dependency. Used only for the tests that need to exercise real request/response wiring. |

`clap` was evaluated and deliberately not added: no concrete CLI option
exists yet to justify it, and an MCP server here is launched by an MCP
client with a fixed command/args/env — a human essentially never invokes
this binary directly for `--help`. Revisit if/when a real CLI option is
needed.

## Authentication & the trust anchor

The Nextcloud **host, username, and app password** are all retrieved via
the `getfrompass` crate — not just the credentials. This is a deliberate
security decision, not just a config-source choice.

The risk being closed off isn't confidentiality of the hostname (it isn't
secret) — it's *integrity of the trust anchor*. Whoever controls which host
receives the credentials controls where the app password gets sent. If the
host lived in an ordinary config file, an agent with routine file-edit
permissions (including one manipulated via prompt injection) could silently
redirect it to an attacker-controlled server, and the next request would
leak the real app password there — with the redirect itself looking like an
unremarkable, permitted edit.

`getfrompass` does expose write functions (`store_in_pass`,
`force_store_in_pass`, `insert_to_pass`, `remove_from_pass`) — it is not
inherently read-only, and does not make a rewrite of these values
impossible on its own. **The actual guardrail is an application-level
policy: this codebase only ever calls `try_get_from_pass`.** No write
function from this crate is called anywhere, and no MCP tool this server
exposes triggers a write path. Rewriting a stored value would require
writing new Rust source that calls a write function, then compiling and
running it — a visible code change subject to review, not a silent runtime
edit. Any change to this policy (e.g. a future tool that legitimately needs
to write to the password store) must be a deliberate, reviewed decision, not
an incidental side effect of some other feature.

Lookup keys (each a separate string-keyed entry — the crate has no
multi-field entry concept):
- `personal-cloud-mcp/nextcloud/host`
- `personal-cloud-mcp/nextcloud/username`
- `personal-cloud-mcp/nextcloud/app_password`

All three are fetched with `try_get_from_pass` (returns `Option`), never
`get_from_pass` (panics on absence). If any key is missing at startup, the
server fails cleanly with an error naming which key is absent (key names
are not sensitive; values are) and exits, rather than dying via panic.

## TLS

Certificates are always validated against the standard trust store
(`reqwest`'s default `rustls` verifier). **There is no configuration option
to disable certificate validation, and there must never be one.** Such a
flag would reopen, at the network layer, exactly the credential-redirection
risk the trust-anchor design above closes off at the config layer. A
self-hosted Nextcloud instance with a self-signed certificate should get a
proper certificate or have its CA added to the trust store — not a
weakened client. (User-facing note: this is documented in README.md as
intentional behavior, since it's the first thing a self-signed-cert setup
will hit.)

## Error handling

Internal functions return `anyhow::Result<T>` for plumbing convenience. At
the MCP tool boundary, errors are **never** forwarded to the client via an
`anyhow::Error`'s `Display` or `Debug` output — `Debug` in particular
unrolls the entire `.context()` chain, which could otherwise leak more than
intended. Instead, the boundary matches on known cases (HTTP status code,
timeout, XML parse failure) and returns one of a small set of fixed, terse
strings (e.g. a generic "authentication failed" for 401/403 — never
Nextcloud's response body or the credential that was sent).

The full `anyhow` context chain is logged locally via `tracing` (stderr
only) for diagnosis, and never sent to the MCP client.

**Hard rule:** no `.context(...)` call anywhere in this codebase may
interpolate the app password or the raw `Authorization` header value, since
that string could otherwise reach the log.

## Output schema

One object per directory entry:

```json
{
  "name": "notes.txt",
  "is_directory": false,
  "size_bytes": 1024,
  "last_modified": "2025-07-15T10:00:00Z"
}
```

- `name` — the entry's own name, not a full path.
- `is_directory` — from `<resourcetype><collection/></resourcetype>`.
- `size_bytes` — `null`/omitted for directories; a `u64` for files.
- `last_modified` — reformatted from RFC 1123 to RFC 3339.

Wrapped in an envelope that echoes the path listed:

```json
{
  "path": "ai-sandbox",
  "entries": [ ... ]
}
```

The envelope shape means adding a caller-supplied path later doesn't
require a schema change. A `PROPFIND` with `Depth: 1` includes the
requested collection itself as its first response entry — this self-entry
is filtered out before returning. Entries are sorted alphabetically by
`name` for deterministic output, since WebDAV doesn't guarantee ordering.

## Logging

`tracing` + `tracing-subscriber`, writing to **stderr only, never stdout**.
This is a functional requirement, not a style choice: the MCP stdio
transport uses stdout for the JSON-RPC protocol stream, and any log line on
stdout would corrupt it.

## Testing approach

The codebase is split into independently testable pieces so most tests need
no I/O:

- **PROPFIND request construction** — a pure function (host/username/app
  password/path → method, URL, headers, body), tested as plain data.
- **Multistatus XML response parsing** — a pure function (raw XML → parsed,
  filtered, sorted, date-reformatted entries), tested against fixture
  strings resembling real Nextcloud responses. No network involved.
- **Network wiring** — the thin "send it over `reqwest`" layer, tested with
  `wiremock` (dev-dependency only) for request/response wiring and for
  error-redaction behavior (e.g. asserting a mocked 401 never leaks the
  test app password into the resulting error or log output).
- **Real Nextcloud smoke test** (`tests/real_nextcloud_smoke_test.rs`) —
  opt-in only, gated behind the `local` Cargo feature, never enabled in CI
  or a plain `cargo test` (see the `Justfile`'s `ci` vs `test` recipes).
  Uses real `getfrompass` entries and asserts only structurally (non-empty
  `entries`, correct `path`), since live directory contents aren't
  fixture-controlled. Covers half of `docs/list_files.md`'s Step 7 — it
  exercises the real Rust logic against a real Nextcloud instance, but
  still over an in-memory transport. It does not replace actually running
  the compiled binary as a real process at least once; that's the other,
  still-manual half of Step 7.

## Future work (compatible with current design, not yet built)

- **Tree/recursive listing**: composes on top of the existing single-level
  listing primitive via recursion on `is_directory: true` entries, up to a
  capped depth — no schema or architecture change needed. Will need a
  max-depth/max-entry cap given one `PROPFIND` per subdirectory
  encountered. Automatically inherits any sandbox-containment validation
  added for caller-supplied paths, since recursion re-invokes the same
  validated single-level function.
- **Distributed tracing / Langfuse**: `tracing`'s span model bridges to
  OpenTelemetry via `tracing-opentelemetry` → `opentelemetry-otlp` →
  Langfuse's OTLP endpoint, added as an additional `tracing-subscriber`
  `Layer` alongside the existing stderr layer. The same redaction
  discipline as above applies: no secret material may ever become a
  `tracing` span field.
