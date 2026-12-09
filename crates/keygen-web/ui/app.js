"use strict";
(function () {
  var token = (location.hash || "").replace(/^#/, "");
  var registerRows = [];

  function $(id) { return document.getElementById(id); }

  function api(method, path, body) {
    var opts = { method: method, headers: { "X-Keygen-Token": token } };
    if (body !== undefined) {
      opts.headers["Content-Type"] = "application/json";
      opts.body = JSON.stringify(body);
    }
    return fetch(path, opts).then(function (r) {
      return r.json().catch(function () { return {}; }).then(function (data) {
        if (!r.ok) {
          var msg = data && data.error ? data.error : "Something went wrong (code " + r.status + ").";
          if (r.status === 403) { msg = "Access refused. Close this page and open the address printed in the console window again."; }
          throw new Error(msg);
        }
        return data;
      });
    }, function () {
      throw new Error("Cannot reach the Licence Console. Is its window still open?");
    });
  }

  function showError(id, msg) {
    var el = $(id);
    if (msg) { el.textContent = msg; el.hidden = false; } else { el.textContent = ""; el.hidden = true; }
  }

  // Runs fn (returns a promise) with the buttons disabled.
  function busy(buttons, fn) {
    buttons.forEach(function (b) { b.disabled = true; });
    return fn().then(function () {
      buttons.forEach(function (b) { b.disabled = false; });
    }, function () {
      buttons.forEach(function (b) { b.disabled = false; });
    });
  }

  function copyText(text, btn) {
    var done = function () {
      var old = btn.textContent;
      btn.textContent = "Copied";
      setTimeout(function () { btn.textContent = old; }, 1500);
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(done, function () { fallbackCopy(text); done(); });
    } else { fallbackCopy(text); done(); }
  }
  function fallbackCopy(text) {
    var ta = document.createElement("textarea");
    ta.value = text; document.body.appendChild(ta); ta.select();
    try { document.execCommand("copy"); } catch (e) { /* ignore */ }
    document.body.removeChild(ta);
  }

  function maskKey(k) {
    var parts = String(k).split("-");
    if (parts.length < 3) { return k; }
    return parts[0] + "-" + parts.slice(1, -1).map(function () { return "****"; }).join("-") + "-" + parts[parts.length - 1];
  }

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) { e.className = cls; }
    if (text !== undefined) { e.textContent = text; }
    return e;
  }

  function renderResult(container, data) {
    container.textContent = "";
    var card = el("div", "card");
    card.appendChild(el("h3", "", "Activation created"));
    var dl = el("dl");
    [["Organisation", data.organisation], ["Machine ID", data.machine_id], ["Licence key", maskKey(data.licence_key)], ["Licence ID", data.licence_id]].forEach(function (p) {
      dl.appendChild(el("dt", "", p[0]));
      dl.appendChild(el("dd", "", p[1]));
    });
    card.appendChild(dl);
    (data.warnings || []).forEach(function (w) { card.appendChild(el("div", "warn", w)); });
    if (data.activation_code) {
      card.appendChild(el("h3", "", "Activation code (send this to the customer)"));
      var codeBox = el("textarea");
      codeBox.readOnly = true; codeBox.rows = 6; codeBox.value = data.activation_code;
      card.appendChild(codeBox);
      var codeActions = el("div", "actions");
      var copyCode = el("button", "", "Copy activation code"); copyCode.type = "button";
      copyCode.addEventListener("click", function () { copyText(data.activation_code, copyCode); });
      codeActions.appendChild(copyCode);
      card.appendChild(codeActions);
      card.appendChild(el("p", "hint", "Or send the file instead:"));
    }
    var ta = el("textarea");
    ta.readOnly = true; ta.rows = 10; ta.value = data.response_text;
    card.appendChild(ta);
    var actions = el("div", "actions");
    var copy = el("button", "", "Copy"); copy.type = "button";
    copy.addEventListener("click", function () { copyText(data.response_text, copy); });
    var dl2 = el("button", "secondary", "Download .scresp"); dl2.type = "button";
    dl2.addEventListener("click", function () {
      var blob = new Blob([data.response_text], { type: "application/json" });
      var url = URL.createObjectURL(blob);
      var a = document.createElement("a");
      a.href = url; a.download = data.file_name;
      document.body.appendChild(a); a.click(); document.body.removeChild(a);
      setTimeout(function () { URL.revokeObjectURL(url); }, 1000);
    });
    actions.appendChild(copy); actions.appendChild(dl2);
    card.appendChild(actions);
    card.appendChild(el("p", "hint", "Send this file (or the copied text) to the customer. In SoleCopy they choose Activate and paste or open it."));
    container.appendChild(card);
  }

  function loadStatus() {
    return api("GET", "/api/status").then(function (s) {
      $("fingerprint").textContent = s.public_key_fingerprint;
      $("register-path").textContent = s.register_path;
      $("issued-count").textContent = String(s.issued_count);
      $("test-banner").hidden = !s.test_key;
    }, function (e) { showError("activate-error", e.message); });
  }

  // ---- Tabs ----
  var tabs = document.querySelectorAll(".tab");
  function selectTab(name) {
    tabs.forEach(function (t) {
      var on = t.getAttribute("data-tab") === name;
      t.classList.toggle("active", on);
      t.setAttribute("aria-selected", on ? "true" : "false");
      $("tab-" + t.getAttribute("data-tab")).hidden = !on;
    });
    if (name === "register") { loadRegister(); }
  }
  tabs.forEach(function (t) {
    t.addEventListener("click", function () { selectTab(t.getAttribute("data-tab")); });
  });

  // ---- Activate ----
  var fileInput = $("file-input");
  var drop = $("drop");
  function readFile(file) {
    if (!file) { return; }
    var reader = new FileReader();
    reader.onload = function () {
      $("request-text").value = String(reader.result);
      $("file-name").textContent = "Loaded: " + file.name;
      showError("activate-error", "");
    };
    reader.onerror = function () { showError("activate-error", "Could not read that file."); };
    reader.readAsText(file);
  }
  $("choose-file").addEventListener("click", function () { fileInput.click(); });
  fileInput.addEventListener("change", function () { readFile(fileInput.files[0]); fileInput.value = ""; });
  ["dragenter", "dragover"].forEach(function (ev) {
    drop.addEventListener(ev, function (e) { e.preventDefault(); drop.classList.add("over"); });
  });
  ["dragleave", "drop"].forEach(function (ev) {
    drop.addEventListener(ev, function (e) { e.preventDefault(); drop.classList.remove("over"); });
  });
  drop.addEventListener("drop", function (e) {
    var f = e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0];
    readFile(f);
  });

  function afterIssue() { loadStatus(); }

  var createBtn = $("create-activation");
  createBtn.addEventListener("click", function () {
    showError("activate-error", "");
    $("activate-result").textContent = "";
    var text = $("request-text").value;
    if (!text.trim()) { showError("activate-error", "Choose a .screq file or paste the request code first."); return; }
    var body = { request_text: text };
    var org = $("org-override").value.trim();
    if (org) { body.org_override = org; }
    busy([createBtn], function () {
      return api("POST", "/api/sign-request", body).then(function (d) {
        renderResult($("activate-result"), d); afterIssue();
      }, function (e) { showError("activate-error", e.message); });
    });
  });

  // ---- New key ----
  var keyBtn = $("make-key");
  keyBtn.addEventListener("click", function () {
    showError("newkey-error", "");
    busy([keyBtn], function () {
      return api("POST", "/api/new-key", {}).then(function (d) {
        $("newkey-value").textContent = d.licence_key;
        $("newkey-result").hidden = false;
      }, function (e) { showError("newkey-error", e.message); });
    });
  });
  $("copy-newkey").addEventListener("click", function () {
    copyText($("newkey-value").textContent, $("copy-newkey"));
  });

  // ---- Manual ----
  var manualBtn = $("manual-create");
  manualBtn.addEventListener("click", function () {
    showError("manual-error", "");
    $("manual-result").textContent = "";
    var body = {
      machine_id: $("manual-machine").value.trim(),
      licence_key: $("manual-key").value.trim(),
      organisation: $("manual-org").value.trim()
    };
    busy([manualBtn], function () {
      return api("POST", "/api/sign-manual", body).then(function (d) {
        renderResult($("manual-result"), d); afterIssue();
      }, function (e) { showError("manual-error", e.message); });
    });
  });

  // ---- Register ----
  function renderRegister() {
    var q = $("register-search").value.trim().toLowerCase();
    var body = $("register-body");
    body.textContent = "";
    var shown = registerRows.filter(function (r) {
      return !q || [r.issued_at_utc, r.licence_key, r.organisation_name, r.machine_id, r.licence_id].join(" ").toLowerCase().indexOf(q) !== -1;
    });
    shown.forEach(function (r) {
      var tr = document.createElement("tr");
      [[r.issued_at_utc, ""], [r.organisation_name, ""], [r.licence_key, "mono"], [r.machine_id, "mono"], [r.licence_id, "mono"]].forEach(function (c) {
        tr.appendChild(el("td", c[1], c[0]));
      });
      body.appendChild(tr);
    });
    $("register-count").textContent = shown.length + " of " + registerRows.length + " licences";
  }
  var refreshBtn = $("register-refresh");
  function loadRegister() {
    showError("register-error", "");
    return busy([refreshBtn], function () {
      return api("GET", "/api/register").then(function (d) {
        registerRows = d.rows || []; renderRegister();
      }, function (e) { showError("register-error", e.message); });
    });
  }
  refreshBtn.addEventListener("click", loadRegister);
  $("register-search").addEventListener("input", renderRegister);

  loadStatus();
})();
