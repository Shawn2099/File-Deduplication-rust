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
    const on = d.preselected;
    return `
      <label class="drive-card h-full min-h-[124px] flex items-center gap-gutter-lg p-gutter-lg rounded-md bg-light-surface ${on ? "border-2 border-light-primary" : "border border-light-outline-variant hover:border-light-outline"} cursor-pointer transition-colors duration-state-change">
        <input type="checkbox" ${on ? "checked" : ""} data-drive="${esc(letter.toUpperCase())}" data-root="${esc(d.root)}" class="drive-checkbox w-5 h-5 rounded text-light-primary focus:ring-light-primary shrink-0">
        <div class="w-12 h-12 rounded ${s.box} flex items-center justify-center shrink-0">
          <span class="material-symbols-outlined text-[26px]" aria-hidden="true">${icon}</span>
        </div>
        <div class="flex flex-col gap-1.5 flex-1 min-w-0">
          <div class="flex items-center justify-between gap-gutter-sm">
            <span class="font-title text-title-md text-light-on-surface truncate">${esc(name)}</span>
            <span class="px-2.5 py-1 rounded ${s.box} font-label text-label-sm whitespace-nowrap">${s.badge}</span>
          </div>
          <span class="font-body text-body-md text-light-on-surface-variant tabular-nums">${used}</span>
        </div>
      </label>`;
  }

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
        </div>
      </div>
      <div class="flex items-center gap-gutter-sm shrink-0">
        <span class="overlap-badge hidden px-2.5 py-0.5 rounded bg-light-surface-variant text-light-primary font-label text-label-sm whitespace-nowrap">Covered by drive</span>
        <button type="button" onclick="removeCustomFolder(this)" aria-label="Remove ${esc(name)}" class="w-8 h-8 rounded-sm flex items-center justify-center text-light-on-surface hover:bg-light-error-container hover:text-light-error transition-colors duration-state-change">
          <span class="material-symbols-outlined text-[18px]" aria-hidden="true">close</span>
        </button>
      </div>`;
    list.appendChild(row);
  }

  window.browseAndAddFolder = async function () {
    const paths = await cv.invoke("pick_folders");
    paths.forEach(addFolderRow);
    updateSummary();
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
    document.querySelectorAll(".custom-folder-item").forEach((i) => {
      if (!letters.includes(i.dataset.path.slice(0, 2).toUpperCase())) roots.push(i.dataset.path);
    });
    if (!roots.length) return;
    starting = true;
    setError("");
    label.textContent = "Starting…";
    startBtn.classList.add("opacity-50", "pointer-events-none");
    startBtn.setAttribute("aria-disabled", "true");
    try {
      await cv.invoke("start_scan", { roots });
      location.href = "scan_progress.html";
    } catch (err) {
      starting = false;
      label.textContent = labelText;
      startBtn.classList.remove("opacity-50", "pointer-events-none");
      startBtn.removeAttribute("aria-disabled");
      setError(String(err));
    }
  });

  // Start with no demo folders.
  document.getElementById("custom-folders-list").innerHTML = "";
  loadDrives();
})();
