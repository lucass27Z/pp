function summarizeOcrText(text) {
  const ignored = new Set(["file", "edit", "view", "history", "bookmarks", "downloads", "window", "help", "arquivo", "editar", "exibir", "histórico", "favoritos", "janela", "ajuda", "configurações", "menu", "home", "back", "forward", "voltar", "avançar", "pesquisar"]);
  const lines = [...new Set(text.split(/\r?\n/).map((line) => line.replace(/\s+/g, " ").replace(/^[\s•*#>|-]+/, "").trim()).filter((line) => {
    if (line.length < 4) return false;
    const letters = (line.match(/[\p{L}\p{N}]/gu) || []).length;
    return letters / line.length > 0.45 && !ignored.has(line.toLocaleLowerCase("pt-BR"));
  }))];
  const title = lines.find((line) => line.length <= 90) || lines[0] || "";
  if (!lines.length) {
    return { title: "", summary: "Nenhum texto legível foi identificado no print.", recognized: false };
  }
  const summaryLines = lines.filter((line) => line !== title && line.length >= 16).slice(0, 3);
  const summary = (summaryLines.length ? summaryLines.join(" · ") : `Texto identificado: ${title}`).slice(0, 320);
  return { title: title.slice(0, 120), summary, recognized: true };
}

if (typeof module !== "undefined" && module.exports) module.exports = summarizeOcrText;
if (typeof globalThis !== "undefined") globalThis.summarizeOcrText = summarizeOcrText;
