/**
 * What is wrong with the part, then what the kernel measured: the editor
 * pane's second tab.
 *
 * It used to float over the viewport's corner. Over the part is the one place
 * a report must not be — it covered the dial it was describing — and nobody
 * read it there; a tab beside the code is a place of its own, and the count
 * on the tab and the dot on each body in the tree say whether to open it.
 *
 * Every value comes out of the `EvaluationSnapshot` the host built. This
 * component selects and labels; it never derives. Lessons it keeps:
 *
 * - The z range sits beside the size: a stand whose pegs were on the wrong face
 *   measured a plausible 45 mm tall and stood 5.5 mm below its own base.
 * - What the part stands on is a problem when it is under a tenth of the
 *   footprint, which is what eighteen stubs look like and a slab never does.
 * - A pair of two references says nothing about the part, and clear pairs
 *   collapse to the three tightest: a plant shelf of 20 bodies listed 190.
 * - The mesh's own numbers come last: they describe how the part is drawn.
 */

import type { ComponentChildren } from "preact";
import * as engine from "../engine";
import * as flagged from "../flagged";
import { fmt } from "../engine";
import { onEdge } from "../print-view";
import * as S from "../state";
import type { PrintFinding } from "../state";
import * as variants from "../variant-sweep";
import { StandingMark, type Standing } from "./components/StandingMark";

type Snapshot = NonNullable<typeof S.snapshot.value>;
type Body = NonNullable<Snapshot["named_bodies"]>[number];
type Pair = NonNullable<Snapshot["between_bodies"]>[number];
type Printed = NonNullable<NonNullable<Snapshot["print_check"]>["bodies"]>[number];

/** Clear pairs listed under Measured, tightest first. */
const CLOSEST_LISTED = 3;
/** Names listed on one line before the rest are counted. */
const NAMES_LISTED = 6;

/** One thing to read about the part, and the bodies it is about. */
export interface Problem {
  key: string;
  /** `bad`: the part fails as written. `note`: it prints, and this should be read. */
  tone: "bad" | "note";
  /** What pointing at it singles out in the view. */
  bodies: string[];
  /** The faces it is about, lit on the part while the pointer is here; a click holds them. */
  faces?: number[];
  text: ComponentChildren;
}

/** Everything wrong with the part, failures first. */
export function problemsOf(snapshot: Snapshot): Problem[] {
  return [...failures(snapshot), ...findings(snapshot)];
}

/**
 * How many problems there are of the worse kind present, over every variant
 * measured: what the tab says. A variant that is not on screen counts by its
 * mark, so the tab is never clean beside a mark that is not.
 */
export function problemCount(): { n: number; tone: Problem["tone"] } | undefined {
  const snapshot = S.ownSnapshot.value;
  const own = snapshot ? problemsOf(snapshot) : [];
  const others = otherVariants();
  const failing = others.reduce((n, { known }) => n + (known === undefined ? 0 : "error" in known ? 1 : refusals(known.snapshot).length), 0);
  const bad = own.filter((p) => p.tone === "bad").length + variants.unequal.value.length + failing;
  if (bad) return { n: bad, tone: "bad" };
  const flagged = others.reduce((n, { known }) => n + (known && "snapshot" in known ? flagsOf(known.snapshot) : 0), 0);
  const notes = own.length + variants.positions.value.length + flagged;
  return notes ? { n: notes, tone: "note" } : undefined;
}

/** The variants whose geometry is not on screen, and what is known of each. */
function otherVariants(): { name: string; known: variants.Known | undefined }[] {
  const onScreen = S.lastVariant.value?.name;
  return (variants.declared.value?.variants ?? [])
    .filter(({ name }) => name !== onScreen)
    .map(({ name }) => ({ name, known: variants.known.value.get(name) }));
}

/**
 * How a variant stands, by the rule a save goes by: its own checks and the
 * print check fail it; what the print check flags and what is over the brief
 * flag it. This tab's count also reads every overlap as wrong, and by it an
 * assembly with fifty screws in their bosses would never be anything but red.
 */
export function standingOf(known: variants.Known | undefined): Standing {
  if (!known) return "unmeasured";
  if ("error" in known || refusals(known.snapshot).length) return "failed";
  return flagsOf(known.snapshot) ? "flagged" : "passed";
}

const counted = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** What of a variant that fails nothing is still to be read. */
const flagsOf = (snapshot: Snapshot): number => findings(snapshot).length + overBrief(snapshot).length;

/** The same in a few words, whatever the reason is as long as. */
export function standingText(known: variants.Known | undefined): string {
  if (!known) return "not measured since the last edit";
  if ("error" in known) return "does not build";
  const { checks } = known.snapshot;
  const held = checks ? counted(checks.passed, "check holds", "checks hold") : "";
  const refused = refusals(known.snapshot).length;
  const flagged = findings(known.snapshot).length;
  const over = overBrief(known.snapshot).length;
  const said = [refused ? counted(refused, "check fails", "checks fail") : "", held, over ? "over the brief" : "", flagged ? counted(flagged, "thing to look at", "things to look at") : ""];
  return said.filter(Boolean).join(", ") || "measured, nothing wrong";
}

/** Why a variant does not build, its first lines: the whole of it is there once the variant is on screen. */
export function whyNotBuilt(error: string): string {
  const MOST = 240;
  const said = error.split("\n", 2).join(" ");
  return said.length > MOST ? `${said.slice(0, MOST)}…` : said;
}

/** What keeps a variant from being saved or exported. */
function refusals(snapshot: Snapshot): Problem[] {
  return failures(snapshot).filter(({ key }) => key.startsWith("check/") || key.startsWith("print/"));
}

const overBrief = (snapshot: Snapshot): Problem[] => failures(snapshot).filter(({ key }) => key === "envelope" || key === "budget");

export function Problems() {
  const snapshot = S.ownSnapshot.value;
  if (!snapshot) {
    return <p class="m-0 px-4 py-4 text-ink-dim">Nothing is built yet.</p>;
  }
  const problems = problemsOf(snapshot);
  const measuring = S.measuring.value;
  return (
    <div class="flex-1 min-h-0 overflow-auto py-2">
      {problems.length > 0 && (
        <ul class="m-0 p-0 list-none">
          {problems.map((problem) => (
            <ProblemRow key={problem.key} problem={problem} />
          ))}
        </ul>
      )}
      {measuring.length > 0 ? (
        <ul class="m-0 p-0 list-none">
          {measuring.map((pending) => (
            <PendingRow key={pending.field} pending={pending} />
          ))}
        </ul>
      ) : (
        problems.length === 0 && <NothingWrong />
      )}
      <OtherVariants />
      <Measured snapshot={snapshot} />
    </div>
  );
}

/** The line for a build with nothing wrong, which is green only where no other variant has anything to say. */
function NothingWrong() {
  const others = otherVariants();
  const onScreen = S.lastVariant.value?.name;
  if (!others.length || onScreen === undefined) return <p class="m-0 px-4 py-2 text-good">Nothing is wrong with this part.</p>;
  const unmeasured = others.filter(({ known }) => !known).length;
  const troubled = others.some(({ known }) => known && standingOf(known) !== "passed") || variants.unequal.value.length + variants.positions.value.length > 0;
  if (!troubled && !unmeasured) return <p class="m-0 px-4 py-2 text-good">Nothing is wrong with any of its {others.length + 1} variants.</p>;
  return (
    <p class="m-0 px-4 py-2 text-ink-dim">
      Nothing is wrong with {onScreen} itself
      {troubled ? "; what there is of the others is below" : ""}
      {unmeasured ? `; ${counted(unmeasured, "variant is", "variants are")} not measured yet` : ""}.
    </p>
  );
}

/** Failures of another variant listed under its name; the rest are there once it is on screen. */
const OTHERS_LISTED = 3;

/** What the variants say of each other, then every other one with something wrong or to look at under its own name, which puts it on screen. */
function OtherVariants() {
  const listed = otherVariants().flatMap(({ name, known }) => {
    const standing = standingOf(known);
    if (!known || standing === "passed") return [];
    const texts: ComponentChildren[] = "error" in known ? [`Does not build: ${whyNotBuilt(known.error)}`] : refusals(known.snapshot).map((p) => p.text);
    return [{ name, standing, texts, says: standingText(known) }];
  });
  return (
    <>
      {variants.unequal.value.length + variants.positions.value.length > 0 && (
        <ul class="m-0 p-0 list-none">
          {variants.unequal.value.map((sentence) => (
            <Line key={sentence} tone="bad">
              {sentence}
            </Line>
          ))}
          {variants.positions.value.map((sentence) => (
            <Line key={sentence} tone="note">
              {sentence}. If it moves there, one variant and a <Code>turns</Code> or <Code>slides</Code> check judges both and everything between
            </Line>
          ))}
        </ul>
      )}
      {listed.map(({ name, standing, texts, says }) => (
        <section key={name} class="pt-2">
          <h3 class="flex items-center gap-2 m-0 px-4 py-1 text-body font-medium text-ink-dim">
            <StandingMark standing={standing} />
            <button type="button" class="p-0 text-accent cursor-pointer hover:underline" onClick={() => engine.showVariant(name)}>
              {name}
            </button>
            {standing === "flagged" && <span class="font-normal">{says}</span>}
          </h3>
          {texts.length > 0 && (
            <ul class="m-0 p-0 list-none">
              {texts.slice(0, OTHERS_LISTED).map((text, i) => (
                <Line key={i} tone="bad">
                  {text}
                </Line>
              ))}
              {texts.length > OTHERS_LISTED && <li class="pl-[34px] pr-4 py-1.5 text-ink-dim">and {texts.length - OTHERS_LISTED} more</li>}
            </ul>
          )}
        </section>
      ))}
    </>
  );
}

function Line({ tone, children }: { tone: Problem["tone"]; children: ComponentChildren }) {
  return (
    <li class="flex items-baseline gap-2.5 px-4 py-1.5">
      <span class={`shrink-0 size-2 rounded-full translate-y-[-1px] ${tone === "bad" ? "bg-bad" : "bg-note"}`} />
      <span class="text-ink">{children}</span>
    </li>
  );
}

/** What is not measured yet: a part is not clean until its pairs and checks say so. */
const PENDING_LABEL: Record<S.Pending["field"], string> = {
  volume_mm3: "Volume and tags",
  between_bodies: "Body pairs",
  checks: "The part's checks",
  print_check: "Print check",
};

function PendingRow({ pending }: { pending: S.Pending }) {
  return (
    <li class="flex items-baseline gap-2.5 px-4 py-1.5 text-ink-dim">
      <span class="shrink-0 size-2 rounded-full translate-y-[-1px] border border-ink-dim" />
      <span>
        {PENDING_LABEL[pending.field]}:{" "}
        {pending.of !== undefined ? (
          <>
            <Strong>{pending.done}</Strong> of <Strong>{pending.of}</Strong> measured
          </>
        ) : (
          "not measured yet"
        )}
      </span>
    </li>
  );
}

function ProblemRow({ problem }: { problem: Problem }) {
  const flag = problem.faces?.length ? { key: problem.key, faces: problem.faces } : undefined;
  const isHeld = flag !== undefined && flagged.held.value?.key === flag.key;
  return (
    <li
      class={`flex items-baseline gap-2.5 px-4 py-1.5 hover:bg-panel-2 ${flag ? "cursor-pointer" : ""} ${isHeld ? "bg-panel-2" : ""}`}
      onMouseEnter={() => {
        engine.focusBodies(problem.bodies);
        flagged.point(flag);
      }}
      onMouseLeave={() => {
        engine.focusBodies([]);
        flagged.point(undefined);
      }}
      onClick={flag && (() => flagged.toggle(flag))}
    >
      <span class={`shrink-0 size-2 rounded-full translate-y-[-1px] ${problem.tone === "bad" ? "bg-bad" : "bg-note"}`} />
      <span class="text-ink">{problem.text}</span>
    </li>
  );
}

const interfering = (pair: Pair) => pair.verdict === "interfering";
const onStubs = (snapshot: Snapshot) => (snapshot.stands_on?.footprint_fraction ?? 1) < 0.1;

/** The bodies a part is measured against rather than made of. */
function referenceNames(snapshot: Snapshot): Set<string> {
  return new Set(snapshot.named_bodies?.filter((body) => body.reference).map((body) => body.name));
}

/** Every pair worth a line: two references say nothing about the part. */
function pairsOfThePart(snapshot: Snapshot): Pair[] {
  const references = referenceNames(snapshot);
  return (snapshot.between_bodies ?? []).filter((pair) => !(references.has(pair.a) && references.has(pair.b)));
}

/** What fails as written. */
function failures(snapshot: Snapshot): Problem[] {
  const out: Problem[] = [];
  const bad = (key: string, bodies: (string | undefined)[], text: ComponentChildren) =>
    out.push({ key, tone: "bad", bodies: bodies.filter((b): b is string => !!b), text });
  const envelope = snapshot.brief?.envelope;
  const budget = snapshot.brief?.budget_cm3;
  const dead = snapshot.unused_nodes ?? 0;

  snapshot.checks?.failed?.forEach((f) =>
    bad(`check/${f.check}`, f.between ?? [], (
      <>
        Check fails: <Code>{f.check}</Code>
        {f.measured_mm !== undefined && (
          <>
            , measured <Strong>{fmt(f.measured_mm)}</Strong> mm
          </>
        )}
        {f.measured_mm3 !== undefined && (
          <>
            , measured <Strong>{fmt(f.measured_mm3)}</Strong> mm³
          </>
        )}
        {f.between && (
          <>
            {" "}
            between {f.between[0]} and {f.between[1]}
          </>
        )}
        {f.also_failing && <>, and {f.also_failing}</>}
      </>
    )),
  );
  snapshot.print_check?.failed?.forEach((f, i) =>
    bad(`print/${i}`, [f.body], (
      <>
        {f.kind === "thin" ? "Nothing prints" : "Won't print"}: {f.what}
      </>
    )),
  );
  if (snapshot.watertight === false) {
    bad("watertight", [], (
      <>
        Not watertight: <Strong>{snapshot.non_manifold_edges}</Strong> bad edges
      </>
    ));
  }
  if (envelope && !envelope.fits) {
    bad("envelope", [], (
      <>
        Over the {envelope.given.map((d) => fmt(d)).join(" × ")} envelope by <Strong>{fmt(envelope.over_mm ?? 0)}</Strong> mm
        along {envelope.on}
      </>
    ));
  }
  if (budget && !budget.fits) {
    bad("budget", [], (
      <>
        <Strong>{fmt(budget.measured)}</Strong> cm³ against a {fmt(budget.given)} cm³ budget
      </>
    ));
  }
  if (onStubs(snapshot)) {
    bad("stubs", [], (
      <>
        Stands on stubs: <StandsOn snapshot={snapshot} />
      </>
    ));
  }
  if (!snapshot.named_bodies && snapshot.bodies > 1) {
    bad("separate", [], (
      <>
        Falls apart into <Strong>{snapshot.bodies}</Strong> separate bodies
      </>
    ));
  }
  snapshot.named_bodies
    ?.filter((body) => !body.reference && body.watertight === false)
    .forEach((body) => bad(`watertight/${body.name}`, [body.name], <>{body.name} is not watertight</>));
  pairsOfThePart(snapshot)
    .filter(interfering)
    .forEach((pair) =>
      bad(`clash/${pair.a}/${pair.b}`, [pair.a, pair.b], (
        <>
          {pair.a} and {pair.b} overlap by <Strong>{fmt(pair.interference_mm3)}</Strong> mm³
          {pair.depth_mm !== undefined && (
            <>
              , <Strong>{fmt(pair.depth_mm)}</Strong> mm deep
            </>
          )}
        </>
      )),
    );
  if (!S.linkedEdgeCount.value && S.lastTreatments.value.length > 0) {
    bad("curves", [], <>No final treatment curves are available</>);
  }
  if (dead > 0) {
    bad("unused", [], (
      <>
        <Strong>{dead}</Strong> {dead === 1 ? "shape" : "shapes"} the part never uses
      </>
    ));
  }
  return out;
}

/** What may not print as drawn, then joints that do not hold, then what stands unmirrored with no word that it is meant. */
function findings(snapshot: Snapshot): Problem[] {
  return [...printFindings(snapshot), ...loose(snapshot), ...unmirrored(snapshot)];
}

type Joint = NonNullable<Snapshot["joints"]>["joints"][number];

/** What is wrong with a joint between two bodies, after their names. */
function looseWords(joint: Joint): string {
  switch (joint.by) {
    case "seam":
      return joint.goes_together ? "do not lock along their seam" : "cannot be put together: something on the seam is in the way";
    case "pins":
      return joint.goes_together ? "have holes for pins the script does not return" : "cannot be put together: a pin runs into its hole";
    case "pocket":
      return "cannot be put together: something is in the way of the piece that drops in";
  }
}

/** Two bodies whose joint does not hold or go together. */
function loose(snapshot: Snapshot): Problem[] {
  return (snapshot.joints?.joints ?? [])
    .filter((joint) => !joint.locks)
    .map((joint) => ({
      key: `joint/${joint.bodies.join("/")}`,
      tone: "note",
      bodies: joint.bodies,
      faces: [],
      text: (
        <>
          <Strong>
            {joint.bodies[0]} and {joint.bodies[1]}
          </Strong>{" "}
          {looseWords(joint)}
        </>
      ),
    }));
}

/** Alike round faces left without a mirror partner; none once the script's brief says they are meant. */
function unmirrored(snapshot: Snapshot): Problem[] {
  const symmetry = snapshot.symmetry;
  if (!symmetry || symmetry.stated !== undefined) return [];
  const named = snapshot.named_bodies !== undefined;
  return symmetry.unmirrored.map((pair, i) => ({
    key: `unmirrored/${i}`,
    tone: "note",
    bodies: named && pair.body ? [pair.body] : [],
    faces: pair.faces,
    text: (
      <>
        {pair.alike === 2 ? "The two" : `Two of the ${pair.alike}`} {pair.holes ? "holes" : "round faces"}{" "}
        <Strong>Ø{pair.diameters_mm.map((d) => fmt(d)).join(" and Ø")}</Strong> are not mirrored
        {named && pair.body ? ` in ${pair.body}` : ""}
      </>
    ),
  }));
}

function printFindings(snapshot: Snapshot): Problem[] {
  const flagged = snapshot.print_check?.flagged ?? [];
  const first = flagged.findIndex((f) => f.kind === "on_edge");
  // The findings on edges name only the first of their pieces each: the layout knows every one, and how it lies.
  return flagged.flatMap((f, i) => (f.kind !== "on_edge" ? [printFinding(snapshot, f, i)] : i === first ? standing(snapshot) : []));
}

/** The pieces with nothing flat on the bed as the script leaves them. */
function standing(snapshot: Snapshot): Problem[] {
  const rows = snapshot.print_layout ? onEdge(snapshot.print_layout) : [];
  return rows.map(({ words, bodies }, i) => ({ key: `finding/on_edge/${i}`, tone: "note", bodies, faces: [], text: <>{words}</> }));
}

function printFinding(snapshot: Snapshot, f: PrintFinding, i: number): Problem {
  const named = snapshot.named_bodies !== undefined;
  return {
    key: `finding/${f.kind}/${i}`,
    tone: "note",
    bodies: [...(named && f.body ? [f.body] : []), ...(f.between ?? [])],
    faces: f.faces,
    text: (
      <FindingText
        finding={f}
        named={named}
        pieces={snapshot.named_bodies?.find((body) => body.name === f.body)?.pieces}
        printed={snapshot.print_check?.bodies?.find((body) => body.body === f.body)}
      />
    ),
  };
}

/** One flagged finding: its kind, where, and its own number. */
function FindingText({ finding: f, pieces, named, printed }: { finding: PrintFinding; pieces?: number; named: boolean; printed?: Printed }) {
  const where = named && f.body ? ` in ${f.body}` : "";
  switch (f.kind) {
    case "thin":
      if (f.thin_kind === "thread") return <>Thread crest narrower than a nozzle lays{where}</>;
      if (f.thin_kind === "colour") return <>Colour runs out narrower than a nozzle lays, the one beside it fills in{where}</>;
      return (
        <>
          {f.thin_kind === "feather" ? "Feather edge" : "Thin wall"} <Strong>{fmt(f.thickness_mm ?? 0)}</Strong> mm
          {f.between && ` between ${f.between[0]} and ${f.between[1]}`}
          {where}
        </>
      );
    case "collision":
      return (
        <>
          {f.between ? `${f.between[0]} cuts into ${f.between[1]}` : "A cut takes from a feature"}
          {f.removed_mm3 !== undefined && (
            <>
              , <Strong>{fmt(f.removed_mm3)}</Strong> mm³ taken
            </>
          )}
          {where}
        </>
      );
    case "overhang": {
      // The face the finding opens with, and its bridge: the host lists both largest first.
      const most = printed?.overhangs?.[0];
      const bridge = most && printed?.bridges?.find((b) => b.at.every((x, i) => x === most.at[i]));
      const on = most && (most.tag ? <Code>{most.tag}</Code> : `a ${most.surface}`);
      if (most && bridge?.hanging_mm2) {
        return (
          <>
            Ceiling on {on}
            {where}: <Strong>{fmt(bridge.hanging_mm2)}</Strong> of <Strong>{fmt(most.area_mm2)}</Strong> mm² hangs in the air,{" "}
            <Strong>{fmt(most.height_mm)}</Strong> mm over the bed
          </>
        );
      }
      return (
        <>
          Overhang{where}
          {f.unsupported_mm2 !== undefined && (
            <>
              : <Strong>{fmt(f.unsupported_mm2)}</Strong> mm² faces down
            </>
          )}
          {most && (
            <>
              , <Strong>{fmt(most.area_mm2)}</Strong> on {on} <Strong>{fmt(most.height_mm)}</Strong> mm over the bed
            </>
          )}
        </>
      );
    }
    case "pieces":
      return (
        <>
          {(named && f.body) || "The part"} prints in <Strong>{pieces ?? f.pieces?.length ?? 0}</Strong> pieces
        </>
      );
    case "bed":
      // The sentence ends with the measurement against the bed, which is the news.
      return (
        <>
          {(named && f.body) || "The part"} is too big for the bed: {f.what.split(": ").at(-1)}
        </>
      );
    case "on_edge":
      return null; // `standing` says it, for every piece.
    case "floating":
      return <>A piece starts above the bed{where}</>;
  }
}

/** What is measured and right, then how it is drawn. */
function Measured({ snapshot }: { snapshot: Snapshot }) {
  const [sx, sy, sz] = snapshot.size;
  const references = referenceNames(snapshot);
  const made = snapshot.named_bodies?.filter((body) => !body.reference) ?? [];
  const pairs = pairsOfThePart(snapshot);
  const touching = pairs.filter((pair) => pair.verdict === "touching");
  const touchingWithin = touching.filter((pair) => !references.has(pair.a) && !references.has(pair.b));
  // The nearest are measured exactly; the rest only bounded, and they sort last.
  const clear = pairs
    .filter((pair) => pair.verdict === "clear")
    .sort((p, q) => (p.clearance_mm ?? Infinity) - (q.clearance_mm ?? Infinity));
  const checks = snapshot.checks;
  const print = snapshot.print_check;
  // Until then the volumes are the mesh's, which the exact ones replace.
  const exact = !S.measuring.value.some((pending) => pending.field === "volume_mm3");

  return (
    <section class="mt-3 pt-3 border-t border-line">
      <h3 class="m-0 px-4 pb-1.5 text-tiny font-medium uppercase tracking-[0.06em] text-ink-dim">Measured</h3>
      <dl class="m-0 grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1 px-4 text-ink-dim">
        <Row label="Size">
          <Strong>
            {fmt(sx)} × {fmt(sy)} × {fmt(sz)}
          </Strong>{" "}
          mm
        </Row>
        <Row label="Height">
          z <Strong>{fmt(snapshot.bounds_min[2])}</Strong> to <Strong>{fmt(snapshot.bounds_max[2])}</Strong>
        </Row>
        {!exact ? (
          <Row label={snapshot.volume_mm3 !== undefined ? "Volume" : "Surface"}>measuring</Row>
        ) : snapshot.volume_mm3 !== undefined ? (
          <Row label="Volume">
            <Strong>{fmt(snapshot.volume_mm3)}</Strong> mm³
            {snapshot.brief?.envelope?.fits && (
              <> · fits the {snapshot.brief.envelope.given.map((d) => fmt(d)).join(" × ")} envelope</>
            )}
          </Row>
        ) : (
          <Row label="Surface">
            <Strong>{fmt(snapshot.area_mm2)}</Strong> mm²
          </Row>
        )}
        {snapshot.surface && (
          <Row label="Shell">
            {snapshot.surface.open ? (
              <>
                open along <Strong>{fmt(snapshot.surface.free_edge_length_mm)}</Strong> mm in{" "}
                <Strong>{snapshot.surface.boundary_loops}</Strong>{" "}
                {snapshot.surface.boundary_loops === 1 ? "loop" : "loops"}
              </>
            ) : (
              "closed, with no inside yet"
            )}
            {" · "}thicken to print
          </Row>
        )}
        {snapshot.thickened_mm && (
          <Row label="Thickened">
            <Strong>{fmt(snapshot.thickened_mm.min)}</Strong>
            {snapshot.thickened_mm.max !== snapshot.thickened_mm.min && (
              <>
                {" to "}
                <Strong>{fmt(snapshot.thickened_mm.max)}</Strong>
              </>
            )}{" "}
            mm
          </Row>
        )}
        {snapshot.stands_on && !onStubs(snapshot) && (
          <Row label="Stands on">
            <StandsOn snapshot={snapshot} />
          </Row>
        )}
        {checks?.verdict === "passed" && (
          <Row label="Checks">
            <Strong>{checks.passed}</Strong> {checks.passed === 1 ? "holds" : "hold"}
          </Row>
        )}
        {print?.verdict === "passed" && <Row label="Print">clean</Row>}
        {made.length > 0 && (
          <Row label="Bodies">
            {exact && made.length <= NAMES_LISTED
              ? made.map((body, i) => (
                  <span key={body.name}>
                    {i > 0 && " · "}
                    <BodyVolume body={body} />
                  </span>
                ))
              : names(made.map((body) => body.name))}
          </Row>
        )}
        {references.size > 0 && <Row label="Reference">{names([...references])}</Row>}
        {touchingWithin.length > 0 && (
          <Row label="Touching">
            {names(touchingWithin.map((pair) => `${pair.a} · ${pair.b}`))}
            {touching.length > touchingWithin.length &&
              ` · ${touching.length - touchingWithin.length} more against references`}
          </Row>
        )}
        {clear.length > 0 && (
          <Row label="Closest">
            {clear.slice(0, CLOSEST_LISTED).map((pair, i) => (
              <span key={`${pair.a}/${pair.b}`}>
                {i > 0 && ", "}
                {pair.a} · {pair.b} <Strong>{fmt(pair.clearance_mm!)}</Strong> mm
              </span>
            ))}
            {clear.length > CLOSEST_LISTED &&
              ` · ${clear.length - CLOSEST_LISTED} more ${clear.length - CLOSEST_LISTED === 1 ? "pair" : "pairs"} clear`}
          </Row>
        )}
        {snapshot.notes && (
          <Row label="Noted">
            {snapshot.notes.values.map((n) => `${n.label} ${noteValue(n.value)}`).join(" · ")}
            {snapshot.notes.dropped ? ` · ${snapshot.notes.dropped} more dropped` : ""}
            <span class="block text-tiny">{snapshot.notes.source}</span>
          </Row>
        )}
        <Row label="Mesh">
          <Strong>{snapshot.triangles.toLocaleString()}</Strong> triangles within{" "}
          <Strong>{snapshot.resolution_mm.toFixed(3)}</Strong> mm · built in <Strong>{snapshot.kernel_ms.toLocaleString()}</Strong> ms
          {snapshot.faces !== undefined && (
            <>
              {" · "}
              <Strong>{snapshot.faces}</Strong> faces · <Strong>{snapshot.topological_edges}</Strong> edges
            </>
          )}
        </Row>
      </dl>
    </section>
  );
}

function Row({ label, children }: { label: string; children: ComponentChildren }) {
  return (
    <>
      <dt class="text-ink-dim">{label}</dt>
      <dd class="m-0">{children}</dd>
    </>
  );
}

/** A list of names, the first few written out and the rest counted. */
function names(list: string[]): string {
  const shown = list.slice(0, NAMES_LISTED).join(", ");
  return list.length > NAMES_LISTED ? `${shown} +${list.length - NAMES_LISTED}` : shown;
}

function noteValue(value: number | string | number[]): string {
  if (typeof value === "number") return fmt(value);
  return Array.isArray(value) ? value.map(fmt).join(", ") : value;
}

function StandsOn({ snapshot }: { snapshot: Snapshot }) {
  const stands = snapshot.stands_on!;
  return (
    <>
      <Strong>{fmt(stands.area_mm2)}</Strong> mm² in <Strong>{stands.patches}</Strong>{" "}
      {stands.patches === 1 ? "patch" : "patches"}
    </>
  );
}

function BodyVolume({ body }: { body: Body }) {
  return (
    <>
      {body.name}{" "}
      {body.volume_mm3 !== undefined ? (
        <>
          <Strong>{fmt(body.volume_mm3)}</Strong> mm³
        </>
      ) : (
        "a surface"
      )}
    </>
  );
}

/** What the part's own script calls something: a check's label. */
const Code = ({ children }: { children: ComponentChildren }) => <code class="font-mono text-small">{children}</code>;

/** A measured number, picked out of the sentence around it; long ones grouped by thousands so they can be read aloud. */
const Strong = ({ children }: { children: ComponentChildren }) => (
  <b class="text-ink font-medium tabular-nums">{typeof children === "string" ? grouped(children) : children}</b>
);

/** `55933456` as `55 933 456`, with a narrow no-break space; four digits and fewer stay as they are. */
function grouped(text: string): string {
  return text.replace(/\d{5,}/g, (digits) => digits.replace(/\B(?=(\d{3})+$)/g, " "));
}
