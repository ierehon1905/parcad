/** The sign-in page offers only the ways in this server can complete. */

import { expect, test } from "bun:test";
import { codeMail } from "../src/mail";
import { accessCode, privacy, signIn, terms } from "../src/pages";

const choices = { handle: "h", back: "/authorize?x=1", client: "a client", google: false, github: false, chatgpt: false, email: false, access: false, test: false };

test("a way in whose secrets are missing is not offered", () => {
  const page = signIn({ ...choices, github: true });
  expect(page).toContain(">GitHub</button>");
  expect(page).not.toContain("Email me a code");
  expect(page).not.toContain("or by email");
  expect(page).not.toContain("Google");
});

test("email is offered beside a provider once the server can send a code", () => {
  const page = signIn({ ...choices, github: true, email: true });
  expect(page).toContain("or by email");
  expect(page).toContain("Email me a code");
});

test("a server with no way in says so rather than showing an empty form", () => {
  const page = signIn(choices);
  expect(page).toContain("No way in is set up on this server yet");
  expect(page).not.toContain("Email me a code");
});

test("the access code is a quiet link only while the server has one, and its form leads back to the other ways in", () => {
  expect(signIn({ ...choices, github: true })).not.toContain("access code");
  const page = signIn({ ...choices, github: true, access: true });
  expect(page).toContain('<button class="link" type="submit">Have an access code?</button>');
  expect(page).toContain('value="access-code"');
  const form = accessCode("h", "/authorize?x=1", "That code is not right.");
  expect(form).toContain('name="code"');
  expect(form).toContain("That code is not right.");
  expect(form).toContain('<a href="/authorize?x=1">Other ways to sign in</a>');
  expect(accessCode("h", "https://evil.test/")).not.toContain("evil.test");
});

test("the privacy page says what the assistant sends and counts only on a server that has one", () => {
  const without = privacy();
  for (const word of ["model provider", "Anthropic", "OpenRouter", "built-in assistant"]) expect(without).not.toContain(word);

  const withOne = privacy("anthropic-and-elsewhere");
  expect(withOne).toContain("we send your words, and the scripts and measurements of the parts the assistant reads and builds for it, to a model provider named below");
  expect(withOne).toContain("never written to disk or to a log");
  expect(withOne).toContain("ParCAD web keeps the conversation in your browser, on your own device, until you sign out.");
  expect(withOne).toContain("as a sum of money, and the id Anthropic made for your account, both under your account id");
  expect(withOne).toContain("with an id it made for your account at our request");
  expect(withOne).toContain("we tell it nothing else about you");
  expect(withOne).toContain("The country your request arrives from decides which provider receives it, and is not kept.");
  expect(withOne).toContain("Anthropic (USA) receives what you ask");
  expect(withOne).toContain("OpenRouter (USA) receives it instead");
  expect(withOne).toContain("how many accounts used up their week's allowance");
  expect(withOne).toContain("what the model use cost by provider");
  // What it adds, it adds: nothing the notice said before is gone.
  for (const sentence of without.split(/(?<=\.)\s+/).filter((part) => part.includes("<strong>Your parts</strong>") || part.includes("Limited Use"))) {
    expect(withOne).toContain(sentence);
  }

  // A service with Anthropic alone names no second provider, and says nothing leaves where it is not offered.
  const alone = privacy("anthropic");
  expect(alone).toContain("Anthropic (USA) receives what you ask");
  expect(alone).toContain("The country your request arrives from decides whether the assistant is offered, and is not kept.");
  expect(alone).toContain("Where Anthropic does not offer its service, the assistant is not offered and nothing is sent.");
  for (const word of ["OpenRouter", "DeepSeek", "which provider receives it"]) expect(alone).not.toContain(word);
});

test("the privacy page names what is kept and carries Google's Limited Use statement", () => {
  const page = privacy();
  expect(page).toContain("Your email address");
  expect(page).toContain("Limited Use requirements");
  expect(page).toContain("Messages you send us");
  expect(page).toContain("How your account is used");
  expect(page).toContain('class="wide"');
  expect(signIn({ ...choices, github: true })).toContain('href="/privacy"');
});

test("the terms keep the liability clause's exceptions and the sign-in page links both pages", () => {
  const page = terms();
  expect(page).toContain("Nothing here limits liability for intent or gross negligence");
  expect(page).toContain("Spanish law applies");
  expect(signIn({ ...choices, github: true })).toContain('href="/terms"');
});

test("no page sends its visitor to another site for a font", () => {
  for (const page of [privacy(), terms(), signIn({ ...choices, github: true })]) {
    expect(page).not.toContain("googleapis");
    expect(page).toContain("url(/fonts/geist.woff2)");
  }
});

test("a phone can find the code in the email: it stands alone, right after the word that names it", () => {
  const { subject, text, html } = codeMail("402913", "https://mcp.parcad.dev");
  expect(subject).toBe("402913 is your ParCAD sign-in code");
  expect(text).toContain("sign-in code is:\n\n402913\n");
  expect(html).toContain(">402913</td>");
  const read = html.slice(html.indexOf("Your sign-in code</td>"), html.indexOf(">402913</td>") + 1).replace(/<[^>]*>/g, "");
  expect(read).not.toMatch(/\d/);
});
