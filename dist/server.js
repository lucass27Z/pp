"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
const node_http_1 = require("node:http");
const node_fs_1 = require("node:fs");
const node_path_1 = require("node:path");
const MIME_TYPES = {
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
function resolveRequestPath(urlPath) {
    let pathname;
    try {
        pathname = new URL(urlPath, "http://localhost").pathname;
    }
    catch {
        return null;
    }
    const clean = pathname.replace(/\/+$/, "") || "/";
    let relative = clean.replace(/^\//, "");
    if (relative === "")
        relative = "index.html";
    if (relative.startsWith(".."))
        return null;
    return (0, node_path_1.join)(ROOT, relative);
}
const server = (0, node_http_1.createServer)((req, res) => {
    const urlPath = req.url ?? "/";
    const filePath = resolveRequestPath(urlPath);
    if (filePath === null) {
        res.writeHead(400).end("Bad request");
        return;
    }
    let content;
    try {
        content = (0, node_fs_1.readFileSync)(filePath);
    }
    catch {
        res.writeHead(404).end("Not found");
        return;
    }
    const ext = (0, node_path_1.extname)(filePath).toLowerCase();
    res.writeHead(200, { "content-type": MIME_TYPES[ext] ?? "application/octet-stream" });
    res.end(content);
});
const PORT = Number(process.env.PORT ?? 7777);
server.listen(PORT, () => {
    console.log(`WHO listening on http://localhost:${PORT}`);
});
