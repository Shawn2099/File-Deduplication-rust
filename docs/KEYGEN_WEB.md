# Licence Console (keygen-web)

A small local web page for issuing SoleCopy licences. It does what `keygen-cli` does, with
buttons instead of commands. Internal use only. Keys are `SC-XXXX-XXXX-XXXX-XXXX`; ClearVault CA licences do not work in SoleCopy. Never commit or print the private key. Never give `keygen-web.exe` or the private key to customers.

## How to run

1. Build: `cargo build --release -p keygen-web` (program: `target\release\keygen-web.exe`).
2. Copy `keygen-web.exe` into the folder that holds `private_key.hex`, and double-click it.
3. A console window prints an address like `http://127.0.0.1:52000/#<token>` and your browser opens it.
4. Keep the console window open while you use the page. Close it to stop.

Options (all optional):

| Option | Meaning |
| --- | --- |
| `--private-key <file>` | Private key file. Default: `private_key.hex` next to the exe. |
| `--register <file.csv>` | Licence register. Default: `licence_register.csv` next to the private key. |
| `--no-browser` | Print the address but do not open the browser. |
| `--allow-test-key` | Lets `--private-key test` (the built-in TEST key) work. Testing only. The page shows a red banner. |

If the key file is missing or invalid, the program prints why and exits without starting a server.
The page has four tabs: Activate a customer (paste the `SCR1-` request code, or drop/paste a `.screq`), New licence key, Manual activation, Licence register.

## Security model

The server is for this computer only, but a web page from another site could still try to call it. So:

- It listens on `127.0.0.1` on a random free port; a fresh 32-byte random token is made at each start.
- The token is in the address after `#`, which the browser never sends to any server. The page's script reads it
  and sends it as `X-Keygen-Token` on every `/api/*` call. A wrong or missing token gives 403 (compared in constant time).
- The `Host` header must be exactly `127.0.0.1:<port>` (stops DNS rebinding). An `Origin` header, if present,
  must be exactly `http://127.0.0.1:<port>`. `OPTIONS` gets 403. No CORS headers are ever sent.
- Request bodies over 64 KB get 413. Only `GET /`, `/app.js`, `/app.css` and the `/api` routes exist; all else is 404.
- Pages are sent with a strict Content-Security-Policy (no inline script or style, no external loads),
  `X-Content-Type-Options: nosniff` and `Cache-Control: no-store`. The page works fully offline.
- The private key is never sent to the browser. The page shows only the key fingerprint (first 16 hex digits
  of the public key) and the register path. Page text is set with `textContent`, never as HTML.
- Every issued licence is written to the register, and a licence key already issued to another computer produces a warning. So does an organisation name (case and outer spaces ignored) that already has a licence on another computer under a different key.

## API contract

All `/api/*` calls need the header `X-Keygen-Token`. Bodies are JSON. Errors are `400 {"error": "plain English message"}`
(`403` for security failures, `413` too large, `500` if the register cannot be written; in that case no licence is returned).

| Call | Request | Response |
| --- | --- | --- |
| `GET /api/status` | | `{public_key_fingerprint, test_key, register_path, issued_count}` |
| `POST /api/new-key` | | `{licence_key}` |
| `POST /api/sign-request` | `{request_text, org_override?}` (`request_text` is the `SCR1-` request code or the `.screq` file content) | see below |
| `POST /api/sign-manual` | `{machine_id, licence_key, organisation}` (`licence_key` may be empty: the console then makes the key) | see below |
| `POST /api/verify` | `{response_text}` | `{valid, organisation?, machine_id?, message}` |
| `GET /api/register` | | `{rows: [{issued_at_utc, licence_key, organisation_name, machine_id, licence_id}]}` newest first |

Signing response:

```json
{
  "response_text": "<exact .scresp file content>",
  "activation_code": "SCA1-... (the same bytes as the .scresp file, as text)",
  "file_name": "<org-safe>_<last 4 of key>.scresp",
  "organisation": "...", "machine_id": "...", "licence_key": "...", "licence_id": "...",
  "warnings": ["This licence key was already activated on 1 other computer(s): ..."]
}
```

The signed format is the one the app already accepts. Validation rules (key format, machine ID
`XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX`, organisation at most 120 characters without `|`) live in the
shared `keygen_cli` library, so the CLI and the console cannot disagree.

## Future hosted customer site

The handlers are pure functions (state and JSON in, status and JSON out), so a hosted site can reuse them:

- Keep the private key in a server secret store, never on disk in the web root and never sent to a browser.
- Put payment in front of signing (`/api/sign-request`, `/api/sign-manual`): the key is now made when a request is signed, so sign only after a successful payment.
- Expose only `sign-request` to customers (they upload their `.screq`; the organisation comes from the request).
  Do not expose `sign-manual`, `verify`, `register` or `status`.
- Replace the local token with real customer authentication and TLS, and keep the register in a database
  instead of a CSV, with the same one-key-one-computer warning (or a hard rule).
