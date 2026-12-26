import { defineConfig, type Plugin } from "vite";
import preact from "@preact/preset-vite";
import tailwindcss from "@tailwindcss/vite";
import { viteSingleFile } from "vite-plugin-singlefile";
import pkg from "./package.json" with { type: "json" };

// The in-chat viewer, as one self-contained HTML file: a chat client renders it
// in an iframe that may load nothing from anywhere, so every script and style
// is inlined. Built after the app into the same dist/, which is what the host
// already serves and embeds.
export default defineConfig({
  plugins: [preact(), tailwindcss(), viteSingleFile(), withoutPaymentWords(), readableByTheDirectory()],
  define: { __PARCAD_VERSION__: JSON.stringify(pkg.version) },
  // Names stay as written, lines stay short and an invisible character is an escape: Claude's directory refuses a page it cannot read.
  esbuild: { charset: "ascii", minifyIdentifiers: false, minifySyntax: true, minifyWhitespace: true, lineLimit: 160 },
  build: {
    target: "es2022",
    cssMinify: false,
    outDir: "dist",
    emptyOutDir: false,
    rollupOptions: { input: "viewer.html" },
  },
});

/** Claude's directory refuses a page over 2048 KB, and all of a server's pages together over 2 MB: this is the only one. */
const PAGE_LIMIT_BYTES = 1_950_000;

/**
 * Zod names every format it can check, cards and bank accounts among them, in
 * the messages it loads whether or not a page checks one. A page that takes no
 * payment has no use for the words, and Claude's directory reads them as a form.
 */
const PAYMENT_FORMATS = /^\s*(?:credit_card|iban): ".*",\n/gm;

/** Tailwind tells Safari from the rest by its pay button; a Safari that draws the part has the other half of the test. */
const SAFARI_BY_ITS_PAY_BUTTON = /\(not \(+-webkit-appearance:\s*-apple-pay-button\)+\s*or\s*/g;

function withoutPaymentWords(): Plugin {
  return {
    name: "parcad-without-payment-words",
    enforce: "post",
    transform(code, id) {
      if (!id.endsWith("/zod/v4/locales/en.js")) return;
      return { code: code.replace(PAYMENT_FORMATS, ""), map: null };
    },
    generateBundle(_options, bundle) {
      const page = bundle["viewer.html"];
      if (page?.type === "asset") page.source = String(page.source).replace(SAFARI_BY_ITS_PAY_BUTTON, "");
    },
  };
}

/** What Claude's directory refuses a page for, held at build time (docs/ARCHITECTURE.md, "The part inside a chat"). */
function readableByTheDirectory(): Plugin {
  return {
    name: "parcad-readable-viewer",
    enforce: "post",
    generateBundle(_options, bundle) {
      const page = bundle["viewer.html"];
      if (!page || page.type !== "asset") this.error("the viewer build produced no viewer.html");
      const source = String(page.source);
      const bytes = Buffer.byteLength(source);
      if (bytes > PAGE_LIMIT_BYTES) {
        this.error(
          `viewer.html is ${bytes} bytes, over ${PAGE_LIMIT_BYTES}: Claude's directory refuses a page near 2 MB. ` +
            "Drop an import the viewer does not need",
        );
      }
      const payment = /.{0,40}(?:credit.?card|\biban\b|\bpayment|\bpay\b|\bcheckout\b|\bcvv\b).{0,40}/i.exec(source);
      if (payment) this.error(`viewer.html says "${payment[0]}": Claude's directory reads that as a payment form. Leave the words out`);
      const packed = /[A-Za-z0-9+/=]{1000,}/.exec(source);
      if (packed) this.error(`viewer.html carries ${packed[0].length} characters of packed data ("${packed[0].slice(0, 40)}…"): Claude's directory refuses what it cannot read`);
    },
  };
}
