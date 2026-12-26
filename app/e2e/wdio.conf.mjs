import { fileURLToPath } from "node:url";

// `parcad` is the headless CLI binary; the Tauri package produces
// `parcad-app`, which is the process this suite must exercise.
// PARCAD_E2E_APP names another build of it.
const appBinaryPath = process.env.PARCAD_E2E_APP ?? fileURLToPath(new URL("../../target/debug/parcad-app", import.meta.url));

// A port of this suite's own, inherited by the spawned app. Without it the
// app under test races whatever parcad the developer already has open for
// 4242 — and silently loses: the second instance keeps its desktop window
// but the session spec's HTTP calls would land in the *other* process.
process.env.PARCAD_HTTP_PORT ??= "4457";

/**
 * Run the compiled Tauri application, not Vite's browser-only geometry fixture.
 * The embedded provider is the portable option and is the only supported way
 * to drive a WKWebView on macOS.
 */
export const config = {
  runner: "local",
  specs: ["./draws-the-part.e2e.mjs", "./bracket.e2e.mjs", "./part-menu.e2e.mjs", "./session.e2e.mjs", "./photo.e2e.mjs"],
  maxInstances: 1,
  capabilities: [{
    browserName: "tauri",
    "tauri:options": { application: appBinaryPath },
  }],
  services: [["@wdio/tauri-service", {
    appBinaryPath,
    driverProvider: "embedded",
    embeddedPort: 4445,
    startTimeout: 60_000,
    commandTimeout: 30_000,
  }]],
  framework: "mocha",
  mochaOpts: { ui: "bdd", timeout: 60_000 },
  reporters: ["spec"],
  logLevel: "warn",
  waitforTimeout: 30_000,
  connectionRetryTimeout: 90_000,
  connectionRetryCount: 1,
  // This app has one window. Mark that window as explicitly selected once so
  // the service does not attempt its optional IPC-based focus recovery before
  // every ordinary DOM/WebDriver command.
  before: async () => {
    await browser.switchToWindow(await browser.getWindowHandle());
  },
};
