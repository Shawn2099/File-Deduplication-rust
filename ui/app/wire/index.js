// Launch routing (PRD Addendum 3): trial -> Trial Welcome every launch; trial used up ->
// Trial Exhausted; licensed -> straight to Select Locations (start_scan.html).
(function () {
  const go = (page) => location.replace(page);
  if (!cv.inTauri) { go("trial_welcome.html"); return; }
  cv.invoke("get_licence_info").then((info) => {
    switch (info && info.status) {
      case "licensed": go("start_scan.html"); break;
      case "trial_exhausted":
      case "invalid": go("trial_exhausted.html"); break;
      default: go("trial_welcome.html");
    }
  }).catch(() => go("trial_welcome.html"));
})();
