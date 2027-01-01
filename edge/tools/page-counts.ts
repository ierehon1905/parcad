// What people did on parcad.dev, from the daily totals its pages post (src/page-counts.ts): each step beside the
// page loads it is a share of, summed over the days asked for.
//
//   bun tools/page-counts.ts [--days N] [--local]     reads the production table through wrangler, or a dev run's
import { COUNTED, type Surface } from "../src/counted";

const at = process.argv.indexOf("--days");
const days = at > 0 ? Number(process.argv[at + 1]) : 30;
if (!Number.isInteger(days) || days < 1) throw new Error("--days takes a whole number of days");
const since = new Date(Date.now() - (days - 1) * 86_400_000).toISOString().slice(0, 10);

const where = process.argv.includes("--local") ? ["--local"] : ["--env", "production", "--remote"];
const sql = `SELECT surface, step, SUM(times) AS times FROM page_counts WHERE day >= '${since}' GROUP BY surface, step`;
const run = Bun.spawnSync(["bun", "x", "wrangler", "d1", "execute", "COUNTS", ...where, "--json", "--command", sql], { cwd: `${import.meta.dir}/..` });
if (run.exitCode !== 0) throw new Error(`wrangler d1 execute failed: ${run.stderr.toString().trim() || run.stdout.toString().trim()}`);
const [{ results }] = JSON.parse(run.stdout.toString()) as [{ results: { surface: string; step: string; times: number }[] }];

const TITLES: Record<Surface, string> = { site: "The landing page", web: "ParCAD web, signed out", account: "ParCAD web, signed in" };
console.log(`since ${since}, page loads and the share of them that got to each step`);
for (const surface of Object.keys(COUNTED) as Surface[]) {
  const times = new Map(results.filter((row) => row.surface === surface).map((row) => [row.step, row.times]));
  const opened = times.get("opened") ?? 0;
  console.log(`\n${TITLES[surface]}: ${opened} opened`);
  for (const step of COUNTED[surface]) {
    const count = times.get(step) ?? 0;
    if (step === "opened" || count === 0) continue;
    console.log(`  ${step.replaceAll("_", " ").padEnd(24)} ${String(count).padStart(6)}  ${opened ? `${Math.round((100 * count) / opened)}%` : ""}`);
  }
}
