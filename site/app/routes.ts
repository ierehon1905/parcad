import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [
  index("routes/home.tsx"),
  route("chatgpt", "routes/chatgpt.tsx"),
  route("claude", "routes/claude.tsx"),
  route("3d-printing", "routes/3d-printing.tsx"),
  route("claude-3d-builds-alternative", "routes/claude-3d-builds-alternative.tsx"),
  route("ai-cad-tools", "routes/ai-cad-tools.tsx"),
  route("ai-cad-benchmark", "routes/ai-cad-benchmark.tsx"),
] satisfies RouteConfig;
