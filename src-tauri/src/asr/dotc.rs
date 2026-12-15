//! Streaming ASR provider for the `dotcwsasr` service.
//!
//! Uplink: raw 16 kHz mono s16le PCM in binary frames of 40 ms (1280 bytes),
//! without any header. Downlink: JSON text frames carrying `result` and
//! `errCode` (`"3"` interim, `"0"` final of one sentence, `"-1"` error).
//!
//! The end of a dictation is signalled with trailing silence only. A text end
//! frame is never sent because the service answers it with `errCode = -1`.

use std::fmt;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Deserializer};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};
use url::Url;

use super::{AsrError, AsrEvent, AsrEventSender, AsrProvider, AsrSession};
use crate::audio::FRAME_SAMPLES;
use crate::net::proxy;
use crate::types::{AsrConfig, TestResult};

/// Provider identifier of the `dotcwsasr` implementation.
pub const DOTC_PROVIDER_ID: &str = "dotcwsasr";

/// Bytes of one uplink frame (40 ms of 16 kHz mono s16le PCM).
pub const FRAME_BYTES: usize = FRAME_SAMPLES * 2;

/// Trailing silence sent by [`AsrSession::finish`]: 20 frames = 800 ms.
pub const TRAILING_SILENCE_FRAMES: usize = 20;

/// Smallest trailing silence accepted by the project rules (600 ms = 15 frames).
pub const MIN_TRAILING_SILENCE_FRAMES: usize = 15;

/// While the last final is pending the session keeps sending one zero frame
/// per 40 ms, for at most this long.
const FINAL_WAIT: Duration = Duration::from_millis(3000);
const FRAME_INTERVAL: Duration = Duration::from_millis(40);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TEST_TIMEOUT: Duration = Duration::from_secs(8);
/// Time the connection test listens for a rejection answer.
const REJECT_LISTEN: Duration = Duration::from_millis(400);
const COMMAND_CAPACITY: usize = 64;

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Streaming provider that connects to the service configured in the settings.
///
/// The service address, user id and token always come from [`AsrConfig`]; the
/// provider has no built-in default for any of them.
#[derive(Debug, Clone, Copy, Default)]
pub struct DotcStreamAsr;

#[async_trait]
impl AsrProvider for DotcStreamAsr {
    fn id(&self) -> &'static str {
        DOTC_PROVIDER_ID
    }

    async fn connect(
        &self,
        config: &AsrConfig,
        events: AsrEventSender,
    ) -> Result<Box<dyn AsrSession>, AsrError> {
        let session = DotcAsrSession::connect(config, events).await?;
        Ok(Box::new(session))
    }
}

/// One streaming WebSocket session.
///
/// All socket work runs in a dedicated task; the handle only forwards audio
/// and lifecycle commands. Dropping the handle closes the session.
#[derive(Debug)]
pub struct DotcAsrSession {
    commands: Option<mpsc::Sender<Command>>,
    finished: bool,
}

#[derive(Debug)]
enum Command {
    Audio(Vec<i16>),
    /// Pads the partial frame, sends the trailing silence and reports when
    /// everything has been written to the socket.
    Finish {
        flushed: oneshot::Sender<Result<(), AsrError>>,
    },
}

impl DotcAsrSession {
    /// Opens a session with a freshly generated session id.
    pub async fn connect(config: &AsrConfig, events: AsrEventSender) -> Result<Self, AsrError> {
        let sid = uuid::Uuid::new_v4().to_string();
        Self::connect_with_sid(config, events, sid).await
    }

    /// Opens a session with an explicit session id.
    pub async fn connect_with_sid(
        config: &AsrConfig,
        events: AsrEventSender,
        sid: String,
    ) -> Result<Self, AsrError> {
        let (url, tcp) = open_socket(config, &sid).await?;
        let ws = handshake(&url, tcp, &config.token).await?;
        let (commands, receiver) = mpsc::channel(COMMAND_CAPACITY);
        tauri::async_runtime::spawn(session_task(ws, receiver, events));
        Ok(Self {
            commands: Some(commands),
            finished: false,
        })
    }
}

#[async_trait]
impl AsrSession for DotcAsrSession {
    async fn send_audio(&mut self, pcm: &[i16]) -> Result<(), AsrError> {
        if self.finished {
            return Err(AsrError::Send(
                "audio was sent after the session finished".to_string(),
            ));
        }
        let commands = self.commands.as_ref().ok_or_else(|| {
            AsrError::Closed("ASR session was aborted before the audio was sent".to_string())
        })?;
        commands
            .send(Command::Audio(pcm.to_vec()))
            .await
            .map_err(|_| AsrError::Closed("ASR session task exited".to_string()))
    }

    async fn finish(&mut self) -> Result<(), AsrError> {
        if self.finished {
            return Ok(());
        }
        let (flushed, written) = oneshot::channel();
        let command = Command::Finish { flushed };
        let sent = match self.commands.as_ref() {
            Some(commands) => commands.send(command).await,
            None => return Err(AsrError::Closed("ASR session was aborted".to_string())),
        };
        sent.map_err(|_| AsrError::Closed("ASR session task exited".to_string()))?;
        let outcome = tokio::time::timeout(CONNECT_TIMEOUT, written).await;
        match outcome {
            Ok(Ok(Ok(()))) => {
                self.finished = true;
                Ok(())
            }
            Ok(Ok(Err(err))) => Err(err),
            Ok(Err(_)) => Err(AsrError::Closed("ASR session task exited".to_string())),
            Err(_) => Err(AsrError::Send(
                "trailing silence could not be written before the timeout".to_string(),
            )),
        }
    }

    async fn abort(&mut self) {
        self.commands = None;
        self.finished = true;
    }
}

/// Builds the WebSocket URL of one session.
///
/// Query parameters already present in the configured address are kept; the
/// session keys `userid`, `token` and `sid` always receive the values from the
/// settings.
pub(crate) fn build_session_url(
    base: &str,
    user_id: &str,
    token: &str,
    sid: &str,
) -> Result<Url, AsrError> {
    let mut url = Url::parse(base.trim())
        .map_err(|_| AsrError::InvalidUrl("address could not be parsed".to_string()))?;
    match url.scheme() {
        "ws" | "wss" => {}
        scheme => {
            return Err(AsrError::InvalidUrl(format!(
                "unsupported scheme {scheme:?}, expected ws or wss"
            )));
        }
    }
    if url.host_str().map_or(true, str::is_empty) {
        return Err(AsrError::InvalidUrl("address has no host".to_string()));
    }

    const SESSION_KEYS: [&str; 3] = ["userid", "token", "sid"];
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (key, value) in url.query_pairs() {
        let key = key.to_ascii_lowercase();
        if !SESSION_KEYS.contains(&key.as_str()) {
            pairs.push((key, value.into_owned()));
        }
    }
    pairs.push(("userid".to_string(), user_id.to_string()));
    pairs.push(("token".to_string(), token.to_string()));
    pairs.push(("sid".to_string(), sid.to_string()));
    url.set_query(None);
    url.query_pairs_mut().extend_pairs(pairs);
    Ok(url)
}

/// Removes the token from an error message so it never reaches logs or the UI.
fn redact(message: String, token: &str) -> String {
    if token.len() >= 4 && message.contains(token) {
        message.replace(token, "***")
    } else {
        message
    }
}

/// Resolves the proxy for the configured address and opens the TCP connection.
pub(crate) async fn open_socket(
    config: &AsrConfig,
    sid: &str,
) -> Result<(Url, TcpStream), AsrError> {
    if config.url.trim().is_empty() || config.user_id.trim().is_empty() || config.token.is_empty() {
        return Err(AsrError::NotConfigured);
    }
    let user_id = config.user_id.trim();
    let url = build_session_url(&config.url, user_id, &config.token, sid)?;
    let secure = url.scheme() == "wss";
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_matches(|c| c == '[' || c == ']')
        .to_string();
    let port = url
        .port_or_known_default()
        .unwrap_or(if secure { 443 } else { 80 });
    let connect = proxy::connect_tcp_with_scheme(&host, port, secure);
    let tcp = match tokio::time::timeout(CONNECT_TIMEOUT, connect).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(err)) => {
            return Err(AsrError::Connect {
                code: "connectFailed".to_string(),
                message: redact(
                    format!("TCP connection to {host}:{port} failed: {err}"),
                    &config.token,
                ),
            });
        }
        Err(_) => {
            return Err(AsrError::Connect {
                code: "timeout".to_string(),
                message: format!(
                    "TCP connection to {host}:{port} timed out after {} ms",
                    CONNECT_TIMEOUT.as_millis()
                ),
            });
        }
    };
    Ok((url, tcp))
}

/// Performs the WebSocket handshake. `wss://` addresses always verify the
/// server certificate through the platform TLS implementation.
async fn handshake(url: &Url, tcp: TcpStream, token: &str) -> Result<WsStream, AsrError> {
    let connector = if url.scheme() == "wss" {
        let tls = native_tls::TlsConnector::builder()
            .min_protocol_version(Some(native_tls::Protocol::Tlsv12))
            .build()
            .map_err(|err| AsrError::Connect {
                code: "tlsSetupFailed".to_string(),
                message: format!("TLS connector could not be created: {err}"),
            })?;
        Some(Connector::NativeTls(tls))
    } else {
        None
    };
    let ws_config = WebSocketConfig::default()
        .write_buffer_size(8 * 1024)
        .max_write_buffer_size(512 * 1024);
    let attempt = tokio_tungstenite::client_async_tls_with_config(
        url.as_str(),
        tcp,
        Some(ws_config),
        connector,
    );
    match tokio::time::timeout(CONNECT_TIMEOUT, attempt).await {
        Ok(Ok((ws, _response))) => Ok(ws),
        Ok(Err(err)) => Err(AsrError::Connect {
            code: "handshakeFailed".to_string(),
            message: redact(format!("WebSocket handshake failed: {err}"), token),
        }),
        Err(_) => Err(AsrError::Connect {
            code: "timeout".to_string(),
            message: "WebSocket handshake timed out".to_string(),
        }),
    }
}

/// Encodes one PCM frame as little-endian bytes.
fn pcm_frame_to_bytes(frame: &[i16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(frame.len() * 2);
    for sample in frame {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

async fn send_frame(ws: &mut WsStream, frame: &[i16]) -> Result<(), AsrError> {
    let bytes = pcm_frame_to_bytes(frame);
    let write = async {
        ws.send(Message::Binary(bytes.into())).await?;
        ws.flush().await
    };
    write
        .await
        .map_err(|err| AsrError::Send(format!("PCM frame could not be sent: {err}")))
}

/// Sends every complete frame held in `pending`. With `pad_tail` the partial
/// tail is zero-padded to a full frame and sent as well.
async fn flush_frames(
    ws: &mut WsStream,
    pending: &mut Vec<i16>,
    pad_tail: bool,
) -> Result<(), AsrError> {
    if pad_tail && !pending.is_empty() {
        pending.resize(FRAME_SAMPLES, 0);
    }
    while pending.len() >= FRAME_SAMPLES {
        let frame: Vec<i16> = pending.drain(..FRAME_SAMPLES).collect();
        send_frame(ws, &frame).await?;
    }
    Ok(())
}

async fn session_task(
    mut ws: WsStream,
    mut commands: mpsc::Receiver<Command>,
    events: AsrEventSender,
) {
    let mut pending: Vec<i16> = Vec::with_capacity(FRAME_SAMPLES * 2);
    let mut finish: Option<FinishState> = None;
    let mut silence_tick = tokio::time::interval(FRAME_INTERVAL);
    silence_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let zero_frame = vec![0i16; FRAME_SAMPLES];
    const SILENCE_ERROR: &str = "trailing silence could not be sent";

    let reason = loop {
        tokio::select! {
            biased;
            command = commands.recv() => {
                match command {
                    Some(Command::Audio(pcm)) => {
                        if finish.is_none() {
                            pending.extend_from_slice(&pcm);
                            if let Err(err) = flush_frames(&mut ws, &mut pending, false).await {
                                break err.message().to_string();
                            }
                        }
                    }
                    Some(Command::Finish { flushed }) => {
                        // The tail is padded to one frame and sent. The silence
                        // then leaves one frame per 40 ms from the tick branch, so
                        // downlink frames keep being read while it is sent.
                        if let Err(err) = flush_frames(&mut ws, &mut pending, true).await {
                            let _ = flushed.send(Err(err));
                            break "tail frame could not be sent".to_string();
                        }
                        silence_tick.reset();
                        finish = Some(FinishState {
                            started: Instant::now(),
                            sent: 0,
                            flushed: Some(flushed),
                        });
                        tracing::debug!("asr: trailing silence started");
                    }
                    None => break "session released".to_string(),
                }
            }
            message = ws.next() => {
                match message {
                    Some(Ok(Message::Text(text))) => {
                        let event = match parse_downlink(&text) {
                            Ok(Some(event)) => Some(event),
                            Ok(None) => None,
                            Err(err) => {
                                tracing::warn!(error = %err, "asr: unreadable downlink frame");
                                None
                            }
                        };
                        if let Some(event) = event {
                            // A final never ends the session on its own: the last
                            // sentence of a dictation can produce two finals after
                            // `finish`, and the caller decides when to stop waiting.
                            let rejected = matches!(event, AsrEvent::Error { .. });
                            if events.send(event).is_err() {
                                break "event receiver dropped".to_string();
                            }
                            if rejected {
                                break "service reported an error".to_string();
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break "connection closed".to_string(),
                    Some(Ok(_)) => {}
                    Some(Err(err)) => break format!("connection error: {err}"),
                }
            }
            _ = silence_tick.tick(), if finish.is_some() => {
                let state = finish
                    .as_mut()
                    .expect("the tick is armed only while the finish state exists");
                if state.started.elapsed() >= FINAL_WAIT {
                    break "final wait timed out".to_string();
                }
                if let Err(err) = send_frame(&mut ws, &zero_frame).await {
                    state.report(Err(err));
                    break SILENCE_ERROR.to_string();
                }
                state.sent += 1;
                if state.sent == TRAILING_SILENCE_FRAMES {
                    state.report(Ok(()));
                    tracing::debug!(
                        frames = TRAILING_SILENCE_FRAMES,
                        "asr: trailing silence sent"
                    );
                }
            }
        }
    };

    if let Some(state) = finish.as_mut() {
        state.report(Err(AsrError::Closed(reason.clone())));
    }
    let _ = events.send(AsrEvent::Closed {
        reason: reason.clone(),
    });
    tracing::debug!(%reason, "asr: session closed");
    let _ = tokio::time::timeout(Duration::from_millis(500), ws.close(None)).await;
}

/// Progress of [`AsrSession::finish`] inside the session task.
#[derive(Debug)]
struct FinishState {
    /// When the first trailing silence frame was queued.
    started: Instant,
    /// Silence frames written so far.
    sent: usize,
    /// Reports the outcome once the guaranteed silence has been written, or the
    /// error that prevented it.
    flushed: Option<oneshot::Sender<Result<(), AsrError>>>,
}

impl FinishState {
    fn report(&mut self, outcome: Result<(), AsrError>) {
        if let Some(flushed) = self.flushed.take() {
            let _ = flushed.send(outcome);
        }
    }
}

/// One downlink JSON frame. Every field is optional and may arrive as a string
/// or as a number, so values are read first in their textual form.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Downlink {
    #[serde(
        rename = "result",
        alias = "Result",
        deserialize_with = "string_or_number"
    )]
    result: Option<String>,
    #[serde(
        rename = "errCode",
        alias = "ErrCode",
        alias = "errcode",
        alias = "errorCode",
        alias = "ErrorCode",
        alias = "err_code",
        deserialize_with = "string_or_number"
    )]
    err_code: Option<String>,
    #[serde(
        rename = "sid",
        alias = "Sid",
        alias = "sessionId",
        deserialize_with = "string_or_number"
    )]
    sid: Option<String>,
    #[serde(
        rename = "Begin",
        alias = "begin",
        alias = "BEGIN",
        deserialize_with = "string_or_number"
    )]
    begin_ms: Option<String>,
    #[serde(
        rename = "End",
        alias = "end",
        alias = "END",
        deserialize_with = "string_or_number"
    )]
    end_ms: Option<String>,
    #[serde(
        rename = "spkid",
        alias = "SpkId",
        alias = "spkId",
        deserialize_with = "string_or_number"
    )]
    spkid: Option<String>,
    #[serde(
        rename = "lanid",
        alias = "LanId",
        alias = "lanId",
        deserialize_with = "string_or_number"
    )]
    lanid: Option<String>,
}

/// Reads a value that may arrive as a string, a number or `null`.
fn string_or_number<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    struct Visitor;

    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = Option<String>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a string, a number or null")
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(Some(value.to_string()))
        }

        fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(Some(value))
        }

        fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(Some(value.to_string()))
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(Some(value.to_string()))
        }

        fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            let text = if value.fract() == 0.0 {
                format!("{}", value as i64)
            } else {
                value.to_string()
            };
            Ok(Some(text))
        }
    }

    deserializer.deserialize_any(Visitor)
}

fn parse_milliseconds(value: Option<String>) -> Option<u64> {
    let text = value?;
    if let Ok(milliseconds) = text.trim().parse::<u64>() {
        return Some(milliseconds);
    }
    text.trim()
        .parse::<f64>()
        .ok()
        .map(|number| number.max(0.0) as u64)
}

/// `errCode` classification of one downlink frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DownlinkKind {
    Interim,
    Final,
    Error,
    Unknown,
}

fn classify(err_code: Option<&str>) -> DownlinkKind {
    match err_code.and_then(|code| code.trim().parse::<i64>().ok()) {
        Some(0) => DownlinkKind::Final,
        Some(3) => DownlinkKind::Interim,
        Some(code) if code < 0 => DownlinkKind::Error,
        _ => DownlinkKind::Unknown,
    }
}

/// Converts one downlink JSON text into an event.
///
/// `Ok(None)` means the frame carries no transcript information (unknown code
/// or malformed JSON is reported through `Err`).
pub(crate) fn parse_downlink(text: &str) -> Result<Option<AsrEvent>, serde_json::Error> {
    let frame: Downlink = serde_json::from_str(text)?;
    let code = frame.err_code.as_deref();
    let text = frame.result.unwrap_or_default().trim().to_string();
    let event = match classify(code) {
        DownlinkKind::Final => Some(AsrEvent::Final {
            text,
            begin_ms: parse_milliseconds(frame.begin_ms),
            end_ms: parse_milliseconds(frame.end_ms),
        }),
        DownlinkKind::Interim => Some(AsrEvent::Interim { text }),
        DownlinkKind::Error => {
            let code = code.unwrap_or_default().trim().to_string();
            let message = if text.is_empty() {
                format!("ASR service reported error {code}")
            } else {
                text
            };
            Some(AsrEvent::Error { code, message })
        }
        DownlinkKind::Unknown => None,
    };
    Ok(event)
}

/// Opens a real session to verify the service configuration.
///
/// The check performs the TCP connection, the proxy hop, the WebSocket
/// handshake and one silence frame; it fails when the service answers with an
/// error code right away (for example an invalid token).
pub async fn test_asr_connection(config: &AsrConfig) -> TestResult {
    let started = Instant::now();
    let result = |ok: bool, code: &str, message: String| TestResult {
        ok,
        code: code.to_string(),
        message,
        elapsed_ms: started.elapsed().as_millis() as u64,
    };
    if config.url.trim().is_empty() || config.user_id.trim().is_empty() || config.token.is_empty() {
        // The settings page shows its own text for this code.
        return result(
            false,
            "asrNotConfigured",
            "ASR service address, user id or token is missing".to_string(),
        );
    }

    let sid = uuid::Uuid::new_v4().to_string();
    let attempt = async {
        let (url, tcp) = open_socket(config, &sid).await?;
        let mut ws = handshake(&url, tcp, &config.token).await?;
        let silence = vec![0i16; FRAME_SAMPLES];
        send_frame(&mut ws, &silence).await?;
        let rejected = tokio::time::timeout(REJECT_LISTEN, async {
            while let Some(message) = ws.next().await {
                match message {
                    Ok(Message::Text(text)) => {
                        if let Ok(Some(AsrEvent::Error { code, message })) = parse_downlink(&text) {
                            return Err(AsrError::Connect {
                                code: "asrRejected".to_string(),
                                message: format!(
                                    "ASR service rejected the session (errCode {code}): {message}"
                                ),
                            });
                        }
                    }
                    Ok(Message::Close(_)) => {
                        return Err(AsrError::Closed(
                            "ASR service closed the connection".to_string(),
                        ));
                    }
                    Err(err) => return Err(AsrError::Closed(format!("connection error: {err}"))),
                    Ok(_) => {}
                }
            }
            Err(AsrError::Closed(
                "ASR service closed the connection".to_string(),
            ))
        })
        .await;
        if let Ok(outcome) = rejected {
            outcome?;
        }
        let _ = tokio::time::timeout(Duration::from_millis(500), ws.close(None)).await;
        Ok::<(), AsrError>(())
    };

    match tokio::time::timeout(TEST_TIMEOUT, attempt).await {
        Ok(Ok(())) => result(true, "ok", "Streaming ASR service connected".to_string()),
        Ok(Err(err)) => {
            let code = match &err {
                AsrError::Connect { code, .. } if code == "asrRejected" => code.clone(),
                _ => err.code().to_string(),
            };
            result(false, &code, err.message())
        }
        Err(_) => result(
            false,
            "timeout",
            format!(
                "Streaming ASR service did not answer within {} ms",
                TEST_TIMEOUT.as_millis()
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asr::AsrTranscriptAccumulator;

    fn test_config(addr: std::net::SocketAddr) -> AsrConfig {
        AsrConfig {
            url: format!("ws://{addr}"),
            user_id: "unit-test-user".to_string(),
            token: "unit-test-token".to_string(),
        }
    }

    #[test]
    fn session_url_keeps_existing_parameters_and_sets_session_keys() {
        let url = build_session_url(
            "  wss://asr.example.test:8443/stream?region=cn&sid=old&Userid=old  ",
            "user 1",
            "token&value",
            "session-1",
        )
        .expect("url");

        assert_eq!(url.scheme(), "wss");
        assert_eq!(url.host_str(), Some("asr.example.test"));
        assert_eq!(url.port(), Some(8443));
        assert_eq!(url.path(), "/stream");
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("region".to_string(), "cn".to_string()),
                ("userid".to_string(), "user 1".to_string()),
                ("token".to_string(), "token&value".to_string()),
                ("sid".to_string(), "session-1".to_string()),
            ]
        );
    }

    #[test]
    fn session_url_without_query_and_port_uses_defaults() {
        let url = build_session_url("ws://asr.example.test", "u", "t", "sid").expect("url");
        assert_eq!(url.port_or_known_default(), Some(80));
        assert_eq!(url.query(), Some("userid=u&token=t&sid=sid"));
    }

    #[test]
    fn session_url_rejects_unusable_addresses() {
        let invalid = |base: &str| build_session_url(base, "u", "t", "sid");
        assert!(matches!(
            invalid("http://asr.example.test"),
            Err(AsrError::InvalidUrl(_))
        ));
        assert!(matches!(invalid("not a url"), Err(AsrError::InvalidUrl(_))));
        assert!(matches!(
            invalid("ws://asr.example.test:notaport"),
            Err(AsrError::InvalidUrl(_))
        ));
        assert!(matches!(invalid("ws://[::1"), Err(AsrError::InvalidUrl(_))));
        assert!(build_session_url("ws://asr.example.test", "u", "t", "sid").is_ok());
    }

    #[test]
    fn pcm_frames_are_little_endian_s16() {
        let bytes = pcm_frame_to_bytes(&[0, 1, -1, 256, i16::MAX, i16::MIN]);
        assert_eq!(
            bytes,
            vec![0, 0, 1, 0, 0xFF, 0xFF, 0, 1, 0xFF, 0x7F, 0, 0x80]
        );
        assert_eq!(
            pcm_frame_to_bytes(&[0i16; FRAME_SAMPLES]).len(),
            FRAME_BYTES
        );
    }

    #[test]
    fn downlink_codes_map_to_interim_final_and_error() {
        let interim = parse_downlink(r#"{"result":"今天下午三点","errCode":"3"}"#)
            .expect("json")
            .expect("event");
        assert_eq!(
            interim,
            AsrEvent::Interim {
                text: "今天下午三点".to_string()
            }
        );

        let final_event = parse_downlink(
            r#"{"result":" 今天下午3点开产品评审会 ","errCode":"0","sid":"123","Begin":0,"End":8840,"spkid":"1","lanid":"1"}"#,
        )
        .expect("json")
        .expect("event");
        assert_eq!(
            final_event,
            AsrEvent::Final {
                text: "今天下午3点开产品评审会".to_string(),
                begin_ms: Some(0),
                end_ms: Some(8840),
            }
        );

        let error = parse_downlink(r#"{"result":"","errCode":"-1"}"#)
            .expect("json")
            .expect("event");
        assert_eq!(
            error,
            AsrEvent::Error {
                code: "-1".to_string(),
                message: "ASR service reported error -1".to_string()
            }
        );

        let error_with_text = parse_downlink(r#"{"result":"invalid token","errCode":"-1"}"#)
            .expect("json")
            .expect("event");
        assert_eq!(
            error_with_text,
            AsrEvent::Error {
                code: "-1".to_string(),
                message: "invalid token".to_string()
            }
        );
    }

    #[test]
    fn downlink_accepts_mixed_case_names_numbers_and_missing_fields() {
        let final_event = parse_downlink(
            r#"{"Result":"第二句","ErrCode":0,"Sid":42,"BEGIN":"0","end":17530.0,"spkId":2}"#,
        )
        .expect("json")
        .expect("event");
        assert_eq!(
            final_event,
            AsrEvent::Final {
                text: "第二句".to_string(),
                begin_ms: Some(0),
                end_ms: Some(17_530),
            }
        );

        let interim = parse_downlink(r#"{"result":"嗯","errcode":"3"}"#)
            .expect("json")
            .expect("event");
        assert_eq!(
            interim,
            AsrEvent::Interim {
                text: "嗯".to_string()
            }
        );

        let error = parse_downlink(r#"{"err_code":-1,"result":null}"#)
            .expect("json")
            .expect("event");
        assert_eq!(
            error,
            AsrEvent::Error {
                code: "-1".to_string(),
                message: "ASR service reported error -1".to_string()
            }
        );

        assert_eq!(parse_downlink("{}").expect("json"), None);
        assert_eq!(
            parse_downlink(r#"{"result":"text","errCode":"7"}"#).expect("json"),
            None
        );
        assert!(parse_downlink("not json").is_err());
        assert!(parse_downlink(r#"{"result":"text","errCode":{}}"#).is_err());
    }

    #[test]
    fn downlink_codes_are_classified() {
        assert_eq!(classify(Some("0")), DownlinkKind::Final);
        assert_eq!(classify(Some(" 3 ")), DownlinkKind::Interim);
        assert_eq!(classify(Some("-1")), DownlinkKind::Error);
        assert_eq!(classify(Some("-9")), DownlinkKind::Error);
        assert_eq!(classify(Some("abc")), DownlinkKind::Unknown);
        assert_eq!(classify(None), DownlinkKind::Unknown);
    }

    #[tokio::test]
    async fn provider_refuses_to_connect_without_configuration() {
        let (events, _receiver) = mpsc::unbounded_channel();
        let empty = AsrConfig::default();
        assert_eq!(
            DotcStreamAsr.connect(&empty, events).await.err(),
            Some(AsrError::NotConfigured)
        );

        let (events, _receiver) = mpsc::unbounded_channel();
        let invalid = AsrConfig {
            url: "http://asr.example.test".to_string(),
            user_id: "user".to_string(),
            token: "token".to_string(),
        };
        assert!(matches!(
            DotcStreamAsr.connect(&invalid, events).await,
            Err(AsrError::InvalidUrl(_))
        ));
    }

    #[tokio::test]
    async fn session_sends_trailing_silence_and_collects_finals_in_order() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("address");

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("handshake");
            let mut voiced_frames = 0usize;
            let mut pause_frames = 0usize;
            let mut text_frames = 0usize;
            let mut finals_sent = 0usize;
            loop {
                match ws.next().await {
                    Some(Ok(Message::Binary(data))) => {
                        assert_eq!(data.len(), FRAME_BYTES, "frame size");
                        if data.iter().all(|byte| *byte == 0) {
                            if voiced_frames > 0 {
                                pause_frames += 1;
                            }
                            // The first final answers a pause of 5 frames; the last
                            // final only answers a full trailing silence.
                            let pause_needed = if finals_sent == 0 {
                                5
                            } else {
                                MIN_TRAILING_SILENCE_FRAMES
                            };
                            if voiced_frames > 0 && pause_frames >= pause_needed {
                                let text = if finals_sent == 0 {
                                    "第一句"
                                } else {
                                    "第二句"
                                };
                                let frame = format!(r#"{{"result":"{text}","errCode":"0"}}"#);
                                ws.send(Message::Text(frame.into()))
                                    .await
                                    .expect("send final");
                                finals_sent += 1;
                                voiced_frames = 0;
                                pause_frames = 0;
                            }
                        } else {
                            voiced_frames += 1;
                        }
                    }
                    Some(Ok(Message::Text(_))) => text_frames += 1,
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(err)) => panic!("loopback server error: {err}"),
                }
            }
            assert_eq!(text_frames, 0, "text frames must never be sent");
            finals_sent
        });

        let (events, mut received) = mpsc::unbounded_channel();
        let mut session = DotcAsrSession::connect_with_sid(
            &test_config(addr),
            events,
            "loopback-session".to_string(),
        )
        .await
        .expect("connect");

        let voiced = [321i16; FRAME_SAMPLES];
        let pause = [0i16; FRAME_SAMPLES];
        for _ in 0..6 {
            session.send_audio(&voiced).await.expect("audio");
        }
        for _ in 0..5 {
            session.send_audio(&pause).await.expect("pause");
        }
        for _ in 0..6 {
            session.send_audio(&voiced).await.expect("audio");
        }
        session.finish().await.expect("finish");

        let collected = tokio::time::timeout(Duration::from_secs(8), async {
            let mut accumulator = AsrTranscriptAccumulator::new();
            while let Some(event) = received.recv().await {
                if matches!(event, AsrEvent::Closed { .. }) {
                    return accumulator;
                }
                accumulator.apply(&event);
            }
            accumulator
        })
        .await
        .expect("session closed in time");

        assert_eq!(collected.final_count(), 2);
        assert_eq!(collected.final_transcript(), "第一句第二句");
        assert_eq!(server.await.expect("server task"), 2);

        assert!(session.send_audio(&voiced).await.is_err());
    }

    #[tokio::test]
    async fn finals_that_arrive_after_finish_are_all_collected() {
        // The pause between the two sentences is shorter than the sentence
        // threshold of the service, so both finals only answer the trailing
        // silence. Closing after the first one would lose the second sentence.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("address");

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("handshake");
            let sentences = ["第一句", "第二句"];
            let mut next = 0usize;
            let mut speech_seen = false;
            let mut pause_frames = 0usize;
            loop {
                match ws.next().await {
                    Some(Ok(Message::Binary(data))) => {
                        assert_eq!(data.len(), FRAME_BYTES, "frame size");
                        if data.iter().all(|byte| *byte == 0) {
                            if speech_seen {
                                pause_frames += 1;
                            }
                            let pause_needed = if next == 0 {
                                5
                            } else {
                                MIN_TRAILING_SILENCE_FRAMES
                            };
                            if next < sentences.len() && pause_frames >= pause_needed {
                                let frame =
                                    format!(r#"{{"result":"{}","errCode":"0"}}"#, sentences[next]);
                                ws.send(Message::Text(frame.into()))
                                    .await
                                    .expect("send final");
                                next += 1;
                                pause_frames = 0;
                            }
                        } else {
                            speech_seen = true;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(err)) => panic!("loopback server error: {err}"),
                }
            }
            next
        });

        let (events, mut received) = mpsc::unbounded_channel();
        let mut session = DotcAsrSession::connect_with_sid(
            &test_config(addr),
            events,
            "loopback-session".to_string(),
        )
        .await
        .expect("connect");

        let voiced = [321i16; FRAME_SAMPLES];
        let pause = [0i16; FRAME_SAMPLES];
        for _ in 0..6 {
            session.send_audio(&voiced).await.expect("audio");
        }
        for _ in 0..2 {
            session.send_audio(&pause).await.expect("pause");
        }
        for _ in 0..6 {
            session.send_audio(&voiced).await.expect("audio");
        }
        session.finish().await.expect("finish");

        let collected = tokio::time::timeout(Duration::from_secs(8), async {
            let mut accumulator = AsrTranscriptAccumulator::new();
            while let Some(event) = received.recv().await {
                if matches!(event, AsrEvent::Closed { .. }) {
                    return accumulator;
                }
                accumulator.apply(&event);
            }
            accumulator
        })
        .await
        .expect("session closed in time");

        assert_eq!(collected.final_count(), 2);
        assert_eq!(collected.final_transcript(), "第一句第二句");
        assert_eq!(server.await.expect("server task"), 2);
    }

    #[tokio::test]
    async fn aborted_session_closes_without_sending_anything() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("address");
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("handshake");
            let mut frames = 0usize;
            while let Some(Ok(message)) = ws.next().await {
                if matches!(message, Message::Binary(_)) {
                    frames += 1;
                }
                if matches!(message, Message::Close(_)) {
                    break;
                }
            }
            frames
        });

        let (events, mut received) = mpsc::unbounded_channel();
        let mut session = DotcAsrSession::connect_with_sid(
            &test_config(addr),
            events,
            "loopback-session".to_string(),
        )
        .await
        .expect("connect");
        session.abort().await;

        let mut closed = false;
        let waited = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(event) = received.recv().await {
                if matches!(event, AsrEvent::Closed { .. }) {
                    closed = true;
                }
            }
        })
        .await;
        assert!(waited.is_ok(), "events channel must end");
        assert!(closed, "an aborted session reports its closure");
        assert_eq!(server.await.expect("server task"), 0);
        assert!(session.send_audio(&[0i16; FRAME_SAMPLES]).await.is_err());
    }

    async fn spawn_mock_service(reply: Option<&'static str>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("handshake");
            if let Some(reply) = reply {
                let _ = ws.send(Message::Text(reply.into())).await;
            }
            while let Some(Ok(message)) = ws.next().await {
                if matches!(message, Message::Close(_)) {
                    break;
                }
            }
        });
        addr
    }

    #[tokio::test]
    async fn connection_test_reports_missing_configuration_and_rejection() {
        let missing = test_asr_connection(&AsrConfig::default()).await;
        assert!(!missing.ok);
        assert_eq!(missing.code, "asrNotConfigured");

        let addr = spawn_mock_service(Some(r#"{"result":"invalid token","errCode":"-1"}"#)).await;
        let rejected = test_asr_connection(&test_config(addr)).await;
        assert!(!rejected.ok);
        assert_eq!(rejected.code, "asrRejected");
        assert!(rejected.message.contains("invalid token"));
        assert!(!rejected.message.contains("unit-test-token"));
    }

    #[tokio::test]
    async fn connection_test_succeeds_against_a_silent_service() {
        let addr = spawn_mock_service(None).await;
        let passed = test_asr_connection(&test_config(addr)).await;
        assert!(passed.ok, "{}: {}", passed.code, passed.message);
        assert_eq!(passed.code, "ok");
        assert_eq!(passed.message, "Streaming ASR service connected");
    }
}
