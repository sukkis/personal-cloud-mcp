# Security

Living document: current state of security-relevant features, and a backlog
of things still to consider or fix. Updated as implementation steps land and
as new gaps are identified — this tracks *security posture status*, not
general design rationale (see `ARCHITECTURE.md` for the "why" behind these
decisions).

## Status

Iteration 1 (`list_files`; see `ARCHITECTURE.md` and the local `docs/`
planning notes) is in progress. Step 1 (MCP server skeleton, stderr-only
logging) is implemented and tested; the rest of the "Current features"
checklist below describes what's *decided*, not yet *built*. Each item is
tagged with the implementation step (from the `list_files` planning doc)
that delivers it, and gets checked off once that step is implemented and
tested.

## Threat model (brief)

**Defending against:**
- Credential exfiltration to an unintended host — via config tampering
  (including prompt-injection-driven edits to an AI agent with routine
  file-edit access) or via a network-layer MITM.
- Secret material (app password, `Authorization` header) leaking into tool
  responses, logs, or error messages.
- The MCP stdio protocol stream being corrupted by stray output.

**Trusted / out of scope for now:**
- The OS-level password store (`pass`) and the `getfrompass` crate's own
  integrity — we rely on both, per the project's `getfrompass`-exclusive
  policy in `CLAUDE.md`.
- The MCP client process and the machine it runs on. A fully compromised
  host is not defended against.
- The Nextcloud server itself acting maliciously (see the XML-parsing
  backlog item below for the one place this assumption is worth
  double-checking anyway).

## Current features (checklist, tracked to implementation steps)

- [x] Nextcloud host, username, and app password are all sourced via
      `getfrompass` (`try_get_from_pass` only — never `get_from_pass`, never
      the crate's write functions) — not from any config file or env var.
      Closes off trust-anchor redirection via routine file edits. — Step 4
      (`src/credentials.rs::load_credentials`)
- [x] `NextcloudCredentials` has a manually written `Debug` impl that
      redacts `username`/`app_password`, instead of `#[derive(Debug)]` —
      the derived impl would forward to `Zeroizing<String>`'s own `Debug`,
      which prints the real secret value. Prevents an accidental `{:?}`
      anywhere in the codebase from leaking credentials. — Step 4
- [x] TLS certificate validation is always enforced; no configuration
      option exists to disable it. — Step 5 (`reqwest::Client::new()` in
      `src/list_files.rs`, no `danger_accept_invalid_certs` anywhere)
- [x] MCP tool responses return only a small set of fixed, terse error
      strings; the full `anyhow` context chain is never sent to the client,
      only to the local log. — Step 5/6 (`list_files` tool in `src/lib.rs`
      maps `ListFilesError` to `Result<Json<ListFilesResult>, String>` via
      `.to_string()` — only the terse `Display` text ever reaches the
      client, verified end-to-end in `tests/list_files_tool.rs`)
- [x] No `.context(...)` call, log line, or `tracing` span field anywhere
      in the codebase interpolates the app password or the raw
      `Authorization` header value — enforced by a dedicated redaction
      test (mocked 401, assert the test credential appears in neither the
      returned error nor the log output). — Step 5
      (`maps_401_to_authentication_failed_without_leaking_credential` in
      `src/list_files.rs`, with real captured log output, not an assumption)
- [x] Logging goes to stderr only, never stdout, preserving the MCP JSON-RPC
      stream on stdout. — Step 1 (`tracing_subscriber::fmt().with_writer(std::io::stderr)`
      in `src/main.rs`)

## Backlog / known gaps

- **Sandbox containment (iteration 2).** Once the tool accepts a
  caller-supplied path, it needs explicit validation that the resolved
  path cannot escape `ai-sandbox` (traversal via `..`, absolute paths,
  etc.), with dedicated unit tests proving both valid and escaping paths
  behave correctly. Not yet designed in detail.
- **Adversarial/malformed XML responses.** Verify the `quick-xml`-based
  parser fails safely (no panic, no unbounded memory/CPU) against an
  oversized or maliciously structured multistatus response, even though
  the Nextcloud server is a trusted endpoint under normal operation. Add as
  a parser test case alongside the well-formed fixtures.
- **Dependency supply-chain hygiene.** No automated `cargo audit` /
  `cargo deny` check exists yet. Add once CI is set up, given the number of
  production dependencies (`reqwest`, `quick-xml`, `time`, `tracing`, etc.).
- **Client-side rate limiting.** No throttling on repeated tool calls
  against the Nextcloud server (e.g. an agent accidentally looping tool
  calls). Revisit once real usage patterns are clearer.
- **Credential material zeroizing — resolved, not deferred.** Originally
  planned to defer this. Superseded once Step 4 showed `getfrompass::try_get_from_pass`
  itself returns `Zeroizing<String>` (from the `zeroize` crate) — username
  and app-password are kept in that wrapper all the way through to where
  they're used (`Zeroizing<String>` derefs to `&str`), so memory is zeroed
  on drop without us adding any hardening code ourselves. Residual
  discipline: nothing in this codebase may `.clone()`/`.to_string()` a
  credential into a plain, non-zeroizing `String` — that would silently
  lose this property. Worth checking by eye wherever `username` or
  `app_password` is touched.
- **`zeroize` version pinned to `1.8.2`, not the newer `1.9.0`.** Forced by
  `getfrompass` requiring `zeroize = "=1.8.2"` exactly upstream — a
  different version here would resolve to two incompatible copies of the
  crate. Revisit and upgrade once `getfrompass` itself is updated to allow
  a newer `zeroize` (the user maintains `getfrompass` and plans to do this).
- **Tree/recursive listing (future feature).** Needs an explicit max-depth
  and max-entry cap before shipping, since it means one `PROPFIND` per
  subdirectory encountered — otherwise a single call could fan out into a
  large number of requests against the Nextcloud server.
- **Write operations (future iterations: upload/delete/mkdir/move).** Will
  need a security review at least as rigorous as this one before
  implementation — the blast radius of a sandbox-escape or trust-anchor bug
  changes from "unintended disclosure" to "unintended data loss."
- **Operational guidance for README.** Document that the Nextcloud app
  password used for this integration should be a dedicated, narrowly
  scoped app password (Nextcloud's own feature for this), not the main
  account password — so it can be revoked independently if this
  integration is ever compromised, without affecting the primary account
  credential.

## Update policy

Update the "Current features" checklist as each implementation step lands
(check items off, add the step's test as evidence). Add new backlog items
as soon as a gap is identified, even if it won't be addressed immediately —
this file should always reflect the real current state, not an aspirational
one.
