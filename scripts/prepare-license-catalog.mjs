import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const app = fileURLToPath(new URL("../src-tauri/", import.meta.url));
const target = process.argv[2];
const features = process.argv.find(arg => arg.startsWith("--features="))?.slice("--features=".length) || "release-safe";
const offline = process.argv.includes("--offline") ? ["--offline"] : [];
const targets = target === "universal-apple-darwin"
  ? ["aarch64-apple-darwin", "x86_64-apple-darwin"] : [target];
const runtimes = {
  "x86_64-pc-windows-msvc": ".",
  "aarch64-apple-darwin": "aarch64",
  "x86_64-apple-darwin": "x64",
};
if (targets.some(triple => !Object.hasOwn(runtimes, triple))) throw new Error("Specify a supported target triple.");
const windows = target.endsWith("-windows-msvc");
const files = [];
const texts = new Map();
const components = [];
const oracleLicense = "Oracle Free Distribution, Hosting, and Use Terms and Conditions";
const upstreamDir = path.join(app, "licenses", "upstream");
const upstream = JSON.parse(fs.readFileSync(path.join(upstreamDir, "index.json"), "utf8"));

// This decision only controls the Help list for binary distributions.
// Keep all of the original documents in the packaged catalog.
const noBinaryNotice = new Set(["0BSD", "BSL-1.0", "CC0-1.0", "MIT-0", "Public domain", "Unlicense", "Zlib"]);
const noticeName = /^(?:notice|copyright|third[._-]party[._-]notices?)(?:[._-]|$)/i;
function needsHelpNotice(group, license, paths) {
  if (group !== "rust") return !!license;
  if (paths.some(([name]) => noticeName.test(name))) return true;
  const alternatives = license.split(/\s+OR\s+|\s*\/\s*/);
  return !alternatives.some(term => noBinaryNotice.has(term));
}

function add(group, name, version, license, source, paths) {
  const documents = [];
  for (const [label, file] of paths) {
    const text = fs.readFileSync(file, "utf8");
    if (!text.trim()) continue;
    if (!texts.has(text)) {
      texts.set(text, files.length);
      files.push(text);
    }
    documents.push({ name:label, index:texts.get(text) });
  }
  components.push({group, name, version, license, source, documents, showInHelp:needsHelpNotice(group, license, paths)});
}

const rust = new Map();
for (const triple of targets) {
  const cargo = spawnSync("cargo", [
    "metadata", "--locked", "--format-version", "1", "--manifest-path", path.join(app, "Cargo.toml"),
    "--features", features, "--filter-platform", triple, ...offline,
  ], {encoding:"utf8", maxBuffer:32 * 1024 * 1024, windowsHide:true});
  if (cargo.error) throw cargo.error;
  if (cargo.status !== 0) throw new Error(cargo.stderr || "Cargo metadata failed.");
  const {packages, resolve} = JSON.parse(cargo.stdout);
  const nodes = new Map(resolve.nodes.map(node => [node.id, node]));
  const seen = new Set();
  const queue = [resolve.root];
  while (queue.length) {
    const id = queue.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some(({kind}) => kind === null)) queue.push(dep.pkg);
    }
  }
  for (const pkg of packages) {
    if (seen.has(pkg.id) && !["safesql-app", "safesql-core"].includes(pkg.name)) rust.set(pkg.id, pkg);
  }
}
for (const pkg of [...rust.values()].sort((a,b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))) {
  const dir = path.dirname(pkg.manifest_path);
  const names = new Set(fs.readdirSync(dir, {withFileTypes:true})
    .filter(entry => entry.isFile() && (/^(licen[sc]e|copying|unlicense)([._-]|$)/i.test(entry.name) || noticeName.test(entry.name)))
    .map(entry => entry.name));
  if (pkg.license_file) names.add(pkg.license_file);
  const docs = [...names].sort().map(name => [name, path.join(dir, name)]);
  const copies = upstream[pkg.name + "@" + pkg.version] || [];
  for (const copy of copies) docs.push([path.basename(copy.file), path.join(upstreamDir, copy.file)]);
  add("rust", pkg.name, pkg.version, pkg.license || pkg.license_file || "", pkg.repository || pkg.homepage || "",
    docs);
  if (pkg.name === "libsqlite3-sys") {
    const header = fs.readFileSync(path.join(dir, "sqlite3", "sqlite3.h"), "utf8");
    const version = /^#define SQLITE_VERSION\s+"([^"]+)"/m.exec(header)?.[1] ?? "";
    add("rust", "SQLite", version, "Public domain", "https://sqlite.org/copyright.html", []);
  }
}

const direct = path.join(app, "direct-db");
const legal = path.join(direct, "licenses");
const deps = JSON.parse(fs.readFileSync(path.join(direct, "dependencies.json"), "utf8"));
for (const dep of deps) {
  const [, name, version] = /^(.*?)-(\d[^-]*)(?:-uber)?\.jar$/.exec(dep.file);
  const names = fs.readdirSync(legal).filter(file =>
    (file.startsWith(dep.file + "-") || file === name + "-LICENSE.txt") && /license|notice/i.test(file));
  const license = name === "ojdbc11" ? oracleLicense : "Apache-2.0";
  const displayName = {"ojdbc11":"Oracle JDBC Thin", "gson":"Gson", "ucanaccess":"UCanAccess"}[name] || name;
  add("java", displayName, version, license, dep.url,
    names.sort().map(file => [file, path.join(legal, file)]));
}
for (const [name, version, license, file] of [
  ["Jackcess", "5.2.0", "Apache-2.0", "jackcess-5.2.0-LICENSE-Apache-2.0.txt"],
  ["HSQLDB", "2.7.4", "BSD", "hsqldb-2.7.4-BSD-LICENSE.txt"],
]) add("java", name, version, license, "", [[file, path.join(legal, file)]]);
add("java", "VeqSQL direct DB adapter — NOTICE", "", "", "", [["NOTICE.txt", path.join(legal, "NOTICE.txt")]]);

function runtimeLegal(root) {
  const docs = [];
  const dir = path.join(root, "legal");
  for (const module of fs.readdirSync(dir).sort().filter(name => fs.statSync(path.join(dir, name)).isDirectory())) {
    for (const file of fs.readdirSync(path.join(dir, module)).sort()) {
      const full = path.join(dir, module, file);
      if (fs.statSync(full).isFile()) docs.push([module + "/" + file, full]);
    }
  }
  const notice = path.join(root, "NOTICE");
  if (fs.existsSync(notice)) docs.unshift(["NOTICE", notice]);
  return docs;
}
for (const triple of targets) {
  const root = path.join(direct, "runtime", runtimes[triple]);
  const release = fs.readFileSync(path.join(root, "release"), "utf8");
  const version = /^JAVA_RUNTIME_VERSION="([^"]+)"/m.exec(release)?.[1] ?? "";
  add("java", "Eclipse Temurin " + triple.split("-")[0], version, "GPL-2.0 with Classpath Exception",
    "https://adoptium.net/temurin/", runtimeLegal(root));
}
if (windows) {
  const dir = path.join(app, "worker", "oracle-licenses");
  const names = fs.readdirSync(dir);
  for (const line of fs.readFileSync(path.join(dir, "PACKAGES.txt"), "utf8").trim().split(/\r?\n/)) {
    const [, name, version, license] = /^(.+)\.(\d+\.\d+\.\d+) : (.+) \[.+\]$/.exec(line);
    const documents = names.filter(file => file.startsWith(name + "." + version + "-") && /license|notice/i.test(file));
    if (license === "MIT" && !documents.some(file => /license/i.test(file))) documents.unshift("Microsoft-MIT-LICENSE.TXT");
    add("windows", name, version, name === "Oracle.ManagedDataAccess" ? oracleLicense : license, "",
      documents.sort().map(file => [file, path.join(dir, file)]));
  }
}

const destination = path.join(app, "licenses", "third-party.json");
fs.mkdirSync(path.dirname(destination), {recursive:true});
fs.writeFileSync(destination + ".tmp", JSON.stringify({target, components, files}) + "\n");
fs.renameSync(destination + ".tmp", destination);
console.log(`Prepared third-party notices for ${target}: ${components.length} entries, ${files.length} distinct license texts.`);
