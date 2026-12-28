# Fechamento: multa do FGTS, honorários, custas e resumo líquido

A operação `fechamento` consolida os totais já atualizados de uma liquidação trabalhista, calculando multa rescisória do FGTS, multa do art. 467 sobre o FGTS, honorários sucumbenciais, custas judiciais de conhecimento com piso/teto oficiais das tabelas locais e o demonstrativo líquido reclamante/reclamado.

```powershell
calculo-rs fechamento exemplos/fechamento.json
```

## Exemplo

```json
{
  "competencia_liquidacao": "2026-01",
  "principal_com_juros": "10000.00",
  "fgts_corrigido": "800.00",
  "aliquota_multa_fgts": "40",
  "inss_reclamante": "600.00",
  "inss_reclamado": "2000.00",
  "irpf_reclamante": "250.00",
  "honorarios_percentual": "10"
}
```

Com o pacote TRT8 de `2026-01`:
- Multa FGTS (40% sobre R$ 800,00): **R$ 320,00** (total FGTS = R$ 1.120,00).
- Bruto do reclamante: **R$ 11.120,00** (descontos = R$ 850,00; líquido = **R$ 10.270,00**).
- Honorários do reclamado (10% sobre `bruto_menos_inss` = R$ 10.520,00): **R$ 1.052,00**.
- Custas de conhecimento (2% sobre R$ 11.120,00, piso R$ 10,64, teto 4× RGPS = R$ 33.902,20): **R$ 222,40**.
- Total a cargo do reclamado: **R$ 14.394,40**.

## Regras observadas no bytecode 2.16.0

- **Multa do FGTS e art. 467**: alíquotas `"0"`, `"20"` (art. 484-A/culpa recíproca) ou `"40"` (dispensa sem justa causa), com acréscimo opcional de 50% do art. 467 da CLT sobre a multa do FGTS (`Fgts` / `ValorDaMultaDoFgtsEnum`).
- **Honorários sucumbenciais** (`MaquinaDeCalculoDeHonorarios.liquidar`): suporta valor fixo (`honorarios_fixos`) ou percentual sobre `bruto` (alinhado à OJ 348 SDI-1 TST e OJ 18 SEEx/TRT4, sem deduzir INSS/IRPF do reclamante nem incluir cota patronal), `bruto_menos_inss` (padrão PJe-Calc) ou `bruto_menos_inss_e_previdencia`.
- **Custas de conhecimento** (`MaquinaDeCalculoDeCustas.liquidar` e `CustasJudiciais.calcularValorTetoCustasConhecimento`):
  - Alíquota de 2% sobre o bruto da condenação.
  - Piso oficial (`TBPARAMETROCUSTAS.RVLPISOCUSTASCONHECIMENTO`, R$ 10,64) aplicado somente quando o valor calculado é estritamente maior que zero e inferior ao piso.
  - Teto pós-Reforma Trabalhista (Lei 13.467/2017, **OJ 105 II SEEx/TRT4**): `4 × RVLTETOBENEFICIO` da tabela `inss` da competência de liquidação (`4 × 8.475,55 = R$ 33.902,20` em janeiro/2026). Desativável com `aplicar_teto_custas_reforma: false` para sentenças/ações anteriores à vigência da Lei 13.467/2017.
  - **Complementação de custas (OJ 105 I SEEx/TRT4)**: informe `custas_pagas_anteriormente` para abater valores já recolhidos na fase de conhecimento e obter `custas.complementar_a_recolher` (somado a `total_reclamado`).
  - **Melhoria numérica sobre o PJe-Calc Java**: no bytecode de `MaquinaDeCalculoDeCustas`, a constante `DOIS_POR_CENTO` é inicializada como `new BigDecimal(0.02d)` (representação binária IEEE-754 `0.020000000000000000416...`), em vez de `new BigDecimal("0.02")`. O `calculo-rs` aplica a fração decimal exata `2 / 100`.

## Limites

- Consolida valores já atualizados na data de liquidação; não calcula custas de liquidação (0,5%), autos judiciais, juros sobre honorários/custas ou retenção de IR sobre honorários advocatícios.
