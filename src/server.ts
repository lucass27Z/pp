import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { readFileSync } from "node:fs";
import { extname, join } from "node:path";

const MIME_TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".gif": "image/gif",
  ".svg": "image/svg+xml",
  ".ico": "image/x-icon",
  ".mp4": "video/mp4",
  ".m4v": "video/mp4",
  ".mp3": "audio/mpeg",
  ".webmanifest": "application/manifest+json",
};

const ROOT = process.cwd();

function resolveRequestPath(urlPath: string): string | null {
  let pathname: string;
  try {
    pathname = new URL(urlPath, "http://localhost").pathname;
  } catch {
    return null;
  }
  const clean = pathname.replace(/\/+$/, "") || "/";
  let relative = clean.replace(/^\//, "");
  if (relative === "") relative = "index.html";
  if (relative.startsWith("..")) return null;
  return join(ROOT, relative);
}

const server = createServer((req: IncomingMessage, res: ServerResponse) => {
  const urlPath = req.url ?? "/";
  const filePath = resolveRequestPath(urlPath);
  if (filePath === null) {
    res.writeHead(400).end("Bad request");
    return;
  }
  let content: Buffer;
  try {
    content = readFileSync(filePath);
  } catch {
    res.writeHead(404).end("Not found");
    return;
  }
  const ext = extname(filePath).toLowerCase();
  res.writeHead(200, { "content-type": MIME_TYPES[ext] ?? "application/octet-stream" });
  res.end(content);
});

const PORT = Number(process.env.PORT ?? 7777);
server.listen(PORT, () => {
  console.log(`WHO listening on http://localhost:${PORT}`);
});
