//! Atualização de liquidação em fase de execução com cronologia de alvarás, depósitos
//! recursais/judiciais, recolhimentos parciais (GPS, DARF, guias) e Modo Cálculo Externo.
//!
//! 100% em aritmética decimal exata (`BigDecimal` + arredondamento `HALF_EVEN`), sem anatocismo
//! (ADC 58 / Lei 14.905/2024 / Súmula 121 STF) e com imputação configurável (Proporcional,
//! Art. 354 CC — juros primeiro — ou principal primeiro).
use crate::{
    indices::{self, ConsultaIndices, Indice, RegraAcumulacao},
    motor::{Resultado, centavos, contexto, exato, positivo, reais},
    tabelas::Pacote,
};
use bigdecimal::{BigDecimal as D, Zero};
use chrono::{Days, NaiveDate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn zero() -> String {
    "0.00".into()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegimeAtualizacao {
    /// SELIC Receita Federal (ADC 58 — engloba correção e juros, sem juros adicionais).
    #[default]
    SelicFazenda,
    /// Lei 14.905/2024: correção pelo IPCA + juros diários da Taxa Legal (`TBJUROSTAXALEGAL`).
    IpcaTaxaLegal,
    /// IPCA-E mensal + juros simples opcionais (`taxa_juros_mensal`).
    Ipcae,
    /// Tabela Única JT mensal + juros simples opcionais (`taxa_juros_mensal`).
    TabelaUnicaJt,
    /// Sem correção automática por tabela (aplica apenas `taxa_juros_mensal` pro rata die, se > 0).
    Manual,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrdemImputacao {
    /// Deduz proporcionalmente do principal e dos juros acumulados (padrão PJe-Calc).
    #[default]
    Proporcional,
    /// Abate primeiro os juros de mora acumulados e depois o principal (art. 354 do Código Civil).
    JurosPrimeiro,
    /// Abate primeiro o principal e depois os juros acumulados.
    PrincipalPrimeiro,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoEventoPagamento {
    /// Alvará liberado diretamente ao reclamante.
    #[default]
    Alvara,
    /// Depósito recursal (art. 899 CLT) convertido em pagamento.
    DepositoRecursal,
    /// Depósito judicial em conta à disposição do juízo.
    DepositoJudicial,
    /// Recolhimento previdenciário (GPS / DARF previdenciário).
    GpsInss,
    /// Retenção/recolhimento de IRPF (DARF).
    DarfIrpf,
    /// Pagamento de honorários (sucumbenciais ou periciais).
    Honorarios,
    /// Recolhimento de custas judiciais (GRU).
    GuiaCustas,
    /// Depósito em conta vinculada do FGTS (GRF).
    FgtsGuia,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventoPagamento {
    /// Data do evento/liberação (AAAA-MM-DD).
    pub data: String,
    /// Tipo do pagamento ou liberação.
    #[serde(default)]
    pub tipo: TipoEventoPagamento,
    /// Descrição livre (ex.: "Alvará ID 9a2b3c", "Depósito recursal RO").
    #[serde(default)]
    pub descricao: String,
    /// Valor liberado ou recolhido em reais (centavos inteiros).
    pub valor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AtualizacaoExecucao {
    /// Data-base da liquidação homologada ou do cálculo externo (AAAA-MM-DD).
    pub data_base: String,
    /// Data final desejada para atualização do saldo remanescente (AAAA-MM-DD).
    pub data_atualizacao: String,
    /// Critério de atualização monetária e juros entre a data-base, os eventos e a data final.
    #[serde(default)]
    pub regime: RegimeAtualizacao,
    /// Taxa mensal de juros simples pro rata die (ex.: "1" para 1% a.m.), usada em IPCA-E, Tabela Única JT ou Manual.
    #[serde(default = "zero")]
    pub taxa_juros_mensal: String,
    /// Ignorar variações mensais negativas na atualização.
    #[serde(default)]
    pub ignorar_negativos: bool,
    /// Regra de abatimento entre principal e juros ao lançar alvarás ou depósitos.
    #[serde(default)]
    pub ordem_imputacao: OrdemImputacao,
    /// Quando verdadeiro, saldo excedente de alvará/depósito abate honorários, INSS, IRPF e custas antes de gerar sobra à reclamada.
    #[serde(default)]
    pub excedente_abate_outros_credores: bool,
    /// Principal corrigido na data-base (Modo Cálculo Externo ou importado do cálculo atual).
    #[serde(default = "zero")]
    pub principal: String,
    /// Juros acumulados até a data-base.
    #[serde(default = "zero")]
    pub juros: String,
    /// FGTS + multa rescisória na data-base.
    #[serde(default = "zero")]
    pub fgts: String,
    /// INSS cota do empregado na data-base (descontado do crédito do reclamante).
    #[serde(default = "zero")]
    pub inss_reclamante: String,
    /// INSS cota patronal/terceiros na data-base (a cargo do reclamado).
    #[serde(default = "zero")]
    pub inss_patronal: String,
    /// IRPF retido na data-base (descontado do crédito do reclamante).
    #[serde(default = "zero")]
    pub irpf: String,
    /// Honorários sucumbenciais e/ou periciais devidos pelo reclamado na data-base.
    #[serde(default = "zero")]
    pub honorarios: String,
    /// Custas judiciais devidas pelo reclamado na data-base.
    #[serde(default = "zero")]
    pub custas: String,
    /// Lista cronológica (ou fora de ordem — será ordenada por data) de alvarás, depósitos e guias pagas.
    #[serde(default)]
    pub eventos: Vec<EventoPagamento>,
}

#[derive(Clone, Default)]
struct Saldos {
    principal: D,
    juros: D,
    fgts: D,
    inss_reclamante: D,
    inss_patronal: D,
    irpf: D,
    honorarios: D,
    custas: D,
}

impl Saldos {
    fn bruto_reclamante(&self) -> D {
        &self.principal + &self.juros + &self.fgts
    }
    fn liquido_reclamante(&self) -> D {
        (self.bruto_reclamante() - &self.inss_reclamante - &self.irpf).max(D::zero())
    }
    fn total_reclamado(&self) -> D {
        &self.principal
            + &self.juros
            + &self.fgts
            + &self.inss_patronal
            + &self.honorarios
            + &self.custas
    }
    fn to_json(&self) -> Value {
        json!({
            "principal": reais(&self.principal),
            "juros": reais(&self.juros),
            "fgts": reais(&self.fgts),
            "inss_reclamante": reais(&self.inss_reclamante),
            "inss_patronal": reais(&self.inss_patronal),
            "irpf": reais(&self.irpf),
            "honorarios": reais(&self.honorarios),
            "custas": reais(&self.custas),
            "bruto_reclamante": reais(&self.bruto_reclamante()),
            "liquido_reclamante": reais(&self.liquido_reclamante()),
            "total_reclamado": reais(&self.total_reclamado()),
        })
    }
}

fn dinheiro(s: &str, campo: &str) -> Resultado<D> {
    let d = positivo(s, campo)?;
    if centavos(&d) != d {
        return Err(format!("{campo}: use centavos inteiros"));
    }
    Ok(d)
}

fn parse_iso(s: &str, campo: &str) -> Resultado<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
        .map_err(|_| format!("{campo}: informe uma data válida em AAAA-MM-DD"))
}

fn fator_mensal(
    pacote: &Pacote,
    indice: Indice,
    d_ini: NaiveDate,
    d_fim: NaiveDate,
    ignorar_negativos: bool,
) -> Resultado<D> {
    let m_ini = d_ini.format("%Y-%m").to_string();
    let m_fim = d_fim.format("%Y-%m").to_string();
    if m_fim <= m_ini {
        return Ok(D::from(1));
    }
    let consulta = ConsultaIndices {
        indice,
        inicio: m_ini.clone(),
        fim: m_fim,
        combinar_com: None,
        a_partir_de: None,
        transicoes: Vec::new(),
        fases_juros: Vec::new(),
        data_ajuizamento: None,
        data_liquidacao: None,
        incluir_juros_taxa_legal: false,
        juros_taxa_legal_a_partir_de: None,
        regra: RegraAcumulacao::MesSubsequente,
        ignorar_negativos,
        resumo: false,
    };
    let r = indices::calcular_com_pacote(&consulta, pacote)?;
    let f_str = r["fatores"][&m_ini]
        .as_str()
        .or_else(|| r["fator_total"].as_str())
        .unwrap_or("1");
    f_str
        .parse::<D>()
        .map_err(|_| "Fator de índice inválido retornado pela tabela.".into())
}

fn juros_taxa_legal_periodo(pacote: &Pacote, d_ini: NaiveDate, d_fim: NaiveDate) -> Resultado<D> {
    if d_fim <= d_ini {
        return Ok(D::zero());
    }
    let inicio_lei = NaiveDate::from_ymd_opt(2024, 8, 30).unwrap();
    let seg_ini = d_ini
        .checked_add_days(Days::new(1))
        .unwrap_or(d_ini)
        .max(inicio_lei);
    if d_fim < seg_ini {
        return Ok(D::zero());
    }
    let consulta = ConsultaIndices {
        indice: Indice::TaxaLegal,
        inicio: seg_ini.to_string(),
        fim: d_fim.to_string(),
        combinar_com: None,
        a_partir_de: None,
        transicoes: Vec::new(),
        fases_juros: Vec::new(),
        data_ajuizamento: None,
        data_liquidacao: None,
        incluir_juros_taxa_legal: false,
        juros_taxa_legal_a_partir_de: None,
        regra: RegraAcumulacao::MesVencimento,
        ignorar_negativos: true,
        resumo: true,
    };
    let r = indices::calcular_com_pacote(&consulta, pacote)?;
    let fator: D = r["fator_total"]
        .as_str()
        .unwrap_or("1")
        .parse()
        .unwrap_or_else(|_| D::from(1));
    Ok(contexto((fator - D::from(1)) * D::from(100)).max(D::zero()))
}

fn fator_e_juros_periodo(
    pacote: &Pacote,
    d_ini: NaiveDate,
    d_fim: NaiveDate,
    regime: RegimeAtualizacao,
    taxa_mensal: &D,
    ignorar_negativos: bool,
) -> Resultado<(D, D)> {
    if d_fim <= d_ini {
        return Ok((D::from(1), D::zero()));
    }
    let dias = (d_fim - d_ini).num_days();
    let juros_pro_rata = if taxa_mensal > &D::zero() {
        contexto(taxa_mensal * D::from(dias) / D::from(30))
    } else {
        D::zero()
    };

    match regime {
        RegimeAtualizacao::SelicFazenda => {
            let f = fator_mensal(
                pacote,
                Indice::SelicFazenda,
                d_ini,
                d_fim,
                ignorar_negativos,
            )?;
            Ok((f, D::zero()))
        }
        RegimeAtualizacao::IpcaTaxaLegal => {
            let f = fator_mensal(pacote, Indice::Ipca, d_ini, d_fim, ignorar_negativos)?;
            let j = juros_taxa_legal_periodo(pacote, d_ini, d_fim)?;
            Ok((f, j))
        }
        RegimeAtualizacao::Ipcae => {
            let f = fator_mensal(pacote, Indice::Ipcae, d_ini, d_fim, ignorar_negativos)?;
            Ok((f, juros_pro_rata))
        }
        RegimeAtualizacao::TabelaUnicaJt => {
            let f = fator_mensal(
                pacote,
                Indice::UnicaJtMensal,
                d_ini,
                d_fim,
                ignorar_negativos,
            )?;
            Ok((f, juros_pro_rata))
        }
        RegimeAtualizacao::Manual => Ok((D::from(1), juros_pro_rata)),
    }
}

fn aplicar_atualizacao_saldos(
    s: &mut Saldos,
    fator: &D,
    juros_pct: &D,
    regime: RegimeAtualizacao,
) -> D {
    let antes = s.total_reclamado();
    if fator != &D::from(1) {
        s.principal = centavos(&contexto(&s.principal * fator));
        // Sem anatocismo sob SELIC (juros pré-existentes não geram juros sobre juros).
        if regime != RegimeAtualizacao::SelicFazenda {
            s.juros = centavos(&contexto(&s.juros * fator));
        }
        s.fgts = centavos(&contexto(&s.fgts * fator));
        s.inss_reclamante = centavos(&contexto(&s.inss_reclamante * fator));
        s.inss_patronal = centavos(&contexto(&s.inss_patronal * fator));
        s.irpf = centavos(&contexto(&s.irpf * fator));
        s.honorarios = centavos(&contexto(&s.honorarios * fator));
        s.custas = centavos(&contexto(&s.custas * fator));
    }
    if juros_pct > &D::zero() {
        let j_princ = centavos(&contexto(&s.principal * juros_pct / 100));
        let j_hon = centavos(&contexto(&s.honorarios * juros_pct / 100));
        s.juros += j_princ;
        s.honorarios += j_hon;
    }
    (s.total_reclamado() - antes).max(D::zero())
}

fn abater_principal_e_juros(s: &mut Saldos, valor: &D, ordem: OrdemImputacao) -> (D, D) {
    let disponivel = &s.principal + &s.juros;
    if disponivel.is_zero() || valor.is_zero() {
        return (D::zero(), D::zero());
    }
    let aplicar = valor.clone().min(disponivel.clone());
    let (ab_p, ab_j) = match ordem {
        OrdemImputacao::Proporcional => {
            if aplicar >= disponivel {
                (s.principal.clone(), s.juros.clone())
            } else {
                let ab_j =
                    centavos(&contexto(&aplicar * &s.juros / &disponivel)).min(s.juros.clone());
                let ab_p = (&aplicar - &ab_j).min(s.principal.clone());
                (ab_p, ab_j)
            }
        }
        OrdemImputacao::JurosPrimeiro => {
            let ab_j = aplicar.clone().min(s.juros.clone());
            let ab_p = (&aplicar - &ab_j).min(s.principal.clone());
            (ab_p, ab_j)
        }
        OrdemImputacao::PrincipalPrimeiro => {
            let ab_p = aplicar.clone().min(s.principal.clone());
            let ab_j = (&aplicar - &ab_p).min(s.juros.clone());
            (ab_p, ab_j)
        }
    };
    s.principal -= &ab_p;
    s.juros -= &ab_j;
    (ab_p, ab_j)
}

/// Atualiza saldos em execução com cronologia exata de alvarás, depósitos e guias parciais.
pub fn calcular_com_pacote(p: &AtualizacaoExecucao, pacote: &Pacote) -> Resultado<Value> {
    let dt_base = parse_iso(&p.data_base, "data_base")?;
    let dt_fim = parse_iso(&p.data_atualizacao, "data_atualizacao")?;
    if dt_fim < dt_base {
        return Err("data_atualizacao: deve ser igual ou posterior a data_base".into());
    }
    let taxa_mensal = positivo(&p.taxa_juros_mensal, "taxa_juros_mensal")?;
    if taxa_mensal > 20 {
        return Err("taxa_juros_mensal: valor máximo permitido é 20% ao mês".into());
    }

    let inicial = Saldos {
        principal: dinheiro(&p.principal, "principal")?,
        juros: dinheiro(&p.juros, "juros")?,
        fgts: dinheiro(&p.fgts, "fgts")?,
        inss_reclamante: dinheiro(&p.inss_reclamante, "inss_reclamante")?,
        inss_patronal: dinheiro(&p.inss_patronal, "inss_patronal")?,
        irpf: dinheiro(&p.irpf, "irpf")?,
        honorarios: dinheiro(&p.honorarios, "honorarios")?,
        custas: dinheiro(&p.custas, "custas")?,
    };

    let mut eventos_ord: Vec<(NaiveDate, usize, &EventoPagamento, D)> =
        Vec::with_capacity(p.eventos.len());
    for (idx, ev) in p.eventos.iter().enumerate() {
        let dt = parse_iso(&ev.data, &format!("eventos[{idx}].data"))?;
        if dt < dt_base || dt > dt_fim {
            return Err(format!(
                "eventos[{idx}].data ({dt}): deve estar entre data_base ({dt_base}) e data_atualizacao ({dt_fim})"
            ));
        }
        let val = dinheiro(&ev.valor, &format!("eventos[{idx}].valor"))?;
        if val.is_zero() {
            return Err(format!(
                "eventos[{idx}].valor: informe um valor maior que zero"
            ));
        }
        eventos_ord.push((dt, idx, ev, val));
    }
    eventos_ord.sort_by_key(|(dt, idx, _, _)| (*dt, *idx));

    let mut s = inicial.clone();
    let mut cursor = dt_base;
    let mut total_acrescimos = D::zero();
    let mut total_pago = D::zero();
    let mut excedente_total = D::zero();
    let mut extrato: Vec<Value> = Vec::new();

    for (dt_ev, _, ev, val) in eventos_ord {
        let (fator, juros_pct) = fator_e_juros_periodo(
            pacote,
            cursor,
            dt_ev,
            p.regime,
            &taxa_mensal,
            p.ignorar_negativos,
        )?;
        let acresc = aplicar_atualizacao_saldos(&mut s, &fator, &juros_pct, p.regime);
        total_acrescimos += &acresc;
        let saldo_antes = s.total_reclamado();

        let mut resto = val.clone();
        let mut ab_principal = D::zero();
        let mut ab_juros = D::zero();
        let mut ab_fgts = D::zero();
        let mut ab_inss_rec = D::zero();
        let mut ab_inss_pat = D::zero();
        let mut ab_irpf = D::zero();
        let mut ab_hon = D::zero();
        let mut ab_custas = D::zero();

        match ev.tipo {
            TipoEventoPagamento::Alvara
            | TipoEventoPagamento::DepositoRecursal
            | TipoEventoPagamento::DepositoJudicial => {
                let (p_ab, j_ab) = abater_principal_e_juros(&mut s, &resto, p.ordem_imputacao);
                ab_principal = p_ab;
                ab_juros = j_ab;
                resto -= &ab_principal + &ab_juros;
                if resto > D::zero() && s.fgts > D::zero() {
                    let take = resto.clone().min(s.fgts.clone());
                    s.fgts -= &take;
                    ab_fgts = take.clone();
                    resto -= take;
                }
                if p.excedente_abate_outros_credores && resto > D::zero() {
                    let take = resto.clone().min(s.honorarios.clone());
                    s.honorarios -= &take;
                    ab_hon = take.clone();
                    resto -= take;

                    let take = resto.clone().min(s.inss_reclamante.clone());
                    s.inss_reclamante -= &take;
                    ab_inss_rec = take.clone();
                    resto -= take;

                    let take = resto.clone().min(s.inss_patronal.clone());
                    s.inss_patronal -= &take;
                    ab_inss_pat = take.clone();
                    resto -= take;

                    let take = resto.clone().min(s.irpf.clone());
                    s.irpf -= &take;
                    ab_irpf = take.clone();
                    resto -= take;

                    let take = resto.clone().min(s.custas.clone());
                    s.custas -= &take;
                    ab_custas = take.clone();
                    resto -= take;
                }
            }
            TipoEventoPagamento::FgtsGuia => {
                let take = resto.clone().min(s.fgts.clone());
                s.fgts -= &take;
                ab_fgts = take.clone();
                resto -= take;
            }
            TipoEventoPagamento::GpsInss => {
                let take_r = resto.clone().min(s.inss_reclamante.clone());
                s.inss_reclamante -= &take_r;
                ab_inss_rec = take_r.clone();
                resto -= take_r;

                let take_p = resto.clone().min(s.inss_patronal.clone());
                s.inss_patronal -= &take_p;
                ab_inss_pat = take_p.clone();
                resto -= take_p;
            }
            TipoEventoPagamento::DarfIrpf => {
                let take = resto.clone().min(s.irpf.clone());
                s.irpf -= &take;
                ab_irpf = take.clone();
                resto -= take;
            }
            TipoEventoPagamento::Honorarios => {
                let take = resto.clone().min(s.honorarios.clone());
                s.honorarios -= &take;
                ab_hon = take.clone();
                resto -= take;
            }
            TipoEventoPagamento::GuiaCustas => {
                let take = resto.clone().min(s.custas.clone());
                s.custas -= &take;
                ab_custas = take.clone();
                resto -= take;
            }
        }

        let abatido_efetivo = &val - &resto;
        total_pago += &abatido_efetivo;
        excedente_total += &resto;

        extrato.push(json!({
            "data_inicio_segmento": cursor.to_string(),
            "data_evento": dt_ev.to_string(),
            "tipo": ev.tipo,
            "descricao": if ev.descricao.trim().is_empty() { format!("{:?}", ev.tipo) } else { ev.descricao.trim().to_owned() },
            "fator_correcao": exato(&fator),
            "juros_percentual_periodo": exato(&juros_pct),
            "acrescimo_periodo": reais(&acresc),
            "saldo_reclamado_antes": reais(&saldo_antes),
            "valor_informado": reais(&val),
            "valor_abatido": reais(&abatido_efetivo),
            "excedente": reais(&resto),
            "abatimento": {
                "principal": reais(&ab_principal),
                "juros": reais(&ab_juros),
                "fgts": reais(&ab_fgts),
                "inss_reclamante": reais(&ab_inss_rec),
                "inss_patronal": reais(&ab_inss_pat),
                "irpf": reais(&ab_irpf),
                "honorarios": reais(&ab_hon),
                "custas": reais(&ab_custas),
            },
            "saldo_reclamado_depois": reais(&s.total_reclamado()),
        }));
        cursor = dt_ev;
    }

    // Trecho final: do último evento (ou data-base) até data_atualizacao
    let (fator_final, juros_final) = fator_e_juros_periodo(
        pacote,
        cursor,
        dt_fim,
        p.regime,
        &taxa_mensal,
        p.ignorar_negativos,
    )?;
    let acresc_final = aplicar_atualizacao_saldos(&mut s, &fator_final, &juros_final, p.regime);
    total_acrescimos += &acresc_final;
    if dt_fim > cursor || extrato.is_empty() {
        extrato.push(json!({
            "data_inicio_segmento": cursor.to_string(),
            "data_evento": dt_fim.to_string(),
            "tipo": "atualizacao_final",
            "descricao": "Atualização do saldo remanescente até a data-alvo",
            "fator_correcao": exato(&fator_final),
            "juros_percentual_periodo": exato(&juros_final),
            "acrescimo_periodo": reais(&acresc_final),
            "saldo_reclamado_antes": reais(&(s.total_reclamado() - &acresc_final).max(D::zero())),
            "valor_informado": "0.00",
            "valor_abatido": "0.00",
            "excedente": "0.00",
            "saldo_reclamado_depois": reais(&s.total_reclamado()),
        }));
    }

    Ok(json!({
        "data_base": dt_base.to_string(),
        "data_atualizacao": dt_fim.to_string(),
        "regime": p.regime,
        "ordem_imputacao": p.ordem_imputacao,
        "moeda": "BRL",
        "saldos_iniciais": inicial.to_json(),
        "saldos_finais": s.to_json(),
        "resumo": {
            "total_inicial_reclamado": reais(&inicial.total_reclamado()),
            "total_acrescimos": reais(&total_acrescimos),
            "total_ja_pago": reais(&total_pago),
            "excedente_a_devolver": reais(&excedente_total),
            "liquido_remanescente_reclamante": reais(&s.liquido_reclamante()),
            "total_remanescente_reclamado": reais(&s.total_reclamado()),
            "quitado": s.total_reclamado().is_zero(),
        },
        "extrato": extrato,
        "escopo": "Atualização em fase de execução com cronologia exata de alvarás, depósitos recursais/judiciais e guias parciais. Compatível com Modo Cálculo Externo."
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atualiza_execucao_com_alvara_deposito_recursal_e_taxa_legal() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let req: AtualizacaoExecucao = serde_json::from_value(json!({
            "data_base": "2026-01-31",
            "data_atualizacao": "2026-06-30",
            "regime": "ipca_taxa_legal",
            "ordem_imputacao": "juros_primeiro",
            "principal": "10000.00",
            "juros": "1000.00",
            "fgts": "1120.00",
            "inss_reclamante": "600.00",
            "inss_patronal": "2000.00",
            "irpf": "250.00",
            "honorarios": "1000.00",
            "custas": "220.00",
            "eventos": [
                {
                    "data": "2026-03-31",
                    "tipo": "deposito_recursal",
                    "descricao": "Depósito recursal RO",
                    "valor": "5000.00"
                },
                {
                    "data": "2026-05-15",
                    "tipo": "guia_custas",
                    "descricao": "GRU custas",
                    "valor": "220.00"
                }
            ]
        }))
        .unwrap();

        let r = calcular_com_pacote(&req, &pacote).unwrap();
        assert_eq!(r["extrato"].as_array().unwrap().len(), 3);
        // No 1º evento (JurosPrimeiro), os juros acumulados são integralmente quitados antes do principal
        let ab_j: D = r["extrato"][0]["abatimento"]["juros"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let ab_p: D = r["extrato"][0]["abatimento"]["principal"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(ab_j > 1000);
        assert_eq!(ab_j + ab_p, D::from(5000));
        assert_eq!(r["resumo"]["total_ja_pago"], "5220.00");
        assert_eq!(r["resumo"]["quitado"], false);
    }

    #[test]
    fn quitacao_total_com_excedente_a_devolver_e_imputacao_proporcional() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let req: AtualizacaoExecucao = serde_json::from_value(json!({
            "data_base": "2026-06-01",
            "data_atualizacao": "2026-06-01",
            "regime": "manual",
            "ordem_imputacao": "proporcional",
            "excedente_abate_outros_credores": true,
            "principal": "8000.00",
            "juros": "2000.00",
            "honorarios": "1000.00",
            "custas": "200.00",
            "eventos": [
                {
                    "data": "2026-06-01",
                    "tipo": "deposito_judicial",
                    "descricao": "Depósito integral",
                    "valor": "12000.00"
                }
            ]
        }))
        .unwrap();

        let r = calcular_com_pacote(&req, &pacote).unwrap();
        assert_eq!(r["resumo"]["total_ja_pago"], "11200.00");
        assert_eq!(r["resumo"]["excedente_a_devolver"], "800.00");
        assert_eq!(r["resumo"]["total_remanescente_reclamado"], "0.00");
        assert_eq!(r["resumo"]["quitado"], true);
    }
}
