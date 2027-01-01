#!/usr/bin/env bun
// Where to report a vulnerability, as /.well-known/security.txt (RFC 9116): one
// text for parcad.dev and mcp.parcad.dev, written when each is built, so that a
// deploy moves the date it expires on.
//
//     bun tools/security-txt.ts write <folder>...   # <folder>/.well-known/security.txt
//     bun tools/security-txt.ts check <where>...    # a folder, or the https:// address of a host
//
// site/layout.sh writes the site's and edge/wrangler.toml the edge's; web.yml
// checks what it deploys and security-txt.yml what both hosts serve.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export const PATH = "/.well-known/security.txt";
export const HOSTS = ["https://parcad.dev", "https://mcp.parcad.dev"];
export const TYPE = "text/plain; charset=utf-8";

const DAY_MS = 86_400_000;
/** RFC 9116 advises less than a year. */
export const LASTS_DAYS = 300;
/** Left when a check starts to fail: time to deploy before the file lapses. */
export const RENEW_DAYS = 60;

/** The file as built at `now`. It expires at a midnight, so that builds of one day write the same bytes. */
export function securityTxt(now = Date.now()): string {
  const expires = new Date((Math.floor(now / DAY_MS) + LASTS_DAYS) * DAY_MS);
  return [
    "Contact: mailto:contact@parcad.dev",
    "Contact: https://github.com/ierehon1905/parcad/security/advisories/new",
    `Expires: ${expires.toISOString().replace(".000Z", "Z")}`,
    "Preferred-Languages: en, ru",
    ...HOSTS.map((host) => `Canonical: ${host}${PATH}`),
    "Policy: https://github.com/ierehon1905/parcad/blob/main/SECURITY.md",
    "",
  ].join("\n");
}

/** What is wrong with a file somebody is served, or null. */
export function problem(text: string, now = Date.now()): string | null {
  const [expires, ...more] = [...text.matchAll(/^Expires: (.+)$/gm)].map(([, date]) => Date.parse(date));
  if (expires === undefined || more.length > 0 || Number.isNaN(expires)) return "it has no single Expires date";
  const left = Math.floor((expires - now) / DAY_MS);
  if (left < RENEW_DAYS) return `it expires in ${left} days, and a deploy renews it`;
  const undated = (file: string) => file.replace(/^Expires: .+$/m, "");
  if (undated(text) !== undated(securityTxt(now))) return "it is not the text tools/security-txt.ts writes, and a deploy brings it up to date";
  return null;
}

/** What gives the file its charset once Cloudflare serves it: `wrangler dev` adds one by itself, so only a deploy shows its absence. */
const TYPED = `${PATH}\n  Content-Type: ${TYPE}\n`;

/** The same, of a folder that was built or of a host that is up. */
export async function problemAt(where: string): Promise<string | null> {
  if (!where.startsWith("https://")) {
    const read = (name: string) => (existsSync(join(where, name)) ? readFileSync(join(where, name), "utf8") : null);
    const text = read(PATH);
    if (text === null) return "it is not there";
    return read("_headers")?.includes(TYPED) ? problem(text) : `${join(where, "_headers")} does not give it the type ${TYPE}`;
  }
  const answer = await fetch(where + PATH, { redirect: "manual" });
  if (answer.status !== 200) return `it answers ${answer.status}`;
  const type = answer.headers.get("content-type")?.toLowerCase().replace(/;\s*/, "; ");
  return type === TYPE ? problem(await answer.text()) : `its type is ${type}, not ${TYPE}`;
}

if (import.meta.main) {
  const [what, ...places] = process.argv.slice(2);
  if (!["write", "check"].includes(what) || places.length === 0) {
    console.error("usage: bun tools/security-txt.ts write <folder>... | check <folder or https:// host>...");
    process.exit(2);
  }
  for (const where of places) {
    if (what === "write") {
      const file = join(where, PATH);
      mkdirSync(join(where, ".well-known"), { recursive: true });
      writeFileSync(file, securityTxt());
      console.log(`wrote ${file}`);
      continue;
    }
    const wrong = await problemAt(where);
    if (wrong) process.exitCode = 1;
    console.log(`${where}${PATH}: ${wrong ?? "ok"}`);
  }
}
