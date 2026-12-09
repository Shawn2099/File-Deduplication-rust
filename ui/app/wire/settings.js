// Settings pages: load and persist real settings, real folder picker, logs folder.
(function () {
  if (!cv.inTauri) return;
  const esc = cv.escapeHtml;
  let activePerf = null; // scan performance this process started with (changes only after a restart)
  let loaded = null; // last settings known to be stored
  let snapshot = null; // page state (see stateKey) when last loaded or saved; null until settings load

  // Drop the page's demo excluded folders until real settings load.
  customExcludedFolders = [];
  renderCustomFolders();

  // Three independent protection switches. A switch is effectively off only when its own
  // preference is off AND an administrator allowed it on this PC (machine flag, set once through
  // a UAC prompt). The fourth, cloud folders, is a plain preference: no flag, no prompt.
  const SWITCHES = { "toggle-system": "system", "toggle-apps": "apps", "toggle-recycle": "recycle", "toggle-cloud": "cloud" };
  const PROTECTIONS = ["system", "apps", "recycle"]; // only these raise the red warning
  const LABELS = { "toggle-system": "Windows System Folders", "toggle-apps": "Installed Application Folders", "toggle-recycle": "Recycle Bin" };
  let protectionBusy = false;
  let flagSet = false; // an administrator already allowed protections to be turned off

  // Warning shown above the switches while any protection is effectively off.
  const warning = document.createElement("div");
  warning.id = "protection-off-warning";
  warning.setAttribute("role", "alert");
  warning.className = "hidden flex items-start gap-gutter-sm p-gutter-md rounded-md border border-red-200 bg-red-50 text-red-700";
  warning.innerHTML = '<span class="material-symbols-outlined text-[20px] shrink-0" aria-hidden="true">warning</span>' +
    '<span class="font-body text-body-sm">Some built-in protection is off. Those folders will be included in scans.</span>';
  const switchBox = document.getElementById("toggle-system").closest(".border");
  if (switchBox) switchBox.parentNode.insertBefore(warning, switchBox);

  function showProtection(state) {
    flagSet = !!state.machine_flag_off;
    Object.keys(SWITCHES).forEach((id) => setSwitchState(id, !!state[SWITCHES[id]]));
    warning.classList.toggle("hidden", PROTECTIONS.every((k) => state[k]));
  }

  async function setSwitch(id, on) {
    if (protectionBusy) return;
    protectionBusy = true;
    if (!on && !flagSet && id !== "toggle-cloud") showToast("Waiting for Windows to ask for administrator permission...");
    try {
      showProtection(await cv.invoke("set_protection_switch", { switch: SWITCHES[id], on }));
      showToast(id === "toggle-cloud"
        ? `Cloud folders will ${on ? "be skipped" : "be included"} in scans`
        : `${LABELS[id]} protection is ${on ? "on" : "off"}`);
    } catch (e) {
      showToast(String(e)); // declined or failed: the switch keeps its state
    } finally {
      protectionBusy = false;
    }
  }

  const origProtectedToggle = window.handleProtectedToggle;
  function switchClicked(id) {
    if (protectionBusy) return;
    if (!isOn(id)) return setSwitch(id, true); // turning on never needs administrator permission
    if (id === "toggle-cloud" || flagSet) return setSwitch(id, false); // cloud, or already allowed on this PC: no dialog, no prompt
    origProtectedToggle(id, LABELS[id]); // opens the administrator confirmation dialog
  }
  window.handleProtectedToggle = (id) => switchClicked(id);
  // Protection switches go through switchClicked; any other switch (Diagnostic Logging) is a
  // plain page toggle saved with Save Changes.
  const origSimpleToggle = window.toggleSimpleSwitch;
  window.toggleSimpleSwitch = (id) => {
    if (SWITCHES[id]) switchClicked(id);
    else origSimpleToggle(id);
  };
  window.confirmProtectedDisable = function () {
    if (!pendingProtectedToggleId || protectionBusy) return;
    const id = pendingProtectedToggleId;
    cancelProtectedDisable(); // closes the dialog and clears the pending switch
    setSwitch(id, false);
  };

  const isOn = (id) => document.getElementById(id).getAttribute("aria-checked") === "true";
  const selected = (sel, attr) => {
    const el = document.querySelector(sel + '[aria-checked="true"]');
    return el ? el.getAttribute(attr) : null;
  };

  // Reports folder: null means the default (Documents\SoleCopy Reports). Saved with Save Changes.
  let reportFolder = null;
  let reportCloudOk = false;
  let candidate = null; // a chosen folder inside OneDrive, waiting for Keep
  const folderMsg = document.getElementById("report-folder-msg");
  const folderCloud = document.getElementById("report-folder-cloud");

  async function showReportFolder(path) {
    const el = document.getElementById("report-folder-path");
    if (!el) return;
    if (path) { el.textContent = path; return; }
    try { el.textContent = (await cv.invoke("check_report_folder", {})).path; } catch (_) { el.textContent = "Documents\\SoleCopy Reports"; }
  }

  function folderNote(text) {
    folderMsg.textContent = text || "";
    folderMsg.classList.toggle("hidden", !text);
  }

  window.changeReportFolder = async function () {
    candidate = null;
    folderCloud.classList.add("hidden");
    showReportFolder(reportFolder);
    let found;
    try {
      found = await cv.pickReportFolder();
    } catch (e) {
      return folderNote(String(e));
    }
    if (!found) return;
    if (!found.writable) return folderNote(`SoleCopy is unable to save reports in ${found.path}: ${found.problem_text || "the folder can't be used"}.`);
    folderNote("");
    if (found.in_cloud) {
      candidate = found.path;
      document.getElementById("report-folder-path").textContent = found.path;
      folderCloud.classList.remove("hidden");
      return;
    }
    reportFolder = found.path;
    reportCloudOk = false;
    showReportFolder(reportFolder);
    showToast("Reports folder changed. Click Save Changes to keep this.");
  };

  window.keepCloudReportFolder = function () {
    if (!candidate) return;
    reportFolder = candidate;
    reportCloudOk = true;
    candidate = null;
    folderCloud.classList.add("hidden");
    showToast("Reports folder changed. Click Save Changes to keep this.");
  };

  function apply(s) {
    reportFolder = s.report_folder || null;
    reportCloudOk = !!s.report_folder_cloud_ok;
    showReportFolder(reportFolder);
    setSwitchState("toggle-diagnostics", !!s.diagnostic_logging_enabled);
    setSwitchState("toggle-allow-delete", s.allow_file_deletion !== false);
    selectPerformance(s.performance || "balanced");
    selectTheme(s.appearance || "light");
    customExcludedFolders = (s.custom_excluded_folders || []).slice();
    renderCustomFolders();
  }

  function collect() {
    return Object.assign({}, loaded, {
      skip_system_folders: isOn("toggle-system"),
      skip_app_folders: isOn("toggle-apps"),
      skip_recycle_bin: isOn("toggle-recycle"),
      skip_cloud_folders: isOn("toggle-cloud"),
      performance: selected(".perf-card", "data-perf") || "balanced",
      appearance: selected(".theme-card", "data-theme") || "light",
      diagnostic_logging_enabled: isOn("toggle-diagnostics"),
      allow_file_deletion: isOn("toggle-allow-delete"),
      custom_excluded_folders: customExcludedFolders.slice(),
      report_folder: reportFolder,
      report_folder_cloud_ok: reportCloudOk,
    });
  }

  async function persist(okMessage) {
    const settings = collect();
    try {
      await cv.invoke("save_settings", { settings });
    } catch (e) {
      showToast(String(e));
      return false;
    }
    loaded = settings;
    snapshot = stateKey();
    refreshProtection();
    showToast(okMessage);
    updateRestartNote();
    if (restartPending()) showRestartDialog();
    return true;
  }

  // A changed scan performance only applies after a restart.
  const restartPending = () => !!activePerf && !!loaded && loaded.performance !== activePerf;
  const PERF_NOTE = "Changes to scan performance apply after you restart SoleCopy.";
  function updateRestartNote() {
    const note = document.getElementById("perf-restart-note");
    if (!note) return;
    const pending = restartPending();
    note.textContent = pending ? "Restart SoleCopy to use the new setting." : PERF_NOTE;
    note.classList.toggle("text-light-primary", pending);
    note.classList.toggle("font-semibold", pending);
    note.setAttribute("role", pending ? "status" : "note");
  }

  window.renderCustomFolders = function () {
    const list = document.getElementById("custom-folders-list");
    if (!customExcludedFolders.length) {
      list.innerHTML = `
        <div class="px-gutter-md py-4 font-body text-body-sm text-light-on-surface-variant">
          No custom folders excluded. Click "Add Folder" to skip a specific folder during scans.
        </div>`;
      return;
    }
    list.innerHTML = customExcludedFolders.map((folder, index) => `
      <div class="px-gutter-md py-2.5 flex items-center justify-between gap-gutter-md">
        <div class="flex items-center gap-gutter-sm min-w-0">
          <span class="material-symbols-outlined text-[18px] text-light-on-surface-variant shrink-0" aria-hidden="true">folder</span>
          <span class="font-body text-body-md text-light-on-surface break-all">${esc(folder)}</span>
        </div>
        <button type="button" data-on-click="removeExcludedFolder(${index})"
          class="px-2.5 py-1 rounded text-red-700 hover:bg-red-50 font-label text-label-sm shrink-0 transition-colors duration-state-change">Remove</button>
      </div>`).join("");
  };

  window.addExcludedFolder = async function () {
    let paths;
    try {
      paths = await cv.invoke("pick_folders");
    } catch (e) {
      return showToast(String(e));
    }
    let added = 0;
    (paths || []).forEach((p) => {
      if (!customExcludedFolders.some((f) => f.toLowerCase() === p.toLowerCase())) {
        customExcludedFolders.push(p);
        added++;
      }
    });
    renderCustomFolders();
    if (added) showToast(`Added ${added} folder${added > 1 ? "s" : ""}. Click Save Changes to keep this.`);
  };

  window.removeExcludedFolder = function (index) {
    const removed = customExcludedFolders.splice(index, 1)[0];
    renderCustomFolders();
    if (removed) showToast(`Removed ${removed}. Click Save Changes to keep this.`);
  };

  window.saveSettings = () => persist("Settings saved");

  // The reports folder is created and opened by the backend command open_reports_folder.
  window.openReportsFolder = () => {
    cv.invoke("open_reports_folder", { scan: false }).catch(() => showToast("Could not open the reports folder."));
  };

  const originalRestore = window.confirmRestoreDefaults;
  window.confirmRestoreDefaults = function () {
    originalRestore();
    reportFolder = null;
    reportCloudOk = false;
    candidate = null;
    folderCloud.classList.add("hidden");
    folderNote("");
    persist("All settings restored to recommended defaults").then(() => showReportFolder(null));
  };

  // The page's Open Logs Folder button calls showToast('Opened logs folder...'); make it real.
  // Wrap showToast so the demo-only messages are replaced by real behaviour.
  const originalToast = window.showToast;
  window.showToast = function (msg) {
    if (msg === "Opened logs folder in Windows Explorer") {
      cv.invoke("open_logs_folder").then(() => originalToast(msg)).catch((e) => originalToast(String(e)));
    } else if (msg === "Diagnostic logs exported to ZIP for support") {
      cv.invoke("export_diagnostic_logs").then((saved) => { if (saved) originalToast("Logs saved as a ZIP file."); }).catch((e) => originalToast(String(e)));
    } else {
      originalToast(msg);
    }
  };

  function refreshProtection() {
    cv.invoke("get_protection_state").then(showProtection).catch((e) => showToast(`Could not check built-in protection: ${e}`));
  }

  // ---- Unsaved changes ---------------------------------------------------------------------
  // The protection switches save themselves, so only the Save Changes fields count here.
  function stateKey() {
    return JSON.stringify([
      selected(".perf-card", "data-perf") || "balanced",
      selected(".theme-card", "data-theme") || "light",
      isOn("toggle-diagnostics"),
      isOn("toggle-allow-delete"),
      customExcludedFolders.slice(),
      reportFolder || null,
      reportCloudOk,
    ]);
  }
  const isDirty = () => snapshot !== null && stateKey() !== snapshot;

  const discard = document.createElement("div");
  discard.id = "discard-dialog";
  discard.setAttribute("role", "dialog");
  discard.setAttribute("aria-modal", "true");
  discard.setAttribute("aria-labelledby", "discard-dialog-title");
  discard.className = "hidden fixed inset-0 z-50 bg-light-inverse-surface/40 flex items-center justify-center p-gutter-md";
  discard.innerHTML =
    '<div class="w-full max-w-md bg-light-surface border border-light-outline-variant rounded-md shadow-lg p-gutter-xl flex flex-col gap-gutter-lg">' +
      '<div class="flex items-start gap-gutter-md">' +
        '<div class="w-10 h-10 rounded-full bg-amber-50 border border-amber-200 text-amber-700 flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[22px]" aria-hidden="true">edit_note</span></div>' +
        '<div class="flex flex-col gap-gutter-sm">' +
          '<h2 id="discard-dialog-title" class="font-headline text-headline-md text-light-on-surface">Discard Changes?</h2>' +
          '<p class="font-body text-body-md text-light-on-surface-variant">You have unsaved changes. Do you want to discard them?</p>' +
        '</div>' +
      '</div>' +
      '<div class="flex flex-wrap items-center justify-end gap-gutter-sm pt-gutter-sm border-t border-light-outline-variant">' +
        '<button type="button" id="discard-leave" class="h-11 whitespace-nowrap px-gutter-lg rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-label text-label-lg">Discard Changes</button>' +
        '<button type="button" id="discard-stay" class="h-11 whitespace-nowrap px-gutter-lg rounded bg-light-primary text-light-on-primary hover:opacity-90 font-label text-label-lg">Continue Editing</button>' +
      '</div>' +
    '</div>';
  document.body.appendChild(discard);
  let leaveTo = null;
  const closeDiscard = () => { discard.classList.add("hidden"); leaveTo = null; };
  document.getElementById("discard-stay").addEventListener("click", closeDiscard);
  document.getElementById("discard-leave").addEventListener("click", () => {
    const href = leaveTo;
    snapshot = null; // nothing left to protect
    closeDiscard();
    if (href) window.location.href = href;
  });

  const restart = document.createElement("div");
  restart.id = "restart-dialog";
  restart.setAttribute("role", "dialog");
  restart.setAttribute("aria-modal", "true");
  restart.setAttribute("aria-labelledby", "restart-dialog-title");
  restart.className = "hidden fixed inset-0 z-50 bg-light-inverse-surface/40 flex items-center justify-center p-gutter-md";
  restart.innerHTML =
    '<div class="w-full max-w-md bg-light-surface border border-light-outline-variant rounded-md shadow-lg p-gutter-xl flex flex-col gap-gutter-lg">' +
      '<div class="flex flex-col gap-gutter-sm">' +
        '<h2 id="restart-dialog-title" class="font-headline text-headline-md text-light-on-surface">Restart SoleCopy?</h2>' +
        '<p class="font-body text-body-md text-light-on-surface-variant">The new scan performance setting is used after SoleCopy restarts. Restart now?</p>' +
      '</div>' +
      '<div class="flex flex-wrap items-center justify-end gap-gutter-sm pt-gutter-sm border-t border-light-outline-variant">' +
        '<button type="button" id="restart-later" class="h-11 whitespace-nowrap px-gutter-lg rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-label text-label-lg">Later</button>' +
        '<button type="button" id="restart-now" class="h-11 whitespace-nowrap px-gutter-lg rounded bg-light-primary text-light-on-primary hover:opacity-90 font-label text-label-lg">Restart Now</button>' +
      '</div>' +
    '</div>';
  document.body.appendChild(restart);
  const closeRestart = () => restart.classList.add("hidden");
  function showRestartDialog() {
    restart.classList.remove("hidden");
    document.getElementById("restart-now").focus();
  }
  document.getElementById("restart-later").addEventListener("click", closeRestart);
  document.getElementById("restart-now").addEventListener("click", async () => {
    const btn = document.getElementById("restart-now");
    btn.disabled = true;
    try {
      await cv.invoke("restart_app"); // the app ends here; this only returns on failure
    } catch (e) {
      closeRestart();
      showToast(String(e));
    }
    btn.disabled = false;
  });

  // Links to another page: ask first when there are unsaved changes.
  document.addEventListener("click", (e) => {
    const a = e.target.closest && e.target.closest("a[href]");
    if (!a || e.defaultPrevented || !isDirty()) return;
    const url = new URL(a.href, window.location.href);
    if (url.protocol === "javascript:" || url.pathname === window.location.pathname) return; // same page (e.g. #anchor)
    e.preventDefault();
    leaveTo = url.href;
    discard.classList.remove("hidden");
    document.getElementById("discard-stay").focus();
  }, true);

  // Esc acts as the dialog's Cancel button.
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    const open = (id) => { const d = document.getElementById(id); return !!d && !d.classList.contains("hidden"); };
    if (open("restart-dialog")) closeRestart();
    else if (open("discard-dialog")) closeDiscard();
    else if (open("admin-warning-dialog")) cancelProtectedDisable();
    else if (open("restore-dialog")) closeRestoreDialog();
  });

  Promise.all([cv.invoke("get_settings"), cv.invoke("get_protection_state"), cv.invoke("active_scan_performance").catch(() => null)]).then(([s, state, active]) => {
    activePerf = active;
    loaded = s;
    updateRestartNote();
    apply(s);
    showProtection(state);
    snapshot = stateKey();
  }).catch((e) => showToast(`Could not load settings: ${e}`));
})();
