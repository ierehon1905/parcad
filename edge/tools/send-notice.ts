// Sends a notice (notices/*.ts) to account holders through Cloudflare Email Sending, one message a person, in the look of
// src/mail.ts. wrangler sends it as whoever it is signed in as (`bun x wrangler login`), so there is no key to give.
//
//   bun tools/send-notice.ts notices/2026-12-08-assistant.ts used --preview used.html     the page a client would draw
//   bun tools/send-notice.ts notices/2026-12-08-assistant.ts used --to addresses.txt --send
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
const FROM = "privacy@parcad.dev";
/** The account may send 1000 messages a day, the sign-in codes among them: what a notice may take of that. */
const A_DAY = 900;
const mail = noticeMail(notice, HOST);

const preview = flag("--preview");
if (preview) writeFileSync(preview, mail.html);

const list = flag("--to");
if (list) {
  const addresses = [...new Set(readFileSync(list, "utf8").split("\n").map((line) => line.trim().toLowerCase()).filter(Boolean))];
  if (!flags.includes("--send")) {
    console.log(`"${mail.subject}" would go to ${addresses.length} addresses from ${FROM}. Add --send to send it.`);
  } else {
    if (addresses.length > A_DAY) {
      console.error(`${addresses.length} addresses are more than the ${A_DAY} a day that leave room for sign-in codes. Split the list and send a part a day.`);
      process.exit(1);
    }
    let sent = 0;
    for (const to of addresses) {
      const run = Bun.spawnSync(
        ["bun", "x", "wrangler", "email", "sending", "send", `--from=${FROM}`, "--from-name=ParCAD", `--to=${to}`, `--subject=${mail.subject}`, `--text=${mail.text}`, `--html=${mail.html}`],
        { cwd: `${import.meta.dir}/..`, stdin: "ignore" },
      );
      const said = `${run.stdout}${run.stderr}`;
      // wrangler ends well on an address that bounced, and only says so.
      if (run.exitCode === 0 && !said.includes("Permanently bounced")) sent += 1;
      else appendFileSync(`${list}.failed`, `${to}\t${/email\.sending\.error\S*/.exec(said)?.[0] ?? said.replace(/\s+/g, " ").trim().slice(-300)}\n`);
    }
    console.log(`"${mail.subject}": sent ${sent} of ${addresses.length}${sent < addresses.length ? `; the rest are in ${list}.failed` : ""}`);
  }
}
