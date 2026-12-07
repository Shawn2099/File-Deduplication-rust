// About: show the real app version.
(function () {
  if (!cv.inTauri) return;
  const el = [...document.querySelectorAll("span.font-mono")].find((s) => /^\s*1\.0\.0/.test(s.textContent));
  if (!el) return;
  const suffix = / \(Windows Desktop\)\s*$/.test(el.textContent) ? " (Windows Desktop)" : "";
  cv.invoke("app_version").then((v) => { el.textContent = v + suffix; }).catch(() => {});
})();

// About: load the full third-party notices into the licences dialog.
(function () {
  const el = document.getElementById("third-party-text");
  if (!el) return;
  fetch("third_party_notices.txt")
    .then((r) => r.text())
    .then((t) => { el.textContent = t; })
    .catch(() => { el.textContent = "The notices are in THIRD_PARTY_NOTICES.md in the ClearVault CA program folder."; });
})();
