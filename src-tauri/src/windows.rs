use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, LogicalPosition, Manager, PhysicalPosition, PhysicalSize, Runtime,
    WebviewWindow,
};

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::types::{
    AnchorPoint, AppNavigatePayload, DictationState, LanguagePickerOpenPayload, MainPage, Settings,
    SettingsSelectTabPayload, SettingsTab, ToastNoticeShowPayload, EVENT_APP_NAVIGATE,
    EVENT_DICTATION_STATE, EVENT_LANGUAGE_PICKER_OPEN, EVENT_SETTINGS_CHANGED,
    EVENT_SETTINGS_SELECT_TAB, EVENT_TOAST_NOTICE_SHOW,
};
use crate::win32::placement::{
    self, place_bottom_center, place_top_center, rects_match, MonitorGeometry, MonitorSource,
    PhysicalPoint, PhysicalRect, Placement, PlacementError, PlacementRequest, TopCenterRequest,
};

pub const WINDOW_MAIN: &str = "main";
pub const WINDOW_SETTINGS: &str = "settings";
pub const WINDOW_RECORDER: &str = "recorder";
pub const WINDOW_LANGUAGE_PICKER: &str = "language-picker";
pub const WINDOW_TOAST_NOTICE: &str = "toast-notice";

const RECORDER_MIN_WIDTH: f64 = 120.0;
const RECORDER_MAX_WIDTH: f64 = 960.0;
const RECORDER_MIN_HEIGHT: f64 = 36.0;
const RECORDER_MAX_HEIGHT: f64 = 720.0;
/// Size used until the recorder frontend reports its content size.
const RECORDER_DEFAULT_WIDTH: f64 = 420.0;
const RECORDER_DEFAULT_HEIGHT: f64 = 220.0;
const RECORDER_BOTTOM_MARGIN_LOGICAL: f64 = 48.0;
/// Logical distance kept between the mouse cursor and the bar when the
/// bottom-centre slot would cover the cursor.
const RECORDER_CURSOR_PADDING_LOGICAL: f64 = 12.0;
const RECORDER_FOLLOW_INTERVAL: Duration = Duration::from_millis(250);

/// Size of the notice window in logical pixels. The notice page asks for a
/// larger height when its content needs one; this is also the size it asks
/// for between notices, so the backend may restore it before every show.
const TOAST_NOTICE_WIDTH_LOGICAL: f64 = 360.0;
const TOAST_NOTICE_HEIGHT_LOGICAL: f64 = 96.0;
/// Distance between the top of the work area and the notice, in logical
/// pixels, so the notice does not cover the title bar of the window under it.
const TOAST_NOTICE_TOP_MARGIN_LOGICAL: f64 = 16.0;

/// Incremented on every show and hide; the follow-cursor task exits once its
/// generation is no longer current.
static RECORDER_FOLLOW_GENERATION: AtomicU64 = AtomicU64::new(0);

fn get_window<R: Runtime>(app: &AppHandle<R>, label: &str) -> AppResult<WebviewWindow<R>> {
    app.get_webview_window(label)
        .ok_or_else(|| AppError::window(format!("Window '{label}' not found")))
}

/// Restores, shows, and focuses the `main` window, optionally navigating to `page`.
pub fn show_main_window<R: Runtime>(app: &AppHandle<R>, page: Option<MainPage>) -> AppResult<()> {
    let win = get_window(app, WINDOW_MAIN)?;
    let _ = win.unminimize();
    win.show()?;
    let _ = win.set_focus();

    if let Some(target_page) = page {
        let _ = app.emit_to(
            WINDOW_MAIN,
            EVENT_APP_NAVIGATE,
            AppNavigatePayload { page: target_page },
        );
    }
    Ok(())
}

pub fn hide_main_window<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let win = get_window(app, WINDOW_MAIN)?;
    win.hide()?;
    Ok(())
}

/// Shows and focuses the `settings` window and navigates it to `tab`.
pub fn open_settings_window<R: Runtime>(app: &AppHandle<R>, tab: SettingsTab) -> AppResult<()> {
    let win = get_window(app, WINDOW_SETTINGS)?;
    let _ = win.unminimize();
    win.show()?;
    let _ = win.set_focus();
    let _ = app.emit_to(
        WINDOW_SETTINGS,
        EVENT_SETTINGS_SELECT_TAB,
        SettingsSelectTabPayload { tab },
    );
    Ok(())
}

pub fn hide_settings_window<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let win = get_window(app, WINDOW_SETTINGS)?;
    win.hide()?;
    Ok(())
}

/// Shows the `language-picker` window near `anchor` (clamped inside monitor bounds)
/// or centered on screen when `anchor` is `None`.
pub fn open_language_picker_window<R: Runtime>(
    app: &AppHandle<R>,
    anchor: Option<AnchorPoint>,
) -> AppResult<()> {
    let win = get_window(app, WINDOW_LANGUAGE_PICKER)?;

    if let Some(pt) = anchor {
        let mut x = pt.x;
        let mut y = pt.y;
        if let Ok(Some(monitor)) = win.current_monitor().or_else(|_| win.primary_monitor()) {
            let scale = monitor.scale_factor();
            let area = monitor.work_area();
            let area_x = f64::from(area.position.x) / scale;
            let area_y = f64::from(area.position.y) / scale;
            let area_w = f64::from(area.size.width) / scale;
            let area_h = f64::from(area.size.height) / scale;

            let (win_w, win_h) = win
                .outer_size()
                .map(|sz| (f64::from(sz.width) / scale, f64::from(sz.height) / scale))
                .unwrap_or((450.0, 490.0));

            let max_x = (area_x + area_w - win_w).max(area_x);
            let max_y = (area_y + area_h - win_h).max(area_y);
            x = x.clamp(area_x, max_x);
            y = y.clamp(area_y, max_y);
        }
        let _ = win.set_position(LogicalPosition::new(x, y));
    } else {
        let _ = win.center();
    }

    win.show()?;
    let _ = win.set_focus();
    let _ = app.emit_to(
        WINDOW_LANGUAGE_PICKER,
        EVENT_LANGUAGE_PICKER_OPEN,
        LanguagePickerOpenPayload { anchor },
    );
    Ok(())
}

pub fn close_language_picker_window<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let win = get_window(app, WINDOW_LANGUAGE_PICKER)?;
    win.hide()?;
    Ok(())
}

/// Toggles mouse click-through on the `recorder` overlay window.
pub fn set_recorder_passthrough<R: Runtime>(
    app: &AppHandle<R>,
    passthrough: bool,
) -> AppResult<()> {
    let win = get_window(app, WINDOW_RECORDER)?;
    win.set_ignore_cursor_events(passthrough)?;
    Ok(())
}

/// Clamps a logical frame reported by the recorder frontend to the supported
/// recorder size range.
pub fn clamp_recorder_frame(width: f64, height: f64) -> AppResult<(f64, f64)> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(AppError::invalid_arg(
            "Recorder width and height must be positive finite numbers",
        ));
    }
    Ok((
        width.clamp(RECORDER_MIN_WIDTH, RECORDER_MAX_WIDTH),
        height.clamp(RECORDER_MIN_HEIGHT, RECORDER_MAX_HEIGHT),
    ))
}

/// Resizes the `recorder` overlay to the logical content size reported by the
/// frontend and re-runs the placement (monitor selection, physical-pixel
/// conversion, work-area clamping) so the frame stays correct while resizing.
pub fn resize_recorder_window<R: Runtime>(
    app: &AppHandle<R>,
    width: f64,
    height: f64,
) -> AppResult<()> {
    let frame = clamp_recorder_frame(width, height)?;
    app.state::<AppState>().set_recorder_frame(frame);
    apply_recorder_placement(app).map(|_| ())
}

/// One placement pass of the recorder overlay (kept public for the
/// follow-cursor task and for diagnostics).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecorderPlacement {
    pub source: MonitorSource,
    pub monitor_index: usize,
    pub window: PhysicalRect,
    pub cursor_avoided: bool,
}

fn collect_monitor_geometry<R: Runtime>(win: &WebviewWindow<R>) -> AppResult<Vec<MonitorGeometry>> {
    let monitors = win
        .available_monitors()
        .map_err(|err| AppError::window(format!("Failed to enumerate monitors: {err}")))?;
    let primary_origin = win
        .primary_monitor()
        .ok()
        .flatten()
        .map(|monitor| *monitor.position())
        .unwrap_or(PhysicalPosition::new(0, 0));

    Ok(monitors
        .iter()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            let area = monitor.work_area();
            MonitorGeometry {
                bounds: PhysicalRect::new(
                    position.x,
                    position.y,
                    size.width as i32,
                    size.height as i32,
                ),
                work_area: PhysicalRect::new(
                    area.position.x,
                    area.position.y,
                    area.size.width as i32,
                    area.size.height as i32,
                ),
                scale_factor: monitor.scale_factor(),
                is_primary: *position == primary_origin,
            }
        })
        .collect())
}

fn window_raw_handle<R: Runtime>(win: &WebviewWindow<R>) -> Option<placement::RawWindowHandle> {
    win.hwnd().ok().map(|hwnd| hwnd.0 as isize)
}

/// Computes the placement for the recorder overlay on the display that holds
/// the cursor (then the foreground window, then the primary display), in
/// physical pixels, and applies it unless the live window already matches.
pub fn apply_recorder_placement<R: Runtime>(app: &AppHandle<R>) -> AppResult<RecorderPlacement> {
    let win = get_window(app, WINDOW_RECORDER)?;
    let (width, height) = app
        .state::<AppState>()
        .recorder_frame()
        .unwrap_or((RECORDER_DEFAULT_WIDTH, RECORDER_DEFAULT_HEIGHT));

    let monitors = collect_monitor_geometry(&win)?;
    let request = PlacementRequest {
        monitors: &monitors,
        cursor: placement::cursor_position(),
        focused_center: placement::foreground_window_center(),
        width,
        height,
        bottom_margin: RECORDER_BOTTOM_MARGIN_LOGICAL,
        cursor_padding: RECORDER_CURSOR_PADDING_LOGICAL,
    };
    let placed = place_bottom_center(request)
        .map_err(|err| AppError::window(format!("Recorder placement failed: {err:?}")))?;
    let result = RecorderPlacement {
        source: placed.source,
        monitor_index: placed.monitor_index,
        window: placed.window,
        cursor_avoided: placed.cursor_avoided,
    };

    let already_applied = window_raw_handle(&win)
        .and_then(placement::window_rect)
        .is_some_and(|actual| rects_match(actual, placed.window));
    if already_applied {
        return Ok(result);
    }

    // Position first: moving to a display with another scale factor makes the
    // window system rescale the window, so the physical size is applied last.
    win.set_position(PhysicalPosition::new(placed.window.x, placed.window.y))?;
    win.set_size(PhysicalSize::new(
        placed.window.width as u32,
        placed.window.height as u32,
    ))?;
    tracing::debug!(
        monitor = placed.monitor_index,
        source = ?placed.source,
        x = placed.window.x,
        y = placed.window.y,
        width = placed.window.width,
        height = placed.window.height,
        cursor_avoided = placed.cursor_avoided,
        "Recorder window placed"
    );
    Ok(result)
}

/// Returns the foreground to `before` when showing one of our overlays moved
/// it onto the overlay itself. It never pulls focus away from another
/// application: when the foreground is any window other than ours, nothing
/// is touched. `what` names the overlay in the log.
fn preserve_foreground(
    what: &'static str,
    own: Option<placement::RawWindowHandle>,
    before: Option<isize>,
) {
    let Some(own) = own else {
        return;
    };
    let Some(after) = placement::foreground_window_raw() else {
        return;
    };
    if after != own {
        return;
    }
    match before {
        Some(previous) if previous != own => {
            let restored = placement::set_foreground_window_raw(previous);
            if restored {
                tracing::info!(
                    window = what,
                    "Showing the window briefly took the foreground; it was returned to the previous window"
                );
            } else {
                tracing::warn!(
                    window = what,
                    "Showing the window took the foreground and the previous window could not be restored"
                );
            }
        }
        _ => {
            tracing::warn!(
                window = what,
                "Showing the window took the foreground and no previous window was recorded"
            )
        }
    }
}

/// Whether the follow-cursor pass has work to do: the cursor moved to another
/// display, or the live window rectangle no longer matches the applied one
/// (for example after the window system rescaled it on a DPI change).
fn follow_needs_reposition(
    cursor: Option<crate::win32::placement::PhysicalPoint>,
    cursor_monitor: isize,
    window_monitor: isize,
    actual: Option<PhysicalRect>,
    expected: PhysicalRect,
) -> bool {
    if cursor.is_none() || cursor_monitor == 0 {
        // Cursor position unknown, or outside every display: nothing to follow.
        return false;
    }
    if cursor_monitor != window_monitor {
        return true;
    }
    match actual {
        Some(actual) => !rects_match(actual, expected),
        None => true,
    }
}

/// While the overlay is visible, checks four times per second whether the
/// cursor moved to another display and re-places the window when it did. Each
/// idle check is three Win32 queries with no cross-thread call.
fn start_recorder_follow<R: Runtime>(app: AppHandle<R>, own: Option<placement::RawWindowHandle>) {
    let generation = RECORDER_FOLLOW_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(async move {
        let mut expected: Option<PhysicalRect> = None;
        loop {
            tokio::time::sleep(RECORDER_FOLLOW_INTERVAL).await;
            if RECORDER_FOLLOW_GENERATION.load(Ordering::SeqCst) != generation {
                break;
            }
            let Some(raw) = own else {
                break;
            };
            if !placement::is_window_visible(raw) {
                break;
            }
            let cursor = placement::cursor_position();
            let needs_move = follow_needs_reposition(
                cursor,
                cursor.map(placement::monitor_handle_at_point).unwrap_or(0),
                placement::monitor_handle_of_window(raw),
                placement::window_rect(raw),
                expected.unwrap_or(PhysicalRect::new(0, 0, 0, 0)),
            );
            if !needs_move {
                continue;
            }
            match apply_recorder_placement(&app) {
                Ok(placement) => expected = Some(placement.window),
                Err(err) => {
                    tracing::debug!(error = %err, "Recorder follow-cursor placement skipped");
                }
            }
        }
    });
}

/// Shows the `recorder` overlay without taking the keyboard focus: keystrokes
/// must keep reaching the application the user dictates into.
///
/// The window is sized and placed while still hidden, so the first visible
/// frame is already on the display that holds the cursor; then it is shown
/// and the foreground is verified and returned if it drifted onto the overlay.
pub fn show_recorder_window<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let win = get_window(app, WINDOW_RECORDER)?;
    let foreground_before = placement::foreground_window_raw();
    let own = window_raw_handle(&win);

    if let Err(err) = apply_recorder_placement(app) {
        tracing::warn!(error = %err, "Recorder placement before show failed");
    }
    let _ = win.set_always_on_top(true);
    win.show()?;
    preserve_foreground(WINDOW_RECORDER, own, foreground_before);
    start_recorder_follow(app.clone(), own);
    Ok(())
}

pub fn hide_recorder_window<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    // Stop the follow-cursor task at its next wake-up.
    RECORDER_FOLLOW_GENERATION.fetch_add(1, Ordering::SeqCst);
    let win = get_window(app, WINDOW_RECORDER)?;
    win.hide()?;
    Ok(())
}

pub fn hide_toast_notice_window<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let win = get_window(app, WINDOW_TOAST_NOTICE)?;
    win.hide()?;
    Ok(())
}

/// Rectangle of the notice window: centred at the top of the work area of the
/// display that holds the cursor (then the foreground window, then the
/// primary display), in physical pixels for the scale factor of that display.
pub fn compute_toast_notice_placement(
    monitors: &[MonitorGeometry],
    cursor: Option<PhysicalPoint>,
    focused_center: Option<PhysicalPoint>,
) -> Result<Placement, PlacementError> {
    place_top_center(TopCenterRequest {
        monitors,
        cursor,
        focused_center,
        width: TOAST_NOTICE_WIDTH_LOGICAL,
        height: TOAST_NOTICE_HEIGHT_LOGICAL,
        top_margin: TOAST_NOTICE_TOP_MARGIN_LOGICAL,
    })
}

/// Shows a notice (typing hint, learned hot words) in the `toast-notice`
/// window without taking the keyboard focus, and sends `payload` to that
/// window only.
///
/// The window is placed and reset to the default size while still hidden, so
/// the first visible frame is already in position; the notice page then asks
/// for the height its content needs.
pub fn show_toast_notice_window<R: Runtime>(
    app: &AppHandle<R>,
    payload: &ToastNoticeShowPayload,
) -> AppResult<()> {
    let win = get_window(app, WINDOW_TOAST_NOTICE)?;
    let foreground_before = placement::foreground_window_raw();
    let own = window_raw_handle(&win);

    let monitors = collect_monitor_geometry(&win)?;
    match compute_toast_notice_placement(
        &monitors,
        placement::cursor_position(),
        placement::foreground_window_center(),
    ) {
        Ok(placed) => {
            // Position first: moving to a display with another scale factor
            // makes the window system rescale the window, so the physical
            // size is applied last.
            win.set_position(PhysicalPosition::new(placed.window.x, placed.window.y))?;
            win.set_size(PhysicalSize::new(
                placed.window.width as u32,
                placed.window.height as u32,
            ))?;
            tracing::debug!(
                monitor = placed.monitor_index,
                source = ?placed.source,
                x = placed.window.x,
                y = placed.window.y,
                width = placed.window.width,
                height = placed.window.height,
                "Notice window placed"
            );
        }
        Err(err) => {
            // The notice can still be shown where the window system put it.
            tracing::warn!(error = ?err, "Notice placement failed; the window is shown where it is");
        }
    }
    let _ = win.set_always_on_top(true);
    win.show()?;
    preserve_foreground(WINDOW_TOAST_NOTICE, own, foreground_before);
    app.emit_to(WINDOW_TOAST_NOTICE, EVENT_TOAST_NOTICE_SHOW, payload)?;
    Ok(())
}

/// Emits high-frequency `dictation:state` snapshots ONLY to `recorder` and `main`
/// windows (never broadcasting to hidden secondary windows, per `architecture.md` §3),
/// and refreshes the tray status row and tooltip.
pub fn emit_dictation_state<R: Runtime>(app: &AppHandle<R>, snapshot: &DictationState) {
    let _ = app.emit_to(WINDOW_RECORDER, EVENT_DICTATION_STATE, snapshot);
    let _ = app.emit_to(WINDOW_MAIN, EVENT_DICTATION_STATE, snapshot);
    crate::tray::on_dictation_state(app, snapshot);
}

/// Broadcasts `settings:changed` to all windows and refreshes the tray
/// (language, hotkey labels, start-at-login state).
pub fn emit_settings_changed<R: Runtime>(app: &AppHandle<R>, settings: &Settings) {
    let _ = app.emit(EVENT_SETTINGS_CHANGED, settings);
    crate::tray::on_settings_changed(app, settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        scale: f64,
        primary: bool,
    ) -> MonitorGeometry {
        MonitorGeometry {
            bounds: PhysicalRect::new(x, y, width, height),
            // A task bar of 40 pixels at the bottom of the display.
            work_area: PhysicalRect::new(x, y, width, height - 40),
            scale_factor: scale,
            is_primary: primary,
        }
    }

    fn point(x: i32, y: i32) -> Option<PhysicalPoint> {
        Some(PhysicalPoint { x, y })
    }

    #[test]
    fn the_notice_is_centred_at_the_top_of_the_primary_work_area() {
        let monitors = vec![monitor(0, 0, 1920, 1080, 1.0, true)];
        let placed = compute_toast_notice_placement(&monitors, point(500, 900), point(400, 300))
            .expect("placement");
        assert_eq!(placed.source, MonitorSource::Cursor);
        assert_eq!(placed.window, PhysicalRect::new(780, 16, 360, 96));
    }

    #[test]
    fn the_notice_is_scaled_by_the_display_scale_factor() {
        let monitors = vec![monitor(0, 0, 1920, 1080, 1.5, true)];
        let placed = compute_toast_notice_placement(&monitors, None, None).expect("placement");
        assert_eq!(placed.source, MonitorSource::Primary);
        // 360 × 96 logical pixels are 540 × 144 physical pixels; the margin
        // of 16 logical pixels is 24 physical pixels.
        assert_eq!(placed.window, PhysicalRect::new(690, 24, 540, 144));
    }

    #[test]
    fn the_notice_follows_the_cursor_to_another_display() {
        let monitors = vec![
            monitor(0, 0, 1920, 1080, 1.0, true),
            monitor(1920, 0, 2560, 1440, 2.0, false),
        ];
        let placed =
            compute_toast_notice_placement(&monitors, point(3000, 700), None).expect("placement");
        assert_eq!(placed.monitor_index, 1);
        assert_eq!(placed.source, MonitorSource::Cursor);
        // 720 × 192 physical pixels on the second display, whose work area
        // starts at x = 1920.
        assert_eq!(placed.window, PhysicalRect::new(2840, 32, 720, 192));
        let on_primary =
            compute_toast_notice_placement(&monitors, point(100, 100), None).expect("placement");
        assert_eq!(on_primary.monitor_index, 0);
        assert_eq!(on_primary.window, PhysicalRect::new(780, 16, 360, 96));
    }

    #[test]
    fn the_notice_has_no_placement_without_displays() {
        assert!(compute_toast_notice_placement(&[], None, None).is_err());
    }

    #[test]
    fn clamp_recorder_frame_rejects_invalid_sizes() {
        assert!(clamp_recorder_frame(0.0, 100.0).is_err());
        assert!(clamp_recorder_frame(-5.0, 100.0).is_err());
        assert!(clamp_recorder_frame(f64::NAN, 100.0).is_err());
        assert!(clamp_recorder_frame(300.0, f64::INFINITY).is_err());
    }

    #[test]
    fn clamp_recorder_frame_limits_sizes_to_the_supported_range() {
        assert_eq!(clamp_recorder_frame(300.0, 120.0).unwrap(), (300.0, 120.0));
        assert_eq!(
            clamp_recorder_frame(2000.0, 10.0).unwrap(),
            (RECORDER_MAX_WIDTH, RECORDER_MIN_HEIGHT)
        );
    }

    #[test]
    fn follow_ignores_an_unknown_or_offscreen_cursor() {
        let expected = PhysicalRect::new(750, 772, 420, 220);
        let actual = Some(expected);
        assert!(!follow_needs_reposition(None, 0, 7, actual, expected));
        assert!(!follow_needs_reposition(
            Some(PhysicalPoint { x: 5000, y: 5000 }),
            0,
            7,
            actual,
            expected
        ));
    }

    #[test]
    fn follow_repositions_when_the_cursor_changed_display() {
        let expected = PhysicalRect::new(750, 772, 420, 220);
        assert!(follow_needs_reposition(
            Some(PhysicalPoint { x: 2500, y: 500 }),
            9,
            7,
            Some(expected),
            expected
        ));
    }

    #[test]
    fn follow_repositions_when_the_live_rectangle_drifted() {
        let expected = PhysicalRect::new(750, 772, 420, 220);
        let drifted = PhysicalRect::new(750, 772, 420, 260);
        assert!(follow_needs_reposition(
            Some(PhysicalPoint { x: 960, y: 500 }),
            7,
            7,
            Some(drifted),
            expected
        ));
        assert!(follow_needs_reposition(
            Some(PhysicalPoint { x: 960, y: 500 }),
            7,
            7,
            None,
            expected
        ));
        // A one-pixel rounding difference is not drift.
        let rounded = PhysicalRect::new(751, 771, 420, 220);
        assert!(!follow_needs_reposition(
            Some(PhysicalPoint { x: 960, y: 500 }),
            7,
            7,
            Some(rounded),
            expected
        ));
    }
}
