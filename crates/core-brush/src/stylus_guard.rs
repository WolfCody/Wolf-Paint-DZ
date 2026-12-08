//! Native pointer tool classification and stylus-priority palm rejection.
//!
//! This module deliberately contains no Android or JNI dependency. Platform code
//! translates MotionEvent values into these enums and feeds them to the guard.
//! Finger input is suppressed while a pen is hovering/contacting the surface and
//! for a short cooldown after the pen leaves, allowing the user's palm to lift.

use std::time::{Duration, Instant};

/// Pointer tool classification normalised from Android MotionEvent tool types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerToolType {
    Unknown,
    Finger,
    Stylus,
    Mouse,
    Eraser,
    Palm,
}

impl PointerToolType {
    /// Returns true for pen tools which take priority over finger drawing.
    pub const fn is_stylus(self) -> bool {
        matches!(self, Self::Stylus | Self::Eraser)
    }

    /// Palm tool events are never valid drawing input.
    pub const fn is_palm(self) -> bool {
        matches!(self, Self::Palm)
    }
}

/// Pointer phase normalised from MotionEvent action constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    Down,
    Up,
    Move,
    Cancel,
    HoverEnter,
    HoverMove,
    HoverExit,
    ButtonPress,
    ButtonRelease,
}

impl PointerAction {
    const fn removes_stylus(self) -> bool {
        matches!(self, Self::Up | Self::Cancel | Self::HoverExit)
    }
}


/// Classification for a native pointer release relative to the pointer that owns
/// the current canvas stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerReleaseDisposition {
    /// A canvas contact was latched, but stroke creation did not produce an owner.
    NoActivePointer,
    /// The released pointer owns the current stroke and may finalize it.
    CapturedPointer,
    /// Another pointer owns the stroke; this release must not change its capture.
    UnrelatedPointer,
}

/// Classifies an Up event without allowing a secondary pen to release another
/// pointer's canvas capture.
pub const fn pointer_release_disposition(
    active_pointer_id: Option<i32>,
    released_pointer_id: i32,
) -> PointerReleaseDisposition {
    match active_pointer_id {
        None => PointerReleaseDisposition::NoActivePointer,
        Some(active) if active == released_pointer_id => {
            PointerReleaseDisposition::CapturedPointer
        }
        Some(_) => PointerReleaseDisposition::UnrelatedPointer,
    }
}

/// Pen-first palm rejection state.
///
/// A stylus hover is enough to block finger drawing. After release or hover exit,
/// finger drawing stays blocked for 450 ms. Navigation gestures are intentionally
/// not handled here; the UI may continue to allow multi-touch navigation.
#[derive(Debug, Clone)]
pub struct StylusGuard {
    active_stylus_pointers: Vec<i32>,
    last_stylus_seen: Option<Instant>,
    cooldown: Duration,
}

impl Default for StylusGuard {
    fn default() -> Self {
        Self::new(Duration::from_millis(450))
    }
}

impl StylusGuard {
    /// Creates a stylus guard with a configurable post-pen cooldown.
    pub fn new(cooldown: Duration) -> Self {
        Self {
            active_stylus_pointers: Vec::with_capacity(4),
            last_stylus_seen: None,
            cooldown,
        }
    }

    /// Updates pen activity from one normalised platform sample.
    pub fn observe(
        &mut self,
        pointer_id: i32,
        tool: PointerToolType,
        action: PointerAction,
        at: Instant,
    ) {
        if tool.is_stylus() {
            self.last_stylus_seen = Some(
                self.last_stylus_seen
                    .map_or(at, |previous| previous.max(at)),
            );
        }
        if action == PointerAction::Cancel {
            self.active_stylus_pointers.clear();
            return;
        }
        if !tool.is_stylus() {
            return;
        }
        if action.removes_stylus() {
            self.active_stylus_pointers
                .retain(|active_id| *active_id != pointer_id);
        } else if !self.active_stylus_pointers.contains(&pointer_id)
            && self.active_stylus_pointers.len() < 32
        {
            self.active_stylus_pointers.push(pointer_id);
        }
    }

    /// Returns true while any pen is hovering/contacting or during the cooldown.
    pub fn blocks_finger_drawing(&self, now: Instant) -> bool {
        !self.active_stylus_pointers.is_empty()
            || self
                .last_stylus_seen
                .is_some_and(|last| now.saturating_duration_since(last) < self.cooldown)
    }

    /// Returns whether any stylus/eraser pointer is currently active or hovering.
    pub fn has_active_stylus(&self) -> bool {
        !self.active_stylus_pointers.is_empty()
    }

    /// Explicitly clears tracked pointer ownership, preserving the cooldown.
    pub fn cancel_all(&mut self) {
        self.active_stylus_pointers.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stylus_hover_blocks_fingers_until_hover_exit_cooldown() {
        let start = Instant::now();
        let mut guard = StylusGuard::default();
        guard.observe(7, PointerToolType::Stylus, PointerAction::HoverEnter, start);
        assert!(guard.has_active_stylus());
        assert!(guard.blocks_finger_drawing(start + Duration::from_secs(3)));

        let exit = start + Duration::from_secs(4);
        guard.observe(7, PointerToolType::Stylus, PointerAction::HoverExit, exit);
        assert!(!guard.has_active_stylus());
        assert!(guard.blocks_finger_drawing(exit + Duration::from_millis(449)));
        assert!(!guard.blocks_finger_drawing(exit + Duration::from_millis(451)));
    }

    #[test]
    fn stylus_contact_blocks_fingers_and_up_starts_cooldown() {
        let start = Instant::now();
        let mut guard = StylusGuard::default();
        guard.observe(2, PointerToolType::Stylus, PointerAction::Down, start);
        guard.observe(
            2,
            PointerToolType::Stylus,
            PointerAction::Move,
            start + Duration::from_millis(50),
        );
        assert!(guard.blocks_finger_drawing(start + Duration::from_secs(8)));

        let up = start + Duration::from_millis(100);
        guard.observe(2, PointerToolType::Stylus, PointerAction::Up, up);
        assert!(guard.blocks_finger_drawing(up + Duration::from_millis(200)));
        assert!(!guard.blocks_finger_drawing(up + Duration::from_millis(451)));
    }

    #[test]
    fn eraser_is_pen_priority_and_cancel_clears_active_pointers() {
        let start = Instant::now();
        let mut guard = StylusGuard::default();
        guard.observe(3, PointerToolType::Eraser, PointerAction::Down, start);
        assert!(guard.has_active_stylus());
        guard.observe(3, PointerToolType::Eraser, PointerAction::Cancel, start);
        assert!(!guard.has_active_stylus());
        assert!(guard.blocks_finger_drawing(start + Duration::from_millis(100)));
    }

    #[test]
    fn cancel_starts_a_fresh_finger_rejection_cooldown() {
        let start = Instant::now();
        let mut guard = StylusGuard::default();
        guard.observe(4, PointerToolType::Stylus, PointerAction::Down, start);
        let cancelled = start + Duration::from_secs(2);
        guard.observe(4, PointerToolType::Stylus, PointerAction::Cancel, cancelled);
        assert!(!guard.has_active_stylus());
        assert!(guard.blocks_finger_drawing(cancelled + Duration::from_millis(200)));
        assert!(!guard.blocks_finger_drawing(cancelled + Duration::from_millis(451)));
    }

    #[test]
    fn pointer_release_is_classified_against_the_captured_pointer() {
        assert_eq!(
            pointer_release_disposition(None, 7),
            PointerReleaseDisposition::NoActivePointer
        );
        assert_eq!(
            pointer_release_disposition(Some(7), 7),
            PointerReleaseDisposition::CapturedPointer
        );
        assert_eq!(
            pointer_release_disposition(Some(7), 8),
            PointerReleaseDisposition::UnrelatedPointer
        );
    }

    #[test]
    fn finger_and_mouse_do_not_start_pen_cooldown() {
        let start = Instant::now();
        let mut guard = StylusGuard::default();
        guard.observe(1, PointerToolType::Finger, PointerAction::Down, start);
        guard.observe(2, PointerToolType::Mouse, PointerAction::Move, start);
        assert!(!guard.blocks_finger_drawing(start));
    }

    #[test]
    fn multiple_pen_pointers_require_each_pointer_to_leave() {
        let start = Instant::now();
        let mut guard = StylusGuard::default();
        guard.observe(1, PointerToolType::Stylus, PointerAction::HoverEnter, start);
        guard.observe(
            2,
            PointerToolType::Stylus,
            PointerAction::HoverEnter,
            start + Duration::from_millis(10),
        );
        guard.observe(1, PointerToolType::Stylus, PointerAction::HoverExit, start);
        assert!(guard.has_active_stylus());
        guard.observe(
            2,
            PointerToolType::Stylus,
            PointerAction::HoverExit,
            start + Duration::from_millis(20),
        );
        assert!(!guard.has_active_stylus());
    }
}
