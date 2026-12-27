//! A number set with a minus box on its left, the number and a plus box on its right: the one
//! number control every window uses, whatever skin draws it.
//!
//! A click on - or + steps the number by its step; with Shift held it steps ten times as far
//! wherever the range holds ten steps. A click on the number gives it the keyboard with the whole
//! of it selected, so typing replaces it; Enter or a press anywhere else enters what was typed,
//! clamped to the range and rounded to the step, and Escape leaves the number as it was. Up and
//! Down step it while it has the keyboard (Shift by ten steps). A skin ([`Face`]) draws the boxes
//! and the number; [`field`] answers them.

use crate::draw::Rect;
use crate::input::{vk, InputFrame};

/// How long a number's box may go undrawn and keep what was typed into it, in seconds.
const KEPT: f64 = 0.5;

/// What a number can be: from `lo` to `hi` in steps of `step`, shown with `places` decimals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub lo: f64,
    pub hi: f64,
    pub step: f64,
    pub places: usize,
}

impl Range {
    /// From `lo` to `hi` in steps of `step`, with as many decimals as the step has.
    #[must_use]
    pub fn new(lo: f64, hi: f64, step: f64) -> Self {
        Self {
            lo: lo.min(hi),
            hi: hi.max(lo),
            step: if step > 0.0 { step } else { 1.0 },
            places: places_of(step),
        }
    }

    /// Whether Shift steps ten times as far: the range holds ten steps.
    #[must_use]
    pub fn tenfold(&self) -> bool {
        self.hi - self.lo >= 10.0 * self.step - self.step * 1e-6
    }

    /// How far one click steps, Shift held or not.
    #[must_use]
    pub fn by(&self, shift: bool) -> f64 {
        if shift && self.tenfold() {
            self.step * 10.0
        } else {
            self.step
        }
    }

    /// `v` within the range, on its steps counted from its lowest and rounded to its decimals.
    #[must_use]
    pub fn fit(&self, v: f64) -> f64 {
        if !v.is_finite() {
            return self.lo;
        }
        // Steps count from the lowest; from zero where the range is open-ended.
        let from = if self.lo.abs() < 1e12 { self.lo } else { 0.0 };
        let on = from + ((v - from) / self.step).round() * self.step;
        self.round(on.clamp(self.lo, self.hi))
    }

    /// `v` stepped down (`dir` below 0) or up, Shift held or not.
    #[must_use]
    pub fn stepped(&self, v: f64, dir: i32, shift: bool) -> f64 {
        let by = self.by(shift) * f64::from(dir.signum());
        self.fit(v + by)
    }

    /// `v` as the field shows it.
    #[must_use]
    pub fn text(&self, v: f64) -> String {
        let s = format!("{:.*}", self.places, self.round(v));
        if s.starts_with('-') && s.trim_start_matches(['-', '0', '.']).is_empty() {
            return s[1..].to_owned();
        }
        s
    }

    /// The number typed in `text`, fitted to the range; `None` when it is no number. A unit after
    /// it is left out; a comma before three figures groups thousands, any other is the decimal
    /// point.
    #[must_use]
    pub fn parse(&self, text: &str) -> Option<f64> {
        let t: String = text
            .trim()
            .trim_end_matches(|c: char| c.is_alphabetic() || c == '%' || c.is_whitespace())
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let grouped = !t.contains('.')
            && t.split(',')
                .skip(1)
                .all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()));
        let t = if grouped {
            t.replace(',', "")
        } else {
            t.replacen(',', ".", 1)
        };
        t.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(|n| self.fit(n))
    }

    fn round(&self, v: f64) -> f64 {
        let k = 10f64.powi(i32::try_from(self.places.min(9)).unwrap_or(9));
        (v * k).round() / k
    }
}

/// The decimals a step has: none for a whole one, up to four.
fn places_of(step: f64) -> usize {
    (0..4)
        .find(|&n| {
            let k = 10f64.powi(i32::try_from(n).unwrap_or(0));
            ((step * k).round() - step * k).abs() < 1e-6
        })
        .unwrap_or(4)
}

/// What was typed into the number that has the keyboard, kept between frames.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    key: u64,
    /// The text being typed.
    pub text: String,
    /// The text the number showed when the keyboard was taken (or last stepped).
    was: String,
    /// The press that took the keyboard is still down: the whole text stays selected.
    taking: bool,
    /// Whether the left button was down last frame.
    down: bool,
    /// When the box was last drawn.
    at: f64,
    /// Another number took the keyboard: this is entered when its box is next drawn.
    left: bool,
}

/// What a skin draws a number with.
pub trait Face {
    /// This frame's input.
    fn input(&mut self) -> &mut InputFrame;
    /// Seconds since the interface came up.
    fn time(&self) -> f64;
    /// Where the minus box, the number's box and the plus box stand over `r`.
    fn parts(&self, r: Rect) -> (Rect, Rect, Rect);
    /// A step box over `b`, minus or `plus`: `true` when clicked. `tip` is its tooltip's line.
    fn step_box(&mut self, b: Rect, plus: bool, usable: bool, tip: Option<&str>) -> bool;
    /// The number's box over `r` showing `text` with `unit` after it, typed into while
    /// `focused` is set: a press in it sets `focused`, and Escape or a press elsewhere clears it.
    /// `true` when Enter is pressed. Not `usable`, it is drawn faint and takes nothing.
    fn number_box(
        &mut self,
        r: Rect,
        text: &mut String,
        unit: &str,
        focused: &mut bool,
        usable: bool,
    ) -> bool;
}

/// The number `value` over `r` within `range`, `unit` after it, known by `key` while it has the
/// keyboard: a minus box, its box and a plus box ([`crate::number`]). The number to set, on the
/// frame it changes.
pub fn field(
    face: &mut impl Face,
    key: u64,
    r: Rect,
    value: f64,
    range: Range,
    unit: &str,
    usable: bool,
) -> Option<f64> {
    let (minus, middle, plus) = face.parts(r);
    let shift = face.input().shift;
    let tip = range.tenfold().then(|| {
        format!(
            "Shift-click to adjust by {}.",
            range.text(range.step * 10.0)
        )
    });
    let mut out = None;
    if face.step_box(minus, false, usable && value > range.lo, tip.as_deref()) {
        out = Some(range.stepped(value, -1, shift));
    }
    if face.step_box(plus, true, usable && value < range.hi, tip.as_deref()) {
        out = Some(range.stepped(value, 1, shift));
    }
    let shown = range.text(value);
    if !usable {
        let mut text = shown;
        let mut focused = false;
        face.number_box(middle, &mut text, unit, &mut focused, false);
        return out.filter(|n| (n - value).abs() > f64::EPSILON);
    }
    if let Some(n) = typed(face, key, middle, value, &shown, range, unit) {
        out = Some(n);
    }
    out.filter(|n| (n - value).abs() > f64::EPSILON)
}

/// The number's box: shown, or being typed into. The number entered or stepped by a key.
fn typed(
    face: &mut impl Face,
    key: u64,
    r: Rect,
    value: f64,
    shown: &str,
    range: Range,
    unit: &str,
) -> Option<f64> {
    let now = face.time();
    let input = face.input();
    let down = input.down[0];
    input.number.retain(|d| now - d.at < KEPT);
    let held = input
        .number
        .iter()
        .position(|d| d.key == key)
        .map(|i| input.number.remove(i));
    let Some(mut draft) = held else {
        let mut text = shown.to_owned();
        let mut focused = false;
        face.number_box(r, &mut text, unit, &mut focused, true);
        if focused {
            select_all(face.input(), &text);
            // The number that had the keyboard is entered when it is next drawn.
            for d in &mut face.input().number {
                d.left = true;
            }
            face.input().number.push(Draft {
                key,
                was: shown.to_owned(),
                text,
                taking: down,
                down,
                at: now,
                left: false,
            });
        }
        return None;
    };
    if draft.left {
        let mut focused = false;
        face.number_box(r, &mut draft.text, unit, &mut focused, true);
        return entered(&draft, range);
    }
    // A press elsewhere enters it, whatever control took the press.
    let (mx, my) = face.input().mouse;
    if down && !draft.down && !r.contains(mx, my) {
        let mut focused = false;
        face.number_box(r, &mut draft.text, unit, &mut focused, true);
        return entered(&draft, range);
    }
    // Up and Down step it as it stands.
    let mut stepped = None;
    for (k, dir) in [(vk::UP, 1), (vk::DOWN, -1)] {
        while face.input().take_key(k) {
            let base = range.parse(&draft.text).unwrap_or(value);
            let n = range.stepped(base, dir, face.input().shift);
            draft.text = range.text(n);
            draft.was.clone_from(&draft.text);
            draft.taking = true;
            stepped = Some(n);
        }
    }
    let escaped = face.input().keys.contains(&vk::ESCAPE);
    let before = draft.text.clone();
    let mut focused = true;
    let enter = face.number_box(r, &mut draft.text, unit, &mut focused, true);
    if escaped {
        face.input().take_key(vk::ESCAPE);
        return stepped;
    }
    if enter || !focused {
        return entered(&draft, range).or(stepped);
    }
    if draft.taking {
        if draft.text == before {
            select_all(face.input(), &draft.text);
            draft.taking = down || stepped.is_some();
        } else {
            draft.taking = false;
        }
    }
    draft.down = down;
    draft.at = now;
    face.input().number.push(draft);
    stepped
}

/// What a draft enters: the number typed, fitted, when it was changed.
fn entered(draft: &Draft, range: Range) -> Option<f64> {
    if draft.text == draft.was {
        return None;
    }
    range.parse(&draft.text)
}

fn select_all(input: &mut InputFrame, text: &str) {
    input.edit.anchor = 0;
    input.edit.caret = text.chars().count();
}

/// Give number `key`, shown as `shown`, the keyboard with the whole of it selected, as a click on
/// it does, from when it is next drawn. Any other number being typed is entered.
pub fn focus(input: &mut InputFrame, key: u64, shown: &str, now: f64) {
    if input.number.iter().any(|d| d.key == key) {
        return;
    }
    for d in &mut input.number {
        d.left = true;
    }
    input.number.push(Draft {
        key,
        text: shown.to_owned(),
        was: shown.to_owned(),
        taking: true,
        down: input.down[0],
        at: now,
        left: false,
    });
}

/// What was typed into number `key`, taken from it, for a number whose box was put away (its tab
/// left) before it was entered: set it as if entered. `None` when it was not being typed or
/// nothing in it changed.
pub fn take_typed(input: &mut InputFrame, key: u64) -> Option<String> {
    let i = input.number.iter().position(|d| d.key == key)?;
    let d = input.number.remove(i);
    (d.text != d.was).then_some(d.text)
}

/// Whether a number drawn lately, at `now` or just before, has the keyboard.
#[must_use]
pub fn typing(input: &InputFrame, now: f64) -> bool {
    input.number.iter().any(|d| !d.left && now - d.at < KEPT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_number_is_clamped_to_its_range_and_rounded_to_its_step() {
        let r = Range::new(0.0, 100.0, 5.0);
        assert_eq!(r.parse("37"), Some(35.0));
        assert_eq!(r.parse(" 38 "), Some(40.0));
        assert_eq!(r.parse("250"), Some(100.0));
        assert_eq!(r.parse("-4"), Some(0.0));
        assert_eq!(r.parse("40 %"), Some(40.0));
        assert_eq!(r.parse("1,000"), Some(100.0));
        assert_eq!(Range::new(0.5, 2.0, 0.25).parse("1,25"), Some(1.25));
        assert_eq!(Range::new(0.0, 5000.0, 1.0).parse("1,250"), Some(1250.0));
        assert_eq!(
            Range::new(1.0, 9.0, 2.0).parse("4"),
            Some(5.0),
            "steps count from the lowest"
        );
        assert_eq!(r.parse("abc"), None);
        assert_eq!(r.parse(""), None);
        let tenths = Range::new(0.5, 10.0, 0.1);
        assert_eq!(tenths.parse("3.14159"), Some(3.1));
        assert_eq!(tenths.parse("0.2"), Some(0.5));
        assert_eq!(tenths.text(3.1), "3.1");
        assert_eq!(tenths.places, 1);
    }

    #[test]
    fn a_step_goes_by_the_step_and_shift_by_ten_steps_where_the_range_holds_them() {
        let r = Range::new(0.0, 100.0, 1.0);
        assert!((r.stepped(50.0, 1, false) - 51.0).abs() < 1e-9);
        assert!((r.stepped(50.0, -1, true) - 40.0).abs() < 1e-9);
        assert!((r.stepped(95.0, 1, true) - 100.0).abs() < 1e-9);
        let tenths = Range::new(0.0, 5.0, 0.1);
        assert!((tenths.stepped(2.0, 1, true) - 3.0).abs() < 1e-9);
        assert!((tenths.stepped(2.0, 1, false) - 2.1).abs() < 1e-9);
        // A range of fewer than ten steps steps by one even with Shift.
        let small = Range::new(1.0, 5.0, 1.0);
        assert!(!small.tenfold());
        assert!((small.stepped(2.0, 1, true) - 3.0).abs() < 1e-9);
    }

    /// A plain face: boxes side by side, the number's box typed into through the kit's editing.
    struct Plain<'a> {
        input: &'a mut InputFrame,
        time: f64,
        tips: Vec<String>,
    }

    impl Face for Plain<'_> {
        fn input(&mut self) -> &mut InputFrame {
            self.input
        }
        fn time(&self) -> f64 {
            self.time
        }
        fn parts(&self, r: Rect) -> (Rect, Rect, Rect) {
            (
                Rect::new(r.x, r.y, r.h, r.h),
                Rect::new(r.x + r.h, r.y, r.w - 2.0 * r.h, r.h),
                Rect::new(r.right() - r.h, r.y, r.h, r.h),
            )
        }
        fn step_box(&mut self, b: Rect, _plus: bool, usable: bool, tip: Option<&str>) -> bool {
            if let Some(t) = tip {
                self.tips.push(t.to_owned());
            }
            usable && self.input.clicked(&b)
        }
        fn number_box(
            &mut self,
            r: Rect,
            text: &mut String,
            _unit: &str,
            focused: &mut bool,
            usable: bool,
        ) -> bool {
            if !usable {
                return false;
            }
            if self.input.pressed[0] {
                if self.input.hover(&r) {
                    *focused = true;
                    self.input.pressed[0] = false;
                } else {
                    *focused = false;
                }
            }
            if !*focused {
                return false;
            }
            self.input.text_focus = true;
            crate::edit::begin(self.input, 7, text);
            crate::edit::keys(self.input, text, 32);
            let enter = self.input.take_key(vk::ENTER);
            if self.input.take_key(vk::ESCAPE) {
                *focused = false;
            }
            enter
        }
    }

    const R: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 120.0,
        h: 20.0,
    };

    /// One frame of the field holding `value`, the pointer at `mouse`, pressed when `press`.
    fn frame(
        input: &mut InputFrame,
        value: f64,
        range: Range,
        press: Option<(f32, f32)>,
    ) -> Option<f64> {
        input.next_frame();
        if let Some(at) = press {
            input.mouse = at;
            input.pressed[0] = true;
            input.down[0] = true;
        }
        let mut face = Plain {
            input,
            time: 1.0,
            tips: Vec::new(),
        };
        let out = field(&mut face, 1, R, value, range, "", true);
        face.input.down[0] = false;
        out
    }

    #[test]
    fn a_number_given_the_keyboard_is_typed_over_and_entered() {
        let range = Range::new(1.0, 100.0, 1.0);
        let mut input = InputFrame::default();
        assert_eq!(frame(&mut input, 100.0, range, None), None);
        focus(&mut input, 1, "100", 1.0);
        assert_eq!(frame(&mut input, 100.0, range, None), None);
        for c in ['2', '5'] {
            input.next_frame();
            input.chars.push(c);
            let mut face = Plain {
                input: &mut input,
                time: 1.0,
                tips: Vec::new(),
            };
            assert_eq!(field(&mut face, 1, R, 100.0, range, "", true), None);
        }
        input.next_frame();
        input.keys.push(vk::ENTER);
        let mut face = Plain {
            input: &mut input,
            time: 1.0,
            tips: Vec::new(),
        };
        assert_eq!(field(&mut face, 1, R, 100.0, range, "", true), Some(25.0));
        assert!(!typing(&input, 1.0));
    }

    #[test]
    fn minus_and_plus_step_and_shift_steps_by_ten() {
        let range = Range::new(0.0, 100.0, 1.0);
        let mut input = InputFrame::default();
        assert_eq!(
            frame(&mut input, 50.0, range, Some((5.0, 10.0))),
            Some(49.0)
        );
        assert_eq!(
            frame(&mut input, 50.0, range, Some((115.0, 10.0))),
            Some(51.0)
        );
        input.shift = true;
        assert_eq!(
            frame(&mut input, 50.0, range, Some((115.0, 10.0))),
            Some(60.0)
        );
        assert_eq!(
            frame(&mut input, 50.0, range, Some((5.0, 10.0))),
            Some(40.0)
        );
        // At the top, + does nothing.
        input.shift = false;
        assert_eq!(frame(&mut input, 100.0, range, Some((115.0, 10.0))), None);
    }

    #[test]
    fn the_shift_line_names_ten_steps() {
        let mut input = InputFrame::default();
        let mut face = Plain {
            input: &mut input,
            time: 0.0,
            tips: Vec::new(),
        };
        field(&mut face, 1, R, 1.0, Range::new(0.0, 5.0, 0.1), "", true);
        assert_eq!(face.tips[0], "Shift-click to adjust by 1.0.");
        let mut face = Plain {
            input: &mut input,
            time: 0.0,
            tips: Vec::new(),
        };
        field(&mut face, 1, R, 1.0, Range::new(0.0, 5.0, 1.0), "", true);
        assert!(face.tips.is_empty(), "five steps have no Shift line");
    }

    #[test]
    fn a_click_selects_the_number_typing_replaces_it_and_enter_enters_it() {
        let range = Range::new(0.0, 100.0, 5.0);
        let mut input = InputFrame::default();
        assert_eq!(frame(&mut input, 50.0, range, Some((60.0, 10.0))), None);
        assert!(typing(&input, 1.0));
        assert_eq!(input.edit.selection(), 0..2, "the whole number is selected");
        input.next_frame();
        input.chars = "73".chars().collect();
        let mut face = Plain {
            input: &mut input,
            time: 1.1,
            tips: Vec::new(),
        };
        assert_eq!(field(&mut face, 1, R, 50.0, range, "", true), None);
        input.next_frame();
        input.keys.push(vk::ENTER);
        let mut face = Plain {
            input: &mut input,
            time: 1.2,
            tips: Vec::new(),
        };
        assert_eq!(
            field(&mut face, 1, R, 50.0, range, "", true),
            Some(75.0),
            "73 lands on the step of 5"
        );
        assert!(!typing(&input, 1.3));
    }

    #[test]
    fn escape_leaves_the_number_as_it_was_and_a_press_elsewhere_enters_it() {
        let range = Range::new(0.0, 100.0, 1.0);
        let mut input = InputFrame::default();
        frame(&mut input, 50.0, range, Some((60.0, 10.0)));
        input.next_frame();
        input.chars = "9".chars().collect();
        input.keys.push(vk::ESCAPE);
        let mut face = Plain {
            input: &mut input,
            time: 1.1,
            tips: Vec::new(),
        };
        assert_eq!(field(&mut face, 1, R, 50.0, range, "", true), None);
        assert!(!typing(&input, 1.3));
        assert!(
            input.keys.is_empty(),
            "Escape is taken, so it closes no window"
        );
        // Typed again, then a press beside the field.
        frame(&mut input, 50.0, range, Some((60.0, 10.0)));
        input.next_frame();
        input.chars = "250".chars().collect();
        let mut face = Plain {
            input: &mut input,
            time: 1.2,
            tips: Vec::new(),
        };
        field(&mut face, 1, R, 50.0, range, "", true);
        assert_eq!(
            frame(&mut input, 50.0, range, Some((60.0, 300.0))),
            Some(100.0),
            "250 is clamped to the top"
        );
        assert!(!typing(&input, 1.3));
    }

    #[test]
    fn up_and_down_step_the_number_being_typed() {
        let range = Range::new(0.0, 100.0, 1.0);
        let mut input = InputFrame::default();
        frame(&mut input, 50.0, range, Some((60.0, 10.0)));
        input.next_frame();
        input.keys.push(vk::UP);
        let mut face = Plain {
            input: &mut input,
            time: 1.1,
            tips: Vec::new(),
        };
        assert_eq!(field(&mut face, 1, R, 50.0, range, "", true), Some(51.0));
        assert!(typing(&input, 1.1), "it keeps the keyboard");
        input.next_frame();
        input.shift = true;
        input.keys.push(vk::DOWN);
        let mut face = Plain {
            input: &mut input,
            time: 1.2,
            tips: Vec::new(),
        };
        assert_eq!(field(&mut face, 1, R, 51.0, range, "", true), Some(41.0));
    }

    #[test]
    fn a_number_typed_is_entered_when_another_drawn_before_it_takes_the_keyboard() {
        let range = Range::new(0.0, 100.0, 1.0);
        let below = Rect::new(0.0, 40.0, 120.0, 20.0);
        let mut input = InputFrame::default();
        frame(&mut input, 50.0, range, Some((60.0, 10.0)));
        input.next_frame();
        input.chars = "7".chars().collect();
        let mut face = Plain {
            input: &mut input,
            time: 1.1,
            tips: Vec::new(),
        };
        field(&mut face, 1, R, 50.0, range, "", true);
        // A press on the second field, which is drawn first, takes the keyboard.
        input.next_frame();
        input.mouse = (60.0, 50.0);
        input.pressed[0] = true;
        let mut face = Plain {
            input: &mut input,
            time: 1.2,
            tips: Vec::new(),
        };
        assert_eq!(field(&mut face, 2, below, 20.0, range, "", true), None);
        assert_eq!(field(&mut face, 1, R, 50.0, range, "", true), Some(7.0));
        assert!(typing(face.input, 1.2), "the second has the keyboard");
    }

    #[test]
    fn nonsense_typed_changes_nothing() {
        let range = Range::new(0.0, 100.0, 1.0);
        let mut input = InputFrame::default();
        frame(&mut input, 50.0, range, Some((60.0, 10.0)));
        input.next_frame();
        input.chars = "abc".chars().collect();
        input.keys.push(vk::ENTER);
        let mut face = Plain {
            input: &mut input,
            time: 1.1,
            tips: Vec::new(),
        };
        assert_eq!(field(&mut face, 1, R, 50.0, range, "", true), None);
    }
}
