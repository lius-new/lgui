//! The same raster policy is used by native paragraphs and screen surfaces.
//! LCD coverage is meaningful only on a known, opaque, unscaled target.
use skia_safe::{
    AlphaType, Canvas, ColorType, FontHinting, PixelGeometry, SurfaceProps, SurfacePropsFlags,
    font::Edging, textlayout::TextStyle,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextRasterization {
    #[default]
    Grayscale,
    LcdRgb,
    LcdBgr,
}

impl TextRasterization {
    /// Uses the system's smoothing preference, never assumes an RGB panel when
    /// its order is unknown. Rechecked on rendering rather than frozen at startup.
    pub fn system() -> Self {
        use std::{
            cell::RefCell,
            time::{Duration, Instant},
        };
        thread_local! {
            static SYSTEM: RefCell<Option<(Instant, TextRasterization)>> = const { RefCell::new(None) };
        }
        SYSTEM.with(|cached| {
            let mut cached = cached.borrow_mut();
            if let Some((checked, mode)) = *cached
                && checked.elapsed() < Duration::from_millis(500)
            {
                return mode;
            }
            let mode = system_rasterization();
            *cached = Some((Instant::now(), mode));
            mode
        })
    }

    pub fn configure(self, style: &mut TextStyle) {
        self.configure_with_options(style, Default::default());
    }

    pub fn configure_with_options(
        self,
        style: &mut TextStyle,
        options: lgui_core::text::TextRenderingOptions,
    ) {
        use lgui_core::text::TextHinting;
        let hinting = if self == Self::Grayscale {
            options.grayscale_hinting()
        } else {
            TextHinting::Slight
        };
        style
            .set_font_edging(match self {
                Self::Grayscale => Edging::AntiAlias,
                Self::LcdRgb | Self::LcdBgr => Edging::SubpixelAntiAlias,
            })
            // Subpixel positioning and LCD antialiasing are separate controls.
            .set_subpixel(true)
            .set_font_hinting(match hinting {
                TextHinting::None => FontHinting::None,
                TextHinting::Slight => FontHinting::Slight,
                TextHinting::Normal => FontHinting::Normal,
                TextHinting::Full => FontHinting::Full,
            });
    }

    pub fn surface_props(self) -> SurfaceProps {
        SurfaceProps::new(
            SurfacePropsFlags::empty(),
            match self {
                Self::Grayscale => PixelGeometry::Unknown,
                Self::LcdRgb => PixelGeometry::RGBH,
                Self::LcdBgr => PixelGeometry::BGRH,
            },
        )
    }

    /// Apply explicit coverage overrides for the actual raster mode.
    /// Parameter selection belongs to the application.
    pub fn surface_props_with_options(
        self,
        options: lgui_core::text::TextRenderingOptions,
    ) -> SurfaceProps {
        let defaults = self.surface_props();
        if self != Self::Grayscale {
            SurfaceProps::new_with_text_properties(
                SurfacePropsFlags::empty(),
                defaults.pixel_geometry(),
                options.lcd_contrast().unwrap_or(defaults.text_contrast()),
                options.lcd_gamma().unwrap_or(defaults.text_gamma()),
            )
        } else {
            SurfaceProps::new_with_text_properties(
                SurfacePropsFlags::empty(),
                PixelGeometry::Unknown,
                options
                    .grayscale_contrast()
                    .unwrap_or(defaults.text_contrast()),
                options.grayscale_gamma().unwrap_or(defaults.text_gamma()),
            )
        }
    }

    pub(super) fn for_canvas(canvas: &Canvas, alpha: u8) -> Self {
        let info = canvas.image_info();
        if alpha != 255
            || info.alpha_type() != AlphaType::Opaque
            || info.color_type() != ColorType::N32
            || !canvas.local_to_device_as_3x3().is_translate()
        {
            return Self::Grayscale;
        }
        // Use the out-parameter binding. Skia 0.99's getTopProps() returns a
        // C++ struct by value and faults through its Windows/MSVC Rust binding.
        // Our offscreen layers own separate canvases and were excluded above.
        match canvas.props().map(|props| props.pixel_geometry()) {
            Some(PixelGeometry::RGBH) => Self::LcdRgb,
            Some(PixelGeometry::BGRH) => Self::LcdBgr,
            _ => Self::Grayscale,
        }
    }
}

type SystemSource = fn() -> TextRasterization;

static SYSTEM_SOURCE: std::sync::OnceLock<SystemSource> = std::sync::OnceLock::new();

/// Installs the platform's way of reading the user's text smoothing preference.
///
/// This crate is portable and holds no window-system code, so the platform adapter
/// that knows the answer registers it once at startup. Without a source every
/// target is drawn with grayscale text. A second registration is ignored.
pub fn install_system_rasterization_source(source: SystemSource) {
    let _ = SYSTEM_SOURCE.set(source);
}

fn system_rasterization() -> TextRasterization {
    SYSTEM_SOURCE
        .get()
        .map_or(TextRasterization::Grayscale, |source| source())
}
