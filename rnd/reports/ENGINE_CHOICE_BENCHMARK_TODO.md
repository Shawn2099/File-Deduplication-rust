# Engine-choice benchmark plan

## Completed ad hoc comparisons

1. **Small files, 20K:** four runs per engine on one generated 20,000 × 4 KiB corpus, 100 exact groups, BLAKE3, four threads, engine caches disabled. All eight runs matched SHA-256 ground truth and the corpus remained unchanged. Three warm repeats per engine are recorded in `experiments/61-engine-resource-benchmark/run-20261130-20k/benchmark-summary.json`.

2. **Small files, 100K:** one run per engine on 100,000 × 4 KiB files and 500 exact groups. Both matched SHA-256 ground truth; post-run verification confirmed all inputs unchanged. FClones ran first (105.472 s); Czkawka second (12.911 s). The order/cache effect and missing FClones exit-code capture make this descriptive only. Details: `experiments/62-engine-choice-100k/run-20261130-100k/`.

3. **Large files, 4 GiB:** one pair of 2 GiB generated duplicates. Both runs returned exit code 0 and matched ground truth. Czkawka took 3.038 s; FClones 2.908 s. Pre-scan SHA verification likely warmed Windows' file cache; these are not cold-storage performance results. Details: `experiments/63-engine-choice-4g/run-20261130-4g/`.

## CA-firm correctness and scenario coverage

4. **Existing generated corpora:** both engines matched SHA-256 ground truth on the 121-file edge corpus and 3,445-file CA multinational corpus; all inputs remained unchanged. Details: `experiments/64-ca-corpus-correctness/run-20261130/`.

5. **Multilingual/deep CA fixture:** both engines matched all five expected groups across Devanagari, Tamil, Arabic and Chinese names, a 562-character path, empty files, repeated temporary/back-up files, and same-size negative controls. Details: `experiments/65-ca-multilingual-deep-paths/run-20261130/`.

6. **Access restrictions:** true ACL-denied and locked-file cases remain unverified. Experiment 09's deny ACL did not block reads; prepared ACL/locked harnesses require the formal suite gate, and ACL comparison also needs elevated and standard tokens. Coverage gaps are listed in `reports/CA_FIRM_VALIDATION_GAPS.md`.

## Gate before pending suite runs

7. **Complete the test-build plan.** `AGENTS.md` says not to execute newly prepared suite tests until the planned suite is complete. The matrix identifies the generated C:-scope resolver contract harness as the next build task; product-level Phase 6/7 execution also awaits an application. User authorization to run the benchmarks is recorded in this conversation. The ad hoc direct-wrapper scans above did not invoke the pending PowerShell suite harnesses.

## Pending, in order after the gate

8. **Formal experiment 39:** run the 100K small-file suite harness, then run FClones against the same retained generated corpus; independently verify all 500 duplicate groups and resource measurements.

9. **Formal experiment 40:** run the 4 GiB suite harness for each engine after checking the free-space reserve; validate complete SHA-256 ground truth.

10. **Formal experiment 41:** run the randomized cache/thread matrix with warm primes; compare medians and spread. This is the strongest planned resource comparison.

11. **Optional storage-specific cases (32/44):** run only if the host exposes distinct, confidently mapped eligible devices; otherwise record NOT_AVAILABLE.

## Run cadence

For each long scan, launch one engine at a time, preserve output, wait five minutes before the first progress check, then check every five minutes until completion. Do not start the next engine while the current process is active. Keep outputs outside each generated corpus.

## Current status

Ad hoc steps 1–6 are complete except that access-restriction behavior is explicitly still unverified. The formal suite-build gate remains open, so pending suite steps 8–11 have not been launched.
