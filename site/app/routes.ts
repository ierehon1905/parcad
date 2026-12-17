import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [
  index("routes/home.tsx"),
  route("chatgpt", "routes/chatgpt.tsx"),
  route("claude", "routes/claude.tsx"),
  route("3d-printing", "routes/3d-printing.tsx"),
] satisfies RouteConfig;
