//! Physical-pixel placement for the recorder overlay window.
//!
//! The geometry is pure (no Win32, no Tauri) so every rule can be unit-tested:
//! monitor selection (cursor display, then foreground-window display, then the
//! primary display), conversion of the logical frame reported by the frontend
//! to physical pixels on the target display's scale factor, clamping inside the
//! work area, and keeping the mouse cursor and its surroundings uncovered.
//! The small Win32 queries at the bottom feed the math with live geometry.

/// A point in virtual-screen physical pixels (multi-monitor coordinates may be negative).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalPoint {
    pub x: i32,
    pub y: i32,
}

/// A rectangle in virtual-screen physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PhysicalRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Exclusive right edge.
    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.width)
    }

    /// Exclusive bottom edge.
    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.height)
    }

    /// Half-open containment: the right and bottom edges are outside.
    pub fn contains(&self, point: PhysicalPoint) -> bool {
        point.x >= self.x && point.x < self.right() && point.y >= self.y && point.y < self.bottom()
    }

    pub fn center(&self) -> PhysicalPoint {
        PhysicalPoint {
            x: self.x.saturating_add(self.width / 2),
            y: self.y.saturating_add(self.height / 2),
        }
    }
}

/// Which input decided the display the overlay is placed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorSource {
    Cursor,
    FocusedWindow,
    Primary,
}

/// Geometry of one display, in virtual-screen physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorGeometry {
    pub bounds: PhysicalRect,
    /// The taskbar-free rectangle reported by the system.
    pub work_area: PhysicalRect,
    /// Logical-to-physical scale (1.0, 1.25, 1.5, 2.0, ...).
    pub scale_factor: f64,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementError {
    NoMonitors,
    InvalidSize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacementRequest<'a> {
    pub monitors: &'a [MonitorGeometry],
    pub cursor: Option<PhysicalPoint>,
    pub focused_center: Option<PhysicalPoint>,
    /// Logical (CSS pixel) frame size reported by the recorder frontend.
    pub width: f64,
    pub height: f64,
    /// Logical distance between the bar and the bottom of the work area.
    pub bottom_margin: f64,
    /// Logical minimum distance kept between the mouse cursor and the bar.
    pub cursor_padding: f64,
}

/// Request for a window shown at the top centre of a display (toast notices).
#[derive(Debug, Clone, Copy)]
pub struct TopCenterRequest<'a> {
    pub monitors: &'a [MonitorGeometry],
    pub cursor: Option<PhysicalPoint>,
    pub focused_center: Option<PhysicalPoint>,
    /// Logical (CSS pixel) size of the window.
    pub width: f64,
    pub height: f64,
    /// Logical distance between the window and the top of the work area.
    pub top_margin: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub monitor_index: usize,
    pub source: MonitorSource,
    pub window: PhysicalRect,
    /// `true` when the bottom-centre slot would have covered the cursor and
    /// the bar was moved away from it.
    pub cursor_avoided: bool,
}

fn monitor_containing(
    monitors: &[MonitorGeometry],
    point: PhysicalPoint,
) -> Option<(usize, &MonitorGeometry)> {
    let mut first: Option<(usize, &MonitorGeometry)> = None;
    for (index, monitor) in monitors.iter().enumerate() {
        if monitor.bounds.contains(point) {
            // Mirrored displays report the same rectangle: prefer the primary.
            if monitor.is_primary {
                return Some((index, monitor));
            }
            if first.is_none() {
                first = Some((index, monitor));
            }
        }
    }
    first
}

/// Picks the display for the overlay: the one holding the cursor, otherwise
/// the one holding the centre of the foreground window, otherwise the primary
/// display, otherwise the first one. Returns the monitor index as well.
pub fn select_monitor(
    monitors: &[MonitorGeometry],
    cursor: Option<PhysicalPoint>,
    focused_center: Option<PhysicalPoint>,
) -> Option<(usize, &MonitorGeometry, MonitorSource)> {
    if let Some((index, monitor)) = cursor.and_then(|point| monitor_containing(monitors, point)) {
        return Some((index, monitor, MonitorSource::Cursor));
    }
    if let Some((index, monitor)) =
        focused_center.and_then(|point| monitor_containing(monitors, point))
    {
        return Some((index, monitor, MonitorSource::FocusedWindow));
    }
    if let Some(index) = monitors.iter().position(|monitor| monitor.is_primary) {
        return Some((index, &monitors[index], MonitorSource::Primary));
    }
    monitors
        .first()
        .map(|monitor| (0, monitor, MonitorSource::Primary))
}

/// Number of empty pixels between `point` and `rect` on an axis; negative when
/// the point is inside the rectangle on that axis.
fn gap_to_rect(rect: PhysicalRect, point: PhysicalPoint) -> (i32, i32) {
    let gap_x = if point.x < rect.x {
        rect.x - point.x - 1
    } else {
        point.x.saturating_sub(rect.right())
    };
    let gap_y = if point.y < rect.y {
        rect.y - point.y - 1
    } else {
        point.y.saturating_sub(rect.bottom())
    };
    (gap_x, gap_y)
}

/// `true` when at least `padding` empty pixels separate `point` from `rect`
/// horizontally or vertically.
fn is_clear_of(rect: PhysicalRect, point: PhysicalPoint, padding: i32) -> bool {
    let (gap_x, gap_y) = gap_to_rect(rect, point);
    gap_x >= padding || gap_y >= padding
}

fn clamp_coordinate(value: i32, min: i32, max: i32) -> i32 {
    if max < min {
        min
    } else {
        value.clamp(min, max)
    }
}

/// Clamps a rectangle of the given size inside `area` (top-left when larger).
fn clamp_into(area: PhysicalRect, x: i32, y: i32, width: i32, height: i32) -> PhysicalRect {
    let max_x = area.x.saturating_add(area.width.saturating_sub(width));
    let max_y = area.y.saturating_add(area.height.saturating_sub(height));
    PhysicalRect::new(
        clamp_coordinate(x, area.x, max_x),
        clamp_coordinate(y, area.y, max_y),
        width,
        height,
    )
}

/// Places the overlay bar in the lower area of the selected display, centred
/// horizontally, `bottom_margin` logical pixels above the work-area bottom.
/// The window size is capped to the work area. When the mouse cursor (plus a
/// padding halo) would be covered, the bar is moved to the side with more room,
/// then to the other side, then above the cursor; if none fits inside the work
/// area the centred position is kept and `cursor_avoided` is `false`.
pub fn place_bottom_center(request: PlacementRequest<'_>) -> Result<Placement, PlacementError> {
    let monitors = request.monitors;
    let (monitor_index, monitor, source) =
        select_monitor(monitors, request.cursor, request.focused_center)
            .ok_or(PlacementError::NoMonitors)?;

    if !request.width.is_finite()
        || !request.height.is_finite()
        || request.width <= 0.0
        || request.height <= 0.0
    {
        return Err(PlacementError::InvalidSize);
    }

    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.0 {
        monitor.scale_factor
    } else {
        1.0
    };
    let area = if monitor.work_area.width > 0 && monitor.work_area.height > 0 {
        monitor.work_area
    } else {
        monitor.bounds
    };
    if area.width <= 0 || area.height <= 0 {
        return Err(PlacementError::NoMonitors);
    }

    let physical_width = (request.width * scale)
        .round()
        .clamp(1.0, f64::from(area.width)) as i32;
    let physical_height = (request.height * scale)
        .round()
        .clamp(1.0, f64::from(area.height)) as i32;
    let margin = (request.bottom_margin.max(0.0) * scale).round() as i32;
    let padding = (request.cursor_padding.max(0.0) * scale).round() as i32;

    let centered_x = area
        .x
        .saturating_add(area.width.saturating_sub(physical_width) / 2);
    let centered_y = area.y.saturating_add(
        area.height
            .saturating_sub(physical_height)
            .saturating_sub(margin),
    );
    let base = clamp_into(
        area,
        centered_x,
        centered_y,
        physical_width,
        physical_height,
    );

    let Some(cursor) = request.cursor else {
        return Ok(Placement {
            monitor_index,
            source,
            window: base,
            cursor_avoided: false,
        });
    };
    if is_clear_of(base, cursor, padding) {
        return Ok(Placement {
            monitor_index,
            source,
            window: base,
            cursor_avoided: false,
        });
    }

    let area_center_x = area.center().x;
    let shift_left_x = cursor
        .x
        .saturating_sub(physical_width)
        .saturating_sub(padding);
    let shift_right_x = cursor.x.saturating_add(padding).saturating_add(1);
    let above_y = cursor
        .y
        .saturating_sub(physical_height)
        .saturating_sub(padding);
    let horizontal_order = if cursor.x >= area_center_x {
        [shift_left_x, shift_right_x]
    } else {
        [shift_right_x, shift_left_x]
    };

    for candidate_x in horizontal_order {
        let candidate = clamp_into(area, candidate_x, base.y, physical_width, physical_height);
        if is_clear_of(candidate, cursor, padding) {
            return Ok(Placement {
                monitor_index,
                source,
                window: candidate,
                cursor_avoided: true,
            });
        }
    }
    let above = clamp_into(area, base.x, above_y, physical_width, physical_height);
    if is_clear_of(above, cursor, padding) {
        return Ok(Placement {
            monitor_index,
            source,
            window: above,
            cursor_avoided: true,
        });
    }

    Ok(Placement {
        monitor_index,
        source,
        window: base,
        cursor_avoided: false,
    })
}

/// Places a window horizontally centred at the top of the work area of the
/// display that holds the cursor (then the foreground window, then the primary
/// display). The logical size and margin are converted with that display's
/// scale factor; the window is capped to the work area and never leaves it.
pub fn place_top_center(request: TopCenterRequest<'_>) -> Result<Placement, PlacementError> {
    let (monitor_index, monitor, source) =
        select_monitor(request.monitors, request.cursor, request.focused_center)
            .ok_or(PlacementError::NoMonitors)?;

    if !request.width.is_finite()
        || !request.height.is_finite()
        || request.width <= 0.0
        || request.height <= 0.0
    {
        return Err(PlacementError::InvalidSize);
    }
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.0 {
        monitor.scale_factor
    } else {
        1.0
    };
    let area = if monitor.work_area.width > 0 && monitor.work_area.height > 0 {
        monitor.work_area
    } else {
        monitor.bounds
    };
    if area.width <= 0 || area.height <= 0 {
        return Err(PlacementError::NoMonitors);
    }

    let physical_width = (request.width * scale)
        .round()
        .clamp(1.0, f64::from(area.width)) as i32;
    let physical_height = (request.height * scale)
        .round()
        .clamp(1.0, f64::from(area.height)) as i32;
    let margin = (request.top_margin.max(0.0) * scale).round() as i32;
    let centered_x = area
        .x
        .saturating_add(area.width.saturating_sub(physical_width) / 2);
    let top_y = area.y.saturating_add(margin);

    Ok(Placement {
        monitor_index,
        source,
        window: clamp_into(area, centered_x, top_y, physical_width, physical_height),
        cursor_avoided: false,
    })
}

/// `true` when the live window rectangle already matches the target within a
/// one-pixel tolerance on every edge.
pub fn rects_match(actual: PhysicalRect, expected: PhysicalRect) -> bool {
    let close = |a: i32, b: i32| (a - b).abs() <= 1;
    close(actual.x, expected.x)
        && close(actual.y, expected.y)
        && close(actual.width, expected.width)
        && close(actual.height, expected.height)
}

// ---------------------------------------------------------------------------
// Win32 queries (return `None` off Windows so the math stays testable).
// ---------------------------------------------------------------------------

/// Raw window handle value (`HWND` as integer) shared with the Tauri window.
pub type RawWindowHandle = isize;

#[cfg(windows)]
pub fn cursor_position() -> Option<PhysicalPoint> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some(PhysicalPoint {
        x: point.x,
        y: point.y,
    })
}

#[cfg(not(windows))]
pub fn cursor_position() -> Option<PhysicalPoint> {
    None
}

/// Centre of the current foreground top-level window, in physical pixels.
#[cfg(windows)]
pub fn foreground_window_center() -> Option<PhysicalPoint> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};

    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_invalid() {
        return None;
    }
    let mut rect = RECT::default();
    unsafe { GetWindowRect(foreground, &mut rect) }.ok()?;
    Some(
        PhysicalRect::new(
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        )
        .center(),
    )
}

#[cfg(not(windows))]
pub fn foreground_window_center() -> Option<PhysicalPoint> {
    None
}

/// Current outer rectangle of the window identified by `handle`.
#[cfg(windows)]
pub fn window_rect(handle: RawWindowHandle) -> Option<PhysicalRect> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow};

    let hwnd = HWND(handle as *mut c_void);
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return None;
    }
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(PhysicalRect::new(
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    ))
}

#[cfg(not(windows))]
pub fn window_rect(_handle: RawWindowHandle) -> Option<PhysicalRect> {
    None
}

/// Whether the window identified by `handle` is currently shown.
#[cfg(windows)]
pub fn is_window_visible(handle: RawWindowHandle) -> bool {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    unsafe { IsWindowVisible(HWND(handle as *mut c_void)) }.as_bool()
}

#[cfg(not(windows))]
pub fn is_window_visible(_handle: RawWindowHandle) -> bool {
    false
}

/// Raw handle of the current foreground window.
#[cfg(windows)]
pub fn foreground_window_raw() -> Option<RawWindowHandle> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_invalid() {
        None
    } else {
        Some(foreground.0 as isize)
    }
}

#[cfg(not(windows))]
pub fn foreground_window_raw() -> Option<RawWindowHandle> {
    None
}

/// Returns the foreground to `handle` (only used when focus drifted onto one of
/// our own overlay windows, never to pull focus away from another program).
#[cfg(windows)]
pub fn set_foreground_window_raw(handle: RawWindowHandle) -> bool {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;

    unsafe { SetForegroundWindow(HWND(handle as *mut c_void)) }.as_bool()
}

#[cfg(not(windows))]
pub fn set_foreground_window_raw(_handle: RawWindowHandle) -> bool {
    false
}

/// Opaque handle of the display that holds `point` (0 when the point lies on
/// no display). Only compared for equality with
/// [`monitor_handle_of_window`]; never dereferenced.
#[cfg(windows)]
pub fn monitor_handle_at_point(point: PhysicalPoint) -> isize {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};

    unsafe {
        MonitorFromPoint(
            POINT {
                x: point.x,
                y: point.y,
            },
            MONITOR_DEFAULTTONULL,
        )
    }
    .0 as isize
}

#[cfg(not(windows))]
pub fn monitor_handle_at_point(_point: PhysicalPoint) -> isize {
    0
}

/// Opaque handle of the display that holds the largest part of the window
/// identified by `handle` (0 for an invalid window).
#[cfg(windows)]
pub fn monitor_handle_of_window(handle: RawWindowHandle) -> isize {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONULL};

    unsafe { MonitorFromWindow(HWND(handle as *mut c_void), MONITOR_DEFAULTTONULL) }.0 as isize
}

#[cfg(not(windows))]
pub fn monitor_handle_of_window(_handle: RawWindowHandle) -> isize {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARGIN: f64 = 48.0;
    const PADDING: f64 = 12.0;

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
            work_area: PhysicalRect::new(x, y, width, height - 40),
            scale_factor: scale,
            is_primary: primary,
        }
    }

    fn request<'a>(
        monitors: &'a [MonitorGeometry],
        cursor: Option<PhysicalPoint>,
        focused: Option<PhysicalPoint>,
        width: f64,
        height: f64,
    ) -> PlacementRequest<'a> {
        PlacementRequest {
            monitors,
            cursor,
            focused_center: focused,
            width,
            height,
            bottom_margin: MARGIN,
            cursor_padding: PADDING,
        }
    }

    fn point(x: i32, y: i32) -> Option<PhysicalPoint> {
        Some(PhysicalPoint { x, y })
    }

    fn single(scale: f64) -> Vec<MonitorGeometry> {
        vec![monitor(0, 0, 1920, 1080, scale, true)]
    }

    #[test]
    fn rect_contains_is_half_open() {
        let rect = PhysicalRect::new(10, 20, 100, 50);
        assert!(rect.contains(PhysicalPoint { x: 10, y: 20 }));
        assert!(rect.contains(PhysicalPoint { x: 109, y: 69 }));
        assert!(!rect.contains(PhysicalPoint { x: 110, y: 69 }));
        assert!(!rect.contains(PhysicalPoint { x: 109, y: 70 }));
        assert_eq!(rect.center(), PhysicalPoint { x: 60, y: 45 });
    }

    #[test]
    fn selects_cursor_monitor_then_foreground_then_primary() {
        let monitors = vec![
            monitor(0, 0, 1920, 1080, 1.0, true),
            monitor(-1280, 0, 1280, 1024, 1.0, false),
            monitor(1920, 0, 2560, 1440, 1.5, false),
        ];

        let (index, _, source) =
            select_monitor(&monitors, point(-500, 300), point(2000, 300)).expect("cursor monitor");
        assert_eq!((index, source), (1, MonitorSource::Cursor));

        let (index, _, source) =
            select_monitor(&monitors, None, point(2000, 300)).expect("foreground monitor");
        assert_eq!((index, source), (2, MonitorSource::FocusedWindow));

        let (index, _, source) = select_monitor(&monitors, None, None).expect("primary");
        assert_eq!((index, source), (0, MonitorSource::Primary));

        // A point outside every display falls through to the next source.
        let (index, _, source) =
            select_monitor(&monitors, point(99_999, 99_999), None).expect("primary fallback");
        assert_eq!((index, source), (0, MonitorSource::Primary));
    }

    #[test]
    fn selects_primary_when_cursor_is_on_mirrored_displays() {
        let monitors = vec![
            monitor(0, 0, 1920, 1080, 1.0, false),
            monitor(0, 0, 1920, 1080, 1.0, true),
        ];
        let (index, _, source) = select_monitor(&monitors, point(5, 5), None).expect("monitor");
        assert_eq!((index, source), (1, MonitorSource::Cursor));
    }

    #[test]
    fn select_monitor_returns_none_without_monitors() {
        assert!(select_monitor(&[], point(1, 1), point(2, 2)).is_none());
    }

    #[test]
    fn places_bottom_centered_at_scale_one() {
        let monitors = single(1.0);
        let placement = place_bottom_center(request(&monitors, point(10, 10), None, 420.0, 220.0))
            .expect("placement");
        // Work area is 1920 x 1040.
        assert_eq!(placement.window, PhysicalRect::new(750, 772, 420, 220));
        assert_eq!(placement.source, MonitorSource::Cursor);
        assert!(!placement.cursor_avoided);
    }

    #[test]
    fn converts_logical_frame_and_margin_on_higher_scale_monitor() {
        let monitors = vec![
            monitor(0, 0, 1920, 1080, 1.0, true),
            monitor(1920, 0, 2560, 1440, 1.5, false),
        ];
        let placement =
            place_bottom_center(request(&monitors, point(3000, 200), None, 420.0, 220.0))
                .expect("placement");
        assert_eq!(placement.monitor_index, 1);
        // Work area height is 1400. 420 x 220 logical -> 630 x 330 physical; margin 48 -> 72.
        // x = 1920 + (2560 - 630) / 2; y = 1400 - 330 - 72.
        assert_eq!(placement.window, PhysicalRect::new(2885, 998, 630, 330));
    }

    #[test]
    fn supports_negative_monitor_coordinates() {
        let monitors = vec![monitor(-1280, -1024, 1280, 1024, 1.0, false)];
        let placement =
            place_bottom_center(request(&monitors, point(-640, -500), None, 420.0, 220.0))
                .expect("placement");
        // Work area: x in [-1280, 0), y in [-1024, -40).
        // x = -1280 + (1280 - 420) / 2; y = -1024 + 984 - 220 - 48.
        assert_eq!(placement.window, PhysicalRect::new(-850, -308, 420, 220));
    }

    #[test]
    fn caps_window_to_work_area_and_clamps_to_its_origin() {
        let monitors = single(1.0);
        let placement =
            place_bottom_center(request(&monitors, point(10, 10), None, 4000.0, 3000.0))
                .expect("placement");
        assert_eq!(placement.window, PhysicalRect::new(0, 0, 1920, 1040));
    }

    #[test]
    fn rejects_invalid_sizes_and_missing_monitors() {
        let monitors = single(1.0);
        assert_eq!(
            place_bottom_center(request(&monitors, None, None, 0.0, 10.0)).unwrap_err(),
            PlacementError::InvalidSize
        );
        assert_eq!(
            place_bottom_center(request(&monitors, None, None, f64::NAN, 10.0)).unwrap_err(),
            PlacementError::InvalidSize
        );
        assert_eq!(
            place_bottom_center(request(&[], None, None, 10.0, 10.0)).unwrap_err(),
            PlacementError::NoMonitors
        );
    }

    #[test]
    fn treats_non_positive_scale_as_one() {
        let mut monitors = single(0.0);
        let placement = place_bottom_center(request(&monitors, point(10, 10), None, 420.0, 220.0))
            .expect("placement");
        assert_eq!(placement.window, PhysicalRect::new(750, 772, 420, 220));

        monitors[0].scale_factor = f64::NAN;
        let placement = place_bottom_center(request(&monitors, point(10, 10), None, 420.0, 220.0))
            .expect("placement");
        assert_eq!(placement.window, PhysicalRect::new(750, 772, 420, 220));
    }

    #[test]
    fn falls_back_to_bounds_when_work_area_is_degenerate() {
        let mut monitors = single(1.0);
        monitors[0].work_area = PhysicalRect::new(0, 0, 0, 0);
        let placement = place_bottom_center(request(&monitors, point(10, 10), None, 420.0, 220.0))
            .expect("placement");
        assert_eq!(placement.window, PhysicalRect::new(750, 812, 420, 220));
    }

    #[test]
    fn shifts_away_from_cursor_that_bottom_center_would_cover() {
        let monitors = single(1.0);
        // Base slot is x in [750, 1170), y in [772, 992). Cursor in the right half of it.
        let cursor = PhysicalPoint { x: 1100, y: 800 };
        let placement = place_bottom_center(request(&monitors, Some(cursor), None, 420.0, 220.0))
            .expect("placement");
        assert!(placement.cursor_avoided);
        // Cursor is right of the area centre, so the bar moves left of the cursor.
        assert_eq!(
            placement.window,
            PhysicalRect::new(1100 - 420 - 12, 772, 420, 220)
        );
        let area = monitors[0].work_area;
        assert!(placement.window.x >= area.x);
        assert!(placement.window.right() <= area.right());
        assert!(is_clear_of(placement.window, cursor, 12));
    }

    #[test]
    fn shifts_right_when_cursor_is_in_left_half() {
        let monitors = single(1.0);
        let cursor = PhysicalPoint { x: 800, y: 800 };
        let placement = place_bottom_center(request(&monitors, Some(cursor), None, 420.0, 220.0))
            .expect("placement");
        assert!(placement.cursor_avoided);
        assert_eq!(
            placement.window,
            PhysicalRect::new(800 + 12 + 1, 772, 420, 220)
        );
        assert!(is_clear_of(placement.window, cursor, 12));
    }

    #[test]
    fn keeps_centered_slot_when_cursor_is_clear_of_it() {
        let monitors = single(1.0);
        let placement = place_bottom_center(request(&monitors, point(10, 10), None, 420.0, 220.0))
            .expect("placement");
        assert_eq!(placement.window, PhysicalRect::new(750, 772, 420, 220));
        assert!(!placement.cursor_avoided);

        // Twelve empty pixels left of the bar (750 - 12 - 1 = 737) are just enough.
        let placement =
            place_bottom_center(request(&monitors, point(737, 800), None, 420.0, 220.0))
                .expect("placement");
        assert!(!placement.cursor_avoided);
        // One pixel closer leaves only eleven empty pixels and triggers the shift.
        let placement =
            place_bottom_center(request(&monitors, point(739, 800), None, 420.0, 220.0))
                .expect("placement");
        assert!(placement.cursor_avoided);
    }

    #[test]
    fn moves_above_cursor_when_horizontal_shifts_do_not_fit() {
        // A narrow work area (500 px wide) with a 420 px bar: neither side fits.
        let monitors = vec![monitor(0, 0, 500, 1000, 1.0, true)];
        let cursor = PhysicalPoint { x: 250, y: 700 };
        let placement = place_bottom_center(request(&monitors, Some(cursor), None, 420.0, 220.0))
            .expect("placement");
        assert!(placement.cursor_avoided);
        // Work area height 960: base y = 960 - 220 - 48 = 692; above the cursor: 700 - 220 - 12 = 468.
        assert_eq!(placement.window, PhysicalRect::new(40, 468, 420, 220));
        assert!(is_clear_of(placement.window, cursor, 12));
    }

    #[test]
    fn keeps_centered_slot_when_no_candidate_clears_the_cursor() {
        // Bar as large as the work area: nothing can avoid the cursor.
        let monitors = single(1.0);
        let placement =
            place_bottom_center(request(&monitors, point(900, 500), None, 1920.0, 1040.0))
                .expect("placement");
        assert!(!placement.cursor_avoided);
        assert_eq!(placement.window, PhysicalRect::new(0, 0, 1920, 1040));
    }

    #[test]
    fn scales_padding_on_higher_scale_monitor() {
        let monitors = single(2.0);
        // Work area 1920 x 1040; bar 420 x 220 logical -> 840 x 440; base slot x in [540, 1380).
        let cursor = PhysicalPoint { x: 1300, y: 500 };
        let placement = place_bottom_center(request(&monitors, Some(cursor), None, 420.0, 220.0))
            .expect("placement");
        assert!(placement.cursor_avoided);
        // Padding 12 logical -> 24 physical.
        assert_eq!(placement.window.x, 1300 - 840 - 24);
        assert!(is_clear_of(placement.window, cursor, 24));
    }

    fn top_request<'a>(
        monitors: &'a [MonitorGeometry],
        cursor: Option<PhysicalPoint>,
        width: f64,
        height: f64,
    ) -> TopCenterRequest<'a> {
        TopCenterRequest {
            monitors,
            cursor,
            focused_center: None,
            width,
            height,
            top_margin: 16.0,
        }
    }

    #[test]
    fn places_top_centered_at_scale_one() {
        let monitors = single(1.0);
        let placed = place_top_center(top_request(&monitors, point(10, 700), 360.0, 96.0))
            .expect("placement");
        assert_eq!(placed.source, MonitorSource::Cursor);
        assert_eq!(
            placed.window,
            PhysicalRect::new((1920 - 360) / 2, 16, 360, 96)
        );
    }

    #[test]
    fn top_center_follows_the_monitor_scale_and_coordinates() {
        let monitors = vec![
            monitor(0, 0, 1920, 1040, 1.0, true),
            monitor(-2560, -1440, 2560, 1440, 2.0, false),
        ];
        let placed = place_top_center(top_request(&monitors, point(-1000, -800), 360.0, 96.0))
            .expect("placement");
        assert_eq!(placed.monitor_index, 1);
        assert_eq!(
            placed.window,
            PhysicalRect::new(-2560 + (2560 - 720) / 2, -1440 + 32, 720, 192)
        );
    }

    #[test]
    fn top_center_is_capped_to_a_small_work_area() {
        let monitors = vec![monitor(100, 50, 300, 200, 1.0, true)];
        let placed =
            place_top_center(top_request(&monitors, None, 360.0, 96.0)).expect("placement");
        assert_eq!(placed.source, MonitorSource::Primary);
        assert_eq!(placed.window, PhysicalRect::new(100, 66, 300, 96));
        assert_eq!(
            place_top_center(top_request(&monitors, None, 0.0, 96.0)).unwrap_err(),
            PlacementError::InvalidSize
        );
        assert_eq!(
            place_top_center(top_request(&[], None, 360.0, 96.0)).unwrap_err(),
            PlacementError::NoMonitors
        );
    }

    #[test]
    fn rects_match_allows_one_pixel_tolerance() {
        let expected = PhysicalRect::new(100, 200, 300, 400);
        assert!(rects_match(PhysicalRect::new(101, 199, 301, 399), expected));
        assert!(!rects_match(
            PhysicalRect::new(102, 200, 300, 400),
            expected
        ));
        assert!(!rects_match(
            PhysicalRect::new(100, 200, 300, 402),
            expected
        ));
    }

    #[test]
    fn foreign_platform_queries_return_none_without_panic() {
        // The pure side never depends on these; they must stay cheap and safe.
        let _ = cursor_position();
        let _ = foreground_window_center();
        let _ = window_rect(0);
        let _ = is_window_visible(0);
        let _ = foreground_window_raw();
        assert!(!set_foreground_window_raw(0));
        // A null window handle maps to no display; the pair is only used for equality checks.
        assert_eq!(monitor_handle_of_window(0), 0);
        let _ = monitor_handle_at_point(PhysicalPoint { x: 0, y: 0 });
    }
}
