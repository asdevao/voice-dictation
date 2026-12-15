//! File export helpers.
//!
//! Currently holds the Word (`.docx`) export of history records. The document is
//! assembled from OOXML parts and packaged as a zip archive, so no Word
//! installation or external tool is needed.

use std::fs::File;
use std::io::{Seek, Write};
use std::path::Path;

use chrono::{Local, TimeZone};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::error::{AppError, AppResult};
use crate::types::{HistoryItem, HistoryStatus, Mode, UiLanguage};

const PART_CONTENT_TYPES: &str = "[Content_Types].xml";
const PART_PACKAGE_RELS: &str = "_rels/.rels";
const PART_DOCUMENT: &str = "word/document.xml";
const PART_DOCUMENT_RELS: &str = "word/_rels/document.xml.rels";
const PART_STYLES: &str = "word/styles.xml";
const PART_CORE: &str = "docProps/core.xml";
const PART_APP: &str = "docProps/app.xml";

const XML_HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

const CONTENT_TYPES_XML: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>
<Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>
</Types>"#;

const PACKAGE_RELS_XML: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/>
</Relationships>"#;

const DOCUMENT_RELS_XML: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;

const STYLES_XML: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults>
<w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Microsoft YaHei"/><w:sz w:val="22"/></w:rPr></w:rPrDefault>
<w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="300" w:lineRule="auto"/></w:pPr></w:pPrDefault>
</w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:spacing w:after="120"/></w:pPr><w:rPr><w:b/><w:sz w:val="40"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="320" w:after="100"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="26"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Label"><w:name w:val="Label"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:before="60" w:after="20"/></w:pPr><w:rPr><w:b/><w:sz w:val="20"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Body"><w:name w:val="Body"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="60"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="40"/></w:pPr><w:rPr><w:color w:val="666666"/><w:sz w:val="18"/></w:rPr></w:style>
</w:styles>"#;

const APP_XML: &str = r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><Application>VoiceDictation</Application></Properties>"#;

/// User visible copy of the exported document.
struct ExportCopy {
    title: &'static str,
    generated: &'static str,
    count: &'static str,
    dictate: &'static str,
    translate: &'static str,
    source: &'static str,
    result: &'static str,
    duration: &'static str,
    app: &'static str,
    failed: &'static str,
    colon: &'static str,
}

fn export_copy(lang: UiLanguage) -> ExportCopy {
    match lang {
        UiLanguage::Zh => ExportCopy {
            title: "语音听写历史记录",
            generated: "导出时间",
            count: "共 {count} 条记录",
            dictate: "语音口述",
            translate: "语音翻译",
            source: "原文",
            result: "结果",
            duration: "时长",
            app: "来源应用",
            failed: "此记录处理失败，仅保留识别原文。",
            colon: "：",
        },
        UiLanguage::En => ExportCopy {
            title: "VoiceDictation History",
            generated: "Exported",
            count: "{count} record(s)",
            dictate: "Dictation",
            translate: "Translation",
            source: "Source",
            result: "Result",
            duration: "Duration",
            app: "Application",
            failed: "This record failed to process; only the recognized text was kept.",
            colon: ": ",
        },
    }
}

/// Escapes text for an XML text node or attribute value and removes characters
/// that XML 1.0 does not allow.
pub fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\u{FFFE}' | '\u{FFFF}' => {}
            control if (control as u32) < 0x20 && !matches!(control, '\t' | '\n' | '\r') => {}
            allowed => out.push(allowed),
        }
    }
    out
}

/// Builds one paragraph. Line breaks inside `text` become `<w:br/>` runs.
fn paragraph(text: &str, style: &str) -> String {
    let mut out = String::from("<w:p><w:pPr><w:pStyle w:val=\"");
    out.push_str(style);
    out.push_str("\"/></w:pPr>");
    let mut first = true;
    for line in text.split('\n') {
        if !first {
            out.push_str("<w:r><w:br/></w:r>");
        }
        first = false;
        out.push_str("<w:r><w:t xml:space=\"preserve\">");
        out.push_str(&escape_xml(line.trim_end_matches('\r')));
        out.push_str("</w:t></w:r>");
    }
    out.push_str("</w:p>");
    out
}

fn labelled(copy: &ExportCopy, label: &str, value: &str) -> String {
    format!("{label}{}{value}", copy.colon)
}

/// Formats a duration in milliseconds as `m:ss` or `h:mm:ss`.
fn format_duration(duration_ms: i64) -> String {
    let total_seconds = duration_ms.max(0) / 1000;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn format_timestamp(ts_ms: i64) -> String {
    match Local.timestamp_millis_opt(ts_ms).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => String::new(),
    }
}

/// Returns the records from oldest to newest (the identifier breaks ties).
fn ordered_items(items: &[HistoryItem]) -> Vec<HistoryItem> {
    let mut ordered: Vec<HistoryItem> = items.to_vec();
    ordered.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    ordered
}

/// Builds the UTF-8 `word/document.xml` part for `items`.
/// The records are listed from oldest to newest whatever order they are given in.
pub fn build_document_xml(items: &[HistoryItem], lang: UiLanguage) -> String {
    let copy = export_copy(lang);
    let ordered = ordered_items(items);
    let items = ordered.as_slice();
    let mut body = String::new();
    body.push_str(&paragraph(copy.title, "Title"));
    body.push_str(&paragraph(
        &format!(
            "{}{}{}    {}",
            copy.generated,
            copy.colon,
            Local::now().format("%Y-%m-%d %H:%M:%S"),
            copy.count.replace("{count}", &items.len().to_string())
        ),
        "Caption",
    ));

    for (index, item) in items.iter().enumerate() {
        let mode_label = match item.mode {
            Mode::Dictate => copy.dictate,
            Mode::Translate => copy.translate,
        };
        let language = item
            .target_language
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(|value| format!(" \u{2192} {value}"))
            .unwrap_or_default();
        body.push_str(&paragraph(
            &format!(
                "{}. {mode_label}{language} \u{00b7} {}",
                index + 1,
                format_timestamp(item.created_at)
            ),
            "Heading1",
        ));
        body.push_str(&paragraph(
            &labelled(&copy, copy.source, item.source_text.trim()),
            "Body",
        ));
        let result = item.result_text.trim();
        if !result.is_empty() && result != item.source_text.trim() {
            body.push_str(&paragraph(&labelled(&copy, copy.result, result), "Body"));
        }
        let mut meta = Vec::new();
        meta.push(labelled(
            &copy,
            copy.duration,
            &format_duration(item.duration_ms),
        ));
        if let Some(app_name) = item
            .app_name
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            meta.push(labelled(&copy, copy.app, app_name));
        }
        body.push_str(&paragraph(&meta.join("    "), "Caption"));
        if item.status == HistoryStatus::Failed {
            body.push_str(&paragraph(copy.failed, "Caption"));
        }
    }

    format!(
        "{XML_HEADER}<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    )
}

fn core_properties_xml(title: &str, now_utc: &str) -> String {
    format!(
        "{XML_HEADER}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dc:creator>VoiceDictation</dc:creator><cp:lastModifiedBy>VoiceDictation</cp:lastModifiedBy><dcterms:created xsi:type=\"dcterms:W3CDTF\">{now_utc}</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{now_utc}</dcterms:modified></cp:coreProperties>",
        escape_xml(title)
    )
}

/// Writes the OOXML package to `writer`.
fn write_package<W: Write + Seek>(
    writer: W,
    document_xml: &str,
    title: &str,
    now_utc: &str,
) -> AppResult<()> {
    let mut zip = ZipWriter::new(writer);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let parts: [(&str, &str); 7] = [
        (PART_CONTENT_TYPES, CONTENT_TYPES_XML),
        (PART_PACKAGE_RELS, PACKAGE_RELS_XML),
        (PART_DOCUMENT, document_xml),
        (PART_DOCUMENT_RELS, DOCUMENT_RELS_XML),
        (PART_STYLES, STYLES_XML),
        (PART_CORE, &core_properties_xml(title, now_utc)),
        (PART_APP, APP_XML),
    ];
    for (name, content) in parts {
        zip.start_file(name, options).map_err(|err| {
            AppError::io(format!(
                "Failed to write the Word document part {name}: {err}"
            ))
        })?;
        zip.write_all(content.as_bytes()).map_err(|err| {
            AppError::io(format!(
                "Failed to write the Word document part {name}: {err}"
            ))
        })?;
    }
    zip.finish()
        .map_err(|err| AppError::io(format!("Failed to finalize the Word document: {err}")))?;
    Ok(())
}

/// Writes `items` as a Word document to `output_path` (overwriting an existing file).
///
/// The records are written from oldest to newest.
pub fn generate_history_docx(
    items: &[HistoryItem],
    lang: UiLanguage,
    output_path: &Path,
) -> AppResult<()> {
    if items.is_empty() {
        return Err(AppError::invalid_arg(
            "Select at least one history record to export",
        ));
    }
    let document_xml = build_document_xml(items, lang);
    let now_utc = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let title = export_copy(lang).title;

    let file = File::create(output_path)
        .map_err(|err| AppError::io(format!("Failed to create the Word document: {err}")))?;
    write_package(file, &document_xml, title, &now_utc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::create_test_temp_dir;
    use std::fs;
    use std::io::Read;

    fn sample_item(
        id: &str,
        created_at: i64,
        mode: Mode,
        source: &str,
        result: &str,
    ) -> HistoryItem {
        HistoryItem {
            id: id.to_string(),
            created_at,
            mode,
            source_text: source.to_string(),
            result_text: result.to_string(),
            target_language: None,
            context_text: None,
            app_name: Some("Notes <App>".to_string()),
            duration_ms: 61_500,
            char_count: result.chars().count() as i64,
            polish_applied: false,
            status: HistoryStatus::Success,
            failure_code: None,
            failure_retryable: false,
            has_audio: false,
            audio_save_failed: false,
        }
    }

    #[test]
    fn escape_xml_replaces_markup_and_drops_control_characters() {
        assert_eq!(
            escape_xml("a & b <tag> \"q\" 's'"),
            "a &amp; b &lt;tag&gt; &quot;q&quot; &apos;s&apos;"
        );
        assert_eq!(escape_xml("line1\u{0001}line2\u{0007}"), "line1line2");
        assert_eq!(escape_xml("tab\tnl\n"), "tab\tnl\n");
    }

    #[test]
    fn document_lists_records_from_oldest_to_newest_with_escaped_text() {
        let items = [
            sample_item("b", 2_000, Mode::Translate, "你好 & world", "Hello & world"),
            sample_item("a", 1_000, Mode::Dictate, "第一段", "第一段。"),
        ];
        let xml = build_document_xml(&items, UiLanguage::En);
        let first = xml.find("1. Dictation").expect("dictation record");
        let second = xml.find("2. Translation").expect("translation record");
        assert!(first < second, "records must be ordered oldest to newest");
        // The value sits in its own text run after the label and the colon.
        assert!(xml.contains("你好 &amp; world</w:t>"));
        assert!(xml.contains("Hello &amp; world"));
        assert!(xml.contains("1:01"));
        assert!(xml.contains("Notes &lt;App&gt;"));
        assert!(!xml.contains("<tag>"));
        assert!(xml.starts_with(XML_HEADER));
        assert!(xml.ends_with("</w:document>"));
    }

    #[test]
    fn failed_record_keeps_its_notice_and_skips_identical_result() {
        let mut item = sample_item("a", 1_000, Mode::Translate, "原文", "原文");
        item.status = HistoryStatus::Failed;
        item.failure_code = Some("translateFailed".to_string());
        item.target_language = Some("en".to_string());
        let xml = build_document_xml(&[item], UiLanguage::Zh);
        assert!(xml.contains("此记录处理失败"));
        assert!(
            xml.contains("语音翻译 \u{2192} en"),
            "mode and target language"
        );
        // Label, source text and the failure notice each contain the word.
        assert_eq!(
            xml.matches("原文").count(),
            3,
            "label + source text + failure notice"
        );
        assert!(
            !xml.contains(&labelled(&export_copy(UiLanguage::Zh), "结果", "原文")),
            "a result identical to the source is not repeated"
        );
    }

    #[test]
    fn generated_docx_is_a_valid_zip_with_escaped_parts() {
        let dir = create_test_temp_dir("voicedictation-docx");
        let path = dir.join("history.docx");
        let items = [sample_item(
            "a",
            1_000,
            Mode::Dictate,
            "Tom & Jerry <b>\"quoted\"</b>",
            "Tom & Jerry.",
        )];
        generate_history_docx(&items, UiLanguage::En, &path).expect("docx written");

        let file = File::open(&path).expect("docx exists");
        let mut archive = zip::ZipArchive::new(file).expect("valid zip archive");
        let mut names: Vec<String> = archive.file_names().map(str::to_string).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "[Content_Types].xml",
                "_rels/.rels",
                "docProps/app.xml",
                "docProps/core.xml",
                "word/_rels/document.xml.rels",
                "word/document.xml",
                "word/styles.xml",
            ]
        );

        let mut read = |name: &str| -> String {
            let mut entry = archive.by_name(name).expect("part exists");
            let mut content = String::new();
            entry.read_to_string(&mut content).expect("utf-8 xml");
            content
        };
        let content_types = read("[Content_Types].xml");
        assert!(content_types.contains("wordprocessingml.document.main+xml"));
        let rels = read("_rels/.rels");
        assert!(rels.contains("Target=\"word/document.xml\""));
        let document = read("word/document.xml");
        assert!(document.contains("Tom &amp; Jerry &lt;b&gt;&quot;quoted&quot;&lt;/b&gt;"));
        assert!(!document.contains("<b>"));
        assert!(document.contains("Tom &amp; Jerry."));
        assert!(read("word/styles.xml").contains("w:styles"));

        drop(archive);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_selection_is_rejected() {
        let dir = create_test_temp_dir("voicedictation-docx-empty");
        let result = generate_history_docx(&[], UiLanguage::En, &dir.join("x.docx"));
        assert!(matches!(result, Err(AppError { .. })));
        assert!(!dir.join("x.docx").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn duration_formats_minutes_and_hours() {
        assert_eq!(format_duration(0), "0:00");
        assert_eq!(format_duration(61_500), "1:01");
        assert_eq!(format_duration(3_725_000), "1h 02m 05s");
        assert_eq!(format_duration(10_925_000), "3h 02m 05s");
        assert_eq!(format_duration(-5), "0:00");
    }
}
