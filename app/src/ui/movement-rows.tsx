/**
 * The movements of a part, under it: play, a name, where it is now and the
 * slider it is dragged by. In the app window and in a chat alike.
 *
 * One or two have a row each. More share one row, the names a switch and the
 * slider the chosen one's, so the part keeps its room however many there are.
 */

import { valueAt, type Mechanism, type Move } from "../motion";
import type { Movements } from "../movements";
import { Choice, type Room } from "./components/Choice";
import { Slider } from "./components/Slider";
import { Toggle } from "./components/Toggle";
import { measured, words } from "../words";
import { Icon } from "./icons";

/** The most movements given a row each, where the caller has no less room than usual. */
const MOST_ROWS = 2;

/** Characters of names there is room for beside a slider still worth dragging, in a row of at least that width. */
const ROOMS: Room[] = [
  { characters: 27, row: "@max-md:hidden", list: "@md:hidden" },
  { characters: 45, row: "@max-xl:hidden", list: "@xl:hidden" },
  { characters: 64, row: "@max-3xl:hidden", list: "@3xl:hidden" },
];

export function MovementRows({ movements, most = MOST_ROWS }: { movements: Movements; most?: number }) {
  const all = movements.all.value;
  if (all.length === 0) return null;
  const chosen = movements.chosen.value;
  return (
    // A container, for the names to fit the row they are in; above the view, for its list to open over it.
    <div class="@container relative z-10 flex min-w-0 flex-col gap-1">
      {all.length <= most ? (
        all.map((movement, i) => (
          <div key={i} class="flex min-w-0 items-center gap-2.5">
            <Play movements={movements} label={movement.label} index={i} />
            <MovementRow movements={movements} movement={movement} index={i} named />
          </div>
        ))
      ) : (
        <div class="flex items-center gap-2.5">
          {/* Stretched together: play is as tall as the names, whichever form they are in. */}
          <div class="flex shrink-0 gap-2.5">
            <Choice label={words.value.movement} options={all.map(({ label }) => ({ name: label }))} chosen={chosen} onChoose={(i) => movements.choose(i)} rooms={ROOMS} opens="up" />
            <Play movements={movements} label={all[chosen].label} index={chosen} />
          </div>
          <MovementRow movements={movements} movement={all[chosen]} index={chosen} />
        </div>
      )}
    </div>
  );
}

function Play({ movements, label, index }: { movements: Movements; label: string; index: number }) {
  const playing = movements.playing.value === index;
  return (
    <Toggle size="alone" pressed={playing} aria-label={playing ? words.value.stop(label) : words.value.move(label)} onClick={() => movements.play(index)}>
      <Icon name={playing ? "pause" : "play"} class="size-3.5" />
    </Toggle>
  );
}

function MovementRow({ movements, movement, index, named = false }: { movements: Movements; movement: Mechanism; index: number; named?: boolean }) {
  const [low, high] = movement.drive;
  const drive = movements.drives.value[index] ?? low;
  const along = (d: number) => (d - low) / (high - low);
  const { label } = movement;
  // The slider reads in the first moving body's own unit: a lever's degrees, a drawer's mm.
  const lead = movement.moves.find((move) => move.kind !== "rides") ?? movement.moves[0];
  const value = format(lead, valueAt(lead, drive));
  return (
    <div class="flex min-w-0 flex-1 items-center gap-2.5">
      {/* The value beside its name, where the eye goes after the label, not past the end of the track. */}
      <span class="flex shrink-0 flex-col leading-tight">
        {named && <span class="max-w-20 truncate text-small text-ink-dim">{label}</span>}
        <span class="min-w-[6.5ch] font-mono text-small text-ink">{value}</span>
      </span>
      <Slider at={along(drive)} marks={movement.failsAt.map(along)} label={label} text={value} onMove={(at) => movements.moveTo(index, low + at * (high - low))} />
    </div>
  );
}

/** A turn of fewer degrees than this is read to a tenth: a key's whole press is nine. */
const FINE_TURN_DEG = 20;

function format(move: Move, value: number): string {
  const values = move.knots.map(([, v]) => v);
  const fine = Math.max(...values) - Math.min(...values) < FINE_TURN_DEG;
  const number = measured(value, move.kind === "turn" && !fine ? 0 : 1)
    .replace("-", "−")
    .replace(/^−(0([.,]0)?)$/, "$1");
  return move.kind === "turn" ? `${number}°` : `${number} ${words.value.mm}`;
}
