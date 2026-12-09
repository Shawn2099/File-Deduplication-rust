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
    ["extra_space_desc", "Space used by extra copies (highest first)"],
    ["size_desc", "Largest file"],
    ["copies_desc", "Most copies"],
    ["file_name_asc", "File name (A–Z)"],
    ["modified_desc", "Recently modified"],
  ];
  const MODIFIED = [
    ["any", "Last modified: Any"],
    ["over_1y", "Over 1 year ago"],
    ["over_3y", "Over 3 years ago"],
    ["over_5y", "Over 5 years ago"],
  ];
  const IN = "en-IN";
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
  const DEL = window.cvDelete || null; // wire/results_delete.js (tick-boxes and delete pop-ups)
  const searchEl = $("search-input");
  const typeEl = $("filter-type");
  const locEl = $("filter-location");
  const modifiedEl = $("filter-modified");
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
      <h2 class="font-headline text-headline-md text-light-on-surface">${s.trial_limited ? "All Trial Duplicates Handled" : "No Duplicate Files Found"}</h2>
      <p class="font-body text-body-md text-light-on-surface-variant">${s.trial_limited ? "All duplicates shown in the trial have been handled. This scan found more duplicate groups than the trial shows. Activate SoleCopy to see them all." : "Your scan is complete. No duplicate files were found in the selected locations."}</p>
    </div>${s.trial_limited ? '<a href="activate_lifetime_licence.html" class="h-10 inline-flex items-center px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Activate SoleCopy</a>' : ""}${(() => { const n = noteRows(s); return n.length ? `<div class="flex flex-col gap-1 w-full text-left">${n.join("")}</div>` : ""; })()}${startLink}`);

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
        <button type="button" data-on-click="resetFilters()" class="h-10 px-gutter-lg rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-label text-label-sm transition-colors duration-state-change">Clear Filters</button>`)}
    </div>`;

  const errorCard = (msg, action = "retryResults()") => `
    <div class="p-gutter-xl flex justify-center">
      <div class="w-full max-w-[560px] bg-light-surface border border-red-200 rounded-md p-gutter-lg flex items-start gap-gutter-md">
        <div class="w-10 h-10 rounded-full bg-red-50 border border-red-200 text-red-700 flex items-center justify-center shrink-0">
          <span class="material-symbols-outlined text-[22px]" aria-hidden="true">error</span>
        </div>
        <div class="flex-1 flex flex-col gap-gutter-sm">
          <h2 class="font-headline text-title-md text-light-on-surface">Could not load results</h2>
          <p class="font-body text-body-md text-light-on-surface-variant">${esc(msg)}</p>
          <div class="pt-1"><button type="button" data-on-click="${action}" class="h-9 px-gutter-md rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Try Again</button></div>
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

  const plural = (n, one, many) => `${n.toLocaleString(IN)} ${n === 1 ? one : many}`;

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
    cards[0].textContent = s.groups.toLocaleString(IN);
    cards[1].textContent = s.extra_copies.toLocaleString(IN);
    cards[2].textContent = cv.formatBytes(s.extra_bytes);

    const notes = noteRows(s);
    const stale = $("results-notes");
    if (stale && !notes.length) stale.remove();
    if (notes.length) {
      const old = $("results-notes");
      if (old) old.remove();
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
    // Trial label: the totals above count only the groups kept (the first 50, A–Z).
    if (s.trial_limited) notes.push(noteRow(`<span><strong>Trial version:</strong> showing the first 50 duplicate groups (A–Z). The totals above count only these groups. <a href="activate_lifetime_licence.html" class="text-light-primary underline">Activate a licence</a> to see every duplicate.</span>`));
    const del = s.deleted_files || 0;
    if (del > 0) {
      const when = s.last_deleted_at_utc ? new Date(s.last_deleted_at_utc) : null;
      const day = when && !isNaN(when) ? ` on ${when.toLocaleDateString("en-IN", { dateStyle: "medium" })}` : "";
      notes.push(noteRow(`<span>${esc(`${plural(del, "file was", "files were")} deleted with SoleCopy${day}. They are listed in Deletion log.csv in the scan's reports folder.`)}</span>`));
    }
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
      const parts = [...counts].map(([t, n]) => `${n.toLocaleString(IN)} ${t}`).join(", ");
      const head = `${plural(locs.length, "location was", "locations were")} skipped: ${parts}`;
      const items = locs.map((l) => `
          <li class="py-1">
            <span class="font-mono text-mono-sm text-light-on-surface [overflow-wrap:anywhere]">${esc(cv.displayPath(l.path))}</span>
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
    const drives = (opts && opts.drives) || [];
    const cats = (opts && opts.categories) || [];
    fillSelect(typeEl, [["all", "File Type: All"], ...cats.map((c) => [c.key, `${c.label} (${c.count.toLocaleString(IN)})`])]);
    fillSelect(locEl, [["all", "Drive / Location: All"], ...drives.map((d) => [d, driveLabel(d)])]);
    fillSelect(modifiedEl, MODIFIED.map(([v, t]) => [v === "any" ? "all" : v, t]));
    fillSelect(sortEl, SORTS);
    sortEl.value = "extra_space_desc";
  }

  // ---- Query ------------------------------------------------------------------------------

  const filtersActive = () =>
    searchEl.value.trim() !== "" || typeEl.value !== "all" || locEl.value !== "all" || modifiedEl.value !== "all";

  function buildQuery() {
    return {
      source,
      search: searchEl.value.trim(),
      categories: typeEl.value === "all" ? [] : [typeEl.value],
      drives: locEl.value === "all" ? [] : [locEl.value],
      modified: modifiedEl.value === "all" ? "any" : modifiedEl.value,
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
      sizeBytes: g.size_bytes,
      sizeLabel: `${cv.formatBytes(g.size_bytes)} per copy`,
      expanded: old ? old.expanded : true,
      files: g.files.map((f) => ({
        id: f.id, path: String(f.path),
        nameMatch: f.name_match === true,
        folderMatch: typeof f.folder_match === "string" ? f.folder_match : "",
      })),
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
      : `Showing ${(start + 1).toLocaleString(IN)}–${(start + shown).toLocaleString(IN)} of ${total.toLocaleString(IN)} ${kind}groups`;
    $("pagination-info").textContent = `Page ${page + 1} of ${pages} (${total.toLocaleString(IN)} ${filtersActive() ? "matching" : "total"} groups)`;
    prevBtn.disabled = page === 0;
    nextBtn.disabled = page >= pages - 1;
    prevBtn.classList.toggle("opacity-50", prevBtn.disabled);
    nextBtn.classList.toggle("opacity-50", nextBtn.disabled);
  }

  // The path as HTML. When the search matched the file name, only the name part is
  // highlighted. The raw path is split first and each part is escaped on its own.
  function pathHtml(f) {
    const shown = cv.displayPath(f.path);
    const cut = shown.lastIndexOf("\\") + 1;
    const dir = esc(shown.slice(0, cut)).replace(/\\/g, "\\<wbr>");
    const name = esc(shown.slice(cut));
    return f.nameMatch ? `${dir}<span class="font-semibold bg-amber-50 rounded px-0.5">${name}</span>` : dir + name;
  }

  function folderTagHtml(f) {
    if (!f.folderMatch) return "";
    const label = `in folder ${f.folderMatch}`;
    return `<span class="folder-tag shrink-0 max-w-[16rem] truncate px-2.5 py-0.5 rounded bg-light-surface-variant text-light-on-surface-variant font-label text-label-sm whitespace-nowrap" title="${esc(label)}">${esc(label)}</span>`;
  }

  function rowHtml(f, g) {
    const sel = selectedFileId === f.id;
    const gone = missingIds.has(f.id);
    return `
      <div role="button" tabindex="0" title="Double-click to show this file in Windows Explorer" data-file-id="${f.id}"
        class="path-row group pl-12 pr-gutter-lg py-3 flex items-start gap-gutter-sm cursor-pointer select-text transition-colors duration-state-change ${sel ? "bg-light-surface-variant border-l-4 border-l-light-primary" : "hover:bg-light-surface-container-low"}">
        <span class="material-symbols-outlined text-[18px] text-light-primary mt-0.5 shrink-0" aria-hidden="true">folder</span>
        <span class="font-body text-body-md text-light-primary group-hover:underline leading-relaxed [overflow-wrap:anywhere] min-w-0 flex-1">${pathHtml(f)}</span>
        ${folderTagHtml(f)}
        ${DEL ? DEL.boxHtml(f, g) : ""}
        ${gone ? '<span class="missing-tag shrink-0 px-2.5 py-0.5 rounded bg-amber-50 border border-amber-200 text-amber-700 font-label text-label-sm whitespace-nowrap">Moved or deleted</span>' : ""}
      </div>`;
  }

  function groupHtml(g) {
    const rows = `
      <div data-rows class="divide-y divide-light-outline-variant border-t border-light-outline-variant bg-light-surface ${g.expanded ? "" : "hidden"}">
        ${g.files.map((f) => rowHtml(f, g)).join("")}
      </div>`;
    return `
      <div>
        <button type="button" data-group-id="${esc(g.id)}" data-on-click="toggleGroup('${esc(g.id)}')" aria-expanded="${g.expanded}"
          class="w-full px-gutter-lg py-3.5 bg-light-surface-container hover:bg-light-surface-variant flex flex-wrap items-center justify-between gap-gutter-md text-left transition-colors duration-state-change">
          <div class="flex items-center gap-gutter-sm min-w-0">
            <span class="material-symbols-outlined text-[20px] text-light-on-surface-variant shrink-0" aria-hidden="true">${g.expanded ? "expand_more" : "chevron_right"}</span>
            <span class="material-symbols-outlined text-[22px] ${g.iconColor} shrink-0" aria-hidden="true">${g.icon}</span>
            <span class="font-title text-title-md text-light-on-surface break-all">${esc(g.filename)}</span>
          </div>
          <div class="flex items-center gap-gutter-md shrink-0">
            <span class="inline-flex items-center px-3 py-1 rounded-full bg-light-surface-variant text-light-primary font-label text-label-sm tabular-nums whitespace-nowrap">${g.copies.toLocaleString(IN)} copies found</span>
            <span class="font-body text-body-md text-light-on-surface-variant tabular-nums whitespace-nowrap">${esc(g.sizeLabel)}</span>
          </div>
        </button>
        ${rows}
      </div>`;
  }

  // Shows or hides one group's rows without re-rendering. The rows (and their tick-boxes) stay in
  // the DOM while collapsed, so tick state is never rebuilt.
  function applyExpanded(btn, expanded) {
    const rows = btn.parentElement.querySelector("[data-rows]");
    if (rows) rows.classList.toggle("hidden", !expanded);
    const chev = btn.querySelector(".material-symbols-outlined");
    if (chev) chev.textContent = expanded ? "expand_more" : "chevron_right";
    btn.setAttribute("aria-expanded", String(expanded));
  }

  window.toggleGroup = function (id) {
    const g = DUPLICATE_GROUPS.find((x) => x.id === id);
    if (!g) return;
    g.expanded = !g.expanded;
    const btn = container.querySelector(`button[data-group-id="${CSS.escape(id)}"]`);
    if (btn) applyExpanded(btn, g.expanded);
  };

  window.toggleAllGroups = function (expand) {
    DUPLICATE_GROUPS.forEach((g) => { g.expanded = expand; });
    container.querySelectorAll("button[data-group-id]").forEach((btn) => applyExpanded(btn, expand));
  };

  // Renders the groups of the current page. Expand/collapse does not call this (see toggleGroup).
  window.renderGroups = function () {
    updateBars();
    filePaths.clear();
    DUPLICATE_GROUPS.forEach((g) => g.files.forEach((f) => filePaths.set(f.id, cv.displayPath(f.path))));
    container.innerHTML = DUPLICATE_GROUPS.length
      ? DUPLICATE_GROUPS.map(groupHtml).join("")
      : noMatchCard();
    if (DEL) DEL.afterRender(DUPLICATE_GROUPS);
  };

  // ---- Filters, sort, paging --------------------------------------------------------------

  function queryNow() {
    clearTimeout(debounce);
    page = 0;
    fetchPage();
  }

  // The mockup wires these inline; replace with our own listeners.
  [searchEl, typeEl, locEl, modifiedEl, sortEl].forEach((el) => {
    el.removeAttribute("data-on-input");
    el.removeAttribute("data-on-change");
  });
  searchEl.addEventListener("input", () => {
    clearTimeout(debounce);
    debounce = setTimeout(queryNow, DEBOUNCE_MS);
  });
  searchEl.addEventListener("keydown", (e) => { if (e.key === "Enter") queryNow(); });
  [typeEl, locEl, modifiedEl, sortEl].forEach((el) => el.addEventListener("change", queryNow));
  window.applyFilters = queryNow;
  window.reloadPage = () => location.reload();

  // Clear Filters resets search and filters and goes to page 1. The sort order stays (Addendum 2.3).
  window.resetFilters = function () {
    searchEl.value = "";
    typeEl.value = "all";
    locEl.value = "all";
    modifiedEl.value = "all";
    queryNow();
  };

  const scrollTop = () => document.querySelector("main").scrollTo({ top: 0 });
  prevBtn.removeAttribute("data-on-click");
  nextBtn.removeAttribute("data-on-click");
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

  async function revealFile(id) {
    try {
      await cv.invoke("reveal_file", { fileId: id });
    } catch (e) {
      if (e.code === "missing") markMissing(id);
      showToast(String(e));
    }
  }

  const idOf = (el) => {
    const row = el.closest(".path-row");
    return row ? Number(row.dataset.fileId) : null;
  };

  container.addEventListener("click", (e) => {
    if (e.target.closest(".cv-del-wrap")) return;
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
    if (e.target.closest(".cv-del-wrap")) return;
    const id = idOf(e.target);
    if (id !== null) revealFile(id);
  });
  container.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || e.target.closest(".cv-del-wrap")) return;
    const row = e.target.closest(".path-row");
    if (row) revealFile(Number(row.dataset.fileId));
  });
  container.addEventListener("contextmenu", (e) => {
    const id = idOf(e.target);
    if (id === null) return;
    contextFileId = id;
    openPathContextMenu(e, filePaths.get(id) || "");
  });

  // Esc closes the row's right-click menu (it already closes on an outside click).
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    const menu = $("path-context-menu");
    if (menu && !menu.classList.contains("hidden")) {
      menu.classList.add("hidden");
      e.preventDefault();
    }
  });

  window.locateInExplorer =(id) => revealFile(Number(id));
  window.handleContextAction = function (action) {
    $("path-context-menu").classList.add("hidden");
    const id = contextFileId;
    if (id === null) return;
    if (action === "open-folder") revealFile(id);
    else if (action === "copy-path") {
      const p = filePaths.get(id);
      if (!p) return;
      navigator.clipboard.writeText(p).then(
        () => showToast("Full path copied to clipboard"),
        () => showToast("Could not copy the path."));
    }
  };

  // ---- Create Report ----------------------------------------------------------------------
  // One click: the backend saves Summary report.pdf in the scan folder and opens the folder.

  let reportBusy = false;

  const failCard = (message) => `
      <div class="w-full bg-light-surface border border-red-200 rounded-md shadow-lg p-gutter-lg flex items-start gap-gutter-md">
        <div class="w-10 h-10 rounded-full bg-red-50 border border-red-200 text-red-700 flex items-center justify-center shrink-0">
          <span class="material-symbols-outlined text-[24px]" aria-hidden="true">picture_as_pdf</span>
        </div>
        <div class="flex-1 flex flex-col gap-gutter-sm min-w-0">
          <div class="flex flex-col gap-1">
            <h2 class="font-headline text-title-md text-light-on-surface">Report could not be created</h2>
            <p class="font-body text-body-md text-light-on-surface-variant [overflow-wrap:anywhere]">${esc(message)}</p>
          </div>
          <div class="flex flex-wrap items-center gap-gutter-sm pt-1">
            <button type="button" data-report-act="retry" class="h-9 px-gutter-md rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Try Again</button>
            <button type="button" data-report-act="done" class="h-9 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-sm">Close</button>
          </div>
        </div>
      </div>`;

  function showFailCard(message) {
    let host = $("report-state");
    if (!host) {
      host = document.createElement("div");
      host.id = "report-state";
      host.setAttribute("role", "status");
      host.className = "fixed top-6 left-1/2 -translate-x-1/2 z-50 w-[min(560px,92vw)]";
      document.body.appendChild(host);
      host.addEventListener("click", (e) => {
        const act = e.target.closest("[data-report-act]");
        if (!act) return;
        host.classList.add("hidden");
        if (act.dataset.reportAct === "retry") window.createReport();
      });
    }
    host.innerHTML = failCard(message);
    host.classList.remove("hidden");
  }

  // Keeps the toast just above the footer. The footer wraps at 1024x768 and the delete bar changes
  // its height, so it is measured every time the toast is shown.
  function placeToast() {
    const footer = document.querySelector("footer");
    const toast = $("results-toast");
    if (footer && toast) toast.style.bottom = footer.offsetHeight + 16 + "px";
  }
  const pageShowToast = window.showToast;
  if (typeof pageShowToast === "function") {
    window.showToast = (m) => { placeToast(); pageShowToast(m); };
  }

  // A longer toast than the page's usual one: it can carry the "folder was created again" line.
  function longToast(msg) {
    placeToast();
    showToast(msg);
    clearTimeout(window._toastTimer);
    window._toastTimer = setTimeout(() => $("results-toast").classList.add("hidden"), 8000);
  }

  // Picks another reports folder, saves it as the setting and tries the scan folder again.
  // Resolves true when a folder was saved.
  async function chooseNewReportFolder() {
    for (;;) {
      const found = await cv.pickReportFolder();
      if (!found) return false;
      if (!found.writable) {
        showToast(`SoleCopy is unable to save reports in ${found.path}: ${found.problem_text || "the folder can't be used"}.`);
        return false;
      }
      let cloudOk = false;
      if (found.in_cloud) {
        const c = await cv.dialog({
          title: "This folder is inside OneDrive",
          message: "This folder is inside OneDrive. Reports will be uploaded to the cloud.",
          icon: "cloud",
          buttons: [{ value: "keep", label: "Keep" }, { value: "another", label: "Choose another", primary: true }],
          focus: "another",
        });
        if (c === "another") continue;
        if (c !== "keep") return false;
        cloudOk = true;
      }
      await cv.saveReportFolder(found.path, cloudOk);
      try { await cv.invoke("retry_scan_report"); } catch (e) { showToast(String(e)); return false; }
      return true;
    }
  }

  window.createReport = async function () {
    if (reportBusy) return;
    reportBusy = true;
    const old = $("report-state");
    if (old) old.classList.add("hidden");
    try {
      showToast("Creating report…");
      let out;
      try {
        out = await cv.invoke("create_summary_report", { source });
      } catch (e) {
        if (!e || e.code !== "reports_folder_unavailable") throw e;
        // The scan folder cannot be reached: save the reports in a folder the user picks.
        const c = await cv.dialog({
          title: "Report folder not available",
          message: e.message,
          icon: "warning",
          buttons: [{ value: null, label: "Cancel" }, { value: "choose", label: "Choose folder", primary: true }],
          focus: "choose",
        });
        if (c !== "choose") { $("results-toast").classList.add("hidden"); return; }
        const folder = ((await cv.invoke("pick_folders", { title: "Choose a folder for the reports" })) || [])[0];
        if (!folder) { $("results-toast").classList.add("hidden"); return; }
        await cv.invoke("save_scan_report_to", { folder });
        await cv.offerReportFolder(folder);
        out = await cv.invoke("create_summary_report", { source });
      }
      const name = String(out.folder).split(/[\\/]/).filter(Boolean).pop() || out.folder;
      longToast(`Summary report saved in ${name}.${out.message ? " " + out.message : ""}`);
    } catch (e) {
      $("results-toast").classList.add("hidden");
      showFailCard((e && e.message) || String(e));
    } finally {
      reportBusy = false;
    }
  };

  // Once per scan, when the page opens: say if the reports could not be saved, and warn once if
  // the reports folder is inside OneDrive.
  async function reportChecks(summary) {
    const key = `cv-report-checks:${summary.scanned_at_utc}`;
    if (sessionStorage.getItem(key)) return;
    // The workbook is written after the results show, so a problem can be reported a while
    // after this page opens: wait (bounded) until the workbook is there or a problem is known.
    let problem = null;
    for (let i = 0; i < 60; i++) {
      try { problem = (await cv.invoke("scan_status")).report_problem; } catch (_) { /* no message */ }
      if (problem) break;
      try {
        const st = await cv.invoke("get_report_state");
        if (!st.has_scan || st.xlsx_present) break;
      } catch (_) { break; }
      await new Promise((r) => setTimeout(r, 2000));
    }
    if (sessionStorage.getItem(key)) return;
    sessionStorage.setItem(key, "1");
    if (problem) {
      const c = await cv.dialog({
        title: "Reports not saved",
        message: problem,
        icon: "warning",
        buttons: [{ value: "choose", label: "Choose folder…" }, { value: "ok", label: "OK", primary: true }],
        focus: "ok",
      });
      if (c === "choose") {
        try {
          if (await chooseNewReportFolder()) showToast("Reports folder changed.");
        } catch (e) { showToast(String(e)); }
      }
      return;
    }
    try {
      const settings = await cv.invoke("get_settings");
      if (settings.report_folder_cloud_ok) return;
      const check = await cv.invoke("check_report_folder", {});
      if (!check.in_cloud) return;
      const c = await cv.dialog({
        title: "The reports folder is inside OneDrive",
        message: "This folder is inside OneDrive. Reports will be uploaded to the cloud.",
        icon: "cloud",
        buttons: [{ value: "keep", label: "Keep" }, { value: "another", label: "Choose another", primary: true }],
        focus: "another",
      });
      if (c === "keep") await cv.saveReportFolder(settings.report_folder || null, true);
      else if (c === "another" && (await chooseNewReportFolder())) showToast("Reports folder changed.");
    } catch (e) { showToast(String(e)); }
  }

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
      return showState(errorCard(String(e), "reloadPage()"), false);
    }
    if (!summary) return showState(noPreviousCard(), false);
    if (!summary.groups) return showState(noDuplicatesCard(summary), isHistory);
    fillSummary(summary);
    let opts = null;
    try { opts = await cv.invoke("get_filter_options", { source }); } catch (_) { /* filters fall back to "All" only */ }
    fillFilters(opts);
    if (DEL) await DEL.init();
    fetchPage(true);
    reportChecks(summary);
  })();

  // After a delete run: new totals, filters and the current page. 0 groups shows the existing card.
  window.cvResultsApi = {
    async refreshAfterDelete() {
      reportBtn.disabled = false;
      reportBtn.classList.remove("opacity-50");
      let summary = null;
      try { summary = await cv.invoke("get_result_summary", { source }); } catch (e) { showToast(String(e)); }
      if (!summary || !summary.groups) {
        total = 0;
        if (DEL) DEL.noGroups();
        showState(summary ? noDuplicatesCard(summary) : noPreviousCard(), isHistory && !!summary);
        return;
      }
      fillSummary(summary);
      const keep = [typeEl.value, locEl.value, modifiedEl.value, sortEl.value];
      let opts = null;
      try { opts = await cv.invoke("get_filter_options", { source }); } catch (_) { /* keep the old lists */ }
      if (opts) {
        fillFilters(opts);
        [typeEl, locEl, modifiedEl, sortEl].forEach((el, i) => {
          el.value = keep[i];
          if (el.value !== keep[i]) el.value = i === 3 ? "extra_space_desc" : "all";
        });
      }
      await fetchPage(true);
    },
    disableReport,
  };
})();
