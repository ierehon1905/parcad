import { takeReturnedBrief } from "./brief";
import { isObject, list, normalize, spelled, unknownKeys } from "../selectors";
import { runState } from "./state";
import { holderOfBodies, returnedBodies } from "./build";
import { Frame, byNearness } from "./frames";
import { Group, group } from "./group";
import { HolesSizedEarly, type HoleCalibration } from "./holes";
import { FileError, PART_KEYS, __parcadCompile, __parcadFileBody, __parcadFrames, __parcadLabelledPartKeys, __parcadPartBody, __parcadShadowedBuiltinMessage, __parcadShadowedBuiltins, fileKey, type FileFrame } from "./modules";
import { describeArgument } from "./selections";
import { Shape } from "./shape";
import { Typeface } from "./text";

// ---------------------------------------------------------------------------
// One part inside another. A saved part is a template: `partParams` declares
// what it takes, and `importPart` runs it with the importer's values.
// ---------------------------------------------------------------------------

/** @internal How a runner hands over a saved part's source by name, or throws why it cannot. */
export type PartReader = (name: string) => string;

/**
 * @internal Install how this runner reads saved parts, and the names it runs
 * every script with, so an imported part sees exactly what its importer does.
 */
export function __parcadReadPartsWith(reader: PartReader | undefined, api: Record<string, unknown>): void {
  runState.partReader = reader;
  runState.partApi = api;
}

/**
 * @internal How a runner hands over a font file's glyph table, read in Rust
 * (crates/parcad-font), or throws why it cannot. `file` is in the folder of
 * `part`, the imported part laying the text out, or of the script itself when
 * `part` is undefined.
 */
export type FontReader = (file: string, characters: string, part: string | undefined) => FontTable;

/** @internal A font as `glyphs.ts` holds the built-in one: metrics, a line per glyph, kerning classes. */
export interface FontTable {
  font: { unitsPerEm: number; capHeight: number; xHeight: number; ascender: number; descender: number; lineGap: number; name?: string };
  /** Characters asked for that the font has no glyph for. */
  missing: string;
  /** Characters whose outlines cross each other or themselves. */
  overlapping?: string;
  glyphs: string[];
  kerning: { left: string[]; right: string[]; pairs: string };
}

/** The fonts this run has read, by part and file: each with every character asked of it so far. */
const typefaces = new Map<string, Typeface>();

/** @internal Install how this runner reads a part's own fonts; forgets every font read before. */
export function __parcadReadFontsWith(reader: FontReader | undefined): void {
  runState.fontReader = reader;
  typefaces.clear();
}

interface ImportFrame {
  name: string;
  given: Record<string, unknown>;
  declared: boolean;
  /** Which import of the session this is: two of one part are two. */
  run: number;
  /** What this part's own brief says of holes, once it has been called. */
  holes?: HoleCalibration;
  /** The same, from a first run of this import that stopped at it. */
  seededHoles?: HoleCalibration;
  /** The room its brief says two pieces of a joint need, mm. */
  jointGapMm?: number;
}

const MAX_IMPORT_DEPTH = 16;

/** @internal A part's variants as a runner hands them to the host, beside the graph and never in it. */
export interface DeclaredVariants {
  /** The variant the part opens as: the one that overrides nothing, or `default` when none is named so. */
  default: string;
  /** The one this run built. */
  built: string;
  /** Every variant, the default first, with the parameters that differ between them, worked out. */
  variants: { name: string; params: Record<string, unknown> }[];
  /** The bodies `sameInEvery` checks of this variant name. */
  same_in_every?: { body: string; in_place: boolean; why?: string }[];
}

/** @internal The variants the part `__parcadRunPart` ran declares; undefined for a part with none. */
export function __parcadTakeVariants(): DeclaredVariants | undefined {
  const taken = runState.declaredVariants;
  runState.declaredVariants = undefined;
  return taken;
}

/** A refusal about the importer's own call, which the importer reports as its line rather than the imported part's. */
class ImportRefusal extends Error {}

/** What a part returns, as `importPart` hands it back: a shape, or a multi-body part's object of bodies. */
export type ImportedPart = Shape & { [body: string]: any };

/** What `partParams` returns: each parameter's value, a derived one as what its function works out. */
export type PartParams<T> = { readonly [K in keyof T]: T[K] extends (...args: any[]) => infer R ? R : T[K] };

/**
 * The forms a part is made in: the second argument of {@link partParams}.
 *
 * - `variants` names each and what it overrides; `{}` names the part as it
 *   opens, which is called `default` when none does.
 * - `evaluate_part { variant: "all" }` builds and judges every one, and
 *   saving or exporting refuses while any of them fails.
 * - A variant answers "which one do I make": print two and you hold two
 *   different things. A lid open and a lid shut are one variant, and a
 *   `turns` check. A form whose fixes this one would not want is another
 *   part, and both `importPart` what they share.
 * - `{ sameInEvery: "cap" }` among the checks holds a body to one shape in
 *   every variant.
 *
 * @remarks
 * The set is named and short on purpose: three flags are eight points and ten
 * are a thousand, and what people make is a few of them (docs/DSL_GAPS.md,
 * "variants as data").
 */
export interface VariantRules<P = any> {
  /** Each variant's name and the parameters it overrides. */
  variants?: { [name: string]: Partial<P> };
  /** Given the worked-out parameters: a sentence naming the fix for values that make no part, anything falsy otherwise. */
  refuse?: (p: P) => string | false | 0 | null | undefined | void;
}

/**
 * Declare the values this part takes, and read them: what another part passes
 * when it imports this one, or the variant of it being built.
 *
 * - Returns `defaults` with what is passed laid over them. Call it once per
 *   part, in any of its files.
 * - `variants` names the forms the part is made in ({@link VariantRules});
 *   never a flag to edit by hand.
 * - Two that differ only by where a body stands are one, and a `turns` check.
 * - A function default is worked out from the others; for a function value
 *   write `null`.
 * - `refuse` returns a sentence for values that make no part.
 * - An importer or a variant sets only keys in `defaults`, each of its
 *   default's type; a default of `null` takes any.
 *
 * @example
 *     const p = partParams(
 *       { od: 8, bore: 3.4, height: 10, flange: (q) => q.height > 15 },
 *       {
 *         variants: { usual: {}, tall: { height: 30 }, heavy: { od: 12, bore: 5.5 } },
 *         refuse: (q) => q.od < q.bore + 2 && `a ${q.bore} bore leaves no wall in ${q.od}; make od ${q.bore + 2} or more`,
 *       },
 *     );
 *     const bore = cylinder(p.bore / 2, p.height + 1);
 *     const tube = cylinder(p.od / 2, p.height);
 *     return (p.flange ? tube.union(cylinder(p.od, 2).at(0, 0, 1 - p.height / 2)) : tube).cut(bore);
 *
 * @remarks
 * Every variant is worked out when the part declares them, so a misspelt key
 * or two variants that are one part are refused whichever variant is built.
 */
export function partParams<T extends Record<string, unknown>>(defaults: T, rules: VariantRules<NoInfer<PartParams<T>>> = {}): PartParams<T> {
  if (!isObject(defaults) || defaults instanceof Shape) {
    throw new Error(`partParams() takes this part's defaults as an object, e.g. partParams({ height: 10 }); got ${describeArgument(defaults)}`);
  }
  const frame = runState.importing[runState.importing.length - 1];
  if (frame ? frame.declared : runState.topLevelDeclared) {
    throw new Error("partParams() is called once per part; put every parameter in that one call");
  }
  if (frame) frame.declared = true;
  else runState.topLevelDeclared = true;

  const declared = readVariants(defaults, rules as VariantRules);
  if (!frame) {
    const built = runState.askedVariant === undefined || runState.askedVariant === "default" ? declared?.variants[0] : declared?.variants.find(({ name }) => name === runState.askedVariant);
    if (runState.askedVariant !== undefined && built === undefined) {
      throw new Error(declared ? noSuchVariant("this part", declared, runState.askedVariant) : noVariants("this part", runState.askedVariant));
    }
    if (declared && built) {
      runState.declaredVariants = { default: declared.variants[0].name, built: built.name, variants: telling(declared.variants) };
      return Object.freeze({ ...built.params }) as PartParams<T>;
    }
    return Object.freeze(workedOut(defaults, {})) as PartParams<T>;
  }

  const call = `importPart(${JSON.stringify(frame.name)})`;
  let given = frame.given;
  // `variant` picks one, unless it is a parameter this part takes by that name.
  if ("variant" in given && !Object.hasOwn(defaults, "variant")) {
    const { variant, ...overrides } = given;
    if (!declared) throw new ImportRefusal(noVariants(frame.name, variant));
    const picked = variant === "default" ? declared.variants[0] : declared.variants.find(({ name }) => name === variant);
    if (!picked) throw new ImportRefusal(noSuchVariant(frame.name, declared, variant));
    given = { ...picked.overrides, ...overrides };
  }
  const refusal = wrongParams(defaults, frame.given === given ? given : omit(frame.given, "variant"), {
    took: (named) => `${call} was given ${named}, which ${frame.name} does not take`,
    gave: (key) => `${call} gave ${key}`,
  });
  if (refusal) throw new ImportRefusal(refusal);
  const params = workedOut(defaults, given);
  const refused = refusedBy(rules as VariantRules, params);
  if (refused) {
    const near = declared && nearest(declared, params);
    throw new ImportRefusal(`${call} asks for values ${frame.name} refuses: ${refused}${near ? `. The nearest variant it declares is ${JSON.stringify(near.name)}` : ""}`);
  }
  return Object.freeze(params) as PartParams<T>;
}

interface Variant {
  name: string;
  overrides: Record<string, unknown>;
  params: Record<string, unknown>;
}

/** The most variants a part declares: a save builds and judges every one. */
const VARIANTS_MAX = 32;

/** What a variant's name may be: it ends up in a file's name and on a command line. */
const VARIANT_NAME = /^[\p{L}\p{N}](?:[\p{L}\p{N} ._+-]{0,38}[\p{L}\p{N}+])?$/u;

const RULE_KEYS = ["variants", "refuse"];

const RULE_SYNONYMS: Record<string, string> = { variant: "variants", presets: "variants", configurations: "variants", configs: "variants", refuses: "refuse", validate: "refuse", invalid: "refuse" };

/**
 * The variants `rules` declares over `defaults`, worked out and held to each
 * other, the default first: the one that overrides nothing, or one called
 * `default` put there when none is. Undefined for a part that declares none.
 */
function readVariants(defaults: Record<string, unknown>, rules: VariantRules): { variants: Variant[] } | undefined {
  if (!isObject(rules) || rules instanceof Shape) {
    throw new Error(`partParams() takes its variants in a second object, partParams({ width: 80 }, { variants: { small: { width: 50 } } }); got ${describeArgument(rules)}`);
  }
  const unknown = unknownKeys(rules as Record<string, unknown>, RULE_KEYS, (key, value) => {
    const meant = RULE_SYNONYMS[normalize(key)];
    return meant === undefined ? undefined : spelled(meant, value);
  });
  if (unknown) throw new Error(`partParams()'s second argument ${unknown}. Its keys are ${list(RULE_KEYS)}.`);
  if (rules.refuse !== undefined && typeof rules.refuse !== "function") {
    throw new Error(`partParams() refuse is a function of the parameters that returns a sentence for values that make no part, or nothing; got ${describeArgument(rules.refuse)}`);
  }
  const plain: Variant = { name: "default", overrides: {}, params: workedOut(defaults, {}) };
  const refusedAsItOpens = refusedBy(rules, plain.params);
  if (refusedAsItOpens) throw new Error(`partParams()'s own defaults are values it refuses: ${refusedAsItOpens}`);
  if (rules.variants === undefined) return undefined;
  if (!isObject(rules.variants) || rules.variants instanceof Shape) {
    throw new Error(`partParams() variants is an object of names, each with what it overrides: variants: { small: { width: 50 } }; got ${describeArgument(rules.variants)}`);
  }
  const named = Object.entries(rules.variants);
  if (named.length === 0) return undefined;
  if (named.length > VARIANTS_MAX) {
    throw new Error(`partParams() declares ${named.length} variants; at most ${VARIANTS_MAX}, since a save builds and judges every one. Name the ones that are made, not every combination`);
  }
  const variants = named.map(([name, overrides]): Variant => {
    const who = `variant ${JSON.stringify(name)}`;
    if (!VARIANT_NAME.test(name)) {
      throw new Error(`${who}: a variant's name goes into file names, so it is letters, digits, spaces and . _ + -, up to 40, starting with a letter or digit, like "small" or "60 mm"`);
    }
    // An object lists such keys by size whatever order they are written in, and the first that overrides nothing is the default.
    if (/^\d+$/.test(name)) throw new Error(`${who}: a name that is only a number is listed by its size and not where you wrote it; say what it is, like "${name} mm"`);
    if (name.toLowerCase() === "all") throw new Error(`${who}: "all" asks for every variant, so none may be called that; name it for what it is`);
    if (!isObject(overrides) || overrides instanceof Shape) {
      throw new Error(`${who} is written as the parameters it overrides, ${name}: { width: 50 }, or {} for the part as it opens; got ${describeArgument(overrides)}`);
    }
    const wrong = wrongParams(defaults, overrides, { took: (keys) => `${who} sets ${keys}, which this part does not take`, gave: (key) => `${who} gives ${key}` });
    if (wrong) throw new Error(wrong);
    const params = workedOut(defaults, overrides);
    const refused = refusedBy(rules, params);
    if (refused) throw new Error(`${who} is values this part refuses: ${refused}`);
    return { name, overrides, params };
  });
  const asAFile = (name: string) => name.normalize("NFC").toLowerCase();
  variants.forEach((variant, i) => {
    const sameFile = variants.slice(0, i).find((other) => asAFile(other.name) === asAFile(variant.name));
    if (sameFile) {
      throw new Error(`variants ${JSON.stringify(sameFile.name)} and ${JSON.stringify(variant.name)} differ only by case, and an export is named after its variant: on macOS and Windows one would overwrite the other; rename one`);
    }
    const twin = variants.slice(0, i).find((other) => sameParams(other.params, variant.params));
    if (twin) throw new Error(`variants ${JSON.stringify(twin.name)} and ${JSON.stringify(variant.name)} give every parameter the same value, so they are one part; keep one, or change what it overrides`);
  });
  const opens = variants.findIndex((variant) => sameParams(variant.params, plain.params));
  const takesDefault = variants.findIndex(({ name }) => asAFile(name) === "default");
  if (takesDefault >= 0 && takesDefault !== opens) {
    throw new Error(`variant ${JSON.stringify(variants[takesDefault].name)}: that name is the part as it opens, with nothing overridden; give this one a name of its own`);
  }
  return { variants: opens < 0 ? [plain, ...variants] : [variants[opens], ...variants.filter((_, i) => i !== opens)] };
}

/**
 * Every parameter's value with `given` laid over `defaults`, a function
 * default called with the others, which it may read in any order.
 */
function workedOut(defaults: Record<string, unknown>, given: Record<string, unknown>): Record<string, unknown> {
  const keys = Object.keys(defaults);
  const done: Record<string, unknown> = {};
  const working: string[] = [];
  const read = (key: string): unknown => {
    if (Object.hasOwn(done, key)) return done[key];
    let value = Object.hasOwn(given, key) ? given[key] : defaults[key];
    if (!Object.hasOwn(given, key) && typeof value === "function") {
      if (working.includes(key)) {
        throw new Error(`partParams() works ${key} out from itself: ${[...working.slice(working.indexOf(key)), key].join(" reads ")}; give one of them a plain default`);
      }
      working.push(key);
      value = (value as (p: unknown) => unknown)(params);
      working.pop();
      if (value === undefined || typeof value === "function") {
        throw new Error(`partParams() works ${key} out with a function, which returned ${describeArgument(value)}; return its value. ${takesAFunction(key)}`);
      }
    }
    done[key] = value;
    return value;
  };
  const others = Object.defineProperties({}, Object.fromEntries(keys.map((key) => [key, { enumerable: true, get: () => read(key) }])));
  const params = checkedReads(others, keys, () => {
    const key = working[working.length - 1];
    return `partParams() works ${key} out from the other parameters, and its function takes them for one value; read the ones it needs, ${key}: (q) => q.${keys.find((other) => other !== key) ?? "width"}. ${takesAFunction(key)}`;
  });
  return Object.fromEntries(keys.map((key) => [key, read(key)]));
}

/** What to write where a function is the value and not how to work one out. */
const takesAFunction = (key: string) => `For a parameter that takes a function, write ${key}: null and use your own when it is null`;

/**
 * `params` as a rule reads it: a name that is no parameter throws, where
 * undefined would pass for false, and so does all of them read as one value.
 */
function checkedReads(params: object, keys: string[], asOneValue: () => string): Record<string, unknown> {
  return new Proxy(params as Record<string, unknown>, {
    get(target, key, receiver) {
      if (key === Symbol.toPrimitive) throw new Error(asOneValue());
      if (typeof key === "string" && !(key in target) && key !== "toJSON") {
        throw new Error(`partParams() has no parameter ${key}; it has ${list(keys)}`);
      }
      return Reflect.get(target, key, receiver);
    },
  });
}

/** What `refuse` says of these values, if it refuses them. */
function refusedBy(rules: VariantRules, params: Record<string, unknown>): string | undefined {
  const asOneValue = () => `partParams() refuse is given every parameter, and takes them for one value; read the ones it needs, refuse: (q) => q.${Object.keys(params)[0] ?? "width"} < 30 && "..."`;
  const said = rules.refuse?.(checkedReads({ ...params }, Object.keys(params), asOneValue));
  if (!said) return undefined;
  if (typeof said !== "string") {
    throw new Error(`partParams() refuse returns a sentence naming the fix, or nothing: refuse: (p) => p.width < 30 && "make width 30 or more"; it returned ${describeArgument(said)}`);
  }
  return said.trim().replace(/\.$/, "");
}

/** Why `given` cannot be laid over `defaults`: a key the part does not take, or a value of another type than its default. */
function wrongParams(
  defaults: Record<string, unknown>,
  given: Record<string, unknown>,
  say: { took: (named: string) => string; gave: (key: string) => string },
): string | undefined {
  const keys = Object.keys(defaults);
  const unknown = Object.keys(given).filter((key) => !keys.includes(key));
  if (unknown.length) {
    const named = unknown.map((key) => {
      const own = keys.find((k) => normalize(k) === normalize(key));
      return own === undefined ? key : `${key} (write ${spelled(own, given[key])})`;
    });
    const worked = workedOut(defaults, {});
    const takes = keys.length ? `takes ${list(keys.map((k) => `${k} (default ${describeArgument(worked[k])})`))}` : "takes no parameters";
    return `${say.took(list(named))}; it ${takes}`;
  }
  for (const [key, value] of Object.entries(given)) {
    const got = kindOf(value);
    if (typeof defaults[key] === "function" && got === "function") {
      return `${say.gave(key)} as a function; its default is one because ${key} is worked out from the other parameters, so give its value. ${takesAFunction(key)}`;
    }
    const usual = typeof defaults[key] === "function" ? workedOut(defaults, omit(given, key))[key] : defaults[key];
    const want = kindOf(usual);
    if (want === "null") continue;
    const unbounded = got === "number" && !Number.isFinite(value as number);
    if (got !== want || unbounded) {
      return (
        `${say.gave(key)} as ${describeArgument(value)}, ${unbounded ? "not a finite number" : article(got)}; ` +
        `its default is ${describeArgument(usual)}, ${article(want)}`
      );
    }
  }
  return undefined;
}

function omit(from: Record<string, unknown>, key: string): Record<string, unknown> {
  const { [key]: _, ...rest } = from;
  return rest;
}

function sameValue(a: unknown, b: unknown): boolean {
  return Object.is(a, b) || (isObject(a) || Array.isArray(a) ? !(a instanceof Shape) && JSON.stringify(a) === JSON.stringify(b) : false);
}

function sameParams(a: Record<string, unknown>, b: Record<string, unknown>): boolean {
  return Object.keys(a).every((key) => sameValue(a[key], b[key]));
}

/** Each variant with the parameters that tell it from the others: what every one of them shares is in the script. */
function telling(variants: Variant[]): DeclaredVariants["variants"] {
  const [first] = variants;
  const keys = Object.keys(first.params).filter((key) => variants.some(({ params }) => !sameValue(params[key], first.params[key])));
  const shown = (value: unknown) => (typeof value === "number" && Number.isFinite(value) ? Number(value.toPrecision(9)) : kindOf(value) === "shape" || typeof value === "function" ? describeArgument(value) : value);
  return variants.map(({ name, params }) => ({ name, params: Object.fromEntries(keys.map((key) => [key, shown(params[key])])) }));
}

/** The declared variant that differs from `params` in the fewest parameters. */
function nearest({ variants }: { variants: Variant[] }, params: Record<string, unknown>): Variant {
  const apart = (variant: Variant) => Object.keys(params).filter((key) => !sameValue(params[key], variant.params[key])).length;
  return variants.reduce((best, variant) => (apart(variant) < apart(best) ? variant : best));
}

function noVariants(who: string, asked: unknown): string {
  return `variant ${describeArgument(asked)} was asked for, and ${who} declares no variants; it declares them beside its parameters: partParams({ width: 80 }, { variants: { small: { width: 50 } } })`;
}

function noSuchVariant(who: string, { variants }: { variants: Variant[] }, asked: unknown): string {
  const names = variants.map(({ name }) => name);
  const meant = typeof asked === "string" ? names.find((name) => normalize(name) === normalize(asked)) : undefined;
  return `${who} has no variant ${describeArgument(asked)}${meant ? `; write ${JSON.stringify(meant)}` : ""}; its variants are ${list(names.map((name) => JSON.stringify(name)))}`;
}

function kindOf(value: unknown): string {
  if (value === null || value === undefined) return "null";
  if (value instanceof Shape) return "shape";
  if (Array.isArray(value)) return "array";
  return typeof value;
}

function article(kind: string): string {
  return /^[aeiou]/.test(kind) ? `an ${kind}` : `a ${kind}`;
}

/**
 * Build another saved part inside this one, with its parameters set.
 *
 * - `name` is the part's name in the parts list, e.g. `"Fasteners/spacer"`;
 *   its saved `part.js` runs, not an unsaved edit of it.
 * - `params` overrides what that part's `partParams` declares;
 *   `{ variant: "tall" }` starts from a variant of it.
 * - Returns a shape, placed with `.at()`, or an object of bodies: `jar.lid`,
 *   or all of them, `jar.bodies`.
 * - Its tags come along; tag the import itself to tell two copies apart.
 * - So do the frames it names: `part.anchor("usb")` is one where the import
 *   now stands, to place against with `.in()` or `mate`; `part.anchors()`
 *   lists them, on whichever body has each.
 *
 * @example
 *     const spacer = importPart("spacer", { height: 12 });
 *     return box(40, 20, 4).union(spacer.at(0, 0, 8));
 *
 * @remarks
 * The imported part's `brief` stays its own: it is not judged here, and its
 * holes are drawn by it as when it is built alone. One printer prints the
 * assembly, so the importer's `holeFits` wins for a hole both state, and the
 * importer's `drawHolesLarger` for one neither gives a tested diameter. Its
 * notes arrive labelled with its name, and everything it makes reports the `importPart` line as where it
 * was made, so an error or a treatment hover points into the importer.
 */
export function importPart(name: string, params: Record<string, unknown> = {}): ImportedPart {
  if (typeof name !== "string" || !name.trim()) {
    throw new Error(`importPart() takes a part's name first, as the parts list writes it, e.g. importPart("Fasteners/spacer"); got ${describeArgument(name)}`);
  }
  if (!isObject(params) || params instanceof Shape) {
    throw new Error(`importPart(${JSON.stringify(name)}, ...) takes its parameters as an object, e.g. { height: 12 }; got ${describeArgument(params)}`);
  }
  if (runState.importing.some((frame) => frame.name === name)) {
    const chain = [...runState.importing.map((frame) => frame.name), name].join(" → ");
    throw new Error(`importPart(${JSON.stringify(name)}) would import a part into itself: ${chain}`);
  }
  if (runState.importing.length >= MAX_IMPORT_DEPTH) {
    throw new Error(`importPart(${JSON.stringify(name)}) is ${MAX_IMPORT_DEPTH} imports deep; flatten the chain`);
  }
  if (!runState.partReader || !runState.partApi) {
    throw new Error("importPart() cannot read saved parts here; build the part in parcad, where they are");
  }
  const source = runState.partReader(name);
  const api = runState.partApi;
  const names = Object.keys(api);

  let fn: (...args: unknown[]) => unknown;
  try {
    fn = __parcadCompile(names, __parcadPartBody(__parcadFileBody(name, "part.js", source)), name, "part.js");
  } catch (e) {
    const at = e as { file?: string; line?: number };
    const where = typeof at.line === "number" ? ` at line ${at.line}${at.file && at.file !== "part.js" ? ` of ${at.file}` : ""}` : "";
    throw new Error(`${name} did not parse${where}: ${messageOf(e)}`);
  }
  const [label] = __parcadLabelledPartKeys(source);
  if (label) throw new Error(`${name}: ${label.message}`);

  const frame: ImportFrame = { name, given: params, declared: false, run: ++runState.importRuns };
  const before = { notes: runState.notes.length, notesChars: runState.notesChars, notesDropped: runState.notesDropped, asked: runState.holesAsked.length, cutsMarked: runState.cutsMarked, primitives: runState.roundPrimitives.length };
  const outerBrief = runState.declaredBrief;
  const outerCallStack = runState.importCallStack;
  runState.importCallStack ??= new Error().stack;
  runState.importing.push(frame);
  let result: unknown;
  const run = () => {
    const returned = fn(...names.map((n) => api[n]));
    if (!(returned instanceof Shape) && !(returned instanceof Group)) takeReturnedBrief(returned);
    return isObject(returned) && !(returned instanceof Shape) && !(returned instanceof Group) ? withBodiesSpread(returned) : returned;
  };
  try {
    try {
      result = run();
    } catch (e) {
      if (!(e instanceof HolesSizedEarly) || e.frame !== frame) throw e;
      // Its brief came after holes it sizes: run the import again with it, as if the first had not been.
      runState.notes.length = before.notes;
      runState.notesChars = before.notesChars;
      runState.notesDropped = before.notesDropped;
      runState.holesAsked.length = before.asked;
      runState.cutsMarked = before.cutsMarked;
      for (const [key, index] of runState.holesAskedAt) if (index >= before.asked) runState.holesAskedAt.delete(key);
      for (const [key, sized] of runState.sizings) if (sized.frames.includes(frame)) runState.sizings.delete(key);
      runState.roundPrimitives.length = before.primitives;
      for (const key of [...runState.loadedFiles.keys()]) if (key.startsWith(fileKey(name, ""))) runState.loadedFiles.delete(key);
      runState.importing.length = runState.importing.indexOf(frame) + 1;
      runState.filesRunning = [];
      Object.assign(frame, { declared: false, holes: undefined, seededHoles: e.calibration });
      result = run();
    }
  } catch (e) {
    // A refusal of this call is the importer's line; deeper ones arrive here
    // already plain, as a line of this part.
    if (e instanceof ImportRefusal) throw new Error(e.message);
    if (!(e instanceof Error)) throw e;
    const at: FileFrame | undefined =
      e instanceof FileError ? (e.part === name ? { part: name, file: e.file, line: e.line } : undefined) : __parcadFrames(e.stack).find((f) => f.part === name);
    const shadowed = e instanceof ReferenceError ? __parcadShadowedBuiltins(source, names) : [];
    const why = shadowed.length ? __parcadShadowedBuiltinMessage(shadowed, e.message) : e.message;
    const where = at ? ` at line ${at.line}${at.file === "part.js" ? "" : ` of ${at.file}`}` : "";
    throw new Error(`${name} threw${where}: ${why}`);
  } finally {
    runState.importing.pop();
    runState.declaredBrief = outerBrief;
    runState.importCallStack = outerCallStack;
  }

  const given = Object.keys(params);
  if (given.length && !frame.declared) {
    if (given.includes("variant")) throw new Error(`importPart(${JSON.stringify(name)}): ${noVariants(name, params.variant)}`);
    throw new Error(
      `importPart(${JSON.stringify(name)}) was given ${list(given)}, but ${name} takes no parameters: it never calls partParams(). ` +
        `Add partParams({ ${given.map((k) => `${k}: ...`).join(", ")} }) to it, or import it without them`,
    );
  }
  if (!(result instanceof Shape) && !(result instanceof Group) && !isObject(result)) {
    throw new Error(`${name} returned ${describeArgument(result)}; importPart needs a part that returns a shape, a group, or an object of named shapes`);
  }
  if (result instanceof Shape || result instanceof Group) {
    withBodiesToSpread(name, result);
  } else if (Object.isExtensible(result)) {
    const object = result as Record<string, unknown>;
    withBodyAnchors(name, object);
    withBodyGroup(object);
    withBodiesAlone(object);
    // Its variants are its own: what must be the same in every one of them says nothing of the part importing one.
    if (Array.isArray(object.checks)) object.checks = object.checks.filter((check) => !isObject(check) || check.sameInEvery === undefined);
  }
  return result as ImportedPart;
}

/** What an import gives of a part that names its bodies in `bodies`: the same as if it had spread them, so `jar.lid` holds however jar.js is written. */
function withBodiesSpread(returned: Record<string, unknown>): Record<string, unknown> {
  const holder = holderOfBodies(returned);
  // A group() stays at `jar.bodies`, where a saved importer places it whole.
  if (holder === returned || holder instanceof Group) return returned;
  const { bodies: _, ...wholePart } = returned;
  return { ...holder, ...wholePart };
}

/** `...jar.bodies` of a part that returns a group() or one shape: the group's bodies, or a refusal, where JavaScript would spread nothing and say nothing. */
function withBodiesToSpread(name: string, result: Shape | Group): void {
  if (result instanceof Group) {
    const bodies = () => Group.prototype.bodies.call(result);
    for (const [body, value] of Object.entries(bodies())) Object.defineProperty(bodies, body, { value, enumerable: true, configurable: true });
    Object.defineProperty(result, "bodies", { value: bodies, enumerable: false, configurable: true });
    return;
  }
  const get = (): never => {
    throw new Error(`${name} returns one shape, so it has no bodies to spread; name it: bodies: { ${name.split("/").at(-1)}: importPart(${JSON.stringify(name)}) }`);
  };
  Object.defineProperty(result, "bodies", { get, enumerable: false, configurable: true });
}

/** `jar.bodies`, an imported part's bodies without its checks or its mechanism; not enumerable, so spreading the part spreads each body once. */
function withBodiesAlone(object: Record<string, unknown>): void {
  if (Object.prototype.hasOwnProperty.call(object, "bodies")) return;
  const bodies = Object.fromEntries(Object.entries(object).filter(([key]) => !PART_KEYS.includes(key)));
  Object.defineProperty(object, "bodies", { value: bodies, enumerable: false, configurable: true });
}

/**
 * Attach a non-enumerable `.group()` helper on a multi-body imported part so
 * callers can turn it into a composable `Group` without disturbing body keys.
 */
function withBodyGroup(object: Record<string, unknown>): void {
  if (Object.prototype.hasOwnProperty.call(object, "group")) return;
  const toGroup = (): Group => {
    const bodies: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(object)) {
      if (!PART_KEYS.includes(key)) bodies[key] = value;
    }
    return group(bodies as Record<string, Shape | Group>);
  };
  Object.defineProperty(object, "group", { value: toGroup, enumerable: false, configurable: true });
}

/**
 * A multi-body part's object given `anchor(name)` and `anchors()`, which find
 * an anchor on whichever body has it; not enumerable, so they are never bodies.
 */
function withBodyAnchors(part: string, object: Record<string, unknown>): void {
  // By the path a script reads each one by: `lid`, or `display.ring` for one in a group.
  const bodies = () => returnedBodies(object).flatMap(({ name, value, group }): [string, Shape][] => (value instanceof Shape ? [[[...group, name].join("."), value]] : []));
  const holding = (anchor: string) => bodies().filter(([, body]) => Shape.anchorNamesOf(body).includes(anchor));
  const anchor = (anchorName: string, ...rest: unknown[]): Frame => {
    if (rest.length > 0) {
      throw new Error(
        `${part}'s anchor(name) reads an anchor off whichever of its bodies has it; to declare one, declare it on the body: ${part}.body.anchor(name, frame). Got .anchor(${[anchorName, ...rest].map(describeArgument).join(", ")}).`,
      );
    }
    const found = holding(anchorName);
    if (found.length === 1) return found[0][1].anchor(anchorName);
    if (found.length > 1) {
      const names = found.map(([body]) => body);
      throw new Error(`"${anchorName}" is an anchor of ${list(names)}, bodies of ${part}: read it from the one you mean, part.${names[0]}.anchor(${JSON.stringify(anchorName)}).`);
    }
    const every = bodies().flatMap(([body, shape]) => Shape.anchorNamesOf(shape).map((n) => ({ n, body })));
    if (!every.length) throw new Error(`no body of ${part} has an anchor, so none is called "${anchorName}"; ${part} declares them with body.anchor(name, frame).`);
    const where = byNearness(anchorName, [...new Set(every.map((e) => e.n))]).map((n) => `"${n}" (${list(every.filter((e) => e.n === n).map((e) => e.body))})`);
    throw new Error(`no body of ${part} has an anchor "${anchorName}"; its anchors are ${list(where)}.`);
  };
  const anchors = (): Record<string, Frame> => {
    const all: Record<string, Frame> = {};
    for (const [, body] of bodies()) {
      for (const n of Shape.anchorNamesOf(body)) {
        if (Object.prototype.hasOwnProperty.call(all, n)) continue;
        try {
          all[n] = anchor(n);
        } catch (e) {
          Object.defineProperty(all, n, { enumerable: true, get: () => { throw e; } });
        }
      }
    }
    return all;
  };
  for (const [key, value] of [["anchor", anchor], ["anchors", anchors]] as const) {
    if (!Object.prototype.hasOwnProperty.call(object, key) || (object[key] as { bodyAnchors?: true })?.bodyAnchors) {
      Object.defineProperty(object, key, { value: Object.assign(value, { bodyAnchors: true }), enumerable: false, configurable: true });
    }
  }
}

function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export { type ImportFrame, messageOf, noVariants, typefaces };
