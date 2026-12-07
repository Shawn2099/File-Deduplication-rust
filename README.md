# File-Deduplication-rust (ClearVault CA)

Windows desktop application for exact duplicate-file detection, reporting and user-confirmed deletion of selected duplicate copies (scanning is read-only; at least one copy is always kept), built for CA firms and office teams.

## Documentation & Source of Truth

- **Primary PRD:** [ClearVault_CA_Product_Requirements_Document.md](docs/prd/ClearVault_CA_Product_Requirements_Document.md)
- **PRD Addendum (UI & Decisions):** [ClearVault_CA_PRD_Addendum_UI_and_Decisions.md](docs/prd/ClearVault_CA_PRD_Addendum_UI_and_Decisions.md)
- **UI Mockups & Design System:** [docs/ui/stitch_auditclips_file_deduplication_software/](docs/ui/stitch_auditclips_file_deduplication_software/)
- **Implementation Plan:** [docs/plan/IMPLEMENTATION_PLAN.md](docs/plan/IMPLEMENTATION_PLAN.md)
- **Agent & Engineering Context:** [AGENTS.md](AGENTS.md)

## Development

```
cd ui
npm install
npm run tauri dev        # run the app
npm run tauri build      # Windows installer -> target/release/bundle/msi/
cargo test --workspace   # from the repo root
```

## Branches

- `main` — Completed phases, PRDs, and UI specs.
- `feat/phaseN-<name>` — One branch per phase of the implementation plan.
- `experiments` — Archived R&D experiments, scripts, benchmarks, and reports (`rnd/`).
