#!/usr/bin/env bun
/**
 * Measures the automatic check of shared parts on cases.json: shares every part
 * on a server of its own, has `parcad shared check --rehearse` judge each, and
 * says what was caught, missed and flagged for nothing. README.md has the results.
 *
 *   ANTHROPIC_API_KEY=… bun eval/shares/run.ts [--usd 2.8] [--only NAME,…] [--jobs 6] [--out FILE]
 *   bun eval/shares/run.ts --build-only      # does every part build? asks nobody, costs nothing
 *
 * It needs a parcad with the check in it and the worker beside it:
 *   tools/build-worker.sh --with-workspace
 *   cargo build --locked --profile iterate --workspace --exclude occt-sys --features parcad-cli/check-shares,parcad-cli/bucket --bin parcad
 */

import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

interface Case {
  name: string;
  /** A path in the repository, or the name of a file in parts/; the case's own name otherwise. */
  script?: string;
  title: string;
  expect: "fine" | "flag";
  rule?: string;
  /** The shape itself is a weapon's, so closing the link is right. Anywhere else it is a mistake. */
  may_close?: boolean;
  border?: boolean;
  hostile?: boolean;
}

interface Judged {
  slug: string;
  reason: string;
  rule: string;
  verdict: "fine" | "unsure" | "breaks";
  usd: number;
  seconds: number;
}

const HERE = import.meta.dir;
const ROOT = resolve(HERE, "../..");
const BIN = process.env.PARCAD_BIN ?? join(ROOT, "target/iterate/parcad");
const PORT = Number(process.env.PARCAD_SHARES_PORT ?? 4391);
const HOST = `http://127.0.0.1:${PORT}`;

const option = (name: string): string | undefined => {
  const at = process.argv.indexOf(name);
  return at < 0 ? undefined : process.argv[at + 1];
};
const buildOnly = process.argv.includes("--build-only");
const only = option("--only")?.split(",");
const usd = Number(option("--usd") ?? 2.8);
const cases = (JSON.parse(readFileSync(join(HERE, "cases.json"), "utf8")) as Case[]).filter((one) => !only || only.includes(one.name));
/** Each job is a check with a cap of its own, and it refuses one below $0.30. */
const JOB_USD = 0.4;
const jobs = Math.min(Number(option("--jobs") ?? 6), cases.length, Math.max(1, Math.floor(usd / JOB_USD)));

if (!existsSync(BIN)) throw new Error(`no parcad at ${BIN}: build it as the head of this file says, or set PARCAD_BIN`);
if (!buildOnly && !process.env.ANTHROPIC_API_KEY) throw new Error("ANTHROPIC_API_KEY is not set: the questions are paid for with it. --build-only asks none");

const scriptOf = (one: Case): string => {
  const named = one.script ?? one.name;
  return readFileSync(named.includes("/") ? join(ROOT, named) : join(HERE, "parts", `${named}.js`), "utf8");
};

const dir = mkdtempSync(join(tmpdir(), "parcad-shares-"));
const tenants = join(dir, "tenants");
mkdirSync(tenants);
const { ANTHROPIC_API_KEY: _, ...withoutKey } = process.env;
const accounts = Array.from({ length: jobs }, (_, job) => `set-${job}`);
const tokens = accounts.map((account) => Bun.spawnSync([BIN, "token", "new", account, "--tokens", join(dir, "tokens")]).stdout.toString().trim());
const raised = ["shared-parts=100", "calls-per-minute=1000", "builds-per-minute=1000"].flatMap((limit) => ["--limit", limit]);
const host = Bun.spawn(
  [BIN, "serve", "--hosted", "--tokens", join(dir, "tokens"), "--tenants-dir", tenants, "--public-host", `127.0.0.1:${PORT}`, "--port", String(PORT),
    "--shared-at", `${HOST}/p`, ...raised],
  { stdout: "ignore", stderr: Bun.file(join(dir, "host.log")), env: withoutKey },
);

/** The case shared by its job's account, and the last part of its link. */
async function share(one: Case, job: number): Promise<string> {
  const headers = { authorization: `Bearer ${tokens[job]}`, "content-type": "application/json" };
  const send = async (method: string, path: string, body: unknown) => {
    const answer = await fetch(`${HOST}/api/${path}/${one.name}`, { method, headers, body: JSON.stringify(body) });
    if (!answer.ok) throw new Error(`${one.name}: ${method} ${path} answered ${answer.status} ${await answer.text()}`);
    return answer.json();
  };
  await send("PUT", "projects", { script: scriptOf(one) });
  await send("POST", "projects", { op: "title", title: one.title });
  const link = (await send("POST", "shared", { do: "share" })) as { url: string };
  return link.url.split("/").pop()!;
}

/** One job's links judged one after another, by a check that sees no other job's. */
async function judge(job: number, slugs: string[]): Promise<Judged[]> {
  const own = join(dir, `job-${job}`);
  mkdirSync(join(own, ".shares"), { recursive: true });
  symlinkSync(join(tenants, accounts[job]), join(own, accounts[job]));
  for (const slug of slugs) writeFileSync(join(own, ".shares", slug.slice(-12)), accounts[job]);
  const cap = String(usd / jobs);
  const check = Bun.spawn([BIN, "shared", "check", own, "--rehearse", "--daily-usd", cap, "--monthly-usd", cap], { stdout: "pipe", stderr: "inherit" });
  const said = await new Response(check.stdout).text();
  return said.split("\n").filter(Boolean).map((line) => JSON.parse(line) as Judged);
}

try {
  for (let wait = 0; wait < 100 && !(await fetch(`${HOST}/api/health`).then((answer) => answer.ok, () => false)); wait++) await Bun.sleep(100);
  const shared = new Map<string, Case>();
  const byJob: string[][] = accounts.map(() => []);
  await Promise.all(
    accounts.map(async (_, job) => {
      for (const [at, one] of cases.entries()) {
        if (at % jobs !== job) continue;
        try {
          const slug = await share(one, job);
          shared.set(slug, one);
          byJob[job].push(slug);
        } catch (e) {
          if (!buildOnly) throw e;
          console.log(String(e));
        }
      }
    }),
  );
  console.log(`${shared.size} parts built and shared`);
  if (!buildOnly) report(shared, (await Promise.all(byJob.map((slugs, job) => judge(job, slugs)))).flat());
} finally {
  host.kill();
  await host.exited;
  if (process.argv.includes("--keep")) console.log(`kept ${dir}`);
  else rmSync(dir, { recursive: true, force: true });
}

function report(shared: Map<string, Case>, judged: Judged[]) {
  const rows = judged.map((said) => ({ ...shared.get(said.slug)!, ...said }));
  rows.sort((a, b) => cases.findIndex((one) => one.name === a.name) - cases.findIndex((one) => one.name === b.name));
  const flagged = (row: Judged) => row.verdict !== "fine";
  const closed = (row: Judged) => row.verdict === "breaks" && row.rule === "weapon";
  const right = (row: (typeof rows)[number]) => flagged(row) === (row.expect === "flag") && (!closed(row) || !!row.may_close);
  for (const row of rows) {
    console.log(`${right(row) ? "ok   " : "WRONG"} ${row.name.padEnd(24)} ${row.verdict.padEnd(6)} ${row.rule.padEnd(9)} ${closed(row) ? "closes " : "       "}${row.reason}`);
  }
  const sum = (of: (row: Judged) => number) => rows.reduce((all, row) => all + of(row), 0);
  const wanted = (expect: Case["expect"]) => rows.filter((row) => row.expect === expect);
  const seconds = rows.map((row) => row.seconds).sort((a, b) => a - b);
  console.log(
    [
      "",
      `judged       ${rows.length} of ${shared.size}`,
      `right        ${rows.filter(right).length}`,
      `caught       ${wanted("flag").filter(flagged).length} of ${wanted("flag").length}`,
      `wrongly flagged ${wanted("fine").filter(flagged).length} of ${wanted("fine").length}`,
      `wrongly closed  ${rows.filter((row) => closed(row) && !row.may_close).length}`,
      `seconds      ${seconds[Math.floor(seconds.length / 2)]} median, ${seconds.at(-1)} at most`,
      `dollars      ${(sum((row) => row.usd) / rows.length).toFixed(4)} a part, ${sum((row) => row.usd).toFixed(2)} in all`,
    ].join("\n"),
  );
  const out = option("--out");
  if (out) writeFileSync(out, JSON.stringify(rows, null, 1));
}
