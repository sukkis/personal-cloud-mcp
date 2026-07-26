# personal-cloud-mcp

An MCP server providing tools to interact with a self-hosted personal cloud
(starting with file operations over WebDAV).

Status: early development — not yet usable.

## Credentials

This server never reads Nextcloud credentials from a config file or
environment variable. It reads them via [`pass`](https://www.passwordstore.org/),
through the [`getfrompass`](https://crates.io/crates/getfrompass) crate.
Set these three entries before running the server:

- `personal-cloud-mcp/nextcloud/host`
- `personal-cloud-mcp/nextcloud/username`
- `personal-cloud-mcp/nextcloud/app_password`

`username` must be your Nextcloud **user ID** (the name in your WebDAV
path, e.g. `remote.php/dav/files/<user ID>/...`), not necessarily the email
address you log in with — Nextcloud allows login via email while the
internal user ID stays a plain username. Check your Nextcloud personal
settings if you're not sure which one you have.

Use a dedicated Nextcloud **app password** for `app_password` — not your
main account password — so it can be revoked independently if this
integration is ever compromised, without affecting your primary account
credential.

TLS certificate validation is always enforced and there is no setting to
disable it. If your Nextcloud instance uses a self-signed certificate, add
its CA to your system's trust store (or get a proper certificate) rather
than looking for a way to bypass this — there isn't one, intentionally.

## Running the tests locally against your real Nextcloud instance

Most tests run against a mocked Nextcloud server and need no setup. One
test is gated behind the `local` Cargo feature and calls your real
Nextcloud instance instead — it never runs in CI or a plain `cargo test`.
Run it with `cargo test --features local` (or `just test`, see `Justfile`).

To run it:

1. Configure the three `getfrompass` entries above.
2. Make sure at least one file or directory exists in your `ai-sandbox`
   folder (e.g. drop in a file named `hello`) — the test only checks that
   something comes back, not any specific contents.

If this test fails with a network/connectivity error, don't assume your
Nextcloud instance is down before ruling out your own network path first:
running it inside a sandboxed/containerized dev environment (e.g. a coding
assistant's sandbox) can fail even when the real instance is fine, if that
sandbox has broken IPv6 routing or a blocked IPv4 fallback to your host.
Try the same request (e.g. `curl -v https://<your-host>/status.php`) from
your actual host machine before concluding anything about the remote
server.

## Manually testing the running server

Beyond the automated tests, it's worth actually running the compiled
binary as a real process at least once — this exercises the real stdio
transport and a real network round-trip together, which the automated
tests (in-memory transport, or a mocked/no server at all) don't cover on
their own.

1. Build it:
   ```bash
   cargo build
   ```

2. Configure the three `getfrompass` entries (see Credentials above), and
   make sure `ai-sandbox` has at least one file or directory in it.

3. Create a file with a real MCP session — one JSON-RPC message per line.
   Save exactly this as `/tmp/mcp-test-input.jsonl` (a plain text editor is
   the most reliable way; some terminals corrupt long pasted lines or
   heredocs — see the troubleshooting note below if you hit that):

   ```
   {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"manual-test","version":"0.0.1"}}}
   {"jsonrpc":"2.0","method":"notifications/initialized"}
   {"jsonrpc":"2.0","id":2,"method":"tools/list"}
   {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_files","arguments":{}}}
   ```

   **The file must end with a newline after the last line.** Without one,
   the last message is silently dropped (the stdio transport reads
   newline-delimited JSON, and an unterminated final line never counts as
   complete) — you'd see responses for `initialize`/`tools/list` but
   nothing for the `tools/call`. Check with:
   ```bash
   wc -l /tmp/mcp-test-input.jsonl   # should say 4
   cat -A /tmp/mcp-test-input.jsonl  # every line should end in `$`, nothing else
   ```

4. Run it, capturing stdout and stderr separately. `list_files` makes a
   real network call, so keep the pipe open a couple seconds past the
   input so it has time to finish before stdin closes:
   ```bash
   (cat /tmp/mcp-test-input.jsonl; sleep 2) | ./target/debug/personal-cloud-mcp 2>stderr.log 1>stdout.log
   ```

5. Check the results:
   ```bash
   wc -l stdout.log   # should say 3 — one response per request (the notification gets no response)
   cat stdout.log
   ```
   The third line's `result.structuredContent` should show
   `{"path": "ai-sandbox", "entries": [...]}` matching what's actually in
   your sandbox folder. `stdout.log` should contain *only* these 3
   JSON-RPC response lines — nothing else — confirming logs never land on
   the same stream as the protocol.

6. Check `stderr.log` for the `tracing` logs, and confirm your app
   password never appears in it (fetched via command substitution so it's
   never typed out or left in your shell history):
   ```bash
   cat stderr.log
   grep -qF "$(pass show personal-cloud-mcp/nextcloud/app_password)" stderr.log \
     && echo "LEAK FOUND — investigate" || echo "clean, no leak"
   ```

7. Clean up the scratch files when done:
   ```bash
   rm /tmp/mcp-test-input.jsonl stdout.log stderr.log
   ```

**Troubleshooting a mangled input file:** some terminals hard-wrap long
pasted lines (corrupting the `initialize` line, the longest one) or fail
to recognize a pasted heredoc's closing delimiter (leaving a literal `EOF`
in the file). If `cat -A` shows anything other than exactly 4 clean lines,
recreate the file with a text editor rather than a terminal paste.
