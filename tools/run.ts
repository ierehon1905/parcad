#!/usr/bin/env bun
/**
 * Headless DSL runner: script in, intent graph JSON out.
 *
 *   bun tools/run.ts examples/bracket.js > graph.json
 *   ./target/release/parcad graph.json --out out --regions
 *   bun tools/run.ts part.js --parts ~/Library/Application\ Support/parcad
 *
 * `importPart(name)` reads `name.parcad/part.js` or `name.js` under `--parts`,
 * or beside the script when that is not given. `text(…, { font })` reads the
 * font from the folder of the part laying it out, through the Rust reader:
 * `cargo run -p parcad-font`, or the binary `PARCAD_FONT_READER` names.
 *
 * The GUI runs scripts in the webview and this runs them in bun, but both use
 * the same DSL and both hand the same JSON to the same core. Keeping the script
 * layer outside the Rust binary is what lets that be true.
 */

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import * as dsl from "../app/src/dsl";
import { Shape, build } from "../app/src/dsl";

const args = process.argv.slice(2);
const partsAt = args.indexOf("--parts");
const partsDir = partsAt >= 0 ? args.splice(partsAt, 2)[1] : undefined;
const file = args[0];
if (!file || (partsAt >= 0 && !partsDir)) {
  console.error("usage: bun tools/run.ts <script.js> [--parts DIR]");
  process.exit(2);
}

const source = readFileSync(file, "utf8");
const names = Object.keys(dsl);
const root = partsDir ?? dirname(file);

/** Where a saved part's script is, in either of the forms `projects.rs` reads. */
function partPath(name: string): string {
  const segments = name.split("/");
  if (name.startsWith("/") || segments.some((s) => s === "" || s === "." || s === "..")) {
    throw new Error(`importPart(${JSON.stringify(name)}): a part's name is a path inside the parts folder, like "Fasteners/spacer"`);
  }
  for (const path of [join(root, `${name}.parcad`, "part.js"), join(root, `${name}.js`)]) {
    if (existsSync(path)) return path;
  }
  throw new Error(`importPart(${JSON.stringify(name)}): no part at ${join(root, name)}(.parcad|.js); pass --parts DIR for another folder`);
}
dsl.__parcadReadPartsWith((name) => readFileSync(partPath(name), "utf8"), dsl as Record<string, unknown>);

/** A font file in the folder of `part` (the script's own when undefined), read into its glyph table by crates/parcad-font. */
function readFont(font: string, characters: string, part: string | undefined): dsl.FontTable {
  if (!/\.(ttf|otf)$/i.test(font) || font.startsWith("/") || font.split("/").some((s) => s === "" || s.startsWith("."))) {
    throw new Error(`text's font ${JSON.stringify(font)} names a .ttf or .otf file in the part's own folder, like "Label.ttf" or "fonts/Label.otf"`);
  }
  const folder = dirname(part === undefined ? file : partPath(part));
  const path = join(folder, font);
  if (!existsSync(path)) {
    throw new Error(`text's font ${JSON.stringify(font)} is not in ${folder}, the folder ${part ?? file}'s script is in: put the .ttf or .otf file there`);
  }
  const reader = process.env.PARCAD_FONT_READER;
  const repo = join(import.meta.dir, "..");
  const run = reader
    ? spawnSync(reader, [path, characters], { encoding: "utf8" })
    : spawnSync("cargo", ["run", "-q", "--locked", "--release", "-p", "parcad-font", "--", path, characters], { cwd: repo, encoding: "utf8" });
  if (run.error) {
    throw new Error(`text's font ${JSON.stringify(font)} is read by the Rust reader, which did not start (${run.error.message}): install Rust, or set PARCAD_FONT_READER to a built parcad-font`);
  }
  if (run.status !== 0) throw new Error(`text's font ${JSON.stringify(font)} ${run.stderr.trim().replace(`${path} `, "")}`);
  return JSON.parse(run.stdout) as dsl.FontTable;
}
dsl.__parcadReadFontsWith(readFont);

let fn: (...args: unknown[]) => unknown;
try {
  fn = new Function(...names, dsl.__parcadPartBody(source)) as (...args: unknown[]) => unknown;
} catch (e) {
  console.error(`${file} did not parse: ${(e as Error).message}`);
  process.exit(1);
}
const [label] = dsl.__parcadLabelledPartKeys(source);
if (label) {
  console.error(`${file}: ${label.message}`);
  process.exit(1);
}

let result: unknown;
try {
  result = fn(...names.map((n) => (dsl as Record<string, unknown>)[n]));
} catch (e) {
  const shadowed = e instanceof ReferenceError ? dsl.__parcadShadowedBuiltins(source, names) : [];
  if (!shadowed.length) throw e;
  console.error(`${file} threw: ${dsl.__parcadShadowedBuiltinMessage(shadowed, (e as Error).message)}`);
  process.exit(1);
}
if (!(result instanceof Shape) && (typeof result !== "object" || result === null)) {
  console.error(
    `${file} must return a shape, or an object of named shapes for a part in several bodies, ` +
      "e.g.  return body.cut(hole)   or   return { base, lid }",
  );
  process.exit(1);
}

try {
  console.log(JSON.stringify(build(result as dsl.Part), null, 2));
} catch (e) {
  console.error(`${file}: ${(e as Error).message}`);
  process.exit(1);
}
