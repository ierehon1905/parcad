import { expect, test } from "bun:test";
import { existsSync } from "node:fs";

import { appOf, welcome } from "../src/pages";

const pageFor = (client: string) => welcome("ab12", appOf(client));

test("a card opens a chat where the app has an address for one, and is copied where it has none", () => {
  const claude = pageFor("https://claude.ai/oauth/mcp-oauth-client-metadata");
  expect(claude).toContain('const chat = "https://claude.ai/new";\nconst typed = false');
  expect(claude).toContain("paste it there and send");
  const chatgpt = pageFor("https://chatgpt.com/oauth/client.json");
  expect(chatgpt).toContain('const chat = "https://chatgpt.com/?q=";\nconst typed = true');
  expect(chatgpt).toContain("ready to send");
  for (const client of ["https://claude.ai/oauth/claude-code-client-metadata", "https://chatgpt.com/oauth/codex/client.json", "someone-elses"]) {
    const page = pageFor(client);
    expect(page).toContain('const chat = ""');
    expect(page).toContain("Tap one to copy it");
  }
});

test("ParCAD web, which has no chat, is offered no request", () => {
  const page = pageFor("https://parcad.dev/app/oauth-client.json");
  expect(page).not.toContain("data-ask");
  expect(page).toContain("Open ParCAD");
});

test("every picture on the page is served", () => {
  const pictures = [...pageFor("someone-elses").matchAll(/src="(\/first\/[^"]+)"/g)].map((match) => match[1]);
  expect(pictures.length).toBe(3);
  for (const picture of pictures) expect(existsSync(`${import.meta.dir}/../public${picture}`)).toBe(true);
});
