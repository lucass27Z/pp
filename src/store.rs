use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};
use uuid::Uuid;

const MAX_IMAGE_BYTES: usize = 40 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub summary_status: String,
    pub body: String,
    #[serde(default)]
    pub images: Vec<Image>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Image {
    pub id: String,
    pub name: String,
    pub file: String,
    #[serde(default)]
    pub drive_file_ids: HashMap<String, String>,
}

pub struct Store {
    dir: PathBuf,
    images_dir: PathBuf,
    lock: Mutex<()>,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Result<Self, String> {
        let dir = dir.into();
        let images_dir = dir.join("images");
        fs::create_dir_all(&images_dir)
            .map_err(|error| format!("criar pasta de dados: {error}"))?;
        Ok(Self {
            dir,
            images_dir,
            lock: Mutex::new(()),
        })
    }

    fn notes_path(&self) -> PathBuf {
        self.dir.join("notes.json")
    }

    pub fn load_notes(&self) -> Result<Vec<Note>, String> {
        let _guard = self.lock.lock().unwrap_or_else(|error| error.into_inner());
        self.load_notes_locked()
    }

    fn load_notes_locked(&self) -> Result<Vec<Note>, String> {
        let data = match fs::read(self.notes_path()) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("ler notas: {error}")),
        };
        serde_json::from_slice(&data).map_err(|error| format!("notas corrompidas: {error}"))
    }

    pub fn save_notes(&self, notes: &[Note]) -> Result<(), String> {
        for note in notes {
            for image in &note.images {
                if !valid_image_name(&image.file) {
                    return Err(format!("imagem inválida na nota {:?}", note.id));
                }
            }
        }
        let data = serde_json::to_vec(notes).map_err(|error| error.to_string())?;
        let _guard = self.lock.lock().unwrap_or_else(|error| error.into_inner());
        write_file_atomic(&self.notes_path(), &data)
            .map_err(|error| format!("salvar notas: {error}"))
    }

    pub fn save_image(&self, data: &[u8], extension: &str) -> Result<String, String> {
        if data.is_empty() || data.len() > MAX_IMAGE_BYTES {
            return Err("a captura está vazia ou excede o limite de 40 MB".to_owned());
        }
        if ![".png", ".jpg", ".webp", ".bmp"].contains(&extension) {
            return Err("formato de imagem não suportado".to_owned());
        }
        let hash = Sha256::digest(data);
        let file = format!("{}{}", to_lower_hex(&hash), extension);
        let path = self.images_dir.join(&file);
        let _guard = self.lock.lock().unwrap_or_else(|error| error.into_inner());
        if path.exists() {
            return Ok(file);
        }
        write_file_atomic(&path, data).map_err(|error| format!("salvar imagem: {error}"))?;
        Ok(file)
    }

    pub fn image_path(&self, file: &str) -> Result<PathBuf, String> {
        if !valid_image_name(file) {
            return Err("nome de imagem inválido".to_owned());
        }
        let path = self.images_dir.join(file);
        if !path.is_file() {
            return Err("imagem não encontrada".to_owned());
        }
        Ok(path)
    }

    pub fn prune_images(&self) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap_or_else(|error| error.into_inner());
        let notes = self.load_notes_locked()?;
        let used: std::collections::HashSet<&str> = notes
            .iter()
            .flat_map(|note| note.images.iter().map(|image| image.file.as_str()))
            .collect();
        let entries = fs::read_dir(&self.images_dir)
            .map_err(|error| format!("listar imagens: {error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("listar imagens: {error}"))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(true)
                || used.contains(name)
                || !valid_image_name(name)
            {
                continue;
            }
            let _ = fs::remove_file(entry.path());
        }
        Ok(())
    }
}

fn valid_image_name(file: &str) -> bool {
    let Some((hash, extension)) = file.rsplit_once('.') else {
        return false;
    };
    hash.len() == 64
        && hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        && matches!(extension, "png" | "jpg" | "webp" | "bmp")
}

fn to_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(HEX[(byte >> 4) as usize] as char);
        result.push(HEX[(byte & 0x0f) as usize] as char);
    }
    result
}

pub(crate) fn write_file_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().expect("target files always have a parent");
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        replace_file(&temp_path, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

#[cfg(windows)]
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_store() -> Store {
        let dir = std::env::temp_dir().join(format!("notas-test-{}", Uuid::new_v4()));
        Store::new(dir).unwrap()
    }

    fn note_with_image(file: String) -> Note {
        Note {
            id: "1".into(),
            title: "Olá".into(),
            summary: String::new(),
            summary_status: String::new(),
            body: "corpo".into(),
            images: vec![Image {
                id: "i".into(),
                name: "captura".into(),
                file,
                drive_file_ids: HashMap::new(),
            }],
            created_at: "2026-12-12T00:00:00Z".into(),
            updated_at: "2026-12-12T00:00:00Z".into(),
        }
    }

    #[test]
    fn saves_and_loads_notes_and_replaces_existing_file() {
        let store = test_store();
        let file = store.save_image(b"png-bytes", ".png").unwrap();
        let mut note = note_with_image(file);
        note.images[0]
            .drive_file_ids
            .insert("folder".into(), "remote-file".into());
        store.save_notes(&[note.clone()]).unwrap();
        let mut updated = note.clone();
        updated.title = "Atualizada".into();
        store.save_notes(&[updated.clone()]).unwrap();
        assert_eq!(store.load_notes().unwrap(), vec![updated]);
        let _ = fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn rejects_path_traversal() {
        let store = test_store();
        assert!(store
            .save_notes(&[note_with_image("../../evil.png".into())])
            .is_err());
        let _ = fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn stores_by_content_hash_and_prunes_only_orphans() {
        let store = test_store();
        let kept = store.save_image(b"kept", ".png").unwrap();
        let orphan = store.save_image(b"orphan", ".png").unwrap();
        assert_eq!(kept, store.save_image(b"kept", ".png").unwrap());
        store.save_notes(&[note_with_image(kept.clone())]).unwrap();
        store.prune_images().unwrap();
        assert!(store.image_path(&kept).is_ok());
        assert!(store.image_path(&orphan).is_err());
        let _ = fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn missing_notes_file_is_empty() {
        let store = test_store();
        assert!(store.load_notes().unwrap().is_empty());
        let _ = fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn older_notes_without_drive_file_ids_still_load() {
        let store = test_store();
        let data = br#"[{"id":"n","title":"Nota","body":"","images":[{"id":"i","name":"print","file":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png"}],"createdAt":"2026-12-12T00:00:00Z","updatedAt":"2026-12-12T00:00:00Z"}]"#;
        fs::write(store.notes_path(), data).unwrap();
        let notes = store.load_notes().unwrap();
        assert!(notes[0].images[0].drive_file_ids.is_empty());
        let _ = fs::remove_dir_all(&store.dir);
    }
}

