// Scanning: poll the real scan, cancel, close-during-scan, then go to results.
(function () {
  if (!cv.inTauri) return;
  clearInterval(simTimer); // stop the mockup's fake progress

  const STAGES = {
    collecting: ["Finding files in the selected locations…", "Files found"],
    comparing: ["Comparing file contents…", "Files compared in this stage"],
    finalising: ["Preparing results…", "Files compared"],
  };
  const $ = (id) => document.getElementById(id);
  const fmtTime = (ms) => {
    const s = Math.floor(ms / 1000);
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
    const mm = String(m).padStart(2, "0"), ss = String(sec).padStart(2, "0");
    return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
  };

  // No percentage is known in advance: show the moving bar.
  updateScanProgress({ percent: undefined, stage: STAGES.collecting[0] });
  $("stage-files-card").classList.remove("hidden");
  $("stage-files-label").textContent = STAGES.collecting[1];
  $("stage-files-count").textContent = "0 files";
  $("elapsed-time").textContent = "00:00";

  const btnPrimary = "h-9 px-gutter-md rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm inline-flex items-center";
  const btnSecondary = "h-9 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-sm inline-flex items-center";

  function showCard(html) {
    document.querySelector("main").innerHTML = html;
    document.querySelector("footer").classList.add("hidden");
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
  async function poll() {
    let st;
    try { st = await cv.invoke("scan_status"); } catch (e) { return setTimeout(poll, 500); }
    $("elapsed-time").textContent = fmtTime(st.elapsed_ms);
    if (st.state === "running") {
      const [text, label] = STAGES[st.stage] || STAGES.collecting;
      if (!stopping) $("scan-stage").textContent = text;
      $("stage-files-label").textContent = label;
      const total = st.stage === "collecting" ? "" : ` of ${st.files_found.toLocaleString()}`;
      $("stage-files-count").textContent = `${st.files_processed.toLocaleString()}${total} files`;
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
  // Leaving through the menu during a scan cancels it.
  document.querySelectorAll('#app-menu-dropdown a').forEach((a) => a.addEventListener("click", () => { markCancelled(); cv.invoke("cancel_scan"); }));

  poll();
})();
