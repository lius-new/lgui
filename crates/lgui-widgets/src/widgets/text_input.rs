//! Portable editing state and a renderer-measured single/multiline text control.
use crate::WidgetValue;
use crate::core::*;
use crate::theme::ThemeContext;
use lgui_core::text::{TextLayout, TextLayoutRequest};
use std::{
    any::Any,
    ops::Range,
    sync::{Arc, Mutex},
};
use unicode_segmentation::UnicodeSegmentation;
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TextInputModel {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    pub focused: bool,
    pub preedit: String,
    pub preedit_cursor: Option<Range<usize>>,
    pub scroll: Point,
    undo: Vec<(String, usize, usize)>,
    redo: Vec<(String, usize, usize)>,
}
impl TextInputModel {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            anchor: cursor,
            ..Default::default()
        }
    }
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    fn boundary(&self, index: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain(std::iter::once(self.text.len()))
            .take_while(|i| *i <= index)
            .last()
            .unwrap_or(0)
    }
    pub fn select(&mut self, anchor: usize, cursor: usize) {
        self.anchor = self.boundary(anchor);
        self.cursor = self.boundary(cursor);
    }
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }
    fn remember(&mut self) {
        self.undo
            .push((self.text.clone(), self.anchor, self.cursor));
        self.redo.clear();
    }
    pub fn replace_selection(&mut self, text: &str) {
        self.select(self.anchor, self.cursor);
        if text.is_empty() && self.selection().is_empty() {
            return;
        }
        self.remember();
        let r = self.selection();
        self.text.replace_range(r.clone(), text);
        self.cursor = r.start + text.len();
        self.anchor = self.cursor;
        self.preedit.clear();
        self.preedit_cursor = None;
    }
    pub fn backspace(&mut self) {
        self.select(self.anchor, self.cursor);
        if self.selection().is_empty() {
            self.anchor = self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i);
        }
        if !self.selection().is_empty() {
            self.replace_selection("");
        }
    }
    pub fn delete_forward(&mut self) {
        self.select(self.anchor, self.cursor);
        if self.selection().is_empty() {
            self.anchor = self.text[self.cursor..]
                .graphemes(true)
                .next()
                .map_or(self.cursor, |s| self.cursor + s.len());
        }
        if !self.selection().is_empty() {
            self.replace_selection("");
        }
    }
    pub fn move_cursor(&mut self, right: bool, extend: bool) {
        self.select(self.anchor, self.cursor);
        let to = if !extend && !self.selection().is_empty() {
            if right {
                self.selection().end
            } else {
                self.selection().start
            }
        } else if right {
            self.text[self.cursor..]
                .graphemes(true)
                .next()
                .map_or(self.cursor, |s| self.cursor + s.len())
        } else {
            self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        self.cursor = to;
        if !extend {
            self.anchor = to;
        }
    }
    pub fn move_vertical(&mut self, down: bool, extend: bool) {
        self.select(self.anchor, self.cursor);
        let start = self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1);
        let col = self.text[start..self.cursor].graphemes(true).count();
        let next = if down {
            self.text[self.cursor..]
                .find('\n')
                .map(|i| self.cursor + i + 1)
        } else if start > 0 {
            Some(self.text[..start - 1].rfind('\n').map_or(0, |i| i + 1))
        } else {
            None
        };
        if let Some(next) = next {
            let end = self.text[next..]
                .find('\n')
                .map_or(self.text.len(), |i| next + i);
            self.cursor = self.text[next..end]
                .grapheme_indices(true)
                .nth(col)
                .map_or(end, |(i, _)| next + i);
            if !extend {
                self.anchor = self.cursor;
            }
        }
    }
    pub fn move_word(&mut self, right: bool, extend: bool) {
        self.select(self.anchor, self.cursor);
        self.cursor = if right {
            self.text[self.cursor..]
                .unicode_word_indices()
                .find(|(i, _)| *i > 0)
                .map_or(self.text.len(), |(i, _)| self.cursor + i)
        } else {
            self.text[..self.cursor]
                .unicode_word_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        if !extend {
            self.anchor = self.cursor;
        }
    }
    pub fn undo(&mut self) {
        if let Some((text, a, c)) = self.undo.pop() {
            self.redo
                .push((self.text.clone(), self.anchor, self.cursor));
            self.text = text;
            self.anchor = a;
            self.cursor = c;
            self.preedit.clear();
        }
    }
    pub fn redo(&mut self) {
        if let Some((text, a, c)) = self.redo.pop() {
            self.undo
                .push((self.text.clone(), self.anchor, self.cursor));
            self.text = text;
            self.anchor = a;
            self.cursor = c;
            self.preedit.clear();
        }
    }
}
#[derive(Clone, Default)]
pub struct TextClipboard {
    pub read: Option<Arc<dyn Fn() -> String + Send + Sync>>,
    pub write: Option<Arc<dyn Fn(String) + Send + Sync>>,
}
type Changed = Arc<dyn Fn(String) + Send + Sync>;
type Selected = Arc<dyn Fn(Range<usize>) + Send + Sync>;
type Identified = Arc<dyn Fn(IdentifiedEvent) + Send + Sync>;
#[derive(Clone, Default)]
struct InputActions;
impl ComponentState for InputActions {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn handle_action(&mut self, action: &UiAction) -> ComponentActionOutcome {
        let id = match action.id().as_str() {
            "semantic.set_value" => "input.set_value",
            POINTER_DOWN_ACTION => "input.pointer_down",
            POINTER_DRAG_ACTION => "input.pointer_drag",
            _ => return ComponentActionOutcome::ignored(),
        };
        ComponentActionOutcome::handled(false)
            .emit(UiAction::new(id).payload(action.payload_value().unwrap_or_default().to_owned()))
    }
}
pub struct TextInput {
    rect: UiRect,
    model: WidgetValue<TextInputModel>,
    multiline: bool,
    read_only: bool,
    password: bool,
    placeholder: String,
    placeholder_style: Option<TextStyle>,
    caret_color: Option<Color>,
    selection_color: Option<Color>,
    clipboard: TextClipboard,
    changed: Option<Changed>,
    selected: Option<Selected>,
    style: Option<(VisualStyle, TextStyle)>,
    public_id: Option<Arc<str>>,
    identified: Option<Identified>,
    identity: Option<UiId>,
    label: Option<String>,
}
pub fn text_input(rect: UiRect, model: impl Into<WidgetValue<TextInputModel>>) -> TextInput {
    let rect = UiRect::new(
        rect.left,
        rect.top,
        rect.right.max(rect.left),
        rect.bottom.max(rect.top),
    );
    TextInput {
        rect,
        model: model.into(),
        multiline: false,
        read_only: false,
        password: false,
        placeholder: String::new(),
        placeholder_style: None,
        caret_color: None,
        selection_color: None,
        clipboard: TextClipboard::default(),
        changed: None,
        selected: None,
        style: None,
        public_id: None,
        identified: None,
        identity: None,
        label: None,
    }
}
pub fn multiline_input(rect: UiRect, model: impl Into<WidgetValue<TextInputModel>>) -> TextInput {
    text_input(rect, model).multiline(true)
}
impl TextInput {
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Reuses an existing native focus target during an application's migration.
    pub fn id(mut self, id: UiId) -> Self {
        self.identity = Some(id);
        self
    }
    pub fn public_id(mut self, id: impl Into<Arc<str>>) -> Self {
        self.public_id = Some(id.into());
        self
    }
    /// Receives committed value/selection changes with the control's public ID.
    /// Raw pointer, keyboard and input events use RuntimeOutput::identified_events.
    pub fn on_identified_event(
        mut self,
        f: impl Fn(IdentifiedEvent) + Send + Sync + 'static,
    ) -> Self {
        self.identified = Some(Arc::new(f));
        self
    }
    pub fn multiline(mut self, v: bool) -> Self {
        self.multiline = v;
        self
    }
    pub fn read_only(mut self, v: bool) -> Self {
        self.read_only = v;
        self
    }
    pub fn password(mut self, v: bool) -> Self {
        self.password = v;
        self
    }
    pub fn placeholder(mut self, v: impl Into<String>) -> Self {
        self.placeholder = v.into();
        self
    }
    /// Style of the placeholder, which otherwise reuses the text style.
    pub fn placeholder_style(mut self, v: TextStyle) -> Self {
        self.placeholder_style = Some(v);
        self
    }
    /// Caret color, which otherwise follows the theme accent.
    pub fn caret_color(mut self, v: Color) -> Self {
        self.caret_color = Some(v);
        self
    }
    /// Selection highlight color, which otherwise follows the theme accent.
    pub fn selection_color(mut self, v: Color) -> Self {
        self.selection_color = Some(v);
        self
    }
    pub fn clipboard(mut self, v: TextClipboard) -> Self {
        self.clipboard = v;
        self
    }
    pub fn on_change(mut self, f: impl Fn(String) + Send + Sync + 'static) -> Self {
        self.changed = Some(Arc::new(f));
        self
    }
    pub fn on_selection(mut self, f: impl Fn(Range<usize>) + Send + Sync + 'static) -> Self {
        self.selected = Some(Arc::new(f));
        self
    }
    pub fn style(mut self, panel: VisualStyle, text: TextStyle) -> Self {
        self.style = Some((panel, text));
        self
    }
}
fn commit(
    state: &WidgetValue<TextInputModel>,
    before: TextInputModel,
    mut next: TextInputModel,
    changed: &Option<Changed>,
    selected: &Option<Selected>,
) {
    next.select(next.anchor, next.cursor);
    if before != next {
        if before.text != next.text
            && let Some(f) = changed
        {
            f(next.text.clone());
        }
        if before.selection() != next.selection()
            && let Some(f) = selected
        {
            f(next.selection());
        }
        state.set(next);
    }
}
fn composed(model: &TextInputModel) -> String {
    let mut text = model.text.clone();
    if !model.preedit.is_empty() {
        text.replace_range(model.selection(), &model.preedit);
    }
    text
}
fn display_cursor(model: &TextInputModel, password: bool) -> usize {
    let full = composed(model);
    let mut index = if model.preedit.is_empty() {
        model.cursor
    } else {
        model.selection().start
            + model
                .preedit_cursor
                .as_ref()
                .map_or(model.preedit.len(), |r| r.end.min(model.preedit.len()))
    };
    index = index.min(full.len());
    while !full.is_char_boundary(index) {
        index -= 1;
    }
    if password {
        full[..index].graphemes(true).count()
    } else {
        full[..index].chars().count()
    }
}
#[derive(Clone)]
struct InputGeometry {
    inner: UiRect,
    style: TextStyle,
    layout: Option<TextLayout>,
}
fn select_at(
    state: &WidgetValue<TextInputModel>,
    geometry: &Mutex<InputGeometry>,
    action: &UiAction,
    origin: UiRect,
    extend: bool,
    password: bool,
    selected: &Option<Selected>,
) {
    let Some((x, y)) = action.payload_value().and_then(|s| s.split_once(',')) else {
        return;
    };
    let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>()) else {
        return;
    };
    let before = state.get();
    let mut next = before.clone();
    if let Some(layout) = &geometry.lock().expect("input geometry poisoned").layout {
        // Default actions carry coordinates relative to the actual hit rectangle,
        // including layout/anchor/scroll translations, rather than declared bounds.
        let mut index = layout.hit_test(origin.left + x, origin.top + y).index;
        if password {
            index = next
                .text
                .grapheme_indices(true)
                .nth(index)
                .map_or(next.text.len(), |(i, _)| i);
        } else {
            index = next
                .text
                .char_indices()
                .nth(index)
                .map_or(next.text.len(), |(i, _)| i);
        }
        next.select(if extend { next.anchor } else { index }, index);
    }
    commit(state, before, next, &None, selected);
}
fn move_visual(
    model: &mut TextInputModel,
    geo: &InputGeometry,
    down: bool,
    extend: bool,
    password: bool,
) {
    if let Some(layout) = &geo.layout
        && let Some(caret) = layout.caret_rect(display_cursor(model, password))
    {
        let y = (caret.top + caret.bottom) / 2.0
            + if down {
                caret.height()
            } else {
                -caret.height()
            };
        let index = layout.hit_test(caret.left, y).index;
        let byte = if password {
            model
                .text
                .grapheme_indices(true)
                .nth(index)
                .map_or(model.text.len(), |(i, _)| i)
        } else {
            model
                .text
                .char_indices()
                .nth(index)
                .map_or(model.text.len(), |(i, _)| i)
        };
        model.select(if extend { model.anchor } else { byte }, byte);
    } else {
        model.move_vertical(down, extend);
    }
}
fn keep_visible(model: &mut TextInputModel, geo: &InputGeometry, multiline: bool, password: bool) {
    let bounds = geo.inner.translate(-model.scroll.x, -model.scroll.y);
    if let Some(l) = layout(&display(model, password), bounds, geo.style, multiline) {
        if let Some(c) = l.caret_rect(display_cursor(model, password)) {
            if c.left < geo.inner.left {
                model.scroll.x = (model.scroll.x + c.left - geo.inner.left).max(0.0);
            } else if c.right > geo.inner.right {
                model.scroll.x += c.right - geo.inner.right;
            }
            if multiline {
                if c.top < geo.inner.top {
                    model.scroll.y = (model.scroll.y + c.top - geo.inner.top).max(0.0);
                } else if c.bottom > geo.inner.bottom {
                    model.scroll.y += c.bottom - geo.inner.bottom;
                }
            }
        }
        if multiline {
            model.scroll.x = 0.0;
            model.scroll.y = model
                .scroll
                .y
                .clamp(0.0, (l.height - geo.inner.height()).max(0.0));
        } else {
            model.scroll.y = 0.0;
            model.scroll.x = model
                .scroll
                .x
                .clamp(0.0, (l.width - geo.inner.width()).max(0.0));
        }
    }
}
fn display(model: &TextInputModel, password: bool) -> String {
    let mut text = model.text.clone();
    if !model.preedit.is_empty() {
        text.replace_range(model.selection(), &model.preedit);
    }
    if password {
        "•".repeat(text.graphemes(true).count())
    } else {
        text
    }
}
fn layout(value: &str, bounds: UiRect, style: TextStyle, multiline: bool) -> Option<TextLayout> {
    let mut request = TextLayoutRequest::for_style(value, bounds, &style);
    if multiline {
        request.max_lines = None;
    } else {
        request.bounds.right = request.bounds.left + 1_000_000.0;
    }
    lgui_core::text::layout(&request)
}
#[derive(Clone, Copy)]
struct InputMode {
    multiline: bool,
    read_only: bool,
    password: bool,
}
fn input_semantics(m: &TextInputModel, label: Option<String>, mode: InputMode) -> Semantics {
    let mut semantics = Semantics::new(if mode.password {
        SemanticRole::PasswordInput
    } else {
        SemanticRole::TextInput
    })
    .value(if mode.password {
        "•".repeat(m.text.graphemes(true).count())
    } else {
        m.text.clone()
    })
    .action(SemanticAction::SetValue);
    semantics.state.read_only = mode.read_only;
    semantics.name = label;
    semantics.state.multiline = mode.multiline;
    semantics.state.password = mode.password;
    semantics.text.selection = Some(
        m.text[..m.selection().start].chars().count()..m.text[..m.selection().end].chars().count(),
    );
    semantics.text.character_count = Some(m.text.chars().count());
    semantics
}
/// Highlight rectangles for the selection and underline rectangles for the preedit text.
fn selection_areas(
    layout: &TextLayout,
    m: &TextInputModel,
    password: bool,
) -> (Vec<UiRect>, Vec<UiRect>) {
    let count = |end: usize| {
        if password {
            m.text[..end].graphemes(true).count()
        } else {
            m.text[..end].chars().count()
        }
    };
    let selection = m.selection();
    if m.preedit.is_empty() {
        let selected = count(selection.start)..count(selection.end);
        return (layout.selection_rects(selected), Vec::new());
    }
    let underline = count(selection.start)..display_cursor(m, password);
    (Vec::new(), layout.selection_rects(underline))
}
/// Moves the cursor to the start or end of its line, or of the text with `ctrl`.
fn move_to_edge(next: &mut TextInputModel, end: bool, ctrl: bool, extend: bool) {
    next.cursor = match (end, ctrl) {
        (false, true) => 0,
        (false, false) => next.text[..next.cursor].rfind('\n').map_or(0, |i| i + 1),
        (true, true) => next.text.len(),
        (true, false) => next.text[next.cursor..]
            .find('\n')
            .map_or(next.text.len(), |i| next.cursor + i),
    };
    if !extend {
        next.anchor = next.cursor;
    }
}

/// Copies the selection to the clipboard; a cut also removes it when the input is editable.
fn copy_or_cut(next: &mut TextInputModel, cut: bool, mode: InputMode, clipboard: &TextClipboard) {
    if mode.password {
        return;
    }
    if let Some(write) = &clipboard.write {
        write(next.text[next.selection()].to_owned());
    }
    if cut && !mode.read_only {
        next.replace_selection("");
    }
}

/// Replaces the selection with the clipboard text, dropping line breaks in a single-line input.
fn paste_text(next: &mut TextInputModel, mode: InputMode, clipboard: &TextClipboard) {
    if let Some(read) = &clipboard.read {
        let text = read();
        next.replace_selection(&if mode.multiline {
            text
        } else {
            text.replace(['\n', '\r'], "")
        });
    }
}

/// Applies one key press to `next`; returns whether the key was an editing/navigation binding.
fn apply_key(
    next: &mut TextInputModel,
    key: &KeyboardEvent,
    mode: InputMode,
    clipboard: &TextClipboard,
    geometry: &Mutex<InputGeometry>,
) -> bool {
    let extend = key.modifiers.shift();
    let ctrl = key.modifiers.ctrl() || key.modifiers.meta();
    let mut handled = true;
    match &key.key {
        LogicalKey::Named(NamedKey::ArrowLeft) if ctrl => next.move_word(false, extend),
        LogicalKey::Named(NamedKey::ArrowRight) if ctrl => next.move_word(true, extend),
        LogicalKey::Named(NamedKey::ArrowLeft) => next.move_cursor(false, extend),
        LogicalKey::Named(NamedKey::ArrowRight) => next.move_cursor(true, extend),
        LogicalKey::Named(NamedKey::ArrowUp) if mode.multiline => move_visual(
            next,
            &geometry.lock().expect("input geometry poisoned"),
            false,
            extend,
            mode.password,
        ),
        LogicalKey::Named(NamedKey::ArrowDown) if mode.multiline => move_visual(
            next,
            &geometry.lock().expect("input geometry poisoned"),
            true,
            extend,
            mode.password,
        ),
        LogicalKey::Named(NamedKey::Home) => move_to_edge(next, false, ctrl, extend),
        LogicalKey::Named(NamedKey::End) => move_to_edge(next, true, ctrl, extend),
        LogicalKey::Named(NamedKey::Backspace) if !mode.read_only => next.backspace(),
        LogicalKey::Named(NamedKey::Delete) if !mode.read_only => next.delete_forward(),
        LogicalKey::Named(NamedKey::Enter) if mode.multiline && !mode.read_only => {
            next.replace_selection("\n")
        }
        LogicalKey::Character(k) if ctrl && k.eq_ignore_ascii_case("a") => next.select_all(),
        LogicalKey::Character(k) if ctrl && k.eq_ignore_ascii_case("z") && !mode.read_only => {
            if extend {
                next.redo()
            } else {
                next.undo()
            }
        }
        LogicalKey::Character(k) if ctrl && k.eq_ignore_ascii_case("y") && !mode.read_only => {
            next.redo()
        }
        LogicalKey::Character(k)
            if ctrl && (k.eq_ignore_ascii_case("c") || k.eq_ignore_ascii_case("x")) =>
        {
            copy_or_cut(next, k.eq_ignore_ascii_case("x"), mode, clipboard)
        }
        LogicalKey::Character(k) if ctrl && k.eq_ignore_ascii_case("v") && !mode.read_only => {
            paste_text(next, mode, clipboard)
        }
        _ => handled = false,
    }
    handled
}
/// Multiline input keeps line breaks as `\n`; single-line input drops them.
fn normalize_line_breaks(text: &str, multiline: bool) -> String {
    if multiline {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.replace(['\n', '\r'], "")
    }
}
fn wrap_for_multiline(style: TextStyle, multiline: bool) -> TextStyle {
    if multiline {
        style
            .wrap(TextWrap::Words)
            .vertical_align(lgui_core::text::TextVerticalAlign::Top)
    } else {
        style
    }
}
/// The drawn text must span every wrapped row the layout measures; a scrolled `bounds` would
/// otherwise cut off the last rows while the caret is still placed on them.
fn text_draw_bounds(
    measured: Option<&TextLayout>,
    bounds: UiRect,
    inner: UiRect,
    multiline: bool,
) -> UiRect {
    if multiline {
        let rows = measured.map_or(0.0, |l| l.height);
        UiRect::new(
            bounds.left,
            bounds.top,
            bounds.right,
            bounds.top + rows.max(inner.height()),
        )
    } else {
        UiRect::new(
            bounds.left,
            bounds.top,
            bounds.left + 1_000_000.0,
            bounds.bottom,
        )
    }
}
/// An empty layout has no glyph to place a caret on, so the start of a one-character line is
/// measured to get the line's caret rect.
fn caret_rect(
    model: &TextInputModel,
    measured: Option<&TextLayout>,
    bounds: UiRect,
    style: TextStyle,
    mode: InputMode,
) -> Option<UiRect> {
    let index = display_cursor(model, mode.password);
    measured
        .and_then(|l| l.caret_rect(index))
        .or_else(|| layout("M", bounds, style, mode.multiline).and_then(|l| l.caret_rect(0)))
}
/// The model, measured geometry and callbacks every input handler works on.
#[derive(Clone)]
struct InputHandle {
    model: WidgetValue<TextInputModel>,
    geometry: Arc<Mutex<InputGeometry>>,
    mode: InputMode,
    changed: Option<Changed>,
    selected: Option<Selected>,
}
impl InputHandle {
    fn keep_visible(&self, next: &mut TextInputModel) {
        keep_visible(
            next,
            &self.geometry.lock().expect("input geometry poisoned"),
            self.mode.multiline,
            self.mode.password,
        );
    }
    fn commit(&self, before: TextInputModel, next: TextInputModel) {
        commit(&self.model, before, next, &self.changed, &self.selected);
    }
    /// Replaces the selection with typed text.
    fn edit(&self, text: &str) {
        let before = self.model.get();
        let mut next = before.clone();
        next.replace_selection(&normalize_line_breaks(text, self.mode.multiline));
        self.keep_visible(&mut next);
        self.commit(before, next);
    }
    /// Applies a key press; returns whether it was consumed.
    fn key(&self, key: &KeyboardEvent, clipboard: &TextClipboard) -> bool {
        let before = self.model.get();
        if !before.preedit.is_empty() {
            return false;
        }
        let mut next = before.clone();
        next.select(next.anchor, next.cursor);
        let handled = apply_key(&mut next, key, self.mode, clipboard, &self.geometry);
        if handled {
            self.keep_visible(&mut next);
            self.commit(before, next);
        }
        handled
    }
    fn scroll(&self, delta: WheelDelta) {
        let geo = self.geometry.lock().expect("input geometry poisoned");
        let factor = if delta.unit == WheelUnit::Lines {
            48.0
        } else {
            1.0
        };
        let multiline = self.mode.multiline;
        self.model.update(|m| {
            if let Some(l) = &geo.layout {
                if multiline {
                    m.scroll.y = (m.scroll.y - delta.y * factor)
                        .clamp(0.0, (l.height - geo.inner.height()).max(0.0));
                } else {
                    m.scroll.x = (m.scroll.x - (delta.x + delta.y) * factor)
                        .clamp(0.0, (l.width - geo.inner.width()).max(0.0));
                }
            }
        });
    }
    fn compose(&self, text: &str, cursor: Option<Range<usize>>) {
        if self.mode.read_only {
            return;
        }
        self.model.update(|m| {
            m.preedit = text.to_owned();
            m.preedit_cursor = cursor;
            self.keep_visible(m);
        });
    }
    fn end_composition(&self) {
        self.model.update(|m| {
            m.preedit.clear();
            m.preedit_cursor = None;
        });
    }
    fn focus(&self) {
        self.model.update(|m| {
            m.focused = true;
            self.keep_visible(m);
        });
    }
    fn blur(&self) {
        self.model.update(|m| {
            m.focused = false;
            m.preedit.clear();
        });
    }
    /// The `input.set_value` semantic action: replaces the whole text.
    fn set_value(&self, action: &UiAction) {
        if self.mode.read_only {
            return;
        }
        let before = self.model.get();
        let mut next = before.clone();
        next.select_all();
        let value = action.payload_value().unwrap_or_default();
        next.replace_selection(&normalize_line_breaks(value, self.mode.multiline));
        self.commit(before, next);
    }
    fn pointer(&self, action: &UiAction, origin: UiRect, extend: bool) {
        select_at(
            &self.model,
            &self.geometry,
            action,
            origin,
            extend,
            self.mode.password,
            &self.selected,
        );
    }
}
/// What the render pass needs besides the handle.
struct InputPaint {
    rect: UiRect,
    placeholder: String,
    placeholder_style: Option<TextStyle>,
    caret_color: Option<Color>,
    selection_color: Option<Color>,
    style: Option<(VisualStyle, TextStyle)>,
    label: Option<String>,
    identity: Option<UiId>,
}
impl InputPaint {
    /// Selection highlights, text and caret clipped to the padded inner rect.
    fn content(
        &self,
        cx: &ElementRenderCx<'_, '_, '_>,
        tokens: &crate::theme::ThemeTokens,
        m: &TextInputModel,
        text_style: TextStyle,
        mode: InputMode,
        geometry: &Mutex<InputGeometry>,
    ) -> (UiElement, Option<UiRect>) {
        let padding = (tokens.spacing.sm.max(0) as f32)
            .min(self.rect.width().max(0.0) / 2.0)
            .min(self.rect.height().max(0.0) / 2.0);
        let inner = self.rect.inset(EdgeInsets::all(padding));
        let value = display(m, mode.password);
        let bounds = inner.translate(-m.scroll.x, -m.scroll.y);
        let mut content = UiElement::clip(cx.auto_id(), inner, 0.0, 0.0);
        let measured = layout(&value, bounds, text_style, mode.multiline);
        *geometry.lock().expect("input geometry poisoned") = InputGeometry {
            inner,
            style: text_style,
            layout: measured.clone(),
        };
        if let Some(l) = &measured {
            let (highlights, underlines) = selection_areas(l, m, mode.password);
            for area in highlights {
                content = content.child(UiElement::panel(
                    cx.auto_id(),
                    area,
                    VisualStyle::filled(self.selection_color.unwrap_or(tokens.colors.accent))
                        .alpha(80),
                ));
            }
            for area in underlines {
                content = content.child(UiElement::panel(
                    cx.auto_id(),
                    UiRect::new(area.left, area.bottom - 1.0, area.right, area.bottom),
                    VisualStyle::filled(tokens.colors.accent),
                ));
            }
        }
        let (value, shown_style) = if value.is_empty() {
            let style = self.placeholder_style.unwrap_or(text_style);
            (
                self.placeholder.clone(),
                wrap_for_multiline(style, mode.multiline),
            )
        } else {
            (value, text_style)
        };
        // The drawn text must span every wrapped row the layout measures; a
        // scrolled `bounds` would otherwise cut off the last rows while the
        // caret is still placed on them.
        let text_bounds = text_draw_bounds(measured.as_ref(), bounds, inner, mode.multiline);
        content = content.child(
            UiElement::text(cx.auto_id(), text_bounds, value, shown_style).paint_bounds(inner),
        );
        let mut caret = None;
        if m.focused
            && let Some(rect) = caret_rect(m, measured.as_ref(), bounds, text_style, mode)
        {
            caret = Some(rect);
            let bar = UiRect::new(rect.left, rect.top, rect.left + 1.0, rect.bottom);
            content = content.child(cx.compile(super::caret_blink::blinking_caret(
                bar,
                VisualStyle::filled(self.caret_color.unwrap_or(tokens.colors.accent)),
                super::caret_blink::caret_activity(bar),
            )));
        }
        (content, caret)
    }
}
impl InputPaint {
    fn render(self, cx: ElementRenderCx<'_, '_, '_>, handle: InputHandle) -> UiElement {
        let mode = handle.mode;
        let id = self.identity.clone().unwrap_or_else(|| cx.id.clone());
        cx.context
            .component_state_mut(&id, |_: &mut InputActions| {});
        let tokens = cx
            .try_use_context::<ThemeContext>()
            .map(|t| *t.tokens())
            .unwrap_or_default();
        let default = TextStyle::new(
            tokens.colors.text,
            tokens.typography.body_size.abs() as f32,
            tokens.typography.body_weight as i32,
        );
        let (panel, text_style) = self.style.unwrap_or((
            VisualStyle::filled(tokens.colors.surface_interactive)
                .radius(tokens.radii.medium as f32),
            default,
        ));
        let text_style = wrap_for_multiline(text_style, mode.multiline);
        let mut m = handle.model.get();
        m.select(m.anchor, m.cursor);
        let semantics = input_semantics(&m, self.label.clone(), mode);
        let (content, caret) = self.content(&cx, &tokens, &m, text_style, mode, &handle.geometry);
        let mut root = UiElement::panel(id, self.rect, panel)
            .interaction(InteractionRole::Custom("text-input"))
            .cursor(CursorIcon::Text)
            .semantics(semantics)
            .event_policy(EventPolicy {
                hover: true,
                press: true,
                focus: true,
            });
        if let Some(caret) = caret {
            root = root.ime_cursor_rect(caret);
        }
        let rect = self.rect;
        let (set, down, drag) = (handle.clone(), handle.clone(), handle);
        root.child(content)
            .on_action("input.set_value", move |_, action| set.set_value(action))
            .on_action("input.pointer_down", move |_, action| {
                down.pointer(action, rect, false)
            })
            .on_action("input.pointer_drag", move |_, action| {
                drag.pointer(action, rect, true)
            })
    }
}
/// Wraps a user callback so the identified-event stream sees the same value.
fn notify_changed(
    changed: Option<Changed>,
    identified: Option<Identified>,
    name: Option<Arc<str>>,
) -> Option<Changed> {
    Some(Arc::new(move |value| {
        if let Some(f) = &changed {
            f(value.clone());
        }
        if let (Some(f), Some(name)) = (&identified, &name) {
            f(IdentifiedEvent {
                node: name.clone(),
                payload: UiEventPayload::Change { value: Some(value) },
            });
        }
    }))
}
fn notify_selected(
    selected: Option<Selected>,
    identified: Option<Identified>,
    name: Option<Arc<str>>,
) -> Option<Selected> {
    Some(Arc::new(move |range| {
        if let Some(f) = &selected {
            f(range.clone());
        }
        if let (Some(f), Some(name)) = (&identified, &name) {
            f(IdentifiedEvent {
                node: name.clone(),
                payload: UiEventPayload::Selection { range },
            });
        }
    }))
}
impl From<TextInput> for Element {
    fn from(w: TextInput) -> Self {
        let mode = InputMode {
            multiline: w.multiline,
            read_only: w.read_only,
            password: w.password,
        };
        let handle = InputHandle {
            model: w.model,
            geometry: Arc::new(Mutex::new(InputGeometry {
                inner: w.rect.inset(EdgeInsets::all(6.0)),
                style: w
                    .style
                    .map_or(TextStyle::new(Color::WHITE, 14.0, 400), |(_, s)| s),
                layout: None,
            })),
            mode,
            changed: notify_changed(w.changed, w.identified.clone(), w.public_id.clone()),
            selected: notify_selected(w.selected, w.identified, w.public_id.clone()),
        };
        let paint = InputPaint {
            rect: w.rect,
            placeholder: w.placeholder,
            placeholder_style: w.placeholder_style,
            caret_color: w.caret_color,
            selection_color: w.selection_color,
            style: w.style,
            label: w.label,
            identity: w.identity,
        };
        let clipboard = w.clipboard;
        let (render, edit, key, wheel) = (
            handle.clone(),
            handle.clone(),
            handle.clone(),
            handle.clone(),
        );
        let (compose, end, focus, blur) = (handle.clone(), handle.clone(), handle.clone(), handle);
        let element = Element::new(move |cx| paint.render(cx, render))
            .on_input(move |cx, text| {
                if !edit.mode.read_only {
                    cx.prevent_default();
                    edit.edit(text);
                }
            })
            .on_key_down(move |cx, event| {
                if event.state == KeyState::Down && key.key(event, &clipboard) {
                    cx.prevent_default();
                }
            })
            .on_wheel(move |cx, delta| {
                wheel.scroll(delta);
                cx.prevent_default();
            })
            .on_composition_update(move |_, text, cursor| compose.compose(text, cursor))
            .on_composition_end(move |_| end.end_composition())
            .on_focus(move |_| focus.focus())
            .on_blur(move |_| blur.blur());
        match w.public_id {
            Some(name) => element.public_id(name),
            None => element,
        }
    }
}
impl IntoElementContent for TextInput {
    fn append_to(self, children: &mut Vec<Element>) {
        children.push(self.into());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editing_respects_graphemes_selection_and_undo() {
        let mut m = TextInputModel::new("a👩‍💻中");
        m.backspace();
        assert_eq!(m.text, "a👩‍💻");
        m.backspace();
        assert_eq!(m.text, "a");
        m.undo();
        assert_eq!(m.text, "a👩‍💻");
        m.select_all();
        m.replace_selection("β");
        assert_eq!(m.cursor, 2);
        m.undo();
        assert_eq!(m.text, "a👩‍💻");
        m.redo();
        assert_eq!(m.text, "β");
    }
    #[test]
    fn vertical_selection_and_invalid_offsets_stay_on_boundaries() {
        let mut m = TextInputModel::new("αβ\n中xy");
        m.select(1, 4);
        assert!(m.text.is_char_boundary(m.anchor));
        m.select(4, 4);
        m.move_vertical(true, false);
        assert_eq!(&m.text[..m.cursor], "αβ\n中x");
        m.move_cursor(false, true);
        assert!(!m.selection().is_empty());
    }
}
