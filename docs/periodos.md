# Apuração de períodos

Use `periodos::apurar` para conferir um vínculo contínuo e obter quantidades que alimentam as verbas. A entrada exige datas sem horário e uma decisão explícita sobre o sábado. Não há campos para nome, CPF ou número de processo.

```json
{
  "admissao": "2024-01-17",
  "demissao": "2024-03-14",
  "sabado_util": true,
  "feriados": [],
  "faltas_injustificadas": [],
  "projetar_aviso": false,
  "salario_mensal": "3000.00"
}
```

Nos três meses do exemplo, janeiro tem 15 dias de vínculo, fevereiro tem 29 e março tem 14. Janeiro e fevereiro geram um avo de 13º cada. O resultado contém 2 avos de 13º, 2 avos de férias e 30 dias de aviso calculado. Com a base opcional de R$ 3.000,00, as estimativas são R$ 500,00 de 13º, R$ 500,00 de férias e R$ 166,67 do terço. Uma falta injustificada em janeiro reduz o 13º para 1 avo. A contagem de meses para seguro-desemprego continua em 2.

## Parâmetros e interpretação

| Campo | Como usar |
|---|---|
| `admissao`, `demissao` | Dias inclusivos em AAAA-MM-DD, de 1900 a 2200. Vínculo de até 100 anos. Informe a demissão antes da projeção. |
| `sabado_util` | Quando falso, sábado e domingo contam como repousos. Quando verdadeiro, apenas domingo. |
| `feriados` | Datas dentro do vínculo, sem duplicação. O padrão é uma lista vazia. Informe também os feriados nacionais que se aplicam ao caso. |
| `faltas_injustificadas` | Um dia por item, sem duplicação. O padrão é uma lista vazia. As faltas entram nos avos de 13º e na definição do prazo anual de férias. |
| `dias_aviso_informados` | Prazo manual de 1 a 365 dias. Se omitido, o cálculo usa os anos completos do vínculo, até o teto de 90 dias. Para o prazo fixo de 30 dias, informe 30. |
| `projetar_aviso` | O padrão é falso. Quando verdadeiro, a projeção integra o tempo para avos e para a contagem de meses de seguro-desemprego. Os dias projetados aparecem separados do calendário de trabalho. |
| `regime_parcial` | O padrão é falso. Ativa a tabela específica de férias para o período aquisitivo encerrado antes de 11/11/2017. |
| `salario_mensal` | Opcional. Texto positivo com ponto decimal, até 12 algarismos inteiros e 2 decimais. O valor vale para **todos** os períodos. |
| `resumo` | O padrão é falso. Use `true` para poupar tokens, mantendo os totais do calendário, o detalhamento anual de 13º e os períodos aquisitivos. |

Cada competência separa `repousos`, `feriados` e a união `repousos_ou_feriados`. Um feriado no domingo aparece nos dois primeiros contadores e apenas uma vez na união. Os dias úteis do calendário não descontam faltas. Uma competência só projetada tem zero dias de trabalho.

O módulo distribui os avos de 13º por ano civil. Para férias, mostra períodos completos até a demissão e uma fração residual de pelo menos 15 dias, quando houver. A fração inclui eventual projeção e pode exceder 12 avos. O período concessivo só aparece para os anos completos. O campo `meses_para_seguro_desemprego` mede a duração em meses elegíveis ao critério temporal do programa. A concessão do benefício exige outras verificações.

## Escopo das estimativas

As fórmulas abaixo são uma escolha da interface Rust para simular uma base constante. O motor decimal compartilhado arredonda cada parcela a centavos, com empates para o algarismo par. A API omite os valores se faltar o salário.

| Estimativa bruta | Fórmula, com S igual ao salário mensal informado |
|---|---|
| Aviso | S ÷ 30 × dias de aviso |
| 13º por ano | S ÷ 12 × avos |
| Férias por período | S ÷ 360 × (avos × prazo anual em dias) |
| Terço, em separado | S ÷ 1080 × (avos × prazo anual em dias) |

Os valores indicam a dimensão das parcelas, sem concluir se houve pagamento, se o aviso é devido ou se as férias foram gozadas. Não há soma das estimativas. O módulo não trata salário variável, médias, períodos de suspensão, reinício de aquisição, férias coletivas, prescrição, dobra, abono, descontos, incidências ou correção. O agrupamento anual não replica os lançamentos de dezembro em datas de pagamento específicas. A apuração usa dias civis sem fuso horário. Cálculos Java históricos que dividem milissegundos por 86.400.000 podem divergir em transições de horário de verão.

## Evidência e reprodução

A referência foi a [distribuição x64 do TRT8](https://www.trt8.jus.br/pjecalc-cidadao/instalando-o-pje-calc-cidadao), versão 2.16.0. O inventário REA do JAR de negócio tem ID `ev_b4c6c1ab0801b3f8d7e2eab999d960c3685d5008d4238e327cbb5021a0acb4e5`. Os deslocamentos abaixo são de instruções JVM vistas com `javap -p -c` nos JARs `pjecalc-base` e `pjecalc-negocio` dessa versão. O inventário identifica o artefato. A leitura dos métodos fundamenta a interpretação de cada regra.

| Método ou trecho observado | Regra reproduzida |
|---|---|
| `HelperDate.countYears` (13–62) e `CalculoDaQuantidadeApuradaDoPrazoAvisoPrevio.executar` (12–50) | O aniversário menos um dia completa o ano. O prazo é o menor entre 90 e 30 + 3 por ano. |
| `Calculo.obterQuantidadeAdicionalAvisoPrevio` (0–65) e `ApresentadorCalculo.isAvisarSobreAvisoCalculado` na camada web | Há prazo calculado, informado ou padrão. O apresentador sinaliza demissão anterior a 13/10/2011 no modo calculado. |
| `Periodo.totalDeDias` e filtros `WorkDaysFilter`, `NotWorkDaysFilter`, `WeekendOrHolidaysFilter` de `HelperDate` | Intervalo inclusivo. Dias úteis, repousos e a união de repousos e feriados usam filtros distintos. |
| `Quantidade.resolverValor` (1273–1700) e `Calculo.obterQuantidadeDeMesesEntreAdmissaoEDemissaoParaSeguroDesemprego` (26–138) | Para 13º, o mês precisa de 15 dias após excluir faltas injustificadas. Para a duração do seguro, o limiar é de 15 dias corridos. |
| `HelperDate.breakInYears`, `RepositorioDeCalculo.gerarPeriodosDeFerias` e `MaquinaDeCalculo.executarGerarOcorrencias` (579–710) | Períodos anuais ancorados na admissão e uma fração final com a projeção facultativa. |
| `Quantidade.resolverValor` (1703–1958), com a limitação de avos desativada | A partir do início aquisitivo, conta meses e acrescenta um avo para fração residual de pelo menos 15 dias. |
| `Ferias.sugerirPrazo`, `Ferias.encontrarPrazoFeriasProporcionais` e `CalculoDoPrazoDeFerias.executar` (42–169) | Fora do regime parcial anterior à reforma, os limites de faltas são 5, 14, 23 e 32 para prazos de 30, 24, 18 e 12 dias. Acima disso o prazo é zero. No ramo parcial anterior, até 7 faltas dão 18 dias e as demais, 9. |

O [comparador Java](../scripts/VetoresPeriodos.java) chamou métodos isolados em memória com datas fictícias, sem iniciar o servidor ou abrir o banco. Foram 27 entradas e 35 valores de referência reproduzidos nos [testes Rust](../src/periodos.rs). A comparação cobre somente os métodos e parâmetros indicados, sem verificar uma liquidação completa.

| Grupo | Entradas | Saídas do Java e do Rust |
|---|---|---|
| Aviso a partir de 29/02/2020 | 26/02/2021, 27/02/2021, 28/02/2043 | 30, 33, 90 dias |
| Prazo parcial até 10/11/2017 | 5, 6, 7, 8, 14, 15, 23, 24, 32, 33 faltas | 18, 18, 18, 9, 9, 9, 9, 9, 9, 9 dias |
| Prazo parcial até 11/11/2017 | Mesmas faltas | 30, 24, 24, 24, 24, 18, 18, 12, 12, 0 dias |
| Admissão em 31/01/2024, sem faltas ou projeção | 13/03, 14/03, 13/04 e 14/04 de 2024 | Férias em avos 1, 2, 2, 3. Tanto o 13º em avos quanto o seguro em meses deram 1, 1, 2, 2. |

Para repetir no PowerShell com JDK 17, use os JARs de `WEB-INF/lib` da distribuição verificada em uma pasta local `.analise/lib`. O comparador é opcional e não integra o executável Rust.

```powershell
New-Item -ItemType Directory -Force .analise/periodos | Out-Null
javac -proc:none -encoding UTF-8 -classpath ".analise/lib/*" -d .analise/periodos scripts/VetoresPeriodos.java
java "-Duser.timezone=UTC" -classpath ".analise/periodos;.analise/lib/*" VetoresPeriodos
cargo test --locked --lib periodos::
```
