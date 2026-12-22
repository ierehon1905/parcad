import { readFileSync } from "node:fs";
import { resolve } from "node:path";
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
  plugins: [preact(), tailwindcss(), viteSingleFile(), plainScripts()],
  define: { __PARCAD_VERSION__: JSON.stringify(pkg.version) },
  // Names stay as written and an invisible character is an escape: Claude's directory refuses a page it cannot read.
  esbuild: { charset: "ascii", minifyIdentifiers: false, minifySyntax: true, minifyWhitespace: true },
  build: {
    target: "es2022",
    outDir: "dist",
    emptyOutDir: false,
    rollupOptions: { input: "viewer.html" },
  },
});

/** Three's Draco decoder built to plain JavaScript: the iframe's policy may refuse WebAssembly. */
const DRACO_DECODER = resolve(__dirname, "node_modules/three/examples/jsm/libs/draco/gltf/draco_decoder.js");

/** Claude's directory refuses a page over 2048 KB, and all of a server's pages together over 2 MB: this is the only one. */
const PAGE_LIMIT_BYTES = 1_950_000;

/**
 * Put the Draco decoder ahead of the page's module as a classic script, which
 * defines `DracoDecoderModule`. Both stay readable text: Claude's directory
 * refused the page while they travelled as zstd in base64 (docs/ARCHITECTURE.md,
 * "The part inside a chat").
 */
function plainScripts(): Plugin {
  return {
    name: "parcad-plain-viewer-scripts",
    enforce: "post",
    generateBundle(_options, bundle) {
      const page = bundle["viewer.html"];
      if (!page || page.type !== "asset") this.error("the viewer build produced no viewer.html");
      const html = String(page.source);
      const module = /<script type="module"[^>]*>/.exec(html);
      if (!module) this.error("viewer.html carries no module script; has vite-plugin-singlefile changed?");
      const decoder = readFileSync(DRACO_DECODER, "utf8").replaceAll("</script", "<\\/script");
      const credit = "/* Draco mesh decoder, Apache-2.0, as three.js ships it in examples/jsm/libs/draco/gltf. */";
      const source = html.replace(module[0], () => `<script>${credit}\n${decoder}</script>\n${module[0]}`);
      const bytes = Buffer.byteLength(source);
      if (bytes > PAGE_LIMIT_BYTES) {
        this.error(
          `viewer.html is ${bytes} bytes, over ${PAGE_LIMIT_BYTES}: Claude's directory refuses a page near 2 MB. ` +
            "Drop an import the viewer does not need",
        );
      }
      page.source = source;
    },
  };
}
