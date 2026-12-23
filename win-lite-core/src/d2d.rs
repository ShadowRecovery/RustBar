//! Shared software Direct2D / DirectWrite renderer for the Win-Lite suite.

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
    use windows::core::{IUnknown, Interface, Result, PCWSTR};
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
        D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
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

    #[inline]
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

    pub struct D2dRenderer {
        hwnd: HWND,
        bitmaps: BoundedLruCache<String, ID2D1Bitmap>,
        highlight_brush: Option<ID2D1SolidColorBrush>,
        brush: Option<ID2D1SolidColorBrush>,
        target: Option<ID2D1RenderTarget>,
        hwnd_target: Option<ID2D1HwndRenderTarget>,
        use_squircles: bool,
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

        pub fn release_target(&mut self) {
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

                let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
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
                let hwnd_target = shared
                    .d2d_factory
                    .CreateHwndRenderTarget(&rt_props, &hwnd_props)?;
                let target: ID2D1RenderTarget = hwnd_target.cast()?;
                target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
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
                unsafe {
                    target.BeginDraw();
                }
            }
            Ok(())
        }

        pub fn end_draw(&mut self) -> Result<bool> {
            let Some(target) = &self.target else {
                return Ok(false);
            };
            let res = unsafe { target.EndDraw(None, None) };
            match res {
                Ok(()) => Ok(false),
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
                    target.Clear(Some(&color.to_d2d()));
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
            if stops.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            if stops.len() == 1 || stops.iter().all(|(_, c)| *c == stops[0].1) {
                self.fill_rounded_rect(rect, radius, stops[0].1);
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
            if stops.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
                return;
            }
            if stops.len() == 1 || stops.iter().all(|(_, c)| *c == stops[0].1) {
                self.stroke_rounded_rect(rect, radius, stops[0].1, stroke_width);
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
            if inner.w > 2.0 && inner.h > 2.0 && sheen_top.a > 0.001 {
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
            if let Some(bmp) = self.bitmaps.get(key) {
                return Some(bmp.clone());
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
            Some(bmp)
        }

        pub fn draw_bitmap(&self, bitmap: &ID2D1Bitmap, rect: RectF, opacity: f32) {
            let Some(target) = &self.target else {
                return;
            };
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
