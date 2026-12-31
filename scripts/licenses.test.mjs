// Run with: node --test scripts/licenses.test.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { detect, models, resolveLicense, TextStore } from "./licenses.mjs";

const MIT = "Copyright (c) 2020 Jo\n\nPermission is hereby granted, free of charge, to any person";
const APACHE = "                                 Apache License\n                           Version 2.0, January 2004";
const ZLIB = "This software is provided 'as-is', without any express or implied warranty.";
const CC0 = "Creative Commons Legal Code\n\nCC0 1.0 Universal";

const pick = (expression, ...texts) => resolveLicense("demo 1.0", expression, texts);

test("recognizes a license by its wording, not by its file name", () => {
  assert.deepEqual(detect(MIT), ["MIT"]);
  assert.deepEqual(detect(APACHE), ["Apache-2.0"]);
  assert.deepEqual(detect(`${MIT}\n${ZLIB}`), ["MIT", "Zlib"]);
  assert.deepEqual(detect("Copyright (c) 2020 Jo"), []);
});

test("takes one license of an OR and drops the texts of the others", () => {
  const { used, texts, standard } = pick("MIT OR Apache-2.0", APACHE, MIT);
  assert.equal(used, "MIT");
  assert.deepEqual(texts, [MIT]);
  assert.equal(standard, false);
});

test("reads the old slash form as OR", () => {
  assert.equal(pick("Apache-2.0 / MIT", MIT).used, "MIT");
});

test("prefers the option whose text is in the package", () => {
  assert.equal(pick("CC0-1.0 OR MIT-0 OR Apache-2.0", CC0).used, "CC0-1.0");
  assert.equal(pick("MIT OR Apache-2.0", APACHE).used, "Apache-2.0");
});

test("keeps copyright files and licenses of bundled code", () => {
  const notice = "Copyright 2014 The Rust Project Developers";
  assert.deepEqual(pick("MIT OR Apache-2.0", APACHE, MIT, notice, ZLIB).texts, [MIT, notice, ZLIB]);
});

test("keeps every part of an AND and chooses inside its brackets", () => {
  const { used, texts } = pick("Zlib AND (Apache-2.0 OR MIT) AND MIT", ZLIB, MIT, APACHE);
  assert.equal(used, "Zlib AND MIT");
  assert.deepEqual(texts, [ZLIB, MIT]);
});

test("falls back to the standard text only where no copyright line is needed", () => {
  const { used, texts, standard } = pick("MIT OR Apache-2.0");
  assert.equal(used, "Apache-2.0");
  assert.equal(standard, true);
  assert.match(texts[0], /Apache License/);
  assert.equal(pick("MPL-2.0").standard, true);
  assert.throws(() => pick("MIT"), /demo 1\.0.*no text for MIT/);
});

test("accepts GPL-3.0-or-later, whose text the crate must ship", () => {
  const GPL = readFileSync(new URL("../LICENSE", import.meta.url), "utf8");
  assert.deepEqual(detect(GPL), ["GPL-3.0-or-later"]);
  assert.equal(pick("GPL-3.0-or-later", GPL).used, "GPL-3.0-or-later");
  assert.throws(() => pick("GPL-3.0-or-later"), /no text for GPL-3\.0-or-later/);
});

test("gives every model in the list its license terms", () => {
  const store = new TextStore();
  const tiny = models(store).filter((model) => model.id.startsWith("tinyasr-"));
  assert.equal(tiny.length, 4);
  for (const { id, license, texts } of tiny) {
    assert.equal(license, "Apache-2.0");
    assert.deepEqual(texts.map((text) => detect(store.texts[text])), [["Apache-2.0"], ["MIT"]], id);
    assert.match(store.texts[texts[1]], /Copyright \(c\) 2020-present Silero Team/);
  }
});

test("refuses licenses that are not on the list, and names the package", () => {
  assert.throws(() => pick("GPL-2.0-only"), /demo 1\.0.*GPL-2\.0-only/);
  assert.throws(() => pick("MIT AND SSPL-1.0", MIT), /demo 1\.0.*SSPL-1\.0/);
  assert.throws(() => pick("Apache-2.0 WITH Unknown-exception", APACHE), /Unknown-exception/);
  assert.throws(() => pick(null, MIT), /demo 1\.0.*no license/);
  assert.equal(pick("SSPL-1.0 OR MIT", MIT).used, "MIT");
});

test("rejects an expression it cannot read", () => {
  assert.throws(() => pick("MIT Apache-2.0", MIT), /demo 1\.0/);
  assert.throws(() => pick("(MIT OR Apache-2.0", MIT), /demo 1\.0/);
});

test("stores texts once even if their spacing differs", () => {
  const store = new TextStore();
  assert.equal(store.add("one  two\r\n"), store.add("\none two"));
  assert.notEqual(store.add("three"), 0);
  assert.deepEqual(store.texts, ["one  two", "three"]);
});
