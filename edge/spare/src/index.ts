/**
 * The spare of a hosted parcad: one container of the host's own image, asleep
 * until it is asked, on the storage the host keeps its accounts in. It stands
 * in for a host the edge cannot reach (../../src/reach.ts), and takes builds
 * the host has no place for (`/far/`, crates/parcad-host/src/far.rs).
 *
 * One object, so one container: an account's calls meet in one server, as they
 * do at home, and a day of it has a known price.
 */

import { DurableObject } from "cloudflare:workers";

export interface Env {
  SPARE: DurableObjectNamespace<Spare>;
  /** The host's environment, as JSON. A secret. */
  SETTINGS: string;
  /** Where the host is asked whether it is back, and which version it runs. */
  HOST: string;
  DEVELOPER?: { tell(text: string, how?: { quiet?: boolean }): Promise<boolean> };
}

const PORT = 4242;
const SIZE = { vcpu: 8, memoryMib: 16_384, diskMb: 10_000 };
/** What the spare does otherwise than the host whose settings it has. */
const OTHERWISE = { PARCAD_SPARE: "1", PARCAD_BUILDS: "8", PARCAD_STATS_DIR: "off" };
/** Awake this long after the last request. A person in a chat comes back within it. */
const AWAKE_FOR_MS = 10 * 60_000;
/** After the morning's check, which nobody comes back to. */
const CHECKED_FOR_MS = 30_000;
/** A client's open stream alone would keep it awake for hours after the host is back: how often that is looked at. */
const LOOKS_EVERY_MS = 5 * 60_000;
/** Starting takes about a second, and bringing every account from storage a few more. */
const READY_WITHIN_MS = 60_000;
const SIGTERM = 15;
/** As long as the server itself takes to stop (`LAST` in crates/parcad-host/src/bucket/keep.rs), and a little. */
const STOPS_WITHIN_MS = 25_000;

const settings = (env: Env) => JSON.parse(env.SETTINGS) as Record<string, string>;

/** The version the host runs, or null when it does not answer. */
async function atHome(env: Env): Promise<string | null> {
  try {
    const answer = await fetch(new URL("/api/health", env.HOST), { signal: AbortSignal.timeout(5_000) });
    return answer.ok ? ((await answer.json()) as { version?: string }).version ?? null : null;
  } catch {
    return null;
  }
}

export class Spare extends DurableObject<Env> {
  /** The server on its way to answering, or answering. */
  private up: Promise<void> | undefined;
  /** When work last came. Unknown in an object that restarted beside its running server, until somebody asks. */
  private asked: number | undefined;
  private briefly = false;
  /** The server on its way out, which nobody is to be sent to. */
  private leaving: Promise<void> | undefined;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    const { container } = ctx;
    // The time a server may stay awake is this object's own: after a restart it is none, and the server would stop within seconds.
    if (container?.running) void ctx.blockConcurrencyWhile(() => container.setInactivityTimeout(AWAKE_FOR_MS));
  }

  private get container(): Container {
    if (!this.ctx.container) throw new Error("this object has no container: spare/wrangler.toml names one");
    return this.ctx.container;
  }

  /** The image a release left, short enough for a label. */
  private get image(): { reference: string; label: string } {
    const reference = this.container.images.parcad;
    if (!reference) throw new Error("this object has no image: spare/wrangler.toml names one");
    return { reference, label: reference.slice(-48) };
  }

  private awake(): Promise<void> {
    if (!this.container.running) this.up = undefined;
    this.up ??= (this.leaving ?? Promise.resolve()).then(() => this.wake()).catch((failure) => {
      this.up = undefined;
      throw failure;
    });
    return this.up;
  }

  private async wake(): Promise<void> {
    const { container, image } = this;
    if (container.running && (await container.inspect())?.labels.image !== image.label) await this.leave();
    let died: string | undefined;
    if (!container.running) {
      container.start({
        image: image.reference,
        instance: SIZE,
        labels: { image: image.label },
        enableInternet: true,
        env: { ...settings(this.env), ...OTHERWISE },
      });
    }
    container.monitor().then(
      () => (died = "it stopped"),
      (failure: unknown) => (died = String(failure)),
    );
    await container.setInactivityTimeout(AWAKE_FOR_MS);
    this.asked = Date.now();
    await this.ctx.storage.setAlarm(Date.now() + LOOKS_EVERY_MS);
    const until = Date.now() + READY_WITHIN_MS;
    while (Date.now() < until && died === undefined) {
      try {
        // The host opens its port once every account is on its disk.
        const answer = await container.getTcpPort(PORT).fetch("http://spare/api/health");
        await answer.body?.cancel();
        if (answer.ok) return;
      } catch {
        // Not listening yet.
      }
      await scheduler.wait(50);
    }
    if (container.running) await container.destroy();
    throw new Error(`the spare did not start: ${died ?? `no answer in ${READY_WITHIN_MS / 1000} s`}`);
  }

  private stop(): Promise<void> {
    this.up = undefined;
    this.leaving ??= this.leave().finally(() => (this.leaving = undefined));
    return this.leaving;
  }

  private async leave(): Promise<void> {
    const stopped = this.container.monitor().catch(() => undefined);
    this.container.signal(SIGTERM);
    await Promise.race([stopped, scheduler.wait(STOPS_WITHIN_MS)]);
    if (this.container.running) await this.container.destroy();
  }

  override async fetch(request: Request): Promise<Response> {
    if (request.method !== "GET") this.asked = Date.now();
    await this.awake();
    if (this.briefly) {
      this.briefly = false;
      await this.container.setInactivityTimeout(AWAKE_FOR_MS);
    }
    // The host knows itself by the name in the request's address, which the edge gave it.
    const inside = new URL(request.url);
    inside.protocol = "http:";
    return this.container.getTcpPort(PORT).fetch(new Request(inside, request));
  }

  override async alarm(): Promise<void> {
    // Nobody holds a stream to an object that restarted: its server falls asleep by itself, unless looking keeps it up.
    if (!this.container.running || this.asked === undefined) return;
    if (Date.now() - this.asked > AWAKE_FOR_MS && (await atHome(this.env)) !== null) return this.stop();
    await this.ctx.storage.setAlarm(Date.now() + LOOKS_EVERY_MS);
  }

  /** Wake it as an accident would, and have it build and measure a part. Null, or what is wrong. */
  async check(): Promise<string | null> {
    const slept = !this.container.running;
    try {
      await this.awake();
      const server = this.container.getTcpPort(PORT);
      const ready = await server.fetch("http://spare/api/ready");
      const said = (await ready.text()).slice(0, 300);
      if (!ready.ok) return `${ready.status}: ${said}`;
      const { version } = (await (await server.fetch("http://spare/api/health")).json()) as { version: string };
      const home = await atHome(this.env);
      return home === null || home === version ? null : `На нём ${version}, а на основном ${home}.`;
    } catch (failure) {
      return String(failure).slice(0, 300);
    } finally {
      if (slept && this.container.running) {
        this.briefly = true;
        await this.container.setInactivityTimeout(CHECKED_FOR_MS);
      }
    }
  }
}

/** In the EU, where the accounts are. */
const spare = (env: Env) => env.SPARE.jurisdiction("eu").getByName("spare");

/** Whether a build is from the host: asked here, so that nobody else wakes the spare with one. */
async function fromTheHost(request: Request, env: Env): Promise<boolean> {
  const key = settings(env).PARCAD_FAR_KEY;
  if (!key) return false;
  const digest = (text: string) => crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  const [sent, ours] = await Promise.all([digest(request.headers.get("authorization") ?? ""), digest(`Bearer ${key}`)]);
  return crypto.subtle.timingSafeEqual(sent, ours);
}

export default {
  async fetch(request, env) {
    if (new URL(request.url).pathname.startsWith("/far/") && !(await fromTheHost(request, env))) return new Response(null, { status: 404 });
    return spare(env).fetch(request);
  },

  async scheduled(_, env) {
    const wrong = await spare(env).check();
    if (wrong !== null) await env.DEVELOPER?.tell(`Запасной сервер не готов подменить основной.\n\n${wrong}\n\nСейчас всё работает: основной сервер на месте.`);
  },
} satisfies ExportedHandler<Env>;
