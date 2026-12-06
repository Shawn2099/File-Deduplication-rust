// Shared glue for the Stitch pages: backend calls, window controls, small helpers.
(function () {
  const T = window.__TAURI__;
  const inTauri = !!(T && T.core);

  // Call a Rust command. In a plain browser (design preview) it rejects.
  window.cv = {
    inTauri,
    invoke(cmd, args) {
      if (!inTauri) return Promise.reject(new Error("Not running inside the app"));
      // Backend errors arrive as {code, message}. Reject with an Error whose String() is the
      // friendly message (existing `String(e)` / `${e}` callers keep working); the stable
      // code is exposed as `err.code`.
      return T.core.invoke(cmd, args || {}).catch((e) => {
        const isObj = e !== null && typeof e === "object";
        const message = isObj && "message" in e ? String(e.message) : String(e);
        const err = new Error(message);
        err.code = isObj && "code" in e ? String(e.code) : "internal";
        err.toString = () => message;
        throw err;
      });
    },
    formatBytes(n) {
      if (!n) return "0 B";
      const u = ["B", "KB", "MB", "GB", "TB"];
      let i = 0;
      while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
      return (i === 0 ? n : n.toFixed(1)) + " " + u[i];
    },
    escapeHtml(s) {
      return String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
    },
    toast(msg) {
      const t = document.getElementById("results-toast");
      if (t) {
        document.getElementById("results-toast-msg").textContent = msg;
        t.classList.remove("hidden");
        clearTimeout(window._cvToast);
        window._cvToast = setTimeout(() => t.classList.add("hidden"), 3500);
      } else {
        console.log(msg);
      }
    },
  };

  if (!inTauri) return;
  const win = T.window.getCurrentWindow();

  // The Stitch header is the real title bar: make it draggable.
  const header = document.querySelector("header");
  if (header) {
    header.setAttribute("data-tauri-drag-region", "");
    header.querySelectorAll(":scope > div:first-child, :scope > div:first-child *").forEach((el) => {
      if (!el.closest("button,a")) el.setAttribute("data-tauri-drag-region", "");
    });
  }

  const byLabel = (l) => document.querySelector(`button[aria-label="${l}"]`);
  const min = byLabel("Minimize window");
  const max = byLabel("Maximize window");
  const close = byLabel("Close window");
  if (min) min.addEventListener("click", () => win.minimize());
  if (max) max.addEventListener("click", () => win.toggleMaximize());
  // Pages with their own close handling (e.g. the scan page) set onclick themselves.
  if (close && !close.hasAttribute("onclick")) close.addEventListener("click", () => cv.invoke("exit_app"));

  // Menu "Exit" uses window.close() in the mockups.
  window.close = () => cv.invoke("exit_app");
})();
