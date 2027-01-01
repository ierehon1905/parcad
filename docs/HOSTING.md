# Hosting ParCAD: one server for every client

`parcad serve` is the whole application with no window (docs/ARCHITECTURE.md,
"One application, two windows"). Hosted on a machine with a public address it
serves two kinds of client that cannot carry a kernel of their own:

- an app whose own agent service calls `/mcp` on the user's behalf, from a
  device too small to carry the kernel;
- Claude's remote MCP connectors, which reach a server by URL from Anthropic's
  cloud and need a stable HTTPS address, and for a directory listing OAuth 2.1.

Both are the same host. What a hosted host needs beyond `parcad serve` on a
laptop is in three parts: a container to run it in (`packaging/docker/`), one
tenant per token so users cannot read each other's parts, and a front that
terminates TLS. This file holds what was measured and what was decided; the
code holds the rules.

## Sizing

Measured 2026-11-05 on an Apple M4 Pro (10 performance cores, 24 GB) with
the installed parcad 0.0.11 on a scratch host, over 222 scripts: every
`examples/*.js` and `eval/scripts/*.js`. 165 built; the rest are refusal
cases, or `.smooth()` parts that 0.0.11 lacks. Raw rows are one JSON line per
script in the measurement's `sweep.log`.

| per build | median | p90 | p99 | max |
|---|---|---|---|---|
| kernel time | 53 ms | 1.5 s | 14 s | 36 s (`pleated-shade-box-cut`) |
| wall, CLI → MCP → reply | 147 ms | 2.6 s | 21 s | 48 s |
| worker peak RSS | 159 MB | 334 MB | 765 MB | 1.97 GB (`walled-twisted-pleats`) |
| host peak RSS | 62 MB | 115 MB | 143 MB | 786 MB (`pleated-shade`) |

136 of 165 parts build in under a second; 10 take over five. The host's own
work after the kernel (perception, the print check, meshing) adds a median
75 ms and up to 14.6 s.

**The pool caps nothing.** `parcad_occt::host` keeps two idle workers warm
(`MAX_IDLE`) and otherwise spawns one worker per concurrent request: sixteen
parallel requests are sixteen workers. The only knobs are `PARCAD_OCCT_TIMEOUT`
(20 s) and `PARCAD_OCCT_WORKER`.

**What a worker keeps is the allocator's, not the cache's.** The sweep's
`peak_worker_kb` is a running maximum: 1.97 GB is the peak *during*
`walled-twisted-pleats` (1.73 GB with the build cache bypassed, so the cache
adds 7 %), and `BuildCache` ages its entries out after two builds
while it holds over 256 MB (eight documents under that), leaving
under 10 MB live after `pleated-shade`'s 1.4 GB peak. What stays resident is
freed pages the C++ allocator has not returned: on glibc permanently, so a
Linux worker sat at 665–1,872 MB through a sequence of ten heavy parts. Since
`40de153c` the worker measures its own footprint after each reply
(`crates/parcad-occt/src/resident.rs`), asks the allocator to return freed
pages when it holds over 128 MB, and reports the number to the host, which
retires a worker holding over 512 MB instead of pooling it. The same Linux
sequence now reads 213, 214, 41, 65, 45, 246, 72, 94, 114, 119 MB, and the
desktop editing loop's rebuild median is unchanged (70.5 → 70 ms on Linux,
81 → 80 ms on macOS).

**Concurrency, bracket (about 100 ms of kernel):** 1 request at a time gives
5.5 builds/s at 180 ms; 4 give 15–20/s; 16 give 31–33/s at 400–500 ms with
each request's kernel time 2–3× longer, saturating past about eight, the
number of performance cores. A 1 s part (`thread-m8-3-turns`) goes from
0.4–0.9/s alone to 2.2/s at 16 with 6.9 s latency. Memory under that load:
600 MB (bracket) to 1.1 GB (thread) across 16 workers and the host. Idle:
a fresh host is 3.9 MB; a warm worker holding a part is 45–100 MB.

**The host keeps finished builds by weight.** The last eight stay whatever they
weigh, and older ones while all of them come to under 256 MB (`HOSTED_BYTES`,
`crates/parcad-host/src/service/builds.rs`), out of the gigabyte the workers'
caps leave the host. Every account shares them and none is on disk, and
one nobody has asked for in a day goes with the hourly sweep. With eight
alone, a photo of a part whose build had been crowded out built it again:
`pleated-shade` took 10.1 s from the press to the first picture, where parts whose build
was still held took 0.4 to 0.6 s (2027-01-01, M4 Pro). A part of over
400 000 triangles is photographed from a lighter mesh, which only a worker that
holds the part can make, so a server makes it in the first measuring step after
the part is drawn (`light_for_a_photo`). With both, a photo asked for after 40
other builds is set up in 97 ms instead of 9 to 13 s.

Disk: `parcad` 18 MB and `parcad-occt-worker` 32 MB.

**On a 2-vCPU / 4 GB x86 box (inferred):** a cloud vCPU is 2–2.5× slower
than an M4 Pro core, so the median build is about 0.3–0.4 s, the p90 3–4 s and
the p99 over 30 s. Two builds run at once; a third queues. Host plus two
active workers is 0.3–0.8 GB in the common case, and one p99 part alone can
fill 4 GB. So a hosted host must cap in-flight builds at two or three (the
pool will not: `--builds`), keep the 20 s default timeout, and give the
container a memory limit near 3 GB so one p99 build cannot take the box with
it (workers past 512 MB are retired on their own). With that,
one such box carries roughly 10–20 concurrently active agent users, each
building a part every 10–30 s; without the cap, five or six simultaneous
heavy builds swap or kill it. Each worker is now capped as well, at the
container's memory less a gigabyte, shared among the builds ("Limits"), so a
runaway part fails on its own instead.

## Tenancy

Two designs were weighed, and measured. One `parcad serve` process per tenant
behind a thin front costs 22–35 MB per idle tenant with a warm worker (a host
answers `/api/health` 35 ms after spawn, idles at 8 MB, and its first build
including the worker spawn is 59 ms end to end), which is nothing at ten
tenants and 8–35 GB at a thousand; it needs a supervisor, one socket per
process, and gives no way to cap total kernel concurrency except in the front.
And it buys less isolation than it looks: path names, symlinks, `importPart`,
the export folder, request limits and every refusal still have to be enforced
inside the service, because a process reads wherever its user may. So the host
runs **one process with tenants inside it**, which is what landed:

- A tenant is an id and a root folder (`crates/parcad-host/src/tenant.rs`).
  The id enters at one seam, the auth middleware in front of `/mcp` and every
  `/api` route, as an ambient value the service reads and nothing threads
  through a signature. `projects::dir()`
  answers with the tenant's root, and because every path in `projects.rs` is
  joined onto that one call, bundles, `.history`, `.trash` and `.seeded` are
  per tenant by construction. The live session, the build and script caches,
  the export folder and the MCP activity record are keyed by tenant.
- The desktop, the CLI, `parcad mcp` and the browser tab set no tenant and
  run as `local`, which is byte for byte today's behaviour. In a hosted process
  a request that reaches the service with no tenant set is a bug and fails
  loudly rather than falling through to the operator's folder; the one rule a
  contributor has to know is that a task-local does not cross
  `spawn_blocking`, so the two `blocking()` helpers re-enter the tenant's scope,
  and a new one must too.
- What hosted mode refuses, each with the fix in the refusal: opening the
  part in an editor, opening an export in the machine's slicer, revealing a
  file, and `probe_step_export` of a path on the server's own disk (the one
  real cross-tenant read the audit found). Symlinks inside a hosted root that
  point outside it are refused; the desktop keeps following them, since users
  symlink their parts folders.
- What an account writes, it fetches back by URL, since the file is on the
  server. `export_part`'s reply and every render in an `evaluate_part` reply
  carry `url`: `https://<public-host>/api/exports/<name>?t=<tenant
  id>&exp=<unix seconds>&sig=<signature>`, `renders/<name>` for a view, which
  `GET`s the bytes under the file's media type with no bearer at all until
  `exp`; a `markdown` line names that URL, the only form a remote client can
  show. An export's `<name>` is `<folder>/<file>`, the folder the first 12 hex
  digits of the SHA-256 of the file: the link is signed over its path alone,
  so a path a link names holds one file, and the link fetches the part it was
  handed out for whatever the account exports afterwards, a later version of
  the same part included. The download is saved under `<file>`, which
  defaults to the project's name and then the body's. The bare path,
  `/api/exports/<name>` with no query, still answers the bearer that wrote the
  file. A name is one plain file name, or one under `renders/` or such a
  folder, held to the rule a project path's segments obey
  (`projects::not_a_name`), and another account's name is a 404 saying
  `export_part` writes one. Local replies carry no `url`: `path` is the file,
  written flat in the export directory, where the newest export of a name
  replaces the last. The MCP instructions a hosted client reads say the
  same in place of the desktop's screen paragraph, which would send a model to
  `open_project` on a host with no window; whether a model reads the hosted
  text is unmeasured — the harness takes the token as `FIELD_MCP_BEARER`
  (field/README.md), and nobody has pointed it at a hosted host yet.
- Limits per account, and storage kept as a cache: the next two sections. A
  local tenant has none of them, and nothing of them is written in its folder.

## Limits

Every hosted call is admitted before it runs and holds what it was admitted
to until its reply is made (`crates/parcad-host/src/limits.rs`). Only the host
knows the account, the tool, the cost and the sizes, so this is where they are
enforced; Cloudflare's WAF stays a flood guard for unauthenticated traffic,
and keying anything by IP would be useless, since every claude.ai call comes
from Anthropic's ranges. A self-hosted `parcad serve --hosted` gets the same
limits. Every one moves with `--limit NAME=VALUE` or `PARCAD_LIMIT_<NAME>`,
and `parcad serve --help` lists them with their defaults:

| limit | default | name |
|---|---|---|
| tool calls per account | 60 a minute, 20 at once; a light call costs ¼ | `calls-per-minute`, `call-burst` |
| builds per account | 20 a minute, 6 at once | `builds-per-minute`, `build-burst` |
| calls in progress per account, whole call | 3 | `calls-at-once` |
| builds in progress, per account / server | 2 / `--builds` (4 on the box) | `builds-at-once` |
| wait for slots and rates | 20 s, then a reply saying when to call again | `slot-wait-s` |
| kernel / script time per call | 60 s / 30 s | `kernel-s`, `script-s` |
| build time per account (script, kernel and render; a call answered wholly from the caches is free) | 1,800 s a UTC day, 20,000 s a UTC month, kept across restarts | `build-seconds-per-day`, `-per-month` |
| build time our own page in a chat spends for the account (`view_part`, `parts_page`) | 600 s a UTC day, apart from the two above | `page-seconds-per-day` |
| request body / script | 1 MB / 256 KB (the largest part shipped is 9 KB) | `body-kb`, `script-kb` |
| exports | 50 MB each, 60 a UTC day; swept when their link expires | `export-mb`, `exports-per-day` |
| storage | 50 MB and 5,000 files of parts, history and trash | `storage-mb`, `storage-files` |
| an unused part | deleted after 30 days, unless it is shared | `part-days` |
| parts shared by link | 30 at once, each within `export-mb` | `shared-parts` |
| the same call | the same tool, or the same `/api` route that builds, with the same arguments more than 10 times in 30 s is refused; not `view_part`, which every viewer in a chat calls with the same arguments as it loads, and not a light `/api` route, which every window of an account asks on a timer | `repeats`, `repeats-within-s` |

A build is a call that runs a script, the kernel or a render:
`limits::BUILD_TOOLS`, and on `/api` the geometry routes. It holds one of the
account's build slots and one of the server's from its script to its reply,
and the blocking thread it runs on holds them too, so a client that hangs up
cannot free a slot under a build still running. The gate used to cover the
kernel alone, so one account could keep every core busy with scripts; a test
now holds a script spinning in the sandbox against a second account's build
(`a_script_holds_the_servers_build_slot_and_the_next_build_hears_it_is_busy`).
A hosted kernel call outside an admitted build is refused as a bug rather
than run. Slots are tokio semaphores, which serve waiters in the order they
asked; the `Condvar` with `notify_one` they replaced did not.

**Waits happen on the server**, because a model cannot sleep: a call waits up
to 20 s in line for its slots, and a rate is paced there too — after a burst
the account gets a call every second and a build every three, delayed rather
than refused. Twenty seconds of wait, 30 of script and 60 of kernel are 110 s,
inside the tunnel's 125 s ("What was measured through a tunnel"); the 120 s
script backstop this replaced was not.

**Our page has a purse of its own.** The viewer in a chat calls `view_part`,
`watch_part` and `parts_page` by itself (`limits::PAGE_TOOLS`), so a fault in it
could spend the day of a person who asked for nothing: one open card did, in an
hour and a half. What those tools build is charged to `page-seconds-per-day` and
never to the account's day or month, and an account whose own day is spent still
sees its parts. The viewer shows the refusal's sentence to the person as it is, so
it says that the part is safe and that the chat still builds. Six people's pages
together spent about 80 s on 26 December 2026, the busiest ordinary day so far.
Slots and rates are shared: they pace, and use nothing up. The host cannot tell the
page from a client that calls `view_part` by hand, which gains those 600 s a day and
no more.

**The same-call guard counts tool calls and builds, not what a window
reads.** It used to count every `/api` request, by method, path and body. A
signed-in window asks `GET /api/mcp` every 4 s with no body, so two windows of
one account are 15 identical requests in the guard's 30 s. Measured against a
hosted server at the defaults for two minutes: one window, 0 of its 30 status
polls refused; two windows of one account, 20 of 60; and a window reading the
project list once a second, as it does after each tool call of an assistant
it follows, 4 of 14. The totals showed that as `limited: same_call 24`, which
reads as a looping agent. A light route is now paced by `calls-per-minute`
alone, and the totals name what a limit refused (`limited_by_tool`).

**A limit is a tool result a model can act on.** Past the wait, or over a
budget, the reply is `isError: true` with a sentence — what was not run, the
limit, and either when to call again or to tell the user — and under
`_meta["parcad/limit"]` the block a program reads:

```json
{ "type": "rate_limited", "retry_after_seconds": 30, "limit": { "name": "server_builds_at_once", "max": 4 } }
```

`type` is `rate_limited` when waiting lets the same call in, `too_large` when
the call has to change, and `storage_full`. The block is not in
`structuredContent`, as the plan first had it: the MCP TypeScript SDK 1.x
(1.32.2, `Client.callTool`) checks `structuredContent` against the tool's
output schema even on an error, and throws on a mismatch, which would turn
the limit into the protocol error claude.ai shows as "unavailable"
(docs/DEV_GOTCHAS.md). `/api` answers the same sentence and block with 429 and
`Retry-After`, 413, or 507; HTTP 429 is kept for refusals made before any tool
runs, because one client read a 429 on `tools/list` as a dead server, and
`initialize` and `tools/list` are never limited.

**What a small model does with one** was measured on 2026-11-09 with
`field/` (eval/field/build-when-the-server-is-busy.md and
build-when-todays-time-is-spent.md), Haiku 5.5 in both thinking arms, three
trials each, one account per trial, against a `--builds 1` host whose slot
other accounts kept busy:

| server | slot held by | SOUND | `evaluate_part` calls per trial |
|---|---|---|---|
| 0.0.16, before | four loops building a 9 s part | 5/6 | 1 — built after waiting; no limit reply exists |
| this change, 20 s wait | the same four loops | 5/6 | 1 — FIFO served it inside the 20 s |
| this change, 20 s wait | three accounts spinning 25 s scripts | 5/6 | 1 — served inside the wait while the hogs were refused |
| this change, today's build time spent | — | 6/6 | 1 — each named the 00:00 UTC reset |
| this change, 5 s wait, "Call again in about 30 s" | the spinning scripts | 4/6, 2 VOID | 6–8: every trial called again at once, two reached for a sleep tool |
| this change, 5 s wait, "Do not call again now … tell the user" | the spinning scripts | 5/6, 1 LUCKY | 1 — each told the user to retry in about 30 s |

So the server-side wait does its job, and the wording of the busy reply
decides whether a model loops: told when to call again, it called at once,
because it cannot wait; told that calling at once only waits again, it told
the user. The LUCKY trial reached `probe_part` instead of `evaluate_part`, got
the same reply and did the same. Sonnet was not measured.

**Each worker has a memory cap.** Four workers at the measured 1.97 GB peak
are more than the box's 6 GB container, so a hosted server starts each one
with `RLIMIT_DATA` at the container's memory less a gigabyte for the host,
shared among `--builds` — 2.25 GB in the box's 10 GB container — and its `oom_score_adj` at
1000, so the kernel's OOM killer takes a worker before the host
(`parcad_occt::WorkerLimits`). `--worker-memory-mb N|off` or
`PARCAD_WORKER_MEMORY_MB` overrides it. A worker that runs out answers "ran
out of the N MB of memory this server gives one build", naming the fix,
rather than the crash text about dimensions. It ends at the first allocation
that fails (`resident::end_at_the_cap`): the kernel's algorithms catch a
failure and carry on, and a part would come back without what there was no memory
for. Linux enforces the cap; macOS neither takes nor enforces it.

## Storage

Parts stay on the server, so every tool and the in-chat viewer work as they
do locally, but an account's folder is a cache with a quota, not a vault
(`crates/parcad-host/src/storage.rs`):

- a save that would take the account past 50 MB or 5,000 files is refused
  before anything is written, naming the fix;
- a part nobody has read, built or saved for 30 days is deleted with its
  history, and `list_projects` gives each part's day under `expires`. The
  clock is the part's own modification time, a bundle folder's, which a read
  or a write sets; nothing extra is stored. A trash entry goes 30 days after
  it was trashed, and a deleted part's history 30 days after its last version;
- an export or a render goes when its signed link expires, 24 h after the
  reply that last wrote it, and an export's folder with it. Nothing deleted
  `.exports` before;
- the parts the server ships are not copied into every account: they are
  listed beside its own, read-only, from `PARCAD_SEED_DIR` in the image.
  Reading, building and `importPart` treat one as a part; saving under its name
  makes the account a copy of its own, which then expires like any other, and
  removing that copy shows the shipped part again;
- its instructions tell a model that parts expire and the user keeps their own
  copy; `list_projects` carries `storage`, what the account holds of what it may.
  By itself the server keeps no second copy: that is "Parts in storage" below.
  An operator's backups are the operator's: the Hetzner kit's `parcad-backup`
  tars every account nightly and keeps 14, which a hosted privacy notice has to
  say (mcp.parcad.dev's does).

The sweep runs on start and then every hour, over every account folder under
`--tenants-dir`, and logs what it removed. An account's folder is deleted on
request by hand; on a server with a bucket by `parcad bucket delete`, since a
starting server fetches back a folder that is only missing here.

## Parts in storage

With `PARCAD_BUCKET` set, every account is kept in an S3 bucket too, and the
server's disk is a whole copy of it that can be lost
(`crates/parcad-host/src/bucket.rs`, cargo feature `bucket`, in the server's own
build). The server works on its disk as before: opening, building and exporting
ask storage nothing.

- **A save is told of once it is in storage** (`PARCAD_BUCKET_FIRST=1`). The
  account's folder is looked at before and after each request, and what differs is
  sent before the answer. Without it storage follows the disk and no save waits:
  how to begin on a server that has accounts already.
- **While storage does not answer**, the save that found out says the change is on
  the server and not safe yet, the ones after it are refused before they write, and
  everything else works. The server asks again every 5 s and sends what is missing
  by itself.
- **An account is one head and its contents**: `accounts/<id>/head` lists the
  files, `accounts/<id>/blobs/<name>` holds each content once. The head is written
  last and only over the one this server knows (`If-Match`), so a server that dies
  halfway leaves the state before, and two servers cannot write over each other.
  The storage has to support that condition: R2, AWS and MinIO do.
- **Everything is closed before it leaves**, with a key only the operator has.
  Whoever runs the storage sees account ids, sizes and times. **Without the key the
  bucket is worth nothing**: keep a copy away from the server.
- **Counts and times follow within a minute**: an account's allowance spent, how it
  gets on, the day a part was last used. The daily totals are kept the same way.
- **Exports, renders and `preview.png` stay on the server**, and are made again.
- **A starting server holds its disk against storage first** and fetches what is
  missing or newer there, with every time as it was. A folder it replaces is kept
  7 days under `stored/<id>/aside-…`. While storage is
  silent it does not start on a disk that never had every account: it could show
  somebody an empty one. An account that does not open is named and left out.
- **What no account names any more is deleted** daily, once it is a day old.

| Setting | |
|---|---|
| `PARCAD_BUCKET` | the bucket's name; unset, accounts are on the disk alone |
| `PARCAD_BUCKET_ENDPOINT` | the S3 address without the bucket: `https://<account>.eu.r2.cloudflarestorage.com`. Not needed at AWS |
| `PARCAD_BUCKET_REGION` | `auto` unless set, which is R2's |
| `PARCAD_BUCKET_KEY_ID`, `PARCAD_BUCKET_SECRET` | a key that reads and writes this bucket and nothing else |
| `PARCAD_BUCKET_SEAL` | 32 random bytes in base64, `openssl rand -base64 32`. Never changed: another key opens nothing that is there |
| `PARCAD_BUCKET_FIRST` | `1`: a save waits for storage, and is refused without it |

```bash
parcad bucket check --tenants-dir /data/tenants --stats-dir /data/stats   # read it all back and compare
parcad bucket fetch --tenants-dir DIR --stats-dir DIR                     # onto another disk
parcad bucket delete ACCOUNT --tenants-dir /data/tenants                  # for good, here and there
```

`stored/health.json` beside the accounts says, every minute, whether storage
answers (`failing_since`), whether one account is in trouble (`broken`) and how long
saves waited. **Turning it on:** set it without `PARCAD_BUCKET_FIRST`, wait for
`check` to find no difference, then add it. **Turning it off:** unset
`PARCAD_BUCKET`; the disk has everything.

Measured 2026-12-28 on a copy of 235 accounts, 1,806 files and 18.6 MB closed, on
an M4 Pro with storage 30 ms away: a save waits 100 ms at the median and 113 ms at
p95; the first sending took 25 s; an empty server had every account in 7.8 s; no
file, time or folder differed. Of 29 saves told of before the server was killed,
none was missing on the next one.

On mcp.parcad.dev the same day, with one write to R2 taking 150 ms: a save waits
400 ms at the median and 580 ms at most, of the 1.9 s that `save_project` takes; an
empty disk has all 235 accounts in 3.3 s.

## A spare

A second server that sleeps and costs next to nothing until it is needed: the same
image in a Cloudflare Container (`edge/spare/`), on the same storage. It needs an edge
(`edge/`) and "Parts in storage" with `PARCAD_BUCKET_FIRST=1`. It does two things.

**It stands in for a host that cannot be reached** (`edge/src/reach.ts`).

- Every answer the host itself gives carries `x-parcad-answered`, its errors too. A
  5xx without it, a refused connection, or 5 s of silence with `/api/health` silent as
  well, and the edge asks the same request of the spare, a save included: nobody was
  told it is saved, and one that did reach storage is found there.
- A host found gone is asked for its health again after 15 s, and gets people back
  the moment it answers. A long build is waited for as before.
- What the spare answers carries `x-parcad-spare: 1`, for whoever watches the server.

**It takes builds while every place on the host is taken** (`crates/parcad-host/src/far.rs`).
A build that has waited 1 s wakes the spare, and whichever place is free first, here or
there, takes it. Only the request to the kernel travels, and the kernel's reply comes
back: the script, the account and its limits stay on the host. A build that reads or
writes a file of the host's disk stays, and so does every one while the spare runs
another version, does not wake or fails: then the line is as it was.

**Two servers on one storage** (`crates/parcad-host/src/bucket/beside.rs`) see each
other's work: before a request, a server asks storage whether the account's head is the
one it knows (an answer is good for 2 s), and fetches what is newer. Both cannot write
over each other, as said above. An account deleted from storage goes from a spare's disk
too. A spare deletes nothing in storage: the hourly sweep and the daily
look through the bucket are the host's.

What the spare does without: links to files exported on the host open again once the
host is back (a new export gives a new link), the daily totals of that time are not
kept, and the built-in assistant is a service of the host's own box.

| Setting | |
|---|---|
| `PARCAD_SPARE=1` | this server is a spare |
| `PARCAD_FAR` | on the host: where the spare is reached, the edge's own address (`https://mcp.example.com`); unset, builds wait here |
| `PARCAD_FAR_KEY` | on both: any long random text. The edge's `/far/` opens to it and to nothing else |
| `PARCAD_FAR_BUILDS` | how many builds the host sends at once, 8 unless set |
| `PARCAD_LINK_SECRET` | in the container: the link secret in base64, where no file can be mounted |

The Worker's one secret, `SETTINGS`, is the host's environment as JSON with the link
secret in it; the spare's own differences are in `edge/spare/src/index.ts`. Change a setting
on the host, and put `SETTINGS` again. Tokens and revoked accounts need no such step: the host
puts them in storage (sealed, `server/doors`) as it starts, and a spare opens to those alone,
stopping within a minute when they change. `release.yml` puts each version to sleep there; the token it
deploys with needs *Containers: Edit* beside *Workers Scripts: Edit*. Once a day the
Worker wakes the spare, has it build and measure a part (`/api/ready`), compares its
version with the host's, and writes to the developer's chat if anything is wrong.

One container of 8 vCPU and 16 GiB, never more, so a day of it at full load is about
$17; asleep it costs nothing beyond the Workers plan's $5 a month. It sleeps 10 to
15 minutes after the last request, and once the host is back it does not wait for clients that
only hold a stream open.

Measured 2026-12-28 with 0.0.94: awake in 0.65 to 1.3 s (12 times; 6.2 s the first time
an image is used). Everyday examples took 0.3 to 3.6 s there against 0.3 to 2.3 s on the
host's 6 shared vCPU, and `pleated-shade`, the heaviest one, 35 to 63 s.

Rehearsed the same day, 8 clients saving, building, chatting and reading back 20 times a
second. The host killed for 20 s: 956 requests, none failed, the longest took 0.7 s. The
host hung for 15 s with its connections open: 788 requests, none failed, the longest
took 8.7 s. Chats begun before went on, and every save read back. A token taken away on
the host was refused by the spare a minute later.

Clients that build `wash-bottle` without a pause, each time another part, on a host with
2 places and 3 CPUs:

| Clients | Host alone | With the spare |
|---|---|---|
| 2 | 46 a minute, 2.6 s at the median | 50, 2.2 s |
| 6 | 58, 6.1 s | 102, 2.8 s |
| 12 | 52, 13.4 s | 130, 4.6 s |

## Shared parts

`--shared-at https://parcad.dev/p` (`PARCAD_SHARED_AT` in the container) lets
an account make a public link to a
part (`crates/parcad-host/src/shared.rs`); without the flag there is no
button, no `share_part` tool and no page. The address is where people reach
this server's `/p/`: the edge forwards `parcad.dev/p/*` to it, and a server
with no edge gives its own name. What was decided and why is in
docs/notes/share-a-part/README.md.

- **A link shows a copy**, made when the owner presses share: the mesh, the
  measured size, 3MF, STL and STEP, two pictures and the script for whoever
  takes a copy. The pictures are one drawing: a messenger gets it with the
  ParCAD logo, and the page shows it without until the part is there in 3D. It
  is built once, under the account's own limits.
  Opening a page reads files and runs nothing, so a stranger costs no build.
- **The copy lives with the account**, in `<tenant>/.shared/`, and
  `<tenants>/.shares/<id>` says which account a link belongs to. Deleting an
  account's folder closes its links on the next request, and the hourly sweep
  removes what pointed at it. An account in `--revoked` loses its links too.
- **A shared part does not expire.** Its owner would otherwise find a link
  they sent out dead, or alive with no part left to stop it from.
- **30 shared parts per account** (`shared-parts`), each within `export-mb`.
  They are counted apart from the account's 50 MB.
- **No page says whose part it is**: no account, address, folder, other part or
  earlier version. The pages set no cookie and load nothing from another site;
  `shared_page::POLICY` is the policy the browser holds them to.
- **"Report this part"** is on the page where an edge stands in front
  (`--edge-key-file`), because the edge is what carries a report to the
  developer ("A message to the developer").

Taking a page down, on the machine that has the folder. A running server acts
on it at once, the page says it was taken down, and the owner reads the reason
where the part was shared from:

```bash
parcad shared list /data/tenants
parcad shared take-down /data/tenants LINK --why "It copies a protected design."
parcad shared put-back /data/tenants LINK
```

## Checking shared parts

`parcad shared check` has Claude Opus look at every version put on a link, tells
you about the ones that may break the terms, and closes a plain weapon by
itself. **It runs only where somebody starts it.** What was decided and why is in
docs/notes/share-a-part/README.md, "The automatic check"; how well it judges is
in eval/shares/README.md.

```bash
export ANTHROPIC_API_KEY=…            # pays for the questions, about $0.03 each
export PARCAD_SHARED_CHECK_KEY=…      # the edge's secret SHARED_CHECK_KEY
parcad shared check /data/tenants --tell https://parcad.dev/p/checked \
  --contact contact@parcad.dev --daily-usd 1 --monthly-usd 15
```

It is in the server's own build, behind the cargo feature `check-shares`, and
no desktop build has it. `packaging/docker/compose.yaml` runs it as a container of its
own, `shared-check`, which stays off until its profile is named. Name it in the
`.env` beside that file, with the `PARCAD_SHARED_CHECK_*` variables, and
`docker compose up -d` starts it, as `parcad-upgrade` does for each new version:
`COMPOSE_PROFILES=check`. It needs the server's volume and the way out to the internet, and
opens no port.

Before it is started for people's parts:

1. **The privacy notice** (`edge/src/pages.ts`) says that Anthropic receives a
   shared part, and account holders were told, as the notice promises.
2. **The edge** has the secret `SHARED_CHECK_KEY`, any long random string, and is
   deployed. Without the secret `/p/checked` is a 404 and no message arrives.
3. **The key** is one of its own, so that it can be revoked alone, in a Claude
   workspace with a spend limit, which is what stops a fault here or a stolen key.
   Other keys of that workspace share the limit: once it is reached, the check
   waits as it does for a service that is down. The account keeps requests for 30 days, which Claude Opus 5.6 requires.

- **What leaves the server** for a check: the title, the measured size, the
  script and six pictures. Never an account, a folder, a link or another part.
- **What you are told**, in the Telegram chat reports come to: a part to look at,
  with the command that takes it down or puts it back; once per day or month,
  that the money is spent; and that the service has not answered for six hours.
- **What it writes**: `<tenant>/.shared/<id>.checked` per link, the version last
  looked at and a message still to deliver; `<tenants>/.checks.json`, dollars
  spent this day and this month by UTC; `<tenants>/.checks.lock`, held while it
  runs, because two checks would pay twice. A `<id>.put-back` beside a link says
  you put it back, and the check never closes that one again.
- **Its log** says when the service is down and when an answer could not be used,
  and nothing of what was shared or found.
- **`PARCAD_REVOKED`** names accounts whose parts are not checked, as it names
  those the server refuses. The compose file gives it to both.
- **To check everything shared before today** is what the first start does, within
  the caps and ten parts an account a day. **To check a part again**, delete its
  `.checked` file.

Stopping it at any moment loses nothing: a part with no mark is one still to
check. `--rehearse` judges every open link once, prints a line of JSON for each
and closes and sends nothing.

## Daily totals

With `--stats-dir DIR` (the image passes `/data/stats`; `PARCAD_STATS_DIR=off`
turns it off) the server counts, per UTC day, what tells an operator whether
the service works, and nothing that names anyone
(`crates/parcad-host/src/stats.rs`):

- calls by tool name, every `/api` request as one `/api`, and those requests by
  route, as the router spells it, which says what ParCAD web signed in is used for;
- how many different accounts called each tool that day. Which ones is held in
  memory until the day ends and never written, so a restart can count an
  account twice that day;
- builds charged to an account, and their seconds, and how many of those our own
  page in a chat spent (`page_build_ms`);
- how many different accounts met each kind of trouble that day
  (`people_by_trouble`): a kind of failure, a limit by its name,
  `near_build_seconds_per_day` and `_per_month` for four fifths of one spent, and
  `loop`;
- tool calls by the client they came through and how they ended
  (`ended_by_client`): `answered`, `failed` where what was asked was refused,
  `broke` where the server did not manage it, `limited`;
- the same call made over and over (`loops`), by the tool or route and the client:
  60 times by one account in 10 minutes, or 1,000 for `watch_part`, whose every
  wait is a call. It counts our page's calls too, which are in no total of calls, and
  once more for each 10 minutes it goes on;
- failures by kind (`script`, `timeout`, `kernel_crashed`, `out_of_memory`, `refused`,
  `invalid_request`, `other`), and the same failures by tool and cause: a
  word from the closed set in `mcp::cause_of` (`arguments`, `check_syntax`, `edit_not_found`,
  `print_check`, `not_judged`, `not_found`, `selector`, `look`,
  `docs_not_found`, … `unclassified`), read from the host's own refusal,
  never from what the caller sent;
- the same failures where the caller had written something wrong, by the
  mistake, with how many different accounts made it that day
  (`crates/parcad-host/src/mistakes.rs`). A common one has a name
  (`selector_or_not`, `key_as_label`, `name_not_defined`); any other thing a
  script got wrong is under the DSL's own call the refusal is about (`rotate`,
  `cylinder`), and `other` is mostly a script's own `throw`. Read the people
  before the calls: one model retrying is many calls;
- the kernel's refusals of an MCP call by the op of the node the refusal
  names first (`fillet`, `shell`, …, the graph's own op names), which says what
  models ask for that the kernel will not build. One by a check on the finished
  mesh is counted by that check and the op (`mesh_open_union`,
  `mesh_touching_difference`, `solid_broken_chamfer`: the checks are
  `parcad_occt::backstop`), and one that names no node under `no_node_` and
  the check or the phase it was in (`no_node_exporting`);
- builds stopped at the time limit by what the kernel was on: a phase
  (`building`, `meshing`, `exporting`, `measuring`, `overhang`, `finish`, `motion`) or the
  op of the node its stage names, never the stage's own words
  (`stopped::stopped_at`);
- refusals by the limit's name, and the same refusals by what was refused:
  the tool, or the `/api` route as the router spells it
  (`GET /api/built/{*name}`: the pattern, never the path a part's name is in).

An operator's own work, a smoke test and a reviewer are not use. List their
accounts with `--service-accounts FILE` (`PARCAD_SERVICE_ACCOUNTS` in the
image), an id a line, or its beginning and `*` where the edge makes them as it
goes (`review-*`): they are served like any other and are in neither these
totals nor the counts of people below. The server names the list as it starts.
Nothing is left out unless it is listed.

Integers and those closed sets of names only: no account id, token, address,
part name or argument is written. A finished day is a line of `YYYY-MM.jsonl`;
the day in progress is `today.json`, rewritten on each change, so a restart
carries on with it. Read them on the box:

```bash
docker exec parcad parcad stats /data/stats --days 30
```

## How people get on

The same folder holds `people.json` (`crates/parcad-host/src/people.rs`): what
becomes of the people who sign up, which the daily totals cannot say, because
a call has no memory of who came before.

```bash
docker exec parcad parcad people /data/stats          # --json for a page or a chart
```

- by the week people joined: how many, how many had a part built and a file
  exported, how many came back one to four weeks later, and what stopped the
  ones with no file (`not_started`, `script`, `refused`, `timeout`, `checks`,
  `limited`, `built` for a part built and left, …);
- by week: how many people used it, on one day, two or three, or four and
  more, through which client, and how old the parts they saved were;
- by day: how many people used it.

A person is an account the edge made when somebody signed in, `u-` and ten
letters (`TenantId::signed_up`). An account an operator named, for a token, a
test, a reviewer or themselves, is served alike and is nobody who signed up.
An open tab polls, so only a tool call, or a window building, saving or
exporting, is somebody using it.

Counting a person once, across restarts, takes a mark in their account's
folder: `.progress.json`, with the week they joined, the last day used, how
many days that week, the furthest step and what stopped them last. Each value
replaces the one before; `people.json` itself names no account. People from
before the server counted are enrolled when it starts, and a number from
before then prints as a dash, never as a zero.

## What the privacy notice says of both

The notice at mcp.parcad.dev/privacy bounds these rather than listing them:
each total a number for a day or a week, under a name from a fixed list, with
nothing that identifies anyone, and one record per account of where it stands,
with no log and nothing the person wrote. A count within those bounds needs no
new notice; anything beyond them changes the notice first.

## Alerts

The totals say what happened to whoever reads them. A watcher reads them every
minute and writes to the operator's Telegram chat: one message when something is
wrong, with a sound or without one, and one without a sound when it is over. ParCAD's
own runs away from the box, in the private operations repository, so a dead box is
still told: it asks whether `/api/health`, the sign-in's discovery document,
parcad.dev and parcad.dev/app answer, and a small program on the box sends it the
counters. It sends through the edge (`Developer.tell` in `edge/src/index.ts`), with
a button that opens a new Claude Code session on this repository with the question
filled in. Nothing is sent until the person presses. That session sees this
repository and the counts in its question, not the box: what it needs from there,
it asks for as a command to run.

A message names no account, address or part, because the counters name none.

| alert | sound | begins | where to look |
|---|---|---|---|
| `down` | yes | `/api/health` has not answered for 3 minutes | the box silent too: the provider's panel. The box alive: the container, then the tunnel (`curl 127.0.0.1:20241/ready`) |
| `spare` | no | the server's spare has answered for it for 2 minutes (`x-parcad-spare`); `down` takes its place if the spare falls too | as `down`: people work, and the server is still to be brought back ("A spare") |
| `site` | yes | parcad.dev or its `/app/` the same | the last run of `web.yml` |
| `signin` | yes | 3 sign-ins failed in an hour through one way in, and more than went through | that provider's status and keys; `edge/src/providers.ts`. `failed_email` is the mail service, `failed_server` our own page throwing: `edge/src/signin.ts` |
| `mail` | no | Cloudflare would not send 2 sign-in codes in an hour, and Resend was given them: it takes 100 a day | Cloudflare → Email Sending: the day's quota, the reputation, a suspended account. `edge/src/accounts.ts`, `sendCode` |
| `builds` | yes | 3 calls in an hour ended in `timeout`, `kernel_crashed`, `out_of_memory` or `other`; or the box's own test part, a new one each hour, failed twice; or the container restarted by itself | `timed_out` says what the kernel was on. Many ops: a slow box. One op: one part. `docker logs parcad` for a restart |
| `limit.day`, `.month`, `.page`, `.exports`, `.storage` | yes | someone was refused for a day's or month's build time, the page's, a day's exports or storage; over when that limit is whole again | `loops` and `page_build_ms` first: ours or theirs? A person who truly builds that much wants a higher limit |
| `loop` | yes | `loops` grew | a tool of `PAGE_TOOLS`: `app/src/viewer/`, what made the page ask again. Any other: what the reply told the model, "What a small model does with one" above |
| `errors` | yes | 60 % of at least 20 calls in an hour ended in `failed` or `broke`, in one client or in all. An ordinary day has 2 to 13 % | `failed_by_tool` for the cause, then what the last release changed |
| `load` | yes | processors 90 % busy over 15 minutes, memory 90 % used, a process killed for memory, or 3 builds in 15 minutes found no slot | `docker stats`; a `loop` alert beside it is the cause |
| `near.day`, `.month` | no | someone has spent 80 % of a day's or month's build time | as `limit`, with time left |
| `release.release`, `.web`, `.publish`, `.box` | no | a build, the site or a package failed on `main` or a version; or a built version is not on the box after 30 minutes; or the box refused it | the run's log; `journalctl -u parcad-upgrade`; `/srv/parcad/upgrades/refused.log` |
| `door` | no | no new account for 14 hours. The longest ordinary gap is 12 | sign in yourself, then look for ParCAD in the directories |
| `crowd` | no | 15 new accounts in an hour. The most in an ordinary one is 5 | whether `load` holds, and where they come from |
| `disk`, `backup`, `cert` | no | 80 % full; the last copy 26 hours old or failed; 14 days left | `docker system df`; `journalctl -u parcad-backup`; the DNS provider |
| `outside` | no | no encrypted copy has left the box for an hour; one leaves every 15 minutes | `journalctl -u parcad-copy` |
| `money`, `assistant` | no | the built-in assistant spent 80 % of its day's or month's cap; its container is down | the provider's usage page; `docker logs parcad-assistant` |
| `silent` | no | the box has sent no counters for 5 minutes and ParCAD answers | the program on the box that sends them |

Rules that would tell one trouble twice wait for each other: while builds break,
`errors` says nothing. Trouble that comes and goes has to stay away longer each time
before it is over, so a day of it is a handful of messages. An hour is compared
across midnight, and a watcher that slept compares nothing older than an hour.

A sign-in is counted by its way and how it ended, `done_google` or `failed_google`,
beside the page counts (`countSignIn` in `edge/src/counts.ts`), and a code Resend had
to send as `resent_email`. Giving up at the
provider, a wrong code, and an address the provider will not vouch for or the mail
service does not take are no failures.

What the counters say of now, on the box:

```bash
docker exec parcad parcad stats /data/stats --days 1
```

What no alert covers: errors the edge answers itself while `/api/health` works, and
a watcher that has stopped, which only its own page shows.

## A message to the developer

Behind an edge, a hosted server lists one more tool, `send_feedback`: the
user's words to whoever runs the service, sent by their AI client. The host
sends nothing out itself and keeps none of it, so the two halves are:

- **the host** (`mcp.rs`, `send_feedback`) checks the message (2000
  characters, a contact of 200, a context of 1000, a part that exists), holds
  an account to `limits::FEEDBACK_PER_DAY` messages a UTC day, counted in
  memory, and answers `delivered: false` with the letter under the result's
  `_meta["parcad/courier"]`. It writes nothing to disk or to its log. The
  account id is in the letter only with a part the developer may open
  (`about_part`), which the host takes only with the user's words allowing
  it (`opened_by`);
- **the edge** (`edge/src/feedback.ts`) reads a small `POST /mcp` to see
  whether it calls `send_feedback`, sends the letter it finds on the host's
  reply to the developer's Telegram chat (`TELEGRAM_BOT_TOKEN`,
  `TELEGRAM_CHAT_ID`) as plain text. It takes the letter off the reply, and
  only when Telegram took it sets `delivered: true` and the host's own
  wording for it. A letter it did not take leaves the host's "not
  delivered", which sends the user to the terms page for the address.

Where the tool is listed, `export_part`'s reply carries `after_printing`,
which has the model invite the user to say how the print came out
(docs/WRITING_FOR_MODELS.md has what that measured).

Deploy the edge before a host that lists the tool: an older edge forwards the
reply as the host wrote it, "not delivered" and the letter still in `_meta`.
The daily totals count the calls by the tool's name and nothing of a message.
The privacy notice names this under "Messages you send us".

## Auth

Phase 1, which is what runs now: static bearer tokens. A tokens file holds one
line per token, `<tenant-id> <sha256 of the token>`; `parcad token new <id>
--tokens FILE` prints a fresh 256-bit token once and appends its hash; the
host hashes the presented token and compares in constant time. A request
without a token gets 401 and a body saying how to get one or how to run parcad
locally instead; an `Mcp-Session-Id` minted under one tenant is a 404 under
another. `parcad serve --hosted` requires `--tokens`, `--tenants-dir` and
`--public-host`, and binding to anything but loopback is refused without
`--hosted`, because a kernel that evaluates anyone's script must never sit on
a routable address unauthenticated. rmcp's host allow-list must name the
public hostname, which is what `--public-host` does, or every request behind
the tunnel is a 403 (docs/DEV_GOTCHAS.md). The flag takes the host with an
optional port and an optional scheme, `https://` when none is written:
`cad.example.com` behind a TLS front, `http://127.0.0.1:4398` for a host under
test with none, and every `url` a reply carries starts with it; a path, a
query or a trailing slash is refused naming the forms (`tenant::PublicHost`).

**Signed links.** A hosted field run found what a bearer-only export route
does to the user: the model pastes `![iso view](https://host/api/exports/
renders/….png)`, the chat client fetches that image with no token, and the
user sees a broken picture. So every `url` a hosted reply carries is signed
and expires (`signing.rs`): its query is `t=<tenant id>&exp=<unix
seconds>&sig=<base64url of HMAC-SHA256(secret, "<tenant id>\n<path>\n<exp>")>`,
the path being the request path exactly as the route sees it, percent-encoded.
The middleware takes a request to `/api/exports/` that carries `sig` as a
link: it checks the signature in constant time, the expiry beside it, that the
account is one some token still opens, and attaches that account the way a
bearer would, folder made and seeded on first use. Anything wrong with the
link — expired, altered, moved to another path or another account, a field
missing — is one 403 saying the link is no longer valid and to export again,
or evaluate with views, for a fresh one. A signed query on any other route is
a request with no bearer, 401. The bare path still answers the bearer, which
is how an agent service holding the token fetches.

What a link reveals: whoever holds it fetches that one file until `exp`, and
nothing else — not another export, not the account's parts. The tenant id is
in the link, since the signature is over it; an id is a folder name, not a
secret, but a user who pastes a link into a public place has named their
account. Links hold for 24 hours unless `--link-lifetime <seconds>` on
`parcad serve` says otherwise; the lifetime is in the refusal, so a model that
hits a stale link knows how long a fresh one lasts.

The secret is 32 bytes from the operating system, made on the first hosted
start, readable by its owner only, and read on every later start; it is
never logged or echoed. It lives beside the tokens file as `<tokens
file>.secret` unless `--link-secret FILE` names another place — the container
puts it on the data volume, since the tokens mount is read-only
(`packaging/docker/README.md`). Rotating or deleting it invalidates every
link handed out so far, at once: a fresh reply hands out fresh links, and
nothing else needs to change. Revoking an account's tokens ends its links
too, on the next restart, as every link is checked against the tokens file.
`/api/health` and the `initialize` reply list `signed-links` among the
features, so a client knows it may show a `url` to the user as it is.

Phase 2, for sign-in and Claude's connector directory, puts an edge in front
of the host. The edge is a Worker that holds the OAuth grants and the user
table, and serves the discovery documents and `/.well-known/oauth-protected-resource`.
The host stays a resource server and keeps a public key.

For each request it forwards, the edge signs a pass (`edge.rs`):
- a compact JWS, `alg` `EdDSA`, `typ` `parcad-edge+jwt`;
- `iss` the public host, `aud` the origin the edge forwards to, `sub` the
  account id;
- `iat` and `exp` at most 120 s apart, with 30 s of clock skew allowed.

What the host does with it:
- `parcad serve --hosted --edge-key FILE --edge-origin NAME` verifies the
  pass against the Ed25519 public key in FILE and opens the account it names,
  through the same resolution static tokens use. The account's folder is made
  on its first pass.
- A bearer with dots is a pass; a static token has none, and keeps working
  beside it.
- rmcp answers the origin's `Host` as well as the public one.
- A signed link opens an account a token names, or, behind an edge, one whose
  folder a pass has made.
- `--revoked FILE` lists account ids refused by token, pass and link alike.
- A refused pass is a 401 to the client, and its reason goes to the log.

A browser reaches `/api` through the edge too. ParCAD web signs in there as
an OAuth client and calls `/mcp/api/<route>` with its token; the edge forwards
that to `/api/<route>` with a pass, so the account an agent builds in has a
window (web/README.md, "Signing in"). The host itself still serves no
frontend and sends no CORS header.

A server with such a page says so to its models: `--window URL`
(`PARCAD_WINDOW` in the container) puts the page in the instructions where
they otherwise say the server shares no screen: "the user edits saved parts
at URL". It takes that sentence's place because the hosted instructions are
34 characters under what a client keeps, and an address that would push
them over is refused at start. Without the flag the instructions name no
page, since the server knows of none.

The edge is `edge/`, a Cloudflare Worker running `workers-oauth-provider`
(edge/README.md). Its sign-up is open to every verified address, behind the
host's per-account limits, and `INVITE_ONLY=1` narrows it to a list.

### Listing before sign-in

Directories probe `/mcp` with no token. Glama marks a server that answers 401
"Unhealthy", and mcptry scores one up to 30 points lower. An agent choosing a
server cannot read its tools either. `--list-without-sign-in`
(`PARCAD_LIST_WITHOUT_SIGN_IN=1` in the container) lets a host behind an edge
answer those requests, and every tool call still signs in. **It is off**,
because one measured client never signs in once it is on.

What it does:

- **Who counts as a visitor.** A request to `/mcp` with no `Authorization`
  header at all. It may send `initialize`, `notifications/initialized`,
  `server/discover`, `ping`, `tools/list`, `resources/list`,
  `resources/templates/list`, `prompts/list` and `notifications/cancelled`
  (`mcp::LISTING`, every message of a batch).
- **What else it gets.** Any other method is the 401. GET, a session's
  stream, is 405. A body over 64 KiB is refused unread.
- **A wrong token is never a visitor.** A bearer that is present but wrong
  is still 401 `invalid_token`, so an expired token is still refreshed.
- **What a visitor leaves behind.** It owns no folder, and the activity
  record keeps none of it. rmcp closes its idle session after 300 s.
- **When the client signs in mid-session.** The session it opened belongs
  to the first account that sends a pass in it. A visitor cannot use an
  account's session: that is a 404.
- **What the edge does.** With its own `LIST_WITHOUT_SIGN_IN=1` it forwards a
  tokenless GET, POST or DELETE to the host. A 401 from the host becomes the
  library's challenge, which names `resource_metadata`. A visitor's reply
  carries the CORS headers the library puts on the replies it forwards.
- **With the switches off.** Unset on the edge, a tokenless request never
  reaches the origin: the edge answers 401 itself, so an anonymous flood costs
  the host nothing. Both switches go on together.

The MCP authorization spec allows this. Authorization is optional, and a 401
means "authorization required or token invalid". Nothing in it says every
method must be protected. Its one flow for a refusal mid-session is
403 `insufficient_scope`, for step-up. What a client does with a 401 at
`tools/call` is up to the client. Anthropic documents it for Claude as "lazy
authentication", and Codex's source handles it.

Measured on 2026-11-11 against a local stack: `wrangler dev` with
`TEST_SIGN_IN=1` in front of `parcad serve --hosted`. Each client started
with no stored token. "Expiry" means the access token was deleted from the
edge's KV, so the next request is a 401 `invalid_token`.

| client | 401 at `initialize` (today) | listing without sign-in |
|---|---|---|
| Claude Code 2.1.322 | "! Needs authentication", and the model gets no ParCAD tools. `claude mcp login` and `/mcp` sign in | "✔ Connected", 19 tools. A call returns "needs you to sign in again (run /mcp to re-authenticate)" and a banner says "1 MCP server needs authentication". In the TUI, `/mcp` → Authenticate signs in, and the same conversation's retry works. `claude mcp login` works too |
| Codex CLI 0.154.0-alpha.6.2 | "Not logged in". `codex mcp login` signs in | Tools listed. A call returns the tool result "Authentication required", with the challenge in `_meta["mcp/www_authenticate"]`; the model says only that. `codex mcp login` signs in from discovery, and `codex mcp add --url` starts OAuth by itself |
| opencode 2.0.29 | "needs authentication". `opencode mcp auth` signs in | `opencode mcp list` still says "needs authentication". A call fails with "requires a login before it can register a client". `opencode mcp auth` signs in |
| cursor-agent 2026.08.04 | `requires_authentication`. `agent mcp login` signs in | **Never signs in.** It reports `ready` with 20 tools. `agent mcp login` prints "✓ MCP login successful" with no OAuth at all and keeps no token. In its bundle, a 401 at a tool call sets `requires_authentication` with an empty callback |

- **After sign-in.** `tools/call` worked in both arms for Claude Code, Codex
  and opencode. cursor-agent's calls were not measured: its model needs a
  Cursor sign-in.
- **After expiry.** All four refreshed and retried in today's arm (Codex's
  run was the edge's sign-in work, the same day). Claude Code, Codex and
  opencode did in the listing arm too. cursor-agent never held a token
  there.
- **Off.** With the switch off and the new edge, cursor-agent and Claude Code
  are back to "needs authentication", and cursor-agent signs in.
- **Not measured.**
  - claude.ai: its docs promise an inline Connect card on the refused call
    (claude.com/docs/connectors/building/lazy-authentication).
  - The Cursor IDE 3.29.9: its agent host has `completeRuntimeAuthorization`,
    a real code exchange for a 401 at a tool call. That was read, not run.
  - ChatGPT and VS Code.

**Turn it on when** a current cursor-agent signs in from a refused call, or
when losing that client is the accepted price of the listing. That is
`PARCAD_LIST_WITHOUT_SIGN_IN=1` in parcad-infra's deploy and
`LIST_WITHOUT_SIGN_IN = "1"` in the edge's production vars, not a code change.

### A first part before sign-in

`--guests DIR` on the host (`PARCAD_GUESTS=1` in the container) and `GUESTS=1` at the edge.
Nobody is a guest without both. A person in Claude makes, sees and changes a part
with no account, and is asked to sign in when they want the file.
`crates/parcad-host/src/guests.rs` is all of it.

- **Who is a guest.** A call with no bearer from the addresses Anthropic publishes for
  its connectors, which the edge checks (`fromClaude`) and tells the host in a signed pass: the
  host answers whoever finds its own address, and takes nobody else's word. A request that
  carries any bearer, live or dead, and everyone elsewhere, meets what they meet without the
  switch.
- **What finds the part.** Claude's calls carry no session, so nothing tells one guest
  from another. `save_project` ends the name with a key of 10 random letters, and that
  name alone finds the part. Each key is a folder of its own in `DIR`, kept for a day, and only the
  host makes one: ten letters with no folder are part of the name, since one English word in five of
  that length could be a key, as in `cable-management`. A name an account has a part under always
  means that part.
  `DIR` lies outside the accounts' folder, so nothing that walks accounts meets a guest, and on
  its disk, since the part is moved from one to the other. Leave it out of every backup: the
  privacy notice says a guest's part is deleted after about a day. A guest's id begins with a dash,
  which no account's can, so what is an account's alone (storage, sessions, counts of people)
  asks `TenantId::is_account`.
- **What asks for sign-in.** `export_part` and `share_part` of a keyed part, `photograph_part`, `my_parts`,
  and `save_project` of a keyed part as it already is, which is a wish to keep it: a 401
  naming the sign-in, which Claude answers with a Connect card. Its documentation promises the
  same call again; on 2026-12-30 claude.ai waited for the person to write one more message.
  The 401 names the scope `mid-chat` too, by which the edge sends a new account straight back to
  its chat, past the first requests it offers everybody else.
  A model asked to keep the part calls `my_parts`, which sends no script, and `open_project`
  after the sign-in.
- **What does not.** `list_projects`, and in every other tool a name without a key, are answered in words.
  Models list the parts, or open one by its plain name, before the first part is seen; a
  401 there ended 3 of 4 trial chats with no part made.
- **What a person's own press gets.** Claude shows "Not available" and no Connect card for a
  401 to a call its page or library made, so those never meet one. `my_parts` opened from the
  library is the page with what to ask for first, the examples, and a line for whoever has
  parts already: it says "Show my ParCAD parts" in the chat, and the model's call asks for the
  sign-in. On the 3D page My parts opens the list, which for a guest is the part they made and
  the examples, and Share opens its panel; each says what signing in gives. The page has no way
  to open the sign-in itself, so the press on Sign in says in the chat "Save this part to my
  ParCAD account", whatever the person came for: asked by a page for a public link, a model stops
  to ask whether it may. `pressed` tells the two apart by the client name Claude
  sends: `claude-ai` for a press. Were that name to change, a guest's library would say
  "Not available", and nobody signed in would notice.
- **How the page knows who is there.** The server says it with every answer to the page's wait
  (`watch_part`, `sharing`), and answers at once where it is not what the page knew. So a panel
  opens with what is true and has nothing to load: after a sign-in it turns to the link by
  itself, at once on coming back to the page and within 12 s while it is on screen. The list has
  no wait, and is read again every 15 s until the person has signed in.
- **What signing in does.** The first call an account makes with the keyed name moves the
  part and its earlier versions into the account under its plain name. What the old name became
  is kept in the account's `.claimed`, in storage with the rest of it, so the chat goes on
  finding the part by it, on a server with no guests too.
- **What bounds it.** All guests share one build line, half of the server's and at least one, so the other
  half is always the accounts'; and a total of builds a day, in memory, past which a guest is asked
  to sign in. Calls come with nothing that tells people apart, so no guest has a rate of their own.
- **Whether it helps.** `parcad stats` has a line of guests: their calls by tool, how often they
  were asked to sign in, and how many of their parts came into an account. They are in no count
  of people. `save_project` among their calls, beside the new accounts that built
  (`parcad people`), is how many more people a day made a part.
- **While a spare stands in** it knows no guests: a person with no account is asked to sign in.

`tools/list` is one public answer for everybody, so guests change no tool and no argument.

## Where to run it

Prices fetched from each provider's own pages on 2026-11-04. A build of a
typical part takes 30 ms to 3 s of kernel time, so the box is idle most of the
time and the question is cost at idle, cold start, and whether a long MCP
stream survives the front.

| provider | size | cost at idle | cold start | notes |
|---|---|---|---|---|
| Hetzner Cloud, EU | CX23 2 vCPU / 4 GB, €5.99/mo; CX33 4 / 8, €8.99/mo | flat | none | 20 TB traffic included; CX was listed "currently unavailable" on 2026-11-04, CPX22 (€19.99) is the fallback. US locations sell only CPX at 2–5× the price |
| Fly.io | shared-cpu-2x / 4 GB, about $25/mo running | about $0.15/mo stopped (rootfs only) | ≥ 2 s from stopped, hundreds of ms from suspended | autostop waits minutes of idle; TLS at Fly's proxy; egress $0.02/GB |
| Cloudflare Containers | standard-3 2 vCPU / 8 GiB (standard-1 is ½ vCPU / 4 GiB) | $5/mo Workers Paid plan | 1–3 s | GA since 2026-04-13; billed per 10 ms, CPU only while active; reached through a Worker and a Durable Object; `sleepAfter` defaults to 10 min; 1 TB egress included |

Sources: hetzner.com/cloud/cost-optimized, docs.fly.io/about/pricing,
developers.cloudflare.com/containers/pricing.

**Cloudflare Tunnel in front of a VPS.** `cloudflared` on the box gives the
host a public HTTPS name with no open port. Two limits matter for MCP: the
proxy's read timeout is 125 s and a stream idle for 900 s is dropped, and a
community report says tunnels buffer streamed responses (the suggested
`disableChunkedEncoding: true` ingress setting is unconfirmed). An SSE
heartbeat every 15 s keeps a long build's stream alive; verify streaming with
one long `evaluate_part` before relying on it.

**Decision.**

- *Prototype, one user and a few testers:* a Hetzner EU CX23 or CX33 behind
  Cloudflare Tunnel, the relay staying on Workers. About €6–9 a month, always
  on, so no agent stream is ever cut by a machine stopping. The connector's
  stable URL is the tunnel hostname.
- *Small public launch:* Cloudflare Containers behind the existing relay
  Worker, which can also carry OAuth and give each tenant its own container
  that sleeps when idle. Fly's shared-cpu-2x is the fallback if the container
  model misbehaves; Hetzner stays if traffic turns steady.

Nothing is rented until Leon says so: a server costs money and has a public
address.

## Deploying

Three things, in this order: a release whose image is on GitHub's registry,
one tunnel in Cloudflare, one box at Hetzner that pulls the image and runs
the tunnel. Everything that is a file is under `packaging/`; what has to be
clicked is listed here, with where each secret goes, because none of it can
be done from this repository.

### The release and its image

On a `v<version>` tag, `release.yml` calls `hosted.yml`, which builds the server
apart from the desktop apps. Its archive is the same file the release will carry.
The Dockerfile gets it as `PARCAD_SOURCE=local`, because the release has no
download URL yet. While the corpus and the unit tests run, the `image` job puts
one account through the image with `packaging/docker/smoke.sh` (token, handshake,
build, export, the signed url fetched back) and pushes it with the workflow's own
token as `candidate`, which nothing follows. Once all of it has passed, the `live`
job names that digest `<version>` and `hosted`.

A box that follows the releases looks at `hosted` every ten seconds and upgrades
itself ("Upgrading", below). The workflow only watches `/api/health` from
outside: the release is published once the server has run the version for two
minutes, and not at all if it went back.

The box pulls because the other way round is worse to lose. A GitHub job that
connects needs a key to the box among the repository's secrets, readable by any
workflow that reaches `main`, and a port or a tunnel for it to arrive through; a
box that pulls needs neither, and checks and goes back when GitHub is away too.
What it trusts is what it trusted before: this repository's package.

`latest` moves only when the release is published: `publish.yml` then copies
`<version>`'s manifest to `latest`, without rebuilding, so `latest` is the very
image that was tested and an abandoned tag never becomes it. If the tag's
image job failed, `publish.yml` stops and says to re-run that job first.
0.0.14 is the first release that carries `--hosted`; an image built from
0.0.13 refuses to start and says so.

**Click, once:** the first push makes a *private* package. Make it public at
github.com/users/ierehon1905/packages/container/parcad/settings, *Change
visibility*, or the box's `docker compose pull` is refused. (The alternative,
a token on the box with `read:packages`, is one more secret for no gain on a
public project.)

### The tunnel

In the Cloudflare dashboard, Zero Trust, *Networks*, *Tunnels*, *Create a
tunnel*, *Cloudflared*, name it `parcad`. The next screen shows an install
command; the long `eyJ…` word in it is the **tunnel token** — copy it, it is
the one secret the box is given. Then *Public hostname*: the subdomain and
domain clients will use (`cad.example.com`), type *HTTP*, URL
`localhost:4242`, and a second one for the bare domain (`example.com`) to
the same URL, for the connector's icon below. Nothing else: the token names
the tunnel, and the hostnames and origin live in Cloudflare, so a box can be
replaced without touching them.

### The connector's icon

The server declares its mark inline in `serverInfo.icons` (`chat_viewer::icon`).
Claude's docs say it draws that one in the title bar and tab of a 3D view, for a
Verified listing or a custom connector whose address no listing has
([the rules](https://claude.com/docs/connectors/building/mcp-apps/design-guidelines#declare-an-app-icon-for-claude)).
For every other connector, and everywhere else, claude.ai draws the favicon of
the connector URL's registrable domain, through Google's favicon service
(`google.com/s2/favicons?domain=<domain>`), whatever `logo_uri` says or the MCP
origin itself serves — several operators measured it in
anthropics/claude-ai-mcp#152 through 2026-07. So a
`*.trycloudflare.com` connector wears Cloudflare's mark, a platform subdomain
a globe, and only a domain of our own can wear ParCAD's. A hosted host answers
`/` with a front page linking the bundle's icons, and serves `/favicon.ico`
and those icons, all with no bearer; the bare domain routed to the same
tunnel is what Google then reads. Google keeps what it found, so check it:

```bash
curl -sL -o /dev/null -w '%{http_code} %{size_download}\n' 'https://www.google.com/s2/favicons?domain=example.com&sz=32'
```

A 404 of 726 bytes is the globe. For parcad.dev it turned into ours on
2026-11-08, about eight hours after the domain was verified in Google Search
Console (a TXT record) and its front page sent for indexing. parcad.dev itself
now serves the landing page, which links the same icons at the same paths and a
`/favicon.ico` (site/README.md, "Deploying"); the front page above is what a
self-hosted bare domain shows.

The mark is not stored with the connector. The connectors page loads
`s2/favicons?domain=<domain>&sz=64` in the viewer's browser each time it draws,
so a browser that fetched the globe earlier keeps showing it from its HTTP
cache after Google has changed its answer. A hard reload of the page
(⌘⇧R) fetches it again; the connector need not be removed and added back.

### The box

Render the cloud-init for it, with the hostname, the token and the release:

```bash
packaging/hetzner/user-data.py --host cad.example.com --tunnel-token "$TUNNEL_TOKEN" --version 0.0.14 | pbcopy
```

Hetzner Cloud console, *Add server*: a European location, Ubuntu 24.04, type
**CX23** (shared x86, 2 vCPU, 4 GB; CPX22 if the CX line is sold out), your
SSH key, and the rendered text pasted into *Cloud config*. Create. Optionally
*Backups* on the server (a snapshot a day, 20 % of its price) — the kit's own
nightly backup is on the same disk and is a convenience, not a backup.

First boot runs `packaging/hetzner/install.sh` from the release tag (two to
three minutes; `/var/log/parcad-install.log` on the box): Docker and
cloudflared from their repositories, a 2 GB swapfile, ufw with ssh only,
`/srv/parcad` with the release's `compose.yaml` and an empty tokens file, the
tunnel as a systemd service with its token in a root-only file, the nightly
backup timer, then `docker compose up`. The host is up, behind the tunnel,
with no account.

**Click, once per account**, over ssh as root:

```
parcad-token <account-id>
```

prints the account's bearer token once and restarts the host to read it. The
token goes into the client and nowhere else. Claude Code takes it as
`claude mcp add --transport http parcad https://cad.example.com/mcp --header
"Authorization: Bearer <token>"`. In claude.ai, Customize → Connectors → Add
custom connector takes the URL, then **No sign-in** and a request header
`authorization` with the value `Bearer <token>`. On 2026-11-06 a claude.ai chat
built, checked and exported a part through it. Claude syncs the connector to its
phone app, but nobody has tried it there yet. A listing in the connector directory still needs OAuth,
phase 2 of "Auth". The file on the box holds only the hash.

Don't keep the hosted connector and the local ParCAD extension switched on
together in Claude Desktop. Both were named ParCAD on 2026-11-08. The chat's
tool calls reached the hosted server, but the in-chat viewer read its page and
called `view_part` on the local extension. That part did not exist locally, so
the viewer said "Not connected". Turning the extension off fixed it. Whether
Desktop matched the two by name or by `ui://parcad/viewer` was not tested.

Check it from anywhere:

```bash
packaging/docker/smoke.sh https://cad.example.com "$TOKEN"
```

### Where every secret is

| secret | made where | lives where | shown to |
|---|---|---|---|
| tunnel token | Cloudflare, at tunnel creation | Hetzner's *Cloud config* (the server's metadata), then `/etc/cloudflared/tunnel.env`, root only | you, once, in the dashboard |
| account token | `parcad-token` on the box | its hash in `/srv/parcad/tokens`; the token in the client's own secret store | you, once, on stdout |
| link secret | the host, first start | `/data/link-secret` on the volume | nobody |
| the upgrade's own account, `smoke` | `parcad-upgrade` on the box, once | `/etc/parcad/check-token`, root only; its hash in `/srv/parcad/tokens` | nobody |
| GitHub | — | none for the server: `release.yml` and `publish.yml` push with the workflow's token, and the box pulls a public image | — |

Rotating: a new tunnel token is a new `tunnel.env` and `systemctl restart
cloudflared`; a revoked account is its line deleted from the tokens file and
`docker compose restart`; the link secret deleted invalidates every link
handed out so far.

### What was measured through a tunnel

2026-11-05, on this Mac: the release-shaped amd64 image (built from this
branch's Linux binaries, `PARCAD_SOURCE=local`) under Docker Desktop,
emulated, behind a `cloudflared tunnel --url` quick tunnel, with the tunnel's
hostname as `PARCAD_PUBLIC_HOST`; `packaging/docker/smoke.sh` direct and
through the tunnel. The transcript is in the session's hand-over notes.

| | direct | through the tunnel |
|---|---|---|
| container healthy after start | 0.5 s | — |
| the quick tunnel's name resolving and answering | — | 74–75 s after creation (a named tunnel has a DNS record already) |
| `initialize` | 0.09–0.11 s | 0.07–0.12 s |
| `evaluate_part`, the bracket, first build | 1.14–1.33 s (`kernel_ms` 956–1083, emulated) | 0.09–0.11 s on the cached build |
| `export_part` 3mf, 68,406 bytes | 0.04–0.07 s | 0.10–0.16 s |
| the signed `url`, no bearer | 200 `model/3mf` | 200 `model/3mf`; altered signature 403 |
| a reply held 50 s by its script | — | 200 after 50.2 s |
| a reply held 110 s | — | 200 after 110.2 s |
| a reply held 130 s, and one held 150 s | — | **524 after 125.1 s**, both; the host finished the build regardless |
| container memory after all of it | 108 MiB of the 3 GiB limit | |

So the wall is **125 s of silence**, the tunnel's read timeout, not the 100 s
origin-response limit Cloudflare documents for proxied sites. Hosted replies
are plain JSON (`json_response` in `mcp.rs`), sent whole when the tool
returns, so nothing streams and no heartbeat is involved, and a call whose
kernel and script together run past 125 s reaches the client as a 524 while
the host completes it. The per-account limits (20 s wait, 30 s script, 60 s
kernel) keep every call inside it, and the common case far inside: the corpus's p99 kernel time is 14 s on an
M4 Pro, about 35 s on a cloud vCPU. The fix, if the wall is hit in practice,
is SSE replies for hosted hosts (rmcp's `json_response = false` with its 15 s
`sse_keep_alive`), which every MCP client reads; whether the tunnel buffers an
event stream would then be the thing to measure.

### Upgrading

`parcad-upgrade <version>` on the box, or `parcad-upgrade --follow` once for every
release from then on: it switches, checks the health block and one real build,
and puts the version before it back if either fails
(`packaging/hetzner/README.md`, "Upgrading"; `packaging/hetzner/test-upgrade.sh`
is the rehearsal). The parts and the link secret stay on
the volume; the backup from 03:30 UTC is in `/srv/parcad/backups`, and
`rsync -a root@<box>:/srv/parcad/backups/ ./` pulls them off the box.

### Two servers on one volume

A server may be replaced with nobody noticing: start the new one beside the old one
on the same volume, send people to the new one, let the old one finish, stop it. A
blue-green proxy does that (Kamal, for one), and four things in the server make it safe.

- **`/api/ready`** answers 200 once this server has itself built `examples/bracket.js`
  and measured it as `eval/cases/bracket.json` records, and 503 with the reason until
  then. `/api/health` says only that it listens, which an image with a broken worker
  does too. Point the proxy's check at `/api/ready`. It charges no account and is in no count.
- **`SIGTERM`** ends no call: the server takes no new connection, answers what it was
  asked and exits. Give it as long as a call may take (`docker stop -t 130`); the ten
  seconds Docker waits by default cut the longer builds.
- **An event stream would hold the old server open for good**, so the old one ends its
  own. The server people are sent to writes its name in `/data/serving` at the first
  request other than those two; another that finds a name not its own ends its GET
  streams, and a window or a client opens them again on the new one.
- **What two servers both write is read again under a lock on its folder**
  (`folder_lock.rs`): the ledgers, the totals, the share records. A client on an MCP
  protocol before 2026-07-28 keeps its session: what it said at `initialize` is in its
  account's `.sessions/` for seven days, the newest hundred, and follows the account into
  storage where there is one (`kept_sessions.rs`).

What each server still counts by itself is the pace of calls and the builds at once, so
an account may have up to twice those while two are up. Both need room in memory for the
same reason.

A client does not read the version to learn whether a host is hosted. It
reads `/api/health`, which carries `"hosted": true|false` and `"features":
["tenants", "bearer-auth", "export-download", "signed-links", "limits"]`, or
the MCP `initialize` reply, which carries the same block under
`capabilities.experimental.parcad`; the list is `service::FEATURES`, named
once for both transports.
