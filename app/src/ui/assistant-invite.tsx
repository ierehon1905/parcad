/**
 * The invitation to the host's assistant, for whoever is not looking at it:
 * a strip under the titlebar with the one press that brings its tab in front.
 *
 * It answers a window arranged before there was an assistant: the code
 * hidden, or the code chosen over it. It is gone for good once this
 * browser's person has pressed it, closed it or built a part by asking.
 */

import * as assistant from "../assistant";
import * as engine from "../engine";
import * as S from "../state";
import { Banner } from "./components/Banner";
import { Button } from "./components/Button";

export function AssistantInvite() {
  const now = assistant.state.value?.state;
  if (now !== "ready" && now !== "offered") return null;
  if (S.assistantMet.value || S.keyboardUp.value) return null;
  if (S.codeVisible.value && S.editorTab.value === "assistant") return null;
  return (
    <Banner id="assistant-invite" onDismiss={() => (S.assistantMet.value = true)} dismissLabel="Hide this invitation">
      <span>
        <span class="text-accent">New.</span> Describe a part and the assistant builds it. Free.
      </span>
      <Button
        variant="primary"
        onClick={() => {
          S.assistantMet.value = true;
          engine.showAssistant();
        }}
      >
        Try the assistant
      </Button>
      <span class="flex-1" />
    </Banner>
  );
}
