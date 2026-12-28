//! Ícones vetoriais geométricos desenhados diretamente via `egui::Painter`
//! (traço uniforme de 1,5px, alinhados a pixels, zero emojis estruturais).
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Overview,
    Calendar,
    Ledger,
    Trend,
    Refresh,
    Scale,
    FilePjc,
    Shield,
    Database,
    Search,
    Sun,
    Moon,
    FolderOpen,
    Download,
    Inspector,
    Check,
    Alert,
    Error,
}

/// Desenha um ícone vetorial centralizado em `rect` com traço consistente de 1,5px.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let st = Stroke::new(1.5, color);
    let p = |nx: f32, ny: f32| Pos2::new(c.x + nx * s * 0.5, c.y + ny * s * 0.5);

    match icon {
        Icon::Home => {
            // Telhado + corpo minimalista
            painter.line_segment([p(-0.78, -0.05), p(0.0, -0.76)], st);
            painter.line_segment([p(0.0, -0.76), p(0.78, -0.05)], st);
            painter.line_segment([p(-0.56, -0.22), p(-0.56, 0.72)], st);
            painter.line_segment([p(0.56, -0.22), p(0.56, 0.72)], st);
            painter.line_segment([p(-0.56, 0.72), p(0.56, 0.72)], st);
            painter.line_segment([p(-0.18, 0.72), p(-0.18, 0.22)], st);
            painter.line_segment([p(0.18, 0.72), p(0.18, 0.22)], st);
            painter.line_segment([p(-0.18, 0.22), p(0.18, 0.22)], st);
        }
        Icon::Refresh => {
            // Setas circulares simples para atualização de execução / alvarás
            painter.line_segment([p(-0.66, -0.20), p(-0.22, -0.66)], st);
            painter.line_segment([p(-0.22, -0.66), p(0.58, -0.66)], st);
            painter.line_segment([p(0.58, -0.66), p(0.58, -0.22)], st);
            painter.line_segment([p(0.32, -0.34), p(0.58, -0.22)], st);
            painter.line_segment([p(0.66, 0.20), p(0.22, 0.66)], st);
            painter.line_segment([p(0.22, 0.66), p(-0.58, 0.66)], st);
            painter.line_segment([p(-0.58, 0.66), p(-0.58, 0.22)], st);
            painter.line_segment([p(-0.32, 0.34), p(-0.58, 0.22)], st);
        }
        Icon::Overview => {
            let g = s * 0.08;
            let half = s * 0.36;
            let q1 = Rect::from_min_max(
                Pos2::new(c.x - half, c.y - half),
                Pos2::new(c.x - g, c.y - g),
            );
            let q2 = Rect::from_min_max(
                Pos2::new(c.x + g, c.y - half),
                Pos2::new(c.x + half, c.y - g),
            );
            let q3 = Rect::from_min_max(
                Pos2::new(c.x - half, c.y + g),
                Pos2::new(c.x - g, c.y + half),
            );
            let q4 = Rect::from_min_max(
                Pos2::new(c.x + g, c.y + g),
                Pos2::new(c.x + half, c.y + half),
            );
            for q in [q1, q2, q3, q4] {
                painter.rect_stroke(q, 1.5, st, egui::StrokeKind::Inside);
            }
        }
        Icon::Calendar => {
            let box_r = Rect::from_min_max(p(-0.78, -0.58), p(0.78, 0.78));
            painter.rect_stroke(box_r, 2.0, st, egui::StrokeKind::Inside);
            painter.line_segment([p(-0.75, -0.18), p(0.75, -0.18)], st);
            painter.line_segment([p(-0.36, -0.82), p(-0.36, -0.42)], st);
            painter.line_segment([p(0.36, -0.82), p(0.36, -0.42)], st);
        }
        Icon::Ledger => {
            let box_r = Rect::from_min_max(p(-0.78, -0.72), p(0.78, 0.72));
            painter.rect_stroke(box_r, 2.0, st, egui::StrokeKind::Inside);
            painter.line_segment([p(-0.75, -0.22), p(0.75, -0.22)], st);
            painter.line_segment([p(-0.75, 0.25), p(0.75, 0.25)], st);
            painter.line_segment([p(-0.15, -0.70), p(-0.15, 0.70)], st);
        }
        Icon::Trend => {
            painter.line_segment([p(-0.78, 0.68), p(0.78, 0.68)], st);
            let pts = [
                p(-0.70, 0.35),
                p(-0.18, -0.10),
                p(0.18, 0.16),
                p(0.74, -0.56),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([p(0.36, -0.56), p(0.74, -0.56)], st);
            painter.line_segment([p(0.74, -0.56), p(0.74, -0.18)], st);
        }
        Icon::Scale => {
            painter.line_segment([p(0.0, -0.76), p(0.0, 0.72)], st);
            painter.line_segment([p(-0.42, 0.72), p(0.42, 0.72)], st);
            painter.line_segment([p(-0.72, -0.44), p(0.72, -0.44)], st);
            painter.line_segment([p(-0.72, -0.44), p(-0.84, 0.12)], st);
            painter.line_segment([p(-0.72, -0.44), p(-0.46, 0.12)], st);
            painter.line_segment([p(-0.86, 0.12), p(-0.44, 0.12)], st);
            painter.line_segment([p(0.72, -0.44), p(0.46, 0.12)], st);
            painter.line_segment([p(0.72, -0.44), p(0.84, 0.12)], st);
            painter.line_segment([p(0.44, 0.12), p(0.86, 0.12)], st);
        }
        Icon::FilePjc => {
            let pts = [
                p(-0.60, -0.80),
                p(0.20, -0.80),
                p(0.62, -0.38),
                p(0.62, 0.80),
                p(-0.60, 0.80),
                p(-0.60, -0.80),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([p(0.20, -0.80), p(0.20, -0.38)], st);
            painter.line_segment([p(0.20, -0.38), p(0.62, -0.38)], st);
            painter.line_segment([p(-0.30, 0.08), p(0.32, 0.08)], st);
            painter.line_segment([p(-0.30, 0.40), p(0.20, 0.40)], st);
        }
        Icon::Shield => {
            let pts = [
                p(0.0, -0.82),
                p(0.68, -0.52),
                p(0.62, 0.12),
                p(0.0, 0.82),
                p(-0.62, 0.12),
                p(-0.68, -0.52),
                p(0.0, -0.82),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([p(-0.26, 0.0), p(-0.04, 0.24)], st);
            painter.line_segment([p(-0.04, 0.24), p(0.32, -0.18)], st);
        }
        Icon::Database => {
            let top = Rect::from_min_max(p(-0.66, -0.74), p(0.66, -0.34));
            painter.rect_stroke(top, 5.0, st, egui::StrokeKind::Inside);
            painter.line_segment([p(-0.66, -0.54), p(-0.66, 0.56)], st);
            painter.line_segment([p(0.66, -0.54), p(0.66, 0.56)], st);
            painter.line_segment([p(-0.66, 0.05), p(0.66, 0.05)], st);
            painter.line_segment([p(-0.66, 0.56), p(0.66, 0.56)], st);
        }
        Icon::Search => {
            painter.circle_stroke(p(-0.14, -0.14), s * 0.27, st);
            painter.line_segment([p(0.24, 0.24), p(0.76, 0.76)], st);
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.21, st);
            for (dx, dy) in [
                (0.0, -1.0),
                (0.0, 1.0),
                (-1.0, 0.0),
                (1.0, 0.0),
                (-0.7, -0.7),
                (0.7, -0.7),
                (-0.7, 0.7),
                (0.7, 0.7),
            ] {
                painter.line_segment([p(dx * 0.58, dy * 0.58), p(dx * 0.84, dy * 0.84)], st);
            }
        }
        Icon::Moon => {
            painter.circle_stroke(c, s * 0.34, st);
            painter.circle_filled(p(0.26, -0.22), s * 0.22, Color32::TRANSPARENT);
            painter.line_segment([p(0.05, -0.52), p(-0.12, 0.0)], st);
            painter.line_segment([p(-0.12, 0.0), p(0.24, 0.42)], st);
        }
        Icon::FolderOpen => {
            let pts = [
                p(-0.78, -0.58),
                p(-0.15, -0.58),
                p(0.04, -0.34),
                p(0.78, -0.34),
                p(0.78, 0.62),
                p(-0.78, 0.62),
                p(-0.78, -0.58),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
        }
        Icon::Download => {
            painter.line_segment([p(0.0, -0.72), p(0.0, 0.34)], st);
            painter.line_segment([p(-0.38, -0.04), p(0.0, 0.36)], st);
            painter.line_segment([p(0.38, -0.04), p(0.0, 0.36)], st);
            painter.line_segment([p(-0.72, 0.68), p(0.72, 0.68)], st);
        }
        Icon::Inspector => {
            let box_r = Rect::from_min_max(p(-0.78, -0.68), p(0.78, 0.68));
            painter.rect_stroke(box_r, 2.0, st, egui::StrokeKind::Inside);
            painter.line_segment([p(0.24, -0.66), p(0.24, 0.66)], st);
        }
        Icon::Check => {
            painter.line_segment([p(-0.62, 0.04), p(-0.14, 0.52)], st);
            painter.line_segment([p(-0.14, 0.52), p(0.68, -0.48)], st);
        }
        Icon::Alert => {
            let pts = [p(0.0, -0.76), p(0.78, 0.68), p(-0.78, 0.68), p(0.0, -0.76)];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([p(0.0, -0.22), p(0.0, 0.22)], st);
            painter.circle_filled(p(0.0, 0.45), 1.2, color);
        }
        Icon::Error => {
            painter.circle_stroke(c, s * 0.38, st);
            painter.line_segment([p(-0.34, -0.34), p(0.34, 0.34)], st);
            painter.line_segment([p(0.34, -0.34), p(-0.34, 0.34)], st);
        }
    }
}

/// Aloca um pequeno retângulo inline e pinta o ícone vetorial.
pub fn draw_inline(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint(ui.painter(), rect, icon, color);
}
