use super::signature::command_signature;
use super::{primitive::*, *};

#[derive(Clone, Copy)]
struct Projection {
    scale: UiScale,
    offset: Point,
}

impl Projection {
    fn new(scale: UiScale) -> Self {
        Self {
            scale,
            offset: Point::default(),
        }
    }

    fn rect(self, logical: UiRect) -> UiRect {
        self.scale
            .physical_ui_rect(logical)
            .translate(self.offset.x, self.offset.y)
    }

    fn snapped_rect(self, logical: UiRect) -> UiRect {
        self.scale.snapped_ui_rect_with_offset(logical, self.offset)
    }

    fn point(self, logical: Point) -> Point {
        let physical = self.scale.physical_ui_point(logical);
        Point::new(physical.x + self.offset.x, physical.y + self.offset.y)
    }

    fn commands(self, commands: &[ScenePrimitive]) -> Vec<ScenePrimitive> {
        commands
            .iter()
            .map(|command| project_at(command, self))
            .collect()
    }

    fn child_signature(self, commands: &[ScenePrimitive], signature: u64) -> u64 {
        if self.offset.x == 0.0 && self.offset.y == 0.0 {
            signature
        } else {
            command_signature(commands)
        }
    }
}

pub(super) fn project_command(command: &ScenePrimitive, scale: UiScale) -> ScenePrimitive {
    project_at(command, Projection::new(scale))
}

fn project_at(command: &ScenePrimitive, projection: Projection) -> ScenePrimitive {
    match command {
        ScenePrimitive::Rect { .. }
        | ScenePrimitive::Ellipse { .. }
        | ScenePrimitive::Text { .. }
        | ScenePrimitive::Custom { .. }
        | ScenePrimitive::Line { .. } => project_shape(command, projection),
        ScenePrimitive::Path { .. }
        | ScenePrimitive::Image { .. }
        | ScenePrimitive::Icon { .. }
        | ScenePrimitive::Glow { .. } => project_media(command, projection),
        ScenePrimitive::BackdropBlur { .. }
        | ScenePrimitive::BackdropBlurPath { .. }
        | ScenePrimitive::ContentBlur { .. }
        | ScenePrimitive::Overlay { .. } => project_effect(command, projection),
        ScenePrimitive::CompositingLayer { .. }
        | ScenePrimitive::StaticLayer { .. }
        | ScenePrimitive::ScrollRaster { .. } => project_layer(command, projection),
        ScenePrimitive::Clip { .. } | ScenePrimitive::ClipPath { .. } => {
            project_clip(command, projection)
        }
    }
}

fn project_shape(command: &ScenePrimitive, projection: Projection) -> ScenePrimitive {
    let scale = projection.scale;
    match command {
        ScenePrimitive::Rect {
            id,
            rect,
            style,
            phase,
        } => ScenePrimitive::Rect {
            id: id.clone(),
            // A plain fill is put on the pixel grid. A rounded or stroked rect keeps its
            // fractional edges: its outline is drawn around them.
            rect: if style.radius <= 0.0 && style.stroke.is_none() {
                projection.snapped_rect(*rect)
            } else {
                projection.rect(*rect)
            },
            style: project_visual_style(*style, scale),
            phase: *phase,
        },
        ScenePrimitive::Ellipse {
            id,
            rect,
            style,
            phase,
        } => ScenePrimitive::Ellipse {
            id: id.clone(),
            rect: projection.rect(*rect),
            style: project_visual_style(*style, scale),
            phase: *phase,
        },
        ScenePrimitive::Text {
            id,
            rect,
            text,
            style,
            phase,
        } => ScenePrimitive::Text {
            id: id.clone(),
            rect: projection.rect(*rect),
            text: text.clone(),
            style: project_text_style(*style, scale),
            phase: *phase,
        },
        ScenePrimitive::Custom {
            id,
            rect,
            key,
            style,
            phase,
        } => ScenePrimitive::Custom {
            id: id.clone(),
            rect: projection.rect(*rect),
            key: key.clone(),
            style: *style,
            phase: *phase,
        },
        ScenePrimitive::Line {
            id,
            start,
            end,
            stroke,
            phase,
        } => ScenePrimitive::Line {
            id: id.clone(),
            start: projection.point(*start),
            end: projection.point(*end),
            stroke: project_stroke(*stroke, scale),
            phase: *phase,
        },
        _ => unreachable!("dispatched by project_command"),
    }
}

fn project_media(command: &ScenePrimitive, projection: Projection) -> ScenePrimitive {
    let scale = projection.scale;
    match command {
        ScenePrimitive::Path {
            id,
            rect,
            path,
            style,
            phase,
        } => ScenePrimitive::Path {
            id: id.clone(),
            rect: projection.rect(*rect),
            path: project_path(path, projection),
            style: project_path_style(*style, scale),
            phase: *phase,
        },
        ScenePrimitive::Image {
            id,
            rect,
            source,
            request,
            fit,
            blur,
            phase,
        } => ScenePrimitive::Image {
            id: id.clone(),
            rect: projection.rect(*rect),
            source: source.clone(),
            request: request.clone(),
            fit: *fit,
            blur: blur.map(|blur| project_blur_style(blur, scale)),
            phase: *phase,
        },
        ScenePrimitive::Icon {
            id,
            rect,
            key,
            style,
            phase,
        } => ScenePrimitive::Icon {
            id: id.clone(),
            rect: projection.rect(*rect),
            key: key.clone(),
            style: *style,
            phase: *phase,
        },
        ScenePrimitive::Glow {
            id,
            rect,
            color,
            alpha,
            phase,
        } => ScenePrimitive::Glow {
            id: id.clone(),
            rect: projection.rect(*rect),
            color: *color,
            alpha: *alpha,
            phase: *phase,
        },
        _ => unreachable!("dispatched by project_command"),
    }
}

fn project_effect(command: &ScenePrimitive, projection: Projection) -> ScenePrimitive {
    let scale = projection.scale;
    match command {
        ScenePrimitive::BackdropBlur {
            id,
            rect,
            style,
            phase,
        } => ScenePrimitive::BackdropBlur {
            id: id.clone(),
            rect: projection.rect(*rect),
            style: project_blur_style(*style, scale),
            phase: *phase,
        },
        ScenePrimitive::BackdropBlurPath {
            id,
            rect,
            path,
            style,
            phase,
        } => ScenePrimitive::BackdropBlurPath {
            id: id.clone(),
            rect: projection.rect(*rect),
            path: project_path(path, projection),
            style: project_blur_style(*style, scale),
            phase: *phase,
        },
        ScenePrimitive::ContentBlur {
            id,
            rect,
            style,
            commands,
            child_signature,
            phase,
        } => {
            let commands = projection.commands(commands);
            ScenePrimitive::ContentBlur {
                id: id.clone(),
                rect: projection.rect(*rect),
                style: project_blur_style(*style, scale),
                child_signature: projection.child_signature(&commands, *child_signature),
                commands,
                phase: *phase,
            }
        }
        ScenePrimitive::Overlay {
            id,
            rect,
            style,
            phase,
        } => ScenePrimitive::Overlay {
            id: id.clone(),
            rect: projection.rect(*rect),
            style: style.clone(),
            phase: *phase,
        },
        _ => unreachable!("dispatched by project_command"),
    }
}

fn project_compositing_layer(
    command: &ScenePrimitive,
    projection: Projection,
    signature_scale: u64,
) -> ScenePrimitive {
    let ScenePrimitive::CompositingLayer {
        id,
        rect,
        spec,
        commands,
        content_signature,
        phase,
    } = command
    else {
        unreachable!("dispatched by project_layer")
    };
    let scale = projection.scale;
    let mut spec = *spec;
    spec.transform = spec.transform.project_to_physical(scale);
    spec.shadow = spec.shadow.map(|shadow| shadow.project_to_physical(scale));
    let projected_rect = projection.rect(*rect);
    let rect = if spec.shadow.is_some() {
        UiRect::new(
            projected_rect.left.floor(),
            projected_rect.top.floor(),
            projected_rect.right.ceil(),
            projected_rect.bottom.ceil(),
        )
    } else {
        projected_rect
    };
    // The buffer starts at the rounded origin. Apply the remainder before snapping
    // its fills and clips, so they still land on the enclosing pixel grid.
    let children = Projection {
        scale,
        offset: Point::new(
            projected_rect.left - rect.left,
            projected_rect.top - rect.top,
        ),
    };
    let commands = children.commands(commands);
    let content_signature = if spec.shadow.is_some() {
        command_signature(&commands)
    } else {
        content_signature ^ signature_scale
    };
    ScenePrimitive::CompositingLayer {
        id: id.clone(),
        rect,
        spec,
        commands,
        content_signature,
        phase: *phase,
    }
}

fn project_layer(command: &ScenePrimitive, projection: Projection) -> ScenePrimitive {
    let scale = projection.scale;
    let signature_scale = scale.factor().to_bits() as u64;
    match command {
        ScenePrimitive::CompositingLayer { .. } => {
            project_compositing_layer(command, projection, signature_scale)
        }
        ScenePrimitive::StaticLayer {
            id,
            rect,
            spec,
            commands,
            child_signature,
            phase,
        } => {
            let mut spec = spec.clone();
            spec.offset_x = scale.physical_ui_value(spec.offset_x);
            spec.offset_y = scale.physical_ui_value(spec.offset_y);
            let commands = projection.commands(commands);
            ScenePrimitive::StaticLayer {
                id: id.clone(),
                rect: projection.rect(*rect),
                spec,
                child_signature: projection
                    .child_signature(&commands, child_signature ^ signature_scale),
                commands,
                phase: *phase,
            }
        }
        ScenePrimitive::ScrollRaster {
            id,
            viewport,
            spec,
            commands,
            child_signature,
            phase,
        } => {
            let mut spec = spec.clone();
            spec.cache_epoch ^= signature_scale;
            spec.content_height = scale.physical_ui_length(spec.content_height);
            spec.scroll_y = scale.physical_ui_value(spec.scroll_y);
            spec.tile_height_px = scale.physical_ui_length(spec.tile_height_px);
            let commands = projection.commands(commands);
            ScenePrimitive::ScrollRaster {
                id: id.clone(),
                viewport: projection.rect(*viewport),
                spec,
                child_signature: projection
                    .child_signature(&commands, child_signature ^ signature_scale),
                commands,
                phase: *phase,
            }
        }
        _ => unreachable!("dispatched by project_command"),
    }
}

fn project_clip(command: &ScenePrimitive, projection: Projection) -> ScenePrimitive {
    let signature_scale = projection.scale.factor().to_bits() as u64;
    match command {
        ScenePrimitive::Clip {
            id,
            rect,
            commands,
            child_signature,
            phase,
        } => {
            let commands = projection.commands(commands);
            ScenePrimitive::Clip {
                id: id.clone(),
                // The same grid as the fills inside it, so no edge of a clip is partly covered.
                rect: projection.snapped_rect(*rect),
                child_signature: projection
                    .child_signature(&commands, child_signature ^ signature_scale),
                commands,
                phase: *phase,
            }
        }
        ScenePrimitive::ClipPath {
            id,
            rect,
            path,
            commands,
            child_signature,
            phase,
        } => {
            let commands = projection.commands(commands);
            ScenePrimitive::ClipPath {
                id: id.clone(),
                rect: projection.rect(*rect),
                path: project_path(path, projection),
                child_signature: projection
                    .child_signature(&commands, child_signature ^ signature_scale),
                commands,
                phase: *phase,
            }
        }
        _ => unreachable!("dispatched by project_command"),
    }
}

fn project_stroke(mut stroke: super::Stroke, scale: UiScale) -> super::Stroke {
    stroke.width = scale.physical_ui_length(stroke.width);
    stroke
}

fn project_visual_style(mut style: VisualStyle, scale: UiScale) -> VisualStyle {
    style.radius = scale.physical_ui_length(style.radius);
    style.stroke = style.stroke.map(|stroke| project_stroke(stroke, scale));
    style
}

fn project_path_style(mut style: PathStyle, scale: UiScale) -> PathStyle {
    style.stroke = style.stroke.map(|stroke| project_stroke(stroke, scale));
    style
}

fn project_text_style(mut style: TextStyle, scale: UiScale) -> TextStyle {
    style.height = scale.physical_ui_signed_length(style.height);
    style.tracking = scale.physical_ui_value(style.tracking);
    style
}

fn project_blur_style(mut style: BlurStyle, scale: UiScale) -> BlurStyle {
    style.sigma_x = scale.physical_ui_length(style.sigma_x);
    style.sigma_y = scale.physical_ui_length(style.sigma_y);
    style
}

fn project_path(path: &UiPath, projection: Projection) -> UiPath {
    UiPath::new(path.commands().iter().map(|command| match *command {
        UiPathCommand::MoveTo(point) => UiPathCommand::MoveTo(projection.point(point)),
        UiPathCommand::LineTo(point) => UiPathCommand::LineTo(projection.point(point)),
        UiPathCommand::QuadraticTo { control, to } => UiPathCommand::QuadraticTo {
            control: projection.point(control),
            to: projection.point(to),
        },
        UiPathCommand::CubicTo {
            control1,
            control2,
            to,
        } => UiPathCommand::CubicTo {
            control1: projection.point(control1),
            control2: projection.point(control2),
            to: projection.point(to),
        },
        UiPathCommand::Close => UiPathCommand::Close,
    }))
}
