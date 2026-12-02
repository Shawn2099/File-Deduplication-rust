# Experiment 03 — Multiple roots and volume limits

This experiment does **not** establish physical cross-volume behavior. The old runner used Windows `subst` roots mapped to directories on the same C: volume; its saved JSON paths are C: paths. The corrected clean revalidation scans three generated directory roots with repeated `-d` options and finds one three-file group with different names. It too is all on one physical volume.

Evidence: `revalidation3/metrics.json` and `revalidation3/raw/multi-root.json`. A prior corrected scan of the contaminated old fixture found a fourth copy left by the overlapping-root probe; this result is preserved in `revalidation2/` and not used as the clean result. Genuine separate-volume behavior remains unverified because no second accessible volume was available.
