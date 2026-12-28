//! Composição explícita das operações de calendário e de verbas para simulações mensais.
use crate::{
    motor::{
        self, Calculo, Deposito, Formula, Ocorrencia, Resultado, centavos, exato, positivo, reais,
    },
    periodos::{self, Periodo},
};
use bigdecimal::{BigDecimal as D, Zero};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegraOj394 {
    /// Aplica a modulação da OJ 394 SDI-1 TST (IRR 10169-57.2013.5.05.0024):
    /// repouso majorado repercute no FGTS a partir de 2023-03 (marco exato 20/03/2023) e não antes.
    #[default]
    Modular2023,
    /// Inclui o repouso majorado na base do FGTS em todas as competências.
    Sempre,
    /// Não inclui o repouso majorado na base do FGTS em nenhuma competência.
    Nunca,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Horas {
    /// Primeiro dia do intervalo, AAAA-MM-DD.
    inicio: String,
    /// Último dia do intervalo, inclusive.
    fim: String,
    /// Salário mensal de referência em reais, antes de considerar horas extras.
    salario: String,
    /// Carga horária usada como divisor (ex.: "220", "200" pela Súmula 431 TST, "180" pela Súmula 124 TST).
    divisor: String,
    /// Por exemplo, "50" aplica o multiplicador 1,5 sobre a hora normal.
    adicional_percentual: String,
    sabado_util: bool,
    /// Calendário fornecido pelo solicitante, sem feriados implícitos.
    #[serde(default)]
    feriados: Vec<String>,
    /// Calcula a diferença das horas / dias úteis × repousos e feriados (Súmula 172 TST e OJ 20 SEEx/TRT4).
    reflexo_repouso: bool,
    /// Regra da OJ 394 SDI-1 TST para repercussão do repouso majorado no FGTS (padrão modular_2023).
    #[serde(default)]
    regra_oj_394: RegraOj394,
    /// Se verdadeiro, aplica abatimento global das horas extras pagas no período (OJ 415 SDI-1 TST / IRR 252),
    /// transportando eventuais saldos pagos a maior para abater competências seguintes. Padrão falso (mês a mês).
    #[serde(default)]
    abatimento_global: bool,
    /// Se fornecida, "2" ou "8" sobre essas diferenças, sem saldo do histórico.
    aliquota_fgts: Option<String>,
    zerar_negativo: bool,
    /// Um item por mês em ordem cronológica. Informe "0" se não houve horas.
    meses: Vec<Mes>,
    #[serde(default)]
    resumo: bool,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Mes {
    competencia: String,
    /// Horas decimais já apuradas. Use "1.5" para 1h30.
    horas: String,
    /// Substitui o salário padrão somente neste mês.
    salario: Option<String>,
    /// Horas extras já pagas, em reais.
    pago: Option<String>,
    /// Repouso já pago sobre as diferenças, se houver.
    repouso_pago: Option<String>,
    /// Fator de correção, padrão 1.
    indice: Option<String>,
    /// Taxa acumulada em percentual, padrão 0.
    juros_percentual: Option<String>,
}
pub fn simular(p: &Horas) -> Resultado<Value> {
    let dias = periodos::apurar(&Periodo {
        admissao: p.inicio.clone(),
        demissao: p.fim.clone(),
        sabado_util: p.sabado_util,
        feriados: p.feriados.clone(),
        dias_aviso_informados: None,
        faltas_injustificadas: Vec::new(),
        projetar_aviso: false,
        salario_mensal: None,
        ajuizamento: None,
        prescricao_quinquenal: false,
        carregar_feriados_uf: None,
        incluir_pontos_facultativos: false,
        regime_parcial: false,
        resumo: false,
    })?;
    let calendario = dias["competencias"]
        .as_array()
        .ok_or("Calendário ausente")?;
    if p.meses.len() != calendario.len() {
        return Err(format!(
            "meses: informe as {} competências do intervalo, em ordem, incluindo as sem horas",
            calendario.len()
        ));
    }
    let adicional = positivo(&p.adicional_percentual, "adicional_percentual")?;
    let multiplicador = exato(&(D::from(1) + adicional / D::from(100)));
    let mut c = Calculo {
        ocorrencias: Vec::new(),
        fgts: Vec::new(),
        resumo: p.resumo,
    };
    let mut contagens = Vec::new();
    let mut credito_pago_global = D::zero();
    let mut total_devido_he = D::zero();
    let mut total_pago_he = D::zero();
    let mut aviso_marco_2023 = false;
    let mut meses_sem_repercussao_dsr = 0usize;

    for (i, (m, dia)) in p.meses.iter().zip(calendario).enumerate() {
        let mes = &m.competencia;
        if dia["competencia"] != *mes {
            return Err(format!(
                "meses[{i}].competencia: esperado {}",
                dia["competencia"]
            ));
        }
        let base_str = m.salario.as_ref().unwrap_or(&p.salario);
        let base_dec = positivo(base_str, "salario")?;
        if base_dec.is_zero() {
            return Err(format!("meses[{i}]: salário deve ser positivo"));
        }
        positivo(&m.horas, "horas")?;
        if !p.reflexo_repouso && m.repouso_pago.is_some() {
            return Err("repouso_pago exige reflexo_repouso".into());
        }

        let pago_mes = positivo(m.pago.as_deref().unwrap_or("0"), "pago")?;
        if centavos(&pago_mes) != pago_mes {
            return Err(format!("meses[{i}].pago: informe centavos inteiros"));
        }
        let devido_mes =
            motor::calcular_devido(&base_dec, &p.divisor, &multiplicador, &m.horas, false)?;
        total_devido_he += &devido_mes;
        total_pago_he += &pago_mes;

        let pago_efetivo = if p.abatimento_global {
            let disponivel = &pago_mes + &credito_pago_global;
            if disponivel > devido_mes {
                credito_pago_global = &disponivel - &devido_mes;
                reais(&devido_mes)
            } else {
                credito_pago_global = D::zero();
                reais(&disponivel)
            }
        } else {
            m.pago.clone().unwrap_or_else(|| "0".into())
        };

        let indice = m.indice.clone().unwrap_or_else(|| "1".into());
        let linha = |verba: &str, formula: Formula, pago: String| Ocorrencia {
            verba: verba.into(),
            competencia: mes.clone(),
            formula,
            pago,
            zerar_negativo: p.zerar_negativo || p.abatimento_global,
            ativo: true,
            compor_principal: true,
            indice: indice.clone(),
            juros_percentual: m.juros_percentual.clone().unwrap_or_else(|| "0".into()),
        };
        c.ocorrencias.push(linha(
            "horas_extras",
            Formula::Calculada {
                base: base_str.clone(),
                divisor: p.divisor.clone(),
                multiplicador: multiplicador.clone(),
                quantidade: m.horas.clone(),
                dobra: false,
            },
            pago_efetivo,
        ));
        let mut bases = vec!["horas_extras".into()];
        if p.reflexo_repouso {
            let cal = &dia["calendario"];
            let uteis = cal["dias_uteis"]
                .as_u64()
                .ok_or("Calendário sem dias úteis")?;
            if uteis == 0 {
                return Err(format!(
                    "{mes}: não há dias úteis para o divisor do repouso"
                ));
            }
            let repousos = cal["repousos_ou_feriados"]
                .as_u64()
                .ok_or("Calendário sem repousos")?;
            c.ocorrencias.push(linha(
                "repouso",
                Formula::Reflexo {
                    bases: bases.clone(),
                    divisor: uteis.to_string(),
                    multiplicador: "1".into(),
                    quantidade: repousos.to_string(),
                    dobra: false,
                },
                m.repouso_pago.clone().unwrap_or_else(|| "0".into()),
            ));
            let repercutir = match p.regra_oj_394 {
                RegraOj394::Sempre => true,
                RegraOj394::Nunca => false,
                RegraOj394::Modular2023 => {
                    if mes.as_str() == "2023-03" {
                        aviso_marco_2023 = true;
                    }
                    mes.as_str() >= "2023-03"
                }
            };
            if repercutir {
                bases.push("repouso".into());
            } else {
                meses_sem_repercussao_dsr += 1;
            }
            contagens.push(json!({
                "competencia": mes,
                "dias_uteis": uteis,
                "repousos_ou_feriados": repousos,
                "repouso_repercute_fgts": repercutir
            }));
        }
        if let Some(aliquota) = &p.aliquota_fgts {
            c.fgts.push(Deposito {
                competencia: mes.clone(),
                aliquota: aliquota.clone(),
                bases,
                base_historico: "0".into(),
                depositado: "0".into(),
                indice,
            });
        }
    }
    let mut r = motor::calcular(&c)?;
    let mut avisos = Vec::new();
    if aviso_marco_2023 {
        avisos.push("A competência 2023-03 contém o marco de modulação da OJ 394 SDI-1 TST (20/03/2023); se houver horas extras antes de 20/03/2023, desdobre o mês manualmente.");
    }
    if !p.abatimento_global && p.meses.iter().any(|m| m.pago.is_some()) {
        avisos.push("Abatimento configurado mês a mês. Pela OJ 415 SDI-1 TST (reafirmada no IRR 252), a dedução de horas extras pagas é global no período imprescrito (ative abatimento_global=true).");
    }
    r["premissas"] = json!({
        "multiplicador": multiplicador,
        "sabado_util": p.sabado_util,
        "feriados_informados": p.feriados.len(),
        "reflexo_repouso": p.reflexo_repouso,
        "regra_oj_394": match p.regra_oj_394 {
            RegraOj394::Modular2023 => "modular_2023",
            RegraOj394::Sempre => "sempre",
            RegraOj394::Nunca => "nunca",
        },
        "meses_sem_repercussao_dsr_fgts": meses_sem_repercussao_dsr,
        "abatimento_global": p.abatimento_global,
        "resumo_horas_extras": {
            "total_devido": reais(&total_devido_he),
            "total_pago": reais(&total_pago_he),
            "saldo_global_oj_415": reais(&(&total_devido_he - &total_pago_he).max(D::zero())),
            "credito_pago_remanescente": reais(&credito_pago_global),
        },
        "aliquota_fgts": p.aliquota_fgts,
        "meses": p.meses.len(),
        "avisos": avisos,
        "limites": "Horas decimais fornecidas, sem cartão de ponto, rateio de jornada ou feriados automáticos. FGTS opcional apenas sobre as diferenças, com o mesmo índice."
    });
    if !p.resumo && p.reflexo_repouso {
        r["calendario"] = json!(contagens)
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejeita_lacunas_e_respeita_sobrescrita_mensal() {
        let mut p: Horas =
            serde_json::from_str(include_str!("../exemplos/horas_extras.json")).unwrap();
        let r = simular(&p).unwrap();
        assert_eq!(r["ocorrencias"][0]["devido"], "150.00");
        assert_eq!(r["ocorrencias"][1]["devido"], "26.92");
        assert_eq!(r["ocorrencias"][2]["devido"], "206.25");
        assert_eq!(r["calendario"][0]["dias_uteis"], 26);
        p.meses.pop();
        assert!(simular(&p).is_err());
    }

    #[test]
    fn oj_394_modula_repercussao_e_oj_415_abate_globalmente() {
        let p: Horas = serde_json::from_value(json!({
            "inicio": "2023-02-01",
            "fim": "2023-04-30",
            "salario": "2200.00",
            "divisor": "220",
            "adicional_percentual": "50",
            "sabado_util": true,
            "reflexo_repouso": true,
            "abatimento_global": true,
            "aliquota_fgts": "8",
            "zerar_negativo": true,
            "meses": [
                {"competencia": "2023-02", "horas": "10", "pago": "200.00"},
                {"competencia": "2023-03", "horas": "10", "pago": "0"},
                {"competencia": "2023-04", "horas": "10", "pago": "0"}
            ]
        }))
        .unwrap();
        let r = simular(&p).unwrap();
        assert_eq!(r["ocorrencias"][0]["diferenca"], "0.00");
        assert_eq!(r["ocorrencias"][2]["pago"], "50.00");
        assert_eq!(r["ocorrencias"][2]["diferenca"], "100.00");
        assert_eq!(r["calendario"][0]["repouso_repercute_fgts"], false);
        assert_eq!(r["calendario"][1]["repouso_repercute_fgts"], true);
        assert_eq!(r["premissas"]["meses_sem_repercussao_dsr_fgts"], 1);
        assert_eq!(
            r["premissas"]["resumo_horas_extras"]["saldo_global_oj_415"],
            "250.00"
        );
    }
}
