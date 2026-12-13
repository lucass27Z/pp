use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use keyring::Entry;
use reqwest::{
    blocking::{Client, Response},
    StatusCode, Url,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

use crate::store::{write_file_atomic, Store};

const GOOGLE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const CREDENTIAL_SERVICE: &str = "notas-printscreen-google-drive";
const REFRESH_TOKEN_ACCOUNT: &str = "refresh-token";
const CLIENT_SECRET_ACCOUNT: &str = "client-secret";
const FOLDER_NAME: &str = "Notas Desktop";
const OAUTH_WAIT: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct DriveSettings {
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub folder_id: Option<String>,
}

impl DriveSettings {
    fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("google-drive.json")
    }

    pub fn load(data_dir: &Path) -> Result<Self, String> {
        match fs::read(Self::path(data_dir)) {
            Ok(data) => serde_json::from_slice(&data)
                .map_err(|error| format!("configuração do Google Drive inválida: {error}")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("ler configuração do Google Drive: {error}")),
        }
    }

    fn save(&self, data_dir: &Path) -> Result<(), String> {
        let data = serde_json::to_vec_pretty(self)
            .map_err(|error| format!("serializar configuração do Google Drive: {error}"))?;
        write_file_atomic(&Self::path(data_dir), &data)
            .map_err(|error| format!("salvar configuração do Google Drive: {error}"))
    }
}

pub enum DriveCommand {
    Connect {
        client_id: String,
        client_secret: String,
    },
    Resume,
    Sync,
    UploadFile(String),
    Disconnect,
}

pub enum DriveEvent {
    Status(String),
    Connected { folder_id: String },
    Disconnected,
    Uploaded {
        local_file: String,
        folder_id: String,
        drive_file_id: String,
    },
    SyncFinished { uploaded: usize },
    Error(String),
}

pub fn start_worker(
    store: Arc<Store>,
    data_dir: PathBuf,
    events: mpsc::Sender<DriveEvent>,
) -> Result<mpsc::Sender<DriveCommand>, String> {
    let (commands, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("google-drive-sync".into())
        .spawn(move || worker_loop(receiver, store, data_dir, events))
        .map_err(|error| format!("iniciar sincronização do Google Drive: {error}"))?;
    Ok(commands)
}

fn worker_loop(
    commands: mpsc::Receiver<DriveCommand>,
    store: Arc<Store>,
    data_dir: PathBuf,
    events: mpsc::Sender<DriveEvent>,
) {
    let mut service: Option<DriveService> = None;
    while let Ok(command) = commands.recv() {
        match command {
            DriveCommand::Connect {
                client_id,
                client_secret,
            } => {
                send_status(&events, "Aguardando autorização do Google…");
                match DriveService::authorize(&client_id, &client_secret, &data_dir) {
                    Ok(mut connected) => {
                        if let Err(error) = announce_connected(&mut connected, &events) {
                            send_error(&events, error);
                            service = None;
                        } else {
                            if let Err(error) = sync_pending(&mut connected, &store, &events) {
                                send_error(&events, error);
                            }
                            service = Some(connected);
                        }
                    }
                    Err(error) => send_error(&events, error),
                }
            }
            DriveCommand::Resume => match DriveService::resume(&data_dir) {
                Ok(Some(mut connected)) => {
                    send_status(&events, "Reconectando ao Google Drive…");
                    if let Err(error) = announce_connected(&mut connected, &events) {
                        send_error(&events, error);
                        service = None;
                    } else {
                        if let Err(error) = sync_pending(&mut connected, &store, &events) {
                            send_error(&events, error);
                        }
                        service = Some(connected);
                    }
                }
                Ok(None) => {
                    service = None;
                    let _ = events.send(DriveEvent::Disconnected);
                }
                Err(error) => send_error(&events, error),
            },
            DriveCommand::Sync => {
                if service.is_none() {
                    match DriveService::resume(&data_dir) {
                        Ok(Some(mut connected)) => {
                            if let Err(error) = announce_connected(&mut connected, &events) {
                                send_error(&events, error);
                                continue;
                            }
                            service = Some(connected);
                        }
                        Ok(None) => {
                            let _ = events.send(DriveEvent::Disconnected);
                            continue;
                        }
                        Err(error) => {
                            send_error(&events, error);
                            continue;
                        }
                    }
                }
                if let Some(connected) = service.as_mut() {
                    if let Err(error) = sync_pending(connected, &store, &events) {
                        send_error(&events, error);
                    }
                }
            }
            DriveCommand::UploadFile(local_file) => {
                if let Some(connected) = service.as_mut() {
                    match upload_local_file(connected, &store, &local_file) {
                        Ok(drive_file_id) => {
                            match connected.folder_id.clone() {
                                Some(folder_id) => {
                                    let _ = events.send(DriveEvent::Uploaded {
                                        local_file,
                                        folder_id,
                                        drive_file_id,
                                    });
                                    let _ = events.send(DriveEvent::SyncFinished { uploaded: 1 });
                                }
                                None => send_error(
                                    &events,
                                    "pasta do Google Drive não foi inicializada.".into(),
                                ),
                            }
                        }
                        Err(error) => send_error(&events, error),
                    }
                } else {
                    send_error(
                        &events,
                        "Google Drive não está conectado; conecte a conta para sincronizar."
                            .into(),
                    );
                }
            }
            DriveCommand::Disconnect => {
                let result = revoke_credentials();
                service = None;
                let _ = events.send(DriveEvent::Disconnected);
                if let Err(error) = result {
                    send_error(&events, error);
                }
            }
        }
    }
}

fn announce_connected(
    service: &mut DriveService,
    events: &mpsc::Sender<DriveEvent>,
) -> Result<(), String> {
    let folder_id = service.ensure_folder()?;
    events
        .send(DriveEvent::Connected { folder_id })
        .map_err(|_| "a interface do app foi fechada durante a conexão".to_owned())
}

fn sync_pending(
    service: &mut DriveService,
    store: &Store,
    events: &mpsc::Sender<DriveEvent>,
) -> Result<(), String> {
    let folder_id = service.ensure_folder()?;
    let notes = store.load_notes()?;
    let uploaded_files: HashSet<String> = notes
        .iter()
        .flat_map(|note| &note.images)
        .filter(|image| image.drive_file_ids.contains_key(&folder_id))
        .map(|image| image.file.clone())
        .collect();
    let mut seen = HashSet::new();
    let pending: Vec<String> = notes
        .iter()
        .flat_map(|note| &note.images)
        .filter(|image| !image.drive_file_ids.contains_key(&folder_id))
        .filter(|image| !uploaded_files.contains(&image.file))
        .filter(|image| seen.insert(image.file.clone()))
        .map(|image| image.file.clone())
        .collect();

    let total = pending.len();
    let mut uploaded = 0;
    for (index, local_file) in pending.into_iter().enumerate() {
        send_status(
            events,
            &format!("Enviando captura {} de {total}…", index + 1),
        );
        let drive_file_id = upload_local_file(service, store, &local_file)?;
        events
            .send(DriveEvent::Uploaded {
                local_file,
                folder_id: folder_id.clone(),
                drive_file_id,
            })
            .map_err(|_| "a interface do app foi fechada durante a sincronização".to_owned())?;
        uploaded += 1;
    }
    let _ = events.send(DriveEvent::SyncFinished { uploaded });
    Ok(())
}

fn upload_local_file(
    service: &mut DriveService,
    store: &Store,
    local_file: &str,
) -> Result<String, String> {
    let path = store.image_path(local_file)?;
    let image = fs::read(path).map_err(|error| format!("ler captura para enviar: {error}"))?;
    service.upload(local_file, &image)
}

fn send_status(events: &mpsc::Sender<DriveEvent>, status: &str) {
    let _ = events.send(DriveEvent::Status(status.to_owned()));
}

fn send_error(events: &mpsc::Sender<DriveEvent>, error: String) {
    let _ = events.send(DriveEvent::Error(error));
}

struct DriveService {
    client: Client,
    client_id: String,
    client_secret: Option<String>,
    refresh_token: String,
    access_token: String,
    access_expires_at: Instant,
    folder_id: Option<String>,
    data_dir: PathBuf,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct DriveFileResponse {
    id: String,
}

impl DriveService {
    fn authorize(client_id: &str, secret_input: &str, data_dir: &Path) -> Result<Self, String> {
        let client_id = client_id.trim();
        if client_id.is_empty() {
            return Err("informe o ID do cliente OAuth do Google.".into());
        }
        let mut settings = DriveSettings::load(data_dir)?;
        let same_client = settings.client_id == client_id;
        let stored_secret = if same_client {
            read_credential(CLIENT_SECRET_ACCOUNT)?
        } else {
            None
        };
        let previous_refresh_token = if same_client {
            read_credential(REFRESH_TOKEN_ACCOUNT)?
        } else {
            None
        };
        let client_secret = if secret_input.trim().is_empty() {
            stored_secret.unwrap_or_default()
        } else {
            secret_input.trim().to_owned()
        };
        let tokens = authorize_in_browser(client_id, &client_secret)?;
        let refresh_token = tokens
            .refresh_token
            .or(previous_refresh_token)
            .ok_or_else(|| {
                "o Google não retornou um token de atualização; tente desconectar e autorizar novamente."
                    .to_owned()
            })?;
        write_credential(REFRESH_TOKEN_ACCOUNT, &refresh_token)?;
        if !same_client {
            delete_credential(CLIENT_SECRET_ACCOUNT)?;
            settings.folder_id = None;
        }
        if !client_secret.is_empty() {
            write_credential(CLIENT_SECRET_ACCOUNT, &client_secret)?;
        }

        settings.client_id = client_id.to_owned();
        settings.save(data_dir)?;
        let client = build_http_client()?;
        let service = Self {
            client,
            client_id: client_id.to_owned(),
            client_secret: (!client_secret.is_empty()).then_some(client_secret),
            refresh_token,
            access_token: tokens.access_token,
            access_expires_at: Instant::now()
                + Duration::from_secs(tokens.expires_in.unwrap_or(3600)),
            folder_id: settings.folder_id,
            data_dir: data_dir.to_path_buf(),
        };
        Ok(service)
    }

    fn resume(data_dir: &Path) -> Result<Option<Self>, String> {
        let settings = DriveSettings::load(data_dir)?;
        if settings.client_id.trim().is_empty() {
            return Ok(None);
        }
        let Some(refresh_token) = read_credential(REFRESH_TOKEN_ACCOUNT)? else {
            return Ok(None);
        };
        let service = Self {
            client: build_http_client()?,
            client_id: settings.client_id,
            client_secret: read_credential(CLIENT_SECRET_ACCOUNT)?,
            refresh_token,
            access_token: String::new(),
            access_expires_at: Instant::now(),
            folder_id: settings.folder_id,
            data_dir: data_dir.to_path_buf(),
        };
        Ok(Some(service))
    }

    fn access_token(&mut self) -> Result<&str, String> {
        if self.access_expires_at <= Instant::now() + Duration::from_secs(60) {
            let mut form = vec![
                ("client_id".to_owned(), self.client_id.clone()),
                ("refresh_token".to_owned(), self.refresh_token.clone()),
                ("grant_type".to_owned(), "refresh_token".to_owned()),
            ];
            if let Some(secret) = &self.client_secret {
                form.push(("client_secret".to_owned(), secret.clone()));
            }
            let response = self
                .client
                .post("https://oauth2.googleapis.com/token")
                .form(&form)
                .send()
                .map_err(|error| format!("renovar autorização Google: {error}"))?;
            let tokens: TokenResponse = parse_json_response(response, "renovar autorização")?;
            self.access_token = tokens.access_token;
            self.access_expires_at =
                Instant::now() + Duration::from_secs(tokens.expires_in.unwrap_or(3600));
            if let Some(refresh_token) = tokens.refresh_token {
                write_credential(REFRESH_TOKEN_ACCOUNT, &refresh_token)?;
                self.refresh_token = refresh_token;
            }
        }
        Ok(&self.access_token)
    }

    fn ensure_folder(&mut self) -> Result<String, String> {
        let token = self.access_token()?.to_owned();
        if let Some(folder_id) = self.folder_id.clone() {
            let url = format!("https://www.googleapis.com/drive/v3/files/{folder_id}?fields=id");
            let response = self.client.get(url).bearer_auth(&token).send();
            match response {
                Ok(response) if response.status().is_success() => return Ok(folder_id),
                Ok(response) if response.status() == StatusCode::NOT_FOUND => {
                    self.folder_id = None;
                }
                Ok(response) => {
                    return Err(response_error(response, "verificar pasta do Drive"));
                }
                Err(error) => {
                    return Err(format!("verificar pasta do Drive: {error}"));
                }
            }
        }

        let response = self
            .client
            .post("https://www.googleapis.com/drive/v3/files?fields=id")
            .bearer_auth(&token)
            .json(&json!({
                "name": FOLDER_NAME,
                "mimeType": "application/vnd.google-apps.folder"
            }))
            .send()
            .map_err(|error| format!("criar pasta no Google Drive: {error}"))?;
        let folder: DriveFileResponse = parse_json_response(response, "criar pasta no Drive")?;
        self.folder_id = Some(folder.id.clone());
        let mut settings = DriveSettings::load(&self.data_dir)?;
        settings.client_id = self.client_id.clone();
        settings.folder_id = Some(folder.id.clone());
        settings.save(&self.data_dir)?;
        Ok(folder.id)
    }

    fn upload(&mut self, name: &str, image: &[u8]) -> Result<String, String> {
        let folder_id = self
            .folder_id
            .clone()
            .ok_or_else(|| "pasta do Google Drive não foi inicializada.".to_owned())?;
        let token = self.access_token()?.to_owned();
        let boundary = format!("notas-{}", Uuid::new_v4().simple());
        let metadata = serde_json::to_string(&json!({
            "name": name,
            "parents": [folder_id],
            "mimeType": "image/png"
        }))
        .map_err(|error| format!("preparar arquivo para o Drive: {error}"))?;
        let mut body = Vec::with_capacity(metadata.len() + image.len() + 256);
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(metadata.as_bytes());
        body.extend_from_slice(
            format!(
                "\r\n--{boundary}\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(image);
        body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());

        let mut url = Url::parse("https://www.googleapis.com/upload/drive/v3/files")
            .map_err(|error| format!("endereço da API do Drive inválido: {error}"))?;
        url.query_pairs_mut()
            .append_pair("uploadType", "multipart")
            .append_pair("fields", "id");
        let response = self
            .client
            .post(url)
            .bearer_auth(token)
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/related; boundary={boundary}"),
            )
            .body(body)
            .send()
            .map_err(|error| format!("enviar captura ao Google Drive: {error}"))?;
        let file: DriveFileResponse = parse_json_response(response, "enviar captura ao Drive")?;
        Ok(file.id)
    }
}

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|error| format!("inicializar conexão Google Drive: {error}"))
}

fn parse_json_response<T: for<'de> Deserialize<'de>>(
    response: Response,
    action: &str,
) -> Result<T, String> {
    let status = response.status();
    let body = response
        .text()
        .map_err(|error| format!("{action}: ler resposta do Google: {error}"))?;
    if !status.is_success() {
        return Err(format!(
            "{action}: Google respondeu {status}: {}",
            truncate_error(&body)
        ));
    }
    serde_json::from_str(&body)
        .map_err(|error| format!("{action}: resposta inesperada do Google: {error}"))
}

fn response_error(response: Response, action: &str) -> String {
    let status = response.status();
    match response.text() {
        Ok(body) => format!(
            "{action}: Google respondeu {status}: {}",
            truncate_error(&body)
        ),
        Err(error) => {
            format!("{action}: Google respondeu {status}; não foi possível ler o detalhe: {error}")
        }
    }
}

fn truncate_error(value: &str) -> String {
    value.chars().take(500).collect()
}

fn authorize_in_browser(client_id: &str, client_secret: &str) -> Result<TokenResponse, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|error| format!("abrir retorno OAuth local: {error}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| format!("configurar retorno OAuth local: {error}"))?;
    let redirect_uri = format!(
        "http://127.0.0.1:{}/oauth2callback",
        listener
            .local_addr()
            .map_err(|error| format!("consultar porta OAuth local: {error}"))?
            .port()
    );
    let state = Uuid::new_v4().simple().to_string();
    let verifier = format!(
        "{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut authorization_url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
        .map_err(|error| format!("endereço OAuth do Google inválido: {error}"))?;
    authorization_url
        .query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", GOOGLE_SCOPE)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent select_account");

    webbrowser::open(authorization_url.as_str())
        .map_err(|error| format!("abrir navegador para autorização: {error}"))?;
    let deadline = Instant::now() + OAUTH_WAIT;
    let code = loop {
        if Instant::now() >= deadline {
            return Err("tempo de autorização do Google esgotado.".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                match read_oauth_callback(&mut stream, &state) {
                    Ok(code) => {
                        write_oauth_response(&mut stream, true);
                        break code;
                    }
                    Err(error) => {
                        write_oauth_response(&mut stream, false);
                        return Err(error);
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(100));
            }
            Err(error) => return Err(format!("aguardar retorno OAuth: {error}")),
        }
    };

    let mut form = vec![
        ("client_id".to_owned(), client_id.to_owned()),
        ("code".to_owned(), code),
        ("code_verifier".to_owned(), verifier),
        ("grant_type".to_owned(), "authorization_code".to_owned()),
        ("redirect_uri".to_owned(), redirect_uri),
    ];
    if !client_secret.trim().is_empty() {
        form.push(("client_secret".to_owned(), client_secret.to_owned()));
    }
    let response = build_http_client()?
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .map_err(|error| format!("trocar código OAuth por autorização: {error}"))?;
    parse_json_response(response, "autorizar Google Drive")
}

fn read_oauth_callback(stream: &mut TcpStream, expected_state: &str) -> Result<String, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|error| format!("configurar retorno OAuth: {error}"))?;
    let mut request = Vec::with_capacity(1024);
    let mut chunk = [0; 1024];
    while request.len() < 8192 && !request.windows(4).any(|window| window == b"\r\n\r\n") {
        let read = stream
            .read(&mut chunk)
            .map_err(|error| format!("ler retorno OAuth: {error}"))?;
        if read == 0 {
            return Err("retorno OAuth foi encerrado antes do cabeçalho".into());
        }
        request.extend_from_slice(&chunk[..read]);
    }
    if !request.windows(4).any(|window| window == b"\r\n\r\n") {
        return Err("cabeçalho do retorno OAuth excedeu o limite permitido".into());
    }
    let first_line = String::from_utf8_lossy(&request)
        .lines()
        .next()
        .ok_or_else(|| "retorno OAuth vazio".to_owned())?
        .to_owned();
    let target = first_line
        .split_whitespace()
        .nth(1)
        .filter(|target| target.starts_with('/'))
        .ok_or_else(|| "endereço de retorno OAuth inválido".to_owned())?;
    parse_oauth_callback_target(target, expected_state)
}

fn parse_oauth_callback_target(target: &str, expected_state: &str) -> Result<String, String> {
    let callback = Url::parse(&format!("http://localhost{target}"))
        .map_err(|error| format!("analisar retorno OAuth: {error}"))?;
    if callback.path() != "/oauth2callback" {
        return Err("caminho de retorno OAuth inesperado".into());
    }
    let query: std::collections::HashMap<String, String> =
        callback.query_pairs().into_owned().collect();
    if query.get("state").map(String::as_str) != Some(expected_state) {
        return Err("estado OAuth inválido; autorização rejeitada.".into());
    }
    if let Some(error) = query.get("error") {
        return Err(format!("autorização Google não concluída: {error}"));
    }
    query
        .get("code")
        .cloned()
        .ok_or_else(|| "retorno OAuth não contém código de autorização".into())
}

fn write_oauth_response(stream: &mut TcpStream, success: bool) {
    let (status, message) = if success {
        (
            "200 OK",
            "Autorização concluída. Você pode fechar esta janela e voltar ao app.",
        )
    } else {
        (
            "400 Bad Request",
            "Não foi possível concluir a autorização. Volte ao app para ver o erro.",
        )
    };
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Notas</title><p>{message}</p>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

fn credential_entry(account: &str) -> Result<Entry, String> {
    Entry::new(CREDENTIAL_SERVICE, account)
        .map_err(|error| format!("abrir armazenamento seguro do Windows: {error}"))
}

fn read_credential(account: &str) -> Result<Option<String>, String> {
    let entry = credential_entry(account)?;
    match entry.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(format!("ler credencial Google protegida: {error}")),
    }
}

fn write_credential(account: &str, value: &str) -> Result<(), String> {
    credential_entry(account)?
        .set_password(value)
        .map_err(|error| format!("salvar credencial Google protegida: {error}"))
}

fn delete_credential(account: &str) -> Result<(), String> {
    let entry = credential_entry(account)?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("remover credencial Google protegida: {error}")),
    }
}

fn revoke_credentials() -> Result<(), String> {
    let refresh_token = read_credential(REFRESH_TOKEN_ACCOUNT)?;
    delete_credential(REFRESH_TOKEN_ACCOUNT)?;
    delete_credential(CLIENT_SECRET_ACCOUNT)?;
    if let Some(refresh_token) = refresh_token {
        let response = build_http_client()?
            .post("https://oauth2.googleapis.com/revoke")
            .form(&[("token", refresh_token)])
            .send()
            .map_err(|error| format!("revogar autorização Google: {error}"))?;
        if !response.status().is_success() {
            return Err(response_error(response, "revogar autorização Google"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_scope_is_limited_to_files_created_by_this_app() {
        assert_eq!(
            GOOGLE_SCOPE,
            "https://www.googleapis.com/auth/drive.file"
        );
    }

    #[test]
    fn callback_requires_matching_state_and_code() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let sender = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .write_all(
                    b"GET /oauth2callback?state=expected&code=sample HTTP/1.1\r\nHost: localhost\r\n\r\n",
                )
                .unwrap();
        });
        let mut stream = TcpStream::connect(address).unwrap();
        assert_eq!(
            read_oauth_callback(&mut stream, "expected").unwrap(),
            "sample"
        );
        sender.join().unwrap();
        assert!(parse_oauth_callback_target(
            "/oauth2callback?state=wrong&code=sample",
            "expected"
        )
        .is_err());
    }
}
