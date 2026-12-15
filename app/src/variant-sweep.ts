/**
 * The open part's variants: which one is on screen, and how each stands.
 *
 * `engine.ts` builds and measures the one on screen. When that is whole, this
 * builds every other one behind it, a step at a time, on a worker apart from
 * the one the next edit is quick by, and an edit stops it where it is. What is
 * known of a variant is forgotten on that edit, so no mark outlives the text
 * it was measured on.
 *
 * Where every build is counted against the user's budget
 * (`backend.buildsAreCounted`), a variant is measured when it is shown.
 */

import { computed, signal } from "@preact/signals";
import type * as backend from "./backend";
import type * as dsl from "./dsl";
import type { EvaluationSnapshot, Measuring } from "./state";

/** One variant as last measured, whole, or why it does not build. */
export type Known = { snapshot: EvaluationSnapshot } | { error: string };

/** What the last build of the open part declares; undefined for a part made in one. */
export const declared = signal<dsl.DeclaredVariants | undefined>(undefined);
/** The variant on screen by name, undefined for the one the part opens as. */
export const chosen = signal<string | undefined>(undefined);
/** Every variant measured since the last edit; one that is not here is not measured. */
export const known = signal<ReadonlyMap<string, Known>>(new Map());
/** The variant being measured behind the one on screen. */
export const measuringNow = signal<string | undefined>(undefined);
/** Where a body the part states is the same in every variant is not, a sentence each. */
export const unequal = signal<readonly string[]>([]);
/** Which variants are one part with its bodies standing elsewhere, a sentence each. */
export const positions = signal<readonly string[]>([]);

/** The name on screen, whichever way it was asked for. */
export const shown = computed(() => (declared.value ? (chosen.value ?? declared.value.default) : undefined));

/** Forget what was measured: the text it was measured on is gone. */
export function forget(): void {
  stop();
  known.value = new Map();
  unequal.value = [];
  positions.value = [];
}

/** Forget the part itself: another one is open. */
export function forgetPart(): void {
  forget();
  declared.value = undefined;
  chosen.value = undefined;
}

export function keep(name: string, of: Known): void {
  known.value = new Map(known.peek()).set(name, of);
}

/** One variant built to its graph, with what it states beside it. */
export interface BuiltVariant {
  graph: unknown;
  same: dsl.DeclaredVariants["same_in_every"];
}

/** What of the host a sweep asks. */
export type Host = Pick<typeof backend, "buildsAreCounted" | "measureAside" | "besideEachOther">;

/**
 * Whether a build was refused because the part no longer has the variant asked
 * for. Read from the sentence that is about the part itself: one about a part
 * it imports is a mistake in the text, and says nothing of what is on screen.
 */
export function isGone(refusal: string): boolean {
  return refusal.split("\n").some((line) => /^this part has no variant /.test(line) || /^variant .* was asked for, and this part declares no variants/.test(line));
}

/** Which sweep is under way; a later number, or {@link stop}, ends the ones before it. */
let sweep = 0;

export function stop(): void {
  sweep++;
  measuringNow.value = undefined;
}

/**
 * Measure every declared variant not known yet, then hold them to each other:
 * to what the part states is the same in every one, and to being different parts. `build` runs the part in a variant;
 * `quiet` resolves when the window has nothing better to do, and `host` is `./backend`.
 */
export async function measureTheRest(build: (variant: string) => Promise<BuiltVariant>, quiet: () => Promise<void>, host: Host): Promise<void> {
  const part = declared.peek();
  if (!part || host.buildsAreCounted) return;
  const mine = ++sweep;
  const over = () => mine !== sweep;
  const graphs = new Map<string, BuiltVariant>();
  for (const { name } of part.variants) {
    await quiet();
    if (over()) return;
    try {
      const built = await build(name);
      graphs.set(name, built);
      if (known.peek().has(name)) continue;
      measuringNow.value = name;
      for (;;) {
        const step = await host.measureAside<Measuring>(built.graph);
        if (over()) return;
        if (!step.measuring?.length) {
          keep(name, { snapshot: step.snapshot });
          break;
        }
        await quiet();
        if (over()) return;
      }
    } catch (e) {
      if (over()) return;
      keep(name, { error: e instanceof Error ? e.message : String(e) });
    }
  }
  measuringNow.value = undefined;
  const measured = [...graphs].filter(([name]) => "snapshot" in (known.peek().get(name) ?? {}));
  if (measured.length < 2) return;
  const found = await host.besideEachOther(measured.map(([name, built]) => ({ name, graph: built.graph, same_in_every: built.same }))).catch(() => undefined);
  if (over() || !found) return;
  unequal.value = found.unequal;
  positions.value = found.positions;
}
