use std::{any::type_name, borrow::Cow, cell::Cell, future::Future, panic::Location, sync::Arc};

use super::{
    AnimProperty, AnimationBinding, BlurStyle, Color, ComponentId, CompositingLayerAnimation,
    CompositingLayerSpec, CursorIcon, EventPolicy, InteractionRole, KeyboardEvent, OverlayStyle,
    PathStyle, PointerData, RenderCx, RenderPhase, Semantics, TextStyle, UiAsyncContext, UiElement,
    UiEventContext, UiEventHandler, UiEventKind, UiEventPayload, UiId, UiInputEventBinding,
    UiInputEventHandler, UiPath, UiRect, UiRenderContext, UiScope, VisualStyle, WheelDelta,
    async_handler,
};

mod content;
mod element;
mod events;
mod primitives;

pub use element::{
    DeclarativeView, Element, ElementKey, ElementRenderCx, Fragment, IntoElementContent,
};
pub use events::IntoClickHandler;
pub use primitives::{
    animated_compositing_layer, backdrop_blur, backdrop_blur_path, clip, clip_path, component,
    compositing_layer, content_blur, content_text, context_provider, ellipse, fragment, glow,
    group, line, local_space_component, overlay, path, precompiled, text,
};

#[cfg(test)]
#[path = "declarative/declarative_test.rs"]
mod tests;
