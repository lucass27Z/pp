# Notas

Aplicativo desktop para criar e buscar notas, com armazenamento local e suporte a capturas copiadas para a área de transferência. A interface é uma GUI nativa feita em Rust com egui/eframe; não usa Tauri nem WebView.

## Usar

Crie uma nota com **Nova nota** ou `Ctrl+N`. No Windows, uma nova captura copiada para a área de transferência (`Win+Shift+S`) cria uma nota automaticamente. Também é possível anexar à nota aberta a imagem que está na área de transferência. O OCR local sugere um título e um resumo editáveis. Clique na imagem para ampliá-la. `Ctrl+K` busca e `Ctrl+S` força o salvamento.

Por padrão, os dados ficam somente no computador. Se você conectar o Google Drive, apenas as
imagens PNG das capturas serão enviadas; notas, títulos e resumos continuam locais.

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

## Arquitetura

O aplicativo é nativo: a interface e a lógica rodam no mesmo processo, sem servidor local ou
WebView. A conexão externa é opcional e usada somente para sincronizar capturas no Drive. O fluxo
de inicialização é:

1. `src/main.rs` chama `notas_printscreen::run()`.
2. `src/lib.rs` organiza os módulos e inicia `app::run()`.
3. `src/app.rs` abre a janela `eframe`/`egui`, inicializa o armazenamento e carrega as notas.
4. Um thread começa a observar a área de transferência enquanto a interface permanece responsiva.

### Componentes

| Arquivo | Responsabilidade |
| --- | --- |
| `src/main.rs` | Ponto de entrada do executável. |
| `src/lib.rs` | Declara os módulos e encaminha a inicialização para a interface. |
| `src/app.rs` | Estado e interface egui; busca, atalhos, edição, anexos, pré-visualização e salvamento. Também coordena os threads de captura e OCR por canais de mensagens. |
| `src/drive.rs` | OAuth 2.0 com PKCE, armazenamento seguro das credenciais no Windows e sincronização opcional de imagens com o Google Drive. |
| `src/store.rs` | Tipos `Note` e `Image`; leitura e gravação atômica de notas, armazenamento de imagens e remoção de imagens órfãs. |
| `src/ocr.rs` | Reconhecimento local com `Windows.Media.Ocr`, invocado via PowerShell no Windows. |
| `src/summary.rs` | Geração local de título e resumo a partir do texto reconhecido. |

### Fluxo de uma captura

O observador verifica a área de transferência a cada 800 ms e ignora imagens repetidas. Uma nova
imagem é codificada como PNG e salva em `images/` com o SHA-256 do conteúdo como nome. O observador
envia o nome do arquivo salvo à interface por um canal; a interface cria a nota e coloca a análise OCR em
uma fila de trabalho em background. Quando a análise termina, o título e o resumo sugeridos são
aplicados à nota sem sobrescrever edições manuais. Se o Drive estiver conectado, a imagem também é
enviada em background. A janela continua livre para interação durante esses processamentos.

### Armazenamento e salvamento

No Windows, os dados ficam em `%APPDATA%\Notas`:

- `notes.json` contém as notas e referências às imagens.
- `images/` contém as capturas, organizadas por hash para evitar cópias duplicadas.

Alterações são salvas após uma breve pausa na edição; `Ctrl+S` força o salvamento imediato. A
gravação é atômica para reduzir o risco de corromper o arquivo, e imagens sem referência em
nenhuma nota são removidas na inicialização.

### Sincronização opcional com Google Drive

Para habilitar o backup das capturas:

1. No mesmo projeto do Google Cloud usado pelo site `who`, habilite a **Google Drive API**.
2. Na tela de consentimento OAuth, adicione o escopo `drive.file` e, se o app estiver em modo de
   teste, inclua sua conta como usuário de teste.
3. Crie um cliente OAuth do tipo **Aplicativo para computador**. Não use o cliente do tipo Web
   configurado no Vercel: ele tem outro endereço de retorno e é destinado ao login do site.
4. Abra **Conectar Google Drive** na barra lateral do app e informe o ID e, se fornecido, o segredo
   desse cliente Desktop.
5. Autorize a conta Google no navegador que abrir. O app usa PKCE e solicita apenas o escopo
   `drive.file`, limitado aos arquivos criados pelo próprio app.

As capturas são enviadas para a pasta **Notas Desktop** no Drive. Ao conectar, o app também envia
capturas locais ainda não sincronizadas; novas capturas são enviadas automaticamente. A opção
**Sincronizar pendências** permite tentar novamente quando o app ficou offline. O ID OAuth e o ID da
pasta ficam em `google-drive.json`; o segredo e o token de atualização ficam no Gerenciador de
Credenciais do Windows. Desconectar remove essas credenciais locais e tenta revogar o acesso Google;
o ID do cliente e da pasta permanecem para facilitar a próxima conexão.
