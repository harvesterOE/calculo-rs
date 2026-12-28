//! Fechamento de liquidação: multa do FGTS, honorários sucumbenciais, custas judiciais
//! (piso oficial e teto pós-Reforma de 4× teto RGPS) e resumo reclamante/reclamado.
use crate::{
    motor::{Resultado, centavos, competencia, contexto, exato, positivo, reais},
    tabelas::Pacote,
};
use bigdecimal::{BigDecimal as D, Zero};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn zero() -> String {
    "0".into()
}
fn sim() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BaseHonorarios {
    /// Bruto devido ao reclamante (principal com juros + parcelas que compõem o principal).
    Bruto,
    /// Bruto devido ao reclamante descontada a contribuição previdenciária do segurado.
    #[default]
    BrutoMenosInss,
    /// Bruto devido ao reclamante descontados INSS do segurado e previdência privada.
    BrutoMenosInssEPrevidencia,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DevedorItem {
    #[default]
    Reclamado,
    Reclamante,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoHonorarioItem {
    #[default]
    Sucumbencial,
    Pericial,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemMultaFechamento {
    /// Descrição (ex.: "Indenização por dano moral (Súmula 439 TST)", "Multa art. 467 CLT").
    pub descricao: String,
    /// Valor principal corrigido em reais.
    pub valor_corrigido: String,
    /// Juros de mora em reais (ex.: desde o ajuizamento na Súmula 439 TST). Padrão "0".
    #[serde(default = "zero")]
    pub juros_mora: String,
    /// Parte devedora: reclamado (padrão) ou reclamante (descontado do crédito).
    #[serde(default)]
    pub devedor: DevedorItem,
    /// Quando devedor=reclamado, define se compõe o bruto devido ao reclamante (padrão true).
    #[serde(default = "sim")]
    pub compoe_bruto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemHonorarioFechamento {
    /// Descrição (ex.: "Honorários periciais contábeis", "Honorários sucumbenciais recíprocos").
    pub descricao: String,
    /// Natureza: sucumbencial (padrão) ou pericial.
    #[serde(default)]
    pub tipo: TipoHonorarioItem,
    /// Parte devedora: reclamado (padrão) ou reclamante.
    #[serde(default)]
    pub devedor: DevedorItem,
    /// Percentual opcional (ex.: "10"). Se omitido, usa valor_fixo.
    pub percentual: Option<String>,
    /// Valor fixo opcional em reais (ex.: "2500.00" para honorários periciais).
    pub valor_fixo: Option<String>,
    /// Base específica opcional em reais quando percentual é informado (se omitida, usa a base de honorários do cálculo).
    pub base_calculo: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fechamento {
    /// Competência de liquidação AAAA-MM usada para buscar piso de custas e teto do RGPS (4× para o teto de custas).
    pub competencia_liquidacao: String,
    /// Principal corrigido somado aos juros (em reais).
    pub principal_com_juros: String,
    /// Diferença de FGTS corrigida (e com juros, se aplicável) em reais. Padrão "0".
    #[serde(default = "zero")]
    pub fgts_corrigido: String,
    /// Base para a multa rescisória do FGTS (saldo + depósitos corrigidos). Se omitido, usa fgts_corrigido.
    pub base_multa_fgts: Option<String>,
    /// Alíquota da multa do FGTS: "0", "20" ou "40". Padrão "0".
    #[serde(default = "zero")]
    pub aliquota_multa_fgts: String,
    /// Se verdadeiro, calcula multa de 50% do art. 467 da CLT sobre a multa do FGTS. Padrão falso.
    #[serde(default)]
    pub multa_art_467_fgts: bool,
    /// Se verdadeiro, FGTS e suas multas compõem o bruto devido ao reclamante (padrão verdadeiro, como no PJe-Calc).
    #[serde(default = "sim")]
    pub fgts_compoe_principal: bool,
    /// Outras multas ou indenizações devidas ao reclamante já atualizadas. Padrão "0".
    #[serde(default = "zero")]
    pub outras_parcelas_reclamante: String,
    /// Contribuição previdenciária descontada do reclamante. Padrão "0".
    #[serde(default = "zero")]
    pub inss_reclamante: String,
    /// Contribuição previdenciária a cargo do reclamado (patronal/SAT/terceiros). Padrão "0".
    #[serde(default = "zero")]
    pub inss_reclamado: String,
    /// IRPF retido do reclamante. Padrão "0".
    #[serde(default = "zero")]
    pub irpf_reclamante: String,
    /// Previdência privada descontada do reclamante. Padrão "0".
    #[serde(default = "zero")]
    pub previdencia_privada: String,
    /// Pensão alimentícia descontada do reclamante. Padrão "0".
    #[serde(default = "zero")]
    pub pensao_alimenticia: String,
    /// Percentual de honorários sucumbenciais a cargo do reclamado (ex.: "10" ou "15"). Padrão "0".
    #[serde(default = "zero")]
    pub honorarios_percentual: String,
    /// Base de apuração dos honorários percentuais. Padrão bruto_menos_inss.
    #[serde(default)]
    pub base_honorarios: BaseHonorarios,
    /// Valor fixo de honorários a cargo do reclamado (substitui honorarios_percentual se informado).
    pub honorarios_fixos: Option<String>,
    /// Honorários sucumbenciais a cargo do reclamante a descontar do crédito, se houver. Padrão "0".
    #[serde(default = "zero")]
    pub honorarios_reclamante: String,
    /// Se verdadeiro, apura custas de conhecimento (2%) com piso oficial e teto pós-Reforma. Padrão verdadeiro.
    #[serde(default = "sim")]
    pub calcular_custas: bool,
    /// Se verdadeiro, aplica o teto de custas da Lei 13.467/2017 (4× o teto do RGPS, OJ 105 II SEEx/TRT4). Padrão verdadeiro.
    #[serde(default = "sim")]
    pub aplicar_teto_custas_reforma: bool,
    /// Custas já recolhidas na fase de conhecimento a abater para apuração de complementação (OJ 105 I SEEx/TRT4). Padrão "0".
    #[serde(default = "zero")]
    pub custas_pagas_anteriormente: String,
    /// Lista opcional de multas e indenizações detalhadas (ex.: dano moral Súmula 439, multa art. 467, litigância de má-fé).
    #[serde(default)]
    pub multas_indenizacoes: Vec<ItemMultaFechamento>,
    /// Lista opcional de honorários adicionais (periciais, sucumbenciais recíprocos ou múltiplos credores).
    #[serde(default)]
    pub honorarios_extras: Vec<ItemHonorarioFechamento>,
}

fn dinheiro(s: &str, campo: &str) -> Resultado<D> {
    let d = positivo(s, campo)?;
    if centavos(&d) != d {
        return Err(format!("{campo}: use centavos inteiros"));
    }
    Ok(d)
}

fn campo_tabela(r: &Value, nome: &str) -> Resultado<D> {
    positivo(
        r[nome]
            .as_str()
            .ok_or_else(|| format!("Tabela sem {nome}"))?,
        nome,
    )
}

fn piso_e_teto_custas(pacote: &Pacote, mes: &str) -> Resultado<(D, D, D)> {
    let custas = pacote.consultar(Some("custas"), Some(mes))?;
    let registros_custas = custas["registros"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| format!("Nenhum parâmetro de custas vigente em {mes}."))?;
    // Seleciona o último registro vigente no mês (ordenado por início de vigência).
    let reg_custas = registros_custas.last().unwrap();
    let piso = campo_tabela(reg_custas, "RVLPISOCUSTASCONHECIMENTO")?;

    let inss = pacote.consultar(Some("inss"), Some(mes))?;
    if inss["quantidade"] != 1 {
        return Err(format!(
            "É necessário um registro de inss em {mes} para determinar o teto do RGPS."
        ));
    }
    let teto_rgps = campo_tabela(&inss["registros"][0], "RVLTETOBENEFICIO")?;
    let teto_custas = contexto(&teto_rgps * D::from(4));
    Ok((piso, teto_rgps, teto_custas))
}

pub fn calcular_com_pacote(p: &Fechamento, pacote: &Pacote) -> Resultado<Value> {
    competencia(&p.competencia_liquidacao)?;
    let principal = dinheiro(&p.principal_com_juros, "principal_com_juros")?;
    let fgts = dinheiro(&p.fgts_corrigido, "fgts_corrigido")?;
    let base_multa = match &p.base_multa_fgts {
        Some(s) => dinheiro(s, "base_multa_fgts")?,
        None => fgts.clone(),
    };
    let aliq_multa = match p.aliquota_multa_fgts.as_str() {
        "0" => 0,
        "20" => 20,
        "40" => 40,
        _ => return Err("aliquota_multa_fgts: use \"0\", \"20\" ou \"40\"".into()),
    };
    let multa_fgts = centavos(&contexto(&base_multa * aliq_multa / 100));
    let multa_467 = if p.multa_art_467_fgts {
        centavos(&contexto(&multa_fgts * 50 / 100))
    } else {
        D::zero()
    };
    let total_fgts = &fgts + &multa_fgts + &multa_467;

    let outras = dinheiro(&p.outras_parcelas_reclamante, "outras_parcelas_reclamante")?;
    let inss_rec = dinheiro(&p.inss_reclamante, "inss_reclamante")?;
    let inss_pat = dinheiro(&p.inss_reclamado, "inss_reclamado")?;
    let irpf = dinheiro(&p.irpf_reclamante, "irpf_reclamante")?;
    let prev_priv = dinheiro(&p.previdencia_privada, "previdencia_privada")?;
    let pensao = dinheiro(&p.pensao_alimenticia, "pensao_alimenticia")?;
    let mut hon_rec = dinheiro(&p.honorarios_reclamante, "honorarios_reclamante")?;

    // Multas e indenizações detalhadas (ex.: Dano Moral Súmula 439, Multa 467, Má-fé)
    let mut multas_rec_bruto_corr = D::zero();
    let mut multas_rec_bruto_juros = D::zero();
    let mut multas_rec_fora_bruto = D::zero();
    let mut multas_desc_reclamante = D::zero();
    let mut itens_multas_json = Vec::with_capacity(p.multas_indenizacoes.len());
    for (idx, m) in p.multas_indenizacoes.iter().enumerate() {
        let vc = dinheiro(
            &m.valor_corrigido,
            &format!("multas_indenizacoes[{idx}].valor_corrigido"),
        )?;
        let jm = dinheiro(
            &m.juros_mora,
            &format!("multas_indenizacoes[{idx}].juros_mora"),
        )?;
        let tot = &vc + &jm;
        match m.devedor {
            DevedorItem::Reclamado => {
                if m.compoe_bruto {
                    multas_rec_bruto_corr += &vc;
                    multas_rec_bruto_juros += &jm;
                } else {
                    multas_rec_fora_bruto += &tot;
                }
            }
            DevedorItem::Reclamante => {
                multas_desc_reclamante += &tot;
            }
        }
        itens_multas_json.push(json!({
            "descricao": m.descricao.trim(),
            "devedor": m.devedor,
            "compoe_bruto": m.compoe_bruto,
            "valor_corrigido": reais(&vc),
            "juros_mora": reais(&jm),
            "total": reais(&tot),
        }));
    }
    let multas_rec_bruto = &multas_rec_bruto_corr + &multas_rec_bruto_juros;
    let multas_devidas_reclamado = &multas_rec_bruto + &multas_rec_fora_bruto;

    let bruto_reclamante = &principal
        + &outras
        + &multas_rec_bruto
        + if p.fgts_compoe_principal {
            total_fgts.clone()
        } else {
            D::zero()
        };

    let base_hon_padrao = match p.base_honorarios {
        BaseHonorarios::Bruto => bruto_reclamante.clone(),
        BaseHonorarios::BrutoMenosInss => (&bruto_reclamante - &inss_rec).max(D::zero()),
        BaseHonorarios::BrutoMenosInssEPrevidencia => {
            (&bruto_reclamante - &inss_rec - &prev_priv).max(D::zero())
        }
    };

    // Honorários sucumbenciais (MaquinaDeCalculoDeHonorarios):
    let (hon_base, mut hon_reclamado, hon_criterio) = if let Some(fixo) = &p.honorarios_fixos {
        let v = dinheiro(fixo, "honorarios_fixos")?;
        (D::zero(), v, "informado")
    } else {
        let pct = positivo(&p.honorarios_percentual, "honorarios_percentual")?;
        if pct > 100 {
            return Err("honorarios_percentual: deve estar entre 0 e 100".into());
        }
        let valor = centavos(&contexto(&base_hon_padrao * &pct / 100));
        (base_hon_padrao.clone(), valor, "calculado")
    };

    // Honorários extras (periciais, sucumbenciais recíprocos ou adicionais)
    let mut hon_periciais_reclamado = D::zero();
    let mut itens_hon_json = Vec::with_capacity(p.honorarios_extras.len());
    for (idx, h) in p.honorarios_extras.iter().enumerate() {
        let val = if let Some(fixo) = &h.valor_fixo {
            dinheiro(fixo, &format!("honorarios_extras[{idx}].valor_fixo"))?
        } else if let Some(pct_s) = &h.percentual {
            let pct = positivo(pct_s, &format!("honorarios_extras[{idx}].percentual"))?;
            if pct > 100 {
                return Err(format!(
                    "honorarios_extras[{idx}].percentual: deve estar entre 0 e 100"
                ));
            }
            let b = match &h.base_calculo {
                Some(bs) => dinheiro(bs, &format!("honorarios_extras[{idx}].base_calculo"))?,
                None => base_hon_padrao.clone(),
            };
            centavos(&contexto(&b * &pct / 100))
        } else {
            return Err(format!(
                "honorarios_extras[{idx}]: informe percentual ou valor_fixo"
            ));
        };
        match h.devedor {
            DevedorItem::Reclamado => {
                if h.tipo == TipoHonorarioItem::Pericial {
                    hon_periciais_reclamado += &val;
                }
                hon_reclamado += &val;
            }
            DevedorItem::Reclamante => {
                hon_rec += &val;
            }
        }
        itens_hon_json.push(json!({
            "descricao": h.descricao.trim(),
            "tipo": h.tipo,
            "devedor": h.devedor,
            "valor": reais(&val),
        }));
    }

    // Custas judiciais de conhecimento (MaquinaDeCalculoDeCustas + CustasJudiciais + OJ 105 SEEx/TRT4):
    // 2% sobre o bruto da condenação, sujeito ao piso (se > 0) e ao teto de 4× RGPS pós-Reforma.
    let custas_pagas = dinheiro(&p.custas_pagas_anteriormente, "custas_pagas_anteriormente")?;
    let custas_info = if p.calcular_custas {
        let (piso, teto_rgps, teto_reforma) =
            piso_e_teto_custas(pacote, &p.competencia_liquidacao)?;
        let base_custas = &principal + &total_fgts + &outras + &multas_devidas_reclamado;
        let bruto_2pct = contexto(&base_custas * 2 / 100);
        let mut valor = bruto_2pct.clone();
        let mut piso_aplicado = false;
        let mut teto_aplicado = false;
        if !valor.is_zero() && valor < piso {
            valor = piso.clone();
            piso_aplicado = true;
        }
        if p.aplicar_teto_custas_reforma && valor > teto_reforma {
            valor = teto_reforma.clone();
            teto_aplicado = true;
        }
        let devido = centavos(&valor);
        let complementar = (&devido - &custas_pagas).max(D::zero());
        json!({
            "apuradas": true,
            "base": reais(&base_custas),
            "aliquota_percentual": "2",
            "valor_antes_limites": exato(&bruto_2pct),
            "piso_oficial": reais(&piso),
            "teto_rgps": reais(&teto_rgps),
            "teto_reforma": reais(&teto_reforma),
            "piso_aplicado": piso_aplicado,
            "teto_aplicado": teto_aplicado,
            "devido": reais(&devido),
            "pagas_anteriormente": reais(&custas_pagas),
            "complementar_a_recolher": reais(&complementar),
        })
    } else {
        json!({"apuradas": false, "devido": "0.00", "pagas_anteriormente": reais(&custas_pagas), "complementar_a_recolher": "0.00"})
    };
    let custas_valor = positivo(
        custas_info["complementar_a_recolher"].as_str().unwrap(),
        "custas",
    )?;

    let descontos_reclamante =
        &inss_rec + &irpf + &prev_priv + &pensao + &hon_rec + &multas_desc_reclamante;
    let saldo_reclamante = &bruto_reclamante - &descontos_reclamante;
    let liquido_reclamante = saldo_reclamante.clone().max(D::zero());
    let total_reclamado = &principal
        + &total_fgts
        + &outras
        + &multas_devidas_reclamado
        + &inss_pat
        + &hon_reclamado
        + &custas_valor;

    Ok(json!({
        "competencia_liquidacao": p.competencia_liquidacao,
        "moeda": "BRL",
        "fgts": {
            "depositos_corrigidos": reais(&fgts),
            "base_multa": reais(&base_multa),
            "aliquota_multa_percentual": p.aliquota_multa_fgts,
            "multa_fgts": reais(&multa_fgts),
            "multa_art_467_fgts": reais(&multa_467),
            "total_fgts": reais(&total_fgts),
            "compoe_principal": p.fgts_compoe_principal,
        },
        "multas_indenizacoes": {
            "devido_reclamante_bruto": reais(&multas_rec_bruto),
            "devido_reclamante_bruto_corrigido": reais(&multas_rec_bruto_corr),
            "devido_reclamante_bruto_juros": reais(&multas_rec_bruto_juros),
            "devido_reclamado_fora_bruto": reais(&multas_rec_fora_bruto),
            "desconto_reclamante": reais(&multas_desc_reclamante),
            "itens": itens_multas_json,
        },
        "honorarios": {
            "criterio": hon_criterio,
            "percentual": if hon_criterio == "calculado" { Some(&p.honorarios_percentual) } else { None },
            "base": reais(&hon_base),
            "devido_reclamado": reais(&hon_reclamado),
            "periciais_reclamado": reais(&hon_periciais_reclamado),
            "desconto_reclamante": reais(&hon_rec),
            "itens_extras": itens_hon_json,
        },
        "custas": custas_info,
        "resumo": {
            "bruto_reclamante": reais(&bruto_reclamante),
            "descontos_reclamante": reais(&descontos_reclamante),
            "liquido_reclamante": reais(&liquido_reclamante),
            "saldo_reclamante_sem_piso_zero": reais(&saldo_reclamante),
            "inss_total": reais(&(&inss_rec + &inss_pat)),
            "irpf_reclamante": reais(&irpf),
            "previdencia_privada": reais(&prev_priv),
            "pensao_alimenticia": reais(&pensao),
            "honorarios_reclamante": reais(&hon_rec),
            "multas_reclamante_desconto": reais(&multas_desc_reclamante),
            "multas_indenizacoes_reclamante": reais(&multas_rec_bruto),
            "custas_reclamado": reais(&custas_valor),
            "honorarios_reclamado": reais(&hon_reclamado),
            "honorarios_periciais_reclamado": reais(&hon_periciais_reclamado),
            "total_reclamado": reais(&total_reclamado),
        },
        "escopo": "Fechamento consolidado a partir de totais já atualizados. Suporta multas/indenizações (inclusive dano moral Súmula 439), honorários múltiplos (sucumbenciais, recíprocos e periciais), previdência privada, pensão alimentícia e custas de 2% com piso oficial e teto de 4× RGPS pós-Reforma."
    }))
}

pub fn calcular(p: &Fechamento, bytes: &[u8]) -> Resultado<Value> {
    calcular_com_pacote(p, &Pacote::abrir(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_req() -> Fechamento {
        serde_json::from_value(json!({
            "competencia_liquidacao": "2026-01",
            "principal_com_juros": "10000.00",
            "fgts_corrigido": "800.00",
            "aliquota_multa_fgts": "40",
            "inss_reclamante": "600.00",
            "inss_reclamado": "2000.00",
            "irpf_reclamante": "250.00",
            "honorarios_percentual": "10"
        }))
        .unwrap()
    }

    #[test]
    fn calcula_multa_honorarios_custas_e_totais() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let r = calcular_com_pacote(&base_req(), &pacote).unwrap();
        assert_eq!(r["fgts"]["multa_fgts"], "320.00");
        assert_eq!(r["fgts"]["total_fgts"], "1120.00");
        // bruto_reclamante = 10000 + 1120 = 11120; base hon (bruto_menos_inss) = 10520 -> 10% = 1052.00
        assert_eq!(r["honorarios"]["devido_reclamado"], "1052.00");
        // custas = 2% de 11120 = 222.40 (acima do piso 10.64 e abaixo do teto 33902.20)
        assert_eq!(r["custas"]["devido"], "222.40");
        assert_eq!(r["custas"]["teto_reforma"], "33902.20");
        assert_eq!(r["resumo"]["liquido_reclamante"], "10270.00");
        assert_eq!(r["resumo"]["total_reclamado"], "14394.40");
    }

    #[test]
    fn aplica_piso_teto_e_zero_nas_custas() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        // Base pequena -> piso R$ 10,64
        let mut p = base_req();
        p.principal_com_juros = "100.00".into();
        p.fgts_corrigido = "0".into();
        p.aliquota_multa_fgts = "0".into();
        let r = calcular_com_pacote(&p, &pacote).unwrap();
        assert_eq!(r["custas"]["devido"], "10.64");
        assert_eq!(r["custas"]["piso_aplicado"], true);

        // Base zero -> custas zero (não aplica piso)
        p.principal_com_juros = "0".into();
        let r = calcular_com_pacote(&p, &pacote).unwrap();
        assert_eq!(r["custas"]["devido"], "0.00");
        assert_eq!(r["custas"]["piso_aplicado"], false);

        // Base milionária -> teto pós-Reforma (4 × 8475.55 = 33902.20)
        p.principal_com_juros = "3000000.00".into();
        let r = calcular_com_pacote(&p, &pacote).unwrap();
        assert_eq!(r["custas"]["devido"], "33902.20");
        assert_eq!(r["custas"]["teto_aplicado"], true);

        // Sem teto pós-Reforma -> 2% integral = 60000.00
        p.aplicar_teto_custas_reforma = false;
        let r = calcular_com_pacote(&p, &pacote).unwrap();
        assert_eq!(r["custas"]["devido"], "60000.00");
        assert_eq!(r["custas"]["teto_aplicado"], false);
    }

    #[test]
    fn multas_sumula_439_e_honorarios_periciais_e_reciprocos_conciliam() {
        let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let mut p = base_req();
        p.multas_indenizacoes = vec![ItemMultaFechamento {
            descricao: "Indenização por dano moral (Súmula 439 TST)".into(),
            valor_corrigido: "5000.00".into(),
            juros_mora: "400.00".into(),
            devedor: DevedorItem::Reclamado,
            compoe_bruto: true,
        }];
        p.honorarios_extras = vec![
            ItemHonorarioFechamento {
                descricao: "Honorários periciais contábeis".into(),
                tipo: TipoHonorarioItem::Pericial,
                devedor: DevedorItem::Reclamado,
                percentual: None,
                valor_fixo: Some("2500.00".into()),
                base_calculo: None,
            },
            ItemHonorarioFechamento {
                descricao: "Honorários sucumbenciais recíprocos (art. 791-A)".into(),
                tipo: TipoHonorarioItem::Sucumbencial,
                devedor: DevedorItem::Reclamante,
                percentual: None,
                valor_fixo: Some("800.00".into()),
                base_calculo: None,
            },
        ];
        p.pensao_alimenticia = "500.00".into();
        let r = calcular_com_pacote(&p, &pacote).unwrap();
        // Bruto = 10000 + 1120 + 5400 = 16520.00
        assert_eq!(r["resumo"]["bruto_reclamante"], "16520.00");
        // Descontos reclamante = 600 + 250 + 500 (pensão) + 800 (hon rec) = 2150.00
        assert_eq!(r["resumo"]["descontos_reclamante"], "2150.00");
        assert_eq!(r["resumo"]["liquido_reclamante"], "14370.00");
        // Honorários reclamado = 10%*(16520-600) = 1592.00 + 2500.00 periciais = 4092.00
        assert_eq!(r["resumo"]["honorarios_periciais_reclamado"], "2500.00");
        assert_eq!(r["resumo"]["honorarios_reclamado"], "4092.00");
    }
}
