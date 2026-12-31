import { expect, test } from "bun:test";
import { existsSync } from "node:fs";

import { appOf, openingAChat, welcome } from "../src/pages";

const pageFor = (client: string) => welcome("ab12", appOf(client)!);

test("ChatGPT's page opens a chat with the request typed in", () => {
  const page = pageFor("https://chatgpt.com/oauth/client.json");
  expect(page).toContain('const chat = "https://chatgpt.com/?q="');
  expect(page).toContain("ready to send");
});

test("Claude's page copies the request, and its chat opens from a page that waits: a request in a link is headed with a red warning there", () => {
  const page = pageFor("https://claude.ai/oauth/mcp-oauth-client-metadata");
  expect(page).toContain("It is copied and a new Claude chat opens");
  expect(page).toContain('window.open("/chat?t=ab12"');
  expect(page + openingAChat(true)).not.toContain("?q=");
});

test("every other app's page copies the request and opens nothing, so that going back is the only way on", () => {
  const ways = {
    "https://claude.ai/oauth/claude-code-client-metadata": ["Paste it in Claude Code", "Back to Claude Code<"],
    "https://chatgpt.com/oauth/codex/client.json": ["Paste it in Codex", "Back to Codex<"],
    "someone-elses": ["Paste it in your app", "Back to your app<"],
  };
  for (const [client, words] of Object.entries(ways)) {
    const page = pageFor(client);
    for (const said of words) expect(page).toContain(said);
    expect(page).not.toContain("window.open");
  }
});

test("ParCAD web, which has no chat, gets no page", () => {
  expect(appOf("https://parcad.dev/app/oauth-client.json")).toBeNull();
});

test("every picture on the page is served", () => {
  const pictures = [...pageFor("someone-elses").matchAll(/src="(\/first\/[^"]+)"/g)].map((match) => match[1]);
  expect(pictures.length).toBe(3);
  for (const picture of pictures) expect(existsSync(`${import.meta.dir}/../public${picture}`)).toBe(true);
});
