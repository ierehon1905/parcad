import type { Config } from "@react-router/dev/config";

export default {
  ssr: false,
  prerender: ["/", "/chatgpt", "/claude", "/3d-printing", "/ai-cad-tools", "/ai-cad-benchmark"],
  basename: process.env.PARCAD_SITE_BASE ?? "/",
} satisfies Config;
