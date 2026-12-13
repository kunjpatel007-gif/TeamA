export interface WorkerEnv {
  GITHUB_CLIENT_ID: string;
  GITHUB_CLIENT_SECRET: string;
  ALLOWED_REDIRECT_URI: string;
  ASSETS: Fetcher;
}

interface GitHubTokenResponse {
  access_token?: string;
  refresh_token?: string;
  expires_in?: number;
  refresh_token_expires_in?: number;
  token_type?: string;
  scope?: string;
  error?: string;
  error_description?: string;
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json",
      "Cache-Control": "no-store",
    },
  });
}

async function postGitHubToken(
  params: Record<string, string>
): Promise<Response> {
  const res = await fetch("https://github.com/login/oauth/access_token", {
    method: "POST",
    headers: {
      Accept: "application/json",
      "Content-Type": "application/json",
      "User-Agent": "DiffWalk-Worker",
    },
    body: JSON.stringify(params),
  });

  const data = (await res.json()) as GitHubTokenResponse;

  if (!res.ok || data.error || !data.access_token) {
    const status = data.error === "bad_refresh_token" ? 401 : 400;
    return jsonResponse(
      {
        error: data.error ?? "oauth_exchange_failed",
        error_description: data.error_description ?? "GitHub OAuth error",
      },
      status
    );
  }

  return jsonResponse(data, 200);
}

export async function handleExchange(
  request: Request,
  env: WorkerEnv
): Promise<Response> {
  let payload: Record<string, unknown>;
  try {
    payload = (await request.json()) as Record<string, unknown>;
  } catch {
    return jsonResponse({ error: "invalid_json" }, 400);
  }

  const code = typeof payload.code === "string" ? payload.code : "";
  const codeVerifier =
    typeof payload.code_verifier === "string" ? payload.code_verifier : "";
  const redirectUri =
    typeof payload.redirect_uri === "string" ? payload.redirect_uri : "";

  if (redirectUri !== env.ALLOWED_REDIRECT_URI) {
    return jsonResponse({ error: "invalid_redirect_uri" }, 400);
  }
  if (!code || !codeVerifier) {
    return jsonResponse({ error: "missing_parameters" }, 400);
  }

  return postGitHubToken({
    client_id: env.GITHUB_CLIENT_ID,
    client_secret: env.GITHUB_CLIENT_SECRET,
    code,
    code_verifier: codeVerifier,
    redirect_uri: redirectUri,
  });
}

export async function handleRefresh(
  request: Request,
  env: WorkerEnv
): Promise<Response> {
  let payload: Record<string, unknown>;
  try {
    payload = (await request.json()) as Record<string, unknown>;
  } catch {
    return jsonResponse({ error: "invalid_json" }, 400);
  }

  const refreshToken =
    typeof payload.refresh_token === "string" ? payload.refresh_token : "";
  if (!refreshToken) {
    return jsonResponse({ error: "missing_refresh_token" }, 400);
  }

  return postGitHubToken({
    client_id: env.GITHUB_CLIENT_ID,
    client_secret: env.GITHUB_CLIENT_SECRET,
    grant_type: "refresh_token",
    refresh_token: refreshToken,
  });
}