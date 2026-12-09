// Shared glue for the Stitch pages: backend calls, window controls, small helpers.
(function () {
  const T = window.__TAURI__;
  const inTauri = !!(T && T.core);

  // This is an app, not a browser: hide the browser's right-click menu (Back, Refresh, Print,
  // Save as…) and block its navigation/reload/print shortcuts and the mouse back/forward
  // buttons, which could leave a page mid-scan. Text boxes keep their Cut/Copy/Paste menu.
  // Our own menus (e.g. the results row menu) still open: they listen on their elements.
  if (inTauri) {
    const editable = (el) => el && el.closest && el.closest("input, textarea, [contenteditable='true']");
    document.addEventListener("contextmenu", (e) => { if (!editable(e.target)) e.preventDefault(); });
    document.addEventListener("keydown", (e) => {
      const k = (e.key || "").toLowerCase();
      const ctrl = e.ctrlKey || e.metaKey;
      const block =
        k === "f5" || k === "f3" || k === "f7" || k === "f12" || k === "browserback" || k === "browserforward" || k === "browserrefresh" ||
        (e.altKey && (k === "arrowleft" || k === "arrowright" || k === "home")) ||
        (ctrl && ["r", "p", "s", "u", "f", "g", "j", "h", "n", "t", "o", "l", "+", "=", "-", "0"].includes(k)) ||
        (ctrl && e.shiftKey && ["i", "j", "c", "r", "delete"].includes(k));
      if (block) { e.preventDefault(); e.stopPropagation(); }
    }, true);
    const noNavButtons = (e) => { if (e.button === 3 || e.button === 4) e.preventDefault(); };
    window.addEventListener("mouseup", noNavButtons, true);
    window.addEventListener("mousedown", noNavButtons, true);
    // Ctrl + mouse wheel would zoom the whole window.
    window.addEventListener("wheel", (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });
  }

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
    // Display and copy only, never sent back to the backend: drops the verbatim prefix that
    // Windows paths over 260 characters carry (UNC form becomes \\server\share, drive form C:\).
    displayPath(p) {
      const s = String(p);
      if (/^\\\\\?\\UNC\\/i.test(s)) return "\\" + s.slice(7);
      if (/^\\\\\?\\[A-Za-z]:\\/.test(s)) return s.slice(4);
      return s;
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
    // A small modal: dialog({ title, message, icon, buttons: [{ value, label, primary }], focus })
    // resolves with the clicked button's value, or null for Escape. `focus` is the value of the
    // button that gets focus (the safe one). Text is set with textContent only.
    dialog({ title, message, icon = "info", buttons, focus }) {
      return new Promise((resolve) => {
        const wrap = document.createElement("div");
        wrap.setAttribute("role", "dialog");
        wrap.setAttribute("aria-modal", "true");
        wrap.className = "fixed inset-0 z-50 bg-light-on-surface/35 flex items-center justify-center p-gutter-md";
        wrap.innerHTML = `
          <div class="w-full max-w-[500px] bg-light-surface border border-light-outline-variant rounded-md shadow-lg overflow-hidden flex flex-col">
            <div class="p-gutter-lg flex items-start gap-gutter-md">
              <div class="w-10 h-10 rounded-full bg-light-surface-variant border border-light-outline-variant text-light-primary flex items-center justify-center shrink-0">
                <span class="material-symbols-outlined text-[22px]" aria-hidden="true"></span>
              </div>
              <div class="flex flex-col gap-1.5 min-w-0">
                <h2 class="font-headline text-title-md text-light-on-surface"></h2>
                <p class="font-body text-body-md text-light-on-surface-variant [overflow-wrap:anywhere]"></p>
              </div>
            </div>
            <div class="px-gutter-lg py-3.5 bg-light-surface-container-low border-t border-light-outline-variant flex flex-wrap items-center justify-end gap-gutter-sm"></div>
          </div>`;
        wrap.querySelector(".material-symbols-outlined").textContent = icon;
        wrap.querySelector("h2").textContent = title;
        wrap.querySelector("p").textContent = message;
        const row = wrap.lastElementChild.lastElementChild;
        const onKey = (e) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); done(null); } };
        const done = (v) => {
          wrap.remove();
          document.removeEventListener("keydown", onKey, true);
          resolve(v);
        };
        let toFocus = null;
        buttons.forEach((b) => {
          const el = document.createElement("button");
          el.type = "button";
          el.textContent = b.label;
          el.className = b.primary
            ? "h-10 px-gutter-lg rounded bg-light-primary text-light-on-primary hover:bg-light-primary-container font-label text-label-sm"
            : "h-10 px-gutter-md rounded border border-light-outline-variant bg-light-surface text-light-on-surface hover:bg-light-surface-container font-body text-body-md";
          el.addEventListener("click", () => done(b.value));
          row.appendChild(el);
          if (b.value === focus) toFocus = el;
        });
        document.addEventListener("keydown", onKey, true);
        document.body.appendChild(wrap);
        (toFocus || row.lastElementChild).focus();
      });
    },
    // Asks for a folder and returns what check_report_folder says about `<picked>\SoleCopy Reports`
    // ({ path, writable, problem_text, in_cloud }), or null when nothing was picked.
    async pickReportFolder() {
      const picked = ((await this.invoke("pick_folders", { title: "Choose where to save reports" })) || [])[0];
      if (!picked) return null;
      const base = picked.replace(/[\\/]+$/, "");
      const path = /(^|[\\/])SoleCopy Reports$/i.test(base) ? base : `${base}\\SoleCopy Reports`;
      return this.invoke("check_report_folder", { path });
    },
    // Saves the reports-folder choice with the other stored settings.
    async saveReportFolder(path, cloudOk) {
      const s = await this.invoke("get_settings");
      s.report_folder = path;
      s.report_folder_cloud_ok = !!cloudOk;
      await this.invoke("save_settings", { settings: s });
    },
    // After reports were saved in a folder the user picked because the usual one was unreachable:
    // ask whether to keep using it. Saves it as the reports folder only on "Use for all reports".
    async offerReportFolder(folder) {
      const c = await this.dialog({
        title: "Use this folder for reports?",
        message: "Use this folder for reports from now on?",
        icon: "info",
        buttons: [
          { value: "once", label: "Just this time" },
          { value: "all", label: "Use for all reports", primary: true },
        ],
        focus: "all",
      });
      if (c !== "all") return false;
      try {
        await this.saveReportFolder(folder, false);
        return true;
      } catch (e) {
        this.toast((e && e.message) || "Could not save the reports folder.");
        return false;
      }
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

  // ---- data-on-<event> delegation (replaces inline on...= attributes; CSP forbids those) ----
  // An element carries e.g. data-on-click="toggleGroup('g1'); showToast('x')". One capture-phase
  // listener per event type finds the elements (target and ancestors, like bubbling did) and runs
  // each call. No eval: the text is parsed as `name(args)` calls with literal args only.
  // Capture keeps the old order: element handlers ran before bubbling document listeners.
  // Functions are looked up on window at event time, so wire/*.js overrides (and window.close) work.
  const splitTop = (text, sep) => {
    const out = [];
    let cur = "", q = null;
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (q) {
        cur += c;
        if (c === "\\" && i + 1 < text.length) cur += text[++i];
        else if (c === q) q = null;
      } else if (c === "'" || c === '"') { q = c; cur += c; }
      else if (c === sep) { out.push(cur); cur = ""; }
      else cur += c;
    }
    out.push(cur);
    return out.map((x) => x.trim()).filter((x) => x !== "");
  };
  const parseArg = (a, el, ev) => {
    if (a === "this") return el;
    if (a === "event") return ev;
    if (a === "true") return true;
    if (a === "false") return false;
    if (a === "null") return null;
    if (/^-?\d+(\.\d+)?$/.test(a)) return Number(a);
    const m = /^(['"])([\s\S]*)\1$/.exec(a);
    if (m) return m[2].replace(/\\(.)/g, "$1");
    throw new Error("unsupported argument: " + a);
  };
  const runActions = (text, el, ev) => {
    for (const call of splitTop(text, ";")) {
      try {
        const m = /^(?:window\.)?([A-Za-z_$][\w$]*)\s*\(([\s\S]*)\)$/.exec(call);
        if (!m) throw new Error("unsupported call: " + call);
        const fn = window[m[1]];
        if (typeof fn !== "function") throw new Error("no such function: " + m[1]);
        // Inline handlers called plain functions with this = window; the element is passed as an argument.
        fn.apply(window, splitTop(m[2], ",").map((a) => parseArg(a, el, ev)));
      } catch (err) {
        console.error("data-on handler failed:", err);
      }
    }
  };
  ["click", "change", "input", "dblclick", "contextmenu"].forEach((type) => {
    const attr = "data-on-" + type;
    document.addEventListener(type, (ev) => {
      for (let el = ev.target; el && el.nodeType === 1; el = el.parentElement) {
        if (el.hasAttribute(attr)) {
          runActions(el.getAttribute(attr), el, ev);
          if (ev.cancelBubble) break;
        }
      }
    }, true);
  });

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
  // Pages with their own close handling (e.g. the scan page) set data-on-click themselves.
  if (close && !close.hasAttribute("data-on-click")) close.addEventListener("click", () => cv.invoke("exit_app"));

  // Menu "Exit" uses window.close() in the mockups.
  window.close = () => cv.invoke("exit_app");
})();
