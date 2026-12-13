# Notas

Aplicativo desktop para criar e buscar notas, com armazenamento local e suporte a capturas copiadas para a área de transferência. A interface é uma GUI nativa feita em Rust com egui/eframe; não usa Tauri nem WebView.

## Usar

Crie uma nota com **Nova nota** ou `Ctrl+N`. No Windows, uma nova captura copiada para a área de transferência (`Win+Shift+S`) cria uma nota automaticamente. Também é possível anexar à nota aberta a imagem que está na área de transferência. O OCR local sugere um título e um resumo editáveis. Clique na imagem para ampliá-la. `Ctrl+K` busca e `Ctrl+S` força o salvamento.

Os dados não saem do computador:

- **Notas:** `%APPDATA%\Notas\notes.json`, gravado de forma atômica.
- **Imagens:** `%APPDATA%\Notas\images\`, nomeadas pelo SHA-256 do conteúdo. Imagens não referenciadas são removidas ao abrir o app.
- **OCR:** usa a API nativa `Windows.Media.Ocr`, com preferência para pt-BR. Não requer serviços externos.

## Desenvolvimento

Requisitos: Rust e ferramentas de build C++ do Visual Studio.

```sh
cargo run
cargo test
cargo build --release
```

## Interface web

O projeto inicia uma interface web no endereço `http://127.0.0.1:3000`.

```sh
cargo run
```

Na interface é possível criar e pesquisar notas, editar títulos e resumos e adicionar prints copiados
para a área de transferência. O Rust mantém o armazenamento local em `%APPDATA%\Notas` e executa
o OCR local do Windows.

Com `cargo run` ativo, o backend também monitora a área de transferência a cada 800 ms e cria
automaticamente uma nova nota quando um novo print é copiado.

## Estrutura

| Arquivo | Papel |
| --- | --- |
| `src/app.rs` | GUI egui, atalhos, captura da área de transferência e atualização do OCR |
| `src/ocr.rs` | OCR local via API do Windows |
| `src/store.rs` | Persistência atômica de notas e imagens |
| `src/summary.rs` | Geração local de título e resumo |
| `electron-legacy/` | Versão Electron original, mantida como referência |

## Arquitetura web na Vercel

O aplicativo completo da nuvem está em `web/`. Ele usa Next.js para o frontend e as APIs
`/api/notes` e `/api/captures`.

```sh
cd web
npm install
npm run dev
npm run build
```

Na Vercel, importe o diretório `web` como projeto e configure:

- `NOTAS_API_TOKEN`: token secreto usado pelo plugin.
- `KV_REST_API_URL`: URL REST do Upstash Redis.
- `KV_REST_API_TOKEN`: token REST do Upstash Redis.

O plugin de captura está em `plugin/`. Ele monitora a área de transferência no Windows ou Linux,
executa OCR local com Tesseract e envia novas capturas para a Vercel.

```sh
cd plugin
cargo run
```

Defina `NOTAS_API_URL` com a URL da Vercel e `NOTAS_API_TOKEN` com o mesmo token configurado nela.
