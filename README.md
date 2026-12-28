# calculo-rs

Reimplementação independente em **Rust** dos motores de cálculo, apuração de períodos, tabelas auxiliares, acumulação de índices (incluindo regimes combinados como ADC 58 / OJ 111 SEEx/TRT4), encargos (INSS e IRPF mensal/RRA), benefícios, fechamento de liquidação, verificação de conformidade jurisprudencial (OJs da SEEx/TRT4 e Súmulas/OJs do TST), automação em lote, **aplicativo desktop 100% nativo em Rust** (sem navegador, sem Microsoft Edge e sem WebView2) e criação/auditoria de arquivos `.pjc`, construída a partir da engenharia reversa do **PJe-Calc Cidadão 2.16.0** (TRT da 8ª Região) e desenhada para uso humano ágil e acesso nativo por **LLMs** via **MCP (Model Context Protocol)** e **CLI JSON**.

> **Aviso de escopo:** simulador trabalhista local independente, **sem efeito oficial**. Não gera arquivos para juntada judicial e não substitui a liquidação no sistema oficial nem a conferência jurídica dos parâmetros e decisões do processo.

## Melhorias em relação ao PJe-Calc Cidadão

| Dimensão | PJe-Calc Cidadão 2.16.0 (Java) | `calculo-rs` (Rust) |
|---|---|---|
| **Distribuição e arranque** | Instalador x64 de ~282 MB com JDK, servidor web e banco H2 embutido | **Instalador nativo Windows (`calculo-rs-Instalador-0.2.2-x64.exe`)** sem UAC/admin + **App Desktop (`calculo-rs-app.exe`)** + pacote portátil `.zip`, sem JVM, sem banco externo e arranque imediato |
| **Interface de usuário** | Telas legadas JSF/RichFaces com preenchimento lento campo a campo e sem colagem em lote | **App Desktop 100% nativo em Rust (`calculo-rs-app.exe` via `eframe`/`egui` GPU)** — **zero Edge/Chrome/WebView2**, layout de 2 painéis focado no **Resumo do Cálculo em tabelas no padrão PJe-Calc com hierarquia contábil em 3 níveis**, memórias expansíveis inline, tema Claro (padrão) e Escuro, fontes Windows nativas (`Segoe UI` + `Cascadia Mono`), **Paleta de Comandos (`Ctrl+K`)**, entrada flexível em formato brasileiro (`dd/mm/aaaa` e `3.000,00`), **importação unificada** (`.pjc`, `.json`, `.csv`/`.tsv`, `Ctrl+I` ou drag-and-drop), 170 modelos TRT8, colagem Excel/CSV e exportação nativa **PDF A4 (`Ctrl+P`) / `.pjc` / JSON v2 / CSV / HTML** ([docs/design-ui.md](docs/design-ui.md)) |
| **Desempenho das tabelas** | Consultas via ORM/H2 | Pacote oficial `.idc` embutido (34 tabelas, 70.796 registros) com **cache indexado por seção em memória** (`OnceLock`) |
| **Aritmética exata** | `BigDecimal` com 38 dígitos (`HALF_UP` / `HALF_EVEN`), porém com resquícios de `double` em constantes como `new BigDecimal(0.02d)` em custas | 100% decimal exato (`BigDecimal` 38 dígitos + `HALF_EVEN` nos centavos), **zero `f64`** na entrada ou no cálculo; rejeita perda de precisão JSON |
| **Acesso por LLMs e automação** | Apenas interface web interativa (JSF/RichFaces) | **Servidor MCP nativo via stdio** (`2025-11-25` a `2024-11-05`) com `structuredContent`, JSON Schema Draft 2020-12, CLI JSON determinística e pipelines encadeados (`lote` com `$etapa.campo`) |
| **Conformidade jurisprudencial** | Parâmetros espalhados sem painel de auditoria de Súmulas/OJs | Operação `conformidade` e estudo oficial ([docs/jurisprudencia.md](docs/jurisprudencia.md)) cobrindo todas as **117 OJs da SEEx/TRT4** e Súmulas/OJs do TST (Livro Oficial 2025, Res. 225/2025 e IRRs 2025) |
| **Ergonomia para agentes** | Exige preenchimento manual tela a tela e configuração de banco | Operações compostas (`horas_extras`, `indices`, `fechamento`, RRA em `encargos`), `ajuda` autodescritiva, `resumo: true` para economizar tokens e memória de cálculo detalhada |
| **Segurança e privacidade de `.pjc`** | Lê/grava projeto completo com dados pessoais das partes | Leitor XML em *streaming* com **lista fechada de campos contábeis** (suprime nomes, CPFs, processo e texto livre), bloqueio de DTD/XXE e pasta restrita (`--dados`) no MCP |
| **Auditoria de cálculos** | Conferência manual | `auditar_pjc` recalcula todas as ocorrências calculadas gravadas no `.pjc` e aponta desvios em centavos ou itens não verificáveis |

## Operações e ferramentas MCP

Todas as operações compartilham o mesmo contrato JSON na CLI e no servidor MCP (`src/api.rs`).

| Operação | O que faz | Documentação |
|---|---|---|
| `ajuda` | Lista operações, limites, fonte das tabelas e exemplos prontos | — |
| `calcular` | Verbas informadas, calculadas e reflexos do mês, diferença, correção, juros e FGTS | [docs/motor.md](docs/motor.md) |
| `horas_extras` | Simula múltiplos meses de horas extras com DSR automático (via calendário), modulação OJ 394, abatimento global OJ 415 e FGTS opcional | [docs/motor.md](docs/motor.md) |
| `jornada` | Cartão de ponto (jornada arbitrada ou CSV livre): HE 50%/100%, tolerância art. 58 § 1º/Súmula 366, Súmula 85 IV, hora noturna reduzida (8/7) + Súmula 60 II, intrajornada pré/pós-Reforma, interjornada 11h (OJ 355) e feriados `TBFERIADO` | [docs/design-ui.md](docs/design-ui.md) |
| `periodos` | Calendário civil, aviso prévio proporcional (30+3/ano até 90), férias, 13º, meses de seguro, **prescrição quinquenal** e carregamento automático de feriados da `TBFERIADO` | [docs/periodos.md](docs/periodos.md) |
| `tabelas` | Catálogo das 34 tabelas locais, registros por competência e 170 modelos de verbas (`verba:16`) | [docs/tabelas.md](docs/tabelas.md) |
| `indices` | Acumulação exata de índices oficiais e **fases independentes de correção e juros** (`transicoes` + `fases_juros`: **Lei 14.905/2024 IPCA + Taxa Legal**, juros 1% a.m., TRD Simples, Fazenda Pública 0,5%, SELIC ou taxa fixa) | [docs/indices.md](docs/indices.md) |
| `encargos` | INSS do empregado (progressivo, pré-03/2020 e **diferença sobre salários pagos — Súmula 368, III, TST**), **INSS patronal por período (Simples Nacional parcial/integral, Desoneração da Folha / CPRB, Reoneração Lei 14.973/2024, salários pagos e SELIC/multa Lei 11.941/2009)** e IRPF mensal, **RRA**, **tributação exclusiva do 13º** e **isenção adicional de aposentado >= 65 anos** (sem juros OJ 400 TST) | [docs/encargos.md](docs/encargos.md) |
| `beneficios` | Salário-família (com proporcionalidade de admissão/demissão), seguro-desemprego e doméstico | [docs/beneficios.md](docs/beneficios.md) |
| `fechamento` | Multa do FGTS (20%/40% e art. 467), **multas e indenizações (dano moral Súmula 439, litigância de má-fé)**, **honorários sucumbenciais, recíprocos e periciais**, **previdência privada e pensão alimentícia**, custas (2% com piso/teto e complementação OJ 105) e líquido | [docs/fechamento.md](docs/fechamento.md) |
| `atualizar` | Atualização de liquidação em execução com **cronologia de alvarás, depósitos recursais/judiciais e guias** (SELIC, IPCA + Taxa Legal, IPCA-E, Tabela Única JT) e **Modo Cálculo Externo** | [docs/design-ui.md](docs/design-ui.md) |
| `conformidade` | Matriz de conformidade e validação automática de cenário frente às OJs da SEEx/TRT4 e Súmulas/OJs do TST | [docs/jurisprudencia.md](docs/jurisprudencia.md) |
| `lote` | Pipeline de automação com até 32 etapas encadeadas e substituição de referências `$etapa.campo` | — |
| `exportar_pjc` | Gera documento `.pjc` funcional em ZIP/`ISO-8859-1` validado no PJe-Calc Cidadão 2.16.0 (incluindo Simples/Desoneração por período, IRPF 65+/13º, multas, custas pagas, férias/faltas e exceções) | [docs/pjc.md](docs/pjc.md) |
| `falencia_rj` | Gera e exporta automaticamente **dois cálculos distintos** (com e sem limitação de correção e juros à data da falência ou recuperação judicial — Lei 11.101/2005) | [docs/pjc.md](docs/pjc.md) |
| `exportar_pdf` | Gera demonstrativo em PDF A4 nativo em Rust puro (Resumo no padrão PJe-Calc + memória detalhada e FGTS, sem navegador) | [docs/design-ui.md](docs/design-ui.md) |
| `importar_calculo` | Importa cálculo completo de `.pjc`, `.json` (projeto v2, `exportar_pjc` ou `calcular`) ou `.csv`/`.tsv` para edição ou recálculo | [docs/design-ui.md](docs/design-ui.md) |
| `inspecionar_pjc` | Lê resumo contábil e ocorrências paginadas de um `.pjc` sem expor dados pessoais | [docs/pjc.md](docs/pjc.md) |
| `auditar_pjc` | Recalcula ocorrências calculadas de um `.pjc` e relata desvios e ocorrências manuais | [docs/pjc.md](docs/pjc.md) |
| `comparar_pjc` | Compara dois cálculos (`.pjc`, `.json` ou `.csv`) verba a verba e mês a mês, gerando ranking de diferenças e minuta de impugnação (art. 879, § 2º, CLT) | [docs/design-ui.md](docs/design-ui.md) |

## Aplicativo Instalável no Windows, Pacote Portátil e Atualização Automática

Baixe o instalador oficial diretamente em [GitHub Releases](https://github.com/harvesterOE/calculo-rs/releases/latest) ou gere localmente em `dist/`:

```powershell
python scripts/empacotar_windows.py
```

São produzidos em `dist/`:
- `calculo-rs-Instalador-0.2.2-x64.exe` — instalador Windows por usuário (`%LOCALAPPDATA%\calculo-rs`, **sem exigir administrador/UAC**) com:
  - aplicativo desktop **100% nativo em Rust** (`calculo-rs-app.exe`, sem janela de console, **sem Microsoft Edge, Chrome ou WebView2**) com ícone próprio e associação de arquivos `.pjc`;
  - **atualização automática via GitHub Releases** com verificação obrigatória de integridade **SHA-256** (`SHA256SUMS.txt`), substituição segura e reabertura automática;
  - CLI e servidor MCP (`calculo-rs.exe`) adicionados automaticamente ao `PATH` do usuário;
  - atalhos no Menu Iniciar e na Área de Trabalho;
  - integração de arquivos `.pjc` no Windows Explorer (**"Abrir e Auditar no calculo-rs"** e "Abrir com...");
  - desinstalador limpo em **Configurações > Aplicativos Instalados** (`desinstalar.exe --desinstalar`);
  - suporte a instalação/atualização/remoção silenciosa (`--silencioso`, `--pasta <dir>`, `--aguardar-pid <pid>`, `--reabrir`, `--desinstalar`).
- `calculo-rs-0.2.2-windows-x64-portatil.zip` — versão portátil pronta para descompactar e executar.
- `SHA256SUMS.txt` — checksums SHA-256 dos artefatos.

### Atualização automática (GUI e CLI)

- **No aplicativo desktop (`calculo-rs-app.exe`):** ao abrir, o aplicativo consulta em segundo plano a última release publicada em `harvesterOE/calculo-rs`. Quando houver nova versão, exibe um aviso na barra inferior e na tela inicial (ou acesse manualmente em **Mais → Verificar atualizações...** / `Ctrl+K`). Ao confirmar, baixa o instalador oficial, valida o **SHA-256** contra `SHA256SUMS.txt`, atualiza a pasta instalada silenciosamente e reabre o aplicativo já atualizado.
- **Pela linha de comando:**

```powershell
# Consultar se existe nova versão no GitHub Releases
calculo-rs atualizar_versao --verificar

# Baixar, validar SHA-256 e instalar a versão mais recente silenciosamente
calculo-rs atualizar_versao --instalar
```

Para publicar novas versões automaticamente no GitHub Releases, atualize `version` em `Cargo.toml`, faça commit e envie a tag correspondente (`git tag v0.2.2 && git push origin main --tags`); o workflow `.github/workflows/release.yml` compila, testa e publica o novo instalador, o pacote portátil e o `SHA256SUMS.txt`.

## Aplicativo Desktop Nativo (`calculo-rs-app.exe`)

Construído do zero em **Rust puro** (`eframe 0.38` + `rfd`) com foco em legibilidade contábil e ergonomia de uso diário ([docs/design-ui.md](docs/design-ui.md)):

```powershell
# Compilar o app desktop nativo
cargo build --release --locked --bin calculo-rs-app --features gui

# Executar diretamente (ou via atalho do instalador / comando 'calculo-rs ui')
.\target\release\calculo-rs-app.exe
.\target\release\calculo-rs-app.exe exemplos\amostra.pjc
```

A interface adota um fluxo direto de 2 painéis: navegação lateral com o fluxo do cálculo (*Resumo do cálculo*, *1. Dados do cálculo*, *2. Verbas*, *3. Encargos e correção*) e conferência (*Auditar .pjc*, *Benefícios*, *Jurisprudência*, *Tabelas e lote*), e área principal centrada nas tabelas conciliadas do **Resumo do Cálculo** com memórias expansíveis inline, **exportação PDF nativa (`Ctrl+P`)**, **importação unificada de `.pjc`/`.json`/`.csv` (`Ctrl+I` ou drag-and-drop)**, **Paleta de Comandos (`Ctrl+K`)** e diálogos nativos do Windows.

## Compilação e uso via CLI

Requer toolchain Rust (edition 2024).

```powershell
cargo build --release --locked
```

O executável é gerado em `target/release/calculo-rs.exe` (ou `target/release/calculo-rs` em Linux/macOS).

```powershell
# Descobrir operações, esquemas e exemplos
calculo-rs ajuda
calculo-rs exemplo calcular
calculo-rs schema indices

# Executar operações com arquivo JSON, JSON inline ou stdin (-)
calculo-rs calcular exemplos/calcular.json
calculo-rs horas_extras exemplos/horas_extras.json --compacto
calculo-rs jornada exemplos/jornada.json
calculo-rs indices exemplos/indices.json
calculo-rs encargos exemplos/encargos.json
calculo-rs fechamento exemplos/fechamento.json
calculo-rs atualizar exemplos/atualizar.json
calculo-rs beneficios exemplos/beneficios.json
calculo-rs periodos exemplos/periodos.json
calculo-rs conformidade exemplos/conformidade.json
calculo-rs lote exemplos/lote.json
'{"tabela":"inss","competencia":"2026-01"}' | calculo-rs tabelas -

# Criar, exportar PDF, importar, inspecionar e auditar arquivos locais
calculo-rs exportar_pjc exemplos/exportar_pjc.json --saida meu_calculo.pjc
calculo-rs exportar_pdf exemplos/exportar_pdf.json --saida demonstrativo.pdf
calculo-rs importar_calculo exemplos/amostra.pjc
calculo-rs inspecionar_pjc exemplos/amostra.pjc
calculo-rs auditar_pjc exemplos/amostra.pjc
calculo-rs comparar_pjc calculo_a.pjc calculo_b.pjc

# Usar um pacote de tabelas atualizado (.idc ou .zip do TRT8)
calculo-rs encargos exemplos/encargos.json --tabelas caminho/para/tabelas.idc
```

Erros são sempre emitidos em JSON na saída padrão de erro (`{"erro": "..."}`) com código de saída `2`, mantendo `stdout` limpo para automação.

## Integração com LLMs via MCP

Por padrão, `calculo-rs mcp` expõe **15 ferramentas somente-leitura** sem acesso a arquivos arbitrários do disco (`importar_calculo`, `inspecionar_pjc`, `auditar_pjc` e `comparar_pjc` ficam ocultas e bloqueadas; `exportar_pjc` e `exportar_pdf` operam 100% em memória).

```json
{
  "mcpServers": {
    "calculo-rs": {
      "command": "/caminho/absoluto/para/calculo-rs",
      "args": ["mcp"]
    }
  }
}
```

Para habilitar também `importar_calculo`, `inspecionar_pjc`, `auditar_pjc` e `comparar_pjc` (**19 ferramentas**), passe `--dados` apontando para uma pasta dedicada. O servidor aceita apenas nomes simples de arquivos diretamente dentro dessa pasta (bloqueia `..`, subpastas, caminhos absolutos e *symlinks*) e anonimiza dados pessoais por padrão no `importar_calculo`:

```json
{
  "mcpServers": {
    "calculo-rs": {
      "command": "/caminho/absoluto/para/calculo-rs",
      "args": [
        "mcp",
        "--dados", "/caminho/absoluto/para/pasta-pjc",
        "--tabelas", "/caminho/absoluto/para/tabelas.idc"
      ]
    }
  }
}
```

### Fluxo típico para uma LLM

1. Chame `ajuda` (ou `tabelas` com `{}`) para conhecer os parâmetros e a versão das tabelas locais.
2. Use `periodos` para apurar dias úteis, repousos, aviso prévio, avos de férias e 13º.
3. Use `indices` para obter os fatores de correção monetária acumulados diretamente das tabelas oficiais.
4. Execute `horas_extras` ou `calcular` passando os fatores obtidos (usando `"resumo": true` em vínculos longos).
5. Execute `encargos` (mensal ou com `"meses_rra": N` e `"dependentes": D`) e `beneficios`, se aplicável.
6. Finalize com `fechamento` para obter multa do FGTS, honorários, custas (com piso/teto oficiais) e o resumo líquido.

## Engenharia reversa e verificação de paridade

A engenharia reversa baseou-se na análise estática (`javap -p -c`) e na execução isolada de métodos puros dos JARs `pjecalc-negocio-2.16.0.jar` e `pjecalc-base-2.16.0.jar` extraídos da distribuição x64 oficial do TRT da 8ª Região (SHA-256 `f3526317b018c786f307adb2dba043cd35350a7e74ae85511b637b08be1f613e`) e do pacote de tabelas de 11/12/2026 (`dados/trt8-20261211.idc`, SHA-256 `5da0d8e4605c277d5109269b55310047a7308ef0d057b6ec6f6466fb8447d26c`).

| Domínio verificado | Comparador Java 2.16.0 | Cobertura confrontada com o Rust |
|---|---|---|
| Verbas, diferenças, correção, juros e FGTS | [scripts/Referencia.java](scripts/Referencia.java) | **256 cenários** (1.536 comparações exatas em `tests/paridade.rs`) |
| INSS progressivo e IRPF (mensal + RRA + dependentes) | [scripts/Encargos.java](scripts/Encargos.java) | **22 cenários** (15 faixas mensais + 7 cenários RRA de 12 e 24 meses em `tests/encargos.txt`) |
| Acumulação de índices (composto, sem negativos, soma e diários) | [scripts/Indices.java](scripts/Indices.java) | **47 fatores exatos** com paridade nos 38 algarismos significativos (`tests/indices.txt`) |
| Aviso prévio, férias (comum/parcial) e avos de 13º/seguro | [scripts/VetoresPeriodos.java](scripts/VetoresPeriodos.java) | **27 entradas / 35 valores** (`tests/periodos.txt`) |
| Serialização e importação XML `.pjc` (`XMLExpScanProcessor` / `XMLImpScanProcessor`) | [scripts/Amostra.java](scripts/Amostra.java) e [scripts/ValidarPjc.java](scripts/ValidarPjc.java) | Leitura de amostra oficial + validação do `.pjc` gerado pelo Rust no `XMLImpScanProcessor` 2.16.0 (254 classes `@Entity`/`@Embeddable`) e tabela `TBMUNICIPIO` do H2 |
| Tabelas oficiais `.idc` | `ServicoDeSincronizacaoDeTabelas` | 34 seções, 70.796 registros e grafo de bases/reflexos das 170 verbas |

### Como reproduzir os testes

```powershell
# Testes unitários, de integração e de paridade (não requerem Java)
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings

# Revalidação opcional dos vetores diretamente contra o instalador oficial 2.16.0 (requer JDK 17+)
python scripts/referencia.py caminho/para/pjecalc-cidadao-2.16.0-x64.exe

# Ensaio opcional ponta a ponta com cliente MCP real + validação JSON Schema Draft 2020-12
python scripts/verificar_mcp.py target/release/calculo-rs.exe
```
