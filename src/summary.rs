use serde::Serialize;
use std::collections::HashSet;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OcrSummary {
    pub title: String,
    pub summary: String,
    pub details: String,
    pub recognized: bool,
}

const NO_READABLE_TEXT: &str = "Nenhum texto legível foi identificado no print.";
const IGNORED_LINES: &[&str] = &[
    "file",
    "edit",
    "view",
    "history",
    "bookmarks",
    "downloads",
    "window",
    "help",
    "arquivo",
    "editar",
    "exibir",
    "histórico",
    "favoritos",
    "janela",
    "ajuda",
    "configurações",
    "menu",
    "home",
    "back",
    "forward",
    "voltar",
    "avançar",
    "pesquisar",
];

pub fn summarize_ocr_text(text: &str) -> OcrSummary {
    let mut seen = HashSet::new();
    let lines: Vec<String> = text
        .lines()
        .map(clean_line)
        .filter(|line| is_meaningful(line))
        .filter(|line| seen.insert(line.clone()))
        .collect();

    if lines.is_empty() {
        return OcrSummary {
            title: String::new(),
            summary: NO_READABLE_TEXT.to_owned(),
            details: String::new(),
            recognized: false,
        };
    }

    let details = truncate_chars(&lines.join("\n"), 5000);
    let title = lines
        .iter()
        .find(|line| line.chars().count() <= 90)
        .unwrap_or(&lines[0]);
    let summary_lines: Vec<&str> = lines
        .iter()
        .filter(|line| *line != title && line.chars().count() >= 16)
        .take(3)
        .map(String::as_str)
        .collect();
    let summary = if summary_lines.is_empty() {
        format!("Texto identificado: {title}")
    } else {
        summary_lines.join(" · ")
    };

    OcrSummary {
        title: truncate_chars(title, 120),
        summary: truncate_chars(&summary, 320),
        details,
        recognized: true,
    }
}

fn clean_line(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .trim_start_matches(|c: char| c.is_whitespace() || "•*#>|-".contains(c))
        .trim()
        .to_owned()
}

fn is_meaningful(line: &str) -> bool {
    let total = line.chars().count();
    if total < 4 {
        return false;
    }
    let letters = line.chars().filter(|c| c.is_alphanumeric()).count();
    if letters as f64 / total as f64 <= 0.45 {
        return false;
    }
    !IGNORED_LINES
        .iter()
        .any(|ignored| line.to_lowercase() == *ignored)
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_text_and_filters_menu_items() {
        let result = summarize_ocr_text(
            "Arquivo\r\nEditar\r\n  • Plano  de   lançamento\r\nPlano de lançamento\r\n- Reunião com o time de produto amanhã",
        );
        assert_eq!(result.title, "Plano de lançamento");
        assert_eq!(result.summary, "Reunião com o time de produto amanhã");
        assert_eq!(
            result.details,
            "Plano de lançamento\nReunião com o time de produto amanhã"
        );
        assert!(result.recognized);
    }

    #[test]
    fn returns_fallback_for_unreadable_text() {
        let result = summarize_ocr_text("--- | ===");
        assert!(!result.recognized);
        assert!(result.title.is_empty());
        assert_eq!(result.summary, NO_READABLE_TEXT);
        assert!(result.details.is_empty());
    }

    #[test]
    fn uses_title_as_summary_when_no_other_long_line_exists() {
        assert_eq!(
            summarize_ocr_text("Olá mundo").summary,
            "Texto identificado: Olá mundo"
        );
    }

    #[test]
    fn truncates_by_unicode_characters() {
        assert_eq!(summarize_ocr_text(&"ç".repeat(200)).title.chars().count(), 120);
    }
}

