use gpui_kit::*;
use std::sync::Arc;

pub type SeekCallback = Arc<dyn Fn(f32, &mut Window, &mut App) + Send + Sync>;

/// Interactive reading progress scrubber with chapter boundary ticks,
/// hover preview pill, and click/drag seeking.
pub struct ProgressScrubber {
    pub id: ElementId,
    pub progress: f32,
    pub ticks: Vec<f32>,
    pub track_color: Hsla,
    pub fill_color: Hsla,
    pub tick_color: Hsla,
    pub thumb_color: Hsla,
    pub preview_bg: Hsla,
    pub preview_fg: Hsla,
    pub preview_border: Hsla,
    pub format_preview: Arc<dyn Fn(f32) -> String + Send + Sync>,
    pub on_seek: SeekCallback,
}

#[derive(Default)]
struct ScrubberState {
    dragging: bool,
    hover_pct: Option<f32>,
}

impl Element for ProgressScrubber {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = px(16.0).into();
        style.flex_shrink = 0.0;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let state = window.use_state(cx, |_, _| ScrubberState::default());
        let (is_dragging, hover_pct) = {
            let s = state.read(cx);
            (s.dragging, s.hover_pct)
        };
        let hovered = hitbox.is_hovered(window) || is_dragging;
        let track_h = if hovered { px(7.0) } else { px(5.0) };
        let track_y = bounds.top() + (bounds.size.height - track_h) * 0.5;
        let track_bounds = Bounds::new(
            Point::new(bounds.left(), track_y),
            size(bounds.size.width, track_h),
        );
        window.paint_quad(PaintQuad {
            bounds: track_bounds,
            background: self.track_color.into(),
            corner_radii: Corners::all(px(3.5)),
            border_widths: Edges::default(),
            border_color: transparent_black(),
            border_style: BorderStyle::default(),
        });

        let frac = if self.progress.is_finite() {
            (self.progress / 100.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_w = bounds.size.width * frac;
        if fill_w > px(0.5) {
            window.paint_quad(PaintQuad {
                bounds: Bounds::new(Point::new(bounds.left(), track_y), size(fill_w, track_h)),
                background: self.fill_color.into(),
                corner_radii: Corners::all(px(3.5)),
                border_widths: Edges::default(),
                border_color: transparent_black(),
                border_style: BorderStyle::default(),
            });
        }

        for &tick in &self.ticks {
            if tick > 0.01 && tick < 0.99 {
                let tx = bounds.left() + bounds.size.width * tick;
                window.paint_quad(PaintQuad {
                    bounds: Bounds::new(Point::new(tx - px(0.75), track_y), size(px(1.5), track_h)),
                    background: self.tick_color.into(),
                    corner_radii: Corners::default(),
                    border_widths: Edges::default(),
                    border_color: transparent_black(),
                    border_style: BorderStyle::default(),
                });
            }
        }

        let thumb_d = if hovered { px(13.0) } else { px(9.0) };
        let thumb_x =
            (bounds.left() + fill_w - thumb_d * 0.5).clamp(bounds.left(), bounds.right() - thumb_d);
        let thumb_y = bounds.top() + (bounds.size.height - thumb_d) * 0.5;
        window.paint_quad(PaintQuad {
            bounds: Bounds::new(Point::new(thumb_x, thumb_y), size(thumb_d, thumb_d)),
            background: self.thumb_color.into(),
            corner_radii: Corners::all(thumb_d * 0.5),
            border_widths: Edges::default(),
            border_color: transparent_black(),
            border_style: BorderStyle::default(),
        });

        if hovered && let Some(hp) = hover_pct {
            let label = (self.format_preview)(hp);
            let font = window.text_style().font();
            let run = TextRun {
                len: label.len(),
                font,
                color: self.preview_fg,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_line(label.into(), px(11.0), &[run], None);
            let pad_x = px(8.0);
            let pad_y = px(4.0);
            let pill_w = shaped.width + pad_x * 2.0;
            let pill_h = px(22.0);
            let safe_hp = if hp.is_finite() {
                (hp / 100.0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let hx = bounds.left() + bounds.size.width * safe_hp;
            let pill_x = (hx - pill_w * 0.5)
                .clamp(bounds.left(), (bounds.right() - pill_w).max(bounds.left()));
            let pill_y = bounds.top() - pill_h - px(6.0);
            window.paint_quad(PaintQuad {
                bounds: Bounds::new(Point::new(pill_x, pill_y), size(pill_w, pill_h)),
                background: self.preview_bg.into(),
                corner_radii: Corners::all(px(5.0)),
                border_widths: Edges::all(px(1.0)),
                border_color: self.preview_border,
                border_style: BorderStyle::default(),
            });
            let _ = shaped.paint(
                Point::new(pill_x + pad_x, pill_y + pad_y),
                px(14.0),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }

        let pct_at = move |pos: Point<Pixels>| -> f32 {
            let w: f32 = bounds.size.width.into();
            if w <= 1.0 {
                return 0.0;
            }
            let rel: f32 = (pos.x - bounds.left()).into();
            ((rel / w) * 100.0).clamp(0.0, 100.0)
        };

        window.on_mouse_event({
            let state = state.clone();
            let hb = hitbox.clone();
            move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    let inside = hb.is_hovered(window);
                    let dragging = state.read(cx).dragging;
                    if inside || dragging {
                        let p = pct_at(ev.position);
                        state.update(cx, |s, cx| {
                            if s.hover_pct != Some(p) {
                                s.hover_pct = Some(p);
                                cx.notify();
                            }
                        });
                    } else if state.read(cx).hover_pct.is_some() {
                        state.update(cx, |s, cx| {
                            s.hover_pct = None;
                            cx.notify();
                        });
                    }
                }
            }
        });

        window.on_mouse_event({
            let state = state.clone();
            let hb = hitbox.clone();
            move |ev: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && ev.button == MouseButton::Left
                    && hb.is_hovered(window)
                {
                    let p = pct_at(ev.position);
                    state.update(cx, |s, cx| {
                        s.dragging = true;
                        s.hover_pct = Some(p);
                        cx.notify();
                    });
                }
            }
        });

        window.on_mouse_event({
            let state = state;
            let on_seek = self.on_seek.clone();
            move |ev: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                    let was_dragging = state.update(cx, |s, cx| {
                        let d = s.dragging;
                        s.dragging = false;
                        if d {
                            cx.notify();
                        }
                        d
                    });
                    if was_dragging {
                        let p = pct_at(ev.position);
                        on_seek(p, window, cx);
                    }
                }
            }
        });
    }
}
