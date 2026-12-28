//! Tokens visuais e componentes nativos do `calculo-rs`.
//!
//! Princípios (impeccable/operate + craft-floor + ux-writing):
//! - Tema claro como padrão (uso diurno em gabinetes, escritórios e leitura de demonstrativos),
//!   com tema escuro equilibrado em 1 clique.
//! - Hierarquia limpa: bordas sutis de 1px, superfícies em 2 níveis (sem cartões aninhados).
//! - Contraste >= 4,5:1 em ambos os temas; fontes nativas do Windows (Segoe UI + Cascadia Mono).
//! - Zero layout-shift no hover; zero emojis estruturais.
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Layout, Margin, RichText, Stroke, TextStyle, Ui, Vec2, Visuals,
};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Light,
    Dark,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_surface: Color32,
    pub bg_subtle: Color32,
    pub bg_table_header: Color32,
    pub bg_table_stripe: Color32,
    pub bg_table_total: Color32,
    pub bg_hover: Color32,
    pub bg_selected: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub fg_primary: Color32,
    pub fg_secondary: Color32,
    pub fg_muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub accent_soft: Color32,
    pub ok: Color32,
    pub ok_soft: Color32,
    pub warn: Color32,
    pub warn_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub info: Color32,
    pub info_soft: Color32,
}

impl Palette {
    /// Tema claro padrão — leitura confortável de cálculos e demonstrativos (inspirado na clareza tabular do PJe-Calc).
    pub const fn light() -> Self {
        Self {
            dark: false,
            bg_canvas: Color32::from_rgb(245, 247, 250), // #F5F7FA
            bg_sidebar: Color32::from_rgb(238, 242, 247), // #EEF2F7
            bg_surface: Color32::from_rgb(255, 255, 255), // #FFFFFF
            bg_subtle: Color32::from_rgb(244, 247, 251), // #F4F7FB
            bg_table_header: Color32::from_rgb(221, 231, 243), // #DDE7F3 (cabeçalho de tabela destacado)
            bg_table_stripe: Color32::from_rgb(249, 251, 253), // #F9FBFD
            bg_table_total: Color32::from_rgb(235, 241, 248),  // #EBF1F8 (subtotal nítido)
            bg_hover: Color32::from_rgb(225, 234, 245),        // #E1EAF5
            bg_selected: Color32::from_rgb(220, 245, 236),     // #DCF5EC
            border: Color32::from_rgb(214, 224, 236),          // #D6E0EC
            border_strong: Color32::from_rgb(154, 173, 196), // #9AADC4 (regras fortes de subtotal)
            fg_primary: Color32::from_rgb(15, 23, 42),       // #0F172A (>16:1)
            fg_secondary: Color32::from_rgb(45, 62, 85),     // #2D3E55 (>10:1)
            fg_muted: Color32::from_rgb(82, 98, 118),        // #526276 (>6:1)
            accent: Color32::from_rgb(5, 130, 95),           // #05825F
            on_accent: Color32::from_rgb(255, 255, 255),     // #FFFFFF (>4.7:1)
            accent_soft: Color32::from_rgb(224, 245, 237),
            ok: Color32::from_rgb(4, 120, 87), // #047857
            ok_soft: Color32::from_rgb(226, 247, 238),
            warn: Color32::from_rgb(161, 78, 9), // #A14E09
            warn_soft: Color32::from_rgb(254, 243, 199),
            danger: Color32::from_rgb(185, 28, 28), // #B91C1C
            danger_soft: Color32::from_rgb(254, 226, 226),
            info: Color32::from_rgb(26, 86, 150), // #1A5696 (azul jurídico de alto contraste)
            info_soft: Color32::from_rgb(227, 239, 252),
        }
    }

    /// Tema escuro opcional para ambientes com pouca luz.
    pub const fn dark() -> Self {
        Self {
            dark: true,
            bg_canvas: Color32::from_rgb(15, 20, 30), // #0F141E
            bg_sidebar: Color32::from_rgb(19, 25, 38), // #131926
            bg_surface: Color32::from_rgb(24, 32, 48), // #182030
            bg_subtle: Color32::from_rgb(29, 39, 58), // #1D273A
            bg_table_header: Color32::from_rgb(36, 50, 76), // #24324C
            bg_table_stripe: Color32::from_rgb(27, 36, 54), // #1B2436
            bg_table_total: Color32::from_rgb(33, 46, 70), // #212E46
            bg_hover: Color32::from_rgb(40, 52, 76),  // #28344C
            bg_selected: Color32::from_rgb(18, 56, 48), // #123830
            border: Color32::from_rgb(48, 62, 88),    // #303E58
            border_strong: Color32::from_rgb(82, 102, 140), // #52668C
            fg_primary: Color32::from_rgb(241, 245, 249), // #F1F5F9 (>14:1)
            fg_secondary: Color32::from_rgb(203, 213, 225), // #CBD5E1 (>10:1)
            fg_muted: Color32::from_rgb(148, 163, 184), // #94A3B8 (>6:1)
            accent: Color32::from_rgb(16, 185, 129),  // #10B981
            on_accent: Color32::from_rgb(5, 46, 34),  // #052E22 (>7:1)
            accent_soft: Color32::from_rgb(16, 52, 44),
            ok: Color32::from_rgb(52, 211, 153),
            ok_soft: Color32::from_rgb(15, 49, 40),
            warn: Color32::from_rgb(251, 191, 36),
            warn_soft: Color32::from_rgb(56, 41, 14),
            danger: Color32::from_rgb(248, 113, 113),
            danger_soft: Color32::from_rgb(60, 22, 28),
            info: Color32::from_rgb(96, 165, 250),
            info_soft: Color32::from_rgb(19, 44, 72),
        }
    }

    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }
}

pub fn configurar_fontes(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let carregar = |caminhos: &[&str]| -> Option<Vec<u8>> {
        for p in caminhos {
            if let Ok(bytes) = std::fs::read(p) {
                return Some(bytes);
            }
        }
        None
    };

    if let Some(bytes) = carregar(&[
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\calibri.ttf",
    ]) {
        fonts
            .font_data
            .insert("ui_sans".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "ui_sans".to_owned());
    }

    if let Some(bytes) = carregar(&[
        r"C:\Windows\Fonts\CascadiaMono.ttf",
        r"C:\Windows\Fonts\consola.ttf",
    ]) {
        fonts
            .font_data
            .insert("ui_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "ui_mono".to_owned());
    }

    ctx.set_fonts(fonts);
}

pub fn aplicar_tema(ctx: &egui::Context, p: Palette) {
    let mut visuals = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.bg_surface;
    visuals.extreme_bg_color = p.bg_surface;
    visuals.faint_bg_color = p.bg_subtle;
    visuals.override_text_color = Some(p.fg_primary);
    visuals.window_stroke = Stroke::new(1.0, p.border_strong);
    visuals.window_corner_radius = CornerRadius::same(10);

    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.2, p.accent);

    visuals.widgets.noninteractive.bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.fg_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = p.bg_surface;
    visuals.widgets.inactive.weak_bg_fill = p.bg_subtle;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border_strong);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.fg_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = p.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = p.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.fg_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.bg_selected;
    visuals.widgets.active.weak_bg_fill = p.bg_selected;
    visuals.widgets.active.bg_stroke = Stroke::new(1.4, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.fg_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = p.bg_hover;
    visuals.widgets.open.weak_bg_fill = p.bg_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.2, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, p.fg_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(6);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.window_margin = Margin::same(16);
    style.spacing.interact_size.y = 28.0;
    style.spacing.scroll.bar_width = 7.0;
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(18.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.5, FontFamily::Monospace),
    );
    ctx.set_global_style(style);
}

/// Superfície principal de seção (borda sutil de 1px, sem sombra difusa).
pub fn section_frame(p: Palette) -> Frame {
    Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(18, 16))
}

/// Faixa destacada interna (sem borda duplicada pesada) para formulários temporários e memórias abertas.
pub fn inline_panel(p: Palette) -> Frame {
    Frame::new()
        .fill(p.bg_subtle)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(14, 12))
}

pub fn primary_button(ui: &mut Ui, p: Palette, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(p.on_accent).strong().size(13.0))
        .fill(p.accent)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn secondary_button(ui: &mut Ui, p: Palette, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(p.fg_primary).size(13.0))
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_strong))
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn subtle_button(ui: &mut Ui, p: Palette, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(p.fg_secondary).size(12.5))
        .fill(p.bg_subtle)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn danger_button(ui: &mut Ui, p: Palette, label: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).color(p.danger).size(12.0))
        .fill(p.danger_soft)
        .stroke(Stroke::new(1.0, p.danger.gamma_multiply(0.4)))
        .corner_radius(CornerRadius::same(5))
        .min_size(Vec2::new(0.0, 24.0));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Clone, Copy)]
pub enum BadgeTone {
    Ok,
    Warn,
    Danger,
    Info,
    Neutral,
}

pub fn badge(ui: &mut Ui, p: Palette, text: &str, tone: BadgeTone) {
    let (bg, fg) = match tone {
        BadgeTone::Ok => (p.ok_soft, p.ok),
        BadgeTone::Warn => (p.warn_soft, p.warn),
        BadgeTone::Danger => (p.danger_soft, p.danger),
        BadgeTone::Info => (p.info_soft, p.info),
        BadgeTone::Neutral => (p.bg_subtle, p.fg_muted),
    };
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.3)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(11.5).strong());
        });
}

/// Célula de largura estritamente travada (`min_width == max_width`):
/// impede deriva de colunas alinhadas à direita e garante zero sobreposição em qualquer DPI.
pub fn col_box(ui: &mut Ui, width: f32, right_align: bool, add_contents: impl FnOnce(&mut Ui)) {
    let w = width.max(20.0);
    let layout = if right_align {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center).with_main_wrap(true)
    };
    ui.allocate_ui_with_layout(Vec2::new(w, 0.0), layout, |ui| {
        ui.set_min_width(w);
        ui.set_max_width(w);
        add_contents(ui);
    });
}

/// Contêiner de tabela com borda externa de 1px estilo demonstrativo PJe-Calc
/// e `item_spacing.y = 0` para unir as linhas sem lacunas verticais.
pub fn table_box(ui: &mut Ui, p: Palette, add_contents: impl FnOnce(&mut Ui)) {
    let resp = Frame::new()
        .fill(p.bg_surface)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(1))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add_contents(ui);
        });
    ui.painter().rect_stroke(
        resp.response.rect,
        CornerRadius::same(6),
        Stroke::new(1.0, p.border_strong),
        egui::StrokeKind::Inside,
    );
}

/// Faixa horizontal dentro de uma tabela com preenchimento e divisórias superior/inferior opcionais.
pub fn table_band_ex(
    ui: &mut Ui,
    fill: Color32,
    top_border: Option<Stroke>,
    bottom_border: Option<Stroke>,
    pad_y: i8,
    add_contents: impl FnOnce(&mut Ui),
) -> egui::Response {
    let inner_res = Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(10, pad_y))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().interact_size.y = 17.0;
            add_contents(ui);
        });
    let r = inner_res.response.rect;
    if let Some(stroke) = top_border {
        ui.painter().line_segment(
            [
                egui::Pos2::new(r.min.x, r.min.y),
                egui::Pos2::new(r.max.x, r.min.y),
            ],
            stroke,
        );
    }
    if let Some(stroke) = bottom_border {
        ui.painter().line_segment(
            [
                egui::Pos2::new(r.min.x, r.max.y),
                egui::Pos2::new(r.max.x, r.max.y),
            ],
            stroke,
        );
    }
    inner_res.response
}

/// Faixa horizontal dentro de uma tabela com preenchimento e divisória inferior de 1px.
pub fn table_band(
    ui: &mut Ui,
    p: Palette,
    fill: Color32,
    bottom_border: bool,
    pad_y: i8,
    add_contents: impl FnOnce(&mut Ui),
) -> egui::Response {
    table_band_ex(
        ui,
        fill,
        None,
        bottom_border.then(|| Stroke::new(1.0, p.border)),
        pad_y,
        add_contents,
    )
}

/// Chevron vetorial nativo (sem depender de glifos Unicode ausentes em fontes do Windows).
pub fn paint_chevron(ui: &mut Ui, expanded: bool, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 14.0), egui::Sense::hover());
    let c = egui::Pos2::new(rect.center().x, rect.center().y + 1.0);
    let pts = if expanded {
        vec![
            egui::Pos2::new(c.x - 3.6, c.y - 1.8),
            egui::Pos2::new(c.x + 3.6, c.y - 1.8),
            egui::Pos2::new(c.x, c.y + 2.6),
        ]
    } else {
        vec![
            egui::Pos2::new(c.x - 1.8, c.y - 3.6),
            egui::Pos2::new(c.x + 3.0, c.y),
            egui::Pos2::new(c.x - 1.8, c.y + 3.6),
        ]
    };
    ui.painter()
        .add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Bloco de total resumido (altura uniforme e fonte adaptável para nomes longos de arquivo).
pub fn metric_box(
    ui: &mut Ui,
    p: Palette,
    titulo: &str,
    valor: &str,
    detalhe: &str,
    destaque: Option<Color32>,
) {
    let border_col = destaque.map_or(p.border, |c| c.gamma_multiply(0.5));
    let val_size = if valor.len() > 22 {
        13.5
    } else if valor.len() > 15 {
        16.0
    } else {
        20.0
    };
    Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, border_col))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(84.0);
            ui.add(egui::Label::new(RichText::new(titulo).color(p.fg_muted).size(12.0)).wrap());
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(valor)
                        .font(FontId::new(val_size, FontFamily::Monospace))
                        .color(destaque.unwrap_or(p.fg_primary))
                        .strong(),
                )
                .truncate(),
            );
            if !detalhe.is_empty() {
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(RichText::new(detalhe).color(p.fg_muted).size(11.5)).wrap(),
                );
            }
        });
}

pub fn notice_bar(ui: &mut Ui, p: Palette, tone: BadgeTone, titulo: &str, mensagem: &str) {
    let (bg, fg) = match tone {
        BadgeTone::Ok => (p.ok_soft, p.ok),
        BadgeTone::Warn => (p.warn_soft, p.warn),
        BadgeTone::Danger => (p.danger_soft, p.danger),
        BadgeTone::Info | BadgeTone::Neutral => (p.info_soft, p.info),
    };
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.4)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(titulo).color(fg).strong().size(12.5));
                ui.label(RichText::new(mensagem).color(p.fg_primary).size(12.5));
            });
        });
}

/// Linha chave-valor com larguras travadas contra sobreposição e deriva horizontal.
pub fn kv_row(ui: &mut Ui, p: Palette, label: &str, value: &str, value_color: Color32, bold: bool) {
    let total_w = ui.available_width().max(220.0);
    let val_w = 132.0_f32.min(total_w * 0.42);
    let lbl_w = (total_w - val_w - 8.0).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        col_box(ui, lbl_w, false, |ui| {
            let mut rt = RichText::new(label).size(13.0).color(if bold {
                p.fg_primary
            } else {
                p.fg_secondary
            });
            if bold {
                rt = rt.strong();
            }
            ui.add(egui::Label::new(rt).wrap());
        });
        col_box(ui, val_w, true, |ui| {
            let mut rt = RichText::new(value)
                .monospace()
                .size(13.0)
                .color(value_color);
            if bold {
                rt = rt.strong();
            }
            ui.label(rt);
        });
    });
}

/// Formata número decimal em moeda brasileira tabular (`R$ 10.270,00`), sem passar por `f64`.
pub fn format_brl(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return "R$ 0,00".into();
    }
    let (neg, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let (int_part, dec_part) = match body.split_once('.') {
        Some((i, d)) => (i, d),
        None => (body, "00"),
    };
    if !int_part.bytes().all(|b| b.is_ascii_digit())
        || !dec_part.bytes().all(|b| b.is_ascii_digit())
    {
        return s.to_owned();
    }
    let dec = match dec_part.len() {
        0 => "00".to_owned(),
        1 => format!("{dec_part}0"),
        2 => dec_part.to_owned(),
        _ => dec_part[..2].to_owned(),
    };
    let mut rev_int = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (idx, ch) in int_part.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            rev_int.push('.');
        }
        rev_int.push(ch);
    }
    let grouped: String = rev_int.chars().rev().collect();
    if neg {
        format!("-R$ {grouped},{dec}")
    } else {
        format!("R$ {grouped},{dec}")
    }
}

/// Ícone nativo 64x64 RGBA da janela.
pub fn icone_janela_rgba() -> egui::IconData {
    const N: usize = 64;
    let mut rgba = vec![0u8; N * N * 4];
    let rad = N as f32 * 0.22;
    let font_r = [
        "11110", "10001", "10001", "11110", "10100", "10010", "10001",
    ];
    let font_s = [
        "00100", "01111", "10100", "01110", "00101", "11110", "00100",
    ];
    let hit = |nx: f32, ny: f32| -> u8 {
        if !(0.23..=0.77).contains(&ny) {
            return 0;
        }
        let iy = ((ny - 0.23) / 0.54 * 7.0) as isize;
        if !(0..7).contains(&iy) {
            return 0;
        }
        if (0.16..=0.48).contains(&nx) {
            let ix = ((nx - 0.16) / 0.32 * 5.0) as isize;
            if (0..5).contains(&ix) && font_r[iy as usize].as_bytes()[ix as usize] == b'1' {
                return 1;
            }
        }
        if (0.53..=0.85).contains(&nx) {
            let ix = ((nx - 0.53) / 0.32 * 5.0) as isize;
            if (0..5).contains(&ix) && font_s[iy as usize].as_bytes()[ix as usize] == b'1' {
                return 2;
            }
        }
        0
    };

    for y in 0..N {
        for x in 0..N {
            let cx = (x as f32 + 0.5 - N as f32 / 2.0).abs() - (N as f32 / 2.0 - rad - 0.5);
            let cy = (y as f32 + 0.5 - N as f32 / 2.0).abs() - (N as f32 / 2.0 - rad - 0.5);
            let dist = cx.max(0.0).hypot(cy.max(0.0)) + cx.max(cy).min(0.0) - rad;
            let alpha = (0.5 - dist).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            let t = (x + y) as f32 / (2.0 * N as f32);
            let mut r = 15.0;
            let mut g = 28.0 * (1.0 - t) + 118.0 * t;
            let mut b = 58.0 * (1.0 - t) + 110.0 * t;
            let mut hw = 0.0;
            let mut ha = 0.0;
            for sy in [-0.33f32, 0.0, 0.33] {
                for sx in [-0.33f32, 0.0, 0.33] {
                    match hit(
                        (x as f32 + 0.5 + sx) / N as f32,
                        (y as f32 + 0.5 + sy) / N as f32,
                    ) {
                        1 => hw += 1.0,
                        2 => ha += 1.0,
                        _ => {}
                    }
                }
            }
            if hw > 0.0 {
                let f = hw / 9.0;
                r = r * (1.0 - f) + 248.0 * f;
                g = g * (1.0 - f) + 250.0 * f;
                b = b * (1.0 - f) + 252.0 * f;
            } else if ha > 0.0 {
                let f = ha / 9.0;
                r = r * (1.0 - f) + 110.0 * f;
                g = g * (1.0 - f) + 231.0 * f;
                b = b * (1.0 - f) + 183.0 * f;
            }
            let i = (y * N + x) * 4;
            rgba[i] = r as u8;
            rgba[i + 1] = g as u8;
            rgba[i + 2] = b as u8;
            rgba[i + 3] = (alpha * 255.0) as u8;
        }
    }
    egui::IconData {
        rgba,
        width: N as u32,
        height: N as u32,
    }
}
