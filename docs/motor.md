# Cálculo de verbas, reflexos, FGTS e horas extras

As operações `calcular` e `horas_extras` executam o núcleo aritmético do `calculo-rs`. Todos os valores decimais trafegam como texto com ponto decimal (por exemplo `"2200.00"`), nunca por ponto flutuante binário (`f64`).

## Operação `calcular`

A operação `calcular` processa uma lista ordenada de ocorrências (`ocorrencias`) e lançamentos mensais opcionais de FGTS (`fgts`).

```powershell
calculo-rs calcular exemplos/calcular.json
```

### Fórmulas suportadas

| Tipo (`formula.tipo`) | Comportamento |
|---|---|
| `informada` | Usa `devido` diretamente em centavos inteiros. |
| `calculada` | `base ÷ divisor × multiplicador × quantidade × (2 se dobra, senão 1)`. |
| `reflexo` | Soma as diferenças nominais das verbas listadas em `bases` no mesmo mês (declaradas antes na entrada) e aplica `divisor`, `multiplicador`, `quantidade` e `dobra`. |

### Regras reproduzidas do PJe-Calc 2.16.0

A validação contra a versão 2.16.0 (`pjecalc-negocio-2.16.0.jar` e `pjecalc-base-2.16.0.jar`) usou o comparador [Referencia.java](../scripts/Referencia.java) em **256 cenários** (1.536 comparações exatas cobrindo `devido`, `diferenca`, `corrigido`, FGTS `devido`, FGTS `diferenca` e `juros`):

- **Precisão intermediária (`Utils.CONTEXTO_MATEMATICO`)**: 38 algarismos significativos com arredondamento `HALF_UP`.
- **Arredondamento monetário (`Utils.arredondarValorMonetario`)**: 2 casas decimais com `HALF_EVEN` (empate para o dígito par: `0,125 -> 0,12` e `0,375 -> 0,38`), aplicado ao `devido` e aos totais finais.
- **Diferença**: se `ativo = false`, a diferença é zero; se `ativo = true`, `diferenca = devido - pago`, zerando negativos apenas quando `zerar_negativo = true`.
- **Composição do principal**: ocorrências com `compor_principal = false` ainda ficam disponíveis como base de reflexos e de FGTS no mesmo mês, mas não entram nos totais principais.
- **Correção e juros**: `corrigido = diferenca × indice` e `juros = corrigido × juros_percentual ÷ 100`, preservando precisão intermediária (como `OcorrenciaDeVerba.getDiferencaCorrigida` e `Utils.aplicarJuros`).
- **FGTS mensal**: `base = base_historico + soma(bases)`, `devido = base × aliquota ÷ 100` (`"2"` ou `"8"`), `diferenca = max(0, devido - depositado)`, `corrigido = diferenca × indice`.

Use `"resumo": true` em lotes extensos para economizar tokens da LLM mantendo totais gerais e por verba.

## Operação `horas_extras`

`horas_extras` compõe automaticamente `periodos` e `calcular` para simular múltiplos meses de horas extras sem obrigar a LLM a repetir fórmulas mês a mês:

```powershell
calculo-rs horas_extras exemplos/horas_extras.json
```

- Converte `adicional_percentual` (ex.: `"50"`) no multiplicador `1 + adicional/100` (`"1.5"`).
- Quando `reflexo_repouso = true`, conta `dias_uteis` e `repousos_ou_feriados` de cada competência (conforme `sabado_util` e `feriados` informados) e gera o reflexo de DSR (`diferenca_he ÷ dias_uteis × repousos_ou_feriados`, Súmula 172 TST / OJ 20 SEEx/TRT4).
- **Modulação da OJ 394 SDI-1 TST (`regra_oj_394`)**: por padrão (`"modular_2023"`), o DSR majorado integra a base do FGTS apenas a partir de `2023-03` (com aviso no mês de transição `2023-03` cujo marco exato é 20/03/2023); aceita ainda `"sempre"` e `"nunca"`.
- **Abatimento global da OJ 415 SDI-1 TST / IRR 252 (`abatimento_global`)**: quando `true`, transporta eventuais saldos pagos a maior em um mês para abater diferenças de horas extras de competências subsequentes (além do modo padrão `false`, mês a mês, que emite alerta se houver valores em `pago`).
- Quando `aliquota_fgts` (`"2"` ou `"8"`) é informada, lança o FGTS sobre as diferenças de horas extras (e do repouso conforme `regra_oj_394`) usando o mesmo índice mensal.
- Aceita sobrescrita mensal de `salario`, `pago`, `repouso_pago`, `indice` e `juros_percentual`, e exige todas as competências do intervalo em ordem cronológica (sem lacunas silenciosas).

Para obter automaticamente os fatores de `indice` a partir das tabelas oficiais, consulte [Acumulação de índices](indices.md).
