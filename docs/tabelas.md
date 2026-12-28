# Consulta das tabelas auxiliares

A operação `tabelas` lê o pacote local em memória. Comece com `{}` para descobrir as tabelas disponíveis, seus nomes curtos, a quantidade de registros e a necessidade de indicar o mês. Em seguida, consulte uma tabela por vez.

```powershell
'{}' | calculo-rs tabelas -
'{"tabela":"inss","competencia":"2026-01"}' | calculo-rs tabelas -
'{"tabela":"verba:16"}' | calculo-rs tabelas -
```

Para substituir as tabelas incorporadas, passe `--tabelas caminho.idc` na CLI ou ao iniciar o servidor MCP. Também se aceita a extensão `.zip` com a mesma estrutura interna. O arquivo local permanece intacto. O campo `fonte_tabelas` identifica a origem e o SHA-256 dos bytes efetivamente usados. Compare o resumo com uma fonte confiável e confira a data e o tribunal antes de usar os parâmetros.

## Como interpretar o resultado

| Entrada da ferramenta | Resposta |
|---|---|
| `{}` | Catálogo do pacote. `alias` nulo indica seção encontrada sem filtro implementado. |
| `{"tabela":"salario_minimo","competencia":"2026-01"}` | Um registro com `RVLSALARIO` igual a `"1621"` no pacote incluído. |
| `{"tabela":"inss","competencia":"2026-01"}` | Faixas do segurado empregado, `RVLTETOBENEFICIO` de `"8475.55"` e `RVLTETOMAXIMO` de `"988.09"`. |
| `{"tabela":"irpf","competencia":"2026-01"}` | Limites, percentuais, deduções e três campos de isenção ou redução. |
| `{"tabela":"ipcae","competencia":"2026-01"}` | `RVLINDICE` igual a `"0.2"` no mês. |
| `{"tabela":"selic_diaria","competencia":"2026-01"}` | Os 31 registros daquele mês em ordem de data. |
| `{"tabela":"verbas"}` | Lista compacta de ID e nome dos 170 modelos do pacote. |
| `{"tabela":"verba:16"}` | Modelo completo de horas extras de 50%, multiplicador `"1.5"`, incidências e vínculos em `bases` e `reflexos`. |

Os nomes técnicos também funcionam. Por exemplo, `TBTABELAINSSSEGURADOEMPREGADO` equivale a `inss`. Os valores decimais e identificadores são textos. Um valor ausente continua `null`. Nunca substitua uma competência ausente pela mais próxima sem examinar a validade da tabela.

- Para índices, a competência vem da data do índice. A data de inclusão é metadado. Os valores observados são dados de origem e não acumulam automaticamente correção ou juros.
- Para tabelas de vigência, retornam todos os intervalos que tocam o mês, inclusive os que terminam ou começam no meio dele. Confira qual registro abrange o dia de interesse.
- `feriados_vigentes` lista cadastros vigentes. Para determinar dias efetivamente não trabalhados, ainda é necessário considerar abrangência geográfica, recorrência e exceções.
- A consulta aos modelos de verba descreve as opções do pacote. A decisão judicial e os dados de cada cálculo podem exigir outras incidências, bases ou reflexos.
- Uma tabela existente sem resultado para o filtro devolve `quantidade: 0`. As operações de cálculo que exigem um registro específico rejeitam zero ou vários registros.

## Evidência e limites

O [portal do TRT da 8ª Região](https://www.trt8.jus.br/pjecalc-cidadao/tabelas-auxiliares-trt8) publicou a segunda atualização de dezembro de 2026 em 11/12/2026. O [arquivo de referência](https://www.trt8.jus.br/sites/portal/files/roles/pje-calc/tabelasnacionaisregionais202612111001.idc) tem 567.762 bytes e SHA-256 `5da0d8e4605c277d5109269b55310047a7308ef0d057b6ec6f6466fb8447d26c`. A extensão `.idc` contém um ZIP com um arquivo `.sql` de 14.992.047 bytes, cabeçalho `OFFLINE`, 34 seções e 70.796 registros. Os testes em Rust consultaram as 34 seções, usando janeiro de 2026 para as temporais. Duas seções de categorias salariais estavam vazias. Seus filtros só puderam ser avaliados quanto ao tratamento da ausência de dados.

Na distribuição 2.16.0, a inspeção estática de `br.jus.trt8.pjecalc.negocio.servicos.ServicoDeSincronizacaoDeTabelas` mostrou os cabeçalhos `OFFLINE` e `NACIONAL`, a codificação ISO-8859-1 e os delimitadores de seção em `gerarArquivoDeSincronizacao`, `trataTabelaParaGeracao` e `importarArquivoDeSincronizacao`. A relação de verbas usa `TBVERBABASE.IIDVERBA` e `IIDVERBABASE`. No arquivo avaliado, os IDs 28, 30, 36, 42 e 94 apontam para o ID 16.

O leitor confere a estrutura das seções e analisa os literais dos registros selecionados. Aceita números decimais, texto entre aspas simples com escape duplo, `Null` e datas `to_date` no formato observado, com mês antes do dia. Não executa SQL, não acessa a base do PJe-Calc e não altera dados. O catálogo conta linhas e não valida o conteúdo de cada campo. A leitura limita o ZIP a 16 MiB, o único `.sql` a 64 MiB, cada linha a 16 KiB, a estrutura a 128 seções e 128 colunas por registro, e cada lista de resultados a 512 itens. Arquivos de outros formatos ou versões podem exigir adaptação.

Para `encargos`, `faixas_do_registro` interpreta as colunas de início, fim, alíquota e dedução. A faixa superior aberta mantém o limite vazio. No INSS, o teto de contribuição é um campo separado. No IRPF, a tabela inclui `RVLTETOFAIXAISENCAO`, `RVLTETOFAIXAREDUCAO` e `RVLPARCELAFAIXAREDUCAO`. Os métodos `hasIsencao`, `hasReducao`, `getBaseSemDeducoes`, `getFatorReducao` e `getValorReducao` de `OcorrenciaDeIrpf` distinguem a soma das verbas e juros antes das deduções da base usada para aplicar a alíquota. A interpretação desses métodos vem do bytecode analisado.
