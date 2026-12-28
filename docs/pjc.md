# Leitura de arquivos PJC

O módulo [pjc](../src/pjc.rs) extrai datas, parâmetros do contrato, verbas, ocorrências e alguns valores de liquidação. A função `inspecionar(&[u8])` lê o arquivo em memória e devolve JSON, sem escrever no PJC. A [amostra](../exemplos/amostra.pjc) reproduz uma ocorrência de horas extras de janeiro de 2024.

## Como interpretar a resposta

| Campo | Leitura |
|---|---|
| `calculo` | Datas, remunerações, carga horária, parâmetros selecionados e versão declarada pelo arquivo. |
| `dados_estruturados` | Valores gravados pelo exportador, quando presentes. O bloco vazio indica ausência de valores reconhecidos. |
| `verbas[].numero` | Número local atribuído ao concluir a leitura de cada verba. Serve para localizar o item nesta resposta. |
| `verbas[].tipo` | Classe encontrada no XML, mapeada para `calculada`, `informada` ou `reflexo`. |
| `verbas[].nome` | Rótulo padronizado, quando reconhecido. Nomes livres são suprimidos. |
| `verbas[].ocorrencias[]` | Período, operandos, indicadores e valores gravados. A diferença é calculada pelo leitor. |
| `referencias_omitidas` | Referências no lugar de verbas ou ocorrências. Os identificadores ficam fora da resposta. |
| `itens_nao_reconhecidos` | Itens inesperados nas coleções de verbas e ocorrências. Um contador positivo indica cobertura parcial. |

Datas de Java são instantes em milissegundos desde a época Unix. O leitor adota **America/Sao_Paulo**, inclusive nas datas em que vigorou horário de verão. O XML não informa a zona de origem. Confira os limites do período se o cálculo veio de outra zona.

Os valores decimais são textos com ponto. Na amostra, a verba tem `compor_principal = true`, e a ocorrência tem `compor_principal = false`. Os dois indicadores ficam separados. A ocorrência traz `devido = "150.00"` e `pago = "10.00"`. O leitor encontra `diferenca = "140.00"`, sem aplicar o índice acumulado. Somar diferenças indiscriminadamente pode incluir verbas inativas ou usadas só como base de reflexo.

Uma ocorrência inativa produz diferença zero. Quando ambos os campos monetários estão presentes e um deles contém o literal `null`, o método original também produz zero. Para uma ocorrência ativa, o leitor devolve `null` se faltar um dos campos. A diferença negativa só é zerada quando a verba indica essa opção. Se faltar o indicador e a diferença for negativa, o resultado fica indeterminado.

## O que foi verificado

A referência foi a [distribuição x64 do TRT da 8ª Região](https://www.trt8.jus.br/pjecalc-cidadao/instalando-o-pje-calc-cidadao), versão 2.16.0. O JAR `pjecalc-negocio-2.16.0.jar` tem SHA-256 `8d8ebc4b4b51b42455742781663ce04ba45c9a5c01add5400d77900a80895c46`.

**Inspeção estática.** Os deslocamentos abaixo referem-se ao bytecode mostrado por `javap -p -c`.

| Método | Evidência no artefato |
|---|---|
| `Exportador.exportar` com três argumentos, bytes 0–62 | A combinação de um escritor de texto, um processador XML e `getBytes` gera o anexo em ISO-8859-1. |
| `ScanProcessorEngine.classToMetaClass` e `extractFields` | O nome simples da classe vira o nome do objeto. Os nomes de campos persistentes vêm da reflexão sobre as classes. |
| `XMLExpScanProcessor.preProcess`, bytes 260–531 | Registra o literal `null`, converte datas com `Date.getTime()` e identifica contêineres `List`, `Set` ou `Collection`. |
| `XMLExpScanProcessor.toXML`, bytes 13–46, 165–275 e 302–383 | Pode inserir `dadosEstruturados` sob a raiz. Emite a coleção dentro do campo e distingue objetos de referências. |
| `XMLExpScanProcessorUtils.escreverDadosEstruturados` | Separa valores de liquidação dos registros aninhados, que podem conter nomes e documentos. |
| `OcorrenciaDeVerba.getDiferenca`, bytes 0–87 | Testa a atividade, subtrai quando os dois operandos existem e consulta `VerbaDeCalculo.getZeraValorNegativo` quando o saldo é negativo. |
| `Utils` em `pjecalc-base-2.16.0.jar`, inicializador estático, bytes 22–31 | O contexto matemático usa 38 algarismos significativos e o arredondamento padrão de `MathContext(int)`. |

**Teste com o serializador.** O [gerador de amostra](../scripts/Amostra.java) instancia um cálculo, uma verba e uma ocorrência fictícios. Ele registra um subconjunto de campos com `scanClass` e chama `XMLExpScanProcessor.process()` em isolamento. O método Java `getDiferenca()` retornou `140.00`. O teste Rust lê os bytes gravados e confere também a versão, as datas e os indicadores. Execute `cargo test pjc::tests` para testar a amostra e os casos sintéticos de erro.

O XML gerado tem SHA-256 `bf7ea5f3b83f469526704eb2d68b1aa7f4188f0a9ff661fd15612b2c674a97aa`. Os registros do Craft Anything são `ev_215afb8a961dbeeb5e156c2dedcdbdf6dced9aed1b7cdf2dced9d3d5a5b5a6e1` para o exportador e `ev_f0c66c6b6ca635c17d24821c333d2c6d9bddff9bf66b13ee1e4e80df60d23be0` para a amostra.

## Limites de compatibilidade e privacidade

- A amostra reduzida testa o formato de saída do serializador. Ela não passou por importação na interface oficial. O leitor não gera um arquivo para juntada, não valida a integridade de uma liquidação e não resolve todo o grafo de referências.
- Apenas filhos diretos dos objetos esperados alimentam o resumo. O leitor ignora, por exemplo, `ocorrenciaOriginal` aninhada e campos do processo. O contador de itens desconhecidos cobre só as coleções lidas. Módulos inteiros podem estar fora da projeção mesmo quando o contador vale zero.
- A lista de campos exclui identificadores, comentários, dados de partes e textos livres. Datas e valores trabalhistas ainda podem ser sensíveis. Revise o resumo antes de enviá-lo a um provedor externo.
- O leitor aceita XML ISO-8859-1 ou UTF-8 e recusa DTD, entidades personalizadas, instruções de processamento, atributos em elementos e duplicações ambíguas dos campos selecionados. É um leitor do subconjunto documentado, sem validação geral por esquema XML.
- Limites do módulo em memória incluem 32 MiB de entrada, 96 níveis, 1,5 milhão de elementos, 2 mil verbas e 40 mil ocorrências. Cada campo selecionado admite até 1 KiB de texto decodificado. Um limite menor da interface de entrada pode prevalecer.

---

# Geração e exportação de documentos `.pjc` funcionais (`exportar_pjc`)

O módulo [pjc_export](../src/pjc_export.rs) gera documentos `.pjc` empacotados em **ZIP contendo XML compacto `ISO-8859-1`** — o formato exato exigido pela tela **Importar Cálculo** do **PJe-Calc Cidadão 2.16.0** (`ApresentadorImportacao.importarZip`, `Utils.unzip`, `Importador.importar`, `XMLImpScanProcessor`, `ServicoDeCalculo.importarCalculo` e restrições `NOT NULL` / `@Where` do Hibernate no banco H2 2.16.0). Os leitores do `calculo-rs` (`inspecionar_pjc`, `auditar_pjc`, `importar_calculo`) aceitam de forma transparente tanto `.pjc` compactado em ZIP quanto XML `ISO-8859-1` / `UTF-8` puro.

```powershell
# Gerar arquivo .pjc diretamente no disco via CLI
calculo-rs exportar_pjc exemplos/exportar_pjc.json --saida meu_calculo.pjc
```

No aplicativo desktop (`calculo-rs-app.exe`), use o botão **Exportar .PJC** na barra superior ou a seção de exportação para configurar datas, UF/município, processo CNJ, critérios de atualização (Lei 14.905/2024 IPCA + Taxa Legal, ADC 58 + OJ 111 SEEx/TRT4, Fazenda Pública), dia de fechamento de ponto, FGTS, IRPF, custas e honorários.

## Regras estruturais reproduzidas e validadas no PJe-Calc Cidadão 2.16.0 real

- **Contêiner ZIP oficial (`Utils.unzip`):** `ApresentadorImportacao.importarZip()` sempre descompacta o `.pjc` antes de invocar o parser XML, e `ApresentadorExportacao.downloadArquivo()` sempre grava ZIP. O `exportar_pjc` empacota o XML `ISO-8859-1` em um ZIP padrão (Deflate) compatível com a importação direta no PJe-Calc.
- **XML compacto sem espaços entre tags:** `XMLImpScanProcessor.getFirstNode()` falha ao encontrar nós de texto entre elementos em coleções `<Set>`/`<List>` ou subobjetos. O exportador grava XML estritamente compacto em uma linha, como `XMLExpScanProcessor`.
- **Codificação `ISO-8859-1`:** caracteres `0x00..=0xFF` são gravados diretamente em Latin-1 e caracteres fora da faixa são escapados como entidades numéricas `&#xNNNN;`.
- **Validação de dígito verificador CNJ (Res. CNJ 65/2008):** `IdentificadorDoProcesso.consistir()` aborta a importação se o dígito verificador módulo 97 estiver incorreto. O exportador valida o CNJ antes de gerar o arquivo (ou omite `<identificador>` quando em branco).
- **Entidades obrigatórias (`NOT NULL`) e clones `@Where` do Hibernate:** emite `<Calculo>`, `<Processo>`, `<Municipio><externalRef>` (tabela das **27 capitais oficiais** de `TBMUNICIPIO`, ex.: `RS = 8801`), `<AssuntoCnj><externalRef>` obrigatório em todas as verbas (códigos oficiais de `TBVERBA`/`TBASSUNTOCNJ`), `<Verbas>` (`<Calculada>`, `<Reflexo>` com `<ItemBaseVerba>` ligado por `<internalRef>`, `<Informada>`), `<OcorrenciaDeVerba>` e `<OcorrenciaDeFgts>` com clone aninhado `<ocorrenciaOriginal>` (exigido pelas cláusulas `@Where(clause="IIDOCORRENCIA...ORIGINAL IS NOT NULL")`), `<HistoricoSalarial>` automático sem incidência quando há bases mensais variáveis, `<OcorrenciaDeFgts>` com `tipoDeBaseDoFgts=INFORMADA` quando `base_historico > 0`, períodos aquisitivos válidos em verbas `FERIAS`/`DESLIGAMENTO`, `<Inss>`, `<Irpf>` (sem juros de mora por padrão — OJ 400 SDI-1 TST), `<ParametrosDeAtualizacao>` multifase (`CombinacaoDeIndice` + `CombinacaoDeJuros`), `diaFechamentoMes`, `<CustasJudiciais>`, `<Honorario>`, `<PrevidenciaPrivada>`, `<PensaoAlimenticia>`, `<SalarioFamilia>` e `<SeguroDesemprego>`.
- **Compatibilidade bidirecional com H2 (`NUMERIC(38,25)`):** o motor decimal e os leitores aceitam até 38 casas decimais (cobrindo os 25 dígitos fracionários gravados pelo H2 do PJe-Calc ao reexportar cálculos liquidados) e suportam verbas-base serializadas inline dentro de `<ItemBaseVerba>`.
- **Validação estática + ponta a ponta no PJe-Calc 2.16.0 real:** além do validador [scripts/ValidarPjc.java](../scripts/ValidarPjc.java) (`Utils.unzip` + `XMLImpScanProcessor` + `AssuntoCnj` + `ocorrenciaOriginal` + reexportação), cinco cenários distintos (ADC 58, Lei 14.905/2024 rescisório com férias/1/3, multifase com `dia_fechamento_mes=15`, bases salariais variáveis e rascunho mínimo sem CNJ) foram importados sem modificação diretamente no PJe-Calc Cidadão 2.16.0 rodando localmente, liquidados, reexportados e reimportados de volta no `calculo-rs`.

> **Recomendação prática:** após importar o `.pjc` gerado no PJe-Calc Cidadão, atualize as tabelas auxiliares do tribunal, confira os parâmetros específicos da sentença e execute **Liquidar** dentro do sistema oficial caso o cálculo se destine a juntada judicial.
