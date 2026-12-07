#!/usr/bin/env node
// Regenerates THIRD_PARTY_NOTICES.md for ClearVault CA.
//
// Usage (from the repository root):
//   node scripts/gen-notices.mjs
//
// Requirements:
//   - cargo-about with the CLI feature: cargo install cargo-about --locked --features cli
//   - `npm ci` already run in ui/ (production packages are read from ui/node_modules)
//
// Rust: every third-party crate in the normal (runtime) dependency tree of the
// shipped app crate `clearvault-ca` for x86_64-pc-windows-msvc, as resolved by
// cargo-about with about.toml. npm: every production dependency of ui/
// (`npm ls --omit=dev --all`).

import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const uiDir = join(root, "ui");
const outFile = join(root, "THIRD_PARTY_NOTICES.md");

// Our own crates (local path dependencies, i.e. no registry source) are not
// third-party code; they are recognised by having no source, not by name.
const ownCrates = new Set();
const LGPL_IDS = new Set(["LGPL-2.1", "LGPL-2.1-only"]);
const MPL_ID = "MPL-2.0";

function run(cmd, args, opts = {}) {
  return execFileSync(cmd, args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 1024 * 1024 * 512,
    stdio: ["ignore", "pipe", "inherit"],
    ...opts,
  });
}

function readText(path) {
  return readFileSync(path, "utf8").replace(/\r\n/g, "\n").trimEnd();
}

function md(s) {
  return String(s ?? "").replace(/\|/g, "\\|").replace(/\n/g, " ");
}

function fence(text) {
  const longest = Math.max(2, ...[...text.matchAll(/`+/g)].map((m) => m[0].length));
  const f = "`".repeat(longest + 1);
  return `${f}text\n${text}\n${f}`;
}

function repoUrl(pkg, fallback) {
  let url = pkg.repository || pkg.homepage || fallback;
  if (typeof url === "object" && url) url = url.url;
  return String(url).replace(/^git\+/, "").replace(/\.git$/, "");
}

// ---------------------------------------------------------------- Rust crates
console.error("Running cargo about (this can take a minute)...");
const tmp = mkdtempSync(join(tmpdir(), "cv-notices-"));
const aboutJson = join(tmp, "about.json");
run("cargo", [
  "about", "generate",
  "--format", "json",
  "--locked",
  "-c", join(root, "about.toml"),
  "-m", join(root, "src-tauri", "Cargo.toml"),
  "-o", aboutJson,
]);
const about = JSON.parse(readFileSync(aboutJson, "utf8"));
rmSync(tmp, { recursive: true, force: true });

const allAbout = about.crates.map((c) => c.package);
for (const p of allAbout) if (p.source == null) ownCrates.add(p.name);
const crates = allAbout.filter((p) => p.source != null);

// Cross-check against `cargo tree -e normal`. cargo-about resolves features of
// host-only (proc-macro) dependencies slightly differently, so a few
// compile-time-only crates can be missing from its output; add them so the
// inventory covers the whole tree.
const treeOut = run("cargo", [
  "tree", "--locked",
  "-p", "clearvault-ca",
  "-e", "normal",
  "--prefix", "none",
  "--target", "x86_64-pc-windows-msvc",
  "--format", "{p}|{l}|{r}",
  "--manifest-path", join(root, "Cargo.toml"),
]);
const known = new Set(crates.map((p) => `${p.name} ${p.version}`));
const treeOnly = [];
for (const line of treeOut.split("\n")) {
  const m = line.trim().match(/^(\S+) v(\S+)(?: \(([^)]*)\))?(?: \(proc-macro\))?\|([^|]*)\|(.*?)(?: \(\*\))?$/);
  if (!m) continue;
  const [, name, version, paren, license, repository] = m;
  if (paren && paren !== "proc-macro") {
    ownCrates.add(name); // local path crate
    continue;
  }
  if (ownCrates.has(name) || known.has(`${name} ${version}`)) continue;
  known.add(`${name} ${version}`);
  const pkg = { name, version, license, repository, manifest_path: null };
  crates.push(pkg);
  treeOnly.push(pkg);
}
crates.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version, undefined, { numeric: true }));

const crateDir = (name) => {
  const p = crates.find((c) => c.name === name);
  if (!p) throw new Error(`crate ${name} not found in the dependency tree`);
  return { pkg: p, dir: dirname(p.manifest_path) };
};

const czkawka = crateDir("czkawka_core");
const rawler = crateDir("rawler");
const symphonia = crateDir("symphonia");
const czkawkaMit = readText(join(czkawka.dir, "LICENSE_MIT"));
const lgplText = readText(join(rawler.dir, "LICENSE"));
const mplText = readText(join(symphonia.dir, "LICENSE"));
if (!lgplText.includes("GNU LESSER GENERAL PUBLIC LICENSE") || !lgplText.includes("Version 2.1")) {
  throw new Error("rawler LICENSE is not the LGPL-2.1 text; check the crate");
}
if (!mplText.startsWith("Mozilla Public License Version 2.0")) {
  throw new Error("symphonia LICENSE is not the MPL-2.0 text; check the crate");
}

const tailwindDir = join(uiDir, "node_modules", "tailwindcss");
const formsDir = join(uiDir, "node_modules", "@tailwindcss", "forms");
const tailwindVer = JSON.parse(readFileSync(join(tailwindDir, "package.json"), "utf8")).version;
const formsVer = JSON.parse(readFileSync(join(formsDir, "package.json"), "utf8")).version;
const tailwindText = readText(join(tailwindDir, "LICENSE"));
const formsText = readText(join(formsDir, "LICENSE"));
const symbolsText = readText(join(root, "ui", "app", "vendor", "material-symbols.LICENSE.txt"));
const fontsDir = join(root, "crates", "reporting", "fonts");
const fontFiles = readdirSync(fontsDir).filter((f) => /\.ttf$/i.test(f)).sort();
const oflText = readText(join(fontsDir, "OFL.txt"));
if (!/SIL OPEN FONT LICENSE/i.test(oflText) || !/^Copyright/m.test(oflText)) throw new Error("fonts/OFL.txt is not the OFL text with a copyright line");
if (!symbolsText.includes("Apache License")) throw new Error("material-symbols.LICENSE.txt is not the Apache-2.0 text");

const mplCrates = crates.filter((p) => /\bMPL-2\.0\b/.test(p.license || ""));
const symphoniaCrates = mplCrates.filter((p) => p.name.startsWith("symphonia"));
const otherMplCrates = mplCrates.filter((p) => !p.name.startsWith("symphonia"));

// --------------------------------------------------------------- npm packages
console.error("Reading npm production dependencies...");
const npmTree = JSON.parse(
  process.platform === "win32"
    ? run(process.env.ComSpec || "cmd.exe", ["/d", "/s", "/c", "npm ls --omit=dev --all --json"], { cwd: uiDir })
    : run("npm", ["ls", "--omit=dev", "--all", "--json"], { cwd: uiDir }),
);
const npmPkgs = new Map();
(function walk(deps) {
  for (const [name, info] of Object.entries(deps || {})) {
    if (!info.version) continue;
    const key = `${name}@${info.version}`;
    if (!npmPkgs.has(key)) npmPkgs.set(key, { name, version: info.version });
    walk(info.dependencies);
  }
})(npmTree.dependencies);

const npmList = [...npmPkgs.values()]
  .map((p) => {
    const dir = join(uiDir, "node_modules", ...p.name.split("/"));
    const pj = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    if (pj.version !== p.version) throw new Error(`${p.name}: installed ${pj.version}, expected ${p.version}; run npm ci in ui/`);
    const licenseFiles = readdirSync(dir)
      .filter((f) => /^(licen[cs]e|copying)/i.test(f) && !/\.spdx$/i.test(f))
      .sort();
    return {
      ...p,
      license: typeof pj.license === "object" ? pj.license?.type : pj.license,
      repository: repoUrl(pj, `https://www.npmjs.com/package/${p.name}`),
      texts: licenseFiles.map((f) => ({ file: f, text: readText(join(dir, f)) })),
    };
  })
  .sort((a, b) => a.name.localeCompare(b.name));

// ---------------------------------------------------------------- Markdown
// Developer-only note: kept in THIRD_PARTY_NOTICES.md, omitted from the customer-facing
// copy shown in About (ui/app/third_party_notices.txt).
const DEV_NOTE_MARKER = "@@DEV_NOTE@@";
const DEV_NOTE = [
  "> This file is generated. Do not edit it by hand. Regenerate with `node scripts/gen-notices.mjs`",
  "> (needs `cargo-about` with the `cli` feature and `npm ci` in `ui/`).",
  "",
].join("\n");
const out = [];
const w = (...lines) => out.push(...lines);

w(
  "# Third-Party Notices",
  "",
  "ClearVault CA (by Innovizta Technologies) includes the third-party open-source software listed below.",
  "Each component is used under the licence shown; the full licence texts are reproduced in this file.",
  "",
  DEV_NOTE_MARKER,
  "Contents:",
  "",
  "1. czkawka_core (MIT)",
  "2. rawler (LGPL-2.1)",
  "3. symphonia and other MPL-2.0 components",
  "4. Rust crates",
  "5. npm packages",
  "6. Bundled fonts and styles",
  "7. Licence texts",
  "",
);

w(
  "## 1. czkawka_core (MIT)",
  "",
  `ClearVault CA uses \`czkawka_core\` ${czkawka.pkg.version}, unmodified, as its duplicate-file engine.`,
  "",
  "Copyright (c) 2020-2026 Rafał Mikrut",
  "",
  `Source: ${repoUrl(czkawka.pkg, "https://github.com/qarmin/czkawka")}`,
  "",
  fence(czkawkaMit),
  "",
);

w(
  "## 2. rawler (LGPL-2.1)",
  "",
  `ClearVault CA uses the library \`rawler\` ${rawler.pkg.version} (camera RAW decoding), a mandatory dependency of`,
  "`czkawka_core`. rawler is free software, licensed under the GNU Lesser General Public License, version 2.1",
  "(LGPL-2.1). The library is used unmodified and remains covered by the LGPL-2.1; ClearVault CA's own code is not.",
  "",
  "rawler is statically linked into ClearVault CA.",
  "",
  `Exact source of the version used: crates.io crate \`rawler\` ${rawler.pkg.version}, https://crates.io/crates/rawler/${rawler.pkg.version}`,
  "(upstream repository: https://github.com/dnglab/dnglab).",
  "",
  "Your rights under the LGPL-2.1: you may modify rawler and relink it with ClearVault CA.",
  "To make this possible, the complete source code of ClearVault CA, with its build instructions",
  "and the exact versions of every library it uses (Cargo.lock), is published at",
  "https://github.com/Shawn2099/File-Deduplication-rust. You can replace rawler with a modified",
  "version and rebuild ClearVault CA from that source (LGPL-2.1 section 6). Innovizta Technologies",
  "does not prohibit modifying ClearVault CA for your own use, or reverse engineering it to debug",
  "such modifications. For at least three years from the date you received this copy,",
  "Innovizta Technologies will also provide, on request to support@innoviztatechnologies.com and for no more than the cost of",
  "physically performing the transfer, the source code and build files that correspond to it.",
  "",
  fence(lgplText),
  "",
);

w(
  "## 3. symphonia and other MPL-2.0 components",
  "",
  "The following components are used unmodified under the Mozilla Public License 2.0 (MPL-2.0).",
  "Their Source Code Form is available at the repositories below.",
  "",
  "symphonia (audio decoding, a mandatory dependency of `czkawka_core`).",
  `Exact source of the version used: crates.io crate \`symphonia\` ${symphonia.pkg.version}, https://crates.io/crates/symphonia/${symphonia.pkg.version}`,
  "(upstream repository: https://github.com/pdeljanov/Symphonia).",
  "",
  ...symphoniaCrates.map((p) => `- ${p.name} ${p.version}`),
  "",
  "Other MPL-2.0 components (dependencies of Tauri):",
  "",
  ...otherMplCrates.map((p) => `- ${p.name} ${p.version}, source: ${repoUrl(p, `https://crates.io/crates/${p.name}`)}`),
  "",
  fence(mplText),
  "",
);

w(
  "## 4. Rust crates",
  "",
  `${crates.length} crates in the runtime dependency tree of the shipped application (Windows x64).`,
  "",
  "| Crate | Version | Licence | Repository |",
  "|---|---|---|---|",
  ...crates.map(
    (p) => `| ${md(p.name)} | ${md(p.version)} | ${md(p.license || "see licence file")} | ${md(repoUrl(p, `https://crates.io/crates/${p.name}`))} |`,
  ),
  "",
);

w(
  "## 5. npm packages",
  "",
  `${npmList.length} production packages bundled into the user interface.`,
  "",
  "| Package | Version | Licence | Repository |",
  "|---|---|---|---|",
  ...npmList.map((p) => `| ${md(p.name)} | ${md(p.version)} | ${md(p.license)} | ${md(p.repository)} |`),
  "",
);

w(
  "## 6. Bundled fonts and styles",
  "",
  "These components ship in the application but are not Rust crates or runtime npm packages.",
  "",
  `### 6.1 Tailwind CSS ${tailwindVer} (MIT)`,
  "",
  "Compiled into `vendor/tailwind.css`, together with the plugin below.",
  "",
  fence(tailwindText),
  "",
  `### 6.2 @tailwindcss/forms ${formsVer} (MIT)`,
  "",
  "Tailwind plugin, compiled into `vendor/tailwind.css`.",
  "",
  fence(formsText),
  "",
  "### 6.3 Material Symbols Outlined (Apache-2.0)",
  "",
  "Copyright Google LLC. The icon font is shipped as `vendor/material-symbols.woff2`.",
  "",
  fence(symbolsText),
  "",
  "### 6.4 Noto fonts (SIL Open Font License 1.1)",
  "",
  "The following Noto font files are embedded in the program for PDF reports. They are not sold separately.",
  "",
  ...fontFiles.map((f) => `- ${f}`),
  "",
  fence(oflText),
  "",
);

w(
  "## 7. Licence texts",
  "",
  "The LGPL-2.1 and MPL-2.0 texts are reproduced in sections 2 and 3.",
  "Each distinct licence text (including its copyright lines) is listed once, followed by the components that use it.",
  "",
  "### 7.1 Rust crates",
  "",
);

const byId = new Map();
for (const lic of about.licenses) {
  if (LGPL_IDS.has(lic.id) || lic.id === MPL_ID) continue;
  const users = lic.used_by
    .map((u) => u.crate)
    .filter((c) => c.source != null)
    .map((c) => `${c.name} ${c.version}`);
  if (users.length === 0) continue;
  if (!byId.has(lic.id)) byId.set(lic.id, { name: lic.name, entries: [] });
  byId.get(lic.id).entries.push({ users, text: lic.text.replace(/\r\n/g, "\n").trimEnd() });
}
for (const [id, { name, entries }] of [...byId.entries()].sort(([a], [b]) => a.localeCompare(b))) {
  w(`#### ${name} (${id})`, "");
  for (const e of entries) {
    w(`Used by: ${e.users.sort().join(", ")}`, "", fence(e.text), "");
  }
}

if (treeOnly.length > 0) {
  w(
    "#### Crates without a separate text entry",
    "",
    "These crates are compile-time dependencies of Tauri's procedural macros. They are licensed under the",
    "licences shown in section 4, whose texts appear above:",
    "",
    ...treeOnly.map((p) => `- ${p.name} ${p.version} (${p.license})`),
    "",
  );
}

w("### 7.2 npm packages", "");
for (const p of npmList) {
  w(`#### ${p.name} ${p.version} (${p.license})`, "");
  if (p.texts.length === 0) {
    w(`The package ships no licence file. It is licensed under ${p.license}; see ${p.repository}.`, "");
  }
  for (const t of p.texts) w(`${t.file}:`, "", fence(t.text), "");
}

// Every crate must have its licence text somewhere in this file.
const covered = new Set([...mplCrates, ...treeOnly, rawler.pkg].map((p) => `${p.name} ${p.version}`));
for (const lic of about.licenses) for (const u of lic.used_by) covered.add(`${u.crate.name} ${u.crate.version}`);
const missing = crates.filter((p) => !covered.has(`${p.name} ${p.version}`)).map((p) => `${p.name} ${p.version}`);
if (missing.length > 0) {
  throw new Error(`no licence text found for: ${missing.join(", ")}. Fix about.toml (accepted list or clarify) and rerun.`);
}

const joined = out.join("\n");
const tidy = (t) => t.replace(/\n{3,}/g, "\n\n").trimEnd() + "\n";
const finalText = tidy(joined.replace(DEV_NOTE_MARKER, DEV_NOTE));
const customerText = tidy(joined.replace(DEV_NOTE_MARKER + "\n", ""));
writeFileSync(outFile, finalText, "utf8");
// Same text without the developer note, shown by the About page (ui/app/third_party_notices.txt).
writeFileSync(join(uiDir, "app", "third_party_notices.txt"), customerText, "utf8");
console.error(`Wrote ${outFile}: ${crates.length} crates, ${npmList.length} npm packages.`);
