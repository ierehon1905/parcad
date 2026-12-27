import { defineConfig } from "vite";
import tailwindcss from "@tailwindcss/vite";

// The script and the style of a shared part's page, which the server writes
// itself (crates/parcad-host/src/shared_page.rs). Built after the app into the
// same dist/, under names the server knows; it serves them at /p/-/.
export default defineConfig({
  plugins: [tailwindcss()],
  publicDir: false,
  build: {
    target: "es2022",
    outDir: "dist",
    emptyOutDir: false,
    rollupOptions: {
      input: "src/shared/main.ts",
      output: { entryFileNames: "shared.js", assetFileNames: "shared[extname]", inlineDynamicImports: true },
      // The font is the server's own file, named by the address it answers.
      external: [/^\/p\/-\//],
    },
  },
});
