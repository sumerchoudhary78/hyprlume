//! Screen-frame geometry: drawer silhouettes and corner fillets.
//!
//! A drawer is one filled path: the panel, its two outer convex corners, and
//! two concave "shoulders" where it meets the frame, so it reads as the frame
//! itself bulging out. All shapes are drawn in window-local logical pixels.
//! Arcs use SVG flags; with y pointing down, `sweep = true` is clockwise.

use gpui::{point, px, Bounds, Path, PathBuilder, Pixels, Point};

/// Width of the frame's left, right and bottom edges.
pub const THICKNESS: f32 = 8.0;
/// Radius of the frame's inner (screen-facing) corners.
pub const INNER_RADIUS: f32 = 22.0;
/// Radius of a drawer's shoulders and outer corners.
pub const SHOULDER: f32 = 20.0;

/// Which frame edge a drawer grows out of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerEdge {
    /// Below the top bar, centered: shoulders at its top-left and top-right.
    Top,
    /// In the top-right corner, touching the bar and the right edge: shoulders
    /// left of its top and below its right side.
    TopRight,
    /// In the top-left corner, touching the bar and the left edge: shoulders
    /// right of its top and below its left side (mirror of `TopRight`).
    TopLeft,
    /// Above the bottom edge, centered: shoulders at its bottom corners.
    Bottom,
}

impl DrawerEdge {
    /// Extra window size around the panel taken by the shoulders.
    pub fn shoulder_extent(self, radius: f32) -> (f32, f32) {
        match self {
            DrawerEdge::Top | DrawerEdge::Bottom => (radius * 2.0, 0.0),
            DrawerEdge::TopRight | DrawerEdge::TopLeft => (radius, radius),
        }
    }

    /// The panel's rectangle inside a window of `window` size, for a panel of
    /// `panel_w` x `panel_h` (the animated size).
    pub fn panel_rect(self, window: (f32, f32), panel: (f32, f32)) -> (f32, f32, f32, f32) {
        let (ww, wh) = window;
        let (pw, ph) = panel;
        match self {
            DrawerEdge::Top => ((ww - pw) / 2.0, 0.0, pw, ph),
            DrawerEdge::TopRight => (ww - pw, 0.0, pw, ph),
            DrawerEdge::TopLeft => (0.0, 0.0, pw, ph),
            DrawerEdge::Bottom => ((ww - pw) / 2.0, wh - ph, pw, ph),
        }
    }
}

fn p(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

/// Path builder in window-local coordinates offset by the element origin.
struct Pen {
    b: PathBuilder,
    ox: f32,
    oy: f32,
}

impl Pen {
    fn new(origin: Point<Pixels>, x: f32, y: f32) -> Self {
        let (ox, oy) = (f32::from(origin.x), f32::from(origin.y));
        let mut b = PathBuilder::fill();
        b.move_to(p(ox + x, oy + y));
        Pen { b, ox, oy }
    }
    fn line(&mut self, x: f32, y: f32) {
        self.b.line_to(p(self.ox + x, self.oy + y));
    }
    fn arc(&mut self, r: f32, clockwise: bool, x: f32, y: f32) {
        let to = p(self.ox + x, self.oy + y);
        if r <= 0.01 {
            self.b.line_to(to);
        } else {
            self.b.arc_to(p(r, r), px(0.0), false, clockwise, to);
        }
    }
    fn finish(mut self) -> Option<Path<Pixels>> {
        self.b.close();
        self.b.build().ok()
    }
}

/// Silhouette of a drawer whose panel is `panel_w` x `panel_h` (already
/// animated) inside `bounds`. Shoulders and corners shrink with small panels
/// so the shape grows smoothly out of the frame from nothing.
pub fn drawer_path(
    bounds: Bounds<Pixels>,
    edge: DrawerEdge,
    panel_w: f32,
    panel_h: f32,
    radius: f32,
) -> Option<Path<Pixels>> {
    let o = bounds.origin;
    let ww = f32::from(bounds.size.width);
    let wh = f32::from(bounds.size.height);
    let h = panel_h.max(0.0);
    if h < 0.5 || panel_w < 1.0 {
        return None;
    }
    // Shoulder and corner radii: never more than half the visible height.
    let r = radius.min(h / 2.0).min(panel_w / 2.0);
    let (x0, _, w, _) = edge.panel_rect((ww, wh), (panel_w, h));
    let x1 = x0 + w;

    let pen = match edge {
        DrawerEdge::Top => {
            let mut pen = Pen::new(o, x0 - r, 0.0);
            pen.line(x1 + r, 0.0);
            pen.arc(r, false, x1, r); // right shoulder (concave)
            pen.line(x1, h - r);
            pen.arc(r, true, x1 - r, h); // bottom-right corner
            pen.line(x0 + r, h);
            pen.arc(r, true, x0, h - r); // bottom-left corner
            pen.line(x0, r);
            pen.arc(r, false, x0 - r, 0.0); // left shoulder (concave)
            pen
        }
        DrawerEdge::TopRight => {
            let mut pen = Pen::new(o, x0 - r, 0.0);
            pen.line(x1, 0.0);
            pen.line(x1, h + r);
            pen.arc(r, false, x1 - r, h); // shoulder into the right edge
            pen.line(x0 + r, h);
            pen.arc(r, true, x0, h - r); // bottom-left corner
            pen.line(x0, r);
            pen.arc(r, false, x0 - r, 0.0); // shoulder into the bar
            pen
        }
        DrawerEdge::TopLeft => {
            let mut pen = Pen::new(o, x1 + r, 0.0);
            pen.line(x0, 0.0);
            pen.line(x0, h + r);
            pen.arc(r, true, x0 + r, h); // shoulder into the left edge
            pen.line(x1 - r, h);
            pen.arc(r, false, x1, h - r); // bottom-right corner
            pen.line(x1, r);
            pen.arc(r, true, x1 + r, 0.0); // shoulder into the bar
            pen
        }
        DrawerEdge::Bottom => {
            let y0 = wh - h;
            let mut pen = Pen::new(o, x0 - r, wh);
            pen.arc(r, false, x0, wh - r); // left shoulder (concave)
            pen.line(x0, y0 + r);
            pen.arc(r, true, x0 + r, y0); // top-left corner
            pen.line(x1 - r, y0);
            pen.arc(r, true, x1, y0 + r); // top-right corner
            pen.line(x1, wh - r);
            pen.arc(r, false, x1 + r, wh); // right shoulder (concave)
            pen
        }
    };
    pen.finish()
}

/// The screen frame: the whole window minus a rounded hole inset by `top`
/// (the bar) and `side` on the other three edges.
pub fn ring_path(bounds: Bounds<Pixels>, top: f32, side: f32, radius: f32) -> Option<Path<Pixels>> {
    let o = bounds.origin;
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let (l, t, r, b) = (side, top, w - side, h - side);
    if r - l < radius * 2.0 || b - t < radius * 2.0 {
        return None;
    }
    let mut pen = Pen::new(o, 0.0, 0.0);
    pen.line(w, 0.0);
    pen.line(w, h);
    pen.line(0.0, h);
    pen.line(0.0, 0.0);
    // The hole, wound the other way so either fill rule leaves it empty.
    pen.b.close();
    pen.b.move_to(p(pen.ox + l + radius, pen.oy + t));
    pen.arc(radius, false, l, t + radius);
    pen.line(l, b - radius);
    pen.arc(radius, false, l + radius, b);
    pen.line(r - radius, b);
    pen.arc(radius, false, r, b - radius);
    pen.line(r, t + radius);
    pen.arc(radius, false, r - radius, t);
    pen.finish()
}

/// Critically-damped spring step toward `target`: frame-rate independent and
/// never overshoots, so shapes settle without wobble.
pub fn spring_step(current: f32, target: f32, dt: f32, stiffness: f32) -> f32 {
    let k = 1.0 - (-dt * stiffness).exp();
    let next = current + (target - current) * k;
    if (target - next).abs() < 0.5 {
        target
    } else {
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_rect_leaves_room_for_shoulders() {
        let (w, h) = DrawerEdge::Top.shoulder_extent(20.0);
        assert_eq!((w, h), (40.0, 0.0));
        assert_eq!(
            DrawerEdge::Top.panel_rect((440.0, 300.0), (400.0, 300.0)),
            (20.0, 0.0, 400.0, 300.0)
        );
        assert_eq!(
            DrawerEdge::TopRight.panel_rect((420.0, 320.0), (400.0, 300.0)),
            (20.0, 0.0, 400.0, 300.0)
        );
        assert_eq!(DrawerEdge::TopLeft.shoulder_extent(20.0), (20.0, 20.0));
        assert_eq!(
            DrawerEdge::TopLeft.panel_rect((420.0, 320.0), (400.0, 300.0)),
            (0.0, 0.0, 400.0, 300.0)
        );
        assert_eq!(
            DrawerEdge::Bottom.panel_rect((440.0, 300.0), (400.0, 120.0)),
            (20.0, 180.0, 400.0, 120.0)
        );
    }

    #[test]
    fn drawer_path_builds_for_every_edge() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), gpui::size(px(440.0), px(320.0)));
        for edge in [
            DrawerEdge::Top,
            DrawerEdge::TopRight,
            DrawerEdge::TopLeft,
            DrawerEdge::Bottom,
        ] {
            assert!(
                drawer_path(bounds, edge, 400.0, 300.0, SHOULDER).is_some(),
                "{edge:?}"
            );
        }
    }

    #[test]
    fn spring_converges_without_overshoot() {
        let mut v = 0.0;
        for _ in 0..200 {
            let next = spring_step(v, 300.0, 1.0 / 144.0, 18.0);
            assert!(next >= v && next <= 300.0);
            v = next;
        }
        assert_eq!(v, 300.0);
    }
}
