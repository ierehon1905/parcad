/**
 * The strip that says a newer ParCAD is out, with the one button that installs
 * it, and how far its download has got.
 *
 * Installing replaces the app and relaunches it, which also restarts the MCP
 * host every connected agent is using — so it waits for the user to press it.
 */

import * as backend from "../backend";
import * as updates from "../updates";
import { Banner } from "./components/Banner";
import { Button } from "./components/Button";

export function UpdateBar() {
  const offer = updates.offer.value;
  if (!offer) return null;

  if (offer.kind === "downloading") {
    return (
      <Banner id="update-bar">
        <span>Downloading ParCAD {offer.version}. It restarts when the update is in.</span>
        {offer.percent !== null && <Progress percent={offer.percent} />}
      </Banner>
    );
  }
  return (
    <Banner id="update-bar" onDismiss={updates.dismiss} dismissLabel="Not now">
      <span>
        ParCAD {offer.version} is available — you have {offer.current}.
      </span>
      <Button variant="primary" onClick={() => void updates.install(backend)}>
        Update and restart
      </Button>
      {offer.failure && <span class="text-bad whitespace-pre-wrap">{offer.failure}</span>}
      <span class="flex-1" />
    </Banner>
  );
}

function Progress({ percent }: { percent: number }) {
  return (
    <>
      <div
        role="progressbar"
        aria-label="Download"
        aria-valuenow={percent}
        class="h-1 w-40 rounded-full bg-line overflow-hidden"
      >
        <div class="h-full bg-accent" style={{ width: `${percent}%` }} />
      </div>
      <span class="text-ink-dim tabular-nums">{percent}%</span>
    </>
  );
}
