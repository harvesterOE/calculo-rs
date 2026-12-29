//! Telas nativas do `calculo-rs`, projetadas para leitura clara e elaboração guiada
//! de cálculos trabalhistas sem sobreposição de texto ou jargão técnico.
use crate::{
    atualizacao::{OrdemImputacao, RegimeAtualizacao, TipoEventoPagamento},
    fechamento::{DevedorItem, TipoHonorarioItem},
    gui::{
        charts,
        icons::{self, Icon},
        state::{
            AppState, BatchCampo, BuilderKind, CalcRow, ExpressoRecorrente, FeriasStatus,
            HeMonthRow, JornadaModo, PjcModo, SituacaoDia, TabelasTab, VerbaModo, View,
            format_date_br, humanize_formula, indice_label,
        },
        theme::{
            BadgeTone, Palette, badge, col_box, danger_button, format_brl, inline_panel, kv_row,
            metric_box, notice_bar, paint_chevron, primary_button, secondary_button, section_frame,
            subtle_button, table_band, table_band_ex, table_box,
        },
    },
    importar::{normalizar_data_br, normalizar_decimal_br},
    indices::TipoJuros,
    jornada::{
        EscalaJornada, LimiteSemanalOpcao, RegraIntrajornada, formatar_minutos_hhmm,
        normalizar_hhmm,
    },
    pjc_export::CAPITAIS_PJECALC,
};
use bigdecimal::{BigDecimal as D, Zero};
use chrono::{Datelike, NaiveDate, Weekday};
use eframe::egui::{
    self, Align, Color32, Layout, RichText, ScrollArea, Stroke, TextEdit, Ui, Vec2,
};

pub fn render_active_view(ui: &mut Ui, st: &mut AppState, p: Palette) {
    let mut scroll = ScrollArea::vertical()
        .id_salt(("page_scroll", st.view as usize))
        .auto_shrink([false, false]);
    if let Some(y) = st.initial_scroll_y.take() {
        scroll = scroll.vertical_scroll_offset(y);
    }
    scroll.show(ui, |ui| {
        // Reserva 14px à direita para a barra de rolagem nunca tocar a borda das tabelas
        let target_w = (ui.available_width() - 14.0).clamp(320.0, 1040.0);
        ui.set_max_width(target_w);
        ui.set_min_width(target_w);

        match st.view {
            View::Inicio => view_inicio(ui, st, p),
            View::Resumo => view_resumo(ui, st, p),
            View::Contrato => view_contrato(ui, st, p),
            View::Verbas => view_verbas(ui, st, p),
            View::CorrecaoJuros => view_correcao_juros(ui, st, p),
            View::CorrecaoEncargos => view_correcao_encargos(ui, st, p),
            View::Atualizacao => view_atualizacao(ui, st, p),
            View::AuditarPjc => view_auditar_pjc(ui, st, p),
            View::Beneficios => view_beneficios(ui, st, p),
            View::Jurisprudencia => view_jurisprudencia(ui, st, p),
            View::TabelasLote => view_tabelas_lote(ui, st, p),
        }
        ui.add_space(24.0);
    });
}

fn page_title(ui: &mut Ui, p: Palette, titulo: &str, detalhe: Option<&str>) {
    ui.add(
        egui::Label::new(
            RichText::new(titulo)
                .size(20.0)
                .strong()
                .color(p.fg_primary),
        )
        .wrap(),
    );
    if let Some(sub) = detalhe {
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(sub).size(13.0).color(p.fg_muted)).wrap());
    }
    ui.add_space(12.0);
}

fn section_heading(ui: &mut Ui, p: Palette, titulo: &str) {
    ui.label(
        RichText::new(titulo)
            .size(14.5)
            .strong()
            .color(p.fg_primary),
    );
    ui.add_space(8.0);
}

fn field_label(ui: &mut Ui, p: Palette, texto: &str) {
    ui.label(RichText::new(texto).size(12.0).color(p.fg_secondary));
}

fn input_field(ui: &mut Ui, p: Palette, label: &str, buf: &mut String, hint: &str, mono: bool) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        field_label(ui, p, label);
        let mut te = TextEdit::singleline(buf)
            .hint_text(hint)
            .desired_width(f32::INFINITY);
        if mono {
            te = te.font(egui::TextStyle::Monospace);
        }
        ui.add(te);
    });
}

fn hairline(ui: &mut Ui, p: Palette) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), egui::Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0, p.border),
    );
}

fn regra_indice_label(code: &str) -> &'static str {
    match code {
        "mes_vencimento" => "Mês do vencimento",
        _ => "Mês seguinte (Súm. 381 TST)",
    }
}

fn base_hon_label(code: &str) -> &'static str {
    match code {
        "bruto_menos_inss" => "Bruto menos INSS do empregado",
        "bruto_menos_inss_e_previdencia" => "Bruto menos INSS e previdência privada",
        _ => "Valor bruto (OJ 348 TST / OJ 18 TRT4)",
    }
}

fn oj394_label(code: &str) -> &'static str {
    match code {
        "nao_repercutir" => "Não repercutir DSR (período anterior a 20/03/2023)",
        "repercutir_tudo" => "Repercutir DSR em todo o período",
        _ => "Repercutir a partir de 20/03/2023 (OJ 394 TST)",
    }
}

// =============================================================================
// 0. TELA INICIAL — AÇÕES RÁPIDAS, MODELOS PRONTOS E HISTÓRICO LOCAL
// =============================================================================
fn action_tile(
    ui: &mut Ui,
    p: Palette,
    icon: Icon,
    titulo: &str,
    subtitulo: &str,
    destaque: bool,
) -> bool {
    let mut clicked = false;
    let fill = if destaque {
        p.bg_selected
    } else {
        p.bg_surface
    };
    let border = if destaque {
        p.accent.gamma_multiply(0.55)
    } else {
        p.border
    };
    let resp = egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 11))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                icons::draw_inline(
                    ui,
                    icon,
                    15.0,
                    if destaque { p.accent } else { p.fg_secondary },
                );
                ui.label(
                    RichText::new(titulo)
                        .size(13.0)
                        .strong()
                        .color(p.fg_primary),
                );
            });
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(subtitulo).size(11.5).color(p.fg_muted)).wrap());
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        clicked = true;
    }
    clicked
}

fn view_inicio(ui: &mut Ui, st: &mut AppState, p: Palette) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Início")
                .size(20.0)
                .strong()
                .color(p.fg_primary),
        );
        ui.add_space(8.0);
        badge(ui, p, &st.fonte_tabelas, BadgeTone::Info);
    });
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(
            RichText::new(
                "Retome um cálculo recente, abra um arquivo .pjc/.json/.csv ou comece por um modelo pronto.",
            )
            .size(13.0)
            .color(p.fg_muted),
        )
        .wrap(),
    );
    ui.add_space(12.0);

    if let crate::gui::state::UpdateStatus::Disponivel(info) = &st.update_status {
        let ver_remota = info.versao_remota.clone();
        let ver_atual = info.versao_atual.clone();
        egui::Frame::new()
            .fill(p.bg_selected)
            .stroke(Stroke::new(1.0, p.accent.gamma_multiply(0.45)))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Nova versão v{ver_remota} disponível (instalada: v{ver_atual})."
                        ))
                        .strong()
                        .size(12.5)
                        .color(p.accent),
                    );
                    if primary_button(ui, p, "Atualizar agora").clicked() {
                        st.show_update_modal = true;
                    }
                });
            });
        ui.add_space(10.0);
    }

    // Bloco 1 — 4 ações principais
    ui.columns(4, |cols| {
        if action_tile(
            &mut cols[0],
            p,
            Icon::Calendar,
            "Novo cálculo",
            "Iniciar em branco passo a passo",
            true,
        ) {
            st.reset_blank();
        }
        if action_tile(
            &mut cols[1],
            p,
            Icon::FolderOpen,
            "Abrir arquivo...",
            "Importar .pjc, .json ou .csv (Ctrl+I)",
            false,
        ) {
            st.dialog_importar_calculo();
        }
        if action_tile(
            &mut cols[2],
            p,
            Icon::Refresh,
            "Atualização / Alvarás",
            "Atualizar saldo ou cálculo externo",
            false,
        ) {
            st.view = View::Atualizacao;
        }
        if action_tile(
            &mut cols[3],
            p,
            Icon::FilePjc,
            "Comparar .pjc (A × B)",
            "Confrontar cálculos para impugnação",
            false,
        ) {
            st.pjc_modo = PjcModo::Comparar;
            st.view = View::AuditarPjc;
        }
    });

    ui.add_space(12.0);

    // Bloco 2 — Cálculo aberto agora + Modelos prontos em 1 clique
    let tab = st.resumo_tabela_data();
    ui.columns(2, |cols| {
        section_frame(p).show(&mut cols[0], |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(ui, p, "Cálculo aberto agora");
            let titulo_aberto = if !st.numero_cnj.trim().is_empty() {
                format!(
                    "{}{}",
                    st.numero_cnj.trim(),
                    if st.reclamante.trim().is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", st.reclamante.trim())
                    }
                )
            } else if !st.reclamante.trim().is_empty() {
                st.reclamante.trim().to_owned()
            } else {
                format!("Cálculo em edição ({} verbas)", st.calc_rows.len())
            };
            ui.add(
                egui::Label::new(
                    RichText::new(titulo_aberto)
                        .strong()
                        .size(13.0)
                        .color(p.fg_primary),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            kv_row(
                ui,
                p,
                "Líquido devido ao reclamante",
                &format_brl(&tab.liquido_reclamante),
                p.ok,
                true,
            );
            kv_row(
                ui,
                p,
                "Total devido pelo reclamado",
                &format_brl(&tab.total_reclamado),
                p.info,
                true,
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, p, "Abrir resumo").clicked() {
                    st.view = View::Resumo;
                }
                if secondary_button(ui, p, "Salvar no histórico").clicked() {
                    st.salvar_no_historico(None, None, false);
                }
                if subtle_button(ui, p, "Duplicar cenário").clicked() {
                    st.duplicar_cenario();
                    st.show_cenarios = true;
                    st.view = View::Resumo;
                }
            });
        });

        section_frame(p).show(&mut cols[1], |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(ui, p, "Começar por modelo pronto");
            ui.horizontal_wrapped(|ui| {
                if secondary_button(ui, p, "Rescisão sem justa causa").clicked() {
                    st.load_example_rescisao(false);
                    st.view = View::Resumo;
                }
                if secondary_button(ui, p, "Cartão de ponto (HE / intervalos)").clicked() {
                    st.verba_modo = VerbaModo::CartaoPonto;
                    st.view = View::Verbas;
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if subtle_button(ui, p, "Expresso: Insalubridade + reflexos").clicked() {
                    st.open_builder(BuilderKind::Expresso);
                    st.apply_expresso_preset("insalubridade");
                    st.verba_modo = VerbaModo::Guiado;
                    st.view = View::Verbas;
                }
                if subtle_button(ui, p, "Auditar amostra .pjc oficial").clicked() {
                    st.pjc_modo = PjcModo::Auditar;
                    st.load_sample_pjc();
                }
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new("Você também pode arrastar e soltar um arquivo .pjc, .json ou .csv em qualquer lugar desta janela.")
                    .size(11.5)
                    .color(p.fg_muted),
            );
        });
    });

    ui.add_space(12.0);

    // Bloco 3 — Histórico persistente de cálculos recentes
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Histórico de cálculos recentes")
                    .size(14.5)
                    .strong()
                    .color(p.fg_primary),
            );
            if !st.historico.is_empty() {
                badge(
                    ui,
                    p,
                    &format!("{} salvo(s)", st.historico.len()),
                    BadgeTone::Neutral,
                );
            }
            ui.add_space(8.0);
            ui.add(
                TextEdit::singleline(&mut st.hist_busca)
                    .hint_text("Buscar por processo, reclamante ou título...")
                    .desired_width(250.0),
            );
            ui.checkbox(&mut st.hist_so_fixados, "Só fixados");
        });
        ui.add_space(8.0);

        if st.historico.is_empty() {
            notice_bar(
                ui,
                p,
                BadgeTone::Info,
                "Histórico vazio.",
                "Os arquivos abertos, importados ou exportados ficam registrados aqui automaticamente — ou clique em 'Salvar no histórico' acima.",
            );
        } else {
            let busca = st.hist_busca.trim().to_lowercase();
            let mut open_idx: Option<usize> = None;
            let mut dup_idx: Option<usize> = None;
            let mut pin_idx: Option<usize> = None;
            let mut del_idx: Option<usize> = None;
            let mut exibidos = 0usize;

            for i in 0..st.historico.len() {
                let h = &st.historico[i];
                if st.hist_so_fixados && !h.fixado {
                    continue;
                }
                if !busca.is_empty() {
                    let hay = format!(
                        "{} {} {} {}",
                        h.titulo, h.numero_cnj, h.reclamante, h.reclamado
                    )
                    .to_lowercase();
                    if !hay.contains(&busca) {
                        continue;
                    }
                }
                exibidos += 1;
                let w = ui.available_width().max(460.0);
                let act_w = 228.0;
                let val_w = 132.0;
                let info_w = (w - act_w - val_w - 24.0).max(140.0);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(info_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.set_min_width(info_w);
                            ui.set_max_width(info_w);
                            ui.horizontal_wrapped(|ui| {
                                if h.fixado {
                                    badge(ui, p, "Fixado", BadgeTone::Ok);
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&h.titulo)
                                            .strong()
                                            .size(13.0)
                                            .color(p.fg_primary),
                                    )
                                    .wrap(),
                                );
                            });
                            let sub = format!(
                                "{} verba(s) · Atualizado em {}{}",
                                h.qtd_verbas,
                                h.atualizado_em,
                                if h.reclamado.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {}", h.reclamado)
                                }
                            );
                            ui.add(
                                egui::Label::new(RichText::new(sub).size(11.5).color(p.fg_muted))
                                    .wrap(),
                            );
                        },
                    );
                    col_box(ui, val_w, true, |ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format_brl(&h.liquido_reclamante))
                                    .monospace()
                                    .strong()
                                    .size(12.5)
                                    .color(p.ok),
                            );
                            ui.label(
                                RichText::new(format!("Recda. {}", format_brl(&h.total_reclamado)))
                                    .monospace()
                                    .size(11.0)
                                    .color(p.fg_muted),
                            );
                        });
                    });
                    col_box(ui, act_w, true, |ui| {
                        if danger_button(ui, p, "×").on_hover_text("Remover do histórico").clicked() {
                            del_idx = Some(i);
                        }
                        let pin_lbl = if h.fixado { "Desafixar" } else { "Fixar" };
                        if subtle_button(ui, p, pin_lbl).clicked() {
                            pin_idx = Some(i);
                        }
                        if subtle_button(ui, p, "Duplicar").clicked() {
                            dup_idx = Some(i);
                        }
                        if secondary_button(ui, p, "Abrir").clicked() {
                            open_idx = Some(i);
                        }
                    });
                });
                ui.add_space(4.0);
                hairline(ui, p);
            }

            if exibidos == 0 {
                ui.label(
                    RichText::new("Nenhum registro corresponde ao filtro atual.")
                        .size(12.5)
                        .color(p.fg_muted),
                );
            }
            if let Some(i) = open_idx {
                st.abrir_do_historico(i);
            }
            if let Some(i) = dup_idx {
                st.duplicar_do_historico(i);
            }
            if let Some(i) = pin_idx {
                st.alternar_fixado_historico(i);
            }
            if let Some(i) = del_idx {
                st.remover_do_historico(i);
            }
        }
    });

    ui.add_space(12.0);

    // Bloco 4 — Ferramentas úteis e atalhos
    inline_panel(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Ferramentas:").size(12.0).strong().color(p.fg_secondary));
            if subtle_button(ui, p, "Benefícios (Sal.-família / Seguro)").clicked() {
                st.view = View::Beneficios;
            }
            if subtle_button(ui, p, "Jurisprudência TRT4 e TST").clicked() {
                st.view = View::Jurisprudencia;
            }
            if subtle_button(ui, p, "Tabelas oficiais TRT8").clicked() {
                st.view = View::TabelasLote;
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new("Atalhos: Ctrl+I importar · Ctrl+P PDF · Ctrl+E .pjc · Ctrl+Z desfazer · Ctrl+K comandos")
                    .size(11.5)
                    .color(p.fg_muted),
            );
        });
    });
}

// =============================================================================
// 1. RESUMO DO CÁLCULO (Modelo tabular inspirado no PJe-Calc Cidadão 2.16.0)
// =============================================================================
fn is_positive_dec(s: &str) -> bool {
    s.trim()
        .parse::<D>()
        .map(|d| d > D::zero())
        .unwrap_or(false)
}

#[derive(Clone, Copy)]
struct RowStyle {
    fill: Color32,
    top_border: Option<Stroke>,
    bottom_border: Option<Stroke>,
    label_color: Color32,
    value_color: Color32,
    font_size: f32,
    indent: f32,
    pad_y: i8,
    bold: bool,
}

/// Linha de tabela de 2 colunas (`Descrição` | `Valor`) com hierarquia visual em 3 níveis
/// (cabeçalho, subgrupo, item recuado, subtotal com linha forte e total final destacado).
fn two_col_table_row(ui: &mut Ui, style: RowStyle, label: &str, value: &str) {
    table_band_ex(
        ui,
        style.fill,
        style.top_border,
        style.bottom_border,
        style.pad_y,
        |ui| {
            let w = ui.available_width().max(200.0);
            let val_w = 112.0_f32.min(w * 0.40);
            let desc_w = (w - val_w - 8.0).max(80.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                col_box(ui, desc_w, false, |ui| {
                    if style.indent > 0.0 {
                        ui.add_space(style.indent);
                    }
                    let mut rt = RichText::new(label)
                        .size(style.font_size)
                        .color(style.label_color);
                    if style.bold {
                        rt = rt.strong();
                    }
                    ui.add(egui::Label::new(rt).wrap());
                });
                col_box(ui, val_w, true, |ui| {
                    if !value.is_empty() {
                        let mut rt = RichText::new(value)
                            .monospace()
                            .size(style.font_size)
                            .color(style.value_color);
                        if style.bold {
                            rt = rt.strong();
                        }
                        ui.label(rt);
                    }
                });
            });
        },
    );
}

fn group_caption_row(ui: &mut Ui, p: Palette, titulo: &str) {
    table_band_ex(
        ui,
        p.bg_subtle,
        None,
        Some(Stroke::new(1.0, p.border)),
        3,
        |ui| {
            ui.label(RichText::new(titulo).size(10.5).strong().color(p.fg_muted));
        },
    );
}

fn view_resumo(ui: &mut Ui, st: &mut AppState, p: Palette) {
    // Cabeçalho compacto em 1 única linha (título à esquerda, ações concisas à direita)
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Resumo do cálculo")
                .size(19.0)
                .strong()
                .color(p.fg_primary),
        );
        ui.add_space(10.0);
        if secondary_button(ui, p, "Exportar PDF").clicked() {
            st.dialog_salvar_pdf();
        }
        if secondary_button(ui, p, "Editar verbas").clicked() {
            st.view = View::Verbas;
        }
        if subtle_button(ui, p, "Relatório HTML").clicked() {
            st.dialog_salvar_relatorio();
        }
        if subtle_button(ui, p, "CSV").clicked() {
            st.dialog_salvar_csv();
        }
        let cen_lbl = if st.cenarios.is_empty() {
            "Cenários".to_owned()
        } else {
            format!("Cenários ({})", st.cenarios.len())
        };
        if subtle_button(ui, p, &cen_lbl).clicked() {
            st.show_cenarios = !st.show_cenarios;
        }
        if subtle_button(ui, p, "Novo").clicked() {
            st.reset_blank();
        }
    });

    // Painel retrátil de Cenários / Duplicar Cálculo (comparação instantânea de teses)
    if st.show_cenarios {
        ui.add_space(8.0);
        let tab_atual = st.resumo_tabela_data();
        let tot_atual_d = tab_atual
            .total_reclamado
            .parse::<D>()
            .unwrap_or_else(|_| D::zero());
        inline_panel(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Cenários salvos (duplicar e comparar teses)")
                        .strong()
                        .size(13.0)
                        .color(p.fg_primary),
                );
                ui.add(
                    TextEdit::singleline(&mut st.cenario_novo_nome)
                        .hint_text("Nome do cenário (ex.: Sentença 1º Grau, Acórdão TRT4)...")
                        .desired_width(280.0),
                );
                if primary_button(ui, p, "Duplicar cenário atual").clicked() {
                    st.duplicar_cenario();
                }
                if subtle_button(ui, p, "Fechar").clicked() {
                    st.show_cenarios = false;
                }
            });
            if !st.cenarios.is_empty() {
                ui.add_space(8.0);
                let mut load_c: Option<usize> = None;
                let mut del_c: Option<usize> = None;
                for (i, c) in st.cenarios.iter().enumerate() {
                    let cd = c.total_reclamado.parse::<D>().unwrap_or_else(|_| D::zero());
                    let diff = &cd - &tot_atual_d;
                    let diff_txt = if diff.is_zero() {
                        "Igual ao atual".to_owned()
                    } else {
                        format!("Δ {}", format_brl(&crate::motor::reais(&diff)))
                    };
                    let w = ui.available_width().max(420.0);
                    let act_w = 148.0;
                    let val_w = 210.0;
                    let info_w = (w - act_w - val_w - 20.0).max(120.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        col_box(ui, info_w, false, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} · {} verbas · {}",
                                    c.nome, c.qtd_verbas, c.atualizado_em
                                ))
                                .size(12.0)
                                .strong(),
                            );
                        });
                        col_box(ui, val_w, true, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Líq. {} · Recda. {} ({diff_txt})",
                                    format_brl(&c.liquido_reclamante),
                                    format_brl(&c.total_reclamado)
                                ))
                                .monospace()
                                .size(11.5)
                                .color(p.fg_secondary),
                            );
                        });
                        col_box(ui, act_w, true, |ui| {
                            if danger_button(ui, p, "Excluir").clicked() {
                                del_c = Some(i);
                            }
                            if secondary_button(ui, p, "Abrir").clicked() {
                                load_c = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = load_c {
                    st.carregar_cenario(i);
                }
                if let Some(i) = del_c {
                    st.remover_cenario(i);
                }
            }
        });
    }
    ui.add_space(8.0);

    // Tabela de identificação do cálculo (estilo capa do PJe-Calc: compacta, limpa e escaneável)
    let proc_txt = if st.numero_cnj.trim().is_empty() {
        format!("Não informado ({})", st.uf)
    } else {
        format!("{} ({})", st.numero_cnj.trim(), st.uf)
    };
    let rec_txt = if st.reclamante.trim().is_empty() {
        "—".to_owned()
    } else {
        st.reclamante.trim().to_owned()
    };
    let recda_txt = if st.reclamado.trim().is_empty() {
        "—".to_owned()
    } else {
        st.reclamado.trim().to_owned()
    };
    let periodo_txt = format!(
        "{} a {}",
        format_date_br(&st.admissao),
        if st.demissao.trim().is_empty() {
            "em curso".to_owned()
        } else {
            format_date_br(&st.demissao)
        }
    );
    let ajuiz_txt = format_date_br(&st.ajuizamento);
    let liq_txt = format_date_br(&st.data_liquidacao);
    let atualiz_txt = st.regime_indices_curto();

    let cell_meta = |ui: &mut Ui, titulo: &str, valor: &str, mono: bool| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(titulo).size(10.5).color(p.fg_muted));
            let mut rt = RichText::new(valor).size(12.0).strong().color(p.fg_primary);
            if mono {
                rt = rt.monospace();
            }
            ui.add(egui::Label::new(rt).truncate());
        });
    };

    table_box(ui, p, |ui| {
        table_band(ui, p, p.bg_subtle, true, 5, |ui| {
            ui.columns(3, |cols| {
                cell_meta(&mut cols[0], "Processo", &proc_txt, false);
                cell_meta(&mut cols[1], "Reclamante", &rec_txt, false);
                cell_meta(&mut cols[2], "Reclamado", &recda_txt, false);
            });
        });
        table_band(ui, p, p.bg_surface, false, 5, |ui| {
            ui.columns(4, |cols| {
                cell_meta(&mut cols[0], "Período do cálculo", &periodo_txt, true);
                cell_meta(&mut cols[1], "Ajuizamento", &ajuiz_txt, true);
                cell_meta(&mut cols[2], "Data da liquidação", &liq_txt, true);
                cell_meta(&mut cols[3], "Atualização", &atualiz_txt, false);
            });
        });
    });

    ui.add_space(10.0);

    let tab = st.resumo_tabela_data();
    let ocorrs = st
        .last_calc
        .as_ref()
        .and_then(|c| c["ocorrencias"].as_array())
        .cloned()
        .unwrap_or_default();

    // Estado vazio orientador quando ainda não há verbas nem FGTS
    if tab.verbas.is_empty() && !is_positive_dec(&tab.fgts_total) {
        section_frame(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            notice_bar(
                ui,
                p,
                BadgeTone::Info,
                "Nenhuma verba lançada.",
                "Adicione as parcelas da sentença em '2. Verbas' ou abra um arquivo .pjc.",
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, p, "Adicionar verbas").clicked() {
                    st.view = View::Verbas;
                }
                if secondary_button(ui, p, "Carregar cálculo de exemplo").clicked() {
                    st.load_example_rescisao(false);
                }
            });
        });
        return;
    }

    // -------------------------------------------------------------------------
    // TABELA 1 — Descrição do Bruto Devido ao Reclamante (4 colunas PJe-Calc)
    // -------------------------------------------------------------------------
    let mut toggle_verba: Option<String> = None;
    let mut goto_edit_row: Option<usize> = None;

    table_box(ui, p, |ui| {
        // Cabeçalho institucional da Tabela 1 com borda inferior forte (1.3px)
        table_band_ex(
            ui,
            p.bg_table_header,
            None,
            Some(Stroke::new(1.3, p.border_strong)),
            6,
            |ui| {
                let w = ui.available_width().max(380.0);
                let col_cor = 104.0_f32;
                let col_jur = 84.0_f32;
                let col_tot = 104.0_f32;
                let col_desc = (w - col_cor - col_jur - col_tot - 24.0).max(110.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, col_desc, false, |ui| {
                        ui.label(
                            RichText::new("Descrição do Bruto Devido ao Reclamante")
                                .size(12.5)
                                .strong()
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, col_cor, true, |ui| {
                        ui.label(
                            RichText::new("Valor Corrigido")
                                .size(11.5)
                                .strong()
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, col_jur, true, |ui| {
                        ui.label(
                            RichText::new("Juros")
                                .size(11.5)
                                .strong()
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, col_tot, true, |ui| {
                        ui.label(
                            RichText::new("Total")
                                .size(11.5)
                                .strong()
                                .color(p.fg_primary),
                        );
                    });
                });
            },
        );

        let mut row_num = 0usize;
        for grp in &tab.verbas {
            let expanded = st.expanded_verbas.contains(&grp.verba_id);
            let fill = if expanded {
                p.bg_selected
            } else if row_num % 2 == 1 {
                p.bg_table_stripe
            } else {
                p.bg_surface
            };
            row_num += 1;

            let label_txt = if grp.ocorrencia_indices.len() > 1 {
                format!("{} ({} meses)", grp.titulo, grp.ocorrencia_indices.len())
            } else {
                grp.titulo.clone()
            };

            let row_resp = table_band(ui, p, fill, true, 4, |ui| {
                let w = ui.available_width().max(380.0);
                let col_cor = 104.0_f32;
                let col_jur = 84.0_f32;
                let col_tot = 104.0_f32;
                let col_desc = (w - col_cor - col_jur - col_tot - 24.0).max(110.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, col_desc, false, |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        paint_chevron(ui, expanded, if expanded { p.accent } else { p.fg_muted });
                        let lbl_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(&label_txt).size(12.5).color(if expanded {
                                        p.accent
                                    } else {
                                        p.fg_primary
                                    }),
                                )
                                .sense(egui::Sense::click())
                                .wrap(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if lbl_resp.clicked() {
                            toggle_verba = Some(grp.verba_id.clone());
                        }
                    });
                    col_box(ui, col_cor, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&grp.corrigido))
                                .monospace()
                                .size(12.0)
                                .color(p.fg_secondary),
                        );
                    });
                    col_box(ui, col_jur, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&grp.juros))
                                .monospace()
                                .size(12.0)
                                .color(p.fg_secondary),
                        );
                    });
                    col_box(ui, col_tot, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&grp.total))
                                .monospace()
                                .strong()
                                .size(12.0)
                                .color(p.fg_primary),
                        );
                    });
                });
            });
            if row_resp
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                toggle_verba = Some(grp.verba_id.clone());
            }

            // Memória de cálculo inline expansível ao clicar na verba
            if expanded {
                table_band(ui, p, p.bg_subtle, true, 6, |ui| {
                    for &occ_idx in &grp.ocorrencia_indices {
                        let rm = st.calc_rows.get(occ_idx);
                        let oc = ocorrs.get(occ_idx);
                        let comp = oc
                            .and_then(|o| o["competencia"].as_str())
                            .or_else(|| rm.map(|r| r.competencia.as_str()))
                            .unwrap_or("");
                        let formula_txt = rm
                            .map(humanize_formula)
                            .or_else(|| {
                                oc.and_then(|o| o["formula"]["expressao"].as_str())
                                    .map(ToOwned::to_owned)
                            })
                            .unwrap_or_else(|| "Valor informado".into());
                        let dev = oc.and_then(|o| o["devido"].as_str()).unwrap_or("0.00");
                        let pago = oc.and_then(|o| o["pago"].as_str()).unwrap_or("0.00");
                        let dif = oc.and_then(|o| o["diferenca"].as_str()).unwrap_or("0.00");
                        let ind = oc.and_then(|o| o["indice"].as_str()).unwrap_or("1");
                        let tot_o = oc.and_then(|o| o["com_juros"].as_str()).unwrap_or("0.00");

                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{comp}  ·  {formula_txt} = {}  ·  Pago: {}  ·  Dif.: {}  ·  Índice: {ind}  ·  Total: {}",
                                    format_brl(dev),
                                    format_brl(pago),
                                    format_brl(dif),
                                    format_brl(tot_o),
                                ))
                                .size(11.5)
                                .color(p.fg_secondary),
                            )
                            .wrap(),
                        );
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Incidências:").size(11.0).color(p.fg_muted));
                        if grp.inc_inss {
                            badge(ui, p, "INSS", BadgeTone::Info);
                        }
                        if grp.inc_irpf {
                            badge(ui, p, "IRPF", BadgeTone::Info);
                        }
                        if grp.inc_fgts {
                            badge(ui, p, "FGTS", BadgeTone::Ok);
                        }
                        if !grp.inc_inss && !grp.inc_irpf && !grp.inc_fgts {
                            badge(ui, p, "Parcela isenta", BadgeTone::Neutral);
                        }
                        ui.add_space(8.0);
                        if let Some(&first_idx) = grp.ocorrencia_indices.first()
                            && ui.link("Editar verba").clicked()
                        {
                            goto_edit_row = Some(first_idx);
                        }
                    });
                });
            }
        }

        // Linhas adicionais do Bruto (FGTS + Multa 40% + art. 467 + Multas/Indenizações)
        let mut extra_bruto_rows: Vec<(String, String, String, String)> = Vec::new();
        if tab.fgts_compoe_principal {
            if is_positive_dec(&tab.fgts_depositos) {
                extra_bruto_rows.push((
                    "FGTS".into(),
                    tab.fgts_depositos.clone(),
                    "0.00".into(),
                    tab.fgts_depositos.clone(),
                ));
            }
            if is_positive_dec(&tab.fgts_multa) {
                extra_bruto_rows.push((
                    format!("Multa sobre FGTS ({}%)", tab.fgts_multa_pct),
                    tab.fgts_multa.clone(),
                    "0.00".into(),
                    tab.fgts_multa.clone(),
                ));
            }
            if is_positive_dec(&tab.fgts_multa_467) {
                extra_bruto_rows.push((
                    "Multa do art. 467 da CLT sobre Multa do FGTS".into(),
                    tab.fgts_multa_467.clone(),
                    "0.00".into(),
                    tab.fgts_multa_467.clone(),
                ));
            }
        }
        if is_positive_dec(&tab.multas_reclamante_bruto) {
            extra_bruto_rows.push((
                "Multas e indenizações devidas ao reclamante".into(),
                tab.multas_reclamante_bruto_corrigido.clone(),
                tab.multas_reclamante_bruto_juros.clone(),
                tab.multas_reclamante_bruto.clone(),
            ));
        }
        if is_positive_dec(&tab.outras_parcelas) {
            extra_bruto_rows.push((
                "Outras parcelas devidas ao reclamante".into(),
                tab.outras_parcelas.clone(),
                "0.00".into(),
                tab.outras_parcelas.clone(),
            ));
        }

        for (nome, cor_v, jur_v, tot_v) in extra_bruto_rows {
            let fill = if row_num % 2 == 1 {
                p.bg_table_stripe
            } else {
                p.bg_surface
            };
            row_num += 1;
            table_band(ui, p, fill, true, 4, |ui| {
                let w = ui.available_width().max(380.0);
                let col_cor = 104.0_f32;
                let col_jur = 84.0_f32;
                let col_tot = 104.0_f32;
                let col_desc = (w - col_cor - col_jur - col_tot - 24.0).max(110.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, col_desc, false, |ui| {
                        ui.add_space(17.0);
                        ui.add(
                            egui::Label::new(RichText::new(&nome).size(12.5).color(p.fg_primary))
                                .wrap(),
                        );
                    });
                    col_box(ui, col_cor, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&cor_v))
                                .monospace()
                                .size(12.0)
                                .color(p.fg_secondary),
                        );
                    });
                    col_box(ui, col_jur, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&jur_v))
                                .monospace()
                                .size(12.0)
                                .color(if is_positive_dec(&jur_v) {
                                    p.fg_secondary
                                } else {
                                    p.fg_muted
                                }),
                        );
                    });
                    col_box(ui, col_tot, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&tot_v))
                                .monospace()
                                .strong()
                                .size(12.0)
                                .color(p.fg_primary),
                        );
                    });
                });
            });
        }

        // Rodapé Total da Tabela 1 (linha superior reforçada 1.5px para destaque contábil)
        table_band_ex(
            ui,
            p.bg_table_total,
            Some(Stroke::new(1.5, p.border_strong)),
            None,
            6,
            |ui| {
                let w = ui.available_width().max(380.0);
                let col_cor = 104.0_f32;
                let col_jur = 84.0_f32;
                let col_tot = 104.0_f32;
                let col_desc = (w - col_cor - col_jur - col_tot - 24.0).max(110.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, col_desc, false, |ui| {
                        ui.label(
                            RichText::new("Total do Bruto Devido ao Reclamante")
                                .size(12.5)
                                .strong()
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, col_cor, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&tab.bruto_corrigido))
                                .monospace()
                                .strong()
                                .size(12.5)
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, col_jur, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&tab.bruto_juros))
                                .monospace()
                                .strong()
                                .size(12.5)
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, col_tot, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&tab.bruto_total))
                                .monospace()
                                .strong()
                                .size(13.0)
                                .color(p.fg_primary),
                        );
                    });
                });
            },
        );
    });

    if let Some(vid) = toggle_verba {
        if st.expanded_verbas.contains(&vid) {
            st.expanded_verbas.remove(&vid);
        } else {
            st.expanded_verbas.insert(vid);
        }
    }
    if let Some(idx) = goto_edit_row {
        st.editing_row = Some(idx);
        st.verba_modo = VerbaModo::Guiado;
        st.view = View::Verbas;
    }

    // Nota de percentuais (art. 832, § 3º CLT) + controle Expandir/Recolher memórias
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!(
                "Parcelas remuneratórias (INSS): {}  ·  Parcelas tributáveis (IRPF): {}",
                tab.pct_remuneratorio, tab.pct_tributavel
            ))
            .size(11.5)
            .color(p.fg_muted),
        );
        if !tab.verbas.is_empty() {
            ui.label(RichText::new("·").size(11.5).color(p.fg_muted));
            let todas_abertas = st.expanded_verbas.len() >= tab.verbas.len();
            let toggle_lbl = if todas_abertas {
                "Recolher memórias"
            } else {
                "Expandir memórias"
            };
            if ui.link(RichText::new(toggle_lbl).size(11.5)).clicked() {
                if todas_abertas {
                    st.expanded_verbas.clear();
                } else {
                    for g in &tab.verbas {
                        st.expanded_verbas.insert(g.verba_id.clone());
                    }
                }
            }
        }
    });

    ui.add_space(10.0);

    // -------------------------------------------------------------------------
    // TABELAS 2 e 3 LADO A LADO — HIERARQUIA VISUAL CONTÁBIL EM 3 NÍVEIS
    // (Cabeçalho -> Subgrupo -> Itens recuados -> Subtotal com linha forte -> Total final)
    // -------------------------------------------------------------------------
    let hdr_style = RowStyle {
        fill: p.bg_table_header,
        top_border: None,
        bottom_border: Some(Stroke::new(1.3, p.border_strong)),
        label_color: p.fg_primary,
        value_color: p.fg_primary,
        font_size: 12.5,
        indent: 0.0,
        pad_y: 6,
        bold: true,
    };
    let item_style = |val_col: Color32| RowStyle {
        fill: p.bg_surface,
        top_border: None,
        bottom_border: Some(Stroke::new(1.0, p.border)),
        label_color: p.fg_secondary,
        value_color: val_col,
        font_size: 12.0,
        indent: 12.0,
        pad_y: 4,
        bold: false,
    };
    let sub_style = |val_col: Color32, bottom: bool| RowStyle {
        fill: p.bg_table_total,
        top_border: Some(Stroke::new(1.5, p.border_strong)),
        bottom_border: bottom.then(|| Stroke::new(1.0, p.border)),
        label_color: p.fg_primary,
        value_color: val_col,
        font_size: 12.2,
        indent: 0.0,
        pad_y: 5,
        bold: true,
    };

    let render_tabela_reclamante = |ui: &mut Ui| {
        table_box(ui, p, |ui| {
            two_col_table_row(ui, hdr_style, "Créditos e Descontos do Reclamante", "Valor");

            group_caption_row(ui, p, "CRÉDITOS");
            two_col_table_row(
                ui,
                item_style(p.fg_primary),
                "Verbas",
                &format_brl(&tab.principal_total),
            );
            if tab.fgts_compoe_principal && is_positive_dec(&tab.fgts_total) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "FGTS e multa rescisória",
                    &format_brl(&tab.fgts_total),
                );
            }
            if is_positive_dec(&tab.multas_reclamante_bruto) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Multas e indenizações",
                    &format_brl(&tab.multas_reclamante_bruto),
                );
            }
            if is_positive_dec(&tab.outras_parcelas) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Outras parcelas",
                    &format_brl(&tab.outras_parcelas),
                );
            }
            two_col_table_row(
                ui,
                sub_style(p.fg_primary, true),
                "Bruto devido ao reclamante",
                &format_brl(&tab.bruto_total),
            );

            group_caption_row(ui, p, "DESCONTOS");
            let tem_desc = is_positive_dec(&tab.inss_reclamante)
                || is_positive_dec(&tab.irpf_reclamante)
                || is_positive_dec(&tab.previdencia_privada)
                || is_positive_dec(&tab.pensao_alimenticia)
                || is_positive_dec(&tab.honorarios_reclamante)
                || is_positive_dec(&tab.multas_reclamante_desconto);
            if is_positive_dec(&tab.inss_reclamante) {
                two_col_table_row(
                    ui,
                    item_style(p.danger),
                    "Contribuição social (INSS)",
                    &format!("-{}", format_brl(&tab.inss_reclamante)),
                );
            }
            if is_positive_dec(&tab.irpf_reclamante) {
                two_col_table_row(
                    ui,
                    item_style(p.danger),
                    "Imposto de renda (IRPF)",
                    &format!("-{}", format_brl(&tab.irpf_reclamante)),
                );
            }
            if is_positive_dec(&tab.previdencia_privada) {
                two_col_table_row(
                    ui,
                    item_style(p.danger),
                    "Previdência privada",
                    &format!("-{}", format_brl(&tab.previdencia_privada)),
                );
            }
            if is_positive_dec(&tab.pensao_alimenticia) {
                two_col_table_row(
                    ui,
                    item_style(p.danger),
                    "Pensão alimentícia",
                    &format!("-{}", format_brl(&tab.pensao_alimenticia)),
                );
            }
            if is_positive_dec(&tab.honorarios_reclamante) {
                two_col_table_row(
                    ui,
                    item_style(p.danger),
                    "Honorários a cargo do reclamante",
                    &format!("-{}", format_brl(&tab.honorarios_reclamante)),
                );
            }
            if is_positive_dec(&tab.multas_reclamante_desconto) {
                two_col_table_row(
                    ui,
                    item_style(p.danger),
                    "Multas a cargo do reclamante",
                    &format!("-{}", format_brl(&tab.multas_reclamante_desconto)),
                );
            }
            if !tem_desc {
                two_col_table_row(
                    ui,
                    item_style(p.fg_muted),
                    "Sem descontos apurados",
                    "R$ 0,00",
                );
            }
            let desc_txt = if is_positive_dec(&tab.descontos_reclamante) {
                format!("-{}", format_brl(&tab.descontos_reclamante))
            } else {
                "R$ 0,00".into()
            };
            two_col_table_row(
                ui,
                sub_style(
                    if is_positive_dec(&tab.descontos_reclamante) {
                        p.danger
                    } else {
                        p.fg_muted
                    },
                    false,
                ),
                "Total de descontos",
                &desc_txt,
            );
            two_col_table_row(
                ui,
                RowStyle {
                    fill: p.ok_soft,
                    top_border: Some(Stroke::new(2.0, p.ok)),
                    bottom_border: None,
                    label_color: p.ok,
                    value_color: p.ok,
                    font_size: 13.5,
                    indent: 0.0,
                    pad_y: 7,
                    bold: true,
                },
                "Líquido devido ao reclamante",
                &format_brl(&tab.liquido_reclamante),
            );
        });
    };

    let render_tabela_reclamado = |ui: &mut Ui| {
        table_box(ui, p, |ui| {
            two_col_table_row(ui, hdr_style, "Débitos do Reclamado por Credor", "Valor");

            group_caption_row(ui, p, "CREDORES PRINCIPAIS");
            two_col_table_row(
                ui,
                item_style(p.fg_primary),
                "Líquido devido ao reclamante",
                &format_brl(&tab.liquido_reclamante),
            );
            if !tab.fgts_compoe_principal && is_positive_dec(&tab.fgts_total) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Depósito FGTS e multa",
                    &format_brl(&tab.fgts_total),
                );
            }
            if is_positive_dec(&tab.multas_reclamado_fora_bruto) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Multas fora do principal",
                    &format_brl(&tab.multas_reclamado_fora_bruto),
                );
            }
            if is_positive_dec(&tab.inss_total) {
                let inss_lbl = if is_positive_dec(&tab.inss_reclamante)
                    && is_positive_dec(&tab.inss_patronal)
                {
                    "Contribuição social (empregado + patronal)"
                } else if is_positive_dec(&tab.inss_patronal) {
                    "Contribuição social (patronal)"
                } else {
                    "Contribuição social (empregado)"
                };
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    inss_lbl,
                    &format_brl(&tab.inss_total),
                );
            }
            if is_positive_dec(&tab.irpf_reclamante) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Imposto de renda (IRPF)",
                    &format_brl(&tab.irpf_reclamante),
                );
            }
            if is_positive_dec(&tab.previdencia_privada) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Previdência privada (retida)",
                    &format_brl(&tab.previdencia_privada),
                );
            }
            if is_positive_dec(&tab.pensao_alimenticia) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Pensão alimentícia (retida)",
                    &format_brl(&tab.pensao_alimenticia),
                );
            }
            if is_positive_dec(&tab.honorarios_reclamante) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Honorários retidos do reclamante",
                    &format_brl(&tab.honorarios_reclamante),
                );
            }
            if is_positive_dec(&tab.multas_reclamante_desconto) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Multas retidas do reclamante",
                    &format_brl(&tab.multas_reclamante_desconto),
                );
            }
            if is_positive_dec(&tab.honorarios_sucumbenciais_reclamado) {
                let hon_lbl = format!("Honorários sucumbenciais ({}%)", tab.honorarios_pct);
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    &hon_lbl,
                    &format_brl(&tab.honorarios_sucumbenciais_reclamado),
                );
            }
            if is_positive_dec(&tab.honorarios_periciais_reclamado) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Honorários periciais",
                    &format_brl(&tab.honorarios_periciais_reclamado),
                );
            }
            if is_positive_dec(&tab.custas_reclamado) {
                two_col_table_row(
                    ui,
                    sub_style(p.fg_primary, true),
                    "Subtotal antes das custas",
                    &format_brl(&tab.subtotal_sem_custas),
                );
                group_caption_row(ui, p, "CUSTAS");
                two_col_table_row(
                    ui,
                    RowStyle {
                        bottom_border: None,
                        ..item_style(p.fg_primary)
                    },
                    "Custas judiciais (2%)",
                    &format_brl(&tab.custas_reclamado),
                );
            }
            two_col_table_row(
                ui,
                RowStyle {
                    fill: p.info_soft,
                    top_border: Some(Stroke::new(2.0, p.info)),
                    bottom_border: None,
                    label_color: p.info,
                    value_color: p.info,
                    font_size: 13.5,
                    indent: 0.0,
                    pad_y: 7,
                    bold: true,
                },
                "Total devido pelo reclamado",
                &format_brl(&tab.total_reclamado),
            );
        });
    };

    if ui.available_width() >= 680.0 {
        ui.columns(2, |cols| {
            render_tabela_reclamante(&mut cols[0]);
            render_tabela_reclamado(&mut cols[1]);
        });
    } else {
        render_tabela_reclamante(ui);
        ui.add_space(10.0);
        render_tabela_reclamado(ui);
    }

    // Tabela 4 (condicional — igual ao PJe-Calc quando FGTS está fora do principal)
    if !tab.fgts_compoe_principal && is_positive_dec(&tab.fgts_total) {
        ui.add_space(10.0);
        table_box(ui, p, |ui| {
            two_col_table_row(ui, hdr_style, "Verbas que não compõem o Principal", "Valor");
            if is_positive_dec(&tab.fgts_depositos) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "FGTS (depósito em conta vinculada)",
                    &format_brl(&tab.fgts_depositos),
                );
            }
            if is_positive_dec(&tab.fgts_multa) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    &format!("Multa sobre FGTS ({}%)", tab.fgts_multa_pct),
                    &format_brl(&tab.fgts_multa),
                );
            }
            if is_positive_dec(&tab.fgts_multa_467) {
                two_col_table_row(
                    ui,
                    item_style(p.fg_primary),
                    "Multa do art. 467 da CLT sobre Multa do FGTS",
                    &format_brl(&tab.fgts_multa_467),
                );
            }
            two_col_table_row(
                ui,
                sub_style(p.fg_primary, false),
                "Total fora do principal",
                &format_brl(&tab.fgts_total),
            );
        });
    }

    // Faixa enxuta de conferência jurisprudencial (TRT4 / TST)
    if let Some(conf) = st.last_conformidade.clone() {
        ui.add_space(12.0);
        let d = &conf["resumo"]["diagnostico_cenario"];
        let nc = d["nao_conformes"].as_u64().unwrap_or(0);
        let al = d["alertas"].as_u64().unwrap_or(0);
        let ok = d["conformes"].as_u64().unwrap_or(0);
        let (icon, col, txt) = if nc > 0 {
            (
                Icon::Error,
                p.danger,
                format!("Atenção: {nc} divergência(s) frente às OJs do TRT4 e Súmulas do TST."),
            )
        } else if al > 0 {
            (
                Icon::Alert,
                p.warn,
                format!("{al} ponto(s) de atenção frente ao TRT4 e TST."),
            )
        } else {
            (
                Icon::Check,
                p.ok,
                format!(
                    "Critérios conferidos com as OJs da SEEx/TRT4 e Súmulas do TST ({ok} regras)."
                ),
            )
        };
        inline_panel(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                icons::draw_inline(ui, icon, 14.0, col);
                ui.label(RichText::new(txt).size(12.5).color(col).strong());
                if ui.link("Ver jurisprudência").clicked() {
                    st.view = View::Jurisprudencia;
                }
            });
        });
    }
}

// =============================================================================
// 2. PASSO 1 — DADOS DO CÁLCULO E PERÍODOS
// =============================================================================
fn view_contrato(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "1. Dados do cálculo",
        Some(
            "Informe as datas do vínculo e o salário. O aviso prévio, as férias e o 13º são calculados na hora.",
        ),
    );

    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Datas e remuneração");
        ui.columns(4, |c| {
            input_field(
                &mut c[0],
                p,
                "Admissão",
                &mut st.admissao,
                "DD/MM/AAAA ou AAAA-MM-DD",
                true,
            );
            input_field(
                &mut c[1],
                p,
                "Demissão",
                &mut st.demissao,
                "DD/MM/AAAA ou AAAA-MM-DD",
                true,
            );
            input_field(
                &mut c[2],
                p,
                "Ajuizamento",
                &mut st.ajuizamento,
                "DD/MM/AAAA ou AAAA-MM-DD",
                true,
            );
            input_field(
                &mut c[3],
                p,
                "Salário mensal (R$)",
                &mut st.salario_mensal,
                "3.000,00 ou 3000.00",
                true,
            );
        });
        ui.add_space(8.0);
        ui.columns(3, |c| {
            c[0].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Estado / Comarca");
                let atual_lbl = st.municipio_label();
                egui::ComboBox::from_id_salt("contrato_uf_cb")
                    .width(ui.available_width())
                    .selected_text(atual_lbl)
                    .show_ui(ui, |ui| {
                        for (uf, _, nome) in CAPITAIS_PJECALC {
                            ui.selectable_value(
                                &mut st.uf,
                                (*uf).to_owned(),
                                format!("{uf} — {nome}"),
                            );
                        }
                    });
            });
            input_field(
                &mut c[1],
                p,
                "Data da liquidação",
                &mut st.data_liquidacao,
                "2026-12-11",
                true,
            );
            input_field(
                &mut c[2],
                p,
                "Aviso informado (dias, opcional)",
                &mut st.aviso_informado,
                "automático",
                true,
            );
        });
        ui.add_space(10.0);
        hairline(ui, p);
        ui.add_space(8.0);
        render_jornada_limites_bloco(ui, st, p, "contrato", true);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut st.sabado_util, "Sábado é dia útil");
            ui.checkbox(
                &mut st.projetar_aviso,
                "Projetar aviso prévio (Lei 12.506/11)",
            );
            ui.checkbox(&mut st.regime_parcial, "Regime de tempo parcial");
            let prev_presc = st.prescricao_quinquenal;
            ui.checkbox(
                &mut st.prescricao_quinquenal,
                "Prescrição quinquenal (5 anos do ajuizamento)",
            );
            if st.prescricao_quinquenal != prev_presc {
                st.run_periodos(true);
            }
        });

        if let Some(marco) = st.marco_prescricional_str() {
            ui.add_space(6.0);
            let m_presc = st
                .last_periodos
                .as_ref()
                .and_then(|lp| lp["prescricao_quinquenal"]["meses_prescritos"].as_u64())
                .unwrap_or(0);
            ui.horizontal_wrapped(|ui| {
                badge(
                    ui,
                    p,
                    &format!(
                        "Marco prescricional: {} ({m_presc} {})",
                        format_date_br(&marco),
                        if m_presc == 1 {
                            "mês prescrito"
                        } else {
                            "meses prescritos"
                        }
                    ),
                    BadgeTone::Warn,
                );
                if subtle_button(ui, p, "Aplicar corte prescricional às verbas").clicked() {
                    st.aplicar_corte_prescricional();
                }
            });
        }

        ui.add_space(12.0);
        hairline(ui, p);
        ui.add_space(10.0);
        section_heading(
            ui,
            p,
            "Identificação do processo (opcional — usada ao exportar .pjc)",
        );
        ui.columns(3, |c| {
            input_field(
                &mut c[0],
                p,
                "Número do processo (CNJ)",
                &mut st.numero_cnj,
                "0020662-24.2026.5.04.0523",
                true,
            );
            input_field(
                &mut c[1],
                p,
                "Reclamante",
                &mut st.reclamante,
                "Nome completo",
                false,
            );
            input_field(
                &mut c[2],
                p,
                "Reclamada",
                &mut st.reclamado,
                "Razão social",
                false,
            );
        });

        ui.add_space(8.0);
        ui.columns(2, |c| {
            input_field(
                &mut c[0],
                p,
                "Feriados no período (opcional, separados por vírgula)",
                &mut st.feriados_csv,
                "2026-01-01, 2026-04-21",
                true,
            );
            input_field(
                &mut c[1],
                p,
                "Faltas injustificadas (opcional, separadas por vírgula)",
                &mut st.faltas_csv,
                "AAAA-MM-DD",
                true,
            );
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if subtle_button(
                ui,
                p,
                &format!("Carregar feriados oficiais ({} / TBFERIADO)", st.uf),
            )
            .clicked()
            {
                st.carregar_feriados_oficiais();
            }
            ui.checkbox(
                &mut st.incluir_pontos_facultativos,
                "Incluir pontos facultativos (Carnaval, Corpus Christi)",
            );
            if !st.feriados_oficiais_nomes.is_empty() {
                badge(
                    ui,
                    p,
                    &format!("{} feriados carregados", st.feriados_oficiais_nomes.len()),
                    BadgeTone::Ok,
                );
            }
        });

        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, p, "Calcular períodos").clicked() {
                st.run_periodos(false);
            }
            if secondary_button(ui, p, "Gerar verbas rescisórias automaticamente").clicked() {
                st.run_periodos(true);
                st.generate_rescisorias_from_periodos();
            }
            if subtle_button(ui, p, "Avançar para 2. Verbas").clicked() {
                st.run_periodos(true);
                st.view = View::Verbas;
            }
        });
    });

    ui.add_space(12.0);

    // Histórico Salarial (alimenta bases mensais, FGTS e INSS sobre salários pagos — Súmula 368, III, TST)
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Histórico salarial (evolução remuneratória)")
                    .size(14.5)
                    .strong()
                    .color(p.fg_primary),
            );
            if !st.historico_salarial.is_empty() {
                badge(
                    ui,
                    p,
                    &format!("{} faixa(s) · INSS marginal ativo", st.historico_salarial.len()),
                    BadgeTone::Ok,
                );
            }
        });
        ui.add_space(3.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Opcional: informe a evolução dos salários pagos para abastecer bases mensais, FGTS e apurar o INSS pela diferença até o teto do RGPS (Súmula 368, III, TST).",
                )
                .size(12.0)
                .color(p.fg_muted),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        ui.columns(4, |c| {
            input_field(&mut c[0], p, "Início (AAAA-MM)", &mut st.hist_inicio, "2025-01", true);
            input_field(&mut c[1], p, "Fim (AAAA-MM)", &mut st.hist_fim, "2026-01", true);
            input_field(&mut c[2], p, "Rubrica", &mut st.hist_desc, "Salário Base", false);
            input_field(&mut c[3], p, "Valor mensal (R$)", &mut st.hist_valor, "3.000,00", true);
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut st.hist_inss, "Incide INSS (salário pago)");
            ui.checkbox(&mut st.hist_fgts, "Incide FGTS");
            if primary_button(ui, p, "+ Adicionar faixa").clicked() {
                st.add_historico_faixa();
            }
            if secondary_button(ui, p, "Preencher com salário atual").clicked() {
                st.fill_historico_com_salario_atual();
            }
            let csv_lbl = if st.show_hist_csv {
                "Fechar colagem CSV"
            } else {
                "Colar holerite (CSV)"
            };
            if subtle_button(ui, p, csv_lbl).clicked() {
                st.show_hist_csv = !st.show_hist_csv;
            }
            if !st.historico_salarial.is_empty()
                && secondary_button(ui, p, "Gerar FGTS do histórico").clicked()
            {
                st.gerar_fgts_do_historico();
            }
        });

        if st.show_hist_csv {
            ui.add_space(8.0);
            inline_panel(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Cole linhas do Excel/holerite: AAAA-MM;Valor ou MM/AAAA;Rubrica;Valor")
                        .size(12.0)
                        .color(p.fg_muted),
                );
                ui.add_space(4.0);
                ui.add(
                    TextEdit::multiline(&mut st.hist_csv)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text("2025-01;Salário Base;3.000,00\n2025-07;Salário Base;3.300,00"),
                );
                ui.add_space(6.0);
                if primary_button(ui, p, "Importar faixas").clicked() {
                    st.import_historico_csv();
                }
            });
        }

        if !st.historico_salarial.is_empty() {
            ui.add_space(8.0);
            let mut rem_h: Option<usize> = None;
            for (i, h) in st.historico_salarial.iter().enumerate() {
                let w = ui.available_width().max(360.0);
                let act_w = 72.0;
                let val_w = 104.0;
                let info_w = (w - act_w - val_w - 20.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, info_w, false, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("{} a {}", h.inicio, h.fim))
                                    .monospace()
                                    .size(12.0)
                                    .color(p.fg_muted),
                            );
                            ui.label(
                                RichText::new(&h.descricao)
                                    .strong()
                                    .size(12.5)
                                    .color(p.fg_primary),
                            );
                            if h.incide_inss {
                                badge(ui, p, "INSS", BadgeTone::Info);
                            }
                            if h.incide_fgts {
                                badge(ui, p, "FGTS", BadgeTone::Ok);
                            }
                        });
                    });
                    col_box(ui, val_w, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&h.valor))
                                .monospace()
                                .strong()
                                .size(12.5)
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, act_w, true, |ui| {
                        if danger_button(ui, p, "Excluir").clicked() {
                            rem_h = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = rem_h {
                st.remove_historico_faixa(i);
            }
        }
    });

    if let Some(err) = &st.err_periodos {
        ui.add_space(10.0);
        notice_bar(ui, p, BadgeTone::Danger, "Verifique as datas:", err);
    }

    if let Some(per) = st.last_periodos.clone() {
        ui.add_space(12.0);
        section_frame(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(ui, p, "Períodos apurados");
            let fim_proj = per["fim_para_avos"].as_str().unwrap_or("");
            let dias_av = per["aviso_previo"]["dias"].as_u64();
            charts::contract_timeline(
                ui,
                p,
                &st.admissao,
                &st.demissao,
                fim_proj,
                &st.ajuizamento,
                dias_av,
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                badge(
                    ui,
                    p,
                    &format!("Aviso prévio: {} dias", dias_av.unwrap_or(0)),
                    BadgeTone::Info,
                );
                if let Some(est) = per["aviso_previo"]["estimativa_bruta"].as_str() {
                    badge(
                        ui,
                        p,
                        &format!("Estimativa do aviso: {}", format_brl(est)),
                        BadgeTone::Ok,
                    );
                }
                badge(
                    ui,
                    p,
                    &format!(
                        "Meses para seguro-desemprego: {}",
                        per["meses_para_seguro_desemprego"].as_u64().unwrap_or(0)
                    ),
                    BadgeTone::Neutral,
                );
            });

            ui.add_space(12.0);
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(
                        RichText::new("Férias por período aquisitivo")
                            .strong()
                            .size(13.5),
                    );
                    ui.add_space(6.0);
                    if let Some(ferias) = per["ferias"].as_array() {
                        for (idx_f, f) in ferias.iter().enumerate() {
                            let ini = f["inicio"].as_str().unwrap_or("");
                            let fim = f["fim"].as_str().unwrap_or("");
                            let avos = f["avos"].as_u64().unwrap_or(0);
                            let bruto = f["estimativa_bruta"].as_str().unwrap_or("0.00");
                            let terco = f["estimativa_terco"].as_str().unwrap_or("0.00");
                            let key = format!("{ini}..{fim}");
                            let status = st.ferias_status.entry(key.clone()).or_insert(
                                if f["prescrita"].as_bool().unwrap_or(false) {
                                    FeriasStatus::Prescrita
                                } else {
                                    FeriasStatus::Indenizar
                                },
                            );
                            kv_row(
                                ui,
                                p,
                                &format!(
                                    "{} a {} ({avos}/12)",
                                    format_date_br(ini),
                                    format_date_br(fim)
                                ),
                                &format_brl(bruto),
                                p.fg_primary,
                                false,
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("+ 1/3: {}", format_brl(terco)))
                                        .size(11.5)
                                        .color(p.fg_muted),
                                );
                                egui::ComboBox::from_id_salt(("ferias_status_cb", idx_f))
                                    .width(152.0)
                                    .selected_text(status.label())
                                    .show_ui(ui, |ui| {
                                        for opt in [
                                            FeriasStatus::Indenizar,
                                            FeriasStatus::Gozada,
                                            FeriasStatus::EmDobro,
                                            FeriasStatus::Prescrita,
                                        ] {
                                            ui.selectable_value(status, opt, opt.label());
                                        }
                                    });
                            });
                            ui.add_space(6.0);
                        }
                    }
                });
                cols[1].vertical(|ui| {
                    ui.label(RichText::new("13º salário por ano").strong().size(13.5));
                    ui.add_space(6.0);
                    if let Some(decs) = per["decimo_terceiro"].as_array() {
                        for d in decs {
                            let ano = d["ano"].as_i64().unwrap_or(0);
                            let avos = d["avos"].as_u64().unwrap_or(0);
                            let bruto = d["estimativa_bruta"].as_str().unwrap_or("0.00");
                            kv_row(
                                ui,
                                p,
                                &format!("Ano {ano} ({avos}/12 avos)"),
                                &format_brl(bruto),
                                p.fg_primary,
                                false,
                            );
                            ui.add_space(4.0);
                        }
                    }
                });
            });
        });
    }
}

// =============================================================================
// 3. PASSO 2 — VERBAS DO CÁLCULO (Assistente guiado + Horas extras + Planilha)
// =============================================================================
fn view_verbas(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "2. Verbas do cálculo",
        Some(
            "Adicione cada parcela deferida usando os botões abaixo. O cálculo e os encargos atualizam automaticamente.",
        ),
    );

    // Seletor claro de modo de trabalho
    ui.horizontal_wrapped(|ui| {
        let mode_btn = |ui: &mut Ui, active: bool, lbl: &str| {
            if active {
                primary_button(ui, p, lbl)
            } else {
                secondary_button(ui, p, lbl)
            }
        };
        if mode_btn(
            ui,
            st.verba_modo == VerbaModo::Guiado,
            &format!("Verbas ({})", st.calc_rows.len()),
        )
        .clicked()
        {
            st.verba_modo = VerbaModo::Guiado;
        }
        if mode_btn(
            ui,
            st.verba_modo == VerbaModo::CartaoPonto,
            "Cartão de ponto",
        )
        .clicked()
        {
            st.verba_modo = VerbaModo::CartaoPonto;
        }
        if mode_btn(
            ui,
            st.verba_modo == VerbaModo::HorasExtras,
            "Simular horas extras",
        )
        .clicked()
        {
            st.verba_modo = VerbaModo::HorasExtras;
        }
        if mode_btn(
            ui,
            st.verba_modo == VerbaModo::Planilha,
            "Modo planilha avançado",
        )
        .clicked()
        {
            st.verba_modo = VerbaModo::Planilha;
        }
        if !st.calc_rows.is_empty() {
            let lote_lbl = if st.show_batch_bar {
                "Ocultar alteração em lote"
            } else {
                "Alteração em lote"
            };
            if subtle_button(ui, p, lote_lbl).clicked() {
                st.show_batch_bar = !st.show_batch_bar;
            }
        }
        if st.can_undo() {
            let hint = st
                .undo_stack
                .last()
                .map(|s| format!("Desfazer: {} (Ctrl+Z)", s.label))
                .unwrap_or_else(|| "Desfazer (Ctrl+Z)".into());
            if subtle_button(ui, p, "Desfazer")
                .on_hover_text(hint)
                .clicked()
            {
                st.undo();
            }
        }
    });

    if st.show_batch_bar && !st.calc_rows.is_empty() {
        ui.add_space(10.0);
        render_batch_edit_panel(ui, st, p);
    }

    ui.add_space(12.0);

    match st.verba_modo {
        VerbaModo::Guiado => view_verbas_guiado(ui, st, p),
        VerbaModo::CartaoPonto => view_cartao_ponto(ui, st, p),
        VerbaModo::HorasExtras => view_horas_extras(ui, st, p),
        VerbaModo::Planilha => view_verbas_planilha(ui, st, p),
    }
}

fn view_verbas_guiado(ui: &mut Ui, st: &mut AppState, p: Palette) {
    // Barra de adição rápida em linguagem humana
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Adicionar parcela ao cálculo");
        ui.horizontal_wrapped(|ui| {
            for (kind, lbl) in [
                (BuilderKind::Expresso, "Expresso (checklist)"),
                (BuilderKind::SaldoSalario, "+ Saldo de salário"),
                (BuilderKind::AvisoPrevio, "+ Aviso prévio"),
                (BuilderKind::FeriasComTerco, "+ Férias + 1/3"),
                (BuilderKind::DecimoTerceiro, "+ 13º salário"),
                (BuilderKind::Multa477, "+ Multa art. 477"),
                (BuilderKind::FgtsContrato, "+ FGTS do contrato"),
                (BuilderKind::Personalizada, "+ Outra verba / TRT8"),
                (BuilderKind::ColarExcel, "Colar do Excel"),
            ] {
                let active = st.draft.ativo == Some(kind);
                let resp = if active {
                    primary_button(ui, p, lbl)
                } else if kind == BuilderKind::Expresso {
                    secondary_button(ui, p, lbl)
                } else {
                    subtle_button(ui, p, lbl)
                };
                if resp.clicked() {
                    if active {
                        st.draft.ativo = None;
                    } else {
                        st.open_builder(kind);
                    }
                }
            }
        });

        // Formulário contextual focado para a parcela escolhida
        if let Some(kind) = st.draft.ativo {
            ui.add_space(12.0);
            inline_panel(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                render_verba_builder(ui, st, p, kind);
            });
        }
    });

    if let Some(err) = &st.err_calc {
        ui.add_space(10.0);
        notice_bar(ui, p, BadgeTone::Danger, "Não foi possível calcular:", err);
    }

    ui.add_space(12.0);

    // Lista limpa e legível das verbas já lançadas
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Parcelas incluídas");

        if st.calc_rows.len() > 6 {
            ui.add(
                TextEdit::singleline(&mut st.verba_filter)
                    .hint_text("Filtrar parcelas por nome ou mês (ex.: 2026-01, férias)...")
                    .desired_width(320.0),
            );
            ui.add_space(6.0);
        }

        if st.calc_rows.is_empty() {
            ui.label(
                RichText::new(
                    "Nenhuma verba adicionada ainda. Escolha uma parcela acima para começar.",
                )
                .color(p.fg_muted),
            );
        } else {
            let ocorrs = st
                .last_calc
                .as_ref()
                .and_then(|c| c["ocorrencias"].as_array())
                .cloned()
                .unwrap_or_default();
            let mut remove_idx: Option<usize> = None;
            let mut duplicate_idx: Option<usize> = None;
            let mut edit_toggle: Option<usize> = None;
            let filtro_v = st.verba_filter.trim().to_lowercase();

            for i in 0..st.calc_rows.len() {
                let row = st.calc_rows[i].clone();
                if !filtro_v.is_empty()
                    && !row.titulo.to_lowercase().contains(&filtro_v)
                    && !row.competencia.to_lowercase().contains(&filtro_v)
                {
                    continue;
                }
                let res = ocorrs.get(i);
                let val_tot = res.and_then(|o| o["com_juros"].as_str()).unwrap_or("0.00");
                let val_nom = res.and_then(|o| o["diferenca"].as_str()).unwrap_or("0.00");

                let total_w = ui.available_width().max(420.0);
                let act_w = 200.0;
                let val_w = 112.0;
                let info_w = (total_w - act_w - val_w - 24.0).max(140.0);

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(info_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.set_min_width(info_w);
                            ui.set_max_width(info_w);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&row.titulo)
                                        .strong()
                                        .size(13.5)
                                        .color(p.fg_primary),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{} · {} · Nominal {}",
                                        row.competencia,
                                        humanize_formula(&row),
                                        format_brl(val_nom)
                                    ))
                                    .size(12.0)
                                    .color(p.fg_muted),
                                )
                                .wrap(),
                            );
                            ui.horizontal_wrapped(|ui| {
                                if row.inc_inss {
                                    badge(ui, p, "INSS", BadgeTone::Info);
                                }
                                if row.inc_irpf {
                                    badge(ui, p, "IRPF", BadgeTone::Info);
                                }
                                if row.inc_fgts {
                                    badge(ui, p, "FGTS", BadgeTone::Ok);
                                }
                                if !row.inc_inss && !row.inc_irpf && !row.inc_fgts {
                                    badge(ui, p, "Isenta", BadgeTone::Neutral);
                                }
                            });
                        },
                    );
                    col_box(ui, val_w, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(val_tot))
                                .monospace()
                                .strong()
                                .size(13.5)
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, act_w, true, |ui| {
                        if danger_button(ui, p, "Excluir").clicked() {
                            remove_idx = Some(i);
                        }
                        if subtle_button(ui, p, "Duplicar").clicked() {
                            duplicate_idx = Some(i);
                        }
                        let lbl = if st.editing_row == Some(i) {
                            "Fechar"
                        } else {
                            "Editar"
                        };
                        if subtle_button(ui, p, lbl).clicked() {
                            edit_toggle = Some(i);
                        }
                    });
                });

                // Editor inline limpo para a verba selecionada
                if st.editing_row == Some(i) {
                    ui.add_space(6.0);
                    inline_panel(p).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let r = &mut st.calc_rows[i];
                        ui.columns(3, |c| {
                            input_field(&mut c[0], p, "Nome da verba", &mut r.titulo, "", false);
                            input_field(
                                &mut c[1],
                                p,
                                "Mês (AAAA-MM)",
                                &mut r.competencia,
                                "2026-01",
                                true,
                            );
                            input_field(&mut c[2], p, "Valor já pago (R$)", &mut r.pago, "0", true);
                        });
                        ui.add_space(6.0);
                        ui.columns(4, |c| {
                            let base_lbl = match r.tipo.as_str() {
                                "informada" => "Valor devido (R$)",
                                "reflexo" => "Verba base",
                                _ => "Salário / Base (R$)",
                            };
                            input_field(&mut c[0], p, base_lbl, &mut r.base, "3000.00", true);
                            input_field(&mut c[1], p, "Divisor", &mut r.divisor, "30", true);
                            input_field(&mut c[2], p, "Quantidade", &mut r.quantidade, "30", true);
                            input_field(
                                &mut c[3],
                                p,
                                "Multiplicador",
                                &mut r.multiplicador,
                                "1",
                                true,
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut r.inc_inss, "Incide INSS");
                            ui.checkbox(&mut r.inc_irpf, "Incide IRPF");
                            ui.checkbox(&mut r.inc_fgts, "Incide FGTS");
                            ui.checkbox(&mut r.zerar_negativo, "Zerar se negativo");
                        });
                        ui.add_space(8.0);
                        if primary_button(ui, p, "Salvar alterações").clicked() {
                            st.editing_row = None;
                            st.recalc_pipeline(false);
                        }
                    });
                }

                ui.add_space(6.0);
                hairline(ui, p);
            }

            if let Some(i) = edit_toggle {
                st.editing_row = if st.editing_row == Some(i) {
                    None
                } else {
                    Some(i)
                };
            }
            if let Some(i) = duplicate_idx {
                st.duplicate_calc_row(i);
            }
            if let Some(i) = remove_idx {
                st.push_undo("Excluir verba");
                let removed_id = st.calc_rows[i].verba.clone();
                st.calc_rows.remove(i);
                for fg in &mut st.fgts_rows {
                    let novas: Vec<&str> = fg
                        .bases
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && *s != removed_id)
                        .collect();
                    fg.bases = novas.join(", ");
                }
                st.editing_row = None;
                st.recalc_pipeline(true);
            }

            ui.add_space(8.0);
            let sub_verbas = st
                .last_calc
                .as_ref()
                .and_then(|c| c["principal"]["com_juros"].as_str())
                .unwrap_or("0.00");
            kv_row(
                ui,
                p,
                "Subtotal das verbas (atualizado)",
                &format_brl(sub_verbas),
                p.fg_primary,
                true,
            );
        }

        // Resumo de FGTS lançados
        if !st.fgts_rows.is_empty() {
            ui.add_space(12.0);
            ui.label(
                RichText::new(format!(
                    "Depósitos de FGTS ({} competência(s))",
                    st.fgts_rows.len()
                ))
                .strong()
                .size(13.5),
            );
            ui.add_space(4.0);
            let mut rem_fgts: Option<usize> = None;
            let deps = st
                .last_calc
                .as_ref()
                .and_then(|c| c["depositos"].as_array())
                .cloned()
                .unwrap_or_default();
            for (i, fg) in st.fgts_rows.iter().enumerate() {
                let cor = deps
                    .get(i)
                    .and_then(|d| d["corrigido"].as_str())
                    .unwrap_or("0.00");
                let desc = if fg.bases.trim().is_empty() {
                    format!(
                        "{} · {}% sobre histórico {}",
                        fg.competencia,
                        fg.aliquota,
                        format_brl(&fg.base_historico)
                    )
                } else {
                    format!(
                        "{} · {}% sobre verbas ({})",
                        fg.competencia, fg.aliquota, fg.bases
                    )
                };
                let w = ui.available_width().max(360.0);
                let act_w = 72.0;
                let val_w = 104.0;
                let lbl_w = (w - act_w - val_w - 20.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, lbl_w, false, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(desc).size(12.5).color(p.fg_secondary))
                                .wrap(),
                        );
                    });
                    col_box(ui, val_w, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(cor))
                                .monospace()
                                .size(12.5)
                                .color(p.fg_primary),
                        );
                    });
                    col_box(ui, act_w, true, |ui| {
                        if danger_button(ui, p, "Excluir").clicked() {
                            rem_fgts = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = rem_fgts {
                st.fgts_rows.remove(i);
                st.recalc_pipeline(true);
            }
        }

        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, p, "Aplicar correção e juros").clicked() {
                st.apply_indices_to_calc();
            }
            if primary_button(ui, p, "Avançar para 3. Correção e juros").clicked() {
                st.view = View::CorrecaoJuros;
            }
        });
    });
}

fn render_batch_edit_panel(ui: &mut Ui, st: &mut AppState, p: Palette) {
    inline_panel(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let matches = st.batch_matching_indices().len();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Alteração em lote nas ocorrências")
                    .strong()
                    .size(13.5)
                    .color(p.fg_primary),
            );
            badge(
                ui,
                p,
                &format!(
                    "{matches} {}",
                    if matches == 1 {
                        "ocorrência selecionada"
                    } else {
                        "ocorrências selecionadas"
                    }
                ),
                if matches > 0 {
                    BadgeTone::Info
                } else {
                    BadgeTone::Neutral
                },
            );
        });
        ui.add_space(6.0);

        let mut verbas_unicas: Vec<(String, String)> = Vec::new();
        for r in &st.calc_rows {
            if !verbas_unicas.iter().any(|(id, _)| id == &r.verba) {
                verbas_unicas.push((r.verba.clone(), r.titulo.clone()));
            }
        }

        ui.columns(4, |c| {
            c[0].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Filtrar verba");
                let sel_lbl = if st.batch.verba_alvo.is_empty() {
                    "Todas as verbas".to_owned()
                } else {
                    verbas_unicas
                        .iter()
                        .find(|(id, _)| id == &st.batch.verba_alvo)
                        .map(|(_, t)| t.clone())
                        .unwrap_or_else(|| st.batch.verba_alvo.clone())
                };
                egui::ComboBox::from_id_salt("batch_verba_cb")
                    .width(ui.available_width())
                    .selected_text(sel_lbl)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut st.batch.verba_alvo,
                            String::new(),
                            "Todas as verbas",
                        );
                        for (id, titulo) in &verbas_unicas {
                            ui.selectable_value(&mut st.batch.verba_alvo, id.clone(), titulo);
                        }
                    });
            });
            input_field(
                &mut c[1],
                p,
                "De (AAAA-MM)",
                &mut st.batch.de,
                "início",
                true,
            );
            input_field(
                &mut c[2],
                p,
                "Até (AAAA-MM)",
                &mut st.batch.ate,
                "fim",
                true,
            );
            c[3].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Ação em lote");
                egui::ComboBox::from_id_salt("batch_campo_cb")
                    .width(ui.available_width())
                    .selected_text(st.batch.campo.label())
                    .show_ui(ui, |ui| {
                        for op in [
                            BatchCampo::Base,
                            BatchCampo::Divisor,
                            BatchCampo::Multiplicador,
                            BatchCampo::Quantidade,
                            BatchCampo::Pago,
                            BatchCampo::AbatimentoGlobalOj415,
                            BatchCampo::Indice,
                            BatchCampo::Juros,
                            BatchCampo::Excluir,
                        ] {
                            ui.selectable_value(&mut st.batch.campo, op, op.label());
                        }
                    });
            });
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if st.batch.campo != BatchCampo::Excluir {
                let hint = match st.batch.campo {
                    BatchCampo::AbatimentoGlobalOj415 => "Total pago global (ex.: 1.500,00)",
                    BatchCampo::Indice => "Ex.: 1.0825",
                    BatchCampo::Juros => "Ex.: 4.50",
                    _ => "Novo valor (ex.: 3.200,00)",
                };
                ui.add(
                    TextEdit::singleline(&mut st.batch.valor)
                        .font(egui::TextStyle::Monospace)
                        .hint_text(hint)
                        .desired_width(220.0),
                );
            }
            let acao_lbl = if st.batch.campo == BatchCampo::Excluir {
                format!("Excluir {matches} ocorrência(s)")
            } else {
                format!("Aplicar a {matches} ocorrência(s)")
            };
            let clicked = if st.batch.campo == BatchCampo::Excluir {
                danger_button(ui, p, &acao_lbl).clicked()
            } else {
                primary_button(ui, p, &acao_lbl).clicked()
            };
            if clicked {
                st.apply_batch_edit();
            }
            if subtle_button(ui, p, "Fechar").clicked() {
                st.show_batch_bar = false;
            }
        });
    });
}

fn render_verba_builder(ui: &mut Ui, st: &mut AppState, p: Palette, kind: BuilderKind) {
    let titulo_form = match kind {
        BuilderKind::Expresso => "Lançamento Expresso — Verbas e Reflexos em 1 clique",
        BuilderKind::SaldoSalario => "Adicionar saldo de salário",
        BuilderKind::AvisoPrevio => "Adicionar aviso prévio indenizado",
        BuilderKind::FeriasComTerco => "Adicionar férias proporcionais ou vencidas",
        BuilderKind::DecimoTerceiro => "Adicionar 13º salário proporcional",
        BuilderKind::Multa477 => "Adicionar multa do art. 477, § 8º, da CLT",
        BuilderKind::FgtsContrato => "Adicionar FGTS mensal do contrato",
        BuilderKind::Personalizada => "Adicionar outra verba ou modelo oficial TRT8",
        BuilderKind::ColarExcel => "Colar linhas do Excel ou CSV",
    };
    ui.label(
        RichText::new(titulo_form)
            .strong()
            .size(13.5)
            .color(p.fg_primary),
    );
    ui.add_space(6.0);

    match kind {
        BuilderKind::Expresso => {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Pacotes prontos:")
                        .size(12.0)
                        .color(p.fg_muted),
                );
                if subtle_button(ui, p, "Rescisão sem justa causa").clicked() {
                    st.apply_expresso_preset("rescisao");
                }
                if subtle_button(ui, p, "Horas extras 50% + reflexos").clicked() {
                    st.apply_expresso_preset("horas_extras");
                }
                if subtle_button(ui, p, "Insalubridade + reflexos").clicked() {
                    st.apply_expresso_preset("insalubridade");
                }
                if subtle_button(ui, p, "Diferenças salariais + reflexos").clicked() {
                    st.apply_expresso_preset("diferencas");
                }
            });
            ui.add_space(8.0);
            ui.columns(3, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Mês inicial (AAAA-MM)",
                    &mut st.expresso.inicio,
                    "2025-01",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Mês final (AAAA-MM)",
                    &mut st.expresso.fim,
                    "2026-01",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Salário mensal (R$)",
                    &mut st.expresso.salario,
                    "3.000,00",
                    true,
                );
            });
            ui.add_space(8.0);
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(
                        RichText::new("Verbas rescisórias (mês da demissão)")
                            .strong()
                            .size(12.5),
                    );
                    ui.add_space(4.0);
                    ui.checkbox(&mut st.expresso.inc_saldo, "Saldo de salário");
                    ui.checkbox(&mut st.expresso.inc_aviso, "Aviso prévio indenizado");
                    ui.checkbox(&mut st.expresso.inc_ferias, "Férias proporcionais + 1/3");
                    ui.checkbox(&mut st.expresso.inc_decimo, "13º salário proporcional");
                    ui.checkbox(
                        &mut st.expresso.inc_multa477,
                        "Multa do art. 477, § 8º, CLT",
                    );
                    ui.checkbox(
                        &mut st.expresso.inc_fgts_contrato,
                        "FGTS mensal do contrato (8%)",
                    );
                });
                cols[1].vertical(|ui| {
                    ui.label(
                        RichText::new("Verba mensal recorrente e reflexos")
                            .strong()
                            .size(12.5),
                    );
                    ui.add_space(4.0);
                    egui::ComboBox::from_id_salt("expresso_recorrente_cb")
                        .width(ui.available_width())
                        .selected_text(st.expresso.recorrente.label())
                        .show_ui(ui, |ui| {
                            for opt in [
                                ExpressoRecorrente::Nenhuma,
                                ExpressoRecorrente::HorasExtras50,
                                ExpressoRecorrente::HorasExtras100,
                                ExpressoRecorrente::Insalubridade20Sm,
                                ExpressoRecorrente::Periculosidade30,
                                ExpressoRecorrente::DiferencaSalarial,
                            ] {
                                ui.selectable_value(&mut st.expresso.recorrente, opt, opt.label());
                            }
                        });
                    if st.expresso.recorrente != ExpressoRecorrente::Nenhuma {
                        ui.add_space(6.0);
                        let (lbl_q, show_div) = match st.expresso.recorrente {
                            ExpressoRecorrente::HorasExtras50
                            | ExpressoRecorrente::HorasExtras100 => ("Horas extras/mês", true),
                            ExpressoRecorrente::Insalubridade20Sm => {
                                ("Grau (%: 10, 20 ou 40)", false)
                            }
                            ExpressoRecorrente::Periculosidade30 => ("Percentual (%)", false),
                            ExpressoRecorrente::DiferencaSalarial => {
                                ("Diferença mensal (R$)", false)
                            }
                            ExpressoRecorrente::Nenhuma => ("", false),
                        };
                        if show_div {
                            ui.columns(2, |c| {
                                input_field(
                                    &mut c[0],
                                    p,
                                    lbl_q,
                                    &mut st.expresso.rec_qtd_ou_valor,
                                    "15",
                                    true,
                                );
                                input_field(
                                    &mut c[1],
                                    p,
                                    "Divisor",
                                    &mut st.expresso.rec_divisor,
                                    "220",
                                    true,
                                );
                            });
                        } else {
                            input_field(
                                ui,
                                p,
                                lbl_q,
                                &mut st.expresso.rec_qtd_ou_valor,
                                "20",
                                true,
                            );
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Reflexos automáticos:")
                                .size(12.0)
                                .color(p.fg_muted),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if matches!(
                                st.expresso.recorrente,
                                ExpressoRecorrente::HorasExtras50
                                    | ExpressoRecorrente::HorasExtras100
                            ) {
                                ui.checkbox(&mut st.expresso.ref_dsr, "DSR (OJ 394)");
                            }
                            ui.checkbox(&mut st.expresso.ref_decimo, "13º salário");
                            ui.checkbox(&mut st.expresso.ref_ferias, "Férias + 1/3");
                            ui.checkbox(&mut st.expresso.ref_aviso, "Aviso prévio");
                            ui.checkbox(&mut st.expresso.ref_fgts, "FGTS");
                        });
                    }
                });
            });
            if st.prescricao_quinquenal {
                ui.add_space(6.0);
                ui.checkbox(
                    &mut st.expresso.respeitar_prescricao,
                    "Ignorar automaticamente meses anteriores ao marco prescricional",
                );
            }
        }
        BuilderKind::SaldoSalario => {
            ui.columns(4, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Mês (AAAA-MM)",
                    &mut st.draft.competencia,
                    "2026-09",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Dias trabalhados",
                    &mut st.draft.quantidade,
                    "24",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Salário mensal (R$)",
                    &mut st.draft.salario,
                    "3000.00",
                    true,
                );
                input_field(
                    &mut c[3],
                    p,
                    "Valor já pago (R$)",
                    &mut st.draft.pago,
                    "0",
                    true,
                );
            });
        }
        BuilderKind::AvisoPrevio => {
            ui.columns(4, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Mês da rescisão",
                    &mut st.draft.competencia,
                    "2026-09",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Dias de aviso",
                    &mut st.draft.quantidade,
                    "30",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Remuneração base (R$)",
                    &mut st.draft.salario,
                    "3000.00",
                    true,
                );
                input_field(
                    &mut c[3],
                    p,
                    "Valor já pago (R$)",
                    &mut st.draft.pago,
                    "0",
                    true,
                );
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Incide FGTS (Súmula 305 TST); isento de INSS e IRPF.")
                    .size(11.5)
                    .color(p.fg_muted),
            );
        }
        BuilderKind::FeriasComTerco => {
            ui.columns(4, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Mês da rescisão",
                    &mut st.draft.competencia,
                    "2026-09",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Avos (1 a 12)",
                    &mut st.draft.quantidade,
                    "12",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Remuneração base (R$)",
                    &mut st.draft.salario,
                    "3000.00",
                    true,
                );
                input_field(
                    &mut c[3],
                    p,
                    "Valor já pago (R$)",
                    &mut st.draft.pago,
                    "0",
                    true,
                );
            });
            ui.add_space(4.0);
            ui.checkbox(
                &mut st.draft.incluir_terco,
                "Incluir 1/3 constitucional automaticamente (Súmula 328 TST)",
            );
        }
        BuilderKind::DecimoTerceiro => {
            ui.columns(4, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Mês da rescisão",
                    &mut st.draft.competencia,
                    "2026-09",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Avos (1 a 12)",
                    &mut st.draft.quantidade,
                    "10",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Remuneração base (R$)",
                    &mut st.draft.salario,
                    "3000.00",
                    true,
                );
                input_field(
                    &mut c[3],
                    p,
                    "Valor já pago (R$)",
                    &mut st.draft.pago,
                    "0",
                    true,
                );
            });
        }
        BuilderKind::Multa477 => {
            ui.columns(2, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Mês da rescisão",
                    &mut st.draft.competencia,
                    "2026-09",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Salário efetivo (valor da multa, R$)",
                    &mut st.draft.salario,
                    "3000.00",
                    true,
                );
            });
        }
        BuilderKind::FgtsContrato => {
            ui.columns(4, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Mês inicial",
                    &mut st.draft.competencia,
                    "2025-11",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Mês final",
                    &mut st.draft.mes_fim,
                    "2026-08",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Base mensal (R$)",
                    &mut st.draft.salario,
                    "3000.00",
                    true,
                );
                c[3].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    field_label(ui, p, "Alíquota");
                    egui::ComboBox::from_id_salt("draft_fgts_aliq")
                        .width(ui.available_width())
                        .selected_text(format!("{}%", st.draft.aliquota_fgts))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut st.draft.aliquota_fgts,
                                "8".into(),
                                "8% (CLT)",
                            );
                            ui.selectable_value(
                                &mut st.draft.aliquota_fgts,
                                "2".into(),
                                "2% (Aprendiz)",
                            );
                        });
                });
            });
        }
        BuilderKind::Personalizada => {
            ui.columns(2, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Buscar modelo oficial TRT8 (opcional)",
                    &mut st.draft.trt8_filter,
                    "Ex.: insalubridade, adicional noturno...",
                    false,
                );
                c[1].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    field_label(ui, p, "Modelos oficiais (170 verbas TRT8)");
                    let filtro = st.draft.trt8_filter.to_lowercase();
                    let atual_nome = st
                        .trt8_models
                        .iter()
                        .find(|(id, _)| *id == st.draft.trt8_model_id)
                        .map(|(_, nm)| nm.clone())
                        .unwrap_or_else(|| "Escolher modelo...".into());
                    let mut chosen: Option<String> = None;
                    egui::ComboBox::from_id_salt("draft_trt8_cb")
                        .width(ui.available_width())
                        .selected_text(atual_nome)
                        .show_ui(ui, |ui| {
                            for (id, nome) in &st.trt8_models {
                                if (filtro.is_empty() || nome.to_lowercase().contains(&filtro))
                                    && ui
                                        .selectable_label(st.draft.trt8_model_id == *id, nome)
                                        .clicked()
                                {
                                    chosen = Some(id.clone());
                                }
                            }
                        });
                    if let Some(id) = chosen {
                        st.select_trt8_model(&id);
                    }
                });
            });
            ui.add_space(6.0);
            ui.columns(3, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Nome da verba",
                    &mut st.draft.titulo,
                    "Adicional de insalubridade",
                    false,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Mês (AAAA-MM)",
                    &mut st.draft.competencia,
                    "2026-01",
                    true,
                );
                c[2].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    field_label(ui, p, "Forma de apuração");
                    let tipo_lbl = match st.draft.tipo.as_str() {
                        "informada" => "Valor fixo informado",
                        "reflexo" => "Reflexo sobre outra verba",
                        _ => "Fórmula (Base ÷ Divisor × Mult. × Qtd.)",
                    };
                    egui::ComboBox::from_id_salt("draft_tipo_cb")
                        .width(ui.available_width())
                        .selected_text(tipo_lbl)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut st.draft.tipo,
                                "calculada".into(),
                                "Fórmula (Base ÷ Divisor × Mult. × Qtd.)",
                            );
                            ui.selectable_value(
                                &mut st.draft.tipo,
                                "informada".into(),
                                "Valor fixo informado",
                            );
                            ui.selectable_value(
                                &mut st.draft.tipo,
                                "reflexo".into(),
                                "Reflexo sobre outra verba",
                            );
                        });
                });
            });
            ui.add_space(6.0);
            ui.columns(4, |c| {
                let lbl = if st.draft.tipo == "informada" {
                    "Valor (R$)"
                } else {
                    "Base (R$)"
                };
                input_field(&mut c[0], p, lbl, &mut st.draft.salario, "1621.00", true);
                input_field(&mut c[1], p, "Divisor", &mut st.draft.divisor, "1", true);
                input_field(
                    &mut c[2],
                    p,
                    "Multiplicador",
                    &mut st.draft.multiplicador,
                    "0.2",
                    true,
                );
                input_field(
                    &mut c[3],
                    p,
                    "Quantidade",
                    &mut st.draft.quantidade,
                    "1",
                    true,
                );
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut st.draft.inc_inss, "Incide INSS");
                ui.checkbox(&mut st.draft.inc_irpf, "Incide IRPF");
                ui.checkbox(&mut st.draft.inc_fgts, "Incide FGTS");
            });
        }
        BuilderKind::ColarExcel => {
            ui.label(
                RichText::new("Cole linhas separadas por TAB ou ponto-e-vírgula: AAAA-MM;Nome;Base;Divisor;Multiplicador;Quantidade;Pago")
                    .size(12.0)
                    .color(p.fg_muted),
            );
            ui.add_space(4.0);
            ui.add(
                TextEdit::multiline(&mut st.draft.csv_buf)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .hint_text("2026-01;Horas extras 50%;3000,00;220;1,5;12;0"),
            );
        }
    }

    if let Some(prev) = st.preview_draft_text() {
        ui.add_space(6.0);
        ui.label(
            RichText::new(prev)
                .monospace()
                .size(12.0)
                .strong()
                .color(p.accent),
        );
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let btn_lbl = match kind {
            BuilderKind::Expresso => "Gerar verbas selecionadas",
            BuilderKind::ColarExcel => "Importar linhas",
            _ => "Adicionar ao cálculo",
        };
        if primary_button(ui, p, btn_lbl).clicked() {
            st.commit_builder();
        }
        if subtle_button(ui, p, "Cancelar").clicked() {
            st.draft.ativo = None;
        }
    });
}

fn escala_label(e: EscalaJornada) -> &'static str {
    match e {
        EscalaJornada::SegundaASexta => "Segunda a sexta",
        EscalaJornada::SegundaASabado => "Segunda a sábado",
        EscalaJornada::Escala12x36 => "Escala 12×36",
        EscalaJornada::Personalizada => "Personalizada",
    }
}

fn regra_intra_label(r: RegraIntrajornada) -> &'static str {
    match r {
        RegraIntrajornada::AutomaticaReforma => "Automática (Reforma 2017)",
        RegraIntrajornada::SempreIntegralSalarial => "Integral salarial (Súm. 437)",
        RegraIntrajornada::SempreSuprimidoIndenizatorio => "Suprimido indenizatório",
        RegraIntrajornada::NaoApurar => "Não apurar",
    }
}

fn mes_ano_pt(comp: &str) -> String {
    let Some((ano, mes)) = comp.split_once('-') else {
        return comp.to_owned();
    };
    let nome = match mes {
        "01" => "Jan",
        "02" => "Fev",
        "03" => "Mar",
        "04" => "Abr",
        "05" => "Mai",
        "06" => "Jun",
        "07" => "Jul",
        "08" => "Ago",
        "09" => "Set",
        "10" => "Out",
        "11" => "Nov",
        "12" => "Dez",
        _ => mes,
    };
    format!("{nome}/{ano}")
}

fn dia_sem_pt(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Seg",
        Weekday::Tue => "Ter",
        Weekday::Wed => "Qua",
        Weekday::Thu => "Qui",
        Weekday::Fri => "Sex",
        Weekday::Sat => "Sáb",
        Weekday::Sun => "Dom",
    }
}

fn celula_hora(ui: &mut Ui, valor: &mut String, habilitado: bool, hint: &str) -> bool {
    let mut mudou = false;
    let resp = ui
        .add_enabled_ui(habilitado, |ui| {
            ui.add_sized(
                Vec2::new(66.0, 26.0),
                TextEdit::singleline(valor)
                    .font(egui::TextStyle::Monospace)
                    .margin(egui::Margin::symmetric(6, 4))
                    .hint_text(if habilitado { hint } else { "" }),
            )
        })
        .inner;
    if resp.lost_focus() {
        let t = valor.trim();
        if !t.is_empty()
            && let Some(norm) = normalizar_hhmm(t)
            && norm != *valor
        {
            *valor = norm;
        }
        mudou = true;
    } else if resp.changed() && valor.trim().len() >= 5 {
        mudou = true;
    }
    mudou
}

fn eh_maior_que_zero(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t != "0" && t != "0.0" && t != "0.00"
}

fn format_hora_celula(s: &str) -> String {
    if eh_maior_que_zero(s) {
        format!("{s}h")
    } else {
        "—".into()
    }
}

/// Bloco unificado de **Limite semanal de jornada**, **Limite diário** e **Divisor salarial**
/// (sempre independentes entre si), com sugestão pelas datas do contrato mediante confirmação
/// obrigatória e alerta automático quando o período atravessa mudança legislativa (16/12/2026 ou 16/12/2027).
fn render_jornada_limites_bloco(
    ui: &mut Ui,
    st: &mut AppState,
    p: Palette,
    id_prefix: &str,
    usar_datas_contrato: bool,
) {
    let analise = st.analisar_limite_semanal(usar_datas_contrato);
    let confirmado = st.limite_semanal_confirmado_para(usar_datas_contrato);
    let avail = ui.available_width().max(320.0);
    let gap = 12.0;
    let w_sem = ((avail - gap * 2.0) * 0.50).max(220.0);
    let w_side = ((avail - gap * 2.0 - w_sem) * 0.5).max(110.0);

    ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // 1. Limite semanal de jornada (dropdown com as 7 opções exatas + campo personalizado)
        ui.allocate_ui_with_layout(Vec2::new(w_sem, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_min_width(w_sem);
            ui.set_max_width(w_sem);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.horizontal(|ui| {
                ui.set_min_height(20.0);
                field_label(ui, p, "Limite semanal de jornada");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !st.jornada.limites_semanais_por_periodo.is_empty() {
                        badge(
                            ui,
                            p,
                            &format!("{} períodos", st.jornada.limites_semanais_por_periodo.len()),
                            BadgeTone::Info,
                        );
                    } else if confirmado {
                        badge(ui, p, "Confirmado", BadgeTone::Ok);
                    } else if analise.is_some() {
                        badge(ui, p, "Confirmar", BadgeTone::Warn);
                    }
                });
            });

            let mut nova_opcao = None;
            let atual_opt = st.jornada.limite_semanal_opcao;
            egui::ComboBox::from_id_salt((id_prefix, "limite_semanal_cb"))
                .width(w_sem)
                .selected_text(atual_opt.rotulo())
                .show_ui(ui, |ui| {
                    for opt in LimiteSemanalOpcao::TODAS {
                        let selecionado = atual_opt == opt;
                        if ui.selectable_label(selecionado, opt.rotulo()).clicked() {
                            nova_opcao = Some(opt);
                        }
                    }
                });
            if let Some(opt) = nova_opcao {
                st.selecionar_limite_semanal_opcao(opt, usar_datas_contrato);
            }

            if st.jornada.limite_semanal_opcao == LimiteSemanalOpcao::Personalizado {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Personalizado (HH:MM):")
                            .size(11.5)
                            .color(p.fg_muted),
                    );
                    let resp = ui.add(
                        TextEdit::singleline(&mut st.jornada.limite_semanal_min)
                            .font(egui::TextStyle::Monospace)
                            .margin(egui::Margin::symmetric(6, 4))
                            .desired_width(90.0)
                            .hint_text("38:00"),
                    );
                    if resp.changed() || resp.lost_focus() {
                        st.confirmar_manter_limite_semanal(usar_datas_contrato);
                    }
                });
            }
        });

        // 2. Limite diário (campo independente)
        ui.allocate_ui_with_layout(
            Vec2::new(w_side, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_min_width(w_side);
                ui.set_max_width(w_side);
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.set_min_height(20.0);
                    field_label(ui, p, "Limite diário (HH:MM)");
                });
                ui.add(
                    TextEdit::singleline(&mut st.jornada.limite_diario_min)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("08:00")
                        .desired_width(f32::INFINITY),
                );
            },
        );

        // 3. Divisor salarial (campo independente)
        ui.allocate_ui_with_layout(
            Vec2::new(w_side, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_min_width(w_side);
                ui.set_max_width(w_side);
                ui.spacing_mut().item_spacing.y = 3.0;
                let (lbl, buf, hint) = if usar_datas_contrato {
                    (
                        "Divisor salarial (carga horária)",
                        &mut st.carga_horaria,
                        "220.0",
                    )
                } else {
                    ("Divisor salarial", &mut st.jornada.divisor_verbas, "220")
                };
                ui.horizontal(|ui| {
                    ui.set_min_height(20.0);
                    field_label(ui, p, lbl);
                });
                ui.add(
                    TextEdit::singleline(buf)
                        .font(egui::TextStyle::Monospace)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY),
                );
            },
        );
    });

    // Sugestão conforme datas do contrato (exigindo confirmação) ou alerta de transição legislativa
    if let Some(an) = &analise {
        let ini_br = an.inicio.format("%d/%m/%Y").to_string();
        let fim_br = an.fim.format("%d/%m/%Y").to_string();
        let tem_faixas = !st.jornada.limites_semanais_por_periodo.is_empty();

        if an.atravessa_mudanca && (!confirmado || !tem_faixas) {
            let marcos_txt: Vec<String> = an
                .marcos_atravessados
                .iter()
                .map(|d| d.format("%d/%m/%Y").to_string())
                .collect();
            let resumo_faixas: Vec<String> = an
                .faixas_sugeridas
                .iter()
                .map(|f| {
                    format!(
                        "{} a {}: {}",
                        format_date_br(&f.inicio),
                        format_date_br(&f.fim),
                        formatar_minutos_hhmm(f.limite_semanal_minutos)
                    )
                })
                .collect();

            ui.add_space(6.0);
            egui::Frame::new()
                .fill(p.warn_soft)
                .stroke(Stroke::new(1.0, p.warn.gamma_multiply(0.45)))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Mudança legislativa no período ({}):",
                                marcos_txt.join(" e ")
                            ))
                            .color(p.warn)
                            .strong()
                            .size(12.2),
                        );
                        ui.label(
                            RichText::new(format!(
                                "de {ini_br} a {fim_br}, revise os limites semanais por período ({}). Limite diário e divisor seguem independentes.",
                                resumo_faixas.join(" · ")
                            ))
                            .color(p.fg_primary)
                            .size(12.0),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if primary_button(ui, p, "Aplicar limites por período").clicked() {
                            st.aplicar_limites_semanais_por_periodo_sugeridos(usar_datas_contrato);
                        }
                        if !confirmado
                            && secondary_button(
                                ui,
                                p,
                                &format!(
                                    "Confirmar limite único ({})",
                                    st.jornada.limite_semanal_opcao.rotulo_curto()
                                ),
                            )
                            .clicked()
                        {
                            st.confirmar_manter_limite_semanal(usar_datas_contrato);
                        }
                        if subtle_button(
                            ui,
                            p,
                            if st.jornada.mostrar_limites_por_periodo {
                                "Ocultar faixas por período"
                            } else {
                                "Revisar limites por período"
                            },
                        )
                        .clicked()
                        {
                            st.jornada.mostrar_limites_por_periodo =
                                !st.jornada.mostrar_limites_por_periodo;
                        }
                    });
                });
        } else if !confirmado {
            let difere = st.jornada.limite_semanal_opcao != an.opcao_sugerida;
            let (bg, fg) = if difere {
                (p.warn_soft, p.warn)
            } else {
                (p.info_soft, p.info)
            };
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(bg)
                .stroke(Stroke::new(1.0, fg.gamma_multiply(0.45)))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Sugestão para {ini_br} a {fim_br}:"
                            ))
                            .color(fg)
                            .strong()
                            .size(12.2),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{}. Confirme para liberar a apuração (limite diário e divisor permanecem independentes).",
                                an.opcao_sugerida.rotulo()
                            ))
                            .color(p.fg_primary)
                            .size(12.0),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if primary_button(
                            ui,
                            p,
                            &format!("Confirmar {}", an.opcao_sugerida.rotulo_curto()),
                        )
                        .clicked()
                        {
                            st.confirmar_sugestao_limite_semanal(usar_datas_contrato);
                        }
                        if difere
                            && secondary_button(
                                ui,
                                p,
                                &format!(
                                    "Manter atual ({})",
                                    st.jornada.limite_semanal_opcao.rotulo_curto()
                                ),
                            )
                            .clicked()
                        {
                            st.confirmar_manter_limite_semanal(usar_datas_contrato);
                        }
                        if subtle_button(ui, p, "Limites por período").clicked() {
                            st.jornada.mostrar_limites_por_periodo =
                                !st.jornada.mostrar_limites_por_periodo;
                        }
                    });
                });
        } else {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(
                        "Limite diário e divisor salarial são independentes para respeitar o título executivo e regimes especiais.",
                    )
                    .size(11.3)
                    .color(p.fg_muted),
                );
                if subtle_button(
                    ui,
                    p,
                    if st.jornada.mostrar_limites_por_periodo {
                        "Ocultar limites por período"
                    } else if tem_faixas {
                        "Editar limites por período"
                    } else {
                        "Definir limites por período"
                    },
                )
                .clicked()
                {
                    st.jornada.mostrar_limites_por_periodo =
                        !st.jornada.mostrar_limites_por_periodo;
                }
            });
        }
    }

    // Editor de limites semanais por período (opcional ou preenchido pela transição legislativa)
    if st.jornada.mostrar_limites_por_periodo {
        ui.add_space(6.0);
        inline_panel(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Limites semanais por período")
                        .size(12.2)
                        .strong()
                        .color(p.fg_primary),
                );
                if analise.is_some()
                    && subtle_button(ui, p, "Preencher faixas legais (44h / 42h / 40h)").clicked()
                {
                    st.aplicar_limites_semanais_por_periodo_sugeridos(usar_datas_contrato);
                }
                if !st.jornada.limites_semanais_por_periodo.is_empty()
                    && subtle_button(ui, p, "Limpar faixas").clicked()
                {
                    st.jornada.limites_semanais_por_periodo.clear();
                }
            });

            if !st.jornada.limites_semanais_por_periodo.is_empty() {
                ui.add_space(5.0);
                let mut remover = None;
                for (idx, fx) in st.jornada.limites_semanais_por_periodo.iter().enumerate() {
                    let lim_txt = if fx.limite_semanal_minutos == 0 {
                        "Sem limite semanal".to_owned()
                    } else {
                        format!(
                            "{} semanais",
                            formatar_minutos_hhmm(fx.limite_semanal_minutos)
                        )
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} a {}  →  {}",
                                format_date_br(&fx.inicio),
                                format_date_br(&fx.fim),
                                lim_txt
                            ))
                            .monospace()
                            .size(12.0)
                            .color(p.fg_primary),
                        );
                        if subtle_button(ui, p, "Remover").clicked() {
                            remover = Some(idx);
                        }
                    });
                }
                if let Some(i) = remover {
                    st.jornada.limites_semanais_por_periodo.remove(i);
                }
            }

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Início:").size(11.5).color(p.fg_muted));
                ui.add(
                    TextEdit::singleline(&mut st.jornada.novo_lim_sem_ini)
                        .font(egui::TextStyle::Monospace)
                        .margin(egui::Margin::symmetric(6, 4))
                        .desired_width(96.0)
                        .hint_text("16/12/2026"),
                );
                ui.label(RichText::new("Fim:").size(11.5).color(p.fg_muted));
                ui.add(
                    TextEdit::singleline(&mut st.jornada.novo_lim_sem_fim)
                        .font(egui::TextStyle::Monospace)
                        .margin(egui::Margin::symmetric(6, 4))
                        .desired_width(96.0)
                        .hint_text("15/12/2027"),
                );
                ui.label(
                    RichText::new("Limite semanal:")
                        .size(11.5)
                        .color(p.fg_muted),
                );
                ui.add(
                    TextEdit::singleline(&mut st.jornada.novo_lim_sem_horas)
                        .font(egui::TextStyle::Monospace)
                        .margin(egui::Margin::symmetric(6, 4))
                        .desired_width(68.0)
                        .hint_text("42:00"),
                );
                if secondary_button(ui, p, "+ Adicionar faixa").clicked() {
                    st.adicionar_limite_semanal_periodo(usar_datas_contrato);
                }
            });
        });
    }
}

fn view_cartao_ponto(ui: &mut Ui, st: &mut AppState, p: Palette) {
    // 1. Parâmetros e atalhos de jornada
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            section_heading(ui, p, "Cartão de ponto e planilha de horários");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let btn = |ui: &mut Ui, active: bool, lbl: &str| {
                    if active {
                        primary_button(ui, p, lbl)
                    } else {
                        secondary_button(ui, p, lbl)
                    }
                };
                if btn(ui, st.jornada.modo == JornadaModo::ImportarCsv, "Colar / CSV").clicked() {
                    st.jornada.modo = JornadaModo::ImportarCsv;
                }
                if btn(
                    ui,
                    st.jornada.modo == JornadaModo::Arbitrada,
                    "Jornada arbitrada",
                )
                .clicked()
                {
                    st.jornada.modo = JornadaModo::Arbitrada;
                    st.run_jornada(true);
                }
                if btn(
                    ui,
                    st.jornada.modo == JornadaModo::PlanilhaManual,
                    "Planilha manual",
                )
                .clicked()
                {
                    st.jornada.modo = JornadaModo::PlanilhaManual;
                    if st.jornada.grade_dias.is_empty() {
                        st.gerar_grade_jornada(true, true);
                    } else {
                        st.run_jornada(true);
                    }
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Jornadas prontas:").size(12.0).color(p.fg_muted));
            for (id, lbl) in [
                ("clt_44", "8h / 44h (CLT)"),
                ("comp_seg_sex", "8h48 Seg–Sex"),
                ("he_sentenca", "HE sentença (08h–18h30)"),
                ("turnos_36", "6h / 36h (Turnos)"),
                ("comercio_720", "7h20 / 44h"),
                ("escala_12x36", "12×36"),
            ] {
                if subtle_button(ui, p, lbl).clicked() {
                    st.aplicar_preset_jornada(id);
                }
            }
        });

        ui.add_space(8.0);
        ui.columns(3, |c| {
            input_field(
                &mut c[0],
                p,
                "Início do período",
                &mut st.jornada.inicio,
                "2026-01-01",
                true,
            );
            input_field(
                &mut c[1],
                p,
                "Fim do período",
                &mut st.jornada.fim,
                "2026-01-31",
                true,
            );
            c[2].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Escala");
                egui::ComboBox::from_id_salt("jorn_escala_cb")
                    .width(ui.available_width())
                    .selected_text(escala_label(st.jornada.escala))
                    .show_ui(ui, |ui| {
                        for opt in [
                            EscalaJornada::SegundaASexta,
                            EscalaJornada::SegundaASabado,
                            EscalaJornada::Escala12x36,
                            EscalaJornada::Personalizada,
                        ] {
                            ui.selectable_value(&mut st.jornada.escala, opt, escala_label(opt));
                        }
                    });
            });
        });

        ui.add_space(8.0);
        render_jornada_limites_bloco(ui, st, p, "jorn", false);

        // Fechamento do cartão de ponto (16 a 15, 21 a 20, 26 a 25 ou qualquer dia 1..31)
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Fechamento do ponto:")
                    .size(12.0)
                    .color(p.fg_muted),
            );
            for (dia, lbl) in [
                (31u8, "Dia 31 (01 a 31)"),
                (15u8, "Dia 15 (16 a 15)"),
                (20u8, "Dia 20 (21 a 20)"),
                (25u8, "Dia 25 (26 a 25)"),
            ] {
                let b = if st.jornada.dia_fechamento_mes == dia {
                    primary_button(ui, p, lbl)
                } else {
                    subtle_button(ui, p, lbl)
                };
                if b.clicked() {
                    st.set_dia_fechamento_jornada(dia);
                }
            }
            ui.label(RichText::new("Outro dia:").size(11.5).color(p.fg_muted));
            let resp_df = ui.add(
                TextEdit::singleline(&mut st.jornada.dia_fechamento_txt)
                    .font(egui::TextStyle::Monospace)
                    .margin(egui::Margin::symmetric(6, 4))
                    .desired_width(44.0)
                    .hint_text("15"),
            );
            if (resp_df.lost_focus() || resp_df.changed())
                && let Ok(d) = st.jornada.dia_fechamento_txt.trim().parse::<u8>()
                && (1..=31).contains(&d)
                && d != st.jornada.dia_fechamento_mes
            {
                st.set_dia_fechamento_jornada(d);
            }
            if st.jornada.dia_fechamento_mes < 31 {
                let d_ini = st.jornada.dia_fechamento_mes + 1;
                let d_fim = st.jornada.dia_fechamento_mes;
                badge(
                    ui,
                    p,
                    &format!("Ciclo: {d_ini:02} (ant.) a {d_fim:02}"),
                    BadgeTone::Info,
                );
            }
        });

        // Dias da semana quando escala personalizada está selecionada
        if st.jornada.escala == EscalaJornada::Personalizada {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Dias trabalhados na semana:")
                        .size(12.0)
                        .color(p.fg_muted),
                );
                for (idx, nome) in ["Seg", "Ter", "Qua", "Qui", "Sex", "Sáb", "Dom"]
                    .iter()
                    .enumerate()
                {
                    ui.checkbox(&mut st.jornada.dias_custom[idx], *nome);
                }
            });
        }

        // Horário padrão (serve para jornada arbitrada e para preenchimento rápido da planilha)
        if st.jornada.modo != JornadaModo::ImportarCsv {
            ui.add_space(8.0);
            let cols_n = if st.jornada.escala == EscalaJornada::SegundaASabado {
                5
            } else {
                4
            };
            ui.columns(cols_n, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Padrão · Entrada 1",
                    &mut st.jornada.e1,
                    "08:00",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Padrão · Saída 1",
                    &mut st.jornada.s1,
                    "12:00",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Padrão · Entrada 2",
                    &mut st.jornada.e2,
                    "12:30",
                    true,
                );
                input_field(
                    &mut c[3],
                    p,
                    "Padrão · Saída 2",
                    &mut st.jornada.s2,
                    "18:30",
                    true,
                );
                if cols_n == 5 {
                    c[4].vertical(|ui| {
                        ui.checkbox(&mut st.jornada.sab_diferente, "Sábado diferente");
                        if st.jornada.sab_diferente {
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(&mut st.jornada.sab_e1)
                                        .font(egui::TextStyle::Monospace)
                                        .margin(egui::Margin::symmetric(6, 4))
                                        .desired_width(58.0)
                                        .hint_text("08:00"),
                                );
                                ui.label(RichText::new("às").size(11.5).color(p.fg_muted));
                                ui.add(
                                    TextEdit::singleline(&mut st.jornada.sab_s1)
                                        .font(egui::TextStyle::Monospace)
                                        .margin(egui::Margin::symmetric(6, 4))
                                        .desired_width(58.0)
                                        .hint_text("12:00"),
                                );
                            });
                        }
                    });
                }
            });
        }

        // Barra recolhível de regras trabalhistas (mantém a tela limpa e todas as regras a 1 clique)
        ui.add_space(8.0);
        let resumo_regras = format!(
            "Fechamento: dia {} · Intraj.: {} · Tolerância: {}/{} min · Noturna: {} · Inter 11h: {} · Div. {}",
            st.jornada.dia_fechamento_mes,
            match st.jornada.regra_intra {
                RegraIntrajornada::AutomaticaReforma => "Automática",
                RegraIntrajornada::SempreIntegralSalarial => "Integral",
                RegraIntrajornada::SempreSuprimidoIndenizatorio => "Suprimido",
                RegraIntrajornada::NaoApurar => "Desligada",
            },
            st.jornada.tol_batida_min.trim(),
            st.jornada.tol_diaria_min.trim(),
            if st.jornada.apurar_noturna { "8/7" } else { "Não" },
            if st.jornada.apurar_inter { "Sim" } else { "Não" },
            st.jornada.divisor_verbas.trim(),
        );
        ui.horizontal_wrapped(|ui| {
            let toggle_lbl = if st.jornada.mostrar_regras_avancadas {
                "Ocultar regras trabalhistas"
            } else {
                "Configurar regras trabalhistas"
            };
            if subtle_button(ui, p, toggle_lbl).clicked() {
                st.jornada.mostrar_regras_avancadas = !st.jornada.mostrar_regras_avancadas;
            }
            ui.label(RichText::new(resumo_regras).size(11.5).color(p.fg_muted));
        });

        if st.jornada.mostrar_regras_avancadas {
            ui.add_space(6.0);
            inline_panel(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.columns(3, |c| {
                    c[0].vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        field_label(ui, p, "Intervalo intrajornada (art. 71, § 4º)");
                        egui::ComboBox::from_id_salt("jorn_intra_cb")
                            .width(ui.available_width())
                            .selected_text(regra_intra_label(st.jornada.regra_intra))
                            .show_ui(ui, |ui| {
                                for opt in [
                                    RegraIntrajornada::AutomaticaReforma,
                                    RegraIntrajornada::SempreIntegralSalarial,
                                    RegraIntrajornada::SempreSuprimidoIndenizatorio,
                                    RegraIntrajornada::NaoApurar,
                                ] {
                                    ui.selectable_value(
                                        &mut st.jornada.regra_intra,
                                        opt,
                                        regra_intra_label(opt),
                                    );
                                }
                            });
                    });
                    input_field(
                        &mut c[1],
                        p,
                        "Tolerância / batida (min)",
                        &mut st.jornada.tol_batida_min,
                        "5",
                        true,
                    );
                    input_field(
                        &mut c[2],
                        p,
                        "Tolerância diária (min)",
                        &mut st.jornada.tol_diaria_min,
                        "10",
                        true,
                    );
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut st.jornada.aplicar_sumula_85, "Súmula 85, IV (só adicional)");
                    ui.checkbox(&mut st.jornada.apurar_noturna, "Hora noturna reduzida (8/7)");
                    ui.checkbox(
                        &mut st.jornada.prorrogar_noturna,
                        "Prorrogação noturna (Súm. 60, II)",
                    );
                    ui.checkbox(&mut st.jornada.apurar_inter, "Interjornada 11h (OJ 355)");
                    ui.checkbox(
                        &mut st.jornada.trabalha_feriados,
                        "Trabalha em feriados (100%)",
                    );
                    ui.checkbox(
                        &mut st.jornada.carregar_feriados_uf,
                        "Feriados oficiais (TBFERIADO)",
                    );
                    ui.checkbox(
                        &mut st.jornada.gerar_reflexos,
                        "Gerar reflexos (DSR, 13º, férias e FGTS)",
                    );
                });
            });
        }

        if st.jornada.modo == JornadaModo::Arbitrada {
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, p, "Apurar jornada arbitrada").clicked() {
                    st.run_jornada(false);
                }
                if secondary_button(ui, p, "Abrir na planilha manual").clicked() {
                    st.jornada.modo = JornadaModo::PlanilhaManual;
                    st.gerar_grade_jornada(true, false);
                }
                if st.last_jornada.is_some()
                    && secondary_button(ui, p, "Enviar verbas para o cálculo").clicked()
                {
                    st.apply_jornada_to_calc();
                }
            });
        } else if st.jornada.modo == JornadaModo::ImportarCsv {
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, p, "Abrir arquivo CSV / TSV").clicked() {
                    st.importar_csv_jornada_arquivo();
                }
                if subtle_button(ui, p, "Carregar exemplo CSV").clicked() {
                    st.load_jornada_csv_sample();
                }
                ui.label(
                    RichText::new("Aceita ; TAB ou , · datas DD/MM/AAAA · horários 830 ou 08:30 · Falta, Folga ou Feriado")
                        .size(11.5)
                        .color(p.fg_muted),
                );
            });
            ui.add_space(6.0);
            ui.add(
                TextEdit::multiline(&mut st.jornada.csv_texto)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(7)
                    .desired_width(f32::INFINITY)
                    .hint_text("Data;E1;S1;E2;S2\n05/01/2026;08:00;12:00;12:30;19:00"),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, p, "Carregar na planilha manual").clicked() {
                    st.carregar_csv_na_grade();
                }
                if secondary_button(ui, p, "Apurar CSV direto").clicked() {
                    st.run_jornada(false);
                }
                if st.last_jornada.is_some()
                    && secondary_button(ui, p, "Enviar verbas para o cálculo").clicked()
                {
                    st.apply_jornada_to_calc();
                }
            });
        }
    });

    // 2. Planilha manual interativa dia a dia
    if st.jornada.modo == JornadaModo::PlanilhaManual {
        if st.jornada.grade_dias.is_empty() {
            st.gerar_grade_jornada(true, true);
        }

        ui.add_space(12.0);
        section_frame(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            let meses = st.meses_grade_jornada();
            let mes_atual = st.jornada.mes_ativo.clone();
            let pos_mes = meses.iter().position(|m| m == &mes_atual).unwrap_or(0);
            let total_erros: usize = st
                .jornada
                .grade_dias
                .iter()
                .filter(|r| r.erro_linha().is_some())
                .count();

            // Cabeçalho: navegador de mês + contagem de alertas + barra de produtividade
            ui.horizontal_wrapped(|ui| {
                if secondary_button(ui, p, "< Anterior").clicked() && pos_mes > 0 {
                    st.navegar_mes_jornada(-1);
                }
                egui::ComboBox::from_id_salt("jorn_mes_cb")
                    .width(116.0)
                    .selected_text(mes_ano_pt(&st.jornada.mes_ativo))
                    .show_ui(ui, |ui| {
                        for m in &meses {
                            ui.selectable_value(
                                &mut st.jornada.mes_ativo,
                                m.clone(),
                                mes_ano_pt(m),
                            );
                        }
                    });
                if secondary_button(ui, p, "Próximo >").clicked() && pos_mes + 1 < meses.len() {
                    st.navegar_mes_jornada(1);
                }
                if let Some((c_ini, c_fim)) = st.periodo_ciclo_jornada(&st.jornada.mes_ativo)
                    && st.jornada.dia_fechamento_mes < 31
                {
                    badge(ui, p, &format!("{c_ini} a {c_fim}"), BadgeTone::Info);
                }
                if meses.len() > 1 {
                    ui.label(
                        RichText::new(format!("Mês {} de {}", pos_mes + 1, meses.len()))
                            .size(11.5)
                            .color(p.fg_muted),
                    );
                }
                if total_erros > 0 {
                    badge(
                        ui,
                        p,
                        &format!("{total_erros} dia(s) com erro de digitação"),
                        BadgeTone::Danger,
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.checkbox(&mut st.jornada.mostrar_terceiro_turno, "3º turno (E3/S3)");
                    ui.checkbox(
                        &mut st.jornada.filtro_so_alertas,
                        "Só dias com extras/alertas",
                    );
                });
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if secondary_button(ui, p, "Gerar grade").clicked() {
                    st.gerar_grade_jornada(true, false);
                }
                if subtle_button(ui, p, "Preencher mês").clicked() {
                    st.preencher_mes_jornada(false);
                }
                if meses.len() > 1 && subtle_button(ui, p, "Preencher tudo").clicked() {
                    st.preencher_mes_jornada(true);
                }
                if subtle_button(ui, p, "Replicar 1ª sem.").clicked() {
                    st.replicar_semana_mes_jornada();
                }
                if subtle_button(ui, p, "Limpar mês").clicked() {
                    st.limpar_mes_jornada();
                }
                if subtle_button(ui, p, "Importar CSV").clicked() {
                    st.importar_csv_jornada_arquivo();
                }
                if subtle_button(ui, p, "Exportar CSV").clicked() {
                    st.exportar_csv_jornada_arquivo();
                }
            });

            ui.add_space(8.0);

            let mostrar_3 = st.jornada.mostrar_terceiro_turno;
            let filtro_alertas = st.jornada.filtro_so_alertas;
            let mes_sel = st.jornada.mes_ativo.clone();
            let preview_map = st.jornada.preview_dias.clone();

            let indices_mes: Vec<usize> = st
                .jornada
                .grade_dias
                .iter()
                .enumerate()
                .filter_map(|(i, r)| {
                    if st.comp_linha_jornada(&r.data) != mes_sel {
                        return None;
                    }
                    if filtro_alertas {
                        let tem_err = r.erro_linha().is_some();
                        let tem_ev = preview_map.get(&r.data).is_some_and(|pv| {
                            eh_maior_que_zero(&pv.he_50)
                                || eh_maior_que_zero(&pv.he_100)
                                || eh_maior_que_zero(&pv.intra_sal)
                                || eh_maior_que_zero(&pv.intra_ind)
                                || eh_maior_que_zero(&pv.inter)
                                || eh_maior_que_zero(&pv.noturna)
                        });
                        if !tem_err && !tem_ev {
                            return None;
                        }
                    }
                    Some(i)
                })
                .collect();

            let mut precisa_recalcular = false;
            let mut copiar_de_acima: Option<usize> = None;
            let mut limpar_linha: Option<usize> = None;

            let num_cols = if mostrar_3 { 16 } else { 14 };
            ScrollArea::horizontal()
                .id_salt(("jornada_grade_hscroll", &mes_sel))
                .show(ui, |ui| {
                    egui::Grid::new(("jornada_grade_manual", &mes_sel, mostrar_3))
                        .num_columns(num_cols)
                        .spacing([6.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            let headers_base = ["Data", "Dia", "Situação", "E1", "S1", "E2", "S2"];
                            for h in headers_base {
                                ui.label(RichText::new(h).size(11.5).strong().color(p.fg_muted));
                            }
                            if mostrar_3 {
                                for h in ["E3", "S3"] {
                                    ui.label(
                                        RichText::new(h).size(11.5).strong().color(p.fg_muted),
                                    );
                                }
                            }
                            for h in ["Trab.", "HE 50%", "HE 100%", "Intra", "Inter", "Not.", ""] {
                                ui.label(RichText::new(h).size(11.5).strong().color(p.fg_muted));
                            }
                            ui.end_row();

                            for &idx in &indices_mes {
                                let row = &mut st.jornada.grade_dias[idx];
                                let dt_opt = NaiveDate::parse_from_str(&row.data, "%Y-%m-%d").ok();
                                let dt_br = dt_opt
                                    .map(|d| d.format("%d/%m").to_string())
                                    .unwrap_or_else(|| row.data.clone());
                                let (dia_lbl, dia_cor) = match dt_opt {
                                    Some(d) => {
                                        let w = d.weekday();
                                        let cor = if row.situacao == SituacaoDia::Feriado {
                                            p.warn
                                        } else if w == Weekday::Sun {
                                            p.danger
                                        } else if w == Weekday::Sat {
                                            p.info
                                        } else {
                                            p.fg_secondary
                                        };
                                        (dia_sem_pt(w), cor)
                                    }
                                    None => ("—", p.fg_muted),
                                };

                                let mut dt_resp =
                                    ui.label(RichText::new(&dt_br).monospace().size(12.0).color(
                                        if matches!(
                                            row.situacao,
                                            SituacaoDia::Folga | SituacaoDia::Falta
                                        ) {
                                            p.fg_muted
                                        } else {
                                            p.fg_primary
                                        },
                                    ));
                                if !row.feriado_nome.is_empty() {
                                    dt_resp = dt_resp.on_hover_text(&row.feriado_nome);
                                }

                                let dia_resp = ui.label(
                                    RichText::new(dia_lbl).size(11.5).strong().color(dia_cor),
                                );
                                if !row.feriado_nome.is_empty() {
                                    dia_resp.on_hover_text(&row.feriado_nome);
                                }

                                let sit_antes = row.situacao;
                                egui::ComboBox::from_id_salt(("jorn_sit", idx))
                                    .width(86.0)
                                    .selected_text(row.situacao.label())
                                    .show_ui(ui, |ui| {
                                        for opt in [
                                            SituacaoDia::Normal,
                                            SituacaoDia::Folga,
                                            SituacaoDia::Falta,
                                            SituacaoDia::Feriado,
                                        ] {
                                            ui.selectable_value(
                                                &mut row.situacao,
                                                opt,
                                                opt.label(),
                                            );
                                        }
                                    });
                                if row.situacao != sit_antes {
                                    precisa_recalcular = true;
                                }

                                let editavel = !matches!(
                                    row.situacao,
                                    SituacaoDia::Folga | SituacaoDia::Falta
                                );
                                if celula_hora(ui, &mut row.e1, editavel, "08:00") {
                                    precisa_recalcular = true;
                                }
                                if celula_hora(ui, &mut row.s1, editavel, "12:00") {
                                    precisa_recalcular = true;
                                }
                                if celula_hora(ui, &mut row.e2, editavel, "13:00") {
                                    precisa_recalcular = true;
                                }
                                if celula_hora(ui, &mut row.s2, editavel, "17:00") {
                                    precisa_recalcular = true;
                                }
                                if mostrar_3 {
                                    if celula_hora(ui, &mut row.e3, editavel, "") {
                                        precisa_recalcular = true;
                                    }
                                    if celula_hora(ui, &mut row.s3, editavel, "") {
                                        precisa_recalcular = true;
                                    }
                                }

                                // Colunas calculadas ao vivo ou alerta de erro inline
                                if let Some(err_txt) = row.erro_linha() {
                                    ui.label(
                                        RichText::new(err_txt).size(11.0).strong().color(p.danger),
                                    );
                                    for _ in 0..5 {
                                        ui.label(
                                            RichText::new("—")
                                                .monospace()
                                                .size(11.5)
                                                .color(p.fg_muted),
                                        );
                                    }
                                } else if let Some(pv) = preview_map.get(&row.data) {
                                    ui.label(
                                        RichText::new(format_hora_celula(&pv.trabalhado))
                                            .monospace()
                                            .size(11.5)
                                            .color(p.fg_primary),
                                    );
                                    ui.label(
                                        RichText::new(format_hora_celula(&pv.he_50))
                                            .monospace()
                                            .size(11.5)
                                            .color(if eh_maior_que_zero(&pv.he_50) {
                                                p.info
                                            } else {
                                                p.fg_muted
                                            }),
                                    );
                                    ui.label(
                                        RichText::new(format_hora_celula(&pv.he_100))
                                            .monospace()
                                            .size(11.5)
                                            .color(if eh_maior_que_zero(&pv.he_100) {
                                                p.info
                                            } else {
                                                p.fg_muted
                                            }),
                                    );
                                    let intra_val = if eh_maior_que_zero(&pv.intra_ind) {
                                        pv.intra_ind.as_str()
                                    } else {
                                        pv.intra_sal.as_str()
                                    };
                                    ui.label(
                                        RichText::new(format_hora_celula(intra_val))
                                            .monospace()
                                            .size(11.5)
                                            .color(if eh_maior_que_zero(intra_val) {
                                                p.warn
                                            } else {
                                                p.fg_muted
                                            }),
                                    );
                                    ui.label(
                                        RichText::new(format_hora_celula(&pv.inter))
                                            .monospace()
                                            .size(11.5)
                                            .color(if eh_maior_que_zero(&pv.inter) {
                                                p.danger
                                            } else {
                                                p.fg_muted
                                            }),
                                    );
                                    ui.label(
                                        RichText::new(format_hora_celula(&pv.noturna))
                                            .monospace()
                                            .size(11.5)
                                            .color(if eh_maior_que_zero(&pv.noturna) {
                                                p.ok
                                            } else {
                                                p.fg_muted
                                            }),
                                    );
                                } else {
                                    let vazio = if row.situacao == SituacaoDia::Feriado
                                        && !row.feriado_nome.is_empty()
                                    {
                                        "Feriado"
                                    } else {
                                        "—"
                                    };
                                    ui.label(RichText::new(vazio).size(11.0).color(
                                        if row.situacao == SituacaoDia::Feriado {
                                            p.warn
                                        } else {
                                            p.fg_muted
                                        },
                                    ));
                                    for _ in 0..5 {
                                        ui.label(
                                            RichText::new("—")
                                                .monospace()
                                                .size(11.5)
                                                .color(p.fg_muted),
                                        );
                                    }
                                }

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if ui
                                        .small_button("Copiar")
                                        .on_hover_text("Copiar horários do dia anterior preenchido")
                                        .clicked()
                                    {
                                        copiar_de_acima = Some(idx);
                                    }
                                    if ui
                                        .small_button("×")
                                        .on_hover_text("Limpar horários deste dia")
                                        .clicked()
                                    {
                                        limpar_linha = Some(idx);
                                    }
                                });
                                ui.end_row();
                            }

                            // Linha de subtotal do mês ativo alinhada às colunas
                            if let Some(m_res) = st.last_jornada.as_ref().and_then(|r| {
                                r["meses"]
                                    .as_array()?
                                    .iter()
                                    .find(|m| m["competencia"].as_str() == Some(mes_sel.as_str()))
                            }) {
                                ui.label(
                                    RichText::new("Total")
                                        .strong()
                                        .size(12.0)
                                        .color(p.fg_primary),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{}d",
                                        m_res["dias_trabalhados"].as_u64().unwrap_or(0)
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(11.5)
                                    .color(p.fg_secondary),
                                );
                                let espacos = if mostrar_3 { 7 } else { 5 };
                                for _ in 0..espacos {
                                    ui.label("");
                                }
                                ui.label(
                                    RichText::new(mes_ano_pt(&mes_sel))
                                        .size(11.0)
                                        .color(p.fg_muted),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{}h",
                                        m_res["horas_extras_50"].as_str().unwrap_or("0")
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(12.0)
                                    .color(p.info),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{}h",
                                        m_res["horas_extras_100"].as_str().unwrap_or("0")
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(12.0)
                                    .color(p.info),
                                );
                                let intra_m = if eh_maior_que_zero(
                                    m_res["horas_intrajornada_indenizatoria"]
                                        .as_str()
                                        .unwrap_or("0"),
                                ) {
                                    m_res["horas_intrajornada_indenizatoria"]
                                        .as_str()
                                        .unwrap_or("0")
                                } else {
                                    m_res["horas_intrajornada_salarial"].as_str().unwrap_or("0")
                                };
                                ui.label(
                                    RichText::new(format!("{intra_m}h"))
                                        .monospace()
                                        .strong()
                                        .size(12.0)
                                        .color(p.warn),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{}h",
                                        m_res["horas_interjornada"].as_str().unwrap_or("0")
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(12.0)
                                    .color(p.danger),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{}h",
                                        m_res["horas_noturnas"].as_str().unwrap_or("0")
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(12.0)
                                    .color(p.ok),
                                );
                                ui.label("");
                                ui.end_row();
                            }
                        });
                });

            if let Some(i) = copiar_de_acima {
                st.copiar_dia_anterior_jornada(i);
            } else if let Some(i) = limpar_linha {
                st.jornada.grade_dias[i].limpar_batidas();
                st.run_jornada(true);
            } else if precisa_recalcular {
                st.run_jornada(true);
            }

            if indices_mes.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Nenhum dia corresponde ao filtro atual neste mês.")
                        .size(12.0)
                        .color(p.fg_muted),
                );
            }

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, p, "Apurar cartão de ponto").clicked() {
                    st.run_jornada(false);
                }
                if st.last_jornada.is_some()
                    && secondary_button(ui, p, "Enviar verbas para o cálculo").clicked()
                {
                    st.apply_jornada_to_calc();
                }
            });
        });
    }

    if let Some(err) = &st.err_jornada {
        ui.add_space(8.0);
        notice_bar(ui, p, BadgeTone::Danger, "Erro ao apurar jornada:", err);
    }

    // 3. Resumo consolidado por mês (clique em qualquer mês para ir direto à planilha)
    if let Some(res) = st.last_jornada.clone() {
        ui.add_space(12.0);
        section_frame(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(ui, p, "Totais apurados no período");
            let t = &res["totais"];
            ui.horizontal_wrapped(|ui| {
                badge(
                    ui,
                    p,
                    &format!(
                        "Dias trabalhados: {}",
                        t["dias_trabalhados"].as_u64().unwrap_or(0)
                    ),
                    BadgeTone::Neutral,
                );
                badge(
                    ui,
                    p,
                    &format!("HE 50%: {}h", t["horas_extras_50"].as_str().unwrap_or("0")),
                    BadgeTone::Info,
                );
                badge(
                    ui,
                    p,
                    &format!(
                        "HE 100%: {}h",
                        t["horas_extras_100"].as_str().unwrap_or("0")
                    ),
                    BadgeTone::Info,
                );
                if eh_maior_que_zero(t["horas_adicional_sumula_85"].as_str().unwrap_or("0")) {
                    badge(
                        ui,
                        p,
                        &format!(
                            "Súm. 85: {}h",
                            t["horas_adicional_sumula_85"].as_str().unwrap_or("0")
                        ),
                        BadgeTone::Neutral,
                    );
                }
                badge(
                    ui,
                    p,
                    &format!(
                        "Intrajornada: {}h sal. / {}h ind.",
                        t["horas_intrajornada_salarial"].as_str().unwrap_or("0"),
                        t["horas_intrajornada_indenizatoria"]
                            .as_str()
                            .unwrap_or("0")
                    ),
                    BadgeTone::Warn,
                );
                if eh_maior_que_zero(t["horas_interjornada"].as_str().unwrap_or("0")) {
                    badge(
                        ui,
                        p,
                        &format!(
                            "Interjornada: {}h",
                            t["horas_interjornada"].as_str().unwrap_or("0")
                        ),
                        BadgeTone::Danger,
                    );
                }
                if eh_maior_que_zero(t["horas_noturnas"].as_str().unwrap_or("0")) {
                    badge(
                        ui,
                        p,
                        &format!("Noturnas: {}h", t["horas_noturnas"].as_str().unwrap_or("0")),
                        BadgeTone::Ok,
                    );
                }
            });

            if let Some(meses) = res["meses"].as_array()
                && !meses.is_empty()
            {
                ui.add_space(10.0);
                let mut abrir_mes: Option<String> = None;
                let mostrar_periodo_ciclo = st.jornada.dia_fechamento_mes < 31;
                let cols_resumo = if mostrar_periodo_ciclo { 9 } else { 8 };
                ScrollArea::horizontal()
                    .id_salt("jornada_meses_scroll")
                    .show(ui, |ui| {
                        egui::Grid::new(("jornada_meses_grid", mostrar_periodo_ciclo))
                            .num_columns(cols_resumo)
                            .spacing([14.0, 5.0])
                            .striped(true)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Mês").size(11.5).strong().color(p.fg_muted),
                                );
                                if mostrar_periodo_ciclo {
                                    ui.label(
                                        RichText::new("Ciclo")
                                            .size(11.5)
                                            .strong()
                                            .color(p.fg_muted),
                                    );
                                }
                                for h in [
                                    "Dias",
                                    "HE 50%",
                                    "HE 100%",
                                    "Súm. 85",
                                    "Intra (Sal./Ind.)",
                                    "Inter 11h",
                                    "Noturnas",
                                ] {
                                    ui.label(
                                        RichText::new(h).size(11.5).strong().color(p.fg_muted),
                                    );
                                }
                                ui.end_row();
                                for m in meses {
                                    let comp = m["competencia"].as_str().unwrap_or("");
                                    let ativo = st.jornada.modo == JornadaModo::PlanilhaManual
                                        && st.jornada.mes_ativo == comp;
                                    if ui
                                        .selectable_label(
                                            ativo,
                                            RichText::new(mes_ano_pt(comp)).monospace().size(12.0),
                                        )
                                        .on_hover_text("Abrir este ciclo na planilha manual")
                                        .clicked()
                                    {
                                        abrir_mes = Some(comp.to_owned());
                                    }
                                    if mostrar_periodo_ciclo {
                                        let p_ini = m["periodo_inicio"]
                                            .as_str()
                                            .and_then(|s| {
                                                NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
                                            })
                                            .map(|d| d.format("%d/%m").to_string())
                                            .unwrap_or_default();
                                        let p_fim = m["periodo_fim"]
                                            .as_str()
                                            .and_then(|s| {
                                                NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
                                            })
                                            .map(|d| d.format("%d/%m").to_string())
                                            .unwrap_or_default();
                                        ui.label(
                                            RichText::new(format!("{p_ini} a {p_fim}"))
                                                .monospace()
                                                .size(11.5)
                                                .color(p.fg_muted),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(
                                            m["dias_trabalhados"].as_u64().unwrap_or(0).to_string(),
                                        )
                                        .monospace()
                                        .size(12.0),
                                    );
                                    for k in [
                                        "horas_extras_50",
                                        "horas_extras_100",
                                        "horas_adicional_sumula_85",
                                    ] {
                                        ui.label(
                                            RichText::new(format!(
                                                "{}h",
                                                m[k].as_str().unwrap_or("0")
                                            ))
                                            .monospace()
                                            .size(12.0),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "{}h / {}h",
                                            m["horas_intrajornada_salarial"]
                                                .as_str()
                                                .unwrap_or("0"),
                                            m["horas_intrajornada_indenizatoria"]
                                                .as_str()
                                                .unwrap_or("0")
                                        ))
                                        .monospace()
                                        .size(12.0),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}h",
                                            m["horas_interjornada"].as_str().unwrap_or("0")
                                        ))
                                        .monospace()
                                        .size(12.0),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}h",
                                            m["horas_noturnas"].as_str().unwrap_or("0")
                                        ))
                                        .monospace()
                                        .size(12.0),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
                if let Some(m) = abrir_mes {
                    st.jornada.mes_ativo = m;
                    st.jornada.modo = JornadaModo::PlanilhaManual;
                }
            }
        });
    }
}

fn view_horas_extras(ui: &mut Ui, st: &mut AppState, p: Palette) {
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Parâmetros das horas extras");
        ui.columns(4, |c| {
            input_field(
                &mut c[0],
                p,
                "Início",
                &mut st.he_inicio,
                "2026-01-01",
                true,
            );
            input_field(&mut c[1], p, "Fim", &mut st.he_fim, "2026-03-31", true);
            input_field(
                &mut c[2],
                p,
                "Salário padrão (R$)",
                &mut st.he_salario,
                "3000.00",
                true,
            );
            input_field(
                &mut c[3],
                p,
                "Adicional (%)",
                &mut st.he_adicional,
                "50",
                true,
            );
        });
        ui.add_space(8.0);
        ui.columns(3, |c| {
            c[0].vertical(|ui| {
                input_field(ui, p, "Divisor", &mut st.he_divisor, "220", true);
                ui.horizontal(|ui| {
                    for d in ["220", "200", "180", "150"] {
                        if ui.small_button(d).clicked() {
                            st.he_divisor = d.into();
                        }
                    }
                });
            });
            c[1].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Repercussão do DSR (OJ 394 TST)");
                egui::ComboBox::from_id_salt("he_oj394_clean")
                    .width(ui.available_width())
                    .selected_text(oj394_label(&st.he_oj394))
                    .show_ui(ui, |ui| {
                        for code in ["modular_2023", "nao_repercutir", "repercutir_tudo"] {
                            ui.selectable_value(&mut st.he_oj394, code.into(), oj394_label(code));
                        }
                    });
            });
            c[2].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "FGTS sobre horas extras");
                let fg_lbl = match st.he_fgts.as_str() {
                    "8" => "8% (CLT padrão)",
                    "2" => "2% (Aprendiz)",
                    _ => "Não calcular FGTS",
                };
                egui::ComboBox::from_id_salt("he_fgts_clean")
                    .width(ui.available_width())
                    .selected_text(fg_lbl)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.he_fgts, "8".into(), "8% (CLT padrão)");
                        ui.selectable_value(&mut st.he_fgts, "2".into(), "2% (Aprendiz)");
                        ui.selectable_value(&mut st.he_fgts, String::new(), "Não calcular FGTS");
                    });
            });
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut st.he_sabado, "Sábado é dia útil");
            ui.checkbox(&mut st.he_dsr, "Calcular reflexo em DSR");
            ui.checkbox(
                &mut st.he_global_oj415,
                "Abatimento global do pago (OJ 415 TST)",
            );
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, p, "Gerar meses do período").clicked() {
                st.generate_he_months();
            }
            if subtle_button(ui, p, "+ Adicionar mês").clicked() {
                st.he_meses.push(HeMonthRow {
                    competencia: "2026-04".into(),
                    horas: "10".into(),
                    salario: String::new(),
                    pago: "0".into(),
                    repouso_pago: String::new(),
                    indice: "1".into(),
                    juros_percentual: "0".into(),
                });
            }
            if primary_button(ui, p, "Simular horas extras").clicked() {
                st.run_he(false);
            }
            if st.last_he.is_some()
                && secondary_button(ui, p, "Incluir resultado no cálculo").clicked()
            {
                st.apply_he_to_calc();
            }
        });
    });

    if let Some(err) = &st.err_he {
        ui.add_space(8.0);
        notice_bar(ui, p, BadgeTone::Danger, "Erro na simulação:", err);
    }

    ui.add_space(12.0);
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Horas por mês");
        let mut rem: Option<usize> = None;
        egui::Grid::new("he_months_grid")
            .num_columns(7)
            .spacing([8.0, 6.0])
            .striped(true)
            .show(ui, |ui| {
                for h in [
                    "Mês",
                    "Horas",
                    "Salário (opc.)",
                    "HE pago",
                    "DSR pago",
                    "Índice",
                    "",
                ] {
                    ui.label(RichText::new(h).size(11.5).strong().color(p.fg_muted));
                }
                ui.end_row();
                for (i, m) in st.he_meses.iter_mut().enumerate() {
                    ui.add(
                        TextEdit::singleline(&mut m.competencia)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(74.0),
                    );
                    ui.add(
                        TextEdit::singleline(&mut m.horas)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(68.0),
                    );
                    ui.add(
                        TextEdit::singleline(&mut m.salario)
                            .font(egui::TextStyle::Monospace)
                            .hint_text("padrão")
                            .desired_width(90.0),
                    );
                    ui.add(
                        TextEdit::singleline(&mut m.pago)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(78.0),
                    );
                    ui.add(
                        TextEdit::singleline(&mut m.repouso_pago)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(78.0),
                    );
                    ui.add(
                        TextEdit::singleline(&mut m.indice)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(78.0),
                    );
                    if danger_button(ui, p, "Excluir").clicked() {
                        rem = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = rem {
            st.he_meses.remove(i);
        }
    });

    if let Some(res) = st.last_he.clone() {
        ui.add_space(12.0);
        section_frame(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(ui, p, "Resultado da simulação");
            let princ = res["principal"]["com_juros"].as_str().unwrap_or("0.00");
            let fgts = res["fgts"]["corrigido"].as_str().unwrap_or("0.00");
            kv_row(
                ui,
                p,
                "Total de horas extras e DSR",
                &format_brl(princ),
                p.ok,
                true,
            );
            kv_row(
                ui,
                p,
                "FGTS sobre a simulação",
                &format_brl(fgts),
                p.fg_secondary,
                false,
            );
        });
    }
}

fn view_verbas_planilha(ui: &mut Ui, st: &mut AppState, p: Palette) {
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Edição direta em grade");
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, p, "+ Nova linha").clicked() {
                st.calc_rows.push(CalcRow {
                    competencia: "2026-01".into(),
                    verba: format!("verba_{}", st.calc_rows.len() + 1),
                    titulo: "Nova verba".into(),
                    tipo: "calculada".into(),
                    base: st.salario_mensal.clone(),
                    divisor: "30".into(),
                    multiplicador: "1".into(),
                    quantidade: "30".into(),
                    pago: "0".into(),
                    indice: "1".into(),
                    juros_percentual: "0".into(),
                    zerar_negativo: true,
                    inc_inss: true,
                    inc_irpf: true,
                    inc_fgts: true,
                    caracteristica: "COMUM".into(),
                });
            }
            if primary_button(ui, p, "Recalcular").clicked() {
                st.recalc_pipeline(false);
            }
        });
        ui.add_space(8.0);
        let mut rem: Option<usize> = None;
        ScrollArea::horizontal()
            .id_salt("planilha_hscroll_clean")
            .show(ui, |ui| {
                egui::Grid::new("planilha_grid_clean")
                    .num_columns(10)
                    .spacing([6.0, 6.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for h in [
                            "Mês", "Nome", "Base", "Div.", "Mult.", "Qtd.", "Pago", "Índice",
                            "Juros%", "",
                        ] {
                            ui.label(RichText::new(h).size(11.5).strong().color(p.fg_muted));
                        }
                        ui.end_row();
                        for (i, r) in st.calc_rows.iter_mut().enumerate() {
                            ui.add(
                                TextEdit::singleline(&mut r.competencia)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(68.0),
                            );
                            ui.add(TextEdit::singleline(&mut r.titulo).desired_width(175.0));
                            ui.add(
                                TextEdit::singleline(&mut r.base)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(82.0),
                            );
                            ui.add(
                                TextEdit::singleline(&mut r.divisor)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(48.0),
                            );
                            ui.add(
                                TextEdit::singleline(&mut r.multiplicador)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(48.0),
                            );
                            ui.add(
                                TextEdit::singleline(&mut r.quantidade)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(48.0),
                            );
                            ui.add(
                                TextEdit::singleline(&mut r.pago)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(66.0),
                            );
                            ui.add(
                                TextEdit::singleline(&mut r.indice)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(76.0),
                            );
                            ui.add(
                                TextEdit::singleline(&mut r.juros_percentual)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(48.0),
                            );
                            if danger_button(ui, p, "×").clicked() {
                                rem = Some(i);
                            }
                            ui.end_row();
                        }
                    });
            });
        if let Some(i) = rem {
            st.push_undo("Excluir linha da planilha");
            st.calc_rows.remove(i);
            st.recalc_pipeline(true);
        }
    });
}

fn tipo_juros_label(j: TipoJuros) -> &'static str {
    match j {
        TipoJuros::SemJuros => "Sem juros (0%)",
        TipoJuros::TaxaLegal => "Taxa Legal (Lei 14.905/2024 · SELIC − IPCA)",
        TipoJuros::JurosPadrao1Am => "Juros padrão 1% a.m. (Art. 39 Lei 8.177)",
        TipoJuros::TrdSimples => "TRD Simples (pré-judicial · caput art. 39)",
        TipoJuros::FazendaPublica => "Fazenda Pública 0,5% a.m. (Lei 9.494/97)",
        TipoJuros::SelicFazenda => "SELIC Receita Federal (simples)",
        TipoJuros::TaxaFixaMensal => "Taxa mensal fixa personalizada (%)",
    }
}

// =============================================================================
// 3b. PASSO 3 — CORREÇÃO MONETÁRIA E JUROS DE MORA (MÚLTIPLAS FASES)
// =============================================================================
fn view_correcao_juros(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "3. Correção monetária e juros",
        Some(
            "Configure livremente múltiplas fases de correção e de juros. A partir de 30/08/2024 (Lei 14.905/2024), a SEEx/TRT4 e o TST aplicam IPCA + Taxa Legal, superando a SELIC isolada da ADC 58.",
        ),
    );

    // Bloco 1: Regimes jurídicos prontos em 1 clique
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Regimes jurídicos prontos (1 clique)");
        let presets: &[(&str, &str)] = &[
            (
                "lei_14905_seex",
                "Lei 14.905/2024 — IPCA + Taxa Legal (SEEx/TRT4 + TST)",
            ),
            ("ipca_taxa_legal", "IPCA + Taxa Legal (integral)"),
            ("adc58", "ADC 58 clássica (IPCA-E + SELIC — até 29/08/2024)"),
            ("padrao_1am", "IPCA-E + Juros 1% a.m. (Art. 39 / OJ 113)"),
            (
                "fazenda_publica",
                "Fazenda Pública (0,5% → SELIC EC 113 → Taxa Legal)",
            ),
            ("jam_fgts", "FGTS Conta Vinculada (JAM CEF — OJ 10)"),
        ];
        ui.horizontal_wrapped(|ui| {
            for &(id, lbl) in presets {
                let ativo = st.juros_preset_ativo == id;
                let resp = if ativo {
                    primary_button(ui, p, lbl)
                } else if id == "lei_14905_seex" {
                    secondary_button(ui, p, lbl)
                } else {
                    subtle_button(ui, p, lbl)
                };
                if resp.clicked() {
                    st.aplicar_preset_juros(id, true);
                }
            }
        });
        ui.add_space(8.0);
        notice_bar(
            ui,
            p,
            BadgeTone::Info,
            "Regime configurado:",
            &st.regime_indices_resumo(),
        );
    });

    ui.add_space(12.0);

    // Bloco 2: Editor de Fases de Correção (esquerda) e Fases de Juros (direita)
    ui.columns(2, |cols| {
        // Coluna Esquerda: Correção Monetária
        section_frame(p).show(&mut cols[0], |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(ui, p, "Fases de correção monetária");
            ui.columns(2, |c| {
                c[0].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    field_label(ui, p, "Índice inicial");
                    let prev = st.idx_indice.clone();
                    egui::ComboBox::from_id_salt("cj_ind_base_cb")
                        .width(ui.available_width())
                        .selected_text(indice_label(&st.idx_indice))
                        .show_ui(ui, |ui| {
                            for code in INDICES_OPTS {
                                ui.selectable_value(
                                    &mut st.idx_indice,
                                    (*code).to_owned(),
                                    indice_label(code),
                                );
                            }
                        });
                    if st.idx_indice != prev {
                        st.juros_preset_ativo = "personalizado".into();
                    }
                });
                c[1].vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    field_label(ui, p, "Época própria");
                    egui::ComboBox::from_id_salt("cj_regra_cb")
                        .width(ui.available_width())
                        .selected_text(regra_indice_label(&st.idx_regra))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut st.idx_regra,
                                "mes_subsequente".into(),
                                regra_indice_label("mes_subsequente"),
                            );
                            ui.selectable_value(
                                &mut st.idx_regra,
                                "mes_vencimento".into(),
                                regra_indice_label("mes_vencimento"),
                            );
                        });
                });
            });
            ui.add_space(6.0);
            ui.columns(2, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Mês inicial (AAAA-MM)",
                    &mut st.idx_inicio,
                    "2025-01",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Mês da liquidação",
                    &mut st.idx_fim,
                    "2026-12",
                    true,
                );
            });
            ui.add_space(6.0);
            ui.checkbox(&mut st.idx_sem_neg, "Ignorar taxas mensais negativas");

            ui.add_space(8.0);
            hairline(ui, p);
            ui.add_space(6.0);
            ui.label(
                RichText::new("Transições de índice (combinar outro índice a partir de...)")
                    .strong()
                    .size(12.0)
                    .color(p.fg_secondary),
            );
            ui.add_space(4.0);
            let mut rem_ti: Option<usize> = None;
            for (i, t) in st.idx_transicoes.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut t.a_partir_de)
                            .font(egui::TextStyle::Monospace)
                            .hint_text("2024-09")
                            .desired_width(78.0),
                    );
                    egui::ComboBox::from_id_salt(("cj_trans_ind", i))
                        .width((ui.available_width() - 40.0).max(120.0))
                        .selected_text(indice_label(&t.indice))
                        .show_ui(ui, |ui| {
                            for code in [
                                "ipca",
                                "ipcae",
                                "selic_fazenda",
                                "inpc",
                                "igpm",
                                "unica_jt_mensal",
                                "tr",
                                "ipc",
                            ] {
                                ui.selectable_value(
                                    &mut t.indice,
                                    code.to_owned(),
                                    indice_label(code),
                                );
                            }
                        });
                    if danger_button(ui, p, "×").clicked() {
                        rem_ti = Some(i);
                    }
                });
                ui.add_space(4.0);
            }
            if let Some(i) = rem_ti {
                st.idx_transicoes.remove(i);
                st.juros_preset_ativo = "personalizado".into();
            }
            if subtle_button(ui, p, "+ Adicionar transição de índice").clicked() {
                st.add_transicao_indice();
            }
        });

        // Coluna Direita: Juros de Mora (fases independentes)
        section_frame(p).show(&mut cols[1], |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(ui, p, "Fases de juros de mora");
            ui.columns(2, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Data de ajuizamento (marco judicial)",
                    &mut st.ajuizamento,
                    "2026-02-15",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Data da liquidação (fim pro rata)",
                    &mut st.data_liquidacao,
                    "2026-12-11",
                    true,
                );
            });
            ui.add_space(8.0);
            hairline(ui, p);
            ui.add_space(6.0);
            ui.label(
                RichText::new("Fases de juros (combinar outra taxa a partir de...)")
                    .strong()
                    .size(12.0)
                    .color(p.fg_secondary),
            );
            ui.add_space(4.0);
            if st.juros_fases.is_empty() {
                ui.label(
                    RichText::new("Nenhuma fase de juros configurada (juros zerados).")
                        .size(12.0)
                        .color(p.fg_muted),
                );
            }
            let mut rem_jf: Option<usize> = None;
            for (i, fj) in st.juros_fases.iter_mut().enumerate() {
                inline_panel(p).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut fj.a_partir_de)
                                .font(egui::TextStyle::Monospace)
                                .hint_text("2024-08-30")
                                .desired_width(92.0),
                        );
                        egui::ComboBox::from_id_salt(("cj_juros_tipo", i))
                            .width((ui.available_width() - 40.0).max(120.0))
                            .selected_text(tipo_juros_label(fj.juros))
                            .show_ui(ui, |ui| {
                                for opt in [
                                    TipoJuros::TaxaLegal,
                                    TipoJuros::JurosPadrao1Am,
                                    TipoJuros::TrdSimples,
                                    TipoJuros::FazendaPublica,
                                    TipoJuros::SelicFazenda,
                                    TipoJuros::TaxaFixaMensal,
                                    TipoJuros::SemJuros,
                                ] {
                                    ui.selectable_value(&mut fj.juros, opt, tipo_juros_label(opt));
                                }
                            });
                        if danger_button(ui, p, "×").clicked() {
                            rem_jf = Some(i);
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(
                            &mut fj.aplicar_pre_judicial,
                            "Incide antes do ajuizamento (pré-judicial)",
                        );
                        if fj.juros == TipoJuros::TaxaFixaMensal {
                            let buf = fj.taxa_mensal.get_or_insert_with(|| "1.0".into());
                            ui.label(RichText::new("Taxa (% a.m.):").size(11.5).color(p.fg_muted));
                            ui.add(
                                TextEdit::singleline(buf)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(60.0),
                            );
                        }
                    });
                });
                ui.add_space(5.0);
            }
            if let Some(i) = rem_jf {
                st.juros_fases.remove(i);
                st.juros_preset_ativo = "personalizado".into();
            }
            if subtle_button(ui, p, "+ Adicionar fase de juros").clicked() {
                st.add_fase_juros();
            }
        });
    });

    ui.add_space(10.0);

    // Bloco 3: Ações e aplicação nas verbas
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, p, "Aplicar correção e juros às verbas").clicked() {
                st.apply_indices_to_calc();
            }
            if secondary_button(ui, p, "Simular série sem alterar verbas").clicked() {
                st.run_indices(false);
            }
            if subtle_button(ui, p, "Avançar para 4. Encargos e fechamento").clicked() {
                st.view = View::CorrecaoEncargos;
            }
            if subtle_button(ui, p, "Ver resumo do cálculo").clicked() {
                st.view = View::Resumo;
            }
        });

        if let Some(err) = &st.err_indices {
            ui.add_space(8.0);
            notice_bar(
                ui,
                p,
                BadgeTone::Danger,
                "Erro ao apurar índices/juros:",
                err,
            );
        }

        if let Some(res) = st.last_indices.clone() {
            ui.add_space(10.0);
            let var = res["variacao_percentual"].as_str().unwrap_or("0");
            let fat = res["fator_total"].as_str().unwrap_or("1");
            let prim_j = res["serie"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|x| x["juros_percentual"].as_str())
                .unwrap_or("0");
            ui.horizontal_wrapped(|ui| {
                badge(
                    ui,
                    p,
                    &format!("Correção acumulada: +{var}% (fator {fat})"),
                    BadgeTone::Info,
                );
                badge(
                    ui,
                    p,
                    &format!("Juros na 1ª competência: +{prim_j}%"),
                    BadgeTone::Ok,
                );
                if let Some(jf) = res["juros_fases"].as_array() {
                    badge(
                        ui,
                        p,
                        &format!("{} fase(s) de juros ativa(s)", jf.len()),
                        BadgeTone::Neutral,
                    );
                }
            });

            if let Some(serie) = res["serie"].as_array()
                && serie.len() >= 2
            {
                ui.add_space(8.0);
                charts::index_curve_chart(ui, p, serie);
            }

            if let Some(serie) = res["serie"].as_array()
                && !serie.is_empty()
            {
                ui.add_space(10.0);
                section_heading(ui, p, "Demonstrativo mensal de correção e juros");
                ScrollArea::vertical()
                    .id_salt("cj_tabela_mensal")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        egui::Grid::new("cj_tabela_grid")
                            .num_columns(5)
                            .spacing([14.0, 5.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for h in [
                                    "Competência",
                                    "Taxa do mês (%)",
                                    "Fator acumulado",
                                    "Juros acumulados (%)",
                                    "Efeito total (Fator × (1+J))",
                                ] {
                                    ui.label(
                                        RichText::new(h).size(11.5).strong().color(p.fg_muted),
                                    );
                                }
                                ui.end_row();
                                for row in serie.iter().take(120) {
                                    let comp = row["competencia"]
                                        .as_str()
                                        .or_else(|| row["data"].as_str())
                                        .unwrap_or("");
                                    let tx = row["taxa_percentual"].as_str().unwrap_or("—");
                                    let ft = row["fator"].as_str().unwrap_or("1");
                                    let jp = row["juros_percentual"].as_str().unwrap_or("0");
                                    let comb = ft
                                        .parse::<D>()
                                        .ok()
                                        .zip(jp.parse::<D>().ok())
                                        .map(|(f, j)| {
                                            let c = f * (D::from(1) + j / D::from(100));
                                            c.with_scale_round(6, bigdecimal::RoundingMode::HalfUp)
                                                .normalized()
                                                .to_plain_string()
                                        })
                                        .unwrap_or_else(|| ft.to_owned());
                                    ui.label(RichText::new(comp).monospace().size(12.0));
                                    ui.label(RichText::new(tx).monospace().size(12.0));
                                    ui.label(
                                        RichText::new(ft.chars().take(10).collect::<String>())
                                            .monospace()
                                            .size(12.0),
                                    );
                                    ui.label(
                                        RichText::new(format!("{jp}%"))
                                            .monospace()
                                            .size(12.0)
                                            .color(if jp != "0" { p.ok } else { p.fg_muted }),
                                    );
                                    ui.label(RichText::new(comb).monospace().strong().size(12.0));
                                    ui.end_row();
                                }
                            });
                    });
            }
        }
    });

    ui.add_space(12.0);

    // Bloco 4: Falência ou Recuperação Judicial — Limitador + Exportação Dupla Automática
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(
            ui,
            p,
            "Falência ou Recuperação Judicial — Exportação dupla (com e sem limitação)",
        );
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Limite correção monetária e juros à data do pedido de recuperação judicial ou da decretação da falência (art. 9º, II e art. 124, Lei 11.101/2005) e exporte automaticamente os dois cálculos distintos.",
                )
                .size(12.0)
                .color(p.fg_muted),
            )
            .wrap(),
        );
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Procedimento:")
                    .size(12.0)
                    .strong()
                    .color(p.fg_secondary),
            );
            ui.selectable_value(
                &mut st.falencia_tipo,
                crate::falencia::TipoInsolvencia::RecuperacaoJudicial,
                "Recuperação Judicial",
            );
            ui.selectable_value(
                &mut st.falencia_tipo,
                crate::falencia::TipoInsolvencia::Falencia,
                "Falência",
            );
            ui.add_space(12.0);
            ui.label(
                RichText::new("Data do pedido / decretação:")
                    .size(12.0)
                    .strong()
                    .color(p.fg_secondary),
            );
            ui.add(
                TextEdit::singleline(&mut st.falencia_data)
                    .hint_text("dd/mm/aaaa ou aaaa-mm-dd")
                    .desired_width(120.0),
            );
            ui.add_space(8.0);
            ui.checkbox(
                &mut st.falencia_excluir_pos,
                "Excluir parcelas pós-evento (extraconcursais — art. 84)",
            );
        });
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, p, "Calcular comparativo (Com × Sem limitação)").clicked() {
                st.run_falencia_comparativo(false);
            }
            if primary_button(ui, p, "Exportar 2 .PJC (com e sem limitação)").clicked() {
                st.dialog_exportar_duplo_falencia(true, false);
            }
            if secondary_button(ui, p, "Exportar 2 .PDF").clicked() {
                st.dialog_exportar_duplo_falencia(false, true);
            }
            if subtle_button(ui, p, "Exportar pacote (2 .PJC + 2 .PDF)").clicked() {
                st.dialog_exportar_duplo_falencia(true, true);
            }
        });

        if let Some(err) = &st.err_falencia {
            ui.add_space(6.0);
            notice_bar(ui, p, BadgeTone::Danger, "Atenção:", err);
        }

        if let Some(fal) = &st.last_falencia {
            ui.add_space(10.0);
            let sem = &fal["sem_limitacao"];
            let lim = &fal["limitado"];
            let dif = &fal["diferenca_limitacao"];
            egui::Grid::new("falencia_comp_grid")
                .num_columns(4)
                .spacing([18.0, 5.0])
                .striped(true)
                .show(ui, |ui| {
                    for h in [
                        "Componente",
                        &format!(
                            "Sem limitação ({})",
                            sem["data_liquidacao"].as_str().unwrap_or("")
                        ),
                        &format!(
                            "Limitado ({})",
                            lim["data_liquidacao"].as_str().unwrap_or("")
                        ),
                        "Diferença",
                    ] {
                        ui.label(RichText::new(h).size(11.5).strong().color(p.fg_muted));
                    }
                    ui.end_row();

                    let linhas = [
                        (
                            "Principal corrigido",
                            sem["principal"]["corrigido"].as_str().unwrap_or("0"),
                            lim["principal"]["corrigido"].as_str().unwrap_or("0"),
                            dif["principal_corrigido"].as_str().unwrap_or("0"),
                            false,
                        ),
                        (
                            "Juros de mora",
                            sem["principal"]["juros"].as_str().unwrap_or("0"),
                            lim["principal"]["juros"].as_str().unwrap_or("0"),
                            dif["juros"].as_str().unwrap_or("0"),
                            false,
                        ),
                        (
                            "FGTS corrigido",
                            sem["fgts"]["corrigido"].as_str().unwrap_or("0"),
                            lim["fgts"]["corrigido"].as_str().unwrap_or("0"),
                            dif["fgts_corrigido"].as_str().unwrap_or("0"),
                            false,
                        ),
                        (
                            "Total (Principal + Juros + FGTS)",
                            sem["total_principal_e_fgts"].as_str().unwrap_or("0"),
                            lim["total_principal_e_fgts"].as_str().unwrap_or("0"),
                            dif["total_geral"].as_str().unwrap_or("0"),
                            true,
                        ),
                    ];
                    for (rot, a, b, d, bold) in linhas {
                        let r_lbl = if bold {
                            RichText::new(rot).size(12.2).strong().color(p.fg_primary)
                        } else {
                            RichText::new(rot).size(12.0).color(p.fg_secondary)
                        };
                        ui.label(r_lbl);
                        ui.label(RichText::new(format_brl(a)).monospace().size(12.0));
                        ui.label(
                            RichText::new(format_brl(b))
                                .monospace()
                                .size(12.0)
                                .color(p.accent),
                        );
                        ui.label(
                            RichText::new(format_brl(d))
                                .monospace()
                                .size(12.0)
                                .color(p.warn),
                        );
                        ui.end_row();
                    }
                });

            if let Some(avisos) = fal["avisos"].as_array() {
                for av in avisos {
                    if let Some(t) = av.as_str() {
                        ui.add_space(6.0);
                        notice_bar(ui, p, BadgeTone::Warn, "Aviso:", t);
                    }
                }
            }
        }
    });
}

// =============================================================================
// 4. PASSO 4 — ENCARGOS (INSS/IRPF), MULTAS, HONORÁRIOS E CUSTAS
// =============================================================================
const INDICES_OPTS: &[&str] = &[
    "ipca",
    "ipcae",
    "selic_fazenda",
    "selic_diaria",
    "taxa_legal",
    "inpc",
    "igpm",
    "jam",
    "unica_jt_mensal",
    "unica_jt_diaria",
    "tr",
];

fn view_correcao_encargos(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "4. Encargos e fechamento",
        Some(
            "Configure INSS, Imposto de Renda, multa do FGTS, honorários, multas/indenizações (Súmula 439), pensão e custas. Para índices e juros, acesse '3. Correção e juros'.",
        ),
    );

    inline_panel(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Correção e juros ativos:")
                    .size(12.0)
                    .strong()
                    .color(p.fg_secondary),
            );
            badge(ui, p, &st.regime_indices_curto(), BadgeTone::Info);
            if subtle_button(ui, p, "Configurar em 3. Correção e juros").clicked() {
                st.view = View::CorrecaoJuros;
            }
        });
    });

    ui.add_space(12.0);

    // Bloco 1: INSS e IRPF
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "INSS e Imposto de Renda");

        let prev_auto = st.enc_auto;
        ui.checkbox(
            &mut st.enc_auto,
            "Calcular INSS e IRPF automaticamente a partir das verbas tributáveis",
        );
        if st.enc_auto != prev_auto && st.enc_auto {
            st.sync_auto_encargos();
            st.run_fechamento(true);
        }
        ui.add_space(6.0);

        if st.enc_auto {
            // Regime patronal do INSS (Fixa, Por Período / Desoneração e Simples Nacional por período)
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Regime patronal do INSS:")
                        .size(12.0)
                        .strong()
                        .color(p.fg_secondary),
                );
                let prev_tipo = st.inss_tipo_emp;
                ui.selectable_value(
                    &mut st.inss_tipo_emp,
                    crate::encargos::TipoAliquotaEmpregador::Fixa,
                    "Alíquota fixa",
                );
                ui.selectable_value(
                    &mut st.inss_tipo_emp,
                    crate::encargos::TipoAliquotaEmpregador::PorPeriodo,
                    "Por período (Desoneração / Reoneração / FAP)",
                );
                if st.inss_tipo_emp != prev_tipo {
                    st.sync_auto_encargos();
                    st.run_fechamento(true);
                }
            });
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                if subtle_button(ui, p, "Simples Nacional (vínculo todo)").clicked() {
                    st.aplicar_preset_simples_integral();
                }
                if subtle_button(ui, p, "Desoneração plena (0% Empresa)").clicked() {
                    st.aplicar_preset_desoneracao_plena();
                }
                if subtle_button(ui, p, "Reoneração Lei 14.973/2024").clicked() {
                    st.aplicar_preset_reoneracao_14973();
                }
            });
            ui.add_space(8.0);

            ui.columns(4, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Empresa (%)",
                    &mut st.inss_emp_pct,
                    "20",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "SAT / RAT (%)",
                    &mut st.inss_rat_pct,
                    "3",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Terceiros (%)",
                    &mut st.inss_terc_pct,
                    "0",
                    true,
                );
                input_field(
                    &mut c[3],
                    p,
                    "Dependentes (IRPF)",
                    &mut st.enc_deps,
                    "0",
                    true,
                );
            });
            st.sync_inss_pat_total_str();
            ui.add_space(6.0);

            // Opções de encargos previdenciários e IRPF especial
            let mut recalc_enc = false;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .checkbox(&mut st.inss_apurar_salarios_pagos, "Apurar INSS sobre salários pagos")
                    .changed()
                {
                    recalc_enc = true;
                }
                if ui
                    .checkbox(
                        &mut st.inss_aplicar_lei_11941,
                        "SELIC previdenciária (Lei 11.941/2009)",
                    )
                    .changed()
                {
                    recalc_enc = true;
                }
                if st.inss_aplicar_lei_11941
                    && ui
                        .checkbox(
                            &mut st.inss_aplicar_multa_lei_11941,
                            "Multa INSS (0,33%/dia até 20%)",
                        )
                        .changed()
                {
                    recalc_enc = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .checkbox(
                        &mut st.enc_trib_excl_13,
                        "IRPF: tributação exclusiva do 13º salário",
                    )
                    .changed()
                {
                    recalc_enc = true;
                }
                if ui
                    .checkbox(
                        &mut st.enc_apos_65,
                        "IRPF: aposentado >= 65 anos (isenção adicional)",
                    )
                    .changed()
                {
                    recalc_enc = true;
                }
                if secondary_button(ui, p, "Recalcular tributos").clicked() {
                    recalc_enc = true;
                }
            });

            // Períodos de Simples Nacional (integral ou parcial)
            ui.add_space(8.0);
            inline_panel(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Períodos no Simples Nacional (zera Empresa, RAT e Terceiros no intervalo)")
                        .size(12.0)
                        .strong()
                        .color(p.fg_secondary),
                );
                ui.add_space(4.0);
                let mut rem_simples: Option<usize> = None;
                for (i, ps) in st.inss_periodos_simples.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        let tag = if ps.anexo_iv {
                            "Anexo IV (mantém Empresa/RAT)"
                        } else {
                            "Isento (0% patronal)"
                        };
                        ui.label(
                            RichText::new(format!("{} até {}  ·  {tag}", ps.inicio, ps.fim))
                                .monospace()
                                .size(11.8)
                                .color(p.fg_primary),
                        );
                        if subtle_button(ui, p, "Remover").clicked() {
                            rem_simples = Some(i);
                        }
                    });
                }
                if let Some(idx) = rem_simples {
                    st.inss_periodos_simples.remove(idx);
                    recalc_enc = true;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut st.simples_ini)
                            .hint_text("Início (aaaa-mm-dd)")
                            .desired_width(105.0),
                    );
                    ui.label(RichText::new("a").size(11.5).color(p.fg_muted));
                    ui.add(
                        TextEdit::singleline(&mut st.simples_fim)
                            .hint_text("Fim (aaaa-mm-dd)")
                            .desired_width(105.0),
                    );
                    ui.checkbox(&mut st.simples_anexo_iv, "Anexo IV");
                    if secondary_button(ui, p, "+ Período Simples").clicked() {
                        let ini = normalizar_data_br(&st.simples_ini);
                        let fim = normalizar_data_br(&st.simples_fim);
                        if !ini.is_empty() && !fim.is_empty() {
                            st.inss_periodos_simples.push(crate::encargos::PeriodoSimples {
                                inicio: ini,
                                fim,
                                anexo_iv: st.simples_anexo_iv,
                            });
                            recalc_enc = true;
                        }
                    }
                });
            });

            // Faixas por período (Desoneração da Folha / CPRB / Lei 14.973/2024 / FAP)
            if st.inss_tipo_emp == crate::encargos::TipoAliquotaEmpregador::PorPeriodo
                || !st.inss_aliquotas_periodos.is_empty()
            {
                ui.add_space(8.0);
                inline_panel(p).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        RichText::new(
                            "Alíquotas patronais por período (Desoneração da Folha / Reoneração / variação de RAT)",
                        )
                        .size(12.0)
                        .strong()
                        .color(p.fg_secondary),
                    );
                    ui.add_space(4.0);
                    let mut rem_per: Option<usize> = None;
                    for (i, fp) in st.inss_aliquotas_periodos.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            let desc = fp
                                .descricao
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .map(|s| format!(" ({s})"))
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(format!(
                                    "{} a {}  ·  Emp {}% · RAT {}% · Terc {}%{desc}",
                                    fp.inicio, fp.fim, fp.empresa, fp.rat, fp.terceiros
                                ))
                                .monospace()
                                .size(11.6)
                                .color(p.fg_primary),
                            );
                            if subtle_button(ui, p, "Remover").clicked() {
                                rem_per = Some(i);
                            }
                        });
                    }
                    if let Some(idx) = rem_per {
                        st.inss_aliquotas_periodos.remove(idx);
                        recalc_enc = true;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut st.pat_per_ini)
                                .hint_text("Início")
                                .desired_width(96.0),
                        );
                        ui.add(
                            TextEdit::singleline(&mut st.pat_per_fim)
                                .hint_text("Fim")
                                .desired_width(96.0),
                        );
                        ui.add(
                            TextEdit::singleline(&mut st.pat_per_emp)
                                .hint_text("Emp %")
                                .desired_width(52.0),
                        );
                        ui.add(
                            TextEdit::singleline(&mut st.pat_per_rat)
                                .hint_text("RAT %")
                                .desired_width(52.0),
                        );
                        ui.add(
                            TextEdit::singleline(&mut st.pat_per_terc)
                                .hint_text("Terc %")
                                .desired_width(52.0),
                        );
                        if secondary_button(ui, p, "+ Faixa patronal").clicked() {
                            let ini = normalizar_data_br(&st.pat_per_ini);
                            let fim = normalizar_data_br(&st.pat_per_fim);
                            if !ini.is_empty() && !fim.is_empty() {
                                st.inss_tipo_emp =
                                    crate::encargos::TipoAliquotaEmpregador::PorPeriodo;
                                st.inss_aliquotas_periodos.push(
                                    crate::encargos::PeriodoAliquotaEmpregador {
                                        inicio: ini,
                                        fim,
                                        empresa: normalizar_decimal_br(&st.pat_per_emp),
                                        rat: normalizar_decimal_br(&st.pat_per_rat),
                                        terceiros: normalizar_decimal_br(&st.pat_per_terc),
                                        descricao: (!st.pat_per_desc.trim().is_empty())
                                            .then(|| st.pat_per_desc.trim().to_owned()),
                                    },
                                );
                                recalc_enc = true;
                            }
                        }
                    });
                });
            }

            if recalc_enc {
                st.sync_auto_encargos();
                st.run_fechamento(true);
            }

            ui.add_space(8.0);
            kv_row(
                ui,
                p,
                "INSS do reclamante (descontado do crédito)",
                &format_brl(&st.fec_inss_rec),
                p.fg_primary,
                false,
            );
            kv_row(
                ui,
                p,
                "INSS patronal total (a cargo da reclamada)",
                &format_brl(&st.fec_inss_pat),
                p.fg_primary,
                false,
            );
            if let Some(pat) = &st.last_inss_patronal {
                let emp = pat["devido_empresa"].as_str().unwrap_or("0.00");
                let rat = pat["devido_rat"].as_str().unwrap_or("0.00");
                let ter = pat["devido_terceiros"].as_str().unwrap_or("0.00");
                let sel = pat["juros_selic_lei_11941"].as_str().unwrap_or("0.00");
                let mul = pat["multa_lei_11941"].as_str().unwrap_or("0.00");
                let pag = pat["salarios_pagos"]["total"].as_str().unwrap_or("0.00");
                ui.label(
                    RichText::new(format!(
                        "   Detalhe: Empresa {} · RAT {} · Terceiros {} · Sal. pagos {} · SELIC {} · Multa {}",
                        format_brl(emp),
                        format_brl(rat),
                        format_brl(ter),
                        format_brl(pag),
                        format_brl(sel),
                        format_brl(mul),
                    ))
                    .size(11.3)
                    .color(p.fg_muted),
                );
            }
            kv_row(
                ui,
                p,
                "IRPF do reclamante (juros excluídos — OJ 400 TST)",
                &format_brl(&st.fec_irpf),
                p.fg_primary,
                false,
            );
        } else {
            ui.columns(4, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Competência",
                    &mut st.enc_comp,
                    "2026-01",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Base INSS (R$)",
                    &mut st.enc_inss,
                    "3000.00",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "Bruto IRPF (R$)",
                    &mut st.enc_irpf,
                    "3000.00",
                    true,
                );
                input_field(
                    &mut c[3],
                    p,
                    "Meses RRA (1 = mensal)",
                    &mut st.enc_rra,
                    "1",
                    true,
                );
            });
            ui.add_space(6.0);
            ui.columns(3, |c| {
                input_field(&mut c[0], p, "Dependentes", &mut st.enc_deps, "0", true);
                input_field(
                    &mut c[1],
                    p,
                    "Outras deduções (R$)",
                    &mut st.enc_outras,
                    "0.00",
                    true,
                );
                input_field(
                    &mut c[2],
                    p,
                    "INSS patronal (R$)",
                    &mut st.fec_inss_pat,
                    "0.00",
                    true,
                );
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut st.enc_deduz_inss, "Deduzir INSS da base do IRPF");
                ui.checkbox(&mut st.enc_inc_juros, "Incluir juros de mora no IRPF");
            });
            ui.add_space(6.0);
            if primary_button(ui, p, "Calcular INSS e IRPF").clicked() {
                st.run_encargos_manual(false);
            }
        }

        if let Some(enc) = st.last_encargos.clone()
            && let Some(faixas) = enc["inss"]["parcelas"].as_array()
            && !faixas.is_empty()
        {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Faixas progressivas de INSS aplicadas:")
                    .size(12.0)
                    .color(p.fg_muted),
            );
            ui.add_space(4.0);
            charts::inss_brackets_chart(ui, p, faixas);
        }
    });

    ui.add_space(12.0);

    // Bloco 3: Multa do FGTS, honorários e custas
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Multa do FGTS, honorários e custas");
        ui.columns(4, |c| {
            c[0].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Multa do FGTS");
                egui::ComboBox::from_id_salt("fec_multa_clean")
                    .width(ui.available_width())
                    .selected_text(format!("{}%", st.fec_aliq_multa))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut st.fec_aliq_multa,
                            "40".into(),
                            "40% — Dispensa sem justa causa",
                        );
                        ui.selectable_value(
                            &mut st.fec_aliq_multa,
                            "20".into(),
                            "20% — Acordo ou culpa recíproca",
                        );
                        ui.selectable_value(&mut st.fec_aliq_multa, "0".into(), "0% — Sem multa");
                    });
            });
            input_field(
                &mut c[1],
                p,
                "Honorários (%)",
                &mut st.fec_hon_pct,
                "10",
                true,
            );
            c[2].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Base dos honorários");
                egui::ComboBox::from_id_salt("fec_hon_clean")
                    .width(ui.available_width())
                    .selected_text(base_hon_label(&st.fec_hon_base))
                    .show_ui(ui, |ui| {
                        for code in [
                            "bruto",
                            "bruto_menos_inss",
                            "bruto_menos_inss_e_previdencia",
                        ] {
                            ui.selectable_value(
                                &mut st.fec_hon_base,
                                code.into(),
                                base_hon_label(code),
                            );
                        }
                    });
            });
            input_field(
                &mut c[3],
                p,
                "Custas já recolhidas (R$)",
                &mut st.fec_custas_pagas,
                "0.00",
                true,
            );
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut st.fec_467, "Multa do art. 467 da CLT sobre o FGTS");
            ui.checkbox(&mut st.fec_fgts_comp, "Incluir FGTS no bruto da condenação");
            ui.checkbox(&mut st.fec_custas, "Calcular custas judiciais (2%)");
            ui.checkbox(&mut st.fec_teto, "Aplicar teto de 4× teto do INSS");
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, p, "Atualizar fechamento").clicked() {
                st.run_fechamento(false);
            }
            if secondary_button(ui, p, "Ver resumo do cálculo").clicked() {
                st.run_fechamento(true);
                st.view = View::Resumo;
            }
        });
    });

    ui.add_space(12.0);

    // Bloco 4: Multas, indenizações (Súmula 439), honorários extras e deduções adicionais
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(
            ui,
            p,
            "Multas, indenizações, honorários extras e deduções adicionais",
        );

        ui.columns(2, |c| {
            input_field(
                &mut c[0],
                p,
                "Previdência privada (desconto do reclamante, R$)",
                &mut st.fec_prev_priv,
                "0.00",
                true,
            );
            input_field(
                &mut c[1],
                p,
                "Pensão alimentícia (desconto do reclamante, R$)",
                &mut st.fec_pensao,
                "0.00",
                true,
            );
        });

        ui.add_space(10.0);
        hairline(ui, p);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Multas e indenizações (Súmula 439 TST, art. 467, má-fé)")
                    .strong()
                    .size(13.0)
                    .color(p.fg_primary),
            );
            if subtle_button(ui, p, "Dano moral (Súm. 439)").clicked() {
                st.multa_desc = "Indenização por dano moral (Súmula 439 TST)".into();
                st.multa_val = "10000.00".into();
                st.multa_juros = "0.00".into();
                st.multa_devedor = DevedorItem::Reclamado;
            }
            if subtle_button(ui, p, "Multa art. 467 CLT").clicked() {
                st.multa_desc = "Multa do art. 467 da CLT".into();
                st.multa_val = "1500.00".into();
                st.multa_juros = "0.00".into();
                st.multa_devedor = DevedorItem::Reclamado;
            }
            if subtle_button(ui, p, "Litigância de má-fé").clicked() {
                st.multa_desc = "Multa por litigância de má-fé (art. 793-C CLT)".into();
                st.multa_val = "500.00".into();
                st.multa_juros = "0.00".into();
                st.multa_devedor = DevedorItem::Reclamante;
            }
        });
        ui.add_space(6.0);
        ui.columns(4, |c| {
            input_field(
                &mut c[0],
                p,
                "Descrição",
                &mut st.multa_desc,
                "Dano moral",
                false,
            );
            input_field(
                &mut c[1],
                p,
                "Valor corrigido (R$)",
                &mut st.multa_val,
                "10000.00",
                true,
            );
            input_field(
                &mut c[2],
                p,
                "Juros de mora (R$)",
                &mut st.multa_juros,
                "0.00",
                true,
            );
            c[3].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Devedor");
                egui::ComboBox::from_id_salt("multa_devedor_cb")
                    .width(ui.available_width())
                    .selected_text(match st.multa_devedor {
                        DevedorItem::Reclamado => "Reclamado (soma ao bruto)",
                        DevedorItem::Reclamante => "Reclamante (desconto)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut st.multa_devedor,
                            DevedorItem::Reclamado,
                            "Reclamado (soma ao bruto)",
                        );
                        ui.selectable_value(
                            &mut st.multa_devedor,
                            DevedorItem::Reclamante,
                            "Reclamante (desconto)",
                        );
                    });
            });
        });
        ui.add_space(6.0);
        if secondary_button(ui, p, "+ Adicionar multa / indenização").clicked() {
            st.add_multa_indenizacao();
        }
        if !st.multas_indenizacoes.is_empty() {
            ui.add_space(6.0);
            let mut rem_m: Option<usize> = None;
            for (i, m) in st.multas_indenizacoes.iter().enumerate() {
                let w = ui.available_width().max(360.0);
                let act_w = 72.0;
                let val_w = 135.0;
                let info_w = (w - act_w - val_w - 20.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, info_w, false, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&m.descricao).strong().size(12.5));
                            badge(
                                ui,
                                p,
                                match m.devedor {
                                    DevedorItem::Reclamado => "Reclamado",
                                    DevedorItem::Reclamante => "Desconto reclamante",
                                },
                                match m.devedor {
                                    DevedorItem::Reclamado => BadgeTone::Info,
                                    DevedorItem::Reclamante => BadgeTone::Warn,
                                },
                            );
                        });
                    });
                    col_box(ui, val_w, true, |ui| {
                        let txt = if is_positive_dec(&m.juros_mora) {
                            format!(
                                "{} + {}",
                                format_brl(&m.valor_corrigido),
                                format_brl(&m.juros_mora)
                            )
                        } else {
                            format_brl(&m.valor_corrigido)
                        };
                        ui.label(RichText::new(txt).monospace().size(12.0));
                    });
                    col_box(ui, act_w, true, |ui| {
                        if danger_button(ui, p, "Excluir").clicked() {
                            rem_m = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = rem_m {
                st.remove_multa_indenizacao(i);
            }
        }

        ui.add_space(10.0);
        hairline(ui, p);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Honorários periciais e sucumbência recíproca")
                    .strong()
                    .size(13.0)
                    .color(p.fg_primary),
            );
            if subtle_button(ui, p, "Honorários periciais").clicked() {
                st.hon_extra_desc = "Honorários periciais contábeis".into();
                st.hon_extra_val = "2500.00".into();
                st.hon_extra_tipo = TipoHonorarioItem::Pericial;
                st.hon_extra_devedor = DevedorItem::Reclamado;
            }
            if subtle_button(ui, p, "Sucumbência recíproca (reclamante)").clicked() {
                st.hon_extra_desc = "Honorários sucumbenciais recíprocos".into();
                st.hon_extra_val = "1000.00".into();
                st.hon_extra_tipo = TipoHonorarioItem::Sucumbencial;
                st.hon_extra_devedor = DevedorItem::Reclamante;
            }
        });
        ui.add_space(6.0);
        ui.columns(4, |c| {
            input_field(
                &mut c[0],
                p,
                "Descrição",
                &mut st.hon_extra_desc,
                "Honorários periciais",
                false,
            );
            c[1].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Natureza");
                egui::ComboBox::from_id_salt("hon_extra_tipo_cb")
                    .width(ui.available_width())
                    .selected_text(match st.hon_extra_tipo {
                        TipoHonorarioItem::Pericial => "Pericial",
                        TipoHonorarioItem::Sucumbencial => "Sucumbencial",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut st.hon_extra_tipo,
                            TipoHonorarioItem::Pericial,
                            "Pericial",
                        );
                        ui.selectable_value(
                            &mut st.hon_extra_tipo,
                            TipoHonorarioItem::Sucumbencial,
                            "Sucumbencial",
                        );
                    });
            });
            c[2].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Devedor");
                egui::ComboBox::from_id_salt("hon_extra_dev_cb")
                    .width(ui.available_width())
                    .selected_text(match st.hon_extra_devedor {
                        DevedorItem::Reclamado => "Reclamado",
                        DevedorItem::Reclamante => "Reclamante (desconto)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut st.hon_extra_devedor,
                            DevedorItem::Reclamado,
                            "Reclamado",
                        );
                        ui.selectable_value(
                            &mut st.hon_extra_devedor,
                            DevedorItem::Reclamante,
                            "Reclamante (desconto)",
                        );
                    });
            });
            input_field(
                &mut c[3],
                p,
                "Valor fixo (R$)",
                &mut st.hon_extra_val,
                "2500.00",
                true,
            );
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, p, "+ Adicionar honorário").clicked() {
                st.add_honorario_extra();
            }
            if primary_button(ui, p, "Aplicar deduções e atualizar fechamento").clicked() {
                st.run_fechamento(false);
            }
        });
        if !st.honorarios_extras.is_empty() {
            ui.add_space(6.0);
            let mut rem_h: Option<usize> = None;
            for (i, h) in st.honorarios_extras.iter().enumerate() {
                let w = ui.available_width().max(360.0);
                let act_w = 72.0;
                let val_w = 104.0;
                let info_w = (w - act_w - val_w - 20.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, info_w, false, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&h.descricao).strong().size(12.5));
                            badge(
                                ui,
                                p,
                                match h.tipo {
                                    TipoHonorarioItem::Pericial => "Pericial",
                                    TipoHonorarioItem::Sucumbencial => "Sucumbencial",
                                },
                                BadgeTone::Neutral,
                            );
                            badge(
                                ui,
                                p,
                                match h.devedor {
                                    DevedorItem::Reclamado => "Reclamado",
                                    DevedorItem::Reclamante => "Reclamante",
                                },
                                match h.devedor {
                                    DevedorItem::Reclamado => BadgeTone::Info,
                                    DevedorItem::Reclamante => BadgeTone::Warn,
                                },
                            );
                        });
                    });
                    col_box(ui, val_w, true, |ui| {
                        let txt = h.valor_fixo.as_deref().map(format_brl).unwrap_or_else(|| {
                            format!("{}%", h.percentual.as_deref().unwrap_or("0"))
                        });
                        ui.label(RichText::new(txt).monospace().size(12.5));
                    });
                    col_box(ui, act_w, true, |ui| {
                        if danger_button(ui, p, "Excluir").clicked() {
                            rem_h = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = rem_h {
                st.remove_honorario_extra(i);
            }
        }
    });
}

// =============================================================================
// 4b. PASSO 5 — ATUALIZAÇÃO DE EXECUÇÃO, ALVARÁS / DEPÓSITOS E CÁLCULO EXTERNO
// =============================================================================
fn regime_atualiz_label(r: RegimeAtualizacao) -> &'static str {
    match r {
        RegimeAtualizacao::IpcaTaxaLegal => "IPCA + Taxa Legal (Lei 14.905/2024)",
        RegimeAtualizacao::SelicFazenda => "SELIC Receita Federal (ADC 58)",
        RegimeAtualizacao::Ipcae => "IPCA-E + juros simples",
        RegimeAtualizacao::TabelaUnicaJt => "Tabela Única JT + juros simples",
        RegimeAtualizacao::Manual => "Manual (apenas juros pro rata)",
    }
}

fn imputacao_label(o: OrdemImputacao) -> &'static str {
    match o {
        OrdemImputacao::Proporcional => "Proporcional (padrão PJe-Calc)",
        OrdemImputacao::JurosPrimeiro => "Juros primeiro (art. 354 CC)",
        OrdemImputacao::PrincipalPrimeiro => "Principal primeiro",
    }
}

fn tipo_evento_label(t: TipoEventoPagamento) -> &'static str {
    match t {
        TipoEventoPagamento::Alvara => "Alvará ao reclamante",
        TipoEventoPagamento::DepositoRecursal => "Depósito recursal",
        TipoEventoPagamento::DepositoJudicial => "Depósito judicial",
        TipoEventoPagamento::GpsInss => "GPS / DARF INSS",
        TipoEventoPagamento::DarfIrpf => "DARF IRPF",
        TipoEventoPagamento::Honorarios => "Honorários pagos",
        TipoEventoPagamento::GuiaCustas => "GRU Custas",
        TipoEventoPagamento::FgtsGuia => "Guia FGTS (GRF)",
    }
}

fn view_atualizacao(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "5. Atualização e alvarás",
        Some(
            "Atualize o cálculo homologado até nova data com cronologia de alvarás, depósitos recursais e guias — ou digite saldos de um cálculo externo.",
        ),
    );

    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            let b_atual = if !st.atualiz.modo_externo {
                primary_button(ui, p, "Atualizar cálculo atual")
            } else {
                secondary_button(ui, p, "Atualizar cálculo atual")
            };
            if b_atual.clicked() {
                st.preencher_atualizacao_do_calculo(false);
            }
            let b_ext = if st.atualiz.modo_externo {
                primary_button(ui, p, "Modo Cálculo Externo (manual)")
            } else {
                secondary_button(ui, p, "Modo Cálculo Externo (manual)")
            };
            if b_ext.clicked() {
                st.atualiz.modo_externo = true;
            }
            if subtle_button(ui, p, "Puxar saldos do Resumo agora").clicked() {
                st.preencher_atualizacao_do_calculo(false);
            }
        });

        ui.add_space(10.0);
        ui.columns(4, |c| {
            input_field(
                &mut c[0],
                p,
                "Data-base homologada",
                &mut st.atualiz.data_base,
                "2026-01-31",
                true,
            );
            input_field(
                &mut c[1],
                p,
                "Atualizar até",
                &mut st.atualiz.data_atualizacao,
                "2026-12-11",
                true,
            );
            c[2].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Regime de atualização");
                egui::ComboBox::from_id_salt("atualiz_regime_cb")
                    .width(ui.available_width())
                    .selected_text(regime_atualiz_label(st.atualiz.regime))
                    .show_ui(ui, |ui| {
                        for opt in [
                            RegimeAtualizacao::IpcaTaxaLegal,
                            RegimeAtualizacao::SelicFazenda,
                            RegimeAtualizacao::Ipcae,
                            RegimeAtualizacao::TabelaUnicaJt,
                            RegimeAtualizacao::Manual,
                        ] {
                            ui.selectable_value(
                                &mut st.atualiz.regime,
                                opt,
                                regime_atualiz_label(opt),
                            );
                        }
                    });
            });
            c[3].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Imputação de alvarás");
                egui::ComboBox::from_id_salt("atualiz_imp_cb")
                    .width(ui.available_width())
                    .selected_text(imputacao_label(st.atualiz.ordem_imputacao))
                    .show_ui(ui, |ui| {
                        for opt in [
                            OrdemImputacao::Proporcional,
                            OrdemImputacao::JurosPrimeiro,
                            OrdemImputacao::PrincipalPrimeiro,
                        ] {
                            ui.selectable_value(
                                &mut st.atualiz.ordem_imputacao,
                                opt,
                                imputacao_label(opt),
                            );
                        }
                    });
            });
        });

        ui.add_space(8.0);
        ui.columns(4, |c| {
            input_field(
                &mut c[0],
                p,
                "Principal (R$)",
                &mut st.atualiz.principal,
                "10000.00",
                true,
            );
            input_field(
                &mut c[1],
                p,
                "Juros acumulados (R$)",
                &mut st.atualiz.juros,
                "0.00",
                true,
            );
            input_field(
                &mut c[2],
                p,
                "FGTS + multa (R$)",
                &mut st.atualiz.fgts,
                "0.00",
                true,
            );
            input_field(
                &mut c[3],
                p,
                "Honorários (R$)",
                &mut st.atualiz.honorarios,
                "0.00",
                true,
            );
        });
        ui.add_space(6.0);
        ui.columns(5, |c| {
            input_field(
                &mut c[0],
                p,
                "INSS reclamante",
                &mut st.atualiz.inss_reclamante,
                "0.00",
                true,
            );
            input_field(
                &mut c[1],
                p,
                "INSS patronal",
                &mut st.atualiz.inss_patronal,
                "0.00",
                true,
            );
            input_field(&mut c[2], p, "IRPF", &mut st.atualiz.irpf, "0.00", true);
            input_field(&mut c[3], p, "Custas", &mut st.atualiz.custas, "0.00", true);
            input_field(
                &mut c[4],
                p,
                "Juros (% a.m., opc.)",
                &mut st.atualiz.taxa_juros_mensal,
                "0.00",
                true,
            );
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut st.atualiz.ignorar_negativos,
                "Ignorar índices negativos",
            );
            ui.checkbox(
                &mut st.atualiz.excedente_abate_outros,
                "Excedente de alvará/depósito abate honorários, INSS, IRPF e custas",
            );
        });

        ui.add_space(10.0);
        hairline(ui, p);
        ui.add_space(8.0);
        section_heading(ui, p, "Alvarás, depósitos recursais e guias pagas");
        ui.columns(4, |c| {
            input_field(
                &mut c[0],
                p,
                "Data do evento",
                &mut st.atualiz.ev_data,
                "2026-06-30",
                true,
            );
            c[1].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Tipo");
                egui::ComboBox::from_id_salt("atualiz_ev_tipo_cb")
                    .width(ui.available_width())
                    .selected_text(tipo_evento_label(st.atualiz.ev_tipo))
                    .show_ui(ui, |ui| {
                        for opt in [
                            TipoEventoPagamento::Alvara,
                            TipoEventoPagamento::DepositoRecursal,
                            TipoEventoPagamento::DepositoJudicial,
                            TipoEventoPagamento::GpsInss,
                            TipoEventoPagamento::DarfIrpf,
                            TipoEventoPagamento::Honorarios,
                            TipoEventoPagamento::GuiaCustas,
                            TipoEventoPagamento::FgtsGuia,
                        ] {
                            ui.selectable_value(
                                &mut st.atualiz.ev_tipo,
                                opt,
                                tipo_evento_label(opt),
                            );
                        }
                    });
            });
            input_field(
                &mut c[2],
                p,
                "Descrição",
                &mut st.atualiz.ev_desc,
                "Alvará judicial",
                false,
            );
            input_field(
                &mut c[3],
                p,
                "Valor pago (R$)",
                &mut st.atualiz.ev_valor,
                "3000.00",
                true,
            );
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if secondary_button(ui, p, "+ Lançar evento").clicked() {
                st.add_evento_atualizacao();
            }
            if primary_button(ui, p, "Atualizar saldo de execução").clicked() {
                st.run_atualizacao(false);
            }
        });

        if !st.atualiz.eventos.is_empty() {
            ui.add_space(8.0);
            let mut rem_ev: Option<usize> = None;
            for (i, ev) in st.atualiz.eventos.iter().enumerate() {
                let w = ui.available_width().max(380.0);
                let act_w = 72.0;
                let val_w = 112.0;
                let info_w = (w - act_w - val_w - 20.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    col_box(ui, info_w, false, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format_date_br(&ev.data))
                                    .monospace()
                                    .size(12.0)
                                    .color(p.fg_muted),
                            );
                            badge(ui, p, tipo_evento_label(ev.tipo), BadgeTone::Info);
                            if !ev.descricao.is_empty() {
                                ui.label(RichText::new(&ev.descricao).size(12.5));
                            }
                        });
                    });
                    col_box(ui, val_w, true, |ui| {
                        ui.label(
                            RichText::new(format_brl(&ev.valor))
                                .monospace()
                                .strong()
                                .size(12.5),
                        );
                    });
                    col_box(ui, act_w, true, |ui| {
                        if danger_button(ui, p, "Excluir").clicked() {
                            rem_ev = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = rem_ev {
                st.remove_evento_atualizacao(i);
            }
        }
    });

    if let Some(err) = &st.err_atualizacao {
        ui.add_space(8.0);
        notice_bar(ui, p, BadgeTone::Danger, "Erro na atualização:", err);
    }

    if let Some(res) = st.last_atualizacao.clone() {
        ui.add_space(12.0);
        let r = &res["resumo"];
        let quitado = r["quitado"].as_bool().unwrap_or(false);
        ui.columns(3, |cols| {
            metric_box(
                &mut cols[0],
                p,
                "Total já pago / abatido",
                &format_brl(r["total_ja_pago"].as_str().unwrap_or("0.00")),
                &format!(
                    "Acréscimos no período: {}",
                    format_brl(r["total_acrescimos"].as_str().unwrap_or("0.00"))
                ),
                Some(p.ok),
            );
            metric_box(
                &mut cols[1],
                p,
                "Líquido remanescente reclamante",
                &format_brl(
                    r["liquido_remanescente_reclamante"]
                        .as_str()
                        .unwrap_or("0.00"),
                ),
                &format!(
                    "Atualizado até {}",
                    format_date_br(res["data_atualizacao"].as_str().unwrap_or(""))
                ),
                Some(if quitado { p.ok } else { p.fg_primary }),
            );
            let exc = r["excedente_a_devolver"].as_str().unwrap_or("0.00");
            metric_box(
                &mut cols[2],
                p,
                if quitado {
                    "Débito quitado"
                } else {
                    "Saldo remanescente reclamado"
                },
                &format_brl(r["total_remanescente_reclamado"].as_str().unwrap_or("0.00")),
                &if is_positive_dec(exc) {
                    format!("Excedente a devolver: {}", format_brl(exc))
                } else {
                    "Inclui principal, juros, FGTS, INSS patronal, honorários e custas".into()
                },
                Some(if quitado { p.ok } else { p.info }),
            );
        });

        ui.add_space(10.0);
        section_frame(p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            section_heading(ui, p, "Extrato cronológico de atualização");
            if let Some(arr) = res["extrato"].as_array() {
                ScrollArea::horizontal()
                    .id_salt("atualiz_extrato_hscroll")
                    .show(ui, |ui| {
                        egui::Grid::new("atualiz_extrato_grid")
                            .num_columns(6)
                            .spacing([12.0, 5.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for h in [
                                    "Período",
                                    "Evento",
                                    "Fator / Juros%",
                                    "Acréscimo",
                                    "Abatido",
                                    "Saldo após",
                                ] {
                                    ui.label(
                                        RichText::new(h).size(11.5).strong().color(p.fg_muted),
                                    );
                                }
                                ui.end_row();
                                for row in arr {
                                    let d1 = format_date_br(
                                        row["data_inicio_segmento"].as_str().unwrap_or(""),
                                    );
                                    let d2 =
                                        format_date_br(row["data_evento"].as_str().unwrap_or(""));
                                    ui.label(
                                        RichText::new(format!("{d1} → {d2}"))
                                            .monospace()
                                            .size(11.5),
                                    );
                                    ui.label(
                                        RichText::new(row["descricao"].as_str().unwrap_or(""))
                                            .size(12.0),
                                    );
                                    let fat = row["fator_correcao"].as_str().unwrap_or("1");
                                    let fat_s: String = fat.chars().take(8).collect();
                                    let jp =
                                        row["juros_percentual_periodo"].as_str().unwrap_or("0");
                                    let jp_s: String = jp.chars().take(6).collect();
                                    ui.label(
                                        RichText::new(format!("{fat_s} · +{jp_s}%"))
                                            .monospace()
                                            .size(11.5),
                                    );
                                    ui.label(
                                        RichText::new(format_brl(
                                            row["acrescimo_periodo"].as_str().unwrap_or("0.00"),
                                        ))
                                        .monospace()
                                        .size(12.0),
                                    );
                                    ui.label(
                                        RichText::new(format_brl(
                                            row["valor_abatido"].as_str().unwrap_or("0.00"),
                                        ))
                                        .monospace()
                                        .size(12.0)
                                        .color(p.ok),
                                    );
                                    ui.label(
                                        RichText::new(format_brl(
                                            row["saldo_reclamado_depois"]
                                                .as_str()
                                                .unwrap_or("0.00"),
                                        ))
                                        .monospace()
                                        .strong()
                                        .size(12.0),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            }
        });
    }
}

// =============================================================================
// 5. AUDITAR E COMPARAR ARQUIVOS .PJC (A × B — IMPUGNAÇÃO ART. 879, § 2º, CLT)
// =============================================================================
fn view_auditar_pjc(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "Auditar e comparar arquivos .pjc",
        Some(
            "Confira fórmulas de um arquivo .pjc do PJe-Calc Cidadão ou compare dois cálculos lado a lado para fundamentar impugnação.",
        ),
    );

    ui.horizontal_wrapped(|ui| {
        let b_aud = if st.pjc_modo == PjcModo::Auditar {
            primary_button(ui, p, "Auditar arquivo .pjc")
        } else {
            secondary_button(ui, p, "Auditar arquivo .pjc")
        };
        if b_aud.clicked() {
            st.pjc_modo = PjcModo::Auditar;
        }
        let b_cmp = if st.pjc_modo == PjcModo::Comparar {
            primary_button(ui, p, "Comparar cálculos A × B (Impugnação)")
        } else {
            secondary_button(ui, p, "Comparar cálculos A × B (Impugnação)")
        };
        if b_cmp.clicked() {
            st.pjc_modo = PjcModo::Comparar;
        }
    });
    ui.add_space(10.0);

    if st.pjc_modo == PjcModo::Comparar {
        view_comparar_pjc(ui, st, p);
        return;
    }

    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, p, "Abrir arquivo .pjc...").clicked() {
                st.dialog_abrir_pjc();
            }
            if st.pjc_bytes.is_some()
                && secondary_button(ui, p, "Carregar cálculo completo para edição").clicked()
            {
                st.importar_pjc_atual_para_calculo();
            }
            if st.pjc_bytes.is_some()
                && secondary_button(ui, p, "Comparar contra cálculo atual").clicked()
            {
                st.comparar_com_pjc_aberto();
            }
            if secondary_button(ui, p, "Gerar e auditar o cálculo atual").clicked() {
                st.gerar_e_auditar_pjc();
            }
            if subtle_button(ui, p, "Testar com arquivo de amostra").clicked() {
                st.load_sample_pjc();
            }
        });

        if let Some(err) = &st.err_pjc {
            ui.add_space(8.0);
            notice_bar(ui, p, BadgeTone::Danger, "Não foi possível ler o arquivo:", err);
        }

        if let (Some(insp), Some(aud)) = (st.pjc_inspect.clone(), st.pjc_audit.clone()) {
            ui.add_space(12.0);
            let conf = aud["auditoria"]["conferidas"].as_u64().unwrap_or(0);
            let div = aud["auditoria"]["divergentes"].as_u64().unwrap_or(0);
            let nv = aud["auditoria"]["nao_verificadas"].as_u64().unwrap_or(0);
            let adm = insp["calculo"]["data_admissao"].as_str().unwrap_or("—");
            let dem = insp["calculo"]["data_demissao"].as_str().unwrap_or("—");
            let ver = insp["calculo"]["versao_do_sistema"].as_str().unwrap_or("—");

            ui.columns(3, |cols| {
                metric_box(
                    &mut cols[0],
                    p,
                    "Arquivo analisado",
                    &st.pjc_name,
                    &format!("PJe-Calc {ver} · {adm} a {dem}"),
                    None,
                );
                metric_box(
                    &mut cols[1],
                    p,
                    "Ocorrências conferidas",
                    &conf.to_string(),
                    &format!("Informadas (sem fórmula): {nv}"),
                    Some(p.ok),
                );
                metric_box(
                    &mut cols[2],
                    p,
                    "Divergências encontradas",
                    &div.to_string(),
                    if div == 0 {
                        "Todos os valores batem ao centavo"
                    } else {
                        "Confira os itens sinalizados abaixo"
                    },
                    Some(if div == 0 { p.ok } else { p.danger }),
                );
            });

            if let Some(achados) = aud["achados"].as_array()
                && !achados.is_empty()
            {
                ui.add_space(10.0);
                for a in achados.iter().take(6) {
                    let sit = a["situacao"].as_str().unwrap_or("");
                    let vb = a["verba"].to_string();
                    if sit == "divergente" {
                        notice_bar(
                            ui,
                            p,
                            BadgeTone::Danger,
                            &format!("Divergência de {} na verba #{vb}:", a["desvio"].as_str().unwrap_or("")),
                            &format!(
                                "gravado {} vs recalculado {}",
                                a["registrado"].as_str().unwrap_or(""),
                                a["recalculado"].as_str().unwrap_or("")
                            ),
                        );
                    } else {
                        notice_bar(
                            ui,
                            p,
                            BadgeTone::Info,
                            &format!("Verba #{vb}:"),
                            "valor informado manualmente no arquivo (sem fórmula para recálculo).",
                        );
                    }
                    ui.add_space(4.0);
                }
            }

            ui.add_space(12.0);
            let mut pick_verba: Option<usize> = None;
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    section_heading(ui, p, "Verbas no arquivo");
                    if let Some(verbas) = insp["verbas"].as_array() {
                        for (idx, v) in verbas.iter().enumerate() {
                            let nome = v["nome"].as_str().map(ToOwned::to_owned).unwrap_or_else(|| {
                                let tipo = v["tipo"].as_str().unwrap_or("calculada");
                                let car = v["caracteristica"].as_str().unwrap_or("COMUM");
                                format!("Verba #{} ({tipo} · {car})", idx + 1)
                            });
                            let qtd = v["quantidade_ocorrencias"].as_u64().unwrap_or(0);
                            let mes_lbl = if qtd == 1 { "mês" } else { "meses" };
                            ui.horizontal(|ui| {
                                let lbl_w = (ui.available_width() - 86.0).max(120.0);
                                col_box(ui, lbl_w, false, |ui| {
                                    ui.add(
                                        egui::Label::new(format!("{nome} ({qtd} {mes_lbl})"))
                                            .wrap(),
                                    );
                                });
                                col_box(ui, 76.0, true, |ui| {
                                    if subtle_button(ui, p, "Abrir").clicked() {
                                        pick_verba = Some(idx + 1);
                                    }
                                });
                            });
                            ui.add_space(4.0);
                        }
                    }
                });

                cols[1].vertical(|ui| {
                    section_heading(ui, p, "Ocorrências da verba selecionada");
                    if let Some(det) = st.pjc_verba_detalhe.clone() {
                        if primary_button(ui, p, "Importar verba para o cálculo").clicked() {
                            st.import_pjc_verba_to_calc();
                        }
                        ui.add_space(8.0);
                        if let Some(arr) = det["ocorrencias"].as_array() {
                            for o in arr.iter().take(24) {
                                let dt = o["data_inicial"].as_str().unwrap_or("");
                                let dif = o["diferenca"].as_str().unwrap_or("0.00");
                                let dev = o["devido"].as_str().unwrap_or("0.00");
                                kv_row(
                                    ui,
                                    p,
                                    &format!("{dt} (devido {})", format_brl(dev)),
                                    &format_brl(dif),
                                    p.fg_primary,
                                    false,
                                );
                            }
                        }
                    } else {
                        ui.label(
                            RichText::new("Selecione 'Abrir' em qualquer verba à esquerda para consultar as ocorrências.")
                                .color(p.fg_muted),
                        );
                    }
                });
            });
            if let Some(n) = pick_verba {
                st.inspect_pjc_verba(n);
            }
        } else {
            ui.add_space(12.0);
            inline_panel(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Nenhum arquivo .pjc aberto.")
                        .strong()
                        .color(p.fg_primary),
                );
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Clique em 'Abrir arquivo .pjc...' ou arraste o arquivo para esta janela. O programa recalcula as ocorrências e destaca diferenças em centavos.",
                        )
                        .size(12.5)
                        .color(p.fg_secondary),
                    )
                    .wrap(),
                );
            });
        }
    });
}

// =============================================================================
// 5b. COMPARADOR A × B PARA IMPUGNAÇÃO AOS CÁLCULOS
// =============================================================================
fn view_comparar_pjc(ui: &mut Ui, st: &mut AppState, p: Palette) {
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Selecionar os dois cálculos para confronto");
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                ui.checkbox(
                    &mut st.comp_usar_atual_como_a,
                    "Usar cálculo aberto na área de trabalho como Cálculo A",
                );
                ui.add_space(4.0);
                input_field(
                    ui,
                    p,
                    "Rótulo do Cálculo A",
                    &mut st.comp_rotulo_a,
                    "Cálculo atual",
                    false,
                );
                ui.add_space(6.0);
                if secondary_button(ui, p, "Escolher arquivo A (.pjc/.json/.csv)...").clicked() {
                    st.dialog_selecionar_arquivo_comparar(true);
                }
            });
            cols[1].vertical(|ui| {
                let status_b = if st.comp_calc_b.is_some() {
                    format!("Carregado: {}", st.comp_rotulo_b)
                } else {
                    "Nenhum arquivo B selecionado ainda".into()
                };
                ui.label(RichText::new(status_b).size(12.0).color(p.fg_muted));
                ui.add_space(4.0);
                input_field(
                    ui,
                    p,
                    "Rótulo do Cálculo B",
                    &mut st.comp_rotulo_b,
                    "Parte contrária / Perito",
                    false,
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if primary_button(ui, p, "Escolher arquivo B (.pjc/.json/.csv)...").clicked() {
                        st.dialog_selecionar_arquivo_comparar(false);
                    }
                    if st.pjc_bytes.is_some()
                        && subtle_button(ui, p, "Usar .pjc da auditoria").clicked()
                    {
                        st.comparar_com_pjc_aberto();
                    }
                });
            });
        });

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, p, "Comparar cálculos A × B").clicked() {
                st.run_comparacao();
            }
            if st.last_comparacao.is_some()
                && secondary_button(ui, p, "Salvar minuta de impugnação (.md)").clicked()
            {
                st.dialog_salvar_impugnacao();
            }
        });
    });

    if let Some(err) = &st.err_comparacao {
        ui.add_space(8.0);
        notice_bar(ui, p, BadgeTone::Danger, "Não foi possível comparar:", err);
    }

    if let Some(cmp) = st.last_comparacao.clone() {
        ui.add_space(12.0);
        let r = &cmp["resumo"];
        let ra = cmp["rotulo_a"].as_str().unwrap_or("Cálculo A");
        let rb = cmp["rotulo_b"].as_str().unwrap_or("Cálculo B");
        let dt = r["delta_total"].as_str().unwrap_or("0.00");
        ui.columns(3, |cols| {
            metric_box(
                &mut cols[0],
                p,
                ra,
                &format_brl(r["total_comparado_a"].as_str().unwrap_or("0.00")),
                &format!(
                    "FGTS: {}",
                    format_brl(r["fgts_a"].as_str().unwrap_or("0.00"))
                ),
                None,
            );
            metric_box(
                &mut cols[1],
                p,
                rb,
                &format_brl(r["total_comparado_b"].as_str().unwrap_or("0.00")),
                &format!(
                    "FGTS: {}",
                    format_brl(r["fgts_b"].as_str().unwrap_or("0.00"))
                ),
                None,
            );
            metric_box(
                &mut cols[2],
                p,
                "Diferença (A − B)",
                &format_brl(dt),
                &format!(
                    "{} divergente(s) · {} idêntica(s)",
                    r["verbas_divergentes"].as_u64().unwrap_or(0)
                        + r["verbas_so_em_a"].as_u64().unwrap_or(0)
                        + r["verbas_so_em_b"].as_u64().unwrap_or(0),
                    r["verbas_identicas"].as_u64().unwrap_or(0)
                ),
                Some(if dt == "0.00" { p.ok } else { p.danger }),
            );
        });

        if let Some(dps) = cmp["divergencias_parametros"].as_array()
            && !dps.is_empty()
        {
            ui.add_space(10.0);
            section_frame(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                section_heading(ui, p, "Parâmetros divergentes");
                egui::Grid::new("cmp_params_grid")
                    .num_columns(3)
                    .spacing([14.0, 5.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Parâmetro")
                                .strong()
                                .size(11.5)
                                .color(p.fg_muted),
                        );
                        ui.label(RichText::new(ra).strong().size(11.5).color(p.fg_muted));
                        ui.label(RichText::new(rb).strong().size(11.5).color(p.fg_muted));
                        ui.end_row();
                        for dp in dps {
                            ui.label(
                                RichText::new(dp["parametro"].as_str().unwrap_or("")).size(12.0),
                            );
                            ui.label(
                                RichText::new(dp["valor_a"].as_str().unwrap_or(""))
                                    .monospace()
                                    .size(12.0),
                            );
                            ui.label(
                                RichText::new(dp["valor_b"].as_str().unwrap_or(""))
                                    .monospace()
                                    .size(12.0),
                            );
                            ui.end_row();
                        }
                    });
            });
        }

        if let Some(vbs) = cmp["verbas"].as_array() {
            ui.add_space(10.0);
            section_frame(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                section_heading(ui, p, "Mapa comparativo verba a verba (maiores diferenças primeiro)");
                for v in vbs {
                    let sit = v["situacao"].as_str().unwrap_or("identica");
                    let (tone, tag) = match sit {
                        "identica" => (BadgeTone::Ok, "Idêntica"),
                        "so_em_a" => (BadgeTone::Info, "Só em A"),
                        "so_em_b" => (BadgeTone::Warn, "Só em B"),
                        _ => (BadgeTone::Danger, "Divergente"),
                    };
                    let w = ui.available_width().max(460.0);
                    let col_d = 110.0;
                    let col_b = 104.0;
                    let col_a = 104.0;
                    let col_t = (w - col_d - col_b - col_a - 24.0).max(120.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        col_box(ui, col_t, false, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                badge(ui, p, tag, tone);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(v["titulo"].as_str().unwrap_or(""))
                                            .strong()
                                            .size(12.5),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                        col_box(ui, col_a, true, |ui| {
                            ui.label(
                                RichText::new(format_brl(v["total_a"].as_str().unwrap_or("0.00")))
                                    .monospace()
                                    .size(12.0),
                            );
                        });
                        col_box(ui, col_b, true, |ui| {
                            ui.label(
                                RichText::new(format_brl(v["total_b"].as_str().unwrap_or("0.00")))
                                    .monospace()
                                    .size(12.0),
                            );
                        });
                        col_box(ui, col_d, true, |ui| {
                            let d_s = v["delta_total"].as_str().unwrap_or("0.00");
                            ui.label(
                                RichText::new(format_brl(d_s))
                                    .monospace()
                                    .strong()
                                    .size(12.0)
                                    .color(if d_s == "0.00" { p.ok } else { p.danger }),
                            );
                        });
                    });
                    if let Some(mdivs) = v["meses_divergentes"].as_array()
                        && !mdivs.is_empty()
                    {
                        for m in mdivs.iter().take(4) {
                            ui.label(
                                RichText::new(format!(
                                    "    {} · Base {} vs {} · Pago {} vs {} · Índice {} vs {} · Δ {}",
                                    m["competencia"].as_str().unwrap_or(""),
                                    m["base_a"].as_str().unwrap_or("—"),
                                    m["base_b"].as_str().unwrap_or("—"),
                                    m["pago_a"].as_str().unwrap_or("—"),
                                    m["pago_b"].as_str().unwrap_or("—"),
                                    m["indice_a"].as_str().unwrap_or("—"),
                                    m["indice_b"].as_str().unwrap_or("—"),
                                    format_brl(m["delta_total"].as_str().unwrap_or("0.00")),
                                ))
                                .size(11.0)
                                .color(p.fg_muted),
                            );
                        }
                    }
                    ui.add_space(4.0);
                    hairline(ui, p);
                }
            });
        }
    }
}

// =============================================================================
// 6. BENEFÍCIOS (Salário-família e seguro-desemprego)
// =============================================================================
fn view_beneficios(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "Salário-família e seguro-desemprego",
        Some("Consulta direta às faixas oficiais publicadas pelo TRT8."),
    );

    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.columns(4, |c| {
            c[0].vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                field_label(ui, p, "Benefício");
                let ben_lbl = match st.ben_tipo.as_str() {
                    "seguro_desemprego" => "Seguro-desemprego",
                    "seguro_domestico" => "Seguro-desemprego doméstico",
                    _ => "Salário-família",
                };
                egui::ComboBox::from_id_salt("ben_cb_clean")
                    .width(ui.available_width())
                    .selected_text(ben_lbl)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut st.ben_tipo,
                            "salario_familia".into(),
                            "Salário-família",
                        );
                        ui.selectable_value(
                            &mut st.ben_tipo,
                            "seguro_desemprego".into(),
                            "Seguro-desemprego",
                        );
                        ui.selectable_value(
                            &mut st.ben_tipo,
                            "seguro_domestico".into(),
                            "Seguro-desemprego doméstico",
                        );
                    });
            });
            input_field(
                &mut c[1],
                p,
                "Mês (AAAA-MM)",
                &mut st.ben_comp,
                "2026-01",
                true,
            );
            input_field(
                &mut c[2],
                p,
                "Remuneração / média (R$)",
                &mut st.ben_rem,
                "1800.00",
                true,
            );
            input_field(
                &mut c[3],
                p,
                "Cotas ou parcelas",
                &mut st.ben_qtd,
                "2",
                true,
            );
        });
        if st.ben_tipo == "salario_familia" {
            ui.add_space(6.0);
            ui.columns(2, |c| {
                input_field(
                    &mut c[0],
                    p,
                    "Admissão (opcional, p/ proporcional)",
                    &mut st.ben_adm,
                    "AAAA-MM-DD",
                    true,
                );
                input_field(
                    &mut c[1],
                    p,
                    "Demissão (opcional, p/ proporcional)",
                    &mut st.ben_dem,
                    "AAAA-MM-DD",
                    true,
                );
            });
        }
        ui.add_space(8.0);
        ui.checkbox(&mut st.ben_eleg, "Direito reconhecido na decisão");
        ui.add_space(8.0);
        if primary_button(ui, p, "Calcular benefício").clicked() {
            st.run_beneficio();
        }
        if let Some(err) = &st.err_beneficio {
            ui.add_space(8.0);
            notice_bar(ui, p, BadgeTone::Danger, "Erro:", err);
        }
        if let Some(ben) = &st.last_beneficio {
            ui.add_space(10.0);
            let tot = ben["total"].as_str().unwrap_or("0.00");
            let unit = ben["valor_unitario_sem_arredondamento_monetario"]
                .as_str()
                .unwrap_or("0.00");
            kv_row(
                ui,
                p,
                "Valor por cota ou parcela",
                &format_brl(unit),
                p.fg_secondary,
                false,
            );
            kv_row(ui, p, "Total apurado", &format_brl(tot), p.ok, true);
        }
    });
}

// =============================================================================
// 7. JURISPRUDÊNCIA (OJs SEEx/TRT4 e Súmulas/OJs do TST)
// =============================================================================
fn view_jurisprudencia(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "Jurisprudência TRT4 e TST",
        Some(
            "Verificação automática dos critérios atuais frente às OJs da SEEx do TRT4 e às Súmulas e OJs do TST.",
        ),
    );

    let mut recheck = false;
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Conferência do cálculo atual");
        if let Some(conf) = &st.last_conformidade
            && let Some(diag) = conf["diagnostico"].as_array()
        {
            for d in diag {
                let status = d["status"].as_str().unwrap_or("conforme");
                let tone = match status {
                    "nao_conforme" => BadgeTone::Danger,
                    "alerta" => BadgeTone::Warn,
                    _ => BadgeTone::Ok,
                };
                notice_bar(
                    ui,
                    p,
                    tone,
                    d["norma"].as_str().unwrap_or(""),
                    d["mensagem"].as_str().unwrap_or(""),
                );
                ui.add_space(4.0);
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            recheck |= ui
                .checkbox(&mut st.val_juros_selic, "Testar juros cumulados com SELIC")
                .changed();
            recheck |= ui
                .checkbox(
                    &mut st.val_rsr_pre_2023,
                    "Testar reflexo de DSR anterior a 2023",
                )
                .changed();
            recheck |= ui
                .checkbox(&mut st.val_astreintes, "Testar juros sobre astreintes")
                .changed();
        });
    });

    ui.add_space(12.0);
    section_frame(p).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        section_heading(ui, p, "Catálogo de verbetes");
        ui.horizontal_wrapped(|ui| {
            let prev_t = st.conf_tribunal.clone();
            let t_lbl = match st.conf_tribunal.as_str() {
                "tst" => "Somente TST",
                "trt4_seex" => "Somente TRT4 (SEEx)",
                _ => "Todos os tribunais",
            };
            egui::ComboBox::from_id_salt("conf_trib_clean")
                .selected_text(t_lbl)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut st.conf_tribunal,
                        "todos".into(),
                        "Todos os tribunais",
                    );
                    ui.selectable_value(&mut st.conf_tribunal, "tst".into(), "Somente TST");
                    ui.selectable_value(
                        &mut st.conf_tribunal,
                        "trt4_seex".into(),
                        "Somente TRT4 (SEEx)",
                    );
                });
            if st.conf_tribunal != prev_t {
                recheck = true;
            }

            let prev_s = st.conf_situacao.clone();
            let s_lbl = match st.conf_situacao.as_str() {
                "vigente" => "Vigentes",
                "cancelada" => "Canceladas",
                _ => "Todas as situações",
            };
            egui::ComboBox::from_id_salt("conf_sit_clean")
                .selected_text(s_lbl)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut st.conf_situacao,
                        "todos".into(),
                        "Todas as situações",
                    );
                    ui.selectable_value(&mut st.conf_situacao, "vigente".into(), "Vigentes");
                    ui.selectable_value(&mut st.conf_situacao, "cancelada".into(), "Canceladas");
                });
            if st.conf_situacao != prev_s {
                recheck = true;
            }

            if ui
                .add(
                    TextEdit::singleline(&mut st.conf_busca)
                        .hint_text("Filtrar por tema, número da OJ ou Súmula...")
                        .desired_width(260.0),
                )
                .changed()
            {
                recheck = true;
            }
        });

        ui.add_space(10.0);
        if let Some(conf) = &st.last_conformidade
            && let Some(arr) = conf["verbetes"].as_array()
        {
            for v in arr {
                let cod = v["codigo"].as_str().unwrap_or("");
                let trib = v["tribunal"].as_str().unwrap_or("");
                let sit = v["situacao"].as_str().unwrap_or("");
                let tema = v["tema"].as_str().unwrap_or("");
                let regra = v["resumo_regra"].as_str().unwrap_or("");
                let tone = match sit {
                    "vigente" => BadgeTone::Ok,
                    "cancelada" => BadgeTone::Danger,
                    _ => BadgeTone::Neutral,
                };
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(cod).strong().size(13.0).color(p.fg_primary));
                    badge(ui, p, trib, BadgeTone::Neutral);
                    badge(ui, p, sit, tone);
                    ui.label(RichText::new(tema).size(12.5).color(p.fg_secondary));
                });
                ui.add(egui::Label::new(RichText::new(regra).size(12.0).color(p.fg_muted)).wrap());
                ui.add_space(6.0);
                hairline(ui, p);
            }
        }
    });

    if recheck {
        st.run_conformidade();
    }
}

// =============================================================================
// 8. TABELAS OFICIAIS TRT8 E AUTOMAÇÃO EM LOTE / MCP
// =============================================================================
fn view_tabelas_lote(ui: &mut Ui, st: &mut AppState, p: Palette) {
    page_title(
        ui,
        p,
        "Tabelas oficiais e automação",
        Some(&format!("Pacote local: {}", st.fonte_tabelas)),
    );

    ui.horizontal_wrapped(|ui| {
        let tab_btn = |ui: &mut Ui, active: bool, lbl: &str| {
            if active {
                primary_button(ui, p, lbl)
            } else {
                secondary_button(ui, p, lbl)
            }
        };
        if tab_btn(
            ui,
            st.tabelas_tab == TabelasTab::Catalogo,
            &format!("Tabelas TRT8 ({})", st.catalog.len()),
        )
        .clicked()
        {
            st.tabelas_tab = TabelasTab::Catalogo;
        }
        if tab_btn(
            ui,
            st.tabelas_tab == TabelasTab::LoteMcp,
            "Lote JSON e MCP para LLMs",
        )
        .clicked()
        {
            st.tabelas_tab = TabelasTab::LoteMcp;
        }
    });
    ui.add_space(12.0);

    match st.tabelas_tab {
        TabelasTab::Catalogo => {
            ui.columns(2, |cols| {
                section_frame(p).show(&mut cols[0], |ui| {
                    ui.set_min_width(ui.available_width());
                    section_heading(ui, p, "Tabelas disponíveis");
                    let mut pick: Option<(String, bool)> = None;
                    ScrollArea::vertical()
                        .id_salt("tab_list_clean")
                        .max_height(430.0)
                        .show(ui, |ui| {
                            for item in &st.catalog {
                                let alias = item["alias"]
                                    .as_str()
                                    .or_else(|| item["tabela"].as_str())
                                    .unwrap_or("");
                                let regs = item["registros"].as_u64().unwrap_or(0);
                                let exige = item["exige_competencia"].as_bool().unwrap_or(false);
                                let sel = st.tab_nome == alias;
                                let w = ui.available_width().max(180.0);
                                let cnt_w = 78.0;
                                let name_w = (w - cnt_w - 10.0).max(80.0);
                                ui.horizontal(|ui| {
                                    col_box(ui, name_w, false, |ui| {
                                        if ui
                                            .selectable_label(sel, RichText::new(alias).size(12.5))
                                            .clicked()
                                        {
                                            pick = Some((alias.to_owned(), exige));
                                        }
                                    });
                                    col_box(ui, cnt_w, true, |ui| {
                                        ui.label(
                                            RichText::new(format!("{regs} reg."))
                                                .monospace()
                                                .size(11.5)
                                                .color(p.fg_muted),
                                        );
                                    });
                                });
                            }
                        });
                    if let Some((nome, exige)) = pick {
                        st.tab_nome = nome;
                        if !exige {
                            st.tab_comp.clear();
                        } else if st.tab_comp.is_empty() {
                            st.tab_comp = "2026-01".into();
                        }
                        st.run_tabela();
                    }
                });

                section_frame(p).show(&mut cols[1], |ui| {
                    ui.set_min_width(ui.available_width());
                    section_heading(ui, p, "Consulta");
                    ui.columns(2, |c| {
                        input_field(&mut c[0], p, "Tabela", &mut st.tab_nome, "inss", true);
                        input_field(
                            &mut c[1],
                            p,
                            "Mês (vazio = tudo)",
                            &mut st.tab_comp,
                            "2026-01",
                            true,
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, p, "Consultar").clicked() {
                            st.run_tabela();
                        }
                        if secondary_button(ui, p, "Copiar JSON").clicked() {
                            ui.ctx().copy_text(st.tab_result_text.clone());
                            st.notify("Conteúdo copiado.", false);
                        }
                    });
                    ui.add_space(8.0);
                    ScrollArea::vertical()
                        .id_salt("tab_out_clean")
                        .max_height(350.0)
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut st.tab_result_text.as_str())
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                });
            });
        }
        TabelasTab::LoteMcp => {
            section_frame(p).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if primary_button(ui, p, "Executar lote").clicked() {
                        st.run_lote();
                    }
                    if secondary_button(ui, p, "Copiar comando CLI").clicked() {
                        ui.ctx()
                            .copy_text("calculo-rs lote exemplos/lote.json".into());
                        st.notify("Comando copiado.", false);
                    }
                    if secondary_button(ui, p, "Copiar configuração MCP").clicked() {
                        let mcp_cfg = serde_json::json!({
                            "mcpServers": {
                                "calculo-rs": {
                                    "command": "calculo-rs",
                                    "args": ["mcp"]
                                }
                            }
                        });
                        ui.ctx()
                            .copy_text(serde_json::to_string_pretty(&mcp_cfg).unwrap_or_default());
                        st.notify("Configuração MCP copiada.", false);
                    }
                });
                if !st.lote_steps.is_empty() {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, (id, op)) in st.lote_steps.iter().enumerate() {
                            badge(ui, p, &format!("{}. {id} ({op})", i + 1), BadgeTone::Ok);
                        }
                    });
                }
                if let Some(err) = &st.err_lote {
                    ui.add_space(6.0);
                    notice_bar(ui, p, BadgeTone::Danger, "Erro no lote:", err);
                }
                ui.add_space(8.0);
                ui.columns(2, |cols| {
                    cols[0].vertical(|ui| {
                        field_label(ui, p, "Entrada JSON");
                        ScrollArea::vertical()
                            .id_salt("lote_in_clean")
                            .max_height(360.0)
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::multiline(&mut st.lote_json)
                                        .font(egui::TextStyle::Monospace)
                                        .desired_rows(20)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                    });
                    cols[1].vertical(|ui| {
                        field_label(ui, p, "Resultado");
                        ScrollArea::vertical()
                            .id_salt("lote_out_clean")
                            .max_height(360.0)
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::multiline(&mut st.lote_output.as_str())
                                        .font(egui::TextStyle::Monospace)
                                        .desired_rows(20)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                    });
                });
            });
        }
    }
}
