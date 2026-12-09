// Delete selected duplicates: tick-boxes, the Delete button, the pop-ups, progress and the result
// screen (delete plan chunk 8). Used by Current and Previous Scan Results (wire/results.js calls
// the small window.cvDelete API below). The UI sends file ids only, never paths. Paths and other
// user data are only ever written with textContent.
(function () {
  if (!cv.inTauri) return;
  const IN = "en-IN";
  const MAX_FILES = 100000;
  const POLL_MS = 300;
  const MAX_ROWS = 1000;
  const STATUS_CHUNK = 2000;
  const $ = (id) => document.getElementById(id);
  const n = (v) => Number(v).toLocaleString(IN);
  const files = (v) => `${n(v)} ${v === 1 ? "file" : "files"}`;

  const TIP_KEEP = "At least one copy must stay";
  const TIP_BLOCK = { cloud_folder: "Cloud folder", protected_location: "Protected location" };
  const NO_BIN = {
    usb_or_removable: "USB or removable drive",
    network: "Network drive",
    bin_off: "Recycle Bin turned off",
    too_big: "Too big for the Recycle Bin",
    bin_unknown: "Recycle Bin could not be checked",
  };
  const TRY_AGAIN = new Set(["in_use", "access_denied", "drive_unavailable", "not_attempted"]);
  const BIN_REFUSED = new Set(["recycle_bin_not_available", "recycle_bin_refused"]);

  let enabled = false; // "Allow deleting files" (fail closed until get_settings answers)
  let ready = false;
  const sel = new Map(); // file id -> { groupId, size }
  const perGroup = new Map(); // group id -> ticked count (all pages)
  const copiesOf = new Map(); // group id -> copies, for the groups on screen
  const blocks = new Map(); // file id -> "" | "cloud_folder" | "protected_location"
  let selBytes = 0;
  let running = false;
  let lastMode = "recycle";
  let leftAloneCount = 0; // files the last preview refused ("will be left alone")
  let runId = ""; // delete_status keeps the last run, so only a status with this run_id counts

  // ---- Footer bar -------------------------------------------------------------------------

  let bar = null;
  let delBtn = null;
  let clearBtn = null;
  let hintEl = null;

  function buildBar() {
    const group = document.querySelector("footer .flex.items-center.gap-gutter-sm");
    if (!group || bar) return;
    bar = document.createElement("div");
    bar.id = "cv-del-bar";
    bar.className = "flex flex-wrap items-center justify-end gap-gutter-sm";
    bar.innerHTML = `
      <span id="cv-del-hint" class="font-body text-body-sm text-light-on-surface-variant"></span>
      <button id="cv-del-clear" type="button" data-on-click="clearSelection()" class="hidden font-body text-body-sm text-light-primary underline hover:no-underline">Clear selection</button>
      <button id="cv-del-btn" type="button" data-on-click="openDelete()" disabled class="h-11 inline-flex items-center justify-center gap-gutter-sm px-gutter-md rounded border border-light-error bg-light-surface text-light-error hover:bg-light-error-container font-label text-label-lg transition-colors duration-state-change whitespace-nowrap opacity-50 cursor-not-allowed">
        <span class="material-symbols-outlined text-[18px]" aria-hidden="true">delete</span>
        <span id="cv-del-label">Delete</span>
      </button>`;
    group.insertBefore(bar, group.firstChild);
    delBtn = $("cv-del-btn");
    clearBtn = $("cv-del-clear");
    hintEl = $("cv-del-hint");
    updateBar();
  }

  function setHint(text, linkText) {
    hintEl.textContent = text;
    if (linkText) {
      const a = document.createElement("a");
      a.href = "settings.html#deleting-files";
      a.className = "text-light-primary underline";
      a.textContent = linkText;
      hintEl.appendChild(a);
    }
  }

  function updateBar() {
    if (!delBtn) return;
    const count = sel.size;
    let text = "";
    let link = "";
    let on = count > 0 && enabled && !running;
    if (!enabled && ready) {
      text = "Deleting is turned off. Turn it on in ";
      link = "Settings > Deleting Files";
      on = false;
    } else if (count > MAX_FILES) {
      text = "At most 100,000 files per delete. Untick some files.";
      on = false;
    }
    setHint(text, link);
    $("cv-del-label").textContent = count > 0 ? `Delete ${n(count)} selected (${cv.formatBytes(selBytes)})` : "Delete";
    delBtn.disabled = !on;
    delBtn.classList.toggle("opacity-50", !on);
    delBtn.classList.toggle("cursor-not-allowed", !on);
    delBtn.title = on ? "" : !enabled && ready ? "Deleting is turned off in Settings" : "Tick the copies you want to delete";
    clearBtn.classList.toggle("hidden", count === 0 || !enabled);
  }

  // ---- Tick-boxes -------------------------------------------------------------------------

  const esc = cv.escapeHtml;

  // The box at the right end of a path row. Disabled until the page's block status is known.
  function boxHtml(f, g) {
    if (!enabled) return "";
    return `<span class="cv-del-wrap shrink-0 inline-flex items-center gap-1.5 pl-gutter-sm self-start">
        <span class="cv-del-tag font-label text-label-sm text-light-on-surface-variant whitespace-nowrap"></span>
        <input type="checkbox" class="cv-del-box h-5 w-5 rounded border-light-outline text-light-error focus:ring-light-error" disabled
          data-file-id="${esc(f.id)}" data-group-id="${esc(g.id)}" aria-label="Select this copy for deletion">
      </span>`;
  }

  // Sets checked / disabled / tooltip of every box on screen from the selection and block state.
  function refreshBoxes() {
    document.querySelectorAll("#groups-container .cv-del-box").forEach((box) => {
      const id = Number(box.dataset.fileId);
      const gid = box.dataset.groupId;
      const wrap = box.closest(".cv-del-wrap");
      const tag = wrap.querySelector(".cv-del-tag");
      const ticked = sel.has(id);
      box.checked = ticked;
      const block = blocks.get(id);
      let off = false;
      let tip = "";
      if (block === undefined) {
        off = true;
        tip = "Checking this file…";
      } else if (block) {
        off = true;
        tip = TIP_BLOCK[block] || "Protected location";
      } else if (!ticked && copiesOf.has(gid) && (perGroup.get(gid) || 0) >= copiesOf.get(gid) - 1) {
        off = true;
        tip = TIP_KEEP;
      }
      if (running) off = true;
      box.disabled = off;
      box.classList.toggle("opacity-40", off && !ticked);
      box.classList.toggle("cursor-not-allowed", off);
      wrap.title = tip;
      tag.textContent = block ? TIP_BLOCK[block] || "Protected location" : "";
    });
  }

  async function loadBlocks(ids) {
    const need = ids.filter((id) => !blocks.has(id));
    for (let i = 0; i < need.length; i += STATUS_CHUNK) {
      const part = need.slice(i, i + STATUS_CHUNK);
      try {
        const res = await cv.invoke("get_delete_status_for", { fileIds: part });
        const got = new Set();
        res.forEach((r) => { blocks.set(Number(r.file_id), r.block || ""); got.add(Number(r.file_id)); });
        part.forEach((id) => { if (!got.has(id)) blocks.set(id, "protected_location"); });
      } catch (_) {
        part.forEach((id) => blocks.set(id, "protected_location")); // fail closed
      }
      refreshBoxes();
    }
  }

  function afterRender(groups) {
    groups.forEach((g) => copiesOf.set(String(g.id), Number(g.copies)));
    if (!enabled) { updateBar(); return; }
    refreshBoxes();
    loadBlocks(groups.flatMap((g) => g.files.map((f) => Number(f.id))));
    updateBar();
  }

  function setTick(id, gid, size, on) {
    if (on && !sel.has(id)) {
      sel.set(id, { groupId: gid, size });
      selBytes += size;
      perGroup.set(gid, (perGroup.get(gid) || 0) + 1);
    } else if (!on && sel.has(id)) {
      sel.delete(id);
      selBytes -= size;
      perGroup.set(gid, Math.max(0, (perGroup.get(gid) || 0) - 1));
    }
  }

  document.addEventListener("change", (e) => {
    const box = e.target.closest && e.target.closest(".cv-del-box");
    if (!box) return;
    const id = Number(box.dataset.fileId);
    const gid = box.dataset.groupId;
    const sizes = window.DUPLICATE_GROUPS || DUPLICATE_GROUPS;
    const g = sizes.find((x) => String(x.id) === gid);
    const size = g ? Number(g.sizeBytes) || 0 : 0;
    const left = copiesOf.has(gid) ? copiesOf.get(gid) - 1 - (perGroup.get(gid) || 0) : 1;
    if (box.checked && !sel.has(id) && left <= 0) box.checked = false; // keep-one, defensive
    setTick(id, gid, size, box.checked);
    refreshBoxes();
    updateBar();
  });

  function clearAll() {
    sel.clear();
    perGroup.clear();
    selBytes = 0;
    refreshBoxes();
    updateBar();
  }
  window.clearSelection = clearAll;

  // ---- Pop-up shell -----------------------------------------------------------------------

  let modal = null;
  let onEscape = null;
  let lastFocus = null;

  function closeModal() {
    if (modal) modal.remove();
    modal = null;
    onEscape = null;
    if (lastFocus && document.contains(lastFocus)) lastFocus.focus();
    lastFocus = null;
  }

  document.addEventListener("keydown", (e) => {
    if (!modal) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      if (onEscape) onEscape();
    } else if (e.key === "Tab") {
      const items = [...modal.querySelectorAll("button:not([disabled]), input:not([disabled]), a[href]")];
      if (!items.length) { e.preventDefault(); return; }
      const first = items[0];
      const last = items[items.length - 1];
      if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
      else if (!modal.contains(document.activeElement)) { e.preventDefault(); first.focus(); }
    }
  }, true);

  const BTN = {
    plain: "border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-md",
    primary: "bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm",
    danger: "bg-light-error text-light-on-error hover:opacity-90 font-label text-label-sm",
    dangerOutline: "border border-light-error bg-light-surface text-light-error hover:bg-light-error-container font-label text-label-sm",
  };

  // Shows one pop-up (replacing any other). `body` is a DOM node built by the caller.
  // buttons: [{ act, label, kind, disabled }]; the one named `focus` has initial focus (Cancel by default).
  function showModal({ title, icon, danger, body, buttons, focus, escape, wide }) {
    if (!modal) lastFocus = document.activeElement;
    const keepFocus = lastFocus;
    if (modal) modal.remove();
    modal = document.createElement("div");
    modal.setAttribute("role", "dialog");
    modal.setAttribute("aria-modal", "true");
    modal.className = "fixed inset-0 z-50 bg-light-on-surface/35 flex items-center justify-center p-gutter-md";
    const card = document.createElement("div");
    card.className = `w-full ${wide ? "max-w-[720px]" : "max-w-[520px]"} max-h-[calc(100vh-32px)] bg-light-surface border border-light-outline-variant rounded-md shadow-lg overflow-hidden flex flex-col`;
    const head = document.createElement("div");
    head.className = "p-gutter-lg flex items-start gap-gutter-md";
    head.innerHTML = `<div class="w-10 h-10 rounded-full ${danger ? "bg-red-50 border border-red-200 text-red-700" : "bg-light-surface-variant border border-light-outline-variant text-light-primary"} flex items-center justify-center shrink-0"><span class="material-symbols-outlined text-[22px]" aria-hidden="true">${esc(icon || "delete")}</span></div>`;
    const text = document.createElement("div");
    text.className = "flex flex-col gap-gutter-sm min-w-0 flex-1";
    const h = document.createElement("h2");
    h.className = "font-headline text-title-md text-light-on-surface";
    h.textContent = title;
    text.appendChild(h);
    if (body) text.appendChild(body);
    head.appendChild(text);
    const scroll = document.createElement("div");
    scroll.className = "overflow-y-auto min-h-0";
    scroll.appendChild(head);
    card.appendChild(scroll);
    if (buttons && buttons.length) {
      const foot = document.createElement("div");
      foot.className = "px-gutter-lg py-3.5 bg-light-surface-container-low border-t border-light-outline-variant flex flex-wrap items-center justify-end gap-gutter-sm";
      buttons.forEach((b) => {
        const el = document.createElement("button");
        el.type = "button";
        el.dataset.act = b.act;
        el.textContent = b.label;
        el.disabled = !!b.disabled;
        el.className = `h-10 px-gutter-md rounded ${BTN[b.kind || "plain"]} disabled:opacity-50 disabled:cursor-not-allowed`;
        foot.appendChild(el);
      });
      card.appendChild(foot);
    }
    modal.appendChild(card);
    document.body.appendChild(modal);
    lastFocus = keepFocus;
    onEscape = escape || null;
    const target = modal.querySelector(`button[data-act="${focus || "cancel"}"]`) || modal.querySelector("button:not([disabled])");
    if (target) target.focus();
    return card;
  }

  const para = (text, cls) => {
    const p = document.createElement("p");
    p.className = cls || "font-body text-body-md text-light-on-surface-variant";
    p.textContent = text;
    return p;
  };
  const stack = (...els) => {
    const d = document.createElement("div");
    d.className = "flex flex-col gap-gutter-sm";
    els.filter(Boolean).forEach((e) => d.appendChild(e));
    return d;
  };
  const list = (rows) => {
    const ul = document.createElement("ul");
    ul.className = "font-body text-body-md text-light-on-surface list-disc pl-5 flex flex-col gap-0.5";
    rows.forEach((r) => { const li = document.createElement("li"); li.textContent = r; ul.appendChild(li); });
    return ul;
  };
  function wire(card, handlers) {
    card.addEventListener("click", (e) => {
      const b = e.target.closest("button[data-act]");
      if (!b || b.disabled) return;
      const fn = handlers[b.dataset.act];
      if (fn) fn(b);
    });
  }
  const MSG_STALE = "These results have changed. Please reload the page and try again.";
  const BUSY_RETRY_MS = 800;
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  // Calls a delete command; one short retry if "busy" (a run that just finished may not have
  // released its slot yet).
  async function callDelete(cmd, args) {
    try {
      return await cv.invoke(cmd, args);
    } catch (e) {
      if (!e || e.code !== "busy") throw e;
      await sleep(BUSY_RETRY_MS);
      return cv.invoke(cmd, args);
    }
  }
  // Shows a failed command. The stale-snapshot error (results changed, or a scan failed or was
  // cancelled) means: reload the results. Everything else shows the backend's own message.
  function failModal(e) {
    if (e && e.code === "invalid_input" && String(e) === MSG_STALE) {
      const card = showModal({
        title: "The results have changed", icon: "refresh", danger: true,
        body: para("Nothing was deleted. These results are out of date, so please reload the results and choose the files again."),
        buttons: [{ act: "cancel", label: "Close" }, { act: "reload", label: "Reload results", kind: "primary" }],
        focus: "reload", escape: closeModal,
      });
      return wire(card, { cancel: closeModal, reload: () => location.reload() });
    }
    errorModal(String(e));
  }
  const errorModal = (message, title) => {
    const card = showModal({
      title: title || "Nothing was deleted", icon: "error", danger: true,
      body: para(message), buttons: [{ act: "cancel", label: "Close" }], escape: closeModal,
    });
    wire(card, { cancel: closeModal });
  };

  // ---- Flow: pop-up 1, preview, pop-up 2, start ---------------------------------------------

  let flowToken = 0; // a pop-up that was cancelled must not open later

  window.openDelete = function () {
    if (!enabled || running || sel.size === 0 || sel.size > MAX_FILES) return;
    const ids = [...sel.keys()];
    let bytes = 0;
    sel.forEach((v) => { bytes += v.size; });
    const card = showModal({
      title: `Delete ${files(ids.length)} (${cv.formatBytes(bytes)})?`, icon: "delete", danger: true,
      body: para("Choose what should happen to the selected copies. At least one copy of every file stays where it is."),
      buttons: [
        { act: "cancel", label: "Cancel" },
        { act: "permanent", label: "Delete permanently", kind: "dangerOutline" },
        { act: "recycle", label: "Move to Recycle Bin", kind: "primary" },
      ],
      escape: closeModal,
    });
    wire(card, {
      cancel: closeModal,
      recycle: () => preview(ids, "recycle"),
      permanent: () => preview(ids, "permanent"),
    });
  };

  async function preview(ids, mode) {
    const token = ++flowToken;
    lastMode = mode;
    leftAloneCount = 0;
    const card = showModal({
      title: "Checking files…", icon: "hourglass_top",
      body: para("Nothing is changed yet."),
      buttons: [{ act: "cancel", label: "Cancel" }], escape: () => { flowToken++; closeModal(); },
    });
    wire(card, { cancel: () => { flowToken++; closeModal(); } });
    let p;
    try {
      p = await callDelete("preview_delete", { fileIds: ids, mode });
    } catch (e) {
      if (token !== flowToken) return;
      return failModal(e);
    }
    if (token !== flowToken) return;
    popup2(ids, mode, p);
  }

  // Counts of the blocked ("left alone") files by reason text.
  function leftAlone(p) {
    const byText = new Map();
    p.blocked.forEach((b) => byText.set(b.reason_text, (byText.get(b.reason_text) || 0) + 1));
    const total = p.blocked.length;
    if (!total) return null;
    return stack(
      para(`${files(total)} will be left alone:`, "font-body text-body-md text-light-on-surface"),
      list([...byText].map(([t, c]) => `${t}: ${n(c)}`)));
  }

  function understandBox(count, onChange) {
    const label = document.createElement("label");
    label.className = "flex items-start gap-gutter-sm font-body text-body-md text-light-on-surface cursor-pointer";
    const box = document.createElement("input");
    box.type = "checkbox";
    box.className = "mt-0.5 h-5 w-5 rounded border-light-outline text-light-error focus:ring-light-error shrink-0";
    box.addEventListener("change", () => onChange(box.checked));
    const span = document.createElement("span");
    span.textContent = count === 1 ? "I understand this file cannot be recovered" : `I understand these ${n(count)} files cannot be recovered`;
    label.append(box, span);
    return label;
  }

  function popup2(ids, mode, p) {
    const rc = p.recyclable.count;
    const nb = p.no_bin.count;
    const alone = leftAlone(p);
    leftAloneCount = p.blocked.length; // counted as Skipped in the result (never sent to the backend)
    if (rc + nb === 0) {
      const card = showModal({
        title: "No files can be deleted", icon: "info",
        body: stack(para("None of the selected files can be deleted right now."), alone),
        buttons: [{ act: "cancel", label: "Close" }], escape: closeModal,
      });
      return wire(card, { cancel: closeModal });
    }
    const start = (fileIds, confirmed) => startRun(fileIds, mode, confirmed);

    if (mode === "recycle" && nb === 0) { // 2a
      const card = showModal({
        title: `Move ${files(rc)} to the Recycle Bin?`, icon: "delete",
        body: stack(para(`Total size ${cv.formatBytes(p.recyclable.bytes)}. ${rc === 1 ? "You can restore it" : "You can restore them"} from the Recycle Bin.`), alone),
        buttons: [{ act: "cancel", label: "Cancel" }, { act: "confirm", label: "Confirm", kind: "primary" }],
        escape: closeModal,
      });
      return wire(card, { cancel: closeModal, confirm: () => start(ids, []) });
    }

    if (mode === "recycle") { // 2b
      let ok = false;
      const rows = p.no_bin.by_reason.map((r) => `${NO_BIN[r.reason] || "Cannot be checked"}: ${n(r.count)}`);
      const body = stack(
        para(`${files(rc)} can go to the Recycle Bin. ${files(nb)} cannot, and would be deleted permanently:`, "font-body text-body-md text-light-on-surface"),
        list(rows),
        understandBox(nb, (v) => { ok = v; card.querySelector('button[data-act="confirm"]').disabled = !v; }),
        alone);
      const buttons = [{ act: "cancel", label: "Cancel" }];
      if (rc > 0) buttons.push({ act: "skip", label: nb === 1 ? "Skip this file" : `Skip these ${n(nb)}`, kind: "plain" });
      buttons.push({ act: "confirm", label: "Confirm", kind: "danger", disabled: true });
      const card = showModal({ title: nb === 1 ? "A file cannot go to the Recycle Bin" : "Some files cannot go to the Recycle Bin", icon: "warning", danger: true, body, buttons, escape: closeModal });
      return wire(card, {
        cancel: closeModal,
        skip: () => { const skip = new Set(p.no_bin.ids); start(ids.filter((id) => !skip.has(id)), []); },
        confirm: () => { if (ok) start(ids, p.no_bin.ids); },
      });
    }

    // 2c: permanent
    let ok = false;
    const body = stack(
      para(nb === 1 ? "This file will be deleted permanently. It will not go to the Recycle Bin and cannot be restored." : `These ${files(nb)} will be deleted permanently. They will not go to the Recycle Bin and cannot be restored.`, "font-body text-body-md text-light-on-surface"),
      para(`Total size ${cv.formatBytes(p.no_bin.bytes)}.`),
      understandBox(nb, (v) => { ok = v; card.querySelector('button[data-act="confirm"]').disabled = !v; }),
      alone);
    const card = showModal({
      title: "Delete permanently?", icon: "warning", danger: true, body,
      buttons: [{ act: "cancel", label: "Cancel" }, { act: "confirm", label: "Confirm", kind: "danger", disabled: true }],
      escape: closeModal,
    });
    // Only the files this pop-up listed (and the box confirmed) are sent. A file shown as "left
    // alone" is not in the request, so it cannot become deletable between here and the click.
    const shown = p.no_bin.ids.slice();
    wire(card, { cancel: closeModal, confirm: () => { if (ok) start(shown, shown); } });
  }

  // A second click on Confirm (or Skip) while start_delete is in flight must not send a second
  // request: it would come back "busy" and show "Nothing was deleted" over a running delete.
  let starting = false;
  async function startRun(fileIds, mode, confirmed) {
    if (starting || running) return;
    starting = true;
    if (modal) modal.querySelectorAll("button[data-act]").forEach((b) => { b.disabled = true; });
    let started;
    try {
      started = await callDelete("start_delete", { fileIds, mode, confirmedPermanentIds: confirmed });
    } catch (e) {
      return failModal(e); // no Recycle Bin session: the backend's message
    } finally {
      starting = false;
    }
    runId = started && started.run_id ? String(started.run_id) : "";
    setRunning(true);
    progress();
  }

  // ---- Running: lock, progress, stop ---------------------------------------------------------

  const footerOthers = () => document.querySelectorAll('footer [data-on-click="openNewScanModal()"], footer a[href="start_scan.html"]');

  function setRunning(on) {
    running = on;
    const menuBtn = $("app-menu-btn");
    if (menuBtn) {
      menuBtn.disabled = on;
      menuBtn.classList.toggle("opacity-50", on);
      menuBtn.classList.toggle("cursor-not-allowed", on);
      menuBtn.title = on ? "Menu is unavailable while deleting. Use Stop to stop." : "";
    }
    window.close = on ? () => askStopAndClose() : () => cv.invoke("exit_app");
    const report = $("create-report-btn");
    if (report) {
      report.disabled = on;
      report.classList.toggle("opacity-50", on);
    }
    footerOthers().forEach((el) => {
      el.classList.toggle("opacity-50", on);
      el.classList.toggle("pointer-events-none", on);
      el.setAttribute("aria-disabled", on ? "true" : "false");
    });
    refreshBoxes();
    updateBar();
  }

  function askStopAndClose() {
    if (!running) return cv.invoke("exit_app");
    const card = showModal({
      title: "Stop deleting and close?", icon: "warning", danger: true,
      body: para("The file being deleted now will finish first."),
      buttons: [{ act: "cancel", label: "Keep deleting" }, { act: "close", label: "Stop and close", kind: "danger" }],
      escape: () => { closeModal(); progress(); },
    });
    wire(card, {
      cancel: () => { closeModal(); progress(); },
      close: async () => {
        try { await cv.invoke("cancel_delete"); } catch (_) { /* the app is closing anyway */ }
        cv.invoke("exit_app");
      },
    });
  }

  window.__TAURI__.window.getCurrentWindow().onCloseRequested((e) => {
    if (!running) return;
    e.preventDefault();
    askStopAndClose();
  });

  let pollTimer = 0;
  let pollGen = 0;
  let stopping = false;
  let bar2 = null;
  let line = null;

  function progress() {
    clearTimeout(pollTimer);
    const gen = ++pollGen;
    const stopBtn = { act: "stop", label: stopping ? "Stopping…" : "Stop", kind: "plain", disabled: stopping };
    line = para("Starting…", "font-body text-body-md text-light-on-surface");
    samples = [];
    const track = document.createElement("div");
    track.className = "w-full h-2 rounded-full bg-light-surface-variant overflow-hidden";
    bar2 = document.createElement("div");
    bar2.className = "h-full bg-light-primary transition-all";
    bar2.style.width = "0%";
    track.appendChild(bar2);
    const card = showModal({
      title: "Deleting files…", icon: "delete",
      body: stack(line, track, para("Stop finishes the file being deleted now, then stops.")),
      buttons: [stopBtn], focus: "stop", escape: null,
    });
    wire(card, {
      stop: async (b) => {
        stopping = true;
        b.disabled = true;
        b.textContent = "Stopping…";
        try { await cv.invoke("cancel_delete"); } catch (_) { /* the poll shows the end */ }
      },
    });
    poll(gen);
  }

  // Time left from the rate over the last ~20 s of polls. Empty until >= 10 files and >= 3 s.
  let samples = [];
  function timeLeft(st) {
    const now = Date.now();
    samples.push({ t: now, done: st.done });
    while (samples.length > 2 && now - samples[0].t > 20000) samples.shift();
    const first = samples[0];
    const elapsed = (now - samples[0].t) / 1000;
    const total = (now - (samples.startT || (samples.startT = first.t))) / 1000;
    if (st.done < 10 || total < 3 || elapsed < 3) return "";
    const rate = (st.done - first.done) / elapsed;
    if (!(rate > 0)) return "";
    const secs = (st.total - st.done) / rate;
    if (!Number.isFinite(secs) || secs < 0) return "";
    if (secs < 60) return " · less than a minute left";
    const mins = Math.round(secs / 60);
    return ` · about ${n(mins)} min left`;
  }

  async function poll(gen) {
    let st;
    try { st = await cv.invoke("delete_status"); } catch (_) { if (gen === pollGen) pollTimer = setTimeout(() => poll(gen), 500); return; }
    if (gen !== pollGen) return;
    if (!runId || st.run_id !== runId) { // an older run's status: not ours yet
      pollTimer = setTimeout(() => poll(gen), POLL_MS);
      return;
    }
    if (!st.finished) {
      if (line) line.textContent = `Deleting files… ${n(st.done)} of ${n(st.total)}${stopping ? "" : timeLeft(st)}`;
      if (bar2) bar2.style.width = st.total ? `${Math.min(100, Math.round((st.done / st.total) * 100))}%` : "0%";
      pollTimer = setTimeout(() => poll(gen), POLL_MS);
      return;
    }
    pollGen++;
    stopping = false;
    setRunning(false);
    result(st);
  }

  // ---- Result screen -------------------------------------------------------------------------

  const LABEL = {
    recycled: "Moved to Recycle Bin",
    deleted: "Deleted permanently",
    deleted_permanently_by_windows: "Deleted permanently by Windows",
    deleted_unconfirmed: "Gone, but not confirmed as deleted",
  };

  // The last run left Deletion log.csv behind the database (open in Excel, or the folder was out
  // of reach). When the window gets focus again, the backend catches the file up.
  let logPending = false;
  window.addEventListener("focus", async () => {
    if (!logPending || running) return;
    try {
      const r = await cv.invoke("sync_deletion_log");
      if (r.status === "synced") { logPending = false; showToast("Deletion log.csv updated."); }
      else if (r.status === "nothing") logPending = false;
    } catch (_) { /* tried again at the next focus */ }
  });

  function result(st) {
    const out = st.outcomes || [];
    const count = (r) => out.filter((o) => o.result === r).length;
    const skipped = out.filter((o) => o.result === "skipped");
    const stoppedBefore = skipped.filter((o) => o.reason === "not_attempted").length;
    const otherSkipped = skipped.length - stoppedBefore + leftAloneCount;
    const byWindows = count("deleted_permanently_by_windows");
    const unconfirmed = count("deleted_unconfirmed");
    const byUser = out.length ? count("deleted") : st.deleted;
    const again = out.filter((o) => o.result === "skipped" && (o.try_again || TRY_AGAIN.has(o.reason))).map((o) => o.file_id);
    const refused = out.filter((o) => o.result === "skipped" && BIN_REFUSED.has(o.reason)).map((o) => o.file_id);

    const counts = list([
      `Moved to Recycle Bin: ${n(st.recycled)}`,
      `Deleted permanently: ${n(byUser)}`,
      ...(byWindows ? [`Deleted permanently by Windows: ${n(byWindows)}`] : []),
      ...(unconfirmed ? [`Gone, but not confirmed as deleted: ${n(unconfirmed)}`] : []),
      `Skipped: ${n(otherSkipped)}`,
      `Stopped before: ${n(stoppedBefore)}`,
    ]);
    const notices = [];
    const notice = (text) => {
      const d = document.createElement("div");
      d.className = "rounded border border-red-200 bg-red-50 text-red-700 p-gutter-sm font-body text-body-sm";
      d.textContent = text;
      notices.push(d);
    };
    if (st.halted) {
      notice(byWindows || !unconfirmed
        ? "Windows deleted a file permanently instead of moving it to the Recycle Bin. SoleCopy stopped, and the remaining files were not touched. The file is listed in Deletion log.csv."
        : "A file disappeared and could not be confirmed as deleted. SoleCopy stopped, and the remaining files were not touched. It is listed in Deletion log.csv.");
    }
    if (st.record_failed) notice("The deletion log could not be saved in SoleCopy's database, so SoleCopy stopped after that file.");
    if (st.log_message) {
      const d = document.createElement("div");
      d.className = "rounded border border-light-outline-variant bg-light-surface-container-low text-light-on-surface-variant p-gutter-sm font-body text-body-sm";
      d.textContent = st.log_message;
      notices.push(d);
    }
    logPending = !!st.log_pending;

    const rowsWrap = document.createElement("div");
    rowsWrap.className = "max-h-56 overflow-y-auto border border-light-outline-variant rounded divide-y divide-light-outline-variant";
    out.slice(0, MAX_ROWS).forEach((o) => {
      const r = document.createElement("div");
      r.className = "px-gutter-sm py-2 flex flex-col gap-0.5";
      const path = document.createElement("span");
      path.className = "font-mono text-mono-sm text-light-on-surface [overflow-wrap:anywhere]";
      path.textContent = cv.displayPath(o.path);
      const what = document.createElement("span");
      what.className = "font-body text-body-sm text-light-on-surface-variant";
      what.textContent = `${cv.formatBytes(o.size)} · ${o.result === "skipped" ? o.reason_text || "Skipped" : LABEL[o.result] || o.result}`;
      r.append(path, what);
      rowsWrap.appendChild(r);
    });
    const more = out.length > MAX_ROWS ? para("The full list is in Deletion log.csv in the scan's reports folder.", "font-body text-body-sm text-light-on-surface-variant") : null;

    const buttons = [{ act: "record", label: "Open Reports Folder" }];
    // After a deliberate Stop (not a halt or a log failure) the retry list is just the files
    // not yet tried: say "continue".
    const continuing = st.stopped && !st.halted && !st.record_failed && again.length > 0 && again.length === stoppedBefore;
    const continueLabel = again.length === 1 ? "Continue with the remaining file" : `Continue with the remaining ${n(again.length)}`;
    if (again.length) buttons.push({ act: "again", label: continuing ? continueLabel : "Try again" });
    if (refused.length) buttons.push({ act: "perm", label: refused.length === 1 ? "Delete this permanently…" : "Delete these permanently…", kind: "dangerOutline" });
    buttons.push({ act: "done", label: "Done", kind: "primary" });

    const title = st.halted ? "Deleting stopped: Windows deleted a file permanently"
      : st.record_failed ? "Deleting stopped: the deletion log could not be saved"
      : st.stopped ? "Deleting stopped" : "Deleting finished";
    const card = showModal({
      title, icon: st.halted || st.record_failed ? "warning" : "check_circle", danger: !!(st.halted || st.record_failed), wide: true,
      body: stack(...notices, counts, out.length ? rowsWrap : null, more),
      buttons, focus: "done", escape: finish, // Esc is Done, never Continue or Try again
    });
    wire(card, {
      record: async () => { try { await cv.invoke("open_reports_folder", { scan: true }); } catch (e) { showToast(String(e)); } },
      again: async () => { flowToken++; await refreshPage(); preview(again, lastMode); },
      perm: async () => { flowToken++; await refreshPage(); preview(refused, "permanent"); },
      done: finish,
    });
  }

  // The page behind the pop-ups shows the results after the run (also before a retry, so a
  // cancelled retry does not leave deleted rows, old totals and old ticks on screen).
  async function refreshPage() {
    clearAll();
    blocks.clear();
    if (window.cvResultsApi) await window.cvResultsApi.refreshAfterDelete();
    updateBar();
  }

  async function finish() {
    closeModal();
    await refreshPage();
  }

  // ---- API for results.js --------------------------------------------------------------------

  window.cvDelete = {
    boxHtml,
    afterRender,
    noGroups() { clearAll(); if (bar) bar.classList.add("hidden"); },
    async init() {
      buildBar();
      try {
        const s = await cv.invoke("get_settings");
        enabled = s.allow_file_deletion !== false;
      } catch (_) {
        enabled = false;
      }
      ready = true;
      updateBar();
    },
  };
})();
