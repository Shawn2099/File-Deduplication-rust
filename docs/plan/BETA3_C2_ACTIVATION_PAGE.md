# Beta 3, Chunk C2: one activation page

Branch: `feat/beta3-tester-fixes`. Read `AGENTS.md` first. Sonnet builds this, Haiku runs the checks, and the user does the click-through at the end.
Commit message: `Beta 3 C2: one-page offline activation` plus the attribution lines.

## Why

Beta tester 1 found activation confusing. Today the flow has these problems:
- `activate_lifetime_licence.html` has a "Continue" button that does not activate anything. It sends the user on to a second page.
- `offline_activation.html` asks for the organisation and key again.
- That page has three unordered buttons: Create Request, Copy Request and Export Request File.
- The support email address is never shown.
- Licence Management has two separate entries.
- The mock scripts still contain online-activation states ("Validating…", "No Internet Connection", "Already activated on another computer"), but V1 is offline only.

## Settled facts from the code (do not re-investigate)

- `export_activation_request(licenceKey, organisation)` (in `src-tauri/src/commands/licence.rs`) validates the key and organisation **before** it opens the Save dialog.
  - On success it returns the saved path. If the user cancels the Save dialog, it returns `null`.
  - Errors:
    - `invalid_licence_key`
    - `invalid_input`, which concerns the organisation (empty, more than 120 characters, contains `|`, or contains control characters). Its message is `MSG_INVALID_ORGANISATION`.
    - `export_failed`
- `import_activation_response(text)` needs **only** the reply.
  - The signed reply already carries the machine ID, licence key and organisation.
  - With `text` it uses the pasted text. With `null` it opens the file picker; cancelling the picker returns `null`.
  - Errors:
    - `invalid_activation_response`
    - `wrong_computer`
    - `internal` (the licence could not be saved; the message is `MSG_LICENCE_NOT_SAVED`)
- **Therefore step 3 never depends on steps 1 and 2.** Step 3 is always usable, even if the saved state is lost. The saved "pending" state only decides which step is highlighted and what the step 1 and 2 summaries show. **This is why no backend change is needed.**
- `get_licence_info` returns `status` (`trial`, `licensed`, `trial_exhausted` or `invalid`), `organisation` and `licence_key_masked` (`****-****-****-1234`).
- Organisation name on reports: once activated, reports use the organisation signed into the licence (`LicenceInfo.organisation`). The app has no other way to set or change it. (Checked: Settings and Report Preferences have no organisation field.)

## Decisions

1. **The surviving file is `ui/app/activate_lifetime_licence.html`.**
   - Trial Welcome ("Already have a key?"), Trial Exhausted and Licence Management already link to it, so most entry points need no change.
   - Its body is rebuilt as the three-step page.
   - Step 3's markup (the textarea and the choose-file button) moves over from `offline_activation.html`.
2. **Pending state goes in `localStorage`.**
   - Key: `cvActPending`. Value: `{"org":"…","key":"…","path":"…","savedAt":"<ISO time>"}`.
   - Tauri on Windows keeps localStorage in the WebView2 profile, so it survives app restarts. The app has no incognito setting.
   - Storing the plain key is acceptable. The `.cvreq` file the user just saved holds the same key in plain text, and the key is useless without a reply signed by the vendor for this computer's machine ID.
   - Keeping the key lets "Save request file again" and "Change details" work without retyping.
   - The page always **shows** the key masked.
   - The stored value is removed in three cases:
     - after a successful activation;
     - on "Change details";
     - on page load if `get_licence_info` says `licensed`.
   - If the value is missing or will not parse, use the empty state. Never throw.
3. **No backend change.** Do not touch Rust.
   - `create_activation_request` stays registered but the UI stops calling it, because `export_activation_request` already validates.
   - Do not remove the command, its permission or its tests.
4. **Errors appear inline** in the step where they happen: red text under a field, or a red box in the step.
   - The modal is kept **only** for the success message.
   - This removes the "Try Again" modal plumbing and the second set of modal IDs.
5. **The support email is shown as text with a small Copy button.**
   - Do not use `mailto:`. No opener plugin is configured, and the webview would navigate or do nothing.
   - The Copy button copies the address to the clipboard. Its label changes to "Copied" for 2 seconds; no toast is needed.
   - The Copy button is allowed alongside the single request button "Save request file", because it only copies the address and does nothing with the request.
6. **Choosing the response file activates immediately**, as it does today (picker, then import). Pasted text needs the Activate button.
7. **This chunk overrides the `PHASE6_CHUNKS.md` rule** "all 39 Stitch pages stay", by the user's decision. The pages removed are `offline_activation.html` and the six activation `dialog_*` pages, which nothing references (listed below). All other `dialog_*` and `state_*` pages stay.

## Page layout and copy

The page is `activate_lifetime_licence.html`. Keep the existing title bar, app menu and window controls exactly as they are.

- `<title>`: `Activate Licence — ClearVault CA`

**Left sidebar.** It has two entries, the same on this page and on `licence_management.html`:
- "Licence Details" (icon `verified_user`, link `licence_management.html`)
- "Activate Licence" (icon `vpn_key`, link `activate_lifetime_licence.html`)
- The current page uses the existing active style (`bg-light-surface-variant text-light-primary font-label text-label-sm`).

**Heading section**
- H1: `Activate ClearVault CA`
- Intro: `Activation works without an internet connection. Follow the three steps below. You can stop after step 2 and come back when the ClearVault team replies.`

**Step cards.** There are three cards. Each card's header has a number badge and a title.
- The badge is a circle `w-7 h-7 rounded-full`:
  - Current step: `bg-light-primary text-light-on-primary` with the number.
  - Finished step: `bg-light-secondary-container text-light-secondary` with the icon `check`.
  - Other steps: `bg-light-surface-variant text-light-on-surface-variant` with the number.
- The current step's card gets `border-light-primary`; the others keep `border-light-outline-variant`.

### ① Your details (`#step1`)
Form, visible in the empty state (`#step1-form`):
- Label: `Organisation Name *`
  - Input `#org-name`. Placeholder: `Enter your firm or organisation name`.
  - Help: `Shown on your PDF and Excel reports. It is fixed into your licence, so check the spelling.`
  - Error `#org-error` (hidden): `Please enter your organisation name.` For `invalid_input`, show the backend message instead.
- Label: `Licence Key *`
  - Input `#licence-key`. Placeholder: `CVCA-XXXX-XXXX-XXXX-XXXX`. Set `autocomplete="off" spellcheck="false"` and use the mono font.
  - Help: `From your purchase email.`
  - Error `#key-error` (hidden): `Please enter your licence key.` For `invalid_licence_key`: `This licence key is not valid. Check it against your purchase email and try again.`

Summary, visible in the pending state (`#step1-summary`):
- `Organisation: <org>` and `Licence key: ****-****-****-<last 4>`.
- A text button `Change details` (`data-on-click="startOver()"`).

### ② Send the request (`#step2`)
Empty state:
- Primary button `#save-request`, label `Save request file`, icon `download`, `data-on-click="saveRequestFile()"`.
- Text below the button:
  - `This saves a small file named ClearVault_Activation_Request.cvreq on this computer.`
  - `Then email the saved file to` **support@innoviztatechnologies.com** followed by a `Copy` button (`data-on-click="copySupportEmail()"`, same look as the Licence ID Copy button on Licence Management).
  - `You can close ClearVault and come back when they reply.`
- Error box `#step2-error` (hidden):
  - For `export_failed`: `The request file could not be saved. Try saving it to another folder, such as Documents.`
  - For any other error: the error message, or `Something went wrong. Please try again.` if there is none.

Pending state (`#step2-done`):
- `Request file saved on <date, e.g. 7 December 2026>.` Format the date the same way as `formatDate` in `wire/licence_info.js` (`toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" })`).
- `Saved to: <path>`. Use `break-all` and the mono font. Omit this line if no path is stored.
- `Email this file to` **support@innoviztatechnologies.com** with the `Copy` button, then `You can close ClearVault and come back when they reply.`
- A secondary button `Save request file again` (`data-on-click="saveRequestFile()"`). It uses the stored org and key.

### ③ Import the reply (`#step3`)
This step is always enabled.
- Text: `When the ClearVault team replies, choose the response file they sent, or paste the reply text below and select Activate.`
- Button `#choose-response-file`, label `Choose response file`, icon `folder_open` (`data-on-click="chooseResponseFile()"`).
- Label `Or paste the reply text`, then textarea `#response-text` (rows 4, mono, `spellcheck="false"`). Placeholder: `Paste the whole reply here`.
- Primary button `Activate` (`data-on-click="activateFromText()"`). It sits inside the step 3 card, below the textarea.
- Error box `#step3-error` (hidden). It holds a bold title line plus text:
  - Empty paste:
    - Title: none.
    - Text: `Paste the reply text, or choose the response file.`
  - `invalid_activation_response`:
    - Title: `This reply could not be read`.
    - Text: `Choose the file the ClearVault team sent, or paste the whole reply text, then try again.`
  - `wrong_computer`:
    - Title: `This reply is for a different computer`.
    - Text: `Activate on the computer that saved the request file, or email support@innoviztatechnologies.com for help.`
  - `internal`, or anything else:
    - Title: `Could not activate`.
    - Text: the error message, or `Something went wrong. Please try again.`

### Activated panel (`#activated-panel`)
This panel replaces all three steps when the computer is licensed.
- Icon `check_circle` in the secondary colours.
- Title: `ClearVault CA is activated on this computer.`
- Rows: `Organisation: <info.organisation>` and `Licence key: <info.licence_key_masked>`.
- Primary link `View licence details` to `licence_management.html`.

### Success modal (after a successful import)
Keep the existing modal markup and IDs `activation-modal-backdrop`, `activation-modal-body` and `activation-modal-footer`.
- Title: `Licence Activated Successfully`
- Text: `ClearVault CA is now activated for your organisation.`
- Rows: Organisation Name `<info.organisation>` and Licence Type `Lifetime`.
- Footer link: `Continue to ClearVault CA`, to `licence_management.html`.

### Footer
- Left: a `Back` link (icon `arrow_back`) to `licence_management.html`. Today it goes to `trial_welcome.html`, which is wrong for licensed and trial-exhausted users.
- Nothing on the right. Activate now sits inside step 3.

### Removed from the page
- The "About your ClearVault CA licence" box. The intro text replaces it.
- The states `state-loading`, `state-invalid`, `state-offline-error` and `state-success`.
- The "Continue" button.

## JS behaviour

### `ui/app/js/activate_lifetime_licence.js`
This is the mock used for the design preview. Keep only these:
- `toggleAppMenu`
- `showModal`
- `closeModal`
- the cvMenuListener click and keydown block

Delete `activateLicence`, `hideAllStates`, `closeModalAndFocusKey`, `hideOnlineOrgError` and all the online branches (`OFFLINE`, `USED`, Validating).

In a plain browser preview the page renders in the empty state and the step buttons do nothing. That is acceptable; do not write preview stubs.

### `ui/app/wire/activation.js`
Rewrite this file for the one page and keep it short.
- Remove the `offline` branching, `showOfflineModal`/`closeOfflineModal`, `generateRequestCode`, `copyRequestCode`, `lastRequest`, the `sessionStorage` `cvActOrg`/`cvActKey` code and the second page's section.
- Start with `if (!cv.inTauri) return;`, as today.

States: `empty`, `pending` and `activated`. One function, `render(state, data)`, toggles `hidden` on these elements:
- `#steps`
- `#activated-panel`
- `#step1-form`
- `#step1-summary`
- `#step2-empty`
- `#step2-done`

It also sets the badge and border classes and fills the summary text with `textContent`. Never use `innerHTML` for user data; where HTML is built, use `cv.escapeHtml`.

| State | Shown | Current step |
|---|---|---|
| empty | steps; step1-form; step2-empty | 1 (step 3 still usable) |
| pending | steps; step1-summary; step2-done | 3; steps 1 and 2 show the tick |
| activated | activated-panel only | n/a |

**On load**
```
pending = readPending()          // JSON.parse in try/catch; valid only if org and key are non-empty strings
cv.invoke("get_licence_info")
  .then(info => info && info.status === "licensed"
        ? (clearPending(), render("activated", info))
        : render(pending ? "pending" : "empty", pending))
  .catch(() => render(pending ? "pending" : "empty", pending))
```
Render from localStorage synchronously first (`pending` or `empty`), then switch to `activated` only if the call says licensed. This way a returning user never sees the step ① form flash before step ③.

**`saveRequestFile()`**
1. In the pending state, use the stored `{org, key}`. Otherwise use the trimmed values of `#org-name` and `#licence-key`.
2. Clear old errors.
3. If the org is empty, show `#org-error` and focus the input. If the key is empty, show `#key-error`. Then return.
4. Disable `#save-request` and the "again" button (`disabled` attribute plus the `opacity-60` class).
5. Call `cv.invoke("export_activation_request", { licenceKey: key, organisation: org })`.
6. Handle the result:
   - `null` (cancelled): do nothing and stay in the same state.
   - A path: call `writePending({ org, key, path, savedAt: new Date().toISOString() })`, then `render("pending", …)`.
   - An error:
     - `invalid_licence_key` or `invalid_input`: first, if the state is pending (stored data was bad), call `startOver()` so the form is visible. Then show the matching field error.
     - Anything else: show `#step2-error`.
7. In a `finally` block, re-enable the buttons.

**`startOver()`** ("Change details"): call `clearPending()`, `render("empty")`, then prefill `#org-name` and `#licence-key` with the old values so the user can edit them.

**`copySupportEmail()`**
- Call `navigator.clipboard.writeText("support@innoviztatechnologies.com")` and swallow any failure.
- Set the label `<span>` inside the clicked button to `Copied`, then back to `Copy` after 2 seconds. Change only the span, not the button's `textContent`, which would delete the icon.
- Use the `this` argument (`data-on-click="copySupportEmail(this)"`) to find the button; there are two Copy buttons.

**`chooseResponseFile()`**: clear `#step3-error`, then call `importResponse(null)`.

**`activateFromText()`**: take the trimmed text from `#response-text`. If it is empty, show the "Paste the reply text…" error. Otherwise call `importResponse(text)`.

**`importResponse(text)`**: call `cv.invoke("import_activation_response", { text })`.
- `null` means the picker was cancelled: do nothing.
- On success, call `clearPending()` and show the success modal.
- On error, show `#step3-error` using the copy above.

Masking helper: `"****-****-****-" + key.replace(/[^A-Za-z0-9]/g, "").slice(-4).toUpperCase()`.

All functions used by `data-on-click` must be assigned as `window.<name> = …` in `wire/activation.js`, so that `scripts/check-ui-actions.mjs` finds them. `closeModal` comes from the mock JS.

## Files

**Change**
- `ui/app/activate_lifetime_licence.html`: new body as above. Script tags stay in this order: `js/activate_lifetime_licence.js`, `app.js`, `wire/activation.js`. Do not add inline `<script>`, `<style>`, `style=""` or `on*=` attributes (CSP: `script-src 'self'; style-src 'self'`).
- `ui/app/js/activate_lifetime_licence.js`: strip the online mocks, as described above.
- `ui/app/wire/activation.js`: rewrite, as described above.
- `ui/app/licence_management.html`: the sidebar becomes two entries (Licence Details, Activate Licence). Delete the `offline_activation.html` entry. The footer `#lic-activate` link stays on `activate_lifetime_licence.html`.
- `ui/app/trial_exhausted.html`: rename the button text `Enter Licence Key` to `Activate Licence`. The link is unchanged.
- `ui/app/wire/results.js` (line ~184, trial note): make "Activate a licence" a link: `<a href="activate_lifetime_licence.html" class="text-light-primary underline">Activate a licence</a>`. Nothing else changes.
- `scripts/import-stitch.py`: point the `OfflineActivation` link at `activate_lifetime_licence`. Add `SKIP = {"offline_activation", "dialog_activation_request_ready", "dialog_activation_successful", "dialog_invalid_activation_response", "dialog_invalid_licence_key", "dialog_licence_already_activated", "dialog_no_internet_connection"}` and skip those folders in `main()`, so a re-run does not recreate the deleted pages.
- `docs/INSTALL.md` line 17: replace `(Licence → Activation Request)` with `(Menu → Licence Management → Activate Licence: save the request file, email it to support@innoviztatechnologies.com, then import the reply)`.
- `docs/prd/ClearVault_CA_PRD_Addendum_UI_and_Decisions.md` §9 register: add the row `| Licence activation (V1) | One page, three steps: your details, save the request file and email it to support@innoviztatechnologies.com, import the reply (file or pasted text). The page remembers a saved request across restarts. Replaces the PRD 4.4 two-stage screen, Copy Code and the online-activation dialogs |`.
- `ui/app/vendor/tailwind.css`: rebuild it (see below).

**Unchanged:** `trial_welcome.html` (it already links to `activate_lifetime_licence.html`), all Rust, `capabilities/default.json` and `build.rs`.

**Delete.** Before deleting each file, Haiku or Sonnet greps its name across the repo, excluding `docs/ui/` (the Stitch sources stay) and old plan docs. Only these may match: the file itself, `import-stitch.py` (SKIP) and this plan.
- `ui/app/offline_activation.html`
- `ui/app/js/offline_activation.js`
- `ui/app/dialog_activation_request_ready.html`
- `ui/app/dialog_activation_successful.html`
- `ui/app/dialog_invalid_activation_response.html`
- `ui/app/dialog_invalid_licence_key.html`
- `ui/app/dialog_licence_already_activated.html`
- `ui/app/dialog_no_internet_connection.html`

**Tailwind**
- `ui/tailwind.config.js` scans `app/*.html` and `app/**/*.js`.
- Prefer classes already used on the two old pages.
- These classes are **not** in the compiled CSS today: `list-decimal`, `select-all`, `hover:underline` and `disabled:opacity-50`. Avoid them, or accept that the rebuild adds them.
- Either way, rebuild at the end with `cd ui && npm run build:css` and commit `ui/app/vendor/tailwind.css`. Deleted pages may have been the only users of some classes, and new classes must be compiled.
- Keep the `/*! tailwindcss v3.4.17 … */` banner.

## Edge cases

- **Cancelled Save dialog:** nothing changes and nothing is stored.
- **Cancelled file picker:** nothing happens and no error is shown.
- **localStorage wiped or corrupt:** the page shows the empty state, and step 3 still activates with the reply.
- **"Change details" after emailing a request:** an earlier reply still activates (with the organisation in that reply). That is acceptable and needs no extra handling.
- **Already licensed, page opened from the sidebar:** the activated panel shows, and any stored pending value is cleared.
- **Status `invalid`** (the saved licence is broken): treat it like the trial, so the steps are shown.
- **Organisation containing `|` or longer than 120 characters:** `#org-error` shows the backend message.
- **A key typed with spaces or lower case:** the backend normalises it, so do not validate the format in JS.
- **Double-click on Save:** the buttons are disabled while the call runs.
- **Pasted reply with extra whitespace or line breaks:** the backend trims it, so send it as it is (trimmed).
- **A very long path:** `break-all` stops it overflowing.

## Haiku checks (run from the repo root and report each result)

Run checks 2–5 with the **Bash tool (Git Bash)**, not PowerShell. The quoting in the commands only works in Bash.

1. `node scripts/check-ui-actions.mjs` prints `OK: …`.
2. `grep -rn --exclude-dir=node_modules --exclude-dir=vendor "offline_activation\|cvActOrg\|cvActKey\|state-offline-error\|state-loading\|No Internet Connection\|generateRequestCode\|copyRequestCode\|exportRequestFile\|activateOffline\|showOfflineModal" ui/app scripts src-tauri/src docs/INSTALL.md`. The only allowed matches are the `SKIP`/`LINKS` lines in `import-stitch.py`. (`state-loading` is used only by the old activation page today, so any match is a leftover.)
3. Every deleted file name greps to nothing in `ui/`, `src-tauri/`, `scripts/` (except SKIP) and `docs/INSTALL.md`.
4. The link check below prints `links OK`.
   ```
   node -e "const fs=require('fs'),p=require('path'),r='ui/app';let bad=[];for(const f of [...fs.readdirSync(r).filter(x=>x.endsWith('.html')),...['js','wire'].flatMap(d=>fs.readdirSync(p.join(r,d)).map(x=>d+'/'+x))]){const s=fs.readFileSync(p.join(r,f),'utf8');for(const m of s.matchAll(/(?:href=|location\.href\s*=\s*)[\"'\`]([a-z_]+\.html)/g))if(!fs.existsSync(p.join(r,m[1])))bad.push(f+' -> '+m[1])}console.log(bad.length?bad.join('\n'):'links OK')"
   ```
5. CSP hygiene in the changed page. Each of these must print nothing:
   - `grep -n " on[a-z]*=\| style=\|<style\|<script>" ui/app/activate_lifetime_licence.html`
   - Also run `grep -n "innerHTML" ui/app/wire/activation.js`. This one may print matches (the success modal). Report each line, and check that it inserts only fixed text or values passed through `esc()`.
6. `cd ui && npm run build:css`, then `git diff --stat -- app/vendor/tailwind.css`. Run it again after the commit and confirm `git diff --exit-code -- app/vendor/tailwind.css` exits 0.
7. `cargo test --release -p clearvault-ca licence` passes. No Rust changed; this confirms the licence commands are untouched.
8. `git status` shows only the files listed in this plan.

## Manual click-through (the user, on the installed or `tauri dev` build)

You need a test licence key and the keygen tool (`keygen-cli` or `keygen-web`) to sign a reply.
1. Trial Welcome → `Already have a key?`. The page opens at step ① and step ③ is visible.
2. Click `Save request file` with both fields empty. A red message appears under Organisation Name. Fill it in, leave the key empty, and click again. A red message appears under Licence Key.
3. Enter the key `CVCA-1234` and click `Save request file`. You see "This licence key is not valid…", and no Save dialog opens.
4. Enter a real key, click `Save request file`, and cancel the Save dialog. Nothing changes.
5. Click `Save request file` again and save. You should see:
   - Step ① shows a tick with the organisation and the masked key.
   - Step ② shows "Request file saved on …" and the path.
   - Step ③ is highlighted.
6. Click `Copy` next to the email address and paste it somewhere. It reads `support@innoviztatechnologies.com`.
7. Close ClearVault and start it again. Menu → Licence Management → `Activate Licence`. The page lands on step ③, with steps ① and ② ticked.
8. Click `Change details`. The form comes back with your values filled in. Click `Save request file` to save again.
9. Paste `hello` and click `Activate`. You see "This reply could not be read".
10. Choose a reply signed for a different machine ID. You see "This reply is for a different computer".
11. Click `Choose response file` and cancel. Nothing happens.
12. Choose the correct reply file. You see the "Licence Activated Successfully" dialog, and `Continue to ClearVault CA` opens Licence Details showing ACTIVE.
13. Open `Activate Licence` from the sidebar. You see "ClearVault CA is activated on this computer." and no steps.
14. On another trial machine, or after removing the licence, repeat steps 5 and 12 by pasting the reply text instead of choosing the file.
15. Check Trial Exhausted → `Activate Licence`, the Licence Management footer `Activate Licence` button, and the "Activate a licence" link in the results trial note. All three open this page.

## Do not

- Change any Rust code, IPC command, capability or `build.rs`.
- Add online-activation states, a "Copy request" button, `mailto:` links or toasts.
- Lock or disable step ③ in any state.
- Show the full licence key anywhere after step ①.
- Log, `console.log` or send the key, organisation or path anywhere.
- Add inline scripts, `style` attributes or `on*=` attributes. Do not loosen the CSP.
- Delete any other `dialog_*`/`state_*` page, `main_application_menu.html` or the Stitch sources under `docs/ui/`.
- Edit the main PRD. The Addendum row records the change, and the Addendum takes precedence over the PRD.
- Add a framework, a new helper file or tests beyond the checks above.
- Upgrade Tailwind or change `tailwind.config.js`.
