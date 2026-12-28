//! Simulação de INSS do empregado e IRPF (mensal ou RRA art. 12-A da Lei 7.713/88).
use crate::{
    motor::{Resultado, centavos, competencia, contexto, exato, positivo, reais},
    tabelas::{self, Pacote},
};
use bigdecimal::{BigDecimal as D, Zero};
use serde::Deserialize;
use serde_json::{Value, json};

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
    /// Demais deduções admitidas em reais (ex.: INSS acumulado em RRA, pensão, previdência privada).
    pub outras_deducoes: Option<String>,
    /// Quantidade de meses (1 a 600) para tributação RRA (Rendimentos Recebidos Acumuladamente). Omita ou use 1 para IRPF mensal.
    pub meses_rra: Option<u32>,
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

fn simular(p: &Encargos, inss: &Value, ir: &Value) -> Resultado<Value> {
    let meses = p.meses_rra.unwrap_or(1);
    if !(1..=600).contains(&meses) {
        return Err("meses_rra: informe um inteiro de 1 a 600".into());
    }
    if p.dependentes > 100 {
        return Err("dependentes: informe no máximo 100".into());
    }
    let fator = D::from(meses);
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
    let mut deducoes = dinheiro(
        p.outras_deducoes.as_deref().unwrap_or("0"),
        "outras_deducoes",
    )?;
    if p.deduzir_inss {
        deducoes += contribuicao
    }
    let deducao_por_dependente = if ir["RVLDEDUCAOPORDEPENDENTE"].is_null() {
        D::zero()
    } else {
        campo(ir, "RVLDEDUCAOPORDEPENDENTE")?
    };
    // MaquinaDeCalculoDeIrpf multiplica a dedução por dependente pela quantidade de dependentes (não por meses_rra).
    let deducao_dependentes = contexto(&deducao_por_dependente * D::from(p.dependentes));
    deducoes += &deducao_dependentes;

    let f = faixas(ir, "irpf")?;
    let simples_mensal = if p.competencia.as_str() >= "2025-01" {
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
    let base = (&bruto - &abatimento).max(D::zero());
    let item = faixa(&f, &base, &fator)?;
    let deducao_faixa = contexto(&item.deducao * &fator);
    let antes: D =
        (contexto(&base * &item.aliquota / D::from(100)) - &deducao_faixa).max(D::zero());
    let mut reducao = D::zero();
    if !ir["RVLTETOFAIXAISENCAO"].is_null() {
        let isencao = contexto(campo(ir, "RVLTETOFAIXAISENCAO")? * &fator);
        let limite = contexto(campo(ir, "RVLTETOFAIXAREDUCAO")? * &fator);
        let parcela = contexto(campo(ir, "RVLPARCELAFAIXAREDUCAO")? * &fator);
        if item.inicio.is_zero() || bruto <= isencao {
            reducao = antes.clone()
        } else if bruto < limite {
            let fator_red = contexto(&parcela / &limite);
            reducao = (&parcela - contexto(fator_red * &bruto))
                .max(D::zero())
                .min(antes.clone());
        }
    } else if p.competencia.as_str() >= "2026-01" {
        return Err("Registro de IRPF sem os campos de redução para o período".into());
    }
    let devido = (&antes - &reducao).max(D::zero());
    let modo = if meses > 1 { "rra" } else { "mensal" };
    Ok(
        json!({"competencia":p.competencia,"moeda":"BRL","inss":previdencia,
        "irpf":{"modo":modo,"meses_rra":meses,"bruto":reais(&bruto),
        "juros_excluidos_oj_400":reais(&if p.incluir_juros_no_irpf { D::zero() } else { juros }),
        "dependentes":p.dependentes,
        "deducao_dependentes":reais(&deducao_dependentes),"deducoes":reais(&deducoes),
        "simplificado":reais(&simples),"abatimento":reais(&abatimento),"base":reais(&base),
        "aliquota":exato(&item.aliquota),"deducao_faixa":reais(&deducao_faixa),
        "antes_da_reducao":exato(&antes),"reducao":reais(&reducao),"devido":reais(&devido)},
        "avisos":avisos,
        "escopo":"INSS de uma competência do empregado (Súmula 368 III TST; sem juros/correção sobre a cota do empregado pela OJ 88 SEEx/TRT4) e IRPF mensal ou RRA (art. 12-A da Lei 7.713/88, tabela do pagamento pela OJ 14 SEEx/TRT4, sem juros de mora pela OJ 400 SDI-1 TST). Em RRA, informe o INSS acumulado em outras_deducoes com deduzir_inss=false."}),
    )
}
pub fn calcular_com_pacote(p: &Encargos, pacote: &Pacote) -> Resultado<Value> {
    competencia(&p.competencia)?;
    let inss = registro(pacote, "inss", &p.competencia)?;
    let ir = registro(pacote, "irpf", &p.competencia)?;
    simular(p, &inss, &ir)
}
pub fn calcular(p: &Encargos, bytes: &[u8]) -> Resultado<Value> {
    calcular_com_pacote(p, &Pacote::abrir(bytes)?)
}

#[test]
fn confrontar_metodos_de_encargos_java() {
    let pacote = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
    let inss = registro(&pacote, "inss", "2026-01").unwrap();
    let ir = registro(&pacote, "irpf", "2026-01").unwrap();
    for linha in include_str!("../tests/encargos.txt").lines() {
        let itens: Vec<_> = linha.split_whitespace().collect();
        if itens[0] == "rra" {
            let v = simular(
                &Encargos {
                    competencia: "2026-01".into(),
                    base_inss: "0".into(),
                    salario_pago_inss: None,
                    bruto_irpf: itens[1].into(),
                    juros_mora: None,
                    incluir_juros_no_irpf: false,
                    deduzir_inss: false,
                    dependentes: itens[3].parse().unwrap(),
                    outras_deducoes: Some(itens[4].into()),
                    meses_rra: Some(itens[2].parse().unwrap()),
                },
                &inss,
                &ir,
            )
            .unwrap();
            assert_eq!(
                v["irpf"]["base"],
                reais(&positivo(itens[5], "base").unwrap()),
                "{linha}"
            );
            assert_eq!(v["irpf"]["devido"], itens[6], "{linha}");
            continue;
        }
        let v = simular(
            &Encargos {
                competencia: "2026-01".into(),
                base_inss: itens[0].into(),
                salario_pago_inss: None,
                bruto_irpf: itens[0].into(),
                juros_mora: None,
                incluir_juros_no_irpf: false,
                deduzir_inss: true,
                dependentes: 0,
                outras_deducoes: None,
                meses_rra: None,
            },
            &inss,
            &ir,
        )
        .unwrap();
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
    // Em 2026-01: INSS(3000) = 248.60; INSS(5000) = 501.52 -> diferença marginal = 252.92
    let r = calcular_com_pacote(
        &Encargos {
            competencia: "2026-01".into(),
            base_inss: "2000.00".into(),
            salario_pago_inss: Some("3000.00".into()),
            bruto_irpf: "2000.00".into(),
            juros_mora: None,
            incluir_juros_no_irpf: false,
            deduzir_inss: true,
            dependentes: 0,
            outras_deducoes: None,
            meses_rra: None,
        },
        &pacote,
    )
    .unwrap();
    assert_eq!(r["inss"]["inss_sobre_salario_pago"], "248.60");
    assert_eq!(r["inss"]["inss_sobre_base_total"], "501.52");
    assert_eq!(r["inss"]["contribuicao"], "252.92");

    // Quando o salário já pago atinge ou supera o teto RGPS (8475.55), diferença de INSS = 0.00
    let teto = calcular_com_pacote(
        &Encargos {
            competencia: "2026-01".into(),
            base_inss: "1500.00".into(),
            salario_pago_inss: Some("9000.00".into()),
            bruto_irpf: "1500.00".into(),
            juros_mora: None,
            incluir_juros_no_irpf: false,
            deduzir_inss: true,
            dependentes: 0,
            outras_deducoes: None,
            meses_rra: None,
        },
        &pacote,
    )
    .unwrap();
    assert_eq!(teto["inss"]["contribuicao"], "0.00");
}
