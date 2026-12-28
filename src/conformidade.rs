//! Auditoria de conformidade jurisprudencial com as OJs da SEEx do TRT4
//! e as Súmulas e OJs do TST sobre liquidação e cálculos trabalhistas.
//! Fontes oficiais verificadas:
//! - TRT4 SEEx: https://www.trt4.jus.br/portais/trt4/orientacoes-seex (117 OJs)
//! - TST: https://www.tst.jus.br/documents/d/guest/livrointernet-12-rtf (Livro Oficial 2025)
use crate::motor::Resultado;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Verbete {
    pub codigo: &'static str,
    pub tribunal: &'static str,
    pub situacao: &'static str,
    pub tema: &'static str,
    pub resumo_regra: &'static str,
    pub aderencia_motor: &'static str,
    pub modulo: &'static str,
    pub observacao: &'static str,
}

pub const VERBETES: &[Verbete] = &[
    // === TST — Súmulas e OJs sobre liquidação e cálculos ===
    Verbete {
        codigo: "Súmula 200 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Juros sobre valor corrigido",
        resumo_regra: "Os juros de mora incidem sobre a importância da condenação já corrigida monetariamente.",
        aderencia_motor: "conforme",
        modulo: "motor",
        observacao: "motor::lancar calcula corrigido = diferenca * indice e juros = corrigido * taxa / 100.",
    },
    Verbete {
        codigo: "Súmula 211 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Inclusão de juros e correção na liquidação",
        resumo_regra: "Juros de mora e correção monetária incluem-se na liquidação, ainda que omisso o pedido inicial ou a condenação.",
        aderencia_motor: "conforme",
        modulo: "motor / indices",
        observacao: "O motor permite aplicar índice e juros em todas as ocorrências; valide se o índice escolhido não é 1 sem justificativa.",
    },
    Verbete {
        codigo: "Súmula 381 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Época própria da correção monetária",
        resumo_regra: "Salários vencem até o 5º dia útil do mês subsequente; ultrapassada a data-limite, incide o índice do mês subsequente ao da prestação dos serviços a partir do dia 1º.",
        aderencia_motor: "conforme",
        modulo: "indices",
        observacao: "Suportada diretamente em indices com regra=\"mes_subsequente\" (espelhando IndicesAcumuladosEnum.MES_SUBSEQUENTE_AO_VENCIMENTO).",
    },
    Verbete {
        codigo: "Súmula 368 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "INSS mês a mês, fato gerador e IRPF",
        resumo_regra: "INSS do empregado calculado mês a mês observado o teto (item III); responsabilidade do empregado pela sua cota (item II, ex-OJ 363); fato gerador prestação de serviços a partir de 05/03/2009 (itens IV-V); IRPF pelo regime de competência/RRA (item VI).",
        aderencia_motor: "conforme_parcial",
        modulo: "encargos",
        observacao: "Cobre INSS mensal com teto e IRPF mensal/RRA. Acréscimos moratórios da cota patronal por fato gerador (Lei 11.941/2009) ficam fora do escopo automático.",
    },
    Verbete {
        codigo: "OJ 394 SDI-1 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Repercussão do RSR majorado por HE (modulação 20/03/2023)",
        resumo_regra: "A majoração do RSR por horas extras habituais repercute em férias, 13º, aviso prévio e FGTS somente para horas extras trabalhadas a partir de 20/03/2023 (IRR 10169-57.2013.5.05.0024).",
        aderencia_motor: "conforme",
        modulo: "horas",
        observacao: "horas_extras aplica regra_oj_394=\"modular_2023\" por padrão (exclui DSR da base de FGTS antes de 2023-03 e alerta no mês de transição 2023-03).",
    },
    Verbete {
        codigo: "OJ 400 SDI-1 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Juros de mora fora da base do IRPF",
        resumo_regra: "Os juros de mora decorrentes de inadimplemento de obrigação de pagamento em dinheiro não integram a base de cálculo do imposto de renda (art. 404 CC; Tema 808 STF).",
        aderencia_motor: "conforme",
        modulo: "encargos",
        observacao: "encargos exclui juros_mora da base do IRPF por padrão e alerta se incluir_juros_no_irpf=true.",
    },
    Verbete {
        codigo: "OJ 415 SDI-1 TST (IRR 252)",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Abatimento global de horas extras pagas",
        resumo_regra: "A dedução das horas extras comprovadamente pagas não pode ser limitada ao mês de apuração, devendo ser global no período imprescrito (reafirmada no IRR 252/2025).",
        aderencia_motor: "conforme",
        modulo: "horas",
        observacao: "Suportada em horas_extras com abatimento_global=true (transporta saldo pago a maior) e reporta saldo_global_oj_415; avisa quando o modo mês a mês é usado com valores pagos.",
    },
    Verbete {
        codigo: "Súmula 172 TST (IRR 256)",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Reflexo de horas extras habituais no RSR",
        resumo_regra: "Computam-se no cálculo do repouso remunerado as horas extras habitualmente prestadas (reafirmada no IRR 256/2025).",
        aderencia_motor: "conforme",
        modulo: "horas / motor",
        observacao: "horas_extras gera o reflexo de repouso (diferença HE / dias úteis × repousos e feriados).",
    },
    Verbete {
        codigo: "Súmula 264 TST (IRR 280)",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Base de cálculo das horas extras",
        resumo_regra: "A remuneração do serviço suplementar compõe-se do valor da hora normal integrado por parcelas de natureza salarial, acrescido do adicional (reafirmada no IRR 280/2025).",
        aderencia_motor: "conforme",
        modulo: "motor / horas",
        observacao: "O solicitante informa a base salarial composta em cada competência; modelos oficiais de verbas estão disponíveis em tabelas.",
    },
    Verbete {
        codigo: "Súmula 431 TST (IRR 260)",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Divisor 200 para jornada de 40h semanais",
        resumo_regra: "Para empregados sujeitos a 40 horas semanais no regime geral (art. 58 CLT), aplica-se o divisor 200 (reafirmada no IRR 260/2025).",
        aderencia_motor: "conforme",
        modulo: "motor / horas",
        observacao: "Divisor configurável em calcular e horas_extras (220, 200, 180 ou personalizado).",
    },
    Verbete {
        codigo: "Súmula 124 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Divisor do bancário (180 e 220)",
        resumo_regra: "Divisor 180 para jornada de 6h (art. 224 caput CLT) e 220 para jornada de 8h (art. 224 § 2º CLT), conforme IRR 849-83.2013.5.03.0138.",
        aderencia_motor: "conforme",
        modulo: "motor / horas",
        observacao: "Divisor livremente parametrizável (180 ou 220).",
    },
    Verbete {
        codigo: "Súmula 146 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Domingos e feriados em dobro",
        resumo_regra: "O trabalho em domingos e feriados não compensado é pago em dobro, sem prejuízo da remuneração do repouso semanal.",
        aderencia_motor: "conforme",
        modulo: "motor",
        observacao: "Suportado via multiplicador=\"2\" ou dobra=true em calcular.",
    },
    Verbete {
        codigo: "Súmula 305 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "FGTS sobre aviso prévio",
        resumo_regra: "O pagamento relativo ao período de aviso prévio, trabalhado ou não, está sujeito à contribuição para o FGTS.",
        aderencia_motor: "conforme",
        modulo: "motor / periodos",
        observacao: "Verba de aviso prévio pode ser incluída diretamente em fgts[].bases no mês de desligamento.",
    },
    Verbete {
        codigo: "Súmula 328 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Terço constitucional de férias",
        resumo_regra: "Férias integrais ou proporcionais, gozadas ou não, sujeitam-se ao acréscimo de 1/3 constitucional.",
        aderencia_motor: "conforme",
        modulo: "periodos",
        observacao: "periodos apura férias e estimativa_terco em separado (S / 1080 × avos × prazo).",
    },
    Verbete {
        codigo: "Súmula 441 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Aviso prévio proporcional (marco 13/10/2011)",
        resumo_regra: "O aviso prévio proporcional (Lei 12.506/2011) aplica-se somente às rescisões a partir de 13/10/2011.",
        aderencia_motor: "conforme",
        modulo: "periodos",
        observacao: "periodos emite alerta explícito quando a demissão é anterior a 13/10/2011 e permite informar 30 dias manualmente.",
    },
    Verbete {
        codigo: "Súmula 340 TST e OJ 397 SDI-1",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Horas extras do comissionista (puro e misto)",
        resumo_regra: "Sobre comissões, apenas o adicional mínimo de 50% usando como divisor as horas efetivamente trabalhadas; na parte fixa do misto, hora normal + adicional.",
        aderencia_motor: "conforme",
        modulo: "motor",
        observacao: "Em calcular, use multiplicador=\"0.5\" e divisor=horas_trabalhadas para a parte variável e fórmula integral para a parte fixa.",
    },
    Verbete {
        codigo: "Súmula 347 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Média física de horas extras habituais",
        resumo_regra: "Para reflexos em férias/13º/aviso, utiliza-se a média física das horas prestadas multiplicada pelo salário-hora da época do pagamento.",
        aderencia_motor: "configuravel",
        modulo: "motor",
        observacao: "Modelável via fórmula calculada informando a quantidade média física de horas e o salário da época do pagamento.",
    },
    Verbete {
        codigo: "OJ 348 SDI-1 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Base de cálculo dos honorários (sem deduzir INSS/IRPF)",
        resumo_regra: "Honorários advocatícios incidem sobre o valor líquido da condenação apurado na liquidação, sem dedução dos descontos fiscais e previdenciários.",
        aderencia_motor: "conforme",
        modulo: "fechamento",
        observacao: "Atendida em fechamento com base_honorarios=\"bruto\" (sem cota patronal e sem deduzir INSS/IRPF do empregado). Também oferece bruto_menos_inss como opção do PJe-Calc.",
    },
    Verbete {
        codigo: "OJ 42 SDI-1 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Base da multa de 40% do FGTS",
        resumo_regra: "A multa de 40% incide sobre a totalidade dos depósitos (incluindo saques corrigidos ocorridos na vigência do contrato).",
        aderencia_motor: "conforme",
        modulo: "fechamento",
        observacao: "fechamento aceita base_multa_fgts independente de fgts_corrigido para contemplar saldo anterior e saques corrigidos.",
    },
    Verbete {
        codigo: "OJ 82 SDI-1 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Projeção do aviso prévio indenizado",
        resumo_regra: "A data de saída corresponde ao término do prazo do aviso prévio, ainda que indenizado.",
        aderencia_motor: "conforme",
        modulo: "periodos",
        observacao: "periodos suporta projetar_aviso=true, estendendo fim_para_avos para férias, 13º e seguro-desemprego sem somar dias trabalhados.",
    },
    Verbete {
        codigo: "OJ 97 SDI-1 TST (IRR 288)",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Adicional noturno na base de horas extras",
        resumo_regra: "O adicional noturno integra a base de cálculo das horas extras prestadas no período noturno (reafirmada no IRR 288/2025).",
        aderencia_motor: "conforme",
        modulo: "motor",
        observacao: "Suportado declarando o adicional noturno como base de reflexo ou somando-o à base das horas extras noturnas.",
    },
    Verbete {
        codigo: "OJ 302 SDI-1 TST",
        tribunal: "TST",
        situacao: "vigente",
        tema: "Correção do FGTS em condenação judicial",
        resumo_regra: "Créditos de FGTS decorrentes de condenação judicial são corrigidos pelos mesmos índices aplicáveis aos débitos trabalhistas (ressalvada OJ 10 SEEx/TRT4 quando depósito em conta vinculada).",
        aderencia_motor: "conforme",
        modulo: "motor / indices",
        observacao: "motor aceita índice trabalhista ou JAM por competência no FGTS.",
    },
    Verbete {
        codigo: "Súmula 439 TST",
        tribunal: "TST",
        situacao: "cancelada",
        tema: "Danos morais — atualização e juros (cancelada Res. 225/2025)",
        resumo_regra: "Cancelada por perda de eficácia diante das ADCs 58/59 e ADIs 5867/6012 (marco 09/12/2021).",
        aderencia_motor: "atencao",
        modulo: "indices",
        observacao: "Não aplicar juros separados pós-ajuizamento com SELIC; use o regime das ADCs 58/59.",
    },
    Verbete {
        codigo: "Súmulas 219, 329, 366, 437, 450 e OJ 355 TST",
        tribunal: "TST",
        situacao: "cancelada",
        tema: "Verbetes cancelados pela Res. 225/2025 (Reforma Trabalhista e ADPF 501)",
        resumo_regra: "Honorários antigos (219/329), minutos residuais (366), intrajornada integral (437), dobra de férias por atraso no pagamento art. 145 (450, ADPF 501) e interjornada (OJ 355) foram cancelados por perda de eficácia.",
        aderencia_motor: "conforme",
        modulo: "motor / fechamento",
        observacao: "O motor não aplica automaticamente a dobra da antiga Súmula 450 nem restringe honorários à antiga Súmula 219.",
    },
    // === TRT4 — Orientações Jurisprudenciais da SEEx ===
    Verbete {
        codigo: "OJ 1 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "INSS: incompetência para terceiros, competência para SAT",
        resumo_regra: "A Justiça do Trabalho é incompetente para contribuições de terceiros (Sistema S), mas competente para executar o SAT/RAT.",
        aderencia_motor: "conforme",
        modulo: "fechamento",
        observacao: "fechamento separa inss_reclamante e inss_reclamado sem embutir alíquota automática de terceiros.",
    },
    Verbete {
        codigo: "OJ 3 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Inaplicabilidade do art. 354 CC no pagamento incontroverso",
        resumo_regra: "O pagamento do valor incontroverso (inclusive liberação de depósito recursal) quita principal e juros proporcionalmente, afastando o art. 354 do CC.",
        aderencia_motor: "conforme",
        modulo: "atualizacao",
        observacao: "Suportada em atualizar com ordem_imputacao=\"proporcional\" (padrão), com opção de art. 354 CC (juros_primeiro) quando determinado no título.",
    },
    Verbete {
        codigo: "OJ 8 e OJ 55 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Juros da Fazenda Pública (subsidiária e coisa julgada)",
        resumo_regra: "Ente público condenado subsidiariamente não goza de juros reduzidos (OJ 8; cf. OJ 382 SDI-1 TST). Juros diversos de 0,5% transitados em julgado são imutáveis (OJ 55).",
        aderencia_motor: "conforme",
        modulo: "motor / tabelas",
        observacao: "Taxas de juros são explícitas na entrada e tabelas juros_padrao / juros_fazenda ficam disponíveis para consulta.",
    },
    Verbete {
        codigo: "OJ 10 SEEx/TRT4 (e OJ 90 cancelada)",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "FGTS em conta vinculada: índice JAM da CEF",
        resumo_regra: "Quando o título determina depósito em conta vinculada, a atualização do FGTS observa o índice próprio da CEF (JAM). Nota: a OJ 90 (cumulação de JAM com juros de mora) foi cancelada pela Res. 02/2025.",
        aderencia_motor: "conforme",
        modulo: "indices / motor",
        observacao: "indices oferece a série oficial jam (TBJAM) pronta para aplicação no FGTS.",
    },
    Verbete {
        codigo: "OJ 14 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "IRPF: legislação vigente na data do pagamento",
        resumo_regra: "A apuração do IRPF retido na fonte observa a legislação/tabela vigente na data do pagamento, ainda que critério distinto conste do título.",
        aderencia_motor: "conforme",
        modulo: "encargos",
        observacao: "encargos consulta a tabela TBTABELAIMPOSTORENDA pela competência de pagamento/liquidação informada (incluindo tabela 2026 com isenção/redução).",
    },
    Verbete {
        codigo: "OJ 18 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Honorários: base é o bruto do exequente, sem INSS patronal",
        resumo_regra: "A base de cálculo dos honorários é o valor bruto devido ao exequente (Súmula 37 TRT4), não se computando a contribuição previdenciária patronal.",
        aderencia_motor: "conforme",
        modulo: "fechamento",
        observacao: "fechamento nunca inclui inss_reclamado na base dos honorários; use base_honorarios=\"bruto\" para alinhar exatamente à OJ 18 SEEx/TRT4 e OJ 348 SDI-1 TST.",
    },
    Verbete {
        codigo: "OJ 20 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Reflexos de HE em RSR abrangem feriados",
        resumo_regra: "Os reflexos de horas extras em repousos semanais remunerados abrangem também os feriados, salvo comando contrário do título.",
        aderencia_motor: "conforme",
        modulo: "horas / periodos",
        observacao: "horas_extras usa exatamente repousos_ou_feriados (união sem contagem dupla de feriado no domingo) como numerador do reflexo.",
    },
    Verbete {
        codigo: "OJ 32 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "IRPF RRA em diferenças de complementação de aposentadoria",
        resumo_regra: "Segue os critérios do art. 12-A da Lei 7.713/1988 (RRA).",
        aderencia_motor: "conforme",
        modulo: "encargos",
        observacao: "Suportado diretamente por encargos com meses_rra.",
    },
    Verbete {
        codigo: "OJ 34 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Súmula 340 TST exige comando no título executivo",
        resumo_regra: "Ofende a coisa julgada aplicar a Súmula 340 do TST na liquidação quando não determinada no título executivo.",
        aderencia_motor: "conforme",
        modulo: "motor",
        observacao: "O motor nunca aplica a Súmula 340 implicitamente; exige escolha explícita de multiplicador e divisor.",
    },
    Verbete {
        codigo: "OJ 46 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Base de cálculo da multa do art. 477, § 8º, CLT",
        resumo_regra: "Calculada sobre todas as parcelas salariais legalmente devidas para o cálculo das parcelas rescisórias.",
        aderencia_motor: "conforme",
        modulo: "motor",
        observacao: "Calculável como verba informada ou calculada sobre a remuneração rescisória total.",
    },
    Verbete {
        codigo: "OJ 52 SEEx/TRT4 (e OJ 23 cancelada)",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Atualização pro rata die — fator do dia do vencimento",
        resumo_regra: "Para atualização pro rata die a partir do dia imediatamente posterior ao vencimento (Súmula 21 TRT4), aplica-se o fator do dia do vencimento.",
        aderencia_motor: "conforme",
        modulo: "indices",
        observacao: "Em séries diárias, indices devolve o fator acumulado exato por data de referência.",
    },
    Verbete {
        codigo: "OJ 62 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Integração de parcelas variáveis: mesmo divisor e dividendo",
        resumo_regra: "A integração de parcelas variáveis em férias, 13º, gratificações semestrais e aviso prévio deve observar idênticos divisor e dividendo.",
        aderencia_motor: "configuravel",
        modulo: "motor",
        observacao: "As fórmulas de reflexo/calculada explicitam divisor e quantidade para verificação direta de simetria.",
    },
    Verbete {
        codigo: "OJ 68 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Reflexos de HE/noturno em férias incluem 1/3 e abono pecuniário",
        resumo_regra: "Deferidos reflexos de horas extras e adicional noturno sobre férias, incidem também sobre o terço constitucional e sobre o abono pecuniário.",
        aderencia_motor: "conforme",
        modulo: "periodos / motor",
        observacao: "periodos calcula férias e terço separadamente; reflexos em abono pecuniário podem ser lançados em calcular.",
    },
    Verbete {
        codigo: "OJ 73 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Prescrição vincula-se à data de exigibilidade",
        resumo_regra: "A prescrição não se vincula ao mês de competência da parcela, e sim à data em que ela seria exigível (ex.: 5º dia útil do mês seguinte, 13º em dezembro, férias após período concessivo).",
        aderencia_motor: "configuravel",
        modulo: "periodos / motor",
        observacao: "O motor não corta meses automaticamente pela competência; quem monta o cálculo define o recorte conforme a exigibilidade.",
    },
    Verbete {
        codigo: "OJ 88 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Cota empregado do INSS sem juros e correção",
        resumo_regra: "O empregado não responde por correção monetária e juros sobre sua cota-parte das contribuições previdenciárias (oficial e privada).",
        aderencia_motor: "conforme",
        modulo: "encargos / fechamento",
        observacao: "encargos apura a cota histórica mensal do empregado sem acrescer juros ou correção monetária ao desconto do reclamante.",
    },
    Verbete {
        codigo: "OJ 100 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "RSR sobre comissões compõe base das horas extras",
        resumo_regra: "Os repousos semanais remunerados apurados sobre comissões compõem a base de cálculo das horas extras (Súmula 264 TST).",
        aderencia_motor: "conforme",
        modulo: "motor",
        observacao: "Basta listar a verba de RSR sobre comissões antes e somá-la na base ou via reflexo em calcular.",
    },
    Verbete {
        codigo: "OJ 105 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Custas complementares e teto de 4× RGPS (Res. 04/2024)",
        resumo_regra: "I - Recolhimento provisório na fase de conhecimento não afasta complementação sobre o valor final. II - Para sentenças pós-Reforma (Lei 13.467/2017), observa-se o teto de 4× o teto da Previdência.",
        aderencia_motor: "conforme",
        modulo: "fechamento",
        observacao: "fechamento aplica 2% com piso de TBPARAMETROCUSTAS, teto de 4× RVLTETOBENEFICIO e desconta custas_pagas_anteriormente para apurar complementar_a_recolher.",
    },
    Verbete {
        codigo: "OJ 107 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Astreintes: sem juros de mora (Res. 07/2025)",
        resumo_regra: "Não cabe incidência de juros moratórios sobre multa processual (astreintes) por descumprimento de obrigação de fazer.",
        aderencia_motor: "conforme",
        modulo: "motor / conformidade",
        observacao: "Em calcular, lance astreintes com juros_percentual=\"0\"; o validador alerta se forem aplicados juros sobre astreintes.",
    },
    Verbete {
        codigo: "OJ 110 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Correção do INSS pelos critérios das ADCs 58 e 59 (Res. 10/2025)",
        resumo_regra: "Os critérios das ADCs 58 e 59 do STF também se aplicam para corrigir monetariamente os créditos previdenciários decorrentes das condenações trabalhistas.",
        aderencia_motor: "conforme_parcial",
        modulo: "indices / encargos",
        observacao: "Os fatores ADC 58/59 calculados por indices podem ser aplicados externamente sobre o crédito previdenciário patronal; encargos retorna a contribuição nominal mensal.",
    },
    Verbete {
        codigo: "Lei 14.905/2024 · SEEx/TRT4 e TST (E-ED-RR-713-03.2010.5.04.0029)",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Superação da ADC 58 a partir de 30/08/2024: IPCA + Taxa Legal (arts. 389 e 406 CC)",
        resumo_regra: "Com a vigência da Lei 14.905/2024 em 30/08/2024, a SEEx/TRT4 e a SBDI-1 do TST passaram a aplicar na fase judicial, a partir dessa data, correção pelo IPCA e juros pela Taxa Legal (SELIC − IPCA, piso 0%, Res. CMN 5.171/2024), superando a SELIC isolada da ADC 58 no período posterior.",
        aderencia_motor: "conforme",
        modulo: "indices / pjc_export",
        observacao: "Padrão vigente na tela '3. Correção e juros' e suportado nativamente por indices (transicoes + fases_juros com taxa_legal da TBJUROSTAXALEGAL) e exportar_pjc.",
    },
    Verbete {
        codigo: "OJ 111 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "ADCs 58 e 59 (fase judicial até 29/08/2024): SELIC 'Receita Federal' simples",
        resumo_regra: "Na fase judicial regida pelas ADCs 58 e 59 do STF (até 29/08/2024, antes da vigência da Lei 14.905/2024), adota-se a SELIC 'Receita Federal' acumulada de forma simples (soma de taxas, não capitalizada).",
        aderencia_motor: "conforme",
        modulo: "indices",
        observacao: "Suportada em indices com selic_fazenda (soma) combinada com ipca + taxa_legal a partir de 30/08/2024.",
    },
    Verbete {
        codigo: "OJ 113 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "vigente",
        tema: "Parcelamento art. 916 CPC: IPCA-E + juros 1% a.m. (Res. 13/2025)",
        resumo_regra: "No parcelamento do débito exequendo pelo art. 916 do CPC, aplica-se correção monetária pelo IPCA-E além de juros de mora de 1% ao mês.",
        aderencia_motor: "conforme",
        modulo: "indices / motor",
        observacao: "Modelável combinando indices(ipcae) + juros_percentual correspondente a 1% a.m. em calcular.",
    },
    Verbete {
        codigo: "OJs 1-T, 23, 49 e 90 SEEx/TRT4",
        tribunal: "TRT4 SEEx",
        situacao: "cancelada",
        tema: "Antigos critérios de atualização (FACDT/INPC/IPCA-E e JAM+juros)",
        resumo_regra: "OJs 1-Transitória, 23, 49 (índices pré-ADC 58) e OJ 90 (cumulação de JAM com juros da Lei 8.177/91, cancelada pela Res. 02/2025) não estão mais vigentes.",
        aderencia_motor: "conforme",
        modulo: "indices",
        observacao: "Catalogadas como canceladas para evitar uso de critérios superados em auditorias.",
    },
];

#[derive(Debug, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct CenarioValidacao {
    /// Data de demissão AAAA-MM-DD (checa Súmula 441 TST).
    pub data_demissao: Option<String>,
    /// Data de ajuizamento AAAA-MM-DD (checa ADC 58 / OJ 111 SEEx/TRT4 e teto de custas OJ 105).
    pub data_ajuizamento: Option<String>,
    /// Início do período de cálculo AAAA-MM (checa modulação da OJ 394 SDI-1 TST).
    pub competencia_inicio: Option<String>,
    /// Índice principal usado (ex.: ipcae, selic_fazenda, selic_diaria, tr, jam).
    pub indice: Option<String>,
    /// Segundo índice após ajuizamento, se combinado (ex.: selic_fazenda).
    pub combinar_com: Option<String>,
    /// Regra de época própria usada (mes_subsequente ou mes_vencimento).
    pub regra_indice: Option<String>,
    /// Se há juros de mora separados cumulados com SELIC na fase judicial.
    pub juros_cumulados_com_selic: Option<bool>,
    /// Se o abatimento de horas extras pagas usa critério global (OJ 415 SDI-1 TST).
    pub abatimento_global_he: Option<bool>,
    /// Se o DSR majorado por horas extras repercute no FGTS/reflexos antes de 20/03/2023.
    pub repercutir_rsr_pre_2023: Option<bool>,
    /// Se juros de mora foram incluídos na base do IRPF (OJ 400 SDI-1 TST).
    pub incluir_juros_no_irpf: Option<bool>,
    /// Base de honorários usada (bruto, bruto_menos_inss, bruto_menos_inss_e_previdencia).
    pub base_honorarios: Option<String>,
    /// Se foi aplicado o teto de 4× RGPS nas custas pós-Reforma (OJ 105 SEEx/TRT4).
    pub aplicar_teto_custas_reforma: Option<bool>,
    /// Se foram aplicados juros de mora sobre astreintes (OJ 107 SEEx/TRT4).
    pub juros_sobre_astreintes: Option<bool>,
    /// Se o FGTS será depositado em conta vinculada (OJ 10 SEEx/TRT4).
    pub fgts_conta_vinculada: Option<bool>,
    /// Se o cálculo aplica o regime da Lei 14.905/2024 (IPCA + Taxa Legal a partir de 30/08/2024).
    pub usa_lei_14905_taxa_legal: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct ConsultaConformidade {
    /// Filtra o catálogo por tribunal: "todos" (padrão), "tst" ou "trt4_seex".
    pub tribunal: Option<String>,
    /// Filtra por situação: "todos" (padrão), "vigente" ou "cancelada".
    pub situacao: Option<String>,
    /// Termo livre para filtrar códigos, temas ou regras.
    pub busca: Option<String>,
    /// Cenário opcional de cálculo para validação jurisprudencial automática.
    pub cenario: Option<CenarioValidacao>,
}

fn validar_cenario(c: &CenarioValidacao) -> Vec<Value> {
    let mut achados = Vec::new();
    let add = |lista: &mut Vec<Value>, status: &str, norma: &str, mensagem: &str| {
        lista.push(json!({"status": status, "norma": norma, "mensagem": mensagem}));
    };

    if let Some(regra) = c.regra_indice.as_deref() {
        if regra == "mes_subsequente" {
            add(
                &mut achados,
                "conforme",
                "Súmula 381 TST",
                "Época própria pelo mês subsequente ao da prestação dos serviços.",
            );
        } else {
            add(
                &mut achados,
                "alerta",
                "Súmula 381 TST",
                "Verbas salariais mensais observam correção a partir do mês subsequente (use regra=\"mes_subsequente\", salvo verbas rescisórias/anuais).",
            );
        }
    }

    if c.juros_cumulados_com_selic == Some(true) {
        add(
            &mut achados,
            "nao_conforme",
            "ADCs 58/59 STF e Súmula 439 (cancelada)",
            "A taxa SELIC já engloba correção monetária e juros de mora; não cumule juros moratórios adicionais na fase judicial.",
        );
    }

    if c.usa_lei_14905_taxa_legal == Some(true) {
        add(
            &mut achados,
            "conforme",
            "Lei 14.905/2024 · SEEx/TRT4 e TST (E-ED-RR-713-03.2010.5.04.0029)",
            "Regime vigente aplicado a partir de 30/08/2024: correção pelo IPCA + juros pela Taxa Legal (SELIC − IPCA, piso 0%).",
        );
    } else if let Some(ind) = c.combinar_com.as_deref().or(c.indice.as_deref()) {
        if ind == "selic_diaria" {
            add(
                &mut achados,
                "alerta",
                "OJ 111 SEEx/TRT4 (Res. 11/2025)",
                "No TRT4 (SEEx), a fase regida pelas ADCs 58/59 (até 29/08/2024) adota SELIC 'Receita Federal' simples (selic_fazenda), e a partir de 30/08/2024 aplica-se IPCA + Taxa Legal (Lei 14.905/2024).",
            );
        } else if ind == "selic_fazenda" {
            if c.data_ajuizamento
                .as_deref()
                .is_some_and(|aj| aj >= "2024-08-30")
            {
                add(
                    &mut achados,
                    "alerta",
                    "Lei 14.905/2024 · SEEx/TRT4 e TST (E-ED-RR-713-03.2010.5.04.0029)",
                    "Ajuizamento a partir de 30/08/2024: a SEEx/TRT4 e o TST passaram a aplicar IPCA + Taxa Legal (Lei 14.905/2024), superando a SELIC isolada da ADC 58 (salvo coisa julgada).",
                );
            } else {
                add(
                    &mut achados,
                    "conforme",
                    "OJ 111 SEEx/TRT4 (Res. 11/2025)",
                    "SELIC Receita Federal simples conforme OJ 111 SEEx/TRT4; verifique transição para IPCA + Taxa Legal a partir de 30/08/2024 (Lei 14.905/2024).",
                );
            }
        } else if ind == "tr" {
            add(
                &mut achados,
                "nao_conforme",
                "ADCs 58/59 STF e OJ 49 SEEx (cancelada)",
                "A TR foi declarada inconstitucional para atualização de débitos trabalhistas pelo STF (ADCs 58/59), salvo coisa julgada (OJ 80 SEEx/TRT4).",
            );
        }
    }

    if c.incluir_juros_no_irpf == Some(true) {
        add(
            &mut achados,
            "nao_conforme",
            "OJ 400 SDI-1 TST e Tema 808 STF",
            "Juros de mora possuem natureza indenizatória e NÃO integram a base de cálculo do IRPF.",
        );
    } else if c.incluir_juros_no_irpf == Some(false) {
        add(
            &mut achados,
            "conforme",
            "OJ 400 SDI-1 TST e Tema 808 STF",
            "Juros de mora excluídos da base de cálculo do IRPF.",
        );
    }

    if c.abatimento_global_he == Some(false) {
        add(
            &mut achados,
            "nao_conforme",
            "OJ 415 SDI-1 TST (IRR 252/2025)",
            "O abatimento de horas extras pagas não deve ser restrito ao mês de competência; ative abatimento_global=true.",
        );
    } else if c.abatimento_global_he == Some(true) {
        add(
            &mut achados,
            "conforme",
            "OJ 415 SDI-1 TST (IRR 252/2025)",
            "Abatimento global das horas extras comprovadamente pagas ativado.",
        );
    }

    if c.repercutir_rsr_pre_2023 == Some(true)
        && c.competencia_inicio
            .as_deref()
            .is_some_and(|m| m < "2023-03")
    {
        add(
            &mut achados,
            "nao_conforme",
            "OJ 394 SDI-1 TST (modulação 20/03/2023)",
            "A repercussão do RSR majorado por HE em férias, 13º, aviso e FGTS só vale para horas trabalhadas a partir de 20/03/2023; use regra_oj_394=\"modular_2023\".",
        );
    } else if c.repercutir_rsr_pre_2023 == Some(false) {
        add(
            &mut achados,
            "conforme",
            "OJ 394 SDI-1 TST (modulação 20/03/2023)",
            "Modulação temporal da OJ 394 respeitada para competências anteriores a 20/03/2023.",
        );
    }

    if let Some(dem) = c.data_demissao.as_deref()
        && dem < "2011-10-13"
    {
        add(
            &mut achados,
            "alerta",
            "Súmula 441 TST",
            "Demissão anterior a 13/10/2011: não se aplica o acréscimo de 3 dias/ano do aviso prévio proporcional (informe dias_aviso_informados=30).",
        );
    }

    if let Some(base_hon) = c.base_honorarios.as_deref() {
        if base_hon == "bruto" {
            add(
                &mut achados,
                "conforme",
                "OJ 348 SDI-1 TST e OJ 18 SEEx/TRT4",
                "Base de honorários sobre o bruto devido ao reclamante, sem cota patronal e sem deduzir INSS/IRPF do empregado.",
            );
        } else {
            add(
                &mut achados,
                "alerta",
                "OJ 348 SDI-1 TST e OJ 18 SEEx/TRT4",
                "Você escolheu deduzir INSS/previdência da base de honorários (opção do PJe-Calc). Pela OJ 348 SDI-1 TST e OJ 18 SEEx/TRT4 (Súmula 37 TRT4), não se deduzem os descontos fiscais/previdenciários do empregado (use base_honorarios=\"bruto\").",
            );
        }
    }

    if let Some(aj) = c.data_ajuizamento.as_deref() {
        if aj >= "2017-11-11" && c.aplicar_teto_custas_reforma == Some(false) {
            add(
                &mut achados,
                "nao_conforme",
                "OJ 105 II SEEx/TRT4 e art. 789 CLT",
                "Ação pós-Reforma Trabalhista: observe o limite máximo de custas de 4× o teto do RGPS (aplicar_teto_custas_reforma=true).",
            );
        } else if aj >= "2017-11-11" && c.aplicar_teto_custas_reforma == Some(true) {
            add(
                &mut achados,
                "conforme",
                "OJ 105 II SEEx/TRT4 e art. 789 CLT",
                "Teto de custas pós-Reforma (4× teto RGPS) aplicado.",
            );
        }
    }

    if c.juros_sobre_astreintes == Some(true) {
        add(
            &mut achados,
            "nao_conforme",
            "OJ 107 SEEx/TRT4 (Res. 07/2025)",
            "Não incidem juros de mora sobre astreintes (multa processual por obrigação de fazer).",
        );
    }

    if c.fgts_conta_vinculada == Some(true) && c.indice.as_deref().is_some_and(|i| i != "jam") {
        add(
            &mut achados,
            "alerta",
            "OJ 10 SEEx/TRT4",
            "Quando o título determina depósito em conta vinculada, a SEEx/TRT4 adota o índice JAM da Caixa Econômica Federal (indice=\"jam\").",
        );
    }

    achados
}

pub fn consultar(p: &ConsultaConformidade) -> Resultado<Value> {
    let trib = p
        .tribunal
        .as_deref()
        .unwrap_or("todos")
        .to_ascii_lowercase();
    if !matches!(trib.as_str(), "todos" | "tst" | "trt4_seex") {
        return Err("tribunal: use \"todos\", \"tst\" ou \"trt4_seex\"".into());
    }
    let sit = p
        .situacao
        .as_deref()
        .unwrap_or("todos")
        .to_ascii_lowercase();
    if !matches!(sit.as_str(), "todos" | "vigente" | "cancelada") {
        return Err("situacao: use \"todos\", \"vigente\" ou \"cancelada\"".into());
    }
    let termo = p.busca.as_deref().map(str::to_lowercase);

    let filtrados: Vec<&Verbete> = VERBETES
        .iter()
        .filter(|v| {
            let ok_trib = match trib.as_str() {
                "tst" => v.tribunal == "TST",
                "trt4_seex" => v.tribunal == "TRT4 SEEx",
                _ => true,
            };
            let ok_sit = sit == "todos" || v.situacao == sit;
            let ok_busca = termo.as_ref().is_none_or(|q| {
                v.codigo.to_lowercase().contains(q)
                    || v.tema.to_lowercase().contains(q)
                    || v.resumo_regra.to_lowercase().contains(q)
                    || v.observacao.to_lowercase().contains(q)
            });
            ok_trib && ok_sit && ok_busca
        })
        .collect();

    let mut contagem = json!({
        "total_catalogado": VERBETES.len(),
        "exibidos": filtrados.len(),
        "conforme": filtrados.iter().filter(|v| v.aderencia_motor == "conforme").count(),
        "conforme_parcial": filtrados.iter().filter(|v| v.aderencia_motor == "conforme_parcial").count(),
        "configuravel": filtrados.iter().filter(|v| v.aderencia_motor == "configuravel").count(),
        "atencao": filtrados.iter().filter(|v| v.aderencia_motor == "atencao").count(),
        "fora_escopo": filtrados.iter().filter(|v| v.aderencia_motor == "fora_escopo").count(),
    });

    let mut resposta = json!({
        "fontes_oficiais": {
            "trt4_seex": "https://www.trt4.jus.br/portais/trt4/orientacoes-seex (117 OJs auditadas, até OJ 116 / Res. 15/2025)",
            "tst": "https://www.tst.jus.br/web/guest/livro-de-sumulas-ojs-e-pns (Livro Oficial 2025, incluindo Res. 225/2025 e IRRs 2025)"
        },
        "resumo": contagem,
        "verbetes": filtrados,
    });

    if let Some(cen) = &p.cenario {
        let achados = validar_cenario(cen);
        let nao_conformes = achados
            .iter()
            .filter(|a| a["status"] == "nao_conforme")
            .count();
        let alertas = achados.iter().filter(|a| a["status"] == "alerta").count();
        let conformes = achados.iter().filter(|a| a["status"] == "conforme").count();
        contagem["diagnostico_cenario"] = json!({
            "conformes": conformes,
            "alertas": alertas,
            "nao_conformes": nao_conformes
        });
        resposta["resumo"] = contagem;
        resposta["diagnostico"] = Value::Array(achados);
    }

    Ok(resposta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_desvios_jurisprudenciais_no_cenario() {
        let p: ConsultaConformidade = serde_json::from_value(json!({
            "cenario": {
                "data_ajuizamento": "2024-05-10",
                "competencia_inicio": "2022-01",
                "indice": "ipcae",
                "combinar_com": "selic_diaria",
                "regra_indice": "mes_vencimento",
                "juros_cumulados_com_selic": true,
                "abatimento_global_he": false,
                "repercutir_rsr_pre_2023": true,
                "incluir_juros_no_irpf": true,
                "aplicar_teto_custas_reforma": false,
                "juros_sobre_astreintes": true
            }
        }))
        .unwrap();
        let r = consultar(&p).unwrap();
        let diag = r["diagnostico"].as_array().unwrap();
        assert!(
            diag.iter()
                .any(|d| d["norma"].as_str().unwrap().contains("400")
                    && d["status"] == "nao_conforme")
        );
        assert!(
            diag.iter()
                .any(|d| d["norma"].as_str().unwrap().contains("415")
                    && d["status"] == "nao_conforme")
        );
        assert!(
            diag.iter()
                .any(|d| d["norma"].as_str().unwrap().contains("394")
                    && d["status"] == "nao_conforme")
        );
        assert!(
            diag.iter()
                .any(|d| d["norma"].as_str().unwrap().contains("111") && d["status"] == "alerta")
        );
        assert!(
            diag.iter()
                .any(|d| d["norma"].as_str().unwrap().contains("107")
                    && d["status"] == "nao_conforme")
        );
    }
}
