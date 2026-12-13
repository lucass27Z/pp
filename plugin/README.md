# Plugin de capturas

O plugin roda no Windows ou Linux, monitora a área de transferência e envia novas capturas para a API web.

## Executar

No Windows/Linux, instale o Tesseract e execute:

```sh
cd plugin
cargo run
```

Variáveis:

- `NOTAS_API_URL`: endereço da aplicação, por exemplo `https://seu-projeto.vercel.app`.
- `NOTAS_API_TOKEN`: token configurado como `NOTAS_API_TOKEN` na Vercel.

O plugin ignora a primeira captura encontrada ao iniciar e envia apenas novos conteúdos detectados.
