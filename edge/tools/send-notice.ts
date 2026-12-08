// Sends a notice (notices/*.ts) to account holders through Resend, one message a person, in the look of src/mail.ts.
//
//   bun tools/send-notice.ts notices/2026-12-08-assistant.ts used --preview used.html     the page a client would draw
//   RESEND_API_KEY=… bun tools/send-notice.ts notices/2026-12-08-assistant.ts used --to addresses.txt --send
//
// Without --send nothing leaves. An address is never printed: a failure is written, with its reason, beside the list.
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { noticeMail, type Notice } from "../src/mail";

const [file, name, ...flags] = process.argv.slice(2);
const flag = (wanted: string) => {
  const at = flags.indexOf(wanted);
  return at < 0 ? undefined : (flags[at + 1] ?? "");
};
if (!file || !name) {
  console.error("usage: bun tools/send-notice.ts NOTICES.ts NAME [--preview OUT.html] [--to ADDRESSES.txt [--send]]");
  process.exit(2);
}
const notice = ((await import(resolve(file))) as Record<string, Notice>)[name];
if (!notice) {
  console.error(`${file} exports no notice called ${name}`);
  process.exit(2);
}
const HOST = "https://mcp.parcad.dev";
const FROM = "ParCAD <privacy@parcad.dev>";
const mail = noticeMail(notice, HOST);

const preview = flag("--preview");
if (preview) writeFileSync(preview, mail.html);

const list = flag("--to");
if (list) {
  const addresses = [...new Set(readFileSync(list, "utf8").split("\n").map((line) => line.trim().toLowerCase()).filter(Boolean))];
  if (!flags.includes("--send")) {
    console.log(`"${mail.subject}" would go to ${addresses.length} addresses from ${FROM}. Add --send to send it.`);
  } else {
    const key = process.env.RESEND_API_KEY;
    if (!key) {
      console.error("RESEND_API_KEY is not set: a key with sending access for parcad.dev, from resend.com/api-keys");
      process.exit(1);
    }
    let sent = 0;
    for (const to of addresses) {
      const reply = await fetch("https://api.resend.com/emails", {
        method: "POST",
        headers: { authorization: `Bearer ${key}`, "content-type": "application/json" },
        body: JSON.stringify({ from: FROM, to, reply_to: "privacy@parcad.dev", ...mail }),
      });
      if (reply.ok) sent += 1;
      else appendFileSync(`${list}.failed`, `${to}\t${reply.status} ${(await reply.text()).slice(0, 200)}\n`);
      // Resend takes two requests a second.
      await new Promise((done) => setTimeout(done, 600));
    }
    console.log(`"${mail.subject}": sent ${sent} of ${addresses.length}${sent < addresses.length ? `; the rest are in ${list}.failed` : ""}`);
  }
}
