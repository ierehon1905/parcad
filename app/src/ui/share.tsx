/**
 * The open part's public link: the button beside Export, and what it opens.
 *
 * The button says whether other people can open the part, which is the one
 * thing about it nobody should have to go looking for. The panel says what a
 * link lets people do before there is one, makes and copies it in one press,
 * and stops it in one press, since sharing again brings the same link back.
 * Only for a part of an account on a server that has public links; elsewhere
 * a part is a file, and Export is how it is given.
 */

import { useSignal, type Signal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";

import * as backend from "../backend";
import { copyOnceItComes } from "../clipboard";
import * as engine from "../engine";
import { partAt, type ProjectPart } from "../projects";
import { linkWords, type SharedLink } from "../shared-link";
import * as S from "../state";
import { Button } from "./components/Button";
import { Copyable, sayCopied } from "./components/Copyable";
import { Glass } from "./components/Glass";
import { Switch } from "./components/Switch";
import { Icon } from "./icons";
import { tip } from "./tooltip";
import { useDismiss } from "./use-dismiss";

const NOT_SAVED = "Your changes could not be saved, so the link was left as it was. The reason is under the code.";

export function Share() {
  const path = S.openPath.value;
  const projects = S.projects.value;
  const part = path && projects?.shares ? partAt(projects.tree, path) : undefined;
  return part && !part.shipped ? <ShareOf key={part.path} part={part} /> : null;
}

function ShareOf({ part }: { part: ProjectPart }) {
  const open = useSignal(false);
  /** Null for a part that never had a link; undefined until the host has said. */
  const link = useSignal<SharedLink | null | undefined>(undefined);
  const busy = useSignal(false);
  const copied = useSignal(false);
  const failed = useSignal<string | undefined>(undefined);
  const host = useRef<HTMLDivElement>(null);
  useDismiss(host, () => (open.value = false));

  const read = () =>
    backend.sharedLink(part.path).then(
      (answer) => (link.value = answer),
      (e) => (failed.value = (e as Error).message),
    );
  // A save, a rename and an assistant's own share each change what the link shows of the part.
  useEffect(() => void read(), [part.source, part.title, part.shared]);

  /** One change of the link, with the panel held until it is made. */
  const change = async (what: () => Promise<SharedLink>) => {
    busy.value = true;
    failed.value = undefined;
    try {
      link.value = await what();
      void engine.reloadProjects().catch(() => {});
    } catch (e) {
      failed.value = (e as Error).message;
    } finally {
      busy.value = false;
    }
  };

  const share = () => {
    const made = (async () => {
      if (S.isDirty.peek()) await engine.saveOpenPart();
      if (S.isDirty.peek()) throw new Error(NOT_SAVED);
      return backend.changeLink(part.path, { do: "share" });
    })();
    void copyOnceItComes(made.then(({ url }) => url)).then((did) => did && sayCopied(copied));
    void change(() => made);
  };

  const isOpen = link.value ? link.value.open : part.shared !== undefined;
  const older = isOpen && (S.isDirty.value || link.value?.changed_since === true);
  return (
    <div ref={host} class="relative">
      <button
        id="share"
        type="button"
        aria-expanded={open.value}
        class={`flex items-center gap-1.5 px-2 py-1 bg-panel-2 border rounded-md text-small cursor-pointer
                hover:border-accent max-md:px-2.5 max-md:py-2.5 ${older ? "text-accent border-accent-deep" : "text-ink border-line"}`}
        {...(open.value
          ? {}
          : tip(
              isOpen
                ? { title: "Shared by link", text: "Anyone with its link can open this part. The link is here, and the way to stop sharing." }
                : { title: "Share by link", text: "Makes a page of this part that anyone with the link can open. Until then only you can." },
            ))}
        onClick={() => {
          open.value = !open.value;
          if (open.value && !busy.value) {
            failed.value = undefined;
            void read();
          }
        }}
      >
        <Icon name="share" class="size-4 shrink-0" />
        <span class="max-md:sr-only">{isOpen ? (older ? "shared •" : "shared") : "share"}</span>
      </button>

      {open.value && (
        <Glass
          variant="menu"
          layout="absolute top-full left-0 z-40 mt-1.5 w-[min(380px,86vw)] p-3.5
                  max-md:fixed max-md:top-12 max-md:inset-x-2 max-md:w-auto"
        >
          <div class="flex flex-col gap-3 text-small text-ink-dim leading-[1.5]">
            {link.value !== undefined && <Panel link={link.value} busy={busy.value} copied={copied} onShare={share} onChange={change} path={part.path} />}
            {link.value === undefined && !failed.value && <p class="m-0">Reading the part’s link…</p>}
            {failed.value && <p role="alert" class="m-0 text-bad whitespace-pre-wrap [overflow-wrap:anywhere]">{failed.value}</p>}
          </div>
        </Glass>
      )}
    </div>
  );
}

interface PanelProps {
  link: SharedLink | null;
  busy: boolean;
  copied: Signal<boolean>;
  path: string;
  onShare: () => void;
  onChange: (what: () => Promise<SharedLink>) => Promise<void>;
}

function Panel({ link, busy, copied, path, onShare, onChange }: PanelProps) {
  const words = linkWords(link, S.isDirty.value, new Date());
  return (
    <>
      <div>
        <h3 class="m-0 mb-1 text-sm text-ink font-semibold">{words.title}</h3>
        {words.lines.map((line) => (
          <p key={line} class="m-0 text-pretty">{line}</p>
        ))}
      </div>
      {words.press && (
        <Button variant="primary" disabled={busy} onClick={onShare}>
          {busy ? words.press.busy : words.press.label}
        </Button>
      )}
      {link?.open && (
        <>
          <Copyable text={link.url} shortly={link.url.replace(/^https?:\/\//, "")} copied={copied} quiet={words.press !== undefined} />
          <Switch on={link.in_search} onChange={(on) => void onChange(() => backend.changeLink(path, { do: "in_search", on }))}>
            Let search engines show it
          </Switch>
          <Button layout="self-start" disabled={busy} onClick={() => void onChange(() => backend.changeLink(path, { do: "stop" }))}>
            Stop sharing
          </Button>
        </>
      )}
    </>
  );
}
