/** What a Worker imports from its runtime and Bun has not, for tests that load a whole Worker. */
import { mock } from "bun:test";

mock.module("cloudflare:workers", () => ({
  WorkerEntrypoint: class {},
  DurableObject: class {
    constructor(
      readonly ctx: unknown,
      readonly env: unknown,
    ) {}
  },
}));
