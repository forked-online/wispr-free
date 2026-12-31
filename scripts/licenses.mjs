#!/usr/bin/env node
// Writes NOTICE.md and app/src/licenses.json: everything the APK contains, with its license.
//
//   node scripts/licenses.mjs           write both files
//   node scripts/licenses.mjs --check   fail if they are missing something or out of date
//
// Needs what an APK build needs, and the files `tauri android build` generates. Versions and
// licenses come from cargo, pnpm and Gradle. Those tools can't see inside the prebuilt native
// libraries, so these are listed by hand in scripts/licenses/native.json.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const DATA = join(ROOT, "scripts/licenses");
const SOURCE = "https://github.com/forked-online/wispr-free";
const MARKDOWN = "NOTICE.md";
const JSON_FILE = "app/src/licenses.json";

// Licenses that may be combined with GPL-3.0. Where a package offers several, the first one here
// whose text is in the package wins. Check a new license before adding it:
// https://www.gnu.org/licenses/license-list.html
// CDLA-Permissive-2.0 isn't on that page. It covers data only (the certificate list in
// webpki-roots), and its one condition is to pass on its text.
const ALLOWED = [
  "MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "ISC", "Zlib", "BSD-3-Clause", "BSD-2-Clause",
  "Unicode-3.0", "MPL-2.0", "CC0-1.0", "CDLA-Permissive-2.0", "GPL-3.0-or-later",
];

// Texts for packages that ship none. Only licenses without a copyright line to fill in.
const STANDARD_TEXTS = ["Apache-2.0", "MPL-2.0"];

const SIGNATURES = {
  "MIT": /permission is hereby granted, free of charge, to any person/i,
  "Apache-2.0": /apache license,? version 2\.0, january 2004/i,
  "ISC": /permission to use, copy, modify, and(\/or)? distribute this software/i,
  "Zlib": /provided 'as-is', without any express or implied warranty/i,
  "BSD-3-Clause": /redistribution and use in source and binary forms.*(neither the name|may not be used to endorse)/i,
  "BSD-2-Clause": /redistribution and use in source and binary forms(?!.*(neither the name|may not be used to endorse))/i,
  "Unicode-3.0": /unicode license v3/i,
  "MPL-2.0": /mozilla public license,? version 2\.0/i,
  "CC0-1.0": /cc0 1\.0 universal/i,
  "CDLA-Permissive-2.0": /community data license agreement/i,
  "GPL-3.0-or-later": /gnu general public license version 3, 29 june 2007/i,
  "Unlicense": /free and unencumbered software/i,
};

const POM_LICENSES = {
  "The Apache Software License, Version 2.0": "Apache-2.0",
  "The Apache License, Version 2.0": "Apache-2.0",
  "Apache 2.0": "Apache-2.0",
  "Apache-2.0": "Apache-2.0",
  "LGPL-2.1-or-later": "LGPL-2.1-or-later",
};

// Artifacts whose own POM names no license, and where it is named instead.
const POM_WITHOUT_LICENSE = {
  // https://repo1.maven.org/maven2/com/google/guava/guava-parent/26.0-android/guava-parent-26.0-android.pom
  "com.google.guava:listenablefuture 1.0": "Apache-2.0",
};

// alloc-stdlib has no license file. Its sibling from the same repository has the repository's.
const LICENSE_FILES_FROM = { "alloc-stdlib": "alloc-no-stdlib" };

// Licenses whose terms are a public page; every other model license is shipped as text, per model.
const MODEL_LICENSES = {
  "CC-BY-4.0": { licenseUrl: "https://creativecommons.org/licenses/by/4.0/" },
};

// Each model's own license text, so one model's copyright holder never stands in for another's.
const MODEL_TEXTS = {
  // Section 1 of the LICENSE file next to the model files.
  "moonshine-tiny-en-v2": ["moonshine.txt"],
  // LICENSE in daxpatel235/sherpa-onnx-indicconformer-hi-ctc-int8@a8ffc13: MIT, Copyright (c) AI4Bharat.
  // The Tamil conversion's LICENSE only names the same AI4Bharat MIT license.
  "indicconformer-hi-ctc-int8": ["indicconformer.txt"],
  "indicconformer-ta-ctc-int8": ["indicconformer.txt"],
  // LICENSE in csukuangfj/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12@6abf1ec.
  "omnilingual-asr-300m-ctc-int8": ["omnilingual.txt", "Apache-2.0.txt"],
  // LICENSE in csukuangfj2/sherpa-onnx-supertonic-tts-int8-2026-03-06@5dec589, and the same file in
  // csukuangfj2/sherpa-onnx-supertonic-3-tts-int8-2026-05-11@cca5a0e: MIT, Copyright (c) 2025 Supertone Inc.
  // Their READMEs and Supertone's model cards say MIT covers only the sample code. The weights are under
  // OpenRAIL-M: LICENSE in Supertone/supertonic-2, the same file in Supertone/supertonic and supertonic-3.
  "supertonic-tts-int8": ["supertonic-openrail-m.txt", "supertonic.txt"],
  "supertonic-3-tts-int8": ["supertonic-openrail-m.txt", "supertonic.txt"],
  // LICENSE in csukuangfj/kokoro-int8-multi-lang-v1_0@d384ef1 is the plain Apache-2.0 text.
  "kokoro-int8-en-v1-0": ["Apache-2.0.txt"],
  // LICENSE in TelegramMessenger/TinyASR@0b8ad96 is the plain Apache-2.0 text. Each pack comes with
  // Silero VAD, whose own license is LICENSE in github.com/snakers4/silero-vad.
  "tinyasr-en-es-it-pt": ["Apache-2.0.txt", "silero-vad-mit.txt"],
  "tinyasr-hi-mr-ur": ["Apache-2.0.txt", "silero-vad-mit.txt"],
  "tinyasr-ta-te-kn-ml": ["Apache-2.0.txt", "silero-vad-mit.txt"],
  "tinyasr-gu-bn-pa-si-or-as": ["Apache-2.0.txt", "silero-vad-mit.txt"],
};

const squeeze = (text) => text.replace(/\s+/g, " ").trim();
const baseId = (id) => id.split(" WITH ")[0];
const byName = (a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.version < b.version ? -1 : 1);

/** The licenses whose wording is in this text. */
export function detect(text) {
  const flat = squeeze(text);
  return Object.keys(SIGNATURES).filter((id) => SIGNATURES[id].test(flat));
}

/** Reads an SPDX expression into { id } | { op, parts }. Older crates write OR as a slash. */
function parse(expression) {
  const tokens = expression.replaceAll("/", " OR ").match(/[()]|[^\s()]+/g) ?? [];
  const unreadable = () => new Error(`can't read the license "${expression}"`);
  const isId = (token) => token !== undefined && !["(", ")", "AND", "OR", "WITH"].includes(token);

  function leaf() {
    const token = tokens.shift();
    if (token === "(") {
      const inner = list("OR");
      if (tokens.shift() !== ")") throw unreadable();
      return inner;
    }
    if (!isId(token)) throw unreadable();
    if (tokens[0] !== "WITH") return { id: token };
    tokens.shift();
    if (!isId(tokens[0])) throw unreadable();
    return { id: `${token} WITH ${tokens.shift()}` };
  }
  function list(op) {
    const next = () => (op === "OR" ? list("AND") : leaf());
    const parts = [next()];
    while (tokens[0] === op) {
      tokens.shift();
      parts.push(next());
    }
    return parts.length === 1 ? parts[0] : { op, parts };
  }
  const tree = list("OR");
  if (tokens.length > 0) throw unreadable();
  return tree;
}

const idsIn = (node) => (node.id ? [node.id] : node.parts.flatMap(idsIn));

/**
 * Decides which license we use a package under and which of its texts we must pass on.
 * Throws with the package's name when there is no acceptable answer.
 */
export function resolveLicense(name, expression, files) {
  const fail = (reason) => { throw new Error(`${name}: ${reason}`); };
  if (!expression) fail("its metadata names no license");
  let tree;
  try { tree = parse(expression); } catch (error) { fail(error.message); }

  const found = new Set(files.flatMap(detect));
  // cost 0: the text is in the package; 1: we add the standard text; 2: we have no text.
  function solve(node) {
    if (node.id) {
      if (!ALLOWED.includes(node.id)) return null;
      const cost = found.has(baseId(node.id)) ? 0 : STANDARD_TEXTS.includes(node.id) ? 1 : 2;
      return { ids: [node.id], cost };
    }
    const parts = node.parts.map(solve);
    if (node.op === "AND") {
      if (parts.includes(null)) return null;
      return { ids: parts.flatMap((part) => part.ids), cost: Math.max(...parts.map((part) => part.cost)) };
    }
    const rank = (part) => part.cost * 100 + ALLOWED.indexOf(part.ids[0]);
    return parts.filter((part) => part !== null).sort((a, b) => rank(a) - rank(b))[0] ?? null;
  }
  const answer = solve(tree);
  if (!answer) {
    const refused = idsIn(tree).filter((id) => !ALLOWED.includes(id));
    fail(`${refused.join(", ")} is not on the list of licenses we may use (license: ${expression})`);
  }
  const used = [...new Set(answer.ids)];
  const missing = used.filter((id) => !found.has(baseId(id)));
  if (answer.cost === 2) fail(`no text for ${missing.filter((id) => !STANDARD_TEXTS.includes(id)).join(", ")}`);

  const offered = new Set(idsIn(tree).map(baseId));
  const usedBases = new Set(used.map(baseId));
  const isUnusedOption = (id) => offered.has(id) && !usedBases.has(id);
  const kept = files.filter((text) => {
    const ids = detect(text);
    return ids.length === 0 || !ids.every(isUnusedOption);
  });
  return {
    used: used.join(" AND "),
    texts: [...kept, ...missing.map((id) => ownText(`${id}.txt`))],
    standard: missing.length > 0,
  };
}

/** Keeps each license text once, even if two copies differ in spacing. */
export class TextStore {
  texts = [];
  #index = new Map();
  add(text) {
    const key = squeeze(text);
    if (!this.#index.has(key)) {
      this.#index.set(key, this.texts.length);
      const lines = text.replaceAll("\r\n", "\n").split("\n").map((line) => line.trimEnd());
      this.texts.push(lines.join("\n").replace(/^\n+|\n+$/g, ""));
    }
    return this.#index.get(key);
  }
}

const ownText = (file) => readFileSync(join(DATA, "texts", file), "utf8");
const fromRoot = (file) => readFileSync(join(ROOT, file), "utf8");

function run(command, args, cwd = ROOT) {
  try {
    return execFileSync(command, args, { cwd, encoding: "utf8", maxBuffer: 2 ** 28, stdio: ["ignore", "pipe", "pipe"] });
  } catch (error) {
    throw new Error(`${command} ${args.join(" ")} failed\n${error.stderr ?? error.message}`);
  }
}

function firstMatch(text, pattern, what) {
  const match = text.match(pattern);
  if (!match) throw new Error(`can't find ${what}`);
  return match[1];
}

const LICENSE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicense)/i;
const licenseFilesIn = (dir) =>
  readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name))
    .map((entry) => entry.name).sort()
    .map((file) => readFileSync(join(dir, file), "utf8"));

function rustPackages() {
  const target = "aarch64-linux-android";
  const metadata = JSON.parse(run("cargo", ["metadata", "--locked", "--format-version", "1", "--filter-platform", target]));
  const all = new Map(metadata.packages.map((crate) => [`${crate.name} ${crate.version}`, crate]));

  // `cargo metadata` mixes the features of all workspace members and of dev-dependencies.
  // `cargo tree` answers for one library. Procedural macros only run during the build.
  const tree = (...args) =>
    run("cargo", ["tree", "--locked", "--target", target, "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}", ...args])
      .split("\n").filter(Boolean).map((line) => line.split(" ").slice(0, 2).join(" ").replace(" v", " "));
  const shipped = new Set([
    ...tree("-p", "wispr-app", "--features", "tauri/custom-protocol"),
    ...tree("-p", "wispr-android"),
    // Its templates become the Kotlin half of the dictation library.
    ...[...all.keys()].filter((key) => key.startsWith("uniffi_bindgen ")),
  ]);

  return [...shipped].map((key) => {
    const crate = all.get(key);
    if (!crate) throw new Error(`${key}: in cargo tree but not in cargo metadata`);
    return crate;
  }).filter((crate) => crate.source !== null).map((crate) => {
    const sibling = LICENSE_FILES_FROM[crate.name];
    const owner = sibling ? metadata.packages.find((other) => other.name === sibling) : crate;
    return {
      name: crate.name, version: crate.version, license: crate.license,
      source: crate.repository ?? `https://crates.io/crates/${crate.name}`,
      authors: crate.authors.map((author) => author.replace(/\s*<.*>/, "")).filter(Boolean),
      files: licenseFilesIn(dirname(owner.manifest_path)),
      note: sibling && `It ships no license file; this is the one of ${sibling}, from the same repository.`,
    };
  });
}

function webPackages() {
  const byLicense = JSON.parse(run("pnpm", ["licenses", "list", "--prod", "--json"], join(ROOT, "app")));
  return Object.values(byLicense).flat().flatMap((entry) => entry.paths.map((path) => {
    const manifest = JSON.parse(readFileSync(join(path, "package.json"), "utf8"));
    const repository = manifest.repository?.url ?? manifest.repository ?? manifest.homepage;
    return {
      name: manifest.name, version: manifest.version, license: manifest.license,
      source: repository.replace(/^git\+/, "").replace(/\.git$/, ""),
      authors: [], files: licenseFilesIn(path),
    };
  }));
}

const unescapeXml = (text) =>
  text.replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&quot;", '"').replaceAll("&apos;", "'").replaceAll("&amp;", "&").trim();

function androidPackages() {
  const output = run("./gradlew", [
    "--quiet", "--no-configuration-cache", "--init-script", join(DATA, "shipped-artifacts.init.gradle"), ":app:printShippedArtifacts",
  ], join(ROOT, "app/src-tauri/gen/android"));
  // Gradle lists a file twice when two variants of its module are used.
  const lines = [...new Set(output.split("\n").filter((line) => line.startsWith("SHIPPED\t")))];
  if (lines.length === 0) throw new Error("Gradle listed no Android libraries");

  return lines.map((line) => {
    const [, name, version, archive, pomFile] = line.split("\t");
    const pom = readFileSync(pomFile, "utf8").replace(/<!--[\s\S]*?-->/g, "");
    const all = (text, tag) => [...text.matchAll(new RegExp(`<${tag}>([\\s\\S]*?)</${tag}>`, "g"))].map((match) => match[1]);
    const names = all(pom, "license").flatMap((license) => all(license, "name")).map(unescapeXml);
    // A POM lists licenses to choose from: https://maven.apache.org/pom.html#Licenses
    const license = names.map((text) => {
      if (!POM_LICENSES[text]) throw new Error(`${name} ${version}: unknown license "${text}" in its POM`);
      return POM_LICENSES[text];
    }).join(" OR ");
    const own = pom.replace(/<(licenses|parent|developers|contributors|organization|scm|dependencies|dependencyManagement|issueManagement|build|profiles)>[\s\S]*?<\/\1>/g, "");
    const files = run("unzip", ["-Z1", archive]).split("\n")
      .filter((file) => /(licen[cs]e|notice|copying)[^/]*$/i.test(file)).sort()
      .map((file) => run("unzip", ["-p", archive, file]));
    return {
      name, version, license: license || POM_WITHOUT_LICENSE[`${name} ${version}`],
      source: unescapeXml(all(own, "url")[0] ?? `https://central.sonatype.com/artifact/${name.replace(":", "/")}/${version}`),
      authors: all(pom, "developer").flatMap((developer) => all(developer, "name")).map(unescapeXml),
      files,
    };
  });
}

function nativeLibraries(android) {
  const jna = android.find((artifact) => artifact.name === "net.java.dev.jna:jna");
  const current = {
    "sherpa-onnx": firstMatch(fromRoot("scripts/fetch-sherpa.sh"), /^version=(.+)$/m, "the version in scripts/fetch-sherpa.sh"),
    "jna": jna?.version,
    "rust": firstMatch(fromRoot("rust-toolchain.toml"), /^channel = "(.+)"$/m, "the version in rust-toolchain.toml"),
  };
  const table = JSON.parse(readFileSync(join(DATA, "native.json"), "utf8"));
  return Object.entries(table).flatMap(([part, { version, components }]) => {
    if (version !== current[part]) {
      throw new Error(`scripts/licenses/native.json describes ${part} ${version}, but the app uses ${current[part]}. Check what the new version contains, then update it.`);
    }
    return components.map(({ texts, ...component }) => ({ ...component, authors: [], files: texts.map(ownText) }));
  });
}

// Third-party data compiled into our own code, which no package manager lists.
function dataFiles() {
  const file = "crates/wispr-core/assets/nfkd.txt";
  const version = firstMatch(fromRoot(file), /^# Unicode (\d+\.\d+) /, `the Unicode version in ${file}`);
  return [{
    name: "Unicode Character Database (NFKD table)", version, license: "Unicode-3.0",
    source: `https://www.unicode.org/Public/${version}.0/ucd/`,
    authors: [], files: [ownText("rust-std-unicode.txt")],
    note: `In ${file}, in the form sherpa-onnx uses.`,
  }];
}

export function models(store) {
  return JSON.parse(fromRoot("crates/wispr-core/assets/models.json")).models.map((model) => {
    const terms = MODEL_LICENSES[model.license] ?? (MODEL_TEXTS[model.id] && { textFiles: MODEL_TEXTS[model.id] });
    if (!terms) throw new Error(`${model.id}: no terms for the model license ${model.license}`);
    return {
      id: model.id, license: model.license, attribution: model.attribution,
      source: model.files[0].url.replace("/resolve/", "/tree/").replace(/\/[^/]*$/, ""),
      ...(terms.licenseUrl ? { licenseUrl: terms.licenseUrl } : { texts: terms.textFiles.map((file) => store.add(ownText(file))) }),
    };
  });
}

function collect() {
  const store = new TextStore();
  const gpl = store.add(fromRoot("LICENSE"));
  const modelList = models(store);
  const describe = (packages) => packages.sort(byName).map(({ name, version, license, source, authors, files, note }) => {
    const { used, texts, standard } = resolveLicense(version ? `${name} ${version}` : name, license, files);
    return {
      name, ...(version && { version }), license: used, ...(license !== used && { offered: license }), source,
      ...(note && { note }),
      ...(standard && { standard: true, ...(authors.length > 0 && { authors }) }),
      texts: [...new Set(texts.map((text) => store.add(text)))],
    };
  });
  const android = androidPackages();
  return {
    gpl, models: modelList,
    groups: [
      { title: "Native libraries", packages: describe(nativeLibraries(android)) },
      { title: "Android libraries", packages: describe(android) },
      { title: "Rust crates", packages: describe(rustPackages()) },
      { title: "JavaScript packages", packages: describe(webPackages()) },
      { title: "Data files", packages: describe(dataFiles()) },
    ],
    texts: store.texts,
  };
}

function markdown(data) {
  const cell = (text) => text.replaceAll("|", "\\|");
  const table = ({ title, packages }) => `## ${title} (${packages.length})

| Package | Version | License | Source |
|---|---|---|---|
${packages.map((item) => {
    const license = item.offered ? `${item.license} (offered: ${item.offered})` : item.license;
    return `| ${cell(item.name)} | ${item.version ?? "not documented"} | ${cell(license)} | <${item.source}> |`;
  }).join("\n")}
`;
  const notes = data.groups[0].packages.filter((item) => item.note).map((item) => `- **${item.name}:** ${item.note}`);
  const standard = data.groups.flatMap(({ packages }) => packages).filter((item) => item.standard)
    .map((item) => `- ${item.name} ${item.version ?? ""}`.trimEnd() + (item.authors ? ` (authors: ${item.authors.join(", ")})` : ""));

  return `<!-- Generated by scripts/licenses.mjs. Don't edit. -->
# Wispr Free: licenses and credits

Wispr Free is free software under the GNU General Public License, version 3 only (GPL-3.0-only). The text is in [\`LICENSE\`](LICENSE), the source code at <${SOURCE}>.

It comes without any warranty, to the extent permitted by law. See sections 15 and 16 of the license.

This file lists what the Android app contains. The full license texts and copyright notices are in [\`${JSON_FILE}\`](${JSON_FILE}) and in the app under Home > Licenses.

## Speech models

The app downloads these when the user asks for them. They are not in the APK.

| Model | License | Credit | Files |
|---|---|---|---|
${data.models.map((model) => `| ${model.id} | ${model.licenseUrl ? `[${model.license}](${model.licenseUrl})` : model.license} | ${cell(model.attribution)} | <${model.source}> |`).join("\n")}

${data.groups.map(table).join("\n")}
### About the native libraries

${notes.join("\n")}

### Packages without a full license text

These packages name their license but don't ship its full text. The app shows the standard text.

${standard.join("\n")}

## In the repository, not in the app

The speech clips in \`bench/clips\` come from LibriSpeech (CC BY 4.0). See [\`bench/clips/README.md\`](bench/clips/README.md).
`;
}

function main(args) {
  if (args.length > 1 || (args[0] !== undefined && args[0] !== "--check")) throw new Error("usage: licenses.mjs [--check]");
  const data = collect();
  const outputs = { [MARKDOWN]: markdown(data), [JSON_FILE]: `${JSON.stringify(data, null, 1)}\n` };

  if (args[0] === "--check") {
    for (const [file, expected] of Object.entries(outputs)) {
      const actual = existsSync(join(ROOT, file)) ? fromRoot(file) : "";
      if (actual === expected) continue;
      const want = expected.split("\n"), have = actual.split("\n");
      const at = want.findIndex((line, index) => line !== have[index]);
      throw new Error(`${file} is out of date, first at line ${at + 1}:\n  expected: ${(want[at] ?? "").slice(0, 200)}\n  found:    ${(have[at] ?? "").slice(0, 200)}\nRun node scripts/licenses.mjs and commit the result.`);
    }
  } else {
    for (const [file, content] of Object.entries(outputs)) writeFileSync(join(ROOT, file), content);
  }
  for (const { title, packages } of data.groups) console.log(`${title}: ${packages.length}`);
  for (const { packages } of data.groups) {
    for (const item of packages) if (item.standard) console.log(`no full license text in the package, standard text used: ${item.name} ${item.version ?? ""}`);
  }
  console.log(`${data.texts.length} different texts, ${Math.round(Buffer.byteLength(outputs[JSON_FILE]) / 1024)} KB of JSON. ${args[0] ? "Both files are up to date." : "Wrote both files."}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`FAIL: ${error.message}`);
    process.exitCode = 1;
  }
}
