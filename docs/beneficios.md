# Salário-família e seguro-desemprego

A operação `beneficios` calcula uma ocorrência nominal com o pacote descrito em [Tabelas auxiliares](tabelas.md). Quem fornece os dados informa se houve reconhecimento do direito, a quantidade e a remuneração pertinente. O programa consulta o mês, seleciona a faixa e devolve o registro de origem, os passos da conta e o total.

```powershell
calculo-rs beneficios exemplos/beneficios.json
```

### Entradas para a CLI ou o MCP

As três entradas abaixo foram verificadas no executável Rust com as tabelas de 11/12/2026. Os valores são exemplos sintéticos.

**Salário-família**

```json
{"tipo":"salario_familia","competencia":"2026-01","remuneracao":"1800.00","quantidade":2,"elegivel":true}
```

Em janeiro de 2026, a segunda faixa indica R$ 67,54 por filho. Para dois filhos e o mês integral, o resultado é **R$ 135,08**. Se a competência incluir admissão ou demissão, informe `admissao` ou `demissao` em `AAAA-MM-DD`. A ausência das datas implica mês integral.

**Seguro-desemprego**

```json
{"tipo":"seguro_desemprego","competencia":"2026-01","remuneracao":"3000.00","quantidade":3,"elegivel":true}
```

Informe o mês da demissão e a média mensal já apurada. Na segunda faixa, o excedente de 777,83 multiplicado por 50% e somado a 1.777,74 produz 2.166,655. As três parcelas totalizam 6.499,965 antes do arredondamento. O total nominal é **R$ 6.499,96**.

**Seguro-desemprego de empregado doméstico**

```json
{"tipo":"seguro_domestico","competencia":"2026-01","quantidade":3,"elegivel":true}
```

O valor por parcela vem de `salario_minimo`. O exemplo dá 3 × 1.621,00, ou **R$ 4.863,00**. Omita `remuneracao` neste modo.

### Regras observadas e escolhas da implementação

A análise estática usou os JARs `pjecalc-negocio` e `pjecalc-base` da versão 2.16.0. As observações descrevem o bytecode dos métodos listados. Os testes exercitam a reimplementação em Rust e o pacote publicado.

- `TabelaSalarioFamilia.getValorSalarioFamiliaParaO` compara a remuneração com o limite superior inclusivo da primeira faixa e depois da segunda. Um limite nulo é ignorado. Quando nenhuma faixa se aplica, o método Java devolve nulo. O Rust apresenta zero com o motivo `sem_faixa_aplicavel` para distinguir esse caso de uma tabela ausente.
- `MaquinaDeCalculoDeSalarioFamilia.proporcionalizarValorSeNecessario` aplica duas verificações independentes. No mês da admissão, conta da admissão até o fim do mês. No da demissão, conta do primeiro dia até o desligamento. Se coincidirem, aplica os dois fatores em sequência. `Periodo.totalDeDias` inclui os extremos e `CalculoDoProporcionalizar.executar` limita os dias a 30, com divisor de 28 ou 29 em fevereiro e 30 nos outros meses. A memória mostra os pares de dias e divisor.
- `MaquinaDeCalculoDeSeguroDesemprego.encontraOValorDoSeguroDesemprego` multiplica a base pelo primeiro percentual até o limite da primeira faixa. Acima dele, usa o segundo percentual sobre o excedente e soma a parcela fixa. A seguir, aplica piso e teto. Se o limite da primeira faixa é nulo, o método adota 9.999.999.999.999,00. O ramo doméstico de `liquidar` consulta o salário mínimo pelo mês da demissão.
- `OcorrenciaDeSalarioFamilia.getValorDevido` e `SeguroDesemprego.getValorDevido` multiplicam o valor unitário pela quantidade antes do arredondamento monetário. `Utils` usa precisão de 38 dígitos nas operações e `HALF_EVEN` nos centavos. Evite arredondar a parcela antes de multiplicar.

A implementação não determina elegibilidade, número de parcelas, filhos habilitados, médias dos históricos ou diferenças de verbas. Quando `elegivel` é falso, o total é zero com motivo explícito. A consulta exige um registro único na competência e rejeita parâmetros incompatíveis. Não há correção, juros, conversão de moedas históricas ou lançamento automático no cálculo principal.
