# Vendored: czkawka_core

- Upstream: czkawka_core 12.0.2 (crates.io), MIT licence, (c) Rafal Mikrut. See `czkawka_core/LICENSE_MIT`.
- Vendored: 2026-12-09, for issue #15.
- Used by `crates/core-engine` as a path dependency (`vendor/` is excluded from the cargo workspace).

## Why

Upstream always pulls in `rawler` (LGPL-2.1, camera RAW) and the `symphonia` crates (MPL-2.0, audio), plus image,
video, PDF, archive and tag libraries. SoleCopy only uses the exact-duplicate finder, so these were dead weight and
copyleft obligations. The duplicate finder code paths are unchanged.

## What was removed

- Tools: bad_extensions, bad_names, big_file, broken_files, empty_files, empty_folder, exif_remover,
  invalid_symlinks, same_music, similar_images, similar_videos, temporary, video_optimizer.
  Kept: `tools/duplicate` and everything it needs from `common/` and `helpers/`.
- `common/`: audio_fingerprint, basic_gui_cli, build_runtime_info, ffmpeg_utils, image, logger, process_utils,
  video_utils, test_assets. `helpers/`: audio_checker, ffprobe, long_operation_watcher.
- `common/cache/cleaning.rs`: the cache-cleaning routine for other tools' caches (`clean_all_cache_files`).
  The cleaning-timestamp helpers used by the duplicate cache are kept.
- `lib.rs`: `re_exported` (image hashing filter types). `build.rs`, benches, data/, test_resources/, CLAUDE.md/AGENTS.md.
- Cargo features `heif`, `libavif`, `libraw`, `xdg_portal_trash` and their code (Linux/other-platform only, unused).
- Dependencies dropped: rawler, symphonia, image, image_hasher, fast_image_resize, jxl-oxide, lofty, lopdf, zip,
  sevenz-rust2, tar, flate2, bzip2-rs, lzma-rs, ruzstd, ttf-parser, usvg, quick-xml, little_exif, rusty-chromaprint,
  similario_core, bk-tree, infer, mime_guess, open, os_info, itertools, bitflags, deunicode, filetime, toml,
  yaml-rust2, hamming-bitwise-fast, handsome_logger, log-panics, file-rotate, glibc_musl_version, rustc_version, and
  the optional libheif-rs, libraw-rs, ashpd, async-io.

Everything else (tool_data, traits, dir_traversal, model, progress, cache, deletion helpers, i18n) is untouched, even
where it mentions removed tools (for example the `ToolType` enum), to keep the diff to deletions only.
