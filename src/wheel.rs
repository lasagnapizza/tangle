//! Scroll events, as the OS hands them to winit and egui, to CEF wheel events.
//!
//! What the OS reported is kept: a wheel notch stays a notch, which Chromium
//! eases as it does in its own windows, and a touchpad's fractional pixels stay
//! exact, so the page moves with the fingers.

use cef::{GestureScrollUnits, WheelInputEvent};
use egui::{MouseWheelUnit, Vec2};

/// How far a wheel notch scrolls in Chromium's own windows: 120 pixels on Linux
/// (measured against the system Chromium), and Chromium's defaults elsewhere.
const NOTCH: f32 = if cfg!(target_os = "macos") {
    40.0
} else if cfg!(target_os = "windows") {
    100.0
} else {
    120.0
};

/// The wheel event for a scroll of `delta` in `unit`, on a page shown at
/// `zoom` screen points per page pixel. The position is left at zero.
pub fn wheel_event(unit: MouseWheelUnit, delta: Vec2, zoom: f32) -> WheelInputEvent {
    let (delta_units, d, ticks) = match unit {
        MouseWheelUnit::Line => (GestureScrollUnits::PIXEL, delta * NOTCH, delta),
        MouseWheelUnit::Point => {
            let d = delta / zoom.max(0.01);
            (GestureScrollUnits::PRECISE_PIXEL, d, d / NOTCH)
        }
        MouseWheelUnit::Page => (GestureScrollUnits::PAGE, delta, Vec2::ZERO),
    };
    WheelInputEvent {
        delta_x: d.x,
        delta_y: d.y,
        wheel_ticks_x: ticks.x,
        wheel_ticks_y: ticks.y,
        delta_units,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn a_notch_scrolls_as_far_as_in_chromium_and_is_eased() {
        let e = wheel_event(MouseWheelUnit::Line, vec2(0.0, -1.0), 0.5);
        assert_eq!(e.delta_units, GestureScrollUnits::PIXEL);
        assert_eq!((e.delta_x, e.delta_y), (0.0, -NOTCH));
        // The one that was measured, against the system Chromium.
        #[cfg(target_os = "linux")]
        assert_eq!(NOTCH, 120.0);
        assert_eq!((e.wheel_ticks_x, e.wheel_ticks_y), (0.0, -1.0));
    }

    #[test]
    fn a_touchpad_moves_the_page_with_the_fingers() {
        // Half a point at half zoom is one page pixel, kept exact.
        let e = wheel_event(MouseWheelUnit::Point, vec2(0.25, -0.5), 0.5);
        assert_eq!(e.delta_units, GestureScrollUnits::PRECISE_PIXEL);
        assert_eq!((e.delta_x, e.delta_y), (0.5, -1.0));
    }

    #[test]
    fn a_page_scroll_stays_a_page() {
        let e = wheel_event(MouseWheelUnit::Page, vec2(0.0, 1.0), 2.0);
        assert_eq!(e.delta_units, GestureScrollUnits::PAGE);
        assert_eq!(e.delta_y, 1.0);
    }
}
