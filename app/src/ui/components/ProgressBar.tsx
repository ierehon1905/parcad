/** How much of a wait is over, from 0 to 1, or that one is going on where `share` is left out. */
export function ProgressBar({ share }: { share?: number }) {
  return (
    <div class="h-1 rounded-full bg-line overflow-hidden">
      {share !== undefined ? (
        <div class="h-full bg-accent" style={{ width: `${100 * share}%` }} />
      ) : (
        <div class="h-full w-1/3 bg-accent rounded-full animate-slide-across motion-reduce:animate-none" />
      )}
    </div>
  );
}
