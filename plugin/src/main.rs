use arboard::Clipboard;
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageBuffer, ImageFormat, Rgba};
use reqwest::blocking::Client;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    io::Cursor,
    process::Command,
    thread,
    time::Duration,
};

#[derive(Serialize)]
struct CaptureRequest {
    #[serde(rename = "dataUrl")]
    data_url: String,
    title: String,
    summary: String,
    #[serde(rename = "ocrText")]
    ocr_text: String,
}

fn main() -> Result<(), String> {
    let api_url = std::env::var("NOTAS_API_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:3000".to_string())
        .trim_end_matches('/')
        .to_string();
    let api_token = std::env::var("NOTAS_API_TOKEN").ok();

    let mut clipboard =
        Clipboard::new().map_err(|error| format!("Área de transferência indisponível: {error}"))?;
    let mut last_hash: Option<[u8; 32]> = None;
    let mut initialized = false;
    let client = Client::new();

    println!("Plugin iniciado.");
    println!("API: {api_url}");

    loop {
        match clipboard.get_image() {
            Ok(image) => {
                if let Ok(png) = encode_png(image.width, image.height, image.bytes.into_owned()) {
                    let hash: [u8; 32] = Sha256::digest(&png).into();
                    if initialized && last_hash != Some(hash) {
                        match send_capture(&client, &api_url, api_token.as_deref(), &png) {
                            Ok(()) => println!("Captura enviada."),
                            Err(error) => eprintln!("Falha ao enviar captura: {error}"),
                        }
                    }
                    last_hash = Some(hash);
                }
            }
            Err(_) => {}
        }
        initialized = true;
        thread::sleep(Duration::from_millis(800));
    }
}

fn encode_png(
    width: usize,
    height: usize,
    pixels: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let width = u32::try_from(width).map_err(|error| error.to_string())?;
    let height = u32::try_from(height).map_err(|error| error.to_string())?;
    let image: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_raw(width, height, pixels)
            .ok_or_else(|| "Formato de imagem inválido".to_string())?;
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|error| format!("Erro ao codificar PNG: {error}"))?;
    Ok(output.into_inner())
}

fn send_capture(
    client: &Client,
    api_url: &str,
    api_token: Option<&str>,
    png: &[u8],
) -> Result<(), String> {
    let temp =
        std::env::temp_dir().join(format!("notas-capture-{}.png", chrono::Utc::now().timestamp_millis()));
    std::fs::write(&temp, png).map_err(|error| error.to_string())?;
    let ocr_text = recognize_text(&temp).unwrap_or_default();
    let _ = std::fs::remove_file(&temp);

    let title = ocr_text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Captura de tela")
        .chars()
        .take(120)
        .collect::<String>();
    let summary = ocr_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" · ");

    let request = CaptureRequest {
        data_url: format!("data:image/png;base64,{}", STANDARD.encode(png)),
        title,
        summary,
        ocr_text,
    };

    let mut builder = client
        .post(format!("{api_url}/api/captures"))
        .json(&request);
    if let Some(token) = api_token {
        builder = builder.bearer_auth(token);
    }
    let response = builder
        .send()
        .map_err(|error| format!("Erro de conexão: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("API respondeu com {}", response.status()));
    }
    Ok(())
}

fn recognize_text(path: &std::path::Path) -> Result<String, String> {
    let output = Command::new("tesseract")
        .arg(path)
        .arg("stdout")
        .args(["-l", "por+eng"])
        .output();

    match output {
        Ok(output) if output.status.success() => Ok(String::from_utf8_lossy(&output.stdout).trim().to_string()),
        Ok(output) => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        Err(error) => Err(format!("Tesseract indisponível: {error}")),
    }
}

