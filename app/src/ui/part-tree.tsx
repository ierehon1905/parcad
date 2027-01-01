/**
 * The open part as a tree: its bodies, and under each the features its script
 * tagged. The sidebar's second tab, one step in from the list of every part.
 *
 * Read from what the last build produced: the bodies the kernel measured, in
 * the groups the script returned them in, and the tags the graph carries.
 * Pointing at a row singles its bodies out in the view; pressing a body puts
 * the caret where the script writes it, and pressing a group folds it; the eye
 * hides them. A dot says one has a problem, so the Problems tab is opened when
 * there is a reason to.
 */

import { useSignal } from "@preact/signals";
import type { ComponentChildren } from "preact";

import type * as dsl from "../dsl";
import * as engine from "../engine";
import { fmt } from "../engine";
import { treeOf, type GroupNode, type TreeRow } from "../body-tree";
import { bodyNameAt } from "../hidden-marks";
import * as S from "../state";
import { Icon } from "./icons";
import { problemsOf, type Problem } from "./problems";
import { tip } from "./tooltip";

type Node = Record<string, unknown>;

/** Every node a node is built from: the arms of `children_of` in graph.rs. */
function childrenOf(node: Node): number[] {
  const out: number[] = [];
  for (const key of ["child", "base", "tool"]) if (typeof node[key] === "number") out.push(node[key] as number);
  for (const key of ["children", "tools"]) if (Array.isArray(node[key])) out.push(...(node[key] as number[]));
  if (Array.isArray(node.bodies)) for (const body of node.bodies as Node[]) out.push(body.child as number);
  return out;
}

/** The tags under a node, the ones built first first, each once. */
function tagsUnder(doc: dsl.Doc, from: number): string[] {
  const tags: string[] = [];
  const seen = new Set<number>();
  const walk = (id: number) => {
    if (seen.has(id)) return;
    seen.add(id);
    const node = doc.nodes[id];
    if (!node) return;
    childrenOf(node).forEach(walk);
    if (typeof node.tag === "string" && !tags.includes(node.tag)) tags.push(node.tag);
  };
  walk(from);
  return tags;
}

/** Each named body's root node, or the part's own root for a part that is one solid. */
function rootsOf(doc: dsl.Doc): Map<string, number> {
  const root = doc.nodes[doc.root];
  const roots = new Map<string, number>();
  if (root?.op === "bodies" && Array.isArray(root.bodies)) {
    for (const body of root.bodies as Node[]) roots.set(body.name as string, body.child as number);
  }
  return roots;
}

const escaped = (name: string) => name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** Where the script names a tag: its `.tag("…")` call. */
const tagAt = (tag: string) => (source: string) =>
  new RegExp(`\\.tag\\(\\s*["'\`]${escaped(tag)}["'\`]\\s*\\)`).exec(source)?.index;

/** ParCAD in each app's directory; `site/app/content.ts` links to the same two. */
const DIRECTORY = {
  Claude: "https://claude.ai/customize/plugins/id/e19acf47-0fdd-4672-9187-24df2ddd174d%40anthropic-plugin-directory?via=directory",
  ChatGPT: "https://chatgpt.com/plugins/plugin_asdk_app_6afa3e76a9a481919a4854e2446d5801",
} as const;

function AddTo({ app }: { app: keyof typeof DIRECTORY }) {
  return (
    <a class="text-accent hover:underline" href={DIRECTORY[app]} target="_blank" rel="noreferrer">
      {app}
    </a>
  );
}

export function PartTree() {
  const path = S.openPath.value;
  const snapshot = S.ownSnapshot.value;
  const doc = S.lastGraph.value;

  if (!path) return <p class="m-0 px-4 py-4 text-ink-dim">No part is open.</p>;

  const problems = snapshot ? problemsOf(snapshot) : [];
  const roots = doc ? rootsOf(doc) : new Map<string, number>();
  const named = snapshot?.named_bodies;

  return (
    <div class="flex-1 min-h-0 overflow-auto pb-3">
      <header class="px-4 pt-3 pb-2.5">
        <h2 class="m-0 text-[15px] font-semibold leading-tight break-words">{engine.titleFor(path)}</h2>
        {snapshot && (
          <p class="m-0 mt-1 text-small tabular-nums text-ink-dim">
            {snapshot.size.map((d) => fmt(d)).join(" × ")} mm
          </p>
        )}
        {S.copyArrived.value && (
          <p class="m-0 mt-1.5 text-small text-ink-dim">
            This copy is in your account. To change it, add ParCAD to <AddTo app="Claude" /> or <AddTo app="ChatGPT" /> and ask there.
          </p>
        )}
        {S.cameAlong.value > 0 && (
          <p class="m-0 mt-1.5 text-small text-ink-dim">
            {S.cameAlong.value === 1
              ? "Your part from this browser is now in your account."
              : `Your ${S.cameAlong.value} parts from this browser are now in your account.`}
          </p>
        )}
        {/* Answers a save, where the part is named, and stays until the next edit: the titlebar's line is gone with the next build. */}
        {S.savedHereOnly.value && !S.isDirty.value && (
          <p class="m-0 mt-1.5 text-small text-ink-dim">
            Saved in this browser only.{" "}
            <button type="button" class="text-accent cursor-pointer hover:underline" onClick={() => void engine.signInToAccount()}>
              Keep it in your account
            </button>
          </p>
        )}
      </header>

      {!snapshot ? (
        <p class="m-0 px-4 text-ink-dim">Building…</p>
      ) : named ? (
        <>
          <Heading count={named.length}>Bodies</Heading>
          <Rows
            rows={treeOf(named)}
            depth={0}
            problems={problems}
            tagsOf={(name) => {
              const root = roots.get(name);
              return doc && root !== undefined ? tagsUnder(doc, root).filter((tag) => tag !== name) : [];
            }}
          />
        </>
      ) : (
        <Features tags={doc ? tagsUnder(doc, doc.root) : snapshot.tags} />
      )}
    </div>
  );
}

function Heading({ children, count }: { children: ComponentChildren; count?: number }) {
  return (
    <h3 class="flex items-center gap-2 m-0 px-4 pt-2 pb-1 text-tiny font-medium uppercase tracking-[0.06em] text-ink-dim">
      {children}
      {count !== undefined && <span class="font-mono normal-case tracking-normal opacity-70">{count}</span>}
    </h3>
  );
}

/** The features of a part that is one solid, straight under its name. */
function Features({ tags }: { tags: string[] }) {
  if (!tags.length) {
    return <p class="m-0 px-4 py-1 text-ink-dim">No tagged features. A <code class="font-mono text-small">.tag("name")</code> lists one here.</p>;
  }
  return (
    <>
      <Heading count={tags.length}>Features</Heading>
      {tags.map((tag) => (
        <TagRow key={tag} tag={tag} depth={0} />
      ))}
    </>
  );
}

const ROW = "group flex items-center gap-1.5 h-7 pr-2 cursor-pointer hover:bg-panel-2";
/** How far in a row starts, so what is in a group stands under its name. */
const indent = (depth: number) => ({ paddingLeft: `${8 + depth * 16}px` });
const CHEVRON = "flex items-center justify-center size-5 shrink-0 rounded-sm text-ink-dim";

type Named = NonNullable<S.EvaluationSnapshot["named_bodies"]>[number];

interface Under {
  depth: number;
  problems: Problem[];
  tagsOf: (body: string) => string[];
}

function Rows({ rows, ...under }: Under & { rows: TreeRow<Named>[] }) {
  return (
    <>
      {rows.map((row) =>
        "group" in row ? <GroupRow key={row.group.path} group={row.group} {...under} /> : <BodyRow key={row.body.name} body={row.body} {...under} />,
      )}
    </>
  );
}

function toggleGroup(key: string) {
  const next = new Set(S.unfoldedGroups.peek());
  if (!next.delete(key)) next.add(key);
  S.unfoldedGroups.value = next;
}

/** Several bodies as one row: folded until it is asked for, which is what a group is for. */
function GroupRow({ group, depth, problems, tagsOf }: Under & { group: GroupNode<Named> }) {
  const key = `${S.openPath.value}${group.path}`;
  const open = S.unfoldedGroups.value.has(key);
  const names = group.bodies.map((body) => body.name);
  const shown = names.filter((name) => !S.hiddenBodies.value.has(name)).length;
  const focused = !open && names.some((name) => S.focusedBodies.value.includes(name));
  const ofThese = problems.filter((p) => p.bodies.some((body) => names.includes(body)));

  return (
    <>
      <div
        class={`${ROW} ${focused ? "bg-panel-2" : ""}`}
        style={indent(depth)}
        onMouseEnter={() => engine.focusBodies(names)}
        onMouseLeave={() => engine.focusBodies([])}
        onClick={() => toggleGroup(key)}
      >
        <button type="button" aria-expanded={open} aria-label={open ? `Fold ${group.name}` : `Unfold ${group.name}`} class={`${CHEVRON} group-hover:text-ink cursor-pointer`}>
          <Icon name="chevron" class={`size-3.5 transition-transform ${open ? "" : "-rotate-90"}`} />
        </button>
        <span class={`truncate font-medium ${shown ? "text-ink" : "text-ink-dim/50"}`}>{group.name}</span>
        <span class="shrink-0 font-mono text-tiny tabular-nums text-ink-dim opacity-70">{shown && shown < names.length ? `${shown}/${names.length}` : names.length}</span>
        {group.bodies.every((body) => body.reference) && <Reference />}
        <span class="flex-1" />
        {!open && <ProblemDot problems={ofThese} />}
        <Eye name={group.name} hidden={!shown} onToggle={(hide) => engine.setBodiesHidden(names, hide)} />
      </div>
      {open && <Rows rows={group.rows} depth={depth + 1} problems={problems} tagsOf={tagsOf} />}
    </>
  );
}

function BodyRow({ body, depth, problems, tagsOf }: Under & { body: Named }) {
  const { name } = body;
  const open = useSignal(false);
  const tags = tagsOf(name);
  const hidden = S.hiddenBodies.value.has(name);
  const focused = S.focusedBodies.value.includes(name);

  return (
    <>
      <div
        class={`${ROW} ${focused ? "bg-panel-2" : ""}`}
        style={indent(depth)}
        onMouseEnter={() => engine.focusBodies([name])}
        onMouseLeave={() => engine.focusBodies([])}
        onClick={() => engine.revealInCode((source) => bodyNameAt(source, name))}
      >
        {tags.length ? (
          <button
            type="button"
            aria-expanded={open.value}
            aria-label={open.value ? `Fold ${name}` : `Unfold ${name}`}
            class={`${CHEVRON} hover:text-ink cursor-pointer`}
            onClick={(e) => {
              e.stopPropagation();
              open.value = !open.value;
            }}
          >
            <Icon name="chevron" class={`size-3.5 transition-transform ${open.value ? "" : "-rotate-90"}`} />
          </button>
        ) : (
          <span class="size-5 shrink-0" />
        )}
        <span class={`truncate ${hidden ? "text-ink-dim/50" : "text-ink"}`}>{name}</span>
        {body.reference && <Reference />}
        {body.pieces > 1 && <span class="shrink-0 text-small tabular-nums text-ink-dim">{body.pieces} pieces</span>}
        <span class="flex-1" />
        <ProblemDot problems={problems.filter((p) => p.bodies.includes(name))} />
        <Eye name={name} hidden={hidden} onToggle={(hide) => engine.setBodiesHidden([name], hide)} />
      </div>
      {open.value && tags.map((tag) => <TagRow key={tag} tag={tag} depth={depth + 1} body={name} />)}
    </>
  );
}

function Reference() {
  return <span class="shrink-0 text-tiny text-reference">reference</span>;
}

function ProblemDot({ problems }: { problems: Problem[] }) {
  if (!problems.length) return null;
  const said = `${problems.length} ${problems.length === 1 ? "problem" : "problems"}`;
  return (
    <span
      class={`shrink-0 size-2 rounded-full ${problems.some((p) => p.tone === "bad") ? "bg-bad" : "bg-note"}`}
      role="img"
      aria-label={said}
      {...tip({ title: said, text: "Listed under Problems, beside Code." })}
    />
  );
}

function Eye({ name, hidden, onToggle }: { name: string; hidden: boolean; onToggle: (hide: boolean) => void }) {
  return (
    <button
      type="button"
      aria-pressed={hidden}
      aria-label={hidden ? `Show ${name}` : `Hide ${name}`}
      class={[
        "flex items-center justify-center size-6 shrink-0 rounded-sm cursor-pointer hover:text-ink",
        // Always there, so a glance at the tree says bodies can be hidden; quiet until pointed at.
        hidden ? "text-ink-dim" : "text-ink-dim/50 group-hover:text-ink-dim",
      ].join(" ")}
      onClick={(e) => {
        e.stopPropagation();
        onToggle(!hidden);
      }}
    >
      <Icon name={hidden ? "hidden" : "eye"} class="size-4" />
    </button>
  );
}

function TagRow({ tag, depth, body }: { tag: string; depth: number; body?: string }) {
  return (
    <div
      class={ROW}
      style={{ paddingLeft: `${16 + depth * 16}px` }}
      onMouseEnter={() => engine.focusBodies(body ? [body] : [])}
      onMouseLeave={() => engine.focusBodies([])}
      onClick={() => engine.revealInCode(tagAt(tag))}
    >
      <Icon name="tag" class="size-4 shrink-0 text-ink-dim" />
      <span class="truncate text-ink-dim group-hover:text-ink">{tag}</span>
    </div>
  );
}
