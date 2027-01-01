/** What a security.txt must say (RFC 9116), and what the check of a built or served one refuses. */

import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { HOSTS, LASTS_DAYS, PATH, problem, problemAt, RENEW_DAYS, securityTxt } from "../../tools/security-txt";

const DAY_MS = 86_400_000;
const NOON = Date.UTC(2027, 0, 1, 12);

const fields = (name: string) => [...securityTxt(NOON).matchAll(new RegExp(`^${name}: (.+)$`, "gm"))].map(([, value]) => value);

test("the file has each field RFC 9116 asks for, and a Canonical for each host", () => {
  expect(fields("Contact")).toEqual(["mailto:contact@parcad.dev", "https://github.com/ierehon1905/parcad/security/advisories/new"]);
  expect(fields("Expires")).toEqual(["2027-10-28T00:00:00Z"]);
  expect(fields("Preferred-Languages")).toEqual(["en, ru"]);
  expect(fields("Canonical")).toEqual(HOSTS.map((host) => host + PATH));
  expect(LASTS_DAYS).toBeLessThan(365);
  expect(securityTxt(NOON)).toMatch(/^([A-Z][A-Za-z-]+: \S.*\n)+$/);
});

test("its Policy is a file of this repository", () => {
  const [policy] = fields("Policy");
  const file = policy.replace("https://github.com/ierehon1905/parcad/blob/main/", "../../");
  expect(existsSync(new URL(file, import.meta.url))).toBe(true);
});

test("builds of one day write the same bytes", () => {
  expect(securityTxt(NOON)).toBe(securityTxt(NOON + 11 * 3_600_000));
});

test("the check passes a fresh file and fails one well before it lapses", () => {
  const file = securityTxt(NOON);
  expect(problem(file, NOON)).toBeNull();
  expect(problem(file, NOON + (LASTS_DAYS - RENEW_DAYS - 1) * DAY_MS)).toBeNull();
  expect(problem(file, NOON + (LASTS_DAYS - RENEW_DAYS) * DAY_MS)).toContain("it expires in 59 days");
});

test("the check refuses a file with no date, with two, or with another text", () => {
  const file = securityTxt(NOON);
  const [dated] = file.match(/^Expires: .+\n/m)!;
  expect(problem(file.replace(dated, ""), NOON)).toContain("no single Expires");
  expect(problem(file.replace(dated, dated + dated), NOON)).toContain("no single Expires");
  expect(problem(file.replace(dated, "Expires: soon\n"), NOON)).toContain("no single Expires");
  expect(problem(file.replace("contact@", "nobody@"), NOON)).toContain("not the text");
});

test("a built folder passes with the site's _headers and with the edge's, and not without", async () => {
  const folder = mkdtempSync(join(tmpdir(), "parcad-security-txt-"));
  expect(await problemAt(folder)).toBe("it is not there");
  mkdirSync(join(folder, ".well-known"));
  writeFileSync(join(folder, PATH), securityTxt());
  expect(await problemAt(folder)).toContain("does not give it the type");
  for (const ours of ["../../site/public/_headers", "../public/_headers"]) {
    writeFileSync(join(folder, "_headers"), readFileSync(new URL(ours, import.meta.url)));
    expect(await problemAt(folder)).toBeNull();
  }
  rmSync(folder, { recursive: true });
});
