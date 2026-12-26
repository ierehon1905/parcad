/**
 * Which of the part's variants is on screen, and how each one stands. Nothing
 * here for a part made in one.
 */

import * as engine from "../engine";
import * as variants from "../variant-sweep";
import { Choice, type Room } from "./components/Choice";
import { StandingMark } from "./components/StandingMark";
import { standingOf, standingText, whyNotBuilt } from "./problems";

/** Characters of names the titlebar has room for in a row, in a window of at least that width. */
const ROOMS: Room[] = [
  { characters: 34, row: "max-lg:hidden", list: "lg:hidden" },
  { characters: 52, row: "max-xl:hidden", list: "xl:hidden" },
];

/** What sets a variant apart, as its script writes it: `compact: true`. */
function setsApart(params: Record<string, unknown>, usual: Record<string, unknown>): string {
  const own = Object.entries(params).filter(([key, value]) => JSON.stringify(value) !== JSON.stringify(usual[key]));
  return own.map(([key, value]) => `${key}: ${typeof value === "string" ? value : JSON.stringify(value)}`).join(", ");
}

export function VariantSwitch() {
  const part = variants.declared.value;
  if (!part) return null;
  const [usual] = part.variants;
  return (
    <div id="variants" class="contents">
      <Choice
        label="Variant"
        rooms={ROOMS}
        opens="down"
        options={part.variants.map(({ name, params }) => {
          const known = variants.known.value.get(name);
          return {
            name,
            mark: <StandingMark standing={standingOf(known)} />,
            said: standingText(known),
            detail: name === part.default ? "as it opens" : setsApart(params, usual.params),
            tip: about(part, name),
          };
        })}
        // A variant an edit has just removed is not there to point at; the build under way opens the first.
        chosen={Math.max(0, part.variants.findIndex(({ name }) => name === variants.shown.value))}
        onChoose={(i) => engine.showVariant(part.variants[i].name)}
      />
    </div>
  );
}

type Part = NonNullable<typeof variants.declared.value>;

function about(part: Part, name: string) {
  const [usual] = part.variants;
  const own = part.variants.find((variant) => variant.name === name)!;
  const apart = name === part.default ? "The part as it opens." : setsApart(own.params, usual.params);
  const known = variants.known.value.get(name);
  const now = variants.measuringNow.value === name ? "being measured" : known && "error" in known ? `does not build: ${whyNotBuilt(known.error)}` : standingText(known);
  return { title: name, text: `${apart}\n${now[0].toUpperCase()}${now.slice(1)}${/[.…]$/.test(now) ? "" : "."}` };
}
