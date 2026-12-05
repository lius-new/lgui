use std::{borrow::Cow, path::PathBuf, sync::Arc};

use crate::memory::ImageCachePolicy;

use super::{
    ActionId, AnimationBinding, BlurStyle, Color, ComponentId, CompositingLayerSpec, CursorIcon,
    CustomPaintStyle, IconStyle, ImageFit, LayoutSpec, OverlayStyle, PathStyle, PhysicalSize,
    RenderPhase, ScrollRasterSpec, Semantics, StaticLayerSpec, TextStyle, UiAction,
    UiActionBinding, UiActionHandler, UiEventContext, UiEventHandler, UiEventKind, UiEventPayload,
    UiId, UiInputEventBinding, UiInputEventHandler, UiPath, UiRect, VisualStyle,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiNodeKind {
    Root,
    Group,
    Text,
    Image,
    Icon,
    Glow,
    BackdropBlur,
    BackdropBlurPath,
    ContentBlur,
    Overlay,
    Line,
    Path,
    Ellipse,
    Panel,
    Button,
    Table,
    TableRow,
    CompositingLayer,
    StaticLayer,
    ScrollRaster,
    Clip,
    ClipPath,
    Custom(Arc<str>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionRole {
    None,
    Button,
    Navigation,
    Row,
    DragHandle,
    WindowDragRegion,
    /// The window's maximize/restore button. Platforms with native affordances
    /// on that button (Windows 11 Snap Layouts) report it to the OS.
    WindowMaximizeButton,
    Custom(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum UiImageSource {
    Static(&'static str),
    File(PathBuf),
    Url(String),
    Bytes {
        key: String,
        version: u64,
        bytes: Arc<Vec<u8>>,
    },
    /// Tightly packed, top-to-bottom, premultiplied BGRA pixels.
    Pixels {
        key: String,
        version: u64,
        size: PhysicalSize,
        bgra: Arc<[u8]>,
    },
}

impl UiImageSource {
    pub fn static_asset(source: &'static str) -> Self {
        Self::Static(source)
    }

    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::File(path.into())
    }

    pub fn url(url: impl Into<String>) -> Self {
        Self::Url(url.into())
    }

    pub fn bytes(key: impl Into<String>, version: u64, bytes: impl Into<Arc<Vec<u8>>>) -> Self {
        Self::Bytes {
            key: key.into(),
            version,
            bytes: bytes.into(),
        }
    }

    /// Presents pixels that the caller has already produced. A given key and
    /// version identify one immutable buffer, as with encoded byte sources.
    pub fn pixels(
        key: impl Into<String>,
        version: u64,
        size: PhysicalSize,
        bgra: impl Into<Arc<[u8]>>,
    ) -> Option<Self> {
        let bgra = bgra.into();
        let width = usize::try_from(size.width).ok()?;
        let height = usize::try_from(size.height).ok()?;
        let length = width.checked_mul(height)?.checked_mul(4)?;
        (length != 0 && bgra.len() == length).then(|| Self::Pixels {
            key: key.into(),
            version,
            size,
            bgra,
        })
    }
}

impl From<&'static str> for UiImageSource {
    fn from(value: &'static str) -> Self {
        Self::Static(value)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ImageDecodePolicy {
    #[default]
    Original,
    FitTarget(PhysicalSize),
}

/// Reconstruction filter used when displaying an image. Independent of fitting
/// and decoding; changing it does not require decoding the source again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ImageSampling {
    #[default]
    Nearest,
    Linear,
    Mitchell,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageRequest {
    source: UiImageSource,
    cache_policy: ImageCachePolicy,
    decode_policy: ImageDecodePolicy,
    sampling: ImageSampling,
    priority: crate::memory::CachePriority,
    namespace: String,
    version: u64,
    sensitive: bool,
}

impl ImageRequest {
    pub fn new(source: impl Into<UiImageSource>) -> Self {
        Self {
            source: source.into(),
            cache_policy: ImageCachePolicy::ApplicationDefault,
            decode_policy: ImageDecodePolicy::Original,
            sampling: ImageSampling::default(),
            priority: crate::memory::CachePriority::Normal,
            namespace: "images".to_owned(),
            version: 1,
            sensitive: false,
        }
    }

    pub fn cache_policy(mut self, policy: ImageCachePolicy) -> Self {
        self.cache_policy = policy;
        self
    }

    pub fn decode_policy(mut self, policy: ImageDecodePolicy) -> Self {
        self.decode_policy = policy;
        self
    }

    pub fn sampling(mut self, sampling: ImageSampling) -> Self {
        self.sampling = sampling;
        self
    }

    pub const fn sampling_value(&self) -> ImageSampling {
        self.sampling
    }

    pub fn priority(mut self, priority: crate::memory::CachePriority) -> Self {
        self.priority = priority;
        self
    }

    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = namespace.into();
        self
    }

    pub fn version(mut self, version: u64) -> Self {
        self.version = version;
        self
    }

    pub fn sensitive(mut self, sensitive: bool) -> Self {
        self.sensitive = sensitive;
        self
    }

    pub fn source(&self) -> &UiImageSource {
        &self.source
    }

    pub const fn cache_policy_value(
        &self,
        application_default: ImageCachePolicy,
    ) -> ImageCachePolicy {
        match self.cache_policy {
            ImageCachePolicy::ApplicationDefault => application_default,
            policy => policy,
        }
    }

    pub const fn decode_policy_value(&self) -> ImageDecodePolicy {
        self.decode_policy
    }

    pub const fn priority_value(&self) -> crate::memory::CachePriority {
        self.priority
    }

    pub fn namespace_value(&self) -> &str {
        &self.namespace
    }

    pub const fn version_value(&self) -> u64 {
        self.version
    }

    pub const fn is_sensitive(&self) -> bool {
        self.sensitive
    }

    pub fn cache_key(&self) -> String {
        let source = match &self.source {
            UiImageSource::Static(key) => format!("asset:{key}"),
            UiImageSource::File(path) => format!("file:{}", path.display()),
            UiImageSource::Url(url) => format!("url:{url}"),
            UiImageSource::Bytes { key, version, .. } => format!("bytes:{key}:{version}"),
            UiImageSource::Pixels {
                key, version, size, ..
            } => format!("pixels:{key}:{version}:{}x{}", size.width, size.height),
        };
        format!("{}:{source}:{}", self.namespace, self.version)
    }
}

impl From<UiImageSource> for ImageRequest {
    fn from(source: UiImageSource) -> Self {
        Self::new(source)
    }
}

impl From<&'static str> for ImageRequest {
    fn from(source: &'static str) -> Self {
        Self::new(source)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventPolicy {
    pub hover: bool,
    pub press: bool,
    pub focus: bool,
}

impl EventPolicy {
    pub const NONE: Self = Self {
        hover: false,
        press: false,
        focus: false,
    };

    pub const INTERACTIVE: Self = Self {
        hover: true,
        press: true,
        focus: true,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RelativeRelation {
    Before,
    After,
    Append,
}

/// A logical public-node reference, resolved again on every tree projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelativePlacement {
    pub target: Arc<str>,
    pub relation: RelativeRelation,
    pub order: i32,
}

#[derive(Clone)]
pub struct UiNode {
    pub id: UiId,
    pub component_owner: Option<ComponentId>,
    pub parent: Option<UiId>,
    pub kind: UiNodeKind,
    pub layout_rect: UiRect,
    pub hit_rect: UiRect,
    pub paint_bounds: UiRect,
    pub ime_cursor_rect: Option<UiRect>,
    pub interaction: InteractionRole,
    pub cursor: CursorIcon,
    pub semantics: Option<Box<Semantics>>,
    pub click_capture_handler: Option<UiEventHandler>,
    pub click_handler: Option<UiEventHandler>,
    pub input_event_handlers: Vec<UiInputEventBinding>,
    pub click_action: Option<Box<UiAction>>,
    pub wheel_action: Option<Box<UiAction>>,
    pub action_target: Option<UiId>,
    pub action_handlers: Vec<UiActionBinding>,
    pub event_policy: EventPolicy,
    pub auto_focus: bool,
    pub focus_scope: bool,
    pub animation_bindings: Vec<AnimationBinding>,
    pub animation_targets: Vec<(super::AnimProperty, bool)>,
    pub animation_outset: (f32, f32),
    pub layout: LayoutSpec,
    pub public_id: Option<Arc<str>>,
    pub placement: Option<RelativePlacement>,
    pub(crate) placement_source: Option<UiId>,
    pub position: crate::core::Position,
    pub visibility: crate::core::Visibility,
    pub overflow: crate::core::Overflow,
    pub z_index: i32,
    pub inert: bool,
    pub(crate) position_origin: Option<UiRect>,
    pub(crate) display_text: Option<Cow<'static, str>>,
    pub(crate) overflow_hidden: bool,
    pub layout_item: crate::core::LayoutItem,
    pub size_constraints: Option<crate::core::SizeConstraints>,
    pub style: VisualStyle,
    pub path: Option<UiPath>,
    pub path_style: PathStyle,
    pub image_request: Option<Box<ImageRequest>>,
    pub image_fit: ImageFit,
    pub image_blur: Option<Box<BlurStyle>>,
    pub icon_key: Option<Arc<str>>,
    pub icon_style: IconStyle,
    pub glow: Option<(Color, u8)>,
    pub backdrop_blur_style: Option<Box<BlurStyle>>,
    pub content_blur_style: Option<Box<BlurStyle>>,
    pub overlay_style: Option<Box<OverlayStyle>>,
    pub custom_style: Option<CustomPaintStyle>,
    pub compositing_layer: Option<CompositingLayerSpec>,
    pub shadow: Option<super::ShadowStyle>,
    pub static_layer: Option<Box<StaticLayerSpec>>,
    pub scroll_raster: Option<Box<ScrollRasterSpec>>,
    pub clip_rect: Option<UiRect>,
    pub content_offset: (f32, f32),
    /// Whether `content_offset` places a subtree that was built in coordinates of its own:
    /// pointer events for handlers inside it are reported relative to that origin.
    pub local_space: bool,
    pub text: Option<Cow<'static, str>>,
    pub text_style: Option<TextStyle>,
    pub render_phase: RenderPhase,
    pub children: Vec<UiId>,
}

impl UiNode {
    pub fn new(id: UiId, kind: UiNodeKind, layout_rect: UiRect) -> Self {
        Self {
            id,
            component_owner: None,
            parent: None,
            kind,
            layout_rect,
            hit_rect: layout_rect,
            paint_bounds: layout_rect,
            ime_cursor_rect: None,
            interaction: InteractionRole::None,
            cursor: CursorIcon::Default,
            semantics: None,
            click_capture_handler: None,
            click_handler: None,
            input_event_handlers: Vec::new(),
            click_action: None,
            wheel_action: None,
            action_target: None,
            action_handlers: Vec::new(),
            event_policy: EventPolicy::NONE,
            auto_focus: false,
            focus_scope: false,
            animation_bindings: Vec::new(),
            animation_targets: Vec::new(),
            animation_outset: (0.0, 0.0),
            layout: LayoutSpec::default(),
            public_id: None,
            placement: None,
            placement_source: None,
            position: crate::core::Position::Flow,
            visibility: crate::core::Visibility::Visible,
            overflow: crate::core::Overflow::Visible,
            z_index: 0,
            inert: false,
            position_origin: None,
            display_text: None,
            overflow_hidden: false,
            layout_item: crate::core::LayoutItem::default(),
            size_constraints: None,
            style: VisualStyle::default(),
            path: None,
            path_style: PathStyle::default(),
            image_request: None,
            image_fit: ImageFit::Contain,
            image_blur: None,
            icon_key: None,
            icon_style: IconStyle::new(Color::WHITE),
            glow: None,
            backdrop_blur_style: None,
            content_blur_style: None,
            overlay_style: None,
            custom_style: None,
            compositing_layer: None,
            shadow: None,
            static_layer: None,
            scroll_raster: None,
            clip_rect: None,
            content_offset: (0.0, 0.0),
            local_space: false,
            text: None,
            text_style: None,
            render_phase: RenderPhase::Content,
            children: Vec::new(),
        }
    }

    pub(crate) fn estimated_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            .saturating_add(self.id.as_str().len())
            .saturating_add(
                self.placement
                    .as_ref()
                    .map_or(0, |placement| placement.target.len()),
            )
            .saturating_add(
                self.placement_source
                    .as_ref()
                    .map_or(0, |source| source.as_str().len()),
            )
            .saturating_add(
                self.parent
                    .as_ref()
                    .map_or(0, |parent| parent.as_str().len()),
            )
            .saturating_add(
                self.children
                    .capacity()
                    .saturating_mul(std::mem::size_of::<UiId>()),
            )
            .saturating_add(self.children.iter().map(|id| id.as_str().len()).sum())
            .saturating_add(self.text.as_deref().map_or(0, str::len))
            .saturating_add(
                self.input_event_handlers
                    .capacity()
                    .saturating_mul(std::mem::size_of::<UiInputEventBinding>()),
            )
            .saturating_add(
                self.action_handlers
                    .capacity()
                    .saturating_mul(std::mem::size_of::<UiActionBinding>()),
            )
            .saturating_add(
                self.animation_bindings
                    .capacity()
                    .saturating_mul(std::mem::size_of::<AnimationBinding>()),
            )
            .saturating_add(
                self.animation_targets
                    .capacity()
                    .saturating_mul(std::mem::size_of::<(super::AnimProperty, bool)>()),
            )
    }

    pub(crate) fn projection_eq(&self, other: &Self) -> bool {
        self.parent == other.parent
            && self.placement == other.placement
            && self.placement_source == other.placement_source
            && self.kind == other.kind
            && self.layout_rect == other.layout_rect
            && self.hit_rect == other.hit_rect
            && self.paint_bounds == other.paint_bounds
            && self.ime_cursor_rect == other.ime_cursor_rect
            && self.interaction == other.interaction
            && self.cursor == other.cursor
            && self.semantics == other.semantics
            && self.event_policy == other.event_policy
            && self.auto_focus == other.auto_focus
            && self.focus_scope == other.focus_scope
            && self.animation_bindings == other.animation_bindings
            && self.animation_targets == other.animation_targets
            && self.animation_outset == other.animation_outset
            && self.layout == other.layout
            && self.public_id == other.public_id
            && self.position == other.position
            && self.visibility == other.visibility
            && self.overflow == other.overflow
            && self.z_index == other.z_index
            && self.inert == other.inert
            && self.layout_item == other.layout_item
            && self.size_constraints == other.size_constraints
            && self.style == other.style
            && self.path == other.path
            && self.path_style == other.path_style
            && self.image_request == other.image_request
            && self.image_fit == other.image_fit
            && self.image_blur == other.image_blur
            && self.icon_key == other.icon_key
            && self.icon_style == other.icon_style
            && self.glow == other.glow
            && self.backdrop_blur_style == other.backdrop_blur_style
            && self.content_blur_style == other.content_blur_style
            && self.overlay_style == other.overlay_style
            && self.custom_style == other.custom_style
            && self.compositing_layer == other.compositing_layer
            && self.shadow == other.shadow
            && self.static_layer == other.static_layer
            && self.scroll_raster == other.scroll_raster
            && self.clip_rect == other.clip_rect
            && self.content_offset == other.content_offset
            && self.local_space == other.local_space
            && self.text == other.text
            && self.text_style == other.text_style
            && self.render_phase == other.render_phase
    }

    pub fn parent(mut self, parent: UiId) -> Self {
        self.parent = Some(parent);
        self
    }

    pub fn hit_rect(mut self, rect: UiRect) -> Self {
        self.hit_rect = rect;
        self
    }

    pub fn paint_bounds(mut self, rect: UiRect) -> Self {
        self.paint_bounds = rect;
        self
    }

    pub fn ime_cursor_rect(mut self, rect: UiRect) -> Self {
        self.ime_cursor_rect = Some(rect);
        self
    }

    pub fn interaction(mut self, interaction: InteractionRole) -> Self {
        self.interaction = interaction;
        if interaction != InteractionRole::None {
            self.event_policy = EventPolicy::INTERACTIVE;
        }
        self
    }

    pub fn cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = cursor;
        self
    }

    #[cfg(test)]
    pub(crate) fn component_owner(mut self, owner: ComponentId) -> Self {
        self.component_owner = Some(owner);
        self
    }

    pub fn semantics(mut self, semantics: Semantics) -> Self {
        self.semantics = Some(Box::new(semantics));
        self
    }

    pub fn on_click<F>(self, handler: F) -> Self
    where
        F: Fn(&mut UiEventContext) + Send + Sync + 'static,
    {
        self.on_click_handler(std::sync::Arc::new(handler))
    }

    pub fn on_click_handler(mut self, handler: UiEventHandler) -> Self {
        self.click_handler = Some(handler);
        self
    }

    pub fn on_click_capture_handler(mut self, handler: UiEventHandler) -> Self {
        self.click_capture_handler = Some(handler);
        self
    }

    pub fn on_click_capture<F>(self, handler: F) -> Self
    where
        F: Fn(&mut UiEventContext) + Send + Sync + 'static,
    {
        self.on_click_capture_handler(Arc::new(handler))
    }

    pub fn on_event_handler(
        mut self,
        kind: UiEventKind,
        capture: bool,
        handler: UiInputEventHandler,
    ) -> Self {
        self.input_event_handlers.push(UiInputEventBinding {
            kind,
            capture,
            handler,
        });
        match kind {
            UiEventKind::PointerMove => self.event_policy.hover = true,
            UiEventKind::Click
            | UiEventKind::PointerDown
            | UiEventKind::PointerDrag
            | UiEventKind::PointerUp => {
                self.event_policy.press = true;
            }
            UiEventKind::KeyDown
            | UiEventKind::KeyUp
            | UiEventKind::Input
            | UiEventKind::CompositionStart
            | UiEventKind::CompositionUpdate
            | UiEventKind::CompositionEnd
            | UiEventKind::Focus
            | UiEventKind::Blur
            | UiEventKind::Change => self.event_policy.focus = true,
            UiEventKind::Wheel
            | UiEventKind::OutsidePointer
            | UiEventKind::CloseRequested
            | UiEventKind::Visibility
            | UiEventKind::Selection => {}
        }
        self
    }

    pub fn on_event<F>(self, kind: UiEventKind, handler: F) -> Self
    where
        F: Fn(&mut UiEventContext, &UiEventPayload) + Send + Sync + 'static,
    {
        self.on_event_handler(kind, false, Arc::new(handler))
    }

    pub fn on_event_capture<F>(self, kind: UiEventKind, handler: F) -> Self
    where
        F: Fn(&mut UiEventContext, &UiEventPayload) + Send + Sync + 'static,
    {
        self.on_event_handler(kind, true, Arc::new(handler))
    }

    pub fn wheel_action(mut self, action: UiAction) -> Self {
        self.wheel_action = Some(Box::new(action));
        self
    }

    pub fn click_action(mut self, action: UiAction) -> Self {
        self.click_action = Some(Box::new(action));
        self
    }

    pub fn action_target(mut self, target: UiId) -> Self {
        self.action_target = Some(target);
        self
    }

    pub fn on_action<F>(self, id: impl Into<ActionId>, handler: F) -> Self
    where
        F: Fn(&mut UiEventContext, &UiAction) + Send + Sync + 'static,
    {
        self.on_action_handler(id, Arc::new(handler))
    }

    pub fn on_action_handler(mut self, id: impl Into<ActionId>, handler: UiActionHandler) -> Self {
        self.action_handlers.push(UiActionBinding {
            id: id.into(),
            handler,
        });
        self
    }

    pub fn event_policy(mut self, policy: EventPolicy) -> Self {
        self.event_policy = policy;
        self
    }

    pub fn auto_focus(mut self, enabled: bool) -> Self {
        self.auto_focus = enabled;
        self
    }

    pub fn focus_scope(mut self, enabled: bool) -> Self {
        self.focus_scope = enabled;
        self
    }

    pub fn animation(mut self, binding: AnimationBinding) -> Self {
        self.animation_bindings.push(binding);
        self
    }

    pub fn animation_target(mut self, property: super::AnimProperty, active: bool) -> Self {
        self.animation_targets.push((property, active));
        self
    }

    pub fn animation_outset(mut self, x: f32, y: f32) -> Self {
        self.animation_outset = (x, y);
        self
    }

    pub fn layout(mut self, layout: LayoutSpec) -> Self {
        self.layout = layout;
        self
    }
    pub fn public_id(mut self, id: impl Into<Arc<str>>) -> Self {
        self.public_id = Some(id.into());
        self
    }
    pub(crate) fn install_public_events(&mut self) {
        if self.public_id.is_some() {
            for kind in [
                UiEventKind::Change,
                UiEventKind::Selection,
                UiEventKind::Visibility,
            ] {
                if !self.input_event_handlers.iter().any(|b| b.kind == kind) {
                    self.input_event_handlers.push(UiInputEventBinding {
                        kind,
                        capture: false,
                        handler: Arc::new(|_, _| {}),
                    });
                }
            }
        }
    }
    pub fn position(mut self, v: crate::core::Position) -> Self {
        self.position = v;
        self
    }
    pub fn visibility(mut self, v: crate::core::Visibility) -> Self {
        self.visibility = v;
        self
    }
    pub fn overflow(mut self, v: crate::core::Overflow) -> Self {
        self.overflow = v;
        self
    }
    pub fn z_index(mut self, v: i32) -> Self {
        self.z_index = v;
        self
    }
    pub fn inert(mut self, v: bool) -> Self {
        self.inert = v;
        self
    }

    pub fn size_constraints(mut self, constraints: crate::core::SizeConstraints) -> Self {
        self.size_constraints = Some(constraints);
        self
    }

    pub fn flex_item(mut self, item: crate::core::FlexItem) -> Self {
        self.layout_item.flex = item;
        self
    }
    pub fn dock(mut self, side: crate::core::DockSide) -> Self {
        self.layout_item.dock = side;
        self
    }
    pub fn grid_cell(mut self, cell: crate::core::GridCell) -> Self {
        self.layout_item.grid = cell;
        self
    }

    pub fn style(mut self, style: VisualStyle) -> Self {
        self.style = style;
        self
    }

    pub fn path(mut self, path: UiPath, style: PathStyle) -> Self {
        self.path = Some(path);
        self.path_style = style;
        self
    }

    pub fn text(mut self, value: impl Into<Cow<'static, str>>, style: TextStyle) -> Self {
        self.text = Some(value.into());
        self.text_style = Some(style);
        self
    }

    pub fn image(mut self, source: impl Into<UiImageSource>, fit: ImageFit) -> Self {
        self.image_request = Some(Box::new(ImageRequest::new(source)));
        self.image_fit = fit;
        self
    }

    pub fn image_request(mut self, request: impl Into<ImageRequest>, fit: ImageFit) -> Self {
        self.image_request = Some(Box::new(request.into()));
        self.image_fit = fit;
        self
    }

    pub fn image_blur(mut self, blur: BlurStyle) -> Self {
        self.image_blur = Some(Box::new(blur));
        self
    }

    pub fn icon(mut self, key: impl Into<Arc<str>>) -> Self {
        self.icon_key = Some(key.into());
        self
    }

    pub fn icon_style(mut self, style: IconStyle) -> Self {
        self.icon_style = style;
        self
    }

    pub fn glow(mut self, color: Color, alpha: u8) -> Self {
        self.glow = Some((color, alpha));
        self
    }

    pub fn overlay(mut self, style: OverlayStyle) -> Self {
        self.overlay_style = Some(Box::new(style));
        self
    }

    pub fn backdrop_blur(mut self, style: BlurStyle) -> Self {
        self.backdrop_blur_style = Some(Box::new(style));
        self
    }

    pub fn content_blur(mut self, style: BlurStyle) -> Self {
        self.content_blur_style = Some(Box::new(style));
        self
    }

    pub fn custom_style(mut self, style: CustomPaintStyle) -> Self {
        self.custom_style = Some(style);
        self
    }

    pub fn static_layer(mut self, spec: StaticLayerSpec) -> Self {
        self.static_layer = Some(Box::new(spec));
        self
    }

    pub fn compositing_layer(mut self, spec: CompositingLayerSpec) -> Self {
        self.compositing_layer = Some(spec);
        self
    }

    pub fn shadow(mut self, style: super::ShadowStyle) -> Self {
        self.shadow = (style.alpha > 0).then_some(style);
        self
    }

    pub fn scroll_raster(mut self, spec: ScrollRasterSpec) -> Self {
        self.clip_rect = Some(self.layout_rect);
        self.content_offset = (0.0, -spec.scroll_y);
        self.scroll_raster = Some(Box::new(spec));
        self
    }

    pub fn clip(mut self, rect: UiRect, offset_x: f32, offset_y: f32) -> Self {
        self.clip_rect = Some(rect);
        self.content_offset = (offset_x, offset_y);
        self
    }

    /// Places the children, built around the origin, at `(x, y)` without changing them.
    pub fn local_space(mut self, x: f32, y: f32) -> Self {
        self.content_offset = (x, y);
        self.local_space = true;
        self
    }

    pub fn render_phase(mut self, phase: RenderPhase) -> Self {
        self.render_phase = phase;
        self
    }

    pub fn translate(mut self, x: f32, y: f32) -> Self {
        self.position_origin = self.position_origin.map(|r| r.translate(x, y));
        self.layout_rect = self.layout_rect.translate(x, y);
        self.hit_rect = self.hit_rect.translate(x, y);
        self.paint_bounds = self.paint_bounds.translate(x, y);
        self.ime_cursor_rect = self.ime_cursor_rect.map(|rect| rect.translate(x, y));
        self.clip_rect = self.clip_rect.map(|rect| rect.translate(x, y));
        self.path = self.path.map(|path| translate_path(&path, x, y));
        self
    }
}

fn translate_path(path: &UiPath, x: f32, y: f32) -> UiPath {
    let translate = |point: super::Point| super::Point::new(point.x + x, point.y + y);
    UiPath::new(path.commands().iter().map(|command| match *command {
        super::UiPathCommand::MoveTo(point) => super::UiPathCommand::MoveTo(translate(point)),
        super::UiPathCommand::LineTo(point) => super::UiPathCommand::LineTo(translate(point)),
        super::UiPathCommand::QuadraticTo { control, to } => super::UiPathCommand::QuadraticTo {
            control: translate(control),
            to: translate(to),
        },
        super::UiPathCommand::CubicTo {
            control1,
            control2,
            to,
        } => super::UiPathCommand::CubicTo {
            control1: translate(control1),
            control2: translate(control2),
            to: translate(to),
        },
        super::UiPathCommand::Close => super::UiPathCommand::Close,
    }))
}
