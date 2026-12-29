//! Cartão de ponto e apuração de jornada trabalhista em aritmética decimal exata (`BigDecimal`).
//!
//! Suporta jornada arbitrada em sentença (ex.: Seg–Sex 08h–18h30 com 30min de intervalo) e
//! marcações reais ou CSV livre colado do Excel/OCR, apurando:
//! - Horas extras 50% (diárias + semanais, sem bis in idem) e 100% (domingos e feriados);
//! - Tolerância do art. 58, § 1º, CLT e Súmula 366 TST (5/10 minutos);
//! - Compensação irregular pela Súmula 85, IV, TST (hora integral vs. apenas adicional);
//! - Hora noturna reduzida (52m30s — fator exato 8/7) e prorrogação (Súmula 60, II, TST);
//! - Intervalo intrajornada (art. 71, § 4º, CLT: integral/salarial pré-Reforma vs. suprimido/indenizatório pós-Reforma);
//! - Intervalo interjornada (art. 66 CLT e OJ 355 SDI-1 TST: mínimo 11h entre jornadas).
use crate::{
    motor::{Resultado, contexto},
    tabelas::Pacote,
};
use bigdecimal::{BigDecimal as D, RoundingMode, Zero};
use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn sim() -> bool {
    true
}
fn lim_diario() -> u32 {
    480
}
fn lim_semanal() -> u32 {
    2640
}
fn tol_batida() -> u32 {
    5
}
fn tol_diaria() -> u32 {
    10
}
fn dia_fechamento_padrao() -> u8 {
    31
}

/// Data de início da transição legislativa da jornada semanal (44h → 42h).
pub const DATA_TRANSICAO_42H: (i32, u32, u32) = (2026, 12, 16);
/// Data de início da regra geral de 40h semanais (42h → 40h).
pub const DATA_REGRA_40H: (i32, u32, u32) = (2027, 12, 16);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LimiteSemanalOpcao {
    #[default]
    Horas44Anterior,
    Horas42Transicao2026,
    Horas40Regra2027,
    Horas36,
    Horas30,
    Personalizado,
    SemLimiteSemanal,
}

impl LimiteSemanalOpcao {
    pub const TODAS: [Self; 7] = [
        Self::Horas44Anterior,
        Self::Horas42Transicao2026,
        Self::Horas40Regra2027,
        Self::Horas36,
        Self::Horas30,
        Self::Personalizado,
        Self::SemLimiteSemanal,
    ];

    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Horas44Anterior => "44 horas | Regime anterior",
            Self::Horas42Transicao2026 => "42 horas | Transição de 16/12/2026",
            Self::Horas40Regra2027 => "40 horas | Regra geral a partir de 16/12/2027",
            Self::Horas36 => "36 horas",
            Self::Horas30 => "30 horas",
            Self::Personalizado => "Personalizado",
            Self::SemLimiteSemanal => "Sem limite semanal",
        }
    }

    pub fn rotulo_curto(self) -> &'static str {
        match self {
            Self::Horas44Anterior => "44 horas",
            Self::Horas42Transicao2026 => "42 horas",
            Self::Horas40Regra2027 => "40 horas",
            Self::Horas36 => "36 horas",
            Self::Horas30 => "30 horas",
            Self::Personalizado => "Personalizado",
            Self::SemLimiteSemanal => "Sem limite semanal",
        }
    }

    pub fn minutos_fixos(self) -> Option<u32> {
        match self {
            Self::Horas44Anterior => Some(2640),
            Self::Horas42Transicao2026 => Some(2520),
            Self::Horas40Regra2027 => Some(2400),
            Self::Horas36 => Some(2160),
            Self::Horas30 => Some(1800),
            Self::Personalizado => None,
            Self::SemLimiteSemanal => Some(0),
        }
    }

    pub fn hhmm_padrao(self) -> Option<&'static str> {
        match self {
            Self::Horas44Anterior => Some("44:00"),
            Self::Horas42Transicao2026 => Some("42:00"),
            Self::Horas40Regra2027 => Some("40:00"),
            Self::Horas36 => Some("36:00"),
            Self::Horas30 => Some("30:00"),
            Self::Personalizado => None,
            Self::SemLimiteSemanal => Some("00:00"),
        }
    }

    pub fn de_minutos(mins: u32) -> Self {
        match mins {
            0 => Self::SemLimiteSemanal,
            1800 => Self::Horas30,
            2160 => Self::Horas36,
            2400 => Self::Horas40Regra2027,
            2520 => Self::Horas42Transicao2026,
            2640 => Self::Horas44Anterior,
            _ => Self::Personalizado,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcecaoLimiteSemanal {
    /// Data inicial da vigência do limite semanal (AAAA-MM-DD ou DD/MM/AAAA).
    pub inicio: String,
    /// Data final da vigência do limite semanal (AAAA-MM-DD ou DD/MM/AAAA).
    pub fim: String,
    /// Limite semanal em minutos vigente nesse período (ex.: 2640 = 44h, 2520 = 42h, 2400 = 40h, 0 = sem limite).
    pub limite_semanal_minutos: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnaliseLimiteSemanal {
    pub inicio: NaiveDate,
    pub fim: NaiveDate,
    pub opcao_sugerida: LimiteSemanalOpcao,
    pub atravessa_mudanca: bool,
    pub marcos_atravessados: Vec<NaiveDate>,
    pub faixas_sugeridas: Vec<ExcecaoLimiteSemanal>,
}

/// Analisa as datas do contrato ou do período apurado e sugere o limite semanal legal vigente,
/// detectando travessias das datas de transição legislativa (16/12/2026 e 16/12/2027).
pub fn analisar_limite_semanal_periodo(inicio: NaiveDate, fim: NaiveDate) -> AnaliseLimiteSemanal {
    let (ini, end) = if fim < inicio {
        (fim, inicio)
    } else {
        (inicio, fim)
    };
    let d42 = NaiveDate::from_ymd_opt(
        DATA_TRANSICAO_42H.0,
        DATA_TRANSICAO_42H.1,
        DATA_TRANSICAO_42H.2,
    )
    .unwrap();
    let d40 =
        NaiveDate::from_ymd_opt(DATA_REGRA_40H.0, DATA_REGRA_40H.1, DATA_REGRA_40H.2).unwrap();
    let fim_44 = d42 - Days::new(1);
    let fim_42 = d40 - Days::new(1);

    let mut marcos = Vec::new();
    if ini < d42 && end >= d42 {
        marcos.push(d42);
    }
    if ini < d40 && end >= d40 {
        marcos.push(d40);
    }

    let mut faixas = Vec::new();
    if ini <= fim_44 {
        let f_end = end.min(fim_44);
        if ini <= f_end {
            faixas.push(ExcecaoLimiteSemanal {
                inicio: ini.to_string(),
                fim: f_end.to_string(),
                limite_semanal_minutos: 2640,
            });
        }
    }
    if ini <= fim_42 && end >= d42 {
        let f_ini = ini.max(d42);
        let f_end = end.min(fim_42);
        if f_ini <= f_end {
            faixas.push(ExcecaoLimiteSemanal {
                inicio: f_ini.to_string(),
                fim: f_end.to_string(),
                limite_semanal_minutos: 2520,
            });
        }
    }
    if end >= d40 {
        let f_ini = ini.max(d40);
        if f_ini <= end {
            faixas.push(ExcecaoLimiteSemanal {
                inicio: f_ini.to_string(),
                fim: end.to_string(),
                limite_semanal_minutos: 2400,
            });
        }
    }

    let opcao_sugerida = if end < d42 {
        LimiteSemanalOpcao::Horas44Anterior
    } else if ini >= d40 {
        LimiteSemanalOpcao::Horas40Regra2027
    } else if ini >= d42 && end < d40 {
        LimiteSemanalOpcao::Horas42Transicao2026
    } else if end >= d40 {
        LimiteSemanalOpcao::Horas40Regra2027
    } else {
        LimiteSemanalOpcao::Horas42Transicao2026
    };

    AnaliseLimiteSemanal {
        inicio: ini,
        fim: end,
        opcao_sugerida,
        atravessa_mudanca: !marcos.is_empty(),
        marcos_atravessados: marcos,
        faixas_sugeridas: faixas,
    }
}

/// Versão por texto flexível (`AAAA-MM-DD` ou `DD/MM/AAAA`) de [`analisar_limite_semanal_periodo`].
pub fn analisar_limite_semanal_datas(inicio: &str, fim: &str) -> Option<AnaliseLimiteSemanal> {
    let ini = parse_data_flex(inicio)?;
    let end = parse_data_flex(fim)?;
    if end < ini {
        return None;
    }
    Some(analisar_limite_semanal_periodo(ini, end))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EscalaJornada {
    #[default]
    SegundaASexta,
    SegundaASabado,
    Escala12x36,
    Personalizada,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegraIntrajornada {
    /// Pré-11/11/2017: período integral (1h/15min) de natureza salarial (Súmula 437 TST);
    /// A partir de 11/11/2017: apenas tempo suprimido de natureza indenizatória (Lei 13.467/2017).
    #[default]
    AutomaticaReforma,
    SempreIntegralSalarial,
    SempreSuprimidoIndenizatorio,
    NaoApurar,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarcacaoDia {
    /// Data da jornada em AAAA-MM-DD (ou DD/MM/AAAA no parser CSV).
    pub data: String,
    /// Pares de entrada e saída em HH:MM (ex.: ["08:00", "12:00", "12:30", "18:30"]).
    #[serde(default)]
    pub batidas: Vec<String>,
    #[serde(default)]
    pub falta: bool,
    #[serde(default)]
    pub folga: bool,
    #[serde(default)]
    pub feriado: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PeriodoAfastamento {
    pub inicio: String,
    pub fim: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcecaoFechamento {
    /// Data inicial da exceção de fechamento (AAAA-MM-DD).
    pub inicio: String,
    /// Data final da exceção de fechamento (AAAA-MM-DD).
    pub fim: String,
    /// Dia de fechamento vigente nesse período (1 a 31).
    pub dia_fechamento_mes: u8,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApuracaoJornada {
    /// Data inicial da apuração (AAAA-MM-DD).
    pub inicio: String,
    /// Data final da apuração (AAAA-MM-DD).
    pub fim: String,
    /// Escala padrão usada no modo arbitrado (quando não houver marcações específicas para o dia).
    #[serde(default)]
    pub escala: EscalaJornada,
    /// Dias da semana trabalhados na escala personalizada (1=Seg .. 7=Dom).
    #[serde(default)]
    pub dias_trabalho: Vec<u8>,
    /// Horários padrão para jornada arbitrada (ex.: ["08:00", "12:00", "12:30", "18:30"]).
    #[serde(default)]
    pub batidas_padrao: Vec<String>,
    /// Marcações diárias explícitas (substituem a jornada padrão na data informada).
    #[serde(default)]
    pub marcacoes: Vec<MarcacaoDia>,
    /// Texto CSV/TSV opcional com batidas (Data;E1;S1;E2;S2...), aceitando DD/MM/AAAA ou AAAA-MM-DD.
    pub csv_marcacoes: Option<String>,
    /// Limite normal diário em minutos (padrão 480 = 8h; em 12x36 usa 720 se mantido padrão).
    #[serde(default = "lim_diario")]
    pub limite_diario_minutos: u32,
    /// Limite normal semanal em minutos (padrão 2640 = 44h; informe 0 para não aplicar limite semanal).
    #[serde(default = "lim_semanal")]
    pub limite_semanal_minutos: u32,
    /// Limites semanais distintos por período (ex.: transição 44h -> 42h em 16/12/2026 -> 40h em 16/12/2027).
    /// Mantém o limite diário e o divisor salarial independentes.
    #[serde(default)]
    pub limites_semanais_por_periodo: Vec<ExcecaoLimiteSemanal>,
    /// Tolerância por batida em minutos (art. 58, § 1º, CLT — padrão 5).
    #[serde(default = "tol_batida")]
    pub tolerancia_batida_min: u32,
    /// Tolerância diária máxima em minutos (Súmula 366 TST — padrão 10).
    #[serde(default = "tol_diaria")]
    pub tolerancia_diaria_min: u32,
    /// Aplica Súmula 85, IV, TST: excedente diário dentro das 44h semanais gera apenas o adicional.
    #[serde(default)]
    pub aplicar_sumula_85: bool,
    /// Aplica redução da hora noturna urbana (22h–05h, 52m30s, fator 8/7 — art. 73, § 1º, CLT).
    #[serde(default = "sim")]
    pub apurar_hora_noturna: bool,
    /// Aplica prorrogação da hora noturna após as 05h (Súmula 60, II, TST).
    #[serde(default = "sim")]
    pub prorrogar_hora_noturna: bool,
    /// Regra de apuração do intervalo intrajornada (art. 71, § 4º, CLT).
    #[serde(default)]
    pub regra_intrajornada: RegraIntrajornada,
    /// Apura supressão do intervalo interjornada de 11h (art. 66 CLT / OJ 355 SDI-1 TST).
    #[serde(default = "sim")]
    pub apurar_interjornada: bool,
    /// No modo arbitrado, indica se houve trabalho nos feriados (gerando horas extras a 100%).
    #[serde(default)]
    pub trabalha_feriados: bool,
    /// Lista opcional de feriados explícitos (AAAA-MM-DD).
    #[serde(default)]
    pub feriados: Vec<String>,
    /// UF opcional (ex.: "RS") para carregar automaticamente feriados oficiais da tabela TBFERIADO.
    pub carregar_feriados_uf: Option<String>,
    /// Inclui pontos facultativos (Carnaval, Corpus Christi) quando carregar_feriados_uf for informado.
    #[serde(default)]
    pub incluir_pontos_facultativos: bool,
    /// Dias de falta/ausência (AAAA-MM-DD) excluídos da jornada arbitrada.
    #[serde(default)]
    pub faltas: Vec<String>,
    /// Períodos de férias gozadas ou afastamento excluídos da jornada arbitrada.
    #[serde(default)]
    pub periodos_afastamento: Vec<PeriodoAfastamento>,
    /// Dia de fechamento do cartão de ponto (1 a 31; padrão 31 = mês civil 01..31).
    /// Ex.: 15 fecha cada competência do dia 16 do mês anterior ao dia 15 do mês da competência
    /// (compatível com `diaFechamentoMes` do PJe-Calc Cidadão 2.16.0).
    #[serde(default = "dia_fechamento_padrao")]
    pub dia_fechamento_mes: u8,
    /// Exceções opcionais de dia de fechamento para períodos específicos do contrato.
    #[serde(default)]
    pub excecoes_fechamento: Vec<ExcecaoFechamento>,
    /// Se verdadeiro, omite o detalhamento diário e retorna apenas os totais mensais e gerais.
    #[serde(default)]
    pub resumo: bool,
}

fn dias_no_mes(y: i32, m: u32) -> u32 {
    let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
    let next = first.checked_add_months(Months::new(1)).unwrap();
    (next - first).num_days() as u32
}

/// Determina a competência contábil (`AAAA-MM`) à qual uma data pertence segundo o dia de
/// fechamento do cartão de ponto (1..=31). Ex.: com `dia_fechamento = 15`, `2026-01-16` até
/// `2026-02-15` compõem a competência `"2026-02"`.
pub fn competencia_por_fechamento(
    data: NaiveDate,
    dia_fechamento: u8,
    excecoes: &[(NaiveDate, NaiveDate, u8)],
) -> String {
    let dia_cfg = excecoes
        .iter()
        .find(|(a, b, _)| data >= *a && data <= *b)
        .map(|(_, _, d)| *d)
        .unwrap_or(dia_fechamento)
        .clamp(1, 31) as u32;
    let limite = dia_cfg.min(dias_no_mes(data.year(), data.month()));
    if data.day() <= limite {
        data.format("%Y-%m").to_string()
    } else {
        NaiveDate::from_ymd_opt(data.year(), data.month(), 1)
            .and_then(|d| d.checked_add_months(Months::new(1)))
            .map(|d| d.format("%Y-%m").to_string())
            .unwrap_or_else(|| data.format("%Y-%m").to_string())
    }
}

fn parse_data_flex(s: &str) -> Option<NaiveDate> {
    let t = s.trim();
    if t.len() == 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' {
        NaiveDate::parse_from_str(t, "%Y-%m-%d").ok()
    } else if t.len() == 10 && t.as_bytes()[2] == b'/' && t.as_bytes()[5] == b'/' {
        NaiveDate::parse_from_str(t, "%d/%m/%Y").ok()
    } else {
        None
    }
}

fn parse_hhmm(s: &str) -> Option<i32> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let (h, m): (i32, i32) = if let Some((h_s, m_s)) = t
        .split_once(':')
        .or_else(|| t.split_once('h'))
        .or_else(|| t.split_once('H'))
        .or_else(|| t.split_once('.'))
    {
        let h_v = h_s.trim().parse().ok()?;
        let m_v = if m_s.trim().is_empty() {
            0
        } else {
            m_s.trim().trim_end_matches("min").trim().parse().ok()?
        };
        (h_v, m_v)
    } else if t.bytes().all(|b| b.is_ascii_digit()) {
        match t.len() {
            1 | 2 => (t.parse().ok()?, 0),
            3 => (t[..1].parse().ok()?, t[1..].parse().ok()?),
            4 => (t[..2].parse().ok()?, t[2..].parse().ok()?),
            _ => return None,
        }
    } else {
        return None;
    };
    if (0..=47).contains(&h) && (0..=59).contains(&m) {
        Some(h * 60 + m)
    } else {
        None
    }
}

/// Normaliza digitação livre de horário (`"830"`, `"8:30"`, `"8h30"`, `"18"`, `"08.00"`) para `"HH:MM"`.
pub fn normalizar_hhmm(raw: &str) -> Option<String> {
    let mins = parse_hhmm(raw)?;
    Some(format!("{:02}:{:02}", mins / 60, mins % 60))
}

/// Converte limites de jornada em formato humano (`"08:00"`, `"7:20"`, `"44:00"`, `"44h"`, `"8h48"`)
/// ou em minutos diretos (`"480"`, `"2640"`) para minutos inteiros.
pub fn parse_duracao_minutos(raw: &str) -> Option<u32> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if let Some((h_s, m_s)) = t
        .split_once(':')
        .or_else(|| t.split_once('h'))
        .or_else(|| t.split_once('H'))
    {
        let h: u32 = h_s.trim().parse().ok()?;
        let m: u32 = if m_s.trim().is_empty() {
            0
        } else {
            m_s.trim().trim_end_matches("min").trim().parse().ok()?
        };
        if m < 60 && h <= 168 {
            return Some(h * 60 + m);
        }
        return None;
    }
    if let Ok(n) = t.parse::<u32>() {
        // Valores pequenos (<= 60) sem separador representam horas (ex.: "8" -> 480, "44" -> 2640);
        // valores maiores representam minutos diretos (ex.: "480", "2640").
        if n == 0 {
            return Some(0);
        } else if n <= 60 {
            return Some(n * 60);
        } else if n <= 10_080 {
            return Some(n);
        }
    }
    None
}

/// Formata minutos inteiros em `"HH:MM"` (ex.: `480` -> `"08:00"`, `2640` -> `"44:00"`).
pub fn formatar_minutos_hhmm(mins: u32) -> String {
    format!("{:02}:{:02}", mins / 60, mins % 60)
}

/// Faz parsing flexível de CSV/TSV de cartão de ponto (aceita `;`, `,` ou `\t`, datas BR/ISO e `HH:MM`).
pub fn parse_cartao_csv(texto: &str) -> Resultado<Vec<MarcacaoDia>> {
    let mut saida = Vec::new();
    for (idx, linha) in texto.lines().enumerate() {
        let l = linha.trim();
        if l.is_empty() {
            continue;
        }
        let sep = if l.contains('\t') {
            '\t'
        } else if l.contains(';') {
            ';'
        } else {
            ','
        };
        let cols: Vec<&str> = l.split(sep).map(str::trim).collect();
        let Some(dt) = cols.first().and_then(|c| parse_data_flex(c)) else {
            // Ignora linha de cabeçalho textual (ex.: "Data;Entrada 1;Saída 1;...")
            if idx == 0 {
                continue;
            }
            continue;
        };
        let mut batidas = Vec::new();
        let mut falta = false;
        let mut folga = false;
        let mut feriado = false;
        for col in cols.iter().skip(1) {
            let low = col.to_lowercase();
            if low.is_empty() || low == "-" || low == "—" {
                continue;
            }
            if low.contains("falta") || low.contains("atestado") || low.contains("afast") {
                falta = true;
            } else if low.contains("folga")
                || low.contains("dsr")
                || low.contains("férias")
                || low.contains("ferias")
            {
                folga = true;
            } else if low.contains("feriado") {
                feriado = true;
            } else if let Some(hhmm) = normalizar_hhmm(col) {
                batidas.push(hhmm);
            }
        }
        saida.push(MarcacaoDia {
            data: dt.to_string(),
            batidas,
            falta,
            folga,
            feriado,
        });
    }
    Ok(saida)
}

/// Converte pares de batidas `HH:MM` em intervalos `(inicio_min, fim_min)` tratando virada de meia-noite.
fn parse_intervalos(batidas: &[String]) -> Resultado<Vec<(i32, i32)>> {
    if batidas.is_empty() {
        return Ok(Vec::new());
    }
    if !batidas.len().is_multiple_of(2) {
        return Err(format!(
            "Número ímpar de batidas ({}): informe pares de entrada e saída em HH:MM.",
            batidas.len()
        ));
    }
    let mut out = Vec::with_capacity(batidas.len() / 2);
    let mut cursor = 0i32;
    for par in batidas.chunks(2) {
        let mut ini =
            parse_hhmm(&par[0]).ok_or_else(|| format!("Horário inválido: '{}'", par[0]))?;
        let mut fim =
            parse_hhmm(&par[1]).ok_or_else(|| format!("Horário inválido: '{}'", par[1]))?;
        if !out.is_empty() && ini < cursor {
            ini += 1440;
        }
        if fim < ini {
            fim += 1440;
        }
        if fim - ini > 1440 {
            return Err("Turno individual excede 24 horas.".into());
        }
        cursor = fim;
        out.push((ini, fim));
    }
    Ok(out)
}

/// Minutos trabalhados no período noturno urbano (22h–05h) + prorrogação após 05h (Súmula 60, II, TST).
fn minutos_noturnos(intervalos: &[(i32, i32)], prorrogar: bool) -> i32 {
    if intervalos.is_empty() {
        return 0;
    }
    let primeiro_ini = intervalos.first().unwrap().0;
    let ultimo_fim = intervalos.last().unwrap().1;
    // Prorrogação Súmula 60, II: jornada cumprida integralmente no período noturno (iniciou <= 22h ou antes das 05h cobrindo madrugada)
    let cumpriu_noturna = prorrogar
        && ((primeiro_ini <= 1320 && ultimo_fim > 1740)
            || (primeiro_ini <= 60 && ultimo_fim > 300));

    let janelas = [(0, 300), (1320, 1740), (2760, 3180)];
    let mut total = 0i32;
    for &(ini, fim) in intervalos {
        if cumpriu_noturna {
            let corte = if primeiro_ini <= 1320 && ultimo_fim > 1740 {
                1320
            } else {
                0
            };
            total += (fim - ini.max(corte)).max(0);
        } else {
            for &(j_ini, j_fim) in &janelas {
                let ov = (fim.min(j_fim) - ini.max(j_ini)).max(0);
                total += ov;
            }
        }
    }
    total
}

fn minutos_para_horas(mins: &D) -> String {
    if mins.is_zero() {
        return "0".into();
    }
    let h = contexto(mins / D::from(60))
        .with_scale_round(4, RoundingMode::HalfEven)
        .normalized();
    let s = h.to_plain_string();
    if let Some((i, f)) = s.split_once('.') {
        let f = f.trim_end_matches('0');
        if f.is_empty() {
            i.to_owned()
        } else {
            format!("{i}.{f}")
        }
    } else {
        s
    }
}

#[derive(Default)]
struct AcumuladorMes {
    periodo_inicio: Option<NaiveDate>,
    periodo_fim: Option<NaiveDate>,
    dias_trabalhados: u32,
    he_50_min: D,
    he_100_min: D,
    adicional_s85_min: D,
    intra_sal_min: D,
    intra_ind_min: D,
    inter_min: D,
    noturna_min: D,
}

impl AcumuladorMes {
    fn registrar_data(&mut self, d: NaiveDate) {
        self.periodo_inicio = Some(match self.periodo_inicio {
            Some(cur) => cur.min(d),
            None => d,
        });
        self.periodo_fim = Some(match self.periodo_fim {
            Some(cur) => cur.max(d),
            None => d,
        });
    }

    fn to_json(&self, competencia: Option<&str>) -> Value {
        let mut o = json!({
            "dias_trabalhados": self.dias_trabalhados,
            "horas_extras_50": minutos_para_horas(&self.he_50_min),
            "horas_extras_100": minutos_para_horas(&self.he_100_min),
            "horas_adicional_sumula_85": minutos_para_horas(&self.adicional_s85_min),
            "horas_intrajornada_salarial": minutos_para_horas(&self.intra_sal_min),
            "horas_intrajornada_indenizatoria": minutos_para_horas(&self.intra_ind_min),
            "horas_interjornada": minutos_para_horas(&self.inter_min),
            "horas_noturnas": minutos_para_horas(&self.noturna_min),
        });
        if let Some(c) = competencia {
            o["competencia"] = json!(c);
            if let Some(d1) = self.periodo_inicio {
                o["periodo_inicio"] = json!(d1.to_string());
            }
            if let Some(d2) = self.periodo_fim {
                o["periodo_fim"] = json!(d2.to_string());
            }
        }
        o
    }
}

fn dia_util_escala(
    d: NaiveDate,
    inicio: NaiveDate,
    escala: EscalaJornada,
    dias_custom: &[u8],
) -> bool {
    let wd = d.weekday().number_from_monday() as u8; // 1=Seg..7=Dom
    match escala {
        EscalaJornada::SegundaASexta => (1..=5).contains(&wd),
        EscalaJornada::SegundaASabado => (1..=6).contains(&wd),
        EscalaJornada::Escala12x36 => (d - inicio).num_days() % 2 == 0,
        EscalaJornada::Personalizada => {
            if dias_custom.is_empty() {
                (1..=5).contains(&wd)
            } else {
                dias_custom.contains(&wd)
            }
        }
    }
}

/// Apura cartão de ponto / jornada com suporte opcional a `TBFERIADO` do pacote local.
pub fn apurar_com_pacote(p: &ApuracaoJornada, pacote: Option<&Pacote>) -> Resultado<Value> {
    let ini = parse_data_flex(&p.inicio)
        .ok_or("inicio: informe uma data válida em AAAA-MM-DD ou DD/MM/AAAA")?;
    let fim = parse_data_flex(&p.fim)
        .ok_or("fim: informe uma data válida em AAAA-MM-DD ou DD/MM/AAAA")?;
    if fim < ini {
        return Err("fim: deve ser igual ou posterior a inicio".into());
    }
    if (fim - ini).num_days() > 3660 {
        return Err("Intervalo excede 10 anos (máximo 3.660 dias por apuração).".into());
    }
    if !(1..=31).contains(&p.dia_fechamento_mes) {
        return Err(
            "dia_fechamento_mes: informe um dia entre 1 e 31 (padrão 31 = mês civil).".into(),
        );
    }
    let mut excecoes_fech: Vec<(NaiveDate, NaiveDate, u8)> = Vec::new();
    for (idx, ex) in p.excecoes_fechamento.iter().enumerate() {
        let a = parse_data_flex(&ex.inicio).ok_or_else(|| {
            format!(
                "excecoes_fechamento[{idx}].inicio: data inválida '{}'",
                ex.inicio
            )
        })?;
        let b = parse_data_flex(&ex.fim)
            .ok_or_else(|| format!("excecoes_fechamento[{idx}].fim: data inválida '{}'", ex.fim))?;
        if b < a {
            return Err(format!("excecoes_fechamento[{idx}]: fim anterior a inicio"));
        }
        if !(1..=31).contains(&ex.dia_fechamento_mes) {
            return Err(format!(
                "excecoes_fechamento[{idx}].dia_fechamento_mes: informe de 1 a 31"
            ));
        }
        excecoes_fech.push((a, b, ex.dia_fechamento_mes));
    }

    let mut excecoes_lim_sem: Vec<(NaiveDate, NaiveDate, u32)> = Vec::new();
    for (idx, ex) in p.limites_semanais_por_periodo.iter().enumerate() {
        let a = parse_data_flex(&ex.inicio).ok_or_else(|| {
            format!(
                "limites_semanais_por_periodo[{idx}].inicio: data inválida '{}'",
                ex.inicio
            )
        })?;
        let b = parse_data_flex(&ex.fim).ok_or_else(|| {
            format!(
                "limites_semanais_por_periodo[{idx}].fim: data inválida '{}'",
                ex.fim
            )
        })?;
        if b < a {
            return Err(format!(
                "limites_semanais_por_periodo[{idx}]: fim anterior a inicio"
            ));
        }
        if ex.limite_semanal_minutos > 10_080 {
            return Err(format!(
                "limites_semanais_por_periodo[{idx}].limite_semanal_minutos: excede 168 horas"
            ));
        }
        excecoes_lim_sem.push((a, b, ex.limite_semanal_minutos));
    }

    let mut feriados: BTreeSet<NaiveDate> = BTreeSet::new();
    for f in &p.feriados {
        if let Some(d) = parse_data_flex(f) {
            feriados.insert(d);
        }
    }
    if let (Some(uf), Some(pkg)) = (p.carregar_feriados_uf.as_deref(), pacote)
        && !uf.trim().is_empty()
    {
        for f in pkg.feriados_periodo(ini, fim, Some(uf), None, p.incluir_pontos_facultativos)? {
            if let Some(d) = parse_data_flex(&f.data) {
                feriados.insert(d);
            }
        }
    }

    let mut faltas: BTreeSet<NaiveDate> = BTreeSet::new();
    for f in &p.faltas {
        if let Some(d) = parse_data_flex(f) {
            faltas.insert(d);
        }
    }
    let mut afastamentos: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for a in &p.periodos_afastamento {
        if let (Some(a1), Some(a2)) = (parse_data_flex(&a.inicio), parse_data_flex(&a.fim))
            && a2 >= a1
        {
            afastamentos.push((a1, a2));
        }
    }

    // Mescla marcações explícitas + CSV livre
    let mut mapa_marcacoes: BTreeMap<NaiveDate, MarcacaoDia> = BTreeMap::new();
    if let Some(csv) = &p.csv_marcacoes {
        for m in parse_cartao_csv(csv)? {
            if let Some(d) = parse_data_flex(&m.data) {
                mapa_marcacoes.insert(d, m);
            }
        }
    }
    for m in &p.marcacoes {
        let d = parse_data_flex(&m.data)
            .ok_or_else(|| format!("marcacoes: data inválida '{}'", m.data))?;
        mapa_marcacoes.insert(d, m.clone());
    }

    let tem_marcacoes = !mapa_marcacoes.is_empty();
    let padrao_intervalos = parse_intervalos(&p.batidas_padrao)?;
    if !tem_marcacoes && padrao_intervalos.is_empty() {
        return Err(
            "Informe batidas_padrao (ex.: [\"08:00\",\"12:00\",\"12:30\",\"18:30\"]) ou marcacoes/csv_marcacoes."
                .into(),
        );
    }

    let lim_dia = if p.escala == EscalaJornada::Escala12x36 && p.limite_diario_minutos == 480 {
        D::from(720)
    } else {
        D::from(p.limite_diario_minutos)
    };
    let lim_sem = if p.escala == EscalaJornada::Escala12x36 {
        D::zero()
    } else {
        D::from(p.limite_semanal_minutos)
    };
    let tol_dia = D::from(p.tolerancia_diaria_min);
    let data_reforma = NaiveDate::from_ymd_opt(2017, 11, 11).unwrap();

    // Agrupa resultados diários por semana ISO para cômputo exato do limite semanal e Súmula 85 IV
    struct DiaProcessado {
        data: NaiveDate,
        comp: String,
        trabalhado_efetivo: D,
        he_50_dia: D,
        he_100_dia: D,
        intra_sal: D,
        intra_ind: D,
        inter: D,
        noturna: D,
        eh_dom_fer: bool,
    }

    let mut dias_proc: Vec<DiaProcessado> = Vec::new();
    let mut limites_ciclo: BTreeMap<String, (NaiveDate, NaiveDate)> = BTreeMap::new();
    let mut ultimo_fim_abs: Option<i64> = None; // minutos desde `ini` 00:00

    let mut cursor = ini;
    while cursor <= fim {
        let comp_calendario =
            competencia_por_fechamento(cursor, p.dia_fechamento_mes, &excecoes_fech);
        limites_ciclo
            .entry(comp_calendario.clone())
            .and_modify(|(a, b)| {
                *a = (*a).min(cursor);
                *b = (*b).max(cursor);
            })
            .or_insert((cursor, cursor));
        let dia_idx = (cursor - ini).num_days();
        let eh_feriado_tab = feriados.contains(&cursor);
        let eh_afastado = afastamentos
            .iter()
            .any(|(a, b)| cursor >= *a && cursor <= *b);
        let eh_falta = faltas.contains(&cursor);

        let (intervalos, eh_feriado) = if let Some(m) = mapa_marcacoes.get(&cursor) {
            if m.falta || m.folga {
                (Vec::new(), eh_feriado_tab || m.feriado)
            } else {
                (parse_intervalos(&m.batidas)?, eh_feriado_tab || m.feriado)
            }
        } else if tem_marcacoes {
            (Vec::new(), eh_feriado_tab)
        } else {
            // Modo arbitrado
            let escala_ok = dia_util_escala(cursor, ini, p.escala, &p.dias_trabalho);
            let trabalha_hoje = if eh_falta || eh_afastado {
                false
            } else if eh_feriado_tab {
                p.trabalha_feriados && escala_ok
            } else {
                escala_ok
            };
            if trabalha_hoje {
                (padrao_intervalos.clone(), eh_feriado_tab)
            } else {
                (Vec::new(), eh_feriado_tab)
            }
        };

        if intervalos.is_empty() {
            cursor = cursor + Days::new(1);
            continue;
        }

        // 1. Interjornada (art. 66 CLT / OJ 355 SDI-1: mínimo 660 min = 11h entre jornadas)
        let first_abs = dia_idx * 1440 + intervalos.first().unwrap().0 as i64;
        let last_abs = dia_idx * 1440 + intervalos.last().unwrap().1 as i64;
        let inter_min = if p.apurar_interjornada
            && let Some(prev_fim) = ultimo_fim_abs
        {
            let descanso = first_abs - prev_fim;
            if (0..660).contains(&descanso) {
                D::from(660 - descanso)
            } else {
                D::zero()
            }
        } else {
            D::zero()
        };
        ultimo_fim_abs = Some(last_abs);

        // 2. Tempo trabalhado de relógio + redução da hora noturna (fator 8/7 -> acréscimo 1/7)
        let relogio_min: i32 = intervalos.iter().map(|(a, b)| b - a).sum();
        let not_relogio = if p.apurar_hora_noturna {
            minutos_noturnos(&intervalos, p.prorrogar_hora_noturna)
        } else {
            0
        };
        let bonus_noturno = if not_relogio > 0 {
            contexto(D::from(not_relogio) / D::from(7))
        } else {
            D::zero()
        };
        let noturna_efetiva = D::from(not_relogio) + &bonus_noturno;
        let trabalhado_efetivo = D::from(relogio_min) + &bonus_noturno;

        // 3. Intervalo intrajornada (art. 71, § 4º, CLT)
        let (mut intra_sal, mut intra_ind) = (D::zero(), D::zero());
        if p.regra_intrajornada != RegraIntrajornada::NaoApurar {
            let devido_intra = if relogio_min > 360 {
                60
            } else if relogio_min > 240 {
                15
            } else {
                0
            };
            if devido_intra > 0 {
                let maior_pausa = intervalos
                    .windows(2)
                    .map(|w| (w[1].0 - w[0].1).max(0))
                    .max()
                    .unwrap_or(0);
                // Tolera falta ínfima de intervalo apenas se <= tolerancia_batida_min? Não: art. 71 §4º apura qualquer supressão
                if maior_pausa < devido_intra {
                    let suprimido = devido_intra - maior_pausa;
                    let eh_pos_reforma = match p.regra_intrajornada {
                        RegraIntrajornada::AutomaticaReforma => cursor >= data_reforma,
                        RegraIntrajornada::SempreIntegralSalarial => false,
                        RegraIntrajornada::SempreSuprimidoIndenizatorio => true,
                        RegraIntrajornada::NaoApurar => true,
                    };
                    if eh_pos_reforma {
                        intra_ind = D::from(suprimido);
                    } else {
                        intra_sal = D::from(devido_intra);
                    }
                }
            }
        }

        // 4. Horas extras diárias (50% úteis vs. 100% domingos/feriados — Súmula 146 TST)
        let eh_dom_fer = (cursor.weekday() == Weekday::Sun
            && p.escala != EscalaJornada::Escala12x36)
            || eh_feriado;
        let (he_50_dia, he_100_dia) = if eh_dom_fer {
            (D::zero(), trabalhado_efetivo.clone())
        } else if trabalhado_efetivo > lim_dia {
            let exc = &trabalhado_efetivo - &lim_dia;
            if exc <= tol_dia {
                (D::zero(), D::zero())
            } else {
                (exc, D::zero())
            }
        } else {
            (D::zero(), D::zero())
        };

        let comp_dia = competencia_por_fechamento(cursor, p.dia_fechamento_mes, &excecoes_fech);
        dias_proc.push(DiaProcessado {
            data: cursor,
            comp: comp_dia,
            trabalhado_efetivo,
            he_50_dia,
            he_100_dia,
            intra_sal,
            intra_ind,
            inter: inter_min,
            noturna: noturna_efetiva,
            eh_dom_fer,
        });

        cursor = cursor + Days::new(1);
    }

    // Consolida semana ISO por semana ISO (limite semanal + Súmula 85 IV) e agrega por mês
    let mut por_semana: BTreeMap<(i32, u32), Vec<usize>> = BTreeMap::new();
    for (idx, d) in dias_proc.iter().enumerate() {
        let iso = d.data.iso_week();
        por_semana
            .entry((iso.year(), iso.week()))
            .or_default()
            .push(idx);
    }

    let mut por_mes: BTreeMap<String, AcumuladorMes> = BTreeMap::new();
    let mut total = AcumuladorMes::default();
    let mut diarios_json: Vec<Value> = Vec::new();

    for idxs in por_semana.values() {
        let mut soma_trab_util = D::zero();
        let mut soma_he50_dia = D::zero();
        let mut soma_norm_util = D::zero();

        for &i in idxs {
            let d = &dias_proc[i];
            if !d.eh_dom_fer {
                soma_trab_util += &d.trabalhado_efetivo;
                soma_he50_dia += &d.he_50_dia;
                let normal_dia = (&d.trabalhado_efetivo - &d.he_50_dia).max(D::zero());
                soma_norm_util += normal_dia;
            }
        }

        // Aloca ajustes semanais na competência do último dia útil da semana
        let ultima_data = idxs.last().map(|&i| dias_proc[i].data).unwrap_or(ini);
        let lim_sem_semana = if !excecoes_lim_sem.is_empty() {
            excecoes_lim_sem
                .iter()
                .find(|(a, b, _)| ultima_data >= *a && ultima_data <= *b)
                .map(|(_, _, mins)| D::from(*mins))
                .unwrap_or_else(|| lim_sem.clone())
        } else {
            lim_sem.clone()
        };

        // Apuração semanal (sem bis in idem com as horas extras diárias)
        let (extra_sem_adicional, s85_converter) = if lim_sem_semana > D::zero() {
            if p.aplicar_sumula_85 {
                // Súmula 85, IV: acima do limite semanal -> HE integral;
                // excedentes diários que ficaram dentro do limite semanal -> apenas adicional!
                let exc_semanal_total = (&soma_trab_util - &lim_sem_semana).max(D::zero());
                let exc_semanal_efetivo = if exc_semanal_total <= tol_dia {
                    D::zero()
                } else {
                    exc_semanal_total
                };
                if soma_he50_dia > exc_semanal_efetivo {
                    (D::zero(), &soma_he50_dia - &exc_semanal_efetivo)
                } else {
                    (&exc_semanal_efetivo - &soma_he50_dia, D::zero())
                }
            } else {
                let exc_sem = (&soma_norm_util - &lim_sem_semana).max(D::zero());
                let exc_ef = if exc_sem <= tol_dia {
                    D::zero()
                } else {
                    exc_sem
                };
                (exc_ef, D::zero())
            }
        } else {
            (D::zero(), D::zero())
        };

        let ultima_comp = idxs
            .last()
            .map(|&i| dias_proc[i].comp.clone())
            .unwrap_or_default();

        for &i in idxs {
            let d = &dias_proc[i];
            let m = por_mes.entry(d.comp.clone()).or_default();
            m.registrar_data(d.data);
            m.dias_trabalhados += 1;
            m.he_50_min += &d.he_50_dia;
            m.he_100_min += &d.he_100_dia;
            m.intra_sal_min += &d.intra_sal;
            m.intra_ind_min += &d.intra_ind;
            m.inter_min += &d.inter;
            m.noturna_min += &d.noturna;

            total.dias_trabalhados += 1;
            total.he_50_min += &d.he_50_dia;
            total.he_100_min += &d.he_100_dia;
            total.intra_sal_min += &d.intra_sal;
            total.intra_ind_min += &d.intra_ind;
            total.inter_min += &d.inter;
            total.noturna_min += &d.noturna;

            if !p.resumo && diarios_json.len() < 3660 {
                diarios_json.push(json!({
                    "data": d.data.to_string(),
                    "competencia": d.comp,
                    "trabalhado_horas": minutos_para_horas(&d.trabalhado_efetivo),
                    "he_50": minutos_para_horas(&d.he_50_dia),
                    "he_100": minutos_para_horas(&d.he_100_dia),
                    "intrajornada_salarial": minutos_para_horas(&d.intra_sal),
                    "intrajornada_indenizatoria": minutos_para_horas(&d.intra_ind),
                    "interjornada": minutos_para_horas(&d.inter),
                    "noturna": minutos_para_horas(&d.noturna),
                }));
            }
        }

        if extra_sem_adicional > D::zero() {
            por_mes.entry(ultima_comp.clone()).or_default().he_50_min += &extra_sem_adicional;
            total.he_50_min += &extra_sem_adicional;
        }
        if s85_converter > D::zero() {
            let m = por_mes.entry(ultima_comp).or_default();
            m.he_50_min = (&m.he_50_min - &s85_converter).max(D::zero());
            m.adicional_s85_min += &s85_converter;
            total.he_50_min = (&total.he_50_min - &s85_converter).max(D::zero());
            total.adicional_s85_min += &s85_converter;
        }
    }

    let meses: Vec<Value> = por_mes
        .iter()
        .map(|(comp, acc)| {
            let mut m = acc.to_json(Some(comp));
            if let Some((d1, d2)) = limites_ciclo.get(comp) {
                m["periodo_inicio"] = json!(d1.to_string());
                m["periodo_fim"] = json!(d2.to_string());
            }
            m
        })
        .collect();

    let analise_sem = analisar_limite_semanal_periodo(ini, fim);
    let mut avisos: Vec<String> = Vec::new();
    if analise_sem.atravessa_mudanca && p.limites_semanais_por_periodo.is_empty() {
        let marcos_txt: Vec<String> = analise_sem
            .marcos_atravessados
            .iter()
            .map(|d| d.format("%d/%m/%Y").to_string())
            .collect();
        avisos.push(format!(
            "O período ({} a {}) atravessa mudança legislativa do limite semanal em {}. Revise limites_semanais_por_periodo (mantendo limite diário e divisor salarial independentes).",
            ini.format("%d/%m/%Y"),
            fim.format("%d/%m/%Y"),
            marcos_txt.join(" e "),
        ));
    }

    let mut resp = json!({
        "inicio": ini.to_string(),
        "fim": fim.to_string(),
        "modo": if tem_marcacoes { "marcacoes_cartao" } else { "jornada_arbitrada" },
        "regras": {
            "dia_fechamento_mes": p.dia_fechamento_mes,
            "limite_diario_min": p.limite_diario_minutos,
            "limite_semanal_min": p.limite_semanal_minutos,
            "limites_semanais_por_periodo": p.limites_semanais_por_periodo,
            "tolerancia_diaria_min": p.tolerancia_diaria_min,
            "sumula_85_iv": p.aplicar_sumula_85,
            "hora_noturna_reduzida": p.apurar_hora_noturna,
            "prorrogacao_noturna_sumula_60": p.prorrogar_hora_noturna,
            "intrajornada": p.regra_intrajornada,
            "interjornada_art_66": p.apurar_interjornada,
        },
        "avisos": avisos,
        "totais": total.to_json(None),
        "meses": meses,
        "escopo": "Apuração de cartão de ponto e jornada em aritmética decimal exata. Os totais mensais podem ser lançados diretamente como verbas em calcular/horas_extras."
    });
    if !p.resumo {
        resp["dias_amostra"] = Value::Array(diarios_json);
    }
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req_base(ini: &str, fim: &str, batidas: &[&str]) -> ApuracaoJornada {
        serde_json::from_value(json!({
            "inicio": ini,
            "fim": fim,
            "batidas_padrao": batidas,
        }))
        .unwrap()
    }

    #[test]
    fn jornada_arbitrada_apura_he_50_intrajornada_pos_reforma_e_feriados() {
        let pkg = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        // 2026-01-01 (Qui, Feriado) a 2026-01-09 (Sex): 6 dias úteis (02, 05, 06, 07, 08, 09)
        // Jornada 08:00–12:00 / 12:30–18:30 = 10h trabalhadas -> 2h extras/dia + 0.5h intrajornada suprimida (pós-Reforma)
        let mut r = req_base(
            "2026-01-01",
            "2026-01-09",
            &["08:00", "12:00", "12:30", "18:30"],
        );
        r.carregar_feriados_uf = Some("RS".into());
        let out = apurar_com_pacote(&r, Some(&pkg)).unwrap();
        assert_eq!(out["totais"]["dias_trabalhados"], 6);
        assert_eq!(out["totais"]["horas_extras_50"], "12");
        assert_eq!(out["totais"]["horas_intrajornada_indenizatoria"], "3");
        assert_eq!(out["totais"]["horas_intrajornada_salarial"], "0");

        // Mesmo turno pré-Reforma (2017-10-02 a 2017-10-06 = 5 dias): intrajornada INTEGRAL (1h/dia = 5h salariais!)
        let pre = req_base(
            "2017-10-02",
            "2017-10-06",
            &["08:00", "12:00", "12:30", "18:30"],
        );
        let out_pre = apurar_com_pacote(&pre, None).unwrap();
        assert_eq!(out_pre["totais"]["horas_intrajornada_salarial"], "5");
        assert_eq!(out_pre["totais"]["horas_intrajornada_indenizatoria"], "0");
    }

    #[test]
    fn hora_noturna_reduzida_prorrogacao_interjornada_e_sumula_85() {
        // Turno noturno 22:00–05:00 sem intervalo (7h relógio = 8h fictas exatas -> 0 HE, 8h noturnas!)
        let mut not = req_base("2026-03-02", "2026-03-02", &["22:00", "05:00"]);
        not.apurar_interjornada = false;
        let out_n = apurar_com_pacote(&not, None).unwrap();
        assert_eq!(out_n["totais"]["horas_noturnas"], "8");
        assert_eq!(out_n["totais"]["horas_extras_50"], "0");

        // Interjornada: dia 1 termina 23:00, dia 2 começa 07:00 -> 8h de descanso (faltam 3h para 11h!)
        let mut inter = req_base("2026-03-02", "2026-03-03", &[]);
        inter.csv_marcacoes = Some(
            "Data;E1;S1;E2;S2\n02/03/2026;14:00;18:00;19:00;23:00\n03/03/2026;07:00;11:00;12:00;16:00"
                .into(),
        );
        let out_i = apurar_com_pacote(&inter, None).unwrap();
        assert_eq!(out_i["totais"]["horas_interjornada"], "3");

        // Súmula 85, IV: Seg–Qui 9h/dia (4h excedentes diárias), Sex 8h -> total 44h (dentro do limite semanal!)
        // Deve gerar 0h HE integral e 4h apenas adicional!
        let mut s85 = req_base("2026-03-02", "2026-03-06", &[]);
        s85.aplicar_sumula_85 = true;
        s85.csv_marcacoes = Some(
            "02/03/2026;08:00;12:00;13:00;18:00\n\
             03/03/2026;08:00;12:00;13:00;18:00\n\
             04/03/2026;08:00;12:00;13:00;18:00\n\
             05/03/2026;08:00;12:00;13:00;18:00\n\
             06/03/2026;08:00;12:00;13:00;17:00"
                .into(),
        );
        let out_85 = apurar_com_pacote(&s85, None).unwrap();
        assert_eq!(out_85["totais"]["horas_extras_50"], "0");
        assert_eq!(out_85["totais"]["horas_adicional_sumula_85"], "4");
    }

    #[test]
    fn normalizacao_flexivel_de_horarios_e_limites() {
        assert_eq!(normalizar_hhmm("830").as_deref(), Some("08:30"));
        assert_eq!(normalizar_hhmm("0800").as_deref(), Some("08:00"));
        assert_eq!(normalizar_hhmm("8:5").as_deref(), Some("08:05"));
        assert_eq!(normalizar_hhmm("18h45").as_deref(), Some("18:45"));
        assert_eq!(normalizar_hhmm("7h").as_deref(), Some("07:00"));
        assert_eq!(normalizar_hhmm("25:99"), None);

        assert_eq!(parse_duracao_minutos("08:00"), Some(480));
        assert_eq!(parse_duracao_minutos("7:20"), Some(440));
        assert_eq!(parse_duracao_minutos("44:00"), Some(2640));
        assert_eq!(parse_duracao_minutos("44h"), Some(2640));
        assert_eq!(parse_duracao_minutos("480"), Some(480));
        assert_eq!(parse_duracao_minutos("2640"), Some(2640));
        assert_eq!(parse_duracao_minutos("0"), Some(0));
        assert_eq!(formatar_minutos_hhmm(528), "08:48");
    }

    #[test]
    fn fechamento_personalizado_16_a_15_e_excecoes() {
        // Fechamento dia 15: 16/01/2026..=15/02/2026 compõem a competência 2026-02
        let mut r = req_base(
            "2026-01-16",
            "2026-02-20",
            &["08:00", "12:00", "13:00", "18:00"], // 9h/dia -> 1h HE/dia
        );
        r.dia_fechamento_mes = 15;
        let out = apurar_com_pacote(&r, None).unwrap();
        let meses = out["meses"].as_array().unwrap();
        assert_eq!(meses.len(), 2);
        assert_eq!(meses[0]["competencia"], "2026-02");
        assert_eq!(meses[0]["periodo_inicio"], "2026-01-16");
        assert_eq!(meses[0]["periodo_fim"], "2026-02-15");
        assert_eq!(meses[1]["competencia"], "2026-03");
        assert_eq!(meses[1]["periodo_inicio"], "2026-02-16");
        assert_eq!(meses[1]["periodo_fim"], "2026-02-20");

        // Padrão 31 mantém comportamento de mês civil idêntico
        assert_eq!(
            competencia_por_fechamento(NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(), 31, &[]),
            "2026-01"
        );
        // Fevereiro com fechamento 30 fecha no dia 28 sem transbordar para março
        assert_eq!(
            competencia_por_fechamento(NaiveDate::from_ymd_opt(2026, 2, 28).unwrap(), 30, &[]),
            "2026-02"
        );
    }

    #[test]
    fn sugestao_e_transicao_legislativa_do_limite_semanal() {
        assert_eq!(
            LimiteSemanalOpcao::Horas44Anterior.rotulo(),
            "44 horas | Regime anterior"
        );
        assert_eq!(
            LimiteSemanalOpcao::Horas42Transicao2026.rotulo(),
            "42 horas | Transição de 16/12/2026"
        );
        assert_eq!(
            LimiteSemanalOpcao::Horas40Regra2027.rotulo(),
            "40 horas | Regra geral a partir de 16/12/2027"
        );
        assert_eq!(
            LimiteSemanalOpcao::SemLimiteSemanal.minutos_fixos(),
            Some(0)
        );

        // 1. Integralmente no regime anterior (< 16/12/2026) -> 44h sem alerta de transição
        let a44 = analisar_limite_semanal_datas("2025-01-10", "2026-12-15").unwrap();
        assert_eq!(a44.opcao_sugerida, LimiteSemanalOpcao::Horas44Anterior);
        assert!(!a44.atravessa_mudanca);
        assert_eq!(a44.faixas_sugeridas.len(), 1);
        assert_eq!(a44.faixas_sugeridas[0].limite_semanal_minutos, 2640);

        // 2. Integralmente na transição (16/12/2026..15/12/2027) -> 42h sem alerta de transição
        let a42 = analisar_limite_semanal_datas("2026-12-16", "2027-08-31").unwrap();
        assert_eq!(a42.opcao_sugerida, LimiteSemanalOpcao::Horas42Transicao2026);
        assert!(!a42.atravessa_mudanca);
        assert_eq!(a42.faixas_sugeridas.len(), 1);
        assert_eq!(a42.faixas_sugeridas[0].limite_semanal_minutos, 2520);

        // 3. Integralmente a partir de 16/12/2027 -> 40h sem alerta de transição
        let a40 = analisar_limite_semanal_datas("2028-01-01", "2028-12-31").unwrap();
        assert_eq!(a40.opcao_sugerida, LimiteSemanalOpcao::Horas40Regra2027);
        assert!(!a40.atravessa_mudanca);
        assert_eq!(a40.faixas_sugeridas.len(), 1);
        assert_eq!(a40.faixas_sugeridas[0].limite_semanal_minutos, 2400);

        // 4. Atravessando ambos os marcos (2026-06-01 a 2028-03-31) -> alerta + 3 faixas
        let cross = analisar_limite_semanal_datas("2026-06-01", "2028-03-31").unwrap();
        assert!(cross.atravessa_mudanca);
        assert_eq!(cross.marcos_atravessados.len(), 2);
        assert_eq!(cross.faixas_sugeridas.len(), 3);
        assert_eq!(cross.faixas_sugeridas[0].fim, "2026-12-15");
        assert_eq!(cross.faixas_sugeridas[0].limite_semanal_minutos, 2640);
        assert_eq!(cross.faixas_sugeridas[1].inicio, "2026-12-16");
        assert_eq!(cross.faixas_sugeridas[1].fim, "2027-12-15");
        assert_eq!(cross.faixas_sugeridas[1].limite_semanal_minutos, 2520);
        assert_eq!(cross.faixas_sugeridas[2].inicio, "2027-12-16");
        assert_eq!(cross.faixas_sugeridas[2].limite_semanal_minutos, 2400);
    }

    #[test]
    fn limites_semanais_por_periodo_mantem_limite_diario_independente() {
        // Duas semanas com 43h cada (Seg-Sex 8h + Sáb 3h; nenhum dia excede 8h diárias):
        // Semana 1 (07/12..12/12/2026, sob 44h): 0h extras
        // Semana 2 (14/12..19/12/2026, fecha após 16/12/2026 sob 42h): 1h extra semanal!
        let mut r = req_base("2026-12-07", "2026-12-19", &[]);
        r.limite_diario_minutos = 480; // 8h diário independente
        r.limite_semanal_minutos = 2640;
        r.limites_semanais_por_periodo = vec![
            ExcecaoLimiteSemanal {
                inicio: "2026-12-01".into(),
                fim: "2026-12-15".into(),
                limite_semanal_minutos: 2640,
            },
            ExcecaoLimiteSemanal {
                inicio: "2026-12-16".into(),
                fim: "2026-12-31".into(),
                limite_semanal_minutos: 2520,
            },
        ];
        r.csv_marcacoes = Some(
            "07/12/2026;08:00;12:00;13:00;17:00\n\
             08/12/2026;08:00;12:00;13:00;17:00\n\
             09/12/2026;08:00;12:00;13:00;17:00\n\
             10/12/2026;08:00;12:00;13:00;17:00\n\
             11/12/2026;08:00;12:00;13:00;17:00\n\
             12/12/2026;08:00;11:00\n\
             14/12/2026;08:00;12:00;13:00;17:00\n\
             15/12/2026;08:00;12:00;13:00;17:00\n\
             16/12/2026;08:00;12:00;13:00;17:00\n\
             17/12/2026;08:00;12:00;13:00;17:00\n\
             18/12/2026;08:00;12:00;13:00;17:00\n\
             19/12/2026;08:00;11:00"
                .into(),
        );
        let out = apurar_com_pacote(&r, None).unwrap();
        assert_eq!(out["totais"]["horas_extras_50"], "1");
        assert!(out["avisos"].as_array().unwrap().is_empty());

        // Sem limites_semanais_por_periodo, cruzar 16/12/2026 deve emitir aviso para revisão
        r.limites_semanais_por_periodo.clear();
        let out_sem = apurar_com_pacote(&r, None).unwrap();
        assert_eq!(out_sem["totais"]["horas_extras_50"], "0");
        assert_eq!(out_sem["avisos"].as_array().unwrap().len(), 1);
    }
}
