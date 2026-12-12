const fs = require("node:fs");
const path = require("node:path");

const root = path.resolve(__dirname, "..");
const languages = ["eng", "por"];
const output = path.join(root, "tessdata");
fs.mkdirSync(output, { recursive: true });

for (const language of languages) {
  const packageDir = path.join(root, "node_modules", "@tesseract.js-data", language);
  const modelDir = fs.readdirSync(packageDir).find((entry) => entry.endsWith("_best_int"));
  if (!modelDir) throw new Error(`Modelo LSTM não encontrado para ${language}.`);
  const source = path.join(packageDir, modelDir, `${language}.traineddata.gz`);
  const destination = path.join(output, `${language}.traineddata.gz`);
  fs.copyFileSync(source, destination);
}
