//! Limitador de correção monetária e juros por Falência ou Recuperação Judicial
//! (art. 9º, II e art. 124 da Lei 11.101/2005; OJs 37, 85 e 90 SEEx/TRT4).
//!
//! Gera e compara automaticamente **dois cálculos completos e independentes** a partir
//! de uma única entrada:
//! 1. **Sem limitação (Integral):** correção e juros apurados até a data de liquidação original;
//! 2. **Limitado à data da Falência / Recuperação Judicial:** correção e juros limitados
//!    estritamente à data do evento (habilitação de crédito), com identificação de eventuais
//!    parcelas posteriores (crédito extraconcursal — art. 84 da Lei 11.101/2005).
use crate::{
    indices::{
        self, ConsultaIndices, FaseJuros, Indice, RegraAcumulacao, TipoJuros, TransicaoIndice,
    },
    motor::{Resultado, positivo, reais},
    pjc_export::{self, ExportarPjc, IndicePjc, JurosPjc, PjcGerado, RegraIndicePjc},
    tabelas::Pacote,
};
use bigdecimal::{BigDecimal as D, Zero};
use chrono::{Datelike, NaiveDate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn sim() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoInsolvencia {
    /// Recuperação Judicial (art. 9º, II, Lei 11.101/2005 — atualização limitada à data do pedido).
    #[default]
    RecuperacaoJudicial,
    /// Falência (art. 9º, II e art. 124, Lei 11.101/2005 — atualização limitada à data da decretação).
    Falencia,
}

impl TipoInsolvencia {
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::RecuperacaoJudicial => "Recuperação Judicial",
            Self::Falencia => "Falência",
        }
    }

    pub fn sufixo_arquivo(self) -> &'static str {
        match self {
            Self::RecuperacaoJudicial => "rj",
            Self::Falencia => "falencia",
        }
    }

    pub fn fundamento_legal(self) -> &'static str {
        match self {
            Self::RecuperacaoJudicial => {
                "Art. 9º, II, da Lei 11.101/2005 (habilitação de crédito atualizada até a data do pedido de recuperação judicial)"
            }
            Self::Falencia => {
                "Art. 9º, II, e art. 124 da Lei 11.101/2005 (habilitação na massa falida atualizada até a data da decretação da falência)"
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequisicaoFalencia {
    /// Natureza do procedimento: recuperacao_judicial (padrão) ou falencia.
    #[serde(default)]
    pub tipo: TipoInsolvencia,
    /// Data do pedido de recuperação judicial ou da decretação da falência (AAAA-MM-DD).
    pub data_evento: String,
    /// Especificação completa do cálculo (mesmo formato de `exportar_pjc`).
    pub calculo: ExportarPjc,
    /// Se verdadeiro (padrão), recalcula automaticamente correção e juros pelas tabelas oficiais até cada data-limite.
    #[serde(default = "sim")]
    pub recalcular_indices: bool,
    /// Se verdadeiro, remove do cálculo limitado as ocorrências com competência posterior ao mês do evento (créditos extraconcursais — art. 84 Lei 11.101/2005). Padrão falso (mantém com índice 1 e juros 0 e emite aviso).
    #[serde(default)]
    pub excluir_parcelas_pos_evento: bool,
}

pub struct ParCalculosFalencia {
    pub tipo: TipoInsolvencia,
    pub data_evento: String,
    pub data_liquidacao_integral: String,
    pub req_sem_limitacao: ExportarPjc,
    pub req_limitado: ExportarPjc,
    pub pjc_sem_limitacao: PjcGerado,
    pub pjc_limitado: PjcGerado,
    pub parcelas_pos_evento: Vec<Value>,
    pub avisos: Vec<String>,
    pub resumo_json: Value,
}

fn map_indice_pjc(i: IndicePjc) -> Indice {
    match i {
        IndicePjc::Ipcae => Indice::Ipcae,
        IndicePjc::Ipca => Indice::Ipca,
        IndicePjc::Ipc => Indice::Ipc,
        IndicePjc::Ipcaetr => Indice::Ipcaetr,
        IndicePjc::Jam => Indice::Jam,
        IndicePjc::SelicFazenda | IndicePjc::Selic | IndicePjc::SelicBacen => Indice::SelicFazenda,
        IndicePjc::Inpc => Indice::Inpc,
        IndicePjc::Igpm => Indice::Igpm,
        IndicePjc::Tr => Indice::Tr,
        IndicePjc::TabelaUnicaJtMensal | IndicePjc::TabelaUnicaJtDiario | IndicePjc::Tuacdt => {
            Indice::UnicaJtMensal
        }
        IndicePjc::SemCorrecao => Indice::Tr,
    }
}

fn map_juros_pjc(j: JurosPjc) -> TipoJuros {
    match j {
        JurosPjc::TrdSimples => TipoJuros::TrdSimples,
        JurosPjc::JurosPadrao => TipoJuros::JurosPadrao1Am,
        JurosPjc::TaxaLegal => TipoJuros::TaxaLegal,
        JurosPjc::FazendaPublica => TipoJuros::FazendaPublica,
        JurosPjc::SelicFazenda | JurosPjc::Selic => TipoJuros::SelicFazenda,
        JurosPjc::SemJuros => TipoJuros::SemJuros,
    }
}

fn format_data_br(d: NaiveDate) -> String {
    format!("{:02}/{:02}/{:04}", d.day(), d.month(), d.year())
}

/// Recalcula e aplica fatores de correção monetária e percentuais de juros de mora em todas
/// as ocorrências e lançamentos de FGTS de um `ExportarPjc` até exatamente `data_limite` (AAAA-MM-DD).
pub fn aplicar_indices_ate_data(
    pjc: &mut ExportarPjc,
    data_limite: &str,
    pacote: &Pacote,
) -> Resultado<()> {
    let dt_lim = NaiveDate::parse_from_str(data_limite, "%Y-%m-%d")
        .map_err(|_| format!("data_limite inválida: '{data_limite}' (use AAAA-MM-DD)"))?;
    let fim_comp = format!("{:04}-{:02}", dt_lim.year(), dt_lim.month());

    // Encontra a menor competência presente no cálculo
    let mut min_comp: Option<String> = None;
    for oc in &pjc.ocorrencias {
        if min_comp.as_ref().is_none_or(|m| oc.competencia < *m) {
            min_comp = Some(oc.competencia.clone());
        }
    }
    for fg in &pjc.fgts {
        if min_comp.as_ref().is_none_or(|m| fg.competencia < *m) {
            min_comp = Some(fg.competencia.clone());
        }
    }
    let Some(inicio_comp) = min_comp else {
        return Ok(());
    };

    if inicio_comp > fim_comp {
        for oc in &mut pjc.ocorrencias {
            oc.indice = "1".into();
            oc.juros_percentual = "0".into();
        }
        for fg in &mut pjc.fgts {
            fg.indice = "1".into();
        }
        return Ok(());
    }

    // Monta transições de índice filtradas até data_limite
    let mut transicoes: Vec<TransicaoIndice> = Vec::new();
    let (combinar_com, a_partir_de) = if !pjc.atualizacao.combinacoes_indices.is_empty() {
        for c in &pjc.atualizacao.combinacoes_indices {
            if c.a_partir_de.as_str() <= data_limite {
                transicoes.push(TransicaoIndice {
                    indice: map_indice_pjc(c.indice),
                    a_partir_de: c.a_partir_de.clone(),
                });
            }
        }
        (None, None)
    } else if let Some(ind2) = pjc.atualizacao.combinar_com {
        let marco_dt = pjc
            .atualizacao
            .a_partir_de
            .as_deref()
            .unwrap_or(&pjc.ajuizamento);
        if marco_dt <= data_limite {
            (
                Some(map_indice_pjc(ind2)),
                Some(marco_dt.get(..7).unwrap_or(&fim_comp).to_owned()),
            )
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    // Monta fases de juros filtradas até data_limite
    let mut fases_juros: Vec<FaseJuros> = Vec::new();
    let j1 = map_juros_pjc(pjc.atualizacao.juros);
    let tem_comb_j = !pjc.atualizacao.combinacoes_juros.is_empty();
    if j1 != TipoJuros::SemJuros || tem_comb_j {
        fases_juros.push(FaseJuros {
            juros: j1,
            a_partir_de: pjc.admissao.clone(),
            taxa_mensal: None,
            aplicar_pre_judicial: pjc.atualizacao.juros_fase_pre_judicial,
        });
    }
    if tem_comb_j {
        for cj in &pjc.atualizacao.combinacoes_juros {
            if cj.a_partir_de.as_str() <= data_limite {
                fases_juros.push(FaseJuros {
                    juros: map_juros_pjc(cj.juros),
                    a_partir_de: cj.a_partir_de.clone(),
                    taxa_mensal: None,
                    aplicar_pre_judicial: false,
                });
            }
        }
    } else if pjc.atualizacao.sem_juros_apos_marco
        && pjc
            .atualizacao
            .combinar_com
            .is_some_and(|c| matches!(c, IndicePjc::SelicFazenda | IndicePjc::Selic))
    {
        let marco_dt = pjc
            .atualizacao
            .a_partir_de
            .as_deref()
            .unwrap_or(&pjc.ajuizamento);
        if marco_dt <= data_limite {
            fases_juros.push(FaseJuros {
                juros: TipoJuros::SemJuros,
                a_partir_de: marco_dt.to_owned(),
                taxa_mensal: None,
                aplicar_pre_judicial: false,
            });
        }
    }

    let regra = match pjc.regra_indice {
        RegraIndicePjc::MesSubsequente => RegraAcumulacao::MesSubsequente,
        RegraIndicePjc::MesVencimento => RegraAcumulacao::MesVencimento,
    };

    let consulta = ConsultaIndices {
        indice: map_indice_pjc(pjc.atualizacao.indice_principal),
        inicio: inicio_comp,
        fim: fim_comp.clone(),
        combinar_com,
        a_partir_de,
        transicoes,
        fases_juros,
        data_ajuizamento: Some(pjc.ajuizamento.clone()),
        data_liquidacao: Some(data_limite.to_owned()),
        incluir_juros_taxa_legal: false,
        juros_taxa_legal_a_partir_de: None,
        regra,
        ignorar_negativos: pjc.atualizacao.ignorar_taxa_negativa,
        resumo: false,
    };

    let resp = indices::calcular_com_pacote(&consulta, pacote)?;
    let fatores = resp["fatores"].as_object();
    let juros_map = resp["juros_percentuais"].as_object();

    for oc in &mut pjc.ocorrencias {
        if oc.competencia > fim_comp {
            oc.indice = "1".into();
            oc.juros_percentual = "0".into();
        } else {
            if let Some(f) = fatores
                .and_then(|m| m.get(&oc.competencia))
                .and_then(Value::as_str)
            {
                oc.indice = f.to_owned();
            }
            if let Some(j) = juros_map
                .and_then(|m| m.get(&oc.competencia))
                .and_then(Value::as_str)
            {
                oc.juros_percentual = j.to_owned();
            } else {
                oc.juros_percentual = "0".into();
            }
        }
    }

    for fg in &mut pjc.fgts {
        if fg.competencia > fim_comp {
            fg.indice = "1".into();
        } else if let Some(f) = fatores
            .and_then(|m| m.get(&fg.competencia))
            .and_then(Value::as_str)
        {
            fg.indice = f.to_owned();
        }
    }

    Ok(())
}

/// Constrói a variante limitada à data da falência / recuperação judicial (clampa data de liquidação,
/// transições posteriores e opcionalmente remove parcelas pós-evento extraconcursais).
pub fn preparar_variante_limitada(
    base: &ExportarPjc,
    tipo: TipoInsolvencia,
    data_evento: &str,
    excluir_pos_evento: bool,
) -> Resultado<(ExportarPjc, Vec<Value>, Vec<String>)> {
    let dt_ev = NaiveDate::parse_from_str(data_evento, "%Y-%m-%d")
        .map_err(|_| format!("data_evento inválida: '{data_evento}' (use AAAA-MM-DD)"))?;
    let comp_ev = format!("{:04}-{:02}", dt_ev.year(), dt_ev.month());

    let mut lim = base.clone();
    let mut avisos = Vec::new();
    let mut pos_evento = Vec::new();

    if let Some(dliq) = base.data_liquidacao.as_deref()
        && data_evento > dliq
    {
        avisos.push(format!(
            "A data do evento ({data_evento}) é posterior à data de liquidação original ({dliq}); a limitação não reduz o período."
        ));
    }

    // Identifica parcelas posteriores ao mês do evento (extraconcursais — art. 84 Lei 11.101/2005)
    for oc in &lim.ocorrencias {
        if oc.competencia > comp_ev {
            pos_evento.push(json!({
                "verba": oc.verba,
                "competencia": oc.competencia,
                "classificacao": "extraconcursal_pos_evento",
            }));
        }
    }
    if !pos_evento.is_empty() {
        if excluir_pos_evento {
            lim.ocorrencias.retain(|oc| oc.competencia <= comp_ev);
            lim.fgts.retain(|fg| fg.competencia <= comp_ev);
            avisos.push(format!(
                "{} ocorrência(s) posterior(es) a {comp_ev} foram removidas do cálculo limitado por configurarem crédito extraconcursal (art. 84, Lei 11.101/2005).",
                pos_evento.len()
            ));
        } else {
            avisos.push(format!(
                "Há {} ocorrência(s) com competência posterior a {comp_ev} (possível crédito extraconcursal — art. 84, Lei 11.101/2005). No cálculo limitado, foram mantidas sem correção nem juros.",
                pos_evento.len()
            ));
        }
    }

    lim.data_liquidacao = Some(data_evento.to_owned());
    // Clampa data de término se ultrapassar o evento quando excluídas as parcelas posteriores
    if excluir_pos_evento
        && lim
            .termino_calculo
            .as_deref()
            .is_some_and(|t| t > data_evento)
    {
        lim.termino_calculo = Some(data_evento.to_owned());
    }

    // Clampa transições de índices e juros posteriores à data do evento
    lim.atualizacao
        .combinacoes_indices
        .retain(|c| c.a_partir_de.as_str() <= data_evento);
    lim.atualizacao
        .combinacoes_juros
        .retain(|c| c.a_partir_de.as_str() <= data_evento);
    if lim.atualizacao.combinar_com.is_some() {
        let marco = lim
            .atualizacao
            .a_partir_de
            .as_deref()
            .unwrap_or(&lim.ajuizamento);
        if marco > data_evento {
            lim.atualizacao.combinar_com = None;
            lim.atualizacao.a_partir_de = None;
        }
    }
    lim.inss_parametros.aplicar_lei_11941 = base.inss_parametros.aplicar_lei_11941;

    let nota = format!(
        "Cálculo limitado à data da {} ({}) — {}.",
        tipo.rotulo(),
        format_data_br(dt_ev),
        tipo.fundamento_legal()
    );
    lim.comentarios = match &lim.comentarios {
        Some(c) if !c.trim().is_empty() => Some(format!("{}\n{nota}", c.trim())),
        _ => Some(nota),
    };

    Ok((lim, pos_evento, avisos))
}

fn dec_campo(v: &Value, k: &str) -> D {
    v[k].as_str()
        .and_then(|s| positivo(s, k).ok())
        .unwrap_or_else(D::zero)
}

/// Gera ambos os cálculos (sem limitação e limitado à data da falência/RJ) com comparativo completo.
pub fn gerar_par_calculos(
    req: &RequisicaoFalencia,
    pacote: &Pacote,
) -> Resultado<ParCalculosFalencia> {
    let dt_ev = NaiveDate::parse_from_str(&req.data_evento, "%Y-%m-%d")
        .map_err(|_| "data_evento: informe data válida no formato AAAA-MM-DD".to_owned())?;
    let data_liq_integral = req
        .calculo
        .data_liquidacao
        .clone()
        .unwrap_or_else(|| "2026-12-11".into());
    let _ = NaiveDate::parse_from_str(&data_liq_integral, "%Y-%m-%d")
        .map_err(|_| "calculo.data_liquidacao inválida (use AAAA-MM-DD)".to_owned())?;

    let mut req_sem = req.calculo.clone();
    req_sem.data_liquidacao = Some(data_liq_integral.clone());
    let (mut req_lim, parcelas_pos_evento, avisos) = preparar_variante_limitada(
        &req_sem,
        req.tipo,
        &req.data_evento,
        req.excluir_parcelas_pos_evento,
    )?;

    if req.recalcular_indices {
        aplicar_indices_ate_data(&mut req_sem, &data_liq_integral, pacote)?;
        aplicar_indices_ate_data(&mut req_lim, &req.data_evento, pacote)?;
    }

    let pjc_sem = pjc_export::gerar(&req_sem)?;
    let pjc_lim = pjc_export::gerar(&req_lim)?;

    let p_sem = &pjc_sem.resumo["principal"];
    let p_lim = &pjc_lim.resumo["principal"];
    let f_sem = &pjc_sem.resumo["fgts"];
    let f_lim = &pjc_lim.resumo["fgts"];

    let sem_corr = dec_campo(p_sem, "corrigido");
    let lim_corr = dec_campo(p_lim, "corrigido");
    let sem_jur = dec_campo(p_sem, "juros");
    let lim_jur = dec_campo(p_lim, "juros");
    let sem_tot = dec_campo(p_sem, "com_juros");
    let lim_tot = dec_campo(p_lim, "com_juros");
    let sem_fgts = dec_campo(f_sem, "corrigido");
    let lim_fgts = dec_campo(f_lim, "corrigido");
    let sem_geral = &sem_tot + &sem_fgts;
    let lim_geral = &lim_tot + &lim_fgts;

    let suf = req.tipo.sufixo_arquivo();
    let tag_ev = format!("{:04}{:02}{:02}", dt_ev.year(), dt_ev.month(), dt_ev.day());
    let base_nome = pjc_sem.nome_sugerido.trim_end_matches(".pjc").to_owned();
    let nome_sem = format!("{base_nome}_sem_limitacao.pjc");
    let nome_lim = format!("{base_nome}_limitado_{suf}_{tag_ev}.pjc");

    let resumo_json = json!({
        "tipo": req.tipo,
        "rotulo": req.tipo.rotulo(),
        "fundamento_legal": req.tipo.fundamento_legal(),
        "data_evento": req.data_evento,
        "data_liquidacao_integral": data_liq_integral,
        "sem_limitacao": {
            "nome_sugerido": nome_sem,
            "data_liquidacao": data_liq_integral,
            "sha256": pjc_sem.sha256,
            "bytes": pjc_sem.bytes.len(),
            "principal": p_sem,
            "fgts": f_sem,
            "total_principal_e_fgts": reais(&sem_geral),
        },
        "limitado": {
            "nome_sugerido": nome_lim,
            "data_liquidacao": req.data_evento,
            "sha256": pjc_lim.sha256,
            "bytes": pjc_lim.bytes.len(),
            "principal": p_lim,
            "fgts": f_lim,
            "total_principal_e_fgts": reais(&lim_geral),
        },
        "diferenca_limitacao": {
            "principal_corrigido": reais(&(&sem_corr - &lim_corr)),
            "juros": reais(&(&sem_jur - &lim_jur)),
            "principal_com_juros": reais(&(&sem_tot - &lim_tot)),
            "fgts_corrigido": reais(&(&sem_fgts - &lim_fgts)),
            "total_geral": reais(&(&sem_geral - &lim_geral)),
        },
        "parcelas_pos_evento": parcelas_pos_evento,
        "avisos": avisos,
    });

    Ok(ParCalculosFalencia {
        tipo: req.tipo,
        data_evento: req.data_evento.clone(),
        data_liquidacao_integral: data_liq_integral,
        req_sem_limitacao: req_sem,
        req_limitado: req_lim,
        pjc_sem_limitacao: pjc_sem,
        pjc_limitado: pjc_lim,
        parcelas_pos_evento,
        avisos,
        resumo_json,
    })
}

/// Grava ambos os arquivos `.pjc` (sem limitação e limitado à data da falência/RJ) na pasta informada.
pub fn gravar_par_pjc(
    par: &ParCalculosFalencia,
    pasta: &Path,
    prefixo: Option<&str>,
) -> Resultado<(PathBuf, PathBuf)> {
    fs::create_dir_all(pasta)
        .map_err(|e| format!("Não foi possível criar pasta '{}': {e}", pasta.display()))?;
    let base = prefixo
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            par.pjc_sem_limitacao
                .nome_sugerido
                .trim_end_matches(".pjc")
                .to_owned()
        });
    let tag_ev = par.data_evento.replace('-', "");
    let suf = par.tipo.sufixo_arquivo();
    let arq_sem = pasta.join(format!("{base}_sem_limitacao.pjc"));
    let arq_lim = pasta.join(format!("{base}_limitado_{suf}_{tag_ev}.pjc"));
    fs::write(&arq_sem, &par.pjc_sem_limitacao.bytes)
        .map_err(|e| format!("Falha ao gravar '{}': {e}", arq_sem.display()))?;
    fs::write(&arq_lim, &par.pjc_limitado.bytes)
        .map_err(|e| format!("Falha ao gravar '{}': {e}", arq_lim.display()))?;
    Ok((arq_sem, arq_lim))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gera_dois_calculos_com_e_sem_limitacao_rj_e_calcula_diferenca() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let req: RequisicaoFalencia =
            serde_json::from_str(include_str!("../exemplos/falencia_rj.json")).unwrap();
        let par = gerar_par_calculos(&req, &pacote).unwrap();

        let tot_sem: D = par.resumo_json["sem_limitacao"]["total_principal_e_fgts"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let tot_lim: D = par.resumo_json["limitado"]["total_principal_e_fgts"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let diff: D = par.resumo_json["diferenca_limitacao"]["total_geral"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let diff_princ: D = par.resumo_json["diferenca_limitacao"]["principal_com_juros"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();

        assert!(
            tot_sem > 450,
            "total deve incluir principal + juros + FGTS: sem={tot_sem}"
        );
        assert!(tot_sem > tot_lim, "sem={tot_sem} lim={tot_lim}");
        assert!(
            diff_princ > D::zero(),
            "diferenca principal_com_juros={diff_princ}"
        );
        assert_eq!(tot_sem - tot_lim, diff);
        assert!(par.pjc_sem_limitacao.bytes.starts_with(b"PK\x03\x04"));
        assert!(par.pjc_limitado.bytes.starts_with(b"PK\x03\x04"));
        assert!(par.pjc_limitado.xml.contains("Lei 11.101/2005"));
    }
}
