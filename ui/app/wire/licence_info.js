// Live licence data for Trial Welcome, Trial Exhausted and Licence Management.
// The trial counter appears on those pages only (PRD Addendum 3).
(function () {
  if (!cv.inTauri) return;

  const $ = (id) => document.getElementById(id);
  const setText = (id, text) => { const el = $(id); if (el) el.textContent = text; };
  const show = (id, on) => { const el = $(id); if (el) el.classList.toggle("hidden", !on); };

  // "3 Dec 2026" from an RFC 3339 timestamp; empty if it cannot be read.
  function formatDate(iso) {
    const d = new Date(iso);
    if (isNaN(d)) return "";
    return d.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
  }

  // 16 hex digits as XXXX-XXXX-XXXX-XXXX.
  function groupId(id) { return String(id || "").replace(/(.{4})(?=.)/g, "$1-"); }

  function scansText(info) {
    return `${info.scans_allowed - info.scans_used} of ${info.scans_allowed} scans remaining`;
  }

  function fillCounters(info) {
    if (info.status === "trial" || info.status === "trial_exhausted") setText("trial-counter", scansText(info));
  }

  function fillLicenceManagement(info) {
    if (!$("lic-org")) return;
    if (info.status === "licensed") {
      setText("lic-org", info.organisation || "");
      setText("lic-date", formatDate(info.activated_at_utc) || "-");
      setText("licence-id-val", groupId(info.licence_id));
      setText("lic-badge-text", "ACTIVE");
      setText("lic-status", "Active");
      return;
    }
    // Trial, trial exhausted or an invalid licence: no licence details, show the trial instead.
    const invalid = info.status === "invalid";
    const badge = $("lic-badge");
    if (badge) {
      badge.className = "inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-full bg-light-surface-variant text-light-primary font-label text-label-sm tracking-wide";
    }
    setText("lic-badge-icon", invalid ? "error" : "hourglass_top");
    setText("lic-badge-text", invalid ? "NOT VALID" : "TRIAL");
    setText("lic-org-label", "Organisation");
    setText("lic-org", "TRIAL VERSION");
    setText("lic-status", invalid ? "Licence could not be verified" : info.status === "trial" ? "Trial" : "Trial used");
    setText("lic-scans", scansText(info));
    show("lic-row-scans", true);
    ["lic-row-type", "lic-row-date", "lic-row-device", "lic-row-id"].forEach((id) => show(id, false));
    show("lic-activate", true);
    setText("lic-note", invalid
      ? "The saved licence is not valid on this computer. Activate again with the response supplied by the ClearVault team."
      : "Trial reports show \u201CTRIAL VERSION\u201D as the organisation, and results are limited to the first 50 duplicate groups. Activate a lifetime licence to remove these limits.");
  }

  cv.invoke("get_licence_info").then((info) => {
    if (!info) return;
    fillCounters(info);
    fillLicenceManagement(info);
  }).catch(() => {
    setText("lic-badge-icon", "error");
    setText("lic-badge-text", "UNKNOWN");
    setText("lic-org", "Licence details could not be read. Restart ClearVault CA and try again.");
  });

})();
