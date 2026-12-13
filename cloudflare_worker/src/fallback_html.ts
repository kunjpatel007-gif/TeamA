const OWNER_OR_REPO_RE = /^[A-Za-z0-9_.-]{1,100}$/;
const PR_NUMBER_RE = /^\d{1,10}$/;

function escapeHtml(input: string): string {
  return input
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

export function handlePullFallback(
  owner: string,
  repo: string,
  numberStr: string
): Response {
  if (
    !OWNER_OR_REPO_RE.test(owner) ||
    !OWNER_OR_REPO_RE.test(repo) ||
    !PR_NUMBER_RE.test(numberStr)
  ) {
    return new Response("Not Found", { status: 404 });
  }

  const safeOwner = escapeHtml(owner);
  const safeRepo = escapeHtml(repo);
  const safeNumber = escapeHtml(numberStr);
  const githubUrl = `https://github.com/${encodeURIComponent(owner)}/${encodeURIComponent(repo)}/pull/${encodeURIComponent(numberStr)}`;

  const html = `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>DiffWalk — ${safeOwner}/${safeRepo} #${safeNumber}</title>
</head>
<body style="background:#0d1117;color:#e6edf3;font-family:system-ui,sans-serif;padding:24px;">
  <h1>${safeOwner}/${safeRepo} #${safeNumber}</h1>
  <p>Open this pull request in DiffWalk on mobile, or view it directly on GitHub:</p>
  <p><a href="${githubUrl}" rel="noopener noreferrer" style="color:#58a6ff;">View on GitHub</a></p>
</body>
</html>`;

  return new Response(html, {
    status: 200,
    headers: {
      "Content-Type": "text/html; charset=utf-8",
      "Cache-Control": "no-store",
    },
  });
}