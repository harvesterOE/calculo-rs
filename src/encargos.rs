//! Simulação de INSS (empregado + cota patronal por período: Simples Nacional, Desoneração da Folha,
//! salários pagos e SELIC/multa da Lei 11.941/2009) e IRPF (mensal, RRA art. 12-A da Lei 7.713/88,
//! tributação exclusiva do 13º salário e isenção adicional de aposentado >= 65 anos).
use crate::{
    motor::{Resultado, centavos, competencia, contexto, exato, positivo, reais},
    tabelas::{self, Pacote},
};
use bigdecimal::{BigDecimal as D, Zero};
use chrono::{Datelike, NaiveDate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn zero_str() -> String {
    "0".into()
}
fn vinte_str() -> String {
    "20".into()
}
fn tres_str() -> String {
    "3".into()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoAliquotaEmpregador {
    /// Alíquotas fixas em todo o cálculo (padrão).
    #[default]
    Fixa,
    /// Alíquotas variáveis por faixa de datas (Desoneração da Folha / CPRB, Lei 14.973/2024, FAP/RAT).
    PorPeriodo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PeriodoSimples {
    /// Início do enquadramento no Simples Nacional (AAAA-MM-DD ou AAAA-MM).
    pub inicio: String,
    /// Término do enquadramento no Simples Nacional (AAAA-MM-DD ou AAAA-MM).
    pub fim: String,
    /// Se verdadeiro, indica atividade do Anexo IV da LC 123/2006 (mantém cota patronal e RAT; não isenta no Simples).
    #[serde(default)]
    pub anexo_iv: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PeriodoAliquotaEmpregador {
    /// Início da vigência da alíquota (AAAA-MM-DD ou AAAA-MM).
    pub inicio: String,
    /// Término da vigência da alíquota (AAAA-MM-DD ou AAAA-MM).
    pub fim: String,
    /// Alíquota Empresa (%) no período (ex.: "0" na desoneração plena Lei 12.546; "5"/"10"/"15" na Lei 14.973/2024; "20" normal).
    pub empresa: String,
    /// Alíquota SAT/RAT ajustada pelo FAP (%) no período (ex.: "2" ou "3").
    #[serde(default = "zero_str")]
    pub rat: String,
    /// Alíquota de Terceiros / Sistema S (%) no período (ex.: "5.8").
    #[serde(default = "zero_str")]
    pub terceiros: String,
    /// Descrição opcional (ex.: "Desoneração CPRB", "Reoneração 2025 - Lei 14.973/2024").
    #[serde(default)]
    pub descricao: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompetenciaInssPatronal {
    /// Competência AAAA-MM.
    pub competencia: String,
    /// Base de incidência das verbas deferidas na competência (salários devidos).
    #[serde(default = "zero_str")]
    pub base_salarios_devidos: String,
    /// Base opcional de salários pagos sem recolhimento previdenciário (ex.: vínculo reconhecido / pagamento por fora).
    #[serde(default = "zero_str")]
    pub base_salarios_pagos: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigInssPatronal {
    /// Modalidade de alíquota do empregador: fixa (padrão) ou por_periodo (Desoneração/CPRB/FAP).
    #[serde(default)]
    pub tipo: TipoAliquotaEmpregador,
    /// Alíquota Empresa fixa ou padrão fora das faixas (%). Padrão "20".
    #[serde(default = "vinte_str")]
    pub aliquota_empresa: String,
    /// Alíquota SAT/RAT fixa ou padrão fora das faixas (%). Padrão "3".
    #[serde(default = "tres_str")]
    pub aliquota_rat: String,
    /// Alíquota Terceiros fixa ou padrão fora das faixas (%). Padrão "0".
    #[serde(default = "zero_str")]
    pub aliquota_terceiros: String,
    /// Períodos em que a reclamada foi optante pelo Simples Nacional (zera Empresa, RAT e Terceiros, salvo Anexo IV).
    #[serde(default)]
    pub periodos_simples: Vec<PeriodoSimples>,
    /// Faixas de alíquotas do empregador por período (Desoneração da Folha, Lei 14.973/2024, variação de RAT/FAP).
    #[serde(default)]
    pub aliquotas_por_periodos: Vec<PeriodoAliquotaEmpregador>,
    /// Se verdadeiro, apura INSS sobre salários pagos (segurado + patronal) quando `base_salarios_pagos > 0`.
    #[serde(default)]
    pub apurar_sobre_salarios_pagos: bool,
    /// Se verdadeiro, apura juros SELIC previdenciários (`TBJUROSSELICINSS`, fato gerador Lei 11.941/2009 / Súmula 368 V TST).
    #[serde(default)]
    pub aplicar_lei_11941: bool,
    /// Se verdadeiro (junto com `aplicar_lei_11941`), aplica multa moratória diária de 0,33%/dia até o teto de 20% (`TBTAXAMULTAINSS`).
    #[serde(default)]
    pub aplicar_multa_lei_11941: bool,
    /// Data de liquidação/atualização (AAAA-MM-DD) usada para SELIC e multa previdenciária.
    #[serde(default)]
    pub data_liquidacao: Option<String>,
}

impl Default for ConfigInssPatronal {
    fn default() -> Self {
        Self {
            tipo: TipoAliquotaEmpregador::Fixa,
            aliquota_empresa: "20".into(),
            aliquota_rat: "3".into(),
            aliquota_terceiros: "0".into(),
            periodos_simples: Vec::new(),
            aliquotas_por_periodos: Vec::new(),
            apurar_sobre_salarios_pagos: false,
            aplicar_lei_11941: false,
            aplicar_multa_lei_11941: false,
            data_liquidacao: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ResumoInssPatronal {
    pub devido_empresa: D,
    pub devido_rat: D,
    pub devido_terceiros: D,
    pub pagos_segurado: D,
    pub pagos_empresa: D,
    pub pagos_rat: D,
    pub pagos_terceiros: D,
    pub juros_selic: D,
    pub multa_previdenciaria: D,
    pub ocorrencias: Vec<Value>,
}

impl ResumoInssPatronal {
    pub fn total_patronal_nominal(&self) -> D {
        &self.devido_empresa
            + &self.devido_rat
            + &self.devido_terceiros
            + &self.pagos_empresa
            + &self.pagos_rat
            + &self.pagos_terceiros
    }

    pub fn total_salarios_pagos(&self) -> D {
        &self.pagos_segurado + &self.pagos_empresa + &self.pagos_rat + &self.pagos_terceiros
    }

    pub fn total_patronal_com_encargos(&self) -> D {
        self.total_patronal_nominal()
            + &self.pagos_segurado
            + &self.juros_selic
            + &self.multa_previdenciaria
    }

    pub fn to_json(&self) -> Value {
        json!({
            "devido_empresa": reais(&self.devido_empresa),
            "devido_rat": reais(&self.devido_rat),
            "devido_terceiros": reais(&self.devido_terceiros),
            "devido_total_patronal": reais(&(&self.devido_empresa + &self.devido_rat + &self.devido_terceiros)),
            "salarios_pagos": {
                "segurado": reais(&self.pagos_segurado),
                "empresa": reais(&self.pagos_empresa),
                "rat": reais(&self.pagos_rat),
                "terceiros": reais(&self.pagos_terceiros),
                "total": reais(&self.total_salarios_pagos()),
            },
            "juros_selic_lei_11941": reais(&self.juros_selic),
            "multa_lei_11941": reais(&self.multa_previdenciaria),
            "total_patronal_nominal": reais(&self.total_patronal_nominal()),
            "total_reclamado_inss": reais(&self.total_patronal_com_encargos()),
            "ocorrencias": self.ocorrencias,
        })
    }
}

/// Gera a escada oficial da reoneração gradual da folha (Lei 14.973/2024: 5% em 2025, 10% em 2026,
/// 15% em 2027 e 20% a partir de 2028), preservando RAT e Terceiros informados.
pub fn preset_reoneracao_lei_14973(rat: &str, terceiros: &str) -> Vec<PeriodoAliquotaEmpregador> {
    vec![
        PeriodoAliquotaEmpregador {
            inicio: "2025-01-01".into(),
            fim: "2025-12-31".into(),
            empresa: "5".into(),
            rat: rat.to_owned(),
            terceiros: terceiros.to_owned(),
            descricao: Some("Reoneração 2025 (Lei 14.973/2024 — 5%)".into()),
        },
        PeriodoAliquotaEmpregador {
            inicio: "2026-01-01".into(),
            fim: "2026-12-31".into(),
            empresa: "10".into(),
            rat: rat.to_owned(),
            terceiros: terceiros.to_owned(),
            descricao: Some("Reoneração 2026 (Lei 14.973/2024 — 10%)".into()),
        },
        PeriodoAliquotaEmpregador {
            inicio: "2027-01-01".into(),
            fim: "2027-12-31".into(),
            empresa: "15".into(),
            rat: rat.to_owned(),
            terceiros: terceiros.to_owned(),
            descricao: Some("Reoneração 2027 (Lei 14.973/2024 — 15%)".into()),
        },
        PeriodoAliquotaEmpregador {
            inicio: "2028-01-01".into(),
            fim: "2099-12-31".into(),
            empresa: "20".into(),
            rat: rat.to_owned(),
            terceiros: terceiros.to_owned(),
            descricao: Some("Alíquota plena 2028+ (20%)".into()),
        },
    ]
}

fn normalizar_comp_limite(s: &str, fim: bool) -> Resultado<String> {
    let t = s.trim();
    if t.len() == 7 {
        competencia(t)?;
        return Ok(t.to_owned());
    }
    if t.len() == 10 {
        let _ = NaiveDate::parse_from_str(t, "%Y-%m-%d")
            .map_err(|_| format!("Data inválida no período previdenciário: {t}"))?;
        let comp = &t[..7];
        competencia(comp)?;
        let _ = fim;
        return Ok(comp.to_owned());
    }
    Err(format!(
        "Período previdenciário inválido '{t}': use AAAA-MM-DD ou AAAA-MM"
    ))
}

fn competencia_no_intervalo(comp: &str, inicio: &str, fim: &str) -> Resultado<bool> {
    let ini = normalizar_comp_limite(inicio, false)?;
    let end = normalizar_comp_limite(fim, true)?;
    if end < ini {
        return Err(format!(
            "Período previdenciário inválido: término ({fim}) anterior ao início ({inicio})"
        ));
    }
    Ok(comp >= ini.as_str() && comp <= end.as_str())
}

/// Resolve as alíquotas efetivas (Empresa, RAT, Terceiros, rótulo do regime) de uma competência.
pub fn resolver_aliquotas_competencia(
    cfg: &ConfigInssPatronal,
    comp: &str,
) -> Resultado<(D, D, D, &'static str)> {
    competencia(comp)?;
    for ps in &cfg.periodos_simples {
        if competencia_no_intervalo(comp, &ps.inicio, &ps.fim)? {
            if !ps.anexo_iv {
                return Ok((D::zero(), D::zero(), D::zero(), "simples_nacional"));
            }
            // Anexo IV da LC 123/2006 mantém Empresa + RAT e isenta apenas Terceiros.
            let emp = positivo(&cfg.aliquota_empresa, "aliquota_empresa")?;
            let rat = positivo(&cfg.aliquota_rat, "aliquota_rat")?;
            return Ok((emp, rat, D::zero(), "simples_anexo_iv"));
        }
    }
    if cfg.tipo == TipoAliquotaEmpregador::PorPeriodo {
        for faixa in &cfg.aliquotas_por_periodos {
            if competencia_no_intervalo(comp, &faixa.inicio, &faixa.fim)? {
                let emp = positivo(&faixa.empresa, "aliquota_empresa")?;
                let rat = positivo(&faixa.rat, "aliquota_rat")?;
                let ter = positivo(&faixa.terceiros, "aliquota_terceiros")?;
                let rotulo = if emp.is_zero() {
                    "desoneracao_plena"
                } else if emp < 20 {
                    "desoneracao_parcial"
                } else {
                    "por_periodo"
                };
                return Ok((emp, rat, ter, rotulo));
            }
        }
    }
    let emp = positivo(&cfg.aliquota_empresa, "aliquota_empresa")?;
    let rat = positivo(&cfg.aliquota_rat, "aliquota_rat")?;
    let ter = positivo(&cfg.aliquota_terceiros, "aliquota_terceiros")?;
    Ok((emp, rat, ter, "fixa"))
}

fn vencimento_inss(comp: &str) -> Resultado<NaiveDate> {
    let ano: i32 = comp[..4].parse().map_err(|_| "Ano inválido")?;
    let mes: u32 = comp[5..7].parse().map_err(|_| "Mês inválido")?;
    let (v_ano, v_mes) = if mes == 12 {
        (ano + 1, 1)
    } else {
        (ano, mes + 1)
    };
    NaiveDate::from_ymd_opt(v_ano, v_mes, 20)
        .ok_or_else(|| "Data de vencimento previdenciário inválida".into())
}

fn calcular_selic_e_multa_inss(
    comp: &str,
    data_liq: NaiveDate,
    aplicar_multa: bool,
    pacote: &Pacote,
) -> Resultado<(D, D)> {
    // Lei 11.941/2009 (MP 449/2008): fato gerador na prestação de serviços a partir de 03/2009 (Súmula 368 V TST).
    if comp < "2009-03" {
        return Ok((D::zero(), D::zero()));
    }
    let venc = vencimento_inss(comp)?;
    if data_liq <= venc {
        return Ok((D::zero(), D::zero()));
    }

    // SELIC previdenciária (TBJUROSSELICINSS): soma das taxas mensais de `comp` até 2 meses antes
    // do mês de liquidação + 1% no mês do pagamento (art. 61 § 3º / art. 5º § 3º Lei 9.430/1996).
    let comp_liq_ym = (data_liq.year(), data_liq.month());
    let venc_ym = (venc.year(), venc.month());
    let taxa_selic = if comp_liq_ym <= venc_ym {
        D::zero()
    } else {
        let mut total_pct = D::from(1); // 1% no mês do pagamento
        let (lim_ano, lim_mes) = match data_liq.month() {
            1 => (data_liq.year() - 1, 11),
            2 => (data_liq.year() - 1, 12),
            m => (data_liq.year(), m - 2),
        };
        let inicio_iso = format!("{comp}-01");
        let fim_iso = format!("{lim_ano:04}-{lim_mes:02}-01");
        if fim_iso >= inicio_iso
            && let Ok(serie) = pacote.serie(
                "TBJUROSSELICINSS",
                "DDTCOMPETENCIA",
                "RVLTAXASELIC",
                &inicio_iso,
                &fim_iso,
            )
        {
            for (_, v) in serie {
                if let Ok(taxa) = positivo(&v, "selic_inss") {
                    total_pct += taxa;
                }
            }
        }
        total_pct
    };

    let taxa_multa = if aplicar_multa {
        let dias = (data_liq - venc).num_days().max(0);
        // Consulta TBTAXAMULTAINSS na competência (padrão pós-12/2008: 0,33%/dia com teto de 20%)
        let (taxa_dia, teto) = match pacote.consultar(Some("multa_inss"), Some(comp)) {
            Ok(resp) => {
                let reg = resp["registros"]
                    .as_array()
                    .and_then(|a| a.iter().find(|r| r["STPMULTA"] == "U").or(a.first()));
                let td = reg
                    .and_then(|r| r["RVLTAXA"].as_str())
                    .and_then(|s| positivo(s, "multa_dia").ok())
                    .unwrap_or_else(|| D::new(33.into(), 2));
                let tt = reg
                    .and_then(|r| r["RVLTETOTAXADIARIA"].as_str())
                    .and_then(|s| positivo(s, "teto_multa").ok())
                    .unwrap_or_else(|| D::from(20));
                (td, tt)
            }
            Err(_) => (D::new(33.into(), 2), D::from(20)),
        };
        contexto(taxa_dia * D::from(dias)).min(teto)
    } else {
        D::zero()
    };

    Ok((taxa_selic, taxa_multa))
}

/// Apura INSS patronal competência a competência, respeitando Simples Nacional, Desoneração da Folha,
/// faixas por período, salários pagos (opcional) e juros SELIC + multa (Lei 11.941/2009).
pub fn apurar_inss_patronal_por_competencias(
    cfg: &ConfigInssPatronal,
    itens: &[CompetenciaInssPatronal],
    pacote: &Pacote,
) -> Resultado<ResumoInssPatronal> {
    let data_liq_opt = match cfg.data_liquidacao.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => Some(
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|_| format!("data_liquidacao inválida para INSS: {s} (use AAAA-MM-DD)"))?,
        ),
        _ => None,
    };

    let mut res = ResumoInssPatronal::default();
    for item in itens {
        competencia(&item.competencia)?;
        let base_dev = dinheiro(&item.base_salarios_devidos, "base_salarios_devidos")?;
        let base_pag = dinheiro(&item.base_salarios_pagos, "base_salarios_pagos")?;
        let (aliq_emp, aliq_rat, aliq_ter, regime) =
            resolver_aliquotas_competencia(cfg, &item.competencia)?;

        let cem = D::from(100);
        let dev_emp = centavos(&contexto(&base_dev * &aliq_emp / &cem));
        let dev_rat = centavos(&contexto(&base_dev * &aliq_rat / &cem));
        let dev_ter = centavos(&contexto(&base_dev * &aliq_ter / &cem));

        let (pag_seg, pag_emp, pag_rat, pag_ter) =
            if cfg.apurar_sobre_salarios_pagos && !base_pag.is_zero() {
                let seg = match registro(pacote, "inss", &item.competencia) {
                    Ok(tab) => calcular_inss(&base_pag, &item.competencia, &tab)?.0,
                    Err(_) => D::zero(),
                };
                (
                    seg,
                    centavos(&contexto(&base_pag * &aliq_emp / &cem)),
                    centavos(&contexto(&base_pag * &aliq_rat / &cem)),
                    centavos(&contexto(&base_pag * &aliq_ter / &cem)),
                )
            } else {
                (D::zero(), D::zero(), D::zero(), D::zero())
            };

        let subtotal_mes =
            &dev_emp + &dev_rat + &dev_ter + &pag_seg + &pag_emp + &pag_rat + &pag_ter;
        let (taxa_selic, taxa_multa) = if cfg.aplicar_lei_11941 && !subtotal_mes.is_zero() {
            if let Some(dliq) = data_liq_opt {
                calcular_selic_e_multa_inss(
                    &item.competencia,
                    dliq,
                    cfg.aplicar_multa_lei_11941,
                    pacote,
                )?
            } else {
                (D::zero(), D::zero())
            }
        } else {
            (D::zero(), D::zero())
        };
        let juros_mes = centavos(&contexto(&subtotal_mes * &taxa_selic / &cem));
        let multa_mes = centavos(&contexto(&subtotal_mes * &taxa_multa / &cem));

        res.devido_empresa += &dev_emp;
        res.devido_rat += &dev_rat;
        res.devido_terceiros += &dev_ter;
        res.pagos_segurado += &pag_seg;
        res.pagos_empresa += &pag_emp;
        res.pagos_rat += &pag_rat;
        res.pagos_terceiros += &pag_ter;
        res.juros_selic += &juros_mes;
        res.multa_previdenciaria += &multa_mes;

        res.ocorrencias.push(json!({
            "competencia": item.competencia,
            "regime": regime,
            "base_salarios_devidos": reais(&base_dev),
            "base_salarios_pagos": reais(&base_pag),
            "aliquota_empresa": exato(&aliq_emp),
            "aliquota_rat": exato(&aliq_rat),
            "aliquota_terceiros": exato(&aliq_ter),
            "devido_empresa": reais(&dev_emp),
            "devido_rat": reais(&dev_rat),
            "devido_terceiros": reais(&dev_ter),
            "pagos_segurado": reais(&pag_seg),
            "pagos_empresa": reais(&pag_emp),
            "pagos_rat": reais(&pag_rat),
            "pagos_terceiros": reais(&pag_ter),
            "taxa_selic_pct": exato(&taxa_selic),
            "taxa_multa_pct": exato(&taxa_multa),
            "juros_selic": reais(&juros_mes),
            "multa_previdenciaria": reais(&multa_mes),
            "total_mes": reais(&(&subtotal_mes + &juros_mes + &multa_mes)),
        }));
    }

    Ok(res)
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Encargos {
    /// Mês AAAA-MM. Em RRA, informe a competência da tabela de IRPF da data do pagamento/liquidação (OJ 14 SEEx/TRT4).
    pub competencia: String,
    /// Remuneração sujeita ao INSS do empregado na competência, antes de limitar ao teto. Em RRA puro, informe "0".
    pub base_inss: String,
    /// Opcional: salário já pago/recolhido ao INSS na mesma competência (Histórico Salarial). Quando informado, apura a diferença INSS(pago + devido) - INSS(pago) respeitando o teto do RGPS (Súmula 368, III, TST).
    #[serde(default)]
    pub salario_pago_inss: Option<String>,
    /// Soma das verbas tributáveis sujeitas ao IR (do mês ou acumuladas em RRA), SEM juros de mora (OJ 400 SDI-1 TST / Tema 808 STF).
    pub bruto_irpf: String,
    /// Juros de mora informados em separado (opcional). Excluídos da base do IRPF por padrão (OJ 400 SDI-1 TST e Tema 808 STF).
    pub juros_mora: Option<String>,
    /// Se verdadeiro, força a inclusão de juros_mora na base do IRPF (contraria a OJ 400 SDI-1 TST; use só se houver coisa julgada).
    #[serde(default)]
    pub incluir_juros_no_irpf: bool,
    /// Se verdadeiro, usa a contribuição de INSS calculada acima como dedução do IR.
    pub deduzir_inss: bool,
    /// Quantidade de dependentes para dedução automática pela tabela de IRPF da competência. Padrão 0.
    #[serde(default)]
    pub dependentes: u16,
    /// Se verdadeiro, aplica a parcela adicional de isenção para aposentado/pensionista com 65 anos ou mais (`RVLDEDUCAOAPOSENTADOMEIACINCO` × meses_rra).
    #[serde(default)]
    pub aposentado_maior_65: bool,
    /// Demais deduções admitidas em reais (ex.: INSS acumulado em RRA, pensão, previdência privada).
    pub outras_deducoes: Option<String>,
    /// Quantidade de meses (1 a 600) para tributação RRA (Rendimentos Recebidos Acumuladamente). Omita ou use 1 para IRPF mensal.
    pub meses_rra: Option<u32>,
    /// Opcional: valor bruto do 13º salário para apuração de IRPF em tributação exclusiva na fonte (separado do RRA).
    #[serde(default)]
    pub bruto_decimo_terceiro: Option<String>,
    /// Opcional: contribuição previdenciária incidente sobre o 13º salário (dedutível na tributação exclusiva do 13º).
    #[serde(default)]
    pub inss_decimo_terceiro: Option<String>,
    /// Opcional: configuração de INSS patronal (Simples Nacional, Desoneração da Folha/CPRB por período, salários pagos e SELIC/multa Lei 11.941/2009).
    #[serde(default)]
    pub patronal: Option<ConfigInssPatronal>,
    /// Opcional: lista de competências e bases para apuração do INSS patronal por período (se omitida com `patronal` presente, usa a própria competência e `base_inss`).
    #[serde(default)]
    pub competencias_patronal: Vec<CompetenciaInssPatronal>,
}

struct Faixa {
    final_: Option<D>,
    aliquota: D,
    deducao: D,
    inicio: D,
}
fn faixas(r: &Value, id: &str) -> Resultado<Vec<Faixa>> {
    let mut saida = Vec::new();
    for ((fim, aliquota, deducao), ordem) in tabelas::faixas_do_registro(r, id)?
        .into_iter()
        .zip(["UM", "DOIS", "TRES", "QUATRO", "CINCO"])
    {
        let inicio = campo(r, &format!("RVLINICIALFAIXA{ordem}"))?;
        saida.push(Faixa {
            final_: if fim.is_empty() {
                None
            } else {
                Some(positivo(&fim, "limite")?)
            },
            aliquota: positivo(&aliquota, "aliquota")?,
            deducao: positivo(&deducao, "deducao")?,
            inicio,
        });
    }
    if saida.is_empty() {
        return Err(format!("Sem faixas para {id}"));
    }
    Ok(saida)
}
fn campo(r: &Value, nome: &str) -> Resultado<D> {
    positivo(
        r[nome]
            .as_str()
            .ok_or_else(|| format!("Tabela sem {nome}"))?,
        nome,
    )
}
fn registro(pacote: &Pacote, nome: &str, mes: &str) -> Resultado<Value> {
    let mut dados = pacote.consultar(Some(nome), Some(mes))?;
    if dados["quantidade"] != 1 {
        return Err(format!(
            "É necessário um registro de {nome} para {mes}. Confira as tabelas."
        ));
    }
    Ok(dados["registros"][0].take())
}
fn faixa<'a>(f: &'a [Faixa], base: &D, fator_meses: &D) -> Resultado<&'a Faixa> {
    f.iter()
        .find(|i| {
            i.final_
                .as_ref()
                .is_none_or(|fim| base <= &contexto(fim * fator_meses))
        })
        .ok_or_else(|| "Faixa não encontrada".to_owned())
}
fn dinheiro(s: &str, campo: &str) -> Resultado<D> {
    let n = positivo(s, campo)?;
    if centavos(&n) != n {
        return Err(format!("{campo}: use centavos inteiros"));
    }
    Ok(n)
}

fn calcular_inss(base: &D, mes: &str, r: &Value) -> Resultado<(D, Value)> {
    let f = faixas(r, "inss")?;
    let teto = campo(r, "RVLTETOBENEFICIO")?;
    let maximo = campo(r, "RVLTETOMAXIMO")?;
    if teto.is_zero() || maximo.is_zero() {
        return Err("Teto de INSS ausente ou nulo".into());
    }
    let limitada = base.min(&teto);
    let progressivo = mes >= "2020-03";
    let mut passos = Vec::new();
    let valor = if base >= &teto {
        maximo.clone()
    } else if !progressivo || f[0].final_.as_ref().is_some_and(|l| base <= l) {
        let taxa = &faixa(&f, base, &D::from(1))?.aliquota;
        passos.push(json!({"base":exato(base),"percentual":exato(taxa)}));
        base * taxa / 100
    } else {
        let mut total = D::zero();
        for item in &f {
            if base < &item.inicio {
                break;
            }
            let fim = item.final_.as_ref().map_or(base, |v| base.min(v));
            // FaixaPrevidenciaria subtrai (início - 0,01), inclusive na primeira faixa cheia.
            let parcela = fim - &item.inicio + D::new(1.into(), 2);
            let contribuicao: D = &parcela * &item.aliquota / 100;
            total += &contribuicao;
            passos.push(json!({"base":exato(&parcela),"percentual":exato(&item.aliquota),"contribuicao":exato(&contribuicao)}));
            if fim == base {
                break;
            }
        }
        total
    };
    let resultado = centavos(&valor.min(maximo));
    Ok((
        resultado.clone(),
        json!({"base":reais(limitada),"teto_aplicado":base>=&teto,
        "progressivo":progressivo,"parcelas":passos,"contribuicao":reais(&resultado)}),
    ))
}

#[allow(clippy::too_many_arguments)]
fn calcular_bloco_irpf(
    competencia_str: &str,
    bruto: &D,
    deducoes_base: &D,
    dependentes: u16,
    aposentado_maior_65: bool,
    meses: u32,
    ir: &Value,
) -> Resultado<(D, Value)> {
    let fator = D::from(meses);
    let deducao_por_dependente = if ir["RVLDEDUCAOPORDEPENDENTE"].is_null() {
        D::zero()
    } else {
        campo(ir, "RVLDEDUCAOPORDEPENDENTE")?
    };
    // MaquinaDeCalculoDeIrpf multiplica a dedução por dependente pela quantidade de dependentes (não por meses_rra).
    let deducao_dependentes = contexto(&deducao_por_dependente * D::from(dependentes));

    // MaquinaDeCalculoDeIrpf multiplica a dedução de aposentado >= 65 anos por qtdMesesRendimentoTributaveis.
    let deducao_aposentado_65 =
        if aposentado_maior_65 && !ir["RVLDEDUCAOAPOSENTADOMEIACINCO"].is_null() {
            contexto(campo(ir, "RVLDEDUCAOAPOSENTADOMEIACINCO")? * &fator)
        } else {
            D::zero()
        };

    let deducoes = deducoes_base + &deducao_dependentes + &deducao_aposentado_65;
    let f = faixas(ir, "irpf")?;
    let simples_mensal = if competencia_str >= "2025-01" {
        centavos(
            &(f[0]
                .final_
                .as_ref()
                .ok_or("Primeira faixa de IRPF sem limite")?
                / 4),
        )
    } else {
        D::zero()
    };
    // OcorrenciaDeIrpf.atualizarValoresDaTabela multiplica desconto simplificado e redutores por quantidadeCompetencias.
    let simples = contexto(&simples_mensal * &fator);
    let abatimento = deducoes.clone().max(simples.clone());
    let base = (bruto - &abatimento).max(D::zero());
    let item = faixa(&f, &base, &fator)?;
    let deducao_faixa = contexto(&item.deducao * &fator);
    let antes: D =
        (contexto(&base * &item.aliquota / D::from(100)) - &deducao_faixa).max(D::zero());
    let mut reducao = D::zero();
    if !ir["RVLTETOFAIXAISENCAO"].is_null() {
        let isencao = contexto(campo(ir, "RVLTETOFAIXAISENCAO")? * &fator);
        let limite = contexto(campo(ir, "RVLTETOFAIXAREDUCAO")? * &fator);
        let parcela = contexto(campo(ir, "RVLPARCELAFAIXAREDUCAO")? * &fator);
        if item.inicio.is_zero() || bruto <= &isencao {
            reducao = antes.clone()
        } else if bruto < &limite {
            let fator_red = contexto(&parcela / &limite);
            reducao = (&parcela - contexto(fator_red * bruto))
                .max(D::zero())
                .min(antes.clone());
        }
    } else if competencia_str >= "2026-01" {
        return Err("Registro de IRPF sem os campos de redução para o período".into());
    }
    let devido = centavos(&(&antes - &reducao).max(D::zero()));
    let bloco = json!({
        "bruto": reais(bruto),
        "dependentes": dependentes,
        "deducao_dependentes": reais(&deducao_dependentes),
        "aposentado_maior_65": aposentado_maior_65,
        "deducao_aposentado_65": reais(&deducao_aposentado_65),
        "deducoes": reais(&deducoes),
        "simplificado": reais(&simples),
        "abatimento": reais(&abatimento),
        "base": reais(&base),
        "aliquota": exato(&item.aliquota),
        "deducao_faixa": reais(&deducao_faixa),
        "antes_da_reducao": exato(&antes),
        "reducao": reais(&reducao),
        "devido": reais(&devido),
    });
    Ok((devido, bloco))
}

fn simular(p: &Encargos, inss: &Value, ir: &Value) -> Resultado<Value> {
    let meses = p.meses_rra.unwrap_or(1);
    if !(1..=600).contains(&meses) {
        return Err("meses_rra: informe um inteiro de 1 a 600".into());
    }
    if p.dependentes > 100 {
        return Err("dependentes: informe no máximo 100".into());
    }
    let base_devida_inss = dinheiro(&p.base_inss, "base_inss")?;
    let salario_pago = dinheiro(
        p.salario_pago_inss.as_deref().unwrap_or("0"),
        "salario_pago_inss",
    )?;
    let (contribuicao, previdencia) = if salario_pago.is_zero() {
        calcular_inss(&base_devida_inss, &p.competencia, inss)?
    } else {
        let base_total = &salario_pago + &base_devida_inss;
        let (inss_total, mut prev_tot) = calcular_inss(&base_total, &p.competencia, inss)?;
        let (inss_pago, _) = calcular_inss(&salario_pago, &p.competencia, inss)?;
        let diferenca = (&inss_total - &inss_pago).max(D::zero());
        if let Some(obj) = prev_tot.as_object_mut() {
            obj.insert("salario_pago".into(), json!(reais(&salario_pago)));
            obj.insert("base_devida".into(), json!(reais(&base_devida_inss)));
            obj.insert("inss_sobre_salario_pago".into(), json!(reais(&inss_pago)));
            obj.insert("inss_sobre_base_total".into(), json!(reais(&inss_total)));
            obj.insert("contribuicao".into(), json!(reais(&diferenca)));
        }
        (diferenca, prev_tot)
    };
    let bruto_verbas = dinheiro(&p.bruto_irpf, "bruto_irpf")?;
    let juros = dinheiro(p.juros_mora.as_deref().unwrap_or("0"), "juros_mora")?;
    let mut avisos = Vec::new();
    let bruto = if p.incluir_juros_no_irpf && !juros.is_zero() {
        avisos.push("Juros de mora incluídos na base do IRPF por opção explícita. Atenção: contraria a OJ 400 SDI-1 TST e o Tema 808 STF.");
        &bruto_verbas + &juros
    } else {
        bruto_verbas.clone()
    };
    let mut deducoes_base = dinheiro(
        p.outras_deducoes.as_deref().unwrap_or("0"),
        "outras_deducoes",
    )?;
    if p.deduzir_inss {
        deducoes_base += contribuicao;
    }

    let (devido_principal, mut irpf_json) = calcular_bloco_irpf(
        &p.competencia,
        &bruto,
        &deducoes_base,
        p.dependentes,
        p.aposentado_maior_65,
        meses,
        ir,
    )?;
    let modo = if meses > 1 { "rra" } else { "mensal" };
    if let Some(obj) = irpf_json.as_object_mut() {
        obj.insert("modo".into(), json!(modo));
        obj.insert("meses_rra".into(), json!(meses));
        obj.insert(
            "juros_excluidos_oj_400".into(),
            json!(reais(&if p.incluir_juros_no_irpf {
                D::zero()
            } else {
                juros
            })),
        );
    }

    let mut resp = json!({
        "competencia": p.competencia,
        "moeda": "BRL",
        "inss": previdencia,
        "irpf": irpf_json,
        "avisos": avisos,
        "escopo": "INSS (segurado pela Súmula 368 III TST e opcionalmente patronal por período com Simples Nacional, Desoneração/CPRB, salários pagos e SELIC/multa da Lei 11.941/2009) e IRPF mensal, RRA (art. 12-A da Lei 7.713/88, OJ 14 SEEx/TRT4, sem juros OJ 400 SDI-1 TST), tributação exclusiva do 13º salário e isenção adicional de aposentado >= 65 anos."
    });

    if let Some(bruto_13_str) = p
        .bruto_decimo_terceiro
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let bruto_13 = dinheiro(bruto_13_str, "bruto_decimo_terceiro")?;
        let inss_13 = dinheiro(
            p.inss_decimo_terceiro.as_deref().unwrap_or("0"),
            "inss_decimo_terceiro",
        )?;
        let (devido_13, bloco_13) = calcular_bloco_irpf(
            &p.competencia,
            &bruto_13,
            &inss_13,
            p.dependentes,
            p.aposentado_maior_65,
            1,
            ir,
        )?;
        resp["irpf_decimo_terceiro_exclusivo"] = bloco_13;
        resp["total_irpf_com_decimo_terceiro"] = json!(reais(&(&devido_principal + &devido_13)));
    }

    Ok(resp)
}

pub fn calcular_com_pacote(p: &Encargos, pacote: &Pacote) -> Resultado<Value> {
    competencia(&p.competencia)?;
    let inss = registro(pacote, "inss", &p.competencia)?;
    let ir = registro(pacote, "irpf", &p.competencia)?;
    let mut resp = simular(p, &inss, &ir)?;
    if let Some(cfg_pat) = &p.patronal {
        let itens = if p.competencias_patronal.is_empty() {
            vec![CompetenciaInssPatronal {
                competencia: p.competencia.clone(),
                base_salarios_devidos: p.base_inss.clone(),
                base_salarios_pagos: p.salario_pago_inss.clone().unwrap_or_else(|| "0".into()),
            }]
        } else {
            p.competencias_patronal.clone()
        };
        let resumo_pat = apurar_inss_patronal_por_competencias(cfg_pat, &itens, pacote)?;
        resp["inss_patronal"] = resumo_pat.to_json();
    }
    Ok(resp)
}

pub fn calcular(p: &Encargos, bytes: &[u8]) -> Resultado<Value> {
    calcular_com_pacote(p, &Pacote::abrir(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc_basico(comp: &str, base_inss: &str, bruto_irpf: &str) -> Encargos {
        Encargos {
            competencia: comp.into(),
            base_inss: base_inss.into(),
            salario_pago_inss: None,
            bruto_irpf: bruto_irpf.into(),
            juros_mora: None,
            incluir_juros_no_irpf: false,
            deduzir_inss: true,
            dependentes: 0,
            aposentado_maior_65: false,
            outras_deducoes: None,
            meses_rra: None,
            bruto_decimo_terceiro: None,
            inss_decimo_terceiro: None,
            patronal: None,
            competencias_patronal: Vec::new(),
        }
    }

    #[test]
    fn confrontar_metodos_de_encargos_java() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let inss = registro(&pacote, "inss", "2026-01").unwrap();
        let ir = registro(&pacote, "irpf", "2026-01").unwrap();
        for linha in include_str!("../tests/encargos.txt").lines() {
            let itens: Vec<_> = linha.split_whitespace().collect();
            if itens[0] == "rra" {
                let mut e = enc_basico("2026-01", "0", itens[1]);
                e.deduzir_inss = false;
                e.dependentes = itens[3].parse().unwrap();
                e.outras_deducoes = Some(itens[4].into());
                e.meses_rra = Some(itens[2].parse().unwrap());
                let v = simular(&e, &inss, &ir).unwrap();
                assert_eq!(
                    v["irpf"]["base"],
                    reais(&positivo(itens[5], "base").unwrap()),
                    "{linha}"
                );
                assert_eq!(v["irpf"]["devido"], itens[6], "{linha}");
                continue;
            }
            let e = enc_basico("2026-01", itens[0], itens[0]);
            let v = simular(&e, &inss, &ir).unwrap();
            assert_eq!(v["inss"]["contribuicao"], itens[1], "{linha}");
            assert_eq!(
                v["irpf"]["base"],
                reais(&positivo(itens[2], "base").unwrap()),
                "{linha}"
            );
            assert_eq!(v["irpf"]["devido"], itens[3], "{linha}");
        }
    }

    #[test]
    fn inss_salarios_pagos_vs_devidos_respeita_faixa_marginal_e_teto() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let mut e = enc_basico("2026-01", "2000.00", "2000.00");
        e.salario_pago_inss = Some("3000.00".into());
        let r = calcular_com_pacote(&e, &pacote).unwrap();
        assert_eq!(r["inss"]["inss_sobre_salario_pago"], "248.60");
        assert_eq!(r["inss"]["inss_sobre_base_total"], "501.52");
        assert_eq!(r["inss"]["contribuicao"], "252.92");

        let mut t = enc_basico("2026-01", "1500.00", "1500.00");
        t.salario_pago_inss = Some("9000.00".into());
        let teto = calcular_com_pacote(&t, &pacote).unwrap();
        assert_eq!(teto["inss"]["contribuicao"], "0.00");
    }

    #[test]
    fn inss_patronal_simples_parcial_desoneracao_reoneracao_e_lei_11941() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let cfg = ConfigInssPatronal {
            tipo: TipoAliquotaEmpregador::PorPeriodo,
            aliquota_empresa: "20".into(),
            aliquota_rat: "2".into(),
            aliquota_terceiros: "5.8".into(),
            periodos_simples: vec![PeriodoSimples {
                inicio: "2024-01-01".into(),
                fim: "2024-06-30".into(),
                anexo_iv: false,
            }],
            aliquotas_por_periodos: vec![
                // Desoneração plena no 2º semestre de 2024 (Empresa 0%, RAT 2%, Terceiros 5.8%)
                PeriodoAliquotaEmpregador {
                    inicio: "2024-07-01".into(),
                    fim: "2024-12-31".into(),
                    empresa: "0".into(),
                    rat: "2".into(),
                    terceiros: "5.8".into(),
                    descricao: Some("CPRB plena".into()),
                },
                // Reoneração 2025 (Lei 14.973/2024: Empresa 5%, RAT 2%, Terceiros 5.8%)
                PeriodoAliquotaEmpregador {
                    inicio: "2025-01-01".into(),
                    fim: "2025-12-31".into(),
                    empresa: "5".into(),
                    rat: "2".into(),
                    terceiros: "5.8".into(),
                    descricao: Some("Lei 14.973/2024".into()),
                },
            ],
            apurar_sobre_salarios_pagos: true,
            aplicar_lei_11941: true,
            aplicar_multa_lei_11941: true,
            data_liquidacao: Some("2026-12-11".into()),
        };

        let itens = vec![
            CompetenciaInssPatronal {
                competencia: "2024-03".into(),
                base_salarios_devidos: "1000.00".into(),
                base_salarios_pagos: "0".into(),
            },
            CompetenciaInssPatronal {
                competencia: "2024-09".into(),
                base_salarios_devidos: "1000.00".into(),
                base_salarios_pagos: "0".into(),
            },
            CompetenciaInssPatronal {
                competencia: "2025-03".into(),
                base_salarios_devidos: "1000.00".into(),
                base_salarios_pagos: "2000.00".into(),
            },
            CompetenciaInssPatronal {
                competencia: "2026-03".into(),
                base_salarios_devidos: "1000.00".into(),
                base_salarios_pagos: "0".into(),
            },
        ];

        let r = apurar_inss_patronal_por_competencias(&cfg, &itens, &pacote).unwrap();
        // 2024-03 (Simples): Empresa 0, RAT 0, Terceiros 0
        assert_eq!(r.ocorrencias[0]["regime"], "simples_nacional");
        assert_eq!(r.ocorrencias[0]["total_mes"], "0.00");
        // 2024-09 (Desoneração plena): Empresa 0, RAT 20.00, Terceiros 58.00
        assert_eq!(r.ocorrencias[1]["regime"], "desoneracao_plena");
        assert_eq!(r.ocorrencias[1]["devido_empresa"], "0.00");
        assert_eq!(r.ocorrencias[1]["devido_rat"], "20.00");
        assert_eq!(r.ocorrencias[1]["devido_terceiros"], "58.00");
        // 2025-03 (Lei 14.973/2024 - 5%): devidos = 50+20+58; pagos (2000) = emp 100 + rat 40 + ter 116 + segurado
        assert_eq!(r.ocorrencias[2]["regime"], "desoneracao_parcial");
        assert_eq!(r.ocorrencias[2]["devido_empresa"], "50.00");
        assert_eq!(r.ocorrencias[2]["pagos_empresa"], "100.00");
        assert!(r.pagos_segurado > D::zero());
        // 2026-03 (fora das faixas -> fixa 20% + 2% + 5.8%)
        assert_eq!(r.ocorrencias[3]["regime"], "fixa");
        assert_eq!(r.ocorrencias[3]["devido_empresa"], "200.00");
        // SELIC + Multa previdenciária (teto 20% para meses vencidos há > 61 dias)
        assert!(r.juros_selic > D::zero());
        assert_eq!(r.ocorrencias[1]["taxa_multa_pct"], "20");
    }

    #[test]
    fn irpf_aposentado_65_e_decimo_terceiro_exclusivo() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let mut e = enc_basico("2026-01", "0", "10000.00");
        e.deduzir_inss = false;
        e.aposentado_maior_65 = false;
        let sem_65 = calcular_com_pacote(&e, &pacote).unwrap();

        e.aposentado_maior_65 = true;
        e.bruto_decimo_terceiro = Some("8000.00".into());
        e.inss_decimo_terceiro = Some("800.00".into());
        let com_65 = calcular_com_pacote(&e, &pacote).unwrap();

        assert_eq!(com_65["irpf"]["deducao_aposentado_65"], "1903.98");
        let ir_sem: D = sem_65["irpf"]["devido"].as_str().unwrap().parse().unwrap();
        let ir_com: D = com_65["irpf"]["devido"].as_str().unwrap().parse().unwrap();
        assert!(ir_com < ir_sem);
        assert!(com_65["irpf_decimo_terceiro_exclusivo"]["devido"].is_string());
        assert!(com_65["total_irpf_com_decimo_terceiro"].is_string());
    }
}
