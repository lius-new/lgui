use super::*;
use crate::core::ShadowStyle;

fn tree(x: f32, shadow: Option<ShadowStyle>) -> HostTree {
    let mut tree = HostTree::new();
    let mut root = UiNode::new(
        UiId::new("shadow"),
        UiNodeKind::Group,
        UiRect::new(x, 40.0, x + 40.0, 80.0),
    );
    root.shadow = shadow;
    tree.push(root);
    tree.push(
        UiNode::new(
            UiId::new("circle"),
            UiNodeKind::Ellipse,
            UiRect::new(x + 5.0, 45.0, x + 35.0, 75.0),
        )
        .parent(UiId::new("shadow"))
        .style(VisualStyle::filled(Color::WHITE)),
    );
    tree
}

#[test]
fn shadow_is_one_alpha_layer_and_does_not_change_layout_or_hit_bounds() {
    let tree = tree(40.0, Some(ShadowStyle::default()));
    let node = tree.node(&UiId::new("shadow")).unwrap();
    assert_eq!(node.layout_rect, UiRect::new(40.0, 40.0, 80.0, 80.0));
    assert_eq!(node.hit_rect, node.layout_rect);
    let scene = compile_scene(&tree);
    assert_eq!(scene.commands().len(), 1);
    let ScenePrimitive::CompositingLayer {
        rect,
        spec,
        commands,
        ..
    } = &scene.commands()[0]
    else {
        panic!("shadow layer");
    };
    assert!(rect.left < 40.0 && rect.right > 80.0 && rect.bottom > 80.0);
    assert_eq!(spec.shadow, Some(ShadowStyle::default()));
    assert_eq!(commands.len(), 1);
    assert!(matches!(commands[0], ScenePrimitive::Ellipse { .. }));
    assert_eq!(
        commands[0].rect().translate(rect.left, rect.top),
        tree.node(&UiId::new("circle")).unwrap().layout_rect
    );
    assert_eq!(scene_root_ids(&tree), vec![UiId::new("shadow")]);
    assert_eq!(
        compile_scene_root(&tree, &UiId::new("shadow")).commands(),
        scene.commands()
    );
}

#[test]
fn no_shadow_keeps_existing_scene_and_movement_reuses_shadow_content() {
    assert!(matches!(
        compile_scene(&tree(40.0, None)).commands()[0],
        ScenePrimitive::Ellipse { .. }
    ));
    let a = compile_scene(&tree(40.0, Some(ShadowStyle::default())));
    let b = compile_scene(&tree(100.0, Some(ShadowStyle::default())));
    let signature = |scene: &Scene| match scene.commands()[0] {
        ScenePrimitive::CompositingLayer {
            content_signature, ..
        } => content_signature,
        _ => panic!("layer"),
    };
    assert_eq!(signature(&a), signature(&b));
}

#[test]
fn shadow_scales_filter_distances_with_dpi() {
    let style = ShadowStyle::default()
        .offset(-2.0, 4.0)
        .blur(3.0)
        .spread(2.0);
    let logical = compile_scene(&tree(40.0, Some(style)));
    let physical = logical.project_to_physical(UiScale::new(1.5));
    let ScenePrimitive::CompositingLayer { spec, rect, .. } = physical.commands()[0] else {
        panic!("layer");
    };
    let projected = spec.shadow.unwrap();
    assert_eq!(
        (
            projected.offset_x(),
            projected.offset_y(),
            projected.blur_sigma(),
            projected.spread_radius()
        ),
        (-3.0, 6.0, 4.5, 3.0)
    );
    let expected = UiScale::new(1.5).physical_ui_rect(logical.commands()[0].rect());
    assert_eq!(
        rect,
        UiRect::new(
            expected.left.floor(),
            expected.top.floor(),
            expected.right.ceil(),
            expected.bottom.ceil()
        )
    );
}

fn shadow_layer(top: f32, commands: Vec<ScenePrimitive>) -> ScenePrimitive {
    let mut spec = CompositingLayerSpec::new();
    spec.shadow = Some(ShadowStyle::default());
    ScenePrimitive::CompositingLayer {
        id: UiId::new("shadow"),
        rect: UiRect::new(0.0, top, 100.0, top + 100.0),
        spec,
        content_signature: super::signature::command_signature(&commands),
        commands,
        phase: RenderPhase::Content,
    }
}

fn projected_shadow(top: f32, commands: Vec<ScenePrimitive>) -> Scene {
    let mut scene = Scene::new();
    scene.push(shadow_layer(top, commands));
    scene.project_to_physical(UiScale::new(0.8))
}

fn fill(id: &'static str, local: UiRect, radius: f32) -> ScenePrimitive {
    ScenePrimitive::Rect {
        id: UiId::new(id),
        rect: local,
        style: VisualStyle::filled(Color::WHITE).radius(radius),
        phase: RenderPhase::Content,
    }
}

#[test]
fn shadow_projects_clipped_fills_on_the_window_pixel_grid() {
    let plain = fill("hairline", UiRect::new(10.0, 53.25, 80.0, 54.5), 0.0);
    let rounded = fill("rounded", UiRect::new(10.0, 53.25, 80.0, 54.5), 1.0);
    let clip = ScenePrimitive::Clip {
        id: UiId::new("clip"),
        rect: UiRect::new(0.0, 50.0, 90.0, 80.0),
        commands: vec![plain, rounded],
        child_signature: 0,
        phase: RenderPhase::Content,
    };
    let scene = projected_shadow(7.0, vec![clip]);
    let ScenePrimitive::CompositingLayer {
        rect: layer,
        commands,
        ..
    } = &scene.commands()[0]
    else {
        panic!("shadow layer");
    };
    let ScenePrimitive::Clip { rect, commands, .. } = &commands[0] else {
        panic!("rectangular clip");
    };
    assert_eq!(layer.top, 5.0);
    assert_eq!(rect.top + layer.top, 46.0);
    // The origin 5.6 and local start 42.6 add up to 48.2 physical pixels.
    let plain = commands[0].rect().translate(layer.left, layer.top);
    assert_eq!((plain.top, plain.bottom), (48.0, 49.0));
    let rounded = commands[1].rect().translate(layer.left, layer.top);
    assert!((rounded.top - 48.2).abs() < 0.00001, "{rounded:?}");
    assert!((rounded.bottom - 49.2).abs() < 0.00001, "{rounded:?}");
}

#[test]
fn nested_shadows_compute_their_own_pixel_phase() {
    let child = fill("hairline", UiRect::new(10.0, 53.25, 80.0, 54.5), 0.0);
    let scene = projected_shadow(7.0, vec![shadow_layer(7.0, vec![child])]);
    let ScenePrimitive::CompositingLayer {
        rect: outer,
        commands,
        ..
    } = &scene.commands()[0]
    else {
        panic!("outer shadow");
    };
    let ScenePrimitive::CompositingLayer {
        rect: inner,
        commands,
        ..
    } = &commands[0]
    else {
        panic!("inner shadow");
    };
    assert_eq!(outer.top + inner.top, 11.0);
    let rect = commands[0]
        .rect()
        .translate(outer.left + inner.left, outer.top + inner.top);
    assert_eq!((rect.top, rect.bottom), (54.0, 55.0));
}

#[test]
fn shadow_respects_internal_clip_and_excludes_detached_popups() {
    let mut tree = tree(40.0, Some(ShadowStyle::default()));
    tree.push(
        UiNode::new(
            UiId::new("popup"),
            UiNodeKind::Panel,
            UiRect::new(200.0, 200.0, 250.0, 250.0),
        )
        .parent(UiId::new("shadow"))
        .style(VisualStyle::filled(Color::WHITE))
        .render_phase(RenderPhase::Popup),
    );
    let scene = compile_scene(&tree);
    assert_eq!(scene.commands().len(), 2);
    assert_eq!(scene.commands()[1].id(), &UiId::new("popup"));
    assert!(scene.commands()[0].paint_bounds().right < 200.0);

    let mut clipped = HostTree::new();
    let bounds = UiRect::new(40.0, 40.0, 80.0, 80.0);
    clipped.push(
        UiNode::new(UiId::new("clip"), UiNodeKind::Clip, bounds).shadow(ShadowStyle::default()),
    );
    clipped.push(
        UiNode::new(
            UiId::new("wide"),
            UiNodeKind::Ellipse,
            bounds.inflate(40.0, 40.0),
        )
        .parent(UiId::new("clip"))
        .style(VisualStyle::filled(Color::WHITE)),
    );
    let scene = compile_scene(&clipped);
    let ScenePrimitive::CompositingLayer { commands, .. } = &scene.commands()[0] else {
        panic!("layer");
    };
    assert!(matches!(&commands[0], ScenePrimitive::Clip { commands, .. } if commands.len() == 1));
    assert!(scene.commands()[0].paint_bounds().right < 110.0);
}

#[test]
fn shadow_captures_overflow_and_nested_layers_without_cache_identity_collision() {
    let mut tree = HostTree::new();
    let bounds = UiRect::new(40.0, 40.0, 80.0, 80.0);
    tree.push(
        UiNode::new(UiId::new("composite"), UiNodeKind::CompositingLayer, bounds)
            .compositing_layer(CompositingLayerSpec::new().translation(70.0, 0.0))
            .shadow(ShadowStyle::default()),
    );
    tree.push(
        UiNode::new(UiId::new("shape"), UiNodeKind::Ellipse, bounds)
            .parent(UiId::new("composite"))
            .style(VisualStyle::filled(Color::WHITE)),
    );
    let scene = compile_scene(&tree);
    let ScenePrimitive::CompositingLayer {
        id, commands, rect, ..
    } = &scene.commands()[0]
    else {
        panic!("layer");
    };
    assert_ne!(id, commands[0].id());
    assert!(rect.right > 150.0);
}

#[test]
fn nested_shadow_damage_includes_blur_and_offset() {
    let first = compile_scene(&tree(40.0, Some(ShadowStyle::default())));
    let mut changed = tree(40.0, Some(ShadowStyle::default()));
    changed.push(
        UiNode::new(
            UiId::new("extra"),
            UiNodeKind::Panel,
            UiRect::new(45.0, 45.0, 50.0, 50.0),
        )
        .parent(UiId::new("shadow"))
        .style(VisualStyle::filled(Color::BLACK)),
    );
    let second = compile_scene(&changed);
    let damage = compositing_layer_damage(
        first.commands(),
        second.commands(),
        UiRect::new(0.0, 0.0, 500.0, 500.0),
    );
    let bounds = damage.into_iter().reduce(UiRect::union).unwrap();
    assert!(bounds.left <= first.commands()[0].rect().left);
    assert!(bounds.bottom >= second.commands()[0].rect().bottom);
}
