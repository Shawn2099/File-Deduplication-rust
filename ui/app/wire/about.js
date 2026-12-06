// About: show the real app version.
(function () {
  if (!cv.inTauri) return;
  const el = [...document.querySelectorAll("span.font-mono")].find((s) => /^\s*1\.0\.0/.test(s.textContent));
  if (!el) return;
  const suffix = / \(Windows Desktop\)\s*$/.test(el.textContent) ? " (Windows Desktop)" : "";
  cv.invoke("app_version").then((v) => { el.textContent = v + suffix; }).catch(() => {});
})();
