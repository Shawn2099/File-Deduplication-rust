# Notes for beta testers (internal; not for customers)

## Moving from ClearVault CA or an earlier beta
- The SoleCopy installer replaces ClearVault CA automatically. It has the same upgrade code and runs as a major upgrade. Uninstalling ClearVault CA first is not needed. If the old version is still listed in Windows Settings > Apps afterwards, uninstall it by hand and tell us.
- SoleCopy does not carry over old settings, saved results or licences.
- A licence issued for ClearVault CA does not work in SoleCopy. You need a new licence (keys start `SC-`).
- A licence activated on a 0.9.x SoleCopy beta stays valid after updating to 1.0.

## Reporting problems
- Send a screenshot and, if possible, a diagnostic log ZIP: Settings > Diagnostics > turn on **Enable Diagnostic Logging**, repeat the problem, then **Export Diagnostic Logs**.
- If you see a random file dialog open on its own, please report it with a screenshot. We could not reproduce it in the beta.
