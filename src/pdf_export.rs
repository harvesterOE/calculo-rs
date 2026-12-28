//! Gerador nativo de relatórios PDF (PDF 1.4, A4 Retrato) 100% em Rust puro.
//!
//! Zero dependências externas, zero navegador/Edge/Chrome, fontes padrão Type 1
//! com codificação `WinAnsiEncoding` (suporte integral a acentuação em português),
//! tabelas no modelo do **Resumo do Cálculo do PJe-Calc Cidadão** e paginação
//! automática para a memória de cálculo detalhada e depósitos de FGTS.
use crate::{
    api::VERSAO,
    fechamento::{self, BaseHonorarios, Fechamento},
    motor::{self, Calculo, Deposito, Ocorrencia, Resultado, centavos, reais},
    tabelas::Pacote,
};
use bigdecimal::{BigDecimal as D, Zero};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const PAGE_W: f32 = 595.28; // A4 portrait width (pt)
const PAGE_H: f32 = 841.89; // A4 portrait height (pt)
const MARGIN_X: f32 = 36.0;
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN_X; // 523.28 pt
const MARGIN_TOP: f32 = 38.0;
const FOOTER_LIMIT_Y: f32 = 56.0;

/// Modelo estruturado de dados para emissão do demonstrativo em PDF (usado por GUI, CLI e MCP).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelatorioPdf {
    pub numero_cnj: String,
    pub reclamante: String,
    pub reclamado: String,
    pub uf: String,
    pub admissao_br: String,
    pub demissao_br: String,
    pub ajuizamento_br: String,
    pub data_liquidacao_br: String,
    pub regime_atualizacao: String,
    pub fonte_tabelas: String,
    pub verbas_resumo: Vec<LinhaVerbaResumoPdf>,
    pub fgts_depositos: String,
    pub fgts_multa: String,
    pub fgts_multa_pct: String,
    pub fgts_multa_467: String,
    pub fgts_total: String,
    pub fgts_compoe_principal: bool,
    pub outras_parcelas: String,
    #[serde(default)]
    pub multas_reclamante_bruto: String,
    #[serde(default)]
    pub multas_reclamante_bruto_corrigido: String,
    #[serde(default)]
    pub multas_reclamante_bruto_juros: String,
    #[serde(default)]
    pub multas_reclamado_fora_bruto: String,
    #[serde(default)]
    pub multas_reclamante_desconto: String,
    #[serde(default)]
    pub previdencia_privada: String,
    #[serde(default)]
    pub pensao_alimenticia: String,
    #[serde(default)]
    pub honorarios_reclamante: String,
    #[serde(default)]
    pub honorarios_sucumbenciais_reclamado: String,
    #[serde(default)]
    pub honorarios_periciais_reclamado: String,
    pub principal_total: String,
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
    pub criterios: Vec<String>,
    pub ocorrencias: Vec<LinhaOcorrenciaPdf>,
    pub depositos_fgts: Vec<LinhaFgtsPdf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinhaVerbaResumoPdf {
    pub descricao: String,
    pub corrigido: String,
    pub juros: String,
    pub total: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinhaOcorrenciaPdf {
    pub competencia: String,
    pub verba: String,
    pub formula: String,
    pub devido: String,
    pub pago: String,
    pub indice: String,
    pub corrigido: String,
    pub total: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinhaFgtsPdf {
    pub competencia: String,
    pub aliquota: String,
    pub base: String,
    pub devido: String,
    pub depositado: String,
    pub indice: String,
    pub corrigido: String,
}

/// Resultado binário do gerador PDF.
pub struct PdfGerado {
    pub bytes: Vec<u8>,
    pub paginas: usize,
    pub sha256: String,
    pub nome_sugerido: String,
}

// =============================================================================
// CONTRATO CLI / MCP (`exportar_pdf`)
// =============================================================================
fn sim() -> bool {
    true
}
fn zero() -> String {
    "0".into()
}
fn uf_padrao() -> String {
    "RS".into()
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportarPdf {
    /// Número CNJ do processo (opcional).
    pub numero_cnj: Option<String>,
    /// Nome do reclamante (opcional).
    pub reclamante: Option<String>,
    /// Nome do reclamado (opcional).
    pub reclamado: Option<String>,
    /// UF do cálculo (padrão RS).
    #[serde(default = "uf_padrao")]
    pub uf: String,
    /// Data de admissão AAAA-MM-DD (opcional).
    pub admissao: Option<String>,
    /// Data de demissão AAAA-MM-DD (opcional).
    pub demissao: Option<String>,
    /// Data de ajuizamento AAAA-MM-DD (opcional).
    pub ajuizamento: Option<String>,
    /// Data de liquidação AAAA-MM-DD (padrão 2026-12-11).
    pub data_liquidacao: Option<String>,
    /// Descrição curta do critério de correção monetária (ex.: "IPCA-E + SELIC (ADC 58)").
    pub regime_atualizacao: Option<String>,
    /// Ocorrências das verbas no formato padrão de `calcular`.
    pub ocorrencias: Vec<Ocorrencia>,
    /// Depósitos de FGTS (opcional).
    #[serde(default)]
    pub fgts: Vec<Deposito>,
    /// Títulos legíveis opcionais por chave de verba (ex.: {"saldo_salario": "Saldo de salário"}).
    #[serde(default)]
    pub titulos_verbas: BTreeMap<String, String>,
    /// Alíquota de multa do FGTS ("0", "20" ou "40"). Padrão "40".
    #[serde(default = "zero")]
    pub aliquota_multa_fgts: String,
    /// Multa art. 467 sobre a multa do FGTS.
    #[serde(default)]
    pub multa_art_467_fgts: bool,
    /// Se o FGTS compõe o bruto do reclamante. Padrão true.
    #[serde(default = "sim")]
    pub fgts_compoe_principal: bool,
    /// Contribuição previdenciária descontada do reclamante.
    #[serde(default = "zero")]
    pub inss_reclamante: String,
    /// Contribuição previdenciária patronal.
    #[serde(default = "zero")]
    pub inss_reclamado: String,
    /// IRPF retido do reclamante.
    #[serde(default = "zero")]
    pub irpf_reclamante: String,
    /// Percentual de honorários sucumbenciais a cargo do reclamado.
    #[serde(default = "zero")]
    pub honorarios_percentual: String,
    /// Calcular custas judiciais (2% com piso e teto). Padrão true.
    #[serde(default = "sim")]
    pub calcular_custas: bool,
    /// Notas adicionais de critérios de cálculo.
    #[serde(default)]
    pub criterios: Vec<String>,
}

/// Constrói e gera um PDF a partir do contrato JSON de CLI/MCP (`exportar_pdf`).
pub fn gerar_de_requisicao(
    req: &ExportarPdf,
    pacote: &Pacote,
    fonte_tabelas: &str,
) -> Resultado<PdfGerado> {
    let calc = motor::calcular(&Calculo {
        ocorrencias: req.ocorrencias.clone(),
        fgts: req.fgts.clone(),
        resumo: false,
    })?;
    let data_liq = req.data_liquidacao.as_deref().unwrap_or("2026-12-11");
    let comp_liq = data_liq.get(..7).unwrap_or("2026-12").to_owned();
    let principal_com_juros = calc["principal"]["com_juros"]
        .as_str()
        .unwrap_or("0.00")
        .to_owned();
    let fgts_corrigido = calc["fgts"]["corrigido"]
        .as_str()
        .unwrap_or("0.00")
        .to_owned();

    let fech = fechamento::calcular_com_pacote(
        &Fechamento {
            competencia_liquidacao: comp_liq,
            principal_com_juros: principal_com_juros.clone(),
            fgts_corrigido,
            base_multa_fgts: None,
            aliquota_multa_fgts: req.aliquota_multa_fgts.clone(),
            multa_art_467_fgts: req.multa_art_467_fgts,
            fgts_compoe_principal: req.fgts_compoe_principal,
            outras_parcelas_reclamante: "0".into(),
            inss_reclamante: req.inss_reclamante.clone(),
            inss_reclamado: req.inss_reclamado.clone(),
            irpf_reclamante: req.irpf_reclamante.clone(),
            previdencia_privada: "0".into(),
            pensao_alimenticia: "0".into(),
            honorarios_percentual: req.honorarios_percentual.clone(),
            base_honorarios: BaseHonorarios::Bruto,
            honorarios_fixos: None,
            honorarios_reclamante: "0".into(),
            calcular_custas: req.calcular_custas,
            aplicar_teto_custas_reforma: true,
            custas_pagas_anteriormente: "0".into(),
            multas_indenizacoes: Vec::new(),
            honorarios_extras: Vec::new(),
        },
        pacote,
    )?;

    let mut ordem = Vec::new();
    let mut contagem: BTreeMap<String, usize> = BTreeMap::new();
    for o in &req.ocorrencias {
        if !contagem.contains_key(&o.verba) {
            ordem.push(o.verba.clone());
        }
        *contagem.entry(o.verba.clone()).or_insert(0) += 1;
    }

    let por_verba = calc["por_verba"].as_object();
    let mut verbas_resumo = Vec::new();
    for id in ordem {
        let g = por_verba.and_then(|m| m.get(&id));
        let base_titulo = req
            .titulos_verbas
            .get(&id)
            .cloned()
            .unwrap_or_else(|| id.replace('_', " "));
        let n = contagem.get(&id).copied().unwrap_or(1);
        let desc = if n > 1 {
            format!("{base_titulo} ({n} meses)")
        } else {
            base_titulo
        };
        verbas_resumo.push(LinhaVerbaResumoPdf {
            descricao: desc,
            corrigido: g
                .and_then(|v| v["corrigido"].as_str())
                .unwrap_or("0.00")
                .to_owned(),
            juros: g
                .and_then(|v| v["juros"].as_str())
                .unwrap_or("0.00")
                .to_owned(),
            total: g
                .and_then(|v| v["com_juros"].as_str())
                .unwrap_or("0.00")
                .to_owned(),
        });
    }

    let parse_d = |s: &str| s.trim().parse::<D>().unwrap_or_else(|_| D::zero());
    let fgts_total = fech["fgts"]["total_fgts"]
        .as_str()
        .unwrap_or("0.00")
        .to_owned();
    let princ_corr = calc["principal"]["corrigido"]
        .as_str()
        .unwrap_or("0.00")
        .to_owned();
    let princ_jur = calc["principal"]["juros"]
        .as_str()
        .unwrap_or("0.00")
        .to_owned();
    let bruto_corrigido_d = parse_d(&princ_corr)
        + if req.fgts_compoe_principal {
            parse_d(&fgts_total)
        } else {
            D::zero()
        };
    let bruto_total = fech["resumo"]["bruto_reclamante"]
        .as_str()
        .unwrap_or("0.00")
        .to_owned();
    let total_reclamado = fech["resumo"]["total_reclamado"]
        .as_str()
        .unwrap_or("0.00")
        .to_owned();
    let custas_reclamado = fech["resumo"]["custas_reclamado"]
        .as_str()
        .unwrap_or("0.00")
        .to_owned();
    let subtotal_sem_custas = reais(&(parse_d(&total_reclamado) - parse_d(&custas_reclamado)));

    let mut ocorrencias = Vec::new();
    if let Some(arr) = calc["ocorrencias"].as_array() {
        for o in arr {
            let vid = o["verba"].as_str().unwrap_or("");
            let titulo = req
                .titulos_verbas
                .get(vid)
                .cloned()
                .unwrap_or_else(|| vid.replace('_', " "));
            ocorrencias.push(LinhaOcorrenciaPdf {
                competencia: o["competencia"].as_str().unwrap_or("").to_owned(),
                verba: titulo,
                formula: o["formula"]["expressao"]
                    .as_str()
                    .unwrap_or("Valor informado")
                    .to_owned(),
                devido: o["devido"].as_str().unwrap_or("0.00").to_owned(),
                pago: o["pago"].as_str().unwrap_or("0.00").to_owned(),
                indice: o["indice"].as_str().unwrap_or("1").to_owned(),
                corrigido: arredondar_str(o["corrigido"].as_str().unwrap_or("0.00")),
                total: o["com_juros"].as_str().unwrap_or("0.00").to_owned(),
            });
        }
    }

    let mut depositos_fgts = Vec::new();
    if let Some(arr) = calc["depositos"].as_array() {
        for d in arr {
            depositos_fgts.push(LinhaFgtsPdf {
                competencia: d["competencia"].as_str().unwrap_or("").to_owned(),
                aliquota: format!("{}%", d["aliquota"].as_str().unwrap_or("8")),
                base: arredondar_str(d["base"].as_str().unwrap_or("0.00")),
                devido: arredondar_str(d["devido"].as_str().unwrap_or("0.00")),
                depositado: arredondar_str(d["depositado"].as_str().unwrap_or("0.00")),
                indice: d["indice"].as_str().unwrap_or("1").to_owned(),
                corrigido: arredondar_str(d["corrigido"].as_str().unwrap_or("0.00")),
            });
        }
    }

    let rel = RelatorioPdf {
        numero_cnj: req.numero_cnj.clone().unwrap_or_default(),
        reclamante: req.reclamante.clone().unwrap_or_default(),
        reclamado: req.reclamado.clone().unwrap_or_default(),
        uf: req.uf.clone(),
        admissao_br: fmt_data_opt(req.admissao.as_deref()),
        demissao_br: fmt_data_opt(req.demissao.as_deref()),
        ajuizamento_br: fmt_data_opt(req.ajuizamento.as_deref()),
        data_liquidacao_br: fmt_data_opt(Some(data_liq)),
        regime_atualizacao: req
            .regime_atualizacao
            .clone()
            .unwrap_or_else(|| "IPCA-E + SELIC (ADC 58)".into()),
        fonte_tabelas: fonte_tabelas.to_owned(),
        verbas_resumo,
        fgts_depositos: fech["fgts"]["depositos_corrigidos"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        fgts_multa: fech["fgts"]["multa_fgts"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        fgts_multa_pct: req.aliquota_multa_fgts.clone(),
        fgts_multa_467: fech["fgts"]["multa_art_467_fgts"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        fgts_total,
        fgts_compoe_principal: req.fgts_compoe_principal,
        outras_parcelas: "0.00".into(),
        multas_reclamante_bruto: "0.00".into(),
        multas_reclamante_bruto_corrigido: "0.00".into(),
        multas_reclamante_bruto_juros: "0.00".into(),
        multas_reclamado_fora_bruto: "0.00".into(),
        multas_reclamante_desconto: "0.00".into(),
        previdencia_privada: "0.00".into(),
        pensao_alimenticia: "0.00".into(),
        honorarios_reclamante: "0.00".into(),
        honorarios_sucumbenciais_reclamado: fech["resumo"]["honorarios_reclamado"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        honorarios_periciais_reclamado: "0.00".into(),
        principal_total: principal_com_juros,
        bruto_corrigido: reais(&bruto_corrigido_d),
        bruto_juros: princ_jur,
        bruto_total,
        pct_remuneratorio: "—".into(),
        pct_tributavel: "—".into(),
        inss_reclamante: reais(&centavos(&parse_d(&req.inss_reclamante))),
        inss_patronal: reais(&centavos(&parse_d(&req.inss_reclamado))),
        inss_total: fech["resumo"]["inss_total"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        irpf_reclamante: fech["resumo"]["irpf_reclamante"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        descontos_reclamante: fech["resumo"]["descontos_reclamante"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        liquido_reclamante: fech["resumo"]["liquido_reclamante"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        honorarios_pct: req.honorarios_percentual.clone(),
        honorarios_reclamado: fech["resumo"]["honorarios_reclamado"]
            .as_str()
            .unwrap_or("0.00")
            .to_owned(),
        custas_reclamado,
        subtotal_sem_custas,
        total_reclamado,
        criterios: if req.criterios.is_empty() {
            vec![
                format!(
                    "Atualização monetária: {}.",
                    req.regime_atualizacao
                        .as_deref()
                        .unwrap_or("conforme índices informados nas ocorrências")
                ),
                "Arredondamento monetário HALF_EVEN (meio-par), compatível com o PJe-Calc Cidadão 2.16.0."
                    .into(),
                "Custas judiciais de 2% sujeitas ao piso oficial e ao teto de 4x o teto do RGPS (Lei 13.467/2017)."
                    .into(),
            ]
        } else {
            req.criterios.clone()
        },
        ocorrencias,
        depositos_fgts,
    };

    gerar_pdf_documento(&rel)
}

/// Execução JSON para a API CLI/MCP (`exportar_pdf` sem `--saida`).
pub fn executar_api(req: &ExportarPdf, pacote: &Pacote, fonte_tabelas: &str) -> Resultado<Value> {
    let g = gerar_de_requisicao(req, pacote, fonte_tabelas)?;
    Ok(json!({
        "formato": "PDF",
        "paginas": g.paginas,
        "bytes": g.bytes.len(),
        "sha256": g.sha256,
        "nome_sugerido": g.nome_sugerido,
        "pdf_base64": base64_encode(&g.bytes),
        "orientacao": "Na CLI use 'calculo-rs exportar_pdf entrada.json --saida demonstrativo.pdf' para gravar o arquivo diretamente em disco.",
    }))
}

fn arredondar_str(s: &str) -> String {
    s.trim()
        .parse::<D>()
        .map(|d| reais(&centavos(&d)))
        .unwrap_or_else(|_| "0.00".into())
}

fn fmt_data_opt(iso: Option<&str>) -> String {
    let Some(s) = iso.map(str::trim).filter(|s| !s.is_empty()) else {
        return "—".into();
    };
    if s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' {
        format!("{}/{}/{}", &s[8..10], &s[5..7], &s[0..4])
    } else {
        s.to_owned()
    }
}

fn is_pos(s: &str) -> bool {
    s.trim()
        .parse::<D>()
        .map(|d| d > D::zero())
        .unwrap_or(false)
}

fn fmt_brl(raw: &str) -> String {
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
        _ => {
            if let Ok(d) = body.parse::<D>() {
                let r = reais(&centavos(&d));
                return if neg {
                    fmt_brl(&format!("-{r}"))
                } else {
                    fmt_brl(&r)
                };
            }
            dec_part[..2].to_owned()
        }
    };
    let mut rev = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (idx, ch) in int_part.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            rev.push('.');
        }
        rev.push(ch);
    }
    let grouped: String = rev.chars().rev().collect();
    if neg {
        format!("-R$ {grouped},{dec}")
    } else {
        format!("R$ {grouped},{dec}")
    }
}

/// Formata índices de correção no PDF sem estourar largura de coluna (máx. 6 casas decimais).
fn fmt_indice_pdf(s: &str) -> String {
    let t = s.trim();
    let Some((_, frac)) = t.split_once('.') else {
        return t.to_owned();
    };
    if frac.len() <= 6 {
        return t.to_owned();
    }
    match t.parse::<D>() {
        Ok(v) => {
            let rounded = v.with_scale_round(6, bigdecimal::RoundingMode::HalfEven);
            let st = rounded.to_plain_string();
            if let Some((i, f)) = st.split_once('.') {
                let trimmed = f.trim_end_matches('0');
                if trimmed.is_empty() {
                    i.to_owned()
                } else {
                    format!("{i}.{trimmed}")
                }
            } else {
                st
            }
        }
        Err(_) => t.chars().take(10).collect(),
    }
}

// =============================================================================
// MOTOR DE RENDERIZAÇÃO PDF 1.4 NATIVO (A4 RETRATO + WINANSI + QUEBRA AUTOMÁTICA)
// =============================================================================
#[derive(Clone, Copy)]
enum Font {
    Sans,
    SansBold,
    Mono,
    MonoBold,
}

impl Font {
    fn tag(self) -> &'static str {
        match self {
            Self::Sans => "F1",
            Self::SansBold => "F2",
            Self::Mono => "F3",
            Self::MonoBold => "F4",
        }
    }
}

#[derive(Clone, Copy)]
struct Rgb(f32, f32, f32);

impl Rgb {
    const fn from_u8(r: u8, g: u8, b: u8) -> Self {
        Self(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
    }
}

const COL_INK: Rgb = Rgb::from_u8(15, 23, 42);
const COL_SEC: Rgb = Rgb::from_u8(45, 62, 85);
const COL_MUTED: Rgb = Rgb::from_u8(88, 104, 125);
const COL_ACCENT: Rgb = Rgb::from_u8(5, 130, 95);
const COL_OK: Rgb = Rgb::from_u8(4, 120, 87);
const COL_OK_BG: Rgb = Rgb::from_u8(226, 247, 238);
const COL_INFO: Rgb = Rgb::from_u8(26, 86, 150);
const COL_INFO_BG: Rgb = Rgb::from_u8(227, 239, 252);
const COL_DANGER: Rgb = Rgb::from_u8(185, 28, 28);
const COL_HDR_BG: Rgb = Rgb::from_u8(228, 235, 244);
const COL_SUB_BG: Rgb = Rgb::from_u8(236, 242, 249);
const COL_STRIPE: Rgb = Rgb::from_u8(249, 251, 253);
const COL_META_BG: Rgb = Rgb::from_u8(244, 247, 251);
const COL_WHITE: Rgb = Rgb::from_u8(255, 255, 255);
const COL_BORDER: Rgb = Rgb::from_u8(182, 196, 214);
const COL_BORDER_DARK: Rgb = Rgb::from_u8(140, 158, 180);

/// Converte texto UTF-8 para bytes `WinAnsiEncoding` (Windows-1252) preservando acentos PT-BR.
fn to_winansi_bytes(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\u{0020}'..='\u{007E}' => out.push(ch as u8),
            '\u{00A0}'..='\u{00FF}' => out.push(ch as u8),
            '–' => out.push(0x96),
            '—' => out.push(0x97),
            '•' => out.push(0x95),
            '€' => out.push(0x80),
            '“' => out.push(0x93),
            '”' => out.push(0x94),
            '‘' => out.push(0x91),
            '’' => out.push(0x92),
            '…' => out.push(0x85),
            '→' => out.extend_from_slice(b"->"),
            '≤' => out.extend_from_slice(b"<="),
            '≥' => out.extend_from_slice(b">="),
            '\n' | '\r' | '\t' => out.push(b' '),
            _ => out.push(b'?'),
        }
    }
    out
}

/// Escapa uma string `WinAnsiEncoding` como literal PDF `(...)`.
fn pdf_str(s: &str) -> Vec<u8> {
    let raw = to_winansi_bytes(s);
    let mut out = Vec::with_capacity(raw.len() + 8);
    out.push(b'(');
    for b in raw {
        match b {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(b);
            }
            0x20..=0x7E => out.push(b),
            _ => {
                // Escapa octal garante PDF 100% ASCII-safe para qualquer parser/viewer
                out.extend_from_slice(format!("\\{:03o}", b).as_bytes());
            }
        }
    }
    out.push(b')');
    out
}

/// Largura aproximada de caractere em milésimos de em (métricas AFM padrão Helvetica / Courier).
fn char_width_em(font: Font, ch: char) -> f32 {
    match font {
        Font::Mono | Font::MonoBold => 0.60,
        Font::Sans | Font::SansBold => {
            let bold_k = if matches!(font, Font::SansBold) {
                1.05
            } else {
                1.0
            };
            let base = match ch {
                'i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | 'í' | 'ì' | '·' => {
                    0.28
                }
                ' ' | 'j' | 't' | 'f' | 'r' | '(' | ')' | '[' | ']' | '/' | '-' | 'º' | 'ª' => {
                    0.33
                }
                'm' | 'w' | 'M' | 'W' | '%' | '@' | '—' => 0.86,
                's' | 'c' | 'z' | 'v' | 'x' | 'y' | 'k' | 'J' | 'ç' => 0.50,
                '0'..='9'
                | 'a'..='z'
                | 'á'
                | 'à'
                | 'â'
                | 'ã'
                | 'é'
                | 'ê'
                | 'ó'
                | 'ô'
                | 'õ'
                | 'ú'
                | '§'
                | '+'
                | '='
                | '$'
                | '?' => 0.56,
                'A'..='Z' | 'Á' | 'À' | 'Â' | 'Ã' | 'É' | 'Ê' | 'Ó' | 'Ô' | 'Õ' | 'Ú' | 'Ç' => {
                    0.69
                }
                _ => 0.56,
            };
            base * bold_k
        }
    }
}

fn measure_text(font: Font, size: f32, s: &str) -> f32 {
    s.chars().map(|c| char_width_em(font, c)).sum::<f32>() * size
}

/// Quebra texto por palavras para caber estritamente em `max_w` pontos.
fn wrap_text(font: Font, size: f32, text: &str, max_w: f32) -> Vec<String> {
    let limit = max_w.max(24.0);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let cand = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if measure_text(font, size, &cand) <= limit {
            current = cand;
        } else {
            if !current.is_empty() {
                lines.push(current);
            }
            // Se uma palavra isolada exceder `limit`, corta em segmentos seguros
            if measure_text(font, size, word) > limit {
                let mut chunk = String::new();
                for ch in word.chars() {
                    let mut next = chunk.clone();
                    next.push(ch);
                    if measure_text(font, size, &next) > limit && !chunk.is_empty() {
                        lines.push(chunk);
                        chunk = ch.to_string();
                    } else {
                        chunk = next;
                    }
                }
                current = chunk;
            } else {
                current = word.to_owned();
            }
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

struct PdfCanvas {
    pages: Vec<Vec<u8>>,
    y: f32, // cursor vertical atual (em pontos PDF, crescendo de baixo para cima)
}

impl PdfCanvas {
    fn new() -> Self {
        let mut c = Self {
            pages: Vec::new(),
            y: PAGE_H - MARGIN_TOP,
        };
        c.new_page();
        c
    }

    fn new_page(&mut self) {
        self.pages.push(Vec::with_capacity(8192));
        self.y = PAGE_H - MARGIN_TOP;
    }

    fn cur(&mut self) -> &mut Vec<u8> {
        self.pages.last_mut().unwrap()
    }

    fn ensure_space(&mut self, needed: f32) -> bool {
        if self.y - needed < FOOTER_LIMIT_Y {
            self.new_page();
            true
        } else {
            false
        }
    }

    fn fill_rect(&mut self, x: f32, y_top: f32, w: f32, h: f32, col: Rgb) {
        let y_bot = y_top - h;
        let buf = self.cur();
        buf.extend_from_slice(
            format!(
                "{:.3} {:.3} {:.3} rg {:.2} {:.2} {:.2} {:.2} re f\n",
                col.0, col.1, col.2, x, y_bot, w, h
            )
            .as_bytes(),
        );
    }

    fn stroke_rect(&mut self, x: f32, y_top: f32, w: f32, h: f32, col: Rgb, lw: f32) {
        let y_bot = y_top - h;
        let buf = self.cur();
        buf.extend_from_slice(
            format!(
                "{:.2} w {:.3} {:.3} {:.3} RG {:.2} {:.2} {:.2} {:.2} re S\n",
                lw, col.0, col.1, col.2, x, y_bot, w, h
            )
            .as_bytes(),
        );
    }

    fn hline(&mut self, x1: f32, x2: f32, y: f32, col: Rgb, lw: f32) {
        let buf = self.cur();
        buf.extend_from_slice(
            format!(
                "{:.2} w {:.3} {:.3} {:.3} RG {:.2} {:.2} m {:.2} {:.2} l S\n",
                lw, col.0, col.1, col.2, x1, y, x2, y
            )
            .as_bytes(),
        );
    }

    fn vline(&mut self, x: f32, y_top: f32, y_bot: f32, col: Rgb, lw: f32) {
        let buf = self.cur();
        buf.extend_from_slice(
            format!(
                "{:.2} w {:.3} {:.3} {:.3} RG {:.2} {:.2} m {:.2} {:.2} l S\n",
                lw, col.0, col.1, col.2, x, y_top, x, y_bot
            )
            .as_bytes(),
        );
    }

    fn text_left(&mut self, x: f32, y_baseline: f32, font: Font, size: f32, col: Rgb, s: &str) {
        if s.is_empty() {
            return;
        }
        let lit = pdf_str(s);
        let buf = self.cur();
        buf.extend_from_slice(
            format!(
                "BT /{t} {size:.2} Tf {r:.3} {g:.3} {b:.3} rg 1 0 0 1 {x:.2} {y_baseline:.2} Tm ",
                t = font.tag(),
                r = col.0,
                g = col.1,
                b = col.2
            )
            .as_bytes(),
        );
        buf.extend_from_slice(&lit);
        buf.extend_from_slice(b" Tj ET\n");
    }

    fn text_right(
        &mut self,
        x_right: f32,
        y_baseline: f32,
        font: Font,
        size: f32,
        col: Rgb,
        s: &str,
    ) {
        let w = measure_text(font, size, s);
        self.text_left((x_right - w).max(MARGIN_X), y_baseline, font, size, col, s);
    }

    /// Desenha uma linha tabular multi-coluna com quebra automática e divisórias limpas.
    #[allow(clippy::too_many_arguments)]
    fn draw_table_row(
        &mut self,
        x0: f32,
        widths: &[f32],
        cells: &[(&str, Font, f32, Rgb, bool)], // (text, font, size, color, right_align)
        bg: Rgb,
        pad_x: f32,
        pad_y: f32,
        line_h: f32,
        bottom_border: bool,
    ) -> f32 {
        self.draw_table_row_ex(
            x0,
            widths,
            cells,
            bg,
            pad_x,
            pad_y,
            line_h,
            bottom_border,
            0.0,
        )
    }

    /// Variante de `draw_table_row` com recuo explícito na primeira coluna (hierarquia contábil).
    #[allow(clippy::too_many_arguments)]
    fn draw_table_row_ex(
        &mut self,
        x0: f32,
        widths: &[f32],
        cells: &[(&str, Font, f32, Rgb, bool)],
        bg: Rgb,
        pad_x: f32,
        pad_y: f32,
        line_h: f32,
        bottom_border: bool,
        first_col_indent: f32,
    ) -> f32 {
        let mut wrapped: Vec<Vec<String>> = Vec::with_capacity(cells.len());
        let mut max_lines = 1usize;
        for (idx, (txt, font, size, _, right)) in cells.iter().enumerate() {
            let extra = if idx == 0 && !*right {
                first_col_indent
            } else {
                0.0
            };
            let cw = widths[idx] - 2.0 * pad_x - extra;
            let lines = if *right {
                vec![(*txt).to_owned()]
            } else {
                wrap_text(*font, *size, txt, cw)
            };
            max_lines = max_lines.max(lines.len());
            wrapped.push(lines);
        }

        let row_h = (max_lines as f32) * line_h + 2.0 * pad_y;
        let total_w: f32 = widths.iter().sum();
        let y_top = self.y;
        self.fill_rect(x0, y_top, total_w, row_h, bg);

        let mut cx = x0;
        for (idx, (_, font, size, col, right)) in cells.iter().enumerate() {
            let cw = widths[idx];
            let extra = if idx == 0 && !*right {
                first_col_indent
            } else {
                0.0
            };
            let lines = &wrapped[idx];
            for (li, line) in lines.iter().enumerate() {
                let baseline = y_top - pad_y - (*size * 0.85) - (li as f32) * line_h;
                if *right {
                    self.text_right(cx + cw - pad_x, baseline, *font, *size, *col, line);
                } else {
                    self.text_left(cx + pad_x + extra, baseline, *font, *size, *col, line);
                }
            }
            cx += cw;
        }

        if bottom_border {
            self.hline(x0, x0 + total_w, y_top - row_h, COL_BORDER, 0.45);
        }
        self.y -= row_h;
        row_h
    }

    fn finalize_pdf(mut self, fonte_tabelas: &str) -> (Vec<u8>, usize) {
        let total_pages = self.pages.len();
        let rodape_esq = format!(
            "calculo-rs v{VERSAO} · Tabelas: {fonte_tabelas} · Simulador local sem efeito oficial"
        );
        for (i, page_buf) in self.pages.iter_mut().enumerate() {
            let pnum = i + 1;
            let rodape_dir = format!("Página {pnum} de {total_pages}");
            // Linha horizontal do rodapé
            page_buf.extend_from_slice(
                format!(
                    "0.45 w {:.3} {:.3} {:.3} RG {:.2} 34.00 m {:.2} 34.00 l S\n",
                    COL_BORDER.0,
                    COL_BORDER.1,
                    COL_BORDER.2,
                    MARGIN_X,
                    PAGE_W - MARGIN_X
                )
                .as_bytes(),
            );
            // Texto esquerdo
            let lit_l = pdf_str(&rodape_esq);
            page_buf.extend_from_slice(
                format!(
                    "BT /F1 7.50 Tf {:.3} {:.3} {:.3} rg 1 0 0 1 {:.2} 22.00 Tm ",
                    COL_MUTED.0, COL_MUTED.1, COL_MUTED.2, MARGIN_X
                )
                .as_bytes(),
            );
            page_buf.extend_from_slice(&lit_l);
            page_buf.extend_from_slice(b" Tj ET\n");
            // Texto direito
            let w_r = measure_text(Font::Sans, 7.5, &rodape_dir);
            let lit_r = pdf_str(&rodape_dir);
            page_buf.extend_from_slice(
                format!(
                    "BT /F1 7.50 Tf {:.3} {:.3} {:.3} rg 1 0 0 1 {:.2} 22.00 Tm ",
                    COL_MUTED.0,
                    COL_MUTED.1,
                    COL_MUTED.2,
                    PAGE_W - MARGIN_X - w_r
                )
                .as_bytes(),
            );
            page_buf.extend_from_slice(&lit_r);
            page_buf.extend_from_slice(b" Tj ET\n");
        }

        // Monta estrutura de objetos PDF 1.4:
        // 1: Catalog, 2: Pages, 3..6: Fonts F1..F4, 7..: (Page, Content) por página
        let mut objs: Vec<Vec<u8>> = Vec::new();
        objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());

        let mut kids = String::new();
        for idx in 0..total_pages {
            let page_obj_id = 7 + idx * 2;
            kids.push_str(&format!("{page_obj_id} 0 R "));
        }
        objs.push(format!("<< /Type /Pages /Kids [ {kids}] /Count {total_pages} >>").into_bytes());
        objs.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objs.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objs.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objs.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );

        for (idx, stream) in self.pages.into_iter().enumerate() {
            let content_obj_id = 8 + idx * 2;
            let page_dict = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W:.2} {PAGE_H:.2}] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R >> >> \
                 /Contents {content_obj_id} 0 R >>"
            );
            objs.push(page_dict.into_bytes());

            let mut content_obj = Vec::with_capacity(stream.len() + 64);
            content_obj
                .extend_from_slice(format!("<< /Length {} >>\nstream\n", stream.len()).as_bytes());
            content_obj.extend_from_slice(&stream);
            content_obj.extend_from_slice(b"endstream");
            objs.push(content_obj);
        }

        // Serialização binária com tabela xref exata
        let mut pdf = Vec::with_capacity(32 * 1024);
        pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
        let mut offsets = Vec::with_capacity(objs.len() + 1);
        offsets.push(0usize);
        for (i, body) in objs.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            pdf.extend_from_slice(body);
            pdf.extend_from_slice(b"\nendobj\n");
        }

        let xref_pos = pdf.len();
        pdf.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes(),
        );
        for off in offsets.iter().skip(1) {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
                objs.len() + 1
            )
            .as_bytes(),
        );
        (pdf, total_pages)
    }
}

/// Gera o documento PDF completo a partir do modelo `RelatorioPdf`.
pub fn gerar_pdf_documento(rel: &RelatorioPdf) -> Resultado<PdfGerado> {
    let mut c = PdfCanvas::new();

    // -------------------------------------------------------------------------
    // CABEÇALHO INSTITUCIONAL (PÁGINA 1)
    // -------------------------------------------------------------------------
    let header_top = c.y;
    c.fill_rect(MARGIN_X, header_top, 3.5, 32.0, COL_ACCENT);
    c.text_left(
        MARGIN_X + 10.0,
        header_top - 12.0,
        Font::SansBold,
        13.5,
        COL_INK,
        "DEMONSTRATIVO DE CÁLCULO TRABALHISTA",
    );
    c.text_left(
        MARGIN_X + 10.0,
        header_top - 25.0,
        Font::Sans,
        8.5,
        COL_MUTED,
        "Resumo do Cálculo · Modelo tabular compatível com o PJe-Calc Cidadão 2.16.0",
    );
    c.text_right(
        PAGE_W - MARGIN_X,
        header_top - 12.0,
        Font::SansBold,
        8.5,
        COL_SEC,
        &format!("Liquidação: {}", rel.data_liquidacao_br),
    );
    c.text_right(
        PAGE_W - MARGIN_X,
        header_top - 24.0,
        Font::Sans,
        8.0,
        COL_MUTED,
        &format!("UF: {}", rel.uf),
    );
    c.y -= 40.0;

    // -------------------------------------------------------------------------
    // QUADRO DE IDENTIFICAÇÃO DO PROCESSO (CAPA PJE-CALC)
    // -------------------------------------------------------------------------
    let proc_val = if rel.numero_cnj.trim().is_empty() {
        format!("Não informado ({})", rel.uf)
    } else {
        format!("{} ({})", rel.numero_cnj.trim(), rel.uf)
    };
    let rec_val = if rel.reclamante.trim().is_empty() {
        "—"
    } else {
        rel.reclamante.trim()
    };
    let recda_val = if rel.reclamado.trim().is_empty() {
        "—"
    } else {
        rel.reclamado.trim()
    };
    let periodo_val = format!("{} a {}", rel.admissao_br, rel.demissao_br);

    let meta_top = c.y;
    let w3 = CONTENT_W / 3.0;
    let r1_items = [
        ("PROCESSO", proc_val.as_str()),
        ("RECLAMANTE", rec_val),
        ("RECLAMADO", recda_val),
    ];
    let r1_wrapped: Vec<Vec<String>> = r1_items
        .iter()
        .map(|(_, val)| wrap_text(Font::SansBold, 8.1, val, w3 - 12.0))
        .collect();
    let max_l1 = r1_wrapped
        .iter()
        .map(|lines| lines.len().clamp(1, 3))
        .max()
        .unwrap_or(1);
    let row1_h = 14.5 + (max_l1 as f32) * 9.8 + 3.5;
    c.fill_rect(MARGIN_X, meta_top, CONTENT_W, row1_h, COL_META_BG);
    for (idx, (lbl, _)) in r1_items.iter().enumerate() {
        let cx = MARGIN_X + (idx as f32) * w3;
        c.text_left(cx + 6.0, meta_top - 9.0, Font::Sans, 6.8, COL_MUTED, lbl);
        for (li, line) in r1_wrapped[idx].iter().take(3).enumerate() {
            c.text_left(
                cx + 6.0,
                meta_top - 20.0 - (li as f32) * 9.8,
                Font::SansBold,
                8.1,
                COL_INK,
                line,
            );
        }
        if idx > 0 {
            c.vline(cx, meta_top, meta_top - row1_h, COL_BORDER, 0.4);
        }
    }
    c.hline(
        MARGIN_X,
        MARGIN_X + CONTENT_W,
        meta_top - row1_h,
        COL_BORDER,
        0.45,
    );
    c.y -= row1_h;

    let row2_top = c.y;
    let w4 = [148.0, 92.0, 96.0, CONTENT_W - 336.0];
    let r2_items = [
        ("PERÍODO DO CÁLCULO", periodo_val.as_str(), true),
        ("AJUIZAMENTO", rel.ajuizamento_br.as_str(), true),
        ("DATA LIQUIDAÇÃO", rel.data_liquidacao_br.as_str(), true),
        ("ATUALIZAÇÃO", rel.regime_atualizacao.as_str(), false),
    ];
    let r2_wrapped: Vec<Vec<String>> = r2_items
        .iter()
        .enumerate()
        .map(|(idx, (_, val, mono))| {
            let fnt = if *mono {
                Font::MonoBold
            } else {
                Font::SansBold
            };
            let sz = if *mono { 8.0 } else { 7.8 };
            wrap_text(fnt, sz, val, w4[idx] - 12.0)
        })
        .collect();
    let max_l2 = r2_wrapped
        .iter()
        .map(|lines| lines.len().clamp(1, 2))
        .max()
        .unwrap_or(1);
    let row2_h = 14.5 + (max_l2 as f32) * 9.5 + 3.5;
    c.fill_rect(MARGIN_X, row2_top, CONTENT_W, row2_h, COL_WHITE);
    let mut cx = MARGIN_X;
    for (idx, (lbl, _, mono)) in r2_items.iter().enumerate() {
        c.text_left(cx + 6.0, row2_top - 9.0, Font::Sans, 6.8, COL_MUTED, lbl);
        let fnt = if *mono {
            Font::MonoBold
        } else {
            Font::SansBold
        };
        let sz = if *mono { 8.0 } else { 7.8 };
        for (li, line) in r2_wrapped[idx].iter().take(2).enumerate() {
            c.text_left(
                cx + 6.0,
                row2_top - 20.0 - (li as f32) * 9.5,
                fnt,
                sz,
                COL_INK,
                line,
            );
        }
        if idx > 0 {
            c.vline(cx, row2_top, row2_top - row2_h, COL_BORDER, 0.4);
        }
        cx += w4[idx];
    }
    c.y -= row2_h;
    c.stroke_rect(
        MARGIN_X,
        meta_top,
        CONTENT_W,
        row1_h + row2_h,
        COL_BORDER_DARK,
        0.65,
    );
    c.y -= 12.0;

    // -------------------------------------------------------------------------
    // TABELA 1 — DESCRIÇÃO DO BRUTO DEVIDO AO RECLAMANTE (4 COLUNAS PJE-CALC)
    // -------------------------------------------------------------------------
    let t1_widths = [CONTENT_W - 242.0, 82.0, 74.0, 86.0];
    let draw_t1_header = |c: &mut PdfCanvas| {
        c.draw_table_row(
            MARGIN_X,
            &t1_widths,
            &[
                (
                    "Descrição do Bruto Devido ao Reclamante",
                    Font::SansBold,
                    8.5,
                    COL_INK,
                    false,
                ),
                ("Valor Corrigido", Font::SansBold, 8.2, COL_INK, true),
                ("Juros", Font::SansBold, 8.2, COL_INK, true),
                ("Total", Font::SansBold, 8.2, COL_INK, true),
            ],
            COL_HDR_BG,
            6.0,
            5.0,
            11.0,
            true,
        );
    };

    let mut t1_box_top = c.y;
    draw_t1_header(&mut c);

    let mut row_idx = 0usize;
    for v in &rel.verbas_resumo {
        if c.ensure_space(26.0) {
            t1_box_top = c.y;
            draw_t1_header(&mut c);
        }
        let bg = if row_idx % 2 == 1 {
            COL_STRIPE
        } else {
            COL_WHITE
        };
        row_idx += 1;
        let cor_s = fmt_brl(&v.corrigido);
        let jur_s = fmt_brl(&v.juros);
        let tot_s = fmt_brl(&v.total);
        c.draw_table_row(
            MARGIN_X,
            &t1_widths,
            &[
                (v.descricao.as_str(), Font::Sans, 8.3, COL_INK, false),
                (cor_s.as_str(), Font::Mono, 8.1, COL_SEC, true),
                (jur_s.as_str(), Font::Mono, 8.1, COL_SEC, true),
                (tot_s.as_str(), Font::MonoBold, 8.1, COL_INK, true),
            ],
            bg,
            6.0,
            4.0,
            10.5,
            true,
        );
    }

    let mut extras: Vec<(String, String, String, String)> = Vec::new();
    if rel.fgts_compoe_principal {
        if is_pos(&rel.fgts_depositos) {
            extras.push((
                "FGTS".into(),
                rel.fgts_depositos.clone(),
                "0.00".into(),
                rel.fgts_depositos.clone(),
            ));
        }
        if is_pos(&rel.fgts_multa) {
            extras.push((
                format!("Multa sobre FGTS ({}%)", rel.fgts_multa_pct),
                rel.fgts_multa.clone(),
                "0.00".into(),
                rel.fgts_multa.clone(),
            ));
        }
        if is_pos(&rel.fgts_multa_467) {
            extras.push((
                "Multa do art. 467 da CLT sobre Multa do FGTS".into(),
                rel.fgts_multa_467.clone(),
                "0.00".into(),
                rel.fgts_multa_467.clone(),
            ));
        }
    }
    if is_pos(&rel.multas_reclamante_bruto) {
        extras.push((
            "Multas e indenizações devidas ao reclamante".into(),
            if is_pos(&rel.multas_reclamante_bruto_corrigido) {
                rel.multas_reclamante_bruto_corrigido.clone()
            } else {
                rel.multas_reclamante_bruto.clone()
            },
            if is_pos(&rel.multas_reclamante_bruto_juros) {
                rel.multas_reclamante_bruto_juros.clone()
            } else {
                "0.00".into()
            },
            rel.multas_reclamante_bruto.clone(),
        ));
    }
    if is_pos(&rel.outras_parcelas) {
        extras.push((
            "Outras parcelas devidas ao reclamante".into(),
            rel.outras_parcelas.clone(),
            "0.00".into(),
            rel.outras_parcelas.clone(),
        ));
    }
    for (nome, cor_v, jur_v, tot_v) in &extras {
        if c.ensure_space(22.0) {
            t1_box_top = c.y;
            draw_t1_header(&mut c);
        }
        let bg = if row_idx % 2 == 1 {
            COL_STRIPE
        } else {
            COL_WHITE
        };
        row_idx += 1;
        let cor_s = fmt_brl(cor_v);
        let jur_s = fmt_brl(jur_v);
        let tot_s = fmt_brl(tot_v);
        c.draw_table_row(
            MARGIN_X,
            &t1_widths,
            &[
                (nome.as_str(), Font::Sans, 8.3, COL_INK, false),
                (cor_s.as_str(), Font::Mono, 8.1, COL_SEC, true),
                (
                    jur_s.as_str(),
                    Font::Mono,
                    8.1,
                    if is_pos(jur_v) { COL_SEC } else { COL_MUTED },
                    true,
                ),
                (tot_s.as_str(), Font::MonoBold, 8.1, COL_INK, true),
            ],
            bg,
            6.0,
            4.0,
            10.5,
            true,
        );
    }

    // Rodapé Total da Tabela 1 (borda superior reforçada 1.2pt para hierarquia clara)
    c.hline(MARGIN_X, MARGIN_X + CONTENT_W, c.y, COL_BORDER_DARK, 1.2);
    let bc_s = fmt_brl(&rel.bruto_corrigido);
    let bj_s = fmt_brl(&rel.bruto_juros);
    let bt_s = fmt_brl(&rel.bruto_total);
    c.draw_table_row(
        MARGIN_X,
        &t1_widths,
        &[
            (
                "Total do Bruto Devido ao Reclamante",
                Font::SansBold,
                8.6,
                COL_INK,
                false,
            ),
            (bc_s.as_str(), Font::MonoBold, 8.4, COL_INK, true),
            (bj_s.as_str(), Font::MonoBold, 8.4, COL_INK, true),
            (bt_s.as_str(), Font::MonoBold, 8.6, COL_INK, true),
        ],
        COL_SUB_BG,
        6.0,
        5.5,
        11.0,
        false,
    );
    c.stroke_rect(
        MARGIN_X,
        t1_box_top,
        CONTENT_W,
        t1_box_top - c.y,
        COL_BORDER_DARK,
        0.7,
    );

    // Nota de percentuais (art. 832, § 3º CLT)
    c.y -= 11.0;
    c.text_right(
        PAGE_W - MARGIN_X,
        c.y,
        Font::Sans,
        7.5,
        COL_MUTED,
        &format!(
            "Parcelas remuneratórias (INSS): {}  ·  Parcelas tributáveis (IRPF): {}",
            rel.pct_remuneratorio, rel.pct_tributavel
        ),
    );
    c.y -= 12.0;

    // -------------------------------------------------------------------------
    // TABELAS 2 e 3 LADO A LADO — HIERARQUIA CONTÁBIL EM 3 NÍVEIS
    // (Seção -> Itens recuados -> Subtotal com linha forte -> Total final destacado)
    // -------------------------------------------------------------------------
    #[derive(Clone, Copy)]
    enum RowKind {
        Group,
        Item,
        Subtotal,
        TotalOk,
        TotalInfo,
    }
    struct SideRow {
        kind: RowKind,
        label: String,
        value: String,
        val_color: Rgb,
    }

    let mut left_rows: Vec<SideRow> = vec![
        SideRow {
            kind: RowKind::Group,
            label: "CRÉDITOS".into(),
            value: String::new(),
            val_color: COL_MUTED,
        },
        SideRow {
            kind: RowKind::Item,
            label: "Verbas".into(),
            value: fmt_brl(&rel.principal_total),
            val_color: COL_INK,
        },
    ];
    if rel.fgts_compoe_principal && is_pos(&rel.fgts_total) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "FGTS e multa rescisória".into(),
            value: fmt_brl(&rel.fgts_total),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.multas_reclamante_bruto) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Multas e indenizações".into(),
            value: fmt_brl(&rel.multas_reclamante_bruto),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.outras_parcelas) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Outras parcelas".into(),
            value: fmt_brl(&rel.outras_parcelas),
            val_color: COL_INK,
        });
    }
    left_rows.push(SideRow {
        kind: RowKind::Subtotal,
        label: "Bruto devido ao reclamante".into(),
        value: fmt_brl(&rel.bruto_total),
        val_color: COL_INK,
    });
    left_rows.push(SideRow {
        kind: RowKind::Group,
        label: "DESCONTOS".into(),
        value: String::new(),
        val_color: COL_MUTED,
    });
    let tem_desc = is_pos(&rel.inss_reclamante)
        || is_pos(&rel.irpf_reclamante)
        || is_pos(&rel.previdencia_privada)
        || is_pos(&rel.pensao_alimenticia)
        || is_pos(&rel.honorarios_reclamante)
        || is_pos(&rel.multas_reclamante_desconto);
    if is_pos(&rel.inss_reclamante) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Contribuição social (INSS)".into(),
            value: format!("-{}", fmt_brl(&rel.inss_reclamante)),
            val_color: COL_DANGER,
        });
    }
    if is_pos(&rel.irpf_reclamante) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Imposto de renda (IRPF)".into(),
            value: format!("-{}", fmt_brl(&rel.irpf_reclamante)),
            val_color: COL_DANGER,
        });
    }
    if is_pos(&rel.previdencia_privada) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Previdência privada".into(),
            value: format!("-{}", fmt_brl(&rel.previdencia_privada)),
            val_color: COL_DANGER,
        });
    }
    if is_pos(&rel.pensao_alimenticia) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Pensão alimentícia".into(),
            value: format!("-{}", fmt_brl(&rel.pensao_alimenticia)),
            val_color: COL_DANGER,
        });
    }
    if is_pos(&rel.honorarios_reclamante) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Honorários a cargo do reclamante".into(),
            value: format!("-{}", fmt_brl(&rel.honorarios_reclamante)),
            val_color: COL_DANGER,
        });
    }
    if is_pos(&rel.multas_reclamante_desconto) {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Multas a cargo do reclamante".into(),
            value: format!("-{}", fmt_brl(&rel.multas_reclamante_desconto)),
            val_color: COL_DANGER,
        });
    }
    if !tem_desc {
        left_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Sem descontos apurados".into(),
            value: "R$ 0,00".into(),
            val_color: COL_MUTED,
        });
    }
    left_rows.push(SideRow {
        kind: RowKind::Subtotal,
        label: "Total de descontos".into(),
        value: if is_pos(&rel.descontos_reclamante) {
            format!("-{}", fmt_brl(&rel.descontos_reclamante))
        } else {
            "R$ 0,00".into()
        },
        val_color: if is_pos(&rel.descontos_reclamante) {
            COL_DANGER
        } else {
            COL_MUTED
        },
    });
    left_rows.push(SideRow {
        kind: RowKind::TotalOk,
        label: "Líquido devido ao reclamante".into(),
        value: fmt_brl(&rel.liquido_reclamante),
        val_color: COL_OK,
    });

    let mut right_rows: Vec<SideRow> = vec![
        SideRow {
            kind: RowKind::Group,
            label: "CREDORES PRINCIPAIS".into(),
            value: String::new(),
            val_color: COL_MUTED,
        },
        SideRow {
            kind: RowKind::Item,
            label: "Líquido devido ao reclamante".into(),
            value: fmt_brl(&rel.liquido_reclamante),
            val_color: COL_INK,
        },
    ];
    if !rel.fgts_compoe_principal && is_pos(&rel.fgts_total) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Depósito FGTS e multa".into(),
            value: fmt_brl(&rel.fgts_total),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.multas_reclamado_fora_bruto) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Multas fora do principal".into(),
            value: fmt_brl(&rel.multas_reclamado_fora_bruto),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.inss_total) {
        let lbl = if is_pos(&rel.inss_reclamante) && is_pos(&rel.inss_patronal) {
            "Contribuição social (empregado + patronal)"
        } else if is_pos(&rel.inss_patronal) {
            "Contribuição social (patronal)"
        } else {
            "Contribuição social (empregado)"
        };
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: lbl.into(),
            value: fmt_brl(&rel.inss_total),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.irpf_reclamante) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Imposto de renda (IRPF)".into(),
            value: fmt_brl(&rel.irpf_reclamante),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.previdencia_privada) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Previdência privada (retida)".into(),
            value: fmt_brl(&rel.previdencia_privada),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.pensao_alimenticia) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Pensão alimentícia (retida)".into(),
            value: fmt_brl(&rel.pensao_alimenticia),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.honorarios_reclamante) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Honorários retidos do reclamante".into(),
            value: fmt_brl(&rel.honorarios_reclamante),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.multas_reclamante_desconto) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Multas retidas do reclamante".into(),
            value: fmt_brl(&rel.multas_reclamante_desconto),
            val_color: COL_INK,
        });
    }
    let hon_suc = if is_pos(&rel.honorarios_sucumbenciais_reclamado) {
        rel.honorarios_sucumbenciais_reclamado.as_str()
    } else if !is_pos(&rel.honorarios_periciais_reclamado) {
        rel.honorarios_reclamado.as_str()
    } else {
        "0.00"
    };
    if is_pos(hon_suc) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: format!("Honorários sucumbenciais ({}%)", rel.honorarios_pct),
            value: fmt_brl(hon_suc),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.honorarios_periciais_reclamado) {
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Honorários periciais".into(),
            value: fmt_brl(&rel.honorarios_periciais_reclamado),
            val_color: COL_INK,
        });
    }
    if is_pos(&rel.custas_reclamado) {
        right_rows.push(SideRow {
            kind: RowKind::Subtotal,
            label: "Subtotal antes das custas".into(),
            value: fmt_brl(&rel.subtotal_sem_custas),
            val_color: COL_INK,
        });
        right_rows.push(SideRow {
            kind: RowKind::Group,
            label: "CUSTAS".into(),
            value: String::new(),
            val_color: COL_MUTED,
        });
        right_rows.push(SideRow {
            kind: RowKind::Item,
            label: "Custas judiciais (2%)".into(),
            value: fmt_brl(&rel.custas_reclamado),
            val_color: COL_INK,
        });
    }
    right_rows.push(SideRow {
        kind: RowKind::TotalInfo,
        label: "Total devido pelo reclamado".into(),
        value: fmt_brl(&rel.total_reclamado),
        val_color: COL_INFO,
    });

    let est_h = (left_rows.len().max(right_rows.len()) as f32 + 1.5) * 19.0 + 18.0;
    c.ensure_space(est_h);

    let gutter = 12.0;
    let half_w = (CONTENT_W - gutter) / 2.0;
    let two_w = [half_w - 78.0, 78.0];
    let side_top = c.y;

    let render_side_table = |c: &mut PdfCanvas, x0: f32, titulo: &str, rows: &[SideRow]| -> f32 {
        c.y = side_top;
        c.draw_table_row(
            x0,
            &two_w,
            &[
                (titulo, Font::SansBold, 8.2, COL_INK, false),
                ("Valor", Font::SansBold, 8.2, COL_INK, true),
            ],
            COL_HDR_BG,
            5.5,
            4.8,
            10.5,
            false,
        );
        c.hline(x0, x0 + half_w, c.y, COL_BORDER_DARK, 0.9);

        for (idx, r) in rows.iter().enumerate() {
            let last = idx + 1 == rows.len();
            match r.kind {
                RowKind::Group => {
                    c.draw_table_row(
                        x0,
                        &two_w,
                        &[
                            (r.label.as_str(), Font::SansBold, 6.7, COL_MUTED, false),
                            ("", Font::Mono, 6.7, COL_MUTED, true),
                        ],
                        COL_META_BG,
                        5.5,
                        3.0,
                        8.5,
                        true,
                    );
                }
                RowKind::Item => {
                    c.draw_table_row_ex(
                        x0,
                        &two_w,
                        &[
                            (r.label.as_str(), Font::Sans, 7.9, COL_SEC, false),
                            (r.value.as_str(), Font::Mono, 7.9, r.val_color, true),
                        ],
                        COL_WHITE,
                        5.5,
                        3.8,
                        10.0,
                        !last,
                        10.0,
                    );
                }
                RowKind::Subtotal => {
                    c.hline(x0, x0 + half_w, c.y, COL_BORDER_DARK, 1.0);
                    c.draw_table_row(
                        x0,
                        &two_w,
                        &[
                            (r.label.as_str(), Font::SansBold, 8.0, COL_INK, false),
                            (r.value.as_str(), Font::MonoBold, 8.0, r.val_color, true),
                        ],
                        COL_SUB_BG,
                        5.5,
                        4.4,
                        10.2,
                        !last,
                    );
                }
                RowKind::TotalOk => {
                    c.hline(x0, x0 + half_w, c.y, COL_OK, 1.5);
                    c.draw_table_row(
                        x0,
                        &two_w,
                        &[
                            (r.label.as_str(), Font::SansBold, 8.5, COL_OK, false),
                            (r.value.as_str(), Font::MonoBold, 8.6, COL_OK, true),
                        ],
                        COL_OK_BG,
                        5.5,
                        5.5,
                        11.0,
                        false,
                    );
                }
                RowKind::TotalInfo => {
                    c.hline(x0, x0 + half_w, c.y, COL_INFO, 1.5);
                    c.draw_table_row(
                        x0,
                        &two_w,
                        &[
                            (r.label.as_str(), Font::SansBold, 8.5, COL_INFO, false),
                            (r.value.as_str(), Font::MonoBold, 8.6, COL_INFO, true),
                        ],
                        COL_INFO_BG,
                        5.5,
                        5.5,
                        11.0,
                        false,
                    );
                }
            }
        }
        let bot = c.y;
        c.stroke_rect(x0, side_top, half_w, side_top - bot, COL_BORDER_DARK, 0.7);
        bot
    };

    let left_bottom = render_side_table(
        &mut c,
        MARGIN_X,
        "Créditos e Descontos do Reclamante",
        &left_rows,
    );
    let rx = MARGIN_X + half_w + gutter;
    let right_bottom =
        render_side_table(&mut c, rx, "Débitos do Reclamado por Credor", &right_rows);
    c.y = left_bottom.min(right_bottom) - 12.0;

    // -------------------------------------------------------------------------
    // TABELA 4 (CONDICIONAL) — VERBAS QUE NÃO COMPÕEM O PRINCIPAL
    // -------------------------------------------------------------------------
    if !rel.fgts_compoe_principal && is_pos(&rel.fgts_total) {
        c.ensure_space(80.0);
        let t4_top = c.y;
        let t4_w = [CONTENT_W - 96.0, 96.0];
        c.draw_table_row(
            MARGIN_X,
            &t4_w,
            &[
                (
                    "Verbas que não compõem o Principal",
                    Font::SansBold,
                    8.2,
                    COL_INK,
                    false,
                ),
                ("Valor", Font::SansBold, 8.2, COL_INK, true),
            ],
            COL_HDR_BG,
            6.0,
            4.5,
            10.5,
            true,
        );
        if is_pos(&rel.fgts_depositos) {
            let v = fmt_brl(&rel.fgts_depositos);
            c.draw_table_row_ex(
                MARGIN_X,
                &t4_w,
                &[
                    (
                        "FGTS (depósito em conta vinculada)",
                        Font::Sans,
                        8.1,
                        COL_SEC,
                        false,
                    ),
                    (v.as_str(), Font::Mono, 8.1, COL_INK, true),
                ],
                COL_WHITE,
                6.0,
                4.0,
                10.5,
                true,
                10.0,
            );
        }
        if is_pos(&rel.fgts_multa) {
            let lbl = format!("Multa sobre FGTS ({}%)", rel.fgts_multa_pct);
            let v = fmt_brl(&rel.fgts_multa);
            c.draw_table_row_ex(
                MARGIN_X,
                &t4_w,
                &[
                    (lbl.as_str(), Font::Sans, 8.1, COL_SEC, false),
                    (v.as_str(), Font::Mono, 8.1, COL_INK, true),
                ],
                COL_STRIPE,
                6.0,
                4.0,
                10.5,
                true,
                10.0,
            );
        }
        c.hline(MARGIN_X, MARGIN_X + CONTENT_W, c.y, COL_BORDER_DARK, 1.0);
        let tot = fmt_brl(&rel.fgts_total);
        c.draw_table_row(
            MARGIN_X,
            &t4_w,
            &[
                ("Total", Font::SansBold, 8.2, COL_INK, false),
                (tot.as_str(), Font::MonoBold, 8.2, COL_INK, true),
            ],
            COL_SUB_BG,
            6.0,
            4.5,
            10.5,
            false,
        );
        c.stroke_rect(
            MARGIN_X,
            t4_top,
            CONTENT_W,
            t4_top - c.y,
            COL_BORDER_DARK,
            0.65,
        );
        c.y -= 12.0;
    }

    // -------------------------------------------------------------------------
    // CRITÉRIOS DE CÁLCULO E CONFORMIDADE
    // -------------------------------------------------------------------------
    if !rel.criterios.is_empty() {
        let mut crit_lines: Vec<String> = Vec::new();
        for item in &rel.criterios {
            let wrapped = wrap_text(Font::Sans, 7.8, &format!("• {item}"), CONTENT_W - 14.0);
            crit_lines.extend(wrapped);
        }
        let box_h = 20.0 + (crit_lines.len() as f32) * 10.5 + 6.0;
        c.ensure_space(box_h);
        let top = c.y;
        c.fill_rect(MARGIN_X, top, CONTENT_W, 18.0, COL_META_BG);
        c.text_left(
            MARGIN_X + 6.0,
            top - 12.0,
            Font::SansBold,
            8.2,
            COL_INK,
            "Critérios de Cálculo e Fundamentação",
        );
        c.hline(MARGIN_X, MARGIN_X + CONTENT_W, top - 18.0, COL_BORDER, 0.45);
        c.fill_rect(MARGIN_X, top - 18.0, CONTENT_W, box_h - 18.0, COL_WHITE);
        let mut ly = top - 29.0;
        for line in &crit_lines {
            c.text_left(MARGIN_X + 7.0, ly, Font::Sans, 7.8, COL_SEC, line);
            ly -= 10.5;
        }
        c.stroke_rect(MARGIN_X, top, CONTENT_W, box_h, COL_BORDER_DARK, 0.55);
        c.y = top - box_h - 14.0;
    }

    // -------------------------------------------------------------------------
    // MEMÓRIA DE CÁLCULO DETALHADA DAS OCORRÊNCIAS (PAGINAÇÃO AUTOMÁTICA)
    // -------------------------------------------------------------------------
    if !rel.ocorrencias.is_empty() {
        // Inicia em nova página se restar pouco espaço (< 160pt) para leitura confortável
        if c.y < 190.0 {
            c.new_page();
        }
        c.text_left(
            MARGIN_X,
            c.y - 10.0,
            Font::SansBold,
            10.5,
            COL_INK,
            "Memória de Cálculo Detalhada das Ocorrências",
        );
        c.y -= 18.0;

        // Soma exata = 523.28 pt
        let mem_w = [40.0, 106.0, 103.28, 58.0, 50.0, 46.0, 60.0, 60.0];
        let draw_mem_header = |c: &mut PdfCanvas| {
            c.draw_table_row(
                MARGIN_X,
                &mem_w,
                &[
                    ("Mês", Font::SansBold, 7.4, COL_INK, false),
                    ("Verba", Font::SansBold, 7.4, COL_INK, false),
                    ("Fórmula", Font::SansBold, 7.4, COL_INK, false),
                    ("Devido", Font::SansBold, 7.4, COL_INK, true),
                    ("Pago", Font::SansBold, 7.4, COL_INK, true),
                    ("Índice", Font::SansBold, 7.4, COL_INK, true),
                    ("Corrigido", Font::SansBold, 7.4, COL_INK, true),
                    ("Total", Font::SansBold, 7.4, COL_INK, true),
                ],
                COL_HDR_BG,
                3.5,
                4.0,
                9.5,
                true,
            );
        };

        let mut seg_top = c.y;
        draw_mem_header(&mut c);

        for (i, oc) in rel.ocorrencias.iter().enumerate() {
            let l_v = wrap_text(Font::Sans, 7.3, &oc.verba, mem_w[1] - 7.0).len();
            let l_f = wrap_text(Font::Sans, 7.1, &oc.formula, mem_w[2] - 7.0).len();
            let est_row = (l_v.max(l_f) as f32) * 9.3 + 8.0;
            if c.y - est_row < FOOTER_LIMIT_Y {
                c.stroke_rect(
                    MARGIN_X,
                    seg_top,
                    CONTENT_W,
                    seg_top - c.y,
                    COL_BORDER_DARK,
                    0.55,
                );
                c.new_page();
                c.text_left(
                    MARGIN_X,
                    c.y - 10.0,
                    Font::SansBold,
                    9.5,
                    COL_MUTED,
                    "Memória de Cálculo Detalhada (continuação)",
                );
                c.y -= 16.0;
                seg_top = c.y;
                draw_mem_header(&mut c);
            }
            let bg = if i % 2 == 1 { COL_STRIPE } else { COL_WHITE };
            let dev_s = fmt_brl(&oc.devido);
            let pag_s = fmt_brl(&oc.pago);
            let ind_s = fmt_indice_pdf(&oc.indice);
            let cor_s = fmt_brl(&oc.corrigido);
            let tot_s = fmt_brl(&oc.total);
            c.draw_table_row(
                MARGIN_X,
                &mem_w,
                &[
                    (oc.competencia.as_str(), Font::Mono, 7.1, COL_MUTED, false),
                    (oc.verba.as_str(), Font::Sans, 7.3, COL_INK, false),
                    (oc.formula.as_str(), Font::Sans, 7.1, COL_SEC, false),
                    (dev_s.as_str(), Font::Mono, 7.0, COL_SEC, true),
                    (pag_s.as_str(), Font::Mono, 7.0, COL_MUTED, true),
                    (ind_s.as_str(), Font::Mono, 7.0, COL_MUTED, true),
                    (cor_s.as_str(), Font::Mono, 7.0, COL_SEC, true),
                    (tot_s.as_str(), Font::MonoBold, 7.0, COL_INK, true),
                ],
                bg,
                3.5,
                3.5,
                9.3,
                true,
            );
        }
        c.stroke_rect(
            MARGIN_X,
            seg_top,
            CONTENT_W,
            seg_top - c.y,
            COL_BORDER_DARK,
            0.55,
        );
        c.y -= 14.0;
    }

    // -------------------------------------------------------------------------
    // DEMONSTRATIVO DE DEPÓSITOS DE FGTS (QUANDO EXISTIREM)
    // -------------------------------------------------------------------------
    if !rel.depositos_fgts.is_empty() {
        c.ensure_space(72.0);
        c.text_left(
            MARGIN_X,
            c.y - 10.0,
            Font::SansBold,
            10.0,
            COL_INK,
            "Demonstrativo Mensal de FGTS",
        );
        c.y -= 17.0;

        let fg_w = [54.0, 44.0, 92.28, 78.0, 78.0, 82.0, 95.0];
        let draw_fg_header = |c: &mut PdfCanvas| {
            c.draw_table_row(
                MARGIN_X,
                &fg_w,
                &[
                    ("Mês", Font::SansBold, 7.6, COL_INK, false),
                    ("Alíq.", Font::SansBold, 7.6, COL_INK, true),
                    ("Base FGTS", Font::SansBold, 7.6, COL_INK, true),
                    ("Devido", Font::SansBold, 7.6, COL_INK, true),
                    ("Depositado", Font::SansBold, 7.6, COL_INK, true),
                    ("Índice", Font::SansBold, 7.6, COL_INK, true),
                    ("Corrigido", Font::SansBold, 7.6, COL_INK, true),
                ],
                COL_HDR_BG,
                4.5,
                4.0,
                9.8,
                true,
            );
        };

        let mut fg_top = c.y;
        draw_fg_header(&mut c);
        for (i, d) in rel.depositos_fgts.iter().enumerate() {
            if c.y - 18.0 < FOOTER_LIMIT_Y {
                c.stroke_rect(
                    MARGIN_X,
                    fg_top,
                    CONTENT_W,
                    fg_top - c.y,
                    COL_BORDER_DARK,
                    0.55,
                );
                c.new_page();
                fg_top = c.y;
                draw_fg_header(&mut c);
            }
            let bg = if i % 2 == 1 { COL_STRIPE } else { COL_WHITE };
            let b_s = fmt_brl(&d.base);
            let dev_s = fmt_brl(&d.devido);
            let dep_s = fmt_brl(&d.depositado);
            let ind_s = fmt_indice_pdf(&d.indice);
            let cor_s = fmt_brl(&d.corrigido);
            c.draw_table_row(
                MARGIN_X,
                &fg_w,
                &[
                    (d.competencia.as_str(), Font::Mono, 7.5, COL_INK, false),
                    (d.aliquota.as_str(), Font::Mono, 7.5, COL_SEC, true),
                    (b_s.as_str(), Font::Mono, 7.5, COL_SEC, true),
                    (dev_s.as_str(), Font::Mono, 7.5, COL_SEC, true),
                    (dep_s.as_str(), Font::Mono, 7.5, COL_MUTED, true),
                    (ind_s.as_str(), Font::Mono, 7.5, COL_MUTED, true),
                    (cor_s.as_str(), Font::MonoBold, 7.5, COL_INK, true),
                ],
                bg,
                4.5,
                3.5,
                9.8,
                true,
            );
        }
        c.stroke_rect(
            MARGIN_X,
            fg_top,
            CONTENT_W,
            fg_top - c.y,
            COL_BORDER_DARK,
            0.55,
        );
    }

    let (bytes, paginas) = c.finalize_pdf(&rel.fonte_tabelas);
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    let nome_sugerido = if rel.numero_cnj.trim().is_empty() {
        "resumo-calculo.pdf".into()
    } else {
        let limpo: String = rel
            .numero_cnj
            .trim()
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '.')
            .collect();
        format!("calculo-{limpo}.pdf")
    };

    Ok(PdfGerado {
        bytes,
        paginas,
        sha256,
        nome_sugerido,
    })
}

fn base64_encode(input: &[u8]) -> String {
    const TAB: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TAB[((n >> 18) & 63) as usize] as char);
        out.push(TAB[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TAB[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TAB[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gera_pdf_valido_com_acentos_e_paginacao_automatica() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let mut ocorrencias = Vec::new();
        for m in 1..=12 {
            ocorrencias.push(serde_json::from_value(json!({
                "competencia": format!("2025-{m:02}"),
                "verba": "horas_extras_50",
                "formula": { "tipo": "calculada", "base": "3000.00", "divisor": "220", "multiplicador": "1.5", "quantidade": "15" },
                "pago": "0",
                "indice": "1.08",
                "juros_percentual": "0"
            })).unwrap());
        }
        let req = ExportarPdf {
            numero_cnj: Some("0020662-24.2026.5.04.0523".into()),
            reclamante: Some("João da Conceição Araújo".into()),
            reclamado: Some("Indústria Gaúcha S.A.".into()),
            uf: "RS".into(),
            admissao: Some("2025-01-01".into()),
            demissao: Some("2025-12-31".into()),
            ajuizamento: Some("2026-02-01".into()),
            data_liquidacao: Some("2026-12-11".into()),
            regime_atualizacao: Some("IPCA-E + SELIC (ADC 58)".into()),
            ocorrencias,
            fgts: vec![],
            titulos_verbas: BTreeMap::from([(
                "horas_extras_50".into(),
                "Horas extras 50% (salário + reflexos)".into(),
            )]),
            aliquota_multa_fgts: "40".into(),
            multa_art_467_fgts: false,
            fgts_compoe_principal: true,
            inss_reclamante: "286.10".into(),
            inss_reclamado: "892.91".into(),
            irpf_reclamante: "0.00".into(),
            honorarios_percentual: "10".into(),
            calcular_custas: true,
            criterios: vec![],
        };
        let pdf = gerar_de_requisicao(&req, &pacote, "TRT8 11/12/2026").unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.bytes.ends_with(b"%%EOF\n"));
        assert!(pdf.paginas >= 2, "Deve paginar memória automaticamente");
        assert_eq!(pdf.nome_sugerido, "calculo-0020662-24.2026.5.04.0523.pdf");
        let txt = String::from_utf8_lossy(&pdf.bytes);
        assert!(txt.contains("WinAnsiEncoding"));
        assert!(txt.contains("DEMONSTRATIVO DE C"));
    }
}
