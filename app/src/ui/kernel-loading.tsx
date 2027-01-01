/**
 * What the viewport is waiting for while it has nothing to draw yet.
 *
 * A page that carries its own kernel first downloads and compiles it; every
 * transport then builds the first part before there is geometry. Both waits
 * used to leave the viewport blank — ParCAD web's first part takes seconds
 * in a tab — so both say what is happening. A part with a saved picture waits
 * behind that instead (`part-arriving.tsx`), and one without, opened after
 * another, says so over the part it replaces. A rebuild keeps the last good
 * part on screen, and this renders nothing.
 */

import * as arriving from "../arriving";
import type { KernelLoad } from "../backend";
import { titleFor } from "../engine";
import * as S from "../state";
import { Glass } from "./components/Glass";
import { Waiting } from "./components/Waiting";
import { TimedWait } from "./timed-wait";

const mb = (bytes: number) => Math.round(bytes / 1_000_000);

/** The kernel on its way into this tab: to the person waiting, ParCAD itself. */
function Starting({ phase, received, total, error }: KernelLoad) {
  if (phase === "failed") return <>ParCAD could not start. Reload the page, or update your browser. {error && `(${error})`}</>;
  if (phase === "compiling") return <Waiting label="Starting ParCAD…" />;
  return <Waiting label="Loading ParCAD…" far={`${mb(received)} of ${mb(total)} MB`} share={Math.min(1, received / total)} />;
}

export function KernelLoading() {
  const load = S.kernelLoad.value;
  const nothingOfIt = !S.snapshot.value || arriving.late.value;
  const building = !load && nothingOfIt && !arriving.picture.value && !arriving.begun.value && S.status.value.tone === "busy";
  if (!load && !building) return null;
  const path = S.openPath.value;

  return (
    <Glass
      variant="hud"
      id="kernel-loading"
      layout="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 w-[min(20rem,80%)] px-4 py-3
              text-ink-dim text-small leading-relaxed pointer-events-none"
    >
      {load ? <Starting {...load} /> : <TimedWait key={path} label={`Building ${path ? titleFor(path) : "the part"}…`} />}
    </Glass>
  );
}
