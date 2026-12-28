# Encargos: INSS do empregado e IRPF (mensal e RRA)

A operação `encargos` simula a contribuição previdenciária do segurado empregado e o Imposto de Renda Retido na Fonte (mensal ou RRA — Rendimentos Recebidos Acumuladamente, art. 12-A da Lei 7.713/88) a partir das tabelas locais do pacote oficial.

```powershell
calculo-rs encargos exemplos/encargos.json
```

## Exemplos de uso

**Competência mensal (INSS + IRPF de janeiro/2026)**

```json
{
  "competencia": "2026-01",
  "base_inss": "6000.00",
  "bruto_irpf": "6000.00",
  "deduzir_inss": true
}
```

Retorna INSS de **R$ 641,52** (progressivo em 4 faixas), base de IRPF de **R$ 5.358,48** e IRPF devido de **R$ 385,11** (já aplicada a redução progressiva da tabela 2026).

**RRA — Rendimentos Recebidos Acumuladamente (12 meses, 2 dependentes, INSS acumulado já apurado)**

```json
{
  "competencia": "2026-01",
  "base_inss": "0",
  "bruto_irpf": "72000.00",
  "deduzir_inss": false,
  "dependentes": 2,
  "outras_deducoes": "6000.00",
  "meses_rra": 12
}
```

Com a tabela de `2026-01`, o desconto simplificado escalado (`12 × 607,20 = R$ 7.286,40`) supera as deduções legais (`6.000,00 + 2 × 189,59 = R$ 6.379,18`), resultando em base de **R$ 64.713,60** e IRPF RRA devido de **R$ 4.734,52** — idêntico ao `OcorrenciaDeIrpf` do PJe-Calc 2.16.0.

## Regras verificadas no PJe-Calc 2.16.0

O comparador [Encargos.java](../scripts/Encargos.java) executa os métodos reais de `TabelaPrevidenciariaSeguradoEmpregado`, `TabelaIrpf` e `OcorrenciaDeIrpf` da distribuição 2.16.0 em **22 casos** (15 faixas mensais + 7 cenários RRA com 12 e 24 meses e dependentes), confrontados em `tests/encargos.txt`:

- **INSS progressivo** (competência a partir de `2020-03`, `DATA_REFORMA_PREVIDENCIA`): aplica cada faixa sobre `(fim - inicio + 0,01)` (conforme `FaixaPrevidenciaria.calcularValorNaFaixa`), respeitando `RVLTETOBENEFICIO` e `RVLTETOMAXIMO`. Antes de `2020-03`, aplica alíquota única da faixa.
- **Desconto simplificado do IRPF** (a partir de `2025-01`, `TabelaIrpf.obterValorDescontoSimplificado`): `25%` do limite da 1ª faixa arredondado em centavos, multiplicado por `meses_rra` em `OcorrenciaDeIrpf.atualizarValoresDaTabela`. O motor adota automaticamente o maior valor entre deduções legais e desconto simplificado.
- **Dependentes**: `RVLDEDUCAOPORDEPENDENTE × dependentes`, sem multiplicar por `meses_rra`, conforme `MaquinaDeCalculoDeIrpf` (bytecode de `liquidar`).
- **Escala RRA (`meses_rra` de 1 a 600)**: `TabelaIrpf.obterFaixaParaValor(base, meses)` multiplica os limites superiores das faixas, a parcela a deduzir (`deducao_faixa`) e os parâmetros de isenção/redução de 2026 (`RVLTETOFAIXAISENCAO`, `RVLTETOFAIXAREDUCAO`, `RVLPARCELAFAIXAREDUCAO`) por `meses_rra` no contexto de 38 dígitos.
- **Exclusão de juros de mora do IRPF (OJ 400 SDI-1 TST / Tema 808 STF)**: o campo opcional `juros_mora` é excluído automaticamente da base tributável do IRPF (`incluir_juros_no_irpf: false` por padrão) e registrado em `irpf.juros_excluidos_oj_400`. Caso o usuário force `incluir_juros_no_irpf: true` (por coisa julgada específica), o retorno emite alerta explícito.
- **Redução e isenção de 2026** (`OcorrenciaDeIrpf.hasIsencao`, `hasReducao`, `getFatorReducao`, `getValorReducao`): avalia a renda bruta (antes das deduções) frente ao teto de isenção e ao teto de redução (escalados por `meses_rra`).

## Limites

- O INSS calculado refere-se a uma única competência mensal do segurado empregado. Em simulações de RRA, informe `base_inss: "0"`, `deduzir_inss: false` e passe a soma das contribuições previdenciárias mensais já apuradas em `outras_deducoes`.
- Não inclui contribuição patronal, múltiplos vínculos, retenções anteriores ou atualização do imposto.
