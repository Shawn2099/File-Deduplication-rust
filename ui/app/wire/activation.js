// One-page offline activation (activate_lifetime_licence.html): save the request file, email it,
// then import the signed reply. A saved request is remembered in localStorage so the page can
// pick up at step 3 after a restart. Step 3 never depends on it: the reply carries everything.
(function () {
  if (!cv.inTauri) return;

  const $ = (id) => document.getElementById(id);
  const esc = (s) => cv.escapeHtml(s);
  const PENDING = "cvActPending";
  const EMAIL = "support@innoviztatechnologies.com";

  const mask = (key) => "****-****-****-" + String(key).replace(/[^A-Za-z0-9]/g, "").slice(-4).toUpperCase();
  const show = (id, on) => $(id).classList.toggle("hidden", !on);
  const formatDate = (iso) => {
    const d = new Date(iso);
    return isNaN(d) ? "" : d.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
  };

  function readPending() {
    try {
      const p = JSON.parse(localStorage.getItem(PENDING));
      return p && typeof p.org === "string" && p.org && typeof p.key === "string" && p.key ? p : null;
    } catch (_) { return null; }
  }
  function writePending(p) { try { localStorage.setItem(PENDING, JSON.stringify(p)); } catch (_) {} }
  function clearPending() { try { localStorage.removeItem(PENDING); } catch (_) {} }

  let state = "empty";
  let pending = null;

  function setBadge(n, current, done) {
    const b = $("badge" + n);
    b.className = "w-7 h-7 rounded-full flex items-center justify-center shrink-0 font-label text-label-sm " +
      (done ? "bg-light-secondary-container text-light-secondary"
        : current ? "bg-light-primary text-light-on-primary"
          : "bg-light-surface-variant text-light-on-surface-variant");
    if (done) {
      b.innerHTML = '<span class="material-symbols-outlined text-[18px]" aria-hidden="true">check</span>';
    } else {
      b.textContent = String(n);
    }
    $("step" + n).classList.toggle("border-light-primary", current);
    $("step" + n).classList.toggle("border-light-outline-variant", !current);
  }

  function render(next, data) {
    state = next;
    const activated = next === "activated";
    const isPending = next === "pending";
    show("activated-panel", activated);
    show("steps", !activated);
    show("intro-text", !activated);
    if (activated) {
      $("act-org").textContent = data.organisation || "";
      $("act-key").textContent = data.licence_key_masked || "";
      return;
    }
    pending = isPending ? data : null;
    show("step1-form", !isPending);
    show("step1-summary", isPending);
    show("step2-empty", !isPending);
    show("step2-done", isPending);
    if (isPending) {
      $("sum-org").textContent = data.org;
      $("sum-key").textContent = mask(data.key);
      const when = formatDate(data.savedAt);
      $("saved-date").textContent = when ? " on " + when : "";
      $("saved-path").textContent = data.path || "";
      show("saved-path-row", !!data.path);
      show("saved-file-note", !!data.path);
      loadRequestCode(data);
    }
    setBadge(1, !isPending, isPending);
    setBadge(2, false, isPending);
    setBadge(3, isPending, false);
  }

  function clearErrors() {
    ["org-error", "key-error", "step2-error"].forEach((id) => show(id, false));
    $("org-error").textContent = "Please enter your organisation name.";
    $("key-error").textContent = "Please enter your licence key.";
  }

  // The request as text, for the Request code box.
  async function loadRequestCode(p) {
    const box = $("request-code");
    box.value = "";
    try { box.value = await cv.invoke("create_activation_request_code", { licenceKey: p.key, organisation: p.org }); }
    catch (_) { box.value = ""; }
  }

  let codeTimer = null;
  window.copyRequestCode = function (btn) {
    const box = $("request-code");
    try { navigator.clipboard.writeText(box.value).catch(() => {}); } catch (_) {}
    box.select();
    const label = btn && btn.querySelector("span:last-child");
    if (!label) return;
    label.textContent = "Copied";
    clearTimeout(codeTimer);
    codeTimer = setTimeout(() => { label.textContent = "Copy"; }, 2000);
  };

  // Check the two fields; on success show the request code (nothing is saved to disk).
  window.showRequestCode = async function () {
    clearErrors();
    const org = $("org-name").value.trim();
    const key = $("licence-key").value.trim();
    if (!org) { show("org-error", true); $("org-name").focus(); }
    if (!key) { show("key-error", true); if (org) $("licence-key").focus(); }
    if (!org || !key) return;
    try {
      await cv.invoke("create_activation_request_code", { licenceKey: key, organisation: org });
    } catch (e) {
      if (e.code === "invalid_licence_key") {
        $("key-error").textContent = "This licence key is not valid. Check it and try again.";
        show("key-error", true);
      } else if (e.code === "invalid_input") {
        $("org-error").textContent = e.message || "Please check the organisation name.";
        show("org-error", true);
      } else {
        $("step2-error-text").textContent = e.message || "Something went wrong. Please try again.";
        show("step2-error", true);
      }
      return;
    }
    const p = { org, key, path: null, savedAt: new Date().toISOString() };
    writePending(p);
    render("pending", p);
  };

  function setSaving(busy) {
    ["save-request", "save-again", "show-code"].forEach((id) => {
      const b = $(id);
      b.disabled = busy;
      b.classList.toggle("opacity-60", busy);
    });
  }

  window.startOver = function () {
    const old = pending;
    clearErrors();
    clearPending();
    render("empty");
    if (old) { $("org-name").value = old.org; $("licence-key").value = old.key; }
  };

  window.saveRequestFile = async function () {
    const wasPending = state === "pending";
    clearErrors();
    let org, key;
    if (wasPending) { org = pending.org; key = pending.key; }
    else {
      org = $("org-name").value.trim();
      key = $("licence-key").value.trim();
      if (!org) { show("org-error", true); $("org-name").focus(); }
      if (!key) { show("key-error", true); if (org) $("licence-key").focus(); }
      if (!org || !key) return;
    }
    setSaving(true);
    try {
      const path = await cv.invoke("export_activation_request", { licenceKey: key, organisation: org });
      if (!path) return; // Save dialog cancelled
      const p = { org, key, path, savedAt: new Date().toISOString() };
      writePending(p);
      render("pending", p);
    } catch (e) {
      if (e.code === "invalid_licence_key" || e.code === "invalid_input") {
        if (wasPending) window.startOver();
        if (e.code === "invalid_licence_key") {
          $("key-error").textContent = "This licence key is not valid. Check it and try again.";
          show("key-error", true);
        } else {
          $("org-error").textContent = e.message || "Please check the organisation name.";
          show("org-error", true);
        }
      } else {
        $("step2-error-text").textContent = e.code === "export_failed"
          ? "The request file could not be saved. Try saving it to another folder, such as Documents."
          : (e.message || "Something went wrong. Please try again.");
        show("step2-error", true);
      }
    } finally {
      setSaving(false);
    }
  };

  let copyTimer = null;
  window.copySupportEmail = function (btn) {
    try { navigator.clipboard.writeText(EMAIL).catch(() => {}); } catch (_) {}
    const label = btn && btn.querySelector("span:last-child");
    if (!label) return;
    label.textContent = "Copied";
    clearTimeout(copyTimer);
    copyTimer = setTimeout(() => { label.textContent = "Copy"; }, 2000);
  };

  function showImportError(e, fromText) {
    let title = "", text = "";
    if (e === "empty") text = "Paste the activation code, or choose the response file.";
    else if (e.code === "invalid_activation_response") {
      if (fromText && /^\s*scr1/i.test(fromText)) {
        title = "This is your request code";
        text = "Send it to " + EMAIL + ". Paste the activation code they send back here (it starts with SCA1-).";
      } else if (fromText) {
        title = "This activation code is not valid";
        text = "Check that you copied all of it.";
      } else {
        title = "This reply could not be read";
        text = "Choose the file the SoleCopy team sent, or paste the activation code, then try again.";
      }
    } else if (e.code === "wrong_computer") {
      title = "This reply is for a different computer";
      text = "Activate on the computer that saved the request file, or email " + EMAIL + " for help.";
    } else {
      title = "Could not activate";
      text = e.message || "Something went wrong. Please try again.";
    }
    $("step3-error-title").textContent = title;
    show("step3-error-title", !!title);
    $("step3-error-text").textContent = text;
    show("step3-error", true);
  }

  function success(info) {
    window.showModal(
      `<div class="flex flex-col gap-gutter-md">
        <div class="flex items-start gap-gutter-md">
          <div class="w-10 h-10 rounded-full bg-light-secondary-container text-light-secondary flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[24px]">check_circle</span></div>
          <div class="flex flex-col gap-1">
            <h2 class="font-headline text-title-md text-light-on-surface">Licence Activated Successfully</h2>
            <p class="font-body text-body-md text-light-on-surface-variant">SoleCopy is now activated for your organisation.</p>
          </div>
        </div>
        <div class="rounded border border-light-outline-variant bg-light-surface-container-low divide-y divide-light-outline-variant">
          <div class="px-3.5 py-2.5 flex items-center justify-between gap-2"><span class="font-body text-body-sm text-light-on-surface-variant">Organisation Name</span><span class="font-label text-label-sm text-light-on-surface">${esc(info.organisation || "")}</span></div>
          <div class="px-3.5 py-2.5 flex items-center justify-between gap-2"><span class="font-body text-body-sm text-light-on-surface-variant">Licence Type</span><span class="font-label text-label-sm text-light-on-surface">Lifetime</span></div>
        </div>
      </div>`,
      `<a href="licence_management.html" class="h-10 inline-flex items-center px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Continue to SoleCopy</a>`
    );
  }

  function setImporting(busy) {
    ["choose-response-file", "activate-btn"].forEach((id) => {
      const b = $(id);
      b.disabled = busy;
      b.classList.toggle("opacity-60", busy);
    });
  }

  async function importResponse(text) {
    setImporting(true);
    try {
      const info = await cv.invoke("import_activation_response", { text });
      if (!info) return; // file picker cancelled
      clearPending();
      render("activated", info);
      success(info);
    } catch (e) {
      showImportError(e, text || "");
    } finally {
      setImporting(false);
    }
  }

  window.chooseResponseFile = function () {
    show("step3-error", false);
    importResponse(null);
  };

  window.activateFromText = function () {
    show("step3-error", false);
    const text = $("response-text").value.trim();
    if (!text) { showImportError("empty"); return; }
    importResponse(text);
  };

  // Esc closes the activation pop-up, same as its close (X) button.
  document.addEventListener("keydown", (e) => {
    const m = $("activation-modal-backdrop");
    if (e.key === "Escape" && m && !m.classList.contains("hidden")) window.closeModal();
  });

  // ---- on load: render from storage first, then switch to "activated" if licensed ----
  clearErrors();
  show("step3-error", false);
  const p = readPending();
  render(p ? "pending" : "empty", p);
  cv.invoke("get_licence_info")
    .then((info) => {
      if (info && info.status === "licensed") { clearPending(); render("activated", info); }
    })
    .catch(() => {});
})();
