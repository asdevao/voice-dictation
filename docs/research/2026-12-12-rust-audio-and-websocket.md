# Rust 音频采集、重采样与 WebSocket 调研

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0 |
| 日期 | 2026-12-12 |
| 方法 | 只读调研官方文档与源码，版本号以当日 crates.io 为准 |

## 1. `cpal` 0.18.2（Windows WASAPI）

- 设备与配置：`cpal::default_host()`（Windows 上即 WASAPI）或 `cpal::host_from_id(HostId::Wasapi)`，然后 `HostTrait::input_devices()`、`HostTrait::default_input_device()`、`DeviceTrait::default_input_config()`（调用 `IAudioClient::GetMixFormat()`，通常 48 kHz 或 44.1 kHz，采样格式 `SampleFormat::F32`）。
- 启动：`DeviceTrait::build_input_stream::<T, D, E>(config, data_cb, err_cb, timeout)`（0.18 起 `StreamConfig` 按值传入），再 `StreamTrait::play()`。
- 从回调交出数据：用无锁的单生产者单消费者环形缓冲（`ringbuf` 0.6.0 或 `rtrb` 0.4.1），实时线程上不等待、不分配内存。`crossbeam-channel` 的 `try_send` 和 `tokio::sync::mpsc::Sender::try_send` 可能每次分配堆内存；回调里绝不能 `blocking_send`。
- 错误：0.18 把 `StreamError` 合并成统一的 `cpal::Error` + `ErrorKind`（没有 `StreamInstantError`）。设备拔出 → `ErrorKind::DeviceNotAvailable`；默认设备切换 → `ErrorKind::StreamInvalidated`；数据不连续 → `ErrorKind::Xrun`。
- 16 kHz 采集：`cpal` 0.18.2 在共享模式下采集不支持非原生采样率（`AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM` 只对输出启用），会返回 `ErrorKind::UnsupportedConfig`。**必须按原生采样率采集，再重采样。**

## 2. 重采样到 16 kHz

- `rubato` 5.1.1：`SincFixedIn` 和 `Resample` 从 1.0 起已移除。固定输入采样率的写法：`Async::<f32>::new_sinc(resample_ratio: f64, max_resample_ratio_relative: f64, parameters: &SincInterpolationParameters, chunk_size: usize, nbr_channels: usize, fixed: FixedAsync)`（`FixedAsync::Input`），或者固定比例时更快的 `Fft::<f32>::new(48000, 16000, chunk_size, 1, FixedSync::Input)`。
- `Resampler<T>` 的方法：`output_delay(&self) -> usize`、`process(&mut self, buffer_in: &dyn Adapter<T>, indexing: Option<&Indexing>) -> ResampleResult<InterleavedOwned<T>>`，以及实时安全的 `process_into_buffer(&mut self, buffer_in, buffer_out, indexing) -> ResampleResult<(usize, usize)>`。
- 只支持 `f32` / `f64`；i16 输入用 `audioadapter_buffers::number_to_float::InterleavedNumbers::<i16, f32>` 适配。
- 每次喂 `input_frames_next()` 帧，输出缓冲按 `output_frames_max()` 分配；结尾不足一块时用 `Indexing::new().partial_len(n)`。
- `samplerate` 0.2.4：封装 C 库 `libsamplerate`（`Samplerate::new` / `process(&[f32])`），2021 年后没有维护，每次调用都分配内存，Windows 上还需要 cmake。不采用。

## 3. WebSocket 客户端

| 库 | 版本 | 状态 | 备注 |
| --- | --- | --- | --- |
| `tokio-tungstenite` | 0.30.0 | 活跃 | 高层接口 `connect_async`，`Message::Binary(Bytes)`，`StreamExt::split()` 拆分读写。**选用** |
| `websockets` | 0.3.0 | 2021 年后无维护 | |
| `fastwebsockets` | 0.10.0 | 活跃 | 低层帧接口，要自己处理 TLS 与升级 |

- TLS：`native-tls` 使用 Windows SChannel（`schannel` 0.1.28），没有外部 C 依赖，使用系统证书库。`rustls` 0.23 默认特性需要关闭并手动安装 `CryptoProvider`（`ring` 后端不需要 CMake/NASM，`aws-lc-rs` 需要），否则运行时 panic。
- Ping/Pong：`tungstenite` 0.30.0 收到 `Message::Ping` 后自动排队 `Pong`，在下一次 `read`、`write` 或 `flush` 时发出。读端必须持续轮询，否则会被服务端断开。
- 重试退避：`again` 0.1.2、`backoff` 0.4.0 都没有维护；用 `backon` 1.7.0（`ExponentialBuilder`，feature `tokio-sleep`）。

## 4. 按住说话的音频流水线

- 结构：独立系统线程持有 `cpal::Stream` → 单生产者单消费者环形缓冲 → 重采样线程（f32 → 单声道 → `rubato` → i16 小端字节）→ 有界的 `tokio::sync::mpsc` 通道 → WebSocket 发送任务；另一个读任务产出中间结果。
- 按下：开始采集，同时预热 TCP + TLS + WebSocket；连接就绪前的 PCM 先进有界队列。
- 松开：停止采集，补发尾部静音（覆盖 `output_delay()` 与识别服务的断句检测），用 `partial_len` 刷空重采样器，等待最终结果。取消用 `tokio_util::sync::CancellationToken` 或 `AtomicBool`。
- 参考实现：
  - cjpais/Handy：`src-tauri/src/managers/audio.rs`、`src-tauri/src/audio_toolkit/audio/mod.rs`
  - MovieHolic-Plex/codex-mic：`src-tauri/src/audio.rs`、`src-tauri/src/realtime.rs`、`src-tauri/src/dictate.rs`（`cpal` + `tokio-tungstenite` + 尾部静音）
  - hate/keyless：`keyless-audio/src/lib.rs`、`keyless-audio/src/input.rs`
  - OpenWhispr 是 JavaScript/Electron，不是 Rust。

## 5. 录音时静音其他程序

- 接口更正：`IAudioSessionControl2` **没有** `SetMute`。正确路径：`IMMDeviceEnumerator::GetDefaultAudioEndpoint(eRender, eMultimedia)` → `IMMDevice::Activate::<IAudioSessionManager2>` → `GetSessionEnumerator()` → `GetCount()` / `GetSession(i)` → `cast::<IAudioSessionControl2>()`（`GetProcessId`、`IsSystemSoundsSession`）和 `cast::<ISimpleAudioVolume>()`（`GetMute`、`SetMute(true, ptr::null())`）。
- `windows` crate 0.101.0 需要的 features：`Win32_Media_Audio`、`Win32_System_Com`、`Win32_Foundation`（对总输出静音另加 `Win32_Media_Audio_Endpoints`，`IAudioEndpointVolume::SetMute`）。
- 注意事项：
  - 放在独立的 `CoInitializeEx(COINIT_MULTITHREADED)` 线程里执行，不要在 Tauri 的界面线程上调用。
  - 会话枚举是一次快照，录音期间新出现的会话需要 `RegisterSessionNotification` 才能发现。
  - 处理 `IsSystemSoundsSession() == S_OK` 的系统提示音会话；跳过自身 PID（`std::process::id()`）。
  - 只记录原本没有静音的会话（`GetMute() == false`），用 RAII 守卫在结束时恢复。
  - 用 `SetMute`，不要把音量设为 0，以免打乱用户的音量滑块。
- 没有可用的封装库：`windows-volume-control` 0.1.1（2023 年后无维护，出错时直接 `exit(1)`）。

## 6. 本地音频缓存与回放

- `claxon` 0.4.3 只能解码。`flacenc` 0.5.1 可以编码（纯 Rust），但 `encode_with_fixed_block_size` 会把所有帧缓冲在内存里；边录边写盘需要自己调用 `encode_fixed_size_frame` + `BitRepr::write`，最后回写 `StreamInfo`。
- 16 kHz 单声道 16 位只有 32 KB/秒：用 `hound` 3.5.1（`WavWriter`）流式写 WAV 最简单，几乎不占 CPU。
- 在 Tauri v2 的网页里播放本地文件：`tauri` 启用 feature `protocol-asset`；`app.security.assetProtocol = { "enable": true, "scope": ["$APPLOCALDATA/recordings/**"] }`；CSP 里加 `media-src 'self' asset: http://asset.localhost`；前端用 `convertFileSrc(path)`。

## 7. 电平表

- 不在 `cpal` 回调里做任何进程间通信。
- 在重采样线程按 20～50 ms 计算 RMS（`sqrt(sum(x^2)/n)`），把最新值放进 `AtomicU32`（`f32::to_bits`），限制到每秒 20～30 次，经 `tauri::ipc::Channel<f32>` 推给前端。

## 8. 风险

- 程序异常退出时，已经静音的会话不会自动恢复。需要 RAII 守卫、panic 钩子，以及启动时检查并恢复。
- WebSocket 读端不轮询会导致 Pong 发不出去，被服务端断开。
- 启用 `rustls-*` 特性却没有安装 `CryptoProvider` 会在运行时 panic；Windows 上用 `native-tls` 可以避开。
- 松开时不补 `output_delay()` 的帧和尾部静音，会丢掉最后一个字。
- 蓝牙耳机通话模式或默认设备切换会触发 `ErrorKind::StreamInvalidated`（或 `DeviceNotAvailable`），需要按新的原生采样率重建采集流和重采样器。

## 9. 未验证

- `rubato` 5.1.1 在 48 kHz → 16 kHz 单声道的单核 CPU 占用（本地用 `cargo bench` 测）。
- WebView2 通过 `http://asset.localhost` 播放 `flacenc` 生成的 FLAC 是否正常（WAV 没有问题）。

## 10. 主要来源

- cpal：https://github.com/RustAudio/cpal/blob/v0.18.2/src/host/wasapi/device.rs ；https://github.com/RustAudio/cpal/blob/v0.18.2/src/host/wasapi/mod.rs ；https://github.com/RustAudio/cpal/blob/v0.18.2/UPGRADING.md
- rubato：https://github.com/HEnquist/rubato/blob/v5.1.1/src/lib.rs ；https://github.com/HEnquist/rubato/blob/v5.1.1/src/asynchro.rs
- samplerate：https://github.com/Prior99/rust-samplerate/blob/master/src/samplerate.rs
- tokio-tungstenite：https://github.com/snapview/tokio-tungstenite/blob/master/Cargo.toml ；tungstenite：https://github.com/snapview/tungstenite-rs/blob/master/src/protocol/mod.rs
- native-tls：https://github.com/rust-native-tls/rust-native-tls/blob/master/Cargo.toml ；backon：https://github.com/Xuanwo/backon
- 音频会话：https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nn-audiopolicy-iaudiosessionmanager2 ；https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-isimpleaudiovolume-setmute
- flacenc：https://github.com/yotarok/flacenc-rs/blob/main/src/coding.rs ；claxon：https://github.com/ruuda/claxon/blob/master/src/lib.rs
- Tauri 配置与前端接口：https://v2.tauri.app/reference/config/ ；https://v2.tauri.app/reference/javascript/api/namespacecore/
