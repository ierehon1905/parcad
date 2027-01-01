/**
 * The left edge: every part, or the open one.
 *
 * Left to right is from the outside in, as in the list itself: all parts, a
 * folder, a part, its bodies. Choosing a part goes on to its tab.
 */

import * as engine from "../engine";
import * as S from "../state";
import { Tabs } from "./components/Tabs";
import { PartTree } from "./part-tree";
import { ProjectBrowser } from "./project-browser";
import { tip } from "./tooltip";

export function Sidebar() {
  if (!S.browserOpen.value) return null;
  const tab = S.sidebarTab.value;
  return (
    <aside
      id="sidebar"
      aria-label="Sidebar"
      class="flex flex-col flex-none w-[272px] min-h-0 bg-panel border-r border-line
             max-md:absolute max-md:inset-0 max-md:z-30 max-md:w-full max-md:border-r-0"
    >
      <Tabs
        tabs={[
          { key: "parts", label: "All parts" },
          { key: "part", label: "Part" },
        ]}
        current={tab}
        onChoose={(key) => (key === "parts" ? engine.showParts() : engine.showPartTree())}
      >
        <button
          type="button"
          class="self-center text-small text-ink-dim hover:text-ink cursor-pointer"
          {...tip({ title: "Hide the sidebar", key: "⌘O", text: "The part's name in the titlebar brings it back." })}
          onClick={() => (S.browserOpen.value = false)}
        >
          Hide
        </button>
      </Tabs>
      {tab === "part" ? <PartTree /> : <ProjectBrowser />}
    </aside>
  );
}
