// Select Locations: real drives, real folder picker, real scan start.
(function () {
  if (!cv.inTauri) return;
  const esc = cv.escapeHtml;
  const STYLE = {
    internal: { icon: "hard_drive", box: "bg-light-surface-variant text-light-primary", badge: "Internal" },
    removable: { icon: "usb", box: "bg-light-secondary-container text-light-on-secondary-container", badge: "External" },
    network: { icon: "dns", box: "bg-network-container text-on-network-container", badge: "Network" },
  };

  function driveCard(d) {
    const s = STYLE[d.kind] || STYLE.internal;
    const letter = String(d.root).replace(/[\\/]+$/, "");
    const icon = letter.toUpperCase() === "C:" ? "computer" : s.icon;
    const name = `${d.label || "Local Disk"} (${letter})`;
    const used = d.total_bytes ? `${cv.formatBytes(d.total_bytes - d.free_bytes)} used of ${cv.formatBytes(d.total_bytes)}` : "";
    const off = d.selectable === false || d.available === false;
    const on = d.preselected && !off;
    const look = off
      ? "border border-light-outline-variant opacity-60 cursor-not-allowed"
      : `${on ? "border-2 border-light-primary" : "border border-light-outline-variant hover:border-light-outline"} cursor-pointer`;
    const badge = off ? "Not available" : s.badge;
    return `
      <label class="drive-card h-full min-h-[124px] flex items-center gap-gutter-lg p-gutter-lg rounded-md bg-light-surface ${look} transition-colors duration-state-change"${off ? ' aria-disabled="true"' : ""}>
        <input type="checkbox" ${on ? "checked" : ""} ${off ? "disabled" : ""} data-drive="${esc(letter.toUpperCase())}" data-root="${esc(d.root)}" class="drive-checkbox w-5 h-5 rounded text-light-primary focus:ring-light-primary shrink-0">
        <div class="w-12 h-12 rounded ${s.box} flex items-center justify-center shrink-0">
          <span class="material-symbols-outlined text-[26px]" aria-hidden="true">${icon}</span>
        </div>
        <div class="flex flex-col gap-1.5 flex-1 min-w-0">
          <div class="flex items-center justify-between gap-gutter-sm">
            <span class="font-title text-title-md text-light-on-surface truncate">${esc(name)}</span>
            <span class="px-2.5 py-1 rounded ${s.box} font-label text-label-sm whitespace-nowrap">${badge}</span>
          </div>
          <span class="font-body text-body-md text-light-on-surface-variant tabular-nums">${used}</span>
        </div>
      </label>`;
  }

  // Select All / Clear skip drives that cannot be selected (no media, disconnected).
  window.selectAllDrives = function (checked) {
    document.querySelectorAll(".drive-checkbox:not(:disabled)").forEach((cb) => {
      cb.checked = checked;
      updateDriveCardStyle(cb);
    });
    updateSummary();
  };

  async function loadDrives() {
    const grid = document.querySelector('section[aria-label="Drive selection"] .grid');
    grid.innerHTML = '<p class="font-body text-body-md text-light-on-surface-variant">Loading drives…</p>';
    try {
      const drives = await cv.invoke("list_drives");
      grid.innerHTML = drives.map(driveCard).join("") ||
        '<p class="font-body text-body-md text-light-on-surface-variant">No drives found. Add folders below.</p>';
      grid.querySelectorAll(".drive-checkbox").forEach((cb) =>
        cb.addEventListener("change", () => { updateDriveCardStyle(cb); updateSummary(); }));
    } catch (e) {
      grid.innerHTML = `<p class="font-body text-body-md text-light-error">Could not list drives: ${esc(e)}</p>`;
    }
    updateSummary();
  }

  function addFolderRow(path) {
    const list = document.getElementById("custom-folders-list");
    if ([...list.querySelectorAll(".custom-folder-item")].some((i) => i.dataset.path.toLowerCase() === path.toLowerCase())) return;
    const name = path.split("\\").filter(Boolean).pop() || path;
    const row = document.createElement("div");
    row.className = "custom-folder-item min-h-14 flex items-center justify-between gap-gutter-md px-gutter-md py-3 rounded bg-light-surface border border-light-outline-variant";
    row.dataset.name = name;
    row.dataset.path = path;
    row.innerHTML = `
      <div class="flex items-center gap-gutter-sm flex-1 min-w-0">
        <span class="material-symbols-outlined text-[22px] text-light-primary shrink-0" aria-hidden="true">folder</span>
        <div class="flex flex-col min-w-0 flex-1">
          <span class="font-label text-label-lg text-light-on-surface truncate">${esc(name)}</span>
          <span class="font-mono text-mono-sm text-light-on-surface-variant truncate" title="${esc(path)}">${esc(path)}</span>
          <span class="loc-msg hidden font-body text-body-sm text-light-error" role="status"></span>
        </div>
      </div>
      <div class="flex items-center gap-gutter-sm shrink-0">
        <span class="loc-badge hidden px-2.5 py-0.5 rounded font-label text-label-sm whitespace-nowrap"></span>
        <span class="overlap-badge hidden px-2.5 py-0.5 rounded bg-light-surface-variant text-light-primary font-label text-label-sm whitespace-nowrap">Covered by drive</span>
        <button type="button" data-on-click="removeCustomFolder(this)" aria-label="Remove ${esc(name)}" class="w-8 h-8 rounded-sm flex items-center justify-center text-light-on-surface hover:bg-light-error-container hover:text-light-error transition-colors duration-state-change">
          <span class="material-symbols-outlined text-[18px]" aria-hidden="true">close</span>
        </button>
      </div>`;
    list.appendChild(row);
  }

  // ---- Location checks (check_locations) ----------------------------------------------------

  const BAD = ["missing", "unreadable", "invalid", "unavailable"];
  const SKIPPED = ["protected", "cloud"]; // shown with a notice, never blocking on their own
  const BADGE = {
    base: "loc-badge px-2.5 py-0.5 rounded font-label text-label-sm whitespace-nowrap",
    error: "bg-light-error-container text-light-on-error-container",
    info: "bg-light-surface-variant text-light-primary",
    warn: "bg-amber-50 border border-amber-200 text-amber-700",
  };
  const BAD_LABEL = { missing: "Not found", unreadable: "Can't be opened", invalid: "Not valid", unavailable: "Not available" };
  const SKIP_INFO = {
    protected: { label: "Protected", note: "Will be skipped (protected location)" },
    cloud: { label: "Cloud folder", note: "Will be skipped (cloud folder)" },
  };
  const CLOUD_HINT = "To include it, turn off 'Skip OneDrive and other cloud folders' in Settings.";
  const customRows = () => [...document.querySelectorAll(".custom-folder-item")];
  let checkSeq = 0;

  function applyCheck(row, c) {
    const badge = row.querySelector(".loc-badge");
    const msg = row.querySelector(".loc-msg");
    row.dataset.status = c ? c.status : "";
    let text = "", tone = "", note = "";
    if (c && BAD.includes(c.status)) { text = BAD_LABEL[c.status]; tone = "error"; note = c.message; }
    else if (c && c.status === "nested_in") { text = `Inside ${c.nested_in || "another location"}`; tone = "info"; }
    else if (c && SKIPPED.includes(c.status)) { text = SKIP_INFO[c.status].label; tone = "warn"; note = c.message || SKIP_INFO[c.status].note; if (c.status === "cloud") note += ". " + CLOUD_HINT; }
    else if (c && c.status !== "ok") { text = "Notice"; tone = "warn"; note = c.message; } // unknown future status: shown, not blocking
    badge.textContent = text;
    badge.className = `${BADGE.base} ${BADGE[tone] || ""} ${text ? "" : "hidden"}`;
    msg.textContent = note || "";
    msg.classList.toggle("hidden", !note);
    msg.classList.toggle("text-light-error", !!c && BAD.includes(c.status));
    msg.classList.toggle("text-light-on-surface-variant", !c || !BAD.includes(c.status));
  }

  // Checks every added folder together (nesting depends on the others). Resolves null when the
  // check failed or a newer check replaced this one; start_scan validates again in any case.
  async function checkAll() {
    const mine = ++checkSeq;
    const rows = customRows();
    if (!rows.length) return [];
    let results = [];
    try {
      for (let i = 0; i < rows.length; i += 64) {
        results = results.concat(await cv.invoke("check_locations", { paths: rows.slice(i, i + 64).map((r) => r.dataset.path) }));
      }
    } catch (e) {
      // Not blocking: start_scan validates again. Just tell the user why no badges appeared.
      if (mine === checkSeq) setError((e && e.message) || String(e));
      return null;
    }
    if (mine !== checkSeq) return null;
    const byPath = new Map(results.map((c) => [String(c.path).toLowerCase(), c]));
    rows.forEach((r, i) => applyCheck(r, results.length === rows.length ? results[i] : byPath.get(r.dataset.path.toLowerCase())));
    return results;
  }

  window.browseAndAddFolder = async function () {
    let paths = [];
    try {
      paths = await cv.invoke("pick_folders");
    } catch (e) {
      setError(String(e));
      return;
    }
    paths.forEach(addFolderRow);
    setError("");
    updateSummary();
    checkAll();
  };

  const originalRemove = window.removeCustomFolder;
  window.removeCustomFolder = function (btn) {
    originalRemove(btn);
    setError("");
    checkAll();
  };

  // Persistent, visible error line above the Start Scan button.
  const startBtn = document.getElementById("start-scan-btn");
  const errEl = document.createElement("p");
  errEl.id = "start-scan-error";
  errEl.setAttribute("role", "alert");
  errEl.className = "hidden w-full basis-full order-first font-body text-body-md text-light-error text-right";
  startBtn.parentElement.appendChild(errEl);
  const setError = (msg) => { errEl.textContent = msg || ""; errEl.classList.toggle("hidden", !msg); };
  const label = startBtn.querySelector(".font-label");
  const labelText = label.textContent;
  let starting = false;

  startBtn.addEventListener("click", async (e) => {
    e.preventDefault();
    if (starting) return;
    const drives = [...document.querySelectorAll(".drive-checkbox:checked")];
    const letters = drives.map((cb) => cb.dataset.drive);
    const roots = drives.map((cb) => cb.dataset.root);
    const folderRows = customRows().filter((i) => !letters.includes(i.dataset.path.slice(0, 2).toUpperCase()));
    if (!roots.length && !folderRows.length) return setError("Select at least one drive or folder.");
    starting = true;
    setError("");
    label.textContent = "Checking locations…";
    startBtn.classList.add("opacity-50", "pointer-events-none");
    startBtn.setAttribute("aria-disabled", "true");
    const reset = () => {
      starting = false;
      label.textContent = labelText;
      startBtn.classList.remove("opacity-50", "pointer-events-none");
      startBtn.removeAttribute("aria-disabled");
    };
    // Re-check right before starting: a folder may have disappeared since it was added.
    // If the check itself fails, its message is shown and start_scan validates anyway.
    await checkAll();
    const bad = folderRows.filter((r) => BAD.includes(r.dataset.status));
    if (bad.length) {
      reset();
      setError(bad.length === 1
        ? "One of your folders cannot be scanned. Remove it or choose another folder."
        : `${bad.length} of your folders cannot be scanned. Remove them or choose other folders.`);
      bad[0].scrollIntoView({ block: "center" });
      return;
    }
    // Nothing left to scan: no drive is selected and every chosen folder will be skipped.
    if (!roots.length && folderRows.length && folderRows.every((r) => SKIPPED.includes(r.dataset.status))) {
      reset();
      setError(folderRows.length === 1
        ? "This folder will be skipped because it is protected or in a cloud folder. Choose another folder."
        : "All of your folders will be skipped because they are protected or in cloud folders. Choose other folders.");
      folderRows[0].scrollIntoView({ block: "center" });
      return;
    }
    folderRows.forEach((r) => roots.push(r.dataset.path));
    label.textContent = "Starting…";
    await begin(roots, false, reset);
  });

  // Starts the scan. If the previous scan's deletion log cannot be saved, asks once what to do:
  // save it in another folder, or start without saving it (the log is then lost).
  async function begin(roots, discardLog, reset) {
    try {
      await cv.invoke("start_scan", discardLog ? { roots, discardLog: true } : { roots });
      location.href = "scan_progress.html";
    } catch (err) {
      // The trial is used up (or the licence is not valid): the exhausted page explains and offers Activate.
      if (err && (err.code === "trial_exhausted" || err.code === "licence_invalid")) {
        location.href = "trial_exhausted.html";
        return;
      }
      if (err && err.code === "deletion_log_unsaved") return askLogFolder(roots, err.message, reset);
      reset();
      // no_locations, folder_not_accessible, scan_running, previous_scan_stopping: the message is already friendly.
      setError((err && err.message) || String(err));
    }
  }

  async function askLogFolder(roots, message, reset) {
    for (;;) {
      const choice = await cv.dialog({
        title: "Deletion log not saved",
        message,
        icon: "warning",
        buttons: [
          { value: null, label: "Cancel" },
          { value: "discard", label: "Start scan without saving" },
          { value: "choose", label: "Choose folder", primary: true },
        ],
        focus: "choose",
      });
      if (choice === "discard") return begin(roots, true, reset);
      if (choice !== "choose") return reset(); // Cancel or Escape: no scan
      let folder = "";
      try {
        folder = ((await cv.invoke("pick_folders", { title: "Choose a folder for the deletion log" })) || [])[0] || "";
        if (!folder) continue; // nothing picked: ask again
        await cv.invoke("save_scan_report_to", { folder });
        await cv.offerReportFolder(folder);
      } catch (e) {
        reset();
        return setError((e && e.message) || String(e));
      }
      return begin(roots, false, reset);
    }
  }

  // Amber notice at the top of the page when built-in protection is effectively off.
  async function showProtectionBanner() {
    let state;
    try { state = await cv.invoke("get_protection_state"); } catch (e) { return; }
    if (!state || (state.system && state.apps && state.recycle)) return;
    const main = document.querySelector("main");
    if (!main || document.getElementById("protection-off-banner")) return;
    const banner = document.createElement("div");
    banner.id = "protection-off-banner";
    banner.setAttribute("role", "status");
    banner.className = "mb-gutter-md px-gutter-md py-3 rounded bg-amber-50 border border-amber-200 text-amber-700 font-body text-body-md";
    banner.textContent = "Some built-in protection is off. Those folders will be included in this scan.";
    main.insertBefore(banner, main.firstChild);
  }

  // Start with no demo folders.
  document.getElementById("custom-folders-list").innerHTML = "";
  showProtectionBanner();
  loadDrives();
})();
