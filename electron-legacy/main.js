const { app, BrowserWindow, clipboard, ipcMain } = require("electron");
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { createWorker, OEM } = require("tesseract.js");

let mainWindow;
let lastClipboardHash = null;
let pendingScreenshot = null;
let ocrWorkerPromise;

function createWindow() {
  const window = new BrowserWindow({
    width: 1180,
    height: 780,
    minWidth: 760,
    minHeight: 560,
    title: "Notas",
    backgroundColor: "#f7f7f5",
    webPreferences: {
      preload: path.join(__dirname, "preload.js"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true
    }
  });
  mainWindow = window;
  window.loadFile(path.join(__dirname, "index.html"));
  window.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  window.webContents.once("did-finish-load", () => {
    if (pendingScreenshot) {
      window.webContents.send("screenshot-captured", pendingScreenshot);
      pendingScreenshot = null;
    }
  });
  window.on("closed", () => {
    if (mainWindow === window) mainWindow = null;
  });
}

function readClipboardImage() {
  const image = clipboard.readImage();
  if (image.isEmpty()) return null;
  const png = image.toPNG();
  return {
    hash: crypto.createHash("sha256").update(png).digest("hex"),
    data: `data:image/png;base64,${png.toString("base64")}`
  };
}

function startClipboardWatcher() {
  try {
    lastClipboardHash = readClipboardImage()?.hash ?? null;
  } catch (error) {
    console.error("Não foi possível ler a área de transferência.", error);
  }
  setInterval(() => {
    try {
      const image = readClipboardImage();
      if (!image) {
        lastClipboardHash = null;
        return;
      }
      if (image.hash === lastClipboardHash) return;
      lastClipboardHash = image.hash;
      pendingScreenshot = image.data;
      if (mainWindow && !mainWindow.isDestroyed() && !mainWindow.webContents.isLoading()) {
        mainWindow.webContents.send("screenshot-captured", image.data);
        pendingScreenshot = null;
      }
    } catch (error) {
      console.error("Não foi possível verificar a área de transferência.", error);
    }
  }, 800);
}

function getOcrWorker() {
  if (!ocrWorkerPromise) {
    const langPath = app.isPackaged
      ? path.join(process.resourcesPath, "tessdata")
      : path.join(__dirname, "tessdata");
    const cachePath = path.join(app.getPath("userData"), "ocr-cache");
    fs.mkdirSync(cachePath, { recursive: true });
    const workerPath = app.isPackaged
      ? path.join(process.resourcesPath, "app.asar.unpacked", "node_modules", "tesseract.js", "src", "worker-script", "node", "index.js")
      : undefined;
    const options = workerPath ? { langPath, cachePath, workerPath } : { langPath, cachePath };
    ocrWorkerPromise = createWorker("por+eng", OEM.LSTM_ONLY, options)
      .catch((error) => {
        ocrWorkerPromise = null;
        throw error;
      });
  }
  return ocrWorkerPromise;
}

ipcMain.handle("analyze-screenshot", async (event, imageData) => {
  if (!mainWindow || event.sender !== mainWindow.webContents) {
    throw new Error("Origem da análise de imagem inválida.");
  }
  const match = typeof imageData === "string"
    ? imageData.match(/^data:image\/(?:png|jpeg|webp|bmp);base64,([A-Za-z0-9+/=]+)$/)
    : null;
  if (!match) throw new Error("A captura precisa ser uma imagem PNG, JPEG, WebP ou BMP válida.");
  if (match[1].length > 56 * 1024 * 1024) throw new Error("A captura excede o limite para análise.");
  const image = Buffer.from(match[1], "base64");
  if (image.length === 0 || image.length > 40 * 1024 * 1024) {
    throw new Error("A captura está vazia ou excede o limite de 40 MB para análise.");
  }
  const worker = await getOcrWorker();
  const result = await worker.recognize(image);
  return result.data.text;
});

app.whenReady().then(() => {
  app.setAppUserModelId("com.notasprintscreen.app");
  startClipboardWatcher();
  createWindow();
  app.on("activate", () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});
app.on("window-all-closed", () => {
  if (process.platform !== "darwin") app.quit();
});

