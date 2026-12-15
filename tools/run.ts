#!/usr/bin/env bun
/**
 * Headless DSL runner: script in, intent graph JSON out.
 *
 *   bun tools/run.ts examples/bracket.js > graph.json
 *   ./target/release/parcad graph.json --out out --regions
 *   bun tools/run.ts part.js --parts ~/Library/Application\ Support/parcad
 *
 * `importPart(name)` reads `name.parcad/part.js` or `name.js` under `--parts`,
 * or beside the script when that is not given. `import … from "./lib.js"`
 * reads the file beside the script, or beside the imported part's own. `text(…, { font })` reads the
 * font from the folder of the part laying it out, through the Rust reader:
 * `cargo run -p parcad-font`, or the binary `PARCAD_FONT_READER` names.
 *
 * `--variant NAME` builds one of the variants the part's `partParams`
 * declares, and `--variants` prints `{ graph, variants }`: beside the graph,
 * what it declares and which one this is.
 *
 * `--holes` prints `{ graph, holes }`: beside the graph, the holes the hole
 * helpers sized and the nodes drawn at each, which the corpus measures.
 *
 * The GUI runs scripts in the webview and this runs them in bun, but both use
 * the same DSL and both hand the same JSON to the same core. Keeping the script
 * layer outside the Rust binary is what lets that be true.
 */

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import * as dsl from "../app/src/dsl";
import { Shape, build } from "../app/src/dsl";
import { readFile as readModule } from "../app/src/modules";

const args = process.argv.slice(2);
const holesAt = args.indexOf("--holes");
const withHoles = holesAt >= 0;
if (withHoles) args.splice(holesAt, 1);
const variantsAt = args.indexOf("--variants");
const withVariants = variantsAt >= 0;
if (withVariants) args.splice(variantsAt, 1);
const variantAt = args.indexOf("--variant");
const variant = variantAt >= 0 ? args.splice(variantAt, 2)[1] : undefined;
const partsAt = args.indexOf("--parts");
const partsDir = partsAt >= 0 ? args.splice(partsAt, 2)[1] : undefined;
const file = args[0];
// Left unread, a mistyped --variant would print another variant's graph.
const unread = args[1];
if (!file || unread !== undefined || (partsAt >= 0 && !partsDir) || (variantAt >= 0 && !variant)) {
  if (unread !== undefined) console.error(`run.ts does not know ${JSON.stringify(unread)}`);
  console.error("usage: bun tools/run.ts <script.js> [--parts DIR] [--variant NAME] [--variants] [--holes]");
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

/** The `.js` files of the folder a part's script is in, as an import names them. */
function filesBeside(folder: string): string[] {
  const found: string[] = [];
  const walk = (dir: string, prefix: string, depth: number) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (entry.name.startsWith(".")) continue;
      if (entry.isDirectory() && depth < 4) walk(join(dir, entry.name), `${prefix}${entry.name}/`, depth + 1);
      else if (entry.isFile() && entry.name.endsWith(".js")) found.push(`${prefix}${entry.name}`);
    }
  };
  walk(folder, "", 0);
  return found.sort();
}
const bodies = new Map<string, string>();
dsl.__parcadReadFilesWith({
  read(part, name) {
    const folder = dirname(part === undefined ? file : partPath(part));
    const path = join(folder, name);
    if (!existsSync(path)) {
      const files = filesBeside(folder).filter((f) => f !== "part.js" && f !== basename(file));
      throw new Error(`there is no ${name} in ${folder}${files.length ? `; its files are ${files.join(", ")}` : ""}`);
    }
    return readFileSync(path, "utf8");
  },
  body(_part, name, text, isModule) {
    const key = `${isModule}\0${name}\0${text}`;
    const known = bodies.get(key);
    if (known !== undefined) return known;
    const body = readModule(name, text, isModule).body;
    bodies.set(key, body);
    return body;
  },
});

let fn: (...args: unknown[]) => unknown;
try {
  fn = dsl.__parcadCompile(names, dsl.__parcadPartBody(dsl.__parcadFileBody(undefined, "part.js", source)), undefined, "part.js");
} catch (e) {
  console.error(`${file}: ${dsl.__parcadFailure("the script did not parse", e, source).message}`);
  process.exit(1);
}
const [label] = dsl.__parcadLabelledPartKeys(source);
if (label) {
  console.error(`${file}: ${label.message}`);
  process.exit(1);
}

const graph = dsl.__parcadRunPart(
  () => {
    let result: unknown;
    dsl.__parcadTakeNotes();
    try {
      result = fn(...names.map((n) => (dsl as Record<string, unknown>)[n]));
    } catch (e) {
      if (dsl.__parcadRunsAgain(e)) throw e;
      const shadowed = e instanceof ReferenceError ? dsl.__parcadShadowedBuiltins(source, names) : [];
      const error = shadowed.length ? Object.assign(new Error(dsl.__parcadShadowedBuiltinMessage(shadowed, (e as Error).message)), { stack: (e as Error).stack }) : e;
      console.error(`${file}: ${dsl.__parcadFailure("the script threw", error, source).message}`);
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
      return build(result as dsl.Part);
    } catch (e) {
      if (dsl.__parcadRunsAgain(e)) throw e;
      console.error(`${file}: ${(e as Error).message}`);
      process.exit(1);
    }
  },
  withHoles ? () => true : undefined,
  variant,
);
const beside = { ...(withHoles && { holes: dsl.__parcadTakeHoles() }), ...(withVariants && { variants: dsl.__parcadTakeVariants() }) };
console.log(JSON.stringify(withHoles || withVariants ? { graph, ...beside } : graph, null, 2));
