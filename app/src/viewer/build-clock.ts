/** How long a build has been waited for, said once it is long enough to wonder about. */

const SAY_FROM_S = 3;

let ticking: ReturnType<typeof setInterval> | undefined;

/** Say the wait each second. One build is waited for at a time: a new one takes the clock. Returns how this one stops it. */
export function startClock(say: (words: string) => void): () => void {
  stopClock();
  const from = Date.now();
  const mine = setInterval(() => {
    const seconds = Math.round((Date.now() - from) / 1000);
    if (seconds >= SAY_FROM_S) say(`Building the part… ${seconds} s`);
  }, 1000);
  ticking = mine;
  return () => {
    if (ticking === mine) stopClock();
  };
}

export function stopClock() {
  clearInterval(ticking);
  ticking = undefined;
}
