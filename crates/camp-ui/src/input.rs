//! Text entry: `.input`, `.textarea`, `.answer-box`, the composer's bare
//! textarea and `.blank-input`.
//!
//! GPUI 0.2.2 ships no text field, so this is one: a [`TextInput`] entity
//! holding the text and selection, and a [`TextArea`]-style element that
//! shapes, wraps and paints it. It implements [`EntityInputHandler`] so the
//! platform IME composes into it (marked text is underlined while composing),
//! and binds the usual editing keys: arrows, word and line movement with and
//! without shift, Home/End, select all, Backspace/Delete (and their word
//! forms), cut/copy/paste through the system clipboard, undo/redo, Enter
//! (submit or newline), and the character palette.
//!
//! ```ignore
//! let input = cx.new(|cx| TextInput::new(cx).placeholder("Course title").chrome(Chrome::Field));
//! cx.subscribe(&input, |this, _, ev: &InputEvent, cx| { .. }).detach();
//! // in render: .child(input.clone())
//! ```

use std::ops::Range;
use std::time::{Duration, Instant};

use camp_theme::{Rgba, color, font, radius};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Div, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId,
    InspectorElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, SharedString, Style, TextRun, UTF16Selection,
    UnderlineStyle, Window, WrappedLine, actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::style::{self, css, len};

actions!(
    camp_text_input,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        DocStart,
        DocEnd,
        Enter,
        Newline,
        Paste,
        Cut,
        Copy,
        Undo,
        Redo,
        ShowCharacterPalette,
    ]
);

const CONTEXT: &str = "CampTextInput";

/// Register the editing keys. Called by [`crate::init`].
pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, c),
        KeyBinding::new("alt-backspace", DeleteWordLeft, c),
        KeyBinding::new("ctrl-delete", DeleteWordRight, c),
        KeyBinding::new("alt-delete", DeleteWordRight, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("ctrl-left", WordLeft, c),
        KeyBinding::new("ctrl-right", WordRight, c),
        KeyBinding::new("alt-left", WordLeft, c),
        KeyBinding::new("alt-right", WordRight, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, c),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, c),
        KeyBinding::new("alt-shift-left", SelectWordLeft, c),
        KeyBinding::new("alt-shift-right", SelectWordRight, c),
        KeyBinding::new("secondary-a", SelectAll, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("cmd-left", Home, c),
        KeyBinding::new("cmd-right", End, c),
        KeyBinding::new("shift-home", SelectHome, c),
        KeyBinding::new("shift-end", SelectEnd, c),
        KeyBinding::new("ctrl-home", DocStart, c),
        KeyBinding::new("ctrl-end", DocEnd, c),
        KeyBinding::new("cmd-up", DocStart, c),
        KeyBinding::new("cmd-down", DocEnd, c),
        KeyBinding::new("enter", Enter, c),
        KeyBinding::new("shift-enter", Newline, c),
        KeyBinding::new("secondary-v", Paste, c),
        KeyBinding::new("secondary-c", Copy, c),
        KeyBinding::new("secondary-x", Cut, c),
        KeyBinding::new("shift-insert", Paste, c),
        KeyBinding::new("secondary-z", Undo, c),
        KeyBinding::new("secondary-shift-z", Redo, c),
        KeyBinding::new("ctrl-y", Redo, c),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, c),
    ]);
}

/// Which stylesheet rule the field wears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Chrome {
    /// `.input`: one line, 12px 14px padding, ink border, cream fill.
    #[default]
    Field,
    /// `.textarea`: `.input` plus min-height 84px, line-height 1.55, wraps.
    Area,
    /// `.answer-box`: the short-answer exercise, min-height 130px.
    Answer,
    /// `.composer textarea`: no chrome, 15px / 1.5, 26–160px tall.
    Bare,
    /// `.blank-input`: the inline fill-in-the-blank slot, centred.
    Blank,
    /// `.tray__input`: `.input` at 13px with 8px 11px padding.
    Small,
}

impl Chrome {
    pub fn multiline(self) -> bool {
        matches!(self, Chrome::Area | Chrome::Answer | Chrome::Bare)
    }
}

/// What a [`TextInput`] tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    /// The text changed (typing, paste, IME commit, undo).
    Changed,
    /// Enter in a single-line field, or Enter in a multi-line one with
    /// [`TextInput::submit_on_enter`] set (Shift-Enter still breaks the line).
    Submit,
    Focus,
    Blur,
}

#[derive(Clone)]
struct Snapshot {
    content: String,
    selected: Range<usize>,
}

/// The state of one text field.
pub struct TextInput {
    focus: FocusHandle,
    content: String,
    placeholder: SharedString,
    chrome: Chrome,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    submit_on_enter: bool,
    disabled: bool,
    /// `.blank-input[data-verdict]`: marked right or wrong after Check.
    verdict: Option<bool>,
    /// The x a run of Up/Down presses tries to keep.
    goal_x: Option<Pixels>,
    selecting: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Instant,
    // Filled by the element each paint.
    lines: Vec<(usize, WrappedLine)>,
    text_bounds: Option<Bounds<Pixels>>,
    line_height: Pixels,
    scroll: Point<Pixels>,
    was_focused: bool,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextInput {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            content: String::new(),
            placeholder: SharedString::default(),
            chrome: Chrome::Field,
            selected: 0..0,
            reversed: false,
            marked: None,
            submit_on_enter: false,
            disabled: false,
            verdict: None,
            goal_x: None,
            selecting: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: Instant::now(),
            lines: Vec::new(),
            text_bounds: None,
            line_height: px(0.0),
            scroll: point(px(0.0), px(0.0)),
            was_focused: false,
        }
    }

    pub fn placeholder(mut self, p: impl Into<SharedString>) -> Self {
        self.placeholder = p.into();
        self
    }
    pub fn chrome(mut self, c: Chrome) -> Self {
        self.chrome = c;
        self
    }
    pub fn submit_on_enter(mut self, s: bool) -> Self {
        self.submit_on_enter = s;
        self
    }
    pub fn with_text(mut self, t: impl Into<String>) -> Self {
        self.content = t.into();
        if !self.chrome.multiline() {
            self.content = self.content.replace('\n', " ");
        }
        self.selected = self.content.len()..self.content.len();
        self
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, t: impl Into<String>, cx: &mut Context<Self>) {
        self.push_undo();
        self.content = t.into();
        self.selected = self.content.len()..self.content.len();
        self.marked = None;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    pub fn set_disabled(&mut self, d: bool, cx: &mut Context<Self>) {
        self.disabled = d;
        cx.notify();
    }

    /// Mark a fill-in blank right (`Some(true)`) or wrong after Check.
    pub fn set_verdict(&mut self, v: Option<bool>, cx: &mut Context<Self>) {
        self.verdict = v;
        cx.notify();
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    pub fn selection(&self) -> Range<usize> {
        self.selected.clone()
    }

    /// Select a byte range (clamped to char boundaries).
    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let s = self.clamp(range.start);
        let e = self.clamp(range.end);
        self.selected = s.min(e)..s.max(e);
        self.reversed = false;
        cx.notify();
    }

    fn clamp(&self, mut i: usize) -> usize {
        i = i.min(self.content.len());
        while !self.content.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    // ---- movement -------------------------------------------------------

    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        self.last_edit = Instant::now();
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        self.last_edit = Instant::now();
        cx.notify();
    }

    fn prev_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(i, _)| (i < offset).then_some(i))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(i, _)| (i > offset).then_some(i))
            .unwrap_or(self.content.len())
    }

    fn prev_word(&self, offset: usize) -> usize {
        self.content
            .unicode_word_indices()
            .rev()
            .find_map(|(i, _)| (i < offset).then_some(i))
            .unwrap_or(0)
    }

    fn next_word(&self, offset: usize) -> usize {
        self.content
            .unicode_word_indices()
            .find_map(|(i, w)| (i + w.len() > offset).then_some(i + w.len()))
            .unwrap_or(self.content.len())
    }

    fn line_start(&self, offset: usize) -> usize {
        // The start of the visual (wrapped) row when laid out, else the hard line.
        if let Some(p) = self.position_for(offset) {
            return self.offset_for(point(px(-1.0e4), p.y + self.line_height / 2.0));
        }
        self.content[..offset]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0)
    }

    fn line_end(&self, offset: usize) -> usize {
        if let Some(p) = self.position_for(offset) {
            return self.offset_for(point(px(1.0e6), p.y + self.line_height / 2.0));
        }
        self.content[offset..]
            .find('\n')
            .map(|i| offset + i)
            .unwrap_or(self.content.len())
    }

    fn vertical(&mut self, dir: f32) -> Option<usize> {
        let p = self.position_for(self.cursor())?;
        let x = *self.goal_x.get_or_insert(p.x);
        let y = p.y + self.line_height * dir + self.line_height / 2.0;
        if y < px(0.0) {
            return Some(0);
        }
        let total = self.line_height * self.visual_rows() as f32;
        if y > total {
            return Some(self.content.len());
        }
        Some(self.offset_for(point(x, y)))
    }

    fn visual_rows(&self) -> usize {
        self.lines
            .iter()
            .map(|(_, l)| l.wrap_boundaries().len() + 1)
            .sum::<usize>()
            .max(1)
    }

    /// Text-space position (top-left of the row) of a byte offset.
    fn position_for(&self, offset: usize) -> Option<Point<Pixels>> {
        let mut y = px(0.0);
        for (start, line) in &self.lines {
            let end = start + line.len();
            if offset >= *start && offset <= end {
                let p = line.position_for_index(offset - start, self.line_height)?;
                return Some(point(p.x, p.y + y));
            }
            y += self.line_height * (line.wrap_boundaries().len() + 1) as f32;
        }
        None
    }

    /// Byte offset closest to a text-space point.
    fn offset_for(&self, p: Point<Pixels>) -> usize {
        let mut y = px(0.0);
        let n = self.lines.len();
        for (k, (start, line)) in self.lines.iter().enumerate() {
            let h = self.line_height * (line.wrap_boundaries().len() + 1) as f32;
            if p.y < y + h || k + 1 == n {
                let local = point(p.x.max(px(0.0)), (p.y - y).max(px(0.0)).min(h - px(0.5)));
                let i = match line.closest_index_for_position(local, self.line_height) {
                    Ok(i) | Err(i) => i,
                };
                return start + i.min(line.len());
            }
            y += h;
        }
        0
    }

    fn offset_for_mouse(&self, p: Point<Pixels>) -> usize {
        let Some(b) = self.text_bounds else { return 0 };
        self.offset_for(p - b.origin + self.scroll)
    }

    // ---- editing --------------------------------------------------------

    fn push_undo(&mut self) {
        self.undo.push(Snapshot {
            content: self.content.clone(),
            selected: self.selected.clone(),
        });
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        if self.selected.is_empty() {
            self.move_to(self.prev_boundary(self.cursor()), cx);
        } else {
            self.move_to(self.selected.start, cx);
        }
    }
    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        if self.selected.is_empty() {
            self.move_to(self.next_boundary(self.cursor()), cx);
        } else {
            self.move_to(self.selected.end, cx);
        }
    }
    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.vertical(-1.0) {
            let g = self.goal_x;
            self.move_to(o, cx);
            self.goal_x = g;
        }
    }
    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.vertical(1.0) {
            let g = self.goal_x;
            self.move_to(o, cx);
            self.goal_x = g;
        }
    }
    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.prev_word(self.cursor()), cx);
    }
    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.next_word(self.cursor()), cx);
    }
    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.prev_boundary(self.cursor()), cx);
    }
    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.next_boundary(self.cursor()), cx);
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.vertical(-1.0) {
            self.select_to(o, cx);
        }
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(o) = self.vertical(1.0) {
            self.select_to(o, cx);
        }
    }
    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.prev_word(self.cursor()), cx);
    }
    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_word(self.cursor()), cx);
    }
    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = 0..self.content.len();
        self.reversed = false;
        cx.notify();
    }
    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.line_start(self.cursor()), cx);
    }
    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.line_end(self.cursor()), cx);
    }
    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_start(self.cursor()), cx);
    }
    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_end(self.cursor()), cx);
    }
    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }
    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }
    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.prev_boundary(self.cursor()), cx);
        }
        self.insert("", window, cx);
    }
    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.next_boundary(self.cursor()), cx);
        }
        self.insert("", window, cx);
    }
    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.is_empty() {
            self.select_to(self.prev_word(self.cursor()), cx);
        }
        self.insert("", window, cx);
    }
    fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.is_empty() {
            self.select_to(self.next_word(self.cursor()), cx);
        }
        self.insert("", window, cx);
    }
    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.chrome.multiline() && !self.submit_on_enter {
            self.insert("\n", window, cx);
        } else {
            cx.emit(InputEvent::Submit);
        }
    }
    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.chrome.multiline() {
            self.insert("\n", window, cx);
        } else {
            cx.emit(InputEvent::Submit);
        }
    }
    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
            let text = if self.chrome.multiline() {
                text
            } else {
                text.replace(['\n', '\r'], " ")
            };
            self.insert(&text, window, cx);
        }
    }
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected.clone()].to_string(),
            ));
            self.insert("", window, cx);
        }
    }
    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(Snapshot {
                content: self.content.clone(),
                selected: self.selected.clone(),
            });
            self.content = s.content;
            self.selected = s.selected;
            self.marked = None;
            cx.emit(InputEvent::Changed);
            cx.notify();
        }
    }
    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(Snapshot {
                content: self.content.clone(),
                selected: self.selected.clone(),
            });
            self.content = s.content;
            self.selected = s.selected;
            self.marked = None;
            cx.emit(InputEvent::Changed);
            cx.notify();
        }
    }
    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        window.focus(&self.focus);
        self.selecting = true;
        self.goal_x = None;
        let o = self.offset_for_mouse(ev.position);
        if ev.modifiers.shift {
            self.select_to(o, cx);
        } else if ev.click_count == 2 {
            let s = self.prev_word(self.next_boundary(o));
            let e = self.next_word(s);
            self.selected = s..e;
            self.reversed = false;
            cx.notify();
        } else if ev.click_count >= 3 {
            let s = self.content[..o].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let e = self.content[o..]
                .find('\n')
                .map(|i| o + i)
                .unwrap_or(self.content.len());
            self.selected = s..e;
            cx.notify();
        } else {
            self.move_to(o, cx);
        }
    }
    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }
    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.select_to(self.offset_for_mouse(ev.position), cx);
        }
    }

    // utf-16 conversions for the platform input handler
    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut u8o = 0;
        let mut u16o = 0;
        for ch in self.content.chars() {
            if u16o >= offset {
                break;
            }
            u16o += ch.len_utf16();
            u8o += ch.len_utf8();
        }
        u8o
    }
    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut u16o = 0;
        let mut u8o = 0;
        for ch in self.content.chars() {
            if u8o >= offset {
                break;
            }
            u8o += ch.len_utf8();
            u16o += ch.len_utf16();
        }
        u16o
    }
    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end)
    }
    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end)
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.range_from_utf16(&range_utf16);
        actual.replace(self.range_to_utf16(&r));
        Some(self.content[r].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let new_text: String = if self.chrome.multiline() {
            new_text.replace("\r\n", "\n")
        } else {
            new_text.replace(['\n', '\r'], " ")
        };
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        if self.marked.is_none() {
            self.push_undo();
        }
        self.content.replace_range(range.clone(), &new_text);
        let c = range.start + new_text.len();
        self.selected = c..c;
        self.reversed = false;
        self.marked = None;
        self.goal_x = None;
        self.last_edit = Instant::now();
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        if self.marked.is_none() {
            self.push_undo();
        }
        self.content.replace_range(range.clone(), new_text);
        self.marked = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        self.selected = new_selected_utf16
            .as_ref()
            .map(|r| {
                // The selection is relative to the inserted text, in its utf-16.
                let base = self.offset_to_utf16(range.start);
                self.range_from_utf16(&(base + r.start..base + r.end))
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.last_edit = Instant::now();
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.range_from_utf16(&range_utf16);
        let tb = self.text_bounds?;
        let a = self.position_for(r.start)?;
        let b = self.position_for(r.end).unwrap_or(a);
        let origin = tb.origin - self.scroll;
        Some(Bounds::from_corners(
            origin + a,
            origin + point(b.x.max(a.x), b.y + self.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let o = self.offset_for_mouse(p);
        Some(self.offset_to_utf16(o))
    }
}

/// The box `.input` / `.select` / `.textarea` share, focused or not.
/// The descent of the line box a composer's inline-block textarea sits in.
const BASELINE_GAP: f32 = 6.79;

pub fn field_chrome(focused: bool) -> Div {
    div()
        .w_full()
        .py(css(12.0))
        .px(css(14.0))
        .rounded(len(radius::SM))
        .bg(style::color(color::PAPER_RAISED))
        .border(crate::style::bw(1.5))
        .border_color(style::color(color::BORDER))
        .text_size(css(15.0))
        .when(focused, |d| d.shadow(vec![focus_ring()]))
}

/// `box-shadow: 0 0 0 3px var(--accent-soft)`.
pub fn focus_ring() -> gpui::BoxShadow {
    gpui::BoxShadow {
        color: style::color(color::ACCENT_SOFT),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: css(3.0),
    }
}

/// Chromium's default `::placeholder` colour.
pub const PLACEHOLDER: Rgba = Rgba::rgb(0x757575);
/// Chromium's default selection highlight behind ink text.
pub const SELECTION: Rgba = Rgba(0xaccef7ff);

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        if focused != self.was_focused {
            self.was_focused = focused;
            cx.emit(if focused {
                InputEvent::Focus
            } else {
                InputEvent::Blur
            });
        }
        let chrome = self.chrome;
        let base = match chrome {
            Chrome::Field => field_chrome(focused),
            Chrome::Small => field_chrome(focused)
                .text_size(css(13.0))
                .py(css(8.0))
                .px(css(11.0)),
            Chrome::Area => field_chrome(focused)
                .min_h(css(84.0))
                .line_height(style::line(1.55)),
            Chrome::Answer => div()
                .w_full()
                .min_h(css(130.0))
                .py(css(15.0))
                .px(css(17.0))
                .rounded(len(radius::MD))
                .bg(style::color(color::PAPER_RAISED))
                .border(crate::style::bw(1.5))
                .border_color(style::color(color::BORDER))
                .text_size(css(15.0))
                .line_height(style::line(1.6))
                .when(focused, |d| d.shadow(vec![focus_ring()])),
            // A `rows=1` textarea: the UA's 2px padding, and the box rounds
            // its 26.5px scroll height up to 27. It is inline-block, so it
            // sits on the composer's text baseline with the line's descent
            // under it (6.79px, measured in Chromium). That gap is padding
            // here: a margin would collapse into the row's below.
            Chrome::Bare => div()
                .w_full()
                .pt(css(2.0))
                .pb(css(2.0 + BASELINE_GAP))
                .text_size(css(15.0))
                .line_height(style::line(1.5))
                .min_h(css(27.0 + BASELINE_GAP))
                .max_h(css(160.0 + BASELINE_GAP))
                .font_family(font::BODY),
            Chrome::Blank => div()
                .min_w(css(110.0))
                .py(css(4.0))
                .px(css(10.0))
                .mx(css(3.0))
                .border_b(crate::style::bw(2.5))
                .border_color(style::color(match self.verdict {
                    Some(true) => color::CORRECT,
                    Some(false) => color::WRONG,
                    None => color::INK,
                }))
                .when_some(self.verdict, |d, ok| {
                    d.text_color(style::color(if ok {
                        camp_theme::Rgba::rgb(0x51651b)
                    } else {
                        camp_theme::Rgba::rgb(0xa1352b)
                    }))
                })
                .bg(style::color(color::LOCKED))
                .rounded_t(len(radius::SM))
                .font_family(font::BODY)
                .text_size(css(16.0)),
        };
        if focused {
            // Blink: solid for half a second after any edit, then 0.5s cycles.
            window.request_animation_frame();
        }
        base.key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .overflow_hidden()
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::show_character_palette))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .when(self.disabled, |d| d.opacity(0.5))
            .child(TextField {
                input: cx.entity(),
                centered: chrome == Chrome::Blank,
            })
    }
}

/// The element that lays out and paints a [`TextInput`]'s text.
struct TextField {
    input: Entity<TextInput>,
    centered: bool,
}

struct FieldPaint {
    lines: Vec<(usize, WrappedLine)>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    line_height: Pixels,
    placeholder: bool,
    scroll: Point<Pixels>,
    offset_x: Pixels,
}

impl IntoElement for TextField {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

fn shape(
    window: &mut Window,
    text: &str,
    marked: Option<Range<usize>>,
    color: gpui::Hsla,
    wrap: Option<Pixels>,
) -> Vec<(usize, WrappedLine)> {
    let ts = window.text_style();
    let font_size = ts.font_size.to_pixels(window.rem_size());
    let mut out = Vec::new();
    let mut start = 0;
    for hard in text.split('\n') {
        let base = TextRun {
            len: hard.len(),
            font: ts.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs: Vec<TextRun> = match marked
            .as_ref()
            .filter(|m| m.start >= start && m.end <= start + hard.len())
        {
            Some(m) => {
                let (a, b) = (m.start - start, m.end - start);
                [
                    TextRun {
                        len: a,
                        ..base.clone()
                    },
                    TextRun {
                        len: b - a,
                        underline: Some(UnderlineStyle {
                            color: Some(color),
                            thickness: px(1.0),
                            wavy: false,
                        }),
                        ..base.clone()
                    },
                    TextRun {
                        len: hard.len() - b,
                        ..base
                    },
                ]
                .into_iter()
                .filter(|r| r.len > 0)
                .collect()
            }
            None => vec![base],
        };
        let shaped = window
            .text_system()
            .shape_text(
                SharedString::from(hard.to_string()),
                font_size,
                &runs,
                wrap,
                None,
            )
            .map(|v| v.into_iter().next().unwrap_or_default())
            .unwrap_or_default();
        out.push((start, shaped));
        start += hard.len() + 1;
    }
    out
}

impl Element for TextField {
    type RequestLayoutState = ();
    type PrepaintState = FieldPaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let input = self.input.read(cx);
        let multiline = input.chrome.multiline();
        let content = if input.content.is_empty() {
            input.placeholder.to_string()
        } else {
            input.content.clone()
        };
        let line_height = window.line_height();
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        if !multiline {
            style.size.height = line_height.into();
            return (window.request_layout(style, [], cx), ());
        }
        let ts = window.text_style();
        let id = window.request_measured_layout(style, move |known, available, window, _cx| {
            let width = known.width.or(match available.width {
                gpui::AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let font_size = ts.font_size.to_pixels(window.rem_size());
            let mut rows = 0usize;
            for hard in content.split('\n') {
                let run = TextRun {
                    len: hard.len(),
                    font: ts.font(),
                    color: ts.color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                rows += window
                    .text_system()
                    .shape_text(
                        SharedString::from(hard.to_string()),
                        font_size,
                        &[run],
                        width,
                        None,
                    )
                    .map(|v| {
                        v.iter()
                            .map(|l| l.wrap_boundaries().len() + 1)
                            .sum::<usize>()
                    })
                    .unwrap_or(1);
            }
            size(width.unwrap_or(px(0.0)), line_height * rows.max(1) as f32)
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> FieldPaint {
        let input = self.input.read(cx);
        let multiline = input.chrome.multiline();
        let line_height = window.line_height();
        let focused = input.focus.is_focused(window);
        let placeholder = input.content.is_empty();
        let (text, color) = if placeholder {
            (input.placeholder.to_string(), style::color(PLACEHOLDER))
        } else {
            (input.content.clone(), window.text_style().color)
        };
        let marked = input.marked.clone();
        let selected = input.selected.clone();
        let cursor_at = input.cursor();
        let last_edit = input.last_edit;
        let mut scroll = input.scroll;
        let lines = shape(
            window,
            &text,
            marked,
            color,
            multiline.then_some(bounds.size.width),
        );

        // Positions are computed against the fresh layout.
        let probe = TextInput::probe(&lines, line_height);
        let offset_x = if self.centered && !multiline {
            let w = lines.first().map(|(_, l)| l.width()).unwrap_or_default();
            ((bounds.size.width - w) / 2.0).max(px(0.0))
        } else {
            px(0.0)
        };

        // Keep the caret in view.
        if !placeholder && let Some(p) = probe.position_for(cursor_at) {
            if multiline {
                if p.y < scroll.y {
                    scroll.y = p.y;
                } else if p.y + line_height > scroll.y + bounds.size.height {
                    scroll.y = p.y + line_height - bounds.size.height;
                }
            } else if p.x < scroll.x {
                scroll.x = p.x;
            } else if p.x + px(2.0) > scroll.x + bounds.size.width {
                scroll.x = p.x + px(2.0) - bounds.size.width;
            }
        }
        if placeholder {
            scroll = point(px(0.0), px(0.0));
        }
        let origin = bounds.origin + point(offset_x, px(0.0)) - scroll;

        let mut selections = Vec::new();
        if !placeholder && !selected.is_empty() {
            for (start, line) in probe.lines.iter() {
                let end = start + line.len();
                let (a, b) = (selected.start.max(*start), selected.end.min(end));
                if a > b || (a == b && !(selected.start <= end && selected.end > end)) {
                    continue;
                }
                let (Some(pa), Some(pb)) = (probe.position_for(a), probe.position_for(b)) else {
                    continue;
                };
                let mut y = pa.y;
                // One rectangle per visual row the range covers.
                while y <= pb.y {
                    let x0 = if y == pa.y { pa.x } else { px(0.0) };
                    let x1 = if y == pb.y {
                        pb.x + if b == end && selected.end > end {
                            px(6.0)
                        } else {
                            px(0.0)
                        }
                    } else {
                        bounds.size.width
                    };
                    selections.push(fill(
                        Bounds::from_corners(
                            origin + point(x0, y),
                            origin + point(x1, y + line_height),
                        ),
                        style::color(SELECTION),
                    ));
                    y += line_height;
                }
            }
        }

        let blink_on = {
            let t = last_edit.elapsed();
            t < Duration::from_millis(500) || (t.as_millis() / 500) % 2 == 1
        };
        let cursor = (focused && selected.is_empty() && blink_on)
            .then(|| {
                let p = if placeholder {
                    Some(point(px(0.0), px(0.0)))
                } else {
                    probe.position_for(cursor_at)
                }?;
                // A 1px caret in the text colour, as the browser draws it.
                Some(fill(
                    Bounds::new(origin + p, size(css(1.0), line_height)),
                    style::color(color::INK),
                ))
            })
            .flatten();

        self.input.update(cx, |i, _| {
            i.scroll = scroll;
        });
        FieldPaint {
            lines,
            selections,
            cursor,
            line_height,
            placeholder,
            scroll,
            offset_x,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        p: &mut FieldPaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.input.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let origin = bounds.origin + point(p.offset_x, px(0.0)) - p.scroll;
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for q in p.selections.drain(..) {
                window.paint_quad(q);
            }
            let mut y = px(0.0);
            for (_, line) in &p.lines {
                let _ = line.paint(
                    origin + point(px(0.0), y),
                    p.line_height,
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                );
                y += p.line_height * (line.wrap_boundaries().len() + 1) as f32;
            }
            if let Some(c) = p.cursor.take() {
                window.paint_quad(c);
            }
        });
        let lines = std::mem::take(&mut p.lines);
        let lh = p.line_height;
        let placeholder = p.placeholder;
        self.input.update(cx, |i, _| {
            i.lines = if placeholder {
                vec![(0, WrappedLine::default())]
            } else {
                lines
            };
            i.text_bounds = Some(Bounds::new(
                bounds.origin + point(p.offset_x, px(0.0)),
                bounds.size,
            ));
            i.line_height = lh;
        });
    }
}

/// A read-only view of a layout, for position math before it is stored.
struct Probe<'a> {
    lines: &'a [(usize, WrappedLine)],
    line_height: Pixels,
}

impl TextInput {
    fn probe(lines: &[(usize, WrappedLine)], line_height: Pixels) -> Probe<'_> {
        Probe { lines, line_height }
    }
}

impl Probe<'_> {
    fn position_for(&self, offset: usize) -> Option<Point<Pixels>> {
        let mut y = px(0.0);
        for (start, line) in self.lines {
            let end = start + line.len();
            if offset >= *start && offset <= end {
                let p = line.position_for_index(offset - start, self.line_height)?;
                return Some(point(p.x, p.y + y));
            }
            y += self.line_height * (line.wrap_boundaries().len() + 1) as f32;
        }
        None
    }
}
