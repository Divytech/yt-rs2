import http from "node:http";
import fs from "node:fs";
import path from "node:path";

const PORT = Number(process.env.PORT) || 3000;
const DOCS = ["PROGRESS.md", "ROADMAP.md", "ARCHITECTURE.md", "KNOWN_ISSUES.md"];

const esc = (s) =>
  s.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

const server = http.createServer((req, res) => {
  const url = new URL(req.url || "/", `http://localhost:${PORT}`);
  const doc = DOCS.includes(url.searchParams.get("doc") || "")
    ? url.searchParams.get("doc")
    : "PROGRESS.md";

  let body = "";
  try {
    body = fs.readFileSync(path.join(process.cwd(), doc), "utf8");
  } catch {
    body = `Could not read ${doc}.`;
  }

  const nav = DOCS.map((name) =>
    name === doc
      ? `<strong>${name}</strong>`
      : `<a href="/?doc=${encodeURIComponent(name)}">${name}</a>`,
  ).join(" &middot; ");

  res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
  res.end(`<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>yt-rs</title>
  <meta name="description" content="yt-rs Rust project workspace." />
  <meta property="og:title" content="yt-rs" />
  <meta property="og:description" content="yt-rs Rust project workspace." />
  <style>
    body{font:14px/1.55 system-ui,sans-serif;max-width:960px;margin:0 auto;padding:24px;background:#0f1115;color:#e6e8ec}
    a{color:#7cc4ff;text-decoration:none} a:hover{text-decoration:underline}
    header{display:flex;flex-wrap:wrap;justify-content:space-between;gap:12px;border-bottom:1px solid #262a33;padding-bottom:12px;margin-bottom:16px}
    pre{white-space:pre-wrap;word-break:break-word;background:#161920;padding:16px;border-radius:8px;border:1px solid #262a33;font:13px/1.5 ui-monospace,monospace}
  </style>
</head>
<body>
  <header>
    <div><strong>yt-rs</strong> — Pure-Rust Windows Desktop Client (built via GitHub Actions)</div>
    <nav>${nav}</nav>
  </header>
  <pre>${esc(body)}</pre>
</body>
</html>`);
});

server.listen(PORT, "0.0.0.0", () => {
  console.log(`yt-rs workspace preview listening on http://0.0.0.0:${PORT}`);
});
