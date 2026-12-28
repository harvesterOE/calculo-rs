//! Interface gráfica 100% nativa em Rust (`eframe` + `egui 0.38`) — zero navegador,
//! zero Microsoft Edge e zero WebView2.
//!
//! Layout limpo em 2 painéis (barra lateral de navegação + área principal ampla), com tema claro
//! padrão para leitura confortável de cálculos, diálogos nativos Windows e arrastar-e-soltar `.pjc`.
pub mod charts;
pub mod history;
pub mod icons;
pub mod state;
pub mod theme;
pub mod views;

use crate::{
    api::{Contexto, VERSAO},
    autoupdate,
    gui::{
        icons::Icon,
        state::{AppState, UpdateStatus, VerbaModo, View},
        theme::{Palette, ThemeMode, primary_button, secondary_button, subtle_button},
    },
};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Key, Layout, Margin, Modifiers, Order,
    Panel, RichText, Stroke, TextEdit, Vec2, ViewportBuilder,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Default, Clone)]
pub struct OpcoesInicioGui {
    pub verba_modo: Option<VerbaModo>,
    pub dia_fechamento: Option<u8>,
    pub jornada_inicio: Option<String>,
    pub jornada_fim: Option<String>,
    pub abrir_regras_jornada: bool,
    pub terceiro_turno: bool,
    pub capturar_png: Option<PathBuf>,
    pub scroll_y: Option<f32>,
}

pub fn executar(
    ctx: Contexto,
    pjc_inicial: Option<&Path>,
    view_inicial: Option<View>,
    theme_inicial: Option<ThemeMode>,
) -> Result<(), String> {
    executar_com_opcoes(
        ctx,
        pjc_inicial,
        view_inicial,
        theme_inicial,
        OpcoesInicioGui::default(),
    )
}

pub fn executar_com_opcoes(
    ctx: Contexto,
    pjc_inicial: Option<&Path>,
    view_inicial: Option<View>,
    theme_inicial: Option<ThemeMode>,
    opcoes_ui: OpcoesInicioGui,
) -> Result<(), String> {
    let mut viewport = ViewportBuilder::default()
        .with_title("calculo-rs — Cálculos Trabalhistas")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([860.0, 540.0])
        .with_icon(theme::icone_janela_rgba())
        .with_drag_and_drop(true);
    if opcoes_ui.capturar_png.is_some() {
        viewport = viewport.with_active(false);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let inicial_owned = pjc_inicial.map(Path::to_path_buf);
    eframe::run_native(
        "calculo-rs",
        options,
        Box::new(move |cc| {
            theme::configurar_fontes(&cc.egui_ctx);
            let mut app =
                NativeApp::new(ctx, inicial_owned.as_deref(), view_inicial, theme_inicial);
            if let Some(m) = opcoes_ui.verba_modo {
                app.state.verba_modo = m;
            }
            if let Some(ini) = &opcoes_ui.jornada_inicio {
                app.state.jornada.inicio = ini.clone();
            }
            if let Some(fim) = &opcoes_ui.jornada_fim {
                app.state.jornada.fim = fim.clone();
            }
            if let Some(df) = opcoes_ui.dia_fechamento {
                app.state.set_dia_fechamento_jornada(df);
            }
            if opcoes_ui.jornada_inicio.is_some() || opcoes_ui.jornada_fim.is_some() {
                app.state.gerar_grade_jornada(true, true);
            }
            if opcoes_ui.abrir_regras_jornada {
                app.state.jornada.mostrar_regras_avancadas = true;
            }
            if opcoes_ui.terceiro_turno {
                app.state.jornada.mostrar_terceiro_turno = true;
            }
            app.state.initial_scroll_y = opcoes_ui.scroll_y;
            app.capture_path = opcoes_ui.capturar_png.clone();
            if opcoes_ui.capturar_png.is_none()
                && std::env::var("CALCULO_RS_SEM_AUTOUPDATE").is_err()
            {
                app.state.iniciar_verificacao_atualizacao(true);
            }
            theme::aplicar_tema(&cc.egui_ctx, Palette::for_mode(app.state.theme));
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| format!("Falha ao iniciar interface nativa: {e}"))
}

struct NativeApp {
    state: AppState,
    applied_theme: ThemeMode,
    capture_path: Option<PathBuf>,
    capture_frames: u8,
    capture_sent: bool,
}

impl NativeApp {
    fn new(
        ctx: Contexto,
        pjc_inicial: Option<&Path>,
        view_inicial: Option<View>,
        theme_inicial: Option<ThemeMode>,
    ) -> Self {
        let state = AppState::new(ctx, pjc_inicial, view_inicial, theme_inicial);
        let applied_theme = state.theme;
        Self {
            state,
            applied_theme,
            capture_path: None,
            capture_frames: 0,
            capture_sent: false,
        }
    }

    fn handle_shortcuts_and_drop(&mut self, ctx: &egui::Context) {
        let mut open_pjc = false;
        let mut import_calc = false;
        let mut save_pjc = false;
        let mut save_pdf = false;
        let mut do_undo = false;
        let mut do_redo = false;
        let mut recalc = false;
        let mut toggle_palette = false;
        let mut close_palette = false;
        let typing = ctx.egui_wants_keyboard_input();

        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::COMMAND, Key::K) {
                toggle_palette = true;
            }
            if i.consume_key(Modifiers::COMMAND, Key::O) {
                open_pjc = true;
            }
            if i.consume_key(Modifiers::COMMAND, Key::I) {
                import_calc = true;
            }
            if i.consume_key(Modifiers::COMMAND, Key::E) {
                save_pjc = true;
            }
            if i.consume_key(Modifiers::COMMAND, Key::P) {
                save_pdf = true;
            }
            if !typing && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
                do_redo = true;
            } else if !typing && i.consume_key(Modifiers::COMMAND, Key::Z) {
                do_undo = true;
            }
            if !typing && i.consume_key(Modifiers::COMMAND, Key::Y) {
                do_redo = true;
            }
            if i.consume_key(Modifiers::NONE, Key::F5) {
                recalc = true;
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                close_palette = true;
            }
        });

        if toggle_palette {
            self.state.show_cmd_palette = !self.state.show_cmd_palette;
            self.state.cmd_query.clear();
        }
        if close_palette {
            self.state.show_cmd_palette = false;
            self.state.show_pjc_checklist = false;
            self.state.show_update_modal = false;
        }
        if do_undo {
            self.state.undo();
        }
        if do_redo {
            self.state.redo();
        }
        if open_pjc {
            self.state.dialog_abrir_pjc();
        }
        if import_calc {
            self.state.dialog_importar_calculo();
        }
        if save_pjc {
            self.state.dialog_salvar_pjc();
        }
        if save_pdf {
            self.state.dialog_salvar_pdf();
        }
        if recalc {
            self.state.recalc_pipeline(false);
        }

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path();
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let nome = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("calculo")
                .to_owned();
            if ext == "pjc" {
                match fs::read(path) {
                    Ok(bytes) => {
                        if self.state.view == View::AuditarPjc {
                            self.state.load_pjc_bytes(bytes, nome);
                        } else {
                            self.state.import_bytes_to_workspace(&bytes, &nome);
                        }
                    }
                    Err(e) => self
                        .state
                        .notify(format!("Não foi possível ler o .pjc: {e}"), true),
                }
            } else if matches!(ext.as_str(), "json" | "csv" | "tsv" | "txt") {
                match fs::read(path) {
                    Ok(bytes) => self.state.import_bytes_to_workspace(&bytes, &nome),
                    Err(e) => self
                        .state
                        .notify(format!("Não foi possível abrir o arquivo: {e}"), true),
                }
            } else {
                self.state
                    .notify("Solte um arquivo .pjc, .json ou .csv para importar.", true);
            }
        }
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui, p: Palette) {
        Panel::top("top_toolbar")
            .exact_size(46.0)
            .frame(
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::symmetric(14, 7)),
            )
            .show(ui, |ui| {
                let total_w = ui.available_width().max(520.0);
                let right_w = 370.0_f32.min(total_w * 0.56);
                let left_w = (total_w - right_w - 8.0).max(160.0);

                ui.horizontal_centered(|ui| {
                    // Esquerda com largura travada (nunca colide com os botões da direita)
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_w, 30.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_width(left_w);
                            ui.set_max_width(left_w);
                            let (mark, _) =
                                ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                            ui.painter()
                                .rect_filled(mark, CornerRadius::same(5), p.accent);
                            ui.painter().text(
                                mark.center(),
                                Align2::CENTER_CENTER,
                                "R$",
                                egui::FontId::monospace(11.5),
                                p.on_accent,
                            );
                            ui.label(
                                RichText::new("calculo-rs")
                                    .strong()
                                    .size(14.5)
                                    .color(p.fg_primary),
                            );
                            let ctx_txt = if !self.state.numero_cnj.trim().is_empty() {
                                format!("·  {}", self.state.numero_cnj.trim())
                            } else if !self.state.reclamante.trim().is_empty() {
                                format!("·  {}", self.state.reclamante.trim())
                            } else {
                                format!("·  v{VERSAO}")
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(ctx_txt).size(12.5).color(p.fg_muted),
                                )
                                .truncate(),
                            );
                        },
                    );

                    // Direita com largura travada e alinhamento rigoroso à borda direita
                    ui.allocate_ui_with_layout(
                        Vec2::new(right_w, 30.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_min_width(right_w);
                            ui.set_max_width(right_w);
                            let theme_lbl = match self.state.theme {
                                ThemeMode::Light => "Escuro",
                                ThemeMode::Dark => "Claro",
                            };
                            if subtle_button(ui, p, theme_lbl).clicked() {
                                self.state.theme = match self.state.theme {
                                    ThemeMode::Light => ThemeMode::Dark,
                                    ThemeMode::Dark => ThemeMode::Light,
                                };
                            }

                            ui.menu_button(
                                RichText::new("Mais").size(12.5).color(p.fg_secondary),
                                |ui| {
                                    if ui
                                        .add_enabled(
                                            self.state.can_undo(),
                                            egui::Button::new("Desfazer (Ctrl+Z)"),
                                        )
                                        .clicked()
                                    {
                                        self.state.undo();
                                        ui.close();
                                    }
                                    if ui
                                        .add_enabled(
                                            self.state.can_redo(),
                                            egui::Button::new("Refazer (Ctrl+Y)"),
                                        )
                                        .clicked()
                                    {
                                        self.state.redo();
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Exportar PDF (Ctrl+P)").clicked() {
                                        self.state.dialog_salvar_pdf();
                                        ui.close();
                                    }
                                    if ui
                                        .button("Falência / RJ — exportar 2 cálculos...")
                                        .clicked()
                                    {
                                        self.state.falencia_ativo = true;
                                        self.state.view = View::CorrecaoJuros;
                                        self.state.run_falencia_comparativo(true);
                                        ui.close();
                                    }
                                    if ui.button("Salvar relatório HTML").clicked() {
                                        self.state.dialog_salvar_relatorio();
                                        ui.close();
                                    }
                                    if ui.button("Exportar planilha CSV").clicked() {
                                        self.state.dialog_salvar_csv();
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Salvar projeto (.json)").clicked() {
                                        self.state.dialog_salvar_json();
                                        ui.close();
                                    }
                                    if ui.button("Auditar .pjc sem editar (Ctrl+O)").clicked() {
                                        self.state.dialog_abrir_pjc();
                                        ui.close();
                                    }
                                    ui.separator();
                                    let lbl_update = match &self.state.update_status {
                                        UpdateStatus::Disponivel(i) => {
                                            format!("Atualizar para v{}...", i.versao_remota)
                                        }
                                        UpdateStatus::Verificando => {
                                            "Verificando atualizações...".into()
                                        }
                                        _ => "Verificar atualizações...".into(),
                                    };
                                    if ui.button(lbl_update).clicked() {
                                        self.state.show_update_modal = true;
                                        if matches!(
                                            self.state.update_status,
                                            UpdateStatus::Ocioso
                                                | UpdateStatus::Atualizado(_)
                                                | UpdateStatus::Erro(_)
                                        ) {
                                            self.state.iniciar_verificacao_atualizacao(false);
                                        }
                                        ui.close();
                                    }
                                    if ui.button("Buscar comandos (Ctrl+K)").clicked() {
                                        self.state.show_cmd_palette = true;
                                        self.state.cmd_query.clear();
                                        ui.close();
                                    }
                                },
                            );

                            if primary_button(ui, p, "Exportar .pjc").clicked() {
                                self.state.dialog_salvar_pjc();
                            }

                            if secondary_button(ui, p, "Importar").clicked() {
                                self.state.dialog_importar_calculo();
                            }
                        },
                    );
                });
            });
    }

    fn render_nav_rail(&mut self, ui: &mut egui::Ui, p: Palette) {
        Panel::left("nav_rail")
            .exact_size(204.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::symmetric(10, 14)),
            )
            .show(ui, |ui| {
                let nav_group = |ui: &mut egui::Ui, titulo: &str| {
                    ui.add_space(6.0);
                    ui.label(RichText::new(titulo).size(11.5).strong().color(p.fg_muted));
                    ui.add_space(4.0);
                };

                let mut nav_item = |ui: &mut egui::Ui,
                                    view: View,
                                    icon: Icon,
                                    label: &str,
                                    count: Option<String>| {
                    let active = self.state.view == view;
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 32.0),
                        egui::Sense::click(),
                    );
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let bg = if active {
                        p.bg_selected
                    } else if resp.hovered() {
                        p.bg_hover
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                    if active {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0, p.accent.gamma_multiply(0.45)),
                            egui::StrokeKind::Inside,
                        );
                        let pill = egui::Rect::from_min_max(
                            egui::Pos2::new(rect.min.x + 1.0, rect.min.y + 5.0),
                            egui::Pos2::new(rect.min.x + 4.0, rect.max.y - 5.0),
                        );
                        ui.painter()
                            .rect_filled(pill, CornerRadius::same(2), p.accent);
                    }
                    let fg_icon = if active { p.accent } else { p.fg_muted };
                    let fg_text = if active { p.fg_primary } else { p.fg_secondary };
                    let icon_rect = egui::Rect::from_center_size(
                        egui::Pos2::new(rect.min.x + 17.0, rect.center().y),
                        Vec2::splat(14.5),
                    );
                    icons::paint(ui.painter(), icon_rect, icon, fg_icon);
                    ui.painter().text(
                        egui::Pos2::new(rect.min.x + 32.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(13.0),
                        fg_text,
                    );
                    if let Some(c) = count {
                        ui.painter().text(
                            egui::Pos2::new(rect.max.x - 10.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            c,
                            egui::FontId::monospace(11.0),
                            if active { p.accent } else { p.fg_muted },
                        );
                    }
                    if resp.clicked() {
                        self.state.view = view;
                    }
                };

                let hist_cnt = if self.state.historico.is_empty() {
                    None
                } else {
                    Some(self.state.historico.len().to_string())
                };
                nav_item(ui, View::Inicio, Icon::Home, "Início", hist_cnt);
                ui.add_space(6.0);

                nav_group(ui, "Cálculo");
                nav_item(ui, View::Resumo, Icon::Overview, "Resumo do cálculo", None);
                nav_item(
                    ui,
                    View::Contrato,
                    Icon::Calendar,
                    "1. Dados do cálculo",
                    None,
                );
                nav_item(
                    ui,
                    View::Verbas,
                    Icon::Ledger,
                    "2. Verbas",
                    Some(self.state.calc_rows.len().to_string()),
                );
                nav_item(
                    ui,
                    View::CorrecaoJuros,
                    Icon::Trend,
                    "3. Correção e juros",
                    None,
                );
                nav_item(
                    ui,
                    View::CorrecaoEncargos,
                    Icon::Scale,
                    "4. Encargos e fechamento",
                    None,
                );
                nav_item(
                    ui,
                    View::Atualizacao,
                    Icon::Refresh,
                    "5. Atualização e alvarás",
                    None,
                );

                ui.add_space(10.0);
                nav_group(ui, "Conferência e tabelas");
                nav_item(
                    ui,
                    View::AuditarPjc,
                    Icon::FilePjc,
                    "Auditar e comparar .pjc",
                    None,
                );
                nav_item(ui, View::Beneficios, Icon::Scale, "Benefícios", None);
                nav_item(
                    ui,
                    View::Jurisprudencia,
                    Icon::Shield,
                    "Jurisprudência",
                    None,
                );
                nav_item(
                    ui,
                    View::TabelasLote,
                    Icon::Database,
                    "Tabelas e lote",
                    None,
                );
            });
    }

    fn render_status_bar(&mut self, ui: &mut egui::Ui, p: Palette) {
        Panel::bottom("status_bar")
            .exact_size(26.0)
            .frame(
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::symmetric(14, 4)),
            )
            .show(ui, |ui| {
                let w = ui.available_width().max(400.0);
                let right_w = 360.0_f32.min(w * 0.52);
                let left_w = (w - right_w - 8.0).max(120.0);
                ui.horizontal_centered(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_w, 18.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_width(left_w);
                            ui.set_max_width(left_w);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "v{VERSAO} · Tabelas: {}",
                                        self.state.fonte_tabelas
                                    ))
                                    .size(11.0)
                                    .color(p.fg_muted),
                                )
                                .truncate(),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        Vec2::new(right_w, 18.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_min_width(right_w);
                            ui.set_max_width(right_w);
                            match &self.state.update_status {
                                UpdateStatus::Disponivel(info) => {
                                    let txt = format!(
                                        "Atualização v{} disponível — Instalar",
                                        info.versao_remota
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(txt)
                                                    .size(11.0)
                                                    .strong()
                                                    .color(p.accent),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.state.show_update_modal = true;
                                    }
                                }
                                UpdateStatus::Baixando { .. } => {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Baixando atualização...")
                                                    .size(11.0)
                                                    .strong()
                                                    .color(p.accent),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        self.state.show_update_modal = true;
                                    }
                                }
                                _ => {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Atualizações")
                                                    .size(11.0)
                                                    .color(p.fg_secondary),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.state.show_update_modal = true;
                                        if matches!(
                                            self.state.update_status,
                                            UpdateStatus::Ocioso | UpdateStatus::Erro(_)
                                        ) {
                                            self.state.iniciar_verificacao_atualizacao(false);
                                        }
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new("Ctrl+K comandos ·")
                                                .size(11.0)
                                                .color(p.fg_muted),
                                        )
                                        .truncate(),
                                    );
                                }
                            }
                        },
                    );
                });
            });
    }

    fn render_command_palette(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.state.show_cmd_palette {
            return;
        }
        let mut open = self.state.show_cmd_palette;
        let mut chosen: Option<&'static str> = None;

        egui::Window::new("Ir para")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 64.0))
            .fixed_size(Vec2::new(460.0, 310.0))
            .frame(
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.2, p.accent))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                let te = ui.add(
                    TextEdit::singleline(&mut self.state.cmd_query)
                        .hint_text("Digite uma tela ou ação (Esc para fechar)...")
                        .desired_width(f32::INFINITY),
                );
                te.request_focus();
                ui.add_space(8.0);

                let comandos: &[(&str, &str, &str)] = &[
                    ("v_inicio", "Início (histórico, abrir e modelos)", ""),
                    ("undo", "Desfazer última alteração", "Ctrl+Z"),
                    ("redo", "Refazer alteração", "Ctrl+Y"),
                    ("duplicar_cenario", "Duplicar cenário atual", ""),
                    ("salvar_hist", "Salvar cálculo atual no histórico", ""),
                    ("expresso", "Lançamento expresso de verbas + reflexos", ""),
                    ("cartao_ponto", "Cartão de ponto e apuração de jornada", ""),
                    (
                        "v_atualizar",
                        "5. Atualização, alvarás e cálculo externo",
                        "",
                    ),
                    ("comparar_pjc", "Comparar cálculos A × B (impugnação)", ""),
                    (
                        "lei_14905",
                        "Aplicar Lei 14.905/2024 — IPCA + Taxa Legal (SEEx/TRT4)",
                        "",
                    ),
                    (
                        "falencia_rj",
                        "Falência / Recuperação Judicial — exportar 2 cálculos (com e sem limitação)",
                        "",
                    ),
                    ("feriados", "Carregar feriados oficiais (TBFERIADO)", ""),
                    ("exportar_pdf", "Exportar demonstrativo em PDF", "Ctrl+P"),
                    ("exportar_pjc", "Exportar arquivo .pjc", "Ctrl+E"),
                    (
                        "importar",
                        "Importar cálculo (.pjc, .json ou .csv)...",
                        "Ctrl+I",
                    ),
                    (
                        "abrir_pjc",
                        "Auditar arquivo .pjc sem alterar cálculo",
                        "Ctrl+O",
                    ),
                    ("salvar_json", "Salvar projeto completo (.json)", ""),
                    ("novo", "Iniciar novo cálculo em branco", ""),
                    ("exemplo", "Carregar cálculo de exemplo", ""),
                    ("relatorio", "Salvar relatório HTML imprimível", ""),
                    ("csv", "Exportar planilha CSV (Excel)", ""),
                    ("v_resumo", "Resumo do cálculo", ""),
                    ("v_contrato", "1. Dados do cálculo", ""),
                    ("v_verbas", "2. Verbas", ""),
                    ("v_juros", "3. Correção monetária e juros", ""),
                    ("v_encargos", "4. Encargos e fechamento", ""),
                    ("v_pjc", "Auditar .pjc", ""),
                    ("v_ben", "Benefícios", ""),
                    ("v_jur", "Jurisprudência TRT4 e TST", ""),
                    ("v_tab", "Tabelas oficiais e lote", ""),
                    (
                        "verificar_update",
                        "Verificar atualizações do aplicativo (GitHub)",
                        "",
                    ),
                    ("tema", "Alternar tema claro / escuro", ""),
                ];

                let q = self.state.cmd_query.to_lowercase();
                let mut first_id: Option<&'static str> = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (id, label, shortcut) in comandos {
                        if !q.is_empty() && !label.to_lowercase().contains(&q) {
                            continue;
                        }
                        if first_id.is_none() {
                            first_id = Some(id);
                        }
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 28.0),
                            egui::Sense::click(),
                        );
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(5), p.bg_hover);
                        }
                        ui.painter().text(
                            egui::Pos2::new(rect.min.x + 10.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            *label,
                            egui::FontId::proportional(13.0),
                            p.fg_primary,
                        );
                        if !shortcut.is_empty() {
                            ui.painter().text(
                                egui::Pos2::new(rect.max.x - 10.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                *shortcut,
                                egui::FontId::monospace(11.0),
                                p.fg_muted,
                            );
                        }
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            chosen = Some(id);
                        }
                    }
                });

                if ui.input(|i| i.key_pressed(Key::Enter)) && chosen.is_none() {
                    chosen = first_id;
                }
            });

        self.state.show_cmd_palette = open;
        if let Some(cmd) = chosen {
            self.state.show_cmd_palette = false;
            match cmd {
                "v_inicio" => self.state.view = View::Inicio,
                "undo" => self.state.undo(),
                "redo" => self.state.redo(),
                "duplicar_cenario" => {
                    self.state.duplicar_cenario();
                    self.state.view = View::Resumo;
                    self.state.show_cenarios = true;
                }
                "salvar_hist" => self.state.salvar_no_historico(None, None, false),
                "v_atualizar" => self.state.view = View::Atualizacao,
                "comparar_pjc" => {
                    self.state.view = View::AuditarPjc;
                    self.state.pjc_modo = state::PjcModo::Comparar;
                }
                "expresso" => {
                    self.state.view = View::Verbas;
                    self.state.verba_modo = state::VerbaModo::Guiado;
                    self.state.open_builder(state::BuilderKind::Expresso);
                }
                "cartao_ponto" => {
                    self.state.view = View::Verbas;
                    self.state.verba_modo = state::VerbaModo::CartaoPonto;
                }
                "lei_14905" => self.state.aplicar_preset_lei_14905(),
                "falencia_rj" => {
                    self.state.falencia_ativo = true;
                    self.state.view = View::CorrecaoJuros;
                    self.state.run_falencia_comparativo(true);
                }
                "feriados" => self.state.carregar_feriados_oficiais(),
                "exportar_pdf" => self.state.dialog_salvar_pdf(),
                "exportar_pjc" => self.state.dialog_salvar_pjc(),
                "importar" => self.state.dialog_importar_calculo(),
                "abrir_pjc" => self.state.dialog_abrir_pjc(),
                "salvar_json" => self.state.dialog_salvar_json(),
                "novo" => self.state.reset_blank(),
                "exemplo" => self.state.load_example_rescisao(false),
                "relatorio" => self.state.dialog_salvar_relatorio(),
                "csv" => self.state.dialog_salvar_csv(),
                "v_resumo" => self.state.view = View::Resumo,
                "v_contrato" => self.state.view = View::Contrato,
                "v_verbas" => self.state.view = View::Verbas,
                "v_juros" => self.state.view = View::CorrecaoJuros,
                "v_encargos" => self.state.view = View::CorrecaoEncargos,
                "v_pjc" => self.state.view = View::AuditarPjc,
                "v_ben" => self.state.view = View::Beneficios,
                "v_jur" => self.state.view = View::Jurisprudencia,
                "v_tab" => self.state.view = View::TabelasLote,
                "verificar_update" => {
                    self.state.show_update_modal = true;
                    self.state.iniciar_verificacao_atualizacao(false);
                }
                "tema" => {
                    self.state.theme = match self.state.theme {
                        ThemeMode::Light => ThemeMode::Dark,
                        ThemeMode::Dark => ThemeMode::Light,
                    };
                }
                _ => {}
            }
        }
    }

    fn render_pjc_checklist(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.state.show_pjc_checklist {
            return;
        }
        let mut open = self.state.show_pjc_checklist;
        let mut acao: Option<&'static str> = None;
        let tem_erro = self.state.pjc_pre_avisos.iter().any(|a| a.nivel == "erro");

        egui::Window::new("Conferência antes de exportar .pjc")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(520.0, 320.0))
            .frame(
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.2, if tem_erro { p.danger } else { p.warn }))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(if tem_erro {
                        "Corrija os itens obrigatórios antes de gerar o arquivo .pjc:"
                    } else {
                        "Revise os alertas abaixo antes de juntar o .pjc no PJe:"
                    })
                    .size(13.0)
                    .color(p.fg_secondary),
                );
                ui.add_space(10.0);
                egui::ScrollArea::vertical()
                    .max_height(190.0)
                    .show(ui, |ui| {
                        for a in &self.state.pjc_pre_avisos {
                            let is_err = a.nivel == "erro";
                            let (bg, fg, tag) = if is_err {
                                (p.danger_soft, p.danger, "ERRO")
                            } else {
                                (p.warn_soft, p.warn, "ALERTA")
                            };
                            Frame::new()
                                .fill(bg)
                                .stroke(Stroke::new(1.0, fg.gamma_multiply(0.35)))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new(tag).size(10.5).strong().color(fg));
                                        ui.label(
                                            RichText::new(&a.mensagem)
                                                .size(12.2)
                                                .color(p.fg_primary),
                                        );
                                    });
                                });
                            ui.add_space(5.0);
                        }
                    });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if secondary_button(ui, p, "Revisar dados do processo").clicked() {
                        acao = Some("contrato");
                    }
                    if !tem_erro && primary_button(ui, p, "Exportar .pjc mesmo assim").clicked() {
                        acao = Some("exportar");
                    }
                    if subtle_button(ui, p, "Fechar").clicked() {
                        acao = Some("fechar");
                    }
                });
            });

        self.state.show_pjc_checklist = open;
        match acao {
            Some("contrato") => {
                self.state.show_pjc_checklist = false;
                self.state.view = View::Contrato;
            }
            Some("exportar") => {
                self.state.dialog_salvar_pjc_forcar();
            }
            Some("fechar") => {
                self.state.show_pjc_checklist = false;
            }
            _ => {}
        }
    }

    fn render_update_modal(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.state.show_update_modal {
            return;
        }
        let mut open = self.state.show_update_modal;
        let mut acao: Option<&'static str> = None;
        let mut abrir_url: Option<String> = None;

        egui::Window::new("Atualização do calculo-rs")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(500.0, 320.0))
            .frame(
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.2, p.accent))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Versão instalada: v{VERSAO}  ·  Repositório: {}",
                        autoupdate::repositorio_configurado()
                    ))
                    .size(12.0)
                    .color(p.fg_muted),
                );
                ui.add_space(10.0);

                match &self.state.update_status {
                    UpdateStatus::Ocioso => {
                        ui.label(
                            RichText::new(
                                "Clique abaixo para consultar o GitHub Releases e verificar se há versão mais recente.",
                            )
                            .size(13.0)
                            .color(p.fg_secondary),
                        );
                        ui.add_space(12.0);
                        ui.horizontal_wrapped(|ui| {
                            if primary_button(ui, p, "Verificar agora").clicked() {
                                acao = Some("verificar");
                            }
                            if subtle_button(ui, p, "Fechar").clicked() {
                                acao = Some("fechar");
                            }
                        });
                    }
                    UpdateStatus::Verificando => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Consultando GitHub Releases...")
                                    .size(13.0)
                                    .color(p.fg_primary),
                            );
                        });
                    }
                    UpdateStatus::Atualizado(info) => {
                        Frame::new()
                            .fill(p.ok_soft)
                            .stroke(Stroke::new(1.0, p.ok.gamma_multiply(0.35)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(
                                    RichText::new(format!(
                                        "Você já está na versão mais recente (v{}).",
                                        info.versao_atual
                                    ))
                                    .strong()
                                    .size(13.0)
                                    .color(p.ok),
                                );
                            });
                        ui.add_space(12.0);
                        ui.horizontal_wrapped(|ui| {
                            if secondary_button(ui, p, "Verificar novamente").clicked() {
                                acao = Some("verificar");
                            }
                            if subtle_button(ui, p, "Abrir no GitHub").clicked() {
                                abrir_url = Some(info.url_release.clone());
                            }
                            if subtle_button(ui, p, "Fechar").clicked() {
                                acao = Some("fechar");
                            }
                        });
                    }
                    UpdateStatus::Disponivel(info) => {
                        Frame::new()
                            .fill(p.bg_selected)
                            .stroke(Stroke::new(1.0, p.accent.gamma_multiply(0.45)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(
                                    RichText::new(format!(
                                        "Nova versão disponível: v{} → v{}",
                                        info.versao_atual, info.versao_remota
                                    ))
                                    .strong()
                                    .size(13.5)
                                    .color(p.accent),
                                );
                                ui.label(
                                    RichText::new(
                                        "O instalador será baixado e conferido por SHA-256 antes da instalação.",
                                    )
                                    .size(11.5)
                                    .color(p.fg_muted),
                                );
                            });
                        ui.add_space(8.0);
                        let notas = if info.notas.trim().is_empty() {
                            "Sem notas adicionais na release."
                        } else {
                            info.notas.trim()
                        };
                        egui::ScrollArea::vertical()
                            .max_height(130.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(notas).size(12.0).color(p.fg_secondary),
                                    )
                                    .wrap(),
                                );
                            });
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            let tem_exe = info.instalador_url.is_some()
                                && info.sha256sums_url.is_some();
                            if tem_exe
                                && primary_button(ui, p, "Baixar e instalar agora").clicked()
                            {
                                acao = Some("baixar");
                            }
                            if secondary_button(ui, p, "Abrir no GitHub").clicked() {
                                abrir_url = Some(info.url_release.clone());
                            }
                            if subtle_button(ui, p, "Depois").clicked() {
                                acao = Some("fechar");
                            }
                        });
                    }
                    UpdateStatus::Baixando { info, progresso } => {
                        let (baixados, total, etapa) = progresso.snapshot();
                        ui.label(
                            RichText::new(format!(
                                "Atualizando para v{} — {etapa}",
                                info.versao_remota
                            ))
                            .strong()
                            .size(13.0)
                            .color(p.fg_primary),
                        );
                        ui.add_space(8.0);
                        let frac = if total > 0 {
                            (baixados as f32 / total as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let texto_barra = if total > 0 {
                            format!(
                                "{:.1} MB / {:.1} MB ({:.0}%)",
                                baixados as f64 / 1_048_576.0,
                                total as f64 / 1_048_576.0,
                                frac * 100.0
                            )
                        } else {
                            format!("{:.1} MB", baixados as f64 / 1_048_576.0)
                        };
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .text(texto_barra)
                                .animate(true),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                "Após validar o SHA-256, o aplicativo será fechado e reaberto automaticamente na nova versão.",
                            )
                            .size(11.5)
                            .color(p.fg_muted),
                        );
                    }
                    UpdateStatus::Instalando { versao } => {
                        ui.label(
                            RichText::new(format!(
                                "Instalando v{versao}... O aplicativo será reaberto em instantes."
                            ))
                            .strong()
                            .size(13.0)
                            .color(p.ok),
                        );
                    }
                    UpdateStatus::Erro(msg) => {
                        Frame::new()
                            .fill(p.danger_soft)
                            .stroke(Stroke::new(1.0, p.danger.gamma_multiply(0.35)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(msg).size(12.2).color(p.danger),
                                    )
                                    .wrap(),
                                );
                            });
                        ui.add_space(12.0);
                        ui.horizontal_wrapped(|ui| {
                            if primary_button(ui, p, "Tentar novamente").clicked() {
                                acao = Some("verificar");
                            }
                            if subtle_button(ui, p, "Fechar").clicked() {
                                acao = Some("fechar");
                            }
                        });
                    }
                }
            });

        self.state.show_update_modal = open;
        if let Some(u) = abrir_url {
            autoupdate::abrir_url_navegador(&u);
        }
        match acao {
            Some("verificar") => self.state.iniciar_verificacao_atualizacao(false),
            Some("baixar") => self.state.iniciar_download_atualizacao(),
            Some("fechar") => self.state.show_update_modal = false,
            _ => {}
        }
    }

    fn render_overlays(&mut self, ctx: &egui::Context, p: Palette) {
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                Order::Foreground,
                egui::Id::unique("drop_overlay"),
            ));
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha(140));
            let box_r = egui::Rect::from_center_size(screen.center(), Vec2::new(400.0, 110.0));
            painter.rect_filled(box_r, CornerRadius::same(10), p.bg_surface);
            painter.rect_stroke(
                box_r,
                CornerRadius::same(10),
                Stroke::new(2.0, p.accent),
                egui::StrokeKind::Inside,
            );
            painter.text(
                box_r.center(),
                Align2::CENTER_CENTER,
                "Solte um arquivo .pjc, .json ou .csv para importar",
                egui::FontId::proportional(14.5),
                p.fg_primary,
            );
        }

        if let Some(toast) = &self.state.toast {
            if toast.criado_em.elapsed().as_secs_f32() > 4.0 {
                self.state.toast = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
                let (bg, fg) = if toast.erro {
                    (p.danger_soft, p.danger)
                } else {
                    (p.ok_soft, p.ok)
                };
                egui::Area::new(egui::Id::unique("toast_area"))
                    .order(Order::Foreground)
                    .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -36.0))
                    .show(ctx, |ui| {
                        Frame::new()
                            .fill(bg)
                            .stroke(Stroke::new(1.0, fg))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(14, 9))
                            .show(ui, |ui| {
                                ui.label(RichText::new(&toast.texto).color(fg).strong().size(12.5));
                            });
                    });
            }
        }
    }
}

impl eframe::App for NativeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.applied_theme != self.state.theme {
            theme::aplicar_tema(&ctx, Palette::for_mode(self.state.theme));
            self.applied_theme = self.state.theme;
        }
        let p = Palette::for_mode(self.state.theme);

        self.state.poll_atualizacao(&ctx);
        if self.state.update_deve_fechar_app {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        self.handle_shortcuts_and_drop(&ctx);
        self.render_top_bar(ui, p);
        self.render_status_bar(ui, p);
        self.render_nav_rail(ui, p);

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::symmetric(20, 14)),
            )
            .show(ui, |ui| {
                views::render_active_view(ui, &mut self.state, p);
            });

        self.render_command_palette(&ctx, p);
        self.render_pjc_checklist(&ctx, p);
        self.render_update_modal(&ctx, p);
        self.render_overlays(&ctx, p);

        if let Some(dest) = self.capture_path.clone()
            && !self.capture_sent
        {
            self.capture_frames = self.capture_frames.saturating_add(1);
            if self.capture_frames >= 4 {
                self.capture_sent = true;
                self.capture_path = None;
                let ctx_cb = ctx.clone();
                ctx.request_screenshot(move |img| {
                    if let Some(parent) = dest.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let [w, h] = img.resolution();
                    let _ = fs::write(&dest, encode_png_rgba(w, h, img.pixels()));
                    ctx_cb.send_viewport_cmd(egui::ViewportCommand::Close);
                    ctx_cb.request_repaint();
                });
            }
            ctx.request_repaint();
        }
    }
}

fn encode_png_rgba(width: usize, height: usize, pixels: &[Color32]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }
    fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        let c = crc32(&out[start..]);
        out.extend_from_slice(&c.to_be_bytes());
    }

    let mut raw = Vec::with_capacity(height * (1 + width * 4));
    for y in 0..height {
        raw.push(0);
        for x in 0..width {
            let px = pixels[y * width + x].to_srgba_unmultiplied();
            raw.extend_from_slice(&px);
        }
    }

    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in &raw {
        s1 = (s1 + u32::from(b)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    for (idx, chunk) in raw.chunks(65_535).enumerate() {
        let last = (idx + 1) * 65_535 >= raw.len();
        zlib.push(u8::from(last));
        let len = chunk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut out, b"IHDR", &ihdr);
    push_chunk(&mut out, b"IDAT", &zlib);
    push_chunk(&mut out, b"IEND", &[]);
    out
}
