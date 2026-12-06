// Offline activation. Two pages share this file:
//  * activate_lifetime_licence.html: organisation + licence key, checked by the backend, then
//    on to the offline page.
//  * offline_activation.html: Stage 1 creates/saves the request file, Stage 2 imports the
//    signed response (file or pasted text).
// The mock handlers in those pages' inline scripts are replaced here.
(function () {
  if (!cv.inTauri) return;

  const $ = (id) => document.getElementById(id);
  const esc = (s) => cv.escapeHtml(s);
  const ORG = "cvActOrg";
  const KEY = "cvActKey";
  const offline = !!$("offline-org-name");

  const modal = (body, footer) => (offline ? window.showOfflineModal : window.showModal)(body, footer);
  const closeModal = () => (offline ? window.closeOfflineModal : window.closeModal)();
  window._cvCloseDialog = closeModal;

  const BTN_GHOST = "h-10 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-md";
  const BTN_MAIN = "h-10 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm";
  const ICON_BAD = '<div class="w-10 h-10 rounded-full bg-red-50 border border-red-200 text-red-700 flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[22px]">error</span></div>';

  function errorDialog(title, text, focusId) {
    modal(
      `<div class="flex items-start gap-gutter-md">${ICON_BAD}<div class="flex flex-col gap-1.5"><h2 class="font-headline text-title-md text-light-on-surface">${esc(title)}</h2><p class="font-body text-body-md text-light-on-surface-variant">${esc(text)}</p></div></div>`,
      `<button type="button" id="dlg-ok" class="${BTN_MAIN}">${focusId ? "Try Again" : "OK"}</button>`
    );
    $("dlg-ok").addEventListener("click", () => {
      closeModal();
      const el = focusId && $(focusId);
      if (el) el.focus();
    });
  }

  const keyError = (focusId) => errorDialog("Invalid Licence Key", "The licence key you entered could not be verified. Please check the key and try again.", focusId);

  // ---- activate_lifetime_licence.html -------------------------------------------------
  if (!offline && $("licence-key")) {
    const hideStates = () => { try { window.hideAllStates(); } catch (_) {} };
    window.activateLicence = async function () {
      const orgInput = $("org-name");
      const org = orgInput.value.trim();
      if (!org) { $("online-org-error").classList.remove("hidden"); orgInput.focus(); return; }
      $("online-org-error").classList.add("hidden");
      const key = $("licence-key").value.trim();
      hideStates();
      try {
        await cv.invoke("create_activation_request", { licenceKey: key, organisation: org });
      } catch (e) {
        if (e.code === "invalid_licence_key") keyError("licence-key");
        else errorDialog("Could not continue", e.message || "Please try again.");
        return;
      }
      try { sessionStorage.setItem(ORG, org); sessionStorage.setItem(KEY, key); } catch (_) {}
      location.href = "offline_activation.html";
    };
    return;
  }

  if (!offline) return;

  // ---- offline_activation.html ----------------------------------------------------------
  try {
    if (sessionStorage.getItem(ORG)) $("offline-org-name").value = sessionStorage.getItem(ORG);
    if (sessionStorage.getItem(KEY)) $("offline-licence-key").value = sessionStorage.getItem(KEY);
  } catch (_) {}
  $("offline-licence-key").addEventListener("input", () => $("offline-key-error").classList.add("hidden"));

  let lastRequest = null;

  // The organisation and key from the form, or null after showing what is missing.
  function fields() {
    const org = window.requireOfflineOrg();
    if (!org) return null;
    const key = $("offline-licence-key").value.trim();
    if (!key) { $("offline-key-error").classList.remove("hidden"); $("offline-licence-key").focus(); return null; }
    return { licenceKey: key, organisation: org };
  }

  function requestFailed(e) {
    if (e.code === "invalid_licence_key") {
      $("offline-key-error").classList.remove("hidden");
      keyError("offline-licence-key");
    } else if (e.code === "invalid_input") {
      $("offline-org-error").textContent = e.message;
      $("offline-org-error").classList.remove("hidden");
    } else {
      errorDialog("Could not create the request", e.message || "Please try again.");
    }
  }

  window.generateRequestCode = async function () {
    const f = fields();
    if (!f) return;
    try {
      lastRequest = await cv.invoke("create_activation_request", f);
    } catch (e) { requestFailed(e); return; }
    $("request-code-display").textContent = `Computer ID ${lastRequest.machine_id}`;
    $("request-org-display").textContent = lastRequest.organisation_name;
    $("request-output-box").classList.remove("hidden");
    window.openRequestReadyModal();
  };

  window.exportRequestFile = async function () {
    const f = fields();
    if (!f) return;
    try {
      const saved = await cv.invoke("export_activation_request", f);
      if (!saved) return; // cancelled
      if (!lastRequest) await window.generateRequestCode();
      window.showToast("Request file saved");
    } catch (e) { requestFailed(e); }
  };

  window.copyRequestCode = function () {
    if (!lastRequest) { window.showToast("Create the request first"); return; }
    const text = JSON.stringify(lastRequest);
    if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(text).catch(() => {});
    window.showToast("Request copied to clipboard");
  };

  function success(info) {
    try { sessionStorage.removeItem(ORG); sessionStorage.removeItem(KEY); } catch (_) {}
    modal(
      `<div class="flex flex-col gap-gutter-md">
        <div class="flex items-start gap-gutter-md">
          <div class="w-10 h-10 rounded-full bg-light-secondary-container text-light-secondary flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[24px]">check_circle</span></div>
          <div class="flex flex-col gap-1">
            <h2 class="font-headline text-title-md text-light-on-surface">Licence Activated Successfully</h2>
            <p class="font-body text-body-md text-light-on-surface-variant">ClearVault CA has been successfully activated for your organisation.</p>
          </div>
        </div>
        <div class="rounded border border-light-outline-variant bg-light-surface-container-low divide-y divide-light-outline-variant">
          <div class="px-3.5 py-2.5 flex items-center justify-between gap-2"><span class="font-body text-body-sm text-light-on-surface-variant">Organisation Name</span><span class="font-label text-label-sm text-light-on-surface">${esc(info.organisation || "")}</span></div>
          <div class="px-3.5 py-2.5 flex items-center justify-between gap-2"><span class="font-body text-body-sm text-light-on-surface-variant">Licence Type</span><span class="font-label text-label-sm text-light-on-surface">Lifetime</span></div>
        </div>
      </div>`,
      `<a href="licence_management.html" class="h-10 inline-flex items-center ${BTN_MAIN.replace("h-10 ", "")}">Continue to ClearVault CA</a>`
    );
  }

  async function importResponse(text) {
    try {
      const info = await cv.invoke("import_activation_response", { text });
      if (info) success(info); // null: the file dialog was cancelled
    } catch (e) {
      if (e.code === "wrong_computer") {
        errorDialog("Licence Not For This Computer", "This activation response was issued for a different computer. Please contact the ClearVault team.");
      } else if (e.code === "invalid_activation_response") {
        errorDialog("Invalid Activation Response", "The activation response could not be verified. Please check the response supplied by the ClearVault team.", "response-code");
      } else {
        errorDialog("Could not activate", e.message || "Please try again.");
      }
    }
  }

  window.activateOffline = function () {
    const text = $("response-code").value.trim();
    const err = $("offline-error");
    err.classList.add("hidden");
    if (!text) { err.classList.remove("hidden"); return; }
    importResponse(text);
  };

  $("choose-response-file").addEventListener("click", () => {
    $("offline-error").classList.add("hidden");
    importResponse(null);
  });
})();
