use super::*;
use crate::{
    application::AppView,
    core::{
        Color, Element, ElementRenderCx, InputEvent, InteractionRole, Point, PointerButton,
        PointerData, State, TextStyle, UiElement, UiId, VisualStyle, component, group, text,
    },
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn relative_animated_content_stays_visible_when_its_parent_component_is_reused() {
    use crate::core::*;
    #[derive(Clone, Default)]
    struct Spin(f32);
    impl CompositingLayerAnimation for Spin {
        fn advance(&mut self, elapsed: f32) -> bool {
            self.0 += elapsed;
            true
        }
        fn compositing_layer_spec(&self) -> CompositingLayerSpec {
            CompositingLayerSpec::new().rotation_degrees(self.0)
        }
    }
    let viewport = UiRect::new(0.0, 0.0, 400.0, 24.0);
    let view: AppView = Arc::new(move |_| {
        component((), move |_, _| {
            group(viewport)
                .child(
                    group(viewport)
                        .layout(LayoutSpec::Flex(FlexLayout::default()))
                        .child(group(UiRect::new(0.0, 0.0, 60.0, 24.0)).public_id("target")),
                )
                .child(
                    group(viewport).visibility(Visibility::Collapsed).child(
                        Element::new(move |cx: ElementRenderCx<'_, '_, '_>| {
                            UiElement::group(cx.id, UiRect::new(0.0, 0.0, 24.0, 24.0))
                                .children(cx.children)
                                .layout(LayoutSpec::Flex(FlexLayout::default()))
                                .size_constraints(SizeConstraints::new(
                                    Dimension::Content,
                                    Dimension::Points(24.0),
                                ))
                                .overflow(Overflow::Clip)
                                .relative_to(RelativePlacement {
                                    target: "target".into(),
                                    relation: RelativeRelation::Before,
                                    order: 0,
                                })
                        })
                        .child(
                            animated_compositing_layer(
                                UiRect::new(0.0, 0.0, 14.0, 14.0),
                                |_: &mut Spin| {},
                            )
                            .public_id("spinner")
                            .size_constraints(SizeConstraints::new(
                                Dimension::Points(14.0),
                                Dimension::Points(14.0),
                            ))
                            .flex_item(FlexItem {
                                align_self: Some(Align::Center),
                                ..Default::default()
                            })
                            .child(Element::new(
                                move |cx: ElementRenderCx<'_, '_, '_>| {
                                    UiElement::panel(
                                        cx.id,
                                        UiRect::new(0.0, 0.0, 14.0, 14.0),
                                        VisualStyle::filled(Color::WHITE),
                                    )
                                    .size_constraints(SizeConstraints::new(
                                        Dimension::Points(14.0),
                                        Dimension::Points(14.0),
                                    ))
                                    .overflow(Overflow::Clip)
                                },
                            )),
                        ),
                    ),
                )
        })
    });
    let mut session = UiSession::new();
    for frame in 0..5 {
        if frame > 0 {
            let output = session.advance(16.0);
            assert!(output.animation_changed);
            if let Some(bounds) = output.dirty_bounds {
                session.invalidations_mut().invalidate_rect(bounds);
            }
        }
        let commit = session.render_view(&view, viewport, UiScale::ONE);
        let spinner = session
            .tree()
            .nodes()
            .iter()
            .find(|n| n.public_id.as_deref() == Some("spinner"))
            .unwrap();
        let child = session.tree().node(&spinner.children[0]).unwrap();
        assert_eq!(
            child.layout_rect, spinner.layout_rect,
            "frame {frame}: layer content drifted"
        );
        if frame > 0 {
            assert_eq!(
                session.layout_metrics().laid_out_nodes,
                0,
                "composition must not run layout"
            );
        }
        assert!(
            session.tree().is_visible(&spinner.id),
            "frame {frame}: hidden spinner"
        );
        assert!(
            spinner.layout_rect.width() > 0.0,
            "frame {frame}: empty spinner {:?}",
            spinner.layout_rect
        );
        assert!(
            !commit.scene.commands().is_empty(),
            "frame {frame}: empty scene"
        );
        assert_eq!(session.runtime().frame_interval_ms(), Some(16));
    }
}

#[test]
fn full_invalidation_marks_retained_components_dirty() {
    let mut session = UiSession::new();
    let components = session.runtime().component_tree();
    components.begin_render();
    let root = components.root(UiId::owned("session-root"), "session-root");
    components.begin_component_execution(root);
    components.finish_component(root);
    components.end_render();
    assert!(!components.is_dirty(root));

    session.invalidate_all();

    assert!(session.runtime().component_tree().is_dirty(root));
}

#[test]
fn suspending_rendering_releases_the_host_and_preserves_component_state() {
    let mut session = UiSession::new();
    let components = session.runtime().component_tree();
    components.begin_render();
    let root = components.root(UiId::owned("session-root"), "session-root");
    components.begin_component_execution(root);
    components.finish_component(root);
    components.end_render();

    session.suspend_rendering();

    assert!(!session.has_tree());
    assert!(session.runtime().component_tree().is_alive(root));
    assert!(session.runtime().component_tree().is_dirty(root));
}

#[test]
fn trimmed_component_output_rebuilds_without_losing_state() {
    let executions = Arc::new(AtomicUsize::new(0));
    let captured = Arc::new(Mutex::new(None::<State<i32>>));
    let view: AppView = Arc::new({
        let executions = Arc::clone(&executions);
        let captured = Arc::clone(&captured);
        move |_cx| {
            component((), {
                let executions = Arc::clone(&executions);
                let captured = Arc::clone(&captured);
                move |cx, _| {
                    executions.fetch_add(1, Ordering::SeqCst);
                    let value = cx.state(1_i32);
                    *captured.lock().expect("captured state poisoned") = Some(value.clone());
                    text(
                        UiRect::new(0.0, 0.0, 120.0, 40.0),
                        format!("value={}", value.get()),
                        TextStyle::new(Color::WHITE, 14.0, 400),
                    )
                }
            })
        }
    });
    let viewport = UiRect::new(0.0, 0.0, 120.0, 40.0);
    let mut session = UiSession::new();

    session.render_view(&view, viewport, UiScale::ONE);
    captured
        .lock()
        .expect("captured state poisoned")
        .as_ref()
        .expect("state handle missing")
        .set(7);
    session.apply_pending_updates();
    session.render_view(&view, viewport, UiScale::ONE);
    let before = session.memory_usage().0.rebuildable_bytes;

    assert!(before > 0);
    assert_eq!(session.trim_component_outputs(0), before);
    session.render_view(&view, viewport, UiScale::ONE);

    assert_eq!(executions.load(Ordering::SeqCst), 3);
    assert_eq!(
        captured
            .lock()
            .expect("captured state poisoned")
            .as_ref()
            .expect("state handle missing")
            .get(),
        7
    );
}

#[test]
fn state_update_uses_host_diff_damage_instead_of_invalidating_the_component_bounds() {
    let state = Arc::new(Mutex::new(None::<State<i32>>));
    let captured = Arc::clone(&state);
    let view: AppView = Arc::new(move |cx| {
        let count = cx.state(0_i32);
        *captured.lock().expect("captured state poisoned") = Some(count.clone());
        group(UiRect::new(0.0, 0.0, 400.0, 300.0)).content((
            text(
                UiRect::new(20.0, 20.0, 180.0, 60.0),
                "unchanged",
                TextStyle::new(Color::WHITE, 18.0, 400),
            ),
            text(
                UiRect::new(20.0, 80.0, 180.0, 120.0),
                format!("count={}", count.get()),
                TextStyle::new(Color::WHITE, 18.0, 400),
            ),
        ))
    });
    let viewport = UiRect::new(0.0, 0.0, 400.0, 300.0);
    let mut session = UiSession::new();

    let first = session.render_view(&view, viewport, UiScale::ONE);
    assert!(first.damage.dirty.is_full());

    state
        .lock()
        .expect("captured state poisoned")
        .as_ref()
        .expect("state handle missing")
        .update(|count| *count += 1);
    let pending = session.apply_pending_updates();
    assert_eq!(pending.dirty_ids.len(), 1);

    let second = session.render_view(&view, viewport, UiScale::ONE);

    assert!(!second.damage.dirty.is_full());
    assert!(!second.damage.dirty.is_empty());
    assert!(second.damage.dirty.dirty_area() < second.damage.dirty.viewport_area() / 2.0);
    assert!(second.damage.dirty.effective_rects().iter().all(|rect| {
        rect.intersect(UiRect::new(20.0, 20.0, 180.0, 60.0))
            .is_none()
    }));
}

#[test]
fn pointer_focus_reexecutes_components_losing_and_gaining_focus() {
    let first_executions = Arc::new(AtomicUsize::new(0));
    let second_executions = Arc::new(AtomicUsize::new(0));
    let first_observed_focus = Arc::new(Mutex::new(Vec::new()));
    let second_observed_focus = Arc::new(Mutex::new(Vec::new()));
    let first_id = Arc::new(Mutex::new(None::<UiId>));
    let second_id = Arc::new(Mutex::new(None::<UiId>));
    let view: AppView = Arc::new({
        let first_executions = Arc::clone(&first_executions);
        let second_executions = Arc::clone(&second_executions);
        let first_observed_focus = Arc::clone(&first_observed_focus);
        let second_observed_focus = Arc::clone(&second_observed_focus);
        let first_id = Arc::clone(&first_id);
        let second_id = Arc::clone(&second_id);
        move |_cx| {
            let field = |rect: UiRect,
                         executions: Arc<AtomicUsize>,
                         observed_focus: Arc<Mutex<Vec<bool>>>,
                         field_id: Arc<Mutex<Option<UiId>>>| {
                component((), move |_cx, _props| {
                    executions.fetch_add(1, Ordering::SeqCst);
                    Element::new(move |cx: ElementRenderCx<'_, '_, '_>| {
                        let focused = cx.context.interaction_flags(&cx.id).focused;
                        observed_focus
                            .lock()
                            .expect("observed focus poisoned")
                            .push(focused);
                        *field_id.lock().expect("field id poisoned") = Some(cx.id.clone());
                        UiElement::panel(
                            cx.id,
                            rect,
                            VisualStyle::filled(if focused {
                                Color(0x00FF00)
                            } else {
                                Color(0xFF0000)
                            }),
                        )
                        .interaction(InteractionRole::Button)
                    })
                })
            };
            group(UiRect::new(0.0, 0.0, 240.0, 120.0)).content((
                field(
                    UiRect::new(0.0, 0.0, 120.0, 40.0),
                    Arc::clone(&first_executions),
                    Arc::clone(&first_observed_focus),
                    Arc::clone(&first_id),
                ),
                field(
                    UiRect::new(0.0, 60.0, 120.0, 100.0),
                    Arc::clone(&second_executions),
                    Arc::clone(&second_observed_focus),
                    Arc::clone(&second_id),
                ),
            ))
        }
    });
    let viewport = UiRect::new(0.0, 0.0, 240.0, 120.0);
    let mut session = UiSession::new();

    session.render_view(&view, viewport, UiScale::ONE);
    let first_id = first_id
        .lock()
        .expect("first id poisoned")
        .clone()
        .expect("first id missing");
    let second_id = second_id
        .lock()
        .expect("second id poisoned")
        .clone()
        .expect("second id missing");

    click(&mut session, Point::new(10.0, 10.0));
    assert_eq!(
        session.runtime().interaction_state().focused,
        Some(first_id)
    );
    session.render_view(&view, viewport, UiScale::ONE);

    click(&mut session, Point::new(10.0, 70.0));
    assert_eq!(
        session.runtime().interaction_state().focused,
        Some(second_id)
    );
    session.render_view(&view, viewport, UiScale::ONE);

    assert_eq!(first_executions.load(Ordering::SeqCst), 3);
    assert_eq!(second_executions.load(Ordering::SeqCst), 2);
    assert_eq!(
        *first_observed_focus
            .lock()
            .expect("first observed focus poisoned"),
        vec![false, true, false]
    );
    assert_eq!(
        *second_observed_focus
            .lock()
            .expect("second observed focus poisoned"),
        vec![false, true]
    );
}

fn click(session: &mut UiSession, point: Point) {
    for input in [
        InputEvent::PointerDown {
            pointer: PointerData::mouse(point),
            button: PointerButton::Left,
        },
        InputEvent::PointerUp {
            pointer: PointerData::mouse(point),
            button: PointerButton::Left,
        },
    ] {
        let output = session.handle_input(input);
        if let Some(bounds) = output.dirty_bounds {
            session.invalidations_mut().invalidate_rect(bounds);
        }
    }
}

#[test]
fn signal_binding_patches_its_node_without_running_any_component() {
    use crate::core::{Signal, ellipse};
    let executions = Arc::new(AtomicUsize::new(0));
    let handle = Arc::new(Mutex::new(None::<Signal<bool>>));
    let view: AppView = Arc::new({
        let executions = Arc::clone(&executions);
        let handle = Arc::clone(&handle);
        move |_cx| {
            component((), {
                let executions = Arc::clone(&executions);
                let handle = Arc::clone(&handle);
                move |cx, _| {
                    executions.fetch_add(1, Ordering::SeqCst);
                    let hot = cx.signal(false);
                    *handle.lock().expect("handle poisoned") = Some(hot.clone());
                    group(UiRect::new(0.0, 0.0, 400.0, 300.0)).content((
                        text(
                            UiRect::new(20.0, 20.0, 180.0, 60.0),
                            "unchanged",
                            TextStyle::new(Color::WHITE, 18.0, 400),
                        ),
                        ellipse(
                            UiRect::new(20.0, 80.0, 60.0, 120.0),
                            VisualStyle::filled(Color::BLACK),
                        )
                        .public_id("dot")
                        .bind(&hot, |hot, node| {
                            node.style =
                                VisualStyle::filled(if *hot { Color::WHITE } else { Color::BLACK });
                        }),
                    ))
                }
            })
        }
    });
    let viewport = UiRect::new(0.0, 0.0, 400.0, 300.0);
    let mut session = UiSession::new();
    session.render_view(&view, viewport, UiScale::ONE);
    assert_eq!(executions.load(Ordering::SeqCst), 1);

    handle
        .lock()
        .expect("handle poisoned")
        .as_ref()
        .expect("signal missing")
        .set(true);
    let pending = session.apply_pending_updates();
    assert!(pending.dirty_ids.len() == 1);
    let commit = session.render_view(&view, viewport, UiScale::ONE);

    assert_eq!(executions.load(Ordering::SeqCst), 1);
    assert!(commit.metrics.visited_host_nodes <= 2);
    assert!(!commit.damage.dirty.is_full());
    assert!(commit.damage.dirty.dirty_area() < commit.damage.dirty.viewport_area() / 4.0);
    let dot = session
        .tree()
        .nodes()
        .iter()
        .find(|node| node.style.fill == Some(Color::WHITE))
        .expect("bound node was not patched");
    assert_eq!(dot.layout_rect, UiRect::new(20.0, 80.0, 60.0, 120.0));

    // Setting an equal value changes nothing.
    handle
        .lock()
        .expect("handle poisoned")
        .as_ref()
        .expect("signal missing")
        .set(true);
    assert!(session.apply_pending_updates().dirty_ids.is_empty());
}

#[test]
fn dispatch_input_runs_the_handlers_an_input_event_triggers() {
    use crate::{
        application::ApplicationContext,
        core::{HostTree, UiNode, UiNodeKind},
        window::WindowId,
    };
    let clicks = Arc::new(AtomicUsize::new(0));
    let mut tree = HostTree::new();
    tree.push(
        UiNode::new(
            UiId::owned("button"),
            UiNodeKind::Button,
            UiRect::new(0.0, 0.0, 100.0, 100.0),
        )
        .interaction(InteractionRole::Button)
        .on_click({
            let clicks = Arc::clone(&clicks);
            move |_| {
                clicks.fetch_add(1, Ordering::SeqCst);
            }
        }),
    );
    let mut session = UiSession::new();
    session.replace_tree(tree);
    let application = ApplicationContext::empty(crate::memory::test_memory_options());
    let window = WindowId::new("test");
    let point = Point::new(10.0, 10.0);

    session.dispatch_input(
        InputEvent::PointerDown {
            pointer: PointerData::mouse(point),
            button: PointerButton::Left,
        },
        &application,
        &window,
    );
    assert_eq!(clicks.load(Ordering::SeqCst), 0);
    session.dispatch_input(
        InputEvent::PointerUp {
            pointer: PointerData::mouse(point),
            button: PointerButton::Left,
        },
        &application,
        &window,
    );
    assert_eq!(clicks.load(Ordering::SeqCst), 1);

    let output = session.handle_input(InputEvent::PointerDown {
        pointer: PointerData::mouse(point),
        button: PointerButton::Left,
    });
    session.dispatch_output(output, &application, &window);
    let output = session.handle_input(InputEvent::PointerUp {
        pointer: PointerData::mouse(point),
        button: PointerButton::Left,
    });
    session.dispatch_output(output, &application, &window);
    assert_eq!(clicks.load(Ordering::SeqCst), 2);
}
