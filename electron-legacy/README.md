# Notas

Aplicativo desktop multiplataforma para criar e buscar notas, com armazenamento local e suporte a screenshots coladas da área de transferência.

## Usar no Windows

Abra `dist\Notas Setup 1.0.0.exe` para instalar. Para executar em modo de desenvolvimento:

```powershell
npm install
npm start
```

Crie uma nota com **Nova nota** ou `Ctrl+N`. Quando uma nova captura for copiada para a área de transferência, o app cria uma nota automaticamente e a seleciona. No Windows, `Win+Shift+S` normalmente copia a captura; no macOS ou Linux, use a opção de copiar para a área de transferência do utilitário de captura. O OCR local em português e inglês sugere um título e um resumo editáveis com base no texto reconhecido. Clique na imagem para ampliá-la.

As notas e imagens são armazenadas localmente no perfil do aplicativo; não há sincronização com a nuvem.

## Criar instaladores

Execute no sistema operacional de destino:

```sh
npm run dist:win
npm run dist:mac
npm run dist:linux
```

Os alvos são instalador NSIS para Windows, DMG para macOS e AppImage para Linux. Os artefatos são gerados na pasta `dist`.


O OCR é executado localmente; o print não é enviado para serviços externos. Modelos pequenos de português e inglês são incluídos no instalador.

