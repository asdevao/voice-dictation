//! OpenAI-compatible chat completion client used for text polishing and translation.
//!
//! The client only talks to the endpoint configured by the user (`settings.llm`).
//! TLS certificate verification stays enabled, the system and environment proxy settings
//! are honored, and no credential is ever logged or embedded in an error message.

use std::fmt;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::types::{LlmConfig, TestResult};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const TEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_GLOSSARY_WORDS: usize = 200;
const MAX_CONTEXT_CHARS: usize = 4000;
const MAX_ERROR_BODY_CHARS: usize = 200;

/// Prompt rules that were validated against the target model family (prompt V2).
pub const POLISH_RULES: &str =
    "你是语音输入的文字整理助手。把下面的语音识别原文整理成可以直接发送的书面文字，规则：\n\
     1. 删除语气词（嗯、呃、那个、就是、吧）和重复。\n\
     2. 说话人改口时（例如“哦不对”“说错了”“不是……是……”），只保留改口之后的说法，删除被更正的说法。";
/// Self-correction example that shows the model how a speaker's revision is handled.
pub const POLISH_EXAMPLE: &str =
    "例：原文“周三下午开会，哦不对，是周四上午，记得带电脑” → “周四上午开会，记得带电脑。”\n\
     只输出整理后的文字。";

/// A chat completion message in the OpenAI wire format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatMessage {
    pub role: &'static str,
    pub content: String,
}

impl ChatMessage {
    fn user(content: String) -> Self {
        Self {
            role: "user",
            content,
        }
    }
}

/// Typed failure of a language model request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmError {
    /// A required settings field is empty (`baseUrl`, `apiKey` or `model`).
    NotConfigured { missing: &'static str },
    /// The endpoint answered with a non-success HTTP status.
    Http { status: u16, message: String },
    /// The endpoint could not be reached at all (DNS, TCP, TLS, proxy).
    Network(String),
    /// The request exceeded its time budget.
    Timeout(String),
    /// The endpoint answered with something that is not a usable chat completion.
    InvalidResponse(String),
}

impl LlmError {
    /// Stable code shared with the frontend (`settings.services.testCode.*`).
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured { .. } => "llmNotConfigured",
            Self::Http { .. } => "httpError",
            Self::Network(_) => "networkError",
            Self::Timeout(_) => "timeout",
            Self::InvalidResponse(_) => "invalidResponse",
        }
    }

    /// True when repeating the same request later can succeed.
    pub fn retryable(&self) -> bool {
        match self {
            Self::NotConfigured { .. } | Self::InvalidResponse(_) => false,
            Self::Http { status, .. } => *status == 408 || *status == 429 || *status >= 500,
            Self::Network(_) | Self::Timeout(_) => true,
        }
    }
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConfigured { missing } => {
                write!(f, "LLM setting `{missing}` is not configured")
            }
            Self::Http { status, message } => {
                write!(f, "LLM endpoint returned HTTP {status}: {message}")
            }
            Self::Network(message) => write!(f, "LLM endpoint unreachable: {message}"),
            Self::Timeout(message) => write!(f, "LLM request timed out: {message}"),
            Self::InvalidResponse(message) => write!(f, "LLM response is unusable: {message}"),
        }
    }
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
}

/// Thin HTTP client around the `chat/completions` endpoint of an OpenAI-compatible service.
#[derive(Debug, Clone)]
pub struct LlmClient {
    http: reqwest::Client,
}

impl Default for LlmClient {
    fn default() -> Self {
        Self::new()
    }
}

impl LlmClient {
    /// Builds a client that honors the system and environment proxy settings.
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .user_agent(concat!("VoiceDictation/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default();
        Self { http }
    }

    /// Wraps an existing HTTP client (used by tests to bypass machine proxy settings).
    pub fn with_http_client(http: reqwest::Client) -> Self {
        Self { http }
    }

    /// Polishes raw recognized text with the configured `polishModel`.
    pub async fn polish(
        &self,
        config: &LlmConfig,
        raw_text: &str,
        hot_words: &[String],
        context: Option<&str>,
    ) -> Result<String, LlmError> {
        let model = required_model(&config.polish_model, "polishModel")?;
        let messages = build_polish_messages(raw_text, hot_words, context);
        self.complete(config, model, &messages).await
    }

    /// Translates raw recognized text with `translateModel` (falling back to `polishModel`).
    /// `target_language` is a language code such as `ja`; its display name goes
    /// into the prompt.
    pub async fn translate(
        &self,
        config: &LlmConfig,
        raw_text: &str,
        target_language: &str,
        hot_words: &[String],
        context: Option<&str>,
    ) -> Result<String, LlmError> {
        let model = if config.translate_model.trim().is_empty() {
            required_model(&config.polish_model, "polishModel")?
        } else {
            config.translate_model.trim()
        };
        let target_name = language_display_name(target_language);
        let messages = build_translate_messages(&target_name, raw_text, hot_words, context);
        self.complete(config, model, &messages).await
    }

    /// Sends one non-streaming chat completion and returns the cleaned answer text.
    pub async fn complete(
        &self,
        config: &LlmConfig,
        model: &str,
        messages: &[ChatMessage],
    ) -> Result<String, LlmError> {
        let base_url = required_setting(&config.base_url, "baseUrl")?;
        let api_key = required_setting(&config.api_key, "apiKey")?;
        let url = chat_completions_url(base_url);
        let body = ChatRequest {
            model,
            messages,
            stream: false,
        };
        let response = self
            .http
            .post(&url)
            .bearer_auth(api_key)
            .json(&body)
            .send()
            .await
            .map_err(map_send_error)?;
        let status = response.status().as_u16();
        let payload = response.text().await.map_err(|error| {
            if error.is_timeout() {
                LlmError::Timeout("reading the response body".to_string())
            } else {
                LlmError::InvalidResponse(format!(
                    "response body could not be read: {}",
                    error.without_url()
                ))
            }
        })?;
        if !(200..300).contains(&status) {
            return Err(LlmError::Http {
                status,
                message: describe_error_body(&payload),
            });
        }
        parse_completion(&payload)
    }

    /// Checks reachability, credentials and the chat completion endpoint.
    pub async fn test_connection(&self, config: &LlmConfig) -> TestResult {
        let started = Instant::now();
        let finish = |ok: bool, code: &str, message: String| TestResult {
            ok,
            code: code.to_string(),
            message,
            elapsed_ms: started.elapsed().as_millis() as u64,
        };
        let base_url = match required_setting(&config.base_url, "baseUrl") {
            Ok(value) => value,
            Err(error) => return finish(false, error.code(), error.to_string()),
        };
        let model = match required_model(&config.polish_model, "polishModel") {
            Ok(value) => value,
            Err(error) => return finish(false, error.code(), error.to_string()),
        };

        // The model list is optional: some compatible gateways do not implement it.
        // It is still tried first because an authentication problem is reported faster there.
        let models = self
            .http
            .get(models_url(base_url))
            .bearer_auth(&config.api_key)
            .timeout(TEST_TIMEOUT)
            .send()
            .await;
        match models {
            Ok(response)
                if response.status().as_u16() == 401 || response.status().as_u16() == 403 =>
            {
                return finish(
                    false,
                    "httpError",
                    format!(
                        "HTTP {} — the LLM service rejected the API key",
                        response.status()
                    ),
                );
            }
            Ok(_) | Err(_) => {}
        }

        let messages = [ChatMessage::user(
            "Reply with the single word OK.".to_string(),
        )];
        match self.complete(config, model, &messages).await {
            Ok(text) => finish(
                true,
                "ok",
                format!(
                    "LLM service connected ({} chars received)",
                    text.chars().count()
                ),
            ),
            Err(error) => finish(false, error.code(), error.to_string()),
        }
    }
}

/// Connection test entry point used by the diagnostics command.
pub async fn test_llm_connection(config: &LlmConfig) -> TestResult {
    LlmClient::new().test_connection(config).await
}

fn required_setting<'a>(value: &'a str, missing: &'static str) -> Result<&'a str, LlmError> {
    let value = value.trim();
    if value.is_empty() {
        Err(LlmError::NotConfigured { missing })
    } else {
        Ok(value)
    }
}

fn required_model<'a>(value: &'a str, missing: &'static str) -> Result<&'a str, LlmError> {
    required_setting(value, missing)
}

fn map_send_error(error: reqwest::Error) -> LlmError {
    if error.is_timeout() {
        LlmError::Timeout("no answer within the request time limit".to_string())
    } else {
        LlmError::Network(error.without_url().to_string())
    }
}

fn describe_error_body(payload: &str) -> String {
    let parsed = serde_json::from_str::<Value>(payload).ok();
    let server_message = parsed.as_ref().and_then(|value| {
        value
            .get("error")
            .and_then(|error| error.get("message"))
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|message| !message.is_empty())
            .map(str::to_string)
    });
    server_message.unwrap_or_else(|| truncate_chars(payload.trim(), MAX_ERROR_BODY_CHARS))
}

fn truncate_chars(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((index, _)) => format!("{}…", &text[..index]),
        None => text.to_string(),
    }
}

/// Parses the payload of a successful `chat/completions` response.
pub fn parse_completion(payload: &str) -> Result<String, LlmError> {
    let value: Value = serde_json::from_str(payload).map_err(|error| {
        LlmError::InvalidResponse(format!("response is not valid JSON: {error}"))
    })?;
    let raw = match extract_content(&value) {
        Some(raw) => raw,
        // A present but blank answer is an empty result, not a malformed body.
        None if has_content_field(&value) => String::new(),
        None => {
            return Err(LlmError::InvalidResponse(
                "response contains no choices or no message content".to_string(),
            ));
        }
    };
    let text = clean_model_text(&raw);
    if text.is_empty() {
        return Err(LlmError::InvalidResponse(
            "model returned empty text for a non-empty request".to_string(),
        ));
    }
    Ok(text)
}

/// The answer text fields of the first choice, in priority order.
fn content_candidates(value: &Value) -> Option<[Option<&Value>; 3]> {
    let choice = value.get("choices")?.as_array()?.first()?;
    let message = choice.get("message");
    Some([
        message.and_then(|entry| entry.get("content")),
        choice.get("text"),
        message.and_then(|entry| entry.get("reasoning_content")),
    ])
}

/// `true` when the first choice carries an answer field of a known shape,
/// even when its text is blank.
fn has_content_field(value: &Value) -> bool {
    content_candidates(value).is_some_and(|candidates| {
        candidates
            .into_iter()
            .flatten()
            .any(|content| matches!(content, Value::String(_) | Value::Array(_)))
    })
}

/// Reads the answer text out of a chat completion JSON body.
///
/// Handles plain string content, content part arrays (`{ "type": "text", "text": .. }`),
/// the legacy `choices[0].text` field, and models that only fill `reasoning_content`.
pub fn extract_content(value: &Value) -> Option<String> {
    content_candidates(value)?
        .into_iter()
        .flatten()
        .find_map(content_to_text)
}

fn content_to_text(content: &Value) -> Option<String> {
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(text_part)
            .collect::<Vec<_>>()
            .join(""),
        _ => return None,
    };
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

fn text_part(part: &Value) -> Option<&str> {
    part.get("text")
        .or_else(|| part.get("content"))
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
}

/// Removes reasoning blocks, code fences and wrapping quotes that models sometimes add.
pub fn clean_model_text(raw: &str) -> String {
    let without_thinking = strip_think_blocks(raw);
    let unfenced = strip_code_fence(without_thinking.trim());
    let unlabeled = strip_result_label(unfenced.trim());
    let unquoted = strip_wrapping_quotes(unlabeled);
    let mut lines: Vec<String> = Vec::new();
    for line in unquoted.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            if lines.last().is_some_and(|previous| !previous.is_empty()) {
                lines.push(String::new());
            }
        } else {
            lines.push(line.to_string());
        }
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn strip_think_blocks(text: &str) -> String {
    let mut rest = text;
    let mut kept = String::new();
    while let Some(start) = rest.find("<think>") {
        kept.push_str(&rest[..start]);
        match rest[start..].find("</think>") {
            Some(end) => rest = &rest[start + end + "</think>".len()..],
            None => {
                // An unterminated block means the rest of the output is still reasoning.
                rest = "";
            }
        }
    }
    kept.push_str(rest);
    kept
}

fn strip_code_fence(text: &str) -> &str {
    let Some(body) = text.strip_prefix("```") else {
        return text;
    };
    let Some(end) = body.rfind("```") else {
        return text;
    };
    let inner = &body[..end];
    let inner = inner.split_once('\n').map_or(inner, |(_, tail)| tail);
    inner.trim()
}

fn strip_result_label(text: &str) -> &str {
    for label in [
        "整理后的文字：",
        "整理后：",
        "译文：",
        "翻译：",
        "结果：",
        "Output:",
        "Translation:",
    ] {
        if let Some(rest) = text.strip_prefix(label) {
            return rest.trim_start();
        }
    }
    text
}

fn strip_wrapping_quotes(text: &str) -> String {
    let pairs = [('"', '"'), ('“', '”'), ('「', '」'), ('‘', '’')];
    for (open, close) in pairs {
        let Some(inner) = text.strip_prefix(open) else {
            continue;
        };
        let Some(inner) = inner.strip_suffix(close) else {
            continue;
        };
        if !inner.contains(close) {
            return inner.trim().to_string();
        }
    }
    text.to_string()
}

/// Joins the base URL with `chat/completions`, tolerating missing or repeated trailing slashes.
pub fn chat_completions_url(base_url: &str) -> String {
    format!("{}/chat/completions", base_url.trim().trim_end_matches('/'))
}

/// Joins the base URL with `models`, tolerating missing or repeated trailing slashes.
pub fn models_url(base_url: &str) -> String {
    format!("{}/models", base_url.trim().trim_end_matches('/'))
}

/// Hot-word list line for the prompt, or `None` when no usable word exists.
pub fn glossary_line(hot_words: &[String]) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    let words: Vec<&str> = hot_words
        .iter()
        .map(|word| word.trim())
        .filter(|word| !word.is_empty() && word.chars().count() <= 64 && seen.insert(*word))
        .take(MAX_GLOSSARY_WORDS)
        .collect();
    if words.is_empty() {
        None
    } else {
        Some(words.join("、"))
    }
}

/// Context line for the prompt, or `None` when no usable context exists.
pub fn context_line(context: Option<&str>) -> Option<String> {
    let context = context?.trim();
    if context.is_empty() {
        return None;
    }
    Some(truncate_chars(context, MAX_CONTEXT_CHARS))
}

/// Builds the polish prompt (validated rule list, example, glossary, context, raw text).
pub fn build_polish_messages(
    raw_text: &str,
    hot_words: &[String],
    context: Option<&str>,
) -> Vec<ChatMessage> {
    let mut prompt = String::new();
    prompt.push_str(POLISH_RULES);
    prompt.push('\n');
    if let Some(glossary) = glossary_line(hot_words) {
        prompt.push_str(&format!(
            "3. 专有名词以下面的词表为准，一律写成词表里的写法：{glossary}。\n"
        ));
    }
    prompt.push_str(POLISH_EXAMPLE);
    prompt.push('\n');
    if let Some(context) = context_line(context) {
        prompt.push_str(&format!(
            "补充背景（只用于理解指代和名词，不要写进结果）：{context}\n"
        ));
    }
    prompt.push_str("\n原文：\n");
    prompt.push_str(raw_text.trim());
    vec![ChatMessage::user(prompt)]
}

/// Builds the translation prompt for the given target language display name.
pub fn build_translate_messages(
    target_language_name: &str,
    raw_text: &str,
    hot_words: &[String],
    context: Option<&str>,
) -> Vec<ChatMessage> {
    let target = target_language_name.trim();
    let mut prompt = format!(
        "你是语音输入的翻译助手。把下面的语音识别原文翻译成{target}，规则：\n1. 译文要自然、书面化，可以直接发送；先删除语气词和重复，说话人改口时只保留改口之后的说法。\n"
    );
    if let Some(glossary) = glossary_line(hot_words) {
        prompt.push_str(&format!(
            "2. 原文里的专有名词按下面的词表翻译和书写：{glossary}。\n3. 不要解释，不要添加原文没有的信息。\n"
        ));
    } else {
        prompt.push_str(&format!(
            "2. 人名、地名、产品名使用{target}里的常用写法。\n3. 不要解释，不要添加原文没有的信息。\n"
        ));
    }
    prompt.push_str("只输出译文。\n");
    if let Some(context) = context_line(context) {
        prompt.push_str(&format!(
            "补充背景（只用于理解指代和名词，不要写进结果）：{context}\n"
        ));
    }
    prompt.push_str("\n原文：\n");
    prompt.push_str(raw_text.trim());
    vec![ChatMessage::user(prompt)]
}

/// Human readable target language name used inside prompts.
///
/// Unknown codes are returned unchanged so the prompt still names a language.
pub fn language_display_name(code: &str) -> String {
    let code = code.trim();
    let Some((english, native)) = lookup_language(code) else {
        return code.to_string();
    };
    format!("{english} ({native})")
}

fn lookup_language(code: &str) -> Option<(&'static str, &'static str)> {
    let code = code.trim();
    let lower = code.to_ascii_lowercase();
    let exact = TARGET_LANGUAGES
        .iter()
        .find(|(entry, _, _)| entry.to_ascii_lowercase() == lower);
    if exact.is_some() {
        return exact.map(|(_, english, native)| (*english, *native));
    }
    let primary = lower.split(['-', '_']).next().unwrap_or_default();
    TARGET_LANGUAGES
        .iter()
        .find(|(entry, _, _)| *entry == primary)
        .map(|(_, english, native)| (*english, *native))
}

/// `(code, English name, native name)` for every target language the frontend offers.
static TARGET_LANGUAGES: &[(&str, &str, &str)] = &[
    ("af", "Afrikaans", "Afrikaans"),
    ("am", "Amharic", "አማርኛ"),
    ("ar", "Arabic", "العربية"),
    ("as", "Assamese", "অসমীয়া"),
    ("az", "Azerbaijani", "Azərbaycanca"),
    ("ba", "Bashkir", "Башҡортса"),
    ("be", "Belarusian", "Беларуская"),
    ("bg", "Bulgarian", "Български"),
    ("bn", "Bengali", "বাংলা"),
    ("bo", "Tibetan", "བོད་ཡིག"),
    ("bs", "Bosnian", "Bosanski"),
    ("ca", "Catalan", "Català"),
    ("ceb", "Cebuano", "Cebuano"),
    ("co", "Corsican", "Corsu"),
    ("cs", "Czech", "Čeština"),
    ("cy", "Welsh", "Cymraeg"),
    ("da", "Danish", "Dansk"),
    ("de", "German", "Deutsch"),
    ("dv", "Divehi", "ދިވެހި"),
    ("el", "Greek", "Ελληνικά"),
    ("en", "English", "English"),
    ("eo", "Esperanto", "Esperanto"),
    ("es", "Spanish", "Español"),
    ("et", "Estonian", "Eesti"),
    ("eu", "Basque", "Euskara"),
    ("fa", "Persian", "فارسی"),
    ("fi", "Finnish", "Suomi"),
    ("fj", "Fijian", "Vosa Vakaviti"),
    ("fr", "French", "Français"),
    ("fy", "Western Frisian", "Frysk"),
    ("ga", "Irish", "Gaeilge"),
    ("gd", "Scottish Gaelic", "Gàidhlig"),
    ("gl", "Galician", "Galego"),
    ("gu", "Gujarati", "ગુજરાતી"),
    ("ha", "Hausa", "Hausa"),
    ("haw", "Hawaiian", "ʻŌlelo Hawaiʻi"),
    ("he", "Hebrew", "עברית"),
    ("hi", "Hindi", "हिन्दी"),
    ("hmn", "Hmong", "Hmoob"),
    ("hr", "Croatian", "Hrvatski"),
    ("ht", "Haitian Creole", "Kreyòl ayisyen"),
    ("hu", "Hungarian", "Magyar"),
    ("hy", "Armenian", "Հայերեն"),
    ("id", "Indonesian", "Bahasa Indonesia"),
    ("ig", "Igbo", "Igbo"),
    ("is", "Icelandic", "Íslenska"),
    ("it", "Italian", "Italiano"),
    ("iu", "Inuktitut", "ᐃᓄᒃᑎᑐᑦ"),
    ("ja", "Japanese", "日本語"),
    ("jw", "Javanese", "Basa Jawa"),
    ("ka", "Georgian", "ქართული"),
    ("kk", "Kazakh", "Қазақша"),
    ("km", "Khmer", "ខ្មែរ"),
    ("kn", "Kannada", "ಕನ್ನಡ"),
    ("ko", "Korean", "한국어"),
    ("ku", "Kurdish", "Kurdî"),
    ("ky", "Kyrgyz", "Кыргызча"),
    ("la", "Latin", "Latina"),
    ("lb", "Luxembourgish", "Lëtzebuergesch"),
    ("lo", "Lao", "ລາວ"),
    ("lt", "Lithuanian", "Lietuvių"),
    ("lv", "Latvian", "Latviešu"),
    ("mg", "Malagasy", "Malagasy"),
    ("mi", "Maori", "Te reo Māori"),
    ("mk", "Macedonian", "Македонски"),
    ("ml", "Malayalam", "മലയാളം"),
    ("mn", "Mongolian", "Монгол"),
    ("mr", "Marathi", "मराठी"),
    ("ms", "Malay", "Bahasa Melayu"),
    ("mt", "Maltese", "Malti"),
    ("mww", "Hmong Daw", "Hmoob Dawb"),
    ("my", "Burmese", "မြန်မာဘာသာ"),
    ("ne", "Nepali", "नेपाली"),
    ("nl", "Dutch", "Nederlands"),
    ("no", "Norwegian", "Norsk"),
    ("ny", "Chichewa", "Chichewa"),
    ("or", "Odia", "ଓଡ଼ିଆ"),
    ("otq", "Queretaro Otomi", "Hñähñu"),
    ("pa", "Punjabi", "ਪੰਜਾਬੀ"),
    ("pl", "Polish", "Polski"),
    ("prs", "Dari", "دری"),
    ("ps", "Pashto", "پښتو"),
    ("pt", "Portuguese", "Português"),
    ("ro", "Romanian", "Română"),
    ("ru", "Russian", "Русский"),
    ("rw", "Kinyarwanda", "Ikinyarwanda"),
    ("sd", "Sindhi", "سنڌي"),
    ("si", "Sinhala", "සිංහල"),
    ("sk", "Slovak", "Slovenčina"),
    ("sl", "Slovenian", "Slovenščina"),
    ("sm", "Samoan", "Gagana Sāmoa"),
    ("sn", "Shona", "ChiShona"),
    ("so", "Somali", "Soomaali"),
    ("sq", "Albanian", "Shqip"),
    ("sr-Cyrl", "Serbian (Cyrillic)", "Српски"),
    ("sr-Latn", "Serbian (Latin)", "Srpski"),
    ("st", "Sesotho", "Sesotho"),
    ("su", "Sundanese", "Basa Sunda"),
    ("sv", "Swedish", "Svenska"),
    ("sw", "Swahili", "Kiswahili"),
    ("ta", "Tamil", "தமிழ்"),
    ("te", "Telugu", "తెలుగు"),
    ("tg", "Tajik", "Тоҷикӣ"),
    ("th", "Thai", "ไทย"),
    ("ti", "Tigrinya", "ትግርኛ"),
    ("tk", "Turkmen", "Türkmençe"),
    ("tl", "Filipino", "Filipino"),
    ("tlh", "Klingon", "tlhIngan Hol"),
    ("to", "Tongan", "Lea fakatonga"),
    ("tr", "Turkish", "Türkçe"),
    ("tt", "Tatar", "Татарча"),
    ("ty", "Tahitian", "Reo Tahiti"),
    ("ug", "Uyghur", "ئۇيغۇرچە"),
    ("uk", "Ukrainian", "Українська"),
    ("ur", "Urdu", "اردو"),
    ("uz", "Uzbek", "Oʻzbekcha"),
    ("vi", "Vietnamese", "Tiếng Việt"),
    ("xh", "Xhosa", "isiXhosa"),
    ("yi", "Yiddish", "ייִדיש"),
    ("yo", "Yoruba", "Yorùbá"),
    ("yua", "Yucatec Maya", "Maaya t’aan"),
    ("yue", "Cantonese", "粵語"),
    ("zh-CHS", "Chinese (Simplified)", "简体中文"),
    ("zh-CHT", "Chinese (Traditional)", "繁體中文"),
    ("zu", "Zulu", "isiZulu"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    #[derive(Debug, Clone)]
    struct CapturedRequest {
        method: String,
        path: String,
        authorization: Option<String>,
        body: String,
    }

    /// One canned response: matched by request path.
    #[derive(Clone)]
    struct MockRoute {
        path: &'static str,
        status: &'static str,
        body: String,
        delay: Option<Duration>,
    }

    type Capture = Arc<Mutex<Vec<CapturedRequest>>>;

    async fn spawn_mock_server(routes: Vec<MockRoute>) -> (SocketAddr, Capture) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let captured: Capture = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&captured);
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let sink = Arc::clone(&sink);
                let routes = routes.clone();
                tokio::spawn(async move {
                    let _ = serve_one(stream, routes, sink).await;
                });
            }
        });
        (address, captured)
    }

    async fn serve_one(
        mut stream: TcpStream,
        routes: Vec<MockRoute>,
        sink: Capture,
    ) -> std::io::Result<()> {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end = loop {
            if let Some(position) = find_header_end(&buffer) {
                break position;
            }
            let read = stream.read(&mut chunk).await?;
            if read == 0 {
                return Ok(());
            }
            buffer.extend_from_slice(&chunk[..read]);
            if buffer.len() > 1 << 20 {
                return Ok(());
            }
        };
        let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
        let mut lines = head.split("\r\n");
        let request_line = lines.next().unwrap_or_default().to_string();
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or_default().to_string();
        let path = parts.next().unwrap_or_default().to_string();
        let mut content_length = 0usize;
        let mut authorization = None;
        for line in lines {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim().to_string();
            if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            } else if name == "authorization" {
                authorization = Some(value);
            }
        }
        let body_start = header_end;
        while buffer.len() < body_start + content_length {
            let read = stream.read(&mut chunk).await?;
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
        }
        let body = String::from_utf8_lossy(&buffer[body_start.min(buffer.len())..]).to_string();
        sink.lock().unwrap().push(CapturedRequest {
            method,
            path: path.clone(),
            authorization,
            body,
        });
        let route = routes.iter().find(|route| route.path == path);
        let Some(route) = route else {
            let response =
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(response.as_bytes()).await?;
            return stream.shutdown().await;
        };
        if let Some(delay) = route.delay {
            tokio::time::sleep(delay).await;
        }
        let response = format!(
            "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            route.status,
            route.body.len(),
            route.body
        );
        stream.write_all(response.as_bytes()).await?;
        stream.shutdown().await
    }

    fn find_header_end(buffer: &[u8]) -> Option<usize> {
        buffer
            .windows(4)
            .position(|window| window == b"\r\n\r\n".as_slice())
            .map(|position| position + 4)
    }

    fn test_client(timeout: Duration) -> LlmClient {
        LlmClient::with_http_client(
            reqwest::Client::builder()
                .no_proxy()
                .timeout(timeout)
                .connect_timeout(timeout)
                .build()
                .unwrap(),
        )
    }

    fn configured(base_url: String) -> LlmConfig {
        LlmConfig {
            base_url,
            api_key: "test-key".to_string(),
            polish_model: "polish-model".to_string(),
            translate_model: "translate-model".to_string(),
        }
    }

    fn completion(content: &str) -> String {
        json!({
            "id": "chatcmpl-test",
            "object": "chat.completion",
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": content },
                "finish_reason": "stop"
            }],
            "usage": { "prompt_tokens": 5, "completion_tokens": 3, "total_tokens": 8 }
        })
        .to_string()
    }

    fn route(path: &'static str, status: &'static str, body: String) -> MockRoute {
        MockRoute {
            path,
            status,
            body,
            delay: None,
        }
    }

    fn models_route() -> MockRoute {
        route(
            "/v1/models",
            "200 OK",
            json!({"object": "list", "data": [{"id": "polish-model"}]}).to_string(),
        )
    }

    fn words(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn chat_completions_url_tolerates_trailing_slashes() {
        assert_eq!(
            chat_completions_url("https://llm.example.test/v1/"),
            "https://llm.example.test/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("  https://llm.example.test/v1/// "),
            "https://llm.example.test/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("https://llm.example.test"),
            "https://llm.example.test/chat/completions"
        );
        assert_eq!(
            models_url("https://llm.example.test/v1/"),
            "https://llm.example.test/v1/models"
        );
    }

    #[test]
    fn polish_prompt_keeps_validated_rules_and_adds_glossary_and_context() {
        let plain = build_polish_messages("呃 周三下午开会", &[], None);
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].role, "user");
        let text = &plain[0].content;
        assert!(text.starts_with("你是语音输入的文字整理助手。"));
        assert!(text.contains("1. 删除语气词（嗯、呃、那个、就是、吧）和重复。"));
        assert!(text.contains("2. 说话人改口时（例如“哦不对”“说错了”“不是……是……”），只保留改口之后的说法，删除被更正的说法。"));
        assert!(text.contains(
            "例：原文“周三下午开会，哦不对，是周四上午，记得带电脑” → “周四上午开会，记得带电脑。”"
        ));
        assert!(text.contains("只输出整理后的文字。"));
        assert!(text.ends_with("\n原文：\n呃 周三下午开会"));
        assert!(!text.contains("专有名词"));
        assert!(!text.contains("补充背景"));

        let rich = build_polish_messages(
            "  下周和 zhang san 开会  ",
            &words(&["张三", "  ", "张三", "周会纪要"]),
            Some("  本周项目周会  "),
        );
        let text = &rich[0].content;
        assert!(
            text.contains("3. 专有名词以下面的词表为准，一律写成词表里的写法：张三、周会纪要。")
        );
        assert!(text.contains("补充背景（只用于理解指代和名词，不要写进结果）：本周项目周会"));
        assert!(text.ends_with("\n原文：\n下周和 zhang san 开会"));
        assert!(text.contains("补充背景") && text.find("专有名词") < text.find("补充背景"));
    }

    #[test]
    fn polish_prompt_bounds_the_glossary_and_drops_blank_or_oversized_words() {
        let mut hot_words = words(&["", "   ", "短词"]);
        hot_words.push("长".repeat(65));
        let mut many: Vec<String> = (0..400).map(|index| format!("词{index}")).collect();
        many.extend(hot_words);
        let line = glossary_line(&many).unwrap();
        assert_eq!(line.split('、').count(), MAX_GLOSSARY_WORDS);
        assert!(line.starts_with("词0、词1"));
        assert!(line.ends_with("词199"));
        assert!(!line.contains('长'));
        assert!(glossary_line(&words(&["", "  "])).is_none());
        assert!(context_line(Some("   ")).is_none());
        assert_eq!(context_line(None), None);
        let long = "背景".repeat(5000);
        assert_eq!(
            context_line(Some(&long)).unwrap().chars().count(),
            MAX_CONTEXT_CHARS + 1
        );
    }

    #[test]
    fn translate_prompt_names_the_target_language_and_uses_glossary_rule() {
        let plain = build_translate_messages(&language_display_name("ja"), "你好世界", &[], None);
        assert_eq!(plain[0].role, "user");
        let text = &plain[0].content;
        assert!(text.starts_with(
            "你是语音输入的翻译助手。把下面的语音识别原文翻译成Japanese (日本語)，规则："
        ));
        assert!(text.contains("1. 译文要自然、书面化，可以直接发送"));
        assert!(text.contains("2. 人名、地名、产品名使用Japanese (日本語)里的常用写法。"));
        assert!(text.contains("3. 不要解释，不要添加原文没有的信息。"));
        assert!(text.contains("只输出译文。"));
        assert!(text.ends_with("\n原文：\n你好世界"));

        let rich = build_translate_messages(
            &language_display_name("fr"),
            "hello",
            &words(&["VoiceDictation"]),
            Some("会议"),
        );
        let text = &rich[0].content;
        assert!(
            text.contains(&format!("翻译成{}，规则：", language_display_name("fr"))),
            "the target language is named in the prompt: {text}"
        );
        assert!(text.contains("2. 原文里的专有名词按下面的词表翻译和书写：VoiceDictation。"));
        assert!(text.contains("补充背景（只用于理解指代和名词，不要写进结果）：会议"));
        assert!(!text.contains("常用写法"));
    }

    #[test]
    fn language_names_cover_common_codes_and_fall_back_to_the_raw_code() {
        assert_eq!(language_display_name("en"), "English (English)");
        assert_eq!(
            language_display_name("zh-CHS"),
            "Chinese (Simplified) (简体中文)"
        );
        assert_eq!(language_display_name("zh"), "zh");
        assert_eq!(language_display_name(" JA "), "Japanese (日本語)");
        assert_eq!(language_display_name("ko"), "Korean (한국어)");
        assert_eq!(language_display_name("EN-us"), "English (English)");
        assert_eq!(language_display_name("pt_br"), "Portuguese (Português)");
        assert_eq!(language_display_name("xx-unknown"), "xx-unknown");
        assert_eq!(language_display_name(""), "");
    }

    #[test]
    fn model_text_is_cleaned_from_reasoning_fences_labels_and_quotes() {
        assert_eq!(
            clean_model_text("<think>内部推理</think>周四上午开会。"),
            "周四上午开会。"
        );
        assert_eq!(
            clean_model_text("  <think>\n第一段\n</think>  结果A  <think>更多</think>\n结果B  "),
            "结果A\n结果B"
        );
        assert_eq!(clean_model_text("<think>没有闭合的推理"), "");
        assert_eq!(clean_model_text("正文<think>尾部推理"), "正文");
        assert_eq!(
            clean_model_text("```\n周四上午开会。\n```"),
            "周四上午开会。"
        );
        assert_eq!(clean_model_text("```text\nhello world\n```"), "hello world");
        assert_eq!(clean_model_text("译文：你好世界"), "你好世界");
        assert_eq!(clean_model_text("“整句被引号包住”"), "整句被引号包住");
        assert_eq!(clean_model_text("\"quoted answer\""), "quoted answer");
        assert_eq!(
            clean_model_text("“引号”里的“引号”保留"),
            "“引号”里的“引号”保留"
        );
        assert_eq!(
            clean_model_text("第一行  \n\n\n\n第二行\n\n"),
            "第一行\n\n第二行"
        );
        assert_eq!(clean_model_text("   "), "");
        assert_eq!(clean_model_text("```"), "```");
    }

    #[test]
    fn content_is_extracted_from_every_common_response_shape() {
        let plain: Value = serde_json::from_str(&completion("答案")).unwrap();
        assert_eq!(extract_content(&plain).as_deref(), Some("答案"));

        let parts = json!({"choices": [{"message": {"role": "assistant", "content": [
            {"type": "text", "text": "第一段"},
            {"type": "text", "text": "第二段"}
        ]}}]});
        assert_eq!(extract_content(&parts).as_deref(), Some("第一段第二段"));

        let legacy = json!({"choices": [{"text": "旧式结果"}]});
        assert_eq!(extract_content(&legacy).as_deref(), Some("旧式结果"));

        let reasoning_only = json!({"choices": [{"message": {"role": "assistant", "content": "", "reasoning_content": "只有推理"}}]});
        assert_eq!(
            extract_content(&reasoning_only).as_deref(),
            Some("只有推理")
        );

        let empty = json!({"choices": [{"message": {"role": "assistant", "content": "   "}}]});
        assert_eq!(extract_content(&empty), None);
        let missing = json!({"choices": []});
        assert_eq!(extract_content(&missing), None);
        assert_eq!(extract_content(&json!({"error": {"message": "x"}})), None);
    }

    #[test]
    fn completion_payload_is_parsed_or_rejected_with_a_typed_error() {
        assert_eq!(
            parse_completion(&completion(" <think>推理</think>“整理结果” ")).unwrap(),
            "整理结果"
        );
        // The exact wording of the JSON parser differs between versions; the
        // typed error and the prefix of its message are the stable part.
        match parse_completion("not json") {
            Err(LlmError::InvalidResponse(message)) => {
                assert!(
                    message.starts_with("response is not valid JSON: "),
                    "{message}"
                );
            }
            other => panic!("expected an invalidResponse error, got {other:?}"),
        }
        assert_eq!(
            parse_completion(&json!({"choices": [{"message": {"content": ""}}]}).to_string()),
            Err(LlmError::InvalidResponse(
                "model returned empty text for a non-empty request".to_string()
            ))
        );
        assert_eq!(
            parse_completion(&json!({"choices": []}).to_string()),
            Err(LlmError::InvalidResponse(
                "response contains no choices or no message content".to_string()
            ))
        );
    }

    #[test]
    fn error_codes_and_retry_flags_are_stable() {
        let not_configured = LlmError::NotConfigured { missing: "apiKey" };
        assert_eq!(not_configured.code(), "llmNotConfigured");
        assert!(!not_configured.retryable());
        assert_eq!(
            LlmError::Http {
                status: 401,
                message: "x".into()
            }
            .code(),
            "httpError"
        );
        assert!(!LlmError::Http {
            status: 401,
            message: String::new()
        }
        .retryable());
        assert!(LlmError::Http {
            status: 429,
            message: String::new()
        }
        .retryable());
        assert!(LlmError::Http {
            status: 503,
            message: String::new()
        }
        .retryable());
        assert_eq!(LlmError::Network("refused".into()).code(), "networkError");
        assert!(LlmError::Network("refused".into()).retryable());
        assert_eq!(LlmError::Timeout("slow".into()).code(), "timeout");
        assert!(LlmError::Timeout("slow".into()).retryable());
        assert_eq!(
            LlmError::InvalidResponse("empty".into()).code(),
            "invalidResponse"
        );
        assert_eq!(
            not_configured.to_string(),
            "LLM setting `apiKey` is not configured"
        );
        assert_eq!(
            LlmError::Http {
                status: 401,
                message: "denied".into()
            }
            .to_string(),
            "LLM endpoint returned HTTP 401: denied"
        );
    }

    #[tokio::test]
    async fn polish_and_translate_send_bearer_requests_to_the_completions_endpoint() {
        let (address, captured) = spawn_mock_server(vec![route(
            "/v1/chat/completions",
            "200 OK",
            completion("<think>内部推理</think>周四上午开会，记得带电脑。"),
        )])
        .await;
        let client = test_client(Duration::from_secs(10));
        let config = configured(format!("http://{address}/v1/"));

        let polished = client
            .polish(
                &config,
                "呃 周三下午开会，哦不对，是周四上午，记得带电脑",
                &words(&["周会"]),
                None,
            )
            .await
            .unwrap();
        assert_eq!(polished, "周四上午开会，记得带电脑。");

        let translated = client
            .translate(&config, "你好", "ja", &[], Some("会议"))
            .await
            .unwrap();
        assert_eq!(translated, "周四上午开会，记得带电脑。");

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].method, "POST");
        assert_eq!(requests[0].path, "/v1/chat/completions");
        assert_eq!(
            requests[0].authorization.as_deref(),
            Some("Bearer test-key")
        );
        let body: Value = serde_json::from_str(&requests[0].body).unwrap();
        assert_eq!(body["model"], "polish-model");
        assert_eq!(body["stream"], false);
        assert_eq!(body["temperature"], Value::Null);
        assert_eq!(body["messages"][0]["role"], "user");
        assert!(body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("周会"));
        let body: Value = serde_json::from_str(&requests[1].body).unwrap();
        assert_eq!(body["model"], "translate-model");
        assert!(body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("翻译成Japanese (日本語)"));
        assert!(body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("补充背景（只用于理解指代和名词，不要写进结果）：会议"));
    }

    #[tokio::test]
    async fn translate_falls_back_to_the_polish_model_when_no_translate_model_is_set() {
        let (address, captured) = spawn_mock_server(vec![route(
            "/chat/completions",
            "200 OK",
            completion("Hello"),
        )])
        .await;
        let mut config = configured(format!("http://{address}"));
        config.translate_model = "   ".to_string();
        let text =
            LlmClient::with_http_client(reqwest::Client::builder().no_proxy().build().unwrap())
                .translate(&config, "你好", "en", &[], None)
                .await
                .unwrap();
        assert_eq!(text, "Hello");
        let requests = captured.lock().unwrap();
        assert_eq!(requests[0].path, "/chat/completions");
        assert_eq!(
            serde_json::from_str::<Value>(&requests[0].body).unwrap()["model"],
            "polish-model"
        );
    }

    #[tokio::test]
    async fn http_and_malformed_responses_become_typed_errors() {
        let unauthorized = json!({"error": {"message": "Incorrect API key provided", "type": "invalid_request_error", "code": "invalid_api_key"}}).to_string();
        let (address, _) = spawn_mock_server(vec![route(
            "/v1/chat/completions",
            "401 Unauthorized",
            unauthorized,
        )])
        .await;
        let error = test_client(Duration::from_secs(10))
            .polish(
                &configured(format!("http://{address}/v1")),
                "原文",
                &[],
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(
            error,
            LlmError::Http {
                status: 401,
                message: "Incorrect API key provided".to_string()
            }
        );

        let (address, _) = spawn_mock_server(vec![route(
            "/v1/chat/completions",
            "500 Internal Server Error",
            "<html>busy</html>".to_string(),
        )])
        .await;
        let error = test_client(Duration::from_secs(10))
            .polish(
                &configured(format!("http://{address}/v1")),
                "原文",
                &[],
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(
            error,
            LlmError::Http {
                status: 500,
                message: "<html>busy</html>".to_string()
            }
        );
        assert!(error.retryable());

        let (address, _) = spawn_mock_server(vec![route(
            "/v1/chat/completions",
            "200 OK",
            "{not json".to_string(),
        )])
        .await;
        let error = test_client(Duration::from_secs(10))
            .translate(
                &configured(format!("http://{address}/v1")),
                "原文",
                "en",
                &[],
                None,
            )
            .await
            .unwrap_err();
        assert!(matches!(error, LlmError::InvalidResponse(_)));
    }

    #[tokio::test]
    async fn missing_settings_are_reported_before_any_request_is_sent() {
        let mut config = configured("http://127.0.0.1:9/v1".to_string());
        config.api_key = " ".to_string();
        let error = LlmClient::new()
            .polish(&config, "原文", &[], None)
            .await
            .unwrap_err();
        assert_eq!(error, LlmError::NotConfigured { missing: "apiKey" });

        let mut config = configured(" ".to_string());
        config.translate_model = String::new();
        config.polish_model = String::new();
        let error = LlmClient::new()
            .translate(&config, "原文", "en", &[], None)
            .await
            .unwrap_err();
        assert_eq!(
            error,
            LlmError::NotConfigured {
                missing: "polishModel"
            }
        );
    }

    #[tokio::test]
    async fn slow_endpoints_time_out_and_closed_ports_report_network_errors() {
        let (address, _) = spawn_mock_server(vec![MockRoute {
            path: "/v1/chat/completions",
            status: "200 OK",
            body: completion("late"),
            delay: Some(Duration::from_millis(1500)),
        }])
        .await;
        let error = test_client(Duration::from_millis(200))
            .polish(
                &configured(format!("http://{address}/v1")),
                "原文",
                &[],
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(
            error,
            LlmError::Timeout("no answer within the request time limit".to_string())
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let error = test_client(Duration::from_secs(5))
            .polish(
                &configured(format!("http://{address}/v1")),
                "原文",
                &[],
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code(), "networkError");
    }

    #[tokio::test]
    async fn connection_test_succeeds_reports_rejections_and_missing_configuration() {
        let (address, captured) = spawn_mock_server(vec![
            models_route(),
            route("/v1/chat/completions", "200 OK", completion("OK")),
        ])
        .await;
        let result = test_client(Duration::from_secs(10))
            .test_connection(&configured(format!("http://{address}/v1")))
            .await;
        assert!(result.ok, "{}", result.message);
        assert_eq!(result.code, "ok");
        {
            let requests = captured.lock().unwrap();
            assert_eq!(requests[0].method, "GET");
            assert_eq!(requests[0].path, "/v1/models");
            assert_eq!(requests[1].path, "/v1/chat/completions");
        }

        let (address, _) = spawn_mock_server(vec![route(
            "/v1/models",
            "401 Unauthorized",
            "{\"error\":{\"message\":\"bad key\"}}".to_string(),
        )])
        .await;
        let result = test_client(Duration::from_secs(10))
            .test_connection(&configured(format!("http://{address}/v1")))
            .await;
        assert!(!result.ok);
        assert_eq!(result.code, "httpError");
        assert!(result.message.contains("API key"));

        let (address, _) = spawn_mock_server(vec![
            route("/v1/models", "404 Not Found", String::new()),
            route(
                "/v1/chat/completions",
                "404 Not Found",
                "{\"error\":{\"message\":\"model not found\"}}".to_string(),
            ),
        ])
        .await;
        let result = test_client(Duration::from_secs(10))
            .test_connection(&configured(format!("http://{address}/v1")))
            .await;
        assert!(!result.ok);
        assert_eq!(result.code, "httpError");
        assert!(result.message.contains("model not found"));

        let mut config = configured("http://127.0.0.1:9/v1".to_string());
        config.polish_model = String::new();
        let result = test_client(Duration::from_secs(5))
            .test_connection(&config)
            .await;
        assert!(!result.ok);
        assert_eq!(result.code, "llmNotConfigured");
        assert!(result.message.contains("polishModel"));
    }
}
