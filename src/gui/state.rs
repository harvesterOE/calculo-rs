//! Estado reativo do aplicativo nativo `calculo-rs`.
//!
//! Mantém contrato, verbas, correção monetária, encargos (INSS/IRPF), fechamento,
//! conformidade SEEx/TRT4 + TST e exportação `.pjc` sempre sincronizados em cadeia.
use crate::{
    api::Contexto,
    atualizacao::{EventoPagamento, OrdemImputacao, RegimeAtualizacao, TipoEventoPagamento},
    auditoria::{self, ConsultaPjc},
    autoupdate::{self, InfoAtualizacao, ProgressoDownload, ResultadoDownload},
    comparar,
    encargos::{
        self, CompetenciaInssPatronal, ConfigInssPatronal, PeriodoAliquotaEmpregador,
        PeriodoSimples, TipoAliquotaEmpregador,
    },
    falencia::{self, RequisicaoFalencia, TipoInsolvencia},
    fechamento::{DevedorItem, ItemHonorarioFechamento, ItemMultaFechamento, TipoHonorarioItem},
    gui::{
        history::{self, RegistroHistorico},
        theme::{ThemeMode, format_brl},
    },
    importar::{
        self, AtualizacaoImportada, CalculoImportado, ContratoImportado, EncargosImportados,
        FechamentoImportado, FgtsImportado, HistoricoSalarialImportado, ProcessoImportado,
        TransicaoIndiceImportada, VerbaImportada, normalizar_competencia_br, normalizar_data_br,
        normalizar_decimal_br,
    },
    indices::{FaseJuros, TipoJuros},
    jornada::{
        AnaliseLimiteSemanal, EscalaJornada, ExcecaoLimiteSemanal, LimiteSemanalOpcao, MarcacaoDia,
        RegraIntrajornada, analisar_limite_semanal_datas, competencia_por_fechamento,
        formatar_minutos_hhmm, normalizar_hhmm, parse_cartao_csv, parse_duracao_minutos,
    },
    motor::{calcular_devido, centavos, contexto, reais},
    pdf_export::{self, LinhaFgtsPdf, LinhaOcorrenciaPdf, LinhaVerbaResumoPdf, RelatorioPdf},
    periodos,
    pjc_export::{
        self, AvisoPreExportacao, CAPITAIS_PJECALC, ExcecaoCargaHorariaPjc, FeriasPjc,
        PeriodoDatasPjc,
    },
    tabelas::Pacote,
};
use bigdecimal::{BigDecimal as D, Zero};
use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Debug, Default)]
pub enum UpdateStatus {
    #[default]
    Ocioso,
    Verificando,
    Atualizado(InfoAtualizacao),
    Disponivel(InfoAtualizacao),
    Baixando {
        info: InfoAtualizacao,
        progresso: ProgressoDownload,
    },
    Instalando {
        versao: String,
    },
    Erro(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Inicio,
    Resumo,
    Contrato,
    Verbas,
    CorrecaoJuros,
    CorrecaoEncargos,
    Atualizacao,
    AuditarPjc,
    Beneficios,
    Jurisprudencia,
    TabelasLote,
}

impl View {
    pub fn from_arg(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "inicio" | "home" => Some(Self::Inicio),
            "resumo" => Some(Self::Resumo),
            "contrato" => Some(Self::Contrato),
            "verbas" => Some(Self::Verbas),
            "juros" | "correcao" | "indices" => Some(Self::CorrecaoJuros),
            "encargos" | "fechamento" => Some(Self::CorrecaoEncargos),
            "atualizacao" | "atualizar" | "alvaras" | "externo" => Some(Self::Atualizacao),
            "pjc" | "auditar" | "comparar" => Some(Self::AuditarPjc),
            "beneficios" => Some(Self::Beneficios),
            "jurisprudencia" | "conformidade" => Some(Self::Jurisprudencia),
            "tabelas" | "lote" => Some(Self::TabelasLote),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PjcModo {
    Auditar,
    Comparar,
}

#[derive(Clone)]
pub struct CenarioSalvo {
    pub nome: String,
    pub atualizado_em: String,
    pub liquido_reclamante: String,
    pub total_reclamado: String,
    pub qtd_verbas: usize,
    pub projeto: CalculoImportado,
}

#[derive(Clone, Debug)]
pub struct AtualizacaoDraft {
    pub modo_externo: bool,
    pub data_base: String,
    pub data_atualizacao: String,
    pub regime: RegimeAtualizacao,
    pub taxa_juros_mensal: String,
    pub ignorar_negativos: bool,
    pub ordem_imputacao: OrdemImputacao,
    pub excedente_abate_outros: bool,
    pub principal: String,
    pub juros: String,
    pub fgts: String,
    pub inss_reclamante: String,
    pub inss_patronal: String,
    pub irpf: String,
    pub honorarios: String,
    pub custas: String,
    pub eventos: Vec<EventoPagamento>,
    pub ev_data: String,
    pub ev_tipo: TipoEventoPagamento,
    pub ev_desc: String,
    pub ev_valor: String,
}

impl Default for AtualizacaoDraft {
    fn default() -> Self {
        Self {
            modo_externo: false,
            data_base: "2026-01-31".into(),
            data_atualizacao: "2026-12-11".into(),
            regime: RegimeAtualizacao::IpcaTaxaLegal,
            taxa_juros_mensal: "0.00".into(),
            ignorar_negativos: false,
            ordem_imputacao: OrdemImputacao::Proporcional,
            excedente_abate_outros: false,
            principal: "0.00".into(),
            juros: "0.00".into(),
            fgts: "0.00".into(),
            inss_reclamante: "0.00".into(),
            inss_patronal: "0.00".into(),
            irpf: "0.00".into(),
            honorarios: "0.00".into(),
            custas: "0.00".into(),
            eventos: Vec::new(),
            ev_data: "2026-06-30".into(),
            ev_tipo: TipoEventoPagamento::Alvara,
            ev_desc: "Alvará judicial".into(),
            ev_valor: "3000.00".into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VerbaModo {
    Guiado,
    CartaoPonto,
    Planilha,
    HorasExtras,
}

fn dia_semana_curto(w: Weekday) -> &'static str {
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JornadaModo {
    PlanilhaManual,
    Arbitrada,
    ImportarCsv,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SituacaoDia {
    Normal,
    Folga,
    Falta,
    Feriado,
}

impl SituacaoDia {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Folga => "Folga / DSR",
            Self::Falta => "Falta",
            Self::Feriado => "Feriado",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DiaCartaoRow {
    pub data: String,
    pub situacao: SituacaoDia,
    pub feriado_nome: String,
    pub e1: String,
    pub s1: String,
    pub e2: String,
    pub s2: String,
    pub e3: String,
    pub s3: String,
}

impl DiaCartaoRow {
    pub fn batidas_preenchidas(&self) -> Vec<String> {
        let mut out = Vec::new();
        for s in [&self.e1, &self.s1, &self.e2, &self.s2, &self.e3, &self.s3] {
            let t = s.trim();
            if !t.is_empty() {
                out.push(normalizar_hhmm(t).unwrap_or_else(|| t.to_owned()));
            }
        }
        out
    }

    pub fn erro_linha(&self) -> Option<&'static str> {
        if matches!(self.situacao, SituacaoDia::Folga | SituacaoDia::Falta) {
            return None;
        }
        let campos = [&self.e1, &self.s1, &self.e2, &self.s2, &self.e3, &self.s3];
        let mut preenchidas = 0usize;
        for c in campos {
            let t = c.trim();
            if t.is_empty() {
                continue;
            }
            if normalizar_hhmm(t).is_none() {
                return Some("Hora inválida");
            }
            preenchidas += 1;
        }
        if !preenchidas.is_multiple_of(2) {
            return Some("Batida ímpar");
        }
        None
    }

    pub fn limpar_batidas(&mut self) {
        self.e1.clear();
        self.s1.clear();
        self.e2.clear();
        self.s2.clear();
        self.e3.clear();
        self.s3.clear();
    }
}

#[derive(Clone, Debug, Default)]
pub struct DiaApuradoPreview {
    pub trabalhado: String,
    pub he_50: String,
    pub he_100: String,
    pub intra_sal: String,
    pub intra_ind: String,
    pub inter: String,
    pub noturna: String,
}

#[derive(Clone, Debug)]
pub struct JornadaDraft {
    pub inicio: String,
    pub fim: String,
    pub modo: JornadaModo,
    pub escala: EscalaJornada,
    pub dias_custom: [bool; 7],
    pub e1: String,
    pub s1: String,
    pub e2: String,
    pub s2: String,
    pub e3: String,
    pub s3: String,
    pub sab_diferente: bool,
    pub sab_e1: String,
    pub sab_s1: String,
    pub mostrar_terceiro_turno: bool,
    pub mostrar_regras_avancadas: bool,
    pub filtro_so_alertas: bool,
    pub grade_dias: Vec<DiaCartaoRow>,
    pub mes_ativo: String,
    pub preview_dias: BTreeMap<String, DiaApuradoPreview>,
    pub csv_texto: String,
    pub limite_diario_min: String,
    pub limite_semanal_opcao: LimiteSemanalOpcao,
    pub limite_semanal_min: String,
    pub limite_semanal_confirmado: bool,
    pub limite_semanal_chave_confirmada: Option<(String, String)>,
    pub limites_semanais_por_periodo: Vec<ExcecaoLimiteSemanal>,
    pub mostrar_limites_por_periodo: bool,
    pub novo_lim_sem_ini: String,
    pub novo_lim_sem_fim: String,
    pub novo_lim_sem_horas: String,
    pub dia_fechamento_mes: u8,
    pub dia_fechamento_txt: String,
    pub tol_batida_min: String,
    pub tol_diaria_min: String,
    pub aplicar_sumula_85: bool,
    pub apurar_noturna: bool,
    pub prorrogar_noturna: bool,
    pub regra_intra: RegraIntrajornada,
    pub apurar_inter: bool,
    pub trabalha_feriados: bool,
    pub carregar_feriados_uf: bool,
    pub divisor_verbas: String,
    pub gerar_reflexos: bool,
}

impl Default for JornadaDraft {
    fn default() -> Self {
        Self {
            inicio: "2026-01-01".into(),
            fim: "2026-01-31".into(),
            modo: JornadaModo::PlanilhaManual,
            escala: EscalaJornada::SegundaASexta,
            dias_custom: [true, true, true, true, true, false, false],
            e1: "08:00".into(),
            s1: "12:00".into(),
            e2: "12:30".into(),
            s2: "18:30".into(),
            e3: String::new(),
            s3: String::new(),
            sab_diferente: false,
            sab_e1: "08:00".into(),
            sab_s1: "12:00".into(),
            mostrar_terceiro_turno: false,
            mostrar_regras_avancadas: false,
            filtro_so_alertas: false,
            grade_dias: Vec::new(),
            mes_ativo: "2026-01".into(),
            preview_dias: BTreeMap::new(),
            csv_texto: String::new(),
            limite_diario_min: "08:00".into(),
            limite_semanal_opcao: LimiteSemanalOpcao::Horas44Anterior,
            limite_semanal_min: "44:00".into(),
            limite_semanal_confirmado: false,
            limite_semanal_chave_confirmada: None,
            limites_semanais_por_periodo: Vec::new(),
            mostrar_limites_por_periodo: false,
            novo_lim_sem_ini: "2026-12-16".into(),
            novo_lim_sem_fim: "2027-12-15".into(),
            novo_lim_sem_horas: "42:00".into(),
            dia_fechamento_mes: 31,
            dia_fechamento_txt: "31".into(),
            tol_batida_min: "5".into(),
            tol_diaria_min: "10".into(),
            aplicar_sumula_85: false,
            apurar_noturna: true,
            prorrogar_noturna: true,
            regra_intra: RegraIntrajornada::AutomaticaReforma,
            apurar_inter: true,
            trabalha_feriados: false,
            carregar_feriados_uf: true,
            divisor_verbas: "220".into(),
            gerar_reflexos: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BuilderKind {
    Expresso,
    SaldoSalario,
    AvisoPrevio,
    FeriasComTerco,
    DecimoTerceiro,
    Multa477,
    FgtsContrato,
    Personalizada,
    ColarExcel,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FeriasStatus {
    Indenizar,
    Gozada,
    EmDobro,
    Prescrita,
}

impl FeriasStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Indenizar => "Indenizar (1×)",
            Self::Gozada => "Já gozada",
            Self::EmDobro => "Em dobro (art. 137)",
            Self::Prescrita => "Prescrita",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExpressoRecorrente {
    Nenhuma,
    HorasExtras50,
    HorasExtras100,
    Insalubridade20Sm,
    Periculosidade30,
    DiferencaSalarial,
}

impl ExpressoRecorrente {
    pub fn label(self) -> &'static str {
        match self {
            Self::Nenhuma => "Nenhuma verba mensal recorrente",
            Self::HorasExtras50 => "Horas extras 50% (mensal)",
            Self::HorasExtras100 => "Horas extras 100% (mensal)",
            Self::Insalubridade20Sm => "Adicional de insalubridade (20% sobre mínimo)",
            Self::Periculosidade30 => "Adicional de periculosidade (30% sobre salário)",
            Self::DiferencaSalarial => "Diferenças salariais (mensal)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExpressoDraft {
    pub inicio: String,
    pub fim: String,
    pub salario: String,
    pub inc_saldo: bool,
    pub inc_aviso: bool,
    pub inc_ferias: bool,
    pub inc_decimo: bool,
    pub inc_multa477: bool,
    pub inc_fgts_contrato: bool,
    pub recorrente: ExpressoRecorrente,
    pub rec_qtd_ou_valor: String,
    pub rec_divisor: String,
    pub ref_dsr: bool,
    pub ref_decimo: bool,
    pub ref_ferias: bool,
    pub ref_aviso: bool,
    pub ref_fgts: bool,
    pub respeitar_prescricao: bool,
}

impl Default for ExpressoDraft {
    fn default() -> Self {
        Self {
            inicio: "2025-01".into(),
            fim: "2026-01".into(),
            salario: "3000.00".into(),
            inc_saldo: true,
            inc_aviso: true,
            inc_ferias: true,
            inc_decimo: true,
            inc_multa477: false,
            inc_fgts_contrato: false,
            recorrente: ExpressoRecorrente::Nenhuma,
            rec_qtd_ou_valor: "15".into(),
            rec_divisor: "220".into(),
            ref_dsr: true,
            ref_decimo: true,
            ref_ferias: true,
            ref_aviso: true,
            ref_fgts: true,
            respeitar_prescricao: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BatchCampo {
    Base,
    Divisor,
    Multiplicador,
    Quantidade,
    Pago,
    AbatimentoGlobalOj415,
    Indice,
    Juros,
    Excluir,
}

impl BatchCampo {
    pub fn label(self) -> &'static str {
        match self {
            Self::Base => "Alterar Base (R$)",
            Self::Divisor => "Alterar Divisor",
            Self::Multiplicador => "Alterar Multiplicador",
            Self::Quantidade => "Alterar Quantidade",
            Self::Pago => "Informar Valor Pago por mês (R$)",
            Self::AbatimentoGlobalOj415 => "Abatimento global OJ 415 (total pago R$)",
            Self::Indice => "Alterar Índice de correção",
            Self::Juros => "Alterar Juros (%)",
            Self::Excluir => "Excluir ocorrências do intervalo",
        }
    }
}

#[derive(Clone, Debug)]
pub struct BatchEditDraft {
    pub verba_alvo: String, // "" = todas
    pub de: String,
    pub ate: String,
    pub campo: BatchCampo,
    pub valor: String,
}

impl Default for BatchEditDraft {
    fn default() -> Self {
        Self {
            verba_alvo: String::new(),
            de: String::new(),
            ate: String::new(),
            campo: BatchCampo::Base,
            valor: String::new(),
        }
    }
}

#[derive(Clone)]
pub struct UndoSnapshot {
    pub label: String,
    pub projeto: CalculoImportado,
    pub prescricao_quinquenal: bool,
    pub ferias_status: BTreeMap<String, FeriasStatus>,
    pub idx_lei_14905: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabelasTab {
    Catalogo,
    LoteMcp,
}

#[derive(Clone, Debug)]
pub struct CalcRow {
    pub competencia: String,
    pub verba: String,
    pub titulo: String,
    pub tipo: String, // "calculada" | "reflexo" | "informada"
    pub base: String,
    pub divisor: String,
    pub multiplicador: String,
    pub quantidade: String,
    pub pago: String,
    pub indice: String,
    pub juros_percentual: String,
    pub zerar_negativo: bool,
    pub inc_inss: bool,
    pub inc_irpf: bool,
    pub inc_fgts: bool,
    pub caracteristica: String, // "COMUM" | "AVISO_PREVIO" | "FERIAS" | "DECIMO_TERCEIRO_SALARIO"
}

#[derive(Clone, Debug)]
pub struct FgtsRow {
    pub competencia: String,
    pub aliquota: String,
    pub bases: String,
    pub base_historico: String,
    pub depositado: String,
    pub indice: String,
}

#[derive(Clone, Debug)]
pub struct HeMonthRow {
    pub competencia: String,
    pub horas: String,
    pub salario: String,
    pub pago: String,
    pub repouso_pago: String,
    pub indice: String,
    pub juros_percentual: String,
}

#[derive(Clone)]
pub struct ToastMsg {
    pub texto: String,
    pub erro: bool,
    pub criado_em: Instant,
}

/// Rascunho do assistente guiado para inclusão rápida de verbas em português claro.
pub struct VerbaDraft {
    pub ativo: Option<BuilderKind>,
    pub competencia: String,
    pub mes_fim: String,
    pub salario: String,
    pub quantidade: String,
    pub divisor: String,
    pub multiplicador: String,
    pub pago: String,
    pub incluir_terco: bool,
    pub incluir_fgts: bool,
    pub aliquota_fgts: String,
    pub titulo: String,
    pub tipo: String,
    pub inc_inss: bool,
    pub inc_irpf: bool,
    pub inc_fgts: bool,
    pub trt8_filter: String,
    pub trt8_model_id: String,
    pub trt8_hint: String,
    pub csv_buf: String,
}

impl Default for VerbaDraft {
    fn default() -> Self {
        Self {
            ativo: None,
            competencia: "2026-01".into(),
            mes_fim: "2026-06".into(),
            salario: "3000.00".into(),
            quantidade: "30".into(),
            divisor: "30".into(),
            multiplicador: "1".into(),
            pago: "0".into(),
            incluir_terco: true,
            incluir_fgts: true,
            aliquota_fgts: "8".into(),
            titulo: String::new(),
            tipo: "calculada".into(),
            inc_inss: true,
            inc_irpf: true,
            inc_fgts: true,
            trt8_filter: String::new(),
            trt8_model_id: String::new(),
            trt8_hint: String::new(),
            csv_buf: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ResumoVerbaGroup {
    pub verba_id: String,
    pub titulo: String,
    pub ocorrencia_indices: Vec<usize>,
    pub corrigido: String,
    pub juros: String,
    pub total: String,
    pub inc_inss: bool,
    pub inc_irpf: bool,
    pub inc_fgts: bool,
}

#[derive(Clone, Debug)]
pub struct ResumoTabelaData {
    pub verbas: Vec<ResumoVerbaGroup>,
    pub principal_corrigido: String,
    pub principal_juros: String,
    pub principal_total: String,
    pub fgts_depositos: String,
    pub fgts_multa: String,
    pub fgts_multa_pct: String,
    pub fgts_multa_467: String,
    pub fgts_total: String,
    pub fgts_compoe_principal: bool,
    pub outras_parcelas: String,
    pub multas_reclamante_bruto: String,
    pub multas_reclamante_bruto_corrigido: String,
    pub multas_reclamante_bruto_juros: String,
    pub multas_reclamado_fora_bruto: String,
    pub multas_reclamante_desconto: String,
    pub previdencia_privada: String,
    pub pensao_alimenticia: String,
    pub honorarios_reclamante: String,
    pub honorarios_sucumbenciais_reclamado: String,
    pub honorarios_periciais_reclamado: String,
    pub bruto_corrigido: String,
    pub bruto_juros: String,
    pub bruto_total: String,
    pub pct_remuneratorio: String,
    pub pct_tributavel: String,
    pub inss_reclamante: String,
    pub inss_patronal: String,
    pub inss_total: String,
    pub irpf_reclamante: String,
    pub descontos_reclamante: String,
    pub liquido_reclamante: String,
    pub honorarios_pct: String,
    pub honorarios_reclamado: String,
    pub custas_reclamado: String,
    pub subtotal_sem_custas: String,
    pub total_reclamado: String,
}

pub struct AppState {
    pub ctx: Contexto,
    pub theme: ThemeMode,
    pub view: View,
    pub show_cmd_palette: bool,
    pub cmd_query: String,
    pub verba_modo: VerbaModo,
    pub tabelas_tab: TabelasTab,
    pub fonte_tabelas: String,
    pub toast: Option<ToastMsg>,
    pub expanded_verbas: BTreeSet<String>,
    pub verba_filter: String,
    pub undo_stack: Vec<UndoSnapshot>,
    pub redo_stack: Vec<UndoSnapshot>,

    // Atualização automática do aplicativo (GitHub Releases)
    pub update_status: UpdateStatus,
    pub show_update_modal: bool,
    pub update_check_rx: Option<mpsc::Receiver<Result<InfoAtualizacao, String>>>,
    pub update_download_rx: Option<mpsc::Receiver<Result<ResultadoDownload, String>>>,
    pub update_check_silencioso: bool,
    pub update_deve_fechar_app: bool,

    // Tela Inicial, Histórico Persistente e Cenários (Duplicar cálculo)
    pub historico: Vec<RegistroHistorico>,
    pub persistir_historico: bool,
    pub hist_busca: String,
    pub hist_so_fixados: bool,
    pub arquivo_atual_path: Option<String>,
    pub cenarios: Vec<CenarioSalvo>,
    pub cenario_novo_nome: String,
    pub show_cenarios: bool,

    // 4. Atualização de Execução, Alvarás / Depósitos Recursais e Cálculo Externo
    pub atualiz: AtualizacaoDraft,
    pub last_atualizacao: Option<Value>,
    pub err_atualizacao: Option<String>,

    // 5b. Comparador A × B (.pjc / cálculo atual)
    pub pjc_modo: PjcModo,
    pub comp_usar_atual_como_a: bool,
    pub comp_rotulo_a: String,
    pub comp_rotulo_b: String,
    pub comp_calc_a: Option<CalculoImportado>,
    pub comp_calc_b: Option<CalculoImportado>,
    pub last_comparacao: Option<Value>,
    pub err_comparacao: Option<String>,

    // 1. Contrato e processo
    pub admissao: String,
    pub demissao: String,
    pub ajuizamento: String,
    pub data_liquidacao: String,
    pub uf: String,
    pub numero_cnj: String,
    pub reclamante: String,
    pub reclamado: String,
    pub carga_horaria: String,
    pub salario_mensal: String,
    pub aviso_informado: String,
    pub feriados_csv: String,
    pub faltas_csv: String,
    pub sabado_util: bool,
    pub projetar_aviso: bool,
    pub regime_parcial: bool,
    pub prescricao_quinquenal: bool,
    pub incluir_pontos_facultativos: bool,
    pub feriados_oficiais_nomes: Vec<(String, String)>,
    pub ferias_status: BTreeMap<String, FeriasStatus>,
    pub historico_salarial: Vec<HistoricoSalarialImportado>,
    pub hist_inicio: String,
    pub hist_fim: String,
    pub hist_desc: String,
    pub hist_valor: String,
    pub hist_inss: bool,
    pub hist_fgts: bool,
    pub hist_csv: String,
    pub show_hist_csv: bool,
    pub zerar_negativo_padrao: bool,
    pub last_periodos: Option<Value>,
    pub err_periodos: Option<String>,

    // 2. Verbas e FGTS
    pub calc_rows: Vec<CalcRow>,
    pub fgts_rows: Vec<FgtsRow>,
    pub editing_row: Option<usize>,
    pub draft: VerbaDraft,
    pub expresso: ExpressoDraft,
    pub batch: BatchEditDraft,
    pub show_batch_bar: bool,
    pub trt8_models: Vec<(String, String)>,
    pub last_calc: Option<Value>,
    pub err_calc: Option<String>,

    // Simulador de horas extras
    pub he_inicio: String,
    pub he_fim: String,
    pub he_salario: String,
    pub he_divisor: String,
    pub he_adicional: String,
    pub he_fgts: String,
    pub he_oj394: String,
    pub he_feriados: String,
    pub he_sabado: bool,
    pub he_dsr: bool,
    pub he_global_oj415: bool,
    pub he_zerar: bool,
    pub he_meses: Vec<HeMonthRow>,
    pub last_he: Option<Value>,
    pub err_he: Option<String>,

    // Cartão de ponto / jornada
    pub jornada: JornadaDraft,
    pub last_jornada: Option<Value>,
    pub err_jornada: Option<String>,

    // 3. Correção monetária e juros (múltiplas fases independentes)
    pub idx_indice: String,
    pub idx_combinar: String,
    pub idx_marco: String,
    pub idx_inicio: String,
    pub idx_fim: String,
    pub idx_regra: String,
    pub idx_sem_neg: bool,
    pub idx_lei_14905: bool,
    pub idx_transicoes: Vec<TransicaoIndiceImportada>,
    pub juros_fases: Vec<FaseJuros>,
    pub juros_preset_ativo: String,
    pub fatores_cache: BTreeMap<String, String>,
    pub juros_tl_cache: BTreeMap<String, String>,
    pub last_indices: Option<Value>,
    pub err_indices: Option<String>,

    pub enc_auto: bool,
    pub enc_comp: String,
    pub enc_rra: String,
    pub enc_inss: String,
    pub enc_irpf: String,
    pub enc_juros: String,
    pub enc_deps: String,
    pub enc_outras: String,
    pub enc_deduz_inss: bool,
    pub enc_inc_juros: bool,
    pub enc_trib_excl_13: bool,
    pub enc_apos_65: bool,
    pub inss_pat_pct: String,
    pub inss_tipo_emp: TipoAliquotaEmpregador,
    pub inss_emp_pct: String,
    pub inss_rat_pct: String,
    pub inss_terc_pct: String,
    pub inss_periodos_simples: Vec<PeriodoSimples>,
    pub inss_aliquotas_periodos: Vec<PeriodoAliquotaEmpregador>,
    pub inss_apurar_salarios_pagos: bool,
    pub inss_aplicar_lei_11941: bool,
    pub inss_aplicar_multa_lei_11941: bool,
    pub last_inss_patronal: Option<Value>,
    pub simples_ini: String,
    pub simples_fim: String,
    pub simples_anexo_iv: bool,
    pub pat_per_ini: String,
    pub pat_per_fim: String,
    pub pat_per_emp: String,
    pub pat_per_rat: String,
    pub pat_per_terc: String,
    pub pat_per_desc: String,
    pub excecoes_carga_horaria: Vec<ExcecaoCargaHorariaPjc>,
    pub excecoes_sabado: Vec<PeriodoDatasPjc>,
    pub excecoes_juros: Vec<PeriodoDatasPjc>,
    pub ferias_periodos_pjc: Vec<FeriasPjc>,
    pub falencia_ativo: bool,
    pub falencia_tipo: TipoInsolvencia,
    pub falencia_data: String,
    pub falencia_excluir_pos: bool,
    pub last_falencia: Option<Value>,
    pub err_falencia: Option<String>,
    pub last_encargos: Option<Value>,
    pub err_encargos: Option<String>,

    pub fec_comp: String,
    pub fec_princ: String,
    pub fec_fgts: String,
    pub fec_base_multa: String,
    pub fec_aliq_multa: String,
    pub fec_outras: String,
    pub fec_prev_priv: String,
    pub fec_pensao: String,
    pub multas_indenizacoes: Vec<ItemMultaFechamento>,
    pub honorarios_extras: Vec<ItemHonorarioFechamento>,
    pub multa_desc: String,
    pub multa_val: String,
    pub multa_juros: String,
    pub multa_devedor: DevedorItem,
    pub hon_extra_desc: String,
    pub hon_extra_val: String,
    pub hon_extra_tipo: TipoHonorarioItem,
    pub hon_extra_devedor: DevedorItem,
    pub fec_inss_rec: String,
    pub fec_inss_pat: String,
    pub fec_irpf: String,
    pub fec_hon_pct: String,
    pub fec_hon_base: String,
    pub fec_custas_pagas: String,
    pub fec_467: bool,
    pub fec_fgts_comp: bool,
    pub fec_custas: bool,
    pub fec_teto: bool,
    pub last_fechamento: Option<Value>,
    pub err_fechamento: Option<String>,

    // 4. Benefícios
    pub ben_tipo: String,
    pub ben_comp: String,
    pub ben_rem: String,
    pub ben_qtd: String,
    pub ben_adm: String,
    pub ben_dem: String,
    pub ben_eleg: bool,
    pub last_beneficio: Option<Value>,
    pub err_beneficio: Option<String>,

    // 5. Documento .PJC
    pub pjc_sem_juros_selic: bool,
    pub pjc_export_status: String,
    pub pjc_pre_avisos: Vec<AvisoPreExportacao>,
    pub show_pjc_checklist: bool,
    pub pjc_bytes: Option<Vec<u8>>,
    pub pjc_name: String,
    pub pjc_inspect: Option<Value>,
    pub pjc_audit: Option<Value>,
    pub pjc_verba_detalhe: Option<Value>,
    pub err_pjc: Option<String>,

    // 6. Jurisprudência
    pub conf_tribunal: String,
    pub conf_situacao: String,
    pub conf_busca: String,
    pub val_juros_selic: bool,
    pub val_rsr_pre_2023: bool,
    pub val_astreintes: bool,
    pub last_conformidade: Option<Value>,

    // 7. Tabelas TRT8 e automação em lote
    pub catalog: Vec<Value>,
    pub tab_nome: String,
    pub tab_comp: String,
    pub tab_result_text: String,
    pub lote_json: String,
    pub lote_output: String,
    pub lote_steps: Vec<(String, String)>,
    pub err_lote: Option<String>,
    pub initial_scroll_y: Option<f32>,
}

impl AppState {
    pub fn iniciar_verificacao_atualizacao(&mut self, silencioso: bool) {
        if matches!(
            self.update_status,
            UpdateStatus::Verificando
                | UpdateStatus::Baixando { .. }
                | UpdateStatus::Instalando { .. }
        ) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.update_check_rx = Some(rx);
        self.update_check_silencioso = silencioso;
        self.update_status = UpdateStatus::Verificando;
        thread::spawn(move || {
            let _ = tx.send(autoupdate::verificar_atualizacao());
        });
    }

    pub fn iniciar_download_atualizacao(&mut self) {
        let info = match &self.update_status {
            UpdateStatus::Disponivel(i) => i.clone(),
            _ => return,
        };
        let progresso = ProgressoDownload::novo("Conectando ao GitHub Releases...");
        let prog_bg = progresso.clone();
        let info_bg = info.clone();
        let (tx, rx) = mpsc::channel();
        self.update_download_rx = Some(rx);
        self.update_status = UpdateStatus::Baixando { info, progresso };
        thread::spawn(move || {
            let _ = tx.send(autoupdate::baixar_e_verificar_instalador(
                &info_bg,
                Some(&prog_bg),
            ));
        });
    }

    pub fn poll_atualizacao(&mut self, ctx: &eframe::egui::Context) {
        if let Some(rx) = &self.update_check_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.update_check_rx = None;
                    let silencioso = self.update_check_silencioso;
                    match res {
                        Ok(info) => {
                            if info.disponivel {
                                let v = info.versao_remota.clone();
                                self.update_status = UpdateStatus::Disponivel(info);
                                if !silencioso {
                                    self.show_update_modal = true;
                                } else {
                                    self.notify(
                                        format!("Nova versão v{v} disponível para atualização."),
                                        false,
                                    );
                                }
                            } else {
                                let v = info.versao_atual.clone();
                                self.update_status = UpdateStatus::Atualizado(info);
                                if !silencioso {
                                    self.notify(
                                        format!("Você já está na versão mais recente (v{v})."),
                                        false,
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            if silencioso {
                                self.update_status = UpdateStatus::Ocioso;
                            } else {
                                self.update_status = UpdateStatus::Erro(e.clone());
                                self.notify(
                                    format!("Não foi possível verificar atualizações: {e}"),
                                    true,
                                );
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_check_rx = None;
                    self.update_status = UpdateStatus::Ocioso;
                }
            }
        }

        if let Some(rx) = &self.update_download_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.update_download_rx = None;
                    let versao_nova = match &self.update_status {
                        UpdateStatus::Baixando { info, .. } => info.versao_remota.clone(),
                        _ => String::new(),
                    };
                    match res {
                        Ok(dl) => {
                            let pasta = autoupdate::pasta_instalacao_padrao();
                            match autoupdate::iniciar_instalacao_atualizacao(
                                &dl.caminho_instalador,
                                &pasta,
                                true,
                            ) {
                                Ok(()) => {
                                    self.update_status = UpdateStatus::Instalando {
                                        versao: versao_nova,
                                    };
                                    self.update_deve_fechar_app = true;
                                }
                                Err(e) => {
                                    self.update_status = UpdateStatus::Erro(e.clone());
                                    self.notify(e, true);
                                }
                            }
                        }
                        Err(e) => {
                            self.update_status = UpdateStatus::Erro(e.clone());
                            self.notify(format!("Erro na atualização: {e}"), true);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_download_rx = None;
                    self.update_status = UpdateStatus::Erro("Download interrompido.".into());
                }
            }
        }
    }
}

impl AppState {
    pub fn new(
        ctx: Contexto,
        pjc_inicial: Option<&Path>,
        view_inicial: Option<View>,
        theme_inicial: Option<ThemeMode>,
    ) -> Self {
        let ajuda = ctx.executar("ajuda", json!({})).unwrap_or_default();
        let fonte = ajuda["fonte_tabelas"]["origem"]
            .as_str()
            .unwrap_or("TRT8 local")
            .to_owned();
        let lote_default = crate::api::ferramenta("lote")
            .map(|f| serde_json::to_string_pretty(&f.exemplo()).unwrap_or_default())
            .unwrap_or_default();

        let mut s = Self {
            ctx,
            theme: theme_inicial.unwrap_or(ThemeMode::Light),
            view: view_inicial.unwrap_or(View::Inicio),
            show_cmd_palette: false,
            cmd_query: String::new(),
            verba_modo: VerbaModo::Guiado,
            tabelas_tab: TabelasTab::Catalogo,
            fonte_tabelas: fonte,
            toast: None,
            expanded_verbas: BTreeSet::new(),
            verba_filter: String::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),

            update_status: UpdateStatus::Ocioso,
            show_update_modal: false,
            update_check_rx: None,
            update_download_rx: None,
            update_check_silencioso: true,
            update_deve_fechar_app: false,

            historico: if cfg!(test) {
                Vec::new()
            } else {
                history::carregar()
            },
            persistir_historico: !cfg!(test),
            hist_busca: String::new(),
            hist_so_fixados: false,
            arquivo_atual_path: None,
            cenarios: Vec::new(),
            cenario_novo_nome: String::new(),
            show_cenarios: false,

            atualiz: AtualizacaoDraft::default(),
            last_atualizacao: None,
            err_atualizacao: None,

            pjc_modo: PjcModo::Auditar,
            comp_usar_atual_como_a: true,
            comp_rotulo_a: "Cálculo atual".into(),
            comp_rotulo_b: "Cálculo da parte contrária".into(),
            comp_calc_a: None,
            comp_calc_b: None,
            last_comparacao: None,
            err_comparacao: None,

            admissao: "2025-01-10".into(),
            demissao: "2026-01-31".into(),
            ajuizamento: "2026-02-15".into(),
            data_liquidacao: "2026-12-11".into(),
            uf: "RS".into(),
            numero_cnj: String::new(),
            reclamante: String::new(),
            reclamado: String::new(),
            carga_horaria: "220.0".into(),
            salario_mensal: "3000.00".into(),
            aviso_informado: String::new(),
            feriados_csv: String::new(),
            faltas_csv: String::new(),
            sabado_util: true,
            projetar_aviso: true,
            regime_parcial: false,
            prescricao_quinquenal: false,
            incluir_pontos_facultativos: false,
            feriados_oficiais_nomes: Vec::new(),
            ferias_status: BTreeMap::new(),
            historico_salarial: Vec::new(),
            hist_inicio: "2025-01".into(),
            hist_fim: "2026-01".into(),
            hist_desc: "Salário Base".into(),
            hist_valor: "3000.00".into(),
            hist_inss: true,
            hist_fgts: true,
            hist_csv: String::new(),
            show_hist_csv: false,
            zerar_negativo_padrao: true,
            last_periodos: None,
            err_periodos: None,

            calc_rows: Vec::new(),
            fgts_rows: Vec::new(),
            editing_row: None,
            draft: VerbaDraft::default(),
            expresso: ExpressoDraft::default(),
            batch: BatchEditDraft::default(),
            show_batch_bar: false,
            trt8_models: Vec::new(),
            last_calc: None,
            err_calc: None,

            he_inicio: "2026-01-01".into(),
            he_fim: "2026-03-31".into(),
            he_salario: "3000.00".into(),
            he_divisor: "220".into(),
            he_adicional: "50".into(),
            he_fgts: "8".into(),
            he_oj394: "modular_2023".into(),
            he_feriados: "2026-01-01".into(),
            he_sabado: true,
            he_dsr: true,
            he_global_oj415: true,
            he_zerar: true,
            he_meses: vec![
                HeMonthRow {
                    competencia: "2026-01".into(),
                    horas: "12".into(),
                    salario: String::new(),
                    pago: "0".into(),
                    repouso_pago: String::new(),
                    indice: "1".into(),
                    juros_percentual: "0".into(),
                },
                HeMonthRow {
                    competencia: "2026-02".into(),
                    horas: "15".into(),
                    salario: String::new(),
                    pago: "0".into(),
                    repouso_pago: String::new(),
                    indice: "1".into(),
                    juros_percentual: "0".into(),
                },
                HeMonthRow {
                    competencia: "2026-03".into(),
                    horas: "10".into(),
                    salario: String::new(),
                    pago: "0".into(),
                    repouso_pago: String::new(),
                    indice: "1".into(),
                    juros_percentual: "0".into(),
                },
            ],
            last_he: None,
            err_he: None,

            jornada: JornadaDraft::default(),
            last_jornada: None,
            err_jornada: None,

            idx_indice: "ipcae".into(),
            idx_combinar: String::new(),
            idx_marco: "2026-02".into(),
            idx_inicio: "2025-01".into(),
            idx_fim: "2026-12".into(),
            idx_regra: "mes_subsequente".into(),
            idx_sem_neg: false,
            idx_lei_14905: true,
            idx_transicoes: Vec::new(),
            juros_fases: Vec::new(),
            juros_preset_ativo: "lei_14905_seex".into(),
            fatores_cache: BTreeMap::new(),
            juros_tl_cache: BTreeMap::new(),
            last_indices: None,
            err_indices: None,

            enc_auto: true,
            enc_comp: "2026-01".into(),
            enc_rra: "1".into(),
            enc_inss: "3000.00".into(),
            enc_irpf: "3000.00".into(),
            enc_juros: "0.00".into(),
            enc_deps: "0".into(),
            enc_outras: "0.00".into(),
            enc_deduz_inss: true,
            enc_inc_juros: false,
            enc_trib_excl_13: false,
            enc_apos_65: false,
            inss_pat_pct: "23".into(),
            inss_tipo_emp: TipoAliquotaEmpregador::Fixa,
            inss_emp_pct: "20".into(),
            inss_rat_pct: "3".into(),
            inss_terc_pct: "0".into(),
            inss_periodos_simples: Vec::new(),
            inss_aliquotas_periodos: Vec::new(),
            inss_apurar_salarios_pagos: false,
            inss_aplicar_lei_11941: false,
            inss_aplicar_multa_lei_11941: false,
            last_inss_patronal: None,
            simples_ini: "2025-01-01".into(),
            simples_fim: "2025-12-31".into(),
            simples_anexo_iv: false,
            pat_per_ini: "2025-01-01".into(),
            pat_per_fim: "2025-12-31".into(),
            pat_per_emp: "0".into(),
            pat_per_rat: "2".into(),
            pat_per_terc: "5.8".into(),
            pat_per_desc: "Desoneração da folha (CPRB)".into(),
            excecoes_carga_horaria: Vec::new(),
            excecoes_sabado: Vec::new(),
            excecoes_juros: Vec::new(),
            ferias_periodos_pjc: Vec::new(),
            falencia_ativo: false,
            falencia_tipo: TipoInsolvencia::RecuperacaoJudicial,
            falencia_data: "2026-06-15".into(),
            falencia_excluir_pos: false,
            last_falencia: None,
            err_falencia: None,
            last_encargos: None,
            err_encargos: None,

            fec_comp: "2026-12".into(),
            fec_princ: "0.00".into(),
            fec_fgts: "0.00".into(),
            fec_base_multa: String::new(),
            fec_aliq_multa: "40".into(),
            fec_outras: "0.00".into(),
            fec_prev_priv: "0.00".into(),
            fec_pensao: "0.00".into(),
            multas_indenizacoes: Vec::new(),
            honorarios_extras: Vec::new(),
            multa_desc: "Indenização por dano moral (Súmula 439 TST)".into(),
            multa_val: "5000.00".into(),
            multa_juros: "0.00".into(),
            multa_devedor: DevedorItem::Reclamado,
            hon_extra_desc: "Honorários periciais contábeis".into(),
            hon_extra_val: "2500.00".into(),
            hon_extra_tipo: TipoHonorarioItem::Pericial,
            hon_extra_devedor: DevedorItem::Reclamado,
            fec_inss_rec: "0.00".into(),
            fec_inss_pat: "0.00".into(),
            fec_irpf: "0.00".into(),
            fec_hon_pct: "10".into(),
            fec_hon_base: "bruto".into(),
            fec_custas_pagas: "0.00".into(),
            fec_467: false,
            fec_fgts_comp: true,
            fec_custas: true,
            fec_teto: true,
            last_fechamento: None,
            err_fechamento: None,

            ben_tipo: "salario_familia".into(),
            ben_comp: "2026-01".into(),
            ben_rem: "1800.00".into(),
            ben_qtd: "2".into(),
            ben_adm: String::new(),
            ben_dem: String::new(),
            ben_eleg: true,
            last_beneficio: None,
            err_beneficio: None,

            pjc_sem_juros_selic: true,
            pjc_export_status: String::new(),
            pjc_pre_avisos: Vec::new(),
            show_pjc_checklist: false,
            pjc_bytes: None,
            pjc_name: String::new(),
            pjc_inspect: None,
            pjc_audit: None,
            pjc_verba_detalhe: None,
            err_pjc: None,

            conf_tribunal: "todos".into(),
            conf_situacao: "todos".into(),
            conf_busca: String::new(),
            val_juros_selic: false,
            val_rsr_pre_2023: false,
            val_astreintes: false,
            last_conformidade: None,

            catalog: Vec::new(),
            tab_nome: "inss".into(),
            tab_comp: "2026-01".into(),
            tab_result_text: String::new(),
            lote_json: lote_default,
            lote_output: String::new(),
            lote_steps: Vec::new(),
            err_lote: None,
            initial_scroll_y: None,
        };

        s.load_catalog_and_models();
        s.load_example_rescisao(true);
        s.run_tabela();

        if let Some(p) = pjc_inicial
            && let Ok(bytes) = fs::read(p)
        {
            let nome = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("calculo.pjc")
                .to_owned();
            if view_inicial == Some(View::Resumo) {
                s.import_bytes_to_workspace(&bytes, &nome);
            } else {
                s.load_pjc_bytes(bytes, nome);
                if view_inicial.is_none() {
                    s.view = View::AuditarPjc;
                }
            }
        }
        s
    }

    /// Carrega um cálculo de rescisão coerente e completo (todos os valores reconciliados entre si).
    pub fn load_example_rescisao(&mut self, silent: bool) {
        self.admissao = "2025-01-10".into();
        self.demissao = "2026-01-31".into();
        self.ajuizamento = "2026-02-15".into();
        self.data_liquidacao = "2026-12-11".into();
        self.uf = "RS".into();
        self.salario_mensal = "3000.00".into();
        self.idx_inicio = "2026-01".into();
        self.idx_fim = "2026-12".into();
        self.prescricao_quinquenal = false;
        self.ferias_status.clear();
        self.historico_salarial.clear();
        self.multas_indenizacoes.clear();
        self.honorarios_extras.clear();
        self.fec_prev_priv = "0.00".into();
        self.fec_pensao = "0.00".into();
        self.juros_tl_cache.clear();
        self.enc_auto = true;
        self.fec_aliq_multa = "40".into();
        self.fec_hon_pct = "10".into();
        self.fec_hon_base = "bruto".into();

        // Padrão atual vigente na SEEx/TRT4 e TST (Lei 14.905/2024: IPCA + Taxa Legal)
        self.aplicar_preset_juros("lei_14905_seex", false);
        let fator = self
            .fatores_cache
            .get("2026-01")
            .cloned()
            .unwrap_or_else(|| "1".into());
        let juros_01 = self
            .juros_tl_cache
            .get("2026-01")
            .cloned()
            .unwrap_or_else(|| "0".into());

        self.calc_rows = vec![
            CalcRow {
                competencia: "2026-01".into(),
                verba: "saldo_salario".into(),
                titulo: "Saldo de salário (mês integral)".into(),
                tipo: "calculada".into(),
                base: "3000.00".into(),
                divisor: "30".into(),
                multiplicador: "1".into(),
                quantidade: "30".into(),
                pago: "0".into(),
                indice: fator.clone(),
                juros_percentual: juros_01.clone(),
                zerar_negativo: true,
                inc_inss: true,
                inc_irpf: true,
                inc_fgts: true,
                caracteristica: "COMUM".into(),
            },
            CalcRow {
                competencia: "2026-01".into(),
                verba: "aviso_previo".into(),
                titulo: "Aviso prévio indenizado (33 dias)".into(),
                tipo: "calculada".into(),
                base: "3000.00".into(),
                divisor: "30".into(),
                multiplicador: "1".into(),
                quantidade: "33".into(),
                pago: "0".into(),
                indice: fator.clone(),
                juros_percentual: juros_01.clone(),
                zerar_negativo: true,
                inc_inss: false,
                inc_irpf: false,
                inc_fgts: true,
                caracteristica: "AVISO_PREVIO".into(),
            },
            CalcRow {
                competencia: "2026-01".into(),
                verba: "ferias_prop".into(),
                titulo: "Férias proporcionais (2/12)".into(),
                tipo: "calculada".into(),
                base: "3000.00".into(),
                divisor: "12".into(),
                multiplicador: "1".into(),
                quantidade: "2".into(),
                pago: "0".into(),
                indice: fator.clone(),
                juros_percentual: juros_01.clone(),
                zerar_negativo: true,
                inc_inss: false,
                inc_irpf: false,
                inc_fgts: false,
                caracteristica: "FERIAS".into(),
            },
            CalcRow {
                competencia: "2026-01".into(),
                verba: "terco_ferias".into(),
                titulo: "Terço constitucional de férias (1/3)".into(),
                tipo: "reflexo".into(),
                base: "ferias_prop".into(),
                divisor: "3".into(),
                multiplicador: "1".into(),
                quantidade: "1".into(),
                pago: "0".into(),
                indice: fator.clone(),
                juros_percentual: juros_01.clone(),
                zerar_negativo: true,
                inc_inss: false,
                inc_irpf: false,
                inc_fgts: false,
                caracteristica: "FERIAS".into(),
            },
            CalcRow {
                competencia: "2026-01".into(),
                verba: "decimo_terceiro_prop".into(),
                titulo: "13º salário proporcional (2/12)".into(),
                tipo: "calculada".into(),
                base: "3000.00".into(),
                divisor: "12".into(),
                multiplicador: "1".into(),
                quantidade: "2".into(),
                pago: "0".into(),
                indice: fator.clone(),
                juros_percentual: juros_01,
                zerar_negativo: true,
                inc_inss: true,
                inc_irpf: true,
                inc_fgts: true,
                caracteristica: "DECIMO_TERCEIRO_SALARIO".into(),
            },
        ];

        self.fgts_rows = vec![FgtsRow {
            competencia: "2026-01".into(),
            aliquota: "8".into(),
            bases: "saldo_salario, aviso_previo, decimo_terceiro_prop".into(),
            base_historico: "0".into(),
            depositado: "0".into(),
            indice: fator,
        }];

        self.expanded_verbas.clear();
        self.run_periodos(true);
        self.recalc_pipeline(silent);
        self.preencher_atualizacao_do_calculo(true);
        self.gerar_grade_jornada(true, true);
        if !silent {
            self.notify("Cálculo de exemplo carregado.", false);
        }
    }

    /// Limpa as verbas para iniciar um cálculo novo a partir do zero.
    pub fn reset_blank(&mut self) {
        self.push_undo("Novo cálculo");
        self.numero_cnj.clear();
        self.reclamante.clear();
        self.reclamado.clear();
        self.calc_rows.clear();
        self.fgts_rows.clear();
        self.expanded_verbas.clear();
        self.verba_filter.clear();
        self.ferias_status.clear();
        self.historico_salarial.clear();
        self.multas_indenizacoes.clear();
        self.honorarios_extras.clear();
        self.fec_prev_priv = "0.00".into();
        self.fec_pensao = "0.00".into();
        self.editing_row = None;
        self.last_calc = None;
        self.fec_princ = "0.00".into();
        self.fec_fgts = "0.00".into();
        self.fec_inss_rec = "0.00".into();
        self.fec_inss_pat = "0.00".into();
        self.fec_irpf = "0.00".into();
        self.pjc_export_status.clear();
        self.pjc_pre_avisos.clear();
        self.run_fechamento(true);
        self.view = View::Contrato;
        self.notify("Novo cálculo iniciado (Ctrl+Z para desfazer).", false);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Salva um instantâneo reversível do cálculo antes de alterações estruturais ou em lote.
    pub fn push_undo(&mut self, label: &str) {
        if self.undo_stack.len() >= 40 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnapshot {
            label: label.to_owned(),
            projeto: self.to_projeto_importado(),
            prescricao_quinquenal: self.prescricao_quinquenal,
            ferias_status: self.ferias_status.clone(),
            idx_lei_14905: self.idx_lei_14905,
        });
        self.redo_stack.clear();
    }

    fn restore_snapshot(&mut self, snap: UndoSnapshot) {
        let prev_view = self.view;
        self.prescricao_quinquenal = snap.prescricao_quinquenal;
        self.ferias_status = snap.ferias_status;
        self.idx_lei_14905 = snap.idx_lei_14905;
        self.apply_imported_calculation(snap.projeto);
        self.view = prev_view;
    }

    pub fn undo(&mut self) {
        let Some(snap) = self.undo_stack.pop() else {
            return;
        };
        let label = snap.label.clone();
        self.redo_stack.push(UndoSnapshot {
            label: label.clone(),
            projeto: self.to_projeto_importado(),
            prescricao_quinquenal: self.prescricao_quinquenal,
            ferias_status: self.ferias_status.clone(),
            idx_lei_14905: self.idx_lei_14905,
        });
        self.restore_snapshot(snap);
        self.notify(format!("Desfeito: {label}."), false);
    }

    pub fn redo(&mut self) {
        let Some(snap) = self.redo_stack.pop() else {
            return;
        };
        let label = snap.label.clone();
        self.undo_stack.push(UndoSnapshot {
            label: label.clone(),
            projeto: self.to_projeto_importado(),
            prescricao_quinquenal: self.prescricao_quinquenal,
            ferias_status: self.ferias_status.clone(),
            idx_lei_14905: self.idx_lei_14905,
        });
        self.restore_snapshot(snap);
        self.notify(format!("Refeito: {label}."), false);
    }

    pub fn notify(&mut self, msg: impl Into<String>, erro: bool) {
        self.toast = Some(ToastMsg {
            texto: msg.into(),
            erro,
            criado_em: Instant::now(),
        });
    }

    fn load_catalog_and_models(&mut self) {
        if let Ok(r) = self.ctx.executar("tabelas", json!({}))
            && let Some(arr) = r["tabelas"].as_array()
        {
            self.catalog = arr.clone();
        }
        if let Ok(r) = self.ctx.executar("tabelas", json!({"tabela": "verbas"}))
            && let Some(arr) = r["registros"].as_array()
        {
            self.trt8_models = arr
                .iter()
                .filter_map(|v| {
                    Some((v["id"].as_str()?.to_owned(), v["nome"].as_str()?.to_owned()))
                })
                .collect();
        }
    }

    pub fn open_builder(&mut self, kind: BuilderKind) {
        let comp = self
            .demissao
            .get(..7)
            .filter(|s| s.len() == 7)
            .unwrap_or("2026-01")
            .to_owned();
        let sal = if self.salario_mensal.trim().is_empty() {
            "3000.00".to_owned()
        } else {
            self.salario_mensal.trim().to_owned()
        };
        let dias_aviso = self
            .last_periodos
            .as_ref()
            .and_then(|p| p["aviso_previo"]["dias"].as_u64())
            .unwrap_or(30)
            .to_string();
        let avos_ferias = self
            .last_periodos
            .as_ref()
            .and_then(|p| p["ferias"].as_array().and_then(|a| a.last()))
            .and_then(|f| f["avos"].as_u64())
            .unwrap_or(12)
            .to_string();
        let avos_13 = self
            .last_periodos
            .as_ref()
            .and_then(|p| p["decimo_terceiro"].as_array().and_then(|a| a.last()))
            .and_then(|d| d["avos"].as_u64())
            .unwrap_or(12)
            .to_string();

        self.draft.ativo = Some(kind);
        self.draft.competencia = comp.clone();
        self.draft.salario = sal;
        self.draft.pago = "0".into();
        self.draft.multiplicador = "1".into();

        match kind {
            BuilderKind::SaldoSalario => {
                let dia = self
                    .demissao
                    .get(8..10)
                    .and_then(|d| d.parse::<u32>().ok())
                    .map(|d| d.min(30))
                    .unwrap_or(15);
                self.draft.quantidade = dia.to_string();
                self.draft.divisor = "30".into();
                self.draft.titulo = format!("Saldo de salário ({dia} dias)");
                self.draft.inc_inss = true;
                self.draft.inc_irpf = true;
                self.draft.inc_fgts = true;
            }
            BuilderKind::AvisoPrevio => {
                self.draft.quantidade = dias_aviso.clone();
                self.draft.divisor = "30".into();
                self.draft.titulo = format!("Aviso prévio indenizado ({dias_aviso} dias)");
                self.draft.inc_inss = false;
                self.draft.inc_irpf = false;
                self.draft.inc_fgts = true;
            }
            BuilderKind::FeriasComTerco => {
                self.draft.quantidade = avos_ferias.clone();
                self.draft.divisor = "12".into();
                self.draft.incluir_terco = true;
                self.draft.titulo = format!("Férias proporcionais ({avos_ferias}/12)");
                self.draft.inc_inss = false;
                self.draft.inc_irpf = false;
                self.draft.inc_fgts = false;
            }
            BuilderKind::DecimoTerceiro => {
                self.draft.quantidade = avos_13.clone();
                self.draft.divisor = "12".into();
                self.draft.titulo = format!("13º salário proporcional ({avos_13}/12)");
                self.draft.inc_inss = true;
                self.draft.inc_irpf = true;
                self.draft.inc_fgts = true;
            }
            BuilderKind::Multa477 => {
                self.draft.titulo = "Multa do art. 477, § 8º, da CLT".into();
                self.draft.inc_inss = false;
                self.draft.inc_irpf = false;
                self.draft.inc_fgts = false;
            }
            BuilderKind::FgtsContrato => {
                self.draft.competencia = self
                    .admissao
                    .get(..7)
                    .filter(|s| s.len() == 7)
                    .unwrap_or("2025-01")
                    .to_owned();
                self.draft.mes_fim = comp;
                self.draft.aliquota_fgts = "8".into();
            }
            BuilderKind::Personalizada => {
                self.draft.titulo = "Nova verba".into();
                self.draft.tipo = "calculada".into();
                self.draft.divisor = "1".into();
                self.draft.multiplicador = "1".into();
                self.draft.quantidade = "1".into();
                self.draft.inc_inss = true;
                self.draft.inc_irpf = true;
                self.draft.inc_fgts = true;
            }
            BuilderKind::Expresso => {
                self.expresso.inicio = self
                    .admissao
                    .get(..7)
                    .filter(|s| s.len() == 7)
                    .unwrap_or("2025-01")
                    .to_owned();
                self.expresso.fim = comp;
                self.expresso.salario = self.draft.salario.clone();
                let ch = self.carga_horaria.trim();
                self.expresso.rec_divisor = if ch.is_empty() {
                    "220".into()
                } else {
                    ch.trim_end_matches(".0").to_owned()
                };
            }
            BuilderKind::ColarExcel => {}
        }
    }

    /// Aplica um pacote de sentença pronto no assistente Expresso (1 clique).
    pub fn apply_expresso_preset(&mut self, preset: &str) {
        match preset {
            "rescisao" => {
                self.expresso.inc_saldo = true;
                self.expresso.inc_aviso = true;
                self.expresso.inc_ferias = true;
                self.expresso.inc_decimo = true;
                self.expresso.inc_multa477 = true;
                self.expresso.inc_fgts_contrato = true;
                self.expresso.recorrente = ExpressoRecorrente::Nenhuma;
            }
            "horas_extras" => {
                self.expresso.inc_saldo = false;
                self.expresso.inc_aviso = false;
                self.expresso.inc_ferias = false;
                self.expresso.inc_decimo = false;
                self.expresso.inc_multa477 = false;
                self.expresso.inc_fgts_contrato = false;
                self.expresso.recorrente = ExpressoRecorrente::HorasExtras50;
                self.expresso.rec_qtd_ou_valor = "15".into();
                self.expresso.ref_dsr = true;
                self.expresso.ref_decimo = true;
                self.expresso.ref_ferias = true;
                self.expresso.ref_aviso = true;
                self.expresso.ref_fgts = true;
            }
            "insalubridade" => {
                self.expresso.inc_saldo = false;
                self.expresso.inc_aviso = false;
                self.expresso.inc_ferias = false;
                self.expresso.inc_decimo = false;
                self.expresso.inc_multa477 = false;
                self.expresso.inc_fgts_contrato = false;
                self.expresso.recorrente = ExpressoRecorrente::Insalubridade20Sm;
                self.expresso.rec_qtd_ou_valor = "20".into();
                self.expresso.ref_dsr = false; // Adicional mensal já remunera o repouso (OJ 103 SDI-1 TST)
                self.expresso.ref_decimo = true;
                self.expresso.ref_ferias = true;
                self.expresso.ref_aviso = true;
                self.expresso.ref_fgts = true;
            }
            "diferencas" => {
                self.expresso.inc_saldo = false;
                self.expresso.inc_aviso = false;
                self.expresso.inc_ferias = false;
                self.expresso.inc_decimo = false;
                self.expresso.inc_multa477 = false;
                self.expresso.inc_fgts_contrato = false;
                self.expresso.recorrente = ExpressoRecorrente::DiferencaSalarial;
                self.expresso.rec_qtd_ou_valor = "500.00".into();
                self.expresso.ref_dsr = false;
                self.expresso.ref_decimo = true;
                self.expresso.ref_ferias = true;
                self.expresso.ref_aviso = true;
                self.expresso.ref_fgts = true;
            }
            _ => {}
        }
    }

    /// Gera todas as verbas e reflexos marcados no assistente Expresso em 1 clique,
    /// respeitando a prescrição quinquenal e a modulação da OJ 394 do TST.
    pub fn commit_expresso(&mut self) {
        let sal = normalizar_decimal_br(&self.expresso.salario);
        if sal.parse::<D>().map(|d| d <= D::zero()).unwrap_or(true) {
            self.notify(
                "Informe um salário mensal válido no lançamento expresso.",
                true,
            );
            return;
        }
        let ini = normalizar_competencia_br(&self.expresso.inicio)
            .unwrap_or_else(|| self.expresso.inicio.trim().to_owned());
        let fim = normalizar_competencia_br(&self.expresso.fim)
            .unwrap_or_else(|| self.expresso.fim.trim().to_owned());
        let comp_dem = self
            .demissao
            .get(..7)
            .filter(|s| s.len() == 7)
            .unwrap_or(&fim)
            .to_owned();

        let marco_presc = if self.prescricao_quinquenal && self.expresso.respeitar_prescricao {
            NaiveDate::parse_from_str(self.ajuizamento.trim(), "%Y-%m-%d")
                .ok()
                .map(periodos::marco_prescricional)
        } else {
            None
        };

        let mut meses = month_range(&ini, &fim);
        if let Some(marco) = marco_presc {
            meses.retain(|m| {
                let last_day = NaiveDate::parse_from_str(&format!("{m}-01"), "%Y-%m-%d")
                    .ok()
                    .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
                    .and_then(|d| d.pred_opt());
                last_day.is_none_or(|ld| ld >= marco)
            });
        }

        self.push_undo("Lançamento expresso");
        let fator_dem = self
            .fatores_cache
            .get(&comp_dem)
            .cloned()
            .unwrap_or_else(|| "1".into());
        let juros_dem = self
            .juros_tl_cache
            .get(&comp_dem)
            .cloned()
            .unwrap_or_else(|| "0".into());

        let mut adicionadas = 0usize;

        // 1. Verbas rescisórias (competência da demissão)
        if self.expresso.inc_saldo {
            let dia = self
                .demissao
                .get(8..10)
                .and_then(|d| d.parse::<u32>().ok())
                .map(|d| d.min(30))
                .unwrap_or(30);
            let id = self.unique_verba_id("saldo_salario", &comp_dem);
            self.calc_rows.push(CalcRow {
                competencia: comp_dem.clone(),
                verba: id.clone(),
                titulo: format!("Saldo de salário ({dia} dias)"),
                tipo: "calculada".into(),
                base: sal.clone(),
                divisor: "30".into(),
                multiplicador: "1".into(),
                quantidade: dia.to_string(),
                pago: "0".into(),
                indice: fator_dem.clone(),
                juros_percentual: juros_dem.clone(),
                zerar_negativo: true,
                inc_inss: true,
                inc_irpf: true,
                inc_fgts: true,
                caracteristica: "COMUM".into(),
            });
            self.ensure_fgts_base(&comp_dem, &id, &fator_dem);
            adicionadas += 1;
        }
        if self.expresso.inc_aviso {
            let dias_av = self
                .last_periodos
                .as_ref()
                .and_then(|p| p["aviso_previo"]["dias"].as_u64())
                .unwrap_or(30);
            let id = self.unique_verba_id("aviso_previo", &comp_dem);
            self.calc_rows.push(CalcRow {
                competencia: comp_dem.clone(),
                verba: id.clone(),
                titulo: format!("Aviso prévio indenizado ({dias_av} dias)"),
                tipo: "calculada".into(),
                base: sal.clone(),
                divisor: "30".into(),
                multiplicador: "1".into(),
                quantidade: dias_av.to_string(),
                pago: "0".into(),
                indice: fator_dem.clone(),
                juros_percentual: juros_dem.clone(),
                zerar_negativo: true,
                inc_inss: false,
                inc_irpf: false,
                inc_fgts: true,
                caracteristica: "AVISO_PREVIO".into(),
            });
            self.ensure_fgts_base(&comp_dem, &id, &fator_dem);
            adicionadas += 1;
        }
        if self.expresso.inc_ferias {
            let avos = self
                .last_periodos
                .as_ref()
                .and_then(|p| p["ferias"].as_array().and_then(|a| a.last()))
                .and_then(|f| f["avos"].as_u64())
                .unwrap_or(12);
            let id_f = self.unique_verba_id("ferias_prop", &comp_dem);
            self.calc_rows.push(CalcRow {
                competencia: comp_dem.clone(),
                verba: id_f.clone(),
                titulo: format!("Férias proporcionais ({avos}/12)"),
                tipo: "calculada".into(),
                base: sal.clone(),
                divisor: "12".into(),
                multiplicador: "1".into(),
                quantidade: avos.to_string(),
                pago: "0".into(),
                indice: fator_dem.clone(),
                juros_percentual: juros_dem.clone(),
                zerar_negativo: true,
                inc_inss: false,
                inc_irpf: false,
                inc_fgts: false,
                caracteristica: "FERIAS".into(),
            });
            let id_t = self.unique_verba_id("terco_ferias", &comp_dem);
            self.calc_rows.push(CalcRow {
                competencia: comp_dem.clone(),
                verba: id_t,
                titulo: "Terço constitucional de férias (1/3)".into(),
                tipo: "reflexo".into(),
                base: id_f,
                divisor: "3".into(),
                multiplicador: "1".into(),
                quantidade: "1".into(),
                pago: "0".into(),
                indice: fator_dem.clone(),
                juros_percentual: juros_dem.clone(),
                zerar_negativo: true,
                inc_inss: false,
                inc_irpf: false,
                inc_fgts: false,
                caracteristica: "FERIAS".into(),
            });
            adicionadas += 2;
        }
        if self.expresso.inc_decimo {
            let ult_dec = self
                .last_periodos
                .as_ref()
                .and_then(|p| p["decimo_terceiro"].as_array().and_then(|a| a.last()));
            let ano = ult_dec.and_then(|d| d["ano"].as_i64()).unwrap_or(2026);
            let avos = ult_dec.and_then(|d| d["avos"].as_u64()).unwrap_or(12);
            let id = self.unique_verba_id(&format!("decimo_{ano}"), &comp_dem);
            self.calc_rows.push(CalcRow {
                competencia: comp_dem.clone(),
                verba: id.clone(),
                titulo: format!("13º salário proporcional {ano} ({avos}/12)"),
                tipo: "calculada".into(),
                base: sal.clone(),
                divisor: "12".into(),
                multiplicador: "1".into(),
                quantidade: avos.to_string(),
                pago: "0".into(),
                indice: fator_dem.clone(),
                juros_percentual: juros_dem.clone(),
                zerar_negativo: true,
                inc_inss: true,
                inc_irpf: true,
                inc_fgts: true,
                caracteristica: "DECIMO_TERCEIRO_SALARIO".into(),
            });
            self.ensure_fgts_base(&comp_dem, &id, &fator_dem);
            adicionadas += 1;
        }
        if self.expresso.inc_multa477 {
            let id = self.unique_verba_id("multa_477", &comp_dem);
            self.calc_rows.push(CalcRow {
                competencia: comp_dem.clone(),
                verba: id,
                titulo: "Multa do art. 477, § 8º, da CLT".into(),
                tipo: "informada".into(),
                base: sal.clone(),
                divisor: "1".into(),
                multiplicador: "1".into(),
                quantidade: "1".into(),
                pago: "0".into(),
                indice: fator_dem.clone(),
                juros_percentual: juros_dem.clone(),
                zerar_negativo: true,
                inc_inss: false,
                inc_irpf: false,
                inc_fgts: false,
                caracteristica: "COMUM".into(),
            });
            adicionadas += 1;
        }
        if self.expresso.inc_fgts_contrato {
            for m in &meses {
                if !self.fgts_rows.iter().any(|f| f.competencia == *m) {
                    let f = self
                        .fatores_cache
                        .get(m)
                        .cloned()
                        .unwrap_or_else(|| "1".into());
                    let base_m = self
                        .salario_historico_mes(m, false, true)
                        .unwrap_or_else(|| sal.clone());
                    self.fgts_rows.push(FgtsRow {
                        competencia: m.clone(),
                        aliquota: "8".into(),
                        bases: String::new(),
                        base_historico: base_m,
                        depositado: "0".into(),
                        indice: f,
                    });
                }
            }
        }

        // 2. Verba mensal recorrente + reflexos em 1 clique (prevenindo bis in idem / OJ 394 TST)
        let rec = self.expresso.recorrente;
        if rec != ExpressoRecorrente::Nenhuma && !meses.is_empty() {
            let qtd_val = {
                let n = normalizar_decimal_br(&self.expresso.rec_qtd_ou_valor);
                if n.is_empty() { "1".into() } else { n }
            };
            let div_rec = {
                let n = normalizar_decimal_br(&self.expresso.rec_divisor);
                if n.is_empty() { "220".into() } else { n }
            };
            let (base_id, titulo_base, eh_he) = match rec {
                ExpressoRecorrente::HorasExtras50 => ("he_50_exp", "Horas extras 50%", true),
                ExpressoRecorrente::HorasExtras100 => ("he_100_exp", "Horas extras 100%", true),
                ExpressoRecorrente::Insalubridade20Sm => (
                    "insalubridade_exp",
                    "Adicional de insalubridade (20% SM)",
                    false,
                ),
                ExpressoRecorrente::Periculosidade30 => (
                    "periculosidade_exp",
                    "Adicional de periculosidade (30%)",
                    false,
                ),
                ExpressoRecorrente::DiferencaSalarial => {
                    ("dif_salarial_exp", "Diferença salarial mensal", false)
                }
                ExpressoRecorrente::Nenhuma => unreachable!(),
            };
            let total_meses = meses.len() as u64;
            let mut soma_base_aviso = D::zero();

            for m in &meses {
                let fator = self
                    .fatores_cache
                    .get(m)
                    .cloned()
                    .unwrap_or_else(|| "1".into());
                let juros = self
                    .juros_tl_cache
                    .get(m)
                    .cloned()
                    .unwrap_or_else(|| "0".into());

                let sal_mes = self
                    .salario_historico_mes(m, false, false)
                    .unwrap_or_else(|| sal.clone());
                let (tipo_m, base_m, div_m, mult_m, qtd_m) = match rec {
                    ExpressoRecorrente::HorasExtras50 => (
                        "calculada".to_owned(),
                        sal_mes.clone(),
                        div_rec.clone(),
                        "1.5".to_owned(),
                        qtd_val.clone(),
                    ),
                    ExpressoRecorrente::HorasExtras100 => (
                        "calculada".to_owned(),
                        sal_mes.clone(),
                        div_rec.clone(),
                        "2".to_owned(),
                        qtd_val.clone(),
                    ),
                    ExpressoRecorrente::Insalubridade20Sm => {
                        let sm = self
                            .ctx
                            .executar(
                                "tabelas",
                                json!({"tabela": "salario_minimo", "competencia": m}),
                            )
                            .ok()
                            .and_then(|v| {
                                v["registros"][0]["RVLSALARIO"]
                                    .as_str()
                                    .map(ToOwned::to_owned)
                            })
                            .unwrap_or_else(|| "1518.00".into());
                        (
                            "calculada".to_owned(),
                            sm,
                            "100".to_owned(),
                            "1".to_owned(),
                            qtd_val.clone(),
                        )
                    }
                    ExpressoRecorrente::Periculosidade30 => (
                        "calculada".to_owned(),
                        sal_mes,
                        "100".to_owned(),
                        "1".to_owned(),
                        "30".to_owned(),
                    ),
                    ExpressoRecorrente::DiferencaSalarial => (
                        "informada".to_owned(),
                        qtd_val.clone(),
                        "1".to_owned(),
                        "1".to_owned(),
                        "1".to_owned(),
                    ),
                    ExpressoRecorrente::Nenhuma => unreachable!(),
                };

                let id_p = self.unique_verba_id(base_id, m);
                let val_estim = if tipo_m == "informada" {
                    base_m.parse::<D>().unwrap_or_else(|_| D::zero())
                } else {
                    base_m
                        .parse::<D>()
                        .ok()
                        .and_then(|b| calcular_devido(&b, &div_m, &mult_m, &qtd_m, false).ok())
                        .unwrap_or_else(D::zero)
                };
                self.calc_rows.push(CalcRow {
                    competencia: m.clone(),
                    verba: id_p.clone(),
                    titulo: titulo_base.into(),
                    tipo: tipo_m,
                    base: base_m,
                    divisor: div_m,
                    multiplicador: mult_m,
                    quantidade: qtd_m,
                    pago: "0".into(),
                    indice: fator.clone(),
                    juros_percentual: juros.clone(),
                    zerar_negativo: true,
                    inc_inss: true,
                    inc_irpf: true,
                    inc_fgts: self.expresso.ref_fgts,
                    caracteristica: "COMUM".into(),
                });
                if self.expresso.ref_fgts {
                    self.ensure_fgts_base(m, &id_p, &fator);
                }
                adicionadas += 1;

                // DSR (apenas para horas extras; adicionais mensais já incluem repouso — OJ 103)
                let mut bases_reflexo = id_p.clone();
                let mut val_com_dsr = val_estim.clone();
                if eh_he && self.expresso.ref_dsr {
                    let id_dsr = self.unique_verba_id(&format!("dsr_{base_id}"), m);
                    self.calc_rows.push(CalcRow {
                        competencia: m.clone(),
                        verba: id_dsr.clone(),
                        titulo: format!("DSR sobre {titulo_base}"),
                        tipo: "reflexo".into(),
                        base: id_p.clone(),
                        divisor: "5".into(),
                        multiplicador: "1".into(),
                        quantidade: "1".into(),
                        pago: "0".into(),
                        indice: fator.clone(),
                        juros_percentual: juros.clone(),
                        zerar_negativo: true,
                        inc_inss: true,
                        inc_irpf: true,
                        inc_fgts: self.expresso.ref_fgts,
                        caracteristica: "COMUM".into(),
                    });
                    if self.expresso.ref_fgts {
                        self.ensure_fgts_base(m, &id_dsr, &fator);
                    }
                    adicionadas += 1;
                    // Modulação OJ 394 TST: DSR só compõe base dos demais reflexos a partir de 2023-03
                    if m.as_str() >= "2023-03" {
                        bases_reflexo = format!("{id_p}, {id_dsr}");
                        val_com_dsr += centavos(&contexto(&val_estim / 5));
                    }
                }
                soma_base_aviso += &val_com_dsr;

                if self.expresso.ref_decimo {
                    let id_13 = self.unique_verba_id(&format!("ref_13_{base_id}"), m);
                    self.calc_rows.push(CalcRow {
                        competencia: m.clone(),
                        verba: id_13.clone(),
                        titulo: format!("13º salário sobre {titulo_base}"),
                        tipo: "reflexo".into(),
                        base: bases_reflexo.clone(),
                        divisor: "12".into(),
                        multiplicador: "1".into(),
                        quantidade: "1".into(),
                        pago: "0".into(),
                        indice: fator.clone(),
                        juros_percentual: juros.clone(),
                        zerar_negativo: true,
                        inc_inss: true,
                        inc_irpf: true,
                        inc_fgts: self.expresso.ref_fgts,
                        caracteristica: "DECIMO_TERCEIRO_SALARIO".into(),
                    });
                    if self.expresso.ref_fgts {
                        self.ensure_fgts_base(m, &id_13, &fator);
                    }
                    adicionadas += 1;
                }
                if self.expresso.ref_ferias {
                    let id_f = self.unique_verba_id(&format!("ref_ferias_{base_id}"), m);
                    self.calc_rows.push(CalcRow {
                        competencia: m.clone(),
                        verba: id_f,
                        titulo: format!("Férias + 1/3 sobre {titulo_base}"),
                        tipo: "reflexo".into(),
                        base: bases_reflexo.clone(),
                        divisor: "9".into(), // 1/12 + 1/36 = 4/36 = 1/9 exato!
                        multiplicador: "1".into(),
                        quantidade: "1".into(),
                        pago: "0".into(),
                        indice: fator.clone(),
                        juros_percentual: juros.clone(),
                        zerar_negativo: true,
                        inc_inss: false,
                        inc_irpf: false,
                        inc_fgts: false,
                        caracteristica: "FERIAS".into(),
                    });
                    adicionadas += 1;
                }
            }

            // Reflexo único no aviso prévio pela média mensal apurada
            if self.expresso.ref_aviso && total_meses > 0 && soma_base_aviso > D::zero() {
                let media = centavos(&contexto(&soma_base_aviso / total_meses));
                let dias_av = self
                    .last_periodos
                    .as_ref()
                    .and_then(|p| p["aviso_previo"]["dias"].as_u64())
                    .unwrap_or(30);
                let id_av = self.unique_verba_id(&format!("ref_aviso_{base_id}"), &comp_dem);
                self.calc_rows.push(CalcRow {
                    competencia: comp_dem.clone(),
                    verba: id_av.clone(),
                    titulo: format!("Aviso prévio sobre {titulo_base} ({dias_av} dias)"),
                    tipo: "calculada".into(),
                    base: reais(&media),
                    divisor: "30".into(),
                    multiplicador: "1".into(),
                    quantidade: dias_av.to_string(),
                    pago: "0".into(),
                    indice: fator_dem.clone(),
                    juros_percentual: juros_dem.clone(),
                    zerar_negativo: true,
                    inc_inss: false,
                    inc_irpf: false,
                    inc_fgts: self.expresso.ref_fgts,
                    caracteristica: "AVISO_PREVIO".into(),
                });
                if self.expresso.ref_fgts {
                    self.ensure_fgts_base(&comp_dem, &id_av, &fator_dem);
                }
                adicionadas += 1;
            }
        }

        self.draft.ativo = None;
        self.recalc_pipeline(true);
        self.notify(
            format!("Lançamento expresso concluído: {adicionadas} ocorrência(s) gerada(s) (Ctrl+Z para desfazer)."),
            false,
        );
    }

    /// Retorna os índices em `calc_rows` que casam com o filtro de Alteração em Lote.
    pub fn batch_matching_indices(&self) -> Vec<usize> {
        let de = normalizar_competencia_br(&self.batch.de).unwrap_or_default();
        let ate = normalizar_competencia_br(&self.batch.ate).unwrap_or_default();
        let alvo = self.batch.verba_alvo.trim();
        self.calc_rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let ok_v = alvo.is_empty() || r.verba == alvo || r.titulo == alvo;
                let c = normalizar_competencia_br(&r.competencia)
                    .unwrap_or_else(|| r.competencia.trim().to_owned());
                let ok_de = de.is_empty() || c.as_str() >= de.as_str();
                let ok_ate = ate.is_empty() || c.as_str() <= ate.as_str();
                ok_v && ok_de && ok_ate
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Aplica alteração em lote sobre todas as ocorrências filtradas (com suporte a Ctrl+Z e OJ 415).
    pub fn apply_batch_edit(&mut self) {
        let idxs = self.batch_matching_indices();
        if idxs.is_empty() {
            self.notify("Nenhuma ocorrência corresponde ao filtro informado.", true);
            return;
        }
        let campo = self.batch.campo;
        let val_norm = normalizar_decimal_br(&self.batch.valor);
        if campo != BatchCampo::Excluir && val_norm.is_empty() {
            self.notify("Informe o valor a aplicar em lote.", true);
            return;
        }

        self.push_undo("Alteração em lote");
        let n = idxs.len();
        match campo {
            BatchCampo::Excluir => {
                for i in idxs.into_iter().rev() {
                    self.calc_rows.remove(i);
                }
                self.editing_row = None;
            }
            BatchCampo::AbatimentoGlobalOj415 => {
                let Ok(mut saldo_pago) = val_norm.parse::<D>() else {
                    self.undo_stack.pop();
                    self.notify(
                        "Informe um valor numérico válido para o abatimento global.",
                        true,
                    );
                    return;
                };
                if saldo_pago < D::zero() {
                    self.undo_stack.pop();
                    self.notify("O valor do abatimento global não pode ser negativo.", true);
                    return;
                }
                let ocorrs = self
                    .last_calc
                    .as_ref()
                    .and_then(|c| c["ocorrencias"].as_array())
                    .cloned()
                    .unwrap_or_default();
                for &i in &idxs {
                    let dev = ocorrs
                        .get(i)
                        .and_then(|o| o["devido"].as_str())
                        .and_then(|s| s.parse::<D>().ok())
                        .unwrap_or_else(D::zero);
                    let alocado = if saldo_pago > D::zero() && dev > D::zero() {
                        let take = saldo_pago.clone().min(dev);
                        saldo_pago -= &take;
                        take
                    } else {
                        D::zero()
                    };
                    self.calc_rows[i].pago = reais(&centavos(&alocado));
                }
            }
            BatchCampo::Base => {
                for i in idxs {
                    self.calc_rows[i].base = val_norm.clone();
                }
            }
            BatchCampo::Divisor => {
                for i in idxs {
                    self.calc_rows[i].divisor = val_norm.clone();
                }
            }
            BatchCampo::Multiplicador => {
                for i in idxs {
                    self.calc_rows[i].multiplicador = val_norm.clone();
                }
            }
            BatchCampo::Quantidade => {
                for i in idxs {
                    self.calc_rows[i].quantidade = val_norm.clone();
                }
            }
            BatchCampo::Pago => {
                for i in idxs {
                    self.calc_rows[i].pago = val_norm.clone();
                }
            }
            BatchCampo::Indice => {
                for i in idxs {
                    self.calc_rows[i].indice = val_norm.clone();
                }
            }
            BatchCampo::Juros => {
                for i in idxs {
                    self.calc_rows[i].juros_percentual = val_norm.clone();
                }
            }
        }
        self.recalc_pipeline(true);
        self.notify(
            format!("Alteração em lote aplicada a {n} ocorrência(s) (Ctrl+Z para desfazer)."),
            false,
        );
    }

    /// Prévia instantânea do valor nominal enquanto o usuário preenche o construtor guiado.
    pub fn preview_draft_text(&self) -> Option<String> {
        let kind = self.draft.ativo?;
        let parse_d = |s: &str| normalizar_decimal_br(s).parse::<D>().ok();
        let sal = parse_d(&self.draft.salario)?;
        let pago = parse_d(&self.draft.pago).unwrap_or_else(D::zero);
        let msg = match kind {
            BuilderKind::SaldoSalario => {
                let q = parse_d(&self.draft.quantidade)?;
                let dev = calcular_devido(&sal, "30", "1", &q.to_plain_string(), false).ok()?;
                let dif = (&dev - &pago).max(D::zero());
                format!(
                    "Prévia: {} ÷ 30 × {} = {} (diferença {})",
                    format_brl(&reais(&sal)),
                    q.to_plain_string(),
                    format_brl(&reais(&dev)),
                    format_brl(&reais(&dif))
                )
            }
            BuilderKind::AvisoPrevio => {
                let q = parse_d(&self.draft.quantidade)?;
                let dev = calcular_devido(&sal, "30", "1", &q.to_plain_string(), false).ok()?;
                format!(
                    "Prévia: {} ÷ 30 × {} dias = {}",
                    format_brl(&reais(&sal)),
                    q.to_plain_string(),
                    format_brl(&reais(&dev))
                )
            }
            BuilderKind::FeriasComTerco => {
                let q = parse_d(&self.draft.quantidade)?;
                let dev = calcular_devido(&sal, "12", "1", &q.to_plain_string(), false).ok()?;
                if self.draft.incluir_terco {
                    let terco = calcular_devido(&dev, "3", "1", "1", false).ok()?;
                    let soma = &dev + &terco;
                    format!(
                        "Prévia: férias {} + 1/3 ({}) = {}",
                        format_brl(&reais(&dev)),
                        format_brl(&reais(&terco)),
                        format_brl(&reais(&soma))
                    )
                } else {
                    format!("Prévia: férias {}", format_brl(&reais(&dev)))
                }
            }
            BuilderKind::DecimoTerceiro => {
                let q = parse_d(&self.draft.quantidade)?;
                let dev = calcular_devido(&sal, "12", "1", &q.to_plain_string(), false).ok()?;
                format!(
                    "Prévia: {} ÷ 12 × {} avos = {}",
                    format_brl(&reais(&sal)),
                    q.to_plain_string(),
                    format_brl(&reais(&dev))
                )
            }
            BuilderKind::Multa477 => format!("Prévia: multa {}", format_brl(&reais(&sal))),
            BuilderKind::FgtsContrato => {
                let meses = month_range(&self.draft.competencia, &self.draft.mes_fim).len();
                let aliq = parse_d(&self.draft.aliquota_fgts)?;
                let mensal = centavos(&contexto(&sal * &aliq / 100));
                let tot = &mensal * (meses as u64);
                format!(
                    "Prévia: {meses} mês(es) × {} = {}",
                    format_brl(&reais(&mensal)),
                    format_brl(&reais(&tot))
                )
            }
            BuilderKind::Personalizada => {
                if self.draft.tipo == "informada" {
                    format!("Prévia: valor informado {}", format_brl(&reais(&sal)))
                } else {
                    let div = normalizar_decimal_br(&self.draft.divisor);
                    let mult = normalizar_decimal_br(&self.draft.multiplicador);
                    let qtd = normalizar_decimal_br(&self.draft.quantidade);
                    let dev = calcular_devido(&sal, &div, &mult, &qtd, false).ok()?;
                    format!("Prévia do devido: {}", format_brl(&reais(&dev)))
                }
            }
            BuilderKind::Expresso | BuilderKind::ColarExcel => return None,
        };
        Some(msg)
    }

    pub fn commit_builder(&mut self) {
        let Some(kind) = self.draft.ativo else {
            return;
        };
        if kind == BuilderKind::Expresso {
            self.commit_expresso();
            return;
        }
        self.push_undo("Adicionar verba");
        let comp = normalizar_competencia_br(&self.draft.competencia)
            .unwrap_or_else(|| self.draft.competencia.trim().to_owned());
        let fator = self
            .fatores_cache
            .get(&comp)
            .cloned()
            .unwrap_or_else(|| "1".into());
        let sal = normalizar_decimal_br(&self.draft.salario);
        let pago = {
            let p = normalizar_decimal_br(&self.draft.pago);
            if p.is_empty() { "0".into() } else { p }
        };

        match kind {
            BuilderKind::Expresso => return,
            BuilderKind::ColarExcel => {
                self.import_excel_csv();
                return;
            }
            BuilderKind::FgtsContrato => {
                let meses = month_range(&self.draft.competencia, &self.draft.mes_fim);
                if meses.is_empty() {
                    self.notify("Informe meses válidos no formato AAAA-MM.", true);
                    return;
                }
                for m in &meses {
                    let f = self
                        .fatores_cache
                        .get(m)
                        .cloned()
                        .unwrap_or_else(|| "1".into());
                    self.fgts_rows.push(FgtsRow {
                        competencia: m.clone(),
                        aliquota: self.draft.aliquota_fgts.clone(),
                        bases: String::new(),
                        base_historico: sal.clone(),
                        depositado: pago.clone(),
                        indice: f,
                    });
                }
                self.draft.ativo = None;
                self.recalc_pipeline(true);
                self.notify(
                    format!("{} competência(s) de FGTS adicionadas.", meses.len()),
                    false,
                );
                return;
            }
            BuilderKind::SaldoSalario => {
                let id = self.unique_verba_id("saldo_salario", &comp);
                let qtd = self.draft.quantidade.trim().to_owned();
                let titulo = if self.draft.titulo.trim().is_empty() {
                    format!("Saldo de salário ({qtd} dias)")
                } else {
                    self.draft.titulo.trim().to_owned()
                };
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id.clone(),
                    titulo,
                    tipo: "calculada".into(),
                    base: sal,
                    divisor: "30".into(),
                    multiplicador: "1".into(),
                    quantidade: qtd,
                    pago,
                    indice: fator.clone(),
                    juros_percentual: "0".into(),
                    zerar_negativo: true,
                    inc_inss: true,
                    inc_irpf: true,
                    inc_fgts: true,
                    caracteristica: "COMUM".into(),
                });
                self.ensure_fgts_base(&comp, &id, &fator);
            }
            BuilderKind::AvisoPrevio => {
                let id = self.unique_verba_id("aviso_previo", &comp);
                let qtd = self.draft.quantidade.trim().to_owned();
                let titulo = if self.draft.titulo.trim().is_empty() {
                    format!("Aviso prévio indenizado ({qtd} dias)")
                } else {
                    self.draft.titulo.trim().to_owned()
                };
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id.clone(),
                    titulo,
                    tipo: "calculada".into(),
                    base: sal,
                    divisor: "30".into(),
                    multiplicador: "1".into(),
                    quantidade: qtd,
                    pago,
                    indice: fator.clone(),
                    juros_percentual: "0".into(),
                    zerar_negativo: true,
                    inc_inss: false,
                    inc_irpf: false,
                    inc_fgts: true,
                    caracteristica: "AVISO_PREVIO".into(),
                });
                self.ensure_fgts_base(&comp, &id, &fator);
            }
            BuilderKind::FeriasComTerco => {
                let id_fer = self.unique_verba_id("ferias_prop", &comp);
                let qtd = self.draft.quantidade.trim().to_owned();
                let titulo = if self.draft.titulo.trim().is_empty() {
                    format!("Férias proporcionais ({qtd}/12)")
                } else {
                    self.draft.titulo.trim().to_owned()
                };
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id_fer.clone(),
                    titulo,
                    tipo: "calculada".into(),
                    base: sal,
                    divisor: "12".into(),
                    multiplicador: "1".into(),
                    quantidade: qtd,
                    pago,
                    indice: fator.clone(),
                    juros_percentual: "0".into(),
                    zerar_negativo: true,
                    inc_inss: false,
                    inc_irpf: false,
                    inc_fgts: false,
                    caracteristica: "FERIAS".into(),
                });
                if self.draft.incluir_terco {
                    let id_terco = self.unique_verba_id("terco_ferias", &comp);
                    self.calc_rows.push(CalcRow {
                        competencia: comp,
                        verba: id_terco,
                        titulo: "Terço constitucional de férias (1/3)".into(),
                        tipo: "reflexo".into(),
                        base: id_fer,
                        divisor: "3".into(),
                        multiplicador: "1".into(),
                        quantidade: "1".into(),
                        pago: "0".into(),
                        indice: fator,
                        juros_percentual: "0".into(),
                        zerar_negativo: true,
                        inc_inss: false,
                        inc_irpf: false,
                        inc_fgts: false,
                        caracteristica: "FERIAS".into(),
                    });
                }
            }
            BuilderKind::DecimoTerceiro => {
                let id = self.unique_verba_id("decimo_terceiro", &comp);
                let qtd = self.draft.quantidade.trim().to_owned();
                let titulo = if self.draft.titulo.trim().is_empty() {
                    format!("13º salário proporcional ({qtd}/12)")
                } else {
                    self.draft.titulo.trim().to_owned()
                };
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id.clone(),
                    titulo,
                    tipo: "calculada".into(),
                    base: sal,
                    divisor: "12".into(),
                    multiplicador: "1".into(),
                    quantidade: qtd,
                    pago,
                    indice: fator.clone(),
                    juros_percentual: "0".into(),
                    zerar_negativo: true,
                    inc_inss: true,
                    inc_irpf: true,
                    inc_fgts: true,
                    caracteristica: "DECIMO_TERCEIRO_SALARIO".into(),
                });
                self.ensure_fgts_base(&comp, &id, &fator);
            }
            BuilderKind::Multa477 => {
                let id = self.unique_verba_id("multa_art_477", &comp);
                let titulo = if self.draft.titulo.trim().is_empty() {
                    "Multa do art. 477, § 8º, da CLT".into()
                } else {
                    self.draft.titulo.trim().to_owned()
                };
                self.calc_rows.push(CalcRow {
                    competencia: comp,
                    verba: id,
                    titulo,
                    tipo: "informada".into(),
                    base: sal,
                    divisor: "1".into(),
                    multiplicador: "1".into(),
                    quantidade: "1".into(),
                    pago: "0".into(),
                    indice: fator,
                    juros_percentual: "0".into(),
                    zerar_negativo: true,
                    inc_inss: false,
                    inc_irpf: false,
                    inc_fgts: false,
                    caracteristica: "COMUM".into(),
                });
            }
            BuilderKind::Personalizada => {
                let titulo = if self.draft.titulo.trim().is_empty() {
                    "Verba personalizada".to_owned()
                } else {
                    self.draft.titulo.trim().to_owned()
                };
                let base_slug = slugify(&titulo);
                let id = self.unique_verba_id(&base_slug, &comp);
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id.clone(),
                    titulo,
                    tipo: self.draft.tipo.clone(),
                    base: sal,
                    divisor: if self.draft.divisor.trim().is_empty() {
                        "1".into()
                    } else {
                        self.draft.divisor.trim().to_owned()
                    },
                    multiplicador: if self.draft.multiplicador.trim().is_empty() {
                        "1".into()
                    } else {
                        self.draft.multiplicador.trim().to_owned()
                    },
                    quantidade: if self.draft.quantidade.trim().is_empty() {
                        "1".into()
                    } else {
                        self.draft.quantidade.trim().to_owned()
                    },
                    pago,
                    indice: fator.clone(),
                    juros_percentual: "0".into(),
                    zerar_negativo: self.zerar_negativo_padrao,
                    inc_inss: self.draft.inc_inss,
                    inc_irpf: self.draft.inc_irpf,
                    inc_fgts: self.draft.inc_fgts,
                    caracteristica: "COMUM".into(),
                });
                if self.draft.inc_fgts {
                    self.ensure_fgts_base(&comp, &id, &fator);
                }
            }
        }

        self.draft.ativo = None;
        self.recalc_pipeline(false);
    }

    fn unique_verba_id(&self, base: &str, comp: &str) -> String {
        let clean = if base.is_empty() { "verba" } else { base };
        if !self
            .calc_rows
            .iter()
            .any(|r| r.verba == clean && r.competencia == comp)
        {
            return clean.to_owned();
        }
        for n in 2..=99 {
            let cand = format!("{clean}_{n}");
            if !self
                .calc_rows
                .iter()
                .any(|r| r.verba == cand && r.competencia == comp)
            {
                return cand;
            }
        }
        format!("{clean}_extra")
    }

    fn ensure_fgts_base(&mut self, comp: &str, verba_id: &str, fator: &str) {
        if let Some(fg) = self.fgts_rows.iter_mut().find(|f| f.competencia == comp) {
            let ja_tem = fg.bases.split(',').any(|s| s.trim() == verba_id);
            if !ja_tem {
                if fg.bases.trim().is_empty() {
                    fg.bases = verba_id.to_owned();
                } else {
                    fg.bases.push_str(", ");
                    fg.bases.push_str(verba_id);
                }
            }
        } else {
            self.fgts_rows.push(FgtsRow {
                competencia: comp.to_owned(),
                aliquota: "8".into(),
                bases: verba_id.to_owned(),
                base_historico: "0".into(),
                depositado: "0".into(),
                indice: fator.to_owned(),
            });
        }
    }

    pub fn select_trt8_model(&mut self, id: &str) {
        self.draft.trt8_model_id = id.to_owned();
        if let Ok(r) = self
            .ctx
            .executar("tabelas", json!({"tabela": "verbas", "id": id}))
            && let Some(rec) = r["registros"].as_array().and_then(|a| a.first())
        {
            let nome = rec["SNMCOMPLETOVERBA"]
                .as_str()
                .or_else(|| rec["SNMVERBA"].as_str())
                .unwrap_or("Verba");
            self.draft.titulo = title_case_pt(nome);
            let mult = rec["RVLMULTIPLICADOR"].as_str().unwrap_or("1");
            if !mult.is_empty() && mult != "0" {
                self.draft.multiplicador = mult.to_owned();
            }
            let div = rec["RVLDIVISOR"].as_str().unwrap_or("");
            if !div.is_empty() && div != "0" {
                self.draft.divisor = div.to_owned();
            }
            self.draft.inc_inss = rec["SFLINCIDENCIAINSS"].as_str() == Some("S");
            self.draft.inc_irpf = rec["SFLINCIDENCIAIRPF"].as_str() == Some("S");
            self.draft.inc_fgts = rec["SFLINCIDENCIAFGTS"].as_str() == Some("S");
            self.draft.trt8_hint = format!("Modelo oficial #{id}: {nome}");
        }
    }

    pub fn build_calc_payload(&self) -> Value {
        let norm = |s: &str, def: &str| {
            let v = normalizar_decimal_br(s);
            if v.is_empty() { def.to_owned() } else { v }
        };
        let ocorrencias: Vec<Value> = self
            .calc_rows
            .iter()
            .map(|r| {
                let comp = normalizar_competencia_br(&r.competencia)
                    .unwrap_or_else(|| r.competencia.trim().to_owned());
                let formula = match r.tipo.as_str() {
                    "informada" => json!({"tipo": "informada", "devido": norm(&r.base, "0")}),
                    "reflexo" => json!({
                        "tipo": "reflexo",
                        "bases": r.base.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>(),
                        "divisor": norm(&r.divisor, "1"),
                        "multiplicador": norm(&r.multiplicador, "1"),
                        "quantidade": norm(&r.quantidade, "1"),
                    }),
                    _ => json!({
                        "tipo": "calculada",
                        "base": norm(&r.base, "0"),
                        "divisor": norm(&r.divisor, "1"),
                        "multiplicador": norm(&r.multiplicador, "1"),
                        "quantidade": norm(&r.quantidade, "1"),
                    }),
                };
                json!({
                    "competencia": comp,
                    "verba": r.verba.trim(),
                    "formula": formula,
                    "pago": norm(&r.pago, "0"),
                    "zerar_negativo": r.zerar_negativo,
                    "indice": norm(&r.indice, "1"),
                    "juros_percentual": norm(&r.juros_percentual, "0"),
                })
            })
            .collect();

        let fgts: Vec<Value> = self
            .fgts_rows
            .iter()
            .map(|f| {
                let comp = normalizar_competencia_br(&f.competencia)
                    .unwrap_or_else(|| f.competencia.trim().to_owned());
                json!({
                    "competencia": comp,
                    "aliquota": f.aliquota.trim(),
                    "bases": f.bases.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>(),
                    "base_historico": norm(&f.base_historico, "0"),
                    "depositado": norm(&f.depositado, "0"),
                    "indice": norm(&f.indice, "1"),
                })
            })
            .collect();

        json!({"ocorrencias": ocorrencias, "fgts": fgts})
    }

    /// Recalcula verbas → encargos automáticos (INSS/IRPF/patronal) → fechamento → conformidade.
    pub fn recalc_pipeline(&mut self, silent: bool) {
        if self.calc_rows.is_empty() {
            self.last_calc = None;
            self.err_calc = None;
            self.fec_princ = "0.00".into();
            self.fec_fgts = "0.00".into();
            if self.enc_auto {
                self.fec_inss_rec = "0.00".into();
                self.fec_inss_pat = "0.00".into();
                self.fec_irpf = "0.00".into();
            }
            self.run_fechamento(true);
            return;
        }
        let payload = self.build_calc_payload();
        match self.ctx.executar("calcular", payload) {
            Ok(r) => {
                if let Some(p) = r["principal"]["com_juros"].as_str() {
                    self.fec_princ = p.to_owned();
                }
                if let Some(f) = r["fgts"]["corrigido"].as_str() {
                    self.fec_fgts = f.to_owned();
                }
                self.last_calc = Some(r);
                self.err_calc = None;
                if self.enc_auto {
                    self.sync_auto_encargos();
                }
                self.run_fechamento(true);
                if !silent {
                    let liq = self
                        .last_fechamento
                        .as_ref()
                        .and_then(|f| f["resumo"]["liquido_reclamante"].as_str())
                        .map(format_brl)
                        .unwrap_or_default();
                    self.notify(
                        format!("Cálculo atualizado. Líquido do reclamante: {liq}"),
                        false,
                    );
                }
            }
            Err(e) => {
                self.err_calc = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
            }
        }
    }

    /// Apura automaticamente INSS do empregado, IRPF e cota patronal com aritmética decimal
    /// exata (`BigDecimal`), separando 13º salário conforme a Súmula 368 do TST.
    pub fn sync_auto_encargos(&mut self) {
        let Some(calc) = &self.last_calc else {
            return;
        };
        let Some(ocorrs) = calc["ocorrencias"].as_array() else {
            return;
        };
        let parse_d = |s: &str| s.trim().parse::<D>().unwrap_or_else(|_| D::zero());
        let mut por_mes_inss: BTreeMap<(String, bool), D> = BTreeMap::new();
        let mut por_mes_irpf: BTreeMap<(String, bool), D> = BTreeMap::new();
        let mut por_mes_pat_corr: BTreeMap<String, D> = BTreeMap::new();

        for (row, res) in self.calc_rows.iter().zip(ocorrs.iter()) {
            let dif = parse_d(res["diferenca"].as_str().unwrap_or("0"));
            let corr = parse_d(res["corrigido"].as_str().unwrap_or("0"));
            let eh_13 = row.caracteristica == "DECIMO_TERCEIRO_SALARIO";
            let comp = normalizar_competencia_br(&row.competencia)
                .unwrap_or_else(|| row.competencia.trim().to_owned());
            if row.inc_inss && dif > D::zero() {
                *por_mes_inss.entry((comp.clone(), eh_13)).or_default() += &dif;
                *por_mes_pat_corr.entry(comp.clone()).or_default() += &corr;
            }
            if row.inc_irpf && dif > D::zero() {
                *por_mes_irpf.entry((comp, eh_13)).or_default() += &dif;
            }
        }

        let mut total_inss = D::zero();
        let mut total_irpf = D::zero();
        let mut ultimo_enc: Option<Value> = None;

        let mut chaves: Vec<(String, bool)> = por_mes_inss
            .keys()
            .chain(por_mes_irpf.keys())
            .cloned()
            .collect();
        chaves.sort();
        chaves.dedup();

        let deps = self.enc_deps.trim().parse::<u16>().unwrap_or(0);
        for k in &chaves {
            let b_inss = por_mes_inss
                .get(k)
                .map(|d| reais(&centavos(d)))
                .unwrap_or_else(|| "0.00".into());
            let b_irpf = por_mes_irpf
                .get(k)
                .map(|d| reais(&centavos(d)))
                .unwrap_or_else(|| "0.00".into());
            let comp = if k.0.len() == 7 {
                k.0.as_str()
            } else {
                self.enc_comp.as_str()
            };
            let eh_13_excl = k.1 && self.enc_trib_excl_13;
            let mut payload = json!({
                "competencia": comp,
                "base_inss": b_inss,
                "bruto_irpf": if eh_13_excl { "0.00".into() } else { b_irpf.clone() },
                "juros_mora": "0.00",
                "incluir_juros_no_irpf": self.enc_inc_juros,
                "deduzir_inss": self.enc_deduz_inss,
                "dependentes": deps,
                "aposentado_maior_65": self.enc_apos_65,
                "outras_deducoes": "0.00",
                "meses_rra": 1,
            });
            if eh_13_excl {
                payload["bruto_decimo_terceiro"] = json!(b_irpf);
            }
            // Súmula 368, III, TST: nas competências mensais normais, deduz o INSS já retido
            // sobre salários pagos do Histórico Salarial (respeitando faixa marginal e teto RGPS).
            if !k.1
                && let Some(sal_pago) = self.salario_historico_mes(comp, true, false)
                && parse_d(&sal_pago) > D::zero()
            {
                payload["salario_pago_inss"] = json!(sal_pago);
            }
            if let Ok(r) = self.ctx.executar("encargos", payload) {
                let inss_mes = parse_d(r["inss"]["contribuicao"].as_str().unwrap_or("0"));
                total_inss += &inss_mes;
                if eh_13_excl {
                    // Recalcula tributação exclusiva do 13º deduzindo o INSS do próprio 13º se habilitado
                    if self.enc_deduz_inss && inss_mes > D::zero() {
                        let p13 = json!({
                            "competencia": comp,
                            "base_inss": "0.00",
                            "bruto_irpf": "0.00",
                            "deduzir_inss": false,
                            "dependentes": deps,
                            "aposentado_maior_65": self.enc_apos_65,
                            "bruto_decimo_terceiro": b_irpf,
                            "inss_decimo_terceiro": reais(&inss_mes),
                        });
                        if let Ok(r13) = self.ctx.executar("encargos", p13) {
                            total_irpf += parse_d(
                                r13["irpf_decimo_terceiro_exclusivo"]["devido"]
                                    .as_str()
                                    .unwrap_or("0"),
                            );
                        }
                    } else {
                        total_irpf += parse_d(
                            r["irpf_decimo_terceiro_exclusivo"]["devido"]
                                .as_str()
                                .unwrap_or("0"),
                        );
                    }
                } else {
                    total_irpf += parse_d(r["irpf"]["devido"].as_str().unwrap_or("0"));
                }
                ultimo_enc = Some(r);
            }
        }

        // Apuração patronal competência a competência (Simples Nacional, Desoneração/CPRB,
        // alíquotas por período, salários pagos e SELIC/multa da Lei 11.941/2009).
        let cfg_pat = self.config_inss_patronal();
        let mut itens_pat: Vec<CompetenciaInssPatronal> = Vec::new();
        for (comp, base_corr) in &por_mes_pat_corr {
            if comp.len() != 7 {
                continue;
            }
            let base_pago = if cfg_pat.apurar_sobre_salarios_pagos {
                self.salario_historico_mes(comp, true, false)
                    .unwrap_or_else(|| "0.00".into())
            } else {
                "0.00".into()
            };
            itens_pat.push(CompetenciaInssPatronal {
                competencia: comp.clone(),
                base_salarios_devidos: reais(&centavos(base_corr)),
                base_salarios_pagos: base_pago,
            });
        }
        let pat_val = if let Ok(pacote) = self.ctx.pacote_tabelas()
            && !itens_pat.is_empty()
            && let Ok(res_pat) =
                encargos::apurar_inss_patronal_por_competencias(&cfg_pat, &itens_pat, pacote)
        {
            let tot = res_pat.total_patronal_com_encargos();
            self.last_inss_patronal = Some(res_pat.to_json());
            tot
        } else {
            self.last_inss_patronal = None;
            let base_pat_corr: D = por_mes_pat_corr.values().cloned().sum();
            let pct_pat = normalizar_decimal_br(&self.inss_pat_pct)
                .parse::<D>()
                .unwrap_or_else(|_| D::from(23))
                .max(D::zero())
                .min(D::from(50));
            centavos(&contexto(&base_pat_corr * &pct_pat / 100))
        };

        self.fec_inss_rec = reais(&centavos(&total_inss));
        self.fec_irpf = reais(&centavos(&total_irpf));
        self.fec_inss_pat = reais(&pat_val);
        if let Some(u) = ultimo_enc {
            self.last_encargos = Some(u);
            self.err_encargos = None;
        }
        if let Some((comp, _)) = chaves.last() {
            self.enc_comp = comp.clone();
            let b_i = por_mes_inss.values().fold(D::zero(), |acc, x| acc + x);
            let b_r = por_mes_irpf.values().fold(D::zero(), |acc, x| acc + x);
            self.enc_inss = reais(&centavos(&b_i));
            self.enc_irpf = reais(&centavos(&b_r));
        }
    }

    pub fn run_he(&mut self, silent: bool) {
        let feriados: Vec<&str> = self
            .he_feriados
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let meses: Vec<Value> = self
            .he_meses
            .iter()
            .map(|m| {
                let mut o = json!({
                    "competencia": m.competencia.trim(),
                    "horas": if m.horas.trim().is_empty() { "0" } else { m.horas.trim() },
                });
                if !m.salario.trim().is_empty() {
                    o["salario"] = json!(m.salario.trim());
                }
                if !m.pago.trim().is_empty() && m.pago.trim() != "0" {
                    o["pago"] = json!(m.pago.trim());
                }
                if self.he_dsr && !m.repouso_pago.trim().is_empty() {
                    o["repouso_pago"] = json!(m.repouso_pago.trim());
                }
                if !m.indice.trim().is_empty() && m.indice.trim() != "1" {
                    o["indice"] = json!(m.indice.trim());
                }
                if !m.juros_percentual.trim().is_empty() && m.juros_percentual.trim() != "0" {
                    o["juros_percentual"] = json!(m.juros_percentual.trim());
                }
                o
            })
            .collect();

        let payload = json!({
            "inicio": self.he_inicio.trim(),
            "fim": self.he_fim.trim(),
            "salario": self.he_salario.trim(),
            "divisor": self.he_divisor.trim(),
            "adicional_percentual": self.he_adicional.trim(),
            "sabado_util": self.he_sabado,
            "feriados": feriados,
            "reflexo_repouso": self.he_dsr,
            "regra_oj_394": self.he_oj394,
            "abatimento_global": self.he_global_oj415,
            "aliquota_fgts": if self.he_fgts.is_empty() { Value::Null } else { json!(self.he_fgts) },
            "zerar_negativo": self.he_zerar,
            "meses": meses,
        });

        match self.ctx.executar("horas_extras", payload) {
            Ok(r) => {
                let tot = r["principal"]["com_juros"]
                    .as_str()
                    .map(format_brl)
                    .unwrap_or_default();
                self.last_he = Some(r);
                self.err_he = None;
                if !silent {
                    self.notify(format!("Horas extras simuladas: {tot}"), false);
                }
            }
            Err(e) => {
                self.err_he = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
            }
        }
    }

    /// Incorpora as ocorrências simuladas de horas extras (+ DSR) diretamente nas verbas do cálculo.
    pub fn apply_he_to_calc(&mut self) {
        let Some(res) = self.last_he.clone() else {
            self.notify("Execute a simulação de horas extras primeiro.", true);
            return;
        };
        let mut n = 0;
        if let Some(arr) = res["ocorrencias"].as_array() {
            for o in arr {
                let comp = o["competencia"].as_str().unwrap_or("2026-01").to_owned();
                let raw_v = o["verba"].as_str().unwrap_or("horas_extras");
                let eh_dsr = raw_v.contains("repouso");
                let titulo = if eh_dsr {
                    format!("DSR sobre horas extras ({comp})")
                } else {
                    format!("Horas extras {}% ({comp})", self.he_adicional)
                };
                let id = self.unique_verba_id(raw_v, &comp);
                let fator = o["indice"].as_str().unwrap_or("1").to_owned();
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id.clone(),
                    titulo,
                    tipo: "informada".into(),
                    base: o["devido"].as_str().unwrap_or("0").to_owned(),
                    divisor: "1".into(),
                    multiplicador: "1".into(),
                    quantidade: "1".into(),
                    pago: o["pago"].as_str().unwrap_or("0").to_owned(),
                    indice: fator.clone(),
                    juros_percentual: o["juros_percentual"].as_str().unwrap_or("0").to_owned(),
                    zerar_negativo: self.he_zerar,
                    inc_inss: true,
                    inc_irpf: true,
                    inc_fgts: !self.he_fgts.is_empty(),
                    caracteristica: "COMUM".into(),
                });
                if !self.he_fgts.is_empty() {
                    self.ensure_fgts_base(&comp, &id, &fator);
                }
                n += 1;
            }
        }
        self.verba_modo = VerbaModo::Guiado;
        self.recalc_pipeline(true);
        self.notify(
            format!("{n} lançamento(s) de horas extras adicionados ao cálculo."),
            false,
        );
    }

    pub fn generate_he_months(&mut self) {
        let ini = self.he_inicio.get(..7).unwrap_or("2026-01");
        let fim = self.he_fim.get(..7).unwrap_or("2026-03");
        let meses = month_range(ini, fim);
        if meses.is_empty() {
            self.notify("Informe datas válidas em AAAA-MM-DD.", true);
            return;
        }
        self.he_meses = meses
            .into_iter()
            .map(|comp| {
                let ind = self
                    .fatores_cache
                    .get(&comp)
                    .cloned()
                    .unwrap_or_else(|| "1".into());
                HeMonthRow {
                    competencia: comp,
                    horas: "10".into(),
                    salario: String::new(),
                    pago: "0".into(),
                    repouso_pago: String::new(),
                    indice: ind,
                    juros_percentual: "0".into(),
                }
            })
            .collect();
        self.notify(
            format!("{} mês(es) preparados.", self.he_meses.len()),
            false,
        );
    }

    // =========================================================================
    // HISTÓRICO SALARIAL (Evolução remuneratória -> Bases, FGTS e INSS Súmula 368)
    // =========================================================================

    /// Soma todas as faixas ativas do Histórico Salarial na competência `AAAA-MM`.
    pub fn salario_historico_mes(
        &self,
        comp: &str,
        somente_inss: bool,
        somente_fgts: bool,
    ) -> Option<String> {
        let m = normalizar_competencia_br(comp).unwrap_or_else(|| comp.trim().to_owned());
        if m.len() != 7 || self.historico_salarial.is_empty() {
            return None;
        }
        let mut soma = D::zero();
        let mut achou = false;
        for f in &self.historico_salarial {
            if somente_inss && !f.incide_inss {
                continue;
            }
            if somente_fgts && !f.incide_fgts {
                continue;
            }
            if m.as_str() >= f.inicio.as_str()
                && m.as_str() <= f.fim.as_str()
                && let Ok(v) = normalizar_decimal_br(&f.valor).parse::<D>()
            {
                soma += v;
                achou = true;
            }
        }
        achou.then(|| reais(&centavos(&soma)))
    }

    pub fn add_historico_faixa(&mut self) {
        let Some(ini) = normalizar_competencia_br(&self.hist_inicio) else {
            self.notify(
                "Informe o mês inicial do histórico em AAAA-MM ou MM/AAAA.",
                true,
            );
            return;
        };
        let Some(fim) = normalizar_competencia_br(&self.hist_fim) else {
            self.notify(
                "Informe o mês final do histórico em AAAA-MM ou MM/AAAA.",
                true,
            );
            return;
        };
        if fim < ini {
            self.notify(
                "Mês final do histórico deve ser igual ou posterior ao inicial.",
                true,
            );
            return;
        }
        let Ok(val) = normalizar_decimal_br(&self.hist_valor).parse::<D>() else {
            self.notify("Informe um valor salarial válido (ex.: 3.200,00).", true);
            return;
        };
        if val <= D::zero() {
            self.notify("O valor salarial deve ser maior que zero.", true);
            return;
        }
        let desc = if self.hist_desc.trim().is_empty() {
            "Salário Base".to_owned()
        } else {
            self.hist_desc.trim().to_owned()
        };
        self.push_undo("Adicionar faixa salarial");
        self.historico_salarial.push(HistoricoSalarialImportado {
            inicio: ini,
            fim,
            descricao: desc,
            valor: reais(&centavos(&val)),
            incide_inss: self.hist_inss,
            incide_fgts: self.hist_fgts,
        });
        self.historico_salarial.sort_by(|a, b| {
            (&a.inicio, &a.fim, &a.descricao).cmp(&(&b.inicio, &b.fim, &b.descricao))
        });
        self.recalc_pipeline(true);
        self.notify("Faixa salarial adicionada ao Histórico Salarial.", false);
    }

    pub fn remove_historico_faixa(&mut self, idx: usize) {
        if idx >= self.historico_salarial.len() {
            return;
        }
        self.push_undo("Remover faixa salarial");
        self.historico_salarial.remove(idx);
        self.recalc_pipeline(true);
    }

    pub fn fill_historico_com_salario_atual(&mut self) {
        let ini = normalizar_data_br(&self.admissao)
            .get(..7)
            .unwrap_or("2025-01")
            .to_owned();
        let fim_src = if self.demissao.trim().is_empty() {
            &self.ajuizamento
        } else {
            &self.demissao
        };
        let fim = normalizar_data_br(fim_src)
            .get(..7)
            .unwrap_or(&ini)
            .to_owned();
        let Ok(val) = normalizar_decimal_br(&self.salario_mensal).parse::<D>() else {
            self.notify(
                "Informe um salário mensal válido antes de preencher o histórico.",
                true,
            );
            return;
        };
        if val <= D::zero() {
            self.notify("Informe um salário mensal maior que zero.", true);
            return;
        }
        self.push_undo("Preencher histórico salarial");
        self.historico_salarial.push(HistoricoSalarialImportado {
            inicio: ini,
            fim,
            descricao: "Salário Base".into(),
            valor: reais(&centavos(&val)),
            incide_inss: true,
            incide_fgts: true,
        });
        self.recalc_pipeline(true);
        self.notify(
            "Histórico preenchido com o salário atual do contrato.",
            false,
        );
    }

    /// Cola holerites do Excel/CSV no formato `AAAA-MM;Valor` ou `MM/AAAA;Descrição;Valor`.
    pub fn import_historico_csv(&mut self) {
        let mut novas: Vec<HistoricoSalarialImportado> = Vec::new();
        for linha in self.hist_csv.lines() {
            let l = linha.trim();
            if l.is_empty() {
                continue;
            }
            let cols: Vec<&str> = if l.contains('\t') {
                l.split('\t').map(str::trim).collect()
            } else if l.contains(';') {
                l.split(';').map(str::trim).collect()
            } else {
                l.split(',').map(str::trim).collect()
            };
            if cols.len() < 2 {
                continue;
            }
            let Some(m1) = normalizar_competencia_br(cols[0]) else {
                continue;
            };
            let (m2, desc, val_s) = if cols.len() >= 4
                && let Some(m_end) = normalizar_competencia_br(cols[1])
            {
                (m_end, cols[2].to_owned(), cols[3])
            } else if cols.len() >= 3 {
                (m1.clone(), cols[1].to_owned(), cols[2])
            } else {
                (m1.clone(), "Salário Base".to_owned(), cols[1])
            };
            let Ok(val) = normalizar_decimal_br(val_s).parse::<D>() else {
                continue;
            };
            if val <= D::zero() {
                continue;
            }
            novas.push(HistoricoSalarialImportado {
                inicio: m1,
                fim: m2,
                descricao: if desc.trim().is_empty() {
                    "Salário Base".into()
                } else {
                    desc
                },
                valor: reais(&centavos(&val)),
                incide_inss: true,
                incide_fgts: true,
            });
        }
        if novas.is_empty() {
            self.notify(
                "Nenhuma linha válida. Use: AAAA-MM;Valor ou MM/AAAA;Descrição;Valor",
                true,
            );
            return;
        }
        let n = novas.len();
        self.push_undo("Colar histórico salarial");
        self.historico_salarial.extend(novas);
        self.historico_salarial.sort_by(|a, b| {
            (&a.inicio, &a.fim, &a.descricao).cmp(&(&b.inicio, &b.fim, &b.descricao))
        });
        self.hist_csv.clear();
        self.show_hist_csv = false;
        self.recalc_pipeline(true);
        self.notify(
            format!("{n} faixa(s) importada(s) no Histórico Salarial."),
            false,
        );
    }

    /// Gera ou atualiza competências mensais de FGTS a partir do Histórico Salarial.
    pub fn gerar_fgts_do_historico(&mut self) {
        if self.historico_salarial.is_empty() {
            self.notify(
                "Adicione ao menos uma faixa ao Histórico Salarial primeiro.",
                true,
            );
            return;
        }
        let ini = self
            .historico_salarial
            .iter()
            .map(|h| h.inicio.as_str())
            .min()
            .unwrap_or("2025-01")
            .to_owned();
        let fim = self
            .historico_salarial
            .iter()
            .map(|h| h.fim.as_str())
            .max()
            .unwrap_or(&ini)
            .to_owned();
        let meses = month_range(&ini, &fim);
        let mut count = 0usize;
        self.push_undo("Gerar FGTS do histórico salarial");
        for m in meses {
            let Some(val) = self.salario_historico_mes(&m, false, true) else {
                continue;
            };
            if val.parse::<D>().map(|d| d <= D::zero()).unwrap_or(true) {
                continue;
            }
            let fator = self
                .fatores_cache
                .get(&m)
                .cloned()
                .unwrap_or_else(|| "1".into());
            if let Some(fg) = self.fgts_rows.iter_mut().find(|f| f.competencia == m) {
                fg.base_historico = val;
            } else {
                self.fgts_rows.push(FgtsRow {
                    competencia: m,
                    aliquota: "8".into(),
                    bases: String::new(),
                    base_historico: val,
                    depositado: "0".into(),
                    indice: fator,
                });
            }
            count += 1;
        }
        self.fgts_rows
            .sort_by(|a, b| a.competencia.cmp(&b.competencia));
        self.recalc_pipeline(true);
        self.notify(
            format!("FGTS atualizado para {count} mês(es) do Histórico Salarial."),
            false,
        );
    }

    // =========================================================================
    // CARTÃO DE PONTO / APURAÇÃO DE JORNADA
    // =========================================================================

    pub fn load_jornada_csv_sample(&mut self) {
        self.jornada.modo = JornadaModo::ImportarCsv;
        self.jornada.inicio = "2026-01-05".into();
        self.jornada.fim = "2026-01-09".into();
        self.jornada.csv_texto = "\
Data;E1;S1;E2;S2
05/01/2026;08:00;12:00;12:30;19:00
06/01/2026;08:02;12:00;12:30;18:45
07/01/2026;08:00;12:00;13:00;19:30
08/01/2026;07:58;12:00;12:30;18:30
09/01/2026;08:00;12:00;12:30;18:00"
            .into();
    }

    pub fn aplicar_preset_jornada(&mut self, preset: &str) {
        match preset {
            "clt_44" => {
                self.jornada.escala = EscalaJornada::SegundaASabado;
                self.jornada.limite_diario_min = "08:00".into();
                self.jornada.limite_semanal_opcao = LimiteSemanalOpcao::Horas44Anterior;
                self.jornada.limite_semanal_min = "44:00".into();
                self.jornada.divisor_verbas = "220".into();
                self.jornada.e1 = "08:00".into();
                self.jornada.s1 = "12:00".into();
                self.jornada.e2 = "13:00".into();
                self.jornada.s2 = "17:00".into();
                self.jornada.sab_diferente = true;
                self.jornada.sab_e1 = "08:00".into();
                self.jornada.sab_s1 = "12:00".into();
            }
            "comp_seg_sex" => {
                self.jornada.escala = EscalaJornada::SegundaASexta;
                self.jornada.limite_diario_min = "08:48".into();
                self.jornada.limite_semanal_opcao = LimiteSemanalOpcao::Horas44Anterior;
                self.jornada.limite_semanal_min = "44:00".into();
                self.jornada.divisor_verbas = "220".into();
                self.jornada.e1 = "08:00".into();
                self.jornada.s1 = "12:00".into();
                self.jornada.e2 = "13:00".into();
                self.jornada.s2 = "17:48".into();
                self.jornada.sab_diferente = false;
            }
            "he_sentenca" => {
                self.jornada.escala = EscalaJornada::SegundaASexta;
                self.jornada.limite_diario_min = "08:00".into();
                self.jornada.limite_semanal_opcao = LimiteSemanalOpcao::Horas44Anterior;
                self.jornada.limite_semanal_min = "44:00".into();
                self.jornada.divisor_verbas = "220".into();
                self.jornada.e1 = "08:00".into();
                self.jornada.s1 = "12:00".into();
                self.jornada.e2 = "12:30".into();
                self.jornada.s2 = "18:30".into();
                self.jornada.sab_diferente = false;
            }
            "turnos_36" => {
                self.jornada.escala = EscalaJornada::SegundaASabado;
                self.jornada.limite_diario_min = "06:00".into();
                self.jornada.limite_semanal_opcao = LimiteSemanalOpcao::Horas36;
                self.jornada.limite_semanal_min = "36:00".into();
                self.jornada.divisor_verbas = "180".into();
                self.jornada.e1 = "07:00".into();
                self.jornada.s1 = "13:00".into();
                self.jornada.e2.clear();
                self.jornada.s2.clear();
                self.jornada.sab_diferente = false;
            }
            "comercio_720" => {
                self.jornada.escala = EscalaJornada::SegundaASabado;
                self.jornada.limite_diario_min = "07:20".into();
                self.jornada.limite_semanal_opcao = LimiteSemanalOpcao::Horas44Anterior;
                self.jornada.limite_semanal_min = "44:00".into();
                self.jornada.divisor_verbas = "220".into();
                self.jornada.e1 = "08:00".into();
                self.jornada.s1 = "12:00".into();
                self.jornada.e2 = "13:20".into();
                self.jornada.s2 = "16:40".into();
                self.jornada.sab_diferente = false;
            }
            "escala_12x36" => {
                self.jornada.escala = EscalaJornada::Escala12x36;
                self.jornada.limite_diario_min = "12:00".into();
                self.jornada.limite_semanal_opcao = LimiteSemanalOpcao::SemLimiteSemanal;
                self.jornada.limite_semanal_min = "00:00".into();
                self.jornada.divisor_verbas = "220".into();
                self.jornada.e1 = "07:00".into();
                self.jornada.s1 = "12:00".into();
                self.jornada.e2 = "13:00".into();
                self.jornada.s2 = "19:00".into();
                self.jornada.sab_diferente = false;
            }
            _ => {}
        }
        self.confirmar_manter_limite_semanal(false);
        if self.jornada.modo == JornadaModo::PlanilhaManual {
            self.gerar_grade_jornada(true, false);
        } else {
            self.run_jornada(false);
        }
    }

    /// Retorna o par `(inicio, fim)` em `AAAA-MM-DD` usado para analisar o limite semanal de jornada.
    pub fn periodo_referencia_limite_semanal(
        &self,
        usar_datas_contrato: bool,
    ) -> Option<(String, String)> {
        let par_contrato = || {
            let adm = normalizar_data_br(&self.admissao);
            let dem_raw = normalizar_data_br(&self.demissao);
            let fim = if dem_raw.len() == 10 {
                dem_raw
            } else {
                normalizar_data_br(&self.data_liquidacao)
            };
            if adm.len() == 10 && fim.len() == 10 {
                Some((adm, fim))
            } else {
                None
            }
        };
        if usar_datas_contrato {
            par_contrato()
        } else {
            let ji = normalizar_data_br(&self.jornada.inicio);
            let jf = normalizar_data_br(&self.jornada.fim);
            if ji.len() == 10 && jf.len() == 10 {
                Some((ji, jf))
            } else {
                par_contrato()
            }
        }
    }

    /// Analisa as datas do contrato (ou do cartão de ponto) para sugerir o limite semanal vigente
    /// e detectar se o período atravessa uma mudança legislativa (16/12/2026 ou 16/12/2027).
    pub fn analisar_limite_semanal(
        &self,
        usar_datas_contrato: bool,
    ) -> Option<AnaliseLimiteSemanal> {
        let (ini, fim) = self.periodo_referencia_limite_semanal(usar_datas_contrato)?;
        analisar_limite_semanal_datas(&ini, &fim)
    }

    /// Indica se o usuário já confirmou explicitamente o limite semanal para as datas atuais.
    /// Quando o contrato ou o período apurado muda para outro regime ou atravessa marco legislativo
    /// fora do intervalo já confirmado, a confirmação volta a ser exigida sem sobrescrever
    /// automaticamente a escolha anterior, o limite diário ou o divisor salarial.
    pub fn limite_semanal_confirmado_para(&self, usar_datas_contrato: bool) -> bool {
        if !self.jornada.limite_semanal_confirmado {
            return false;
        }
        match (
            &self.jornada.limite_semanal_chave_confirmada,
            self.periodo_referencia_limite_semanal(usar_datas_contrato),
        ) {
            (Some(confirmada), Some(atual)) => {
                if *confirmada == atual {
                    return true;
                }
                // Subperíodo contido dentro do intervalo já confirmado mantém a confirmação
                // (ex.: usuário confirmou o contrato inteiro e abriu 1 mês no cartão de ponto),
                // desde que não cruze mudança legislativa sem faixas definidas.
                if atual.0 >= confirmada.0 && atual.1 <= confirmada.1 {
                    let cruza_sem_faixas = analisar_limite_semanal_datas(&atual.0, &atual.1)
                        .is_some_and(|a| {
                            a.atravessa_mudanca
                                && self.jornada.limites_semanais_por_periodo.is_empty()
                        });
                    return !cruza_sem_faixas;
                }
                false
            }
            (Some(_), None) => true,
            _ => false,
        }
    }

    /// Resolve o limite semanal efetivo em minutos (`0` = sem limite semanal).
    pub fn limite_semanal_minutos_efetivo(&self) -> u32 {
        match self.jornada.limite_semanal_opcao.minutos_fixos() {
            Some(m) => m,
            None => parse_duracao_minutos(&self.jornada.limite_semanal_min).unwrap_or(2640),
        }
    }

    /// Aplica uma opção escolhida no menu "Limite semanal de jornada" e confirma para as datas atuais.
    /// Mantém `limite_diario_min`, `carga_horaria` e `divisor_verbas` estritamente independentes.
    pub fn selecionar_limite_semanal_opcao(
        &mut self,
        opt: LimiteSemanalOpcao,
        usar_datas_contrato: bool,
    ) {
        self.jornada.limite_semanal_opcao = opt;
        if let Some(hhmm) = opt.hhmm_padrao() {
            self.jornada.limite_semanal_min = hhmm.to_owned();
        }
        self.jornada.limite_semanal_confirmado = true;
        self.jornada.limite_semanal_chave_confirmada =
            self.periodo_referencia_limite_semanal(usar_datas_contrato);
        self.err_jornada = None;
    }

    /// Confirma a opção sugerida pelas datas do contrato/período (sem alterar limite diário nem divisor).
    pub fn confirmar_sugestao_limite_semanal(&mut self, usar_datas_contrato: bool) {
        if let Some(an) = self.analisar_limite_semanal(usar_datas_contrato) {
            self.selecionar_limite_semanal_opcao(an.opcao_sugerida, usar_datas_contrato);
            self.notify(
                format!(
                    "Limite semanal confirmado: {} (limite diário e divisor mantidos independentes).",
                    an.opcao_sugerida.rotulo_curto()
                ),
                false,
            );
        } else {
            self.confirmar_manter_limite_semanal(usar_datas_contrato);
        }
    }

    /// Preenche automaticamente os limites semanais por período conforme as datas de transição legislativa
    /// (16/12/2026 e 16/12/2027), mantendo limite diário e divisor salarial independentes.
    pub fn aplicar_limites_semanais_por_periodo_sugeridos(&mut self, usar_datas_contrato: bool) {
        let Some(an) = self.analisar_limite_semanal(usar_datas_contrato) else {
            self.notify(
                "Informe datas válidas antes de gerar limites por período.",
                true,
            );
            return;
        };
        self.jornada.limites_semanais_por_periodo = an.faixas_sugeridas;
        self.jornada.mostrar_limites_por_periodo = true;
        self.jornada.limite_semanal_confirmado = true;
        self.jornada.limite_semanal_chave_confirmada =
            self.periodo_referencia_limite_semanal(usar_datas_contrato);
        self.err_jornada = None;
        self.notify(
            format!(
                "Aplicadas {} faixas de limite semanal por período (limite diário e divisor inalterados).",
                self.jornada.limites_semanais_por_periodo.len()
            ),
            false,
        );
    }

    /// Confirma a manutenção do limite semanal atualmente selecionado para as datas vigentes.
    pub fn confirmar_manter_limite_semanal(&mut self, usar_datas_contrato: bool) {
        self.jornada.limite_semanal_confirmado = true;
        self.jornada.limite_semanal_chave_confirmada =
            self.periodo_referencia_limite_semanal(usar_datas_contrato);
        self.err_jornada = None;
    }

    /// Adiciona manualmente uma faixa de limite semanal por período (ex.: sentença ou regime especial).
    pub fn adicionar_limite_semanal_periodo(&mut self, usar_datas_contrato: bool) {
        let ini = normalizar_data_br(&self.jornada.novo_lim_sem_ini);
        let fim = normalizar_data_br(&self.jornada.novo_lim_sem_fim);
        let (Ok(d1), Ok(d2)) = (
            NaiveDate::parse_from_str(&ini, "%Y-%m-%d"),
            NaiveDate::parse_from_str(&fim, "%Y-%m-%d"),
        ) else {
            self.notify(
                "Informe início e fim válidos (DD/MM/AAAA ou AAAA-MM-DD).",
                true,
            );
            return;
        };
        if d2 < d1 {
            self.notify(
                "A data final do período deve ser igual ou posterior à inicial.",
                true,
            );
            return;
        }
        let Some(mins) = parse_duracao_minutos(&self.jornada.novo_lim_sem_horas) else {
            self.notify(
                "Informe o limite semanal em HH:MM ou horas (ex.: 42:00, 40h ou 00:00).",
                true,
            );
            return;
        };
        self.jornada
            .limites_semanais_por_periodo
            .push(ExcecaoLimiteSemanal {
                inicio: ini,
                fim,
                limite_semanal_minutos: mins,
            });
        self.jornada
            .limites_semanais_por_periodo
            .sort_by(|a, b| a.inicio.cmp(&b.inicio));
        self.jornada.mostrar_limites_por_periodo = true;
        self.confirmar_manter_limite_semanal(usar_datas_contrato);
        self.notify(
            format!(
                "Faixa semanal adicionada ({}).",
                if mins == 0 {
                    "Sem limite semanal".to_owned()
                } else {
                    formatar_minutos_hhmm(mins)
                }
            ),
            false,
        );
    }

    fn dia_trabalhado_padrao(&self, d: NaiveDate, ini: NaiveDate) -> bool {
        let wd = d.weekday().number_from_monday() as usize; // 1..=7
        match self.jornada.escala {
            EscalaJornada::SegundaASexta => (1..=5).contains(&wd),
            EscalaJornada::SegundaASabado => (1..=6).contains(&wd),
            EscalaJornada::Escala12x36 => (d - ini).num_days() % 2 == 0,
            EscalaJornada::Personalizada => self.jornada.dias_custom[wd - 1],
        }
    }

    fn preencher_batidas_padrao_linha(&self, row: &mut DiaCartaoRow, d: NaiveDate) {
        let eh_sab = d.weekday() == Weekday::Sat;
        if eh_sab && self.jornada.sab_diferente {
            row.e1 = normalizar_hhmm(&self.jornada.sab_e1)
                .unwrap_or_else(|| self.jornada.sab_e1.trim().to_owned());
            row.s1 = normalizar_hhmm(&self.jornada.sab_s1)
                .unwrap_or_else(|| self.jornada.sab_s1.trim().to_owned());
            row.e2.clear();
            row.s2.clear();
            row.e3.clear();
            row.s3.clear();
        } else {
            row.e1 = normalizar_hhmm(&self.jornada.e1)
                .unwrap_or_else(|| self.jornada.e1.trim().to_owned());
            row.s1 = normalizar_hhmm(&self.jornada.s1)
                .unwrap_or_else(|| self.jornada.s1.trim().to_owned());
            row.e2 = normalizar_hhmm(&self.jornada.e2)
                .unwrap_or_else(|| self.jornada.e2.trim().to_owned());
            row.s2 = normalizar_hhmm(&self.jornada.s2)
                .unwrap_or_else(|| self.jornada.s2.trim().to_owned());
            row.e3 = normalizar_hhmm(&self.jornada.e3)
                .unwrap_or_else(|| self.jornada.e3.trim().to_owned());
            row.s3 = normalizar_hhmm(&self.jornada.s3)
                .unwrap_or_else(|| self.jornada.s3.trim().to_owned());
        }
    }

    /// Gera a grade calendário completa (dia a dia) do período configurado, marcando
    /// automaticamente domingos (DSR), feriados oficiais (`TBFERIADO`) e faltas do contrato.
    pub fn gerar_grade_jornada(&mut self, preencher_padrao: bool, silent: bool) {
        let ini_s = normalizar_data_br(&self.jornada.inicio);
        let fim_s = normalizar_data_br(&self.jornada.fim);
        self.jornada.inicio = ini_s.clone();
        self.jornada.fim = fim_s.clone();
        let (Ok(ini), Ok(fim)) = (
            NaiveDate::parse_from_str(&ini_s, "%Y-%m-%d"),
            NaiveDate::parse_from_str(&fim_s, "%Y-%m-%d"),
        ) else {
            if !silent {
                self.notify(
                    "Informe datas válidas (AAAA-MM-DD ou DD/MM/AAAA) para gerar a planilha.",
                    true,
                );
            }
            return;
        };
        if fim < ini || (fim - ini).num_days() > 3660 {
            if !silent {
                self.notify("Período inválido ou superior a 10 anos.", true);
            }
            return;
        }

        let mut feriados_map: BTreeMap<NaiveDate, String> = BTreeMap::new();
        for f in self.feriados_csv.split(',').map(normalizar_data_br) {
            if let Ok(d) = NaiveDate::parse_from_str(&f, "%Y-%m-%d") {
                feriados_map.insert(d, "Feriado informado".into());
            }
        }
        if self.jornada.carregar_feriados_uf
            && let Ok(pkg) = Pacote::abrir(include_bytes!("../../dados/trt8-20261211.idc"))
            && let Ok(lista) = pkg.feriados_periodo(
                ini,
                fim,
                Some(&self.uf),
                None,
                self.incluir_pontos_facultativos,
            )
        {
            for fer in lista {
                if let Ok(d) = NaiveDate::parse_from_str(&fer.data, "%Y-%m-%d") {
                    feriados_map.entry(d).or_insert(fer.nome);
                }
            }
        }

        let faltas_set: BTreeSet<NaiveDate> = self
            .faltas_csv
            .split(',')
            .map(normalizar_data_br)
            .filter_map(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
            .collect();

        let mut linhas = Vec::new();
        let mut cursor = ini;
        while cursor <= fim {
            let fer_nome = feriados_map.get(&cursor).cloned().unwrap_or_default();
            let eh_fer = !fer_nome.is_empty();
            let eh_falta = faltas_set.contains(&cursor);
            let trabalha = self.dia_trabalhado_padrao(cursor, ini);

            let situacao = if eh_falta {
                SituacaoDia::Falta
            } else if eh_fer {
                SituacaoDia::Feriado
            } else if trabalha {
                SituacaoDia::Normal
            } else {
                SituacaoDia::Folga
            };

            let mut row = DiaCartaoRow {
                data: cursor.to_string(),
                situacao,
                feriado_nome: fer_nome,
                e1: String::new(),
                s1: String::new(),
                e2: String::new(),
                s2: String::new(),
                e3: String::new(),
                s3: String::new(),
            };
            if preencher_padrao
                && (situacao == SituacaoDia::Normal
                    || (situacao == SituacaoDia::Feriado
                        && self.jornada.trabalha_feriados
                        && trabalha))
            {
                self.preencher_batidas_padrao_linha(&mut row, cursor);
            }
            linhas.push(row);
            cursor = cursor + Days::new(1);
        }

        self.jornada.grade_dias = linhas;
        let meses = self.meses_grade_jornada();
        if !meses.contains(&self.jornada.mes_ativo)
            && let Some(first) = meses.first()
        {
            self.jornada.mes_ativo = first.clone();
        }
        self.run_jornada(true);
        if !silent {
            self.notify(
                format!(
                    "Planilha gerada: {} dia(s) em {} mês(es).",
                    self.jornada.grade_dias.len(),
                    meses.len()
                ),
                false,
            );
        }
    }

    pub fn comp_linha_jornada(&self, data_iso: &str) -> String {
        NaiveDate::parse_from_str(data_iso, "%Y-%m-%d")
            .map(|d| competencia_por_fechamento(d, self.jornada.dia_fechamento_mes, &[]))
            .unwrap_or_else(|_| data_iso.get(..7).unwrap_or("2026-01").to_owned())
    }

    pub fn set_dia_fechamento_jornada(&mut self, dia: u8) {
        let clamped = dia.clamp(1, 31);
        self.jornada.dia_fechamento_mes = clamped;
        self.jornada.dia_fechamento_txt = clamped.to_string();
        let meses = self.meses_grade_jornada();
        if !meses.contains(&self.jornada.mes_ativo)
            && let Some(first) = meses.first()
        {
            self.jornada.mes_ativo = first.clone();
        }
        self.run_jornada(true);
    }

    pub fn periodo_ciclo_jornada(&self, comp: &str) -> Option<(String, String)> {
        let mut primeiro: Option<&str> = None;
        let mut ultimo: Option<&str> = None;
        for r in &self.jornada.grade_dias {
            if self.comp_linha_jornada(&r.data) == comp {
                if primeiro.is_none() {
                    primeiro = Some(&r.data);
                }
                ultimo = Some(&r.data);
            }
        }
        let fmt = |s: &str| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map(|d| d.format("%d/%m").to_string())
                .unwrap_or_else(|_| s.to_owned())
        };
        Some((fmt(primeiro?), fmt(ultimo?)))
    }

    pub fn meses_grade_jornada(&self) -> Vec<String> {
        let mut out = Vec::new();
        for r in &self.jornada.grade_dias {
            let m = self.comp_linha_jornada(&r.data);
            if out.last().map(String::as_str) != Some(m.as_str()) {
                out.push(m);
            }
        }
        out
    }

    pub fn navegar_mes_jornada(&mut self, delta: isize) {
        let meses = self.meses_grade_jornada();
        if meses.is_empty() {
            return;
        }
        let cur = meses
            .iter()
            .position(|m| m == &self.jornada.mes_ativo)
            .unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, (meses.len() - 1) as isize) as usize;
        self.jornada.mes_ativo = meses[next].clone();
    }

    /// Aplica o horário padrão aos dias normais do mês ativo (ou de todo o período).
    pub fn preencher_mes_jornada(&mut self, todos_meses: bool) {
        if self.jornada.grade_dias.is_empty() {
            self.gerar_grade_jornada(true, false);
            return;
        }
        let mes = self.jornada.mes_ativo.clone();
        let ini_d =
            NaiveDate::parse_from_str(&normalizar_data_br(&self.jornada.inicio), "%Y-%m-%d").ok();
        let mut alterados = 0usize;
        for idx in 0..self.jornada.grade_dias.len() {
            if !todos_meses && self.comp_linha_jornada(&self.jornada.grade_dias[idx].data) != mes {
                continue;
            }
            let Ok(d) = NaiveDate::parse_from_str(&self.jornada.grade_dias[idx].data, "%Y-%m-%d")
            else {
                continue;
            };
            let sit = self.jornada.grade_dias[idx].situacao;
            let escala_ok = ini_d.is_none_or(|ini| self.dia_trabalhado_padrao(d, ini));
            if sit == SituacaoDia::Normal
                || (sit == SituacaoDia::Feriado && self.jornada.trabalha_feriados && escala_ok)
            {
                let mut row = self.jornada.grade_dias[idx].clone();
                self.preencher_batidas_padrao_linha(&mut row, d);
                self.jornada.grade_dias[idx] = row;
                alterados += 1;
            }
        }
        self.run_jornada(true);
        self.notify(
            format!("Horário padrão aplicado a {alterados} dia(s)."),
            false,
        );
    }

    /// Replica os horários da 1ª semana preenchida (por dia da semana Seg..Dom) para o restante do mês ativo.
    pub fn replicar_semana_mes_jornada(&mut self) {
        let mes = self.jornada.mes_ativo.clone();
        let mut molde: [Option<[String; 6]>; 7] = Default::default();
        for r in &self.jornada.grade_dias {
            if self.comp_linha_jornada(&r.data) != mes {
                continue;
            }
            if let Ok(d) = NaiveDate::parse_from_str(&r.data, "%Y-%m-%d") {
                let wd = d.weekday().number_from_monday() as usize - 1;
                if molde[wd].is_none() && !r.batidas_preenchidas().is_empty() {
                    molde[wd] = Some([
                        r.e1.clone(),
                        r.s1.clone(),
                        r.e2.clone(),
                        r.s2.clone(),
                        r.e3.clone(),
                        r.s3.clone(),
                    ]);
                }
            }
        }
        let mut copiados = 0usize;
        let dia_f = self.jornada.dia_fechamento_mes;
        for r in &mut self.jornada.grade_dias {
            let comp_r = NaiveDate::parse_from_str(&r.data, "%Y-%m-%d")
                .map(|d| competencia_por_fechamento(d, dia_f, &[]))
                .unwrap_or_default();
            if comp_r != mes || r.situacao != SituacaoDia::Normal {
                continue;
            }
            if let Ok(d) = NaiveDate::parse_from_str(&r.data, "%Y-%m-%d") {
                let wd = d.weekday().number_from_monday() as usize - 1;
                if let Some([e1, s1, e2, s2, e3, s3]) = &molde[wd] {
                    r.e1 = e1.clone();
                    r.s1 = s1.clone();
                    r.e2 = e2.clone();
                    r.s2 = s2.clone();
                    r.e3 = e3.clone();
                    r.s3 = s3.clone();
                    copiados += 1;
                }
            }
        }
        self.run_jornada(true);
        self.notify(
            format!("Padrão semanal replicado em {copiados} dia(s) de {mes}."),
            false,
        );
    }

    pub fn limpar_mes_jornada(&mut self) {
        let mes = self.jornada.mes_ativo.clone();
        let dia_f = self.jornada.dia_fechamento_mes;
        for r in &mut self.jornada.grade_dias {
            let comp_r = NaiveDate::parse_from_str(&r.data, "%Y-%m-%d")
                .map(|d| competencia_por_fechamento(d, dia_f, &[]))
                .unwrap_or_default();
            if comp_r == mes {
                r.limpar_batidas();
            }
        }
        self.run_jornada(true);
        self.notify(format!("Horários de {mes} limpos."), false);
    }

    pub fn copiar_dia_anterior_jornada(&mut self, idx: usize) {
        if idx == 0 || idx >= self.jornada.grade_dias.len() {
            return;
        }
        // Busca o dia anterior mais próximo que tenha batidas preenchidas
        for prev in (0..idx).rev() {
            if !self.jornada.grade_dias[prev]
                .batidas_preenchidas()
                .is_empty()
            {
                let src = self.jornada.grade_dias[prev].clone();
                let dst = &mut self.jornada.grade_dias[idx];
                dst.e1 = src.e1;
                dst.s1 = src.s1;
                dst.e2 = src.e2;
                dst.s2 = src.s2;
                dst.e3 = src.e3;
                dst.s3 = src.s3;
                if dst.situacao == SituacaoDia::Folga || dst.situacao == SituacaoDia::Falta {
                    dst.situacao = SituacaoDia::Normal;
                }
                self.run_jornada(true);
                return;
            }
        }
    }

    /// Converte o texto CSV/TSV colado em linhas editáveis na planilha manual.
    pub fn carregar_csv_na_grade(&mut self) {
        let parsed = match parse_cartao_csv(&self.jornada.csv_texto) {
            Ok(v) if !v.is_empty() => v,
            Ok(_) => {
                self.notify("Nenhuma linha de data/horário encontrada no CSV.", true);
                return;
            }
            Err(e) => {
                self.notify(e, true);
                return;
            }
        };
        let min_dt = parsed
            .iter()
            .map(|m| m.data.as_str())
            .min()
            .unwrap()
            .to_owned();
        let max_dt = parsed
            .iter()
            .map(|m| m.data.as_str())
            .max()
            .unwrap()
            .to_owned();
        self.jornada.inicio = min_dt;
        self.jornada.fim = max_dt;
        self.gerar_grade_jornada(false, true);

        let mut mapa: BTreeMap<String, MarcacaoDia> = BTreeMap::new();
        let mut tem_terceiro = false;
        for m in parsed {
            if m.batidas.len() > 4 {
                tem_terceiro = true;
            }
            mapa.insert(m.data.clone(), m);
        }
        let qtd = mapa.len();
        for row in &mut self.jornada.grade_dias {
            if let Some(m) = mapa.get(&row.data) {
                row.limpar_batidas();
                if m.falta {
                    row.situacao = SituacaoDia::Falta;
                } else if m.folga {
                    row.situacao = SituacaoDia::Folga;
                } else if m.feriado {
                    row.situacao = SituacaoDia::Feriado;
                } else if !m.batidas.is_empty() {
                    row.situacao = SituacaoDia::Normal;
                }
                if let Some(v) = m.batidas.first() {
                    row.e1 = v.clone();
                }
                if let Some(v) = m.batidas.get(1) {
                    row.s1 = v.clone();
                }
                if let Some(v) = m.batidas.get(2) {
                    row.e2 = v.clone();
                }
                if let Some(v) = m.batidas.get(3) {
                    row.s2 = v.clone();
                }
                if let Some(v) = m.batidas.get(4) {
                    row.e3 = v.clone();
                }
                if let Some(v) = m.batidas.get(5) {
                    row.s3 = v.clone();
                }
            }
        }
        if tem_terceiro {
            self.jornada.mostrar_terceiro_turno = true;
        }
        self.jornada.modo = JornadaModo::PlanilhaManual;
        self.run_jornada(true);
        self.notify(
            format!("{qtd} dia(s) carregado(s) na planilha manual para revisão."),
            false,
        );
    }

    pub fn importar_csv_jornada_arquivo(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Importar cartão de ponto (CSV / TSV)")
            .add_filter("Planilha CSV / TSV", &["csv", "tsv", "txt"])
            .pick_file()
        {
            match fs::read(&path) {
                Ok(bytes) => {
                    let texto = match std::str::from_utf8(
                        bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes),
                    ) {
                        Ok(s) => s.to_owned(),
                        Err(_) => {
                            let (cow, _, _) = encoding_rs::WINDOWS_1252.decode(&bytes);
                            cow.into_owned()
                        }
                    };
                    self.jornada.csv_texto = texto;
                    self.carregar_csv_na_grade();
                }
                Err(e) => self.notify(format!("Não foi possível ler o arquivo: {e}"), true),
            }
        }
    }

    pub fn exportar_csv_jornada_arquivo(&mut self) {
        if self.jornada.grade_dias.is_empty() {
            self.notify("Gere ou preencha a planilha antes de exportar.", true);
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Exportar planilha de horários (CSV)")
            .set_file_name("cartao_ponto.csv")
            .add_filter("CSV para Excel", &["csv"])
            .save_file()
        {
            let mut out = String::from(
                "\u{FEFF}Data;Dia;Situação;E1;S1;E2;S2;E3;S3;Trabalhado;HE 50%;HE 100%;Intra;Inter;Noturna\r\n",
            );
            for r in &self.jornada.grade_dias {
                let dt_br = NaiveDate::parse_from_str(&r.data, "%Y-%m-%d")
                    .map(|d| {
                        (
                            d.format("%d/%m/%Y").to_string(),
                            dia_semana_curto(d.weekday()),
                        )
                    })
                    .unwrap_or_else(|_| (r.data.clone(), ""));
                let prev = self.jornada.preview_dias.get(&r.data);
                let intra = prev
                    .map(|p| {
                        if p.intra_ind != "0" && !p.intra_ind.is_empty() {
                            p.intra_ind.as_str()
                        } else {
                            p.intra_sal.as_str()
                        }
                    })
                    .unwrap_or("0");
                out.push_str(&format!(
                    "{};{};{};{};{};{};{};{};{};{};{};{};{};{};{}\r\n",
                    dt_br.0,
                    dt_br.1,
                    r.situacao.label(),
                    r.e1,
                    r.s1,
                    r.e2,
                    r.s2,
                    r.e3,
                    r.s3,
                    prev.map(|p| p.trabalhado.as_str()).unwrap_or("0"),
                    prev.map(|p| p.he_50.as_str()).unwrap_or("0"),
                    prev.map(|p| p.he_100.as_str()).unwrap_or("0"),
                    intra,
                    prev.map(|p| p.inter.as_str()).unwrap_or("0"),
                    prev.map(|p| p.noturna.as_str()).unwrap_or("0"),
                ));
            }
            match fs::write(&path, out.as_bytes()) {
                Ok(_) => self.notify(format!("Planilha salva em {}", path.display()), false),
                Err(e) => self.notify(format!("Erro ao salvar CSV: {e}"), true),
            }
        }
    }

    pub fn run_jornada(&mut self, silent: bool) {
        let ini = normalizar_data_br(&self.jornada.inicio);
        let fim = normalizar_data_br(&self.jornada.fim);
        self.jornada.inicio = ini.clone();
        self.jornada.fim = fim.clone();
        if !silent
            && self.analisar_limite_semanal(false).is_some()
            && !self.limite_semanal_confirmado_para(false)
        {
            let msg = "Confirme o limite semanal de jornada (ou revise os limites por período) antes de apurar.".to_owned();
            self.err_jornada = Some(msg.clone());
            self.notify(msg, true);
            return;
        }
        let lim_d = parse_duracao_minutos(&self.jornada.limite_diario_min).unwrap_or(480);
        let lim_s = self.limite_semanal_minutos_efetivo();
        let tol_b = self
            .jornada
            .tol_batida_min
            .trim()
            .parse::<u32>()
            .unwrap_or(5);
        let tol_d = self
            .jornada
            .tol_diaria_min
            .trim()
            .parse::<u32>()
            .unwrap_or(10);
        let feriados: Vec<String> = self
            .feriados_csv
            .split(',')
            .map(normalizar_data_br)
            .filter(|s| s.len() == 10)
            .collect();
        let faltas: Vec<String> = self
            .faltas_csv
            .split(',')
            .map(normalizar_data_br)
            .filter(|s| s.len() == 10)
            .collect();
        let dias_trabalho: Vec<u8> = self
            .jornada
            .dias_custom
            .iter()
            .enumerate()
            .filter_map(|(i, &on)| on.then_some((i + 1) as u8))
            .collect();

        let mut payload = json!({
            "inicio": ini,
            "fim": fim,
            "escala": self.jornada.escala,
            "dias_trabalho": dias_trabalho,
            "dia_fechamento_mes": self.jornada.dia_fechamento_mes,
            "limite_diario_minutos": lim_d,
            "limite_semanal_minutos": lim_s,
            "limites_semanais_por_periodo": self.jornada.limites_semanais_por_periodo,
            "tolerancia_batida_min": tol_b,
            "tolerancia_diaria_min": tol_d,
            "aplicar_sumula_85": self.jornada.aplicar_sumula_85,
            "apurar_hora_noturna": self.jornada.apurar_noturna,
            "prorrogar_hora_noturna": self.jornada.prorrogar_noturna,
            "regra_intrajornada": self.jornada.regra_intra,
            "apurar_interjornada": self.jornada.apurar_inter,
            "trabalha_feriados": self.jornada.trabalha_feriados,
            "feriados": feriados,
            "faltas": faltas,
            "incluir_pontos_facultativos": self.incluir_pontos_facultativos,
            "resumo": false,
        });
        if self.jornada.carregar_feriados_uf {
            payload["carregar_feriados_uf"] = json!(self.uf);
        }
        match self.jornada.modo {
            JornadaModo::PlanilhaManual => {
                if self.jornada.grade_dias.is_empty() {
                    self.gerar_grade_jornada(true, true);
                    return;
                }
                let marcacoes: Vec<MarcacaoDia> = self
                    .jornada
                    .grade_dias
                    .iter()
                    .map(|r| MarcacaoDia {
                        data: r.data.clone(),
                        batidas: if matches!(r.situacao, SituacaoDia::Folga | SituacaoDia::Falta) {
                            Vec::new()
                        } else {
                            r.batidas_preenchidas()
                        },
                        falta: r.situacao == SituacaoDia::Falta,
                        folga: r.situacao == SituacaoDia::Folga,
                        feriado: r.situacao == SituacaoDia::Feriado,
                    })
                    .collect();
                payload["marcacoes"] = json!(marcacoes);
            }
            JornadaModo::ImportarCsv => {
                payload["csv_marcacoes"] = json!(self.jornada.csv_texto);
            }
            JornadaModo::Arbitrada => {
                let batidas: Vec<String> = [
                    &self.jornada.e1,
                    &self.jornada.s1,
                    &self.jornada.e2,
                    &self.jornada.s2,
                    &self.jornada.e3,
                    &self.jornada.s3,
                ]
                .into_iter()
                .filter_map(|s| {
                    let t = s.trim();
                    (!t.is_empty()).then(|| normalizar_hhmm(t).unwrap_or_else(|| t.to_owned()))
                })
                .collect();
                payload["batidas_padrao"] = json!(batidas);
            }
        }

        match self.ctx.executar("jornada", payload) {
            Ok(r) => {
                self.jornada.preview_dias.clear();
                if let Some(arr) = r["dias_amostra"].as_array() {
                    for d in arr {
                        if let Some(dt) = d["data"].as_str() {
                            self.jornada.preview_dias.insert(
                                dt.to_owned(),
                                DiaApuradoPreview {
                                    trabalhado: d["trabalhado_horas"]
                                        .as_str()
                                        .unwrap_or("0")
                                        .to_owned(),
                                    he_50: d["he_50"].as_str().unwrap_or("0").to_owned(),
                                    he_100: d["he_100"].as_str().unwrap_or("0").to_owned(),
                                    intra_sal: d["intrajornada_salarial"]
                                        .as_str()
                                        .unwrap_or("0")
                                        .to_owned(),
                                    intra_ind: d["intrajornada_indenizatoria"]
                                        .as_str()
                                        .unwrap_or("0")
                                        .to_owned(),
                                    inter: d["interjornada"].as_str().unwrap_or("0").to_owned(),
                                    noturna: d["noturna"].as_str().unwrap_or("0").to_owned(),
                                },
                            );
                        }
                    }
                }
                let he50 = r["totais"]["horas_extras_50"].as_str().unwrap_or("0");
                let he100 = r["totais"]["horas_extras_100"].as_str().unwrap_or("0");
                let intra_i = r["totais"]["horas_intrajornada_indenizatoria"]
                    .as_str()
                    .unwrap_or("0");
                let intra_s = r["totais"]["horas_intrajornada_salarial"]
                    .as_str()
                    .unwrap_or("0");
                let msg = format!(
                    "Jornada apurada: HE 50% {he50}h · HE 100% {he100}h · Intra {intra_s}h/{intra_i}h"
                );
                self.last_jornada = Some(r);
                self.err_jornada = None;
                if !silent {
                    self.notify(msg, false);
                }
            }
            Err(e) => {
                self.err_jornada = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
            }
        }
    }

    /// Converte as horas mensais apuradas no Cartão de Ponto em verbas e reflexos no cálculo.
    pub fn apply_jornada_to_calc(&mut self) {
        let Some(res) = self.last_jornada.clone() else {
            self.notify("Apure o cartão de ponto primeiro.", true);
            return;
        };
        let Some(meses) = res["meses"].as_array() else {
            self.notify("Nenhum mês apurado no cartão de ponto.", true);
            return;
        };
        let div = {
            let d = normalizar_decimal_br(&self.jornada.divisor_verbas);
            if d.is_empty() { "220".into() } else { d }
        };
        let sal_padrao = {
            let s = normalizar_decimal_br(&self.salario_mensal);
            if s.is_empty() { "3000.00".into() } else { s }
        };
        let gt_zero = |s: &str| {
            s.trim()
                .parse::<D>()
                .map(|d| d > D::zero())
                .unwrap_or(false)
        };

        self.push_undo("Importar verbas do cartão de ponto");
        let mut criadas = 0usize;

        for m in meses {
            let comp = m["competencia"].as_str().unwrap_or("2026-01").to_owned();
            let sal_mes = self
                .salario_historico_mes(&comp, false, false)
                .unwrap_or_else(|| sal_padrao.clone());
            let fator = self
                .fatores_cache
                .get(&comp)
                .cloned()
                .unwrap_or_else(|| "1".into());
            let juros = self
                .juros_tl_cache
                .get(&comp)
                .cloned()
                .unwrap_or_else(|| "0".into());

            let rubricas: &[(&str, &str, &str, &str, bool)] = &[
                (
                    "horas_extras_50",
                    "he_50_ponto",
                    "Horas extras 50% (Cartão de ponto)",
                    "1.5",
                    true,
                ),
                (
                    "horas_extras_100",
                    "he_100_ponto",
                    "Horas extras 100% — domingos/feriados",
                    "2",
                    true,
                ),
                (
                    "horas_adicional_sumula_85",
                    "adic_s85_ponto",
                    "Adicional de HE 50% (Súmula 85, IV, TST)",
                    "0.5",
                    true,
                ),
                (
                    "horas_intrajornada_salarial",
                    "intra_sal_ponto",
                    "Intervalo intrajornada — pré-Reforma (Súmula 437)",
                    "1.5",
                    true,
                ),
                (
                    "horas_intrajornada_indenizatoria",
                    "intra_ind_ponto",
                    "Intervalo intrajornada — art. 71, § 4º, CLT (indenizatório)",
                    "1.5",
                    false,
                ),
                (
                    "horas_interjornada",
                    "inter_ponto",
                    "Intervalo interjornada — art. 66 CLT / OJ 355",
                    "1.5",
                    true,
                ),
                (
                    "horas_noturnas",
                    "adic_noturno_ponto",
                    "Adicional noturno (20%)",
                    "0.2",
                    true,
                ),
            ];

            let mut salariais_ids: Vec<String> = Vec::new();
            for &(campo, slug, titulo, mult, salarial) in rubricas {
                let qtd = m[campo].as_str().unwrap_or("0");
                if !gt_zero(qtd) {
                    continue;
                }
                let id = self.unique_verba_id(slug, &comp);
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id.clone(),
                    titulo: (*titulo).to_owned(),
                    tipo: "calculada".into(),
                    base: sal_mes.clone(),
                    divisor: div.clone(),
                    multiplicador: (*mult).to_owned(),
                    quantidade: qtd.to_owned(),
                    pago: "0".into(),
                    indice: fator.clone(),
                    juros_percentual: juros.clone(),
                    zerar_negativo: true,
                    inc_inss: salarial,
                    inc_irpf: salarial,
                    inc_fgts: salarial,
                    caracteristica: "COMUM".into(),
                });
                if salarial {
                    self.ensure_fgts_base(&comp, &id, &fator);
                    salariais_ids.push(id);
                }
                criadas += 1;
            }

            if self.jornada.gerar_reflexos && !salariais_ids.is_empty() {
                let base_sal = salariais_ids.join(", ");
                let id_dsr = self.unique_verba_id("dsr_ponto", &comp);
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id_dsr.clone(),
                    titulo: "DSR sobre horas apuradas no cartão de ponto".into(),
                    tipo: "reflexo".into(),
                    base: base_sal.clone(),
                    divisor: "5".into(),
                    multiplicador: "1".into(),
                    quantidade: "1".into(),
                    pago: "0".into(),
                    indice: fator.clone(),
                    juros_percentual: juros.clone(),
                    zerar_negativo: true,
                    inc_inss: true,
                    inc_irpf: true,
                    inc_fgts: true,
                    caracteristica: "COMUM".into(),
                });
                self.ensure_fgts_base(&comp, &id_dsr, &fator);
                criadas += 1;

                // Modulação OJ 394 TST: a partir de 2023-03 o DSR majorado integra 13º e férias
                let base_demais = if comp.as_str() >= "2023-03" {
                    format!("{base_sal}, {id_dsr}")
                } else {
                    base_sal
                };

                let id_13 = self.unique_verba_id("ref_13_ponto", &comp);
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id_13.clone(),
                    titulo: "13º salário sobre verbas de jornada".into(),
                    tipo: "reflexo".into(),
                    base: base_demais.clone(),
                    divisor: "12".into(),
                    multiplicador: "1".into(),
                    quantidade: "1".into(),
                    pago: "0".into(),
                    indice: fator.clone(),
                    juros_percentual: juros.clone(),
                    zerar_negativo: true,
                    inc_inss: true,
                    inc_irpf: true,
                    inc_fgts: true,
                    caracteristica: "DECIMO_TERCEIRO_SALARIO".into(),
                });
                self.ensure_fgts_base(&comp, &id_13, &fator);
                criadas += 1;

                let id_fer = self.unique_verba_id("ref_ferias_ponto", &comp);
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id_fer,
                    titulo: "Férias + 1/3 sobre verbas de jornada".into(),
                    tipo: "reflexo".into(),
                    base: base_demais,
                    divisor: "9".into(),
                    multiplicador: "1".into(),
                    quantidade: "1".into(),
                    pago: "0".into(),
                    indice: fator,
                    juros_percentual: juros,
                    zerar_negativo: true,
                    inc_inss: false,
                    inc_irpf: false,
                    inc_fgts: false,
                    caracteristica: "FERIAS".into(),
                });
                criadas += 1;
            }
        }

        if criadas == 0 {
            self.undo_stack.pop();
            self.notify("Nenhuma hora extra, adicional ou intervalo suprimido encontrado para gerar verbas.", true);
            return;
        }
        self.verba_modo = VerbaModo::Guiado;
        self.recalc_pipeline(true);
        self.notify(
            format!(
                "{criadas} ocorrência(s) de jornada incluída(s) no cálculo (Ctrl+Z para desfazer)."
            ),
            false,
        );
    }

    // =========================================================================
    // MULTAS/INDENIZAÇÕES (SÚMULA 439) E HONORÁRIOS EXTRAS (PERICIAIS/RECÍPROCOS)
    // =========================================================================

    pub fn add_multa_indenizacao(&mut self) {
        let Ok(val) = normalizar_decimal_br(&self.multa_val).parse::<D>() else {
            self.notify("Informe um valor válido para a multa ou indenização.", true);
            return;
        };
        if val <= D::zero() {
            self.notify(
                "O valor da multa ou indenização deve ser maior que zero.",
                true,
            );
            return;
        }
        let jur = normalizar_decimal_br(&self.multa_juros)
            .parse::<D>()
            .unwrap_or_else(|_| D::zero())
            .max(D::zero());
        let desc = if self.multa_desc.trim().is_empty() {
            "Indenização / Multa".to_owned()
        } else {
            self.multa_desc.trim().to_owned()
        };
        self.push_undo("Adicionar multa/indenização");
        self.multas_indenizacoes.push(ItemMultaFechamento {
            descricao: desc,
            valor_corrigido: reais(&centavos(&val)),
            juros_mora: reais(&centavos(&jur)),
            devedor: self.multa_devedor,
            compoe_bruto: true,
        });
        self.run_fechamento(false);
    }

    pub fn remove_multa_indenizacao(&mut self, idx: usize) {
        if idx >= self.multas_indenizacoes.len() {
            return;
        }
        self.push_undo("Remover multa/indenização");
        self.multas_indenizacoes.remove(idx);
        self.run_fechamento(true);
    }

    pub fn add_honorario_extra(&mut self) {
        let Ok(val) = normalizar_decimal_br(&self.hon_extra_val).parse::<D>() else {
            self.notify("Informe um valor válido para os honorários.", true);
            return;
        };
        if val <= D::zero() {
            self.notify("O valor dos honorários deve ser maior que zero.", true);
            return;
        }
        let desc = if self.hon_extra_desc.trim().is_empty() {
            match self.hon_extra_tipo {
                TipoHonorarioItem::Pericial => "Honorários periciais".to_owned(),
                TipoHonorarioItem::Sucumbencial => "Honorários sucumbenciais".to_owned(),
            }
        } else {
            self.hon_extra_desc.trim().to_owned()
        };
        self.push_undo("Adicionar honorário");
        self.honorarios_extras.push(ItemHonorarioFechamento {
            descricao: desc,
            tipo: self.hon_extra_tipo,
            devedor: self.hon_extra_devedor,
            percentual: None,
            valor_fixo: Some(reais(&centavos(&val))),
            base_calculo: None,
        });
        self.run_fechamento(false);
    }

    pub fn remove_honorario_extra(&mut self, idx: usize) {
        if idx >= self.honorarios_extras.len() {
            return;
        }
        self.push_undo("Remover honorário");
        self.honorarios_extras.remove(idx);
        self.run_fechamento(true);
    }

    // =========================================================================
    // TELA INICIAL — HISTÓRICO PERSISTENTE LOCAL
    // =========================================================================

    fn salvar_historico_disco(&self) {
        if self.persistir_historico {
            history::salvar(&self.historico);
        }
    }

    pub fn salvar_no_historico(
        &mut self,
        titulo_opcional: Option<&str>,
        caminho: Option<String>,
        silent: bool,
    ) {
        let tab = self.resumo_tabela_data();
        let titulo = titulo_opcional
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                if !self.numero_cnj.trim().is_empty() && !self.reclamante.trim().is_empty() {
                    format!("{} — {}", self.numero_cnj.trim(), self.reclamante.trim())
                } else if !self.reclamante.trim().is_empty() {
                    format!("Cálculo — {}", self.reclamante.trim())
                } else if !self.numero_cnj.trim().is_empty() {
                    format!("Processo {}", self.numero_cnj.trim())
                } else {
                    format!("Cálculo ({} verbas)", self.calc_rows.len())
                }
            });
        let id = format!(
            "{}|{}|{}",
            self.numero_cnj.trim(),
            titulo,
            caminho.as_deref().unwrap_or("")
        );
        let reg = RegistroHistorico {
            id,
            titulo: titulo.clone(),
            numero_cnj: self.numero_cnj.trim().to_owned(),
            reclamante: self.reclamante.trim().to_owned(),
            reclamado: self.reclamado.trim().to_owned(),
            caminho_arquivo: caminho.or_else(|| self.arquivo_atual_path.clone()),
            atualizado_em: history::agora_br(),
            liquido_reclamante: tab.liquido_reclamante,
            total_reclamado: tab.total_reclamado,
            qtd_verbas: self.calc_rows.len(),
            fixado: false,
            projeto: self.to_projeto_importado(),
        };
        history::registrar(&mut self.historico, reg);
        self.salvar_historico_disco();
        if !silent {
            self.notify(format!("'{titulo}' salvo no histórico."), false);
        }
    }

    pub fn abrir_do_historico(&mut self, idx: usize) {
        let Some(item) = self.historico.get(idx).cloned() else {
            return;
        };
        self.push_undo("Abrir cálculo do histórico");
        self.arquivo_atual_path = item.caminho_arquivo.clone();
        self.apply_imported_calculation(item.projeto);
        self.preencher_atualizacao_do_calculo(true);
        self.notify(format!("Cálculo '{}' aberto.", item.titulo), false);
    }

    pub fn duplicar_do_historico(&mut self, idx: usize) {
        let Some(item) = self.historico.get(idx).cloned() else {
            return;
        };
        self.push_undo("Duplicar cálculo do histórico");
        self.arquivo_atual_path = None;
        let mut copia = item.projeto;
        if !copia.processo.reclamante.is_empty() {
            copia.processo.reclamante = format!("{} (cópia)", copia.processo.reclamante);
        }
        self.apply_imported_calculation(copia);
        self.preencher_atualizacao_do_calculo(true);
        self.notify(
            format!("Cópia criada a partir de '{}'.", item.titulo),
            false,
        );
    }

    pub fn alternar_fixado_historico(&mut self, idx: usize) {
        let Some(item) = self.historico.get_mut(idx) else {
            return;
        };
        item.fixado = !item.fixado;
        self.historico = history::ordenar(std::mem::take(&mut self.historico));
        self.salvar_historico_disco();
    }

    pub fn remover_do_historico(&mut self, idx: usize) {
        if idx >= self.historico.len() {
            return;
        }
        self.historico.remove(idx);
        self.salvar_historico_disco();
        self.notify("Item removido do histórico.", false);
    }

    // =========================================================================
    // CENÁRIOS / DUPLICAR CÁLCULO
    // =========================================================================

    pub fn duplicar_cenario(&mut self) {
        let tab = self.resumo_tabela_data();
        let nome = if self.cenario_novo_nome.trim().is_empty() {
            format!("Cenário {}", self.cenarios.len() + 1)
        } else {
            self.cenario_novo_nome.trim().to_owned()
        };
        self.cenarios.push(CenarioSalvo {
            nome: nome.clone(),
            atualizado_em: history::agora_br(),
            liquido_reclamante: tab.liquido_reclamante,
            total_reclamado: tab.total_reclamado,
            qtd_verbas: self.calc_rows.len(),
            projeto: self.to_projeto_importado(),
        });
        self.cenario_novo_nome.clear();
        self.notify(format!("Cenário '{nome}' salvo para comparação."), false);
    }

    pub fn carregar_cenario(&mut self, idx: usize) {
        let Some(cen) = self.cenarios.get(idx).cloned() else {
            return;
        };
        self.push_undo(&format!("Carregar cenário '{}'", cen.nome));
        self.apply_imported_calculation(cen.projeto);
        self.preencher_atualizacao_do_calculo(true);
        self.notify(format!("Cenário '{}' restaurado.", cen.nome), false);
    }

    pub fn remover_cenario(&mut self, idx: usize) {
        if idx >= self.cenarios.len() {
            return;
        }
        let nome = self.cenarios.remove(idx).nome;
        self.notify(format!("Cenário '{nome}' removido."), false);
    }

    // =========================================================================
    // 4. ATUALIZAÇÃO DE EXECUÇÃO, ALVARÁS / DEPÓSITOS E MODO CÁLCULO EXTERNO
    // =========================================================================

    pub fn preencher_atualizacao_do_calculo(&mut self, silent: bool) {
        let tab = self.resumo_tabela_data();
        let parse_d = |s: &str| s.trim().parse::<D>().unwrap_or_else(|_| D::zero());
        let princ_corr = parse_d(&tab.principal_corrigido)
            + parse_d(&tab.multas_reclamante_bruto_corrigido)
            + parse_d(&tab.outras_parcelas);
        let jur_tot = parse_d(&tab.principal_juros) + parse_d(&tab.multas_reclamante_bruto_juros);

        self.atualiz.data_base = normalizar_data_br(&self.data_liquidacao);
        if self.atualiz.data_base.len() != 10 {
            self.atualiz.data_base = "2026-01-31".into();
        }
        if self.atualiz.data_atualizacao < self.atualiz.data_base {
            self.atualiz.data_atualizacao = self.atualiz.data_base.clone();
        }
        self.atualiz.principal = reais(&centavos(&princ_corr));
        self.atualiz.juros = reais(&centavos(&jur_tot));
        self.atualiz.fgts = tab.fgts_total;
        self.atualiz.inss_reclamante = tab.inss_reclamante;
        self.atualiz.inss_patronal = tab.inss_patronal;
        self.atualiz.irpf = tab.irpf_reclamante;
        self.atualiz.honorarios = tab.honorarios_reclamado;
        self.atualiz.custas = tab.custas_reclamado;
        self.atualiz.modo_externo = false;
        if !silent {
            self.notify(
                "Saldos da liquidação atual carregados para atualização.",
                false,
            );
        }
    }

    pub fn add_evento_atualizacao(&mut self) {
        let dt = normalizar_data_br(&self.atualiz.ev_data);
        if dt.len() != 10 {
            self.notify(
                "Informe a data do evento em DD/MM/AAAA ou AAAA-MM-DD.",
                true,
            );
            return;
        }
        let Ok(val) = normalizar_decimal_br(&self.atualiz.ev_valor).parse::<D>() else {
            self.notify("Informe um valor numérico válido para o evento.", true);
            return;
        };
        if val <= D::zero() {
            self.notify("O valor do evento deve ser maior que zero.", true);
            return;
        }
        self.atualiz.eventos.push(EventoPagamento {
            data: dt,
            tipo: self.atualiz.ev_tipo,
            descricao: self.atualiz.ev_desc.trim().to_owned(),
            valor: reais(&centavos(&val)),
        });
        self.run_atualizacao(false);
    }

    pub fn remove_evento_atualizacao(&mut self, idx: usize) {
        if idx >= self.atualiz.eventos.len() {
            return;
        }
        self.atualiz.eventos.remove(idx);
        self.run_atualizacao(true);
    }

    pub fn run_atualizacao(&mut self, silent: bool) {
        let norm_dec = |s: &str| {
            let v = normalizar_decimal_br(s);
            if v.is_empty() { "0.00".into() } else { v }
        };
        self.atualiz.data_base = normalizar_data_br(&self.atualiz.data_base);
        self.atualiz.data_atualizacao = normalizar_data_br(&self.atualiz.data_atualizacao);
        let payload = json!({
            "data_base": self.atualiz.data_base.trim(),
            "data_atualizacao": self.atualiz.data_atualizacao.trim(),
            "regime": self.atualiz.regime,
            "taxa_juros_mensal": norm_dec(&self.atualiz.taxa_juros_mensal),
            "ignorar_negativos": self.atualiz.ignorar_negativos,
            "ordem_imputacao": self.atualiz.ordem_imputacao,
            "excedente_abate_outros_credores": self.atualiz.excedente_abate_outros,
            "principal": norm_dec(&self.atualiz.principal),
            "juros": norm_dec(&self.atualiz.juros),
            "fgts": norm_dec(&self.atualiz.fgts),
            "inss_reclamante": norm_dec(&self.atualiz.inss_reclamante),
            "inss_patronal": norm_dec(&self.atualiz.inss_patronal),
            "irpf": norm_dec(&self.atualiz.irpf),
            "honorarios": norm_dec(&self.atualiz.honorarios),
            "custas": norm_dec(&self.atualiz.custas),
            "eventos": self.atualiz.eventos,
        });
        match self.ctx.executar("atualizar", payload) {
            Ok(r) => {
                let rem = r["resumo"]["total_remanescente_reclamado"]
                    .as_str()
                    .map(format_brl)
                    .unwrap_or_default();
                let quit = r["resumo"]["quitado"].as_bool().unwrap_or(false);
                self.last_atualizacao = Some(r);
                self.err_atualizacao = None;
                if !silent {
                    let msg = if quit {
                        "Execução atualizada: débito integralmente quitado.".to_owned()
                    } else {
                        format!("Saldo remanescente atualizado: {rem}")
                    };
                    self.notify(msg, false);
                }
            }
            Err(e) => {
                self.err_atualizacao = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
            }
        }
    }

    // =========================================================================
    // 5b. COMPARADOR A × B (.PJC / PROJETO PARA IMPUGNAÇÃO)
    // =========================================================================

    pub fn dialog_selecionar_arquivo_comparar(&mut self, lado_a: bool) {
        let titulo = if lado_a {
            "Selecionar Cálculo A (.pjc, .json ou .csv)"
        } else {
            "Selecionar Cálculo B (.pjc, .json ou .csv)"
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title(titulo)
            .add_filter(
                "Cálculos (.pjc, .json, .csv, .tsv)",
                &["pjc", "PJC", "json", "csv", "tsv"],
            )
            .pick_file()
        {
            match fs::read(&path) {
                Ok(bytes) => {
                    let nome = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("calculo.pjc")
                        .to_owned();
                    match importar::importar_bytes(&bytes, &nome, false) {
                        Ok(imp) => {
                            if lado_a {
                                self.comp_usar_atual_como_a = false;
                                self.comp_rotulo_a = nome.clone();
                                self.comp_calc_a = Some(imp);
                            } else {
                                self.comp_rotulo_b = nome.clone();
                                self.comp_calc_b = Some(imp);
                            }
                            self.notify(
                                format!("Arquivo '{nome}' carregado para comparação."),
                                false,
                            );
                            if (self.comp_usar_atual_como_a || self.comp_calc_a.is_some())
                                && self.comp_calc_b.is_some()
                            {
                                self.run_comparacao();
                            }
                        }
                        Err(e) => self.notify(format!("Não foi possível ler '{nome}': {e}"), true),
                    }
                }
                Err(e) => self.notify(format!("Erro ao abrir arquivo: {e}"), true),
            }
        }
    }

    pub fn comparar_com_pjc_aberto(&mut self) {
        let Some(bytes) = self.pjc_bytes.clone() else {
            self.notify("Abra um arquivo .pjc na auditoria primeiro.", true);
            return;
        };
        let nome = self.pjc_name.clone();
        match importar::importar_bytes(&bytes, &nome, false) {
            Ok(imp) => {
                self.comp_usar_atual_como_a = true;
                self.comp_rotulo_a = "Cálculo atual".into();
                self.comp_rotulo_b = nome;
                self.comp_calc_b = Some(imp);
                self.pjc_modo = PjcModo::Comparar;
                self.run_comparacao();
            }
            Err(e) => self.notify(
                format!("Não foi possível importar o .pjc para comparação: {e}"),
                true,
            ),
        }
    }

    pub fn run_comparacao(&mut self) {
        let calc_a = if self.comp_usar_atual_como_a {
            self.to_projeto_importado()
        } else if let Some(a) = &self.comp_calc_a {
            a.clone()
        } else {
            self.err_comparacao = Some("Selecione o Cálculo A ou use o cálculo aberto.".into());
            return;
        };
        let Some(calc_b) = self.comp_calc_b.clone() else {
            self.err_comparacao = Some("Selecione o Cálculo B para iniciar a comparação.".into());
            return;
        };
        let ra = if self.comp_rotulo_a.trim().is_empty() {
            "Cálculo A"
        } else {
            self.comp_rotulo_a.trim()
        };
        let rb = if self.comp_rotulo_b.trim().is_empty() {
            "Cálculo B"
        } else {
            self.comp_rotulo_b.trim()
        };
        match comparar::comparar_calculos(&calc_a, ra, &calc_b, rb) {
            Ok(r) => {
                let divs = r["resumo"]["verbas_divergentes"].as_u64().unwrap_or(0)
                    + r["resumo"]["verbas_so_em_a"].as_u64().unwrap_or(0)
                    + r["resumo"]["verbas_so_em_b"].as_u64().unwrap_or(0);
                let dt = r["resumo"]["delta_total"]
                    .as_str()
                    .map(format_brl)
                    .unwrap_or_default();
                self.last_comparacao = Some(r);
                self.err_comparacao = None;
                self.notify(
                    format!("Comparação concluída: {divs} verba(s) divergente(s) · Δ {dt}"),
                    false,
                );
            }
            Err(e) => {
                self.err_comparacao = Some(e.clone());
                self.notify(e, true);
            }
        }
    }

    pub fn dialog_salvar_impugnacao(&mut self) {
        let Some(md) = self
            .last_comparacao
            .as_ref()
            .and_then(|c| c["texto_impugnacao"].as_str())
            .map(ToOwned::to_owned)
        else {
            self.notify("Execute a comparação primeiro.", true);
            return;
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Salvar minuta de impugnação aos cálculos")
            .set_file_name("impugnacao-calculos.md")
            .add_filter("Markdown / Texto", &["md", "txt"])
            .save_file()
        {
            match fs::write(&path, md) {
                Ok(()) => self.notify("Minuta de impugnação salva.", false),
                Err(e) => self.notify(format!("Não foi possível salvar: {e}"), true),
            }
        }
    }

    /// Carrega automaticamente feriados oficiais (nacionais + estaduais/municipais presentes em `TBFERIADO`)
    /// para todo o intervalo do contrato.
    pub fn carregar_feriados_oficiais(&mut self) {
        self.admissao = normalizar_data_br(&self.admissao);
        if !self.demissao.trim().is_empty() {
            self.demissao = normalizar_data_br(&self.demissao);
        }
        self.ajuizamento = normalizar_data_br(&self.ajuizamento);
        let fim_str = if self.demissao.trim().is_empty() {
            self.ajuizamento.trim()
        } else {
            self.demissao.trim()
        };
        let (Ok(adm), Ok(fim)) = (
            NaiveDate::parse_from_str(self.admissao.trim(), "%Y-%m-%d"),
            NaiveDate::parse_from_str(fim_str, "%Y-%m-%d"),
        ) else {
            self.notify(
                "Informe datas válidas de admissão e demissão antes de carregar feriados.",
                true,
            );
            return;
        };
        let mun_id = CAPITAIS_PJECALC
            .iter()
            .find(|(u, _, _)| u.eq_ignore_ascii_case(self.uf.trim()))
            .map(|(_, id, _)| *id);
        let pacote = match self.ctx.pacote_tabelas() {
            Ok(p) => p,
            Err(e) => {
                self.notify(e, true);
                return;
            }
        };
        match pacote.feriados_periodo(
            adm,
            fim,
            Some(&self.uf),
            mun_id,
            self.incluir_pontos_facultativos,
        ) {
            Ok(oficiais) => {
                let mut datas: BTreeSet<String> = self
                    .feriados_csv
                    .split(',')
                    .map(normalizar_data_br)
                    .filter(|s| s.len() == 10)
                    .collect();
                let mut nomes = Vec::new();
                for f in &oficiais {
                    datas.insert(f.data.clone());
                    nomes.push((f.data.clone(), f.nome.clone()));
                }
                self.feriados_oficiais_nomes = nomes;
                self.feriados_csv = datas.into_iter().collect::<Vec<_>>().join(", ");
                self.he_feriados = self.feriados_csv.clone();
                self.run_periodos(true);
                self.notify(
                    format!(
                        "{} feriado(s) oficial(is) carregado(s) da tabela TBFERIADO.",
                        oficiais.len()
                    ),
                    false,
                );
            }
            Err(e) => self.notify(e, true),
        }
    }

    pub fn marco_prescricional_str(&self) -> Option<String> {
        if !self.prescricao_quinquenal {
            return None;
        }
        let d = NaiveDate::parse_from_str(normalizar_data_br(&self.ajuizamento).trim(), "%Y-%m-%d")
            .ok()?;
        Some(periodos::marco_prescricional(d).to_string())
    }

    /// Remove ocorrências de verbas e FGTS encerradas antes do marco da prescrição quinquenal.
    pub fn aplicar_corte_prescricional(&mut self) {
        let Some(marco_iso) = self.marco_prescricional_str() else {
            self.notify(
                "Ative a prescrição quinquenal e informe a data de ajuizamento.",
                true,
            );
            return;
        };
        let Ok(marco) = NaiveDate::parse_from_str(&marco_iso, "%Y-%m-%d") else {
            return;
        };
        let prescrita = |comp: &str| {
            let c = normalizar_competencia_br(comp).unwrap_or_else(|| comp.trim().to_owned());
            NaiveDate::parse_from_str(&format!("{c}-01"), "%Y-%m-%d")
                .ok()
                .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
                .and_then(|d| d.pred_opt())
                .is_some_and(|ld| ld < marco)
        };
        let n_v = self
            .calc_rows
            .iter()
            .filter(|r| prescrita(&r.competencia))
            .count();
        let n_fg = self
            .fgts_rows
            .iter()
            .filter(|f| prescrita(&f.competencia))
            .count();
        if n_v == 0 && n_fg == 0 {
            self.notify(
                format!(
                    "Nenhuma ocorrência anterior ao marco {}.",
                    format_date_br(&marco_iso)
                ),
                false,
            );
            return;
        }
        self.push_undo("Corte prescricional");
        self.calc_rows.retain(|r| !prescrita(&r.competencia));
        self.fgts_rows.retain(|f| !prescrita(&f.competencia));
        self.editing_row = None;
        self.recalc_pipeline(true);
        self.notify(
            format!(
                "Prescrição aplicada ({}): {n_v} verba(s) e {n_fg} mês(es) de FGTS removidos (Ctrl+Z para desfazer).",
                format_date_br(&marco_iso)
            ),
            false,
        );
    }

    pub fn run_periodos(&mut self, silent: bool) {
        self.admissao = normalizar_data_br(&self.admissao);
        if !self.demissao.trim().is_empty() {
            self.demissao = normalizar_data_br(&self.demissao);
        }
        self.ajuizamento = normalizar_data_br(&self.ajuizamento);
        if !self.data_liquidacao.trim().is_empty() {
            self.data_liquidacao = normalizar_data_br(&self.data_liquidacao);
        }
        if !self.salario_mensal.trim().is_empty() {
            self.salario_mensal = normalizar_decimal_br(&self.salario_mensal);
        }
        let mut payload = json!({
            "admissao": self.admissao.trim(),
            "demissao": if self.demissao.trim().is_empty() { self.ajuizamento.trim() } else { self.demissao.trim() },
            "sabado_util": self.sabado_util,
            "projetar_aviso": self.projetar_aviso,
            "regime_parcial": self.regime_parcial,
            "prescricao_quinquenal": self.prescricao_quinquenal && !self.ajuizamento.trim().is_empty(),
            "feriados": self.feriados_csv.split(',').map(normalizar_data_br).filter(|s| !s.is_empty()).collect::<Vec<_>>(),
            "faltas_injustificadas": self.faltas_csv.split(',').map(normalizar_data_br).filter(|s| !s.is_empty()).collect::<Vec<_>>(),
        });
        if !self.ajuizamento.trim().is_empty() {
            payload["ajuizamento"] = json!(self.ajuizamento.trim());
        }
        if !self.salario_mensal.trim().is_empty() {
            payload["salario_mensal"] = json!(self.salario_mensal.trim());
        }
        if let Ok(dias) = self.aviso_informado.trim().parse::<u32>() {
            payload["dias_aviso_informados"] = json!(dias);
        }
        match self.ctx.executar("periodos", payload) {
            Ok(r) => {
                if let Some(ferias) = r["ferias"].as_array() {
                    for f in ferias {
                        let key = format!(
                            "{}..{}",
                            f["inicio"].as_str().unwrap_or(""),
                            f["fim"].as_str().unwrap_or("")
                        );
                        let presc = f["prescrita"].as_bool().unwrap_or(false);
                        self.ferias_status.entry(key).or_insert(if presc {
                            FeriasStatus::Prescrita
                        } else {
                            FeriasStatus::Indenizar
                        });
                    }
                }
                let d = r["aviso_previo"]["dias"].as_u64().unwrap_or(0);
                self.last_periodos = Some(r);
                self.err_periodos = None;
                self.run_conformidade();
                if !silent {
                    self.notify(
                        format!("Períodos calculados: {d} dias de aviso prévio."),
                        false,
                    );
                }
            }
            Err(e) => {
                self.err_periodos = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
            }
        }
    }

    pub fn generate_rescisorias_from_periodos(&mut self) {
        let Some(r) = self.last_periodos.clone() else {
            self.notify("Calcule os períodos do contrato primeiro.", true);
            return;
        };
        let Some(sal) = r["salario_mensal"].as_str() else {
            self.notify(
                "Informe o salário mensal para gerar as verbas rescisórias.",
                true,
            );
            return;
        };
        self.push_undo("Gerar verbas rescisórias");
        let comp = r["demissao"]
            .as_str()
            .and_then(|s| s.get(..7))
            .unwrap_or("2026-01")
            .to_owned();
        let fator = self
            .fatores_cache
            .get(&comp)
            .cloned()
            .unwrap_or_else(|| "1".into());
        let juros = self
            .juros_tl_cache
            .get(&comp)
            .cloned()
            .unwrap_or_else(|| "0".into());
        let dias_av = r["aviso_previo"]["dias"].as_u64().unwrap_or(30);
        let id_av = self.unique_verba_id("aviso_previo", &comp);
        self.calc_rows.push(CalcRow {
            competencia: comp.clone(),
            verba: id_av.clone(),
            titulo: format!("Aviso prévio indenizado ({dias_av} dias)"),
            tipo: "calculada".into(),
            base: sal.into(),
            divisor: "30".into(),
            multiplicador: "1".into(),
            quantidade: dias_av.to_string(),
            pago: "0".into(),
            indice: fator.clone(),
            juros_percentual: juros.clone(),
            zerar_negativo: true,
            inc_inss: false,
            inc_irpf: false,
            inc_fgts: true,
            caracteristica: "AVISO_PREVIO".into(),
        });
        self.ensure_fgts_base(&comp, &id_av, &fator);

        if let Some(ult_dec) = r["decimo_terceiro"].as_array().and_then(|a| a.last()) {
            let ano = ult_dec["ano"].as_i64().unwrap_or(2026);
            let avos = ult_dec["avos"].as_u64().unwrap_or(1);
            let id_13 = self.unique_verba_id(&format!("decimo_{ano}"), &comp);
            self.calc_rows.push(CalcRow {
                competencia: comp.clone(),
                verba: id_13.clone(),
                titulo: format!("13º salário proporcional {ano} ({avos}/12)"),
                tipo: "calculada".into(),
                base: sal.into(),
                divisor: "12".into(),
                multiplicador: "1".into(),
                quantidade: avos.to_string(),
                pago: "0".into(),
                indice: fator.clone(),
                juros_percentual: juros.clone(),
                zerar_negativo: true,
                inc_inss: true,
                inc_irpf: true,
                inc_fgts: true,
                caracteristica: "DECIMO_TERCEIRO_SALARIO".into(),
            });
            self.ensure_fgts_base(&comp, &id_13, &fator);
        }
        if let Some(ferias_arr) = r["ferias"].as_array() {
            for f in ferias_arr {
                let ini_f = f["inicio"].as_str().unwrap_or("");
                let fim_f = f["fim"].as_str().unwrap_or("");
                let key = format!("{ini_f}..{fim_f}");
                let status = self
                    .ferias_status
                    .get(&key)
                    .copied()
                    .unwrap_or(FeriasStatus::Indenizar);
                if matches!(status, FeriasStatus::Gozada | FeriasStatus::Prescrita) {
                    continue;
                }
                let avos = f["avos"].as_u64().unwrap_or(1);
                let completo = f["completo"].as_bool().unwrap_or(false);
                let dobro = status == FeriasStatus::EmDobro;
                let id_fer = self.unique_verba_id(
                    if dobro {
                        "ferias_dobro"
                    } else if completo {
                        "ferias_venc"
                    } else {
                        "ferias_prop"
                    },
                    &comp,
                );
                let titulo_f = if dobro {
                    format!(
                        "Férias em dobro ({} a {}, {avos}/12)",
                        format_date_br(ini_f),
                        format_date_br(fim_f)
                    )
                } else if completo {
                    format!(
                        "Férias vencidas ({} a {}, {avos}/12)",
                        format_date_br(ini_f),
                        format_date_br(fim_f)
                    )
                } else {
                    format!("Férias proporcionais ({avos}/12)")
                };
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id_fer.clone(),
                    titulo: titulo_f,
                    tipo: "calculada".into(),
                    base: sal.into(),
                    divisor: "12".into(),
                    multiplicador: if dobro { "2" } else { "1" }.into(),
                    quantidade: avos.to_string(),
                    pago: "0".into(),
                    indice: fator.clone(),
                    juros_percentual: juros.clone(),
                    zerar_negativo: true,
                    inc_inss: false,
                    inc_irpf: false,
                    inc_fgts: false,
                    caracteristica: "FERIAS".into(),
                });
                let id_terco = self.unique_verba_id("terco_ferias", &comp);
                self.calc_rows.push(CalcRow {
                    competencia: comp.clone(),
                    verba: id_terco,
                    titulo: if dobro {
                        "Terço constitucional sobre férias em dobro (1/3)".into()
                    } else {
                        "Terço constitucional de férias (1/3)".into()
                    },
                    tipo: "reflexo".into(),
                    base: id_fer,
                    divisor: "3".into(),
                    multiplicador: "1".into(),
                    quantidade: "1".into(),
                    pago: "0".into(),
                    indice: fator.clone(),
                    juros_percentual: juros.clone(),
                    zerar_negativo: true,
                    inc_inss: false,
                    inc_irpf: false,
                    inc_fgts: false,
                    caracteristica: "FERIAS".into(),
                });
            }
        }
        self.recalc_pipeline(true);
        self.view = View::Verbas;
        self.notify(
            "Verbas rescisórias adicionadas conforme situação das férias (Ctrl+Z para desfazer).",
            false,
        );
    }

    /// Aplica um regime jurídico completo de Correção Monetária + Juros (com múltiplas fases editáveis).
    pub fn aplicar_preset_juros(&mut self, preset: &str, aplicar_verbas: bool) {
        let adm = {
            let d = normalizar_data_br(&self.admissao);
            if d.len() == 10 {
                d
            } else {
                "2025-01-01".into()
            }
        };
        let aj = {
            let d = normalizar_data_br(&self.ajuizamento);
            if d.len() == 10 {
                d
            } else {
                "2026-02-15".into()
            }
        };
        let aj_mm = aj.get(..7).unwrap_or("2026-02").to_owned();
        self.idx_combinar.clear();
        self.idx_marco = aj_mm.clone();
        self.juros_preset_ativo = preset.to_owned();

        match preset {
            // Padrão vigente na SEEx/TRT4 e SBDI-1 TST (E-ED-RR-713-03.2010.5.04.0029):
            // Lei 14.905/2024 supera a SELIC isolada da ADC 58 a partir de 30/08/2024 -> IPCA + Taxa Legal.
            "lei_14905_seex" => {
                self.idx_indice = "ipcae".into();
                self.idx_regra = "mes_subsequente".into();
                self.idx_lei_14905 = true;
                self.pjc_sem_juros_selic = true;
                if aj.as_str() < "2024-08-30" {
                    self.idx_transicoes = vec![
                        TransicaoIndiceImportada {
                            indice: "selic_fazenda".into(),
                            a_partir_de: aj.clone(),
                        },
                        TransicaoIndiceImportada {
                            indice: "ipca".into(),
                            a_partir_de: "2024-08-30".into(),
                        },
                    ];
                    self.juros_fases = vec![
                        FaseJuros {
                            juros: TipoJuros::TrdSimples,
                            a_partir_de: adm,
                            taxa_mensal: None,
                            aplicar_pre_judicial: true,
                        },
                        FaseJuros {
                            juros: TipoJuros::SemJuros,
                            a_partir_de: aj,
                            taxa_mensal: None,
                            aplicar_pre_judicial: false,
                        },
                        FaseJuros {
                            juros: TipoJuros::TaxaLegal,
                            a_partir_de: "2024-08-30".into(),
                            taxa_mensal: None,
                            aplicar_pre_judicial: false,
                        },
                    ];
                } else {
                    self.idx_transicoes = vec![TransicaoIndiceImportada {
                        indice: "ipca".into(),
                        a_partir_de: aj.clone(),
                    }];
                    self.juros_fases = vec![
                        FaseJuros {
                            juros: TipoJuros::TrdSimples,
                            a_partir_de: adm,
                            taxa_mensal: None,
                            aplicar_pre_judicial: true,
                        },
                        FaseJuros {
                            juros: TipoJuros::TaxaLegal,
                            a_partir_de: aj,
                            taxa_mensal: None,
                            aplicar_pre_judicial: false,
                        },
                    ];
                }
            }
            "ipca_taxa_legal" => {
                self.idx_indice = "ipca".into();
                self.idx_regra = "mes_subsequente".into();
                self.idx_lei_14905 = true;
                self.idx_transicoes.clear();
                let marco_tl = if aj.as_str() > "2024-08-30" {
                    aj
                } else {
                    "2024-08-30".into()
                };
                self.juros_fases = vec![FaseJuros {
                    juros: TipoJuros::TaxaLegal,
                    a_partir_de: marco_tl,
                    taxa_mensal: None,
                    aplicar_pre_judicial: false,
                }];
            }
            "adc58" => {
                self.idx_indice = "ipcae".into();
                self.idx_regra = "mes_subsequente".into();
                self.idx_lei_14905 = false;
                self.pjc_sem_juros_selic = true;
                self.idx_transicoes = vec![TransicaoIndiceImportada {
                    indice: "selic_fazenda".into(),
                    a_partir_de: aj.clone(),
                }];
                self.juros_fases = vec![
                    FaseJuros {
                        juros: TipoJuros::TrdSimples,
                        a_partir_de: adm,
                        taxa_mensal: None,
                        aplicar_pre_judicial: true,
                    },
                    FaseJuros {
                        juros: TipoJuros::SemJuros,
                        a_partir_de: aj,
                        taxa_mensal: None,
                        aplicar_pre_judicial: false,
                    },
                ];
            }
            "padrao_1am" => {
                self.idx_indice = "ipcae".into();
                self.idx_regra = "mes_subsequente".into();
                self.idx_lei_14905 = false;
                self.idx_transicoes.clear();
                self.juros_fases = vec![FaseJuros {
                    juros: TipoJuros::JurosPadrao1Am,
                    a_partir_de: aj,
                    taxa_mensal: None,
                    aplicar_pre_judicial: false,
                }];
            }
            "fazenda_publica" => {
                self.idx_indice = "ipcae".into();
                self.idx_regra = "mes_subsequente".into();
                self.idx_lei_14905 = true;
                self.idx_transicoes = vec![
                    TransicaoIndiceImportada {
                        indice: "selic_fazenda".into(),
                        a_partir_de: "2021-12-09".into(),
                    },
                    TransicaoIndiceImportada {
                        indice: "ipca".into(),
                        a_partir_de: "2024-08-30".into(),
                    },
                ];
                self.juros_fases = vec![
                    FaseJuros {
                        juros: TipoJuros::FazendaPublica,
                        a_partir_de: adm,
                        taxa_mensal: None,
                        aplicar_pre_judicial: false,
                    },
                    FaseJuros {
                        juros: TipoJuros::SemJuros,
                        a_partir_de: "2021-12-09".into(),
                        taxa_mensal: None,
                        aplicar_pre_judicial: false,
                    },
                    FaseJuros {
                        juros: TipoJuros::TaxaLegal,
                        a_partir_de: "2024-08-30".into(),
                        taxa_mensal: None,
                        aplicar_pre_judicial: false,
                    },
                ];
            }
            "jam_fgts" => {
                self.idx_indice = "jam".into();
                self.idx_regra = "mes_vencimento".into();
                self.idx_lei_14905 = false;
                self.idx_transicoes.clear();
                self.juros_fases = vec![FaseJuros {
                    juros: TipoJuros::SemJuros,
                    a_partir_de: adm,
                    taxa_mensal: None,
                    aplicar_pre_judicial: false,
                }];
            }
            _ => {}
        }

        if aplicar_verbas && !self.calc_rows.is_empty() {
            self.apply_indices_to_calc();
        } else {
            self.run_indices(true);
        }
    }

    /// Atalho compatível com chamadas anteriores: ativa o regime vigente da Lei 14.905/2024 (SEEx/TRT4 + TST).
    pub fn aplicar_preset_lei_14905(&mut self) {
        self.aplicar_preset_juros("lei_14905_seex", true);
    }

    pub fn add_transicao_indice(&mut self) {
        self.juros_preset_ativo = "personalizado".into();
        let next_mm = self
            .idx_transicoes
            .last()
            .map(|t| t.a_partir_de.clone())
            .unwrap_or_else(|| "2024-09".into());
        self.idx_transicoes.push(TransicaoIndiceImportada {
            indice: "ipca".into(),
            a_partir_de: next_mm,
        });
    }

    pub fn add_fase_juros(&mut self) {
        self.juros_preset_ativo = "personalizado".into();
        let next_dt = if self.juros_fases.is_empty() {
            let aj = normalizar_data_br(&self.ajuizamento);
            if aj.len() == 10 {
                aj
            } else {
                "2024-08-30".into()
            }
        } else {
            "2024-08-30".into()
        };
        self.juros_fases.push(FaseJuros {
            juros: TipoJuros::TaxaLegal,
            a_partir_de: next_dt,
            taxa_mensal: None,
            aplicar_pre_judicial: false,
        });
    }

    pub fn run_indices(&mut self, silent: bool) -> bool {
        let mut payload = json!({
            "indice": self.idx_indice,
            "inicio": self.idx_inicio.trim(),
            "fim": self.idx_fim.trim(),
            "regra": self.idx_regra,
            "ignorar_negativos": self.idx_sem_neg,
            "resumo": false,
        });
        let dt_aj = normalizar_data_br(&self.ajuizamento);
        let dt_liq = normalizar_data_br(&self.data_liquidacao);
        if dt_aj.len() == 10 {
            payload["data_ajuizamento"] = json!(dt_aj);
        }
        if dt_liq.len() == 10 {
            payload["data_liquidacao"] = json!(dt_liq);
        }

        if !self.idx_transicoes.is_empty() {
            let trans: Vec<Value> = self
                .idx_transicoes
                .iter()
                .filter_map(|t| {
                    let dt = normalizar_data_br(&t.a_partir_de);
                    let valor_data = if dt.len() == 10 {
                        dt
                    } else {
                        normalizar_competencia_br(&t.a_partir_de)?
                    };
                    Some(json!({"indice": t.indice, "a_partir_de": valor_data}))
                })
                .collect();
            if !trans.is_empty() {
                payload["transicoes"] = Value::Array(trans);
            }
        } else if !self.idx_combinar.is_empty() {
            payload["combinar_com"] = json!(self.idx_combinar);
            payload["a_partir_de"] = json!(self.idx_marco.trim());
        }

        if !self.juros_fases.is_empty()
            && !matches!(
                self.idx_indice.as_str(),
                "jam" | "selic_diaria" | "unica_jt_diaria" | "tuacdt" | "taxa_legal"
            )
        {
            let fases_norm: Vec<FaseJuros> = self
                .juros_fases
                .iter()
                .map(|f| FaseJuros {
                    juros: f.juros,
                    a_partir_de: normalizar_data_br(&f.a_partir_de),
                    taxa_mensal: f.taxa_mensal.as_deref().map(normalizar_decimal_br),
                    aplicar_pre_judicial: f.aplicar_pre_judicial,
                })
                .collect();
            payload["fases_juros"] = json!(fases_norm);
        } else if self.idx_lei_14905
            && !matches!(
                self.idx_indice.as_str(),
                "jam" | "selic_diaria" | "unica_jt_diaria" | "tuacdt" | "taxa_legal"
            )
        {
            let tl_inicio = if dt_aj.len() == 10 && dt_aj.as_str() > "2024-08-30" {
                dt_aj.as_str()
            } else {
                "2024-08-30"
            };
            payload["incluir_juros_taxa_legal"] = json!(true);
            payload["juros_taxa_legal_a_partir_de"] = json!(tl_inicio);
        }

        match self.ctx.executar("indices", payload) {
            Ok(r) => {
                if let Some(map) = r["fatores"].as_object() {
                    for (k, v) in map {
                        if let Some(vs) = v.as_str() {
                            self.fatores_cache.insert(k.clone(), vs.to_owned());
                        }
                    }
                }
                self.juros_tl_cache.clear();
                if let Some(jmap) = r["juros_percentuais"].as_object() {
                    for (k, v) in jmap {
                        if let Some(vs) = v.as_str() {
                            self.juros_tl_cache.insert(k.clone(), vs.to_owned());
                        }
                    }
                }
                let var = r["variacao_percentual"].as_str().unwrap_or("0").to_owned();
                self.last_indices = Some(r);
                self.err_indices = None;
                self.run_conformidade();
                if !silent {
                    self.notify(format!("Correção e juros simulados (+{var}%)."), false);
                }
                true
            }
            Err(e) => {
                self.err_indices = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
                false
            }
        }
    }

    pub fn apply_indices_to_calc(&mut self) {
        let mut comps: Vec<String> = self
            .calc_rows
            .iter()
            .map(|r| r.competencia.trim().to_owned())
            .chain(
                self.fgts_rows
                    .iter()
                    .map(|f| f.competencia.trim().to_owned()),
            )
            .filter(|c| c.len() == 7)
            .collect();
        comps.sort();
        if comps.is_empty() {
            self.notify("Adicione verbas antes de aplicar índices e juros.", true);
            return;
        }
        self.idx_inicio = comps[0].clone();
        if self.idx_fim < *comps.last().unwrap() {
            self.idx_fim = comps.last().unwrap().clone();
        }
        if self.run_indices(true) {
            self.push_undo("Aplicar correção e juros às verbas");
            for r in &mut self.calc_rows {
                let comp = r.competencia.trim();
                if let Some(f) = self.fatores_cache.get(comp) {
                    r.indice = f.clone();
                }
                if !self.juros_tl_cache.is_empty() {
                    if let Some(j) = self.juros_tl_cache.get(comp) {
                        r.juros_percentual = j.clone();
                    }
                } else if self
                    .juros_fases
                    .iter()
                    .all(|f| f.juros == TipoJuros::SemJuros)
                    || (self.idx_combinar == "selic_fazenda" && self.pjc_sem_juros_selic)
                {
                    r.juros_percentual = "0".into();
                }
            }
            for fg in &mut self.fgts_rows {
                if let Some(f) = self.fatores_cache.get(fg.competencia.trim()) {
                    fg.indice = f.clone();
                }
            }
            self.recalc_pipeline(true);
            let reg = self.regime_indices_curto();
            self.notify(format!("Aplicado às verbas e FGTS: {reg}."), false);
        }
    }

    pub fn run_encargos_manual(&mut self, silent: bool) {
        let payload = json!({
            "competencia": self.enc_comp.trim(),
            "base_inss": if self.enc_inss.trim().is_empty() { "0" } else { self.enc_inss.trim() },
            "bruto_irpf": if self.enc_irpf.trim().is_empty() { "0" } else { self.enc_irpf.trim() },
            "juros_mora": if self.enc_juros.trim().is_empty() { "0" } else { self.enc_juros.trim() },
            "incluir_juros_no_irpf": self.enc_inc_juros,
            "deduzir_inss": self.enc_deduz_inss,
            "dependentes": self.enc_deps.trim().parse::<u16>().unwrap_or(0),
            "outras_deducoes": if self.enc_outras.trim().is_empty() { "0" } else { self.enc_outras.trim() },
            "meses_rra": self.enc_rra.trim().parse::<u32>().unwrap_or(1).max(1),
        });
        match self.ctx.executar("encargos", payload) {
            Ok(r) => {
                let inss_v = r["inss"]["contribuicao"]
                    .as_str()
                    .unwrap_or("0.00")
                    .to_owned();
                let ir_v = r["irpf"]["devido"].as_str().unwrap_or("0.00").to_owned();
                self.fec_inss_rec = inss_v.clone();
                self.fec_irpf = ir_v.clone();
                self.last_encargos = Some(r);
                self.err_encargos = None;
                self.run_fechamento(true);
                if !silent {
                    self.notify(
                        format!("INSS {} · IRPF {}", format_brl(&inss_v), format_brl(&ir_v)),
                        false,
                    );
                }
            }
            Err(e) => {
                self.err_encargos = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
            }
        }
    }

    pub fn run_beneficio(&mut self) {
        let mut payload = json!({
            "tipo": self.ben_tipo,
            "competencia": self.ben_comp.trim(),
            "quantidade": self.ben_qtd.trim().parse::<u32>().unwrap_or(0),
            "elegivel": self.ben_eleg,
        });
        if self.ben_tipo != "seguro_domestico" {
            payload["remuneracao"] = json!(self.ben_rem.trim());
        }
        if self.ben_tipo == "salario_familia" {
            if !self.ben_adm.trim().is_empty() {
                payload["admissao"] = json!(self.ben_adm.trim());
            }
            if !self.ben_dem.trim().is_empty() {
                payload["demissao"] = json!(self.ben_dem.trim());
            }
        }
        match self.ctx.executar("beneficios", payload) {
            Ok(r) => {
                let tot = r["total"].as_str().map(format_brl).unwrap_or_default();
                self.last_beneficio = Some(r);
                self.err_beneficio = None;
                self.notify(format!("Valor apurado: {tot}"), false);
            }
            Err(e) => {
                self.err_beneficio = Some(e.clone());
                self.notify(e, true);
            }
        }
    }

    pub fn run_fechamento(&mut self, silent: bool) {
        let norm_dec = |s: &str| {
            let v = normalizar_decimal_br(s);
            if v.is_empty() { "0".into() } else { v }
        };
        let mut payload = json!({
            "competencia_liquidacao": self.fec_comp.trim(),
            "principal_com_juros": norm_dec(&self.fec_princ),
            "fgts_corrigido": norm_dec(&self.fec_fgts),
            "aliquota_multa_fgts": self.fec_aliq_multa,
            "multa_art_467_fgts": self.fec_467,
            "fgts_compoe_principal": self.fec_fgts_comp,
            "outras_parcelas_reclamante": norm_dec(&self.fec_outras),
            "inss_reclamante": norm_dec(&self.fec_inss_rec),
            "inss_reclamado": norm_dec(&self.fec_inss_pat),
            "irpf_reclamante": norm_dec(&self.fec_irpf),
            "previdencia_privada": norm_dec(&self.fec_prev_priv),
            "pensao_alimenticia": norm_dec(&self.fec_pensao),
            "honorarios_percentual": norm_dec(&self.fec_hon_pct),
            "base_honorarios": self.fec_hon_base,
            "calcular_custas": self.fec_custas,
            "aplicar_teto_custas_reforma": self.fec_teto,
            "custas_pagas_anteriormente": norm_dec(&self.fec_custas_pagas),
            "multas_indenizacoes": self.multas_indenizacoes,
            "honorarios_extras": self.honorarios_extras,
        });
        if !self.fec_base_multa.trim().is_empty() {
            payload["base_multa_fgts"] = json!(self.fec_base_multa.trim());
        }
        match self.ctx.executar("fechamento", payload) {
            Ok(r) => {
                let liq = r["resumo"]["liquido_reclamante"]
                    .as_str()
                    .map(format_brl)
                    .unwrap_or_default();
                self.last_fechamento = Some(r);
                self.err_fechamento = None;
                self.run_conformidade();
                if !silent {
                    self.notify(format!("Fechamento atualizado. Líquido: {liq}"), false);
                }
            }
            Err(e) => {
                self.err_fechamento = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
            }
        }
    }

    pub fn run_conformidade(&mut self) {
        let usa_taxa_legal = self.idx_lei_14905
            || self
                .juros_fases
                .iter()
                .any(|f| f.juros == TipoJuros::TaxaLegal);
        let ultimo_ind = self
            .idx_transicoes
            .last()
            .map(|t| t.indice.as_str())
            .or_else(|| (!self.idx_combinar.is_empty()).then_some(self.idx_combinar.as_str()));
        let mut payload = json!({
            "tribunal": self.conf_tribunal,
            "situacao": self.conf_situacao,
            "cenario": {
                "data_ajuizamento": if self.ajuizamento.trim().is_empty() { Value::Null } else { json!(self.ajuizamento.trim()) },
                "data_demissao": if self.demissao.trim().is_empty() { Value::Null } else { json!(self.demissao.trim()) },
                "competencia_inicio": self.calc_rows.first().map(|r| r.competencia.as_str()),
                "indice": self.idx_indice,
                "combinar_com": ultimo_ind.map(|s| json!(s)).unwrap_or(Value::Null),
                "regra_indice": self.idx_regra,
                "base_honorarios": self.fec_hon_base,
                "abatimento_global_he": self.he_global_oj415,
                "aplicar_teto_custas_reforma": self.fec_teto,
                "juros_cumulados_com_selic": self.val_juros_selic,
                "repercutir_rsr_pre_2023": self.val_rsr_pre_2023,
                "incluir_juros_no_irpf": self.enc_inc_juros,
                "juros_sobre_astreintes": self.val_astreintes,
                "usa_lei_14905_taxa_legal": usa_taxa_legal,
            }
        });
        if !self.conf_busca.trim().is_empty() {
            payload["busca"] = json!(self.conf_busca.trim());
        }
        if let Ok(r) = self.ctx.executar("conformidade", payload) {
            self.last_conformidade = Some(r);
        }
    }

    pub fn run_tabela(&mut self) {
        let mut payload = json!({});
        if !self.tab_nome.trim().is_empty() {
            payload["tabela"] = json!(self.tab_nome.trim());
        }
        if !self.tab_comp.trim().is_empty() {
            payload["competencia"] = json!(self.tab_comp.trim());
        }
        match self.ctx.executar("tabelas", payload) {
            Ok(r) => self.tab_result_text = serde_json::to_string_pretty(&r).unwrap_or_default(),
            Err(e) => self.tab_result_text = format!("Erro: {e}"),
        }
    }

    pub fn run_lote(&mut self) {
        match serde_json::from_str::<Value>(&self.lote_json) {
            Ok(val) => match self.ctx.executar("lote", val) {
                Ok(r) => {
                    self.lote_steps = r["ordem"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|x| {
                                    (
                                        x["id"].as_str().unwrap_or("").to_owned(),
                                        x["operacao"].as_str().unwrap_or("").to_owned(),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let n = self.lote_steps.len();
                    self.lote_output = serde_json::to_string_pretty(&r).unwrap_or_default();
                    self.err_lote = None;
                    self.notify(format!("Lote concluído ({n} etapas)."), false);
                }
                Err(e) => {
                    self.err_lote = Some(e.clone());
                    self.lote_output = format!("Erro: {e}");
                    self.notify(e, true);
                }
            },
            Err(e) => {
                let m = format!("JSON inválido: {e}");
                self.err_lote = Some(m.clone());
                self.notify(m, true);
            }
        }
    }

    pub fn build_pjc_request(&self) -> Result<pjc_export::ExportarPjc, String> {
        let calc = self.build_calc_payload();
        let ocorrencias = calc["ocorrencias"].as_array().cloned().unwrap_or_default();
        if ocorrencias.is_empty() {
            return Err("Adicione ao menos uma verba antes de exportar o arquivo .pjc.".into());
        }
        let mut metas = serde_json::Map::new();
        for row in &self.calc_rows {
            metas.entry(row.verba.clone()).or_insert_with(|| {
                let ocor_pag = match row.caracteristica.as_str() {
                    "AVISO_PREVIO" | "FERIAS" => "DESLIGAMENTO",
                    "DECIMO_TERCEIRO_SALARIO" => "DEZEMBRO",
                    _ => "MENSAL",
                };
                json!({
                    "titulo": row.titulo.to_uppercase(),
                    "incidencia_inss": row.inc_inss,
                    "incidencia_irpf": row.inc_irpf,
                    "incidencia_fgts": row.inc_fgts,
                    "caracteristica": row.caracteristica,
                    "ocorrencia_pagamento": ocor_pag,
                })
            });
        }
        let mut processo = serde_json::Map::new();
        if !self.numero_cnj.trim().is_empty() {
            processo.insert("numero_cnj".into(), json!(self.numero_cnj.trim()));
        }
        if !self.reclamante.trim().is_empty() {
            processo.insert("reclamante".into(), json!(self.reclamante.trim()));
        }
        if !self.reclamado.trim().is_empty() {
            processo.insert("reclamado".into(), json!(self.reclamado.trim()));
        }
        let hon_pct: f64 = self.fec_hon_pct.trim().parse().unwrap_or(0.0);
        let honorarios = if hon_pct > 0.0 {
            vec![json!({
                "descricao": "Honorários Advocatícios",
                "devedor": "reclamado",
                "nome_credor": "ADVOGADO DO RECLAMANTE",
                "percentual": self.fec_hon_pct.trim(),
                "base": self.fec_hon_base,
            })]
        } else {
            Vec::new()
        };
        fn ind_pjc(s: &str) -> &str {
            match s {
                "unica_jt_mensal" => "tabela_unica_jt_mensal",
                "unica_jt_diaria" => "tabela_unica_jt_diario",
                "selic_diaria" => "selic_bacen",
                "taxa_legal" => "ipca",
                outro => outro,
            }
        }
        fn juros_pjc(j: TipoJuros) -> &'static str {
            match j {
                TipoJuros::SemJuros => "sem_juros",
                TipoJuros::TaxaLegal => "taxa_legal",
                TipoJuros::JurosPadrao1Am | TipoJuros::TaxaFixaMensal => "juros_padrao",
                TipoJuros::TrdSimples => "trd_simples",
                TipoJuros::FazendaPublica => "fazenda_publica",
                TipoJuros::SelicFazenda => "selic_fazenda",
            }
        }
        let combs_ind: Vec<Value> = self
            .idx_transicoes
            .iter()
            .filter_map(|t| {
                let d = normalizar_data_br(&t.a_partir_de);
                let data_pjc = if d.len() == 10 {
                    d
                } else {
                    let mm = normalizar_competencia_br(&t.a_partir_de)?;
                    format!("{mm}-01")
                };
                Some(json!({"indice": ind_pjc(&t.indice), "a_partir_de": data_pjc}))
            })
            .collect();
        let juros_base = self
            .juros_fases
            .first()
            .map(|f| juros_pjc(f.juros))
            .unwrap_or(if self.idx_lei_14905 {
                "taxa_legal"
            } else {
                "trd_simples"
            });
        let juros_pre = self
            .juros_fases
            .first()
            .is_some_and(|f| f.aplicar_pre_judicial);
        let combs_jur: Vec<Value> = self
            .juros_fases
            .iter()
            .skip(1)
            .filter_map(|f| {
                let d = normalizar_data_br(&f.a_partir_de);
                (d.len() == 10).then(|| json!({"juros": juros_pjc(f.juros), "a_partir_de": d}))
            })
            .collect();
        let ind2 = if !combs_ind.is_empty() || self.idx_combinar.is_empty() {
            Value::Null
        } else {
            json!(ind_pjc(&self.idx_combinar))
        };

        let multas_pjc: Vec<Value> = self
            .multas_indenizacoes
            .iter()
            .filter_map(|m| {
                let v = normalizar_decimal_br(&m.valor_corrigido);
                let ok = v.parse::<D>().ok().is_some_and(|d| d > D::zero());
                ok.then(|| {
                    json!({
                        "descricao": m.descricao,
                        "valor": v,
                        "devedor": match m.devedor {
                            DevedorItem::Reclamado => "reclamado",
                            DevedorItem::Reclamante => "reclamante",
                        },
                        "aplicar_juros": normalizar_decimal_br(&m.juros_mora).parse::<D>().ok().is_some_and(|d| d > D::zero()),
                    })
                })
            })
            .collect();
        let custas_pagas_pjc: Vec<Value> = {
            let cp = normalizar_decimal_br(&self.fec_custas_pagas);
            if cp.parse::<D>().ok().is_some_and(|d| d > D::zero()) {
                let dt = normalizar_data_br(&self.ajuizamento);
                vec![json!({
                    "data": if dt.len() == 10 { dt } else { "2026-01-01".into() },
                    "valor": cp,
                })]
            } else {
                Vec::new()
            }
        };
        let faltas_pjc: Vec<Value> = self
            .faltas_csv
            .split([',', ';', '\n'])
            .map(|s| normalizar_data_br(s.trim()))
            .filter(|s| s.len() == 10)
            .map(|d| {
                json!({
                    "inicio": d,
                    "fim": d,
                    "justificada": false,
                })
            })
            .collect();
        let cfg_inss = self.config_inss_patronal();
        let emp_fix = normalizar_decimal_br(&cfg_inss.aliquota_empresa);
        let rat_fix = normalizar_decimal_br(&cfg_inss.aliquota_rat);
        let ter_fix = normalizar_decimal_br(&cfg_inss.aliquota_terceiros);

        let val = json!({
            "admissao": self.admissao.trim(),
            "demissao": if self.demissao.trim().is_empty() { Value::Null } else { json!(self.demissao.trim()) },
            "ajuizamento": self.ajuizamento.trim(),
            "data_liquidacao": if self.data_liquidacao.trim().is_empty() { Value::Null } else { json!(self.data_liquidacao.trim()) },
            "uf": self.uf,
            "carga_horaria": if self.carga_horaria.trim().is_empty() { "220.0" } else { self.carga_horaria.trim() },
            "sabado_util": self.sabado_util,
            "projetar_aviso": self.projetar_aviso,
            "zerar_negativo": self.zerar_negativo_padrao,
            "regime_parcial": self.regime_parcial,
            "regra_indice": self.idx_regra,
            "dia_fechamento_mes": self.jornada.dia_fechamento_mes,
            "ultima_remuneracao": if self.salario_mensal.trim().is_empty() { Value::Null } else { json!(self.salario_mensal.trim()) },
            "processo": processo,
            "atualizacao": {
                "indice_principal": ind_pjc(&self.idx_indice),
                "combinar_com": ind2,
                "a_partir_de": if ind2.is_null() { Value::Null } else { json!(self.ajuizamento.trim()) },
                "combinacoes_indices": combs_ind,
                "juros": juros_base,
                "combinacoes_juros": combs_jur,
                "excecoes_juros": self.excecoes_juros,
                "juros_fase_pre_judicial": juros_pre,
                "sem_juros_apos_marco": self.pjc_sem_juros_selic,
                "ignorar_taxa_negativa": self.idx_sem_neg,
                "fgts_usar_jam": self.idx_indice == "jam",
            },
            "ocorrencias": calc["ocorrencias"],
            "fgts": calc["fgts"],
            "metadados_verbas": metas,
            "fgts_parametros": {
                "aliquota": "8",
                "aliquota_multa": self.fec_aliq_multa,
                "multa_art_467": self.fec_467,
                "compor_principal": self.fec_fgts_comp,
            },
            "inss_parametros": {
                "apurar_segurado": true,
                "cobrar_reclamante": true,
                "limitar_teto": true,
                "tipo_aliquota_empregador": cfg_inss.tipo,
                "aliquota_empresa": if emp_fix.is_empty() { Value::Null } else { json!(emp_fix) },
                "aliquota_rat": if rat_fix.is_empty() { Value::Null } else { json!(rat_fix) },
                "aliquota_terceiros": if ter_fix.is_empty() || ter_fix == "0" || ter_fix == "0.00" { Value::Null } else { json!(ter_fix) },
                "periodos_simples": cfg_inss.periodos_simples,
                "aliquotas_por_periodos": cfg_inss.aliquotas_por_periodos,
                "apurar_salarios_pagos": cfg_inss.apurar_sobre_salarios_pagos,
                "aplicar_lei_11941": cfg_inss.aplicar_lei_11941,
                "aplicar_multa_lei_11941": cfg_inss.aplicar_multa_lei_11941,
            },
            "irpf_parametros": {
                "apurar": true,
                "incidir_sobre_juros_mora": self.enc_inc_juros,
                "deduzir_inss_reclamante": self.enc_deduz_inss,
                "tributacao_exclusiva": self.enc_trib_excl_13,
                "aposentado_maior_65": self.enc_apos_65,
                "dependentes": self.enc_deps.trim().parse::<u16>().unwrap_or(0),
            },
            "custas_parametros": {
                "calcular_reclamado": self.fec_custas,
                "custas_pagas_reclamado": custas_pagas_pjc,
            },
            "honorarios": honorarios,
            "multas": multas_pjc,
            "ferias": self.ferias_periodos_pjc,
            "faltas": faltas_pjc,
            "excecoes_carga_horaria": self.excecoes_carga_horaria,
            "excecoes_sabado": self.excecoes_sabado,
        });
        serde_path_to_error::deserialize(val).map_err(|e| format!("Parâmetro inválido: {e}"))
    }

    pub fn build_pjc_export(&self) -> Result<pjc_export::PjcGerado, String> {
        let req = self.build_pjc_request()?;
        pjc_export::gerar(&req)
    }

    pub fn run_pjc_pre_validacao(&mut self) -> Vec<AvisoPreExportacao> {
        let avisos = match self.build_pjc_request() {
            Ok(req) => pjc_export::validar_pre_exportacao(&req),
            Err(e) => vec![AvisoPreExportacao {
                nivel: "erro".into(),
                campo: "calculo".into(),
                mensagem: e,
            }],
        };
        self.pjc_pre_avisos = avisos.clone();
        avisos
    }

    pub fn load_pjc_bytes(&mut self, bytes: Vec<u8>, nome: String) {
        let op = ConsultaPjc {
            arquivo: nome.clone(),
            verba: None,
            inicio: 0,
            limite: Some(200),
        };
        match (
            auditoria::consultar(&bytes, &op, false),
            auditoria::consultar(&bytes, &op, true),
        ) {
            (Ok(insp), Ok(aud)) => {
                let div = aud["auditoria"]["divergentes"].as_u64().unwrap_or(0);
                let conf = aud["auditoria"]["conferidas"].as_u64().unwrap_or(0);
                self.pjc_bytes = Some(bytes);
                self.pjc_name = nome.clone();
                self.pjc_inspect = Some(insp);
                self.pjc_audit = Some(aud);
                self.pjc_verba_detalhe = None;
                self.err_pjc = None;
                self.notify(
                    format!("{nome}: {conf} conferida(s), {div} divergência(s)."),
                    div > 0,
                );
            }
            (Err(e), _) | (_, Err(e)) => {
                self.err_pjc = Some(e.clone());
                self.notify(e, true);
            }
        }
    }

    pub fn load_sample_pjc(&mut self) {
        let bytes = include_bytes!("../../exemplos/amostra.pjc").to_vec();
        self.load_pjc_bytes(bytes, "amostra.pjc".into());
        self.view = View::AuditarPjc;
    }

    pub fn inspect_pjc_verba(&mut self, num: usize) {
        let Some(bytes) = &self.pjc_bytes else { return };
        let op = ConsultaPjc {
            arquivo: self.pjc_name.clone(),
            verba: Some(num),
            inicio: 0,
            limite: Some(150),
        };
        match auditoria::consultar(bytes, &op, false) {
            Ok(v) => self.pjc_verba_detalhe = Some(v),
            Err(e) => self.notify(e, true),
        }
    }

    pub fn import_pjc_verba_to_calc(&mut self) {
        let Some(d) = self.pjc_verba_detalhe.clone() else {
            return;
        };
        let num = d["verba"]["numero"].as_u64().unwrap_or(1);
        let titulo = d["verba"]["nome"]
            .as_str()
            .map(title_case_pt)
            .unwrap_or_else(|| format!("Verba #{num} (importada de {})", self.pjc_name));
        let verba_id = format!("verba_pjc_{num}");
        let zerar = d["verba"]["zera_valor_negativo"].as_bool().unwrap_or(true);
        let inc_inss = d["verba"]["incidencia_inss"].as_bool().unwrap_or(false);
        let inc_irpf = d["verba"]["incidencia_irpf"].as_bool().unwrap_or(false);
        let inc_fgts = d["verba"]["incidencia_fgts"].as_bool().unwrap_or(false);
        let caract = d["verba"]["caracteristica"]
            .as_str()
            .unwrap_or("COMUM")
            .to_owned();
        let mut n = 0;
        if let Some(arr) = d["ocorrencias"].as_array() {
            for o in arr {
                let comp = o["data_inicial"]
                    .as_str()
                    .and_then(|s| s.get(..7))
                    .unwrap_or("2026-01")
                    .to_owned();
                let calc = o["valor"].as_str() == Some("CALCULADO");
                let id = self.unique_verba_id(&verba_id, &comp);
                self.calc_rows.push(CalcRow {
                    competencia: comp,
                    verba: id,
                    titulo: titulo.clone(),
                    tipo: if calc { "calculada" } else { "informada" }.into(),
                    base: if calc {
                        o["base"].as_str().unwrap_or("0").into()
                    } else {
                        o["devido"].as_str().unwrap_or("0").into()
                    },
                    divisor: o["divisor"].as_str().unwrap_or("1").into(),
                    multiplicador: o["multiplicador"].as_str().unwrap_or("1").into(),
                    quantidade: o["quantidade"].as_str().unwrap_or("1").into(),
                    pago: o["pago"].as_str().unwrap_or("0").into(),
                    indice: o["indice_acumulado"].as_str().unwrap_or("1").into(),
                    juros_percentual: "0".into(),
                    zerar_negativo: zerar,
                    inc_inss,
                    inc_irpf,
                    inc_fgts,
                    caracteristica: caract.clone(),
                });
                n += 1;
            }
        }
        self.recalc_pipeline(true);
        self.view = View::Verbas;
        self.notify(
            format!("{n} ocorrência(s) importadas para o cálculo."),
            false,
        );
    }

    pub fn import_excel_csv(&mut self) {
        let fix = |s: &str| {
            let t = s.trim();
            if t.contains(',') {
                t.replace('.', "").replace(',', ".")
            } else {
                t.to_owned()
            }
        };
        let mut n = 0;
        for line in self.draft.csv_buf.clone().lines() {
            let cols: Vec<&str> = line.split([';', '\t']).map(str::trim).collect();
            if cols.len() < 3 || cols[0].len() != 7 || cols[0].as_bytes()[4] != b'-' {
                continue;
            }
            let comp = cols[0].to_owned();
            let titulo = if cols[1].is_empty() {
                "Verba importada".into()
            } else {
                cols[1].to_owned()
            };
            let id = self.unique_verba_id(&slugify(&titulo), &comp);
            self.calc_rows.push(CalcRow {
                competencia: comp,
                verba: id,
                titulo,
                tipo: "calculada".into(),
                base: fix(cols[2]),
                divisor: fix(cols.get(3).copied().unwrap_or("1")),
                multiplicador: fix(cols.get(4).copied().unwrap_or("1")),
                quantidade: fix(cols.get(5).copied().unwrap_or("1")),
                pago: fix(cols.get(6).copied().unwrap_or("0")),
                indice: fix(cols.get(7).copied().unwrap_or("1")),
                juros_percentual: fix(cols.get(8).copied().unwrap_or("0")),
                zerar_negativo: true,
                inc_inss: true,
                inc_irpf: true,
                inc_fgts: true,
                caracteristica: "COMUM".into(),
            });
            n += 1;
        }
        self.draft.ativo = None;
        self.draft.csv_buf.clear();
        if n > 0 {
            self.recalc_pipeline(true);
            self.notify(format!("{n} linha(s) importadas."), false);
        } else {
            self.notify(
                "Nenhuma linha válida encontrada. Use: AAAA-MM;Nome;Base;Divisor;...",
                true,
            );
        }
    }

    // Diálogos nativos do Windows (rfd)
    pub fn dialog_abrir_pjc(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Abrir arquivo .PJC")
            .add_filter("PJe-Calc (.pjc)", &["pjc", "PJC"])
            .pick_file()
        {
            match fs::read(&path) {
                Ok(bytes) => {
                    let nome = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("arquivo.pjc")
                        .to_owned();
                    self.load_pjc_bytes(bytes, nome);
                    self.view = View::AuditarPjc;
                }
                Err(e) => self.notify(format!("Não foi possível ler o arquivo: {e}"), true),
            }
        }
    }

    pub fn dialog_salvar_pjc(&mut self) {
        let avisos = self.run_pjc_pre_validacao();
        if !avisos.is_empty() {
            self.show_pjc_checklist = true;
            return;
        }
        self.dialog_salvar_pjc_forcar();
    }

    pub fn dialog_salvar_pjc_forcar(&mut self) {
        self.show_pjc_checklist = false;
        let gerado = match self.build_pjc_export() {
            Ok(g) => g,
            Err(e) => {
                self.notify(e, true);
                return;
            }
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Exportar arquivo .PJC (PJe-Calc 2.16.0)")
            .set_file_name(&gerado.nome_sugerido)
            .add_filter("PJe-Calc (.pjc)", &["pjc"])
            .save_file()
        {
            match fs::write(&path, &gerado.bytes) {
                Ok(()) => {
                    self.pjc_export_status =
                        format!("Salvo em {} ({} bytes)", path.display(), gerado.bytes.len());
                    self.arquivo_atual_path = Some(path.display().to_string());
                    self.salvar_no_historico(None, self.arquivo_atual_path.clone(), true);
                    self.notify("Arquivo .pjc salvo.", false);
                }
                Err(e) => self.notify(format!("Não foi possível salvar: {e}"), true),
            }
        }
    }

    pub fn gerar_e_auditar_pjc(&mut self) {
        match self.build_pjc_export() {
            Ok(g) => {
                self.pjc_export_status = format!("Gerado e conferido ({} bytes)", g.bytes.len());
                self.load_pjc_bytes(g.bytes, g.nome_sugerido);
                self.view = View::AuditarPjc;
            }
            Err(e) => self.notify(e, true),
        }
    }

    /// Duplica uma linha de verba para facilitar lançamentos semelhantes em outro mês.
    pub fn duplicate_calc_row(&mut self, idx: usize) {
        let Some(orig) = self.calc_rows.get(idx).cloned() else {
            return;
        };
        self.push_undo("Duplicar verba");
        let next_id = self.unique_verba_id(&orig.verba, &orig.competencia);
        let mut copia = orig;
        copia.verba = next_id;
        let insert_pos = (idx + 1).min(self.calc_rows.len());
        self.calc_rows.insert(insert_pos, copia);
        self.editing_row = Some(insert_pos);
        self.recalc_pipeline(true);
        self.notify("Verba duplicada. Ajuste os campos desejados.", false);
    }

    /// Converte o estado completo do cálculo em modelo canônico (`calculo-rs-projeto-v2`) sem perda de dados.
    pub fn to_projeto_importado(&self) -> CalculoImportado {
        CalculoImportado {
            formato_origem: "json_projeto_v2".into(),
            versao_origem: Some(crate::api::VERSAO.into()),
            processo: ProcessoImportado {
                numero_cnj: self.numero_cnj.clone(),
                reclamante: self.reclamante.clone(),
                reclamado: self.reclamado.clone(),
            },
            contrato: ContratoImportado {
                admissao: normalizar_data_br(&self.admissao),
                demissao: normalizar_data_br(&self.demissao),
                ajuizamento: normalizar_data_br(&self.ajuizamento),
                data_liquidacao: normalizar_data_br(&self.data_liquidacao),
                uf: self.uf.clone(),
                carga_horaria: normalizar_decimal_br(&self.carga_horaria),
                salario_mensal: normalizar_decimal_br(&self.salario_mensal),
                sabado_util: self.sabado_util,
                projetar_aviso: self.projetar_aviso,
                regime_parcial: self.regime_parcial,
                zerar_negativo: self.zerar_negativo_padrao,
                feriados_csv: self.feriados_csv.clone(),
                faltas_csv: self.faltas_csv.clone(),
                dia_fechamento_mes: self.jornada.dia_fechamento_mes,
                limite_semanal_opcao: self.jornada.limite_semanal_opcao,
                limite_semanal_personalizado: self.jornada.limite_semanal_min.clone(),
                limite_semanal_confirmado: self.jornada.limite_semanal_confirmado,
                limite_diario: self.jornada.limite_diario_min.clone(),
                limites_semanais_por_periodo: self.jornada.limites_semanais_por_periodo.clone(),
                excecoes_carga_horaria: self.excecoes_carga_horaria.clone(),
                excecoes_sabado: self.excecoes_sabado.clone(),
                ferias_periodos: self.ferias_periodos_pjc.clone(),
            },
            atualizacao: AtualizacaoImportada {
                indice_principal: self.idx_indice.clone(),
                combinar_com: self.idx_combinar.clone(),
                marco: self.idx_marco.clone(),
                inicio: self.idx_inicio.clone(),
                fim: self.idx_fim.clone(),
                regra: self.idx_regra.clone(),
                ignorar_negativos: self.idx_sem_neg,
                sem_juros_selic: self.pjc_sem_juros_selic,
                fases_indices: self.idx_transicoes.clone(),
                fases_juros: self.juros_fases.clone(),
                excecoes_juros: self.excecoes_juros.clone(),
            },
            encargos: EncargosImportados {
                automatico: self.enc_auto,
                inss_patronal_pct: self.inss_pat_pct.clone(),
                tipo_aliquota_empregador: self.inss_tipo_emp,
                inss_empresa_pct: self.inss_emp_pct.clone(),
                inss_rat_pct: self.inss_rat_pct.clone(),
                inss_terceiros_pct: self.inss_terc_pct.clone(),
                periodos_simples: self.inss_periodos_simples.clone(),
                aliquotas_por_periodos: self.inss_aliquotas_periodos.clone(),
                apurar_salarios_pagos: self.inss_apurar_salarios_pagos,
                aplicar_lei_11941: self.inss_aplicar_lei_11941,
                aplicar_multa_lei_11941: self.inss_aplicar_multa_lei_11941,
                dependentes_irpf: self.enc_deps.clone(),
                deduzir_inss_irpf: self.enc_deduz_inss,
                incluir_juros_irpf: self.enc_inc_juros,
                tributacao_exclusiva_13: self.enc_trib_excl_13,
                aposentado_maior_65: self.enc_apos_65,
                meses_rra: self.enc_rra.clone(),
            },
            fechamento: FechamentoImportado {
                aliquota_multa_fgts: self.fec_aliq_multa.clone(),
                multa_art_467_fgts: self.fec_467,
                fgts_compoe_principal: self.fec_fgts_comp,
                honorarios_percentual: self.fec_hon_pct.clone(),
                honorarios_base: self.fec_hon_base.clone(),
                calcular_custas: self.fec_custas,
                aplicar_teto_custas: self.fec_teto,
                custas_pagas: self.fec_custas_pagas.clone(),
                outras_parcelas: self.fec_outras.clone(),
                previdencia_privada: self.fec_prev_priv.clone(),
                pensao_alimenticia: self.fec_pensao.clone(),
                multas_indenizacoes: self.multas_indenizacoes.clone(),
                honorarios_extras: self.honorarios_extras.clone(),
            },
            historico_salarial: self.historico_salarial.clone(),
            verbas: self
                .calc_rows
                .iter()
                .map(|r| VerbaImportada {
                    competencia: r.competencia.clone(),
                    verba: r.verba.clone(),
                    titulo: r.titulo.clone(),
                    tipo: r.tipo.clone(),
                    base: r.base.clone(),
                    divisor: r.divisor.clone(),
                    multiplicador: r.multiplicador.clone(),
                    quantidade: r.quantidade.clone(),
                    pago: r.pago.clone(),
                    indice: r.indice.clone(),
                    juros_percentual: r.juros_percentual.clone(),
                    zerar_negativo: r.zerar_negativo,
                    inc_inss: r.inc_inss,
                    inc_irpf: r.inc_irpf,
                    inc_fgts: r.inc_fgts,
                    caracteristica: r.caracteristica.clone(),
                })
                .collect(),
            fgts: self
                .fgts_rows
                .iter()
                .map(|f| FgtsImportado {
                    competencia: f.competencia.clone(),
                    aliquota: f.aliquota.clone(),
                    bases: f.bases.clone(),
                    base_historico: f.base_historico.clone(),
                    depositado: f.depositado.clone(),
                    indice: f.indice.clone(),
                })
                .collect(),
            avisos: Vec::new(),
        }
    }

    /// Aplica um cálculo completo importado (.pjc, .json ou .csv) à área de trabalho e recalcula tudo.
    pub fn apply_imported_calculation(&mut self, imp: CalculoImportado) {
        self.numero_cnj = imp.processo.numero_cnj;
        self.reclamante = imp.processo.reclamante;
        self.reclamado = imp.processo.reclamado;

        self.admissao = imp.contrato.admissao;
        self.demissao = imp.contrato.demissao;
        self.ajuizamento = imp.contrato.ajuizamento;
        self.data_liquidacao = imp.contrato.data_liquidacao;
        self.uf = imp.contrato.uf;
        self.carga_horaria = imp.contrato.carga_horaria;
        self.salario_mensal = imp.contrato.salario_mensal;
        self.sabado_util = imp.contrato.sabado_util;
        self.projetar_aviso = imp.contrato.projetar_aviso;
        self.regime_parcial = imp.contrato.regime_parcial;
        self.zerar_negativo_padrao = imp.contrato.zerar_negativo;
        self.feriados_csv = imp.contrato.feriados_csv;
        self.faltas_csv = imp.contrato.faltas_csv;
        self.excecoes_carga_horaria = imp.contrato.excecoes_carga_horaria;
        self.excecoes_sabado = imp.contrato.excecoes_sabado;
        self.ferias_periodos_pjc = imp.contrato.ferias_periodos;
        let df = imp.contrato.dia_fechamento_mes.clamp(1, 31);
        self.jornada.dia_fechamento_mes = df;
        self.jornada.dia_fechamento_txt = df.to_string();
        self.jornada.limite_semanal_opcao = imp.contrato.limite_semanal_opcao;
        self.jornada.limite_semanal_min =
            if let Some(hhmm) = imp.contrato.limite_semanal_opcao.hhmm_padrao() {
                hhmm.to_owned()
            } else {
                imp.contrato.limite_semanal_personalizado
            };
        if !imp.contrato.limite_diario.trim().is_empty() {
            self.jornada.limite_diario_min = imp.contrato.limite_diario;
        }
        self.jornada.limites_semanais_por_periodo = imp.contrato.limites_semanais_por_periodo;
        self.jornada.mostrar_limites_por_periodo =
            !self.jornada.limites_semanais_por_periodo.is_empty();
        self.jornada.limite_semanal_confirmado = imp.contrato.limite_semanal_confirmado;
        self.jornada.limite_semanal_chave_confirmada = if imp.contrato.limite_semanal_confirmado {
            self.periodo_referencia_limite_semanal(true)
        } else {
            None
        };

        let eh_pjc = imp.formato_origem == "pjc";
        self.idx_indice = imp.atualizacao.indice_principal;
        self.idx_combinar = imp.atualizacao.combinar_com;
        self.idx_marco = imp.atualizacao.marco;
        self.idx_inicio = imp.atualizacao.inicio;
        self.idx_fim = imp.atualizacao.fim;
        self.idx_regra = imp.atualizacao.regra;
        self.idx_sem_neg = imp.atualizacao.ignorar_negativos;
        self.pjc_sem_juros_selic = imp.atualizacao.sem_juros_selic;
        self.idx_transicoes = imp.atualizacao.fases_indices;
        self.juros_fases = imp.atualizacao.fases_juros;
        self.excecoes_juros = imp.atualizacao.excecoes_juros;
        self.idx_lei_14905 = self
            .juros_fases
            .iter()
            .any(|f| f.juros == TipoJuros::TaxaLegal);
        if !self.idx_transicoes.is_empty() {
            self.idx_combinar.clear();
        }

        self.enc_auto = imp.encargos.automatico;
        self.inss_pat_pct = imp.encargos.inss_patronal_pct;
        self.inss_tipo_emp = imp.encargos.tipo_aliquota_empregador;
        self.inss_emp_pct = imp.encargos.inss_empresa_pct;
        self.inss_rat_pct = imp.encargos.inss_rat_pct;
        self.inss_terc_pct = imp.encargos.inss_terceiros_pct;
        self.inss_periodos_simples = imp.encargos.periodos_simples;
        self.inss_aliquotas_periodos = imp.encargos.aliquotas_por_periodos;
        self.inss_apurar_salarios_pagos = imp.encargos.apurar_salarios_pagos;
        self.inss_aplicar_lei_11941 = imp.encargos.aplicar_lei_11941;
        self.inss_aplicar_multa_lei_11941 = imp.encargos.aplicar_multa_lei_11941;
        self.enc_deps = imp.encargos.dependentes_irpf;
        self.enc_deduz_inss = imp.encargos.deduzir_inss_irpf;
        self.enc_inc_juros = imp.encargos.incluir_juros_irpf;
        self.enc_trib_excl_13 = imp.encargos.tributacao_exclusiva_13;
        self.enc_apos_65 = imp.encargos.aposentado_maior_65;
        self.enc_rra = imp.encargos.meses_rra;

        self.fec_aliq_multa = imp.fechamento.aliquota_multa_fgts;
        self.fec_467 = imp.fechamento.multa_art_467_fgts;
        self.fec_fgts_comp = imp.fechamento.fgts_compoe_principal;
        self.fec_hon_pct = imp.fechamento.honorarios_percentual;
        self.fec_hon_base = imp.fechamento.honorarios_base;
        self.fec_custas = imp.fechamento.calcular_custas;
        self.fec_teto = imp.fechamento.aplicar_teto_custas;
        self.fec_custas_pagas = imp.fechamento.custas_pagas;
        self.fec_outras = imp.fechamento.outras_parcelas;
        self.fec_prev_priv = imp.fechamento.previdencia_privada;
        self.fec_pensao = imp.fechamento.pensao_alimenticia;
        self.multas_indenizacoes = imp.fechamento.multas_indenizacoes;
        self.honorarios_extras = imp.fechamento.honorarios_extras;
        self.historico_salarial = imp.historico_salarial;
        if let Some(comp) = self.data_liquidacao.get(..7) {
            self.fec_comp = comp.to_owned();
        }

        self.calc_rows = imp
            .verbas
            .into_iter()
            .map(|v| CalcRow {
                competencia: v.competencia,
                verba: v.verba,
                titulo: v.titulo,
                tipo: v.tipo,
                base: v.base,
                divisor: v.divisor,
                multiplicador: v.multiplicador,
                quantidade: v.quantidade,
                pago: v.pago,
                indice: v.indice,
                juros_percentual: v.juros_percentual,
                zerar_negativo: v.zerar_negativo,
                inc_inss: v.inc_inss,
                inc_irpf: v.inc_irpf,
                inc_fgts: v.inc_fgts,
                caracteristica: v.caracteristica,
            })
            .collect();
        self.fgts_rows = imp
            .fgts
            .into_iter()
            .map(|f| FgtsRow {
                competencia: f.competencia,
                aliquota: f.aliquota,
                bases: f.bases,
                base_historico: f.base_historico,
                depositado: f.depositado,
                indice: f.indice,
            })
            .collect();

        self.expanded_verbas.clear();
        self.editing_row = None;
        self.verba_filter.clear();
        self.run_periodos(true);
        self.run_indices(true);
        // Ao importar .pjc (que armazena as fases de juros no cabeçalho e não por ocorrência),
        // aplica os percentuais de juros apurados quando as ocorrências vierem com juros zerado.
        if eh_pjc
            && !self.juros_tl_cache.is_empty()
            && self.calc_rows.iter().all(|r| r.juros_percentual == "0")
        {
            for r in &mut self.calc_rows {
                if let Some(j) = self.juros_tl_cache.get(r.competencia.trim()) {
                    r.juros_percentual = j.clone();
                }
            }
        }
        self.recalc_pipeline(true);
        self.view = View::Resumo;
    }

    pub fn import_bytes_to_workspace(&mut self, bytes: &[u8], nome: &str) {
        if nome.to_ascii_lowercase().ends_with(".pjc") {
            self.load_pjc_bytes(bytes.to_vec(), nome.to_owned());
        }
        match importar::importar_bytes(bytes, nome, false) {
            Ok(imp) => {
                let n_v = imp.verbas.len();
                let n_fg = imp.fgts.len();
                let fmt = imp.formato_origem.clone();
                self.apply_imported_calculation(imp);
                self.notify(
                    format!(
                        "Cálculo importado ({fmt}): {n_v} verba(s), {n_fg} competência(s) de FGTS."
                    ),
                    false,
                );
            }
            Err(e) => self.notify(format!("Não foi possível importar '{nome}': {e}"), true),
        }
    }

    /// Carrega integralmente o arquivo `.pjc` aberto em `Auditar .pjc` para edição e recálculo.
    pub fn importar_pjc_atual_para_calculo(&mut self) {
        let Some(bytes) = self.pjc_bytes.clone() else {
            self.notify("Abra um arquivo .pjc primeiro.", true);
            return;
        };
        let nome = self.pjc_name.clone();
        match importar::importar_bytes(&bytes, &nome, false) {
            Ok(imp) => {
                let n_v = imp.verbas.len();
                let n_fg = imp.fgts.len();
                self.apply_imported_calculation(imp);
                self.notify(
                    format!("{nome} carregado para edição ({n_v} verba(s), {n_fg} FGTS)."),
                    false,
                );
            }
            Err(e) => self.notify(format!("Não foi possível importar o .pjc: {e}"), true),
        }
    }

    pub fn dialog_importar_calculo(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Importar cálculo (.pjc, .json ou .csv)")
            .add_filter(
                "Cálculos suportados (.pjc, .json, .csv, .tsv)",
                &["pjc", "PJC", "json", "csv", "tsv"],
            )
            .add_filter("PJe-Calc (.pjc)", &["pjc", "PJC"])
            .add_filter("Projeto JSON (.json)", &["json"])
            .add_filter("Planilha CSV/TSV (.csv, .tsv)", &["csv", "tsv"])
            .pick_file()
        {
            match fs::read(&path) {
                Ok(bytes) => {
                    let nome = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("calculo")
                        .to_owned();
                    let full = path.display().to_string();
                    self.import_bytes_to_workspace(&bytes, &nome);
                    self.arquivo_atual_path = Some(full.clone());
                    self.salvar_no_historico(Some(&nome), Some(full), true);
                }
                Err(e) => self.notify(format!("Não foi possível ler o arquivo: {e}"), true),
            }
        }
    }

    pub fn build_relatorio_pdf(&self) -> RelatorioPdf {
        let tab = self.resumo_tabela_data();
        let verbas_resumo = tab
            .verbas
            .iter()
            .map(|v| LinhaVerbaResumoPdf {
                descricao: if v.ocorrencia_indices.len() > 1 {
                    format!("{} ({} meses)", v.titulo, v.ocorrencia_indices.len())
                } else {
                    v.titulo.clone()
                },
                corrigido: v.corrigido.clone(),
                juros: v.juros.clone(),
                total: v.total.clone(),
            })
            .collect();

        let mut ocorrencias = Vec::new();
        if let Some(c) = &self.last_calc
            && let Some(arr) = c["ocorrencias"].as_array()
        {
            for (idx, o) in arr.iter().enumerate() {
                let rm = self.calc_rows.get(idx);
                let titulo = rm
                    .map(|r| r.titulo.clone())
                    .unwrap_or_else(|| o["verba"].as_str().unwrap_or("Verba").to_owned());
                let formula = rm.map(humanize_formula).unwrap_or_else(|| {
                    o["formula"]["expressao"]
                        .as_str()
                        .unwrap_or("Valor informado")
                        .to_owned()
                });
                let corr_str = o["corrigido"]
                    .as_str()
                    .and_then(|s| s.parse::<D>().ok())
                    .map(|d| reais(&centavos(&d)))
                    .unwrap_or_else(|| "0.00".into());
                ocorrencias.push(LinhaOcorrenciaPdf {
                    competencia: o["competencia"].as_str().unwrap_or("").to_owned(),
                    verba: titulo,
                    formula,
                    devido: o["devido"].as_str().unwrap_or("0.00").to_owned(),
                    pago: o["pago"].as_str().unwrap_or("0.00").to_owned(),
                    indice: o["indice"].as_str().unwrap_or("1").to_owned(),
                    corrigido: corr_str,
                    total: o["com_juros"].as_str().unwrap_or("0.00").to_owned(),
                });
            }
        }

        let mut depositos_fgts = Vec::new();
        if let Some(c) = &self.last_calc
            && let Some(arr) = c["depositos"].as_array()
        {
            for d in arr {
                let rd = |k: &str| {
                    d[k].as_str()
                        .and_then(|s| s.parse::<D>().ok())
                        .map(|x| reais(&centavos(&x)))
                        .unwrap_or_else(|| "0.00".into())
                };
                depositos_fgts.push(LinhaFgtsPdf {
                    competencia: d["competencia"].as_str().unwrap_or("").to_owned(),
                    aliquota: format!("{}%", d["aliquota"].as_str().unwrap_or("8")),
                    base: rd("base"),
                    devido: rd("devido"),
                    depositado: rd("depositado"),
                    indice: d["indice"].as_str().unwrap_or("1").to_owned(),
                    corrigido: rd("corrigido"),
                });
            }
        }

        let mut criterios = vec![
            format!(
                "Correção monetária e juros: {}.",
                self.regime_indices_resumo()
            ),
            format!(
                "Época própria: {}. Arredondamento monetário HALF_EVEN (compatível com o PJe-Calc Cidadão 2.16.0).",
                if self.idx_regra == "mes_vencimento" {
                    "próprio mês do vencimento"
                } else {
                    "mês subsequente ao vencimento (Súmula 381 do TST)"
                }
            ),
            format!(
                "INSS patronal configurado em {}%; IRPF apurado {} inclusão dos juros de mora (OJ 400 SDI-1 TST).",
                self.inss_pat_pct,
                if self.enc_inc_juros { "com" } else { "sem" }
            ),
        ];
        if !self.historico_salarial.is_empty() {
            criterios.push(format!(
                "Histórico salarial com {} faixa(s): INSS do empregado apurado pela diferença marginal sobre salários pagos (Súmula 368, III, TST).",
                self.historico_salarial.len()
            ));
        }
        if let Some(conf) = &self.last_conformidade {
            let d = &conf["resumo"]["diagnostico_cenario"];
            let nc = d["nao_conformes"].as_u64().unwrap_or(0);
            let ok = d["conformes"].as_u64().unwrap_or(0);
            criterios.push(if nc == 0 {
                format!("Conferência jurisprudencial (SEEx/TRT4 e TST): {ok} regra(s) verificada(s), sem divergências.")
            } else {
                format!("Conferência jurisprudencial (SEEx/TRT4 e TST): {nc} divergência(s) sinalizada(s) para revisão.")
            });
        }

        RelatorioPdf {
            numero_cnj: self.numero_cnj.clone(),
            reclamante: self.reclamante.clone(),
            reclamado: self.reclamado.clone(),
            uf: self.uf.clone(),
            admissao_br: format_date_br(&self.admissao),
            demissao_br: if self.demissao.trim().is_empty() {
                "em curso".into()
            } else {
                format_date_br(&self.demissao)
            },
            ajuizamento_br: format_date_br(&self.ajuizamento),
            data_liquidacao_br: format_date_br(&self.data_liquidacao),
            regime_atualizacao: self.regime_indices_curto(),
            fonte_tabelas: self.fonte_tabelas.clone(),
            verbas_resumo,
            fgts_depositos: tab.fgts_depositos,
            fgts_multa: tab.fgts_multa,
            fgts_multa_pct: tab.fgts_multa_pct,
            fgts_multa_467: tab.fgts_multa_467,
            fgts_total: tab.fgts_total,
            fgts_compoe_principal: tab.fgts_compoe_principal,
            outras_parcelas: tab.outras_parcelas,
            multas_reclamante_bruto: tab.multas_reclamante_bruto,
            multas_reclamante_bruto_corrigido: tab.multas_reclamante_bruto_corrigido,
            multas_reclamante_bruto_juros: tab.multas_reclamante_bruto_juros,
            multas_reclamado_fora_bruto: tab.multas_reclamado_fora_bruto,
            multas_reclamante_desconto: tab.multas_reclamante_desconto,
            previdencia_privada: tab.previdencia_privada,
            pensao_alimenticia: tab.pensao_alimenticia,
            honorarios_reclamante: tab.honorarios_reclamante,
            honorarios_sucumbenciais_reclamado: tab.honorarios_sucumbenciais_reclamado,
            honorarios_periciais_reclamado: tab.honorarios_periciais_reclamado,
            principal_total: tab.principal_total,
            bruto_corrigido: tab.bruto_corrigido,
            bruto_juros: tab.bruto_juros,
            bruto_total: tab.bruto_total,
            pct_remuneratorio: tab.pct_remuneratorio,
            pct_tributavel: tab.pct_tributavel,
            inss_reclamante: tab.inss_reclamante,
            inss_patronal: tab.inss_patronal,
            inss_total: tab.inss_total,
            irpf_reclamante: tab.irpf_reclamante,
            descontos_reclamante: tab.descontos_reclamante,
            liquido_reclamante: tab.liquido_reclamante,
            honorarios_pct: tab.honorarios_pct,
            honorarios_reclamado: tab.honorarios_reclamado,
            custas_reclamado: tab.custas_reclamado,
            subtotal_sem_custas: tab.subtotal_sem_custas,
            total_reclamado: tab.total_reclamado,
            criterios,
            ocorrencias,
            depositos_fgts,
        }
    }

    pub fn config_inss_patronal(&self) -> ConfigInssPatronal {
        let emp = normalizar_decimal_br(&self.inss_emp_pct);
        let rat = normalizar_decimal_br(&self.inss_rat_pct);
        let ter = normalizar_decimal_br(&self.inss_terc_pct);
        let dliq = normalizar_data_br(&self.data_liquidacao);
        ConfigInssPatronal {
            tipo: self.inss_tipo_emp,
            aliquota_empresa: if emp.is_empty() { "20".into() } else { emp },
            aliquota_rat: if rat.is_empty() { "3".into() } else { rat },
            aliquota_terceiros: if ter.is_empty() { "0".into() } else { ter },
            periodos_simples: self.inss_periodos_simples.clone(),
            aliquotas_por_periodos: self.inss_aliquotas_periodos.clone(),
            apurar_sobre_salarios_pagos: self.inss_apurar_salarios_pagos,
            aplicar_lei_11941: self.inss_aplicar_lei_11941,
            aplicar_multa_lei_11941: self.inss_aplicar_multa_lei_11941,
            data_liquidacao: (dliq.len() == 10).then_some(dliq),
        }
    }

    pub fn sync_inss_pat_total_str(&mut self) {
        let s = [&self.inss_emp_pct, &self.inss_rat_pct, &self.inss_terc_pct]
            .iter()
            .filter_map(|v| normalizar_decimal_br(v).parse::<D>().ok())
            .fold(D::zero(), |acc, x| acc + x);
        self.inss_pat_pct = s.normalized().to_plain_string();
    }

    pub fn aplicar_preset_simples_integral(&mut self) {
        let ini = normalizar_data_br(&self.admissao);
        let fim = {
            let d = normalizar_data_br(&self.demissao);
            if d.len() == 10 {
                d
            } else {
                normalizar_data_br(&self.data_liquidacao)
            }
        };
        self.inss_periodos_simples = vec![PeriodoSimples {
            inicio: if ini.len() == 10 {
                ini
            } else {
                "2020-01-01".into()
            },
            fim: if fim.len() == 10 {
                fim
            } else {
                "2099-12-31".into()
            },
            anexo_iv: false,
        }];
        self.sync_auto_encargos();
        self.run_fechamento(true);
        self.notify(
            "Simples Nacional aplicado ao vínculo inteiro (Empresa, RAT e Terceiros zerados).",
            false,
        );
    }

    pub fn aplicar_preset_desoneracao_plena(&mut self) {
        let ini = normalizar_data_br(&self.admissao);
        let fim = {
            let d = normalizar_data_br(&self.demissao);
            if d.len() == 10 {
                d
            } else {
                normalizar_data_br(&self.data_liquidacao)
            }
        };
        let rat = normalizar_decimal_br(&self.inss_rat_pct);
        let ter = normalizar_decimal_br(&self.inss_terc_pct);
        self.inss_tipo_emp = TipoAliquotaEmpregador::PorPeriodo;
        self.inss_aliquotas_periodos = vec![PeriodoAliquotaEmpregador {
            inicio: if ini.len() == 10 {
                ini
            } else {
                "2020-01-01".into()
            },
            fim: if fim.len() == 10 {
                fim
            } else {
                "2099-12-31".into()
            },
            empresa: "0".into(),
            rat: if rat.is_empty() { "3".into() } else { rat },
            terceiros: if ter.is_empty() { "5.8".into() } else { ter },
            descricao: Some("Desoneração plena (CPRB — Lei 12.546/2011)".into()),
        }];
        self.sync_auto_encargos();
        self.run_fechamento(true);
        self.notify(
            "Desoneração plena da folha aplicada (Empresa 0%, mantendo RAT e Terceiros).",
            false,
        );
    }

    pub fn aplicar_preset_reoneracao_14973(&mut self) {
        let rat = normalizar_decimal_br(&self.inss_rat_pct);
        let ter = normalizar_decimal_br(&self.inss_terc_pct);
        self.inss_tipo_emp = TipoAliquotaEmpregador::PorPeriodo;
        self.inss_aliquotas_periodos = encargos::preset_reoneracao_lei_14973(
            if rat.is_empty() { "3" } else { &rat },
            if ter.is_empty() { "5.8" } else { &ter },
        );
        self.sync_auto_encargos();
        self.run_fechamento(true);
        self.notify(
            "Reoneração gradual Lei 14.973/2024 aplicada (5% em 2025, 10% em 2026, 15% em 2027, 20% em 2028+).",
            false,
        );
    }

    pub fn run_falencia_comparativo(&mut self, silent: bool) {
        let data_ev = normalizar_data_br(&self.falencia_data);
        if data_ev.len() != 10 {
            let msg =
                "Informe a data da falência ou recuperação judicial (dd/mm/aaaa ou aaaa-mm-dd)."
                    .to_owned();
            self.err_falencia = Some(msg.clone());
            if !silent {
                self.notify(msg, true);
            }
            return;
        }
        let pjc_req = match self.build_pjc_request() {
            Ok(r) => r,
            Err(e) => {
                self.err_falencia = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
                return;
            }
        };
        let pacote = match self.ctx.pacote_tabelas() {
            Ok(p) => p,
            Err(e) => {
                self.err_falencia = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
                return;
            }
        };
        let req = RequisicaoFalencia {
            tipo: self.falencia_tipo,
            data_evento: data_ev,
            calculo: pjc_req,
            recalcular_indices: true,
            excluir_parcelas_pos_evento: self.falencia_excluir_pos,
        };
        match falencia::gerar_par_calculos(&req, pacote) {
            Ok(par) => {
                self.last_falencia = Some(par.resumo_json);
                self.err_falencia = None;
                if !silent {
                    self.notify(
                        format!(
                            "Comparativo {} gerado (com e sem limitação à data {}).",
                            self.falencia_tipo.rotulo(),
                            self.falencia_data
                        ),
                        false,
                    );
                }
            }
            Err(e) => {
                self.err_falencia = Some(e.clone());
                if !silent {
                    self.notify(e, true);
                }
            }
        }
    }

    /// Exporta automaticamente OS DOIS cálculos distintos (sem limitação e limitado à data
    /// da falência ou recuperação judicial) em `.pjc` e/ou `.pdf` na pasta escolhida.
    pub fn dialog_exportar_duplo_falencia(&mut self, exportar_pjc: bool, exportar_pdf: bool) {
        let data_ev = normalizar_data_br(&self.falencia_data);
        if data_ev.len() != 10 {
            self.notify(
                "Informe a data da falência ou recuperação judicial antes de exportar.",
                true,
            );
            return;
        }
        let pjc_req = match self.build_pjc_request() {
            Ok(r) => r,
            Err(e) => {
                self.notify(format!("Não foi possível preparar o cálculo: {e}"), true);
                return;
            }
        };
        let pacote = match self.ctx.pacote_tabelas() {
            Ok(p) => p,
            Err(e) => {
                self.notify(e, true);
                return;
            }
        };
        let req = RequisicaoFalencia {
            tipo: self.falencia_tipo,
            data_evento: data_ev.clone(),
            calculo: pjc_req,
            recalcular_indices: true,
            excluir_parcelas_pos_evento: self.falencia_excluir_pos,
        };
        let par = match falencia::gerar_par_calculos(&req, pacote) {
            Ok(p) => p,
            Err(e) => {
                self.err_falencia = Some(e.clone());
                self.notify(e, true);
                return;
            }
        };
        self.last_falencia = Some(par.resumo_json.clone());
        self.err_falencia = None;

        let Some(pasta) = rfd::FileDialog::new()
            .set_title("Escolha a pasta para gravar os 2 cálculos (com e sem limitação)")
            .pick_folder()
        else {
            return;
        };

        let base_nome = par
            .pjc_sem_limitacao
            .nome_sugerido
            .trim_end_matches(".pjc")
            .to_owned();
        let suf = self.falencia_tipo.sufixo_arquivo();
        let tag_ev = data_ev.replace('-', "");
        let mut gerados = Vec::new();

        if exportar_pjc {
            match falencia::gravar_par_pjc(&par, &pasta, Some(&base_nome)) {
                Ok((a, b)) => {
                    gerados.push(
                        a.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    );
                    gerados.push(
                        b.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
                Err(e) => {
                    self.notify(e, true);
                    return;
                }
            }
        }

        if exportar_pdf {
            // PDF 1: Sem limitação (estado atual)
            let mut rel_sem = self.build_relatorio_pdf();
            rel_sem.criterios.push(
                "Cenário Falência / RJ: Cálculo INTEGRAL (sem limitação de data de falência/recuperação)"
                    .into(),
            );
            // PDF 2: Limitado à data do evento (clonando em estado temporário sem alterar a tela)
            let ctx_tmp = match Contexto::novo(false, None, None) {
                Ok(c) => c,
                Err(e) => {
                    self.notify(format!("Erro ao preparar PDF limitado: {e}"), true);
                    return;
                }
            };
            let mut st_lim = AppState::new(ctx_tmp, None, Some(View::Resumo), Some(self.theme));
            st_lim.persistir_historico = false;
            let mut proj_lim = self.to_projeto_importado();
            proj_lim.contrato.data_liquidacao = data_ev.clone();
            proj_lim.atualizacao.fim = data_ev.get(..7).unwrap_or("2026-06").to_owned();
            proj_lim
                .atualizacao
                .fases_indices
                .retain(|f| normalizar_data_br(&f.a_partir_de).as_str() <= data_ev.as_str());
            proj_lim
                .atualizacao
                .fases_juros
                .retain(|f| normalizar_data_br(&f.a_partir_de).as_str() <= data_ev.as_str());
            if self.falencia_excluir_pos {
                let comp_ev = data_ev.get(..7).unwrap_or("2026-06");
                proj_lim
                    .verbas
                    .retain(|v| v.competencia.as_str() <= comp_ev);
                proj_lim.fgts.retain(|f| f.competencia.as_str() <= comp_ev);
            }
            st_lim.apply_imported_calculation(proj_lim);
            st_lim.run_indices(true);
            st_lim.recalc_pipeline(true);
            let mut rel_lim = st_lim.build_relatorio_pdf();
            rel_lim.criterios.push(format!(
                "Limitação — {}: Correção e juros limitados a {} ({})",
                self.falencia_tipo.rotulo(),
                self.falencia_data,
                self.falencia_tipo.fundamento_legal()
            ));

            match (
                pdf_export::gerar_pdf_documento(&rel_sem),
                pdf_export::gerar_pdf_documento(&rel_lim),
            ) {
                (Ok(g1), Ok(g2)) => {
                    let p1 = pasta.join(format!("{base_nome}_sem_limitacao.pdf"));
                    let p2 = pasta.join(format!("{base_nome}_limitado_{suf}_{tag_ev}.pdf"));
                    if let Err(e) =
                        fs::write(&p1, &g1.bytes).and_then(|()| fs::write(&p2, &g2.bytes))
                    {
                        self.notify(format!("Erro ao gravar PDFs: {e}"), true);
                        return;
                    }
                    gerados.push(
                        p1.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    );
                    gerados.push(
                        p2.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
                (Err(e), _) | (_, Err(e)) => {
                    self.notify(format!("Erro ao gerar PDF duplo: {e}"), true);
                    return;
                }
            }
        }

        self.notify(
            format!(
                "{} arquivo(s) gravado(s) em {}: {}",
                gerados.len(),
                pasta.display(),
                gerados.join(", ")
            ),
            false,
        );
    }

    pub fn dialog_salvar_pdf(&mut self) {
        let rel = self.build_relatorio_pdf();
        let gerado = match pdf_export::gerar_pdf_documento(&rel) {
            Ok(g) => g,
            Err(e) => {
                self.notify(format!("Não foi possível gerar o PDF: {e}"), true);
                return;
            }
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Exportar demonstrativo em PDF")
            .set_file_name(&gerado.nome_sugerido)
            .add_filter("Documento PDF (.pdf)", &["pdf"])
            .save_file()
        {
            match fs::write(&path, &gerado.bytes) {
                Ok(()) => self.notify(
                    format!(
                        "PDF salvo ({} página(s), {} KB).",
                        gerado.paginas,
                        gerado.bytes.len().div_ceil(1024)
                    ),
                    false,
                ),
                Err(e) => self.notify(format!("Não foi possível salvar o PDF: {e}"), true),
            }
        }
    }

    pub fn dialog_abrir_json(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Abrir projeto salvo (JSON)")
            .add_filter("JSON", &["json"])
            .pick_file()
        {
            match fs::read(&path) {
                Ok(bytes) => {
                    let nome = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("projeto.json")
                        .to_owned();
                    self.import_bytes_to_workspace(&bytes, &nome);
                }
                Err(e) => self.notify(format!("Não foi possível abrir o JSON: {e}"), true),
            }
        }
    }

    pub fn dialog_salvar_json(&mut self) {
        let projeto = json!({
            "formato": "calculo-rs-projeto-v2",
            "versao": crate::api::VERSAO,
            "projeto": self.to_projeto_importado(),
            "calculo_entrada": self.build_calc_payload(),
            "ultimo_calculo": self.last_calc,
            "ultimo_encargos": self.last_encargos,
            "ultimo_fechamento": self.last_fechamento,
        });
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Salvar projeto completo (JSON)")
            .set_file_name("calculo.json")
            .add_filter("JSON", &["json"])
            .save_file()
        {
            match serde_json::to_string_pretty(&projeto)
                .map_err(|e| e.to_string())
                .and_then(|txt| fs::write(&path, txt).map_err(|e| e.to_string()))
            {
                Ok(()) => {
                    let full = path.display().to_string();
                    self.arquivo_atual_path = Some(full.clone());
                    self.salvar_no_historico(None, Some(full), true);
                    self.notify("Projeto completo salvo em JSON.", false);
                }
                Err(e) => self.notify(format!("Não foi possível salvar: {e}"), true),
            }
        }
    }

    pub fn dialog_salvar_csv(&mut self) {
        let Some(r) = &self.last_calc else {
            self.notify("Adicione verbas antes de exportar CSV.", true);
            return;
        };
        let Some(arr) = r["ocorrencias"].as_array() else {
            return;
        };
        let br = |v: &Value| v.as_str().unwrap_or("0").replace('.', ",");
        let mut out = String::from(
            "\u{FEFF}Competencia;Verba;Formula;Devido;Pago;Diferenca;Indice;Corrigido;Juros;Total\r\n",
        );
        for (idx, o) in arr.iter().enumerate() {
            let nome = self
                .calc_rows
                .get(idx)
                .map(|row| row.titulo.as_str())
                .unwrap_or_else(|| o["verba"].as_str().unwrap_or(""));
            let expr = o["formula"]["expressao"]
                .as_str()
                .or_else(|| o["formula"]["tipo"].as_str())
                .unwrap_or("");
            out.push_str(&format!(
                "{};{};{};{};{};{};{};{};{};{}\r\n",
                o["competencia"].as_str().unwrap_or(""),
                nome,
                expr,
                br(&o["devido"]),
                br(&o["pago"]),
                br(&o["diferenca"]),
                br(&o["indice"]),
                br(&o["corrigido"]),
                br(&o["juros"]),
                br(&o["com_juros"]),
            ));
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Exportar planilha CSV (Excel)")
            .set_file_name("demonstrativo.csv")
            .add_filter("CSV (Excel)", &["csv"])
            .save_file()
        {
            match fs::write(&path, out) {
                Ok(()) => self.notify("Planilha CSV salva.", false),
                Err(e) => self.notify(format!("Não foi possível salvar: {e}"), true),
            }
        }
    }

    pub fn dialog_salvar_relatorio(&mut self) {
        let html = self.render_report_html();
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Salvar demonstrativo imprimível (HTML / PDF)")
            .set_file_name("demonstrativo-calculo.html")
            .add_filter("HTML imprimível", &["html"])
            .save_file()
        {
            match fs::write(&path, html) {
                Ok(()) => self.notify("Demonstrativo salvo.", false),
                Err(e) => self.notify(format!("Não foi possível salvar: {e}"), true),
            }
        }
    }

    /// Monta todas as linhas e totais das tabelas do Resumo do Cálculo (modelo PJe-Calc)
    /// com aritmética decimal exata (`BigDecimal`), garantindo conciliação ao centavo.
    pub fn resumo_tabela_data(&self) -> ResumoTabelaData {
        let parse_d = |s: &str| s.trim().parse::<D>().unwrap_or_else(|_| D::zero());
        let por_verba = self
            .last_calc
            .as_ref()
            .and_then(|c| c["por_verba"].as_object());

        let mut ordem: Vec<String> = Vec::new();
        let mut indices_por_verba: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut meta_por_verba: BTreeMap<String, &CalcRow> = BTreeMap::new();
        for (idx, row) in self.calc_rows.iter().enumerate() {
            if !indices_por_verba.contains_key(&row.verba) {
                ordem.push(row.verba.clone());
                meta_por_verba.insert(row.verba.clone(), row);
            }
            indices_por_verba
                .entry(row.verba.clone())
                .or_default()
                .push(idx);
        }

        let mut verbas = Vec::new();
        let mut rem_sum = D::zero();
        let mut trib_sum = D::zero();
        for id in ordem {
            let meta = meta_por_verba[&id];
            let g = por_verba.and_then(|m| m.get(&id));
            let corrigido = g
                .and_then(|v| v["corrigido"].as_str())
                .unwrap_or("0.00")
                .to_owned();
            let juros = g
                .and_then(|v| v["juros"].as_str())
                .unwrap_or("0.00")
                .to_owned();
            let total = g
                .and_then(|v| v["com_juros"].as_str())
                .unwrap_or("0.00")
                .to_owned();
            let tot_d = parse_d(&total);
            if meta.inc_inss {
                rem_sum += &tot_d;
            }
            if meta.inc_irpf {
                trib_sum += &tot_d;
            }
            verbas.push(ResumoVerbaGroup {
                verba_id: id.clone(),
                titulo: meta.titulo.clone(),
                ocorrencia_indices: indices_por_verba.remove(&id).unwrap_or_default(),
                corrigido,
                juros,
                total,
                inc_inss: meta.inc_inss,
                inc_irpf: meta.inc_irpf,
                inc_fgts: meta.inc_fgts,
            });
        }

        let princ = self.last_calc.as_ref().map(|c| &c["principal"]);
        let principal_corrigido = princ
            .and_then(|p| p["corrigido"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let principal_juros = princ
            .and_then(|p| p["juros"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let principal_total = princ
            .and_then(|p| p["com_juros"].as_str())
            .unwrap_or("0.00")
            .to_owned();

        let fech = self.last_fechamento.as_ref();
        let fgts_depositos = fech
            .and_then(|f| f["fgts"]["depositos_corrigidos"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let fgts_multa = fech
            .and_then(|f| f["fgts"]["multa_fgts"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let fgts_multa_pct = fech
            .and_then(|f| f["fgts"]["aliquota_multa_percentual"].as_str())
            .unwrap_or(self.fec_aliq_multa.as_str())
            .to_owned();
        let fgts_multa_467 = fech
            .and_then(|f| f["fgts"]["multa_art_467_fgts"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let fgts_total = fech
            .and_then(|f| f["fgts"]["total_fgts"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let fgts_compoe_principal = fech
            .and_then(|f| f["fgts"]["compoe_principal"].as_bool())
            .unwrap_or(self.fec_fgts_comp);

        let outras_d = centavos(&parse_d(&normalizar_decimal_br(&self.fec_outras)).max(D::zero()));
        let outras_parcelas = reais(&outras_d);

        let multas_reclamante_bruto = fech
            .and_then(|f| f["multas_indenizacoes"]["devido_reclamante_bruto"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let multas_reclamante_bruto_corrigido = fech
            .and_then(|f| f["multas_indenizacoes"]["devido_reclamante_bruto_corrigido"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let multas_reclamante_bruto_juros = fech
            .and_then(|f| f["multas_indenizacoes"]["devido_reclamante_bruto_juros"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let multas_reclamado_fora_bruto = fech
            .and_then(|f| f["multas_indenizacoes"]["devido_reclamado_fora_bruto"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let multas_reclamante_desconto = fech
            .and_then(|f| f["resumo"]["multas_reclamante_desconto"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let previdencia_privada = fech
            .and_then(|f| f["resumo"]["previdencia_privada"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let pensao_alimenticia = fech
            .and_then(|f| f["resumo"]["pensao_alimenticia"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let honorarios_reclamante = fech
            .and_then(|f| f["resumo"]["honorarios_reclamante"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let honorarios_periciais_reclamado = fech
            .and_then(|f| f["resumo"]["honorarios_periciais_reclamado"].as_str())
            .unwrap_or("0.00")
            .to_owned();

        let bruto_corrigido_d = parse_d(&principal_corrigido)
            + if fgts_compoe_principal {
                parse_d(&fgts_total)
            } else {
                D::zero()
            }
            + &outras_d
            + parse_d(&multas_reclamante_bruto_corrigido);
        let bruto_juros_d = parse_d(&principal_juros) + parse_d(&multas_reclamante_bruto_juros);
        let bruto_juros = reais(&bruto_juros_d);
        let bruto_total = fech
            .and_then(|f| f["resumo"]["bruto_reclamante"].as_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| reais(&(&bruto_corrigido_d + &bruto_juros_d)));

        let bruto_d = parse_d(&bruto_total);
        let pct_fmt = |parte: &D| -> String {
            if bruto_d <= D::zero() {
                "0,00%".into()
            } else {
                let p = centavos(&contexto(parte * 100 / &bruto_d));
                format!("{}%", reais(&p).replace('.', ","))
            }
        };

        let inss_rec_d = centavos(&parse_d(&self.fec_inss_rec).max(D::zero()));
        let inss_pat_d = centavos(&parse_d(&self.fec_inss_pat).max(D::zero()));
        let inss_reclamante = reais(&inss_rec_d);
        let inss_patronal = reais(&inss_pat_d);
        let inss_total = fech
            .and_then(|f| f["resumo"]["inss_total"].as_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| reais(&(&inss_rec_d + &inss_pat_d)));
        let irpf_reclamante = fech
            .and_then(|f| f["resumo"]["irpf_reclamante"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let descontos_reclamante = fech
            .and_then(|f| f["resumo"]["descontos_reclamante"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let liquido_reclamante = fech
            .and_then(|f| f["resumo"]["liquido_reclamante"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let honorarios_reclamado = fech
            .and_then(|f| f["resumo"]["honorarios_reclamado"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let honorarios_sucumbenciais_reclamado = reais(
            &(parse_d(&honorarios_reclamado) - parse_d(&honorarios_periciais_reclamado))
                .max(D::zero()),
        );
        let custas_reclamado = fech
            .and_then(|f| f["resumo"]["custas_reclamado"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let total_reclamado = fech
            .and_then(|f| f["resumo"]["total_reclamado"].as_str())
            .unwrap_or("0.00")
            .to_owned();
        let subtotal_sem_custas = reais(&(parse_d(&total_reclamado) - parse_d(&custas_reclamado)));

        ResumoTabelaData {
            verbas,
            principal_corrigido,
            principal_juros,
            principal_total,
            fgts_depositos,
            fgts_multa,
            fgts_multa_pct,
            fgts_multa_467,
            fgts_total,
            fgts_compoe_principal,
            outras_parcelas,
            multas_reclamante_bruto,
            multas_reclamante_bruto_corrigido,
            multas_reclamante_bruto_juros,
            multas_reclamado_fora_bruto,
            multas_reclamante_desconto,
            previdencia_privada,
            pensao_alimenticia,
            honorarios_reclamante,
            honorarios_sucumbenciais_reclamado,
            honorarios_periciais_reclamado,
            bruto_corrigido: reais(&bruto_corrigido_d),
            bruto_juros,
            bruto_total,
            pct_remuneratorio: pct_fmt(&rem_sum),
            pct_tributavel: pct_fmt(&trib_sum),
            inss_reclamante,
            inss_patronal,
            inss_total,
            irpf_reclamante,
            descontos_reclamante,
            liquido_reclamante,
            honorarios_pct: self.fec_hon_pct.clone(),
            honorarios_reclamado,
            custas_reclamado,
            subtotal_sem_custas,
            total_reclamado,
        }
    }

    fn render_report_html(&self) -> String {
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let is_pos = |s: &str| s.parse::<D>().map(|d| d > D::zero()).unwrap_or(false);
        let d = self.resumo_tabela_data();

        // Tabela 1: Descrição do Bruto Devido ao Reclamante (modelo PJe-Calc)
        let mut bruto_rows = String::new();
        for v in &d.verbas {
            let sufixo = if v.ocorrencia_indices.len() > 1 {
                format!(" ({} meses)", v.ocorrencia_indices.len())
            } else {
                String::new()
            };
            bruto_rows.push_str(&format!(
                "<tr><td>{}{}</td><td class='n'>{}</td><td class='n'>{}</td><td class='n'><b>{}</b></td></tr>",
                esc(&v.titulo),
                sufixo,
                format_brl(&v.corrigido),
                format_brl(&v.juros),
                format_brl(&v.total),
            ));
        }
        if d.fgts_compoe_principal {
            if is_pos(&d.fgts_depositos) {
                bruto_rows.push_str(&format!(
                    "<tr><td>FGTS</td><td class='n'>{}</td><td class='n'>R$ 0,00</td><td class='n'><b>{}</b></td></tr>",
                    format_brl(&d.fgts_depositos),
                    format_brl(&d.fgts_depositos),
                ));
            }
            if is_pos(&d.fgts_multa) {
                bruto_rows.push_str(&format!(
                    "<tr><td>Multa sobre FGTS ({}%)</td><td class='n'>{}</td><td class='n'>R$ 0,00</td><td class='n'><b>{}</b></td></tr>",
                    esc(&d.fgts_multa_pct),
                    format_brl(&d.fgts_multa),
                    format_brl(&d.fgts_multa),
                ));
            }
            if is_pos(&d.fgts_multa_467) {
                bruto_rows.push_str(&format!(
                    "<tr><td>Multa do art. 467 da CLT sobre Multa do FGTS</td><td class='n'>{}</td><td class='n'>R$ 0,00</td><td class='n'><b>{}</b></td></tr>",
                    format_brl(&d.fgts_multa_467),
                    format_brl(&d.fgts_multa_467),
                ));
            }
        }
        if is_pos(&d.multas_reclamante_bruto) {
            bruto_rows.push_str(&format!(
                "<tr><td>Multas e indenizações devidas ao reclamante</td><td class='n'>{}</td><td class='n'>{}</td><td class='n'><b>{}</b></td></tr>",
                format_brl(&d.multas_reclamante_bruto_corrigido),
                format_brl(&d.multas_reclamante_bruto_juros),
                format_brl(&d.multas_reclamante_bruto),
            ));
        }
        if is_pos(&d.outras_parcelas) {
            bruto_rows.push_str(&format!(
                "<tr><td>Outras parcelas devidas ao reclamante</td><td class='n'>{}</td><td class='n'>R$ 0,00</td><td class='n'><b>{}</b></td></tr>",
                format_brl(&d.outras_parcelas),
                format_brl(&d.outras_parcelas),
            ));
        }

        // Tabela 2: Créditos e Descontos do Reclamante (hierarquia em 3 níveis)
        let mut cred_rows = format!(
            "<tr class='grp'><td colspan='2'>CRÉDITOS</td></tr>\
             <tr><td class='ind'>Verbas</td><td class='n'>{}</td></tr>",
            format_brl(&d.principal_total)
        );
        if d.fgts_compoe_principal && is_pos(&d.fgts_total) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>FGTS e multa rescisória</td><td class='n'>{}</td></tr>",
                format_brl(&d.fgts_total)
            ));
        }
        if is_pos(&d.multas_reclamante_bruto) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>Multas e indenizações</td><td class='n'>{}</td></tr>",
                format_brl(&d.multas_reclamante_bruto)
            ));
        }
        if is_pos(&d.outras_parcelas) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>Outras parcelas</td><td class='n'>{}</td></tr>",
                format_brl(&d.outras_parcelas)
            ));
        }
        cred_rows.push_str(&format!(
            "<tr class='sub'><td>Bruto devido ao reclamante</td><td class='n'>{}</td></tr>\
             <tr class='grp'><td colspan='2'>DESCONTOS</td></tr>",
            format_brl(&d.bruto_total)
        ));
        let tem_desc = is_pos(&d.inss_reclamante)
            || is_pos(&d.irpf_reclamante)
            || is_pos(&d.previdencia_privada)
            || is_pos(&d.pensao_alimenticia)
            || is_pos(&d.honorarios_reclamante)
            || is_pos(&d.multas_reclamante_desconto);
        if is_pos(&d.inss_reclamante) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>Contribuição social (INSS)</td><td class='n neg'>-{}</td></tr>",
                format_brl(&d.inss_reclamante)
            ));
        }
        if is_pos(&d.irpf_reclamante) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>Imposto de renda (IRPF)</td><td class='n neg'>-{}</td></tr>",
                format_brl(&d.irpf_reclamante)
            ));
        }
        if is_pos(&d.previdencia_privada) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>Previdência privada</td><td class='n neg'>-{}</td></tr>",
                format_brl(&d.previdencia_privada)
            ));
        }
        if is_pos(&d.pensao_alimenticia) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>Pensão alimentícia</td><td class='n neg'>-{}</td></tr>",
                format_brl(&d.pensao_alimenticia)
            ));
        }
        if is_pos(&d.honorarios_reclamante) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>Honorários a cargo do reclamante</td><td class='n neg'>-{}</td></tr>",
                format_brl(&d.honorarios_reclamante)
            ));
        }
        if is_pos(&d.multas_reclamante_desconto) {
            cred_rows.push_str(&format!(
                "<tr><td class='ind'>Multas a cargo do reclamante</td><td class='n neg'>-{}</td></tr>",
                format_brl(&d.multas_reclamante_desconto)
            ));
        }
        if !tem_desc {
            cred_rows.push_str(
                "<tr><td class='ind'>Sem descontos apurados</td><td class='n'>R$ 0,00</td></tr>",
            );
        }
        cred_rows.push_str(&format!(
            "<tr class='sub'><td>Total de descontos</td><td class='n neg'>{}</td></tr>\
             <tr class='tot-ok'><td>Líquido devido ao reclamante</td><td class='n'>{}</td></tr>",
            if is_pos(&d.descontos_reclamante) {
                format!("-{}", format_brl(&d.descontos_reclamante))
            } else {
                "R$ 0,00".into()
            },
            format_brl(&d.liquido_reclamante),
        ));

        // Tabela 3: Débitos do Reclamado por Credor (hierarquia em 3 níveis)
        let mut deb_rows = format!(
            "<tr class='grp'><td colspan='2'>CREDORES PRINCIPAIS</td></tr>\
             <tr><td class='ind'>Líquido devido ao reclamante</td><td class='n'>{}</td></tr>",
            format_brl(&d.liquido_reclamante)
        );
        if !d.fgts_compoe_principal && is_pos(&d.fgts_total) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Depósito FGTS e multa</td><td class='n'>{}</td></tr>",
                format_brl(&d.fgts_total)
            ));
        }
        if is_pos(&d.multas_reclamado_fora_bruto) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Multas fora do principal</td><td class='n'>{}</td></tr>",
                format_brl(&d.multas_reclamado_fora_bruto)
            ));
        }
        if is_pos(&d.inss_total) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Contribuição social (empregado + patronal)</td><td class='n'>{}</td></tr>",
                format_brl(&d.inss_total)
            ));
        }
        if is_pos(&d.irpf_reclamante) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Imposto de renda (IRPF)</td><td class='n'>{}</td></tr>",
                format_brl(&d.irpf_reclamante)
            ));
        }
        if is_pos(&d.previdencia_privada) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Previdência privada (retida)</td><td class='n'>{}</td></tr>",
                format_brl(&d.previdencia_privada)
            ));
        }
        if is_pos(&d.pensao_alimenticia) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Pensão alimentícia (retida)</td><td class='n'>{}</td></tr>",
                format_brl(&d.pensao_alimenticia)
            ));
        }
        if is_pos(&d.honorarios_reclamante) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Honorários retidos do reclamante</td><td class='n'>{}</td></tr>",
                format_brl(&d.honorarios_reclamante)
            ));
        }
        if is_pos(&d.multas_reclamante_desconto) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Multas retidas do reclamante</td><td class='n'>{}</td></tr>",
                format_brl(&d.multas_reclamante_desconto)
            ));
        }
        if is_pos(&d.honorarios_sucumbenciais_reclamado) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Honorários sucumbenciais ({}%)</td><td class='n'>{}</td></tr>",
                esc(&d.honorarios_pct),
                format_brl(&d.honorarios_sucumbenciais_reclamado)
            ));
        }
        if is_pos(&d.honorarios_periciais_reclamado) {
            deb_rows.push_str(&format!(
                "<tr><td class='ind'>Honorários periciais</td><td class='n'>{}</td></tr>",
                format_brl(&d.honorarios_periciais_reclamado)
            ));
        }
        if is_pos(&d.custas_reclamado) {
            deb_rows.push_str(&format!(
                "<tr class='sub'><td>Subtotal antes das custas</td><td class='n'>{}</td></tr>\
                 <tr class='grp'><td colspan='2'>CUSTAS</td></tr>\
                 <tr><td class='ind'>Custas judiciais (2%)</td><td class='n'>{}</td></tr>",
                format_brl(&d.subtotal_sem_custas),
                format_brl(&d.custas_reclamado)
            ));
        }
        deb_rows.push_str(&format!(
            "<tr class='tot-info'><td>Total devido pelo reclamado</td><td class='n'>{}</td></tr>",
            format_brl(&d.total_reclamado)
        ));

        // Anexo: Memória de cálculo detalhada por ocorrência
        let mut mem_rows = String::new();
        if let Some(c) = &self.last_calc
            && let Some(arr) = c["ocorrencias"].as_array()
        {
            for (idx, o) in arr.iter().enumerate() {
                let nome = self
                    .calc_rows
                    .get(idx)
                    .map(|row| row.titulo.as_str())
                    .unwrap_or_else(|| o["verba"].as_str().unwrap_or(""));
                mem_rows.push_str(&format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td class='n'>{}</td><td class='n'>{}</td><td class='n'>{}</td><td class='n'>{}</td><td class='n'>{}</td><td class='n'><b>{}</b></td></tr>",
                    esc(o["competencia"].as_str().unwrap_or("")),
                    esc(nome),
                    esc(o["formula"]["expressao"].as_str().unwrap_or("Valor informado")),
                    format_brl(o["devido"].as_str().unwrap_or("0")),
                    format_brl(o["pago"].as_str().unwrap_or("0")),
                    format_brl(o["diferenca"].as_str().unwrap_or("0")),
                    esc(o["indice"].as_str().unwrap_or("1")),
                    format_brl(o["corrigido"].as_str().unwrap_or("0")),
                    format_brl(o["com_juros"].as_str().unwrap_or("0")),
                ));
            }
        }

        let demissao_br = if self.demissao.trim().is_empty() {
            "em curso".to_owned()
        } else {
            format_date_br(&self.demissao)
        };
        let ts = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|x| x.as_secs())
            .unwrap_or(0);
        format!(
            "<!DOCTYPE html><html lang='pt-BR'><head><meta charset='utf-8'>\
            <title>Resumo do Cálculo</title>\
            <style>body{{font-family:'Segoe UI',sans-serif;color:#0f172a;margin:28px;font-size:12px;line-height:1.45}}\
            h1{{font-size:17px;margin:0 0 10px;text-align:center}}h2{{font-size:13px;margin:18px 0 6px}}\
            table{{width:100%;border-collapse:collapse;margin-bottom:10px}}\
            th,td{{border:1px solid #94a3b8;padding:5px 8px;text-align:left}}\
            th{{background:#dde7f3;font-weight:600;border-bottom:1.5px solid #64748b}}.n{{text-align:right;font-family:Consolas,monospace;white-space:nowrap}}\
            .grp td{{background:#f4f7fb;color:#526276;font-size:10.5px;font-weight:700;letter-spacing:0.04em;padding:3px 8px}}\
            .ind{{padding-left:18px;color:#2d3e55}}\
            .neg{{color:#b91c1c}}.sub td{{background:#ebf1f8;font-weight:600;border-top:1.5px solid #94a3b8}}\
            .tot-ok td{{background:#e2f7ee;color:#047857;font-weight:700;border-top:2px solid #047857;font-size:13px}}\
            .tot-info td{{background:#e3effc;color:#1a5696;font-weight:700;border-top:2px solid #1a5696;font-size:13px}}\
            .pct{{text-align:right;color:#475569;font-size:11.5px;margin:-4px 0 12px}}\
            .cols{{display:grid;grid-template-columns:1fr 1fr;gap:14px}}\
            .foot{{color:#64748b;font-size:11px;margin-top:12px}}</style></head>\
            <body><h1>Resumo do Cálculo</h1>\
            <table>\
            <tr><th>Processo</th><td>{}</td><th>Período do Cálculo</th><td>{} a {}</td></tr>\
            <tr><th>Reclamante</th><td>{}</td><th>Data Ajuizamento</th><td>{}</td></tr>\
            <tr><th>Reclamado</th><td>{}</td><th>Data Liquidação</th><td>{}</td></tr>\
            </table>\
            <table><thead><tr><th>Descrição do Bruto Devido ao Reclamante</th><th class='n'>Valor Corrigido</th><th class='n'>Juros</th><th class='n'>Total</th></tr></thead>\
            <tbody>{}<tr class='sub'><td>Total</td><td class='n'>{}</td><td class='n'>{}</td><td class='n'>{}</td></tr></tbody></table>\
            <div class='pct'>Percentual de Parcelas Remuneratórias: {} &nbsp;—&nbsp; Percentual de Parcelas Tributáveis: {}</div>\
            <div class='cols'>\
            <table><thead><tr><th>Descrição de Créditos e Descontos do Reclamante</th><th class='n'>Valor</th></tr></thead><tbody>{}</tbody></table>\
            <table><thead><tr><th>Descrição de Débitos do Reclamado por Credor</th><th class='n'>Valor</th></tr></thead><tbody>{}</tbody></table>\
            </div>\
            <h2>Memória de cálculo das ocorrências</h2>\
            <table><thead><tr><th>Mês</th><th>Verba</th><th>Fórmula</th><th class='n'>Devido</th><th class='n'>Pago</th><th class='n'>Diferença</th><th class='n'>Índice</th><th class='n'>Corrigido</th><th class='n'>Total</th></tr></thead>\
            <tbody>{}</tbody></table>\
            <div class='foot'>Atualização: {} · Tabelas: {} · ID: {} · Simulador local sem efeito oficial.</div></body></html>",
            esc(if self.numero_cnj.trim().is_empty() {
                "Não informado"
            } else {
                self.numero_cnj.trim()
            }),
            esc(&format_date_br(&self.admissao)),
            esc(&demissao_br),
            esc(if self.reclamante.trim().is_empty() {
                "Não informado"
            } else {
                self.reclamante.trim()
            }),
            esc(&format_date_br(&self.ajuizamento)),
            esc(if self.reclamado.trim().is_empty() {
                "Não informado"
            } else {
                self.reclamado.trim()
            }),
            esc(&format_date_br(&self.data_liquidacao)),
            bruto_rows,
            format_brl(&d.bruto_corrigido),
            format_brl(&d.bruto_juros),
            format_brl(&d.bruto_total),
            esc(&d.pct_remuneratorio),
            esc(&d.pct_tributavel),
            cred_rows,
            deb_rows,
            mem_rows,
            esc(&self.regime_indices_resumo()),
            esc(&self.fonte_tabelas),
            ts,
        )
    }

    pub fn municipio_label(&self) -> String {
        CAPITAIS_PJECALC
            .iter()
            .find(|(u, _, _)| *u == self.uf)
            .map(|(u, _, n)| format!("{u} — {}", title_case_pt(n)))
            .unwrap_or_else(|| self.uf.clone())
    }

    pub fn regime_indices_resumo(&self) -> String {
        let mut ind_parts = vec![indice_label(&self.idx_indice).to_owned()];
        for t in &self.idx_transicoes {
            ind_parts.push(format!(
                "{} (a partir de {})",
                indice_label(&t.indice),
                t.a_partir_de
            ));
        }
        if self.idx_transicoes.is_empty() && !self.idx_combinar.is_empty() {
            ind_parts.push(format!(
                "{} (a partir de {})",
                indice_label(&self.idx_combinar),
                self.idx_marco
            ));
        }
        let corr_str = ind_parts.join(" → ");
        if self.juros_fases.is_empty() {
            if self.idx_lei_14905 {
                format!("{corr_str} · Juros: Taxa Legal (Lei 14.905/2024)")
            } else {
                corr_str
            }
        } else {
            let jur_parts: Vec<String> = self
                .juros_fases
                .iter()
                .map(|f| {
                    let lbl = tipo_juros_curto(f.juros, f.taxa_mensal.as_deref());
                    format!("{lbl} ({})", format_date_br(&f.a_partir_de))
                })
                .collect();
            format!("{corr_str} · Juros: {}", jur_parts.join(" → "))
        }
    }

    pub fn regime_indices_curto(&self) -> String {
        let tem_tl = self.idx_lei_14905
            || self
                .juros_fases
                .iter()
                .any(|f| f.juros == TipoJuros::TaxaLegal);
        if tem_tl {
            if self
                .idx_transicoes
                .iter()
                .any(|t| t.indice == "selic_fazenda")
            {
                "SEEx/TST · IPCA-E → SELIC → IPCA + Taxa Legal".into()
            } else {
                "Lei 14.905/24 · IPCA + Taxa Legal (SEEx/TST)".into()
            }
        } else if self
            .juros_fases
            .iter()
            .any(|f| f.juros == TipoJuros::JurosPadrao1Am)
        {
            format!("{} + Juros 1% a.m.", indice_label(&self.idx_indice))
        } else if self
            .juros_fases
            .iter()
            .any(|f| f.juros == TipoJuros::FazendaPublica)
        {
            format!(
                "{} + Fazenda Pública (0,5%)",
                indice_label(&self.idx_indice)
            )
        } else if self.idx_indice == "ipcae"
            && (self.idx_combinar == "selic_fazenda"
                || self
                    .idx_transicoes
                    .iter()
                    .any(|t| t.indice == "selic_fazenda"))
        {
            "IPCA-E + SELIC (ADC 58)".into()
        } else if self.idx_indice == "jam"
            && self.idx_combinar.is_empty()
            && self.idx_transicoes.is_empty()
        {
            "JAM da CEF (OJ 10 TRT4)".into()
        } else if !self.idx_transicoes.is_empty() {
            let mut s = indice_label(&self.idx_indice).to_owned();
            for t in &self.idx_transicoes {
                s.push_str(" → ");
                s.push_str(indice_label(&t.indice));
            }
            s
        } else if self.idx_combinar.is_empty() {
            indice_label(&self.idx_indice).to_owned()
        } else {
            format!(
                "{} + {}",
                indice_label(&self.idx_indice),
                indice_label(&self.idx_combinar)
            )
        }
    }
}

pub fn tipo_juros_curto(j: TipoJuros, taxa_fixa: Option<&str>) -> String {
    match j {
        TipoJuros::SemJuros => "Sem juros".into(),
        TipoJuros::TaxaLegal => "Taxa Legal".into(),
        TipoJuros::JurosPadrao1Am => "1% a.m.".into(),
        TipoJuros::TrdSimples => "TRD Simples".into(),
        TipoJuros::FazendaPublica => "Fazenda 0,5%".into(),
        TipoJuros::SelicFazenda => "SELIC RF".into(),
        TipoJuros::TaxaFixaMensal => format!("{}% a.m.", taxa_fixa.unwrap_or("0")),
    }
}

pub fn format_date_br(iso: &str) -> String {
    let s = iso.trim();
    if s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' {
        format!("{}/{}/{}", &s[8..10], &s[5..7], &s[0..4])
    } else if s.is_empty() {
        "—".into()
    } else {
        s.to_owned()
    }
}

pub fn indice_label(code: &str) -> &'static str {
    match code {
        "ipcae" => "IPCA-E",
        "selic_fazenda" => "SELIC Receita Federal",
        "selic_diaria" => "SELIC diária (BACEN)",
        "ipca" => "IPCA",
        "taxa_legal" => "Taxa Legal (Lei 14.905/24)",
        "inpc" => "INPC",
        "igpm" => "IGP-M",
        "jam" => "JAM (FGTS)",
        "unica_jt_mensal" => "Tabela Única JT (mensal)",
        "unica_jt_diaria" => "Tabela Única JT (diária)",
        "tr" => "TR",
        _ => "Personalizado",
    }
}

pub fn humanize_formula(row: &CalcRow) -> String {
    match row.tipo.as_str() {
        "informada" => format!("Valor informado: {}", format_brl(&row.base)),
        "reflexo" => format!(
            "Reflexo sobre {} (÷ {} × {} × {})",
            row.base, row.divisor, row.multiplicador, row.quantidade
        ),
        _ => {
            if row.multiplicador == "1" {
                format!(
                    "{} ÷ {} × {}",
                    format_brl(&row.base),
                    row.divisor,
                    row.quantidade
                )
            } else {
                format!(
                    "{} ÷ {} × {} × {}",
                    format_brl(&row.base),
                    row.divisor,
                    row.multiplicador,
                    row.quantidade
                )
            }
        }
    }
}

fn slugify(s: &str) -> String {
    let raw: String = s
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            c if c.is_ascii_alphanumeric() => c,
            _ => '_',
        })
        .collect();
    let clean = raw
        .split('_')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    if clean.is_empty() {
        "verba".into()
    } else {
        clean.chars().take(36).collect()
    }
}

fn title_case_pt(s: &str) -> String {
    let mut out = String::new();
    for (i, w) in s.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let low = w.to_lowercase();
        if i > 0
            && matches!(
                low.as_str(),
                "de" | "da" | "do" | "das" | "dos" | "e" | "em" | "a" | "o"
            )
        {
            out.push_str(&low);
        } else {
            let mut chs = low.chars();
            if let Some(first) = chs.next() {
                for up in first.to_uppercase() {
                    out.push(up);
                }
                out.push_str(chs.as_str());
            }
        }
    }
    out
}

pub fn month_range(ini: &str, fim: &str) -> Vec<String> {
    let parse = |s: &str| -> Option<(i32, u32)> {
        let (y, m) = s.trim().split_once('-')?;
        let y: i32 = y.parse().ok()?;
        let m: u32 = m.parse().ok()?;
        if (1900..=2200).contains(&y) && (1..=12).contains(&m) {
            Some((y, m))
        } else {
            None
        }
    };
    let (Some((mut y, mut m)), Some((y2, m2))) = (parse(ini), parse(fim)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    while (y < y2 || (y == y2 && m <= m2)) && out.len() < 180 {
        out.push(format!("{y:04}-{m:02}"));
        m += 1;
        if m > 12 {
            m = 1;
            y += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estado_inicial_coerente_e_exporta_pjc_sem_navegador() {
        let ctx = Contexto::novo(false, None, None).unwrap();
        let mut st = AppState::new(ctx, None, None, None);
        assert!(st.last_calc.is_some());
        assert!(st.last_fechamento.is_some());
        assert!(st.last_conformidade.is_some());
        assert_eq!(st.catalog.len(), 34);
        assert_eq!(st.trt8_models.len(), 170);

        // Garante que o líquido inicial é positivo e consistente (sem INSS hardcoded absurdo!)
        let liq: f64 = st.last_fechamento.as_ref().unwrap()["resumo"]["liquido_reclamante"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(liq > 7000.0, "Líquido inicial deve ser coerente: {liq}");

        // Garante conciliação contábil ao centavo das tabelas do Resumo (modelo PJe-Calc)
        let tab = st.resumo_tabela_data();
        assert_eq!(tab.verbas.len(), 5);
        let d = |s: &str| s.parse::<D>().unwrap();
        assert_eq!(
            d(&tab.bruto_total) - d(&tab.descontos_reclamante),
            d(&tab.liquido_reclamante)
        );
        assert_eq!(
            d(&tab.liquido_reclamante)
                + d(&tab.inss_total)
                + d(&tab.irpf_reclamante)
                + d(&tab.honorarios_reclamado)
                + d(&tab.custas_reclamado),
            d(&tab.total_reclamado)
        );
        assert_eq!(
            d(&tab.subtotal_sem_custas) + d(&tab.custas_reclamado),
            d(&tab.total_reclamado)
        );
        assert_eq!(format_date_br("2025-01-10"), "10/01/2025");

        let pjc = st.build_pjc_export().unwrap();
        assert!(pjc.bytes.starts_with(b"PK\x03\x04"));
        assert!(
            pjc.xml
                .starts_with("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><Calculo>")
        );

        st.gerar_e_auditar_pjc();
        assert_eq!(
            st.pjc_audit.as_ref().unwrap()["auditoria"]["divergentes"],
            0
        );

        // Garante round-trip completo de importação (.pjc e projeto JSON v2) e geração de PDF
        let orig_total = st.resumo_tabela_data().total_reclamado.clone();
        let proj_bytes = serde_json::to_vec(&json!({
            "formato": "calculo-rs-projeto-v2",
            "versao": crate::api::VERSAO,
            "projeto": st.to_projeto_importado(),
        }))
        .unwrap();
        st.import_bytes_to_workspace(&proj_bytes, "teste.json");
        assert_eq!(st.resumo_tabela_data().total_reclamado, orig_total);

        st.import_bytes_to_workspace(&pjc.bytes, "roundtrip.pjc");
        assert_eq!(st.resumo_tabela_data().verbas.len(), 5);
        assert_eq!(st.resumo_tabela_data().total_reclamado, orig_total);

        let pdf = pdf_export::gerar_pdf_documento(&st.build_relatorio_pdf()).unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.paginas >= 1);

        assert_eq!(format_brl("10270.00"), "R$ 10.270,00");
        assert_eq!(format_brl("-450.5"), "-R$ 450,50");
    }

    #[test]
    fn onda_1_undo_expresso_lote_feriados_prescricao_e_lei_14905() {
        let ctx = Contexto::novo(false, None, None).unwrap();
        let mut st = AppState::new(ctx, None, None, None);

        // 1. Feriados oficiais TBFERIADO
        st.admissao = "2024-01-01".into();
        st.demissao = "2026-06-30".into();
        st.ajuizamento = "2026-07-15".into();
        st.carregar_feriados_oficiais();
        assert!(st.feriados_csv.contains("2025-01-01"));
        assert!(st.feriados_csv.contains("2025-11-20")); // Consciência Negra

        // 2. Lançamento expresso (Horas extras 50% + reflexos) + Ctrl+Z
        let antes = st.calc_rows.len();
        st.open_builder(BuilderKind::Expresso);
        st.apply_expresso_preset("horas_extras");
        st.expresso.inicio = "2025-01".into();
        st.expresso.fim = "2025-03".into();
        st.commit_expresso();
        assert!(st.calc_rows.len() > antes + 10);
        assert!(st.can_undo());
        st.undo();
        assert_eq!(st.calc_rows.len(), antes);
        st.redo();
        assert!(st.calc_rows.len() > antes + 10);

        // 3. Alteração em lote (abatimento global OJ 415)
        st.batch.verba_alvo = "he_50_exp".into();
        st.batch.de = "2025-01".into();
        st.batch.ate = "2025-03".into();
        st.batch.campo = BatchCampo::AbatimentoGlobalOj415;
        st.batch.valor = "400,00".into();
        st.apply_batch_edit();
        assert!(
            st.calc_rows
                .iter()
                .filter(|r| r.verba == "he_50_exp")
                .any(|r| r.pago != "0" && r.pago != "0.00")
        );

        // 4. Regime 3 fases ADC 58 + Lei 14.905/2024 (IPCA + Taxa Legal)
        st.aplicar_preset_lei_14905();
        assert!(st.idx_lei_14905);
        assert!(
            st.calc_rows
                .iter()
                .filter(|r| r.competencia == "2025-01")
                .any(|r| r.juros_percentual != "0")
        );

        // 5. Corte prescricional
        st.admissao = "2019-01-01".into();
        st.ajuizamento = "2026-03-10".into();
        st.prescricao_quinquenal = true;
        st.calc_rows.push(CalcRow {
            competencia: "2020-05".into(),
            verba: "antiga".into(),
            titulo: "Parcela antiga".into(),
            tipo: "informada".into(),
            base: "100.00".into(),
            divisor: "1".into(),
            multiplicador: "1".into(),
            quantidade: "1".into(),
            pago: "0".into(),
            indice: "1".into(),
            juros_percentual: "0".into(),
            zerar_negativo: true,
            inc_inss: false,
            inc_irpf: false,
            inc_fgts: false,
            caracteristica: "COMUM".into(),
        });
        st.aplicar_corte_prescricional();
        assert!(!st.calc_rows.iter().any(|r| r.competencia == "2020-05"));

        // 6. Validador pré-exportação .pjc
        let avisos = st.run_pjc_pre_validacao();
        assert!(!avisos.is_empty()); // CNJ em branco dispara alerta orientador
    }

    #[test]
    fn onda_2_historico_inss_jornada_multas_sumula_439_e_honorarios() {
        let ctx = Contexto::novo(false, None, None).unwrap();
        let mut st = AppState::new(ctx, None, None, None);

        // 1. Histórico Salarial reduz INSS do empregado pela diferença marginal e teto RGPS (Súmula 368, III, TST)
        let inss_sem_hist = st.fec_inss_rec.parse::<D>().unwrap();
        st.hist_inicio = "2025-01".into();
        st.hist_fim = "2026-01".into();
        st.hist_desc = "Salário Base Pago".into();
        st.hist_valor = "9000.00".into(); // acima do teto RGPS -> INSS devido em 2026-01 (mensal) zera!
        st.hist_inss = true;
        st.hist_fgts = true;
        st.add_historico_faixa();
        let inss_com_hist = st.fec_inss_rec.parse::<D>().unwrap();
        assert!(
            inss_com_hist < inss_sem_hist,
            "Histórico acima do teto deve reduzir INSS do empregado ({inss_com_hist} < {inss_sem_hist})"
        );

        // 2. Cartão de Ponto (planilha manual + arbitrado + CSV) e envio automático para o cálculo
        st.jornada.inicio = "2026-01-01".into();
        st.jornada.fim = "2026-01-31".into();
        st.jornada.modo = JornadaModo::PlanilhaManual;
        st.gerar_grade_jornada(true, true);
        assert_eq!(st.jornada.grade_dias.len(), 31);
        // 01/01/2026 deve vir marcado automaticamente como Feriado via TBFERIADO
        assert_eq!(st.jornada.grade_dias[0].situacao, SituacaoDia::Feriado);
        assert!(!st.jornada.preview_dias.is_empty());
        assert!(st.last_jornada.is_some());
        // Testa edição manual direta de uma linha + copiar dia anterior + CSV -> planilha manual
        st.jornada.grade_dias[1].s2 = "1930".into();
        st.run_jornada(true);
        assert_eq!(
            st.jornada
                .preview_dias
                .get("2026-01-02")
                .map(|p| p.he_50.as_str()),
            Some("3")
        );
        let antes_verbas = st.calc_rows.len();
        st.apply_jornada_to_calc();
        assert!(st.calc_rows.len() > antes_verbas + 2);
        // Testa carregamento de CSV para dentro da grade editável
        st.load_jornada_csv_sample();
        st.carregar_csv_na_grade();
        assert_eq!(st.jornada.modo, JornadaModo::PlanilhaManual);
        assert_eq!(st.jornada.grade_dias.len(), 5);
        assert_eq!(st.jornada.grade_dias[0].s2, "19:00");
        // Testa fechamento personalizado dia 15 (16/01 a 15/02 -> competência 2026-02)
        st.jornada.inicio = "2026-01-16".into();
        st.jornada.fim = "2026-02-15".into();
        st.set_dia_fechamento_jornada(15);
        st.gerar_grade_jornada(true, true);
        assert_eq!(st.meses_grade_jornada(), vec!["2026-02".to_owned()]);
        assert_eq!(
            st.periodo_ciclo_jornada("2026-02"),
            Some(("16/01".into(), "15/02".into()))
        );
        st.set_dia_fechamento_jornada(31);

        // 3. Multa/Dano Moral Súmula 439 + Honorários periciais + Sucumbência recíproca + Pensão + Previdência
        st.multa_desc = "Dano moral (Súmula 439 TST)".into();
        st.multa_val = "10000.00".into();
        st.multa_juros = "450.00".into();
        st.multa_devedor = DevedorItem::Reclamado;
        st.add_multa_indenizacao();

        st.hon_extra_desc = "Honorários periciais contábeis".into();
        st.hon_extra_val = "2500.00".into();
        st.hon_extra_tipo = TipoHonorarioItem::Pericial;
        st.hon_extra_devedor = DevedorItem::Reclamado;
        st.add_honorario_extra();

        st.hon_extra_desc = "Honorários recíprocos (reclamante)".into();
        st.hon_extra_val = "800.00".into();
        st.hon_extra_tipo = TipoHonorarioItem::Sucumbencial;
        st.hon_extra_devedor = DevedorItem::Reclamante;
        st.add_honorario_extra();

        st.fec_pensao = "500.00".into();
        st.fec_prev_priv = "200.00".into();
        st.run_fechamento(true);

        // Conciliação contábil ao centavo nas 3 tabelas do Resumo
        let tab = st.resumo_tabela_data();
        let d = |s: &str| s.parse::<D>().unwrap();
        assert_eq!(d(&tab.multas_reclamante_bruto), d("10450.00"));
        assert_eq!(d(&tab.multas_reclamante_bruto_corrigido), d("10000.00"));
        assert_eq!(d(&tab.multas_reclamante_bruto_juros), d("450.00"));
        assert_eq!(d(&tab.honorarios_periciais_reclamado), d("2500.00"));
        assert_eq!(d(&tab.honorarios_reclamante), d("800.00"));
        assert_eq!(d(&tab.pensao_alimenticia), d("500.00"));
        assert_eq!(d(&tab.previdencia_privada), d("200.00"));
        assert_eq!(
            d(&tab.bruto_corrigido) + d(&tab.bruto_juros),
            d(&tab.bruto_total)
        );
        assert_eq!(
            d(&tab.bruto_total) - d(&tab.descontos_reclamante),
            d(&tab.liquido_reclamante)
        );
        let soma_t3 = d(&tab.liquido_reclamante)
            + d(&tab.inss_total)
            + d(&tab.irpf_reclamante)
            + d(&tab.previdencia_privada)
            + d(&tab.pensao_alimenticia)
            + d(&tab.honorarios_reclamante)
            + d(&tab.multas_reclamante_desconto)
            + d(&tab.honorarios_sucumbenciais_reclamado)
            + d(&tab.honorarios_periciais_reclamado)
            + d(&tab.custas_reclamado);
        assert_eq!(soma_t3, d(&tab.total_reclamado));

        // Round-trip lossless em projeto JSON v2 + geração de PDF 1.4
        let orig_tot = tab.total_reclamado.clone();
        let proj_bytes = serde_json::to_vec(&json!({
            "formato": "calculo-rs-projeto-v2",
            "versao": crate::api::VERSAO,
            "projeto": st.to_projeto_importado(),
        }))
        .unwrap();
        st.import_bytes_to_workspace(&proj_bytes, "onda2.json");
        assert_eq!(st.historico_salarial.len(), 1);
        assert_eq!(st.multas_indenizacoes.len(), 1);
        assert_eq!(st.honorarios_extras.len(), 2);
        assert_eq!(st.resumo_tabela_data().total_reclamado, orig_tot);

        let pdf = pdf_export::gerar_pdf_documento(&st.build_relatorio_pdf()).unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.paginas >= 1);
    }

    #[test]
    fn onda_3_inicio_historico_cenarios_atualizacao_e_comparador() {
        let ctx = Contexto::novo(false, None, None).unwrap();
        let mut st = AppState::new(ctx, None, None, None);

        // 1. Tela inicial por padrão + histórico (salvar, fixar, duplicar, reabrir)
        assert_eq!(st.view, View::Inicio);
        assert!(!st.persistir_historico);
        st.numero_cnj = "0020100-11.2026.5.04.0001".into();
        st.reclamante = "João da Silva".into();
        st.salvar_no_historico(None, None, true);
        assert_eq!(st.historico.len(), 1);
        st.alternar_fixado_historico(0);
        assert!(st.historico[0].fixado);
        st.duplicar_do_historico(0);
        assert_eq!(st.view, View::Resumo);

        // 2. Cenários (duplicar cálculo e alternar)
        st.cenario_novo_nome = "Cenário Base".into();
        st.duplicar_cenario();
        assert_eq!(st.cenarios.len(), 1);
        let tot_base = st.cenarios[0].total_reclamado.clone();
        st.fec_hon_pct = "15".into();
        st.run_fechamento(true);
        assert_ne!(st.resumo_tabela_data().total_reclamado, tot_base);
        st.carregar_cenario(0);
        assert_eq!(st.resumo_tabela_data().total_reclamado, tot_base);

        // 3. Atualização de execução com alvará e Modo Cálculo Externo
        st.preencher_atualizacao_do_calculo(true);
        st.atualiz.data_base = "2026-01-31".into();
        st.atualiz.data_atualizacao = "2026-06-30".into();
        st.atualiz.ev_data = "2026-03-31".into();
        st.atualiz.ev_valor = "2000.00".into();
        st.add_evento_atualizacao();
        assert!(st.last_atualizacao.is_some());
        assert_eq!(
            st.last_atualizacao.as_ref().unwrap()["resumo"]["total_ja_pago"],
            "2000.00"
        );

        // 4. Comparador A × B (cálculo atual vs. versão alterada da parte contrária)
        let mut outro = st.to_projeto_importado();
        outro.verbas[0].pago = "500.00".into();
        st.comp_usar_atual_como_a = true;
        st.comp_calc_b = Some(outro);
        st.comp_rotulo_b = "Cálculo Reclamada".into();
        st.run_comparacao();
        let cmp = st.last_comparacao.as_ref().unwrap();
        assert_eq!(cmp["resumo"]["verbas_divergentes"], 1);
        assert_ne!(cmp["resumo"]["delta_total"], "0.00");
        assert!(
            cmp["texto_impugnacao"]
                .as_str()
                .unwrap()
                .contains("Cálculo Reclamada")
        );
    }

    #[test]
    fn limite_semanal_sugestao_confirmacao_transicao_e_campos_independentes() {
        let ctx = Contexto::novo(false, None, None).unwrap();
        let mut st = AppState::new(ctx, None, None, None);

        // 1. Contrato no período de transição (16/12/2026..15/12/2027) -> sugere 42h, exige confirmação
        st.admissao = "2027-01-10".into();
        st.demissao = "2027-06-30".into();
        st.jornada.inicio = "2027-01-10".into();
        st.jornada.fim = "2027-06-30".into();
        st.jornada.limite_diario_min = "06:00".into();
        st.carga_horaria = "180.0".into();
        st.jornada.divisor_verbas = "180".into();

        let an = st.analisar_limite_semanal(true).unwrap();
        assert_eq!(an.opcao_sugerida, LimiteSemanalOpcao::Horas42Transicao2026);
        assert!(!an.atravessa_mudanca);
        assert!(!st.limite_semanal_confirmado_para(true));

        // Tentar apurar manualmente sem confirmar deve bloquear com alerta claro
        st.last_jornada = None;
        st.run_jornada(false);
        assert!(st.last_jornada.is_none());
        assert!(
            st.err_jornada
                .as_deref()
                .unwrap_or("")
                .contains("Confirme o limite semanal")
        );

        // Confirmar sugestão aplica 42h e preserva limite diário e divisor independentes!
        st.confirmar_sugestao_limite_semanal(false);
        assert!(st.limite_semanal_confirmado_para(false));
        assert_eq!(st.limite_semanal_minutos_efetivo(), 2520);
        assert_eq!(st.jornada.limite_diario_min, "06:00");
        assert_eq!(st.carga_horaria, "180.0");
        assert_eq!(st.jornada.divisor_verbas, "180");

        // 2. Selecionar outra opção (ex.: Sem limite semanal ou 40h) mantém limite diário e divisor intactos
        st.selecionar_limite_semanal_opcao(LimiteSemanalOpcao::SemLimiteSemanal, false);
        assert_eq!(st.limite_semanal_minutos_efetivo(), 0);
        assert_eq!(st.jornada.limite_diario_min, "06:00");
        assert_eq!(st.carga_horaria, "180.0");
        assert_eq!(st.jornada.divisor_verbas, "180");

        // 3. Alterar datas para atravessar as duas mudanças legislativas invalida confirmação e gera 3 faixas
        st.jornada.inicio = "2026-06-01".into();
        st.jornada.fim = "2028-02-28".into();
        assert!(!st.limite_semanal_confirmado_para(false));
        let an_cross = st.analisar_limite_semanal(false).unwrap();
        assert!(an_cross.atravessa_mudanca);
        assert_eq!(an_cross.marcos_atravessados.len(), 2);

        st.aplicar_limites_semanais_por_periodo_sugeridos(false);
        assert!(st.limite_semanal_confirmado_para(false));
        assert_eq!(st.jornada.limites_semanais_por_periodo.len(), 3);
        assert_eq!(st.jornada.limite_diario_min, "06:00");
        assert_eq!(st.carga_horaria, "180.0");
        assert_eq!(st.jornada.divisor_verbas, "180");
    }
}
