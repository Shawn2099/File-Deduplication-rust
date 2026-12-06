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

  function endCard(icon, iconBox, title, text) {
    const main = document.querySelector("main");
    main.innerHTML = `
      <div class="w-full max-w-[560px] bg-light-surface border border-light-outline-variant rounded-md p-gutter-xl flex flex-col items-center text-center gap-gutter-md">
        <div class="w-12 h-12 rounded-full ${iconBox} flex items-center justify-center">
          <span class="material-symbols-outlined text-[26px]" aria-hidden="true">${icon}</span>
        </div>
        <div class="flex flex-col gap-1.5 max-w-[420px]">
          <h2 class="font-headline text-headline-md text-light-on-surface">${title}</h2>
          <p class="font-body text-body-md text-light-on-surface-variant">${text}</p>
        </div>
        <a href="start_scan.html" class="h-10 inline-flex items-center px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Start New Scan</a>
      </div>`;
    document.querySelector("footer").classList.add("hidden");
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
      return endCard("check_circle", "bg-light-secondary-container text-light-secondary",
        "No Duplicate Files Found", "Your scan is complete. No duplicate files were found in the selected locations.");
    }
    if (st.state === "failed") {
      return endCard("error", "bg-red-50 border border-red-200 text-red-700",
        "Scan Failed", cv.escapeHtml(st.error || "ClearVault CA could not complete this scan. Check your selected locations and try again."));
    }
    location.href = "start_scan.html"; // cancelled or idle
  }

  async function stop() {
    stopping = true;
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
    await cv.invoke("cancel_scan");
    cv.invoke("exit_app");
  });
  // Menu "Exit" during a scan asks first, like the window close button.
  window.close = () => openCloseScanDialog();
  // Leaving through the menu during a scan cancels it.
  document.querySelectorAll('#app-menu-dropdown a').forEach((a) => a.addEventListener("click", () => cv.invoke("cancel_scan")));

  poll();
})();
