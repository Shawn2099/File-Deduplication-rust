// About: show the real app version.
(function () {
  if (!cv.inTauri) return;
  const el = document.getElementById("app-version");
  if (!el) return;
  cv.invoke("app_version").then((v) => { el.textContent = v + " (Windows Desktop)"; }).catch(() => {});
})();

// About: load the full third-party notices into the licences dialog.
(function () {
  const el = document.getElementById("third-party-text");
  if (!el) return;
  fetch("third_party_notices.txt")
    .then((r) => r.text())
    .then((t) => { el.textContent = t; })
    .catch(() => { el.textContent = "The notices are in THIRD_PARTY_NOTICES.txt in the ClearVault CA program folder."; });
})();
