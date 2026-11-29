//! Polygon helpers for axis-aligned Build geometry.
//!
//! Build's 2D view is screen space: +X right, +Y down. An outer sector loop
//! is clockwise in that space. Mapster32 decides this with `clockdir`
//! (`source/build/src/build.cpp`), which this module follows. The shoelace
//! helper is a cross-check for convex loops, not the engine's own test.

use crate::units::BuildXy;

/// Which way a wall loop turns, in Build screen coordinates.
///
/// The numeric values match Mapster32's `CLOCKDIR_CW` / `CLOCKDIR_CCW`
/// (`source/build/include/editor.h`). Those comments call clockwise the outer
/// loop and counter-clockwise the inner loop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClockDir {
    /// Outer loop.
    Cw = 0,
    /// Inner loop (a hole punched in an outer sector).
    Ccw = 1,
}

/// Mapster32 `clockdir`, on a loop given as points in `point2` order.
///
/// `wallstart` in the engine is the first wall of the loop. Here `points[0]`
/// is that wall's position, and `points[i + 1]` is `POINT2` of that wall.
/// Returns `None` when the loop is too short to have a direction.
///
/// The cross product is widened to `i64`. The engine multiplies in `int32_t`,
/// which can wrap for coordinates near the editor's extent. The room this
/// milestone builds sits at ±4096, where both forms agree. See `docs/decisions.md`.
pub fn clockdir(points: &[(BuildXy, BuildXy)]) -> Option<ClockDir> {
    let n = points.len();
    if n < 3 {
        return None;
    }

    // The engine tracks the minimum `POINT2(i).x`, keeping the first wall on a tie.
    let mut min_x = i32::MAX;
    let mut themin = 0usize;
    for i in 0..n {
        let next_x = points[(i + 1) % n].0.get();
        if next_x < min_x {
            min_x = next_x;
            themin = i;
        }
    }

    let (x0, y0) = xy(points[themin]);
    let (x1, y1) = xy(points[(themin + 1) % n]);
    let (x2, y2) = xy(points[(themin + 2) % n]);

    // Straight vertical runs at the leftmost point are decided before the cross product.
    if y2 <= y1 && y1 <= y0 {
        return Some(ClockDir::Cw);
    }
    if y0 <= y1 && y1 <= y2 {
        return Some(ClockDir::Ccw);
    }

    let temp = (x0 - x1) * (y2 - y1) - (x2 - x1) * (y0 - y1);
    if temp < 0 {
        Some(ClockDir::Cw)
    } else {
        Some(ClockDir::Ccw)
    }
}

/// Twice the signed area of `points`.
///
/// Positive means clockwise when +Y points down (Build's screen). This is the
/// shoelace sum, not Mapster32's `clockdir`. Tests check that the two agree on
/// convex rectangles, which is all v1 geometry is allowed to be.
pub fn signed_area(points: &[(BuildXy, BuildXy)]) -> i64 {
    let n = points.len();
    if n < 3 {
        return 0;
    }
    let mut sum = 0i64;
    for i in 0..n {
        let (x0, y0) = xy(points[i]);
        let (x1, y1) = xy(points[(i + 1) % n]);
        sum += x0 * y1 - x1 * y0;
    }
    sum
}

/// Whether `(x, y)` lies on an edge of `points`, including the endpoints.
///
/// `point_in_polygon` counts that point as inside, matching `inside()`. The
/// validator still rejects it for a sprite: a point on the segment is the wall
/// itself. Wall-aligned switches sit one unit in front, not on the line.
/// See `docs/verify.md`.
pub fn point_on_boundary(x: BuildXy, y: BuildXy, points: &[(BuildXy, BuildXy)]) -> bool {
    let n = points.len();
    if n < 2 {
        return false;
    }
    let px = x.get();
    let py = y.get();
    for i in 0..n {
        let (ax, ay) = (points[i].0.get(), points[i].1.get());
        let next = points[(i + 1) % n];
        if on_segment(px, py, ax, ay, next.0.get(), next.1.get()) {
            return true;
        }
    }
    false
}

/// Whether `(x, y)` lies in the polygon.
///
/// A point on a vertex or an edge counts as inside. That matches `inside()` in
/// `engine.cpp`, which returns 1 for `EXACTLY_ON_WALL_POINT`. The test is
/// even-odd, so it does not care about winding; the validator checks winding
/// separately.
pub fn point_in_polygon(x: BuildXy, y: BuildXy, points: &[(BuildXy, BuildXy)]) -> bool {
    let n = points.len();
    if n < 3 {
        return false;
    }
    let px = x.get();
    let py = y.get();
    for i in 0..n {
        let (ax, ay) = (points[i].0.get(), points[i].1.get());
        let (bx, by) = (points[(i + 1) % n].0.get(), points[(i + 1) % n].1.get());
        if on_segment(px, py, ax, ay, bx, by) {
            return true;
        }
    }

    let mut inside = false;
    for i in 0..n {
        let (x0, y0) = (points[i].0.get() as i64, points[i].1.get() as i64);
        let next = points[(i + 1) % n];
        let (x1, y1) = (next.0.get() as i64, next.1.get() as i64);
        if ray_crosses(px as i64, py as i64, x0, y0, x1, y1) {
            inside = !inside;
        }
    }
    inside
}

fn xy(point: (BuildXy, BuildXy)) -> (i64, i64) {
    (point.0.get() as i64, point.1.get() as i64)
}

fn on_segment(px: i32, py: i32, ax: i32, ay: i32, bx: i32, by: i32) -> bool {
    let cross = (px as i64 - ax as i64) * (by as i64 - ay as i64)
        - (py as i64 - ay as i64) * (bx as i64 - ax as i64);
    if cross != 0 {
        return false;
    }
    px >= ax.min(bx) && px <= ax.max(bx) && py >= ay.min(by) && py <= ay.max(by)
}

/// True when a horizontal ray from `(x, y)` toward +X crosses the edge.
///
/// The comparison is done in integers so a long edge cannot truncate the
/// intersection x. Horizontal edges do not cross a horizontal ray.
fn ray_crosses(x: i64, y: i64, x0: i64, y0: i64, x1: i64, y1: i64) -> bool {
    if (y0 > y) == (y1 > y) {
        return false;
    }
    let dy = y1 - y0;
    let lhs = (x - x0) * dy;
    let rhs = (y - y0) * (x1 - x0);
    if dy > 0 {
        lhs < rhs
    } else {
        lhs > rhs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: i32, y: i32) -> (BuildXy, BuildXy) {
        (BuildXy::new(x), BuildXy::new(y))
    }

    /// Clockwise in screen space: left, right, down, left, up.
    fn clockwise_rect() -> Vec<(BuildXy, BuildXy)> {
        vec![p(0, 0), p(10, 0), p(10, 10), p(0, 10)]
    }

    fn counter_clockwise_rect() -> Vec<(BuildXy, BuildXy)> {
        vec![p(0, 0), p(0, 10), p(10, 10), p(10, 0)]
    }

    #[test]
    fn clockdir_matches_mapster32_on_rectangles() {
        assert_eq!(clockdir(&clockwise_rect()), Some(ClockDir::Cw));
        assert_eq!(clockdir(&counter_clockwise_rect()), Some(ClockDir::Ccw));
        // Starting corner does not change the outer-loop verdict.
        let rotated = vec![p(10, 0), p(10, 10), p(0, 10), p(0, 0)];
        assert_eq!(clockdir(&rotated), Some(ClockDir::Cw));
    }

    #[test]
    fn signed_area_agrees_with_clockdir_on_convex_rects() {
        let cw = clockwise_rect();
        let ccw = counter_clockwise_rect();
        assert!(signed_area(&cw) > 0);
        assert!(signed_area(&ccw) < 0);
        assert_eq!(clockdir(&cw), Some(ClockDir::Cw));
        assert_eq!(clockdir(&ccw), Some(ClockDir::Ccw));
    }

    #[test]
    fn point_on_boundary_is_the_edge_and_not_the_interior() {
        let rect = clockwise_rect();
        assert!(point_on_boundary(BuildXy::new(10), BuildXy::new(5), &rect));
        assert!(point_on_boundary(BuildXy::new(0), BuildXy::new(0), &rect));
        assert!(!point_on_boundary(BuildXy::new(5), BuildXy::new(5), &rect));
        assert!(!point_on_boundary(BuildXy::new(11), BuildXy::new(5), &rect));
    }

    #[test]
    fn point_in_polygon_includes_the_boundary() {
        let rect = clockwise_rect();
        assert!(point_in_polygon(BuildXy::new(5), BuildXy::new(5), &rect));
        assert!(point_in_polygon(BuildXy::new(0), BuildXy::new(0), &rect));
        assert!(point_in_polygon(BuildXy::new(10), BuildXy::new(5), &rect));
        assert!(!point_in_polygon(BuildXy::new(11), BuildXy::new(5), &rect));
        assert!(!point_in_polygon(BuildXy::new(-1), BuildXy::new(0), &rect));
        // Winding does not decide containment.
        assert!(point_in_polygon(
            BuildXy::new(5),
            BuildXy::new(5),
            &counter_clockwise_rect()
        ));
    }

    #[test]
    fn a_split_rectangle_stays_clockwise() {
        // Extra vertices on one side are colinear. The loop is still the outer
        // rectangle, which is what a doorway split produces.
        let split = vec![p(0, 0), p(10, 0), p(10, 3), p(10, 7), p(10, 10), p(0, 10)];
        assert_eq!(clockdir(&split), Some(ClockDir::Cw));
        assert!(signed_area(&split) > 0);
    }

    #[test]
    fn short_loops_have_no_direction() {
        assert_eq!(clockdir(&[p(0, 0), p(1, 0)]), None);
        assert!(!point_in_polygon(
            BuildXy::new(0),
            BuildXy::new(0),
            &[p(0, 0), p(1, 0)]
        ));
    }
}
