const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("notesDesktop", {
  onScreenshotCaptured(callback) {
    if (typeof callback !== "function") return () => {};
    const listener = (_event, imageData) => callback(imageData);
    ipcRenderer.on("screenshot-captured", listener);
    return () => ipcRenderer.removeListener("screenshot-captured", listener);
  },
  analyzeScreenshot(imageData) {
    return ipcRenderer.invoke("analyze-screenshot", imageData);
  }
});
