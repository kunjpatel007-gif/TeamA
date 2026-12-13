import { handleExchange, handleRefresh, WorkerEnv } from "./oauth";
import { handlePullFallback } from "./fallback_html";

export default {
  async fetch(request: Request, env: WorkerEnv): Promise<Response> {
    const url = new URL(request.url);
    const segments = url.pathname.split("/").filter(Boolean);

    if (request.method === "POST" && url.pathname === "/auth/exchange") {
      return handleExchange(request, env);
    }

    if (request.method === "POST" && url.pathname === "/auth/refresh") {
      return handleRefresh(request, env);
    }

    if (
      request.method === "GET" &&
      segments.length === 4 &&
      segments[2] === "pull"
    ) {
      return handlePullFallback(segments[0], segments[1], segments[3]);
    }

    if (url.pathname.startsWith("/.well-known/")) {
      return env.ASSETS.fetch(request);
    }

    return new Response("Not Found", { status: 404 });
  },
};