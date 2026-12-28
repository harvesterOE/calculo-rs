# Acumulação de índices de correção monetária

A operação `indices` lê diretamente as séries oficiais do pacote local `.idc` (em memória, com cache por seção) e acumula os fatores de correção monetária ou juros diários exatamente como `CalculadorDeIndices` e `TabelaDeCorrecaoMonetaria` do PJe-Calc 2.16.0.

O campo `fator` devolvido (normalizado em até 12 casas decimais) pode ser usado diretamente no campo `indice` das operações `calcular` e `horas_extras`, eliminando a necessidade de a LLM multiplicar dezenas de taxas mensais manualmente.

```powershell
calculo-rs indices exemplos/indices.json
```

## Séries suportadas

| Série (`indice`) | Tabela no pacote | Periodicidade | Modo no PJe-Calc |
|---|---|---|---|
| `ipcae` | `TBIPCAE` | Mensal | Composto |
| `ipca` | `TBIPCA` | Mensal | Composto |
| `inpc` | `TBINPC` | Mensal | Composto |
| `igpm` | `TBIGPM` | Mensal | Composto |
| `ipc` | `TBIPC` | Mensal | Composto |
| `tr` | `TBTR` | Mensal | Composto |
| `ipcaetr` | `TBIPCAETR` | Mensal | Composto |
| `unica_jt_mensal` | `TBTABELAUNICAJTMENSAL` | Mensal | Composto |
| `selic_fazenda` | `TBSELICFAZENDA` | Mensal | Soma (`ignorar_negativos = false`) |
| `selic_diaria` | `TBSELICDIARIA` | Diária | Composto |
| `jam` | `TBJAM` | Diária | Composto |
| `unica_jt_diaria` | `TBTABELAUNICAJTDIARIA` | Diária | Composto |
| `tuacdt` | `TBTUACDT` | Diária | Composto |
| `taxa_legal` | `TBJUROSTAXALEGAL` | Diária | Soma (`ignorar_negativos = true`) |

## Parâmetros principais

- `inicio` e `fim`: `AAAA-MM` para séries mensais; `AAAA-MM-DD` (ou `AAAA-MM`) para séries diárias. Somente datas a partir de `1994-07` (Plano Real).
- `combinar_com` e `a_partir_de` (séries mensais): permite compor dois índices mensais em uma única consulta, mudando para `combinar_com` a partir da competência `a_partir_de` (por exemplo, `indice: "ipcae"`, `combinar_com: "selic_fazenda"`, `a_partir_de: "2024-06"`, alinhado às ADCs 58/59 do STF e à **OJ 111 da SEEx/TRT4**, que determina o uso da SELIC Receita Federal simples).
- `regra` (apenas para séries mensais):
  - `mes_vencimento` (padrão): cada competência `M` recebe o fator acumulado de `M` até `fim`.
  - `mes_subsequente`: reproduz `IndicesAcumuladosEnum.MES_SUBSEQUENTE_AO_VENCIMENTO` (`TabelaDeCorrecaoMonetaria.ajustarData`). Cada competência `M` recebe o fator acumulado de `M + 1 mês` até `fim`; na competência `fim`, o fator é `"1"`.
- `ignorar_negativos`: substitui taxas negativas por zero (fator `1`), reproduzindo `CalculadorDeIndices.obterTabelaDeIndicesIgnorandoTaxasNegativas`. Em `taxa_legal`, o PJe-Calc ignora negativos por padrão (`RepositorioDeJurosTaxaLegal`); em `selic_fazenda`, mantém taxas negativas (`RepositorioDeIndiceSelicFazenda`).
- `resumo`: quando verdadeiro, omite a lista detalhada `serie` e retorna apenas `fator_total`, `fator_total_exato`, `variacao_percentual` e limites do intervalo (ideal para séries diárias longas).

## Evidência e paridade com o Java 2.16.0

O comparador [Indices.java](../scripts/Indices.java) invoca diretamente `CalculadorDeIndices.calcularIndiceAcumulado`, `obterTabelaDeIndicesIgnorandoTaxasNegativas` e `calcularIndiceAcumuladoComSomas` do JAR `pjecalc-negocio-2.16.0.jar` sobre taxas reais de 2026 do pacote TRT8 (`inpc` com meses de deflação `-0,01%` e `-0,32%`, `selic_fazenda`, `selic_diaria` e `taxa_legal`). O teste `indices::tests::confrontar_acumulacao_com_java_2160` valida **todas as 47 saídas** com paridade exata nos 38 algarismos significativos (`fator_exato`).

## Limites

- Acumula séries no período do Real (desde `1994-07`), sem conversão automática de moedas históricas anteriores ao Real.
- Para regimes combinados entre duas séries mensais (como ADC 58: `ipcae` pré-judicial + `selic_fazenda` simples pela OJ 111 SEEx/TRT4), use `combinar_com` e `a_partir_de` diretamente. Para combinações entre série mensal e diária (como Lei 14.905/2024: IPCA mensal + Taxa Legal diária), consulte cada trecho separadamente e componha os fatores explicitamente (ou encadeie via `lote`).
