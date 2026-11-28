use bevy_egui::egui::{self, Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconKind {
    Logo,
    Home,
    Monitor,
    Users,
    Server,
    Walk,
    Camera,
    List,
    Maximize,
    Chat,
    Rewind,
    Gear,
    Phone,
    Moon,
    Sun,
    Search,
    Terminal,
    Pencil,
    File,
    Globe,
    Trophy,
    Timeline,
    Apps,
    Close,
    Check,
    Alert,
    Minus,
    Plus,
    Play,
    Pause,
    Record,
    Book,
    Coffee,
    Rocket,
    Sparkle,
    Door,
    Music,
    Clipboard,
    Bell,
    Chevron,
    More,
    Zzz,
    Plug,
    Palette,
    Bulb,
    Paw,
    Leaf,
    Clock,
    Coin,
    Smile,
    At,
    Send,
    Video,
    Call,
    Image,
    Pin,
    Back,
    Reply,
    Undo,
    Menu,
    Panel,
    Clip,
    Card,
    Chart,
    Pinbar,
    Checks,
    Format,
    Mic,
}

impl IconKind {
    pub const ALL: [IconKind; 68] = [
        IconKind::Logo,
        IconKind::Home,
        IconKind::Monitor,
        IconKind::Users,
        IconKind::Server,
        IconKind::Walk,
        IconKind::Camera,
        IconKind::List,
        IconKind::Maximize,
        IconKind::Chat,
        IconKind::Rewind,
        IconKind::Gear,
        IconKind::Phone,
        IconKind::Moon,
        IconKind::Sun,
        IconKind::Search,
        IconKind::Terminal,
        IconKind::Pencil,
        IconKind::File,
        IconKind::Globe,
        IconKind::Trophy,
        IconKind::Timeline,
        IconKind::Apps,
        IconKind::Close,
        IconKind::Check,
        IconKind::Alert,
        IconKind::Minus,
        IconKind::Plus,
        IconKind::Play,
        IconKind::Pause,
        IconKind::Record,
        IconKind::Book,
        IconKind::Coffee,
        IconKind::Rocket,
        IconKind::Sparkle,
        IconKind::Door,
        IconKind::Music,
        IconKind::Clipboard,
        IconKind::Bell,
        IconKind::Chevron,
        IconKind::More,
        IconKind::Zzz,
        IconKind::Plug,
        IconKind::Palette,
        IconKind::Bulb,
        IconKind::Paw,
        IconKind::Leaf,
        IconKind::Clock,
        IconKind::Coin,
        IconKind::Smile,
        IconKind::At,
        IconKind::Send,
        IconKind::Video,
        IconKind::Call,
        IconKind::Image,
        IconKind::Pin,
        IconKind::Back,
        IconKind::Reply,
        IconKind::Undo,
        IconKind::Menu,
        IconKind::Panel,
        IconKind::Clip,
        IconKind::Card,
        IconKind::Chart,
        IconKind::Pinbar,
        IconKind::Checks,
        IconKind::Format,
        IconKind::Mic,
    ];
}

struct Canvas<'a> {
    painter: &'a egui::Painter,
    rect: Rect,
    color: Color32,
    stroke: Stroke,
    scale: f32,
}

impl<'a> Canvas<'a> {
    fn new(painter: &'a egui::Painter, rect: Rect, color: Color32) -> Self {
        let scale = rect.width().min(rect.height()) / 24.0;
        let stroke_w = (2.0 * scale).max(1.25);
        Self {
            painter,
            rect,
            color,
            stroke: Stroke::new(stroke_w, color),
            scale,
        }
    }

    fn pt(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min
            + vec2(
                x / 24.0 * self.rect.width(),
                y / 24.0 * self.rect.height(),
            )
    }

    fn subrect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_max(self.pt(x, y), self.pt(x + w, y + h))
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32) {
        self.painter
            .line_segment([self.pt(x1, y1), self.pt(x2, y2)], self.stroke);
    }

    fn polyline(&self, pts: &[(f32, f32)]) {
        let mapped = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.painter.add(Shape::line(mapped, self.stroke));
    }

    fn polygon_stroke(&self, pts: &[(f32, f32)]) {
        let mapped = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.painter
            .add(Shape::closed_line(mapped, self.stroke));
    }

    fn polygon_filled(&self, pts: &[(f32, f32)]) {
        let mapped = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.painter
            .add(Shape::convex_polygon(mapped, self.color, Stroke::NONE));
    }

    fn rect_stroke(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let cr = CornerRadius::same((r * self.scale).round() as u8);
        self.painter
            .rect_stroke(self.subrect(x, y, w, h), cr, self.stroke, StrokeKind::Middle);
    }

    fn rect_filled(&self, x: f32, y: f32, w: f32, h: f32, cr: CornerRadius) {
        self.painter
            .rect_filled(self.subrect(x, y, w, h), cr, self.color);
    }

    fn circle_stroke(&self, cx: f32, cy: f32, r: f32) {
        self.painter
            .circle_stroke(self.pt(cx, cy), r * self.scale, self.stroke);
    }

    fn circle_filled(&self, cx: f32, cy: f32, r: f32) {
        self.painter
            .circle_filled(self.pt(cx, cy), (r * self.scale).max(1.0), self.color);
    }

    fn arc(&self, cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, steps: usize) {
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let a = a0 + (a1 - a0) * t;
                self.pt(cx + rx * a.cos(), cy + ry * a.sin())
            })
            .collect();
        self.painter.add(Shape::line(pts, self.stroke));
    }
}

/// Paints a crisp vector icon scaled from the 24x24 `icons.js` SVG grid into `rect`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, kind: IconKind, color: Color32) {
    let c = Canvas::new(painter, rect, color);
    match kind {
        IconKind::Logo => {
            // OFFICE_MARK building silhouette with transparent windows and doorway.
            let top_r = (3.0 * c.scale).round() as u8;
            let roof_cr = CornerRadius {
                nw: top_r,
                ne: top_r,
                sw: 0,
                se: 0,
            };
            let sq = CornerRadius::ZERO;
            c.rect_filled(4.0, 2.0, 16.0, 4.0, roof_cr);
            // Upper window band (windows at 7.5..10.5 and 13.5..16.5)
            c.rect_filled(4.0, 6.0, 3.5, 3.0, sq);
            c.rect_filled(10.5, 6.0, 3.0, 3.0, sq);
            c.rect_filled(16.5, 6.0, 3.5, 3.0, sq);
            c.rect_filled(4.0, 9.0, 16.0, 2.0, sq);
            // Lower window band
            c.rect_filled(4.0, 11.0, 3.5, 3.0, sq);
            c.rect_filled(10.5, 11.0, 3.0, 3.0, sq);
            c.rect_filled(16.5, 11.0, 3.5, 3.0, sq);
            c.rect_filled(4.0, 14.0, 16.0, 3.0, sq);
            // Doorway band (door at 10.2..13.8)
            c.rect_filled(4.0, 17.0, 6.2, 5.0, sq);
            c.rect_filled(13.8, 17.0, 6.2, 5.0, sq);
        }
        IconKind::Home => {
            c.polygon_stroke(&[
                (3.0, 9.0),
                (12.0, 2.0),
                (21.0, 9.0),
                (21.0, 20.0),
                (19.5, 22.0),
                (4.5, 22.0),
                (3.0, 20.0),
            ]);
            c.polyline(&[(9.0, 22.0), (9.0, 12.0), (15.0, 12.0), (15.0, 22.0)]);
        }
        IconKind::Monitor => {
            c.rect_stroke(2.0, 3.0, 20.0, 14.0, 2.0);
            c.line(8.0, 21.0, 16.0, 21.0);
            c.line(12.0, 17.0, 12.0, 21.0);
        }
        IconKind::Users => {
            c.circle_stroke(9.0, 7.0, 4.0);
            c.polyline(&[
                (2.0, 21.0),
                (2.0, 19.0),
                (3.5, 16.2),
                (6.0, 15.0),
                (12.0, 15.0),
                (14.5, 16.2),
                (16.0, 19.0),
                (16.0, 21.0),
            ]);
            c.arc(16.0, 7.0, 4.0, 4.0, -1.25, 1.25, 8);
            c.polyline(&[(19.0, 15.2), (21.0, 16.8), (22.0, 19.0), (22.0, 21.0)]);
        }
        IconKind::Server => {
            c.rect_stroke(2.0, 2.0, 20.0, 8.0, 2.0);
            c.rect_stroke(2.0, 14.0, 20.0, 8.0, 2.0);
            c.circle_filled(6.0, 6.0, 1.1);
            c.circle_filled(6.0, 18.0, 1.1);
        }
        IconKind::Walk => {
            c.circle_stroke(13.0, 4.0, 2.0);
            c.polyline(&[(9.0, 20.0), (12.0, 14.0), (15.0, 17.0), (15.0, 21.0)]);
            c.polyline(&[(6.0, 12.0), (9.0, 8.0), (13.0, 9.0), (16.0, 12.0), (19.0, 13.0)]);
        }
        IconKind::Camera => {
            c.rect_stroke(3.0, 7.0, 18.0, 13.0, 2.5);
            c.polyline(&[(8.5, 7.0), (10.0, 4.5), (14.0, 4.5), (15.5, 7.0)]);
            c.circle_stroke(12.0, 13.5, 3.5);
        }
        IconKind::List => {
            c.line(4.0, 6.0, 20.0, 6.0);
            c.line(7.0, 12.0, 17.0, 12.0);
            c.line(10.0, 18.0, 14.0, 18.0);
        }
        IconKind::Maximize => {
            c.polyline(&[(8.0, 3.0), (3.0, 3.0), (3.0, 8.0)]);
            c.polyline(&[(16.0, 3.0), (21.0, 3.0), (21.0, 8.0)]);
            c.polyline(&[(3.0, 16.0), (3.0, 21.0), (8.0, 21.0)]);
            c.polyline(&[(21.0, 16.0), (21.0, 21.0), (16.0, 21.0)]);
        }
        IconKind::Chat => {
            // Lucide `message-circle` (`M21 11.5a8.5 8.5 0 0 1-12.3 7.6L3 21l1.9-5.7a8.5 8.5 0 1 1 16.1-3.8Z`):
            // tail tip at (3, 21), sweeps 327 deg clockwise in screen coords (left -> top -> right -> bottom).
            let mut pts = Vec::with_capacity(26);
            pts.push(c.pt(3.0, 21.0));
            let steps = 22;
            let a0 = 2.62_f32;
            let a1 = TAU + 2.05_f32;
            for i in 0..=steps {
                let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
                pts.push(c.pt(12.5 + 8.5 * a.cos(), 11.5 + 8.5 * a.sin()));
            }
            c.painter.add(Shape::closed_line(pts, c.stroke));
        }
        IconKind::Rewind => {
            c.polygon_stroke(&[(11.0, 19.0), (2.0, 12.0), (11.0, 5.0)]);
            c.polygon_stroke(&[(22.0, 19.0), (13.0, 12.0), (22.0, 5.0)]);
        }
        IconKind::Gear => {
            c.circle_stroke(12.0, 12.0, 3.0);
            c.circle_stroke(12.0, 12.0, 7.2);
            for i in 0..8 {
                let a = i as f32 * (TAU / 8.0);
                c.line(
                    12.0 + 7.2 * a.cos(),
                    12.0 + 7.2 * a.sin(),
                    12.0 + 10.2 * a.cos(),
                    12.0 + 10.2 * a.sin(),
                );
            }
        }
        IconKind::Phone => {
            c.rect_stroke(5.0, 2.0, 14.0, 20.0, 2.0);
            c.circle_filled(12.0, 18.0, 1.1);
        }
        IconKind::Moon => {
            // Outer crescent arc + inner bite matching `M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z`.
            let mut pts = Vec::with_capacity(28);
            let outer_steps = 16;
            for i in 0..=outer_steps {
                let t = i as f32 / outer_steps as f32;
                let a = -std::f32::consts::FRAC_PI_2 - t * 1.5 * std::f32::consts::PI;
                pts.push(c.pt(12.0 + 9.0 * a.cos(), 12.0 + 9.0 * a.sin()));
            }
            let inner_steps = 10;
            for i in 1..inner_steps {
                let t = i as f32 / inner_steps as f32;
                let a = std::f32::consts::FRAC_PI_2 + t * std::f32::consts::FRAC_PI_2;
                pts.push(c.pt(18.0 + 6.0 * a.cos(), 6.0 + 6.0 * a.sin()));
            }
            c.painter.add(Shape::closed_line(pts, c.stroke));
        }
        IconKind::Sun => {
            c.circle_stroke(12.0, 12.0, 4.0);
            for &(x1, y1, x2, y2) in &[
                (12.0, 2.0, 12.0, 4.0),
                (12.0, 20.0, 12.0, 22.0),
                (4.9, 4.9, 6.3, 6.3),
                (17.7, 17.7, 19.1, 19.1),
                (2.0, 12.0, 4.0, 12.0),
                (20.0, 12.0, 22.0, 12.0),
                (4.9, 19.1, 6.3, 17.7),
                (17.7, 6.3, 19.1, 4.9),
            ] {
                c.line(x1, y1, x2, y2);
            }
        }
        IconKind::Search => {
            c.circle_stroke(11.0, 11.0, 7.0);
            c.line(21.0, 21.0, 16.65, 16.65);
        }
        IconKind::Terminal => {
            c.polyline(&[(4.0, 17.0), (10.0, 11.0), (4.0, 5.0)]);
            c.line(12.0, 19.0, 20.0, 19.0);
        }
        IconKind::Pencil => {
            c.line(12.0, 20.0, 21.0, 20.0);
            c.polygon_stroke(&[
                (16.5, 3.5),
                (19.5, 3.5),
                (20.5, 6.5),
                (7.0, 19.0),
                (3.0, 20.0),
                (4.0, 16.0),
            ]);
        }
        IconKind::File => {
            c.polygon_stroke(&[
                (14.0, 2.0),
                (6.0, 2.0),
                (4.0, 4.0),
                (4.0, 20.0),
                (6.0, 22.0),
                (18.0, 22.0),
                (20.0, 20.0),
                (20.0, 8.0),
            ]);
            c.polyline(&[(14.0, 2.0), (14.0, 8.0), (20.0, 8.0)]);
        }
        IconKind::Globe => {
            c.circle_stroke(12.0, 12.0, 9.0);
            c.line(3.0, 12.0, 21.0, 12.0);
            c.arc(12.0, 12.0, 4.2, 9.0, -std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2, 10);
            c.arc(12.0, 12.0, 4.2, 9.0, std::f32::consts::FRAC_PI_2, 1.5 * std::f32::consts::PI, 10);
        }
        IconKind::Trophy => {
            c.polyline(&[(6.0, 2.0), (18.0, 2.0), (18.0, 9.0)]);
            c.arc(12.0, 9.0, 6.0, 6.0, 0.0, std::f32::consts::PI, 10);
            c.line(6.0, 9.0, 6.0, 2.0);
            c.polyline(&[(6.0, 4.0), (3.0, 4.0), (2.5, 6.5), (4.5, 9.0), (6.0, 9.0)]);
            c.polyline(&[(18.0, 4.0), (21.0, 4.0), (21.5, 6.5), (19.5, 9.0), (18.0, 9.0)]);
            c.line(12.0, 15.0, 12.0, 22.0);
            c.line(4.0, 22.0, 20.0, 22.0);
        }
        IconKind::Timeline => {
            c.rect_stroke(3.0, 4.0, 9.0, 4.0, 1.5);
            c.rect_stroke(8.0, 10.0, 13.0, 4.0, 1.5);
            c.rect_stroke(5.0, 16.0, 7.0, 4.0, 1.5);
        }
        IconKind::Apps => {
            c.rect_stroke(3.0, 3.0, 7.5, 7.5, 1.5);
            c.rect_stroke(13.5, 3.0, 7.5, 7.5, 1.5);
            c.rect_stroke(3.0, 13.5, 7.5, 7.5, 1.5);
            c.rect_stroke(13.5, 13.5, 7.5, 7.5, 1.5);
        }
        IconKind::Close => {
            c.line(18.0, 6.0, 6.0, 18.0);
            c.line(6.0, 6.0, 18.0, 18.0);
        }
        IconKind::Check => {
            c.polyline(&[(20.0, 6.0), (9.0, 17.0), (4.0, 12.0)]);
        }
        IconKind::Alert => {
            c.polygon_stroke(&[(12.0, 3.5), (2.2, 20.5), (21.8, 20.5)]);
            c.line(12.0, 9.0, 12.0, 13.5);
            c.circle_filled(12.0, 17.2, 1.1);
        }
        IconKind::Minus => {
            c.line(5.0, 12.0, 19.0, 12.0);
        }
        IconKind::Plus => {
            c.line(12.0, 5.0, 12.0, 19.0);
            c.line(5.0, 12.0, 19.0, 12.0);
        }
        IconKind::Play => {
            c.polygon_filled(&[(7.0, 4.0), (20.0, 12.0), (7.0, 20.0)]);
        }
        IconKind::Pause => {
            c.rect_filled(6.0, 4.5, 4.0, 15.0, CornerRadius::same(1));
            c.rect_filled(14.0, 4.5, 4.0, 15.0, CornerRadius::same(1));
        }
        IconKind::Record => {
            c.circle_filled(12.0, 12.0, 6.2);
        }
        IconKind::Book => {
            c.polyline(&[(4.0, 19.5), (4.0, 5.0), (12.0, 7.0), (20.0, 5.0), (20.0, 19.5)]);
            c.polyline(&[(4.0, 19.5), (12.0, 21.0), (20.0, 19.5)]);
            c.line(12.0, 7.0, 12.0, 21.0);
        }
        IconKind::Coffee => {
            c.rect_stroke(4.0, 8.0, 12.0, 11.0, 2.5);
            c.arc(16.0, 12.5, 3.5, 3.5, -std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2, 8);
            c.line(7.0, 4.0, 7.0, 6.0);
            c.line(12.0, 3.5, 12.0, 6.0);
        }
        IconKind::Rocket => {
            c.polygon_stroke(&[(12.0, 2.5), (16.5, 9.0), (15.0, 17.5), (9.0, 17.5), (7.5, 9.0)]);
            c.circle_stroke(12.0, 10.5, 2.0);
            c.line(7.5, 14.0, 4.0, 18.0);
            c.line(16.5, 14.0, 20.0, 18.0);
            c.line(10.0, 20.5, 14.0, 20.5);
        }
        IconKind::Sparkle => {
            c.polygon_stroke(&[
                (12.0, 2.5),
                (14.5, 9.5),
                (21.5, 12.0),
                (14.5, 14.5),
                (12.0, 21.5),
                (9.5, 14.5),
                (2.5, 12.0),
                (9.5, 9.5),
            ]);
        }
        IconKind::Door => {
            c.rect_stroke(6.0, 3.0, 12.0, 18.0, 1.5);
            c.circle_filled(14.5, 12.0, 1.1);
            c.line(3.0, 21.0, 21.0, 21.0);
        }
        IconKind::Music => {
            c.polyline(&[(9.0, 17.5), (9.0, 6.0), (19.0, 4.0), (19.0, 15.5)]);
            c.circle_stroke(6.5, 18.0, 2.5);
            c.circle_stroke(16.5, 16.0, 2.5);
        }
        IconKind::Clipboard => {
            c.rect_stroke(8.0, 2.0, 8.0, 4.0, 1.0);
            c.polyline(&[
                (16.0, 4.0),
                (20.0, 4.0),
                (20.0, 22.0),
                (4.0, 22.0),
                (4.0, 4.0),
                (8.0, 4.0),
            ]);
        }
        IconKind::Bell => {
            c.arc(12.0, 8.0, 6.0, 6.0, std::f32::consts::PI, std::f32::consts::TAU, 12);
            c.polyline(&[(6.0, 8.0), (3.0, 17.0), (21.0, 17.0), (18.0, 8.0)]);
            c.arc(12.0, 20.0, 2.0, 2.0, 0.0, std::f32::consts::PI, 8);
        }
        IconKind::Chevron => {
            c.polyline(&[(9.0, 18.0), (15.0, 12.0), (9.0, 6.0)]);
        }
        IconKind::More => {
            c.circle_filled(5.0, 12.0, 1.4);
            c.circle_filled(12.0, 12.0, 1.4);
            c.circle_filled(19.0, 12.0, 1.4);
        }
        IconKind::Zzz => {
            c.polyline(&[(4.0, 8.0), (9.0, 8.0), (4.0, 14.0), (9.0, 14.0)]);
            c.polyline(&[(13.0, 4.0), (17.0, 4.0), (13.0, 9.0), (17.0, 9.0)]);
            c.polyline(&[(15.0, 14.0), (20.0, 14.0), (15.0, 20.0), (20.0, 20.0)]);
        }
        IconKind::Plug => {
            c.line(12.0, 22.0, 12.0, 17.0);
            c.line(9.0, 8.0, 9.0, 2.0);
            c.line(15.0, 8.0, 15.0, 2.0);
            c.polyline(&[(6.0, 8.0), (18.0, 8.0), (18.0, 13.0)]);
            c.arc(12.0, 13.0, 6.0, 4.5, 0.0, std::f32::consts::PI, 10);
            c.line(6.0, 13.0, 6.0, 8.0);
        }
        IconKind::Palette => {
            c.circle_stroke(12.0, 12.0, 9.5);
            c.circle_filled(13.5, 6.5, 1.3);
            c.circle_filled(17.5, 10.5, 1.3);
            c.circle_filled(8.5, 7.5, 1.3);
            c.circle_filled(6.5, 12.5, 1.3);
        }
        IconKind::Bulb => {
            c.arc(12.0, 9.0, 6.5, 6.5, -0.4, std::f32::consts::PI + 0.4, 14);
            c.polyline(&[(9.0, 15.0), (9.0, 17.5), (15.0, 17.5), (15.0, 15.0)]);
            c.line(9.0, 18.5, 15.0, 18.5);
            c.line(10.0, 22.0, 14.0, 22.0);
        }
        IconKind::Paw => {
            c.circle_filled(5.5, 10.0, 1.9);
            c.circle_filled(9.5, 5.5, 1.9);
            c.circle_filled(14.5, 5.5, 1.9);
            c.circle_filled(18.5, 10.0, 1.9);
            c.polygon_stroke(&[
                (12.0, 11.5),
                (17.5, 15.5),
                (15.5, 20.5),
                (12.0, 19.5),
                (8.5, 20.5),
                (6.5, 15.5),
            ]);
        }
        IconKind::Leaf => {
            c.polygon_stroke(&[(4.0, 20.0), (6.0, 10.0), (19.0, 2.5), (19.5, 14.0), (11.0, 20.0)]);
            c.line(2.5, 21.0, 13.0, 12.0);
        }
        IconKind::Clock => {
            c.circle_stroke(12.0, 12.0, 9.0);
            c.polyline(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
        }
        IconKind::Coin => {
            c.circle_stroke(12.0, 12.0, 9.0);
            c.polyline(&[(15.0, 9.0), (9.5, 9.0), (9.5, 12.0), (14.5, 12.0), (14.5, 15.0), (9.0, 15.0)]);
            c.line(12.0, 6.5, 12.0, 17.5);
        }
        IconKind::Smile => {
            c.circle_stroke(12.0, 12.0, 9.0);
            c.arc(12.0, 13.0, 4.0, 3.0, 0.2, std::f32::consts::PI - 0.2, 8);
            c.circle_filled(9.0, 9.5, 1.1);
            c.circle_filled(15.0, 9.5, 1.1);
        }
        IconKind::At => {
            c.circle_stroke(12.0, 12.0, 4.0);
            c.arc(12.0, 12.0, 9.5, 9.5, 0.3, std::f32::consts::TAU - 0.3, 18);
            c.polyline(&[(16.0, 8.0), (16.0, 15.0), (19.0, 16.5), (21.5, 14.0)]);
        }
        IconKind::Send => {
            c.polygon_stroke(&[(22.0, 2.0), (15.0, 22.0), (11.0, 13.0), (2.0, 9.0)]);
            c.line(22.0, 2.0, 11.0, 13.0);
        }
        IconKind::Video => {
            c.rect_stroke(2.0, 6.0, 14.0, 12.0, 2.0);
            c.polygon_stroke(&[(16.0, 12.0), (22.0, 8.0), (22.0, 16.0)]);
        }
        IconKind::Call => {
            c.polyline(&[
                (5.0, 4.0),
                (9.0, 4.0),
                (10.0, 8.5),
                (8.0, 10.5),
                (13.5, 16.0),
                (15.5, 14.0),
                (20.0, 15.0),
                (20.0, 19.0),
                (16.0, 20.5),
                (8.0, 16.0),
                (3.5, 8.0),
                (5.0, 4.0),
            ]);
        }
        IconKind::Image => {
            c.rect_stroke(3.0, 3.0, 18.0, 18.0, 2.0);
            c.circle_stroke(9.0, 9.0, 2.0);
            c.polyline(&[(5.0, 21.0), (16.0, 10.0), (21.0, 15.0)]);
        }
        IconKind::Pin => {
            c.line(12.0, 17.0, 12.0, 22.0);
            c.polygon_stroke(&[(9.0, 4.0), (15.0, 4.0), (15.0, 10.8), (18.0, 14.0), (18.0, 16.5), (6.0, 16.5), (6.0, 14.0), (9.0, 10.8)]);
        }
        IconKind::Back => {
            c.polyline(&[(15.0, 18.0), (9.0, 12.0), (15.0, 6.0)]);
        }
        IconKind::Reply => {
            c.polyline(&[(9.0, 14.0), (4.0, 9.0), (9.0, 4.0)]);
            c.polyline(&[(4.0, 9.0), (15.0, 9.0), (19.5, 12.5), (19.5, 17.5), (15.0, 20.0), (11.0, 20.0)]);
        }
        IconKind::Undo => {
            c.polyline(&[(3.0, 7.0), (3.0, 13.0), (9.0, 13.0)]);
            c.arc(12.0, 14.0, 9.0, 7.0, -std::f32::consts::PI, 0.35, 12);
        }
        IconKind::Menu => {
            c.line(4.0, 6.0, 20.0, 6.0);
            c.line(4.0, 12.0, 20.0, 12.0);
            c.line(4.0, 18.0, 20.0, 18.0);
        }
        IconKind::Panel => {
            c.rect_stroke(3.0, 3.0, 18.0, 18.0, 2.0);
            c.line(15.0, 3.0, 15.0, 21.0);
        }
        IconKind::Clip => {
            c.polyline(&[
                (21.0, 11.0),
                (12.0, 20.0),
                (6.5, 19.0),
                (5.0, 13.5),
                (13.5, 5.0),
                (17.5, 5.5),
                (18.0, 9.5),
                (10.0, 17.5),
                (12.0, 14.0),
                (18.5, 7.5),
            ]);
        }
        IconKind::Card => {
            c.rect_stroke(3.0, 5.0, 18.0, 14.0, 2.0);
            c.circle_stroke(9.0, 11.0, 2.0);
            c.polyline(&[(6.0, 16.0), (9.0, 14.0), (12.0, 16.0)]);
            c.line(14.0, 10.0, 18.0, 10.0);
            c.line(14.0, 13.0, 17.0, 13.0);
        }
        IconKind::Chart => {
            c.line(4.0, 20.0, 4.0, 10.0);
            c.line(10.0, 20.0, 10.0, 4.0);
            c.line(16.0, 20.0, 16.0, 13.0);
            c.line(22.0, 20.0, 2.0, 20.0);
        }
        IconKind::Pinbar => {
            c.circle_stroke(12.5, 11.5, 8.0);
            c.line(9.0, 10.0, 15.0, 10.0);
            c.line(9.0, 14.0, 13.0, 14.0);
        }
        IconKind::Checks => {
            c.polyline(&[(2.0, 13.0), (6.0, 17.0), (16.0, 7.0)]);
            c.polyline(&[(10.0, 15.0), (12.0, 17.0), (22.0, 7.0)]);
        }
        IconKind::Format => {
            c.polyline(&[(4.0, 20.0), (10.0, 4.0), (11.0, 4.0), (17.0, 20.0)]);
            c.line(6.5, 14.0, 14.5, 14.0);
            c.polygon_stroke(&[(15.0, 20.0), (21.0, 14.0), (19.0, 12.0), (13.0, 18.0)]);
        }
        IconKind::Mic => {
            c.rect_stroke(9.0, 2.0, 6.0, 12.0, 3.0);
            c.arc(12.0, 11.0, 7.0, 6.0, 0.0, std::f32::consts::PI, 12);
            c.line(12.0, 17.0, 12.0, 22.0);
        }
    }
}

/// Paints crisp brand logo marks (`workers.js::AGENT_SVG`) in `rect` for avatar badges.
pub fn draw_agent_mark(painter: &egui::Painter, rect: Rect, harness_kind: &str) {
    let kind = harness_kind.trim().to_ascii_lowercase();
    let cx = rect.center().x;
    let cy = rect.center().y;
    let r = rect.width().min(rect.height()) * 0.5;
    let c = pos2_helper(rect);

    match kind.as_str() {
        "claude" => {
            let col = Color32::from_rgb(0xD9, 0x77, 0x57);
            painter.circle_filled(rect.center(), r * 0.24, col);
            for i in 0..8 {
                let ang = (i as f32) * (TAU / 8.0) + 0.18;
                let outer = rect.center() + vec2(ang.cos(), ang.sin()) * (r * 0.78);
                painter.line_segment(
                    [rect.center(), outer],
                    Stroke::new((r * 0.22).max(1.2), col),
                );
            }
        }
        "codex" | "openai" => {
            let stroke = Stroke::new((r * 0.18).max(1.2), Color32::WHITE);
            let ring_r = r * 0.42;
            for i in 0..6 {
                let ang = (i as f32) * (TAU / 6.0);
                let p = rect.center() + vec2(ang.cos(), ang.sin()) * (r * 0.34);
                painter.circle_stroke(p, ring_r, stroke);
            }
        }
        "antigravity" => {
            let p_top = c(12.0, 3.5);
            let p_bl = c(3.5, 20.0);
            let p_br = c(20.5, 20.0);
            let stroke = Stroke::new((r * 0.22).max(1.3), Color32::WHITE);
            painter.line_segment([p_bl, p_top], stroke);
            painter.line_segment([p_top, p_br], stroke);
            painter.line_segment([c(7.5, 14.5), c(16.5, 14.5)], stroke);
        }
        "gemini" => {
            let col = Color32::from_rgb(0x9B, 0x72, 0xCB);
            let pts = vec![
                c(12.0, 1.5),
                c(14.5, 9.5),
                c(22.5, 12.0),
                c(14.5, 14.5),
                c(12.0, 22.5),
                c(9.5, 14.5),
                c(1.5, 12.0),
                c(9.5, 9.5),
            ];
            painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        "opencode" => {
            painter.circle_stroke(
                rect.center(),
                r * 0.62,
                Stroke::new((r * 0.28).max(1.5), Color32::WHITE),
            );
        }
        "cursor" => {
            let stroke = Stroke::new((r * 0.22).max(1.3), Color32::WHITE);
            let pts = vec![c(5.0, 3.0), c(19.0, 12.0), c(12.0, 14.0), c(9.5, 21.0)];
            painter.add(Shape::closed_line(pts, stroke));
        }
        "zcode" => {
            let stroke = Stroke::new((r * 0.22).max(1.3), Color32::WHITE);
            let pts = vec![c(4.5, 5.0), c(19.5, 5.0), c(5.0, 19.0), c(19.5, 19.0)];
            painter.add(Shape::line(pts, stroke));
        }
        _ => {
            painter.circle_filled(Pos2::new(cx, cy), r * 0.45, Color32::from_rgb(0x7C, 0xB4, 0xFF));
        }
    }
}

fn pos2_helper(rect: Rect) -> impl Fn(f32, f32) -> Pos2 {
    move |x, y| {
        rect.min + vec2(x / 24.0 * rect.width(), y / 24.0 * rect.height())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_icon_emits_vector_shapes_for_every_icon_kind_variant() {
        assert_eq!(IconKind::ALL.len(), 68);
        let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(16.0, 16.0));
        for kind in IconKind::ALL {
            let ctx = egui::Context::default();
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("icon_test"),
                ));
                paint_icon(&painter, rect, kind, crate::theme::INK);
            });
            assert!(
                !output.shapes.is_empty(),
                "IconKind::{kind:?} emitted zero vector shapes"
            );
        }
    }

    #[test]
    fn icon_catalog_has_all_68_icons() {
        assert!(
            IconKind::ALL.len() >= 68,
            "expected >= 68 Oracle icons, got {}",
            IconKind::ALL.len()
        );
    }

    #[test]
    fn draw_agent_mark_renders_distinct_logos_for_all_harnesses() {
        let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(16.0, 16.0));
        for kind in ["claude", "codex", "antigravity", "opencode", "gemini", "cursor", "zcode"] {
            let ctx = egui::Context::default();
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("mark_test"),
                ));
                draw_agent_mark(&painter, rect, kind);
            });
            assert!(
                !output.shapes.is_empty(),
                "agentMark '{kind}' emitted zero vector shapes"
            );
        }
    }
}
