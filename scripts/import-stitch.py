"""One-time import of the Stitch mockups into ui/app/ (see docs/plan/MVP_PLAN.md).

Run from the repo root:  python scripts/import-stitch.py
Pages already present in ui/app/ are NOT overwritten (they may have been edited by hand);
pass --force to overwrite everything.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "docs/ui/stitch_auditclips_file_deduplication_software/stitch_auditclips_file_deduplication_software"
OUT = ROOT / "ui/app"
FORCE = "--force" in sys.argv

# Stitch link names -> our page files
LINKS = {
    "StartScan": "start_scan",
    "ScanProgress": "scan_progress",
    "ScanResults": "scan_results",
    "ScanHistory": "scan_history",
    "Settings": "settings",
    "SettingsAppearance": "settings_appearance",
    "SettingsDiagnostics": "settings_diagnostics",
    "SettingsScanPerformance": "settings_scan_performance",
    "SettingsReportPreferences": "settings_report_preferences",
    "LicenceActive": "licence_management",
    "LicenceActivate": "activate_lifetime_licence",
    "OfflineActivation": "activate_lifetime_licence",
    "AboutClearVault": "about_clearvault",
    "TrialWelcome": "trial_welcome",
}

# Pages removed by Beta 3 C2 (one-page activation); do not recreate them on a re-run.
SKIP = {"offline_activation", "dialog_activation_request_ready", "dialog_activation_successful",
        "dialog_invalid_activation_response", "dialog_invalid_licence_key",
        "dialog_licence_already_activated", "dialog_no_internet_connection"}

WINDOW_DROP = {
    "max-w-[1160px]", "h-[860px]", "max-h-[calc(1024px-3rem)]", "min-h-[680px]",
    "rounded-md", "shadow-sm", "border", "border-light-outline-variant",
}


def link(m: re.Match) -> str:
    name = m.group(2)
    return f"{LINKS[name]}.html" if name in LINKS else m.group(0)


def convert(html: str) -> str:
    # Local Tailwind and icon font instead of CDNs (works offline).
    html = re.sub(r'<script src="https://cdn\.tailwindcss\.com[^"]*"></script>',
                  '<script src="vendor/tailwind.js"></script>', html)
    html = re.sub(r'<link href="https://fonts\.googleapis\.com/css2\?family=Open\+Sans[^"]*" rel="stylesheet">\s*', "", html)
    html = re.sub(r'<link href="https://fonts\.googleapis\.com/css2\?family=Material\+Symbols[^"]*" rel="stylesheet">',
                  '<link href="vendor/material-symbols.css" rel="stylesheet">\n  <link href="app.css" rel="stylesheet">', html)
    # Segoe UI everywhere (PRD 12.2).
    html = html.replace('[\'"Open Sans"\', \'sans-serif\']', '[\'"Segoe UI"\', \'system-ui\', \'sans-serif\']')
    html = html.replace('[\'"Source Code Pro"\', \'monospace\']', '[\'"Segoe UI"\', \'system-ui\', \'sans-serif\']')
    # Links between screens.
    html = re.sub(r'(\.\./[a-z-]+/)?([A-Za-z]+)\.html', link, html)

    # Fill the app window instead of drawing a window inside the page.
    def wrapper(m: re.Match) -> str:
        return '<div class="h-screen flex bg-light-background">'
    html = re.sub(r'<div class="min-h-\[1024px\][^"]*"[^>]*data-stitch-vh="min-h-\[1024px\]===min-h-screen">', wrapper, html, count=1)

    def window(m: re.Match) -> str:
        classes = [c for c in m.group(1).split() if c not in WINDOW_DROP]
        return '<div class="h-screen ' + " ".join(classes) + '">'
    html = re.sub(r'<div class="(w-full max-w-\[1160px\][^"]*)"\s*data-stitch-vh="[^"]*">', window, html, count=1)

    # Shared behaviour (window controls, backend helper).
    html = html.replace("</body>", '  <script src="app.js"></script>\n</body>', 1)
    return html


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for page in sorted(SRC.iterdir()):
        src = page / "code.html"
        if page.name in SKIP or not src.exists():
            continue
        dest = OUT / f"{page.name}.html"
        if dest.exists() and not FORCE:
            print(f"skip (exists): {dest.name}")
            continue
        dest.write_text(convert(src.read_text(encoding="utf-8")), encoding="utf-8", newline="\n")
        print(f"wrote {dest.name}")


if __name__ == "__main__":
    main()
