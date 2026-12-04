//! Small line icons drawn with the painter, so they scale cleanly and follow
//! the theme's text colour. Each is designed on a 16 x 16 grid.

use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Text,
    Characters,
    Background,
    Audio,
    Cover,
    TitlePage,
    Copyright,
    Thumbnails,
    History,
    /// Section status: a flag.
    Status,
    /// Point of view: an eye.
    Pov,
    /// Labels: a tag.
    Label,
    /// Plotlines: three threads that cross.
    Plotline,
}

pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let u = rect.width().min(rect.height()) / 16.0;
    let o = rect.center() - eframe::egui::vec2(8.0 * u, 8.0 * u);
    let at = |x: f32, y: f32| pos2(o.x + x * u, o.y + y * u);
    let stroke = Stroke::new((1.3 * u).max(1.0), color);
    let line = |pts: &[(f32, f32)]| Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), stroke);
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| {
        let n = 24;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
                at(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        Shape::line(pts, stroke)
    };
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(
            Rect::from_min_max(at(x0, y0), at(x1, y1)),
            CornerRadius::same((r * u) as u8),
            stroke,
            StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Text => {
            boxed(3.5, 1.5, 12.5, 14.5, 1.5);
            for y in [5.5, 8.0, 10.5] {
                p.add(line(&[(5.5, y), (10.5, y)]));
            }
        }
        Icon::Characters => {
            p.circle_stroke(at(6.0, 5.5), 2.3 * u, stroke);
            p.add(arc(6.0, 13.5, 4.3, 180.0, 360.0));
            p.circle_stroke(at(11.5, 4.8), 1.9 * u, stroke);
            p.add(arc(11.5, 11.8, 3.4, 235.0, 360.0));
        }
        Icon::Background => {
            p.circle_stroke(at(8.0, 8.0), 6.2 * u, stroke);
            let pts: Vec<Pos2> = (0..=32)
                .map(|i| {
                    let a = (i as f32 / 32.0) * std::f32::consts::TAU;
                    at(8.0 + 2.7 * a.cos(), 8.0 + 6.2 * a.sin())
                })
                .collect();
            p.add(Shape::line(pts, stroke));
            p.add(line(&[(1.8, 8.0), (14.2, 8.0)]));
        }
        Icon::Audio => {
            boxed(5.8, 1.5, 10.2, 9.8, 2.2);
            p.add(arc(8.0, 7.6, 4.4, 0.0, 180.0));
            p.add(line(&[(8.0, 12.0), (8.0, 14.5)]));
            p.add(line(&[(5.5, 14.5), (10.5, 14.5)]));
        }
        Icon::Cover => {
            boxed(2.0, 3.0, 14.0, 13.0, 1.5);
            p.add(line(&[(3.0, 12.0), (6.5, 8.0), (9.0, 10.5), (10.5, 9.0), (13.0, 12.0)]));
            p.circle_stroke(at(10.8, 6.0), 1.2 * u, stroke);
        }
        Icon::TitlePage => {
            boxed(3.5, 1.5, 12.5, 14.5, 1.0);
            p.add(line(&[(5.6, 1.5), (5.6, 14.5)]));
            p.add(line(&[(7.5, 5.5), (10.8, 5.5)]));
            p.add(line(&[(7.5, 7.8), (10.0, 7.8)]));
        }
        Icon::Copyright => {
            p.circle_stroke(at(8.0, 8.0), 6.2 * u, stroke);
            p.add(arc(8.0, 8.0, 2.8, 40.0, 320.0));
        }
        Icon::History => {
            p.circle_stroke(at(8.0, 8.0), 6.2 * u, stroke);
            p.add(line(&[(8.0, 4.2), (8.0, 8.0), (10.8, 9.6)]));
        }
        Icon::Status => {
            p.add(line(&[(4.0, 14.5), (4.0, 1.8)]));
            p.add(line(&[(4.0, 2.5), (12.5, 2.5), (10.2, 5.5), (12.5, 8.5), (4.0, 8.5)]));
        }
        Icon::Pov => {
            p.add(arc(8.0, 13.0, 7.2, 222.0, 318.0));
            p.add(arc(8.0, 3.0, 7.2, 42.0, 138.0));
            p.circle_stroke(at(8.0, 8.0), 2.1 * u, stroke);
        }
        Icon::Label => {
            p.add(line(&[(1.8, 3.0), (8.2, 3.0), (14.2, 9.0), (9.0, 14.2), (3.0, 8.2), (1.8, 3.0)]));
            p.circle_stroke(at(5.4, 6.0), 1.1 * u, stroke);
        }
        Icon::Plotline => {
            // Three threads running left to right, the middle one weaving.
            p.add(line(&[(1.5, 4.0), (14.5, 4.0)]));
            p.add(line(&[(1.5, 12.0), (14.5, 12.0)]));
            p.add(Shape::line(
                (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.0;
                        at(1.5 + 13.0 * t, 8.0 - 3.2 * (t * std::f32::consts::TAU).sin())
                    })
                    .collect(),
                stroke,
            ));
        }
        Icon::Thumbnails => {
            boxed(1.5, 2.5, 14.5, 13.5, 1.5);
            p.add(line(&[(10.0, 2.5), (10.0, 13.5)]));
            for y in [5.0, 8.0, 11.0] {
                p.add(line(&[(11.5, y), (13.0, y)]));
            }
        }
    }
}
