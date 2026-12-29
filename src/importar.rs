//! Módulo unificado de importação de cálculos trabalhistas.
//!
//! Suporta 4 origens em um modelo canônico (`CalculoImportado`) reutilizado pela
//! interface gráfica, pela CLI e pelo servidor MCP:
//! 1. **`.pjc` (PJe-Calc Cidadão 2.16.0 XML em ISO-8859-1 ou UTF-8):** contrato, partes,
//!    verbas (calculadas, reflexos ligados via `internalRef`, informadas), ocorrências,
//!    FGTS, atualização monetária (inclusive ADC 58), INSS, IRPF, honorários e custas;
//! 2. **`.json` (`calculo-rs-projeto-v2`, `calculo-rs-workspace`, `exportar_pjc` ou `calcular`);**
//! 3. **`.csv` / `.tsv` (Excel / planilhas trabalhistas com decimais brasileiros).**
//!
//! Em modo `anonimizar = true` (padrão no servidor MCP para LLMs), omite número CNJ,
//! nomes de partes e documentos fiscais, preservando todos os dados contábeis.
use crate::{
    encargos::{PeriodoAliquotaEmpregador, PeriodoSimples, TipoAliquotaEmpregador},
    fechamento::{DevedorItem, ItemHonorarioFechamento, ItemMultaFechamento},
    indices::{FaseJuros, TipoJuros},
    jornada::{ExcecaoLimiteSemanal, LimiteSemanalOpcao},
    motor::Resultado,
    pjc_export::{CAPITAIS_PJECALC, ExcecaoCargaHorariaPjc, FeriasPjc, PeriodoDatasPjc},
};
use bigdecimal::BigDecimal;
use chrono::DateTime;
use chrono_tz::America::Sao_Paulo;
use quick_xml::{Reader, events::Event};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_NOS: usize = 1_500_000;
const MAX_VERBAS: usize = 2_000;
const MAX_OCORRENCIAS: usize = 40_000;

/// Entrada para a operação CLI/MCP `importar_calculo`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequisicaoImportar {
    /// Caminho (CLI) ou nome do arquivo na pasta `--dados` (MCP): `.pjc`, `.json`, `.csv` ou `.tsv`.
    pub arquivo: String,
    /// Se verdadeiro, remove identificadores pessoais (CNJ, reclamante, reclamado). Padrão true no MCP e false na CLI/GUI.
    pub anonimizar: Option<bool>,
}

/// Faixa de evolução salarial do Histórico Salarial (alimenta bases, FGTS e INSS sobre salários pagos).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricoSalarialImportado {
    pub inicio: String,
    pub fim: String,
    pub descricao: String,
    pub valor: String,
    pub incide_inss: bool,
    pub incide_fgts: bool,
}

/// Modelo canônico de um cálculo completo importado ou salvo em projeto v2.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalculoImportado {
    pub formato_origem: String,
    pub versao_origem: Option<String>,
    pub processo: ProcessoImportado,
    pub contrato: ContratoImportado,
    pub atualizacao: AtualizacaoImportada,
    pub encargos: EncargosImportados,
    pub fechamento: FechamentoImportado,
    #[serde(default)]
    pub historico_salarial: Vec<HistoricoSalarialImportado>,
    pub verbas: Vec<VerbaImportada>,
    pub fgts: Vec<FgtsImportado>,
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProcessoImportado {
    pub numero_cnj: String,
    pub reclamante: String,
    pub reclamado: String,
}

fn dia_fechamento_padrao() -> u8 {
    31
}
fn lim_diario_padrao() -> String {
    "08:00".into()
}
fn lim_semanal_padrao() -> String {
    "44:00".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContratoImportado {
    pub admissao: String,
    pub demissao: String,
    pub ajuizamento: String,
    pub data_liquidacao: String,
    pub uf: String,
    pub carga_horaria: String,
    pub salario_mensal: String,
    pub sabado_util: bool,
    pub projetar_aviso: bool,
    pub regime_parcial: bool,
    pub zerar_negativo: bool,
    pub feriados_csv: String,
    pub faltas_csv: String,
    #[serde(default = "dia_fechamento_padrao")]
    pub dia_fechamento_mes: u8,
    #[serde(default)]
    pub limite_semanal_opcao: LimiteSemanalOpcao,
    #[serde(default = "lim_semanal_padrao")]
    pub limite_semanal_personalizado: String,
    #[serde(default)]
    pub limite_semanal_confirmado: bool,
    #[serde(default = "lim_diario_padrao")]
    pub limite_diario: String,
    #[serde(default)]
    pub limites_semanais_por_periodo: Vec<ExcecaoLimiteSemanal>,
    #[serde(default)]
    pub excecoes_carga_horaria: Vec<ExcecaoCargaHorariaPjc>,
    #[serde(default)]
    pub excecoes_sabado: Vec<PeriodoDatasPjc>,
    #[serde(default)]
    pub ferias_periodos: Vec<FeriasPjc>,
}

impl Default for ContratoImportado {
    fn default() -> Self {
        Self {
            admissao: "2025-01-10".into(),
            demissao: String::new(),
            ajuizamento: "2026-02-15".into(),
            data_liquidacao: "2026-12-11".into(),
            uf: "RS".into(),
            carga_horaria: "220.0".into(),
            salario_mensal: "3000.00".into(),
            sabado_util: true,
            projetar_aviso: true,
            regime_parcial: false,
            zerar_negativo: true,
            feriados_csv: String::new(),
            faltas_csv: String::new(),
            dia_fechamento_mes: 31,
            limite_semanal_opcao: LimiteSemanalOpcao::Horas44Anterior,
            limite_semanal_personalizado: "44:00".into(),
            limite_semanal_confirmado: false,
            limite_diario: "08:00".into(),
            limites_semanais_por_periodo: Vec::new(),
            excecoes_carga_horaria: Vec::new(),
            excecoes_sabado: Vec::new(),
            ferias_periodos: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransicaoIndiceImportada {
    pub indice: String,
    pub a_partir_de: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AtualizacaoImportada {
    pub indice_principal: String,
    pub combinar_com: String,
    pub marco: String,
    pub inicio: String,
    pub fim: String,
    pub regra: String,
    pub ignorar_negativos: bool,
    pub sem_juros_selic: bool,
    #[serde(default)]
    pub fases_indices: Vec<TransicaoIndiceImportada>,
    #[serde(default)]
    pub fases_juros: Vec<FaseJuros>,
    #[serde(default)]
    pub excecoes_juros: Vec<PeriodoDatasPjc>,
}

impl Default for AtualizacaoImportada {
    fn default() -> Self {
        Self {
            indice_principal: "ipcae".into(),
            combinar_com: "ipca".into(),
            marco: "2026-02".into(),
            inicio: "2025-01".into(),
            fim: "2026-12".into(),
            regra: "mes_subsequente".into(),
            ignorar_negativos: false,
            sem_juros_selic: true,
            fases_indices: Vec::new(),
            fases_juros: Vec::new(),
            excecoes_juros: Vec::new(),
        }
    }
}

fn emp_padrao() -> String {
    "20".into()
}
fn rat_padrao() -> String {
    "3".into()
}
fn zero_str_imp() -> String {
    "0".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncargosImportados {
    pub automatico: bool,
    pub inss_patronal_pct: String,
    #[serde(default)]
    pub tipo_aliquota_empregador: TipoAliquotaEmpregador,
    #[serde(default = "emp_padrao")]
    pub inss_empresa_pct: String,
    #[serde(default = "rat_padrao")]
    pub inss_rat_pct: String,
    #[serde(default = "zero_str_imp")]
    pub inss_terceiros_pct: String,
    #[serde(default)]
    pub periodos_simples: Vec<PeriodoSimples>,
    #[serde(default)]
    pub aliquotas_por_periodos: Vec<PeriodoAliquotaEmpregador>,
    #[serde(default)]
    pub apurar_salarios_pagos: bool,
    #[serde(default)]
    pub aplicar_lei_11941: bool,
    #[serde(default)]
    pub aplicar_multa_lei_11941: bool,
    pub dependentes_irpf: String,
    pub deduzir_inss_irpf: bool,
    pub incluir_juros_irpf: bool,
    #[serde(default)]
    pub tributacao_exclusiva_13: bool,
    #[serde(default)]
    pub aposentado_maior_65: bool,
    pub meses_rra: String,
}

impl Default for EncargosImportados {
    fn default() -> Self {
        Self {
            automatico: true,
            inss_patronal_pct: "23".into(),
            tipo_aliquota_empregador: TipoAliquotaEmpregador::Fixa,
            inss_empresa_pct: "20".into(),
            inss_rat_pct: "3".into(),
            inss_terceiros_pct: "0".into(),
            periodos_simples: Vec::new(),
            aliquotas_por_periodos: Vec::new(),
            apurar_salarios_pagos: false,
            aplicar_lei_11941: false,
            aplicar_multa_lei_11941: false,
            dependentes_irpf: "0".into(),
            deduzir_inss_irpf: true,
            incluir_juros_irpf: false,
            tributacao_exclusiva_13: false,
            aposentado_maior_65: false,
            meses_rra: "1".into(),
        }
    }
}

fn zero_dec() -> String {
    "0.00".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FechamentoImportado {
    pub aliquota_multa_fgts: String,
    pub multa_art_467_fgts: bool,
    pub fgts_compoe_principal: bool,
    pub honorarios_percentual: String,
    pub honorarios_base: String,
    pub calcular_custas: bool,
    pub aplicar_teto_custas: bool,
    pub custas_pagas: String,
    pub outras_parcelas: String,
    #[serde(default = "zero_dec")]
    pub previdencia_privada: String,
    #[serde(default = "zero_dec")]
    pub pensao_alimenticia: String,
    #[serde(default)]
    pub multas_indenizacoes: Vec<ItemMultaFechamento>,
    #[serde(default)]
    pub honorarios_extras: Vec<ItemHonorarioFechamento>,
}

impl Default for FechamentoImportado {
    fn default() -> Self {
        Self {
            aliquota_multa_fgts: "40".into(),
            multa_art_467_fgts: false,
            fgts_compoe_principal: true,
            honorarios_percentual: "10".into(),
            honorarios_base: "bruto".into(),
            calcular_custas: true,
            aplicar_teto_custas: true,
            custas_pagas: "0.00".into(),
            outras_parcelas: "0.00".into(),
            previdencia_privada: "0.00".into(),
            pensao_alimenticia: "0.00".into(),
            multas_indenizacoes: Vec::new(),
            honorarios_extras: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerbaImportada {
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
    pub caracteristica: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FgtsImportado {
    pub competencia: String,
    pub aliquota: String,
    pub bases: String,
    pub base_historico: String,
    pub depositado: String,
    pub indice: String,
}

/// Normaliza valores monetários/decimais digitados em formato brasileiro ou americano
/// (`"R$ 3.000,50"` -> `"3000.50"`, `"1.234,56"` -> `"1234.56"`, `"3000.00"` -> `"3000.00"`).
pub fn normalizar_decimal_br(raw: &str) -> String {
    let mut s = raw.trim().replace([' ', '\u{00A0}'], "");
    if let Some(rest) = s.strip_prefix("R$").or_else(|| s.strip_prefix("r$")) {
        s = rest.to_owned();
    }
    if s.is_empty() {
        return String::new();
    }
    if s.contains(',') {
        // Formato brasileiro: pontos são separadores de milhar e vírgula é decimal.
        s.replace('.', "").replace(',', ".")
    } else {
        s
    }
}

/// Normaliza datas em formato brasileiro (`"10/01/2025"` -> `"2025-01-10"`) ou ISO (`"2025-01-10"`).
pub fn normalizar_data_br(raw: &str) -> String {
    let s = raw.trim();
    let partes: Vec<&str> = s.split('/').collect();
    if partes.len() == 3
        && partes[0].len() == 2
        && partes[1].len() == 2
        && partes[2].len() == 4
        && partes.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return format!("{}-{}-{}", partes[2], partes[1], partes[0]);
    }
    s.to_owned()
}

/// Normaliza competências em `"MM/AAAA"`, `"DD/MM/AAAA"`, `"AAAA-MM-DD"` ou `"AAAA-MM"` para `"AAAA-MM"`.
pub fn normalizar_competencia_br(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() >= 7
        && s.as_bytes()[4] == b'-'
        && s[..4].bytes().all(|b| b.is_ascii_digit())
        && s[5..7].bytes().all(|b| b.is_ascii_digit())
    {
        return Some(s[..7].to_owned());
    }
    let partes: Vec<&str> = s.split('/').collect();
    if partes.len() == 2
        && partes[0].len() == 2
        && partes[1].len() == 4
        && partes.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some(format!("{}-{}", partes[1], partes[0]));
    }
    if partes.len() == 3
        && partes[1].len() == 2
        && partes[2].len() == 4
        && partes.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some(format!("{}-{}", partes[2], partes[1]));
    }
    None
}

/// Ponto de entrada unificado: detecta automaticamente o formato (`.pjc`, `.json`, `.csv`/`.tsv`)
/// pelo nome e pelo conteúdo.
pub fn importar_bytes(
    bytes: &[u8],
    nome_arquivo: &str,
    anonimizar: bool,
) -> Resultado<CalculoImportado> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err("Arquivo vazio ou acima de 32 MiB.".into());
    }
    let ext = nome_arquivo
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let trimmed = bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(bytes)
        .iter()
        .copied()
        .find(|b| !b.is_ascii_whitespace());

    let mut calc = if ext == "pjc" || bytes.starts_with(b"PK\x03\x04") || trimmed == Some(b'<') {
        importar_pjc_bytes(bytes)?
    } else if ext == "json" || trimmed == Some(b'{') {
        let s = std::str::from_utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes))
            .map_err(|_| "Arquivo JSON deve estar codificado em UTF-8.")?;
        let val: Value = serde_json::from_str(s)
            .map_err(|e| format!("JSON inválido na linha {}: {e}", e.line()))?;
        importar_json_valor(&val)?
    } else if matches!(ext.as_str(), "csv" | "tsv" | "txt") {
        let texto = decodificar_texto(bytes);
        importar_csv_texto(&texto)?
    } else {
        return Err(
            "Formato não reconhecido. Use arquivo .pjc (PJe-Calc), .json (calculo-rs) ou .csv/.tsv."
                .into(),
        );
    };

    if anonimizar {
        calc.processo = ProcessoImportado::default();
    }
    Ok(calc)
}

fn decodificar_texto(bytes: &[u8]) -> String {
    let sem_bom = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(sem_bom) {
        s.to_owned()
    } else {
        let (cow, _, _) = encoding_rs::WINDOWS_1252.decode(sem_bom);
        cow.into_owned()
    }
}

// =============================================================================
// 1. IMPORTAÇÃO COMPLETA DE ARQUIVO .PJC (XML PJe-Calc Cidadão 2.16.0)
// =============================================================================
#[derive(Default)]
struct RawOcorr {
    data_inicial: String,
    base: String,
    divisor: String,
    multiplicador: String,
    quantidade: String,
    dobra: bool,
    devido: String,
    pago: String,
    indice: String,
    ativo: bool,
    valor_tipo: String, // CALCULADO | INFORMADO
}

#[derive(Default)]
struct RawVerba {
    id: Option<String>,
    tipo: String, // calculada | reflexo | informada
    nome: String,
    inc_inss: bool,
    inc_irpf: bool,
    inc_fgts: bool,
    caracteristica: String,
    zerar_negativo: bool,
    ativo: bool,
    compor_principal: bool,
    bases_ref_ids: Vec<String>,
    ocorrencias: Vec<RawOcorr>,
}

#[derive(Default)]
struct RawFgtsOcorr {
    competencia: String,
    base_historico: String,
    base_verba: String,
    aliquota: String,
    depositado: String,
    indice: String,
}

#[derive(Default)]
struct RawHon {
    devedor: String,
    tipo_valor: String,
    aliquota: String,
    base: String,
}

#[derive(Default)]
struct PjcParseState {
    stack: Vec<String>,
    versao: Option<String>,
    admissao: String,
    demissao: String,
    ajuizamento: String,
    data_liquidacao: String,
    ultima_rem: String,
    maior_rem: String,
    carga_horaria: String,
    sabado_util: Option<bool>,
    projetar_aviso: Option<bool>,
    regime_parcial: Option<bool>,
    zerar_negativo: Option<bool>,
    regra_indice: String,
    dia_fechamento_mes: Option<u8>,
    municipio_id: Option<u32>,
    cnj_num: String,
    cnj_dig: String,
    cnj_ano: String,
    cnj_jus: String,
    cnj_reg: String,
    cnj_var: String,
    reclamante: String,
    reclamado: String,

    // Verbas (pilha suporta verba base serializada inline dentro de <ItemBaseVerba><verbaDeCalculo>)
    verbas: Vec<RawVerba>,
    verba_stack: Vec<(RawVerba, usize, bool)>,
    cur_ocorr: Option<RawOcorr>,
    cur_ocorr_depth: usize,
    cur_ocorr_is_ref: bool,
    in_ocorrencia_original: bool,
    item_base_depth: usize,
    verba_ref_depth: usize,

    // FGTS
    fgts_multa: Option<bool>,
    fgts_multa_enum: String,
    fgts_467: Option<bool>,
    fgts_compor: Option<bool>,
    fgts_ocorrencias: Vec<RawFgtsOcorr>,
    cur_fgts: Option<RawFgtsOcorr>,

    // Atualização
    ind_principal: String,
    combinar_ind: bool,
    ind_outro: String,
    ind_marco: String,
    ignorar_neg: bool,
    sem_juros_apos_marco: bool,
    juros_principal: String,
    juros_pre_judicial: bool,
    cur_comb_ind: Option<(String, String)>,
    combs_ind: Vec<(String, String)>,
    cur_comb_jur: Option<(String, String)>,
    combs_jur: Vec<(String, String)>,

    // INSS / IRPF / Honorários / Custas / Multas / Faltas / Exceções
    inss_tipo_emp: String,
    inss_emp: String,
    inss_rat: String,
    inss_terc: String,
    inss_salarios_pagos: bool,
    inss_lei_11941: bool,
    inss_lei_11941_multa: bool,
    cur_simples: Option<(String, String)>,
    periodos_simples: Vec<PeriodoSimples>,
    cur_aliq_per: Option<(String, String, String, String, String)>,
    aliquotas_por_periodos: Vec<PeriodoAliquotaEmpregador>,
    cur_ex_juros: Option<(String, String)>,
    excecoes_juros: Vec<PeriodoDatasPjc>,
    cur_ex_ch: Option<(String, String, String)>,
    excecoes_ch: Vec<ExcecaoCargaHorariaPjc>,
    cur_ex_sab: Option<(String, String)>,
    excecoes_sab: Vec<PeriodoDatasPjc>,
    cur_multa: Option<(String, String, String)>,
    multas: Vec<ItemMultaFechamento>,
    cur_custa_paga: Option<String>,
    custas_pagas_reclamado: Vec<String>,
    irpf_juros: Option<bool>,
    irpf_deduz_inss: Option<bool>,
    irpf_trib_excl: Option<bool>,
    irpf_apos_65: Option<bool>,
    irpf_deps: String,
    irpf_rra: String,
    honorarios: Vec<RawHon>,
    cur_hon: Option<RawHon>,
    custas_tipo_reclamado: String,
}

fn pjc_ms_to_date(s: &str) -> Option<String> {
    let ms = s.trim().parse::<i64>().ok()?;
    if !(-62_135_510_400_000..=253_402_300_799_999).contains(&ms) {
        return None;
    }
    let dt = DateTime::from_timestamp_millis(ms)?;
    Some(dt.with_timezone(&Sao_Paulo).date_naive().to_string())
}

fn pjc_num(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() || t == "null" || t.len() > 80 {
        return None;
    }
    let d: BigDecimal = t.parse().ok()?;
    let plain = d.to_plain_string();
    // H2 do PJe-Calc grava NUMERIC(38,25) com muitos zeros à direita (ex.: 3000.0000000000000000000000000).
    // Preserva precisão normal (<= 6 casas) e remove apenas zeros finais supérfluos acima de 2 casas.
    if let Some((int_p, frac_p)) = plain.split_once('.')
        && frac_p.len() > 6
    {
        let trimmed = frac_p.trim_end_matches('0');
        return Some(if trimmed.is_empty() {
            format!("{int_p}.00")
        } else if trimmed.len() == 1 {
            format!("{int_p}.{trimmed}0")
        } else {
            format!("{int_p}.{trimmed}")
        });
    }
    Some(plain)
}

fn pjc_bool(s: &str) -> Option<bool> {
    match s.trim() {
        "true" | "SIM" => Some(true),
        "false" | "NAO" => Some(false),
        _ => None,
    }
}

fn map_indice_pjc_to_code(xml_enum: &str) -> Option<&'static str> {
    match xml_enum.trim() {
        "IPCAE" => Some("ipcae"),
        "IPCA" => Some("ipca"),
        "INPC" => Some("inpc"),
        "IGPM" => Some("igpm"),
        "TR" => Some("tr"),
        "JAM" => Some("jam"),
        "SELIC_FAZENDA" | "SELIC" => Some("selic_fazenda"),
        "SELIC_BACEN" => Some("selic_diaria"),
        "TABELA_UNICA_JT_MENSAL" | "TUACDT" => Some("unica_jt_mensal"),
        "TABELA_UNICA_JT_DIARIO" => Some("unica_jt_diaria"),
        _ => None,
    }
}

fn uf_por_trt(regiao: &str) -> Option<&'static str> {
    match regiao.trim().parse::<u32>().ok()? {
        1 => Some("RJ"),
        2 | 15 => Some("SP"),
        3 => Some("MG"),
        4 => Some("RS"),
        5 => Some("BA"),
        6 => Some("PE"),
        7 => Some("CE"),
        8 => Some("PA"),
        9 => Some("PR"),
        10 => Some("DF"),
        11 => Some("AM"),
        12 => Some("SC"),
        13 => Some("PB"),
        14 => Some("RO"),
        16 => Some("MA"),
        17 => Some("ES"),
        18 => Some("GO"),
        19 => Some("AL"),
        20 => Some("SE"),
        21 => Some("RN"),
        22 => Some("PI"),
        23 => Some("MT"),
        24 => Some("MS"),
        _ => None,
    }
}

fn importar_pjc_bytes(bytes: &[u8]) -> Resultado<CalculoImportado> {
    let xml_bytes = crate::pjc::extrair_xml_pjc(bytes)?;
    let mut xml = Reader::from_reader(xml_bytes.as_ref());
    xml.config_mut().expand_empty_elements = true;
    xml.config_mut().check_comments = true;

    let mut st = PjcParseState::default();
    let mut nos = 0usize;
    let mut cur_text = String::new();
    let mut viu_raiz = false;

    loop {
        let ev = xml
            .read_event()
            .map_err(|_| format!("XML .pjc inválido perto do byte {}.", xml.error_position()))?;
        match ev {
            Event::Decl(d) if nos == 0 => {
                if let Some(enc) = d.encoding() {
                    let enc = enc.map_err(|_| "Declaração XML inválida no .pjc.")?;
                    if !enc.eq_ignore_ascii_case(b"ISO-8859-1")
                        && !enc.eq_ignore_ascii_case(b"UTF-8")
                    {
                        return Err("O arquivo .pjc deve usar ISO-8859-1 ou UTF-8.".into());
                    }
                }
            }
            Event::Start(tag) => {
                nos += 1;
                if nos > MAX_NOS || st.stack.len() >= 96 {
                    return Err("Arquivo .pjc excede o limite de elementos ou profundidade.".into());
                }
                let nome = std::str::from_utf8(tag.name().as_ref())
                    .map_err(|_| "Tag inválida no .pjc.")?
                    .to_owned();
                if st.stack.is_empty() {
                    if viu_raiz || nome != "Calculo" {
                        return Err("O arquivo .pjc deve possuir raiz única <Calculo>.".into());
                    }
                    viu_raiz = true;
                }

                let parent = st.stack.last().map(String::as_str);
                let grand = st.stack.len().checked_sub(2).map(|i| st.stack[i].as_str());

                // Início de objetos principais (inclusive verba base serializada inline em <ItemBaseVerba><verbaDeCalculo>)
                let inicia_verba_lista = matches!(parent, Some("Set" | "List" | "Collection"))
                    && matches!(grand, Some("verbas" | "reflexos"));
                let inicia_verba_inline =
                    st.verba_ref_depth > 0 && st.stack.len() == st.verba_ref_depth;
                if (inicia_verba_lista || inicia_verba_inline)
                    && matches!(nome.as_str(), "Calculada" | "Informada" | "Reflexo")
                {
                    st.verba_stack.push((
                        RawVerba {
                            tipo: nome.to_ascii_lowercase(),
                            ativo: true,
                            compor_principal: true,
                            zerar_negativo: true,
                            caracteristica: "COMUM".into(),
                            ..Default::default()
                        },
                        st.stack.len() + 1,
                        false,
                    ));
                } else if (st.cur_ocorr.is_some() || st.cur_fgts.is_some())
                    && nome == "ocorrenciaOriginal"
                {
                    st.in_ocorrencia_original = true;
                } else if !st.verba_stack.is_empty()
                    && !st.in_ocorrencia_original
                    && st.cur_ocorr.is_none()
                    && nome == "OcorrenciaDeVerba"
                    && matches!(parent, Some("List" | "Set" | "Collection"))
                    && grand == Some("ocorrencias")
                {
                    st.cur_ocorr = Some(RawOcorr {
                        ativo: true,
                        divisor: "1".into(),
                        multiplicador: "1".into(),
                        quantidade: "1".into(),
                        pago: "0".into(),
                        indice: "1".into(),
                        ..Default::default()
                    });
                    st.cur_ocorr_depth = st.stack.len() + 1;
                    st.cur_ocorr_is_ref = false;
                } else if !st.verba_stack.is_empty()
                    && nome == "ItemBaseVerba"
                    && st.item_base_depth == 0
                {
                    st.item_base_depth = st.stack.len() + 1;
                } else if st.item_base_depth > 0
                    && st.verba_ref_depth == 0
                    && nome == "verbaDeCalculo"
                    && st.stack.len() == st.item_base_depth
                {
                    st.verba_ref_depth = st.stack.len() + 1;
                } else if nome == "internalRef" || nome == "externalRef" {
                    if st.cur_ocorr.is_some() && st.stack.len() == st.cur_ocorr_depth {
                        st.cur_ocorr_is_ref = true;
                    } else if let Some((_, depth, is_ref)) = st.verba_stack.last_mut()
                        && st.stack.len() == *depth
                    {
                        *is_ref = true;
                    }
                } else if !st.in_ocorrencia_original
                    && st.cur_fgts.is_none()
                    && nome == "OcorrenciaDeFgts"
                    && st.stack.iter().any(|t| t == "Fgts")
                {
                    st.cur_fgts = Some(RawFgtsOcorr {
                        aliquota: "8".into(),
                        base_historico: "0".into(),
                        base_verba: "0".into(),
                        depositado: "0".into(),
                        indice: "1".into(),
                        ..Default::default()
                    });
                } else if nome == "Honorario" && st.stack.iter().any(|t| t == "honorarios") {
                    st.cur_hon = Some(RawHon::default());
                } else if nome == "CombinacaoDeIndice" {
                    st.cur_comb_ind = Some((String::new(), String::new()));
                } else if nome == "CombinacaoDeJuros" {
                    st.cur_comb_jur = Some((String::new(), String::new()));
                } else if nome == "PeriodoDoINSSComOpcaoSimples" {
                    st.cur_simples = Some((String::new(), String::new()));
                } else if nome == "AliquotasDoEmpregadorPorPeriodo" {
                    st.cur_aliq_per = Some((
                        String::new(),
                        String::new(),
                        "0".into(),
                        "0".into(),
                        "0".into(),
                    ));
                } else if nome == "ExcecaoDeJurosDaAtualizacao" {
                    st.cur_ex_juros = Some((String::new(), String::new()));
                } else if nome == "ExcecaoDaCargaHorariaDoCalculo" {
                    st.cur_ex_ch = Some((String::new(), String::new(), "220.0".into()));
                } else if nome == "ExcecaoDoSabadoDoCalculo" {
                    st.cur_ex_sab = Some((String::new(), String::new()));
                } else if nome == "Multa" && st.stack.iter().any(|t| t == "multas") {
                    st.cur_multa =
                        Some((String::new(), "0.00".into(), "RECLAMANTE_RECLAMADO".into()));
                } else if nome == "CustaPaga"
                    && st.stack.iter().any(|t| t == "custasPagasDoReclamado")
                {
                    st.cur_custa_paga = Some("0.00".into());
                }

                st.stack.push(nome);
                cur_text.clear();
            }
            Event::Text(t) => {
                if cur_text.len() < 4096 {
                    cur_text.push_str(&t.decode().map_err(|_| "Texto inválido no .pjc.")?);
                }
            }
            Event::CData(t) => {
                if cur_text.len() < 4096 {
                    cur_text.push_str(&t.decode().map_err(|_| "CDATA inválido no .pjc.")?);
                }
            }
            Event::GeneralRef(r) => {
                let c = match r.as_ref() {
                    b"amp" => '&',
                    b"lt" => '<',
                    b"gt" => '>',
                    b"quot" => '"',
                    b"apos" => '\'',
                    _ => r
                        .resolve_char_ref()
                        .ok()
                        .flatten()
                        .ok_or("Entidade XML não permitida no .pjc.")?,
                };
                if cur_text.len() < 4096 {
                    cur_text.push(c);
                }
            }
            Event::End(_) => {
                let tag = st.stack.pop().ok_or("Estrutura XML inválida no .pjc.")?;
                let parent = st.stack.last().map(String::as_str);
                let grand = st.stack.len().checked_sub(2).map(|i| st.stack[i].as_str());
                let val = cur_text.trim();

                // 1. Campos diretos de <Calculo>
                if parent == Some("Calculo") {
                    match tag.as_str() {
                        "versaoDoSistema" if !val.is_empty() && val != "null" => {
                            st.versao = Some(val.to_owned());
                        }
                        "dataAdmissao" => {
                            if let Some(d) = pjc_ms_to_date(val) {
                                st.admissao = d;
                            }
                        }
                        "dataDemissao" => {
                            if let Some(d) = pjc_ms_to_date(val) {
                                st.demissao = d;
                            }
                        }
                        "dataAjuizamento" => {
                            if let Some(d) = pjc_ms_to_date(val) {
                                st.ajuizamento = d;
                            }
                        }
                        "dataDeLiquidacao" => {
                            if let Some(d) = pjc_ms_to_date(val) {
                                st.data_liquidacao = d;
                            }
                        }
                        "valorUltimaRemuneracao" => {
                            if let Some(n) = pjc_num(val) {
                                st.ultima_rem = n;
                            }
                        }
                        "valorMaiorRemuneracao" => {
                            if let Some(n) = pjc_num(val) {
                                st.maior_rem = n;
                            }
                        }
                        "valorCargaHorariaPadrao" => {
                            if let Some(n) = pjc_num(val) {
                                st.carga_horaria = n;
                            }
                        }
                        "sabadoDiaUtil" => st.sabado_util = pjc_bool(val),
                        "projetaAvisoIndenizado" => st.projetar_aviso = pjc_bool(val),
                        "zeraValorNegativo" => st.zerar_negativo = pjc_bool(val),
                        "regimeDoContrato" => st.regime_parcial = Some(val == "TEMPO_PARCIAL"),
                        "indicesAcumulados" => {
                            st.regra_indice = if val == "MES_DO_VENCIMENTO" {
                                "mes_vencimento".into()
                            } else {
                                "mes_subsequente".into()
                            };
                        }
                        "diaFechamentoMes" => {
                            if let Ok(d) = val.parse::<u8>()
                                && (1..=31).contains(&d)
                            {
                                st.dia_fechamento_mes = Some(d);
                            }
                        }
                        _ => {}
                    }
                } else if parent == Some("dadosEstruturados") && tag == "dataLiquidacao" {
                    if st.data_liquidacao.is_empty()
                        && let Some(d) = pjc_ms_to_date(val)
                    {
                        st.data_liquidacao = d;
                    }
                } else if (parent == Some("Municipio")
                    && grand == Some("municipio")
                    && tag == "externalRef")
                    || (parent == Some("externalRef") && grand == Some("municipio") && tag == "id")
                {
                    st.municipio_id = val.parse::<u32>().ok();
                } else if parent == Some("IdentificadorDoProcesso") {
                    match tag.as_str() {
                        "numero" => st.cnj_num = val.to_owned(),
                        "digito" => st.cnj_dig = val.to_owned(),
                        "ano" => st.cnj_ano = val.to_owned(),
                        "justica" => st.cnj_jus = val.to_owned(),
                        "regiao" => st.cnj_reg = val.to_owned(),
                        "vara" => st.cnj_var = val.to_owned(),
                        _ => {}
                    }
                } else if parent == Some("Reclamante") && tag == "nome" && val != "null" {
                    st.reclamante = val.to_owned();
                } else if parent == Some("Reclamado") && tag == "nome" && val != "null" {
                    st.reclamado = val.to_owned();
                }

                // 2. Ocorrências e Verbas
                if tag == "ocorrenciaOriginal" {
                    st.in_ocorrencia_original = false;
                } else if tag == "verbaDeCalculo"
                    && st.verba_ref_depth > 0
                    && st.stack.len() + 1 == st.verba_ref_depth
                {
                    st.verba_ref_depth = 0;
                } else if tag == "ItemBaseVerba"
                    && st.item_base_depth > 0
                    && st.stack.len() + 1 == st.item_base_depth
                {
                    st.item_base_depth = 0;
                } else if st.verba_ref_depth > 0
                    && (tag == "internalRef" || (parent == Some("internalRef") && tag == "id"))
                    && st.stack.len() <= st.verba_ref_depth + 2
                    && !val.is_empty()
                {
                    // Se havia um stub de referência no topo de verba_stack, a verba-reflexo dona está logo abaixo
                    let owner_idx = if st.verba_stack.len() >= 2
                        && st.verba_stack.last().is_some_and(|(_, _, r)| *r)
                    {
                        st.verba_stack.len() - 2
                    } else {
                        st.verba_stack.len().saturating_sub(1)
                    };
                    if let Some((v, _, _)) = st.verba_stack.get_mut(owner_idx) {
                        v.bases_ref_ids.push(val.to_owned());
                    }
                } else if !st.in_ocorrencia_original
                    && let Some(oc) = st.cur_ocorr.as_mut()
                {
                    if tag == "OcorrenciaDeVerba" && st.stack.len() + 1 == st.cur_ocorr_depth {
                        let finished = st.cur_ocorr.take().unwrap();
                        if !st.cur_ocorr_is_ref
                            && let Some((v, _, _)) = st.verba_stack.last_mut()
                            && v.ocorrencias.len() < MAX_OCORRENCIAS
                        {
                            v.ocorrencias.push(finished);
                        }
                        st.cur_ocorr_is_ref = false;
                        st.cur_ocorr_depth = 0;
                    } else if st.stack.len() == st.cur_ocorr_depth {
                        match tag.as_str() {
                            "dataInicial" => {
                                if let Some(d) = pjc_ms_to_date(val) {
                                    oc.data_inicial = d;
                                }
                            }
                            "base" => {
                                if let Some(n) = pjc_num(val) {
                                    oc.base = n;
                                }
                            }
                            "divisor" => {
                                if let Some(n) = pjc_num(val) {
                                    oc.divisor = n;
                                }
                            }
                            "multiplicador" => {
                                if let Some(n) = pjc_num(val) {
                                    oc.multiplicador = n;
                                }
                            }
                            "quantidade" => {
                                if let Some(n) = pjc_num(val) {
                                    oc.quantidade = n;
                                }
                            }
                            "dobra" => oc.dobra = pjc_bool(val).unwrap_or(false),
                            "devido" => {
                                if let Some(n) = pjc_num(val) {
                                    oc.devido = n;
                                }
                            }
                            "pago" => {
                                if let Some(n) = pjc_num(val) {
                                    oc.pago = n;
                                }
                            }
                            "indiceAcumulado" => {
                                if let Some(n) = pjc_num(val) {
                                    oc.indice = n;
                                }
                            }
                            "ativo" => oc.ativo = pjc_bool(val).unwrap_or(true),
                            "valor" => oc.valor_tipo = val.to_owned(),
                            _ => {}
                        }
                    }
                } else if let Some(&(_, cur_depth, _)) = st.verba_stack.last() {
                    if matches!(tag.as_str(), "Calculada" | "Informada" | "Reflexo")
                        && st.stack.len() + 1 == cur_depth
                    {
                        let (finished, _, is_ref) = st.verba_stack.pop().unwrap();
                        if !is_ref {
                            // Se era uma verba base serializada inline dentro de <ItemBaseVerba>,
                            // registra o id dela na verba-reflexo pai antes de guardá-la em st.verbas!
                            if let Some(ref fid) = finished.id
                                && let Some((parent_v, _, _)) = st.verba_stack.last_mut()
                                && !parent_v.bases_ref_ids.contains(fid)
                            {
                                parent_v.bases_ref_ids.push(fid.clone());
                            }
                            if st.verbas.len() < MAX_VERBAS {
                                st.verbas.push(finished);
                            }
                        }
                    } else if st.stack.len() == cur_depth
                        && let Some((v, _, _)) = st.verba_stack.last_mut()
                    {
                        match tag.as_str() {
                            "id" if v.id.is_none() && !val.is_empty() => {
                                v.id = Some(val.to_owned())
                            }
                            "nome" if val != "null" => v.nome = val.to_owned(),
                            "incidenciaINSS" => v.inc_inss = pjc_bool(val).unwrap_or(false),
                            "incidenciaIRPF" => v.inc_irpf = pjc_bool(val).unwrap_or(false),
                            "incidenciaFGTS" => v.inc_fgts = pjc_bool(val).unwrap_or(false),
                            "caracteristica" if val != "null" => v.caracteristica = val.to_owned(),
                            "zeraValorNegativo" => v.zerar_negativo = pjc_bool(val).unwrap_or(true),
                            "ativo" => v.ativo = pjc_bool(val).unwrap_or(true),
                            "comporPrincipal" => v.compor_principal = pjc_bool(val).unwrap_or(true),
                            _ => {}
                        }
                    }
                }

                // 3. FGTS
                if !st.in_ocorrencia_original
                    && let Some(fg) = st.cur_fgts.as_mut()
                {
                    if tag == "OcorrenciaDeFgts" {
                        let finished = st.cur_fgts.take().unwrap();
                        if !finished.competencia.is_empty() {
                            st.fgts_ocorrencias.push(finished);
                        }
                    } else if parent == Some("OcorrenciaDeFgts") {
                        match tag.as_str() {
                            "ocorrencia" => {
                                if let Some(d) = pjc_ms_to_date(val) {
                                    fg.competencia = d[..7].to_owned();
                                }
                            }
                            "baseHistorico" => {
                                if let Some(n) = pjc_num(val) {
                                    fg.base_historico = n;
                                }
                            }
                            "baseVerba" => {
                                if let Some(n) = pjc_num(val) {
                                    fg.base_verba = n;
                                }
                            }
                            "aliquotaDoFgtsEnum" => {
                                fg.aliquota = if val == "DOIS_POR_CENTO" { "2" } else { "8" }.into()
                            }
                            "depositado" => {
                                if let Some(n) = pjc_num(val) {
                                    fg.depositado = n;
                                }
                            }
                            "indiceAcumulado" => {
                                if let Some(n) = pjc_num(val) {
                                    fg.indice = n;
                                }
                            }
                            _ => {}
                        }
                    }
                } else if parent == Some("Fgts") {
                    match tag.as_str() {
                        "multa" => st.fgts_multa = pjc_bool(val),
                        "multaDoFgts" => st.fgts_multa_enum = val.to_owned(),
                        "multaDoArtigo467" => st.fgts_467 = pjc_bool(val),
                        "comporPrincipal" => st.fgts_compor = pjc_bool(val),
                        _ => {}
                    }
                }

                // 4. Atualização, INSS, IRPF, Honorários, Custas
                if parent == Some("ParametrosDeAtualizacao") {
                    match tag.as_str() {
                        "indiceTrabalhista" => st.ind_principal = val.to_owned(),
                        "combinarOutroIndice" => st.combinar_ind = pjc_bool(val).unwrap_or(false),
                        "outroIndiceTrabalhista" if val != "null" => st.ind_outro = val.to_owned(),
                        "apartirDeOutroIndice" => {
                            if let Some(d) = pjc_ms_to_date(val) {
                                st.ind_marco = d[..7].to_owned();
                            }
                        }
                        "ignorarTaxaNegativa" => st.ignorar_neg = pjc_bool(val).unwrap_or(false),
                        "juros" if val != "null" => st.juros_principal = val.to_owned(),
                        "aplicarJurosFasePreJudicial" => {
                            st.juros_pre_judicial = pjc_bool(val).unwrap_or(false)
                        }
                        "jurosPrevidenciariosDosSalariosDevidosDoINSS" => {
                            st.inss_lei_11941 = pjc_bool(val).unwrap_or(false)
                        }
                        "aplicarMultaDosSalariosDevidosDoINSS" => {
                            st.inss_lei_11941_multa = pjc_bool(val).unwrap_or(false)
                        }
                        "combinarOutroJuros" => {}
                        _ => {}
                    }
                } else if tag == "CombinacaoDeIndice" {
                    if let Some((ind, dt)) = st.cur_comb_ind.take()
                        && !ind.is_empty()
                        && !dt.is_empty()
                    {
                        st.combs_ind.push((ind, dt));
                    }
                } else if parent == Some("CombinacaoDeIndice") {
                    match tag.as_str() {
                        "outroIndiceTrabalhista" if val != "null" => {
                            st.ind_outro = val.to_owned();
                            if let Some(c) = st.cur_comb_ind.as_mut() {
                                c.0 = val.to_owned();
                            }
                        }
                        "apartirDeOutroIndice" => {
                            if let Some(d) = pjc_ms_to_date(val) {
                                st.ind_marco = d[..7].to_owned();
                                if let Some(c) = st.cur_comb_ind.as_mut() {
                                    c.1 = d;
                                }
                            }
                        }
                        _ => {}
                    }
                } else if tag == "CombinacaoDeJuros" {
                    if let Some((jur, dt)) = st.cur_comb_jur.take()
                        && !jur.is_empty()
                        && !dt.is_empty()
                    {
                        st.combs_jur.push((jur, dt));
                    }
                } else if parent == Some("CombinacaoDeJuros") {
                    match tag.as_str() {
                        "outroJuros" if val != "null" => {
                            if val == "SEM_JUROS" {
                                st.sem_juros_apos_marco = true;
                            }
                            if let Some(c) = st.cur_comb_jur.as_mut() {
                                c.0 = val.to_owned();
                            }
                        }
                        "apartirDeOutroJuros" => {
                            if let Some(d) = pjc_ms_to_date(val)
                                && let Some(c) = st.cur_comb_jur.as_mut()
                            {
                                c.1 = d;
                            }
                        }
                        _ => {}
                    }
                } else if parent == Some("Inss") {
                    match tag.as_str() {
                        "tipoAliquotaEmpregador" if val != "null" => {
                            st.inss_tipo_emp = val.to_owned();
                        }
                        "apurarInssSobreSalariosPagos" => {
                            st.inss_salarios_pagos = pjc_bool(val).unwrap_or(false);
                        }
                        "aliquotaEmpresaFixa" => {
                            if let Some(n) = pjc_num(val) {
                                st.inss_emp = n;
                            }
                        }
                        "aliquotaRATFixa" => {
                            if let Some(n) = pjc_num(val) {
                                st.inss_rat = n;
                            }
                        }
                        "aliquotaTerceirosFixa" => {
                            if let Some(n) = pjc_num(val) {
                                st.inss_terc = n;
                            }
                        }
                        _ => {}
                    }
                } else if tag == "PeriodoDoINSSComOpcaoSimples" {
                    if let Some((i, f)) = st.cur_simples.take()
                        && !i.is_empty()
                        && !f.is_empty()
                    {
                        st.periodos_simples.push(PeriodoSimples {
                            inicio: i,
                            fim: f,
                            anexo_iv: false,
                        });
                    }
                } else if parent == Some("PeriodoDoINSSComOpcaoSimples") {
                    if let Some(ps) = st.cur_simples.as_mut() {
                        if tag == "dataInicioSimples"
                            && let Some(d) = pjc_ms_to_date(val)
                        {
                            ps.0 = d;
                        } else if tag == "dataTerminoSimples"
                            && let Some(d) = pjc_ms_to_date(val)
                        {
                            ps.1 = d;
                        }
                    }
                } else if tag == "AliquotasDoEmpregadorPorPeriodo" {
                    if let Some((i, f, e, r, t)) = st.cur_aliq_per.take()
                        && !i.is_empty()
                        && !f.is_empty()
                    {
                        st.aliquotas_por_periodos.push(PeriodoAliquotaEmpregador {
                            inicio: i,
                            fim: f,
                            empresa: e,
                            rat: r,
                            terceiros: t,
                            descricao: None,
                        });
                    }
                } else if parent == Some("AliquotasDoEmpregadorPorPeriodo") {
                    if let Some(ap) = st.cur_aliq_per.as_mut() {
                        match tag.as_str() {
                            "dataInicioPeriodo" => {
                                if let Some(d) = pjc_ms_to_date(val) {
                                    ap.0 = d;
                                }
                            }
                            "dataTerminoPeriodo" => {
                                if let Some(d) = pjc_ms_to_date(val) {
                                    ap.1 = d;
                                }
                            }
                            "aliquotaEmpresa" => {
                                if let Some(n) = pjc_num(val) {
                                    ap.2 = n;
                                }
                            }
                            "aliquotaRAT" => {
                                if let Some(n) = pjc_num(val) {
                                    ap.3 = n;
                                }
                            }
                            "aliquotaTerceiros" => {
                                if let Some(n) = pjc_num(val) {
                                    ap.4 = n;
                                }
                            }
                            _ => {}
                        }
                    }
                } else if tag == "ExcecaoDeJurosDaAtualizacao" {
                    if let Some((i, f)) = st.cur_ex_juros.take()
                        && !i.is_empty()
                        && !f.is_empty()
                    {
                        st.excecoes_juros
                            .push(PeriodoDatasPjc { inicio: i, fim: f });
                    }
                } else if parent == Some("ExcecaoDeJurosDaAtualizacao") {
                    if let Some(ex) = st.cur_ex_juros.as_mut() {
                        if tag == "dataInicio"
                            && let Some(d) = pjc_ms_to_date(val)
                        {
                            ex.0 = d;
                        } else if tag == "dataFim"
                            && let Some(d) = pjc_ms_to_date(val)
                        {
                            ex.1 = d;
                        }
                    }
                } else if tag == "ExcecaoDaCargaHorariaDoCalculo" {
                    if let Some((i, f, ch)) = st.cur_ex_ch.take()
                        && !i.is_empty()
                        && !f.is_empty()
                    {
                        st.excecoes_ch.push(ExcecaoCargaHorariaPjc {
                            inicio: i,
                            fim: f,
                            carga_horaria: ch,
                        });
                    }
                } else if parent == Some("ExcecaoDaCargaHorariaDoCalculo") {
                    if let Some(ex) = st.cur_ex_ch.as_mut() {
                        if tag == "dataInicioExcecao"
                            && let Some(d) = pjc_ms_to_date(val)
                        {
                            ex.0 = d;
                        } else if tag == "dataTerminoExcecao"
                            && let Some(d) = pjc_ms_to_date(val)
                        {
                            ex.1 = d;
                        } else if tag == "valorCargaHoraria"
                            && let Some(n) = pjc_num(val)
                        {
                            ex.2 = n;
                        }
                    }
                } else if tag == "ExcecaoDoSabadoDoCalculo" {
                    if let Some((i, f)) = st.cur_ex_sab.take()
                        && !i.is_empty()
                        && !f.is_empty()
                    {
                        st.excecoes_sab.push(PeriodoDatasPjc { inicio: i, fim: f });
                    }
                } else if parent == Some("ExcecaoDoSabadoDoCalculo") {
                    if let Some(ex) = st.cur_ex_sab.as_mut() {
                        if tag == "dataInicioExcecaoSabado"
                            && let Some(d) = pjc_ms_to_date(val)
                        {
                            ex.0 = d;
                        } else if tag == "dataTerminoExcecaoSabado"
                            && let Some(d) = pjc_ms_to_date(val)
                        {
                            ex.1 = d;
                        }
                    }
                } else if tag == "Multa" {
                    if let Some((desc, valor, cd)) = st.cur_multa.take() {
                        let devedor = if cd == "RECLAMADO_RECLAMANTE" {
                            DevedorItem::Reclamante
                        } else {
                            DevedorItem::Reclamado
                        };
                        st.multas.push(ItemMultaFechamento {
                            descricao: if desc.is_empty() {
                                "Multa / Indenização".into()
                            } else {
                                desc
                            },
                            valor_corrigido: valor,
                            juros_mora: "0.00".into(),
                            devedor,
                            compoe_bruto: true,
                        });
                    }
                } else if parent == Some("Multa") {
                    if let Some(m) = st.cur_multa.as_mut() {
                        match tag.as_str() {
                            "descricao" if val != "null" => m.0 = val.to_owned(),
                            "valorMulta" => {
                                if let Some(n) = pjc_num(val) {
                                    m.1 = n;
                                }
                            }
                            "tipoCredorDevedor" if val != "null" => m.2 = val.to_owned(),
                            _ => {}
                        }
                    }
                } else if tag == "CustaPaga" {
                    if let Some(v) = st.cur_custa_paga.take() {
                        st.custas_pagas_reclamado.push(v);
                    }
                } else if parent == Some("CustaPaga")
                    && tag == "valor"
                    && let Some(c) = st.cur_custa_paga.as_mut()
                    && let Some(n) = pjc_num(val)
                {
                    *c = n;
                } else if parent == Some("Irpf") {
                    match tag.as_str() {
                        "incidirSobreJurosDeMora" => st.irpf_juros = pjc_bool(val),
                        "deduzirContribuicaoSocialDevidaPeloReclamante" => {
                            st.irpf_deduz_inss = pjc_bool(val)
                        }
                        "considerarTributacaoExclusiva" => st.irpf_trib_excl = pjc_bool(val),
                        "aposentadoMaiorQue65Anos" => st.irpf_apos_65 = pjc_bool(val),
                        "quantidadeDependentes" if val != "null" => st.irpf_deps = val.to_owned(),
                        "qtdMesesRendimentoTributaveis" if val != "null" => {
                            st.irpf_rra = val.to_owned()
                        }
                        _ => {}
                    }
                } else if let Some(h) = st.cur_hon.as_mut() {
                    if tag == "Honorario" {
                        let finished = st.cur_hon.take().unwrap();
                        st.honorarios.push(finished);
                    } else if parent == Some("Honorario") {
                        match tag.as_str() {
                            "tipoDeDevedor" => h.devedor = val.to_owned(),
                            "tipoValor" => h.tipo_valor = val.to_owned(),
                            "aliquota" => {
                                if let Some(n) = pjc_num(val) {
                                    h.aliquota = n;
                                }
                            }
                            "baseParaApuracao" => h.base = val.to_owned(),
                            _ => {}
                        }
                    }
                } else if parent == Some("CustasJudiciais")
                    && tag == "tipoDeCustasDeConhecimentoDoReclamado"
                {
                    st.custas_tipo_reclamado = val.to_owned();
                }

                cur_text.clear();
            }
            Event::Comment(_) => {}
            Event::Eof => break,
            _ => {
                return Err("Declaração DTD ou instrução XML não permitida no .pjc.".into());
            }
        }
    }

    if !viu_raiz || !st.stack.is_empty() {
        return Err("XML .pjc incompleto.".into());
    }

    // Monta CNJ formatado quando presente
    let numero_cnj = if !st.cnj_num.is_empty() && !st.cnj_ano.is_empty() {
        format!(
            "{:0>7}-{:0>2}.{:0>4}.{}.{:0>2}.{:0>4}",
            st.cnj_num, st.cnj_dig, st.cnj_ano, st.cnj_jus, st.cnj_reg, st.cnj_var
        )
    } else {
        String::new()
    };

    // Infere UF a partir do código do município ou da região do TRT no CNJ
    let uf = st
        .municipio_id
        .and_then(|cod| {
            CAPITAIS_PJECALC
                .iter()
                .find(|(_, c, _)| *c == cod)
                .map(|(u, _, _)| *u)
        })
        .or_else(|| uf_por_trt(&st.cnj_reg))
        .unwrap_or("RS")
        .to_owned();

    // Mapeia ID XML de cada verba -> identificador único de slug para reconstruir reflexos
    let mut xml_id_to_slug: HashMap<String, String> = HashMap::new();
    let mut used_slugs: BTreeMap<String, usize> = BTreeMap::new();
    let mut verba_slugs: Vec<String> = Vec::with_capacity(st.verbas.len());
    for (idx, rv) in st.verbas.iter().enumerate() {
        let base_slug = if rv.nome.trim().is_empty() {
            format!("verba_{}", idx + 1)
        } else {
            slugify(&rv.nome)
        };
        let count = used_slugs.entry(base_slug.clone()).or_insert(0);
        *count += 1;
        let slug = if *count == 1 {
            base_slug
        } else {
            format!("{base_slug}_{}", *count)
        };
        if let Some(xid) = &rv.id {
            xml_id_to_slug.insert(xid.clone(), slug.clone());
        }
        verba_slugs.push(slug);
    }

    let mut avisos: Vec<String> = Vec::new();
    let mut verbas_out: Vec<VerbaImportada> = Vec::new();
    let mut min_comp = String::new();
    let mut max_comp = String::new();
    let mut seen_pair: BTreeMap<(String, String), usize> = BTreeMap::new();

    for (v_idx, rv) in st.verbas.iter().enumerate() {
        if !rv.ativo || !rv.compor_principal {
            continue;
        }
        let slug_base = &verba_slugs[v_idx];
        let titulo = if rv.nome.trim().is_empty() {
            format!("Verba #{}", v_idx + 1)
        } else {
            rv.nome.trim().to_owned()
        };
        let bases_resolvidas: Vec<String> = rv
            .bases_ref_ids
            .iter()
            .filter_map(|xid| xml_id_to_slug.get(xid).cloned())
            .collect();

        for oc in &rv.ocorrencias {
            if !oc.ativo {
                continue;
            }
            let comp = if oc.data_inicial.len() >= 7 {
                oc.data_inicial[..7].to_owned()
            } else if st.demissao.len() >= 7 {
                st.demissao[..7].to_owned()
            } else {
                "2026-01".into()
            };
            if min_comp.is_empty() || comp < min_comp {
                min_comp = comp.clone();
            }
            if max_comp.is_empty() || comp > max_comp {
                max_comp = comp.clone();
            }

            // Garante par (competencia, verba) único mesmo em PJCs com duas ocorrências no mesmo mês
            let key = (comp.clone(), slug_base.clone());
            let occ_n = seen_pair.entry(key).or_insert(0);
            *occ_n += 1;
            let verba_id = if *occ_n == 1 {
                slug_base.clone()
            } else {
                format!("{slug_base}_{}", *occ_n)
            };

            let (tipo, base, divisor, mult, qtd) = if oc.valor_tipo == "INFORMADO"
                || rv.tipo == "informada"
                || (oc.base.is_empty() && !oc.devido.is_empty())
            {
                (
                    "informada".into(),
                    if oc.devido.is_empty() {
                        "0".into()
                    } else {
                        oc.devido.clone()
                    },
                    "1".into(),
                    "1".into(),
                    "1".into(),
                )
            } else if rv.tipo == "reflexo" && !bases_resolvidas.is_empty() {
                let mut m_str = oc.multiplicador.clone();
                if oc.dobra
                    && let Ok(d) = m_str.parse::<BigDecimal>()
                {
                    m_str = (d * 2i32).to_plain_string();
                }
                (
                    "reflexo".into(),
                    bases_resolvidas.join(", "),
                    oc.divisor.clone(),
                    m_str,
                    oc.quantidade.clone(),
                )
            } else {
                let mut m_str = oc.multiplicador.clone();
                if oc.dobra
                    && let Ok(d) = m_str.parse::<BigDecimal>()
                {
                    m_str = (d * 2i32).to_plain_string();
                }
                (
                    "calculada".into(),
                    if oc.base.is_empty() {
                        "0".into()
                    } else {
                        oc.base.clone()
                    },
                    oc.divisor.clone(),
                    m_str,
                    oc.quantidade.clone(),
                )
            };

            let ind = if oc.indice.is_empty() || oc.indice == "0" {
                "1".into()
            } else {
                oc.indice.clone()
            };

            verbas_out.push(VerbaImportada {
                competencia: comp,
                verba: verba_id,
                titulo: titulo.clone(),
                tipo,
                base,
                divisor,
                multiplicador: mult,
                quantidade: qtd,
                pago: if oc.pago.is_empty() {
                    "0".into()
                } else {
                    oc.pago.clone()
                },
                indice: ind,
                juros_percentual: "0".into(),
                zerar_negativo: rv.zerar_negativo,
                inc_inss: rv.inc_inss,
                inc_irpf: rv.inc_irpf,
                inc_fgts: rv.inc_fgts,
                caracteristica: if rv.caracteristica.is_empty() {
                    "COMUM".into()
                } else {
                    rv.caracteristica.clone()
                },
            });
        }
    }

    // Reordena verbas garantindo que bases de reflexo venham antes dos reflexos no mesmo mês
    verbas_out.sort_by_key(|v| if v.tipo == "reflexo" { 1u8 } else { 0u8 });

    // Reconstrói depósitos de FGTS sem perder base_verba
    let mut fgts_out: Vec<FgtsImportado> = Vec::new();
    let mut fgts_vistos: BTreeMap<String, usize> = BTreeMap::new();
    for fg in &st.fgts_ocorrencias {
        if fgts_vistos.contains_key(&fg.competencia) {
            continue;
        }
        fgts_vistos.insert(fg.competencia.clone(), 1);
        let bh = fg
            .base_historico
            .parse::<BigDecimal>()
            .unwrap_or_else(|_| BigDecimal::from(0));
        let bv = fg
            .base_verba
            .parse::<BigDecimal>()
            .unwrap_or_else(|_| BigDecimal::from(0));
        // Verifica quais verbas do mês incidem FGTS; se não houver base_verba, usa só histórico
        let bases_mes: Vec<String> = if bv > 0 {
            verbas_out
                .iter()
                .filter(|v| v.competencia == fg.competencia && v.inc_fgts)
                .map(|v| v.verba.clone())
                .collect()
        } else {
            Vec::new()
        };
        let (bases_str, base_hist_final) = if !bases_mes.is_empty() {
            (bases_mes.join(", "), bh.to_plain_string())
        } else {
            (String::new(), (bh + bv).to_plain_string())
        };
        fgts_out.push(FgtsImportado {
            competencia: fg.competencia.clone(),
            aliquota: fg.aliquota.clone(),
            bases: bases_str,
            base_historico: base_hist_final,
            depositado: fg.depositado.clone(),
            indice: if fg.indice.is_empty() || fg.indice == "0" {
                "1".into()
            } else {
                fg.indice.clone()
            },
        });
    }

    let salario_mensal = if !st.ultima_rem.is_empty() {
        st.ultima_rem
    } else if !st.maior_rem.is_empty() {
        st.maior_rem
    } else {
        verbas_out
            .iter()
            .find(|v| v.tipo == "calculada")
            .map(|v| v.base.clone())
            .unwrap_or_else(|| "3000.00".into())
    };

    let contrato = ContratoImportado {
        admissao: if st.admissao.is_empty() {
            "2025-01-01".into()
        } else {
            st.admissao
        },
        demissao: st.demissao,
        ajuizamento: if st.ajuizamento.is_empty() {
            "2026-01-01".into()
        } else {
            st.ajuizamento
        },
        data_liquidacao: if st.data_liquidacao.is_empty() {
            "2026-12-11".into()
        } else {
            st.data_liquidacao
        },
        uf,
        carga_horaria: if st.carga_horaria.is_empty() {
            "220.0".into()
        } else {
            st.carga_horaria
        },
        salario_mensal,
        sabado_util: st.sabado_util.unwrap_or(true),
        projetar_aviso: st.projetar_aviso.unwrap_or(true),
        regime_parcial: st.regime_parcial.unwrap_or(false),
        zerar_negativo: st.zerar_negativo.unwrap_or(true),
        feriados_csv: String::new(),
        faltas_csv: String::new(),
        dia_fechamento_mes: st.dia_fechamento_mes.unwrap_or(31),
        limite_semanal_opcao: LimiteSemanalOpcao::Horas44Anterior,
        limite_semanal_personalizado: "44:00".into(),
        limite_semanal_confirmado: false,
        limite_diario: "08:00".into(),
        limites_semanais_por_periodo: Vec::new(),
        excecoes_carga_horaria: st.excecoes_ch,
        excecoes_sabado: st.excecoes_sab,
        ferias_periodos: Vec::new(),
    };

    let ind1 = map_indice_pjc_to_code(&st.ind_principal)
        .unwrap_or("ipcae")
        .to_owned();
    let ind2 = if st.combinar_ind && !st.ind_outro.is_empty() {
        map_indice_pjc_to_code(&st.ind_outro)
            .unwrap_or("selic_fazenda")
            .to_owned()
    } else {
        String::new()
    };
    let marco = if !st.ind_marco.is_empty() {
        st.ind_marco
    } else {
        contrato
            .ajuizamento
            .get(..7)
            .unwrap_or("2026-02")
            .to_owned()
    };
    let map_juros_pjc = |xml_j: &str| -> TipoJuros {
        match xml_j.trim() {
            "TAXA_LEGAL" => TipoJuros::TaxaLegal,
            "JUROS_PADRAO" => TipoJuros::JurosPadrao1Am,
            "TRD_SIMPLES" => TipoJuros::TrdSimples,
            "FAZENDA_PUBLICA" => TipoJuros::FazendaPublica,
            "SELIC_FAZENDA" | "SELIC" => TipoJuros::SelicFazenda,
            _ => TipoJuros::SemJuros,
        }
    };
    let mut fases_indices: Vec<TransicaoIndiceImportada> = st
        .combs_ind
        .iter()
        .filter_map(|(ind_xml, mm)| {
            let code = map_indice_pjc_to_code(ind_xml)?;
            Some(TransicaoIndiceImportada {
                indice: code.to_owned(),
                a_partir_de: mm.clone(),
            })
        })
        .collect();
    fases_indices.sort_by(|a, b| a.a_partir_de.cmp(&b.a_partir_de));

    let mut combs_jur_ord = st.combs_jur.clone();
    combs_jur_ord.sort_by(|a, b| a.1.cmp(&b.1));

    let mut fases_juros: Vec<FaseJuros> = Vec::new();
    if !st.juros_principal.is_empty() {
        let j1 = map_juros_pjc(&st.juros_principal);
        if j1 != TipoJuros::SemJuros || !combs_jur_ord.is_empty() {
            // A fase base (<juros>) sempre antecede a 1ª <CombinacaoDeJuros> no PJe-Calc.
            let ini_base = if let Some((_, primeira_comb)) = combs_jur_ord.first()
                && contrato.admissao.as_str() >= primeira_comb.as_str()
            {
                chrono::NaiveDate::parse_from_str(primeira_comb, "%Y-%m-%d")
                    .ok()
                    .and_then(|d| d.pred_opt())
                    .map(|d| d.to_string())
                    .unwrap_or_else(|| contrato.admissao.clone())
            } else {
                contrato.admissao.clone()
            };
            fases_juros.push(FaseJuros {
                juros: j1,
                a_partir_de: ini_base,
                taxa_mensal: None,
                aplicar_pre_judicial: st.juros_pre_judicial,
            });
        }
    }
    for (j_xml, dt) in &combs_jur_ord {
        fases_juros.push(FaseJuros {
            juros: map_juros_pjc(j_xml),
            a_partir_de: dt.clone(),
            taxa_mensal: None,
            aplicar_pre_judicial: false,
        });
    }

    let atualizacao = AtualizacaoImportada {
        indice_principal: ind1,
        combinar_com: ind2,
        marco,
        inicio: if !min_comp.is_empty() {
            min_comp
        } else {
            contrato.admissao.get(..7).unwrap_or("2025-01").to_owned()
        },
        fim: contrato
            .data_liquidacao
            .get(..7)
            .unwrap_or("2026-12")
            .to_owned(),
        regra: if st.regra_indice.is_empty() {
            "mes_subsequente".into()
        } else {
            st.regra_indice
        },
        ignorar_negativos: st.ignorar_neg,
        sem_juros_selic: st.sem_juros_apos_marco,
        fases_indices,
        fases_juros,
        excecoes_juros: st.excecoes_juros,
    };

    let pat_soma = [&st.inss_emp, &st.inss_rat, &st.inss_terc]
        .iter()
        .filter_map(|s| s.parse::<BigDecimal>().ok())
        .fold(BigDecimal::from(0), |acc, x| acc + x);
    let tipo_emp = if st.inss_tipo_emp == "POR_PERIODO" || !st.aliquotas_por_periodos.is_empty() {
        TipoAliquotaEmpregador::PorPeriodo
    } else {
        TipoAliquotaEmpregador::Fixa
    };
    let encargos = EncargosImportados {
        automatico: true,
        inss_patronal_pct: if pat_soma > 0 {
            pat_soma.to_plain_string()
        } else {
            "23".into()
        },
        tipo_aliquota_empregador: tipo_emp,
        inss_empresa_pct: if st.inss_emp.is_empty() {
            "20".into()
        } else {
            st.inss_emp
        },
        inss_rat_pct: if st.inss_rat.is_empty() {
            "3".into()
        } else {
            st.inss_rat
        },
        inss_terceiros_pct: if st.inss_terc.is_empty() {
            "0".into()
        } else {
            st.inss_terc
        },
        periodos_simples: st.periodos_simples,
        aliquotas_por_periodos: st.aliquotas_por_periodos,
        apurar_salarios_pagos: st.inss_salarios_pagos,
        aplicar_lei_11941: st.inss_lei_11941,
        aplicar_multa_lei_11941: st.inss_lei_11941_multa,
        dependentes_irpf: if st.irpf_deps.is_empty() {
            "0".into()
        } else {
            st.irpf_deps
        },
        deduzir_inss_irpf: st.irpf_deduz_inss.unwrap_or(true),
        incluir_juros_irpf: st.irpf_juros.unwrap_or(false),
        tributacao_exclusiva_13: st.irpf_trib_excl.unwrap_or(false),
        aposentado_maior_65: st.irpf_apos_65.unwrap_or(false),
        meses_rra: if st.irpf_rra.is_empty() {
            "1".into()
        } else {
            st.irpf_rra
        },
    };

    let aliq_multa = match (st.fgts_multa, st.fgts_multa_enum.as_str()) {
        (Some(false), _) => "0",
        (_, "VINTE_POR_CENTO") => "20",
        (_, "QUARENTA_POR_CENTO") => "40",
        _ => "40",
    };
    let hon_recl = st.honorarios.iter().find(|h| {
        h.devedor == "RECLAMADO" && h.tipo_valor == "CALCULADO" && !h.aliquota.is_empty()
    });
    let (hon_pct, hon_base) = match hon_recl {
        Some(h) => {
            let b = match h.base.as_str() {
                "BRUTO_MENOS_CONTRIBUICAO_SOCIAL" => "bruto_menos_inss",
                "BRUTO_MENOS_CONTRIBUICAO_SOCIAL_MENOS_PREVIDENCIA_PRIVADA" => {
                    "bruto_menos_inss_e_previdencia"
                }
                _ => "bruto",
            };
            (h.aliquota.clone(), b.to_owned())
        }
        None => ("0".into(), "bruto".into()),
    };
    let custas_pagas_soma = st
        .custas_pagas_reclamado
        .iter()
        .filter_map(|s| s.parse::<BigDecimal>().ok())
        .fold(BigDecimal::from(0), |acc, x| acc + x);
    let fechamento = FechamentoImportado {
        aliquota_multa_fgts: aliq_multa.into(),
        multa_art_467_fgts: st.fgts_467.unwrap_or(false),
        fgts_compoe_principal: st.fgts_compor.unwrap_or(true),
        honorarios_percentual: hon_pct,
        honorarios_base: hon_base,
        calcular_custas: st.custas_tipo_reclamado != "NAO_SE_APLICA",
        aplicar_teto_custas: true,
        custas_pagas: custas_pagas_soma.with_scale(2).to_plain_string(),
        outras_parcelas: "0.00".into(),
        multas_indenizacoes: st.multas,
        ..FechamentoImportado::default()
    };

    if verbas_out.is_empty() && fgts_out.is_empty() {
        avisos.push("O arquivo .pjc não continha ocorrências ativas de verbas ou FGTS.".into());
    }

    Ok(CalculoImportado {
        formato_origem: "pjc".into(),
        versao_origem: st.versao,
        processo: ProcessoImportado {
            numero_cnj,
            reclamante: st.reclamante,
            reclamado: st.reclamado,
        },
        contrato,
        atualizacao,
        encargos,
        fechamento,
        historico_salarial: Vec::new(),
        verbas: verbas_out,
        fgts: fgts_out,
        avisos,
    })
}

// =============================================================================
// 2. IMPORTAÇÃO DE JSON (projeto v2, workspace legado, exportar_pjc ou calcular)
// =============================================================================
pub fn importar_json_valor(data: &Value) -> Resultado<CalculoImportado> {
    if !data.is_object() {
        return Err("O JSON deve conter um objeto na raiz.".into());
    }

    // Formato nativo completo v2 (sem perda de dados!)
    if data["formato"].as_str() == Some("calculo-rs-projeto-v2") && data["projeto"].is_object() {
        let mut proj: CalculoImportado = serde_json::from_value(data["projeto"].clone())
            .map_err(|e| format!("Projeto v2 inválido: {e}"))?;
        proj.formato_origem = "json_projeto_v2".into();
        return Ok(proj);
    }

    // Formato de entrada `exportar_pjc` (possui `admissao` + `ocorrencias`)
    if data["admissao"].is_string() && data["ocorrencias"].is_array() {
        let mut contrato = ContratoImportado {
            admissao: normalizar_data_br(data["admissao"].as_str().unwrap_or("")),
            demissao: normalizar_data_br(data["demissao"].as_str().unwrap_or("")),
            ajuizamento: normalizar_data_br(data["ajuizamento"].as_str().unwrap_or("")),
            data_liquidacao: normalizar_data_br(
                data["data_liquidacao"].as_str().unwrap_or("2026-12-11"),
            ),
            uf: data["uf"].as_str().unwrap_or("RS").to_ascii_uppercase(),
            carga_horaria: data["carga_horaria"].as_str().unwrap_or("220.0").into(),
            salario_mensal: data["ultima_remuneracao"]
                .as_str()
                .unwrap_or("3000.00")
                .into(),
            sabado_util: data["sabado_util"].as_bool().unwrap_or(true),
            projetar_aviso: data["projetar_aviso"].as_bool().unwrap_or(true),
            regime_parcial: data["regime_parcial"].as_bool().unwrap_or(false),
            zerar_negativo: data["zerar_negativo"].as_bool().unwrap_or(true),
            feriados_csv: String::new(),
            faltas_csv: String::new(),
            dia_fechamento_mes: data["dia_fechamento_mes"]
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|d| (1..=31).contains(d))
                .unwrap_or(31),
            limite_semanal_opcao: LimiteSemanalOpcao::Horas44Anterior,
            limite_semanal_personalizado: "44:00".into(),
            limite_semanal_confirmado: false,
            limite_diario: "08:00".into(),
            limites_semanais_por_periodo: Vec::new(),
            excecoes_carga_horaria: Vec::new(),
            excecoes_sabado: Vec::new(),
            ferias_periodos: Vec::new(),
        };
        let proc = &data["processo"];
        let processo = ProcessoImportado {
            numero_cnj: proc["numero_cnj"].as_str().unwrap_or("").into(),
            reclamante: proc["reclamante"].as_str().unwrap_or("").into(),
            reclamado: proc["reclamado"].as_str().unwrap_or("").into(),
        };
        let metas = data["metadados_verbas"].as_object();
        let (verbas, fgts) = extrair_ocorrencias_e_fgts(data, metas)?;
        if data["ultima_remuneracao"].is_null()
            && let Some(v) = verbas.iter().find(|v| v.tipo == "calculada")
        {
            contrato.salario_mensal = v.base.clone();
        }
        let at = &data["atualizacao"];
        let map_juros_json = |s: &str| -> TipoJuros {
            match s.trim() {
                "taxa_legal" => TipoJuros::TaxaLegal,
                "juros_padrao" | "juros_padrao_1am" => TipoJuros::JurosPadrao1Am,
                "trd_simples" => TipoJuros::TrdSimples,
                "fazenda_publica" => TipoJuros::FazendaPublica,
                "selic_fazenda" | "selic" => TipoJuros::SelicFazenda,
                _ => TipoJuros::SemJuros,
            }
        };
        let fases_indices: Vec<TransicaoIndiceImportada> = at["combinacoes_indices"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let ind = item["indice"].as_str()?.to_owned();
                        let dt = normalizar_data_br(item["a_partir_de"].as_str()?);
                        (!ind.is_empty() && !dt.is_empty()).then_some(TransicaoIndiceImportada {
                            indice: ind,
                            a_partir_de: dt,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut fases_juros: Vec<FaseJuros> = Vec::new();
        let combs_j_json: Vec<(TipoJuros, String)> = at["combinacoes_juros"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let j = map_juros_json(item["juros"].as_str()?);
                        let dt = normalizar_data_br(item["a_partir_de"].as_str()?);
                        (!dt.is_empty()).then_some((j, dt))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(j1_str) = at["juros"].as_str() {
            let j1 = map_juros_json(j1_str);
            if j1 != TipoJuros::SemJuros || !combs_j_json.is_empty() {
                fases_juros.push(FaseJuros {
                    juros: j1,
                    a_partir_de: contrato.admissao.clone(),
                    taxa_mensal: None,
                    aplicar_pre_judicial: at["juros_fase_pre_judicial"].as_bool().unwrap_or(false),
                });
            }
        }
        for (j, dt) in combs_j_json {
            fases_juros.push(FaseJuros {
                juros: j,
                a_partir_de: dt,
                taxa_mensal: None,
                aplicar_pre_judicial: false,
            });
        }
        let atualizacao = AtualizacaoImportada {
            indice_principal: at["indice_principal"].as_str().unwrap_or("ipcae").into(),
            combinar_com: at["combinar_com"].as_str().unwrap_or("").into(),
            marco: at["a_partir_de"]
                .as_str()
                .and_then(|s| s.get(..7))
                .or_else(|| contrato.ajuizamento.get(..7))
                .unwrap_or("2026-02")
                .into(),
            inicio: contrato.admissao.get(..7).unwrap_or("2025-01").into(),
            fim: contrato
                .data_liquidacao
                .get(..7)
                .unwrap_or("2026-12")
                .into(),
            regra: data["regra_indice"]
                .as_str()
                .unwrap_or("mes_subsequente")
                .into(),
            ignorar_negativos: at["ignorar_taxa_negativa"].as_bool().unwrap_or(false),
            sem_juros_selic: at["sem_juros_apos_marco"].as_bool().unwrap_or(true),
            fases_indices,
            fases_juros,
            excecoes_juros: Vec::new(),
        };
        let fp = &data["fgts_parametros"];
        let hon_pct = data["honorarios"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|h| h["percentual"].as_str())
            .unwrap_or("10")
            .to_owned();
        let hon_base = data["honorarios"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|h| h["base"].as_str())
            .unwrap_or("bruto")
            .to_owned();
        let fechamento = FechamentoImportado {
            aliquota_multa_fgts: fp["aliquota_multa"].as_str().unwrap_or("40").into(),
            multa_art_467_fgts: fp["multa_art_467"].as_bool().unwrap_or(false),
            fgts_compoe_principal: fp["compor_principal"].as_bool().unwrap_or(true),
            honorarios_percentual: hon_pct,
            honorarios_base: hon_base,
            calcular_custas: data["custas_parametros"]["calcular_reclamado"]
                .as_bool()
                .unwrap_or(true),
            aplicar_teto_custas: true,
            custas_pagas: "0.00".into(),
            outras_parcelas: "0.00".into(),
            ..FechamentoImportado::default()
        };
        return Ok(CalculoImportado {
            formato_origem: "json_exportar_pjc".into(),
            versao_origem: None,
            processo,
            contrato,
            atualizacao,
            encargos: EncargosImportados::default(),
            fechamento,
            historico_salarial: Vec::new(),
            verbas,
            fgts,
            avisos: Vec::new(),
        });
    }

    // Formato workspace legado ou entrada simples de `calcular`
    let src = if data["calculo_entrada"].is_object() {
        &data["calculo_entrada"]
    } else {
        data
    };
    let (verbas, fgts) = extrair_ocorrencias_e_fgts(src, None)?;
    if verbas.is_empty() && fgts.is_empty() {
        return Err("O arquivo JSON não contém verbas ('ocorrencias') nem FGTS.".into());
    }
    let mut contrato = ContratoImportado::default();
    if let Some(v) = verbas.iter().find(|v| v.tipo == "calculada") {
        contrato.salario_mensal = v.base.clone();
    }
    Ok(CalculoImportado {
        formato_origem: "json_calcular".into(),
        versao_origem: data["versao"].as_str().map(ToOwned::to_owned),
        processo: ProcessoImportado::default(),
        contrato,
        atualizacao: AtualizacaoImportada::default(),
        encargos: EncargosImportados::default(),
        fechamento: FechamentoImportado::default(),
        historico_salarial: Vec::new(),
        verbas,
        fgts,
        avisos: Vec::new(),
    })
}

fn extrair_ocorrencias_e_fgts(
    src: &Value,
    metas: Option<&serde_json::Map<String, Value>>,
) -> Resultado<(Vec<VerbaImportada>, Vec<FgtsImportado>)> {
    let verbas = src["ocorrencias"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|o| {
                    let tipo = o["formula"]["tipo"].as_str().unwrap_or("calculada");
                    let base = match tipo {
                        "informada" => o["formula"]["devido"].as_str().unwrap_or("0").to_owned(),
                        "reflexo" => o["formula"]["bases"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .unwrap_or_default(),
                        _ => o["formula"]["base"].as_str().unwrap_or("0").to_owned(),
                    };
                    let verba = o["verba"].as_str().unwrap_or("verba").to_owned();
                    let meta = metas.and_then(|m| m.get(&verba));
                    let titulo = meta
                        .and_then(|m| m["titulo"].as_str())
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| verba.replace('_', " "));
                    VerbaImportada {
                        competencia: o["competencia"].as_str().unwrap_or("2026-01").into(),
                        verba,
                        titulo,
                        tipo: tipo.into(),
                        base,
                        divisor: o["formula"]["divisor"].as_str().unwrap_or("1").into(),
                        multiplicador: o["formula"]["multiplicador"].as_str().unwrap_or("1").into(),
                        quantidade: o["formula"]["quantidade"].as_str().unwrap_or("1").into(),
                        pago: o["pago"].as_str().unwrap_or("0").into(),
                        indice: o["indice"].as_str().unwrap_or("1").into(),
                        juros_percentual: o["juros_percentual"].as_str().unwrap_or("0").into(),
                        zerar_negativo: o["zerar_negativo"].as_bool().unwrap_or(true),
                        inc_inss: meta
                            .and_then(|m| m["incidencia_inss"].as_bool())
                            .unwrap_or(tipo != "informada"),
                        inc_irpf: meta
                            .and_then(|m| m["incidencia_irpf"].as_bool())
                            .unwrap_or(tipo != "informada"),
                        inc_fgts: meta
                            .and_then(|m| m["incidencia_fgts"].as_bool())
                            .unwrap_or(tipo != "informada"),
                        caracteristica: meta
                            .and_then(|m| m["caracteristica"].as_str())
                            .unwrap_or("COMUM")
                            .into(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let fgts = src["fgts"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|g| FgtsImportado {
                    competencia: g["competencia"].as_str().unwrap_or("2026-01").into(),
                    aliquota: g["aliquota"].as_str().unwrap_or("8").into(),
                    bases: g["bases"]
                        .as_array()
                        .map(|b| {
                            b.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default(),
                    base_historico: g["base_historico"].as_str().unwrap_or("0").into(),
                    depositado: g["depositado"].as_str().unwrap_or("0").into(),
                    indice: g["indice"].as_str().unwrap_or("1").into(),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok((verbas, fgts))
}

// =============================================================================
// 3. IMPORTAÇÃO DE CSV / TSV (Excel / planilhas trabalhistas)
// =============================================================================
pub fn importar_csv_texto(texto: &str) -> Resultado<CalculoImportado> {
    let mut verbas = Vec::new();
    let mut vistos: BTreeMap<(String, String), usize> = BTreeMap::new();

    for linha in texto.lines() {
        let l = linha.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let delim = if l.contains(';') {
            ';'
        } else if l.contains('\t') {
            '\t'
        } else {
            ','
        };
        let cols: Vec<&str> = l.split(delim).map(|c| c.trim().trim_matches('"')).collect();
        if cols.len() < 3 {
            continue;
        }
        let Some(comp) = normalizar_competencia_br(cols[0]) else {
            // Ignora linha de cabeçalho ("Competência;Verba;Base;...")
            continue;
        };
        let titulo = if cols[1].is_empty() {
            "Verba importada".to_owned()
        } else {
            cols[1].to_owned()
        };
        let base = normalizar_decimal_br(cols[2]);
        if base.parse::<BigDecimal>().is_err() {
            continue;
        }
        let dec_or = |i: usize, def: &str| {
            cols.get(i)
                .map(|s| normalizar_decimal_br(s))
                .filter(|s| !s.is_empty() && s.parse::<BigDecimal>().is_ok())
                .unwrap_or_else(|| def.to_owned())
        };
        let flag_or = |i: usize, def: bool| {
            cols.get(i)
                .map(|s| match s.trim().to_ascii_lowercase().as_str() {
                    "s" | "sim" | "1" | "true" | "x" => true,
                    "n" | "nao" | "não" | "0" | "false" => false,
                    _ => def,
                })
                .unwrap_or(def)
        };

        let base_slug = slugify(&titulo);
        let n = vistos.entry((comp.clone(), base_slug.clone())).or_insert(0);
        *n += 1;
        let verba = if *n == 1 {
            base_slug
        } else {
            format!("{base_slug}_{}", *n)
        };

        verbas.push(VerbaImportada {
            competencia: comp,
            verba,
            titulo,
            tipo: "calculada".into(),
            base,
            divisor: dec_or(3, "1"),
            multiplicador: dec_or(4, "1"),
            quantidade: dec_or(5, "1"),
            pago: dec_or(6, "0"),
            indice: dec_or(7, "1"),
            juros_percentual: dec_or(8, "0"),
            zerar_negativo: true,
            inc_inss: flag_or(9, true),
            inc_irpf: flag_or(10, true),
            inc_fgts: flag_or(11, true),
            caracteristica: "COMUM".into(),
        });
    }

    if verbas.is_empty() {
        return Err(
            "Nenhuma linha válida encontrada no CSV. Use colunas: Competência;Verba;Base;Divisor;Multiplicador;Quantidade;Pago;Índice;Juros"
                .into(),
        );
    }

    let mut contrato = ContratoImportado::default();
    if let Some(first) = verbas.first() {
        contrato.salario_mensal = first.base.clone();
    }
    Ok(CalculoImportado {
        formato_origem: "csv".into(),
        versao_origem: None,
        processo: ProcessoImportado::default(),
        contrato,
        atualizacao: AtualizacaoImportada::default(),
        encargos: EncargosImportados::default(),
        fechamento: FechamentoImportado::default(),
        historico_salarial: Vec::new(),
        verbas,
        fgts: Vec::new(),
        avisos: Vec::new(),
    })
}

/// Resumo JSON retornado pela operação CLI/MCP `importar_calculo`.
pub fn para_json_resposta(c: &CalculoImportado) -> Value {
    json!({
        "formato_origem": c.formato_origem,
        "versao_origem": c.versao_origem,
        "quantidade_verbas": c.verbas.len(),
        "quantidade_fgts": c.fgts.len(),
        "projeto": c,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn importa_pjc_amostra_e_json_exportar_e_csv_brasileiro() {
        // 1. PJC oficial de amostra
        let amostra = include_bytes!("../exemplos/amostra.pjc");
        let c = importar_bytes(amostra, "amostra.pjc", false).unwrap();
        assert_eq!(c.formato_origem, "pjc");
        assert_eq!(c.versao_origem.as_deref(), Some("2.16.0"));
        assert_eq!(c.contrato.admissao, "2024-01-01");
        assert_eq!(c.verbas.len(), 1);
        assert_eq!(c.verbas[0].titulo, "HORAS EXTRAS 50%");
        assert_eq!(c.verbas[0].base, "2200.00");
        assert_eq!(c.verbas[0].indice, "1.020");

        // 2. JSON exportar_pjc + projeto v2 roundtrip
        let exp_json = include_bytes!("../exemplos/exportar_pjc.json");
        let j = importar_bytes(exp_json, "exportar_pjc.json", false).unwrap();
        assert_eq!(j.formato_origem, "json_exportar_pjc");
        assert!(!j.verbas.is_empty());
        let v2_bytes = serde_json::to_vec(&json!({
            "formato": "calculo-rs-projeto-v2",
            "versao": "0.1.0",
            "projeto": j,
        }))
        .unwrap();
        let j2 = importar_bytes(&v2_bytes, "meu_calculo.json", false).unwrap();
        assert_eq!(j2.formato_origem, "json_projeto_v2");
        assert_eq!(j2.contrato.admissao, j.contrato.admissao);
        assert_eq!(j2.verbas.len(), j.verbas.len());

        // 3. CSV brasileiro com cabeçalho, R$ e datas MM/AAAA
        let csv = "Competência;Verba;Base;Divisor;Multiplicador;Quantidade;Pago;Índice;Juros;INSS;IRPF;FGTS\n\
                   01/2026;Saldo de salário;R$ 3.000,00;30;1;24;0;1,05;0;S;S;S\n\
                   01/2026;Férias proporcionais;3.000,00;12;1;8;0;1,05;0;N;N;N\n";
        let cc = importar_bytes(csv.as_bytes(), "planilha.csv", false).unwrap();
        assert_eq!(cc.formato_origem, "csv");
        assert_eq!(cc.verbas.len(), 2);
        assert_eq!(cc.verbas[0].competencia, "2026-01");
        assert_eq!(cc.verbas[0].base, "3000.00");
        assert_eq!(cc.verbas[0].indice, "1.05");
        assert!(cc.verbas[0].inc_inss);
        assert!(!cc.verbas[1].inc_inss);

        // 4. Anonimização remove CNJ e partes
        let anon = importar_bytes(exp_json, "exportar_pjc.json", true).unwrap();
        assert!(anon.processo.numero_cnj.is_empty());
        assert!(anon.processo.reclamante.is_empty());
        assert!(anon.processo.reclamado.is_empty());
    }

    #[test]
    fn normaliza_datas_e_decimais_brasileiros() {
        assert_eq!(normalizar_data_br("10/01/2025"), "2025-01-10");
        assert_eq!(normalizar_data_br("2025-01-10"), "2025-01-10");
        assert_eq!(normalizar_decimal_br("R$ 3.450,75"), "3450.75");
        assert_eq!(normalizar_decimal_br("3000.00"), "3000.00");
        assert_eq!(
            normalizar_competencia_br("02/2026").as_deref(),
            Some("2026-02")
        );
        assert_eq!(
            normalizar_competencia_br("15/02/2026").as_deref(),
            Some("2026-02")
        );
    }

    #[test]
    fn retrocompatibilidade_json_v2_antigo_e_pjc_multifase_fazenda() {
        // 1. JSON projeto v2 legado (sem fases_indices, fases_juros, historico_salarial, multas_indenizacoes, previdencia_privada)
        let legado = json!({
            "formato": "calculo-rs-projeto-v2",
            "versao": "0.1.0",
            "projeto": {
                "formato_origem": "gui",
                "versao_origem": "0.1.0",
                "processo": {"numero_cnj": "", "reclamante": "TESTE", "reclamado": "EMPRESA"},
                "contrato": {
                    "admissao": "2024-01-10", "demissao": "2025-01-10", "ajuizamento": "2025-02-01",
                    "data_liquidacao": "2026-06-30", "uf": "RS", "carga_horaria": "220.0",
                    "salario_mensal": "3000.00", "sabado_util": true, "projetar_aviso": true,
                    "regime_parcial": false, "zerar_negativo": true, "feriados_csv": "", "faltas_csv": ""
                },
                "atualizacao": {
                    "indice_principal": "ipcae", "combinar_com": "selic_fazenda", "marco": "2025-02",
                    "inicio": "2024-01", "fim": "2026-06", "regra": "mes_subsequente",
                    "ignorar_negativos": false, "sem_juros_selic": true
                },
                "encargos": {
                    "automatico": true, "inss_patronal_pct": "23", "dependentes_irpf": "0",
                    "deduzir_inss_irpf": true, "incluir_juros_irpf": false, "meses_rra": "1"
                },
                "fechamento": {
                    "aliquota_multa_fgts": "40", "multa_art_467_fgts": false, "fgts_compoe_principal": true,
                    "honorarios_percentual": "10", "honorarios_base": "bruto", "calcular_custas": true,
                    "aplicar_teto_custas": true, "custas_pagas": "0.00", "outras_parcelas": "0.00"
                },
                "verbas": [],
                "fgts": [],
                "avisos": []
            }
        });
        let imp = importar_json_valor(&legado).unwrap();
        assert_eq!(imp.formato_origem, "json_projeto_v2");
        assert!(imp.atualizacao.fases_indices.is_empty());
        assert!(imp.atualizacao.fases_juros.is_empty());
        assert_eq!(imp.fechamento.previdencia_privada, "0.00");
        assert_eq!(imp.fechamento.pensao_alimenticia, "0.00");

        // 2. Round-trip .pjc multi-fase (Fazenda Pública com transição anterior à admissão)
        let mut req: crate::pjc_export::ExportarPjc =
            serde_json::from_str(include_str!("../exemplos/exportar_pjc.json")).unwrap();
        req.atualizacao = serde_json::from_value(json!({
            "indice_principal": "ipcae",
            "juros": "fazenda_publica",
            "juros_fase_pre_judicial": false,
            "combinacoes_indices": [
                {"indice": "selic_fazenda", "a_partir_de": "2021-12-09"},
                {"indice": "ipca", "a_partir_de": "2024-08-30"}
            ],
            "combinacoes_juros": [
                {"juros": "sem_juros", "a_partir_de": "2021-12-09"},
                {"juros": "taxa_legal", "a_partir_de": "2024-08-30"}
            ]
        }))
        .unwrap();
        let gerado = crate::pjc_export::gerar(&req).unwrap();
        let reimp = importar_bytes(&gerado.bytes, "fazenda.pjc", false).unwrap();
        // Base <juros> (fazenda_publica) continua obrigatoriamente como 1ª fase!
        assert_eq!(reimp.atualizacao.fases_juros.len(), 3);
        assert_eq!(
            reimp.atualizacao.fases_juros[0].juros,
            TipoJuros::FazendaPublica
        );
        assert_eq!(reimp.atualizacao.fases_juros[1].juros, TipoJuros::SemJuros);
        assert_eq!(reimp.atualizacao.fases_juros[1].a_partir_de, "2021-12-09");
        assert_eq!(reimp.atualizacao.fases_juros[2].juros, TipoJuros::TaxaLegal);
        assert_eq!(reimp.atualizacao.fases_juros[2].a_partir_de, "2024-08-30");
        // Datas exatas das transições de índice preservadas!
        assert_eq!(reimp.atualizacao.fases_indices.len(), 2);
        assert_eq!(reimp.atualizacao.fases_indices[0].a_partir_de, "2021-12-09");
        assert_eq!(reimp.atualizacao.fases_indices[1].a_partir_de, "2024-08-30");
    }
}
