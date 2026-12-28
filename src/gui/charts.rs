//! Gráficos vetoriais nativos sem sobreposição de texto (larguras explícitas e células isoladas).
use crate::gui::theme::{Palette, col_box, format_brl};
use eframe::egui::{self, Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use serde_json::Value;

/// Curva vetorial interativa de acumulação de índices com crosshair sob o cursor.
pub fn index_curve_chart(ui: &mut egui::Ui, p: Palette, serie: &[Value]) {
    let pts_data: Vec<(&str, &str, f64, &str)> = serie
        .iter()
        .filter_map(|it| {
            let lbl = it["competencia"].as_str().or_else(|| it["data"].as_str())?;
            let fat_str = it["fator"].as_str()?;
            let fat: f64 = fat_str.parse().ok()?;
            let taxa = it["taxa_percentual"].as_str().unwrap_or("—");
            Some((lbl, fat_str, fat, taxa))
        })
        .collect();

    if pts_data.len() < 2 {
        return;
    }

    let min_v = pts_data.iter().map(|x| x.2).fold(f64::INFINITY, f64::min);
    let max_v = pts_data
        .iter()
        .map(|x| x.2)
        .fold(f64::NEG_INFINITY, f64::max);
    let span = (max_v - min_v).max(1e-9);

    let w = ui.available_width().max(260.0);
    let h = 156.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(6), p.bg_subtle);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );

    let plot = Rect::from_min_max(
        Pos2::new(rect.min.x + 62.0, rect.min.y + 18.0),
        Pos2::new(rect.max.x - 16.0, rect.max.y - 24.0),
    );
    if plot.width() <= 20.0 || plot.height() <= 20.0 {
        return;
    }

    for k in 0..=2 {
        let frac = k as f32 / 2.0;
        let y = plot.max.y - frac * plot.height();
        painter.line_segment(
            [Pos2::new(plot.min.x, y), Pos2::new(plot.max.x, y)],
            Stroke::new(1.0, p.border.gamma_multiply(0.75)),
        );
        let val = min_v + (frac as f64) * span;
        painter.text(
            Pos2::new(plot.min.x - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{val:.4}"),
            FontId::monospace(10.5),
            p.fg_muted,
        );
    }

    let n = pts_data.len();
    let coords: Vec<Pos2> = pts_data
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let x = plot.min.x + (i as f32 / (n - 1) as f32) * plot.width();
            let y = plot.max.y - ((d.2 - min_v) / span) as f32 * plot.height();
            Pos2::new(x, y)
        })
        .collect();

    let area_col = p.accent.gamma_multiply(0.12);
    for w2 in coords.windows(2) {
        let mid_y = (w2[0].y + w2[1].y) * 0.5;
        let strip = Rect::from_min_max(Pos2::new(w2[0].x, mid_y), Pos2::new(w2[1].x, plot.max.y));
        painter.rect_filled(strip, 0.0, area_col);
    }
    for w2 in coords.windows(2) {
        painter.line_segment([w2[0], w2[1]], Stroke::new(2.0, p.accent));
    }

    painter.text(
        Pos2::new(plot.min.x, plot.max.y + 12.0),
        Align2::LEFT_CENTER,
        pts_data.first().unwrap().0,
        FontId::monospace(10.5),
        p.fg_muted,
    );
    painter.text(
        Pos2::new(plot.max.x, plot.max.y + 12.0),
        Align2::RIGHT_CENTER,
        pts_data.last().unwrap().0,
        FontId::monospace(10.5),
        p.fg_muted,
    );

    if let Some(pos) = resp.hover_pos()
        && plot.contains(pos)
    {
        let rel = ((pos.x - plot.min.x) / plot.width()).clamp(0.0, 1.0);
        let idx = ((rel * (n - 1) as f32).round() as usize).min(n - 1);
        let pt = coords[idx];
        let (lbl, fat_str, _, taxa) = pts_data[idx];
        painter.line_segment(
            [Pos2::new(pt.x, plot.min.y), Pos2::new(pt.x, plot.max.y)],
            Stroke::new(1.0, p.accent),
        );
        painter.circle_filled(pt, 4.0, p.accent);

        let tip_txt = format!("{lbl}  |  Fator {fat_str}  |  Taxa {taxa}%");
        let tip_w = 250.0_f32.min(plot.width() - 8.0);
        let tip_x = pt.x.clamp(
            plot.min.x + tip_w * 0.5 + 2.0,
            plot.max.x - tip_w * 0.5 - 2.0,
        );
        let tip_rect =
            Rect::from_center_size(Pos2::new(tip_x, plot.min.y + 12.0), Vec2::new(tip_w, 22.0));
        painter.rect_filled(tip_rect, CornerRadius::same(4), p.bg_surface);
        painter.rect_stroke(
            tip_rect,
            CornerRadius::same(4),
            Stroke::new(1.0, p.accent),
            egui::StrokeKind::Inside,
        );
        painter.text(
            tip_rect.center(),
            Align2::CENTER_CENTER,
            tip_txt,
            FontId::monospace(10.5),
            p.fg_primary,
        );
    }
}

/// Linha do tempo do contrato em 4 blocos com margem segura contra sobreposição.
pub fn contract_timeline(
    ui: &mut egui::Ui,
    p: Palette,
    admissao: &str,
    demissao: &str,
    fim_proj: &str,
    ajuizamento: &str,
    dias_aviso: Option<u64>,
) {
    let aviso_lbl = match dias_aviso {
        Some(d) => format!("Projeção (+{d} dias)"),
        None => "Projeção do aviso".into(),
    };
    let marcos = [
        ("Admissão", admissao, p.accent),
        (
            "Demissão",
            if demissao.is_empty() {
                "Em curso"
            } else {
                demissao
            },
            p.accent,
        ),
        (
            aviso_lbl.as_str(),
            if fim_proj.is_empty() { "—" } else { fim_proj },
            p.info,
        ),
        ("Ajuizamento", ajuizamento, p.warn),
    ];

    egui::Frame::new()
        .fill(p.bg_subtle)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.columns(4, |cols| {
                for (col, (tit, dt, dot_col)) in cols.iter_mut().zip(marcos) {
                    col.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(dot.center(), 4.0, dot_col);
                            ui.label(egui::RichText::new(tit).size(11.5).color(p.fg_muted));
                        });
                        ui.label(
                            egui::RichText::new(dt)
                                .monospace()
                                .strong()
                                .size(13.0)
                                .color(p.fg_primary),
                        );
                    });
                }
            });
        });
}

/// Faixas progressivas de INSS em linhas estruturadas sem sobreposição.
pub fn inss_brackets_chart(ui: &mut egui::Ui, p: Palette, parcelas: &[Value]) {
    if parcelas.is_empty() {
        return;
    }
    let w = ui.available_width().max(240.0);
    let left_w = 72.0;
    let right_w = 156.0;
    let bar_w = (w - left_w - right_w - 20.0).max(40.0);

    for item in parcelas {
        let pct = item["percentual"].as_str().unwrap_or("0");
        let base = item["base"].as_str().unwrap_or("0");
        let contrib = item["contribuicao"].as_str().unwrap_or("0");
        let pct_f: f32 = pct.parse().unwrap_or(0.0);

        ui.horizontal(|ui| {
            col_box(ui, left_w, false, |ui| {
                ui.label(
                    egui::RichText::new(format!("{pct}%"))
                        .monospace()
                        .strong()
                        .color(p.fg_secondary)
                        .size(12.0),
                );
            });
            let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 8.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(3), p.bg_subtle);
            let fill_w = (bar_w * (pct_f / 14.0).clamp(0.08, 1.0)).min(bar_w);
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height())),
                CornerRadius::same(3),
                p.info,
            );
            col_box(ui, right_w, true, |ui| {
                ui.label(
                    egui::RichText::new(format!("{} -> {}", format_brl(base), format_brl(contrib)))
                        .monospace()
                        .color(p.fg_primary)
                        .size(11.5),
                );
            });
        });
    }
}
