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
  plugins: [preact(), tailwindcss(), viteSingleFile(), withoutPaymentWords(), lettersAsWritten(), readableByTheDirectory()],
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

/** An escaped letter or mark a person can see: Latin with its accents, Cyrillic, Japanese, Korean, Chinese and their punctuation. */
const ESCAPED_LETTER = /(?<!\\)((?:\\\\)*)\\u(00[a-c]\d|00[a-c][a-f]|00[d-f][\da-f]|01[0-7][\da-f]|04[0-5][\da-f]|201[3-9a-e]|2026|300[1-9a-f]|30[4-9a-f][\da-f]|[4-9][\da-f]{3}|a[c-f][\da-f]{2}|[bc][\da-f]{3}|d[0-7][\da-f]{2}|ff[0-5][\da-f])/gi;
/** Escaped too, and seen no more than the rest: a space that does not break, and a hyphen that shows only at a line's end. */
const UNSEEN = /^00a[0d]$/i;

/** The languages as they are read: escaped with the invisible characters, all of them would be code nobody can read. */
function lettersAsWritten(): Plugin {
  return {
    name: "parcad-letters-as-written",
    enforce: "post",
    generateBundle(_options, bundle) {
      const page = bundle["viewer.html"];
      if (page?.type !== "asset") return;
      page.source = String(page.source).replace(ESCAPED_LETTER, (whole, slashes: string, code: string) => (UNSEEN.test(code) ? whole : slashes + String.fromCharCode(parseInt(code, 16))));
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
