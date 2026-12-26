/**
 * The movements of the part on screen: where each one stands, which one the
 * slider is on, and the one playing. The app window and the chat viewer each
 * hold one of these, so a movement behaves the same in both; what a movement
 * is, and the pose it puts a body in, is `motion.ts`.
 *
 * A movement left partway stays there when another is picked. One that was
 * only playing goes back to where it was played from: playing is looking.
 */

import { batch, signal } from "@preact/signals";

import { bodyPoses, drawnDrive, type Mechanism } from "./motion";
import type { Viewport } from "./viewport";

/** One sweep across a movement's whole drive, in seconds. */
const SWEEP_S = 2.2;

export class Movements {
  readonly all = signal<readonly Mechanism[]>([]);
  /** Each movement's drive value, in its own range. */
  readonly drives = signal<readonly number[]>([]);
  /** The one the slider is on, where they share a slider. */
  readonly chosen = signal(0);
  readonly playing = signal<number | undefined>(undefined);

  private playedFrom = 0;
  private sweeps = 0;

  constructor(private readonly onPlay: () => void = () => {}) {}

  /**
   * The movements of a part to show, every one at its drawn pose. `again`, the
   * same part built again: one of the same name and range stays where it was
   * left, still playing if it was.
   */
  show(movements: readonly Mechanism[], again = false) {
    const before = again ? this.all.peek() : [];
    const left = this.drives.peek();
    const was = (movement: Mechanism, i: number) => (before[i]?.label === movement.label ? i : before.findIndex((old) => old.label === movement.label));
    const now = (old: number | undefined) => {
      const at = old === undefined ? -1 : movements.findIndex((movement, i) => was(movement, i) === old);
      return at < 0 ? undefined : at;
    };
    const drives = movements.map((movement, i) => {
      const old = before[was(movement, i)];
      const drive = left[was(movement, i)];
      const kept = old && drive !== drawnDrive(old) && old.drive.every((end, k) => end === movement.drive[k]);
      return kept ? drive : drawnDrive(movement);
    });
    batch(() => {
      this.chosen.value = now(this.chosen.peek()) ?? 0;
      this.playing.value = now(this.playing.peek());
      this.all.value = movements;
      this.drives.value = drives;
    });
  }

  /** Put a movement at `drive`, by hand: it stops playing. */
  moveTo(index: number, drive: number) {
    batch(() => {
      this.playing.value = undefined;
      this.set(index, drive);
    });
  }

  /** Give the slider to another movement. */
  choose(index: number) {
    if (index === this.chosen.peek()) return;
    const playing = this.playing.peek();
    batch(() => {
      if (playing !== undefined) this.set(playing, this.playedFrom);
      this.playing.value = undefined;
      this.chosen.value = index;
    });
  }

  /** Hold still: whatever is playing stays where it is. */
  stop() {
    this.playing.value = undefined;
  }

  /** Sweep a movement end to end and back until stopped, from wherever it is; pressed again, stop there. */
  play(index: number) {
    if (this.playing.peek() === index) return this.stop();
    this.onPlay();
    const other = this.playing.peek();
    batch(() => {
      if (other !== undefined) this.set(other, this.playedFrom);
      this.playedFrom = this.drives.peek()[index];
      this.playing.value = index;
    });
    const sweep = ++this.sweeps;
    let heading = this.playedFrom >= this.all.peek()[index].drive[1] ? -1 : 1;
    let last = performance.now();
    const step = (now: number) => {
      // A rebuild may have moved it in the list, so its place is read each frame.
      const at = this.playing.peek();
      if (at === undefined || sweep !== this.sweeps) return;
      const [low, high] = this.all.peek()[at].drive;
      const along = (this.drives.peek()[at] - low) / (high - low) + (heading * (now - last)) / 1000 / SWEEP_S;
      last = now;
      if (along >= 1) heading = -1;
      if (along <= 0) heading = 1;
      this.set(at, low + along * (high - low));
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }

  /** Put every body that moves in the pose the drives give it. */
  pose(viewport: Pick<Viewport, "setBodyPose">) {
    for (const [body, pose] of bodyPoses(this.all.value, this.drives.value)) viewport.setBodyPose(body, pose);
  }

  private set(index: number, drive: number) {
    const [low, high] = this.all.peek()[index].drive;
    const held = Math.min(high, Math.max(low, drive));
    this.drives.value = this.drives.peek().map((old, i) => (i === index ? held : old));
  }
}
