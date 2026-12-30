/** A bar sliding across, for a wait whose length nobody knows. */
export function WaitBar() {
  return (
    <div class="h-1 overflow-hidden rounded-full bg-line">
      <div class="h-full w-1/3 animate-slide-across rounded-full bg-accent motion-reduce:animate-none" />
    </div>
  );
}

/** The wait in a panel's place, about as tall as what comes, so that nothing is there to press before the answer. */
export function PanelWait({ label }: { label: string }) {
  return (
    <div role="progressbar" aria-label={label} class="grid h-20 items-center">
      <WaitBar />
    </div>
  );
}
