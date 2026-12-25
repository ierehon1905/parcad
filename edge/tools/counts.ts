// The edge's daily totals (src/counts.ts): new accounts by the way they signed in, the first request they
// took, and until 2026-12-25 where they had heard of ParCAD, summed over the days asked for.
//
//   bun tools/counts.ts [--days N]        reads the production edge's table through wrangler
import { FIRST } from "../src/counts";

/** The answers of the question asked until 2026-12-25; `chatgpt_apps` was the directory answer until 2026-12-22. */
const HEARD = ["app_directory", "chatgpt_apps", "website", "search", "social", "mcp_list", "friend", "other", "skipped"];

const at = process.argv.indexOf("--days");
const days = at > 0 ? Number(process.argv[at + 1]) : 30;
if (!Number.isInteger(days) || days < 1) throw new Error("--days takes a whole number of days");
const since = new Date(Date.now() - (days - 1) * 86_400_000).toISOString().slice(0, 10);

const wrangler = (...args: string[]) => {
  const run = Bun.spawnSync(["bun", "x", "wrangler", "kv", "key", ...args, "--binding", "ACCOUNTS", "--env", "production", "--remote"]);
  if (run.exitCode !== 0) throw new Error(`wrangler kv key ${args[0]} failed: ${run.stderr.toString().trim()}`);
  return run.stdout.toString();
};

const keys = (JSON.parse(wrangler("list", "--prefix", "count:")) as { name: string }[]).map((key) => key.name);
const totals = new Map<string, number>();
for (const key of keys) {
  const [, day, kind, name] = key.split(":");
  if (day < since) continue;
  const value = Number(wrangler("get", key).trim().split("\n").pop());
  totals.set(`${kind}:${name}`, (totals.get(`${kind}:${name}`) ?? 0) + value);
}

const line = (kind: string, names: string[]) =>
  names.map((name) => `${name} ${totals.get(`${kind}:${name}`) ?? 0}`).join(", ");
console.log(`since ${since}`);
console.log(`signed up: ${line("signup", ["google", "github", "chatgpt", "email", "test"])}`);
console.log(`first:     ${line("first", FIRST)}`);
console.log(`heard:     ${line("heard", HEARD)}`);
