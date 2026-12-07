// Checks the data-on-* handlers: every action name used by a page (or by HTML built in JS) must be
// a global defined by the scripts that page loads, and no inline on...= attribute may remain.
// Usage: node scripts/check-ui-actions.mjs   (Node built-ins only)
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "ui", "app");
const read = (f) => fs.readFileSync(path.join(root, f), "utf8");
const jsFiles = ["app.js", ...["js", "wire"].flatMap((d) => fs.readdirSync(path.join(root, d)).filter((f) => f.endsWith(".js")).map((f) => `${d}/${f}`))];
const htmlFiles = fs.readdirSync(root).filter((f) => f.endsWith(".html"));
const problems = [];
let handlers = 0;
const allNames = new Set();

// Same grammar as the dispatcher in app.js: calls split on ';' outside quotes; name(args) optionally window.-prefixed.
function names(text) {
  const out = [];
  let cur = "", q = null;
  const calls = [];
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (q) { cur += c; if (c === "\\") cur += text[++i] ?? ""; else if (c === q) q = null; }
    else if (c === "'" || c === '"') { q = c; cur += c; }
    else if (c === ";") { calls.push(cur); cur = ""; }
    else cur += c;
  }
  calls.push(cur);
  for (const call of calls.map((x) => x.trim()).filter(Boolean)) {
    const m = /^(?:window\.)?([A-Za-z_$][\w$]*)\s*\([\s\S]*\)$/.exec(call);
    if (m) out.push(m[1]); else problems.push(`unparsable call: ${call}`);
  }
  return out;
}
const decode = (s) => s.replace(/&#39;/g, "'").replace(/&quot;/g, '"').replace(/&amp;/g, "&");
const isPlaceholder = (v) => /^\$\{[^}]*\}$/.test(v); // whole value filled in by a template string (checked where it is passed)
const handlerValues = (src) => [...src.matchAll(/\sdata-on-(?:click|change|input|dblclick|contextmenu)=(?:"([^"]*)"|'([^']*)')/g)].map((m) => decode(m[1] ?? m[2])).filter((v) => !isPlaceholder(v));
const defines = (src, n) => {
  const e = n.replace(/\$/g, "\\$");
  return new RegExp(String.raw`(?:function\s+${e}\s*\(|window\.${e}\s*=(?!=)|(?:^|[\s;])${e}\s*=\s*(?:function|\(|async|[A-Za-z_$]))`, "m").test(src);
};

for (const f of jsFiles) {
  const src = read(f);
  if (/\son(click|change|input|dblclick|contextmenu|keydown|keyup|submit|load|error|focus|blur|mouse[a-z]*)=/.test(src)) problems.push(`${f}: leftover on*= attribute`);
  if (/(remove|has|get|set)Attribute\(['"]on[a-z]+['"]/.test(src)) problems.push(`${f}: reads an on* attribute`);
}
const allJs = jsFiles.map(read).join("\n");
for (const f of jsFiles) for (const v of handlerValues(read(f))) for (const n of names(v)) { handlers++; allNames.add(n); if (n !== "close" && !defines(allJs, n)) problems.push(`${f}: template handler ${n} is not defined in any ui/app script`); }

// Actions passed at runtime: errorCard(..., "x()") calls and default parameter strings like action = "x()".
const runtimeActions = (src) => [
  ...[...src.matchAll(/errorCard\([^()]*?,\s*"([^"]*)"\s*\)/g)].map((m) => m[1]),
  ...[...src.matchAll(/action\s*=\s*"([^"]*)"/g)].map((m) => m[1]),
];
for (const f of jsFiles) for (const v of runtimeActions(read(f))) for (const n of names(v)) { handlers++; allNames.add(n); if (n !== "close" && !defines(allJs, n)) problems.push(`${f}: runtime action ${n} is not defined in any ui/app script`); }

for (const f of htmlFiles) {
  const html = read(f);
  if (/\son(click|change|input|dblclick|contextmenu|keydown|keyup|submit|load|error|focus|blur|mouse[a-z]*)=/.test(html)) problems.push(`${f}: leftover on*= attribute`);
  const scripts = [...html.matchAll(/<script[^>]*\ssrc="([^"]+)"/g)].map((m) => m[1]).filter((s) => !s.startsWith("vendor/"));
  const src = scripts.map((s) => (fs.existsSync(path.join(root, s)) ? read(s) : (problems.push(`${f}: missing script ${s}`), ""))).join("\n");
  for (const v of handlerValues(html)) for (const n of names(v)) {
    handlers++; allNames.add(n);
    if (n !== "close" && !defines(src, n)) problems.push(`${f}: ${n} is not defined by the scripts this page loads`);
  }
}
if (problems.length) { console.log([...new Set(problems)].join("\n")); process.exit(1); }
console.log(`OK: ${handlers} handlers, ${allNames.size} names`);
