// Settings pages: load and persist real settings, real folder picker, logs folder.
(function () {
  if (!cv.inTauri) return;
  const esc = cv.escapeHtml;
  let loaded = null; // last settings known to be stored

  // Drop the page's demo excluded folders until real settings load.
  customExcludedFolders = [];
  renderCustomFolders();

  // One master setting drives the three skip switches. Protection is off only when the user
  // preference is off AND the machine flag (set once through an administrator prompt) is set.
  const SKIP_SWITCHES = ["toggle-system", "toggle-apps", "toggle-recycle"];
  const syncSkipSwitches = (state) => SKIP_SWITCHES.forEach((id) => setSwitchState(id, state));
  let protectionBusy = false;

  // Warning shown above the switches while protection is effectively off.
  const warning = document.createElement("div");
  warning.id = "protection-off-warning";
  warning.setAttribute("role", "alert");
  warning.className = "hidden flex items-start gap-gutter-sm p-gutter-md rounded-md border border-red-200 bg-red-50 text-red-700";
  warning.innerHTML = '<span class="material-symbols-outlined text-[20px] shrink-0" aria-hidden="true">warning</span>' +
    '<span class="font-body text-body-sm">Built-in protection is off. System and program folders will be included in scans.</span>';
  const switchBox = document.getElementById("toggle-system").closest(".border");
  if (switchBox) switchBox.parentNode.insertBefore(warning, switchBox);

  function showProtection(state) {
    syncSkipSwitches(!!state.effective_on);
    warning.classList.toggle("hidden", !!state.effective_on);
    if (loaded) loaded.built_in_protections_enabled = !!state.user_pref_on;
  }

  async function turnProtectionOn() {
    syncSkipSwitches(true);
    warning.classList.add("hidden");
    try {
      showProtection(await cv.invoke("set_protection_on"));
      showToast("Built-in protection is on");
    } catch (e) {
      syncSkipSwitches(false);
      warning.classList.remove("hidden");
      showToast(String(e));
    }
  }

  const origProtectedToggle = window.handleProtectedToggle;
  window.handleProtectedToggle = function (id, label) {
    if (protectionBusy) return;
    if (document.getElementById(id).getAttribute("aria-checked") === "true") {
      origProtectedToggle(id, label); // opens the administrator confirmation dialog
    } else {
      turnProtectionOn(); // turning on never needs administrator permission
    }
  };
  // The Recycle Bin switch belongs to the same setting, so it follows the same rules.
  const origSimpleToggle = window.toggleSimpleSwitch;
  window.toggleSimpleSwitch = function (id) {
    if (id === "toggle-recycle") return window.handleProtectedToggle(id, "Recycle Bin");
    origSimpleToggle(id);
  };
  window.confirmProtectedDisable = async function () {
    if (!pendingProtectedToggleId || protectionBusy) return;
    protectionBusy = true;
    cancelProtectedDisable(); // closes the dialog and clears the pending switch
    showToast("Waiting for Windows to ask for administrator permission...");
    try {
      showProtection(await cv.invoke("set_protection_off"));
      showToast("Built-in protection is off");
    } catch (e) {
      showToast(String(e)); // declined or failed: protection stays on
    } finally {
      protectionBusy = false;
    }
  };

  const isOn = (id) => document.getElementById(id).getAttribute("aria-checked") === "true";
  const selected = (sel, attr) => {
    const el = document.querySelector(sel + '[aria-checked="true"]');
    return el ? el.getAttribute(attr) : null;
  };

  function apply(s) {
    // The master "built-in protections" setting drives all three skip switches.
    setSwitchState("toggle-diagnostics", !!s.diagnostic_logging_enabled);
    selectPerformance(s.performance || "balanced");
    selectTheme(s.appearance || "light");
    customExcludedFolders = (s.custom_excluded_folders || []).slice();
    renderCustomFolders();
  }

  function collect() {
    return Object.assign({}, loaded, {
      built_in_protections_enabled: isOn("toggle-system"),
      performance: selected(".perf-card", "data-perf") || "balanced",
      appearance: selected(".theme-card", "data-theme") || "light",
      diagnostic_logging_enabled: isOn("toggle-diagnostics"),
      custom_excluded_folders: customExcludedFolders.slice(),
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
    const perfChanged = loaded && loaded.performance !== settings.performance;
    loaded = settings;
    refreshProtection();
    showToast(perfChanged ? "Saved. Scan performance applies the next time ClearVault CA starts." : okMessage);
    return true;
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
        <button type="button" onclick="removeExcludedFolder(${index})"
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

  const originalRestore = window.confirmRestoreDefaults;
  window.confirmRestoreDefaults = function () {
    originalRestore();
    persist("All settings restored to recommended defaults");
  };

  // The page's Open Logs Folder button calls showToast('Opened logs folder...'); make it real.
  // Wrap showToast so the demo-only messages are replaced by real behaviour.
  const originalToast = window.showToast;
  window.showToast = function (msg) {
    if (msg === "Opened logs folder in Windows Explorer") {
      cv.invoke("open_logs_folder").then(() => originalToast(msg)).catch((e) => originalToast(String(e)));
    } else if (msg === "Diagnostic logs exported to ZIP for support") {
      originalToast("Diagnostic log export is not available in this preview.");
    } else {
      originalToast(msg);
    }
  };

  function refreshProtection() {
    cv.invoke("get_protection_state").then(showProtection).catch((e) => showToast(`Could not check built-in protection: ${e}`));
  }

  Promise.all([cv.invoke("get_settings"), cv.invoke("get_protection_state")]).then(([s, state]) => {
    loaded = s;
    apply(s);
    showProtection(state);
  }).catch((e) => showToast(`Could not load settings: ${e}`));
})();
