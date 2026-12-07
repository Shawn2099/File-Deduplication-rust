// First screen after launch (Trial Welcome and Select Locations): one-shot notices from
// get_app_state. The backend clears each notice flag when it is read, so they show once.
(function () {
  if (!cv.inTauri) return;

  // Launch notices use their own toast (the page's showToast hides after a few seconds, too
  // short to read these). It stays up for 10 s, or until dismissed; `sticky` keeps it up
  // until dismissed.
  const TOAST_MS = 10000;
  function toast(msg, sticky) {
    let t = document.getElementById("launch-toast");
    if (!t) {
      t = document.createElement("div");
      t.id = "launch-toast";
      t.setAttribute("role", "status");
      t.className = "hidden fixed bottom-6 left-1/2 -translate-x-1/2 z-50 max-w-[560px] bg-light-inverse-surface text-light-inverse-on-surface px-gutter-md py-3 rounded-md shadow-lg flex items-center gap-gutter-sm";
      t.innerHTML = '<span class="material-symbols-outlined text-[18px] text-light-inverse-primary" aria-hidden="true">info</span><span class="font-body text-body-sm flex-1"></span><button type="button" aria-label="Dismiss" class="material-symbols-outlined text-[18px] shrink-0">close</button>';
      t.lastElementChild.addEventListener("click", () => {
        clearTimeout(window._cvLaunchToast);
        t.classList.add("hidden");
      });
      document.body.appendChild(t);
    }
    t.children[1].textContent = msg;
    t.classList.remove("hidden");
    clearTimeout(window._cvLaunchToast);
    if (!sticky) window._cvLaunchToast = setTimeout(() => t.classList.add("hidden"), TOAST_MS);
  }

  // state_scan_interrupted, shown once above the page content.
  function showInterrupted() {
    const host = document.querySelector("main > div");
    if (!host) return;
    const card = document.createElement("section");
    card.id = "interrupted-notice";
    card.setAttribute("role", "status");
    card.className = "w-full bg-light-surface border border-light-outline-variant rounded-md p-gutter-lg flex items-start gap-gutter-md";
    card.innerHTML = `
      <div class="w-10 h-10 rounded-full bg-amber-50 border border-amber-200 text-amber-700 flex items-center justify-center shrink-0">
        <span class="material-symbols-outlined text-[22px]" aria-hidden="true">pause_circle</span>
      </div>
      <div class="flex-1 flex flex-col gap-gutter-sm">
        <div class="flex flex-col gap-1">
          <h2 class="font-headline text-title-md text-light-on-surface">Scan Interrupted</h2>
          <p class="font-body text-body-md text-light-on-surface-variant">The last scan was stopped before it finished. Your files were not changed, and any previous completed results remain saved.</p>
        </div>
        <div class="flex flex-wrap items-center gap-gutter-sm pt-1">
          <button type="button" id="interrupted-dismiss" class="h-9 px-gutter-md rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm">Dismiss</button>
        </div>
      </div>`;
    host.insertBefore(card, host.firstChild);
    document.getElementById("interrupted-dismiss").addEventListener("click", () => card.remove());
  }

  cv.invoke("get_app_state").then((s) => {
    if (!s) return;
    // The window was reloaded while a scan runs: go back to its progress.
    // (Not right after the user cancelled: the scan may still be stopping.)
    let justCancelled = false;
    try { justCancelled = Date.now() - Number(sessionStorage.getItem("cvCancelledAt") || 0) < 15000; } catch (_) {}
    if (s.scan_running && !justCancelled) { location.replace("scan_progress.html"); return; }
    if (s.interrupted_previous) showInterrupted();
    const notes = [];
    if (s.settings_recovered) notes.push("Your settings could not be read, so the defaults were restored.");
    if (s.snapshot_recovered) notes.push("Your previous scan results could not be read and were reset.");
    // Not one-shot: reported on every launch while the results database cannot be opened.
    if (s.persistence_unavailable) notes.push("Scan results can't be saved on this computer right now. Restart ClearVault CA; if this keeps happening, contact support.");
    if (notes.length) toast(notes.join(" "), !!s.persistence_unavailable);
  }).catch(() => { /* notices are optional: never block the page */ });
})();
