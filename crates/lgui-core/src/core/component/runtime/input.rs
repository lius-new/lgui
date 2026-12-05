use super::*;

impl UiRuntime {
    pub fn handle_input(&mut self, tree: &HostTree, input: InputEvent) -> RuntimeOutput {
        let behavior = tree.behavior_events(&input, self.events.state().focused.as_ref());
        let focus_traversal = match &input {
            InputEvent::Keyboard(event)
                if event.state == KeyState::Down
                    && event.key == LogicalKey::Named(NamedKey::Tab) =>
            {
                Some(event.modifiers.shift())
            }
            _ => None,
        };
        let events = self.events.dispatch(tree, input);
        let mut default_actions = Vec::new();
        for event in &events {
            self.push_default_actions(event, &mut default_actions);
        }
        if let Some(reverse) = focus_traversal {
            default_actions.extend(self.focus_traversal_action(tree, reverse));
        }
        let mut handler_events: Vec<_> = events
            .iter()
            .flat_map(|event| tree.handler_events(event))
            .collect();
        handler_events.extend(behavior);
        for event in events.iter().cloned() {
            self.dirty.mark_event(event);
        }
        // Components may derive visuals directly from `interaction_flags` without declaring an
        // animation. Hover, press and focus changes therefore invalidate their component owners
        // independently from animation target updates. Raw pointer coordinates remain excluded.
        self.mark_component_owners(tree, events.iter().flat_map(interaction_state_target_ids));
        let animation_changed =
            apply_events_to_animations(tree, &mut self.animations, events.iter().cloned());
        if animation_changed {
            self.mark_component_owners(tree, events.iter().flat_map(event_target_ids));
        }
        let dirty_bounds = self.dirty.take().bounds(tree);
        RuntimeOutput {
            events,
            handler_events,
            action_events: Vec::new(),
            default_actions,
            dirty_bounds,
            animation_changed,
            route_changed: false,
        }
    }
}

fn targeted(target: &UiId, action: UiAction) -> UiDefaultAction {
    UiDefaultAction {
        event_target: target.clone(),
        action_target: target.clone(),
        action,
    }
}

/// Maps a navigation or editing key to the default text action it triggers.
fn keyboard_default_action(event: &crate::core::KeyboardEvent) -> Option<UiAction> {
    let direction = |name: &'static str| {
        UiAction::new(name).payload(if event.modifiers.shift() {
            "extend"
        } else {
            "collapse"
        })
    };
    let ctrl_letter =
        |key: &str, letter: &str| event.modifiers.ctrl() && key.eq_ignore_ascii_case(letter);
    match &event.key {
        LogicalKey::Named(NamedKey::Backspace) => Some(UiAction::new("text.backspace")),
        LogicalKey::Named(NamedKey::ArrowLeft) => Some(direction("text.move.left")),
        LogicalKey::Named(NamedKey::ArrowRight) => Some(direction("text.move.right")),
        LogicalKey::Named(NamedKey::ArrowUp) => Some(direction("text.move.up")),
        LogicalKey::Named(NamedKey::ArrowDown) => Some(direction("text.move.down")),
        LogicalKey::Named(NamedKey::Enter) => Some(UiAction::new("text.input").payload("\n")),
        LogicalKey::Character(key) if ctrl_letter(key.as_str(), "a") => {
            Some(UiAction::new("text.select.all"))
        }
        LogicalKey::Character(key) if ctrl_letter(key.as_str(), "c") => {
            Some(UiAction::new("text.copy"))
        }
        LogicalKey::Character(key) if ctrl_letter(key.as_str(), "v") => {
            Some(UiAction::new("text.paste"))
        }
        _ => None,
    }
}

/// The accessibility action id forwarded to components; click/focus/blur/set-value are handled elsewhere.
fn semantic_action_id(action: &super::SemanticAction) -> Option<&'static str> {
    Some(match action {
        super::SemanticAction::Increment => "semantic.increment",
        super::SemanticAction::Decrement => "semantic.decrement",
        super::SemanticAction::ScrollIntoView => "semantic.scroll_into_view",
        super::SemanticAction::ScrollUp => "semantic.scroll_up",
        super::SemanticAction::ScrollDown => "semantic.scroll_down",
        super::SemanticAction::ScrollLeft => "semantic.scroll_left",
        super::SemanticAction::ScrollRight => "semantic.scroll_right",
        super::SemanticAction::SetTextSelection => "semantic.set_text_selection",
        super::SemanticAction::Click
        | super::SemanticAction::Focus
        | super::SemanticAction::Blur
        | super::SemanticAction::SetValue => return None,
    })
}

impl UiRuntime {
    fn push_default_actions(&self, event: &UiEvent, out: &mut Vec<UiDefaultAction>) {
        match event {
            UiEvent::Wheel { hit, delta } => {
                let target = hit.action_target.as_ref().unwrap_or(&hit.id);
                if self.component_states.contains(target) {
                    let unit = match delta.unit {
                        crate::core::WheelUnit::Lines => 'l',
                        crate::core::WheelUnit::Pixels => 'p',
                    };
                    out.push(UiDefaultAction {
                        event_target: hit.id.clone(),
                        action_target: target.clone(),
                        action: UiAction::new(super::WHEEL_ACTION)
                            .payload(format!("{},{},{unit}", delta.x, delta.y)),
                    });
                }
                if let Some(action) = hit.action.as_ref() {
                    out.push(UiDefaultAction {
                        event_target: hit.id.clone(),
                        action_target: target.clone(),
                        action: action.clone().payload(delta.y.to_string()),
                    });
                }
            }
            UiEvent::Clicked(hit) => {
                if let Some(action) = hit.action.as_ref() {
                    let target = hit.action_target.as_ref().unwrap_or(&hit.id);
                    out.push(UiDefaultAction {
                        event_target: hit.id.clone(),
                        action_target: target.clone(),
                        action: action.clone(),
                    });
                }
            }
            UiEvent::TextInput { target, text } => {
                out.push(targeted(
                    target,
                    UiAction::new("text.input").payload(text.clone()),
                ));
            }
            UiEvent::SemanticValue { target, value } => {
                out.push(targeted(
                    target,
                    UiAction::new("semantic.set_value").payload(value.clone()),
                ));
            }
            UiEvent::SemanticAction { target, action } => {
                if let Some(id) = semantic_action_id(action) {
                    out.push(targeted(target, UiAction::new(id)));
                }
            }
            UiEvent::Keyboard { target, event } if event.state == KeyState::Down => {
                if let Some(action) = keyboard_default_action(event) {
                    out.push(targeted(target, action));
                }
            }
            UiEvent::PointerPressed { hit, pointer, .. } => {
                self.push_pointer_action(super::POINTER_DOWN_ACTION, hit, pointer, out)
            }
            UiEvent::PointerDragged { hit, pointer } => {
                self.push_pointer_action(super::POINTER_DRAG_ACTION, hit, pointer, out)
            }
            UiEvent::PointerReleased { hit, pointer } => {
                self.push_pointer_action(super::POINTER_UP_ACTION, hit, pointer, out)
            }
            _ => {}
        }
    }

    /// Forwards a pointer phase, relative to the hit rectangle, to stateful components only.
    fn push_pointer_action(
        &self,
        action: &'static str,
        hit: &crate::core::HitResult,
        pointer: &crate::core::PointerData,
        out: &mut Vec<UiDefaultAction>,
    ) {
        let target = hit.action_target.as_ref().unwrap_or(&hit.id);
        if !self.component_states.contains(target) {
            return;
        }
        let point = pointer.point;
        let payload = format!("{},{}", point.x - hit.rect.left, point.y - hit.rect.top);
        out.push(UiDefaultAction {
            event_target: hit.id.clone(),
            action_target: target.clone(),
            action: UiAction::new(action).payload(payload),
        });
    }

    fn focus_traversal_action(&self, tree: &HostTree, reverse: bool) -> Option<UiDefaultAction> {
        let target = self
            .events
            .state()
            .focused
            .or_else(|| tree.active_focus_scope_id())
            .or_else(|| tree.focusable_hits().into_iter().next().map(|hit| hit.id))?;
        Some(targeted(
            &target,
            UiAction::new(FOCUS_TRAVERSAL_ACTION).payload(if reverse {
                "reverse"
            } else {
                "forward"
            }),
        ))
    }
}

pub(super) fn event_target_ids(event: &UiEvent) -> Vec<&UiId> {
    match event {
        UiEvent::HoverChanged { previous, current }
        | UiEvent::PressedChanged { previous, current } => previous
            .iter()
            .chain(current.iter().map(|hit| &hit.id))
            .collect(),
        UiEvent::Clicked(hit)
        | UiEvent::Wheel { hit, .. }
        | UiEvent::PointerPressed { hit, .. }
        | UiEvent::PointerMoved { hit, .. }
        | UiEvent::PointerDragged { hit, .. }
        | UiEvent::PointerReleased { hit, .. } => vec![&hit.id],
        UiEvent::TextInput { target, .. }
        | UiEvent::ImeStarted { target }
        | UiEvent::ImeUpdated { target, .. }
        | UiEvent::ImeEnded { target }
        | UiEvent::Keyboard { target, .. }
        | UiEvent::SemanticValue { target, .. }
        | UiEvent::SemanticAction { target, .. } => vec![target],
        UiEvent::FocusChanged { current, previous } => previous
            .iter()
            .chain(current.iter().map(|hit| &hit.id))
            .collect(),
        UiEvent::PointerLeft { previous } => previous.iter().collect(),
    }
}

pub(super) fn interaction_state_target_ids(event: &UiEvent) -> Vec<&UiId> {
    match event {
        UiEvent::HoverChanged { previous, current }
        | UiEvent::PressedChanged { previous, current } => previous
            .iter()
            .chain(current.iter().map(|hit| &hit.id))
            .collect(),
        UiEvent::FocusChanged { previous, current } => previous
            .iter()
            .chain(current.iter().map(|hit| &hit.id))
            .collect(),
        UiEvent::PointerLeft { previous } => previous.iter().collect(),
        UiEvent::Clicked(_)
        | UiEvent::Wheel { .. }
        | UiEvent::TextInput { .. }
        | UiEvent::ImeStarted { .. }
        | UiEvent::ImeUpdated { .. }
        | UiEvent::ImeEnded { .. }
        | UiEvent::Keyboard { .. }
        | UiEvent::PointerPressed { .. }
        | UiEvent::PointerMoved { .. }
        | UiEvent::PointerDragged { .. }
        | UiEvent::PointerReleased { .. } => Vec::new(),
        UiEvent::SemanticValue { .. } | UiEvent::SemanticAction { .. } => Vec::new(),
    }
}
