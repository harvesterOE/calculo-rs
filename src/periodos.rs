//! Contagem civil inclusiva. As referências ao bytecode estão em docs/periodos.md.
use crate::{
    motor::{calcular_devido, positivo, reais},
    tabelas::Pacote,
};
use bigdecimal::{BigDecimal as Decimal, Zero};
use chrono::{Datelike, Days, Months, NaiveDate as Data, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Período de um vínculo contínuo. Não informe nomes nem documentos.
#[derive(Deserialize, Serialize, schemars::JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct Periodo {
    /// Primeiro dia do vínculo em AAAA-MM-DD.
    pub admissao: String,
    /// Último dia, antes de eventual projeção do aviso, em AAAA-MM-DD.
    pub demissao: String,
    /// Se falso, os sábados contam como repouso.
    pub sabado_util: bool,
    /// Estende o período para contagem de avos. Não acrescenta dias de trabalho.
    #[serde(default)]
    pub projetar_aviso: bool,
    /// Dias de aviso de 1 a 365. Se ausente, calcula 30 + 3 por ano, até 90.
    pub dias_aviso_informados: Option<u32>,
    /// Feriados do vínculo (AAAA-MM-DD). Sem carregamento automático.
    #[serde(default)]
    pub feriados: Vec<String>,
    /// Uma data por dia de falta injustificada (AAAA-MM-DD).
    #[serde(default)]
    pub faltas_injustificadas: Vec<String>,
    /// Regime de tempo parcial para a regra de férias anterior a 11/11/2017.
    #[serde(default)]
    pub regime_parcial: bool,
    /// Base mensal constante em reais, como "3000.00". Habilita estimativas brutas.
    pub salario_mensal: Option<String>,
    /// Data do ajuizamento em AAAA-MM-DD (usada para prescrição quinquenal).
    pub ajuizamento: Option<String>,
    /// Aplica corte da prescrição quinquenal (5 anos antes do ajuizamento — art. 7º, XXIX, CF).
    #[serde(default)]
    pub prescricao_quinquenal: bool,
    /// Se informada a UF (ex.: "RS"), carrega automaticamente feriados oficiais de `TBFERIADO` do pacote local.
    pub carregar_feriados_uf: Option<String>,
    /// Quando `carregar_feriados_uf` é usado, inclui também pontos facultativos móveis (Carnaval, Corpus Christi).
    #[serde(default)]
    pub incluir_pontos_facultativos: bool,
    /// Se verdadeiro, omite as linhas mensais e mantém totais e períodos aquisitivos.
    #[serde(default)]
    pub resumo: bool,
}

/// Calcula o marco prescricional quinquenal exato (5 anos antes do ajuizamento, art. 7º, XXIX, CF),
/// tratando 29/02 em ano bissexto como 28/02 do ano-alvo.
pub fn marco_prescricional(ajuizamento: Data) -> Data {
    let ano = ajuizamento.year() - 5;
    Data::from_ymd_opt(ano, ajuizamento.month(), ajuizamento.day())
        .or_else(|| Data::from_ymd_opt(ano, 2, 28))
        .unwrap_or(ajuizamento)
}

fn data(s: &str, campo: &str) -> Result<Data, String> {
    Data::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .filter(|d| (1900..=2200).contains(&d.year()) && d.to_string() == s)
        .ok_or_else(|| {
            format!("{campo}: use uma data válida entre 1900 e 2200, no formato AAAA-MM-DD")
        })
}

fn datas(itens: &[String], campo: &str, inicio: Data, fim: Data) -> Result<BTreeSet<Data>, String> {
    let mut lista = BTreeSet::new();
    for (i, item) in itens.iter().enumerate() {
        let chave = format!("{campo}[{i}]");
        let d = data(item, &chave)?;
        if !(inicio..=fim).contains(&d) {
            return Err(format!(
                "{chave}: data fora do vínculo entre admissão e demissão"
            ));
        }
        if !lista.insert(d) {
            return Err(format!("{chave}: data repetida"));
        }
    }
    Ok(lista)
}

fn base(s: &str) -> Result<Decimal, String> {
    let d = positivo(s, "salario_mensal")?;
    let (inteiro, fracao) = s.split_once('.').unwrap_or((s, "00"));
    if inteiro.len() <= 12 && fracao.len() <= 2 && !d.is_zero() {
        return Ok(d);
    }
    Err("salario_mensal: informe valor positivo, até 12 dígitos inteiros e 2 decimais, como 3000.00".into())
}

fn estimativa(salario: &Decimal, divisor: &str, quantidade: u32) -> Result<String, String> {
    let valor = calcular_devido(salario, divisor, "1", &quantidade.to_string(), false)?;
    Ok(reais(&valor))
}

// O início é sempre a âncora. Encadear incrementos perderia o dia 31 após fevereiro.
fn avos_ferias(inicio: Data, fim: Data) -> u32 {
    let mut completos = 0;
    while inicio + Months::new(completos + 1) <= fim {
        completos += 1;
    }
    let fracao = (fim - (inicio + Months::new(completos))).num_days() + 1;
    completos + u32::from(fracao >= 15)
}

fn prazo_ferias(faltas: usize, parcial: bool, fim: Data) -> u32 {
    if parcial && (fim.year(), fim.month(), fim.day()) < (2017, 11, 11) {
        return if faltas <= 7 { 18 } else { 9 };
    }
    match faltas {
        0..=5 => 30,
        6..=14 => 24,
        15..=23 => 18,
        24..=32 => 12,
        _ => 0,
    }
}

fn ferias(
    admissao: Data,
    demissao: Data,
    fim: Data,
    faltas: &BTreeSet<Data>,
    parcial: bool,
    salario: Option<&Decimal>,
) -> Result<Vec<Value>, String> {
    let mut periodos = Vec::new();
    let mut inicio = admissao;
    for ano in 1.. {
        if inicio > fim {
            break;
        }
        let proximo = admissao + Months::new(12 * ano);
        // A projeção entra na fração residual, após os anos completos até a demissão.
        let completo = proximo - Days::new(1) <= demissao;
        let termino = if completo {
            proximo - Days::new(1)
        } else {
            fim
        };
        if !completo && (termino - inicio).num_days() + 1 < 15 {
            break;
        }
        let quantidade = faltas.range(inicio..=termino).count();
        let prazo = prazo_ferias(quantidade, parcial, termino);
        let avos = avos_ferias(inicio, termino);
        let mut linha = json!({
            "inicio": inicio, "fim": termino, "completo": completo,
            "avos": avos, "faltas_injustificadas": quantidade, "prazo_anual_dias": prazo,
        });
        if completo {
            let aniversario = proximo + Months::new(12);
            let ultimo = if aniversario.day() == proximo.day() {
                aniversario - Days::new(1)
            } else {
                aniversario
            };
            linha["periodo_concessivo"] = json!({"inicio":proximo, "fim":ultimo});
        }
        if let Some(s) = salario {
            linha["estimativa_bruta"] = json!(estimativa(s, "360", avos * prazo)?);
            linha["estimativa_terco"] = json!(estimativa(s, "1080", avos * prazo)?);
        }
        periodos.push(linha);
        if !completo {
            break;
        }
        inicio = proximo;
    }
    Ok(periodos)
}

#[derive(Default, Serialize)]
struct Calendario {
    dias_vinculo: u32,
    dias_uteis: u32,
    repousos: u32,
    feriados: u32,
    repousos_ou_feriados: u32,
    faltas_injustificadas: u32,
    dias_projetados: u32,
}

impl Calendario {
    fn incluir(&mut self, projetado: bool, repouso: bool, feriado: bool, falta: bool) {
        if projetado {
            self.dias_projetados += 1;
            return;
        }
        self.dias_vinculo += 1;
        self.dias_uteis += u32::from(!(repouso || feriado));
        self.repousos += u32::from(repouso);
        self.feriados += u32::from(feriado);
        self.repousos_ou_feriados += u32::from(repouso || feriado);
        self.faltas_injustificadas += u32::from(falta);
    }
}

pub fn apurar(p: &Periodo) -> Result<Value, String> {
    apurar_interno(p, None)
}

/// Apura períodos com suporte opcional ao carregamento automático de feriados da `TBFERIADO`.
pub fn apurar_com_pacote(p: &Periodo, pacote: &Pacote) -> Result<Value, String> {
    apurar_interno(p, Some(pacote))
}

fn apurar_interno(p: &Periodo, pacote: Option<&Pacote>) -> Result<Value, String> {
    let adm = data(&p.admissao, "admissao")?;
    let dem = data(&p.demissao, "demissao")?;
    if dem < adm || dem >= adm + Months::new(1200) {
        return Err(
            "demissao: deve ser a partir da admissão e o vínculo deve ter no máximo 100 anos"
                .into(),
        );
    }
    let ajuiz = p
        .ajuizamento
        .as_deref()
        .map(|s| data(s, "ajuizamento"))
        .transpose()?;
    if p.prescricao_quinquenal && ajuiz.is_none() {
        return Err("ajuizamento: obrigatório quando prescricao_quinquenal=true".into());
    }
    let marco_presc = if p.prescricao_quinquenal {
        ajuiz.map(marco_prescricional)
    } else {
        None
    };

    let salario = p.salario_mensal.as_deref().map(base).transpose()?;
    let faltas = datas(&p.faltas_injustificadas, "faltas_injustificadas", adm, dem)?;
    let mut feriados = datas(&p.feriados, "feriados", adm, dem)?;
    let mut feriados_carregados = 0usize;
    if let (Some(uf), Some(pkg)) = (p.carregar_feriados_uf.as_deref(), pacote) {
        let uf_trim = uf.trim();
        if !uf_trim.is_empty() {
            let oficiais =
                pkg.feriados_periodo(adm, dem, Some(uf_trim), None, p.incluir_pontos_facultativos)?;
            for f in oficiais {
                if let Ok(d) = Data::parse_from_str(&f.data, "%Y-%m-%d")
                    && feriados.insert(d)
                {
                    feriados_carregados += 1;
                }
            }
        }
    }
    let mut anos = 0;
    while adm + Months::new(12 * (anos + 1)) - Days::new(1) <= dem {
        anos += 1;
    }
    let dias = p.dias_aviso_informados.unwrap_or((30 + 3 * anos).min(90));
    if !(1..=365).contains(&dias) {
        return Err("dias_aviso_informados: informe de 1 a 365 dias".into());
    }
    let fim = if p.projetar_aviso {
        dem + Days::new(dias.into())
    } else {
        dem
    };
    let mut avisos = Vec::new();
    if feriados_carregados > 0 {
        avisos.push(format!(
            "Carregados {feriados_carregados} feriado(s) oficial(is) da tabela TBFERIADO do pacote local. Os dias úteis não descontam faltas."
        ));
    } else {
        avisos.push(
            "O calendário usa somente os feriados informados. Os dias úteis não descontam faltas."
                .into(),
        );
    }
    if p.dias_aviso_informados.is_none() && (dem.year(), dem.month(), dem.day()) < (2011, 10, 13) {
        avisos.push("Demissão anterior a 13/10/2011. Confira a aplicação do aviso calculado ou informe o prazo.".into());
    }
    if salario.is_some() {
        avisos.push("Estimativas brutas a salário constante, sem verificar direito, gozo, pagamentos, encargos ou atualização. Não somar como saldo devido.".into());
    }

    let mut total = Calendario::default();
    let mut meses = Vec::new();
    let mut anuais = BTreeMap::<i32, u32>::new();
    let mut meses_seguro = 0;
    let mut meses_prescritos = 0u32;
    let mut inicio = adm;
    while inicio <= fim {
        let proximo = inicio.with_day(1).unwrap() + Months::new(1);
        let termino = fim.min(proximo - Days::new(1));
        let mut mes = Calendario::default();
        for d in inicio.iter_days().take_while(|d| *d <= termino) {
            let repouso =
                d.weekday() == Weekday::Sun || (!p.sabado_util && d.weekday() == Weekday::Sat);
            let feriado = feriados.contains(&d);
            let falta = faltas.contains(&d);
            mes.incluir(d > dem, repouso, feriado, falta);
            total.incluir(d > dem, repouso, feriado, falta);
        }
        let dias_com_projecao = mes.dias_vinculo + mes.dias_projetados;
        let dias_13 = dias_com_projecao - mes.faltas_injustificadas;
        let avo = u32::from(dias_13 >= 15);
        *anuais.entry(inicio.year()).or_default() += avo;
        meses_seguro += u32::from(dias_com_projecao >= 15);
        // Verba mensal do mês M vence no 5º dia útil do mês seguinte; para corte simples de
        // competência, considera-se prescrita quando todo o mês encerra antes do marco prescricional.
        let prescrito = marco_presc.is_some_and(|m| termino < m);
        if prescrito {
            meses_prescritos += 1;
        }
        if !p.resumo {
            let mut item = json!({
                "competencia": inicio.format("%Y-%m").to_string(),
                "inicio": inicio, "fim": termino, "calendario": mes,
                "dias_para_decimo_terceiro": dias_13, "avo_decimo_terceiro": avo,
            });
            if marco_presc.is_some() {
                item["prescrito"] = json!(prescrito);
            }
            meses.push(item);
        }
        inicio = proximo;
    }
    let mut decimo = Vec::new();
    for (ano, avos) in anuais {
        let mut linha = json!({"ano":ano,"avos":avos});
        if let Some(s) = &salario {
            linha["estimativa_bruta"] = json!(estimativa(s, "12", avos)?);
        }
        decimo.push(linha);
    }
    let mut lista_ferias = ferias(adm, dem, fim, &faltas, p.regime_parcial, salario.as_ref())?;
    if let Some(marco) = marco_presc {
        // Art. 149 CLT: prescrição das férias conta do término do período concessivo (ou da extinção do contrato).
        for item in &mut lista_ferias {
            let fim_concessivo = item
                .get("periodo_concessivo")
                .and_then(|c| c["fim"].as_str())
                .and_then(|s| Data::parse_from_str(s, "%Y-%m-%d").ok());
            let prescrita = fim_concessivo.is_some_and(|fc| fc < marco);
            item["prescrita"] = json!(prescrita);
        }
    }
    let mut resultado = json!({
        "admissao":adm, "demissao":dem, "fim_para_avos":fim, "sabado_util":p.sabado_util,
        "regime_parcial": p.regime_parcial, "calendario":total,
        "aviso_previo":{
            "anos_completos":anos, "dias":dias, "projetado":p.projetar_aviso,
            "criterio":if p.dias_aviso_informados.is_some() {"informado"} else {"calculado"}
        },
        "meses_para_seguro_desemprego":meses_seguro,
        "decimo_terceiro":decimo,
        "ferias":lista_ferias,
        "avisos":avisos,
    });
    if let Some(marco) = marco_presc {
        resultado["prescricao_quinquenal"] = json!({
            "ativa": true,
            "ajuizamento": ajuiz.unwrap(),
            "marco_prescricional": marco,
            "meses_prescritos": meses_prescritos,
        });
    }
    if feriados_carregados > 0 {
        resultado["feriados_oficiais_carregados"] = json!(feriados_carregados);
    }
    if let Some(s) = &salario {
        resultado["salario_mensal"] = json!(reais(s));
        resultado["aviso_previo"]["estimativa_bruta"] = json!(estimativa(s, "30", dias)?);
    }
    if !p.resumo {
        resultado["competencias"] = Value::Array(meses);
    }
    Ok(resultado)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vinculo(inicio: &str, fim: &str) -> Periodo {
        serde_json::from_value(json!({
            "admissao":inicio, "demissao":fim, "sabado_util":true,
        }))
        .unwrap()
    }

    #[test]
    fn quinze_dias_e_faltas_distinguem_decimo_e_seguro() {
        let mut p = vinculo("2024-01-17", "2024-03-14");
        p.salario_mensal = Some("3000.00".into());
        let r = apurar(&p).unwrap();
        assert_eq!(
            r["decimo_terceiro"][0],
            json!({"ano":2024,"avos":2,"estimativa_bruta":"500.00"})
        );
        assert_eq!(r["competencias"][1]["calendario"]["dias_vinculo"], 29);
        assert_eq!(r["ferias"][0]["avos"], 2);
        assert_eq!(r["ferias"][0]["estimativa_terco"], "166.67");
        p.faltas_injustificadas.push("2024-01-17".into());
        let r = apurar(&p).unwrap();
        assert_eq!(r["decimo_terceiro"][0]["avos"], 1);
        assert_eq!(r["meses_para_seguro_desemprego"], 2);
        assert_eq!(r["ferias"][0]["avos"], 2);
    }

    #[test]
    fn aniversario_inclusivo_e_teto_do_aviso() {
        for (fim, dias) in [("2021-02-26", 30), ("2021-02-27", 33), ("2043-02-28", 90)] {
            let mut p = vinculo("2020-02-29", fim);
            p.resumo = true;
            let r = apurar(&p).unwrap();
            assert_eq!(r["aviso_previo"]["dias"], dias);
            assert!(r.get("competencias").is_none());
        }
        let r = apurar(&vinculo("2023-01-01", "2023-12-31")).unwrap();
        assert_eq!(r["aviso_previo"]["dias"], 33);
        assert_eq!(r["ferias"].as_array().unwrap().len(), 1);
        assert_eq!(r["ferias"][0]["completo"], true);
    }

    #[test]
    fn feriado_no_domingo_conta_uma_vez_na_uniao() {
        let mut p = vinculo("2024-01-01", "2024-01-07");
        p.feriados = vec!["2024-01-01".into(), "2024-01-07".into()];
        assert_eq!(
            apurar(&p).unwrap()["calendario"],
            json!({
                "dias_vinculo":7, "dias_uteis":5, "repousos":1, "feriados":2,
                "repousos_ou_feriados":2,"faltas_injustificadas":0, "dias_projetados":0
            })
        );
        p.sabado_util = false;
        let r = apurar(&p).unwrap();
        assert_eq!(r["calendario"]["dias_uteis"], 4);
        assert_eq!(r["calendario"]["repousos_ou_feriados"], 3);
    }

    #[test]
    fn projecao_em_outro_ano_nao_acrescenta_trabalho() {
        let mut p = vinculo("2023-12-17", "2023-12-31");
        p.dias_aviso_informados = Some(15);
        p.projetar_aviso = true;
        let r = apurar(&p).unwrap();
        assert_eq!(r["fim_para_avos"], "2024-01-15");
        assert_eq!(r["calendario"]["dias_vinculo"], 15);
        assert_eq!(r["competencias"][1]["calendario"]["dias_uteis"], 0);
        assert_eq!(
            r["decimo_terceiro"],
            json!([{"ano":2023,"avos":1},{"ano":2024,"avos":1}])
        );
        assert_eq!(r["ferias"][0]["avos"], 1);
        assert_eq!(r["aviso_previo"]["criterio"], "informado");
    }

    #[test]
    fn prazo_de_ferias_limites_e_regime_parcial() {
        let d = data("2017-11-11", "fim").unwrap();
        // VetoresPeriodos, PJe-Calc 2.16.0. As duas colunas vêm do método original.
        for (faltas, antes, depois) in [
            (5, 18, 30),
            (6, 18, 24),
            (7, 18, 24),
            (8, 9, 24),
            (14, 9, 24),
            (15, 9, 18),
            (23, 9, 18),
            (24, 9, 12),
            (32, 9, 12),
            (33, 9, 0),
        ] {
            assert_eq!(prazo_ferias(faltas, true, d - Days::new(1)), antes);
            assert_eq!(prazo_ferias(faltas, true, d), depois);
        }
        assert_eq!(prazo_ferias(8, false, d - Days::new(1)), 24);
    }

    #[test]
    fn ferias_usam_meses_ancorados_e_fracao_inclusiva() {
        for (fim, avos, decimo, seguro) in [
            ("2024-03-13", 1, 1, 1),
            ("2024-03-14", 2, 1, 1),
            ("2024-04-13", 2, 2, 2),
            ("2024-04-14", 3, 2, 2),
        ] {
            let r = apurar(&vinculo("2024-01-31", fim)).unwrap();
            assert_eq!(r["ferias"][0]["avos"], avos);
            assert_eq!(r["decimo_terceiro"][0]["avos"], decimo);
            assert_eq!(r["meses_para_seguro_desemprego"], seguro);
        }
    }

    #[test]
    fn ferias_geram_uma_fracao_residual_mesmo_se_projetada_apos_aniversario() {
        let mut p = vinculo("2023-01-01", "2024-12-30");
        p.projetar_aviso = true;
        let r = apurar(&p).unwrap();
        assert_eq!(r["ferias"].as_array().unwrap().len(), 2);
        assert_eq!(
            r["ferias"][0]["periodo_concessivo"],
            json!({"inicio":"2024-01-01", "fim":"2024-12-31"})
        );
        assert_eq!(r["ferias"][1]["completo"], false);
        assert_eq!(r["ferias"][1]["avos"], 13);
        let r = apurar(&vinculo("2024-02-01", "2024-02-14")).unwrap();
        assert_eq!(r["ferias"], json!([]));
    }

    #[test]
    fn entradas_invalidas_e_ausencia_de_dados_sensiveis() {
        for d in ["2024-02-30", "2024-2-29", "2023-12-31", "2124-01-01"] {
            assert!(apurar(&vinculo("2024-01-01", d)).is_err());
        }
        let mut p = vinculo("2024-01-01", "2024-01-01");
        p.feriados = vec![p.admissao.clone(), p.admissao.clone()];
        assert!(apurar(&p).is_err());
        p.feriados.clear();
        p.faltas_injustificadas.push("2023-02-11".into());
        assert!(apurar(&p).is_err());
        p.faltas_injustificadas.clear();
        p.dias_aviso_informados = Some(0);
        assert!(apurar(&p).is_err());
        for s in ["", "-1", "0", "1.234", "1,5", "1e5", "1000000000000"] {
            assert!(base(s).is_err());
        }
        let mut v = serde_json::to_value(p).unwrap();
        v["nome"] = json!("Campo extra");
        assert!(serde_json::from_value::<Periodo>(v).is_err());
    }

    #[test]
    fn salario_arredonda_empate_para_par_e_nao_e_obrigatorio() {
        let mut p = vinculo("2024-05-01", "2024-05-15");
        assert!(
            apurar(&p).unwrap()["decimo_terceiro"][0]
                .get("estimativa_bruta")
                .is_none()
        );
        p.salario_mensal = Some("1200.06".into());
        let r = apurar(&p).unwrap();
        assert_eq!(r["decimo_terceiro"][0]["estimativa_bruta"], "100.00");
        p.salario_mensal = Some("1200.18".into());
        let r = apurar(&p).unwrap();
        assert_eq!(r["decimo_terceiro"][0]["estimativa_bruta"], "100.02");
    }

    #[test]
    fn prescricao_quinquenal_e_feriados_automaticos_tbferiado() {
        let pkg = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let mut p = vinculo("2019-01-01", "2025-12-31");
        p.ajuizamento = Some("2026-03-10".into());
        p.prescricao_quinquenal = true;
        p.carregar_feriados_uf = Some("RS".into());
        let r = apurar_com_pacote(&p, &pkg).unwrap();
        assert_eq!(
            r["prescricao_quinquenal"]["marco_prescricional"],
            "2021-03-10"
        );
        // 2019 (12m) + 2020 (12m) + Jan-Fev 2021 (2m) = 26 meses encerrados antes de 2021-03-10
        assert_eq!(r["prescricao_quinquenal"]["meses_prescritos"], 26);
        assert_eq!(r["ferias"][0]["prescrita"], true); // 2019, concessivo termina 2020-12-31 < 2021-03-10
        assert_eq!(r["ferias"][1]["prescrita"], false); // 2020, concessivo termina 2021-12-31 >= 2021-03-10
        assert!(r["feriados_oficiais_carregados"].as_u64().unwrap_or(0) >= 60);
    }
}
