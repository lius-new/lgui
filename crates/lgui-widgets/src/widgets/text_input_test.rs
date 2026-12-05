//! Characterization tests for the text input control.
//!
//! They drive a rendered input through the handlers it registers (typing, keys, IME
//! composition, focus, wheel) and pin the resulting model, callbacks and semantics, so the
//! control can be restructured without changing how it behaves.
use super::capabilities_test::{EditingGeometry, VIEW, context, dispatch, id, render};
use super::text_input::{TextClipboard, TextInput, TextInputModel, text_input};
use crate::WidgetValue;
use crate::core::*;
use lgui_core::{
    application::{AppView, ApplicationContext},
    session::UiSession,
};
use std::{
    ops::Range,
    sync::{Arc, Mutex},
};

type Configure = Arc<dyn Fn(TextInput) -> TextInput + Send + Sync>;

struct Fixture {
    session: UiSession,
    view: AppView,
    model: Arc<Mutex<TextInputModel>>,
    changes: Arc<Mutex<Vec<String>>>,
    selections: Arc<Mutex<Vec<Range<usize>>>>,
    written: Arc<Mutex<Vec<String>>>,
    _text: Box<dyn std::any::Any>,
}

impl Fixture {
    fn new(
        initial: &str,
        configure: impl Fn(TextInput) -> TextInput + Send + Sync + 'static,
    ) -> Self {
        let model = Arc::new(Mutex::new(TextInputModel::new(initial)));
        let changes = Arc::new(Mutex::new(Vec::new()));
        let selections = Arc::new(Mutex::new(Vec::new()));
        let written = Arc::new(Mutex::new(Vec::new()));
        let configure: Configure = Arc::new(configure);
        let view: AppView = Arc::new({
            let (model, changes, selections, written) = (
                model.clone(),
                changes.clone(),
                selections.clone(),
                written.clone(),
            );
            move |_| {
                let (read, write) = (model.clone(), model.clone());
                let value = WidgetValue::new(
                    move || read.lock().unwrap().clone(),
                    move |next| *write.lock().unwrap() = next,
                );
                let (changes, selections, written) =
                    (changes.clone(), selections.clone(), written.clone());
                let input = text_input(VIEW, value)
                    .public_id("editor")
                    .on_change(move |text| changes.lock().unwrap().push(text))
                    .on_selection(move |range| selections.lock().unwrap().push(range))
                    .clipboard(TextClipboard {
                        read: Some(Arc::new(|| "pasted\nline".to_owned())),
                        write: Some(Arc::new(move |text| written.lock().unwrap().push(text))),
                    });
                configure(input).into()
            }
        });
        let mut session = UiSession::new();
        let text_system = lgui_core::backend::install_font_environment(
            &ApplicationContext::empty(crate::memory::test_memory_options()),
            lgui_core::text::TextSystemHandle::new(EditingGeometry),
        );
        render(&mut session, &view);
        Self {
            session,
            view,
            model,
            changes,
            selections,
            written,
            _text: Box::new(text_system),
        }
    }

    fn send(&mut self, payload: UiEventPayload) {
        let target = id(self.session.tree(), "editor");
        dispatch(self.session.tree(), &target, payload);
        render(&mut self.session, &self.view);
    }

    fn type_text(&mut self, typed: &str) {
        self.send(UiEventPayload::Input {
            text: typed.to_owned(),
        });
    }

    fn press(&mut self, key: NamedKey) {
        self.key(LogicalKey::Named(key), KeyModifiers::empty());
    }

    fn key(&mut self, key: LogicalKey, modifiers: KeyModifiers) {
        self.send(UiEventPayload::Keyboard {
            event: KeyboardEvent {
                state: KeyState::Down,
                key,
                modifiers,
                ..Default::default()
            },
        });
    }

    fn ctrl(&mut self, letter: &str) {
        self.key(LogicalKey::Character(letter.into()), KeyModifiers::CONTROL);
    }

    fn model(&self) -> TextInputModel {
        self.model.lock().unwrap().clone()
    }

    fn text(&self) -> String {
        self.model().text
    }

    fn semantics_value(&self) -> Option<String> {
        self.session
            .tree()
            .public_node("editor")
            .unwrap()
            .semantics
            .value
            .clone()
    }
}

fn plain() -> impl Fn(TextInput) -> TextInput + Send + Sync + 'static {
    |input| input
}

#[test]
fn typing_replaces_the_selection_and_reports_the_change_and_cursor() {
    let mut f = Fixture::new("abc", plain());
    f.type_text("d");
    assert_eq!((f.text(), f.model().cursor), ("abcd".into(), 4));
    f.ctrl("a");
    f.type_text("x");
    assert_eq!((f.text(), f.model().cursor), ("x".into(), 1));
    assert_eq!(*f.changes.lock().unwrap(), vec!["abcd", "x"]);
    assert_eq!(f.selections.lock().unwrap().last(), Some(&(1..1)));
}

#[test]
fn single_line_input_drops_line_breaks_and_multiline_normalizes_them() {
    let mut single = Fixture::new("", plain());
    single.type_text("a\r\nb\nc");
    assert_eq!(single.text(), "abc");

    let mut multi = Fixture::new("", |input| input.multiline(true));
    multi.type_text("a\r\nb\rc");
    assert_eq!(multi.text(), "a\nb\nc");
}

#[test]
fn enter_inserts_a_line_break_only_in_a_multiline_input() {
    let mut single = Fixture::new("ab", plain());
    single.press(NamedKey::Enter);
    assert_eq!(single.text(), "ab");

    let mut multi = Fixture::new("ab", |input| input.multiline(true));
    multi.press(NamedKey::Enter);
    assert_eq!(multi.text(), "ab\n");
}

#[test]
fn arrow_keys_move_by_grapheme_and_shift_extends_the_selection() {
    let mut f = Fixture::new("a😀b", plain());
    f.press(NamedKey::ArrowLeft);
    assert_eq!(f.model().cursor, "a😀".len());
    f.press(NamedKey::ArrowLeft);
    assert_eq!(f.model().cursor, 1);
    f.key(LogicalKey::Named(NamedKey::ArrowRight), KeyModifiers::SHIFT);
    let model = f.model();
    assert_eq!((model.anchor, model.cursor), (1, "a😀".len()));
    f.press(NamedKey::ArrowRight);
    assert_eq!(f.model().selection(), "a😀".len().."a😀".len());
}

#[test]
fn home_end_and_ctrl_arrows_jump_within_the_text() {
    let mut f = Fixture::new("one two three", plain());
    f.press(NamedKey::Home);
    assert_eq!(f.model().cursor, 0);
    f.key(
        LogicalKey::Named(NamedKey::ArrowRight),
        KeyModifiers::CONTROL,
    );
    assert_eq!(f.model().cursor, 4);
    f.press(NamedKey::End);
    assert_eq!(f.model().cursor, 13);
    f.key(
        LogicalKey::Named(NamedKey::ArrowLeft),
        KeyModifiers::CONTROL,
    );
    assert_eq!(f.model().cursor, 8);
}

#[test]
fn home_and_end_stop_at_line_boundaries_unless_control_is_held() {
    let mut f = Fixture::new("ab\ncd\nef", |input| input.multiline(true));
    f.model.lock().unwrap().select(4, 4);
    f.press(NamedKey::Home);
    assert_eq!(f.model().cursor, 3);
    f.press(NamedKey::End);
    assert_eq!(f.model().cursor, 5);
    f.key(LogicalKey::Named(NamedKey::Home), KeyModifiers::CONTROL);
    assert_eq!(f.model().cursor, 0);
    f.key(LogicalKey::Named(NamedKey::End), KeyModifiers::CONTROL);
    assert_eq!(f.model().cursor, 8);
}

#[test]
fn backspace_and_delete_remove_a_grapheme_or_the_selection() {
    let mut f = Fixture::new("ae\u{301}b", plain());
    f.press(NamedKey::Backspace);
    assert_eq!(f.text(), "ae\u{301}");
    f.press(NamedKey::Backspace);
    assert_eq!(f.text(), "a");
    f.press(NamedKey::Home);
    f.press(NamedKey::Delete);
    assert_eq!(f.text(), "");
    assert_eq!(*f.changes.lock().unwrap(), vec!["ae\u{301}", "a", ""]);
}

#[test]
fn undo_redo_follow_control_z_shift_z_and_y() {
    let mut f = Fixture::new("", plain());
    f.type_text("a");
    f.type_text("b");
    f.ctrl("z");
    assert_eq!(f.text(), "a");
    f.ctrl("y");
    assert_eq!(f.text(), "ab");
    f.ctrl("z");
    f.key(
        LogicalKey::Character("z".into()),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(f.text(), "ab");
}

#[test]
fn clipboard_copy_cut_and_paste_use_the_selection() {
    let mut f = Fixture::new("hello", plain());
    f.ctrl("a");
    f.ctrl("c");
    assert_eq!(*f.written.lock().unwrap(), vec!["hello"]);
    assert_eq!(f.text(), "hello");
    f.ctrl("x");
    assert_eq!(f.text(), "");
    assert_eq!(*f.written.lock().unwrap(), vec!["hello", "hello"]);
    f.ctrl("v");
    assert_eq!(f.text(), "pastedline");
}

#[test]
fn multiline_paste_keeps_line_breaks() {
    let mut f = Fixture::new("", |input| input.multiline(true));
    f.ctrl("v");
    assert_eq!(f.text(), "pasted\nline");
}

#[test]
fn read_only_input_navigates_and_copies_but_never_edits() {
    let mut f = Fixture::new("hello", |input| input.read_only(true));
    f.type_text("x");
    f.press(NamedKey::Backspace);
    f.press(NamedKey::Delete);
    f.ctrl("v");
    f.ctrl("a");
    f.ctrl("x");
    f.ctrl("z");
    assert_eq!(f.text(), "hello");
    f.ctrl("c");
    assert_eq!(
        f.written.lock().unwrap().last().map(String::as_str),
        Some("hello")
    );
    f.press(NamedKey::Home);
    assert_eq!(f.model().cursor, 0);
    assert!(f.changes.lock().unwrap().is_empty());
}

#[test]
fn password_input_blocks_copy_and_cut_and_masks_the_semantic_value() {
    let mut f = Fixture::new("héllo", |input| input.password(true));
    f.ctrl("a");
    f.ctrl("c");
    f.ctrl("x");
    assert!(f.written.lock().unwrap().is_empty());
    assert_eq!(f.text(), "héllo");
    assert_eq!(f.semantics_value().as_deref(), Some("•••••"));
}

#[test]
fn semantics_describe_the_value_selection_and_flags() {
    let mut f = Fixture::new("héllo", |input| input.label("Name").multiline(true));
    f.model.lock().unwrap().select(1, 3);
    render(&mut f.session, &f.view);
    let node = f.session.tree().public_node("editor").unwrap();
    assert_eq!(node.semantics.value.as_deref(), Some("héllo"));
    assert_eq!(node.semantics.name.as_deref(), Some("Name"));
    assert_eq!(node.semantics.text.selection, Some(1..2));
    assert_eq!(node.semantics.text.character_count, Some(5));
    assert!(node.semantics.state.multiline);
    assert!(!node.semantics.state.password);
}

#[test]
fn composition_shows_preedit_blocks_keys_and_ends_cleanly() {
    let mut f = Fixture::new("ab", plain());
    f.send(UiEventPayload::CompositionUpdate {
        text: "ni".into(),
        cursor: Some(1..2),
    });
    let model = f.model();
    assert_eq!(
        (model.preedit.as_str(), model.preedit_cursor.clone()),
        ("ni", Some(1..2))
    );
    f.press(NamedKey::Backspace);
    assert_eq!(f.text(), "ab");
    f.send(UiEventPayload::CompositionEnd);
    let model = f.model();
    assert!(model.preedit.is_empty() && model.preedit_cursor.is_none());
    f.press(NamedKey::Backspace);
    assert_eq!(f.text(), "a");
}

#[test]
fn a_read_only_input_ignores_composition() {
    let mut f = Fixture::new("ab", |input| input.read_only(true));
    f.send(UiEventPayload::CompositionUpdate {
        text: "ni".into(),
        cursor: None,
    });
    assert!(f.model().preedit.is_empty());
}

#[test]
fn focus_and_blur_toggle_the_focused_flag_and_blur_drops_the_preedit() {
    let mut f = Fixture::new("ab", plain());
    f.send(UiEventPayload::Focus);
    assert!(f.model().focused);
    f.send(UiEventPayload::CompositionUpdate {
        text: "x".into(),
        cursor: None,
    });
    f.send(UiEventPayload::Blur);
    let model = f.model();
    assert!(!model.focused && model.preedit.is_empty());
}

#[test]
fn unbound_keys_change_nothing() {
    let mut f = Fixture::new("ab", plain());
    f.key(LogicalKey::Character("q".into()), KeyModifiers::empty());
    f.press(NamedKey::F1);
    assert_eq!(f.text(), "ab");
    assert!(f.changes.lock().unwrap().is_empty());
}

#[test]
fn the_wheel_scrolls_a_long_single_line_within_its_bounds() {
    let long = "x".repeat(60);
    let mut f = Fixture::new(&long, |input| input);
    let wheel = |y: f32| UiEventPayload::Wheel {
        delta: WheelDelta {
            x: 0.0,
            y,
            unit: WheelUnit::Pixels,
            phase: TouchPhase::Moved,
            modifiers: KeyModifiers::empty(),
        },
    };
    f.send(wheel(-50.0));
    assert_eq!(f.model().scroll.x, 50.0);
    f.send(wheel(10_000.0));
    assert_eq!(f.model().scroll.x, 0.0);
    f.send(wheel(-100_000.0));
    let max = f.model().scroll.x;
    assert!(
        max > 50.0 && max < 600.0,
        "scroll clamps to the overflow: {max}"
    );
    f.send(wheel(-1.0));
    assert_eq!(f.model().scroll.x, max);
}

#[test]
fn the_semantic_set_value_action_is_ignored_when_read_only() {
    let mut f = Fixture::new("keep", |input| input.read_only(true));
    let target = id(f.session.tree(), "editor");
    let output = f
        .session
        .handle_input(InputEvent::Semantic(SemanticInput::SetValue {
            target,
            value: "changed".into(),
        }));
    for action in output.default_actions {
        for event in f.session.handle_default_action(action).action_events {
            event.dispatch(&mut context());
        }
    }
    assert_eq!(f.text(), "keep");
}
