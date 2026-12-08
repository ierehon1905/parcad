/** The notice to account holders: its two forms, and what both must carry (src/mail.ts, notices/). */
import { expect, test } from "bun:test";
import { quiet, used } from "../notices/2026-12-08-assistant";
import { type Notice, noticeMail } from "../src/mail";

const HOST = "https://mcp.parcad.dev";

test("a notice reads the same as text and as a page, with its links whole in both", () => {
  const notice: Notice = {
    subject: "Something changed",
    preview: "One line for the inbox.",
    heading: "A <heading> & more",
    lead: ["First paragraph, with [the notice](https://mcp.parcad.dev/privacy) in it."],
    action: { label: "Open it", href: "https://parcad.dev/app/" },
    detail: { heading: "What changes", points: ["One point.", "Another, at [a page](https://parcad.dev/)."] },
    closing: ["Reply to this email."],
    signature: "A person\nParCAD",
  };
  const { subject, text, html } = noticeMail(notice, HOST);
  expect(subject).toBe("Something changed");
  expect(text).toBe(
    [
      "A <heading> & more",
      "First paragraph, with the notice (https://mcp.parcad.dev/privacy) in it.",
      "Open it: https://parcad.dev/app/",
      "What changes",
      "- One point.\n- Another, at a page (https://parcad.dev/).",
      "Reply to this email.",
      "A person\nParCAD",
    ].join("\n\n"),
  );
  expect(html).toContain("A &lt;heading&gt; &amp; more");
  expect(html).toContain('<a href="https://mcp.parcad.dev/privacy"');
  expect(html).toContain('>Open it</a>');
  expect(html).toContain("<li ");
  expect(html).toContain("A person<br>ParCAD");
  expect(html).toContain('<div style="display:none;max-height:0;overflow:hidden">One line for the inbox.</div>');
  expect(html).toContain(`${HOST}/favicon-96.png`);
});

test("only an https link becomes one", () => {
  const { html } = noticeMail({ subject: "s", preview: "p", heading: "h", lead: ["See [this](javascript:alert(1)) and [that](http://plain.test/)."], closing: [], signature: "x" }, HOST);
  expect(html).not.toContain("<a href");
});

test("both forms of the assistant's notice say who receives a request and where the full notice is", () => {
  for (const notice of [used, quiet]) {
    const { text, html } = noticeMail(notice, HOST);
    expect(text).toContain("Anthropic (USA)");
    expect(text).toContain("https://mcp.parcad.dev/privacy");
    expect(text).toContain("reply to this email");
    expect(html).not.toContain("undefined");
  }
  const long = noticeMail(used, HOST);
  const short = noticeMail(quiet, HOST);
  expect(long.text).toContain("Open ParCAD web: https://parcad.dev/app/");
  expect(long.text).toContain("If you never open the tab, nothing is sent.");
  expect(short.text).toContain("If you do not use it, nothing changes for you.");
  expect(short.text).not.toContain("Open ParCAD web");
  expect(short.text.length).toBeLessThan(long.text.length / 2);
});
