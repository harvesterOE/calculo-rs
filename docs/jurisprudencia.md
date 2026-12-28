# Auditoria Jurisprudencial: OJs da SEEx/TRT4 e Súmulas/OJs do TST

Este documento audita a conformidade do `calculo-rs` em relação às fontes primárias oficiais:

- **TRT da 4ª Região (SEEx):** [Orientações Jurisprudenciais da SEEx](https://www.trt4.jus.br/portais/trt4/orientacoes-seex) — **117 OJs auditadas** (OJ nº 1 a OJ nº 116 + OJ nº 1 Transitória; **102 vigentes** e **15 canceladas**, incluindo as Resoluções de out–nov/2025 até a OJ 116).
- **Tribunal Superior do Trabalho (TST):** [Livro de Súmulas, OJs e PNs](https://www.tst.jus.br/web/guest/livro-de-sumulas-ojs-e-pns) (`livrointernet-12-rtf`, edição oficial 2025), incluindo os cancelamentos da **Resolução nº 225/2025** (DEJT 30/06–02/07/2025) e os **Precedentes Obrigatórios (IRRs) de 2025** (IRR 168, 252, 256, 260, 265, 280 e 288).

As regras auditadas também estão integradas diretamente no motor via operação `conformidade` (`src/conformidade.rs`) e no painel **Validação & Jurisprudência** da interface web.

## Ajustes implementados no motor a partir desta auditoria

A auditoria identificou cinco pontos críticos em que o comportamento padrão podia divergir da jurisprudência consolidada do TST ou da SEEx/TRT4 — todos corrigidos diretamente no código Rust:

1. **OJ 394 SDI-1 TST (modulação de 20/03/2023):** `horas_extras` passou a aplicar `regra_oj_394: "modular_2023"` por padrão, impedindo a repercussão do DSR majorado no FGTS em competências anteriores a `2023-03` e alertando no mês de transição (`2023-03`).
2. **OJ 415 SDI-1 TST (reafirmada no IRR 252/2025):** `horas_extras` ganhou `abatimento_global: true` para dedução global dos valores pagos a título de horas extras no período imprescrito (transportando créditos pagos a maior entre competências) e emite alerta quando há `pago` no modo mês a mês.
3. **OJ 400 SDI-1 TST e Tema 808 STF:** `encargos` passou a separar `juros_mora` e excluí-los da base tributável do IRPF por padrão (`incluir_juros_no_irpf: false`), alertando explicitamente caso o usuário force sua inclusão.
4. **OJ 111 SEEx/TRT4 (Res. 11/2025) + ADCs 58/59 STF:** `indices` ganhou suporte nativo à **combinação mensal de índices** (`combinar_com` + `a_partir_de`), permitindo calcular em uma única chamada **IPCA-E pré-judicial + SELIC "Receita Federal" simples (`selic_fazenda`)** a partir do ajuizamento, exatamente conforme a OJ 111 da SEEx/TRT4.
5. **OJ 105 SEEx/TRT4 (Res. 04/2024) e OJ 18 SEEx/TRT4 / OJ 348 SDI-1 TST:** `fechamento` ganhou `custas_pagas_anteriormente` para apurar `complementar_a_recolher` com piso oficial (`TBPARAMETROCUSTAS`) e teto de `4 × RVLTETOBENEFICIO`, e documenta explicitamente a escolha entre `base_honorarios: "bruto"` (OJ 348 SDI-1 TST / OJ 18 SEEx/TRT4) e `bruto_menos_inss` (opção PJe-Calc).

---

## 1. Súmulas e OJs do TST sobre liquidação e cálculos

| Verbete (TST) | Situação oficial (Livro 2025) | Regra de cálculo / liquidação | Conformidade no `calculo-rs` |
|---|---|---|---|
| **Súmula 200** | Vigente | Juros de mora incidem sobre o valor já corrigido monetariamente. | **Conforme** (`motor::lancar`: `juros = corrigido × taxa / 100`). |
| **Súmula 211** | Vigente | Juros de mora e correção incluem-se na liquidação mesmo omissos no pedido/título. | **Conforme** (suporte integral + checagem em `conformidade`). |
| **Súmula 381** | Vigente | Correção monetária de salários incide a partir do 1º dia do **mês subsequente** ao da prestação de serviços. | **Conforme** (`indices` com `regra: "mes_subsequente"`). |
| **Súmula 368** | Vigente (Res. 219/2017) | II: cota-parte do empregado (ex-OJ 363); III: INSS mês a mês observado o teto; IV–V: fato gerador prestação de serviços a partir de 05/03/2009; VI: IRPF pelo regime de competência (RRA). | **Conforme parcial** (`encargos` cobre itens II, III e VI com RRA; juros/multa patronal por fato gerador da Lei 11.941/2009 ficam fora do cálculo automático). |
| **OJ 394 SDI-1** | Vigente (IRR 10169-57.2013, DEJT 31/03/2023) | Repercussão do RSR majorado por HE em férias, 13º, aviso e FGTS **somente para HE trabalhadas a partir de 20/03/2023**. | **Conforme** (`horas_extras` com `regra_oj_394: "modular_2023"` por padrão). |
| **OJ 400 SDI-1** | Vigente (Tema 808 STF) | Juros de mora não integram a base de cálculo do IRPF. | **Conforme** (`encargos` exclui `juros_mora` por padrão). |
| **OJ 415 SDI-1** | Vigente (**IRR 252**, 02/09/2025) | Abatimento de horas extras pagas deve ser **global** no período imprescrito, não limitado ao mês. | **Conforme** (`horas_extras` com `abatimento_global: true` + `saldo_global_oj_415`). |
| **Súmula 172** | Vigente (**IRR 256**, 02/09/2025) | Horas extras habituais integram o repouso semanal remunerado. | **Conforme** (`horas_extras` com `reflexo_repouso: true`). |
| **Súmula 264** | Vigente (**IRR 280**, 25/08/2025) | Base das HE composta por hora normal integrada de parcelas salariais + adicional. | **Conforme** (`motor` e `horas_extras`). |
| **Súmula 431** | Vigente (**IRR 260**, 02/09/2025) | Divisor **200** para jornada de 40 horas semanais no regime geral (art. 58 CLT). | **Conforme** (divisor parametrizável). |
| **Súmula 124** | Vigente (IRR 849-83) | Bancários: divisor **180** (6h) e **220** (8h). | **Conforme** (divisor parametrizável). |
| **Súmula 146** | Vigente | Domingos e feriados trabalhados sem compensação pagos em dobro. | **Conforme** (`dobra: true` ou `multiplicador: "2"`). |
| **Súmula 305** | Vigente | FGTS incide sobre aviso prévio trabalhado ou indenizado. | **Conforme** (`fgts[].bases` em `calcular`). |
| **Súmula 328** | Vigente | Terço constitucional incide sobre férias integrais ou proporcionais, gozadas ou indenizadas. | **Conforme** (`periodos` calcula férias e 1/3 separadamente). |
| **Súmula 340 e OJ 397 SDI-1** | Vigentes | Comissionista: apenas adicional sobre comissões dividido pelas horas trabalhadas (misto: hora cheia na parte fixa + adicional nas comissões). | **Conforme** (`calcular` suporta qualquer combinação de divisor e multiplicador `0.5`). |
| **Súmula 347** | Vigente | Reflexos de HE habituais pela média física multiplicada pelo salário-hora da época do pagamento. | **Configurável** (`calcular` aceita quantidade média física e base da época). |
| **Súmula 362** | Vigente | Prescrição quinquenal do FGTS (modulação ARE 709212/STF a partir de 13/11/2014). | **Configurável** (período das ocorrências definido pelo solicitante). |
| **Súmula 441** | Vigente | Aviso prévio proporcional (Lei 12.506/2011) apenas para rescisões a partir de **13/10/2011**. | **Conforme** (`periodos` alerta demissões anteriores a 13/10/2011). |
| **Súmula 462** | Vigente (**IRR 168**, 03/07/2025) | Reconhecimento judicial de vínculo não afasta a multa do art. 477, § 8º, CLT. | **Conforme** (lançável em `calcular`). |
| **Súmulas 45, 60, 63, 81, 171, 191** | Vigentes | Reflexos de HE no 13º (45), adicional noturno (60), FGTS sobre remuneração/HE (63), dobra de férias fora do concessivo (81), férias proporcionais (171), base da periculosidade (191). | **Conforme** (suportadas via fórmulas, reflexos e `periodos`). |
| **OJ 42 SDI-1** | Vigente | Multa de 40% do FGTS incide sobre totalidade dos depósitos, inclusive saques corrigidos. | **Conforme** (`base_multa_fgts` independente em `fechamento`). |
| **OJ 82 SDI-1** | Vigente | Projeção do aviso prévio indenizado integra o tempo de serviço. | **Conforme** (`projetar_aviso: true` em `periodos`). |
| **OJ 97 SDI-1** | Vigente (**IRR 288**, 2025) | Adicional noturno integra base de cálculo das horas extras noturnas. | **Conforme** (`motor`). |
| **OJ 302 SDI-1** | Vigente | FGTS de condenação judicial corrigido pelos mesmos índices dos débitos trabalhistas. | **Conforme** (ressalvada OJ 10 SEEx/TRT4 quando depósito em conta vinculada). |
| **OJ 348 SDI-1** | Vigente | Base de honorários sobre valor líquido apurado na liquidação **sem deduzir descontos fiscais e previdenciários**. | **Conforme** (`base_honorarios: "bruto"` em `fechamento`). |
| **OJ 382 SDI-1 e OJ 7 TP/OE** | Vigentes | Fazenda Pública subsidiária sem juros reduzidos (OJ 382); juros da Fazenda Pública (OJ 7 TP/OE, observadas EC 113/2021 e ADCs). | **Conforme** (`juros_fazenda` e `selic_fazenda` disponíveis em `tabelas` e `indices`). |
| **OJ 410 SDI-1** | Vigente (**IRR 265**, 2025) | RSR concedido após o 7º dia consecutivo enseja pagamento em dobro. | **Conforme** (`dobra: true` em `calcular`). |
| **Súmula 439** | **Cancelada (Res. 225/2025)** | Danos morais: substituída pelos critérios das ADCs 58/59 (marco 09/12/2021). | **Conforme** (`conformidade` alerta para não cumular juros com SELIC). |
| **Súmulas 219, 329, 366, 437, 450 e OJ 355** | **Canceladas (Res. 225/2025)** | Perda de eficácia pela Lei 13.467/2017 e ADPF 501 (Súmula 450). | **Conforme** (nenhuma regra cancelada é aplicada automaticamente). |
| **OJ 363 SDI-1** | **Cancelada (Res. 219/2017)** | Aglutinada ao item II da Súmula 368 do TST. | **Conforme** (tratada na Súmula 368). |

---

## 2. OJs da SEEx do TRT4 relevantes para liquidação e cálculos

| OJ SEEx/TRT4 | Situação oficial | Regra essencial | Conformidade no `calculo-rs` |
|---|---|---|---|
| **OJ 1** | Vigente (Res. 12/2017) | JT incompetente para terceiros (Sistema S), competente para SAT/RAT. | **Conforme** (`fechamento` não embute terceiros). |
| **OJ 1 (Transitória)** | **Cancelada** (Res. 01/2017) | Antigo critério TRD/IPCA-E pré-ADC 58. | **Conforme** (catalogada como cancelada). |
| **OJ 3** | Vigente (Res. 09/2017) | Pagamento incontroverso quita principal e juros proporcionalmente (afasta art. 354 CC). | **Fora do escopo** (imputação de pagamentos parciais na execução não é automatizada). |
| **OJ 4** | Vigente | RPV paga em 60 dias não sofre juros/correção entre conta e depósito. | **Configurável** (data final de liquidação explícita). |
| **OJ 8 e OJ 55** | Vigentes | Fazenda subsidiária não tem juros reduzidos (OJ 8); juros transitados em julgado são imutáveis (OJ 55). | **Conforme** (taxas explícitas na entrada). |
| **OJ 10** | Vigente | FGTS com ordem de depósito em conta vinculada atualiza-se pelo índice **JAM** da CEF. | **Conforme** (`indices` com `indice: "jam"`). |
| **OJ 14** | Vigente | IRPF retido na fonte segue a legislação vigente na **data do pagamento**, ainda que o título indique critério diverso. | **Conforme** (`encargos` consulta `TBTABELAIMPOSTORENDA` pela competência informada). |
| **OJ 18** | Vigente | Base de honorários = valor bruto devido ao exequente (Súmula 37 TRT4), **sem INSS patronal**. | **Conforme** (`fechamento` exclui `inss_reclamado`; use `base_honorarios: "bruto"`). |
| **OJ 19** | Vigente | Acordo após trânsito em julgado observa proporcionalidade salarial/indenizatória da sentença para o INSS. | **Configurável** (`base_inss` explícita). |
| **OJ 20** | Vigente | Reflexos de HE em RSR abrangem também **feriados**. | **Conforme** (`horas_extras` usa `repousos_ou_feriados` sem dupla contagem). |
| **OJ 21** | Vigente | Base de cálculo não fixada na sentença observa parâmetros contratuais e majorações judiciais sem duplicidade. | **Conforme** (bases mensais flexíveis). |
| **OJ 23 e OJ 49** | **Canceladas** | Antigos critérios FACDT e INPC. | **Conforme** (catalogadas como canceladas). |
| **OJ 24** | Vigente | Devedor responde por juros e correção entre depósito e liberação, salvo depósito para extinguir a obrigação. | **Configurável** (data final definida pelo solicitante). |
| **OJ 32** | Vigente (Res. 10/2017) | IRPF sobre diferenças de complementação de aposentadoria segue art. 12-A da Lei 7.713/88 (RRA). | **Conforme** (`encargos` com `meses_rra`). |
| **OJ 34** | Vigente | Aplicação da Súmula 340 TST na liquidação exige comando expresso no título executivo. | **Conforme** (nunca aplicada implicitamente). |
| **OJ 46** | Vigente | Multa do art. 477, § 8º, CLT incide sobre todas as parcelas salariais das verbas rescisórias. | **Conforme** (`calcular`). |
| **OJ 52** | Vigente | Atualização *pro rata die* a partir do dia seguinte ao vencimento usa o fator do dia do vencimento. | **Conforme** (`indices` para séries diárias). |
| **OJ 56 e OJ 57** | Vigentes (OJ 56 alt. Res. 04/2025) | Parcelas vincendas (art. 323 CPC) devidas enquanto íntegro o contrato; honorários sobre até 12 parcelas vincendas após trânsito. | **Configurável** (competências futuras aceitas normalmente em `calcular`). |
| **OJ 58 e OJ 83** | Vigentes | Renúncia parcial do crédito exclui INSS sobre a parte renunciada (OJ 58), mas não reduz honorários para fins de RPV (OJ 83). | **Configurável** (`fechamento` aceita bases independentes). |
| **OJ 61 e OJ 62** | Vigentes | Reintegração com reajustes e média física dos 12 meses (OJ 61); integração de variáveis observa idênticos divisor e dividendo (OJ 62). | **Configurável** (`motor` explicita divisor e quantidade). |
| **OJ 64 e OJ 80** | Vigentes | Erro aritmético não preclui (OJ 64); índice transitado em julgado é imutável (OJ 80). | **Conforme** (`auditar_pjc` detecta desvios aritméticos em centavos). |
| **OJ 68** | Vigente | Reflexos de HE/adicional noturno em férias incidem sobre 1/3 constitucional e abono pecuniário. | **Conforme** (`periodos` + `calcular`). |
| **OJ 69 e OJ 70** | **Canceladas** (Res. 14–15/2017) | Multa do art. 523, § 1º, CPC/2015 (e OJ 13, art. 475-J). | **Conforme** (não aplicada automaticamente). |
| **OJ 73** | Vigente | Prescrição vincula-se à data de exigibilidade da parcela, não à competência. | **Configurável** (recorte sob controle do solicitante). |
| **OJ 88** | Vigente | Empregado **não responde** por correção monetária e juros sobre sua cota-parte do INSS (oficial e privada). | **Conforme** (`encargos` apura cota histórica sem juros/correção ao empregado). |
| **OJ 90 e OJ 96** | **Canceladas** (Res. 02/2025 e Res. 01/2023) | Cumulação de JAM com juros da Lei 8.177/91 (OJ 90 cancelada em nov/2025); reflexos diretos no FGTS (OJ 96 cancelada em 2023). | **Conforme** (catalogadas como canceladas). |
| **OJ 93 e OJ 100** | Vigentes | Coisa julgada em reflexo de diferença salarial em RSR (OJ 93); RSR sobre comissões compõe base das HE (OJ 100). | **Conforme** (reflexos explícitos em `calcular`). |
| **OJ 105** | Vigente (**Res. 04/2024**) | I: complementação de custas sobre o valor final; II: teto de **4× teto do RGPS** pós-Reforma. | **Conforme** (`fechamento` calcula piso, teto 4× RGPS e `complementar_a_recolher`). |
| **OJ 107** | Vigente (**Res. 07/2025**) | Não incidem juros moratórios sobre astreintes (multa processual). | **Conforme** (`juros_percentual: "0"` + alerta em `conformidade`). |
| **OJ 110** | Vigente (**Res. 10/2025**) | Critérios das ADCs 58 e 59 também se aplicam à correção das contribuições previdenciárias. | **Conforme parcial** (fatores ADC 58 disponíveis em `indices`; atualização da cota patronal aplicada externamente). |
| **OJ 111** | Vigente (**Res. 11/2025**) | Nas ADCs 58/59, adota-se a **SELIC "Receita Federal" de forma simples** (soma, não composta). | **Conforme** (`indices` com `indice: "ipcae"`, `combinar_com: "selic_fazenda"`, `a_partir_de`). |
| **OJ 113** | Vigente (**Res. 13/2025**) | Parcelamento do art. 916 do CPC: correção pelo **IPCA-E + juros de 1% ao mês**. | **Conforme** (`indices(ipcae)` + `juros_percentual` em `calcular`). |

---

## 3. Inventário integral das 117 OJs da SEEx do TRT4 (site oficial)

Todas as 117 OJs publicadas em `https://www.trt4.jus.br/portais/trt4/orientacoes-seex` foram verificadas; as que tratam de atos estritamente processuais (penhora, redirecionamento a sócios, agravo de petição, medidas coercitivas) estão marcadas como *Execução processual*:

| Nº | Situação | Escopo | Título oficial (TRT4 SEEx) |
|---|---|---|---|
| 1 | VIGENTE | Cálculo / Liquidação | EXECUÇÃO DAS CONTRIBUIÇÕES PREVIDENCIÁRIAS NA JUSTIÇA DO TRABALHO. |
| 1 (Transitória) | CANCELADA | Cálculo / Liquidação | (TRANSITÓRIA) - ATUALIZAÇÃO MONETÁRIA DOS DÉBITOS TRABALHISTAS. |
| 2 | VIGENTE | Execução processual | IMPENHORABILIDADE DOS BENS. EXECUÇÃO POR PRECATÓRIO/RPV. GRUPO HOSPITALAR CONCEIÇÃO. |
| 3 | VIGENTE | Cálculo / Liquidação | APLICAÇÃO DO ART. 354 DO CÓDIGO CIVIL. |
| 4 | VIGENTE | Cálculo / Liquidação | REQUISIÇÃO DE PEQUENO VALOR (RPV). ATUALIZAÇÃO MONETÁRIA ENTRE A EXPEDIÇÃO E O PAGAMENTO. |
| 5 | CANCELADA | Execução processual | CONTRIBUIÇÃO PREVIDENCIÁRIA PATRONAL. FUNDAÇÃO DE ATENDIMENTO SÓCIO-EDUCATIVO DO RIO GRANDE DO SUL (FASE). |
| 6 | VIGENTE | Execução processual | REDIRECIONAMENTO DA EXECUÇÃO CONTRA DEVEDOR SUBSIDIÁRIO. |
| 7 | VIGENTE | Execução processual | REDIRECIONAMENTO DA EXECUÇÃO CONTRA DEVEDOR SUBSIDIÁRIO. FALÊNCIA DO DEVEDOR PRINCIPAL. |
| 8 | VIGENTE | Cálculo / Liquidação | JUROS DE MORA APLICÁVEIS À FAZENDA PÚBLICA. RESPONSABILIDADE SUBSIDIÁRIA. |
| 9 | VIGENTE | Cálculo / Liquidação | CONDENAÇÃO SUBSIDIÁRIA. RESPONSABILIDADE PELA INTEGRALIDADE DA DÍVIDA. |
| 10 | VIGENTE | Cálculo / Liquidação | FGTS. CRITÉRIO DE ATUALIZAÇÃO. |
| 11 | VIGENTE | Execução processual | PRESCRIÇÃO INTERCORRENTE. INAPLICABILIDADE. |
| 12 | VIGENTE | Execução processual | AGRAVO DE PETIÇÃO. DECISÃO QUE NÃO ACOLHE EXCEÇÃO DE PRÉ-EXECUTIVIDADE. |
| 13 | CANCELADA | Cálculo / Liquidação | MULTA DO ART. 475-J DO CPC. |
| 14 | VIGENTE | Cálculo / Liquidação | IMPOSTO DE RENDA. |
| 15 | VIGENTE | Execução processual | EMBARGOS À EXECUÇÃO. FAZENDA PÚBLICA. |
| 16 | VIGENTE | Execução processual | PROTESTO DA SENTENÇA. CABIMENTO. |
| 17 | VIGENTE | Execução processual | AGRAVO DE PETIÇÃO. DELIMITAÇÃO DE VALORES INCONTROVERSOS. |
| 18 | VIGENTE | Cálculo / Liquidação | HONORÁRIOS ASSISTENCIAIS. BASE DE CÁLCULO. CONTRIBUIÇÃO PREVIDENCIÁRIA PATRONAL. |
| 19 | VIGENTE | Cálculo / Liquidação | CONTRIBUIÇÕES PREVIDENCIÁRIAS. ACORDO HOMOLOGADO APÓS O TRÂNSITO EM JULGADO DA SENTENÇA CONDENATÓRIA. |
| 20 | VIGENTE | Cálculo / Liquidação | HORAS EXTRAS. REFLEXOS EM REPOUSOS SEMANAIS REMUNERADOS. |
| 21 | VIGENTE | Cálculo / Liquidação | PARCELA INTEGRANTE DA CONDENAÇÃO. BASE DE CÁLCULO MODIFICADA POR DECISÃO JUDICIAL. |
| 22 | VIGENTE | Execução processual | EMPRESA PIRELLI PNEUS. ADICIONAL DE PERICULOSIDADE. BASE DE CÁLCULO. |
| 23 | CANCELADA | Cálculo / Liquidação | ATUALIZAÇÃO MONETÁRIA. INCIDÊNCIA DO FACDT. |
| 24 | VIGENTE | Cálculo / Liquidação | JUROS DE MORA E CORREÇÃO MONETÁRIA. PERÍODO ENTRE DATAS DO DEPÓSITO E DA LIBERAÇÃO DO CRÉDITO. |
| 25 | VIGENTE | Execução processual | IMPENHORABILIDADE. ART. 833, V, DO CPC/2015. |
| 26 | VIGENTE | Execução processual | IMPENHORABILIDADE. BEM DE FAMÍLIA. ARGUIÇÃO. |
| 27 | VIGENTE | Execução processual | EXCESSO DE PENHORA. AVALIAÇÃO DO BEM. |
| 28 | VIGENTE | Execução processual | REQUISIÇÃO DE PEQUENO VALOR. FAZENDA MUNICIPAL. |
| 29 | CANCELADA | Execução processual | REQUISIÇÃO DE PEQUENO VALOR. LIMITE. |
| 30 | CANCELADA | Cálculo / Liquidação | FAZENDA PÚBLICA. HONORÁRIOS. |
| 31 | VIGENTE | Execução processual | REDIRECIONAMENTO DA EXECUÇÃO CONTRA SÓCIO-CONTROLADOR, ADMINISTRADOR OU GESTOR DE SOCIEDADE ANÔNIMA. |
| 32 | VIGENTE | Cálculo / Liquidação | IMPOSTO DE RENDA. RENDIMENTOS DECORRENTES DE DIFERENÇAS DE COMPLEMENTAÇÃO DE PROVENTOS DE APOSENTADORIA. |
| 33 | VIGENTE | Execução processual | PRESCRIÇÃO. ARGUIÇÃO NA FASE DE EXECUÇÃO. |
| 34 | VIGENTE | Cálculo / Liquidação | HORAS EXTRAS. SÚMULA 340 DO TST. COISA JULGADA. |
| 35 | VIGENTE | Execução processual | PENHORA DE VALORES EM CONTA BANCÁRIA DE MOVIMENTAÇÃO CONJUNTA. POSSIBILIDADE. |
| 36 | VIGENTE | Execução processual | AGRAVO DE PETIÇÃO EM AUTOS APARTADOS. FORMAÇÃO DEFICIENTE. |
| 37 | VIGENTE | Execução processual | IMPENHORABILIDADE DO IMÓVEL RESIDENCIAL. |
| 38 | VIGENTE | Execução processual | EQUIPARAÇÃO SALARIAL. EFEITOS DA DECISÃO. |
| 39 | VIGENTE | Execução processual | INDENIZAÇÃO DO PERÍODO DA GARANTIA DE EMPREGO. SALÁRIOS E DEMAIS VANTAGENS. |
| 40 | VIGENTE | Execução processual | PEDIDO DE RECONSIDERAÇÃO. PRAZO RECURSAL. |
| 41 | VIGENTE | Execução processual | ART. 525, § 4º DO CPC/2015. COMPATIBILIDADE COM O PROCESSO DO TRABALHO. |
| 42 | VIGENTE | Execução processual | COMPETÊNCIA DA JUSTIÇA DO TRABALHO PARA DETERMINAR A APRESENTAÇÃO DA GFIP. |
| 43 | VIGENTE | Cálculo / Liquidação | APLICAÇÃO DO ART. 916 DO CPC/2015. PARCELAMENTO DO CRÉDITO TRABALHISTA. |
| 44 | VIGENTE | Execução processual | REQUISIÇÃO DE PEQUENO VALOR. LIMITE. |
| 45 | CANCELADA | Execução processual | MULTA DO ART. 523, § 1º, DO CPC/2015. DEVEDOR SUBSIDIÁRIO ENTE PÚBLICO. |
| 46 | VIGENTE | Cálculo / Liquidação | MULTA DO ART. 477, § 8º, DA CLT. |
| 47 | VIGENTE | Execução processual | AMBEV. GRATIFICAÇÃO CONDICIONAL DE ASSIDUIDADE (GCA). |
| 48 | VIGENTE | Execução processual | REDIRECIONAMENTO DA EXECUÇÃO. SÓCIO-RETIRANTE. |
| 49 | CANCELADA | Cálculo / Liquidação | ATUALIZAÇÃO MONETÁRIA DOS DÉBITOS TRABALHISTAS. |
| 50 | CANCELADA | Execução processual | CONTRIBUIÇÃO PREVIDENCIÁRIA. PROCESSO FALIMENTAR OU RECUPERAÇÃO JUDICIAL. |
| 51 | VIGENTE | Execução processual | REDIRECIONAMENTO DA EXECUÇÃO. RESPONSABILIDADE DO SÓCIO. PRAZO DO ARTIGO 1032 DO CÓDIGO CIVIL. |
| 52 | VIGENTE | Cálculo / Liquidação | ATUALIZAÇÃO MONETÁRIA. |
| 53 | VIGENTE | Cálculo / Liquidação | IMPOSTO DE RENDA RECOLHIDO. DEVOLUÇÃO. |
| 54 | VIGENTE | Cálculo / Liquidação | HONORÁRIOS ADVOCATÍCIOS/ASSISTENCIAIS. INCIDENTES DA EXECUÇÃO. |
| 55 | VIGENTE | Cálculo / Liquidação | FAZENDA PÚBLICA. JUROS. COISA JULGADA. |
| 56 | VIGENTE | Cálculo / Liquidação | LIQUIDAÇÃO/EXECUÇÃO DE PARCELAS VINCENDAS. ARTIGO 323 DO CPC. |
| 57 | VIGENTE | Cálculo / Liquidação | AGRAVO DE PETIÇÃO. HONORÁRIOS ADVOCATÍCIOS/ASSISTENCIAIS. PARCELAS VINCENDAS. |
| 58 | VIGENTE | Cálculo / Liquidação | CONTRIBUIÇÕES PREVIDENCIÁRIAS DEVIDAS EM CASO DE RENÚNCIA DE PARTE DO CRÉDITO PELO EXEQUENTE. |
| 59 | VIGENTE | Execução processual | RESPONSABILIDADE DO SÓCIO. INGRESSO NA SOCIEDADE APÓS SUA CONSTITUIÇÃO. |
| 60 | VIGENTE | Execução processual | DESPESAS PROCESSUAIS NA FASE DE EXECUÇÃO. RESPONSABILIDADE PELO PAGAMENTO. |
| 61 | VIGENTE | Cálculo / Liquidação | REINTEGRAÇÃO NO EMPREGO. CÁLCULO DAS PARCELAS DEVIDAS NO PERÍODO DE AFASTAMENTO. |
| 62 | VIGENTE | Cálculo / Liquidação | CRITÉRIO DE CÁLCULO. DIVISOR PARA O CÁLCULO DA INTEGRAÇÃO DAS PARCELAS VARIÁVEIS. |
| 63 | VIGENTE | Execução processual | CAIXA ECONÔMICA FEDERAL. PARCELA PORTE. BASE DE CÁLCULO DA COMPLEMENTAÇÃO DE APOSENTADORIA. |
| 64 | VIGENTE | Cálculo / Liquidação | CÁLCULOS. PRECLUSÃO. ERRO. COISA JULGADA. |
| 65 | VIGENTE | Execução processual | PETROBRÁS. PARCELA KA. DIFERENÇAS DE COMPLEMENTAÇÃO DE APOSENTADORIA. REAJUSTES APLICÁVEIS. |
| 66 | VIGENTE | Execução processual | FRAUDE À EXECUÇÃO. ALIENAÇÃO DE BEM DO EXECUTADO EM FRAUDE À EXECUÇÃO. |
| 67 | VIGENTE | Cálculo / Liquidação | INSS - COTA PATRONAL - LEI Nº 12.546/2011. |
| 68 | VIGENTE | Cálculo / Liquidação | HORAS EXTRAS. ADICIONAL NOTURNO. ABONO PECUNIÁRIO. REFLEXOS. |
| 69 | CANCELADA | Cálculo / Liquidação | MULTA DO ARTIGO 523, § 1º, DO CPC/2015. FORMAS DE APLICABILIDADE. |
| 70 | CANCELADA | Cálculo / Liquidação | MULTA DO ART. 523, § 1º, DO CPC/2015. BASE DE CÁLCULO. |
| 71 | VIGENTE | Execução processual | ALIENAÇÃO FIDUCIÁRIA. PENHORA. |
| 72 | VIGENTE | Execução processual | VAGA DE GARAGEM OU ESTACIONAMENTO EM CONDOMÍNIOS. PENHORA. |
| 73 | VIGENTE | Cálculo / Liquidação | PARCELAS DEVIDAS. PRESCRIÇÃO. EXIGIBILIDADE. |
| 74 | VIGENTE | Execução processual | SÓCIO. LEGITIMIDADE. EMBARGOS DE TERCEIRO. |
| 75 | VIGENTE | Execução processual | PENHORA DE CONTA POUPANÇA. UTILIZAÇÃO COM CARACTERÍSTICAS DE CONTA-CORRENTE. DESVIRTUAMENTO DE FINALIDADE. POSSIBILIDADE. |
| 76 | VIGENTE | Execução processual | EXECUÇÃO. PARCELAS VINCENDAS. ALTERAÇÃO DE SITUAÇÃO DE FATO. AÇÃO REVISIONAL. |
| 77 | VIGENTE | Execução processual | RESPONSABILIDADE SUBSIDIÁRIA. CLÁUSULA PENAL. ACORDO. |
| 78 | CANCELADA | Execução processual | CONSTRIÇÃO JUDICIAL DE SALÁRIOS E PROVENTOS. ARTIGO 833, §2º, DO CPC/2015. INTERPRETAÇÃO À LUZ DO PRINCÍPIO DA DIGNIDADE DA PESSOA HUMANA (ARTIGO 1º, III, DA CF). NATUREZA ALIMENTAR TANTO DO CRÉDITO EXEQUENDO QUANTO DO SALÁRIO DO DEVEDOR. PONDERAÇÃO. |
| 79 | VIGENTE | Execução processual | EXECUÇÃO PROVISÓRIA. LIBERAÇÃO DE VALORES CONTROVERSOS. INVIABILIDADE. |
| 80 | VIGENTE | Cálculo / Liquidação | ÍNDICE DE CORREÇÃO MONETÁRIA FIXADO EM DECISÃO DEFINITIVA TRANSITADA EM JULGADO. INVIABILIDADE DE MODIFICAÇÃO. COISA JULGADA E PRECLUSÃO. ARTIGOS 5º, XXXVI, DA CF/88, 836, ¿CAPUT¿, E 879, §1º, DA CLT. |
| 81 | VIGENTE | Execução processual | ECT EMPRESA BRASILEIRA DE CORREIOS E TELÉGRAFOS. AGRAVO DE PETIÇÃO DA EXECUTADA. CONCESSÃO DE PROGRESSÃO HORIZONTAL POR ANTIGUIDADE COM APLICAÇÃO DE PERCENTUAL. |
| 82 | VIGENTE | Execução processual | PRAZO PARA IMPUGNAÇÃO À SENTENÇA DE LIQUIDAÇÃO E OPOSIÇÃO DE EMBARGOS À EXECUÇÃO. GARANTIA INTEGRAL/PARCIAL DO JUÍZO. |
| 83 | VIGENTE | Cálculo / Liquidação | RENÚNCIA DE PARTE DO PRINCIPAL PELO CREDOR TRABALHISTA. REDUÇÃO PROPORCIONAL DOS HONORÁRIOS ADVOCATÍCIOS. |
| 84 | CANCELADA | Execução processual | LIBERAÇÃO DE VALORES DEPOSITADOS. MASSA FALIDA. EMPRESA EM RECUPERAÇÃO JUDICIAL. |
| 85 | VIGENTE | Execução processual | FALÊNCIA. RECUPERAÇÃO JUDICIAL. REDIRECIONAMENTO DA EXECUÇÃO. |
| 86 | VIGENTE | Cálculo / Liquidação | PENSIONAMENTO. REMUNERAÇÃO. REAJUSTES. |
| 87 | VIGENTE | Execução processual | PENHORA EM CONTA POUPANÇA. CRÉDITOS TRABALHISTAS. CPC/2015. |
| 88 | VIGENTE | Cálculo / Liquidação | CONTRIBUIÇÕES PREVIDENCIÁRIAS. COTA EMPREGADO. CORREÇÃO MONETÁRIA E JUROS. |
| 89 | VIGENTE | Cálculo / Liquidação | CLÁUSULA PENAL. PARCELA PAGA EM ATRASO. |
| 90 | CANCELADA | Cálculo / Liquidação | FGTS. ÍNDICE JAM E JUROS DE MORA. |
| 91 | VIGENTE | Execução processual | RECUPERAÇÃO JUDICIAL OU FALÊNCIA. SALDO DE DEPÓSITOS. JUÍZO UNIVERSAL. |
| 92 | VIGENTE | Execução processual | PENHORA. BEM DE FAMÍLIA. IMÓVEL DE ALTO VALOR. |
| 93 | VIGENTE | Cálculo / Liquidação | DIFERENÇAS SALARIAIS COM REFLEXOS EM REPOUSOS SEMANAIS REMUNERADOS. |
| 94 | VIGENTE | Execução processual | INCIDENTE DE DESCONSIDERAÇÃO DA PERSONALIDADE JURÍDICA. |
| 95 | VIGENTE | Execução processual | EXECUÇÃO. DESARQUIVAMENTO. PROSSEGUIMENTO. DILIGÊNCIAS. |
| 96 | CANCELADA | Cálculo / Liquidação | FGTS. REFLEXOS DIRETOS. |
| 97 | VIGENTE | Execução processual | HONORÁRIOS ADVOCATÍCIOS CONTRATUAIS. COMPETÊNCIA. |
| 98 | VIGENTE | Execução processual | CORSAN. REFLEXOS DAS DIFERENÇAS SALARIAIS. COMPLEMENTO SALARIAL. |
| 99 | VIGENTE | Execução processual | CONVERSÃO DA COMPLEMENTAÇÃO DE APOSENTADORIA EM COMPLEMENTAÇÃO DE PENSÃO. PARCELAS VENCIDAS E VINCENDAS. FALECIMENTO DO AUTOR NO CURSO DA AÇÃO. |
| 100 | VIGENTE | Cálculo / Liquidação | COMISSÕES. REPOUSOS. BASE DE CÁLCULO DAS HORAS EXTRAS. |
| 101 | VIGENTE | Execução processual | PRESCRIÇÃO INTERCORRENTE. PRAZO. SUSPENSÃO. |
| 102 | VIGENTE | Execução processual | GARANTIA DA EXECUÇÃO. SEGURO GARANTIA. |
| 103 | VIGENTE | Cálculo / Liquidação | CUSTAS PROCESSUAIS. DEVOLUÇÃO. PROCEDIMENTO. |
| 104 | VIGENTE | Execução processual | FERRAMENTA DE EXECUÇÃO SNIPER. UTILIZAÇÃO. |
| 105 | VIGENTE | Cálculo / Liquidação | CUSTAS PROCESSUAIS. COMPLEMENTAÇÃO. LIMITE. |
| 106 | VIGENTE | Execução processual | EXECUÇÃO DE CRÉDITOS NÃO DECORRENTES DO CONTRATO DE TRABALHO. REDIRECIONAMENTO AO PATRIMÔNIO DE ADMINISTRADORES OU DE SÓCIOS. PRESSUPOSTOS. |
| 107 | VIGENTE | Cálculo / Liquidação | ASTREINTES. JUROS DE MORA SOBRE MULTA PROCESSUAL. NÃO CABIMENTO. |
| 108 | VIGENTE | Execução processual | EXECUÇÃO DE CRÉDITO TRABALHISTA. PENHORA DE RESTITUIÇÃO DE IMPOSTO DE RENDA RETIDO. CABIMENTO. |
| 109 | VIGENTE | Execução processual | JUSTIÇA GRATUITA AO EXECUTADO PESSOA NATURAL, INCLUSIVE EMPRESÁRIO INDIVIDUAL |
| 110 | VIGENTE | Cálculo / Liquidação | CORREÇÃO MONETÁRIA DAS CONTRIBUIÇÕES PREVIDENCIÁRIAS. CRITÉRIO DAS ADC 58 E ADC 59. |
| 111 | VIGENTE | Cálculo / Liquidação | CRÉDITO TRABALHISTA. FATOR DE ATUALIZAÇÃO A PARTIR DO DECIDIDO PELO STF NO JULGAMENTO DAS ADC 58 E ADC 59. SELIC "RECEITA FEDERAL" |
| 112 | VIGENTE | Execução processual | RECUPERAÇÃO JUDICIAL. CRÉDITO CONCURSAL. NOVAÇÃO. EFEITOS EM RELAÇÃO A DEVEDORES SUBSIDIÁRIOS |
| 113 | VIGENTE | Cálculo / Liquidação | PARCELAMENTO DO DÉBITO EXEQUENDO COM BASE NO ART. 916 DO CPC. CORREÇÃO MONETÁRIA E JUROS |
| 114 | VIGENTE | Execução processual | MEDIDAS COERCITIVAS PARA CUMPRIMENTO DO TÍTULO EXECUTIVO. ADI 5.941. ART. 139, IV, DO CPC. REQUISITOS PARA APLICAÇÃO NO PROCESSO DE EXECUÇÃO TRABALHISTA |
| 115 | VIGENTE | Execução processual | BUSCA PATRIMONIAL. SISTEMA DE INVESTIGAÇÃO DE MOVIMENTAÇÕES BANCÁRIAS: SISBAJUD/SIMBA. CABIMENTO |
| 116 | VIGENTE | Execução processual | MANDADO DE SEGURANÇA NA EXECUÇÃO. DESCONSTITUIÇÃO DE ATOS DE CONSTRIÇÃO QUANDO HÁ OUTRA MEDIDA PROCESSUAL. NÃO CABIMENTO |
