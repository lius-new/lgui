use super::*;

#[doc(hidden)]
pub fn apply_events_to_animations(
    tree: &HostTree,
    animations: &mut AnimationRegistry,
    events: impl IntoIterator<Item = UiEvent>,
) -> bool {
    let mut changed = false;
    for event in events {
        changed |= apply_event_to_animations(tree, animations, event);
    }
    changed
}

/// Moves the animation targets of one property off `previous` and onto `current`.
fn transfer_property(
    tree: &HostTree,
    animations: &mut AnimationRegistry,
    property: AnimProperty,
    previous: Option<UiId>,
    current: Option<UiId>,
) -> bool {
    let mut changed = false;
    if let Some(id) = previous {
        changed |= set_node_animation_targets(tree, animations, id, property, false);
    }
    if let Some(id) = current {
        changed |= set_node_animation_targets(tree, animations, id, property, true);
    }
    changed
}

fn apply_event_to_animations(
    tree: &HostTree,
    animations: &mut AnimationRegistry,
    event: UiEvent,
) -> bool {
    match event {
        UiEvent::HoverChanged { previous, current } => transfer_property(
            tree,
            animations,
            AnimProperty::Hover,
            previous,
            current.map(|hit| hit.id),
        ),
        UiEvent::PressedChanged { previous, current } => transfer_property(
            tree,
            animations,
            AnimProperty::Pressed,
            previous,
            current.map(|hit| hit.id),
        ),
        UiEvent::FocusChanged { previous, current } => transfer_property(
            tree,
            animations,
            AnimProperty::Focus,
            previous,
            current.map(|hit| hit.id),
        ),
        UiEvent::Clicked(hit) => {
            set_node_animation_targets(tree, animations, hit.id, AnimProperty::Focus, true)
        }
        UiEvent::PointerLeft { previous: Some(id) } => {
            let hover = set_node_animation_targets(
                tree,
                animations,
                id.clone(),
                AnimProperty::Hover,
                false,
            );
            let pressed =
                set_node_animation_targets(tree, animations, id, AnimProperty::Pressed, false);
            hover | pressed
        }
        UiEvent::PointerLeft { previous: None }
        | UiEvent::Wheel { .. }
        | UiEvent::TextInput { .. }
        | UiEvent::ImeStarted { .. }
        | UiEvent::ImeUpdated { .. }
        | UiEvent::ImeEnded { .. }
        | UiEvent::Keyboard { .. }
        | UiEvent::PointerPressed { .. }
        | UiEvent::PointerMoved { .. }
        | UiEvent::PointerDragged { .. }
        | UiEvent::PointerReleased { .. }
        | UiEvent::SemanticValue { .. }
        | UiEvent::SemanticAction { .. } => false,
    }
}

fn set_node_animation_targets(
    tree: &HostTree,
    animations: &mut AnimationRegistry,
    id: UiId,
    property: AnimProperty,
    active: bool,
) -> bool {
    let Some(node) = tree.node(&id) else {
        return false;
    };
    if !event_policy_allows(node.event_policy, property) {
        return false;
    }
    let mut changed = false;
    for binding in node
        .animation_bindings
        .iter()
        .copied()
        .filter(|binding| binding.property == property)
    {
        changed |= animations.set_binding_target(id.clone(), binding, active);
    }
    changed
}

fn event_policy_allows(policy: super::EventPolicy, property: AnimProperty) -> bool {
    match property {
        AnimProperty::Hover => policy.hover,
        AnimProperty::Pressed => policy.press,
        AnimProperty::Focus => policy.focus,
        _ => true,
    }
}
