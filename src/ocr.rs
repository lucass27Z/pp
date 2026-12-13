use base64::{engine::general_purpose::STANDARD, Engine};
use std::path::Path;

#[cfg(windows)]
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::Duration,
};
#[cfg(windows)]
use wait_timeout::ChildExt;

#[cfg(windows)]
pub fn recognize_text(image_path: &Path) -> Result<String, String> {
    use std::os::windows::process::CommandExt;

    let image_path = image_path
        .canonicalize()
        .map_err(|error| format!("localizar imagem para OCR: {error}"))?;
    let image_path = image_path
        .to_str()
        .ok_or_else(|| "caminho da imagem não pode ser convertido para texto".to_owned())?;
    let image_path = strip_extended_windows_prefix(image_path);
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encode_powershell(OCR_SCRIPT),
        ])
        .env("NOTAS_OCR_IMAGE", image_path)
        .creation_flags(0x08000000)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("iniciar OCR do Windows: {error}"))?;

    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let stdout_reader = thread::spawn(move || read_child_output(stdout));
    let stderr_reader = thread::spawn(move || read_child_output(stderr));
    let status = match child.wait_timeout(Duration::from_secs(90)) {
        Ok(Some(status)) => status,
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err("o OCR demorou demais para responder".into());
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err(format!("aguardar OCR do Windows: {error}"));
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| "falha ao ler a saída do OCR".to_owned())?
        .map_err(|error| format!("ler saída do OCR: {error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "falha ao ler os erros do OCR".to_owned())?
        .map_err(|error| format!("ler erros do OCR: {error}"))?;
    if !status.success() {
        let message = String::from_utf8_lossy(&stderr).trim().to_owned();
        return Err(if message.is_empty() {
            format!("OCR do Windows falhou: {status}")
        } else {
            format!("OCR do Windows falhou: {message}")
        });
    }
    Ok(String::from_utf8_lossy(&stdout).replace("\r\n", "\n"))
}

#[cfg(windows)]
fn read_child_output(mut stream: impl Read + Send + 'static) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::new();
    stream.read_to_end(&mut output)?;
    Ok(output)
}

#[cfg(not(windows))]
pub fn recognize_text(_image_path: &Path) -> Result<String, String> {
    Err("o OCR local está disponível apenas no Windows".into())
}

fn encode_powershell(script: &str) -> String {
    let bytes: Vec<u8> = script
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    STANDARD.encode(bytes)
}

fn strip_extended_windows_prefix(path: &str) -> String {
    if let Some(unc_path) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc_path}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
    }
}

const OCR_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
try {
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  $extensionType = [System.WindowsRuntimeSystemExtensions]
  $asTaskGeneric = ($extensionType.GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
  })[0]
  function Await($op, [Type]$type) {
    $task = $asTaskGeneric.MakeGenericMethod($type).Invoke($null, @($op))
    $task.Wait(-1) | Out-Null
    $task.Result
  }
  [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime] | Out-Null
  [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType = WindowsRuntime] | Out-Null
  [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics, ContentType = WindowsRuntime] | Out-Null
  [Windows.Globalization.Language, Windows.Globalization, ContentType = WindowsRuntime] | Out-Null

  $engine = $null
  foreach ($tag in @('pt-BR', 'pt-PT', 'en-US')) {
    $lang = New-Object Windows.Globalization.Language $tag
    if ([Windows.Media.Ocr.OcrEngine]::IsLanguageSupported($lang)) {
      $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($lang)
      break
    }
  }
  if (-not $engine) { $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages() }
  if (-not $engine) { throw 'Nenhum idioma de OCR está instalado no Windows.' }

  $file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($env:NOTAS_OCR_IMAGE)) ([Windows.Storage.StorageFile])
  $stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
  try {
    $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $max = [Windows.Media.Ocr.OcrEngine]::MaxImageDimension
    $w = $decoder.PixelWidth; $h = $decoder.PixelHeight
    if ($w -gt $max -or $h -gt $max) {
      $scale = [Math]::Min($max / $w, $max / $h)
      $transform = New-Object Windows.Graphics.Imaging.BitmapTransform
      $transform.ScaledWidth = [uint32][Math]::Floor($w * $scale)
      $transform.ScaledHeight = [uint32][Math]::Floor($h * $scale)
      $bitmap = Await ($decoder.GetSoftwareBitmapAsync(
        [Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8,
        [Windows.Graphics.Imaging.BitmapAlphaMode]::Premultiplied,
        $transform,
        [Windows.Graphics.Imaging.ExifOrientationMode]::IgnoreExifOrientation,
        [Windows.Graphics.Imaging.ColorManagementMode]::DoNotColorManage)) ([Windows.Graphics.Imaging.SoftwareBitmap])
    } else {
      $bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
    }
    $result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
    foreach ($line in $result.Lines) { [Console]::Out.WriteLine($line.Text) }
  } finally {
    $stream.Dispose()
  }
} catch {
  [Console]::Error.WriteLine($_.Exception.Message)
  exit 1
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_command_is_utf16le_base64() {
        assert_eq!(
            STANDARD.decode(encode_powershell("A")).unwrap(),
            vec![b'A', 0]
        );
    }

    #[test]
    fn removes_extended_windows_path_prefix() {
        assert_eq!(
            strip_extended_windows_prefix(r"\\?\C:\Users\me\capture.png"),
            r"C:\Users\me\capture.png"
        );
        assert_eq!(
            strip_extended_windows_prefix(r"\\?\UNC\server\share\capture.png"),
            r"\\server\share\capture.png"
        );
    }
}
