// Results and Previous Scan Results: real groups, filters, paging, Explorer actions, Excel export.
(function () {
  if (!cv.inTauri) return;
  const esc = cv.escapeHtml;
  const PAGE = 50;
  const isHistory = location.pathname.endsWith("scan_history.html");
  let page = 0;
  let current = []; // filtered + sorted groups

  const ICONS = [
    [["pdf"], "picture_as_pdf", "text-light-error"],
    [["xls", "xlsx", "xlsm", "csv"], "table_view", "text-light-secondary"],
    [["zip", "rar", "7z", "tar", "gz"], "folder_zip", "text-light-primary"],
    [["doc", "docx", "rtf", "txt"], "description", "text-light-primary"],
    [["jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "heic"], "image", "text-light-primary"],
    [["mp4", "mov", "avi", "mkv"], "movie", "text-light-primary"],
  ];
  const iconFor = (ext) => (ICONS.find(([e]) => e.includes(ext)) || [0, "draft", "text-light-on-surface-variant"]).slice(1);
  const locationOf = (p) => (p.startsWith("\\\\") ? p.split("\\").slice(0, 4).join("\\") + "\\" : p.slice(0, 3).toUpperCase());

  function showEmpty(title, text) {
    document.querySelector("main").innerHTML = `
      <div class="h-full flex items-center justify-center">
        <div class="w-full max-w-[560px] bg-light-surface border border-light-outline-variant rounded-md p-gutter-xl flex flex-col items-center text-center gap-gutter-md">
          <div class="w-12 h-12 rounded-full bg-light-surface-variant text-light-primary flex items-center justify-center">
            <span class="material-symbols-outlined text-[26px]" aria-hidden="true">history</span>
          </div>
          <h2 class="font-headline text-headline-md text-light-on-surface">${title}</h2>
          <p class="font-body text-body-md text-light-on-surface-variant">${text}</p>
          <a href="start_scan.html" class="h-10 inline-flex items-center px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Start New Scan</a>
        </div>
      </div>`;
    document.getElementById("create-report-btn").disabled = true;
    document.getElementById("create-report-btn").classList.add("opacity-50");
  }

  function fillSelect(id, label, values, text) {
    const sel = document.getElementById(id);
    sel.innerHTML = `<option value="all">${label}</option>` +
      values.map((v) => `<option value="${esc(v)}">${esc(text(v))}</option>`).join("");
  }

  function load(result) {
    DUPLICATE_GROUPS.length = 0;
    result.groups.forEach((g) => {
      const ext = (g.files[0] && g.files[0].extension || "").toLowerCase();
      const [icon, iconColor] = iconFor(ext);
      DUPLICATE_GROUPS.push({
        id: g.id, filename: g.file_name, ext, icon, iconColor,
        sizeMB: g.file_size_bytes / 1048576,
        sizeBytes: g.file_size_bytes,
        sizeLabel: `${cv.formatBytes(g.file_size_bytes)} per copy`,
        expanded: true,
        paths: g.files.map((f) => String(f.path)),
      });
    });

    // Summary cards.
    const cards = document.querySelectorAll("main section .grid span.font-display");
    cards[0].textContent = result.total_groups.toLocaleString();
    cards[1].textContent = result.extra_copies.toLocaleString();
    cards[2].textContent = cv.formatBytes(result.extra_copies_bytes);

    // Filters built from the data.
    const extCount = {};
    DUPLICATE_GROUPS.forEach((g) => { if (g.ext) extCount[g.ext] = (extCount[g.ext] || 0) + 1; });
    fillSelect("filter-type", "File Type: All", Object.keys(extCount).sort((a, b) => extCount[b] - extCount[a]), (e) => `.${e} (${extCount[e]})`);
    const locs = [...new Set(DUPLICATE_GROUPS.flatMap((g) => g.paths.map(locationOf)))].sort();
    fillSelect("filter-location", "Drive / Location: All", locs, (l) => l);

    // Previous Scan Results: real scan date.
    if (isHistory) {
      const when = new Date(result.completed_at_utc);
      document.querySelectorAll("main span.tabular-nums").forEach((s) => {
        if (/\d{4},/.test(s.textContent)) s.textContent = when.toLocaleString("en-IN", { dateStyle: "medium", timeStyle: "short" });
      });
    }
    renderGroups();
  }

  function filtered() {
    const q = document.getElementById("search-input").value.trim().toLowerCase();
    const type = document.getElementById("filter-type").value;
    const loc = document.getElementById("filter-location").value;
    const size = document.getElementById("filter-size").value;
    const sort = document.getElementById("sort-select").value;
    const out = DUPLICATE_GROUPS.filter((g) => {
      if (type !== "all" && g.ext !== type) return false;
      if (size !== "all" && g.sizeMB < Number(size)) return false;
      if (loc !== "all" && !g.paths.some((p) => locationOf(p) === loc)) return false;
      if (q && !g.filename.toLowerCase().includes(q) && !g.paths.some((p) => p.toLowerCase().includes(q))) return false;
      return true;
    });
    out.sort((a, b) =>
      sort === "size-desc" ? b.sizeBytes - a.sizeBytes || a.filename.localeCompare(b.filename)
      : sort === "copies-desc" ? b.paths.length - a.paths.length || a.filename.localeCompare(b.filename)
      : a.filename.localeCompare(b.filename, undefined, { sensitivity: "base" }));
    return out;
  }

  function groupHtml(group, gi) {
    const rows = group.expanded ? `
      <div class="divide-y divide-light-outline-variant border-t border-light-outline-variant bg-light-surface">
        ${group.paths.map((p, pi) => {
          const sel = selectedPathKey === `${group.id}-${pi}`;
          return `
          <div role="button" tabindex="0" title="Double-click to show this file in Windows Explorer" data-g="${gi}" data-p="${pi}"
            class="path-row group pl-12 pr-gutter-lg py-3 flex items-start gap-gutter-sm cursor-pointer select-text transition-colors duration-state-change ${sel ? "bg-light-surface-variant border-l-4 border-l-light-primary" : "hover:bg-light-surface-container-low"}">
            <span class="material-symbols-outlined text-[18px] text-light-primary mt-0.5 shrink-0" aria-hidden="true">folder</span>
            <span class="font-body text-body-md text-light-primary group-hover:underline leading-relaxed [overflow-wrap:anywhere] min-w-0 flex-1">${esc(p).replace(/\\/g, "\\<wbr>")}</span>
          </div>`;
        }).join("")}
      </div>` : "";
    return `
      <div>
        <button type="button" onclick="toggleGroup('${group.id}')" aria-expanded="${group.expanded}"
          class="w-full px-gutter-lg py-3.5 bg-light-surface-container hover:bg-light-surface-variant flex flex-wrap items-center justify-between gap-gutter-md text-left transition-colors duration-state-change">
          <div class="flex items-center gap-gutter-sm min-w-0">
            <span class="material-symbols-outlined text-[20px] text-light-on-surface-variant shrink-0" aria-hidden="true">${group.expanded ? "expand_more" : "chevron_right"}</span>
            <span class="material-symbols-outlined text-[22px] ${group.iconColor} shrink-0" aria-hidden="true">${group.icon}</span>
            <span class="font-title text-title-md text-light-on-surface break-all">${esc(group.filename)}</span>
          </div>
          <div class="flex items-center gap-gutter-md shrink-0">
            <span class="inline-flex items-center px-3 py-1 rounded-full bg-light-surface-variant text-light-primary font-label text-label-sm tabular-nums whitespace-nowrap">${group.paths.length} copies found</span>
            <span class="font-body text-body-md text-light-on-surface-variant tabular-nums whitespace-nowrap">${group.sizeLabel}</span>
          </div>
        </button>
        ${rows}
      </div>`;
  }

  // Replaces the mockup's renderGroups (onchange/oninput handlers call it by name).
  window.renderGroups = function () {
    current = filtered();
    const pages = Math.max(1, Math.ceil(current.length / PAGE));
    page = Math.min(page, pages - 1);
    const start = page * PAGE;
    const shown = current.slice(start, start + PAGE);
    const total = DUPLICATE_GROUPS.length;
    const container = document.getElementById("groups-container");
    const unfiltered = current.length === total;

    document.getElementById("results-range").textContent = current.length === 0
      ? `Showing 0 of ${total.toLocaleString()} groups`
      : `Showing ${start + 1}–${start + shown.length} of ${current.length.toLocaleString()} ${unfiltered ? "" : "matching "}groups`;
    document.getElementById("pagination-info").textContent = `Page ${page + 1} of ${pages} (${current.length.toLocaleString()} ${unfiltered ? "total" : "matching"} groups)`;
    const [prev, next] = document.querySelectorAll('section[aria-label="Results pagination"] button');
    prev.disabled = page === 0;
    next.disabled = page >= pages - 1;
    prev.classList.toggle("opacity-50", prev.disabled);
    next.classList.toggle("opacity-50", next.disabled);

    if (!shown.length) {
      container.innerHTML = `
        <div class="p-gutter-xl text-center flex flex-col items-center gap-gutter-sm">
          <span class="material-symbols-outlined text-[32px] text-light-outline" aria-hidden="true">search_off</span>
          <p class="font-title text-title-md text-light-on-surface">No matching duplicate groups</p>
          <p class="font-body text-body-md text-light-on-surface-variant">Try clearing your search or adjusting the filters above.</p>
        </div>`;
      return;
    }
    container.innerHTML = shown.map((g, i) => groupHtml(g, start + i)).join("");
  };

  // Filters/sort go back to page 1.
  ["search-input", "filter-type", "filter-location", "filter-size", "sort-select"].forEach((id) =>
    document.getElementById(id).addEventListener(id === "search-input" ? "input" : "change", () => { page = 0; renderGroups(); }, true));

  const [prevBtn, nextBtn] = document.querySelectorAll('section[aria-label="Results pagination"] button');
  const scrollTop = () => document.querySelector("main").scrollTo({ top: 0 });
  prevBtn.removeAttribute("onclick");
  nextBtn.removeAttribute("onclick");
  prevBtn.addEventListener("click", () => { if (page > 0) { page--; renderGroups(); scrollTop(); } });
  nextBtn.addEventListener("click", () => { page++; renderGroups(); scrollTop(); });

  // Path rows: click selects, double-click reveals, right-click shows the menu.
  const pathOf = (el) => current[+el.dataset.g].paths[+el.dataset.p];
  const container = document.getElementById("groups-container");
  container.addEventListener("click", (e) => {
    const row = e.target.closest(".path-row");
    if (!row) return;
    // Highlight in place (re-rendering here would swallow the double-click).
    const on = ["bg-light-surface-variant", "border-l-4", "border-l-light-primary"];
    container.querySelectorAll(".path-row").forEach((r) => { r.classList.remove(...on); r.classList.add("hover:bg-light-surface-container-low"); });
    row.classList.add(...on);
    row.classList.remove("hover:bg-light-surface-container-low");
    selectedPathKey = `${current[+row.dataset.g].id}-${row.dataset.p}`;
  });
  container.addEventListener("dblclick", (e) => {
    const row = e.target.closest(".path-row");
    if (row) locateInExplorer(pathOf(row));
  });
  container.addEventListener("contextmenu", (e) => {
    const row = e.target.closest(".path-row");
    if (row) openPathContextMenu(e, pathOf(row));
  });

  window.locateInExplorer = (p) => cv.invoke("reveal_file", { path: p }).catch((e) => showToast(String(e)));
  window.handleContextAction = function (action) {
    document.getElementById("path-context-menu").classList.add("hidden");
    const p = contextTargetPath;
    if (action === "open-file") cv.invoke("open_file", { path: p }).catch((e) => showToast(String(e)));
    else if (action === "open-folder") locateInExplorer(p);
    else if (action === "copy-path") navigator.clipboard.writeText(p).then(() => showToast("Full path copied to clipboard"));
  };

  // Report menu: PDF and Excel.
  window.exportReport = async function (format) {
    document.getElementById("report-menu").classList.add("hidden");
    document.getElementById("create-report-btn").setAttribute("aria-expanded", "false");
    if (format !== "Excel" && format !== "PDF") return;
    showToast("Creating report…");
    try {
      const saved = await cv.invoke(format === "PDF" ? "export_pdf" : "export_excel");
      if (saved) showToast(`${format} report saved: ${saved}`);
      else document.getElementById("results-toast").classList.add("hidden");
    } catch (e) {
      showToast(`${format} report failed: ${e}`);
    }
  };

  // Clear Filters also returns to page 1.
  const originalReset = window.resetFilters;
  if (originalReset) window.resetFilters = function () { page = 0; return originalReset.apply(this, arguments); };

  // Hide the mockup's demo data while the real results load.
  DUPLICATE_GROUPS.length = 0;
  document.getElementById("groups-container").innerHTML =
    '<p class="p-gutter-xl text-center font-body text-body-md text-light-on-surface-variant">Loading results…</p>';
  document.querySelectorAll("main section .grid span.font-display").forEach((c) => (c.textContent = "–"));

  cv.invoke("get_results").then((result) => {
    if (!result) return showEmpty("No Previous Scan Available", "Run a scan to see duplicate files here.");
    if (!result.groups.length) return showEmpty("No Duplicate Files Found", "Your last scan found no duplicate files in the selected locations.");
    load(result);
  }).catch(() => showEmpty("Could not load results", "Run a new scan to see duplicate files here."));
})();
