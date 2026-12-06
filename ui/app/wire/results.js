// Results and Previous Scan Results: server-side paging through query_groups, filters, sorting,
// Explorer actions (by file id), skipped-files line and the result states from the PRD.
(function () {
  if (!cv.inTauri) return;
  const esc = cv.escapeHtml;
  const PAGE = 100;
  const DEBOUNCE_MS = 250;
  const isHistory = location.pathname.endsWith("scan_history.html");
  const source = isHistory ? "previous" : "current";

  const SORTS = [
    ["file_name_asc", "File Name (A–Z)"],
    ["file_name_desc", "File Name (Z–A)"],
    ["size_desc", "File Size (Largest First)"],
    ["size_asc", "File Size (Smallest First)"],
    ["copies_desc", "Number of Copies (Most First)"],
    ["copies_asc", "Number of Copies (Fewest First)"],
  ];
  const SIZES = [
    ["any", "File Size: Any"],
    ["lt1mb", "Under 1 MB"],
    ["1to100mb", "1 MB to 100 MB"],
    ["100mbto1gb", "100 MB to 1 GB"],
    ["gt1gb", "Over 1 GB"],
  ];
  const ICONS = [
    [["pdf"], "picture_as_pdf", "text-light-error"],
    [["xls", "xlsx", "xlsm", "csv"], "table_view", "text-light-secondary"],
    [["zip", "rar", "7z", "tar", "gz"], "folder_zip", "text-light-primary"],
    [["doc", "docx", "rtf", "txt"], "description", "text-light-primary"],
    [["jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "heic"], "image", "text-light-primary"],
    [["mp4", "mov", "avi", "mkv"], "movie", "text-light-primary"],
  ];
  const iconFor = (ext) => (ICONS.find(([e]) => e.includes(ext)) || [0, "draft", "text-light-on-surface-variant"]).slice(1);
  const extOf = (name) => {
    const i = String(name).lastIndexOf(".");
    return i > 0 ? name.slice(i + 1).toLowerCase() : "";
  };

  const $ = (id) => document.getElementById(id);
  const searchEl = $("search-input");
  const typeEl = $("filter-type");
  const locEl = $("filter-location");
  const sizeEl = $("filter-size");
  const sortEl = $("sort-select");
  const container = $("groups-container");
  const reportBtn = $("create-report-btn");
  const [prevBtn, nextBtn] = document.querySelectorAll('section[aria-label="Results pagination"] button');

  let page = 0;
  let total = 0; // total_matching of the last good response
  let seq = 0; // request sequence number: stale responses are dropped
  let lastKey = null;
  let debounce = 0;
  let selectedFileId = null;
  let contextFileId = null;
  const missingIds = new Set(); // files the backend reported as moved or deleted
  const filePaths = new Map(); // file id -> path, for the rows on screen

  // ---- States -----------------------------------------------------------------------------

  const cardShell = (cls, inner) => `<div class="w-full max-w-[560px] bg-light-surface border ${cls} rounded-md p-gutter-xl flex flex-col items-center text-center gap-gutter-md">${inner}</div>`;
  const startLink = '<a href="start_scan.html" class="h-10 inline-flex items-center px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Start New Scan</a>';

  // state_no_previous_scan_available
  const noPreviousCard = () => cardShell("border-light-outline-variant", `
    <div class="w-12 h-12 rounded-full bg-light-surface-container text-light-on-surface-variant flex items-center justify-center">
      <span class="material-symbols-outlined text-[26px]" aria-hidden="true">history</span>
    </div>
    <div class="flex flex-col gap-1.5 max-w-[420px]">
      <h2 class="font-headline text-headline-md text-light-on-surface">No Previous Scan Available</h2>
      <p class="font-body text-body-md text-light-on-surface-variant">No completed scan is available yet. Start a new scan to view results here.</p>
    </div>${startLink}`);

  // state_no_duplicate_files_found
  const noDuplicatesCard = (s) => cardShell("border-light-outline-variant", `
    <div class="w-12 h-12 rounded-full bg-light-secondary-container text-light-secondary flex items-center justify-center">
      <span class="material-symbols-outlined text-[26px]" aria-hidden="true">check_circle</span>
    </div>
    <div class="flex flex-col gap-1.5 max-w-[420px]">
      <h2 class="font-headline text-headline-md text-light-on-surface">No Duplicate Files Found</h2>
      <p class="font-body text-body-md text-light-on-surface-variant">Your scan is complete. No duplicate files were found in the selected locations.</p>
    </div>${(() => { const n = noteRows(s); return n.length ? `<div class="flex flex-col gap-1 w-full text-left">${n.join("")}</div>` : ""; })()}${startLink}`);

  // state_search_returned_no_results (sits inside the list)
  const noMatchCard = () => `
    <div class="p-gutter-xl flex justify-center">
      ${cardShell("border-light-outline-variant", `
        <div class="w-12 h-12 rounded-full bg-light-surface-container text-light-on-surface-variant flex items-center justify-center">
          <span class="material-symbols-outlined text-[26px]" aria-hidden="true">search_off</span>
        </div>
        <div class="flex flex-col gap-1.5 max-w-[420px]">
          <h2 class="font-headline text-headline-md text-light-on-surface">Search Returned No Results</h2>
          <p class="font-body text-body-md text-light-on-surface-variant">No matching files found. Try changing your search or filters.</p>
        </div>
        <button type="button" onclick="resetFilters()" class="h-10 px-gutter-lg rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-label text-label-sm transition-colors duration-state-change">Clear Filters</button>`)}
    </div>`;

  const errorCard = (msg) => `
    <div class="p-gutter-xl flex justify-center">
      <div class="w-full max-w-[560px] bg-light-surface border border-red-200 rounded-md p-gutter-lg flex items-start gap-gutter-md">
        <div class="w-10 h-10 rounded-full bg-red-50 border border-red-200 text-red-700 flex items-center justify-center shrink-0">
          <span class="material-symbols-outlined text-[22px]" aria-hidden="true">error</span>
        </div>
        <div class="flex-1 flex flex-col gap-gutter-sm">
          <h2 class="font-headline text-title-md text-light-on-surface">Could not load results</h2>
          <p class="font-body text-body-md text-light-on-surface-variant">${esc(msg)}</p>
          <div class="pt-1"><button type="button" onclick="retryResults()" class="h-9 px-gutter-md rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Try Again</button></div>
        </div>
      </div>
    </div>`;

  function disableReport() {
    reportBtn.disabled = true;
    reportBtn.classList.add("opacity-50");
  }

  // Replaces the whole results area with a single state card.
  function showState(cardHtml, keepHeader) {
    const wrap = document.querySelector("main > div");
    if (keepHeader) {
      [...wrap.children].slice(1).forEach((c) => c.remove());
      const grid = wrap.querySelector(".grid");
      if (grid) grid.classList.add("hidden");
      const note = $("results-notes");
      if (note) note.remove();
    } else {
      wrap.innerHTML = "";
    }
    const holder = document.createElement("div");
    holder.className = "flex items-center justify-center py-gutter-xl";
    holder.innerHTML = cardHtml;
    wrap.appendChild(holder);
    disableReport();
  }

  // ---- Summary, notes, filters ------------------------------------------------------------

  const plural = (n, one, many) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

  // Why a selected location was left out (codes from skipped_locations[].reason).
  const REASONS = {
    protected: { count: "protected", why: "Protected location" },
    cloud: { count: "cloud folder", why: "Cloud folder" },
    app_data: { count: "app data folder", why: "App data folder" },
    unavailable: { count: "not available", why: "Drive was not available" },
    missing: { count: "not found", why: "Folder was not found" },
    unreadable: { count: "could not be opened", why: "Folder could not be opened" },
    other: { count: "other", why: "Skipped" },
  };

  function fillSummary(s) {
    const cards = document.querySelectorAll("main section .grid span.font-display");
    cards[0].textContent = s.groups.toLocaleString();
    cards[1].textContent = s.extra_copies.toLocaleString();
    cards[2].textContent = cv.formatBytes(s.extra_bytes);

    const notes = noteRows(s);
    if (notes.length) {
      const p = document.createElement("div");
      p.id = "results-notes";
      p.className = "flex flex-col gap-1";
      p.innerHTML = notes.join("");
      cards[0].closest(".grid").insertAdjacentElement("afterend", p);
    }

    if (isHistory) {
      const when = new Date(s.scanned_at_utc);
      const dateEl = document.querySelector("main span.inline-flex + span.tabular-nums");
      if (dateEl && !isNaN(when)) {
        dateEl.textContent = "Last scanned: " + when.toLocaleString("en-IN", { dateStyle: "medium", timeStyle: "short" });
      }
    }
  }

  // Note lines under the summary (skipped files, changed files, skipped locations); only counts > 0.
  function noteRows(s) {
    const noteRow = (inner) => `
        <div class="flex items-start gap-gutter-sm font-body text-body-sm text-light-on-surface-variant">
          <span class="material-symbols-outlined text-[18px] text-light-outline shrink-0" aria-hidden="true">info</span>
          <div class="min-w-0 flex-1">${inner}</div>
        </div>`;
    const notes = [];
    const skipped = (s.skipped && s.skipped.count) || 0;
    if (skipped > 0) notes.push(noteRow(`<span>${esc(`${plural(skipped, "file", "files")} could not be read and ${skipped === 1 ? "was" : "were"} skipped.`)}</span>`));
    const changed = s.changed_during_scan || 0;
    if (changed > 0) notes.push(noteRow(`<span>${esc(`${plural(changed, "file", "files")} changed during the scan and ${changed === 1 ? "was" : "were"} left out of the results.`)}</span>`));
    const locs = Array.isArray(s.skipped_locations) ? s.skipped_locations : [];
    if (locs.length > 0) {
      const counts = new Map();
      locs.forEach((l) => {
        const t = (REASONS[l.reason] || REASONS.other).count;
        counts.set(t, (counts.get(t) || 0) + 1);
      });
      const parts = [...counts].map(([t, n]) => `${n.toLocaleString()} ${t}`).join(", ");
      const head = `${plural(locs.length, "location was", "locations were")} skipped: ${parts}`;
      const items = locs.map((l) => `
          <li class="py-1">
            <span class="font-mono text-mono-sm text-light-on-surface [overflow-wrap:anywhere]">${esc(String(l.path))}</span>
            <span class="block text-light-on-surface-variant">${esc((REASONS[l.reason] || REASONS.other).why)}</span>
          </li>`).join("");
      notes.push(noteRow(`
        <details>
          <summary class="cursor-pointer">${esc(head)}</summary>
          <ul class="mt-1 pl-gutter-sm max-h-48 overflow-auto">${items}</ul>
        </details>`));
    }
    return notes;
  }

  const driveLabel = (d) => (d.startsWith("\\\\") ? `Network ${d}` : `Drive ${d}`);

  function fillSelect(el, options) {
    el.innerHTML = options.map(([v, t]) => `<option value="${esc(v)}">${esc(t)}</option>`).join("");
  }

  function fillFilters(opts) {
    const exts = (opts && opts.extensions) || [];
    const drives = (opts && opts.drives) || [];
    fillSelect(typeEl, [["all", "File Type: All"], ...exts.map((e) => [e, `.${e}`])]);
    fillSelect(locEl, [["all", "Drive / Location: All"], ...drives.map((d) => [d, driveLabel(d)])]);
    fillSelect(sizeEl, SIZES.map(([v, t]) => [v === "any" ? "all" : v, t]));
    fillSelect(sortEl, SORTS);
    sortEl.value = "file_name_asc";
  }

  // ---- Query ------------------------------------------------------------------------------

  const filtersActive = () =>
    searchEl.value.trim() !== "" || typeEl.value !== "all" || locEl.value !== "all" || sizeEl.value !== "all";

  function buildQuery() {
    return {
      source,
      search: searchEl.value.trim(),
      extensions: typeEl.value === "all" ? [] : [typeEl.value],
      drives: locEl.value === "all" ? [] : [locEl.value],
      size: sizeEl.value === "all" ? "any" : sizeEl.value,
      sort: sortEl.value,
      offset: page * PAGE,
      limit: PAGE,
    };
  }

  function toViewGroup(g, previous) {
    const ext = extOf((g.files[0] && g.files[0].file_name) || g.name);
    const [icon, iconColor] = iconFor(ext);
    const old = previous.get(g.id);
    return {
      id: g.id, filename: g.name, ext, icon, iconColor,
      copies: g.copies,
      sizeLabel: `${cv.formatBytes(g.size_bytes)} per copy`,
      expanded: old ? old.expanded : true,
      files: g.files.map((f) => ({ id: f.id, path: String(f.path) })),
    };
  }

  // Resolves true when the page was fetched and shown, false when the request failed, and
  // null when a newer request superseded this one.
  async function fetchPage(force) {
    const query = buildQuery();
    const key = JSON.stringify(query);
    if (!force && key === lastKey) return true;
    const mine = ++seq;
    lastKey = key;
    try {
      const res = await cv.invoke("query_groups", { query });
      if (mine !== seq) return null; // a newer request is in flight or finished
      const pages = Math.max(1, Math.ceil(res.total_matching / PAGE));
      if (!res.groups.length && res.total_matching > 0 && page > pages - 1) {
        page = pages - 1; // the result set shrank under us: go to the last page
        return fetchPage(true);
      }
      total = res.total_matching;
      const previous = new Map(DUPLICATE_GROUPS.map((g) => [g.id, g]));
      DUPLICATE_GROUPS.length = 0;
      res.groups.forEach((g) => DUPLICATE_GROUPS.push(toViewGroup(g, previous)));
      renderGroups();
      return true;
    } catch (e) {
      if (mine !== seq) return null;
      lastKey = null;
      DUPLICATE_GROUPS.length = 0;
      total = 0;
      updateBars();
      container.innerHTML = errorCard(String(e));
      return false;
    }
  }

  window.retryResults = () => fetchPage(true);

  // ---- Rendering --------------------------------------------------------------------------

  function updateBars() {
    const pages = Math.max(1, Math.ceil(total / PAGE));
    const start = page * PAGE;
    const shown = DUPLICATE_GROUPS.length;
    const kind = filtersActive() ? "matching " : "";
    $("results-range").textContent = total === 0
      ? "Showing 0 groups"
      : `Showing ${(start + 1).toLocaleString()}–${(start + shown).toLocaleString()} of ${total.toLocaleString()} ${kind}groups`;
    $("pagination-info").textContent = `Page ${page + 1} of ${pages} (${total.toLocaleString()} ${filtersActive() ? "matching" : "total"} groups)`;
    prevBtn.disabled = page === 0;
    nextBtn.disabled = page >= pages - 1;
    prevBtn.classList.toggle("opacity-50", prevBtn.disabled);
    nextBtn.classList.toggle("opacity-50", nextBtn.disabled);
  }

  function rowHtml(f) {
    const sel = selectedFileId === f.id;
    const gone = missingIds.has(f.id);
    return `
      <div role="button" tabindex="0" title="Double-click to show this file in Windows Explorer" data-file-id="${f.id}"
        class="path-row group pl-12 pr-gutter-lg py-3 flex items-start gap-gutter-sm cursor-pointer select-text transition-colors duration-state-change ${sel ? "bg-light-surface-variant border-l-4 border-l-light-primary" : "hover:bg-light-surface-container-low"}">
        <span class="material-symbols-outlined text-[18px] text-light-primary mt-0.5 shrink-0" aria-hidden="true">folder</span>
        <span class="font-body text-body-md text-light-primary group-hover:underline leading-relaxed [overflow-wrap:anywhere] min-w-0 flex-1">${esc(f.path).replace(/\\/g, "\\<wbr>")}</span>
        ${gone ? '<span class="missing-tag shrink-0 px-2.5 py-0.5 rounded bg-amber-50 border border-amber-200 text-amber-700 font-label text-label-sm whitespace-nowrap">Moved or deleted</span>' : ""}
      </div>`;
  }

  function groupHtml(g) {
    const rows = g.expanded ? `
      <div class="divide-y divide-light-outline-variant border-t border-light-outline-variant bg-light-surface">
        ${g.files.map(rowHtml).join("")}
      </div>` : "";
    return `
      <div>
        <button type="button" onclick="toggleGroup('${esc(g.id)}')" aria-expanded="${g.expanded}"
          class="w-full px-gutter-lg py-3.5 bg-light-surface-container hover:bg-light-surface-variant flex flex-wrap items-center justify-between gap-gutter-md text-left transition-colors duration-state-change">
          <div class="flex items-center gap-gutter-sm min-w-0">
            <span class="material-symbols-outlined text-[20px] text-light-on-surface-variant shrink-0" aria-hidden="true">${g.expanded ? "expand_more" : "chevron_right"}</span>
            <span class="material-symbols-outlined text-[22px] ${g.iconColor} shrink-0" aria-hidden="true">${g.icon}</span>
            <span class="font-title text-title-md text-light-on-surface break-all">${esc(g.filename)}</span>
          </div>
          <div class="flex items-center gap-gutter-md shrink-0">
            <span class="inline-flex items-center px-3 py-1 rounded-full bg-light-surface-variant text-light-primary font-label text-label-sm tabular-nums whitespace-nowrap">${g.copies.toLocaleString()} copies found</span>
            <span class="font-body text-body-md text-light-on-surface-variant tabular-nums whitespace-nowrap">${esc(g.sizeLabel)}</span>
          </div>
        </button>
        ${rows}
      </div>`;
  }

  // Renders the groups of the current page. The mockup's toggleGroup/toggleAllGroups call this by
  // name after changing DUPLICATE_GROUPS[i].expanded, so it must not refetch.
  window.renderGroups = function () {
    updateBars();
    filePaths.clear();
    DUPLICATE_GROUPS.forEach((g) => g.files.forEach((f) => filePaths.set(f.id, f.path)));
    container.innerHTML = DUPLICATE_GROUPS.length
      ? DUPLICATE_GROUPS.map(groupHtml).join("")
      : noMatchCard();
  };

  // ---- Filters, sort, paging --------------------------------------------------------------

  function queryNow() {
    clearTimeout(debounce);
    page = 0;
    fetchPage();
  }

  // The mockup wires these inline; replace with our own listeners.
  [searchEl, typeEl, locEl, sizeEl, sortEl].forEach((el) => {
    el.removeAttribute("oninput");
    el.removeAttribute("onchange");
  });
  searchEl.addEventListener("input", () => {
    clearTimeout(debounce);
    debounce = setTimeout(queryNow, DEBOUNCE_MS);
  });
  searchEl.addEventListener("keydown", (e) => { if (e.key === "Enter") queryNow(); });
  [typeEl, locEl, sizeEl, sortEl].forEach((el) => el.addEventListener("change", queryNow));
  window.applyFilters = queryNow;

  // Clear Filters resets search and filters and goes to page 1. The sort order stays (Addendum 2.3).
  window.resetFilters = function () {
    searchEl.value = "";
    typeEl.value = "all";
    locEl.value = "all";
    sizeEl.value = "all";
    queryNow();
  };

  const scrollTop = () => document.querySelector("main").scrollTo({ top: 0 });
  prevBtn.removeAttribute("onclick");
  nextBtn.removeAttribute("onclick");
  // The page number only moves once the new page has loaded; on failure it goes back so
  // Retry (and the page counter) still refer to the page the user was on.
  async function goToPage(target) {
    const from = page;
    page = target;
    const ok = await fetchPage();
    if (ok === false) {
      page = from;
      updateBars();
    } else if (ok) {
      scrollTop();
    }
  }
  prevBtn.addEventListener("click", () => { if (page > 0) goToPage(page - 1); });
  nextBtn.addEventListener("click", () => goToPage(page + 1));

  // ---- File actions (by file id) ----------------------------------------------------------

  function markMissing(id) {
    missingIds.add(id);
    const row = container.querySelector(`.path-row[data-file-id="${id}"]`);
    if (row && !row.querySelector(".missing-tag")) {
      row.insertAdjacentHTML("beforeend", '<span class="missing-tag shrink-0 px-2.5 py-0.5 rounded bg-amber-50 border border-amber-200 text-amber-700 font-label text-label-sm whitespace-nowrap">Moved or deleted</span>');
    }
  }

  // Confirm dialog for programs and scripts, styled like the other dialogs.
  function confirmOpen(message, fileId) {
    const old = $("open-confirm-dialog");
    if (old) old.remove();
    const el = document.createElement("div");
    el.id = "open-confirm-dialog";
    el.setAttribute("role", "dialog");
    el.setAttribute("aria-modal", "true");
    el.setAttribute("aria-labelledby", "open-confirm-title");
    el.className = "fixed inset-0 z-50 bg-light-inverse-surface/40 flex items-center justify-center p-gutter-md";
    el.innerHTML = `
      <div class="w-full max-w-md bg-light-surface border border-light-outline-variant rounded-md shadow-lg overflow-hidden flex flex-col">
        <div class="p-gutter-lg flex items-start gap-gutter-md bg-light-surface">
          <div class="w-10 h-10 rounded-full bg-amber-50 border border-amber-200 text-amber-700 flex items-center justify-center shrink-0">
            <span class="material-symbols-outlined text-[22px]" aria-hidden="true">warning</span>
          </div>
          <div class="flex flex-col gap-1.5">
            <h2 id="open-confirm-title" class="font-headline text-title-md text-light-on-surface">Open this file?</h2>
            <p id="open-confirm-msg" class="font-body text-body-md text-light-on-surface-variant"></p>
          </div>
        </div>
        <div class="px-gutter-lg py-3.5 bg-light-surface-container-low border-t border-light-outline-variant flex items-center justify-end gap-gutter-sm">
          <button type="button" id="open-confirm-cancel" class="h-10 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-md">Cancel</button>
          <button type="button" id="open-confirm-ok" class="h-10 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Open Anyway</button>
        </div>
      </div>`;
    document.body.appendChild(el);
    $("open-confirm-msg").textContent = message;
    const close = () => { el.remove(); document.removeEventListener("keydown", onKey, true); };
    const onKey = (e) => { if (e.key === "Escape") { e.stopPropagation(); close(); } };
    document.addEventListener("keydown", onKey, true);
    $("open-confirm-cancel").addEventListener("click", close);
    $("open-confirm-ok").addEventListener("click", () => { close(); openFile(fileId, true); });
    el.addEventListener("click", (e) => { if (e.target === el) close(); });
    $("open-confirm-cancel").focus();
  }

  async function revealFile(id) {
    try {
      await cv.invoke("reveal_file", { fileId: id });
    } catch (e) {
      if (e.code === "missing") markMissing(id);
      showToast(String(e));
    }
  }

  async function openFile(id, confirmed) {
    try {
      await cv.invoke("open_file", confirmed ? { fileId: id, confirmed: true } : { fileId: id });
    } catch (e) {
      if (e.code === "needs_confirmation") confirmOpen(String(e), id);
      else {
        if (e.code === "missing") markMissing(id);
        showToast(String(e));
      }
    }
  }

  const idOf = (el) => {
    const row = el.closest(".path-row");
    return row ? Number(row.dataset.fileId) : null;
  };

  container.addEventListener("click", (e) => {
    const row = e.target.closest(".path-row");
    if (!row) return;
    // Highlight in place (re-rendering here would swallow the double-click).
    const on = ["bg-light-surface-variant", "border-l-4", "border-l-light-primary"];
    container.querySelectorAll(".path-row").forEach((r) => { r.classList.remove(...on); r.classList.add("hover:bg-light-surface-container-low"); });
    row.classList.add(...on);
    row.classList.remove("hover:bg-light-surface-container-low");
    selectedFileId = Number(row.dataset.fileId);
  });
  container.addEventListener("dblclick", (e) => {
    const id = idOf(e.target);
    if (id !== null) revealFile(id);
  });
  container.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    const row = e.target.closest(".path-row");
    if (row) revealFile(Number(row.dataset.fileId));
  });
  container.addEventListener("contextmenu", (e) => {
    const id = idOf(e.target);
    if (id === null) return;
    contextFileId = id;
    openPathContextMenu(e, filePaths.get(id) || "");
  });

  window.locateInExplorer = (id) => revealFile(Number(id));
  window.handleContextAction = function (action) {
    $("path-context-menu").classList.add("hidden");
    const id = contextFileId;
    if (id === null) return;
    if (action === "open-file") openFile(id, false);
    else if (action === "open-folder") revealFile(id);
    else if (action === "copy-path") {
      const p = filePaths.get(id);
      if (!p) return;
      navigator.clipboard.writeText(p).then(
        () => showToast("Full path copied to clipboard"),
        () => showToast("Could not copy the path."));
    }
  };

  // ---- Report menu: PDF and Excel ---------------------------------------------------------

  window.exportReport = async function (format) {
    $("report-menu").classList.add("hidden");
    reportBtn.setAttribute("aria-expanded", "false");
    if (format !== "Excel" && format !== "PDF") return;
    showToast("Creating report…");
    try {
      const saved = await cv.invoke(format === "PDF" ? "export_pdf" : "export_excel");
      if (saved) showToast(`${format} report saved: ${saved}`);
      else $("results-toast").classList.add("hidden");
    } catch (e) {
      showToast(`${format} report failed: ${e}`);
    }
  };

  // ---- Start ------------------------------------------------------------------------------

  // Hide the mockup's demo data while the real results load.
  DUPLICATE_GROUPS.length = 0;
  container.innerHTML = '<p class="p-gutter-xl text-center font-body text-body-md text-light-on-surface-variant">Loading results…</p>';
  document.querySelectorAll("main section .grid span.font-display").forEach((c) => (c.textContent = "–"));
  $("results-range").textContent = "Loading…";

  (async function init() {
    let summary;
    try {
      summary = await cv.invoke("get_result_summary", { source });
    } catch (e) {
      return showState(errorCard(String(e)).replace('onclick="retryResults()"', 'onclick="location.reload()"'), false);
    }
    if (!summary) return showState(noPreviousCard(), false);
    if (!summary.groups) return showState(noDuplicatesCard(summary), isHistory);
    fillSummary(summary);
    let opts = null;
    try { opts = await cv.invoke("get_filter_options", { source }); } catch (_) { /* filters fall back to "All" only */ }
    fillFilters(opts);
    fetchPage(true);
  })();
})();
