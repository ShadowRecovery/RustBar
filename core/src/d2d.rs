//! Direct2D and DirectWrite renderer.

pub use crate::theme::ColorF;

#[derive(Debug, Clone)]
pub struct IconPixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

impl PointF {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[cfg(windows)]
    pub(crate) fn to_d2d(self) -> windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
        windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: self.x, y: self.y }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn inset(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - dx * 2.0).max(0.0),
            h: (self.h - dy * 2.0).max(0.0),
        }
    }

    #[cfg(windows)]
    pub fn from_rect(r: windows::Win32::Foundation::RECT) -> Self {
        Self {
            x: r.left as f32,
            y: r.top as f32,
            w: (r.right - r.left) as f32,
            h: (r.bottom - r.top) as f32,
        }
    }

    #[cfg(windows)]
    pub fn to_rect(self) -> windows::Win32::Foundation::RECT {
        windows::Win32::Foundation::RECT {
            left: self.x.round() as i32,
            top: self.y.round() as i32,
            right: (self.x + self.w).round() as i32,
            bottom: (self.y + self.h).round() as i32,
        }
    }

    #[cfg(windows)]
    pub(crate) fn to_d2d(self) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
        windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontKind {
    Regular,
    Medium,
    SemiBold,
    Bold,
    Mono,
    Glyph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Converts sorted Unicode scalar indices in `text` into coalesced UTF-16 `(start, len)` ranges
/// suitable for `IDWriteTextLayout::SetDrawingEffect`.
pub fn char_indices_to_utf16_ranges(text: &str, match_indices: &[usize]) -> Vec<(u32, u32)> {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    let mut match_pos = 0usize;
    let mut u16_offset = 0u32;

    for (char_idx, ch) in text.chars().enumerate() {
        let u16_len = ch.len_utf16() as u32;
        while match_pos < match_indices.len() && match_indices[match_pos] < char_idx {
            match_pos += 1;
        }
        if match_pos < match_indices.len() && match_indices[match_pos] == char_idx {
            if let Some(last) = ranges.last_mut() {
                if last.0 + last.1 == u16_offset {
                    last.1 += u16_len;
                } else {
                    ranges.push((u16_offset, u16_len));
                }
            } else {
                ranges.push((u16_offset, u16_len));
            }
            match_pos += 1;
        }
        u16_offset += u16_len;
    }
    ranges
}

#[cfg(windows)]
mod imp {
    use super::{char_indices_to_utf16_ranges, Align, ColorF, FontKind, IconPixels, PointF, RectF};
    use crate::theme::SQUIRCLE_N4;
    use crate::win_util::to_wide;
    use std::borrow::Borrow;
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::hash::Hash;
    use std::sync::Arc;
    use crate::anim::AnimatedFloat;
    use windows::Win32::Graphics::Dwm::{
        DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED,
    };
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    use windows::Foundation::Numerics::Matrix3x2;
    use windows::Win32::Graphics::Direct2D::{D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE};
    use windows::core::{IUnknown, Interface, Result, PCWSTR};
    use windows::Win32::Graphics::Direct2D::{
        ID2D1CommandList, ID2D1DeviceContext, ID2D1Effect, ID2D1Image, CLSID_D2D1Composite, CLSID_D2D1CrossFade, D2D1_CROSSFADE_PROP_WEIGHT,
        CLSID_D2D1GaussianBlur, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_COMPOSITE_PROP_MODE,
        D2D1_PROPERTY_TYPE_ENUM,
        D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
        D2D1_INTERPOLATION_MODE_LINEAR,
        D2D1_PROPERTY_TYPE_FLOAT,
    };
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_COMPOSITE_MODE, D2D1_COMPOSITE_MODE_DESTINATION_IN, D2D1_COMPOSITE_MODE_PLUS,
        D2D1_COMPOSITE_MODE_SOURCE_OVER,
    };
    use windows::Win32::Graphics::Gdi::InvalidateRect;
    use windows::Win32::Foundation::{BOOL, HWND, RECT};
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
        D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
        D2D_POINT_2F, D2D_SIZE_F, D2D_SIZE_U,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1PathGeometry,
        ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE,
        D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
        D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP,
        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES,
        D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE,
        D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
        D2D1_RENDER_TARGET_TYPE_HARDWARE, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
        D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    };

    struct BoundedLruCache<K, V> {
        capacity: usize,
        map: HashMap<K, V>,
        order: VecDeque<K>,
    }

    impl<K: Eq + Hash + Clone, V> BoundedLruCache<K, V> {
        fn new(capacity: usize) -> Self {
            let cap = capacity.max(1);
            Self {
                capacity: cap,
                map: HashMap::with_capacity(cap.min(256)),
                order: VecDeque::with_capacity(cap.min(256)),
            }
        }

        fn get<Q: Hash + Eq + ?Sized>(&mut self, key: &Q) -> Option<&V>
        where
            K: Borrow<Q>,
        {
            if !self.map.contains_key(key) {
                return None;
            }
            if let Some(pos) = self.order.iter().position(|k| k.borrow() == key) {
                if let Some(k) = self.order.remove(pos) {
                    self.order.push_back(k);
                }
            }
            self.map.get(key)
        }

        fn insert(&mut self, key: K, val: V) -> Option<(K, V)> {
            if self.map.contains_key(&key) {
                if let Some(pos) = self.order.iter().position(|k| k == &key) {
                    self.order.remove(pos);
                }
                self.order.push_back(key.clone());
                self.map.insert(key, val);
                return None;
            }
            let mut evicted = None;
            if self.map.len() >= self.capacity {
                if let Some(old_k) = self.order.pop_front() {
                    if let Some(old_v) = self.map.remove(&old_k) {
                        evicted = Some((old_k, old_v));
                    }
                }
            }
            self.order.push_back(key.clone());
            self.map.insert(key, val);
            evicted
        }

        fn retain<F: FnMut(&K) -> bool>(&mut self, mut keep: F) {
            self.map.retain(|k, _| keep(k));
            self.order.retain(|k| self.map.contains_key(k));
        }

        fn clear(&mut self) {
            self.map.clear();
            self.order.clear();
        }
    }
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteInlineObject,
        IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM,
        DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_RANGE,
        DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
        DWRITE_WORD_WRAPPING_WRAP,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    struct FormatKey {
        size_tenths: u32,
        font: FontKind,
        align: Align,
        ellipsis: bool,
        vcenter: bool,
        wrap: bool,
    }

    struct FontFamilies {
        text: &'static str,
        display: &'static str,
        glyph: &'static str,
    }

    fn detect_font_families(dwrite_factory: &IDWriteFactory) -> FontFamilies {
        unsafe {
            let mut coll: Option<IDWriteFontCollection> = None;
            let _ = dwrite_factory.GetSystemFontCollection(&mut coll, false);
            let has_family = |name: &str| -> bool {
                let Some(ref c) = coll else {
                    return false;
                };
                let wide = to_wide(name);
                let mut index = 0u32;
                let mut exists = BOOL(0);
                c.FindFamilyName(PCWSTR(wide.as_ptr()), &mut index, &mut exists)
                    .is_ok()
                    && exists.as_bool()
            };
            FontFamilies {
                text: if has_family("Segoe UI Variable Text") {
                    "Segoe UI Variable Text"
                } else {
                    "Segoe UI"
                },
                display: if has_family("Segoe UI Variable Display") {
                    "Segoe UI Variable Display"
                } else {
                    "Segoe UI"
                },
                glyph: if has_family("Segoe Fluent Icons") {
                    "Segoe Fluent Icons"
                } else {
                    "Segoe MDL2 Assets"
                },
            }
        }
    }

    struct SharedFactories {
        formats: HashMap<FormatKey, (IDWriteTextFormat, Option<IDWriteInlineObject>)>,
        round_stroke: ID2D1StrokeStyle,
        fonts: FontFamilies,
        dwrite_factory: IDWriteFactory,
        d2d_factory: ID2D1Factory,
    }

    thread_local! {
        static SHARED_FACTORIES: RefCell<Option<SharedFactories>> = const { RefCell::new(None) };
    }

    /// Releases the UI thread's cached Direct2D / DirectWrite factories before process exit.
    /// Must be called after dropping all `D2dRenderer` instances on the thread and before
    /// `OleUninitialize()` or returning from `main()`.
    pub fn shutdown_shared_factories() {
        let _ = SHARED_FACTORIES.try_with(|cell| {
            if let Ok(mut opt) = cell.try_borrow_mut() {
                *opt = None;
            }
        });
    }

    fn with_shared_factories<R>(f: impl FnOnce(&mut SharedFactories) -> Result<R>) -> Result<R> {
        SHARED_FACTORIES.with(|cell| {
            let mut opt = cell.borrow_mut();
            if opt.is_none() {
                unsafe {
                    let d2d_factory: ID2D1Factory =
                        D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
                    let dwrite_factory: IDWriteFactory =
                        DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
                    let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        dashCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 10.0,
                        dashStyle: D2D1_DASH_STYLE_SOLID,
                        dashOffset: 0.0,
                    };
                    let round_stroke = d2d_factory.CreateStrokeStyle(&stroke_props, None)?;
                    let fonts = detect_font_families(&dwrite_factory);
                    *opt = Some(SharedFactories {
                        d2d_factory,
                        dwrite_factory,
                        round_stroke,
                        fonts,
                        formats: HashMap::new(),
                    });
                }
            }
            f(opt.as_mut().expect("factories initialized"))
        })
    }

    /// Glide keys below this are scroll positions, which belong to the page on show.
    pub const SCROLL_KEYS: u32 = 100;

    fn show(dc: &ID2D1DeviceContext, image: &ID2D1Image, sink: f32) {
        let offset = D2D_POINT_2F { x: 0.0, y: sink };
        unsafe {
            dc.DrawImage(
                image,
                Some(&offset),
                None,
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
        }
    }

    /// `old` fading into `new`. The two shares always add up to one, so what is the same in
    /// both does not change at all.
    fn dissolve_pages(
        dc: &ID2D1DeviceContext,
        old: &ID2D1CommandList,
        new: &ID2D1CommandList,
        progress: f32,
    ) -> Result<ID2D1Image> {
        unsafe {
            let mix = dc.CreateEffect(&CLSID_D2D1CrossFade)?;
            mix.SetInput(0, new, true);
            mix.SetInput(1, old, true);
            mix.SetValue(
                D2D1_CROSSFADE_PROP_WEIGHT.0 as u32,
                D2D1_PROPERTY_TYPE_FLOAT,
                &progress.clamp(0.0, 1.0).to_le_bytes(),
            )?;
            mix.GetOutput()
        }
    }

    /// A rectangle so thin and long that it is a ruled line.
    fn is_divider(w: f32, h: f32) -> bool {
        (h <= 1.5 && w > 24.0) || (w <= 1.5 && h > 40.0)
    }

    /// Big enough to be a surface rather than part of an icon.
    fn is_surface(rect: RectF) -> bool {
        rect.w > 28.0 || rect.h > 28.0
    }

    fn is_pill_radius(rect: RectF, radius: f32) -> bool {
        radius >= rect.w.min(rect.h) * 0.48
    }

    fn build_squircle_geometry(
        factory: &ID2D1Factory,
        rect: RectF,
        radius: f32,
    ) -> Option<ID2D1PathGeometry> {
        let s = (radius * 1.48).min(rect.w * 0.5).min(rect.h * 0.5);
        if s < 1.5 || rect.w <= 0.0 || rect.h <= 0.0 {
            return None;
        }
        let mut pts: Vec<D2D_POINT_2F> = Vec::with_capacity(52);
        let x = rect.x;
        let y = rect.y;
        let w = rect.w;
        let h = rect.h;
        for &(dx, dy) in &SQUIRCLE_N4 {
            pts.push(D2D_POINT_2F {
                x: x + dx * s,
                y: y + dy * s,
            });
        }
        for &(dx, dy) in &SQUIRCLE_N4 {
            pts.push(D2D_POINT_2F {
                x: x + w - dy * s,
                y: y + dx * s,
            });
        }
        for &(dx, dy) in &SQUIRCLE_N4 {
            pts.push(D2D_POINT_2F {
                x: x + w - dx * s,
                y: y + h - dy * s,
            });
        }
        for &(dx, dy) in &SQUIRCLE_N4 {
            pts.push(D2D_POINT_2F {
                x: x + dy * s,
                y: y + h - dx * s,
            });
        }
        unsafe {
            let geom = factory.CreatePathGeometry().ok()?;
            let sink = geom.Open().ok()?;
            sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&pts[1..]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            Some(geom)
        }
    }

    impl ColorF {
        /// This colour when on, fully clear when not. Drawing both states lets it cross-fade.
        pub fn fade(self, on: bool) -> ColorF {
            ColorF::rgba(self.r, self.g, self.b, if on { self.a } else { 0.0 })
        }
    }

    /// Hides a window from view while it still receives and draws frames. Also turns off
    /// Windows' own show animation, which would run on top of ours.
    fn cloak(hwnd: HWND, on: bool) {
        let value = BOOL(i32::from(on));
        let off = BOOL(1);
        unsafe {
            for (attribute, data) in [(DWMWA_TRANSITIONS_FORCEDISABLED, &off), (DWMWA_CLOAK, &value)] {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    attribute,
                    data as *const BOOL as *const _,
                    std::mem::size_of::<BOOL>() as u32,
                );
            }
        }
    }

    pub struct D2dRenderer {
        hwnd: HWND,
        bitmaps: BoundedLruCache<String, ID2D1Bitmap>,
        highlight_brush: Option<ID2D1SolidColorBrush>,
        brush: Option<ID2D1SolidColorBrush>,
        target: Option<ID2D1RenderTarget>,
        hwnd_target: Option<ID2D1HwndRenderTarget>,
        use_squircles: bool,
        motion: Motion,
        /// The frame being recorded: its context, the window behind it, and the recording.
        recording: Option<(ID2D1DeviceContext, ID2D1Image, ID2D1CommandList)>,
        /// The last finished frame, and the page fading out under the new one.
        shown: Option<ID2D1CommandList>,
        leaving: Option<(ID2D1CommandList, AnimatedFloat)>,
        soft_clips: std::cell::RefCell<Vec<SoftClip>>,
        /// The liquid glass under this frame, and which capture it came from.
        glass: Option<(crate::glass::Backdrop, ID2D1Bitmap)>,
        /// The glass being replaced, and how far the new one has faded in.
        glass_before: Option<(ID2D1Bitmap, AnimatedFloat)>,
        /// The window's size this frame. Asking the target is wrong while a frame is being
        /// recorded: it then answers for the recording, not the window.
        extent: (f32, f32),
    }

    struct SoftClip {
        rect: RectF,
        layer: Option<(ID2D1DeviceContext, ID2D1Image, ID2D1CommandList)>,
    }

    /// Springs a window owns: its entrance, and one per scrolling surface.
    #[derive(Default)]
    struct Motion {
        reveal: Option<AnimatedFloat>,
        glides: std::cell::RefCell<Vec<(u32, AnimatedFloat)>>,
        last_frame: Option<std::time::Instant>,
        frame: u64,
        page: Option<u64>,
        /// Set while the window is hidden from view, waiting for its first frame.
        cloaked: bool,
        /// Fade-in springs for pictures, by what they show.
        arrivals: std::cell::RefCell<HashMap<u64, (AnimatedFloat, u64)>>,
        /// Which picture each uploaded bitmap holds.
        pictures: std::cell::RefCell<HashMap<usize, u64>>,
        /// Colour springs, one per thing drawn: hover, selection and state changes cross-fade.
        tints: std::cell::RefCell<HashMap<(Place, u16), Tint>>,
        seen: std::cell::RefCell<HashMap<Place, u16>>,
    }

    /// What kind of shape, and where.
    type Place = (u8, [i32; 4]);

    struct Tint {
        from: [f32; 4],
        to: [f32; 4],
        spring: AnimatedFloat,
        frame: u64,
    }

    impl Tint {
        fn now(&self) -> [f32; 4] {
            let p = self.spring.current.clamp(0.0, 1.0);
            std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * p)
        }
    }

    impl Drop for D2dRenderer {
        fn drop(&mut self) {
            self.release_target();
        }
    }

    impl D2dRenderer {
        pub fn new(hwnd: HWND) -> Result<Self> {
            with_shared_factories(|_| Ok(()))?;
            Ok(Self {
                hwnd,
                hwnd_target: None,
                target: None,
                brush: None,
                highlight_brush: None,
                bitmaps: BoundedLruCache::new(128),
                use_squircles: true,
                motion: Motion::default(),
                recording: None,
                shown: None,
                leaving: None,
                soft_clips: Default::default(),
                glass: None,
                glass_before: None,
                extent: (0.0, 0.0),
            })
        }

        pub fn set_use_squircles(&mut self, enabled: bool) {
            self.use_squircles = enabled;
        }

        pub fn evict_bitmaps(&mut self) {
            self.bitmaps.clear();
        }

        pub fn evict_bitmaps_with_prefix(&mut self, prefix: &str) {
            self.bitmaps.retain(|k| !k.starts_with(prefix));
        }

        /// The top and bottom of a highlight on its way to `to`. The edge in front runs
        /// ahead of the one behind, so it stretches as it moves. With nothing to go to it
        /// stays where it was. Uses `key` and `key + 1`.
        pub fn travel(&self, key: u32, to: Option<(f32, f32)>) -> Option<(f32, f32)> {
            let now = |key: u32| {
                let glides = self.motion.glides.borrow();
                glides
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, s)| (s.current, s.target))
            };
            let Some((top, bottom)) = to else {
                return Some((now(key)?.0, now(key + 1)?.0));
            };
            let down = now(key).is_some_and(|(_, before)| top > before);
            let kept = now(key).is_some_and(|(_, before)| top == before);
            let (lead, trail) = (170.0, 300.0);
            let (first, last) = if down { (trail, lead) } else { (lead, trail) };
            if kept {
                return Some((now(key)?.0, now(key + 1)?.0));
            }
            Some((self.glide_in(key, top, first), self.glide_in(key + 1, bottom, last)))
        }

        /// The drawing area in pixels.
        pub fn size(&self) -> (f32, f32) {
            self.extent
        }

        /// Whether this window is liquid glass right now.
        pub fn has_glass(&self) -> bool {
            self.glass.is_some()
        }

        /// Darkens part of the glass where text has to be read over it.
        pub fn shade(&self, rect: RectF, radius: f32, alpha: f32) {
            if self.glass.is_some() {
                self.paint_rounded_rect(rect, radius, ColorF::rgba(0.0, 0.0, 0.0, alpha));
            }
        }

        /// Plays the entrance on the next frames: content rises into place and sharpens from a blur.
        pub fn reveal(&mut self) {
            if !unsafe { IsWindowVisible(self.hwnd) }.as_bool() {
                crate::glass::forget(self.hwnd);
                cloak(self.hwnd, true);
                self.motion.cloaked = true;
                // Should no frame ever be drawn, the window must not stay invisible.
                let hwnd = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(600));
                    cloak(HWND(hwnd as *mut _), false);
                });
            }
            self.motion.arrivals.borrow_mut().clear();
            let mut spring = AnimatedFloat::new(0.0);
            spring.ease_to(1.0, 320.0);
            self.motion.reveal = Some(spring);
            self.leaving = None;
            self.shown = None;
            self.motion.last_frame = None;
            self.motion.page = None;
            self.motion.tints.borrow_mut().clear();
        }

        /// How far the entrance is: opacity so far, and how far below its place content sits.
        pub fn entrance_state(&self) -> (f32, f32) {
            let p = self.motion.reveal.map_or(1.0, |s| s.current).clamp(0.0, 1.0);
            (p, 28.0 * (1.0 - p))
        }

        /// Call before `begin_draw` with whatever identifies the page on show; when it
        /// changes, the old page dissolves into the new one. Whatever both share stays still.
        pub fn page(&mut self, id: u64) {
            if self.motion.page.replace(id).is_some_and(|before| before != id) {
                if let Some(old) = self.shown.take() {
                    let mut spring = AnimatedFloat::new(0.0);
                    spring.ease_to(1.0, 200.0);
                    self.leaving = Some((old, spring));
                }
                self.motion.last_frame = None;
                // A new page starts at its own scroll position.
                self.motion.glides.borrow_mut().retain(|(key, _)| *key >= SCROLL_KEYS);
            }
        }

        /// The colour to draw right now for a shape that wants `color`: springs from what was
        /// drawn in the same place on the previous frame.
        fn tint(&self, kind: u8, rect: RectF, color: ColorF) -> ColorF {
            let q = |v: f32| (v * 4.0).round() as i32;
            let place = (kind, [q(rect.x), q(rect.y), q(rect.w), q(rect.h)]);
            let nth = {
                let mut seen = self.motion.seen.borrow_mut();
                let count = seen.entry(place).or_insert(0);
                let nth = *count;
                *count = count.wrapping_add(1);
                nth
            };
            // Premultiplied, so fading from "clear" does not pass through grey.
            let goal = [color.r * color.a, color.g * color.a, color.b * color.a, color.a];
            let frame = self.motion.frame;
            let mut tints = self.motion.tints.borrow_mut();
            let tint = tints.entry((place, nth)).or_insert_with(|| Tint {
                from: goal,
                to: goal,
                spring: AnimatedFloat::new(1.0),
                frame,
            });
            if tint.to != goal {
                tint.from = tint.now();
                tint.to = goal;
                tint.spring = AnimatedFloat::new(0.0);
                tint.spring.animate_to(1.0, 180.0);
            }
            tint.frame = frame;
            if tint.from == tint.to || !tint.spring.is_active() {
                return color;
            }
            let [r, g, b, a] = tint.now();
            if a <= 0.0 {
                return ColorF::rgba(color.r, color.g, color.b, 0.0);
            }
            ColorF::rgba(r / a, g / a, b / a, a)
        }

        /// Where to draw a scrolling surface on its way to `target`. Whole pixels, so text and
        /// the shapes around it move as one. `key` is below `SCROLL_KEYS`.
        pub fn scroll(&self, key: u32, target: f32) -> f32 {
            debug_assert!(key < SCROLL_KEYS);
            let mut glides = self.motion.glides.borrow_mut();
            if let Some((_, spring)) = glides.iter_mut().find(|(k, _)| *k == key) {
                if spring.target != target {
                    spring.ease_to(target, 260.0);
                }
                return spring.current.round();
            }
            glides.push((key, AnimatedFloat::new(target)));
            target.round()
        }

        /// A value on its way to `target`, with a little spring.
        pub fn glide(&self, key: u32, target: f32) -> f32 {
            self.glide_in(key, target, 220.0)
        }

        fn glide_in(&self, key: u32, target: f32, ms: f32) -> f32 {
            let mut glides = self.motion.glides.borrow_mut();
            if let Some((_, spring)) = glides.iter_mut().find(|(k, _)| *k == key) {
                if spring.target != target {
                    spring.animate_to(target, ms);
                }
                return spring.current;
            }
            glides.push((key, AnimatedFloat::new(target)));
            target
        }

        fn step_motion(&mut self) {
            let now = std::time::Instant::now();
            // After an idle gap, start with one ordinary frame instead of jumping to the end.
            let dt = match self.motion.last_frame.map(|t| now.duration_since(t).as_secs_f32()) {
                Some(s) if s < 0.1 => (s * 1000.0).min(32.0),
                _ => 8.0,
            };
            self.motion.last_frame = Some(now);
            self.motion.frame += 1;
            let frame = self.motion.frame;
            self.motion.seen.borrow_mut().clear();
            self.motion.arrivals.borrow_mut().retain(|_, (spring, shown)| {
                let keep = *shown + 1 >= frame;
                if keep {
                    spring.step(dt);
                }
                keep
            });
            self.motion.tints.borrow_mut().retain(|_, tint| {
                // Only what was on the previous frame has something to fade from.
                let shown = tint.frame + 1 >= frame;
                if shown {
                    tint.spring.step(dt);
                }
                shown
            });
            for (_, spring) in self.motion.glides.borrow_mut().iter_mut() {
                spring.step(dt);
            }
            if self.leaving.as_mut().is_some_and(|(_, spring)| !spring.step(dt)) {
                self.leaving = None;
            }
            if self.glass_before.as_mut().is_some_and(|(_, spring)| !spring.step(dt)) {
                self.glass_before = None;
            }
            if let Some(spring) = self.motion.reveal.as_mut() {
                if !spring.step(dt) {
                    self.motion.reveal = None;
                }
            }
        }

        fn in_motion(&self) -> bool {
            self.motion.reveal.is_some()
                || self.leaving.is_some()
                || self.glass_before.is_some()
                || self.motion.glides.borrow().iter().any(|(_, s)| s.is_active())
                || self.motion.arrivals.borrow().values().any(|(spring, shown)| {
                    *shown == self.motion.frame && spring.is_active()
                })
                || self.motion.tints.borrow().values().any(|t| {
                    t.frame == self.motion.frame && t.from != t.to && t.spring.is_active()
                })
        }

        /// Records the frame instead of drawing it, so it can be shown as one picture.
        fn begin_recording(&mut self) {
            let Some(target) = &self.target else {
                return;
            };
            unsafe {
                let Ok(dc) = target.cast::<ID2D1DeviceContext>() else {
                    return;
                };
                let (Ok(list), Ok(screen)) = (dc.CreateCommandList(), dc.GetTarget()) else {
                    return;
                };
                dc.SetTarget(&list);
                self.recording = Some((dc, screen, list));
            }
        }

        fn end_recording(&mut self) {
            let Some((dc, screen, list)) = self.recording.take() else {
                return;
            };
            unsafe {
                dc.SetTarget(&screen);
                if list.Close().is_err() {
                    return;
                }
                dc.Clear(Some(&ColorF::rgba(0.0, 0.0, 0.0, 0.0).to_d2d()));
            }
            if let Some(spring) = self.motion.reveal {
                self.show_entrance(&dc, &list, spring.current.clamp(0.0, 1.0));
            } else {
                self.draw_glass();
                let page = self
                    .leaving
                    .as_ref()
                    .and_then(|(old, spring)| dissolve_pages(&dc, old, &list, spring.current).ok());
                match page {
                    Some(image) => show(&dc, &image, 0.0),
                    None => show(&dc, &list, 0.0),
                }
            }
            self.shown = Some(list);
        }

        /// The opening: glass and content fade in together while the content rises and sharpens.
        fn show_entrance(&self, dc: &ID2D1DeviceContext, list: &ID2D1CommandList, p: f32) {
            let Some(target) = &self.target else {
                return;
            };
            let left = 1.0 - p;
            let fade = D2D1_LAYER_PARAMETERS {
                contentBounds: RectF::new(-1.0e6, -1.0e6, 2.0e6, 2.0e6).to_d2d(),
                geometricMask: std::mem::ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: p,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            unsafe {
                target.PushLayer(&fade, None);
                self.draw_glass();
                let blurred = dc.CreateEffect(&CLSID_D2D1GaussianBlur).and_then(|blur| {
                    blur.SetInput(0, list, true);
                    blur.SetValue(
                        D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                        D2D1_PROPERTY_TYPE_FLOAT,
                        &(12.0 * left).to_le_bytes(),
                    )?;
                    blur.GetOutput()
                });
                match blurred {
                    Ok(image) => show(dc, &image, 28.0 * left),
                    Err(_) => show(dc, list, 28.0 * left),
                }
                target.PopLayer();
            }
        }

        /// Like `push_clip`, for scrolling lists: where content continues past an edge it
        /// blurs and fades out there, so nothing ends in a hard line.
        pub fn push_soft_clip(&self, rect: RectF) {
            let layer = self.target.as_ref().and_then(|target| unsafe {
                let dc = target.cast::<ID2D1DeviceContext>().ok()?;
                let list = dc.CreateCommandList().ok()?;
                let screen = dc.GetTarget().ok()?;
                dc.SetTarget(&list);
                Some((dc, screen, list))
            });
            if layer.is_none() {
                self.push_clip(rect);
            }
            self.soft_clips.borrow_mut().push(SoftClip { rect, layer });
        }

        /// `hidden_above` / `hidden_below`: how many pixels of content lie past each edge.
        ///
        /// The edge treatment works like a music player's lyrics fade: blur and transparency grow together
        /// on a smooth curve, content is gone just before it reaches the edge, and the effect
        /// builds up only as far as there is something to hide. Every pixel row gets its own
        /// amount, so there is no line where the effect starts or where the content ends.
        pub fn pop_soft_clip(&self, hidden_above: f32, hidden_below: f32) {
            let Some(SoftClip { rect, layer }) = self.soft_clips.borrow_mut().pop() else {
                return;
            };
            let Some((dc, screen, list)) = layer else {
                self.pop_clip();
                return;
            };
            unsafe {
                dc.SetTarget(&screen);
                if list.Close().is_err() {
                    return;
                }
            }
            let Ok(sharp) = list.cast::<ID2D1Image>() else {
                return;
            };
            let band = (rect.h * 0.2).clamp(24.0, 64.0).min(rect.h * 0.4).round();
            let amount = |hidden: f32| (hidden / (band * 0.35)).clamp(0.0, 1.0);
            let (top, bottom) = (amount(hidden_above), amount(hidden_below));
            // Whole pixels, so the pieces meet exactly.
            let (first, last) = (rect.y.round(), (rect.y + rect.h).round());
            let middle_top = if top > 0.0 { first + band } else { first };
            let middle_bottom = if bottom > 0.0 { last - band } else { last };
            let draw = |image: &ID2D1Image, from: f32, to: f32| unsafe {
                let area = RectF::new(rect.x, from, rect.w, (to - from).max(0.0));
                dc.PushAxisAlignedClip(&area.to_d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
                dc.DrawImage(
                    image,
                    None,
                    None,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    D2D1_COMPOSITE_MODE_SOURCE_OVER,
                );
                dc.PopAxisAlignedClip();
            };
            draw(&sharp, middle_top, middle_bottom);
            for (strength, from, to, edge, inner) in [
                (top, first, middle_top, first, middle_top),
                (bottom, middle_bottom, last, last, middle_bottom),
            ] {
                if strength <= 0.0 {
                    continue;
                }
                let area = RectF::new(rect.x, from, rect.w, to - from);
                match self.dissolve(&dc, &screen, &sharp, area, edge, inner, strength) {
                    Ok(image) => draw(&image, from, to),
                    Err(_) => draw(&sharp, from, to),
                }
            }
        }

        /// `content` inside `area`, blurring and fading progressively from `inner` to `edge`.
        /// A few blur strengths are cross-faded with per-row weights that add up to the fade.
        #[allow(clippy::too_many_arguments)]
        fn dissolve(
            &self,
            dc: &ID2D1DeviceContext,
            screen: &ID2D1Image,
            content: &ID2D1Image,
            area: RectF,
            edge: f32,
            inner: f32,
            strength: f32,
        ) -> Result<ID2D1Image> {
            const SIGMAS: [f32; 4] = [0.0, 1.5, 3.5, 8.0];
            const STOPS: usize = 17;
            // Share of the band, next to the edge, where content is already fully gone.
            const GAP: f32 = 0.1;
            let Some(target) = &self.target else {
                return Err(windows::core::Error::from_win32());
            };
            let mode = |effect: &ID2D1Effect, mode: D2D1_COMPOSITE_MODE| unsafe {
                effect.SetValue(
                    D2D1_COMPOSITE_PROP_MODE.0 as u32,
                    D2D1_PROPERTY_TYPE_ENUM,
                    &(mode.0 as u32).to_le_bytes(),
                )
            };
            unsafe {
                let sum = dc.CreateEffect(&CLSID_D2D1Composite)?;
                mode(&sum, D2D1_COMPOSITE_MODE_PLUS)?;
                sum.SetInputCount(SIGMAS.len() as u32)?;
                for (level, sigma) in SIGMAS.iter().enumerate() {
                    let stops: [D2D1_GRADIENT_STOP; STOPS] = std::array::from_fn(|i| {
                        let position = i as f32 / (STOPS - 1) as f32; // 0 at the edge
                        let t = (1.0 - (position - GAP) / (1.0 - GAP)).clamp(0.0, 1.0);
                        let gone = t * t * (3.0 - 2.0 * t) * strength;
                        let at = gone * (SIGMAS.len() - 1) as f32;
                        let weight = (1.0 - (at - level as f32).abs()).max(0.0);
                        D2D1_GRADIENT_STOP {
                            position,
                            color: ColorF::rgba(0.0, 0.0, 0.0, weight * (1.0 - gone)).to_d2d(),
                        }
                    });
                    let coll = target.CreateGradientStopCollection(
                        &stops,
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    )?;
                    let brush = target.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: D2D_POINT_2F { x: area.x, y: edge },
                            endPoint: D2D_POINT_2F { x: area.x, y: inner },
                        },
                        None,
                        &coll,
                    )?;
                    let mask = dc.CreateCommandList()?;
                    dc.SetTarget(&mask);
                    target.FillRectangle(&area.to_d2d(), &brush);
                    dc.SetTarget(screen);
                    mask.Close()?;

                    let image = if *sigma > 0.0 {
                        let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
                        blur.SetInput(0, content, true);
                        blur.SetValue(
                            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                            D2D1_PROPERTY_TYPE_FLOAT,
                            &sigma.to_le_bytes(),
                        )?;
                        blur.GetOutput()?
                    } else {
                        content.clone()
                    };
                    let keep = dc.CreateEffect(&CLSID_D2D1Composite)?;
                    mode(&keep, D2D1_COMPOSITE_MODE_DESTINATION_IN)?;
                    keep.SetInput(0, &image, true);
                    keep.SetInput(1, &mask, true);
                    sum.SetInput(level as u32, &keep.GetOutput()?, true);
                }
                sum.GetOutput()
            }
        }

        /// Picks up the newest glass for this window, if it is a glass window.
        fn load_glass(&mut self) {
            let Some(glass) = crate::glass::backdrop(self.hwnd) else {
                self.glass = None;
                return;
            };
            if matches!(&self.glass, Some((now, _)) if now.generation == glass.generation) {
                return;
            }
            let Some(target) = &self.target else {
                return;
            };
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U {
                width: glass.w,
                height: glass.h,
            };
            let made = unsafe {
                target.CreateBitmap(size, Some(glass.pixels.as_ptr().cast()), glass.w * 4, &props)
            };
            let before = self.glass.take();
            self.glass = made.ok().map(|bitmap| (glass.clone(), bitmap));
            // Something behind changed: fade to it. A moved window just shows its new place.
            if let Some((_, old)) = before.filter(|(old, _)| old.place() == glass.place()) {
                let mut spring = AnimatedFloat::new(0.0);
                spring.ease_to(1.0, 300.0);
                self.glass_before = Some((old, spring));
            } else {
                self.glass_before = None;
            }
        }

        fn draw_glass(&self) {
            let (Some(target), Some((_, bitmap))) = (&self.target, &self.glass) else {
                return;
            };
            let draw = |bitmap: &ID2D1Bitmap, opacity: f32| unsafe {
                target.DrawBitmap(
                    bitmap,
                    None,
                    opacity,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            };
            match &self.glass_before {
                Some((old, spring)) => {
                    draw(old, 1.0);
                    draw(bitmap, spring.current.clamp(0.0, 1.0));
                }
                None => draw(bitmap, 1.0),
            }
        }

        /// Large surfaces thin out over glass, so it shows through them.
        fn over_glass(&self, rect: RectF, color: ColorF) -> ColorF {
            if self.glass.is_none() {
                return color;
            }
            let (width, height) = self.extent;
            let keep = if rect.w >= width - 4.0 && rect.h >= height - 4.0 {
                0.12
            } else if rect.w * rect.h >= width * height * 0.25 {
                0.3
            } else {
                1.0
            };
            ColorF::rgba(color.r, color.g, color.b, color.a * keep)
        }

        pub fn release_target(&mut self) {
            self.glass = None;
            self.soft_clips.borrow_mut().clear();
            self.recording = None;
            self.shown = None;
            self.leaving = None;
            self.glass_before = None;
            self.motion.glides.borrow_mut().clear();
            self.motion.tints.borrow_mut().clear();
            self.motion.pictures.borrow_mut().clear();
            self.evict_bitmaps();
            self.highlight_brush = None;
            self.brush = None;
            self.target = None;
            self.hwnd_target = None;
        }

        fn ensure_target(&mut self) -> Result<()> {
            if self.target.is_some() {
                return Ok(());
            }
            let hwnd = self.hwnd;
            let (hwnd_target, target, brush, highlight_brush) = with_shared_factories(|shared| unsafe {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let width = (rc.right - rc.left).max(1) as u32;
                let height = (rc.bottom - rc.top).max(1) as u32;

                // The graphics card draws a frame well within one refresh; the CPU does not.
                let props = |kind| D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: kind,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width, height },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                };
                let factory = &shared.d2d_factory;
                let hwnd_target = factory
                    .CreateHwndRenderTarget(&props(D2D1_RENDER_TARGET_TYPE_HARDWARE), &hwnd_props)
                    .or_else(|_| {
                        factory.CreateHwndRenderTarget(
                            &props(D2D1_RENDER_TARGET_TYPE_SOFTWARE),
                            &hwnd_props,
                        )
                    })?;
                let target: ID2D1RenderTarget = hwnd_target.cast()?;
                target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let brush = target.CreateSolidColorBrush(&ColorF::rgba(1.0, 1.0, 1.0, 1.0).to_d2d(), None)?;
                let highlight_brush = target.CreateSolidColorBrush(&ColorF::rgba(1.0, 1.0, 1.0, 1.0).to_d2d(), None)?;
                Ok((hwnd_target, target, brush, highlight_brush))
            })?;

            self.hwnd_target = Some(hwnd_target);
            self.target = Some(target);
            self.brush = Some(brush);
            self.highlight_brush = Some(highlight_brush);
            Ok(())
        }

        /// Wakes the graphics card ahead of the first frame, which would otherwise wait for it.
        pub fn warm_up(&mut self) {
            if self.ensure_target().is_ok() {
                self.release_target();
            }
        }

        pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
            if let Some(target) = &self.hwnd_target {
                let sz = D2D_SIZE_U {
                    width: width.max(1),
                    height: height.max(1),
                };
                unsafe {
                    target.Resize(&sz)?;
                }
            }
            Ok(())
        }

        pub fn begin_draw(&mut self) -> Result<()> {
            self.ensure_target()?;
            if let Some(target) = &self.target {
                let size = unsafe { target.GetSize() };
                self.extent = (size.width, size.height);
                unsafe {
                    target.BeginDraw();
                }
            }
            self.step_motion();
            self.load_glass();
            self.begin_recording();
            if self.recording.is_none() {
                self.draw_glass();
            }
            Ok(())
        }

        pub fn end_draw(&mut self) -> Result<bool> {
            self.end_recording();
            let Some(target) = &self.target else {
                return Ok(false);
            };
            let res = unsafe { target.EndDraw(None, None) };
            match res {
                Ok(()) => {
                    if self.motion.cloaked && unsafe { IsWindowVisible(self.hwnd) }.as_bool() {
                        cloak(self.hwnd, false);
                        self.motion.cloaked = false;
                    }
                    if self.in_motion() {
                        unsafe {
                            // One frame per screen refresh, not as many as the CPU can draw.
                            let _ = DwmFlush();
                            let _ = InvalidateRect(self.hwnd, None, false);
                        }
                    }
                    Ok(false)
                }
                Err(e) if e.code().0 as u32 == 0x8899000C => {
                    self.release_target();
                    self.ensure_target()?;
                    Ok(true)
                }
                Err(e) => Err(e),
            }
        }

        pub fn clear(&self, color: ColorF) {
            if let Some(target) = &self.target {
                unsafe {
                    if self.glass.is_some() {
                        target.Clear(Some(&ColorF::rgba(0.0, 0.0, 0.0, 0.0).to_d2d()));
                        // While a frame is recorded, the glass goes underneath it later.
                        if self.recording.is_none() {
                            self.draw_glass();
                        }
                    } else {
                        target.Clear(Some(&color.to_d2d()));
                    }
                }
            }
        }

        fn set_brush(&self, color: ColorF) -> Option<&ID2D1SolidColorBrush> {
            let brush = self.brush.as_ref()?;
            unsafe {
                brush.SetColor(&color.to_d2d());
            }
            Some(brush)
        }

        pub fn fill_rect(&self, rect: RectF, color: ColorF) {
            let color = self.tint(1, rect, color);
            if color.a <= 0.003 || is_divider(rect.w, rect.h) {
                return;
            }
            if rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            unsafe {
                target.FillRectangle(&rect.to_d2d(), brush);
            }
        }

        pub fn fill_rounded_rect(&self, rect: RectF, radius: f32, color: ColorF) {
            let color = self.over_glass(rect, self.tint(2, rect, color));
            if color.a > 0.003 && !is_divider(rect.w, rect.h) {
                self.paint_rounded_rect(rect, radius, color);
            }
        }

        fn paint_rounded_rect(&self, rect: RectF, radius: f32, color: ColorF) {
            if rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            if self.use_squircles && radius >= 2.0 && !is_pill_radius(rect, radius) {
                let drew = with_shared_factories(|shared| {
                    if let Some(geom) = build_squircle_geometry(&shared.d2d_factory, rect, radius) {
                        unsafe {
                            target.FillGeometry(&geom, brush, None);
                        }
                        return Ok(true);
                    }
                    Ok(false)
                })
                .unwrap_or(false);
                if drew {
                    return;
                }
            }
            let rr = D2D1_ROUNDED_RECT {
                rect: rect.to_d2d(),
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                target.FillRoundedRectangle(&rr, brush);
            }
        }

        pub fn stroke_rounded_rect(&self, rect: RectF, radius: f32, color: ColorF, width: f32) {
            let color = self.tint(3, rect, color);
            if color.a > 0.003 {
                if is_surface(rect) {
                    self.rim_light(rect, radius, color);
                } else {
                    self.paint_rounded_stroke(rect, radius, color, width);
                }
            }
        }

        /// The only edge there is: light on the side facing it and a faint bounce opposite,
        /// fading to nothing between them. No line runs all the way round.
        fn rim_light(&self, rect: RectF, radius: f32, color: ColorF) {
            let Some(target) = &self.target else {
                return;
            };
            // A coloured rim (focus, drop target) stays readable; a neutral one is a whisper.
            let spread = color.r.max(color.g).max(color.b) - color.r.min(color.g).min(color.b);
            let peak = if spread > 0.25 {
                color.a.min(0.6)
            } else {
                (color.a * 1.6).min(0.2)
            };
            let at = |position: f32, alpha: f32| D2D1_GRADIENT_STOP {
                position,
                color: ColorF::rgba(color.r, color.g, color.b, alpha).to_d2d(),
            };
            let stops = [at(0.0, peak), at(0.38, 0.0), at(0.82, 0.0), at(1.0, peak * 0.3)];
            unsafe {
                let Ok(coll) = target.CreateGradientStopCollection(
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                ) else {
                    return;
                };
                // Lit from above and to the left, as the glass is.
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: rect.x, y: rect.y },
                    endPoint: D2D_POINT_2F {
                        x: rect.x + rect.h.min(rect.w) * 0.5,
                        y: rect.y + rect.h,
                    },
                };
                let Ok(brush) = target.CreateLinearGradientBrush(&props, None, &coll) else {
                    return;
                };
                if self.use_squircles && radius >= 2.0 && !is_pill_radius(rect, radius) {
                    let drawn = with_shared_factories(|shared| {
                        let shape = build_squircle_geometry(&shared.d2d_factory, rect, radius);
                        if let Some(shape) = &shape {
                            target.DrawGeometry(shape, &brush, 1.0, None);
                        }
                        Ok(shape.is_some())
                    })
                    .unwrap_or(false);
                    if drawn {
                        return;
                    }
                }
                let round = D2D1_ROUNDED_RECT {
                    rect: rect.to_d2d(),
                    radiusX: radius,
                    radiusY: radius,
                };
                target.DrawRoundedRectangle(&round, &brush, 1.0, None);
            }
        }

        fn paint_rounded_stroke(&self, rect: RectF, radius: f32, color: ColorF, width: f32) {
            if rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            if self.use_squircles && radius >= 2.0 && !is_pill_radius(rect, radius) {
                let drew = with_shared_factories(|shared| {
                    if let Some(geom) = build_squircle_geometry(&shared.d2d_factory, rect, radius) {
                        unsafe {
                            target.DrawGeometry(&geom, brush, width, None);
                        }
                        return Ok(true);
                    }
                    Ok(false)
                })
                .unwrap_or(false);
                if drew {
                    return;
                }
            }
            let rr = D2D1_ROUNDED_RECT {
                rect: rect.to_d2d(),
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                target.DrawRoundedRectangle(&rr, brush, width, None);
            }
        }

        pub fn fill_rounded_gradient_h(&self, rect: RectF, radius: f32, left_col: ColorF, right_col: ColorF) {
            let left_col = self.over_glass(rect, self.tint(4, rect, left_col));
            let right_col = self.over_glass(rect, self.tint(4, rect, right_col));
            if left_col.a <= 0.003 && right_col.a <= 0.003 {
                return;
            }
            if rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            let Some(target) = &self.target else {
                return;
            };
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: left_col.to_d2d(),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: right_col.to_d2d(),
                },
            ];
            unsafe {
                let Ok(coll) =
                    target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                else {
                    return;
                };
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: rect.x, y: rect.y },
                    endPoint: D2D_POINT_2F {
                        x: rect.x + rect.w,
                        y: rect.y,
                    },
                };
                let Ok(brush) = target.CreateLinearGradientBrush(&props, None, &coll) else {
                    return;
                };
                if self.use_squircles && radius >= 2.0 && !is_pill_radius(rect, radius) {
                    let drew = with_shared_factories(|shared| {
                        if let Some(geom) = build_squircle_geometry(&shared.d2d_factory, rect, radius) {
                            target.FillGeometry(&geom, &brush, None);
                            return Ok(true);
                        }
                        Ok(false)
                    })
                    .unwrap_or(false);
                    if drew {
                        return;
                    }
                }
                let rr = D2D1_ROUNDED_RECT {
                    rect: rect.to_d2d(),
                    radiusX: radius,
                    radiusY: radius,
                };
                target.FillRoundedRectangle(&rr, &brush);
            }
        }

        pub fn fill_rounded_gradient_v(&self, rect: RectF, radius: f32, top_col: ColorF, bot_col: ColorF) {
            self.fill_rounded_gradient_stops_v(rect, radius, &[(0.0, top_col), (1.0, bot_col)]);
        }

        pub fn fill_rounded_gradient_stops_v(
            &self,
            rect: RectF,
            radius: f32,
            stops: &[(f32, ColorF)],
        ) {
            let eased: Vec<(f32, ColorF)> =
                stops
                    .iter()
                    .map(|&(at, c)| (at, self.over_glass(rect, self.tint(5, rect, c))))
                    .collect();
            let stops = eased.as_slice();
            if stops.iter().all(|(_, c)| c.a <= 0.003) {
                return;
            }
            if stops.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            if stops.len() == 1 || stops.iter().all(|(_, c)| *c == stops[0].1) {
                self.paint_rounded_rect(rect, radius, stops[0].1);
                return;
            }
            let Some(target) = &self.target else {
                return;
            };
            let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
                .iter()
                .map(|&(pos, col)| D2D1_GRADIENT_STOP {
                    position: pos.clamp(0.0, 1.0),
                    color: col.to_d2d(),
                })
                .collect();
            unsafe {
                let Ok(coll) =
                    target.CreateGradientStopCollection(&d2d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                else {
                    return;
                };
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: rect.x, y: rect.y },
                    endPoint: D2D_POINT_2F {
                        x: rect.x,
                        y: rect.y + rect.h,
                    },
                };
                let Ok(brush) = target.CreateLinearGradientBrush(&props, None, &coll) else {
                    return;
                };
                if self.use_squircles && radius >= 2.0 && !is_pill_radius(rect, radius) {
                    let drew = with_shared_factories(|shared| {
                        if let Some(geom) = build_squircle_geometry(&shared.d2d_factory, rect, radius) {
                            target.FillGeometry(&geom, &brush, None);
                            return Ok(true);
                        }
                        Ok(false)
                    })
                    .unwrap_or(false);
                    if drew {
                        return;
                    }
                }
                let rr = D2D1_ROUNDED_RECT {
                    rect: rect.to_d2d(),
                    radiusX: radius,
                    radiusY: radius,
                };
                target.FillRoundedRectangle(&rr, &brush);
            }
        }

        pub fn stroke_rounded_gradient_v(
            &self,
            rect: RectF,
            radius: f32,
            stroke_width: f32,
            stops: &[(f32, ColorF)],
        ) {
            let eased: Vec<(f32, ColorF)> =
                stops.iter().map(|&(at, c)| (at, self.tint(6, rect, c))).collect();
            let stops = eased.as_slice();
            if stops.iter().all(|(_, c)| c.a <= 0.003) {
                return;
            }
            if is_surface(rect) {
                self.rim_light(rect, radius, stops[0].1);
                return;
            }
            if stops.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            if stops.len() == 1 || stops.iter().all(|(_, c)| *c == stops[0].1) {
                self.paint_rounded_stroke(rect, radius, stops[0].1, stroke_width);
                return;
            }
            let Some(target) = &self.target else {
                return;
            };
            let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
                .iter()
                .map(|&(pos, col)| D2D1_GRADIENT_STOP {
                    position: pos.clamp(0.0, 1.0),
                    color: col.to_d2d(),
                })
                .collect();
            unsafe {
                let Ok(coll) =
                    target.CreateGradientStopCollection(&d2d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                else {
                    return;
                };
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: rect.x, y: rect.y },
                    endPoint: D2D_POINT_2F {
                        x: rect.x,
                        y: rect.y + rect.h,
                    },
                };
                let Ok(brush) = target.CreateLinearGradientBrush(&props, None, &coll) else {
                    return;
                };
                if self.use_squircles && radius >= 2.0 && !is_pill_radius(rect, radius) {
                    let drew = with_shared_factories(|shared| {
                        if let Some(geom) = build_squircle_geometry(&shared.d2d_factory, rect, radius) {
                            target.DrawGeometry(&geom, &brush, stroke_width, None);
                            return Ok(true);
                        }
                        Ok(false)
                    })
                    .unwrap_or(false);
                    if drew {
                        return;
                    }
                }
                let rr = D2D1_ROUNDED_RECT {
                    rect: rect.to_d2d(),
                    radiusX: radius,
                    radiusY: radius,
                };
                target.DrawRoundedRectangle(&rr, &brush, stroke_width, None);
            }
        }

        #[allow(clippy::too_many_arguments)]
        pub fn draw_liquid_glass_panel(
            &self,
            rect: RectF,
            radius: f32,
            tint_top: ColorF,
            tint_bot: ColorF,
            sheen_top: ColorF,
            rim_top: ColorF,
            rim_mid: ColorF,
            rim_bot: ColorF,
        ) {
            if rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            self.fill_rounded_gradient_v(rect, radius, tint_top, tint_bot);
            let inner = rect.inset(1.0, 1.0);
            if inner.w > 2.0 && inner.h > 2.0 {
                let inner_r = (radius - 1.0).max(0.0);
                let sheen_stop = (22.0 / inner.h.max(1.0)).clamp(0.08, 0.36);
                let sheen_zero = ColorF::rgba(sheen_top.r, sheen_top.g, sheen_top.b, 0.0);
                self.fill_rounded_gradient_stops_v(
                    inner,
                    inner_r,
                    &[(0.0, sheen_top), (sheen_stop, sheen_zero), (1.0, sheen_zero)],
                );
            }
            self.stroke_rounded_gradient_v(
                rect.inset(0.5, 0.5),
                (radius - 0.5).max(0.0),
                1.0,
                &[(0.0, rim_top), (0.42, rim_mid), (1.0, rim_bot)],
            );
        }

        #[allow(dead_code)]
        pub fn fill_radial_glow(
            &self,
            cx: f32,
            cy: f32,
            rx: f32,
            ry: f32,
            inner: ColorF,
            outer: ColorF,
        ) {
            if rx <= 0.0 || ry <= 0.0 {
                return;
            }
            let Some(target) = &self.target else {
                return;
            };
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: inner.to_d2d(),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: outer.to_d2d(),
                },
            ];
            unsafe {
                let Ok(coll) =
                    target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                else {
                    return;
                };
                let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: D2D_POINT_2F { x: cx, y: cy },
                    gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                    radiusX: rx,
                    radiusY: ry,
                };
                let Ok(brush) = target.CreateRadialGradientBrush(&props, None, &coll) else {
                    return;
                };
                let el = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: rx,
                    radiusY: ry,
                };
                target.FillEllipse(&el, &brush);
            }
        }

        pub fn fill_ellipse(&self, center: PointF, rx: f32, ry: f32, color: ColorF) {
            let color = self.tint(7, RectF::new(center.x, center.y, rx, ry), color);
            if color.a <= 0.003 {
                return;
            }
            if rx <= 0.0 || ry <= 0.0 {
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            let ellipse = D2D1_ELLIPSE {
                point: center.to_d2d(),
                radiusX: rx,
                radiusY: ry,
            };
            unsafe {
                target.FillEllipse(&ellipse, brush);
            }
        }

        pub fn stroke_ellipse(
            &self,
            center: PointF,
            rx: f32,
            ry: f32,
            color: ColorF,
            stroke_width: f32,
        ) {
            if rx <= 0.0 || ry <= 0.0 {
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            let ellipse = D2D1_ELLIPSE {
                point: center.to_d2d(),
                radiusX: rx,
                radiusY: ry,
            };
            unsafe {
                target.DrawEllipse(&ellipse, brush, stroke_width, None);
            }
        }

        pub fn draw_arc(
            &self,
            center: PointF,
            radius: f32,
            start_deg: f32,
            sweep_deg: f32,
            color: ColorF,
            stroke_width: f32,
        ) {
            if radius <= 0.0 || sweep_deg.abs() < 0.01 {
                return;
            }
            if sweep_deg.abs() >= 359.9 {
                self.stroke_ellipse(center, radius, radius, color, stroke_width);
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            let start_rad = start_deg.to_radians();
            let end_rad = (start_deg + sweep_deg).to_radians();
            let start_pt = D2D_POINT_2F {
                x: center.x + radius * start_rad.cos(),
                y: center.y + radius * start_rad.sin(),
            };
            let end_pt = D2D_POINT_2F {
                x: center.x + radius * end_rad.cos(),
                y: center.y + radius * end_rad.sin(),
            };
            let _ = with_shared_factories(|shared| unsafe {
                let geom = shared.d2d_factory.CreatePathGeometry()?;
                let sink = geom.Open()?;
                sink.BeginFigure(start_pt, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: end_pt,
                    size: D2D_SIZE_F {
                        width: radius,
                        height: radius,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: if sweep_deg >= 0.0 {
                        D2D1_SWEEP_DIRECTION_CLOCKWISE
                    } else {
                        D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                    },
                    arcSize: if sweep_deg.abs() > 180.0 {
                        D2D1_ARC_SIZE_LARGE
                    } else {
                        D2D1_ARC_SIZE_SMALL
                    },
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                sink.Close()?;
                target.DrawGeometry(&geom, brush, stroke_width, &shared.round_stroke);
                Ok(())
            });
        }

        pub fn fill_polygon(&self, points: &[PointF], color: ColorF) {
            if points.len() < 3 {
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            let d2d_pts: Vec<D2D_POINT_2F> = points.iter().map(|p| p.to_d2d()).collect();
            let _ = with_shared_factories(|shared| unsafe {
                let geom = shared.d2d_factory.CreatePathGeometry()?;
                let sink = geom.Open()?;
                sink.BeginFigure(d2d_pts[0], D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&d2d_pts[1..]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                target.FillGeometry(&geom, brush, None);
                Ok(())
            });
        }

        pub fn stroke_polyline(
            &self,
            points: &[PointF],
            color: ColorF,
            stroke_width: f32,
            closed: bool,
        ) {
            if points.len() < 2 {
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            let d2d_pts: Vec<D2D_POINT_2F> = points.iter().map(|p| p.to_d2d()).collect();
            let _ = with_shared_factories(|shared| unsafe {
                let geom = shared.d2d_factory.CreatePathGeometry()?;
                let sink = geom.Open()?;
                sink.BeginFigure(d2d_pts[0], D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLines(&d2d_pts[1..]);
                sink.EndFigure(if closed {
                    D2D1_FIGURE_END_CLOSED
                } else {
                    D2D1_FIGURE_END_OPEN
                });
                sink.Close()?;
                target.DrawGeometry(&geom, brush, stroke_width, &shared.round_stroke);
                Ok(())
            });
        }

        pub fn draw_line(&self, x0: f32, y0: f32, x1: f32, y1: f32, color: ColorF, width: f32) {
            let color = self.tint(8, RectF::new(x0, y0, x1, y1), color);
            // Straight lines long enough to divide things; glyph strokes stay.
            let (across, down) = ((x1 - x0).abs(), (y1 - y0).abs());
            let divides = (down < 0.5 && across > 24.0) || (across < 0.5 && down > 16.0);
            if color.a <= 0.003 || divides {
                return;
            }
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            unsafe {
                target.DrawLine(
                    D2D_POINT_2F { x: x0, y: y0 },
                    D2D_POINT_2F { x: x1, y: y1 },
                    brush,
                    width,
                    None,
                );
            }
        }

        pub fn push_clip(&self, rect: RectF) {
            if let Some(target) = &self.target {
                unsafe {
                    target.PushAxisAlignedClip(&rect.to_d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
            }
        }

        pub fn pop_clip(&self) {
            if let Some(target) = &self.target {
                unsafe {
                    target.PopAxisAlignedClip();
                }
            }
        }

        pub fn draw_text(
            &self,
            text: &str,
            rect: RectF,
            size: f32,
            font: FontKind,
            align: Align,
            color: ColorF,
            ellipsis: bool,
        ) {
            let color = self.tint(9, rect, color);
            if text.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            let Ok(format) = get_or_create_format(size, font, align, ellipsis, true, false) else {
                return;
            };
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            let wide: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                target.DrawText(
                    &wide,
                    &format,
                    &rect.to_d2d(),
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }

        pub fn draw_text_multiline(
            &self,
            text: &str,
            rect: RectF,
            size: f32,
            font: FontKind,
            color: ColorF,
        ) {
            if text.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            let Ok(format) = get_or_create_format(size, font, Align::Left, false, false, true) else {
                return;
            };
            let (Some(target), Some(brush)) = (&self.target, self.set_brush(color)) else {
                return;
            };
            let wide: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                target.DrawText(
                    &wide,
                    &format,
                    &rect.to_d2d(),
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }

        pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: ColorF) {
            self.fill_ellipse(PointF::new(cx, cy), r, r, color);
        }

        pub fn fill_circle_gradient_v(&self, cx: f32, cy: f32, r: f32, top_col: ColorF, bot_col: ColorF) {
            if r <= 0.0 {
                return;
            }
            let Some(target) = &self.target else {
                return;
            };
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: top_col.to_d2d(),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: bot_col.to_d2d(),
                },
            ];
            unsafe {
                let Ok(coll) =
                    target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                else {
                    return;
                };
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: cx, y: cy - r },
                    endPoint: D2D_POINT_2F { x: cx, y: cy + r },
                };
                let Ok(brush) = target.CreateLinearGradientBrush(&props, None, &coll) else {
                    return;
                };
                let el = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r,
                    radiusY: r,
                };
                target.FillEllipse(&el, &brush);
            }
        }

        #[allow(clippy::too_many_arguments)]
        pub fn draw_text_highlighted(
            &self,
            text: &str,
            rect: RectF,
            size: f32,
            font: FontKind,
            align: Align,
            color: ColorF,
            highlight_color: ColorF,
            match_indices: &[usize],
            ellipsis: bool,
        ) {
            if match_indices.is_empty() {
                self.draw_text(text, rect, size, font, align, color, ellipsis);
                return;
            }
            if text.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            let Ok(format) = get_or_create_format(size, font, align, ellipsis, true, false) else {
                return;
            };
            let (Some(target), Some(brush), Some(hl_brush)) =
                (&self.target, self.set_brush(color), self.highlight_brush.as_ref())
            else {
                return;
            };
            unsafe {
                hl_brush.SetColor(&highlight_color.to_d2d());
            }
            let wide: Vec<u16> = text.encode_utf16().collect();
            let ranges = char_indices_to_utf16_ranges(text, match_indices);
            let Ok(hl_effect) = hl_brush.cast::<IUnknown>() else {
                self.draw_text(text, rect, size, font, align, color, ellipsis);
                return;
            };

            let _ = with_shared_factories(|shared| unsafe {
                let layout = shared
                    .dwrite_factory
                    .CreateTextLayout(&wide, &format, rect.w, rect.h)?;
                for (start, len) in ranges {
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: start,
                        length: len,
                    };
                    let _ = layout.SetDrawingEffect(&hl_effect, range);
                    let _ = layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
                }
                target.DrawTextLayout(
                    D2D_POINT_2F {
                        x: rect.x,
                        y: rect.y,
                    },
                    &layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
                Ok(())
            });
        }

        pub fn measure_text_width(&self, text: &str, size: f32, font: FontKind) -> f32 {
            if text.is_empty() {
                return 0.0;
            }
            let Ok(format) = get_or_create_format(size, font, Align::Left, false, false, false) else {
                return 0.0;
            };
            let wide: Vec<u16> = text.encode_utf16().collect();
            with_shared_factories(|shared| unsafe {
                let layout = shared
                    .dwrite_factory
                    .CreateTextLayout(&wide, &format, 4096.0, 256.0)?;
                let mut metrics = std::mem::zeroed();
                layout.GetMetrics(&mut metrics)?;
                Ok(metrics.widthIncludingTrailingWhitespace)
            })
            .unwrap_or(0.0)
        }

        pub fn get_or_upload_icon(&mut self, key: &str, pixels: &Arc<IconPixels>) -> Option<ID2D1Bitmap> {
            let picture = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                key.hash(&mut hasher);
                hasher.finish()
            };
            if let Some(bmp) = self.bitmaps.get(key) {
                let bmp = bmp.clone();
                self.motion.pictures.borrow_mut().insert(bmp.as_raw() as usize, picture);
                return Some(bmp);
            }
            let target = self.target.as_ref()?;
            if pixels.width == 0
                || pixels.height == 0
                || pixels.bgra.len() < (pixels.width as usize * pixels.height as usize * 4)
            {
                return None;
            }
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bmp = unsafe {
                target
                    .CreateBitmap(
                        D2D_SIZE_U {
                            width: pixels.width,
                            height: pixels.height,
                        },
                        Some(pixels.bgra.as_ptr() as *const _),
                        pixels.width * 4,
                        &props,
                    )
                    .ok()?
            };

            self.bitmaps.insert(key.to_string(), bmp.clone());
            self.motion.pictures.borrow_mut().insert(bmp.as_raw() as usize, picture);
            Some(bmp)
        }

        pub fn draw_bitmap(&self, bitmap: &ID2D1Bitmap, rect: RectF, opacity: f32) {
            let Some(target) = &self.target else {
                return;
            };
            let picture = self
                .motion
                .pictures
                .borrow()
                .get(&(bitmap.as_raw() as usize))
                .copied();
            let arrived = picture.map_or(1.0, |picture| {
                let mut arrivals = self.motion.arrivals.borrow_mut();
                let (spring, shown) = arrivals.entry(picture).or_insert_with(|| {
                    let mut spring = AnimatedFloat::new(0.0);
                    spring.animate_to(1.0, 220.0);
                    (spring, 0)
                });
                *shown = self.motion.frame;
                spring.current
            });
            let opacity = opacity * arrived;
            unsafe {
                target.DrawBitmap(
                    bitmap,
                    Some(&rect.to_d2d()),
                    opacity.clamp(0.0, 1.0),
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }

        pub fn draw_bitmap_fit(&self, bitmap: &ID2D1Bitmap, bounds: RectF, opacity: f32) {
            if bounds.w <= 0.0 || bounds.h <= 0.0 {
                return;
            }
            let sz = unsafe { bitmap.GetSize() };
            if sz.width <= 0.0 || sz.height <= 0.0 {
                self.draw_bitmap(bitmap, bounds, opacity);
                return;
            }
            let scale = (bounds.w / sz.width).min(bounds.h / sz.height).min(4.0);
            let draw_w = (sz.width * scale).max(1.0);
            let draw_h = (sz.height * scale).max(1.0);
            let dest = RectF::new(
                bounds.x + (bounds.w - draw_w) * 0.5,
                bounds.y + (bounds.h - draw_h) * 0.5,
                draw_w,
                draw_h,
            );
            self.draw_bitmap(bitmap, dest, opacity);
        }
    }

    fn get_or_create_format(
        size: f32,
        font: FontKind,
        align: Align,
        ellipsis: bool,
        vcenter: bool,
        wrap: bool,
    ) -> Result<IDWriteTextFormat> {
        let key = FormatKey {
            size_tenths: (size.max(6.0) * 10.0).round() as u32,
            font,
            align,
            ellipsis,
            vcenter,
            wrap,
        };

        with_shared_factories(|shared| {
            if let Some((fmt, _)) = shared.formats.get(&key) {
                return Ok(fmt.clone());
            }

            let (family, weight) = match font {
                FontKind::Regular => (shared.fonts.text, DWRITE_FONT_WEIGHT_NORMAL),
                FontKind::Medium => (shared.fonts.text, DWRITE_FONT_WEIGHT_MEDIUM),
                FontKind::SemiBold => (shared.fonts.text, DWRITE_FONT_WEIGHT_SEMI_BOLD),
                FontKind::Bold => (shared.fonts.display, DWRITE_FONT_WEIGHT_BOLD),
                FontKind::Mono => ("Consolas", DWRITE_FONT_WEIGHT_NORMAL),
                FontKind::Glyph => (shared.fonts.glyph, DWRITE_FONT_WEIGHT_NORMAL),
            };
            let family_w = to_wide(family);
            let locale_w = to_wide("en-US");

            unsafe {
                let fmt = shared.dwrite_factory.CreateTextFormat(
                    PCWSTR(family_w.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size.max(6.0),
                    PCWSTR(locale_w.as_ptr()),
                )?;

                let dwrite_align = match align {
                    Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                    Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                    Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                };
                fmt.SetTextAlignment(dwrite_align)?;
                fmt.SetParagraphAlignment(if vcenter {
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER
                } else {
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR
                })?;
                fmt.SetReadingDirection(DWRITE_READING_DIRECTION_LEFT_TO_RIGHT)?;

                let mut trim_sign = None;
                if wrap {
                    fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                } else if ellipsis {
                    fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    if let Ok(sign) = shared.dwrite_factory.CreateEllipsisTrimmingSign(&fmt) {
                        let trimming = DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        };
                        let _ = fmt.SetTrimming(&trimming, &sign);
                        trim_sign = Some(sign);
                    }
                } else {
                    fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                }

                shared.formats.insert(key, (fmt.clone(), trim_sign));
                Ok(fmt)
            }
        })
    }
}

#[cfg(windows)]
pub use imp::{shutdown_shared_factories, D2dRenderer};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_indices_coalesce_utf16_ranges() {
        assert_eq!(char_indices_to_utf16_ranges("Visual Studio", &[0, 7, 8]), vec![(0, 1), (7, 2)]);
        assert_eq!(char_indices_to_utf16_ranges("a🚀b", &[0, 1, 2]), vec![(0, 4)]);
        assert_eq!(char_indices_to_utf16_ranges("hello", &[]), Vec::<(u32, u32)>::new());
    }
}
