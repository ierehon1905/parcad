/**
 * The part's public link from its card in the chat: an icon, and a panel with
 * one press that makes the link and copies it, and one that closes it.
 *
 * The icon is drawn once the server says the part can be shared, so never for
 * an example, a script nobody saved, or a server without public links. The
 * link shows the part as the person sees it: one that shows an older version is
 * brought up to date by the press that copies it.
 */

import { signal, useSignal } from "@preact/signals";
import { useRef } from "preact/hooks";

import { copyOnceItComes } from "../clipboard";
import { Button } from "../ui/components/Button";
import { sayCopied } from "../ui/components/Copyable";
import { Glass } from "../ui/components/Glass";
import { IconButton } from "../ui/components/IconButton";
import { PanelWait } from "../ui/components/WaitBar";
import { tip } from "../ui/tooltip";
import { useDismiss } from "../ui/use-dismiss";
import { said, words, type Said } from "../words";
import { AsksToSignIn, guest } from "./sign-in";
import { count } from "./tally";

/** As the server tells an owner of a link (`shared.rs`, `Link`), as much of it as this reads. */
export interface PartLink {
  url: string;
  open: boolean;
  changed_since: boolean;
  taken_down?: { why: string };
}

/** The server, as the page reaches it through the chat. */
export interface Sharing {
  /** The part's link, null when it never had one, and undefined when it cannot be shared. Rejects when nobody answered. */
  read(project: string): Promise<PartLink | null | undefined>;
  /** Put the saved part on its link, or close it. Rejects with what to tell the person. */
  change(project: string, stop: boolean): Promise<PartLink>;
}

let sharing: Sharing | undefined;
const project = signal<string | undefined>(undefined);
const link = signal<PartLink | null | undefined>(undefined);
/** Nobody has said yet whether this part can be shared. */
const awaited = signal(false);
const opened = signal(false);

export function shareThrough(server: Sharing) {
  sharing = server;
}

/** The part on screen, by the name it is saved under; none for one that has no name. */
export function sharePart(name: string | undefined) {
  if (name !== project.value) {
    link.value = undefined;
    awaited.value = name !== undefined;
    // What one part's panel was doing is not the next one's.
    opened.value = false;
  }
  project.value = name;
  void readLink();
}

/** Read the part's link again, and with it whether the person has signed in. */
export async function readLink() {
  const asked = project.value;
  if (asked === undefined) return;
  try {
    const known = await sharing?.read(asked);
    if (asked === project.value) link.value = known;
  } catch {
    // Nobody answered: what was known of the link stands.
  } finally {
    if (asked === project.value) awaited.value = false;
  }
}

/** Copy what `shown` says by selecting it, for a chat that keeps the clipboard from its pages; refused too, it is left selected. */
function copySelected(shown: HTMLElement | null): boolean {
  if (!shown) return false;
  getSelection()?.selectAllChildren(shown);
  return document.execCommand("copy");
}

export function ShareButton() {
  const of = project.value;
  if (of === undefined) return null;
  // Its place is kept while the server is asked, or the controls beside it would move under the cursor.
  if (link.value === undefined) return awaited.value ? <div aria-hidden="true" class="size-10 shrink-0" /> : null;
  // A part of its own state: what one part's panel was doing is not the next one's.
  return guest.value ? <AsksToSignIn key={of} to="share" from="right" recheck={readLink} go={() => (opened.value = true)} /> : <ShareOf key={of} of={of} />;
}

function ShareOf({ of }: { of: string }) {
  const open = opened;
  // The model may have made or closed the link since: the panel waits for the server rather than change under the cursor.
  const asking = useSignal(false);
  const busy = useSignal(false);
  const copied = useSignal(false);
  const failed = useSignal<Said | undefined>(undefined);
  const host = useRef<HTMLDivElement>(null);
  const address = useRef<HTMLElement>(null);
  useDismiss(host, (event) => {
    if (!open.value) return;
    // Esc closes the panel and leaves the marks, which the next one clears.
    event.stopPropagation();
    open.value = false;
  });

  /** Whether the server made the change, and this part is still the one on screen. */
  const change = async (what: Promise<PartLink>): Promise<boolean> => {
    busy.value = true;
    failed.value = undefined;
    try {
      const now = await what;
      if (of !== project.value) return false;
      link.value = now;
      return true;
    } catch (e) {
      failed.value = e instanceof Error ? e.message : ({ linkNotPassed }) => linkNotPassed;
      return false;
    } finally {
      busy.value = false;
    }
  };
  const copy = () => {
    const known = link.value;
    const coming = known?.open && !known.changed_since ? Promise.resolve(known) : sharing!.change(of, false);
    const copying = copyOnceItComes(coming.then(({ url }) => url));
    void change(coming).then(async (made) => {
      if (!made || (!(await copying) && !copySelected(address.current))) return;
      count("link_copied");
      sayCopied(copied);
    });
  };
  const stop = () => {
    count("link_closed");
    copied.value = false;
    void change(sharing!.change(of, true));
  };
  const { share, sharedText, copyLink, makingLink, linkCopied, stopSharing } = words.value;
  const known = link.value;

  return (
    <div ref={host} class="contents">
      <Glass variant="hud" layout="pointer-events-auto p-1">
        <IconButton
          icon="share"
          label={share}
          pressed={open.value || known?.open === true}
          aria-expanded={open.value}
          onClick={async () => {
            open.value = !open.value;
            if (!open.value) return;
            count("share_opened");
            failed.value = undefined;
            asking.value = true;
            await readLink();
            asking.value = false;
          }}
          {...(open.value ? {} : tip({ title: share, text: sharedText }))}
        />
      </Glass>
      {open.value && (
        <Glass variant="menu" layout="pointer-events-auto absolute top-full right-0 mt-1.5 flex w-[min(300px,calc(100vw-1rem))] flex-col gap-3 p-3.5 text-small leading-[1.5] text-ink-dim">
          {asking.value ? (
            <PanelWait label={share} />
          ) : known?.taken_down ? (
            <p class="m-0 text-pretty">{known.taken_down.why}</p>
          ) : (
            <>
              <p class="m-0 text-pretty">{sharedText}</p>
              {known?.open && <code ref={address} class="truncate rounded-md border border-line bg-well px-2 py-1.5 font-mono text-tiny text-ink select-all">{known.url}</code>}
              <Button variant="primary" disabled={busy.value} onClick={copy}>
                {copied.value ? linkCopied : busy.value ? makingLink : copyLink}
              </Button>
              {known?.open && (
                <Button variant="quiet" disabled={busy.value} onClick={stop}>
                  {stopSharing}
                </Button>
              )}
            </>
          )}
          {failed.value && <p role="alert" class="m-0 text-bad [overflow-wrap:anywhere]">{said(failed.value, words.value)}</p>}
        </Glass>
      )}
    </div>
  );
}
