//! A text caret that blinks while its field has focus.
//!
//! The blink runs as a compositing-layer animation, so the framework toggles the
//! caret's opacity on window ticks without rebuilding the application view.
use crate::core::*;
use std::time::Instant;

/// How long the caret stays visible, then hidden, in each half-cycle.
pub const CARET_BLINK_INTERVAL_MS: f32 = 500.0;

#[derive(Clone, Default)]
struct CaretBlink {
    activity: Option<u64>,
    phase_ms: f32,
    started_at: Option<Instant>,
}

impl CaretBlink {
    /// A new `activity` (the caret moved or its text changed) restarts the cycle
    /// with the caret visible; an unchanged one leaves the phase alone.
    fn configure(&mut self, activity: u64, now: Instant) {
        if self.activity != Some(activity) {
            self.activity = Some(activity);
            self.phase_ms = 0.0;
            self.started_at = Some(now);
        }
    }

    fn visible(&self) -> bool {
        self.phase_ms < CARET_BLINK_INTERVAL_MS
    }

    fn advance_at(&mut self, elapsed_ms: f32, now: Instant) -> bool {
        if self.activity.is_none() {
            return false;
        }
        let was_visible = self.visible();
        // A window tick queued before the restart must not count as blink time.
        let elapsed_ms = self.started_at.take().map_or(elapsed_ms, |started| {
            elapsed_ms.min(now.saturating_duration_since(started).as_secs_f32() * 1000.0)
        });
        self.phase_ms =
            (self.phase_ms + elapsed_ms.max(0.0)) % (2.0 * CARET_BLINK_INTERVAL_MS);
        was_visible != self.visible()
    }

    fn next_toggle_ms(&self) -> u64 {
        (CARET_BLINK_INTERVAL_MS - self.phase_ms % CARET_BLINK_INTERVAL_MS).ceil() as u64
    }
}

impl CompositingLayerAnimation for CaretBlink {
    fn advance(&mut self, elapsed_ms: f32) -> bool {
        self.advance_at(elapsed_ms, Instant::now())
    }

    fn compositing_layer_spec(&self) -> CompositingLayerSpec {
        CompositingLayerSpec::new().opacity(if self.visible() { 1.0 } else { 0.0 })
    }

    fn frame_interval_ms(&self) -> u64 {
        self.next_toggle_ms().max(1)
    }
}

/// Paints `rect` filled with `style` and blinks it. Pass an `activity` value that
/// changes whenever the caret moves or the text is edited so the caret is shown
/// solid right after the user acts, then resumes blinking.
pub fn blinking_caret(rect: UiRect, style: VisualStyle, activity: u64) -> Element {
    Element::new(move |cx| {
        cx.compile(
            animated_compositing_layer(rect, move |blink: &mut CaretBlink| {
                blink.configure(activity, Instant::now());
            })
            .child(Element::new(move |cx| UiElement::panel(cx.id, rect, style))),
        )
    })
    .key("caret-blink")
}

/// A stable `activity` value for a caret at `rect`.
pub fn caret_activity(rect: UiRect) -> u64 {
    let bits = |value: f32| u64::from(value.to_bits());
    (bits(rect.left) << 32) ^ bits(rect.top).rotate_left(16) ^ bits(rect.bottom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn blink_toggles_every_interval_and_restarts_visible_on_activity() {
        let start = Instant::now();
        let mut blink = CaretBlink::default();
        blink.configure(1, start);
        assert!(blink.visible());
        assert!(!blink.advance_at(1000.0, start + Duration::from_millis(100)));
        assert_eq!(blink.next_toggle_ms(), 400);
        assert!(blink.advance_at(400.0, start + Duration::from_millis(500)));
        assert!(!blink.visible());
        blink.configure(1, start + Duration::from_millis(600));
        assert!(!blink.visible(), "an unchanged caret keeps its phase");
        blink.configure(2, start + Duration::from_millis(600));
        assert!(blink.visible(), "moving or typing shows the caret at once");
        assert_eq!(blink.next_toggle_ms(), 500);
    }
}
