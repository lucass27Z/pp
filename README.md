# WHO

Em TypeScript.

## Estrutura

- `index.html` — cópia da página do anoma.ly (hero, cards "Rebase" / "Antarctica" / "Let's connect", toggle de som).
- `src/main.ts` — port do JS inline original (toggle de soundtrack, hover dos vídeos).
- `src/server.ts` — servidor estático (node:http), serve a pasta raiz na porta 8080 (configurável via `PORT`).
- Assets (logo, ícones, mp3/mp4

## Build & run

```bash
npm install
npm run build   # compila src/*.ts para dist/ com tsc
npm start       # roda node dist/server.js (http://localhost:8080)
```

## Crédito

- `rio-title.mp4`: trecho de "Praia Grumari Plage de Grumari Rio de Janeiro Brésil Mavic 2 Pro 4k", de Le Comptoir de Toamasina, Wikimedia Commons, licença CC BY-SA 4.0 (https://commons.wikimedia.org/wiki/File:Praia_Grumari_Plage_de_Grumari_Rio_de_Janeiro_Br%C3%A9sil_Mavic_2_Pro_4k.webm). Recortado e reduzido.
