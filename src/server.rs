use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use arboard::Clipboard;
use image::{ImageBuffer, ImageFormat, Rgba};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Cursor, net::SocketAddr, sync::Arc, thread, time::Duration};
use tower_http::cors::CorsLayer;
use uuid::Uuid;

use crate::{
    ocr::recognize_text,
    store::{Image, Note, Store},
    summary::summarize_ocr_text,
};

#[derive(Clone)]
struct AppState {
    store: Arc<Store>,
}

#[derive(Debug, Deserialize)]
struct CaptureRequest {
    data_url: String,
    name: Option<String>,
}

#[derive(Debug, Serialize)]
struct CaptureResponse {
    image: Image,
}

#[derive(Debug, Serialize)]
struct ApiError {
    error: String,
}

#[derive(Debug, Serialize)]
struct OcrResponse {
    title: String,
    summary: String,
    recognized: bool,
    text: String,
}

pub fn run() {
    let runtime = tokio::runtime::Runtime::new().expect("failed to create async runtime");
    runtime.block_on(async {
        if let Err(error) = serve().await {
            eprintln!("server error: {error}");
        }
    });
}

async fn serve() -> Result<(), std::io::Error> {
    let data_dir = directories::BaseDirs::new()
        .map(|dirs| dirs.config_dir().join("Notas"))
        .unwrap_or_else(|| std::env::temp_dir().join("Notas"));
    let store = Store::new(data_dir).map_err(|error| std::io::Error::other(error))?;
    store
        .prune_images()
        .map_err(|error| std::io::Error::other(error))?;
    let state = Arc::new(AppState {
        store: Arc::new(store),
    });
    {
        let store = state.store.clone();
        thread::spawn(move || watch_clipboard(store));
    }

    let app = Router::new()
        .route("/", get(index))
        .route("/api/notes", get(load_notes).put(save_notes))
        .route("/api/captures", axum::routing::post(create_capture))
        .route("/api/images/{file}", get(load_image))
        .route("/api/ocr/{file}", get(run_ocr))
        .with_state(state)
        .layer(CorsLayer::permissive());

    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3000);
    let address = SocketAddr::from(([127, 0, 0, 1], port));

    println!("Notas web running at http://127.0.0.1:{port}");
    axum::serve(tokio::net::TcpListener::bind(address).await?, app).await
}

async fn index() -> Html<&'static str> {
    Html(include_str!("web/index.html"))
}

fn watch_clipboard(store: Arc<Store>) {
    let mut clipboard = match Clipboard::new() {
        Ok(clipboard) => clipboard,
        Err(_) => return,
    };
    let mut last_hash: Option<[u8; 32]> = None;
    let mut report = false;

    loop {
        let current = match clipboard.get_image() {
            Ok(image) => encode_clipboard_image(
                image.width,
                image.height,
                image.bytes.into_owned(),
            )
            .ok(),
            Err(_) => None,
        };

        if let Some(png) = current {
            let hash: [u8; 32] = Sha256::digest(&png).into();
            if report && last_hash != Some(hash) {
                if let Ok(file) = store.save_image(&png, ".png") {
                    match store.load_notes() {
                        Ok(mut notes) => {
                            if notes.iter().any(|note| {
                                note.images.iter().any(|image| image.file == file)
                            }) {
                                last_hash = Some(hash);
                                thread::sleep(Duration::from_millis(800));
                                continue;
                            }

                            let now = Utc::now();
                            let timestamp = now.to_rfc3339();
                            let date = now.format("%d/%m %H:%M").to_string();
                            let summary_status = "Lendo texto do print localmente…".to_string();
                            let note = Note {
                                id: Uuid::new_v4().to_string(),
                                title: format!("Captura de tela - {date}"),
                                summary: String::new(),
                                summary_status,
                                body: String::new(),
                                images: vec![Image {
                                    id: Uuid::new_v4().to_string(),
                                    name: format!("captura-{date}"),
                                    file: file.clone(),
                                }],
                                created_at: timestamp.clone(),
                                updated_at: timestamp,
                            };
                            notes.insert(0, note);

                            if let Ok(path) = store.image_path(&file) {
                                if let Ok(text) = recognize_text(&path) {
                                    let summary = summarize_ocr_text(&text);
                                    if let Some(first) = notes.first_mut() {
                                        if !summary.title.is_empty() {
                                            first.title = summary.title;
                                        }
                                        first.summary = summary.summary;
                                        first.summary_status = if summary.recognized {
                                            String::new()
                                        } else {
                                            "Nenhum texto legível identificado".to_string()
                                        };
                                        first.updated_at = Utc::now().to_rfc3339();
                                    }
                                }
                            }
                            let _ = store.save_notes(&notes);
                        }
                        Err(_) => {}
                    }
                }
            }
            last_hash = Some(hash);
        } else {
            last_hash = None;
        }
        report = true;
        thread::sleep(Duration::from_millis(800));
    }
}

fn encode_clipboard_image(
    width: usize,
    height: usize,
    pixels: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let width = u32::try_from(width).map_err(|error| error.to_string())?;
    let height = u32::try_from(height).map_err(|error| error.to_string())?;
    let image: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(width, height, pixels)
        .ok_or_else(|| "formato de imagem da área de transferência inválido".to_owned())?;
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|error| format!("codificar captura: {error}"))?;
    Ok(output.into_inner())
}

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(ApiError { error: message.into() })).into_response()
}

async fn load_notes(State(state): State<Arc<AppState>>) -> Response {
    match state.store.load_notes() {
        Ok(notes) => (StatusCode::OK, Json(notes)).into_response(),
        Err(message) => error(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

async fn save_notes(
    State(state): State<Arc<AppState>>,
    Json(notes): Json<Vec<Note>>,
) -> Response {
    match state.store.save_notes(&notes) {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response(),
        Err(message) => error(StatusCode::BAD_REQUEST, message),
    }
}

async fn create_capture(
    State(state): State<Arc<AppState>>,
    Json(request): Json<CaptureRequest>,
) -> Response {
    let (prefix, encoded) = request
        .data_url
        .split_once(',')
        .unwrap_or(("", request.data_url.as_str()));
    let extension = if prefix.contains("jpeg") || prefix.contains("jpg") {
        ".jpg"
    } else if prefix.contains("webp") {
        ".webp"
    } else if prefix.contains("bmp") {
        ".bmp"
    } else {
        ".png"
    };
    let data = match STANDARD.decode(encoded) {
        Ok(data) => data,
        Err(_) => return error(StatusCode::BAD_REQUEST, "captura em formato inválido"),
    };
    let file = match state.store.save_image(&data, extension) {
        Ok(file) => file,
        Err(message) => return error(StatusCode::BAD_REQUEST, message),
    };
    let name = request
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| format!("Captura {}", Utc::now().format("%d/%m %H:%M")));
    let image = Image {
        id: Uuid::new_v4().to_string(),
        name,
        file,
    };
    (StatusCode::CREATED, Json(CaptureResponse { image })).into_response()
}

async fn load_image(
    State(state): State<Arc<AppState>>,
    Path(file): Path<String>,
) -> Response {
    let path = match state.store.image_path(&file) {
        Ok(path) => path,
        Err(message) => return error(StatusCode::NOT_FOUND, message),
    };
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(io_error) => return error(StatusCode::INTERNAL_SERVER_ERROR, io_error.to_string()),
    };
    let content_type = if file.ends_with(".jpg") {
        "image/jpeg"
    } else if file.ends_with(".webp") {
        "image/webp"
    } else if file.ends_with(".bmp") {
        "image/bmp"
    } else {
        "image/png"
    };
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, content_type)],
        data,
    )
        .into_response()
}

async fn run_ocr(
    State(state): State<Arc<AppState>>,
    Path(file): Path<String>,
) -> Response {
    let path = match state.store.image_path(&file) {
        Ok(path) => path,
        Err(message) => return error(StatusCode::NOT_FOUND, message),
    };
    match recognize_text(&path) {
        Ok(text) => {
            let summary = summarize_ocr_text(&text);
            (
                StatusCode::OK,
                Json(OcrResponse {
                    title: summary.title,
                    summary: summary.summary,
                    recognized: summary.recognized,
                    text,
                }),
            )
                .into_response()
        }
        Err(message) => error(StatusCode::UNPROCESSABLE_ENTITY, message),
    }
}
