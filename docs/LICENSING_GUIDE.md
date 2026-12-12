# Licensing guide (for the person who issues licences)

SoleCopy licences work offline. Licences issued for ClearVault CA do not work in SoleCopy; issue new ones (key format `SC-`). Never commit or print the private key. The customer sends a request code (or file). You sign it. They paste your activation code (or import your file).
You sign with a private key. Only you have it.

## Getting keygen-cli

Build it from this repository with `cargo build --release -p keygen-cli`; the program is `target\release\keygen-cli.exe`.
Keep a copy in the same folder as your keys and run it from there in PowerShell as `.\keygen-cli.exe` (PowerShell needs the `.\`).
Never give keygen-cli or the private key to customers.

## One-time setup

1. Pick an empty folder on a safe computer. Run:
   `keygen-cli generate-keys --out-dir D:\solecopy-keys`
2. This makes two files:
   - `private_key.hex`: SECRET. It signs licences.
   - `public_key.hex`: safe to share. The app uses it to check licences.
3. Copy `private_key.hex` to two separate offline media (for example two USB drives). Store them in different places.
4. Delete any other copy of `private_key.hex` from shared or cloud folders.
5. Give `public_key.hex` to whoever builds the app. They save it as
   `crates/licensing/keys/production_public_key.hex`, then build the release.
6. The release build stops with a clear message if that file is missing. That is on purpose.
   (For a local test build only, set `SOLECOPY_ALLOW_TEST_KEY=1`. Never ship that build.)

If the public key in the app changes, every old licence stops working. Generate keys once. Do not redo it.

## Issue a licence

1. The customer enters the organisation name in the app and clicks **Get request code** (a `SCR1-...` code), or saves `SoleCopy_Activation_Request.screq`. They send it to you.
   Check that the firm has paid before you sign. The console makes the licence key.
2. Sign it:
   `keygen-cli sign-request --private-key D:\solecopy-keys\private_key.hex --request customer.screq --out customer.scresp`
3. Send the activation code (`SCA1-...`, shown by the console and printed by `keygen-cli`) to the customer. They paste it in the app. You can send the `customer.scresp` file instead (the console names it `<org>_<last 4 of key>.scresp`); they choose it in the app.
   With a request code: `keygen-cli sign-request --private-key D:\solecopy-keys\private_key.hex --request-code SCR1-...`
4. Optional check: `keygen-cli verify --public-key D:\solecopy-keys\public_key.hex --response customer.scresp`

Use the 1.0.1 (or later) `keygen-cli` and Licence Console. Older copies refuse a 1.0.1 request with "The licence key in the request is not valid."

Each signing adds one line to `licence_register.csv`, next to the private key.
Use `--register <file>` to keep it somewhere else. It has the time, key, organisation, machine ID and licence ID.
Back up the register too. It is your record of who has what.

If the request has no organisation, add `--org "Firm name"`.
If you have no request file, use `sign-manual` with `--machine-id` and `--org`. Add `--key` only if you need to give a key in advance.

## Licence Console (GUI)

If you prefer a web page to the command line, build `keygen-web` (`cargo build --release -p keygen-web`),
copy `keygen-web.exe` next to `private_key.hex` and double-click it. A page opens in your browser
where you can activate a customer, make a new licence key, activate manually and see the register.
It uses the same signing code and the same `licence_register.csv` as keygen-cli.
See [KEYGEN_WEB.md](KEYGEN_WEB.md).

## Customer replaces their PC

A licence works on one computer only. The new PC has a new machine ID.

1. Ask the customer for a new request code (or `.screq`) from the new PC.
2. Check the register. Confirm the old PC is retired.
3. Sign the new request as usual.
4. The tool warns that this organisation already has a licence on another computer. This is expected here.
   Make sure it is a real replacement, not a second copy.

## Never do this

- Never share, email or upload `private_key.hex`.
- Never keep the private key on the build machine or in the repository.
- Never sign a customer licence with `--private-key test`. Anyone can forge that key. The tool prints a warning when you use it.
- Never ship a build made with `SOLECOPY_ALLOW_TEST_KEY=1`.
- Never activate two computers for one purchase.
