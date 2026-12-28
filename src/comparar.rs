//! Comparador estruturado de cálculos trabalhistas A × B (para impugnação aos cálculos — art. 879, § 2º, CLT).
//!
//! Confronta quaisquer dois arquivos `.pjc`, `.json` ou `.csv` (ou o cálculo aberto na GUI contra
//! o `.pjc` da parte contrária/perito), apurando em `BigDecimal` exato:
//! - Divergências de parâmetros globais (datas, índices, multa FGTS, honorários, custas);
//! - Mapa verba a verba (`so_em_a`, `so_em_b`, `divergente`, `identica`) com diferenças de incidência;
//! - Competências divergentes dentro de cada verba (base, quantidade, pago, índice e total);
//! - Ranking de maiores divergências e minuta tabular pronta para juntada/impugnação.
use crate::{
    importar::{
        self, CalculoImportado, VerbaImportada, normalizar_competencia_br, normalizar_decimal_br,
    },
    motor::{self, Resultado, centavos, reais},
};
use bigdecimal::{BigDecimal as D, Zero};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Entrada para a operação CLI/MCP `comparar_pjc`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequisicaoComparar {
    /// Caminho (CLI) ou nome do arquivo A na pasta `--dados` (MCP): `.pjc`, `.json` ou `.csv`.
    pub arquivo_a: String,
    /// Caminho (CLI) ou nome do arquivo B na pasta `--dados` (MCP): `.pjc`, `.json` ou `.csv`.
    pub arquivo_b: String,
    /// Rótulo amigável do cálculo A (ex.: "Cálculo do Reclamante").
    pub rotulo_a: Option<String>,
    /// Rótulo amigável do cálculo B (ex.: "Cálculo da Reclamada").
    pub rotulo_b: Option<String>,
    /// Se verdadeiro, omite dados pessoais (CNJ e nomes). Padrão true no MCP e false na CLI/GUI.
    pub anonimizar: Option<bool>,
}

fn norm_dec(s: &str, def: &str) -> String {
    let v = normalizar_decimal_br(s);
    if v.is_empty() { def.to_owned() } else { v }
}

fn parse_d(s: &str) -> D {
    s.trim().parse::<D>().unwrap_or_else(|_| D::zero())
}

fn norm_chave_verba(titulo: &str, fallback_id: &str) -> String {
    let base = if titulo.trim().is_empty() {
        fallback_id
    } else {
        titulo
    };
    let folded: String = base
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
            _ => ' ',
        })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Default)]
struct OcorrCalc {
    competencia: String,
    base: String,
    quantidade: String,
    pago: String,
    indice: String,
    total: D,
}

#[derive(Default)]
struct GrupoVerba {
    titulo: String,
    inc_inss: bool,
    inc_irpf: bool,
    inc_fgts: bool,
    diferenca: D,
    corrigido: D,
    juros: D,
    total: D,
    ocorrencias: Vec<OcorrCalc>,
}

struct ResumoAvaliado {
    grupos: BTreeMap<String, GrupoVerba>,
    principal_total: D,
    fgts_corrigido: D,
}

fn avaliar_calculo(c: &CalculoImportado) -> ResumoAvaliado {
    if c.verbas.is_empty() && c.fgts.is_empty() {
        return ResumoAvaliado {
            grupos: BTreeMap::new(),
            principal_total: D::zero(),
            fgts_corrigido: D::zero(),
        };
    }

    let ocorrencias: Vec<Value> = c
        .verbas
        .iter()
        .map(|r: &VerbaImportada| {
            let comp = normalizar_competencia_br(&r.competencia)
                .unwrap_or_else(|| r.competencia.trim().to_owned());
            let formula = match r.tipo.as_str() {
                "informada" => json!({"tipo": "informada", "devido": norm_dec(&r.base, "0")}),
                "reflexo" => json!({
                    "tipo": "reflexo",
                    "bases": r.base.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>(),
                    "divisor": norm_dec(&r.divisor, "1"),
                    "multiplicador": norm_dec(&r.multiplicador, "1"),
                    "quantidade": norm_dec(&r.quantidade, "1"),
                }),
                _ => json!({
                    "tipo": "calculada",
                    "base": norm_dec(&r.base, "0"),
                    "divisor": norm_dec(&r.divisor, "1"),
                    "multiplicador": norm_dec(&r.multiplicador, "1"),
                    "quantidade": norm_dec(&r.quantidade, "1"),
                }),
            };
            json!({
                "competencia": comp,
                "verba": r.verba.trim(),
                "formula": formula,
                "pago": norm_dec(&r.pago, "0"),
                "zerar_negativo": r.zerar_negativo,
                "indice": norm_dec(&r.indice, "1"),
                "juros_percentual": norm_dec(&r.juros_percentual, "0"),
            })
        })
        .collect();

    let fgts: Vec<Value> = c
        .fgts
        .iter()
        .map(|f| {
            let comp = normalizar_competencia_br(&f.competencia)
                .unwrap_or_else(|| f.competencia.trim().to_owned());
            json!({
                "competencia": comp,
                "aliquota": f.aliquota.trim(),
                "bases": f.bases.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>(),
                "base_historico": norm_dec(&f.base_historico, "0"),
                "depositado": norm_dec(&f.depositado, "0"),
                "indice": norm_dec(&f.indice, "1"),
            })
        })
        .collect();

    let payload = json!({"ocorrencias": ocorrencias, "fgts": fgts});
    let calc_res = serde_json::from_value::<motor::Calculo>(payload)
        .ok()
        .and_then(|req| motor::calcular(&req).ok());

    let mut grupos: BTreeMap<String, GrupoVerba> = BTreeMap::new();
    let mut principal_total = D::zero();

    let arr = calc_res.as_ref().and_then(|r| r["ocorrencias"].as_array());

    for (idx, row) in c.verbas.iter().enumerate() {
        let chave = norm_chave_verba(&row.titulo, &row.verba);
        let oc_res = arr.and_then(|a| a.get(idx));
        let dif = oc_res
            .and_then(|o| o["diferenca"].as_str())
            .map(parse_d)
            .unwrap_or_else(D::zero);
        let cor = oc_res
            .and_then(|o| o["corrigido"].as_str())
            .map(parse_d)
            .map(|d| centavos(&d))
            .unwrap_or_else(D::zero);
        let jur = oc_res
            .and_then(|o| o["juros"].as_str())
            .map(parse_d)
            .map(|d| centavos(&d))
            .unwrap_or_else(D::zero);
        let tot = oc_res
            .and_then(|o| o["com_juros"].as_str())
            .map(parse_d)
            .unwrap_or_else(|| &cor + &jur);

        principal_total += &tot;

        let g = grupos.entry(chave).or_insert_with(|| GrupoVerba {
            titulo: if row.titulo.trim().is_empty() {
                row.verba.clone()
            } else {
                row.titulo.clone()
            },
            inc_inss: row.inc_inss,
            inc_irpf: row.inc_irpf,
            inc_fgts: row.inc_fgts,
            ..Default::default()
        });
        g.diferenca += &dif;
        g.corrigido += &cor;
        g.juros += &jur;
        g.total += &tot;
        g.ocorrencias.push(OcorrCalc {
            competencia: row.competencia.clone(),
            base: row.base.clone(),
            quantidade: row.quantidade.clone(),
            pago: row.pago.clone(),
            indice: row.indice.clone(),
            total: tot,
        });
    }

    let fgts_corrigido = calc_res
        .as_ref()
        .and_then(|r| r["fgts"]["corrigido"].as_str())
        .map(parse_d)
        .unwrap_or_else(D::zero);

    ResumoAvaliado {
        grupos,
        principal_total,
        fgts_corrigido,
    }
}

fn fmt_brl_simples(v: &D) -> String {
    let s = reais(&centavos(v));
    let (neg, body) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.as_str()),
    };
    let (int_p, dec_p) = body.split_once('.').unwrap_or((body, "00"));
    let mut rev = String::new();
    for (i, ch) in int_p.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            rev.push('.');
        }
        rev.push(ch);
    }
    let grouped: String = rev.chars().rev().collect();
    if neg {
        format!("-R$ {grouped},{dec_p}")
    } else {
        format!("R$ {grouped},{dec_p}")
    }
}

/// Compara dois cálculos já importados/carregados em memória e produz o relatório de impugnação.
pub fn comparar_calculos(
    a: &CalculoImportado,
    rotulo_a: &str,
    b: &CalculoImportado,
    rotulo_b: &str,
) -> Resultado<Value> {
    // 1. Parâmetros globais divergentes
    let campos: &[(&str, String, String)] = &[
        (
            "Admissão",
            a.contrato.admissao.clone(),
            b.contrato.admissao.clone(),
        ),
        (
            "Demissão",
            a.contrato.demissao.clone(),
            b.contrato.demissao.clone(),
        ),
        (
            "Ajuizamento",
            a.contrato.ajuizamento.clone(),
            b.contrato.ajuizamento.clone(),
        ),
        (
            "Data de liquidação",
            a.contrato.data_liquidacao.clone(),
            b.contrato.data_liquidacao.clone(),
        ),
        ("UF", a.contrato.uf.clone(), b.contrato.uf.clone()),
        (
            "Carga horária",
            a.contrato.carga_horaria.clone(),
            b.contrato.carga_horaria.clone(),
        ),
        (
            "Salário mensal",
            a.contrato.salario_mensal.clone(),
            b.contrato.salario_mensal.clone(),
        ),
        (
            "Sábado útil",
            a.contrato.sabado_util.to_string(),
            b.contrato.sabado_util.to_string(),
        ),
        (
            "Projetar aviso prévio",
            a.contrato.projetar_aviso.to_string(),
            b.contrato.projetar_aviso.to_string(),
        ),
        (
            "Índice principal",
            a.atualizacao.indice_principal.clone(),
            b.atualizacao.indice_principal.clone(),
        ),
        (
            "Combinar índice com",
            a.atualizacao.combinar_com.clone(),
            b.atualizacao.combinar_com.clone(),
        ),
        (
            "Marco de transição",
            a.atualizacao.marco.clone(),
            b.atualizacao.marco.clone(),
        ),
        (
            "Época própria (regra)",
            a.atualizacao.regra.clone(),
            b.atualizacao.regra.clone(),
        ),
        (
            "Multa FGTS (%)",
            a.fechamento.aliquota_multa_fgts.clone(),
            b.fechamento.aliquota_multa_fgts.clone(),
        ),
        (
            "Honorários (%)",
            a.fechamento.honorarios_percentual.clone(),
            b.fechamento.honorarios_percentual.clone(),
        ),
        (
            "Base de honorários",
            a.fechamento.honorarios_base.clone(),
            b.fechamento.honorarios_base.clone(),
        ),
        (
            "Calcular custas",
            a.fechamento.calcular_custas.to_string(),
            b.fechamento.calcular_custas.to_string(),
        ),
    ];
    let mut div_params = Vec::new();
    for (nome, va, vb) in campos {
        if va.trim() != vb.trim() {
            div_params.push(json!({
                "parametro": nome,
                "valor_a": va,
                "valor_b": vb,
            }));
        }
    }

    // 2. Avaliação numérica das verbas e FGTS
    let av_a = avaliar_calculo(a);
    let av_b = avaliar_calculo(b);

    let mut todas_chaves: BTreeSet<String> = BTreeSet::new();
    todas_chaves.extend(av_a.grupos.keys().cloned());
    todas_chaves.extend(av_b.grupos.keys().cloned());

    let mut verbas_comp: Vec<(D, Value)> = Vec::new();
    let mut n_identicas = 0usize;
    let mut n_divergentes = 0usize;
    let mut n_so_a = 0usize;
    let mut n_so_b = 0usize;

    for chave in todas_chaves {
        let ga = av_a.grupos.get(&chave);
        let gb = av_b.grupos.get(&chave);
        let titulo = ga
            .map(|g| g.titulo.clone())
            .or_else(|| gb.map(|g| g.titulo.clone()))
            .unwrap_or_else(|| chave.clone());

        let tot_a = ga.map(|g| g.total.clone()).unwrap_or_else(D::zero);
        let tot_b = gb.map(|g| g.total.clone()).unwrap_or_else(D::zero);
        let dif_a = ga.map(|g| g.diferenca.clone()).unwrap_or_else(D::zero);
        let dif_b = gb.map(|g| g.diferenca.clone()).unwrap_or_else(D::zero);
        let delta_tot = &tot_a - &tot_b;
        let delta_dif = &dif_a - &dif_b;

        let mut incidencias_div = Vec::new();
        if let (Some(xa), Some(xb)) = (ga, gb) {
            if xa.inc_inss != xb.inc_inss {
                incidencias_div.push(format!(
                    "INSS ({} vs {})",
                    if xa.inc_inss { "Sim" } else { "Não" },
                    if xb.inc_inss { "Sim" } else { "Não" }
                ));
            }
            if xa.inc_irpf != xb.inc_irpf {
                incidencias_div.push(format!(
                    "IRPF ({} vs {})",
                    if xa.inc_irpf { "Sim" } else { "Não" },
                    if xb.inc_irpf { "Sim" } else { "Não" }
                ));
            }
            if xa.inc_fgts != xb.inc_fgts {
                incidencias_div.push(format!(
                    "FGTS ({} vs {})",
                    if xa.inc_fgts { "Sim" } else { "Não" },
                    if xb.inc_fgts { "Sim" } else { "Não" }
                ));
            }
        }

        // Meses divergentes (drill-down por competência)
        let mut meses_div = Vec::new();
        if let (Some(xa), Some(xb)) = (ga, gb) {
            let map_a: BTreeMap<&str, &OcorrCalc> = xa
                .ocorrencias
                .iter()
                .map(|o| (o.competencia.as_str(), o))
                .collect();
            let map_b: BTreeMap<&str, &OcorrCalc> = xb
                .ocorrencias
                .iter()
                .map(|o| (o.competencia.as_str(), o))
                .collect();
            let mut comps: BTreeSet<&str> = BTreeSet::new();
            comps.extend(map_a.keys().copied());
            comps.extend(map_b.keys().copied());
            for comp in comps {
                let oa = map_a.get(comp).copied();
                let ob = map_b.get(comp).copied();
                let ta = oa.map(|o| o.total.clone()).unwrap_or_else(D::zero);
                let tb = ob.map(|o| o.total.clone()).unwrap_or_else(D::zero);
                let dt = &ta - &tb;
                if !dt.is_zero() || oa.is_none() || ob.is_none() {
                    meses_div.push(json!({
                        "competencia": comp,
                        "base_a": oa.map(|o| o.base.as_str()).unwrap_or("—"),
                        "base_b": ob.map(|o| o.base.as_str()).unwrap_or("—"),
                        "qtd_a": oa.map(|o| o.quantidade.as_str()).unwrap_or("—"),
                        "qtd_b": ob.map(|o| o.quantidade.as_str()).unwrap_or("—"),
                        "pago_a": oa.map(|o| o.pago.as_str()).unwrap_or("—"),
                        "pago_b": ob.map(|o| o.pago.as_str()).unwrap_or("—"),
                        "indice_a": oa.map(|o| o.indice.as_str()).unwrap_or("—"),
                        "indice_b": ob.map(|o| o.indice.as_str()).unwrap_or("—"),
                        "total_a": reais(&ta),
                        "total_b": reais(&tb),
                        "delta_total": reais(&dt),
                    }));
                }
            }
        }

        let situacao = match (ga, gb) {
            (Some(_), None) => {
                n_so_a += 1;
                "so_em_a"
            }
            (None, Some(_)) => {
                n_so_b += 1;
                "so_em_b"
            }
            (Some(xa), Some(xb)) => {
                if delta_tot.is_zero()
                    && xa.ocorrencias.len() == xb.ocorrencias.len()
                    && incidencias_div.is_empty()
                    && meses_div.is_empty()
                {
                    n_identicas += 1;
                    "identica"
                } else {
                    n_divergentes += 1;
                    "divergente"
                }
            }
            (None, None) => unreachable!(),
        };

        let abs_delta = delta_tot.abs();
        verbas_comp.push((
            abs_delta,
            json!({
                "chave": chave,
                "titulo": titulo,
                "situacao": situacao,
                "ocorrencias_a": ga.map(|g| g.ocorrencias.len()).unwrap_or(0),
                "ocorrencias_b": gb.map(|g| g.ocorrencias.len()).unwrap_or(0),
                "diferenca_a": reais(&dif_a),
                "diferenca_b": reais(&dif_b),
                "delta_diferenca": reais(&delta_dif),
                "total_a": reais(&tot_a),
                "total_b": reais(&tot_b),
                "delta_total": reais(&delta_tot),
                "divergencias_incidencia": incidencias_div,
                "meses_divergentes": meses_div,
            }),
        ));
    }

    // Ordena maiores divergências primeiro (mais útil para impugnação!)
    verbas_comp.sort_by(|a, b| b.0.cmp(&a.0));
    let verbas_json: Vec<Value> = verbas_comp.into_iter().map(|(_, v)| v).collect();

    let delta_principal = &av_a.principal_total - &av_b.principal_total;
    let delta_fgts = &av_a.fgts_corrigido - &av_b.fgts_corrigido;
    let bruto_a = &av_a.principal_total + &av_a.fgts_corrigido;
    let bruto_b = &av_b.principal_total + &av_b.fgts_corrigido;
    let delta_bruto = &bruto_a - &bruto_b;

    // Minuta pronta de impugnação (art. 879, § 2º, CLT) em Markdown limpo
    let mut md = format!(
        "# Comparativo de Cálculos — {rotulo_a} × {rotulo_b}\n\n\
         - **Total principal + FGTS ({rotulo_a}):** {}\n\
         - **Total principal + FGTS ({rotulo_b}):** {}\n\
         - **Diferença líquida (A − B):** {}\n\n",
        fmt_brl_simples(&bruto_a),
        fmt_brl_simples(&bruto_b),
        fmt_brl_simples(&delta_bruto),
    );
    if !div_params.is_empty() {
        md.push_str("## 1. Divergências de parâmetros\n\n| Parâmetro | Cálculo A | Cálculo B |\n|---|---|---|\n");
        for dp in &div_params {
            md.push_str(&format!(
                "| {} | {} | {} |\n",
                dp["parametro"].as_str().unwrap_or(""),
                dp["valor_a"].as_str().unwrap_or(""),
                dp["valor_b"].as_str().unwrap_or(""),
            ));
        }
        md.push('\n');
    }
    md.push_str("## 2. Divergências por verba\n\n| Verba | Situação | Cálculo A | Cálculo B | Diferença (A − B) |\n|---|---|---:|---:|---:|\n");
    for v in &verbas_json {
        let sit = v["situacao"].as_str().unwrap_or("");
        if sit == "identica" {
            continue;
        }
        let sit_lbl = match sit {
            "so_em_a" => "Só em A",
            "so_em_b" => "Só em B",
            _ => "Divergente",
        };
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            v["titulo"].as_str().unwrap_or(""),
            sit_lbl,
            fmt_brl_simples(&parse_d(v["total_a"].as_str().unwrap_or("0"))),
            fmt_brl_simples(&parse_d(v["total_b"].as_str().unwrap_or("0"))),
            fmt_brl_simples(&parse_d(v["delta_total"].as_str().unwrap_or("0"))),
        ));
    }

    Ok(json!({
        "rotulo_a": rotulo_a,
        "rotulo_b": rotulo_b,
        "moeda": "BRL",
        "resumo": {
            "parametros_divergentes": div_params.len(),
            "verbas_identicas": n_identicas,
            "verbas_divergentes": n_divergentes,
            "verbas_so_em_a": n_so_a,
            "verbas_so_em_b": n_so_b,
            "principal_a": reais(&av_a.principal_total),
            "principal_b": reais(&av_b.principal_total),
            "delta_principal": reais(&delta_principal),
            "fgts_a": reais(&av_a.fgts_corrigido),
            "fgts_b": reais(&av_b.fgts_corrigido),
            "delta_fgts": reais(&delta_fgts),
            "total_comparado_a": reais(&bruto_a),
            "total_comparado_b": reais(&bruto_b),
            "delta_total": reais(&delta_bruto),
        },
        "divergencias_parametros": div_params,
        "verbas": verbas_json,
        "texto_impugnacao": md,
        "escopo": "Confronto verba a verba e mês a mês entre dois cálculos (.pjc, .json ou .csv) para fundamentação de impugnação aos cálculos (art. 879, § 2º, CLT)."
    }))
}

/// Compara diretamente os bytes de dois arquivos (`.pjc`, `.json` ou `.csv`).
pub fn comparar_bytes(
    bytes_a: &[u8],
    nome_a: &str,
    rotulo_a: Option<&str>,
    bytes_b: &[u8],
    nome_b: &str,
    rotulo_b: Option<&str>,
    anonimizar: bool,
) -> Resultado<Value> {
    let ca = importar::importar_bytes(bytes_a, nome_a, anonimizar)?;
    let cb = importar::importar_bytes(bytes_b, nome_b, anonimizar)?;
    comparar_calculos(
        &ca,
        rotulo_a.unwrap_or(nome_a),
        &cb,
        rotulo_b.unwrap_or(nome_b),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_pjc_identicos_e_detecta_divergencia_exata() {
        let orig = include_bytes!("../exemplos/amostra.pjc");
        let r_eq = comparar_bytes(orig, "a.pjc", None, orig, "b.pjc", None, true).unwrap();
        assert_eq!(r_eq["resumo"]["verbas_identicas"], 1);
        assert_eq!(r_eq["resumo"]["verbas_divergentes"], 0);
        assert_eq!(r_eq["resumo"]["delta_total"], "0.00");

        let mut ca = importar::importar_bytes(orig, "a.pjc", true).unwrap();
        let cb = importar::importar_bytes(orig, "b.pjc", true).unwrap();
        ca.verbas[0].pago = "50.00".into(); // reduz diferença em R$ 40,00 (antes pago=10.00)
        ca.fechamento.honorarios_percentual = "15".into();
        let r_diff = comparar_calculos(&ca, "Reclamada", &cb, "Reclamante").unwrap();
        assert_eq!(r_diff["resumo"]["verbas_divergentes"], 1);
        assert!(r_diff["resumo"]["parametros_divergentes"].as_u64().unwrap() >= 1);
        assert_ne!(r_diff["resumo"]["delta_total"], "0.00");
        assert!(
            r_diff["texto_impugnacao"]
                .as_str()
                .unwrap()
                .contains("HORAS EXTRAS 50%")
        );
    }
}
