// Scanning: poll the real scan, cancel, close-during-scan, then go to results.
(function () {
  if (!cv.inTauri) return;

  const $ = (id) => document.getElementById(id);
  const fmtTime = (ms) => {
    const s = Math.floor(ms / 1000);
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
    const mm = String(m).padStart(2, "0"), ss = String(sec).padStart(2, "0");
    return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
  };

  // Step 1 has no known total: show the moving bar.
  updateScanProgress({ percent: undefined, stage: "Finding files in the selected locations…" });
  $("stage-files-card").classList.remove("hidden");
  $("stage-files-label").textContent = "Files found";
  $("stage-files-count").textContent = "0 files";
  $("elapsed-time").textContent = "00:00";

  const btnPrimary = "h-9 px-gutter-md rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm inline-flex items-center";
  const btnSecondary = "h-9 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-sm inline-flex items-center";

  function showCard(html) {
    document.querySelector("main").innerHTML = html;
    document.querySelector("footer").classList.add("hidden");
    lockMenu(false);
  }

  // state_no_duplicate_files_found
  function noDuplicatesCard() {
    showCard(`
      <div class="w-full max-w-[560px] bg-light-surface border border-light-outline-variant rounded-md p-gutter-xl flex flex-col items-center text-center gap-gutter-md">
        <div class="w-12 h-12 rounded-full bg-light-secondary-container text-light-secondary flex items-center justify-center">
          <span class="material-symbols-outlined text-[26px]" aria-hidden="true">check_circle</span>
        </div>
        <div class="flex flex-col gap-1.5 max-w-[420px]">
          <h2 class="font-headline text-headline-md text-light-on-surface">No Duplicate Files Found</h2>
          <p class="font-body text-body-md text-light-on-surface-variant">Your scan is complete. No duplicate files were found in the selected locations.</p>
        </div>
        <a href="start_scan.html" class="h-10 inline-flex items-center px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Start New Scan</a>
      </div>`);
  }

  // Failure states by reason_code: state_drive_disconnected, state_folder_cannot_be_accessed and
  // state_scan_failed. The paragraph is the backend's friendly message.
  const FAILURES = {
    drive_disconnected: {
      icon: "usb_off", tone: "red", title: "Drive Disconnected During Scanning",
      fallback: "A drive or network location became unavailable while scanning. Reconnect the drive and start the scan again.",
      actions: [[btnPrimary, "start_scan.html", "Return to Start Scan"]],
    },
    folder_not_accessible: {
      icon: "folder_off", tone: "amber", title: "Selected Folder Cannot Be Accessed",
      fallback: "ClearVault CA does not have permission to open this folder, or the folder is no longer available. Choose another folder or check Windows folder permissions.",
      actions: [[btnPrimary, "start_scan.html", "Choose Another Folder"]],
    },
    failed: {
      icon: "error", tone: "red", title: "Scan Failed",
      fallback: "ClearVault CA could not complete this scan. Check your selected locations and try again.",
      actions: [[btnPrimary, "start_scan.html", "Try Again"], [btnSecondary, "settings_diagnostics.html", "View Diagnostics"]],
    },
  };

  function failureCard(reasonCode, message) {
    const f = FAILURES[reasonCode] || FAILURES.failed;
    const red = f.tone === "red";
    const border = red ? "border-red-200" : "border-light-outline-variant";
    const badge = red ? "bg-red-50 border border-red-200 text-red-700" : "bg-amber-50 border border-amber-200 text-amber-700";
    showCard(`
      <div class="w-full max-w-[560px] bg-light-surface border ${border} rounded-md p-gutter-lg flex items-start gap-gutter-md">
        <div class="w-10 h-10 rounded-full ${badge} flex items-center justify-center shrink-0">
          <span class="material-symbols-outlined text-[22px]" aria-hidden="true">${f.icon}</span>
        </div>
        <div class="flex-1 flex flex-col gap-gutter-sm">
          <div class="flex flex-col gap-1">
            <h2 class="font-headline text-title-md text-light-on-surface">${f.title}</h2>
            <p class="font-body text-body-md text-light-on-surface-variant">${cv.escapeHtml(message || f.fallback)}</p>
          </div>
          <div class="flex flex-wrap items-center gap-gutter-sm pt-1">
            ${f.actions.map(([cls, href, label]) => `<a href="${href}" class="${cls}">${label}</a>`).join("")}
          </div>
        </div>
      </div>`);
  }

  let stopping = false;
  // The step only rises and the bar never moves back, even if a poll arrives late.
  let shownStep = 0, shownPercent = 0;
  // Time left (steps 3-4 only): from the pace within the step, smoothed, and shown only
  // while the recent estimates agree with each other.
  let etaStep = 0, etaStart = 0, etaSmooth = null, etaRecent = [], etaLast = 0, etaText = "";
  function etaFor(st, percent) {
    if (st.step !== etaStep) { etaStep = st.step; etaStart = st.elapsed_ms; etaSmooth = null; etaRecent = []; etaText = ""; }
    const inStep = st.elapsed_ms - etaStart;
    if ((st.step !== 3 && st.step !== 4) || inStep < 15000 || percent < 5 || percent >= 99) return "";
    if (st.elapsed_ms - etaLast < 1000) return etaText;
    etaLast = st.elapsed_ms;
    const left = (inStep * (100 - percent)) / percent / 1000; // seconds
    etaSmooth = etaSmooth === null ? left : etaSmooth * 0.8 + left * 0.2;
    etaRecent.push(etaSmooth);
    if (etaRecent.length > 8) etaRecent.shift();
    const lo = Math.min(...etaRecent), hi = Math.max(...etaRecent);
    if (etaRecent.length < 5 || hi > lo * 1.5 + 30) return (etaText = "");
    const min = Math.max(1, Math.round(etaSmooth / 60));
    return (etaText = etaSmooth < 60 ? "About a minute left in this step" : `About ${min} min left in this step`);
  }

  function showStep(st) {
    if (!(st.step >= shownStep)) return; // stale
    if (st.step > shownStep) { shownStep = st.step; shownPercent = 0; }
    const determinate = typeof st.step_percent === "number";
    if (determinate) shownPercent = Math.max(shownPercent, st.step_percent);
    $("scan-step").textContent = `Step ${st.step} of ${st.step_count} · ${st.step_label}`;
    updateScanProgress({ percent: determinate ? shownPercent : undefined });
    $("stage-files-card").classList.remove("hidden"); // the page helper hides it without an "X of Y" pair
    if (!stopping) $("scan-stage").textContent = st.step === 1 ? "Finding files in the selected locations…" : `${st.step_label}…`;
    $("stage-files-label").textContent = st.step === 1 ? "Files found" : "Files checked in this step";
    const of = st.step === 1 || !st.count_total ? "" : ` of ${st.count_total.toLocaleString("en-IN")}`;
    $("stage-files-count").textContent = `${st.count.toLocaleString("en-IN")}${of} files`;
    const eta = etaFor(st, shownPercent);
    const etaEl = $("eta-text");
    etaEl.textContent = eta;
    etaEl.classList.toggle("hidden", !eta);
  }

  async function poll() {
    let st;
    try { st = await cv.invoke("scan_status"); } catch (e) { return setTimeout(poll, 500); }
    $("elapsed-time").textContent = fmtTime(st.elapsed_ms);
    if (st.state === "running") {
      showStep(st);
      return setTimeout(poll, 300);
    }
    if (st.state === "completed") {
      if (st.has_duplicates) { location.href = "scan_results.html"; return; }
      return noDuplicatesCard();
    }
    if (st.state === "failed") {
      return failureCard(st.reason_code, st.error);
    }
    location.href = "start_scan.html"; // cancelled or idle
  }

  // start_scan.html's launch check must not bounce back here while a cancelled scan finishes stopping.
  const markCancelled = () => { try { sessionStorage.setItem("cvCancelledAt", String(Date.now())); } catch (_) {} };

  async function stop() {
    stopping = true;
    markCancelled();
    closeCancelDialog();
    $("scan-stage").textContent = "Stopping the scan…";
    await cv.invoke("cancel_scan");
  }

  // "Cancel Scan" in the cancel dialog.
  document.querySelector('#cancel-dialog a[href="start_scan.html"]').addEventListener("click", (e) => {
    e.preventDefault();
    stop();
  });
  // "Close Application" in the close-during-scan dialog.
  document.querySelector('#close-scan-dialog a[href="start_scan.html"]').addEventListener("click", async (e) => {
    e.preventDefault();
    markCancelled();
    await cv.invoke("cancel_scan");
    cv.invoke("exit_app");
  });
  // Menu "Exit" during a scan asks first, like the window close button.
  window.close = () => openCloseScanDialog();
  // Alt+F4 or closing from the taskbar asks the same question while the scan runs.
  let scanRunning = true;
  if (cv.inTauri) {
    window.__TAURI__.window.getCurrentWindow().onCloseRequested((e) => {
      if (!scanRunning) return;
      e.preventDefault();
      openCloseScanDialog();
    });
  }
  // The menu is locked while a scan runs: use Cancel Scan to stop it. It unlocks when the
  // scan ends (results, no-duplicates or failure card).
  const menuBtn = $("app-menu-btn");
  function lockMenu(locked) {
    scanRunning = locked;
    // While scanning, closing asks first; once the scan has ended, closing exits normally.
    window.close = locked ? () => openCloseScanDialog() : () => cv.invoke("exit_app");
    if (!menuBtn) return;
    menuBtn.disabled = locked;
    menuBtn.classList.toggle("opacity-50", locked);
    menuBtn.classList.toggle("cursor-not-allowed", locked);
    menuBtn.title = locked ? "Menu is unavailable while scanning. Use Cancel Scan to stop." : "";
  }
  lockMenu(true);

  poll();
})();
