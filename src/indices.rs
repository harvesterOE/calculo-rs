//! Acumulação de índices de correção monetária a partir das tabelas locais do PJe-Calc.
//! Reproduz CalculadorDeIndices (2.16.0) no período do Real (a partir de 1994-07).
use crate::{
    motor::{Resultado, contexto, decimal, exato},
    tabelas::Pacote,
};
use bigdecimal::{BigDecimal as D, RoundingMode, Zero};
use chrono::{Datelike, Days, Months, NaiveDate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Indice {
    Ipcae,
    Ipca,
    Inpc,
    Igpm,
    Ipc,
    Tr,
    Ipcaetr,
    UnicaJtMensal,
    SelicFazenda,
    SelicDiaria,
    Jam,
    UnicaJtDiaria,
    Tuacdt,
    TaxaLegal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegraAcumulacao {
    /// Aplica o fator acumulado a partir do próprio mês (ou data) de vencimento até o fim.
    #[default]
    MesVencimento,
    /// Para verbas mensais: aplica o fator acumulado a partir do mês subsequente ao vencimento até o fim.
    MesSubsequente,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransicaoIndice {
    /// Índice mensal que passa a vigorar nesta fase (ex.: selic_fazenda ou ipca).
    pub indice: Indice,
    /// Data ou competência de início da fase (AAAA-MM ou AAAA-MM-DD; ex.: "2024-09" ou "2024-08-30").
    pub a_partir_de: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoJuros {
    /// Sem juros separados (ex.: fase SELIC na ADC 58 ou FGTS sob JAM).
    #[default]
    SemJuros,
    /// Taxa Legal da Lei 14.905/2024 (`TBJUROSTAXALEGAL`: SELIC − IPCA, piso 0%, soma diária).
    TaxaLegal,
    /// Juros padrão trabalhistas de 1% ao mês pro rata die (art. 39, § 1º, Lei 8.177/91 / `TBJUROSPADRAO`).
    #[serde(rename = "juros_padrao_1am")]
    JurosPadrao1Am,
    /// TRD Simples (caput art. 39 Lei 8.177/91 — soma de `TBTR` positiva, fase pré-judicial).
    TrdSimples,
    /// Fazenda Pública: 0,5% ao mês pro rata die (art. 1º-F Lei 9.494/97 / `TBJUROSFAZENDAPUBLICA`).
    FazendaPublica,
    /// SELIC Receita Federal acumulada por soma (`TBSELICFAZENDA`).
    SelicFazenda,
    /// Taxa mensal personalizada pro rata die (informe `taxa_mensal`, ex.: "0.5" ou "1.0").
    TaxaFixaMensal,
}

impl TipoJuros {
    pub fn alias(self) -> &'static str {
        match self {
            Self::SemJuros => "sem_juros",
            Self::TaxaLegal => "taxa_legal",
            Self::JurosPadrao1Am => "juros_padrao_1am",
            Self::TrdSimples => "trd_simples",
            Self::FazendaPublica => "fazenda_publica",
            Self::SelicFazenda => "selic_fazenda",
            Self::TaxaFixaMensal => "taxa_fixa_mensal",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaseJuros {
    /// Modalidade de juros vigente nesta fase.
    pub juros: TipoJuros,
    /// Data de início desta fase (AAAA-MM-DD ou AAAA-MM; ex.: "2024-08-30" para Lei 14.905/2024).
    pub a_partir_de: String,
    /// Taxa mensal em % quando juros="taxa_fixa_mensal" (ex.: "1.0" ou "0.5").
    pub taxa_mensal: Option<String>,
    /// Se verdadeiro, incide também antes da data de ajuizamento (fase pré-judicial). Padrão falso.
    #[serde(default)]
    pub aplicar_pre_judicial: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsultaIndices {
    /// Série oficial de correção monetária ou juros diários presente no pacote local.
    pub indice: Indice,
    /// Início do intervalo: AAAA-MM para séries mensais, ou AAAA-MM-DD (ou AAAA-MM) para séries diárias. A partir de 1994-07.
    pub inicio: String,
    /// Fim (data/competência de liquidação): AAAA-MM para séries mensais, ou AAAA-MM-DD (ou AAAA-MM) para séries diárias.
    pub fim: String,
    /// Opcional (séries mensais): segundo índice a partir de a_partir_de (ex.: ipcae pré-judicial + selic_fazenda pela ADC 58 / OJ 111 SEEx/TRT4).
    pub combinar_com: Option<Indice>,
    /// Competência AAAA-MM em que passa a vigorar combinar_com (ex.: mês do ajuizamento na ADC 58).
    pub a_partir_de: Option<String>,
    /// Opcional (séries mensais): múltiplas transições ordenadas (ex.: ADC 58 + Lei 14.905/2024 em 3 fases: ipcae -> selic_fazenda -> ipca).
    #[serde(default)]
    pub transicoes: Vec<TransicaoIndice>,
    /// Opcional (séries mensais): múltiplas fases de juros de mora com datas de transição independentes (Taxa Legal, 1% a.m., TRD, Fazenda Pública, Sem juros ou taxa fixa).
    #[serde(default)]
    pub fases_juros: Vec<FaseJuros>,
    /// Data de ajuizamento (AAAA-MM-DD) usada como marco inicial dos juros judiciais em `fases_juros`.
    pub data_ajuizamento: Option<String>,
    /// Data final exata da liquidação (AAAA-MM-DD) usada para contagem pro rata / Taxa Legal diária.
    pub data_liquidacao: Option<String>,
    /// Opcional (séries mensais): calcula também o percentual acumulado de juros da Taxa Legal (Lei 14.905/2024) por competência.
    #[serde(default)]
    pub incluir_juros_taxa_legal: bool,
    /// Data AAAA-MM-DD de início da Taxa Legal quando incluir_juros_taxa_legal=true (padrão "2024-08-30").
    pub juros_taxa_legal_a_partir_de: Option<String>,
    /// Regra de vencimento para séries mensais: mes_vencimento (padrão) ou mes_subsequente (Súmula 381 TST).
    #[serde(default)]
    pub regra: RegraAcumulacao,
    /// Substitui taxas negativas por zero (fator 1). Em taxa_legal é sempre verdadeiro; em selic_fazenda é falso no PJe-Calc.
    #[serde(default)]
    pub ignorar_negativos: bool,
    /// Se verdadeiro, omite a lista detalhada e devolve apenas o fator total do início ao fim.
    #[serde(default)]
    pub resumo: bool,
}

#[derive(Clone, Copy)]
struct Spec {
    alias: &'static str,
    tabela: &'static str,
    campo_data: &'static str,
    diario: bool,
    soma: bool,
}

impl Indice {
    fn spec(self) -> Spec {
        match self {
            Self::Ipcae => Spec {
                alias: "ipcae",
                tabela: "TBIPCAE",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: false,
            },
            Self::Ipca => Spec {
                alias: "ipca",
                tabela: "TBIPCA",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: false,
            },
            Self::Inpc => Spec {
                alias: "inpc",
                tabela: "TBINPC",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: false,
            },
            Self::Igpm => Spec {
                alias: "igpm",
                tabela: "TBIGPM",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: false,
            },
            Self::Ipc => Spec {
                alias: "ipc",
                tabela: "TBIPC",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: false,
            },
            Self::Tr => Spec {
                alias: "tr",
                tabela: "TBTR",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: false,
            },
            Self::Ipcaetr => Spec {
                alias: "ipcaetr",
                tabela: "TBIPCAETR",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: false,
            },
            Self::UnicaJtMensal => Spec {
                alias: "unica_jt_mensal",
                tabela: "TBTABELAUNICAJTMENSAL",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: false,
            },
            Self::SelicFazenda => Spec {
                alias: "selic_fazenda",
                tabela: "TBSELICFAZENDA",
                campo_data: "DDTCOMPETENCIAINDICE",
                diario: false,
                soma: true,
            },
            Self::SelicDiaria => Spec {
                alias: "selic_diaria",
                tabela: "TBSELICDIARIA",
                campo_data: "DDTDIAINDICE",
                diario: true,
                soma: false,
            },
            Self::Jam => Spec {
                alias: "jam",
                tabela: "TBJAM",
                campo_data: "DDTDIAINDICE",
                diario: true,
                soma: false,
            },
            Self::UnicaJtDiaria => Spec {
                alias: "unica_jt_diaria",
                tabela: "TBTABELAUNICAJTDIARIA",
                campo_data: "DDTDIAINDICE",
                diario: true,
                soma: false,
            },
            Self::Tuacdt => Spec {
                alias: "tuacdt",
                tabela: "TBTUACDT",
                campo_data: "DDTDIAINDICE",
                diario: true,
                soma: false,
            },
            Self::TaxaLegal => Spec {
                alias: "taxa_legal",
                tabela: "TBJUROSTAXALEGAL",
                campo_data: "DDTDIAINDICE",
                diario: true,
                soma: true,
            },
        }
    }
}

fn days_in_month(d: NaiveDate) -> u32 {
    let first = NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap();
    let next = first.checked_add_months(Months::new(1)).unwrap();
    (next - first).num_days() as u32
}

/// Reproduz `PeriodoDeJuros.getMeses()` (`TipoDeQuantidadeDeJurosBaseEnum.FRACAO`)
/// da distribuição oficial PJe-Calc Cidadão 2.16.0 (usado por `TBJUROSPADRAO` 1% a.m.
/// e `TBJUROSFAZENDAPUBLICA` 0,5% a.m.).
pub(crate) fn meses_fracao_pjecalc(inicio: NaiveDate, fim: NaiveDate) -> D {
    if fim < inicio {
        return D::zero();
    }
    let count_months =
        (fim.year() - inicio.year()) * 12 + (fim.month() as i32 - inicio.month() as i32) + 1;
    let mut meses = D::from(count_months);

    let dim_ini = days_in_month(inicio);
    let dias_ini = dim_ini - inicio.day() + 1;
    if dias_ini < dim_ini {
        let frac = contexto(D::from(dias_ini) / D::from(dim_ini));
        meses = contexto(meses - D::from(1) + frac);
    }

    let dim_fim = days_in_month(fim);
    let dias_fim = fim.day();
    if dias_fim < dim_fim {
        let frac = contexto(D::from(dias_fim) / D::from(dim_fim));
        meses = contexto(meses - D::from(1) + frac);
    }

    meses.max(D::zero())
}

fn parse_mes(s: &str, campo: &str) -> Resultado<NaiveDate> {
    if s.len() != 7 || s.as_bytes()[4] != b'-' {
        return Err(format!("{campo}: use AAAA-MM para séries mensais"));
    }
    NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d")
        .ok()
        .filter(|d| d.format("%Y-%m").to_string() == s)
        .ok_or_else(|| format!("{campo}: competência inválida"))
}

fn parse_data_flex(s: &str, campo: &str, fim: bool) -> Resultado<NaiveDate> {
    if s.len() == 7 {
        let primeiro = parse_mes(s, campo)?;
        if fim {
            return primeiro
                .checked_add_months(Months::new(1))
                .and_then(|d| d.pred_opt())
                .ok_or_else(|| format!("{campo}: competência inválida"));
        }
        return Ok(primeiro);
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .filter(|d| d.to_string() == s)
        .ok_or_else(|| format!("{campo}: use AAAA-MM-DD ou AAAA-MM"))
}

fn fator_calculo(x: &D) -> String {
    // 12 casas cabem confortavelmente no limite de 18 casas de motor::calcular.
    x.with_scale_round(12, RoundingMode::HalfUp)
        .normalized()
        .to_plain_string()
}

/// Acumula uma série ordenada cronologicamente (data ISO -> taxa percentual)
/// de trás para frente, exatamente como CalculadorDeIndices (PJe-Calc 2.16.0).
pub(crate) fn acumular_serie(
    serie: &[(String, String)],
    soma: bool,
    ignorar_negativos: bool,
) -> Resultado<Vec<(String, String, D)>> {
    let mut valores = Vec::with_capacity(serie.len());
    for (data, taxa_str) in serie {
        let taxa = decimal(taxa_str, "taxa")?;
        let valor_indice = if ignorar_negativos && taxa < D::zero() {
            D::from(1)
        } else {
            // IndiceBase.getValorIndice(): taxa.divide(100, CONTEXTO_MATEMATICO).add(ONE)
            contexto(taxa / D::from(100)) + D::from(1)
        };
        valores.push((data.clone(), taxa_str.clone(), valor_indice));
    }
    // CalculadorDeIndices ordena da competência mais recente para a mais antiga.
    let mut acumulados: Vec<(String, String, D)> = Vec::with_capacity(valores.len());
    let mut anterior: Option<D> = None;
    for (data, taxa_str, valor_indice) in valores.into_iter().rev() {
        let atual = match (&anterior, soma) {
            (None, _) => valor_indice,
            (Some(ant), false) => contexto(&valor_indice * ant),
            (Some(ant), true) => {
                // CalculadorDeIndices.calcularIndiceAcumuladoComSomas: (valorIndice - 1) + anterior
                contexto((valor_indice - D::from(1)) + ant)
            }
        };
        anterior = Some(atual.clone());
        acumulados.push((data, taxa_str, atual));
    }
    acumulados.reverse();
    Ok(acumulados)
}

pub fn calcular_com_pacote(p: &ConsultaIndices, pacote: &Pacote) -> Resultado<Value> {
    let spec = p.indice.spec();
    let inicio_real = NaiveDate::from_ymd_opt(1994, 7, 1).unwrap();
    if spec.diario && p.regra == RegraAcumulacao::MesSubsequente {
        return Err(
            "regra mes_subsequente aplica-se apenas a séries mensais; use mes_vencimento para séries diárias"
                .into(),
        );
    }
    let (ini_data, fim_data) = if spec.diario {
        (
            parse_data_flex(&p.inicio, "inicio", false)?,
            parse_data_flex(&p.fim, "fim", true)?,
        )
    } else {
        (parse_mes(&p.inicio, "inicio")?, parse_mes(&p.fim, "fim")?)
    };
    if ini_data < inicio_real || fim_data < ini_data {
        return Err(
            "intervalo inválido: use datas a partir de 1994-07 (plano Real) com fim >= inicio"
                .into(),
        );
    }
    let ignorar_negativos = match p.indice {
        Indice::TaxaLegal => true,
        Indice::SelicFazenda => false,
        _ => p.ignorar_negativos,
    };

    let ini_str = ini_data.to_string();
    let fim_str = fim_data.to_string();

    if !p.transicoes.is_empty() && (p.combinar_com.is_some() || p.a_partir_de.is_some()) {
        return Err("Use combinar_com/a_partir_de ou transicoes, não ambos ao mesmo tempo".into());
    }

    let (acumulados, combinado_info) = if !p.transicoes.is_empty() {
        if spec.diario {
            return Err("transicoes suporta apenas séries mensais".into());
        }
        let mut trans_raw: Vec<(NaiveDate, Indice)> = Vec::with_capacity(p.transicoes.len());
        for (i, t) in p.transicoes.iter().enumerate() {
            if t.indice.spec().diario {
                return Err(format!("transicoes[{i}]: use apenas séries mensais"));
            }
            let d = parse_data_flex(
                &t.a_partir_de,
                &format!("transicoes[{i}].a_partir_de"),
                false,
            )?;
            trans_raw.push((d, t.indice));
        }
        trans_raw.sort_by_key(|(d, _)| *d);
        for w in trans_raw.windows(2) {
            if w[0].0 == w[1].0 {
                return Err("transicoes: datas a_partir_de repetidas".into());
            }
        }
        // Projeta cada transição para o início da competência (como HelperDate.getCurrentCompetence);
        // se duas transições caírem no mesmo mês (ex.: ajuizamento em ago/2024 + Lei 14.905 em 30/08/2024),
        // prevalece a transição posterior dentro da mesma competência mensal.
        let mut trans: Vec<(NaiveDate, Indice)> = Vec::with_capacity(trans_raw.len());
        for (d, idx) in trans_raw {
            let mes_ini = NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap();
            if let Some(last) = trans.last_mut()
                && last.0 == mes_ini
            {
                last.1 = idx;
            } else {
                trans.push((mes_ini, idx));
            }
        }

        // Constrói fases ativas dentro de [ini_data, fim_data]
        let mut fases: Vec<(NaiveDate, NaiveDate, Indice)> = Vec::new();
        let mut cur_ini = ini_data;
        let mut cur_idx = p.indice;
        for (t_mes, t_idx) in trans {
            if t_mes <= cur_ini {
                cur_idx = t_idx;
            } else if t_mes <= fim_data {
                let seg_fim = t_mes.pred_opt().ok_or("Data de transição inválida")?;
                fases.push((cur_ini, seg_fim, cur_idx));
                cur_ini = t_mes;
                cur_idx = t_idx;
            }
        }
        fases.push((cur_ini, fim_data, cur_idx));

        // Acumula cada fase e encadeia de trás para frente multiplicando pelo fator de transição
        type SegmentoAcumulado = (Indice, NaiveDate, NaiveDate, Vec<(String, String, D)>);
        let mut segmentos: Vec<SegmentoAcumulado> = Vec::with_capacity(fases.len());
        for (f_ini, f_fim, f_idx) in fases {
            let f_spec = f_idx.spec();
            let s = pacote.serie(
                f_spec.tabela,
                f_spec.campo_data,
                "RVLINDICE",
                &f_ini.to_string(),
                &f_fim.to_string(),
            )?;
            if s.is_empty() {
                return Err(format!(
                    "Série insuficiente para {} no intervalo {} a {}.",
                    f_spec.alias,
                    f_ini.format("%Y-%m"),
                    f_fim.format("%Y-%m")
                ));
            }
            let f_ign = match f_idx {
                Indice::SelicFazenda => false,
                Indice::TaxaLegal => true,
                _ => p.ignorar_negativos,
            };
            let acc = acumular_serie(&s, f_spec.soma, f_ign)?;
            segmentos.push((f_idx, f_ini, f_fim, acc));
        }

        let mut fator_posterior = D::from(1);
        let mut fases_json = Vec::with_capacity(segmentos.len());
        let mut partes_ajustadas: Vec<Vec<(String, String, D)>> =
            Vec::with_capacity(segmentos.len());
        for (f_idx, f_ini, f_fim, acc) in segmentos.into_iter().rev() {
            let f_spec = f_idx.spec();
            let ajustado: Vec<(String, String, D)> = acc
                .into_iter()
                .map(|(d, t, f)| (d, t, contexto(&f * &fator_posterior)))
                .collect();
            let fator_entrada = ajustado.first().unwrap().2.clone();
            fases_json.push(json!({
                "indice": f_spec.alias,
                "tabela": f_spec.tabela,
                "modo": if f_spec.soma { "soma" } else { "composto" },
                "inicio": f_ini.format("%Y-%m").to_string(),
                "fim": f_fim.format("%Y-%m").to_string(),
                "fator_entrada": fator_calculo(&fator_entrada),
            }));
            fator_posterior = fator_entrada;
            partes_ajustadas.push(ajustado);
        }
        partes_ajustadas.reverse();
        fases_json.reverse();
        let unido: Vec<(String, String, D)> = partes_ajustadas.into_iter().flatten().collect();
        (unido, Some(json!({ "fases": fases_json })))
    } else {
        match (p.combinar_com, p.a_partir_de.as_deref()) {
            (Some(_), None) | (None, Some(_)) => {
                return Err("combinar_com e a_partir_de devem ser informados juntos".into());
            }
            (Some(seg), Some(marco_str)) => {
                let spec2 = seg.spec();
                if spec.diario || spec2.diario {
                    return Err(
                        "combinação direta suporta apenas séries mensais (ex.: ipcae + selic_fazenda conforme ADC 58 / OJ 111 SEEx/TRT4)"
                            .into(),
                    );
                }
                let marco = parse_mes(marco_str, "a_partir_de")?;
                if marco <= ini_data || marco > fim_data {
                    return Err("a_partir_de deve estar estritamente após inicio e até fim".into());
                }
                let fim_parte1 = marco
                    .pred_opt()
                    .ok_or("Data de transição inválida")?
                    .to_string();
                let ini_parte2 = marco.to_string();
                let s1 = pacote.serie(
                    spec.tabela,
                    spec.campo_data,
                    "RVLINDICE",
                    &ini_str,
                    &fim_parte1,
                )?;
                let s2 = pacote.serie(
                    spec2.tabela,
                    spec2.campo_data,
                    "RVLINDICE",
                    &ini_parte2,
                    &fim_str,
                )?;
                if s1.is_empty() || s2.is_empty() {
                    return Err(format!(
                        "Série insuficiente para combinar {} e {} em {marco_str}.",
                        spec.alias, spec2.alias
                    ));
                }
                let ign2 = match seg {
                    Indice::SelicFazenda => false,
                    Indice::TaxaLegal => true,
                    _ => p.ignorar_negativos,
                };
                let a1 = acumular_serie(&s1, spec.soma, ignorar_negativos)?;
                let a2 = acumular_serie(&s2, spec2.soma, ign2)?;
                // Transição: fator acumulado do 1º mês da fase 2 multiplica todos os fatores da fase 1.
                let fator_transicao = a2.first().unwrap().2.clone();
                let mut unido = Vec::with_capacity(a1.len() + a2.len());
                for (d, t, f) in a1 {
                    unido.push((d, t, contexto(&f * &fator_transicao)));
                }
                unido.extend(a2);
                (
                    unido,
                    Some(json!({
                        "segundo_indice": spec2.alias,
                        "tabela_segundo": spec2.tabela,
                        "modo_segundo": if spec2.soma { "soma" } else { "composto" },
                        "a_partir_de": marco_str,
                        "fator_transicao": fator_calculo(&fator_transicao),
                    })),
                )
            }
            (None, None) => {
                let serie_bruta = pacote.serie(
                    spec.tabela,
                    spec.campo_data,
                    "RVLINDICE",
                    &ini_str,
                    &fim_str,
                )?;
                if serie_bruta.is_empty() {
                    return Err(format!(
                        "Nenhum registro de {} no intervalo {} a {}.",
                        spec.alias, p.inicio, p.fim
                    ));
                }
                (
                    acumular_serie(&serie_bruta, spec.soma, ignorar_negativos)?,
                    None,
                )
            }
        }
    };

    // Juros de mora multi-fase (`fases_juros`) ou legado `incluir_juros_taxa_legal`
    let mut juros_tl_mapa: BTreeMap<String, String> = BTreeMap::new();
    let mut tl_inicio_usado: Option<String> = None;
    let mut juros_fases_resumo: Vec<Value> = Vec::new();
    let tem_juros_calculados = !p.fases_juros.is_empty() || p.incluir_juros_taxa_legal;

    if !p.fases_juros.is_empty() {
        if spec.diario {
            return Err("fases_juros aplica-se apenas a séries mensais".into());
        }
        let dt_liq = match p.data_liquidacao.as_deref() {
            Some(s) if !s.trim().is_empty() => parse_data_flex(s.trim(), "data_liquidacao", true)?,
            _ => fim_data
                .checked_add_months(Months::new(1))
                .and_then(|d| d.pred_opt())
                .unwrap_or(fim_data),
        };
        let dt_ajuiz = match p.data_ajuizamento.as_deref() {
            Some(s) if !s.trim().is_empty() => {
                Some(parse_data_flex(s.trim(), "data_ajuizamento", false)?)
            }
            _ => None,
        };

        struct FaseParsed {
            inicio: NaiveDate,
            fim: NaiveDate,
            juros: TipoJuros,
            taxa_fixa: D,
            pre_judicial: bool,
        }
        let mut raw_fases: Vec<(NaiveDate, usize, TipoJuros, D, bool)> =
            Vec::with_capacity(p.fases_juros.len());
        for (idx, fj) in p.fases_juros.iter().enumerate() {
            let d = parse_data_flex(
                fj.a_partir_de.trim(),
                &format!("fases_juros[{idx}].a_partir_de"),
                false,
            )?;
            let tx = match fj.juros {
                TipoJuros::TaxaFixaMensal => {
                    let s = fj.taxa_mensal.as_deref().ok_or_else(|| {
                        format!("fases_juros[{idx}].taxa_mensal: obrigatória para taxa_fixa_mensal")
                    })?;
                    let v = decimal(s, &format!("fases_juros[{idx}].taxa_mensal"))?;
                    if v < D::zero() || v > 20 {
                        return Err(format!(
                            "fases_juros[{idx}].taxa_mensal: deve estar entre 0 e 20"
                        ));
                    }
                    v
                }
                TipoJuros::JurosPadrao1Am => D::from(1),
                TipoJuros::FazendaPublica => decimal("0.5", "fazenda_publica")?,
                _ => D::zero(),
            };
            raw_fases.push((d, idx, fj.juros, tx, fj.aplicar_pre_judicial));
        }
        raw_fases.sort_by_key(|(d, idx, _, _, _)| (*d, *idx));

        let mut fases_p: Vec<FaseParsed> = Vec::with_capacity(raw_fases.len());
        for i in 0..raw_fases.len() {
            let (d_ini, _, j, tx, pre) = &raw_fases[i];
            let d_fim = if i + 1 < raw_fases.len() {
                raw_fases[i + 1]
                    .0
                    .checked_sub_days(Days::new(1))
                    .unwrap_or(raw_fases[i + 1].0)
                    .min(dt_liq)
            } else {
                dt_liq
            };
            if *d_ini <= dt_liq && *d_ini <= d_fim {
                fases_p.push(FaseParsed {
                    inicio: *d_ini,
                    fim: d_fim,
                    juros: *j,
                    taxa_fixa: tx.clone(),
                    pre_judicial: *pre,
                });
            }
        }

        // Pré-carrega séries necessárias uma única vez (O(N))
        let precisa_tl = fases_p.iter().any(|f| f.juros == TipoJuros::TaxaLegal);
        let precisa_tr = fases_p.iter().any(|f| f.juros == TipoJuros::TrdSimples);
        let precisa_selic = fases_p.iter().any(|f| f.juros == TipoJuros::SelicFazenda);

        let tl_prefix: Vec<(NaiveDate, D)> = if precisa_tl {
            let tl_ini = NaiveDate::from_ymd_opt(2024, 8, 30).unwrap();
            let raw_tl = if tl_ini <= dt_liq {
                pacote.serie(
                    "TBJUROSTAXALEGAL",
                    "DDTDIAINDICE",
                    "RVLINDICE",
                    &tl_ini.to_string(),
                    &dt_liq.to_string(),
                )?
            } else {
                Vec::new()
            };
            let mut acc = D::zero();
            let mut out = Vec::with_capacity(raw_tl.len());
            for (ds, ts) in raw_tl {
                if let Ok(d) = NaiveDate::parse_from_str(&ds, "%Y-%m-%d") {
                    let t = decimal(&ts, "taxa_legal")?;
                    if t > D::zero() {
                        acc = contexto(acc + t);
                    }
                    out.push((d, acc.clone()));
                }
            }
            out
        } else {
            Vec::new()
        };

        let tl_soma_intervalo = |d1: NaiveDate, d2: NaiveDate| -> D {
            if tl_prefix.is_empty() || d2 < d1 {
                return D::zero();
            }
            let pos_fim = tl_prefix.partition_point(|(d, _)| *d <= d2);
            if pos_fim == 0 {
                return D::zero();
            }
            let soma_fim = tl_prefix[pos_fim - 1].1.clone();
            let pos_ant = tl_prefix.partition_point(|(d, _)| *d < d1);
            let soma_ant = if pos_ant == 0 {
                D::zero()
            } else {
                tl_prefix[pos_ant - 1].1.clone()
            };
            (soma_fim - soma_ant).max(D::zero())
        };

        let trd_prefix: Vec<(NaiveDate, D)> = if precisa_tr {
            let trd_ini = fases_p
                .iter()
                .filter(|f| f.juros == TipoJuros::TrdSimples)
                .map(|f| f.inicio)
                .min()
                .unwrap_or(ini_data)
                .min(ini_data);
            let raw_trd = if trd_ini <= dt_liq {
                pacote
                    .serie(
                        "TBTABELAUNICAJTDIARIO",
                        "DDTDIAINDICE",
                        "RVLINDICE",
                        &trd_ini.to_string(),
                        &dt_liq.to_string(),
                    )
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let mut acc = D::zero();
            let mut out = Vec::with_capacity(raw_trd.len());
            for (ds, ts) in raw_trd {
                if let Ok(d) = NaiveDate::parse_from_str(&ds, "%Y-%m-%d") {
                    let t = decimal(&ts, "trd_simples")?;
                    if t > D::zero() {
                        acc = contexto(acc + t);
                    }
                    out.push((d, acc.clone()));
                }
            }
            out
        } else {
            Vec::new()
        };

        let trd_soma_intervalo = |d1: NaiveDate, d2: NaiveDate| -> D {
            if trd_prefix.is_empty() || d2 < d1 {
                return D::zero();
            }
            let pos_fim = trd_prefix.partition_point(|(d, _)| *d <= d2);
            if pos_fim == 0 {
                return D::zero();
            }
            let soma_fim = trd_prefix[pos_fim - 1].1.clone();
            let pos_ant = trd_prefix.partition_point(|(d, _)| *d < d1);
            let soma_ant = if pos_ant == 0 {
                D::zero()
            } else {
                trd_prefix[pos_ant - 1].1.clone()
            };
            (soma_fim - soma_ant).max(D::zero())
        };

        let tr_mensal: BTreeMap<String, D> = if precisa_tr && trd_prefix.is_empty() {
            pacote
                .serie(
                    "TBTR",
                    "DDTCOMPETENCIAINDICE",
                    "RVLINDICE",
                    &ini_data.to_string(),
                    &dt_liq.to_string(),
                )?
                .into_iter()
                .filter_map(|(d, t)| {
                    let v = decimal(&t, "tr").ok()?;
                    Some((d[..7].to_owned(), v.max(D::zero())))
                })
                .collect()
        } else {
            BTreeMap::new()
        };

        let selic_mensal: BTreeMap<String, D> = if precisa_selic {
            pacote
                .serie(
                    "TBSELICFAZENDA",
                    "DDTCOMPETENCIAINDICE",
                    "RVLINDICE",
                    &ini_data.to_string(),
                    &dt_liq.to_string(),
                )?
                .into_iter()
                .filter_map(|(d, t)| {
                    let v = decimal(&t, "selic_fazenda").ok()?;
                    Some((d[..7].to_owned(), v))
                })
                .collect()
        } else {
            BTreeMap::new()
        };

        let soma_mensal_intervalo =
            |mapa: &BTreeMap<String, D>, d1: NaiveDate, d2: NaiveDate| -> D {
                if d2 < d1 || mapa.is_empty() {
                    return D::zero();
                }
                let m1 = d1.format("%Y-%m").to_string();
                let m2 = d2.format("%Y-%m").to_string();
                let mut s = D::zero();
                for (_, v) in mapa.range(m1..=m2) {
                    s = contexto(s + v);
                }
                s.max(D::zero())
            };

        for fp in &fases_p {
            let exemplo_pct = match fp.juros {
                TipoJuros::SemJuros => D::zero(),
                TipoJuros::TaxaLegal => tl_soma_intervalo(fp.inicio, fp.fim),
                TipoJuros::JurosPadrao1Am
                | TipoJuros::FazendaPublica
                | TipoJuros::TaxaFixaMensal => {
                    contexto(&fp.taxa_fixa * meses_fracao_pjecalc(fp.inicio, fp.fim))
                }
                TipoJuros::TrdSimples => {
                    if !trd_prefix.is_empty() {
                        trd_soma_intervalo(fp.inicio, fp.fim)
                    } else {
                        soma_mensal_intervalo(&tr_mensal, fp.inicio, fp.fim)
                    }
                }
                TipoJuros::SelicFazenda => soma_mensal_intervalo(&selic_mensal, fp.inicio, fp.fim),
            };
            juros_fases_resumo.push(json!({
                "juros": fp.juros.alias(),
                "inicio": fp.inicio.to_string(),
                "fim": fp.fim.to_string(),
                "pre_judicial": fp.pre_judicial,
                "taxa_periodo_cheio": exemplo_pct
                    .with_scale_round(6, RoundingMode::HalfUp)
                    .normalized()
                    .to_plain_string(),
            }));
        }

        let mut cursor = ini_data;
        while cursor <= fim_data {
            let mes = cursor.format("%Y-%m").to_string();
            let prox = cursor
                .checked_add_months(Months::new(1))
                .ok_or("Data fora de faixa")?;
            let base_venc = match p.regra {
                RegraAcumulacao::MesSubsequente => prox,
                RegraAcumulacao::MesVencimento => cursor,
            };
            let mut pct_total = D::zero();
            for fp in &fases_p {
                // Reproduz TabelaDeJuros.calcularDataInicialDoPrimeiroPeriodoDeJuros:
                // na fase judicial (!pre_judicial), o 1º dia de contagem de juros é dataAjuizamento + 1 dia.
                let marco_ini = if fp.pre_judicial {
                    base_venc.max(fp.inicio)
                } else {
                    match dt_ajuiz {
                        Some(aj) => {
                            let aj_ini = aj.succ_opt().unwrap_or(aj);
                            base_venc.max(aj_ini).max(fp.inicio)
                        }
                        None => base_venc.max(fp.inicio),
                    }
                };
                let marco_fim = fp.fim.min(dt_liq);
                if marco_ini > marco_fim {
                    continue;
                }
                let seg_pct = match fp.juros {
                    TipoJuros::SemJuros => D::zero(),
                    TipoJuros::TaxaLegal => tl_soma_intervalo(marco_ini, marco_fim),
                    TipoJuros::JurosPadrao1Am
                    | TipoJuros::FazendaPublica
                    | TipoJuros::TaxaFixaMensal => {
                        contexto(&fp.taxa_fixa * meses_fracao_pjecalc(marco_ini, marco_fim))
                    }
                    TipoJuros::TrdSimples => {
                        if !trd_prefix.is_empty() {
                            trd_soma_intervalo(marco_ini, marco_fim)
                        } else {
                            soma_mensal_intervalo(&tr_mensal, marco_ini, marco_fim)
                        }
                    }
                    TipoJuros::SelicFazenda => {
                        soma_mensal_intervalo(&selic_mensal, marco_ini, marco_fim)
                    }
                };
                pct_total = contexto(pct_total + seg_pct);
            }
            let pct_str = pct_total
                .with_scale_round(6, RoundingMode::HalfUp)
                .normalized()
                .to_plain_string();
            juros_tl_mapa.insert(mes, pct_str);
            cursor = prox;
        }
    } else if p.incluir_juros_taxa_legal {
        if spec.diario {
            return Err("incluir_juros_taxa_legal aplica-se apenas a séries mensais".into());
        }
        let tl_ini_str = p
            .juros_taxa_legal_a_partir_de
            .as_deref()
            .unwrap_or("2024-08-30");
        let tl_ini = parse_data_flex(tl_ini_str, "juros_taxa_legal_a_partir_de", false)?;
        let tl_fim = match p.data_liquidacao.as_deref() {
            Some(s) if !s.trim().is_empty() => parse_data_flex(s.trim(), "data_liquidacao", true)?,
            _ => fim_data
                .checked_add_months(Months::new(1))
                .and_then(|d| d.pred_opt())
                .unwrap_or(fim_data),
        };
        tl_inicio_usado = Some(tl_ini.to_string());
        if tl_ini <= tl_fim {
            let serie_tl = pacote.serie(
                "TBJUROSTAXALEGAL",
                "DDTDIAINDICE",
                "RVLINDICE",
                &tl_ini.to_string(),
                &tl_fim.to_string(),
            )?;
            // Acumula soma percentual de trás para frente ignorando taxas negativas
            let mut soma_dia: BTreeMap<String, D> = BTreeMap::new();
            let mut acc = D::zero();
            for (dt, taxa_s) in serie_tl.into_iter().rev() {
                let taxa = decimal(&taxa_s, "taxa_legal")?;
                if taxa > D::zero() {
                    acc = contexto(acc + taxa);
                }
                soma_dia.insert(dt, acc.clone());
            }
            let mut cursor = ini_data;
            while cursor <= fim_data {
                let mes = cursor.format("%Y-%m").to_string();
                let prox = cursor
                    .checked_add_months(Months::new(1))
                    .ok_or("Data fora de faixa")?;
                let base_juros = match p.regra {
                    RegraAcumulacao::MesSubsequente => prox,
                    RegraAcumulacao::MesVencimento => cursor,
                };
                let inicio_efetivo = base_juros.max(tl_ini);
                let pct = if inicio_efetivo > tl_fim {
                    D::zero()
                } else {
                    soma_dia
                        .range(inicio_efetivo.to_string()..)
                        .next()
                        .map(|(_, v)| v.clone())
                        .unwrap_or_else(D::zero)
                };
                let pct_str = pct
                    .with_scale_round(6, RoundingMode::HalfUp)
                    .normalized()
                    .to_plain_string();
                juros_tl_mapa.insert(mes, pct_str);
                cursor = prox;
            }
        }
    }

    let mut itens: Vec<Value> = Vec::new();
    let mut fatores_mapa: BTreeMap<String, String> = BTreeMap::new();
    let (primeiro_fator, ultimo_fator) = if !spec.diario
        && p.regra == RegraAcumulacao::MesSubsequente
    {
        // Mapeia cada competência M no intervalo para o fator acumulado de (M + 1 mês),
        // exatamente como TabelaDeCorrecaoMonetaria.ajustarData(MES_SUBSEQUENTE_AO_VENCIMENTO).
        let por_mes: BTreeMap<&str, (&str, &D)> = acumulados
            .iter()
            .map(|(d, t, a)| (&d[..7], (t.as_str(), a)))
            .collect();
        let mut cursor = ini_data;
        let mut primeiro = None;
        let mut ultimo = D::from(1);
        while cursor <= fim_data {
            let mes = cursor.format("%Y-%m").to_string();
            let prox = cursor
                .checked_add_months(Months::new(1))
                .ok_or("Data fora de faixa")?;
            let prox_mes = prox.format("%Y-%m").to_string();
            let taxa_mes = por_mes.get(mes.as_str()).map(|(t, _)| *t);
            let fator_d = if prox > fim_data {
                D::from(1)
            } else if let Some((_, a)) = por_mes.get(prox_mes.as_str()) {
                (*a).clone()
            } else {
                // Avança até a próxima competência disponível até fim_data (como iterarNaTabela)
                por_mes
                    .range(prox_mes.as_str()..)
                    .next()
                    .map(|(_, (_, a))| (*a).clone())
                    .unwrap_or_else(|| D::from(1))
            };
            if primeiro.is_none() {
                primeiro = Some(fator_d.clone());
            }
            ultimo = fator_d.clone();
            let fator_str = fator_calculo(&fator_d);
            fatores_mapa.insert(mes.clone(), fator_str.clone());
            if !p.resumo {
                let mut item = json!({
                    "competencia": mes,
                    "taxa_percentual": taxa_mes,
                    "fator": fator_str,
                    "fator_exato": exato(&fator_d),
                });
                if tem_juros_calculados {
                    item["juros_percentual"] =
                        json!(juros_tl_mapa.get(&mes).map(String::as_str).unwrap_or("0"));
                }
                itens.push(item);
            }
            cursor = prox;
        }
        (primeiro.unwrap_or_else(|| D::from(1)), ultimo)
    } else {
        if !p.resumo && acumulados.len() > 1_200 {
            return Err(format!(
                "Série com {} registros excede o limite de 1.200 itens detalhados. Use resumo=true ou reduza o intervalo.",
                acumulados.len()
            ));
        }
        let primeiro = acumulados.first().unwrap().2.clone();
        let ultimo = acumulados.last().unwrap().2.clone();
        for (data, taxa, fat) in &acumulados {
            let chave = if spec.diario {
                data.clone()
            } else {
                data[..7].to_owned()
            };
            let fator_str = fator_calculo(fat);
            fatores_mapa.insert(chave.clone(), fator_str.clone());
            if !p.resumo {
                let chave_campo = if spec.diario { "data" } else { "competencia" };
                let mut item = json!({
                    chave_campo: chave,
                    "taxa_percentual": taxa,
                    "fator": fator_str,
                    "fator_exato": exato(fat),
                });
                if !spec.diario && tem_juros_calculados {
                    item["juros_percentual"] =
                        json!(juros_tl_mapa.get(&chave).map(String::as_str).unwrap_or("0"));
                }
                itens.push(item);
            }
        }
        (primeiro, ultimo)
    };

    let variacao_percentual = contexto((&primeiro_fator - D::from(1)) * D::from(100))
        .with_scale_round(6, RoundingMode::HalfUp)
        .normalized()
        .to_plain_string();

    let mut avisos = Vec::new();
    if p.indice == Indice::SelicFazenda && p.ignorar_negativos {
        avisos.push(
            "Em selic_fazenda, o PJe-Calc mantém taxas negativas no cálculo acumulado; ignorar_negativos foi desconsiderado.",
        );
    }
    if p.indice == Indice::TaxaLegal && !p.ignorar_negativos {
        avisos.push(
            "Em taxa_legal, o PJe-Calc ignora taxas diárias negativas conforme RepositorioDeJurosTaxaLegal.",
        );
    }
    let primeiro_registro = acumulados.first().unwrap().0.clone();
    let ultimo_registro = acumulados.last().unwrap().0.clone();
    if !spec.diario && &ultimo_registro[..7] < p.fim.as_str() {
        avisos.push(
            "O pacote de tabelas não possui índice publicado até o mês final solicitado; a acumulação terminou no último mês disponível.",
        );
    }

    let mut resposta = json!({
        "indice": spec.alias,
        "tabela": spec.tabela,
        "periodicidade": if spec.diario { "diaria" } else { "mensal" },
        "modo_acumulacao": if spec.soma { "soma" } else { "composto" },
        "regra": match p.regra {
            RegraAcumulacao::MesVencimento => "mes_vencimento",
            RegraAcumulacao::MesSubsequente => "mes_subsequente",
        },
        "ignorar_negativos_aplicado": ignorar_negativos,
        "inicio": p.inicio,
        "fim": p.fim,
        "primeiro_registro": primeiro_registro,
        "ultimo_registro": ultimo_registro,
        "quantidade_registros": acumulados.len(),
        "fator_total": fator_calculo(&primeiro_fator),
        "fator_total_exato": exato(&primeiro_fator),
        "fator_final": fator_calculo(&ultimo_fator),
        "variacao_percentual": variacao_percentual,
        "avisos": avisos,
        "combinacao": combinado_info,
        "escopo": "Acumulação de índice único ou combinado mensal no período do Real (desde 1994-07), sem conversão de moedas históricas. O campo fator (até 12 casas) pode ser usado diretamente em calcular e horas_extras.",
    });
    if !p.resumo {
        resposta["serie"] = Value::Array(itens);
        if !spec.diario {
            resposta["fatores"] = json!(fatores_mapa);
            if tem_juros_calculados {
                resposta["juros_percentuais"] = json!(juros_tl_mapa);
                if let Some(tl) = tl_inicio_usado {
                    resposta["taxa_legal_inicio"] = json!(tl);
                }
                if !juros_fases_resumo.is_empty() {
                    resposta["juros_fases"] = Value::Array(juros_fases_resumo);
                }
            }
        }
    }
    Ok(resposta)
}

pub fn calcular(p: &ConsultaIndices, bytes: &[u8]) -> Resultado<Value> {
    calcular_com_pacote(p, &Pacote::abrir(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acumula_composto_e_soma_com_negativos() {
        let serie = vec![
            ("2025-01-01".into(), "1".into()),
            ("2025-02-01".into(), "-0.5".into()),
            ("2025-03-01".into(), "2".into()),
        ];
        let comp = acumular_serie(&serie, false, false).unwrap();
        assert_eq!(exato(&comp[2].2), "1.02");
        assert_eq!(exato(&comp[1].2), "1.0149");
        assert_eq!(exato(&comp[0].2), "1.025049");

        let sem_neg = acumular_serie(&serie, false, true).unwrap();
        assert_eq!(exato(&sem_neg[1].2), "1.02");
        assert_eq!(exato(&sem_neg[0].2), "1.0302");

        let soma = acumular_serie(&serie, true, false).unwrap();
        assert_eq!(exato(&soma[2].2), "1.02");
        assert_eq!(exato(&soma[1].2), "1.015");
        assert_eq!(exato(&soma[0].2), "1.025");

        let soma_sem_neg = acumular_serie(&serie, true, true).unwrap();
        assert_eq!(exato(&soma_sem_neg[1].2), "1.02");
        assert_eq!(exato(&soma_sem_neg[0].2), "1.03");
    }

    #[test]
    fn consulta_pacote_trt8_e_regra_mes_subsequente() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let p = ConsultaIndices {
            indice: Indice::Ipcae,
            inicio: "2026-01".into(),
            fim: "2026-06".into(),
            combinar_com: None,
            a_partir_de: None,
            transicoes: Vec::new(),
            fases_juros: Vec::new(),
            data_ajuizamento: None,
            data_liquidacao: None,
            incluir_juros_taxa_legal: false,
            juros_taxa_legal_a_partir_de: None,
            regra: RegraAcumulacao::MesSubsequente,
            ignorar_negativos: false,
            resumo: false,
        };
        let r = calcular_com_pacote(&p, &pacote).unwrap();
        assert_eq!(r["quantidade_registros"], 6);
        assert_eq!(r["fatores"]["2026-06"], "1");
        assert_ne!(r["fatores"]["2026-01"], "1");

        // Combinação ADC 58 / OJ 111 SEEx/TRT4: IPCA-E pré-judicial + SELIC Receita Federal simples
        let adc58 = ConsultaIndices {
            indice: Indice::Ipcae,
            inicio: "2026-01".into(),
            fim: "2026-06".into(),
            combinar_com: Some(Indice::SelicFazenda),
            a_partir_de: Some("2026-04".into()),
            transicoes: Vec::new(),
            fases_juros: Vec::new(),
            data_ajuizamento: None,
            data_liquidacao: None,
            incluir_juros_taxa_legal: false,
            juros_taxa_legal_a_partir_de: None,
            regra: RegraAcumulacao::MesSubsequente,
            ignorar_negativos: false,
            resumo: false,
        };
        let rc = calcular_com_pacote(&adc58, &pacote).unwrap();
        assert_eq!(rc["combinacao"]["segundo_indice"], "selic_fazenda");
        assert_eq!(rc["fatores"]["2026-06"], "1");

        // 3 fases: ADC 58 + Lei 14.905/2024 (IPCA-E -> SELIC -> IPCA + Taxa Legal)
        let lei14905 = ConsultaIndices {
            indice: Indice::Ipcae,
            inicio: "2023-06".into(),
            fim: "2026-06".into(),
            combinar_com: None,
            a_partir_de: None,
            transicoes: vec![
                TransicaoIndice {
                    indice: Indice::SelicFazenda,
                    a_partir_de: "2024-03".into(),
                },
                TransicaoIndice {
                    indice: Indice::Ipca,
                    a_partir_de: "2024-09".into(),
                },
            ],
            fases_juros: Vec::new(),
            data_ajuizamento: None,
            data_liquidacao: None,
            incluir_juros_taxa_legal: true,
            juros_taxa_legal_a_partir_de: Some("2024-08-30".into()),
            regra: RegraAcumulacao::MesSubsequente,
            ignorar_negativos: false,
            resumo: false,
        };
        let rl = calcular_com_pacote(&lei14905, &pacote).unwrap();
        assert_eq!(rl["combinacao"]["fases"].as_array().unwrap().len(), 3);
        let j23 = rl["juros_percentuais"]["2023-06"]
            .as_str()
            .unwrap()
            .parse::<D>()
            .unwrap();
        let j25 = rl["juros_percentuais"]["2025-06"]
            .as_str()
            .unwrap()
            .parse::<D>()
            .unwrap();
        assert!(j23 > j25 && j25 > D::zero());
    }

    #[test]
    fn rejeita_pre_real_e_subsequente_em_diario() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let pre_real = ConsultaIndices {
            indice: Indice::Ipcae,
            inicio: "1994-06".into(),
            fim: "1994-08".into(),
            combinar_com: None,
            a_partir_de: None,
            transicoes: Vec::new(),
            fases_juros: Vec::new(),
            data_ajuizamento: None,
            data_liquidacao: None,
            incluir_juros_taxa_legal: false,
            juros_taxa_legal_a_partir_de: None,
            regra: RegraAcumulacao::MesVencimento,
            ignorar_negativos: false,
            resumo: true,
        };
        assert!(calcular_com_pacote(&pre_real, &pacote).is_err());

        let diario_sub = ConsultaIndices {
            indice: Indice::SelicDiaria,
            inicio: "2026-01-01".into(),
            fim: "2026-01-31".into(),
            combinar_com: None,
            a_partir_de: None,
            transicoes: Vec::new(),
            fases_juros: Vec::new(),
            data_ajuizamento: None,
            data_liquidacao: None,
            incluir_juros_taxa_legal: false,
            juros_taxa_legal_a_partir_de: None,
            regra: RegraAcumulacao::MesSubsequente,
            ignorar_negativos: false,
            resumo: true,
        };
        assert!(calcular_com_pacote(&diario_sub, &pacote).is_err());
    }

    #[test]
    fn fases_juros_lei_14905_padrao_1am_e_fazenda_publica() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();

        // 1. Regime 3 fases SEEx/TRT4 + Lei 14.905/2024 com juros independentes:
        // Pré-judicial TRD Simples -> Judicial até 29/08/2024 Sem Juros (SELIC) -> 30/08/2024+ Taxa Legal
        let p: ConsultaIndices = serde_json::from_value(json!({
            "indice": "ipcae",
            "inicio": "2023-06",
            "fim": "2026-06",
            "transicoes": [
                {"indice": "selic_fazenda", "a_partir_de": "2024-03"},
                {"indice": "ipca", "a_partir_de": "2024-09"}
            ],
            "data_ajuizamento": "2024-03-01",
            "data_liquidacao": "2026-06-30",
            "fases_juros": [
                {"juros": "trd_simples", "a_partir_de": "2023-06-01", "aplicar_pre_judicial": true},
                {"juros": "sem_juros", "a_partir_de": "2024-03-01", "aplicar_pre_judicial": false},
                {"juros": "taxa_legal", "a_partir_de": "2024-08-30", "aplicar_pre_judicial": false}
            ],
            "regra": "mes_subsequente"
        }))
        .unwrap();
        let r = calcular_com_pacote(&p, &pacote).unwrap();
        assert_eq!(r["juros_fases"].as_array().unwrap().len(), 3);
        let j_23: D = r["juros_percentuais"]["2023-06"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let j_25: D = r["juros_percentuais"]["2025-06"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(j_23 > j_25 && j_25 > D::zero());

        // 2. Juros 1% a.m. pelo método FRACAO oficial (PeriodoDeJuros.getMeses):
        // ajuizamento 2026-01-01 -> 2026-01-02 até 2026-04-01 = 30/31 + 2 + 1/30 = 3,001075%
        // ajuizamento 2025-12-31 -> 2026-01-01 até 2026-03-31 = 3 meses civis exatos = 3%
        let p_1am: ConsultaIndices = serde_json::from_value(json!({
            "indice": "ipcae",
            "inicio": "2025-12",
            "fim": "2026-04",
            "data_ajuizamento": "2026-01-01",
            "data_liquidacao": "2026-04-01",
            "fases_juros": [
                {"juros": "juros_padrao_1am", "a_partir_de": "2026-01-01", "aplicar_pre_judicial": false}
            ],
            "regra": "mes_subsequente"
        }))
        .unwrap();
        let r_1am = calcular_com_pacote(&p_1am, &pacote).unwrap();
        assert_eq!(r_1am["juros_percentuais"]["2025-12"], "3.001075");

        let p_1am_cheio: ConsultaIndices = serde_json::from_value(json!({
            "indice": "ipcae",
            "inicio": "2025-12",
            "fim": "2026-03",
            "data_ajuizamento": "2025-12-31",
            "data_liquidacao": "2026-03-31",
            "fases_juros": [
                {"juros": "juros_padrao_1am", "a_partir_de": "2025-12-31", "aplicar_pre_judicial": false}
            ],
            "regra": "mes_subsequente"
        }))
        .unwrap();
        let r_1am_cheio = calcular_com_pacote(&p_1am_cheio, &pacote).unwrap();
        assert_eq!(r_1am_cheio["juros_percentuais"]["2025-12"], "3");

        // 3. Fazenda Pública 0,5% a.m. pelo método FRACAO oficial:
        // ajuizamento 2026-01-01 -> início em 2026-01-02 até 2026-03-01 = 30/31 + 1 + 1/31 = 2 meses exatos -> 1%
        let p_faz: ConsultaIndices = serde_json::from_value(json!({
            "indice": "ipcae",
            "inicio": "2025-12",
            "fim": "2026-03",
            "data_ajuizamento": "2026-01-01",
            "data_liquidacao": "2026-03-01",
            "fases_juros": [
                {"juros": "fazenda_publica", "a_partir_de": "2026-01-01", "aplicar_pre_judicial": false}
            ],
            "regra": "mes_subsequente"
        }))
        .unwrap();
        let r_faz = calcular_com_pacote(&p_faz, &pacote).unwrap();
        assert_eq!(r_faz["juros_percentuais"]["2025-12"], "1");

        // 4. Transições com datas completas AAAA-MM-DD (inclusive duas transições no mesmo mês)
        let p_dt: ConsultaIndices = serde_json::from_value(json!({
            "indice": "ipcae",
            "inicio": "2024-06",
            "fim": "2024-12",
            "transicoes": [
                {"indice": "selic_fazenda", "a_partir_de": "2024-08-10"},
                {"indice": "ipca", "a_partir_de": "2024-08-30"}
            ],
            "regra": "mes_subsequente"
        }))
        .unwrap();
        assert!(calcular_com_pacote(&p_dt, &pacote).is_ok());
    }

    #[test]
    fn confrontar_periodo_de_juros_com_java_2160() {
        // Vetores gerados diretamente por br.jus.trt8.pjecalc.negocio.comum.PeriodoDeJuros (2.16.0)
        // com TipoDeQuantidadeDeJurosBaseEnum.FRACAO e TipoDeJurosEnum.SIMPLES
        let vetores = [
            ((2026, 2, 16), (2026, 12, 11), "1", "9.8191244240"),
            ((2026, 1, 1), (2026, 12, 31), "1", "12.0000000000"),
            ((2026, 2, 15), (2026, 2, 20), "1", "0.2142857143"),
            ((2026, 2, 15), (2026, 2, 15), "1", "0.0357142857"),
            ((2024, 3, 1), (2024, 8, 29), "0.5", "2.9677419355"),
            ((2024, 8, 30), (2024, 8, 31), "0.5", "0.0322580645"),
            ((2025, 1, 10), (2026, 6, 30), "1", "17.7096774194"),
        ];
        for ((y1, m1, d1), (y2, m2, d2), aliq_s, esperado) in vetores {
            let ini = NaiveDate::from_ymd_opt(y1, m1, d1).unwrap();
            let fim = NaiveDate::from_ymd_opt(y2, m2, d2).unwrap();
            let aliq: D = aliq_s.parse().unwrap();
            let taxa = contexto(&aliq * meses_fracao_pjecalc(ini, fim))
                .with_scale_round(10, RoundingMode::HalfUp)
                .to_plain_string();
            assert_eq!(taxa, esperado, "{ini}..={fim} @ {aliq_s}%");
        }
    }

    #[test]
    fn confrontar_acumulacao_com_java_2160() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let casos = [
            ("inpc_normal", Indice::Inpc, "2026-01", "2026-09", false),
            ("inpc_sem_neg", Indice::Inpc, "2026-01", "2026-09", true),
            (
                "selic_fazenda",
                Indice::SelicFazenda,
                "2026-01",
                "2026-09",
                false,
            ),
            (
                "selic_diaria",
                Indice::SelicDiaria,
                "2026-01-01",
                "2026-01-10",
                false,
            ),
            (
                "taxa_legal",
                Indice::TaxaLegal,
                "2026-01-01",
                "2026-01-10",
                true,
            ),
        ];
        let mut gerados = Vec::new();
        for (tag, indice, inicio, fim, ignorar_negativos) in casos {
            let r = calcular_com_pacote(
                &ConsultaIndices {
                    indice,
                    inicio: inicio.into(),
                    fim: fim.into(),
                    combinar_com: None,
                    a_partir_de: None,
                    transicoes: Vec::new(),
                    fases_juros: Vec::new(),
                    data_ajuizamento: None,
                    data_liquidacao: None,
                    incluir_juros_taxa_legal: false,
                    juros_taxa_legal_a_partir_de: None,
                    regra: RegraAcumulacao::MesVencimento,
                    ignorar_negativos,
                    resumo: false,
                },
                &pacote,
            )
            .unwrap();
            for item in r["serie"].as_array().unwrap() {
                let chave = item
                    .get("data")
                    .or_else(|| item.get("competencia"))
                    .unwrap()
                    .as_str()
                    .unwrap();
                let data_iso = if chave.len() == 7 {
                    format!("{chave}-01")
                } else {
                    chave.to_owned()
                };
                gerados.push(format!(
                    "{tag} {data_iso} {}",
                    item["fator_exato"].as_str().unwrap()
                ));
            }
        }
        let esperados: Vec<_> = include_str!("../tests/indices.txt").lines().collect();
        assert_eq!(gerados.len(), esperados.len());
        for (obtido, esperado) in gerados.iter().zip(esperados) {
            assert_eq!(obtido, esperado);
        }
    }
}
