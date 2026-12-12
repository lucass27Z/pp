const test = require("node:test");
const assert = require("node:assert/strict");
const summarizeOcrText = require("../screenshot-summary");

test("uses screenshot text for an editable title and concise summary", () => {
  const result = summarizeOcrText("Relatório de vendas\nJaneiro de 2026\nReceita total: R$ 150.000\nDespesas operacionais: R$ 47.000");
  assert.equal(result.title, "Relatório de vendas");
  assert.match(result.summary, /Receita total/);
  assert.match(result.summary, /Despesas operacionais/);
  assert.equal(result.recognized, true);
});

test("provides a clear fallback when the screenshot has no readable text", () => {
  const result = summarizeOcrText("--- | ===");
  assert.equal(result.recognized, false);
  assert.equal(result.title, "");
  assert.match(result.summary, /Nenhum texto legível/);
});
