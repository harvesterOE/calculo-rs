//! Contrato único para a CLI e para chamadas de ferramentas MCP.
use crate::{
    atualizacao,
    auditoria::{self, ConsultaPjc},
    beneficios, comparar, conformidade, encargos, falencia, fechamento, importar, indices, jornada,
    lote,
    motor::{self, Resultado},
    pdf_export, periodos, pjc_export,
    tabelas::Pacote,
};
use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const TRT8: &[u8] = include_bytes!("../dados/trt8-20261211.idc");
pub const VERSAO: &str = env!("CARGO_PKG_VERSION");
pub const MAX_JSON: u64 = 4 * 1024 * 1024;
const LIMITE_PJC: u64 = 32 * 1024 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Tabela {
    /// Omita para listar o catálogo. Exemplos: salario_minimo, inss, irpf, ipcae, verbas, verba:16.
    tabela: Option<String>,
    /// AAAA-MM para tabelas temporais.
    competencia: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Ajuda {
    /// Nome de uma ferramenta para ver um exemplo de argumentos.
    operacao: Option<String>,
}
pub struct Ferramenta {
    pub nome: &'static str,
    descricao: &'static str,
    schema: fn() -> Value,
    exemplo: &'static str,
}
impl Ferramenta {
    pub fn esquema(&self) -> Value {
        (self.schema)()
    }
    pub fn exemplo(&self) -> Value {
        serde_json::from_str(self.exemplo).expect("Exemplo interno inválido")
    }
    pub fn mcp(&self) -> Value {
        json!({"name":self.nome,"description":self.descricao,"inputSchema":self.esquema(),
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})
    }
}
fn schema<T: JsonSchema>() -> Value {
    let mut v = serde_json::to_value(schemars::schema_for!(T)).unwrap();
    // Um inputSchema MCP tem objeto na raiz, inclusive para enums internamente etiquetados.
    v["type"] = json!("object");
    v
}
macro_rules! op {
    ($nome:literal,$tipo:ty,$descricao:literal,$exemplo:literal) => {
        Ferramenta {
            nome: $nome,
            descricao: $descricao,
            schema: schema::<$tipo>,
            exemplo: include_str!(concat!("../exemplos/", $exemplo, ".json")),
        }
    };
}
pub const FERRAMENTAS: &[Ferramenta] = &[
    Ferramenta {
        nome: "ajuda",
        descricao: "Mostra operações, limites e exemplos. Comece por aqui quando não souber o formato.",
        schema: schema::<Ajuda>,
        exemplo: r#"{"operacao":"calcular"}"#,
    },
    op!(
        "calcular",
        motor::Calculo,
        "Calcula verbas informadas ou por fórmula, reflexos explícitos do mês, atualização e FGTS. Use valores decimais em texto, ponto decimal e resumo=true para lotes.",
        "calcular"
    ),
    op!(
        "horas_extras",
        crate::horas::Horas,
        "Simula vários meses de horas extras a partir das horas decimais informadas, com opção de repouso e FGTS sobre diferenças.",
        "horas_extras"
    ),
    op!(
        "jornada",
        jornada::ApuracaoJornada,
        "Apura cartão de ponto e jornada (arbitrada ou CSV/marcações): HE 50%/100%, tolerância art. 58 §1º, Súmula 85 IV, hora noturna reduzida (8/7) + Súmula 60 II, intrajornada e interjornada.",
        "jornada"
    ),
    op!(
        "periodos",
        periodos::Periodo,
        "Apura aviso, dias úteis, repousos, avos de férias e 13º em vínculo contínuo. Feriados precisam ser informados.",
        "periodos"
    ),
    op!(
        "tabelas",
        Tabela,
        "Consulta o catálogo local, os parâmetros da competência ou os modelos de verbas. Use {} para conhecer os nomes.",
        "tabelas"
    ),
    op!(
        "indices",
        indices::ConsultaIndices,
        "Acumula fatores oficiais de correção monetária e juros multi-fase das tabelas locais (IPCA-E, IPCA, INPC, TR, SELIC, JAM, Taxa Legal, 1% a.m., Fazenda Pública e taxa fixa), incluindo o regime da Lei 14.905/2024 (IPCA + Taxa Legal).",
        "indices"
    ),
    op!(
        "encargos",
        encargos::Encargos,
        "Simula contribuição do empregado (INSS mensal) e IRPF mensal ou RRA (art. 12-A da Lei 7.713/88), com dedução opcional de dependentes pelas tabelas locais.",
        "encargos"
    ),
    op!(
        "beneficios",
        beneficios::Beneficio,
        "Calcula salário-família ou seguro-desemprego a partir de elegibilidade e parâmetros explícitos.",
        "beneficios"
    ),
    op!(
        "fechamento",
        fechamento::Fechamento,
        "Consolida multa do FGTS (20%/40% e art. 467), honorários sucumbenciais, custas judiciais (2% com piso oficial e teto de 4× RGPS) e resumo líquido reclamante/reclamado.",
        "fechamento"
    ),
    op!(
        "atualizar",
        atualizacao::AtualizacaoExecucao,
        "Atualiza liquidação ou cálculo externo em fase de execução com cronologia de alvarás, depósitos recursais/judiciais e guias parciais (SELIC, IPCA + Taxa Legal, IPCA-E ou Tabela Única JT).",
        "atualizar"
    ),
    op!(
        "conformidade",
        conformidade::ConsultaConformidade,
        "Consulta a matriz de conformidade com as OJs da SEEx/TRT4 e Súmulas/OJs do TST e valida automaticamente um cenário de cálculo.",
        "conformidade"
    ),
    op!(
        "lote",
        lote::Lote,
        "Executa um pipeline ordenado de até 32 operações encadeadas com referências $etapa.campo entre etapas para automação completa.",
        "lote"
    ),
    op!(
        "exportar_pjc",
        pjc_export::ExportarPjc,
        "Gera um documento .pjc funcional em ZIP/ISO-8859-1 compatível com o PJe-Calc Cidadão 2.16.0 (verbas, reflexos, FGTS, múltiplas fases de correção e juros — Lei 14.905/2024 e ADC 58 / OJ 111 — INSS com Simples/Desoneração por período, IRPF 65+/13º exclusivo, multas, custas, férias/faltas e honorários).",
        "exportar_pjc"
    ),
    op!(
        "falencia_rj",
        falencia::RequisicaoFalencia,
        "Gera e compara automaticamente dois cálculos distintos (sem limitação e limitado à data da falência ou recuperação judicial — art. 9º, II e art. 124, Lei 11.101/2005), com detecção de parcelas extraconcursais e exportação dupla em .pjc.",
        "falencia_rj"
    ),
    op!(
        "exportar_pdf",
        pdf_export::ExportarPdf,
        "Gera demonstrativo em PDF A4 nativo (Resumo do Cálculo no padrão PJe-Calc + memória detalhada das ocorrências e FGTS), sem navegador externo.",
        "exportar_pdf"
    ),
    op!(
        "importar_calculo",
        importar::RequisicaoImportar,
        "Importa cálculo completo de arquivo .pjc, .json (projeto/exportar_pjc/calcular) ou .csv/.tsv para edição, recálculo ou exportação.",
        "importar_calculo"
    ),
    op!(
        "inspecionar_pjc",
        ConsultaPjc,
        "Lê dados selecionados de um PJC local. Sem verba lista as verbas. Com verba detalha ocorrências paginadas. Valores e datas são sensíveis.",
        "pjc"
    ),
    op!(
        "auditar_pjc",
        ConsultaPjc,
        "Recalcula o devido nas ocorrências calculadas de um PJC. Lista divergências e itens não verificáveis. Não valida o processo.",
        "pjc"
    ),
    op!(
        "comparar_pjc",
        comparar::RequisicaoComparar,
        "Compara dois cálculos (.pjc, .json ou .csv) verba a verba e mês a mês, listando parâmetros divergentes, ranking de diferenças e minuta de impugnação (art. 879, § 2º, CLT).",
        "comparar_pjc"
    ),
];
pub fn ferramenta(nome: &str) -> Resultado<&'static Ferramenta> {
    FERRAMENTAS
        .iter()
        .find(|f| f.nome == nome)
        .ok_or_else(|| "Operação desconhecida. Use ajuda para listar as opções.".into())
}

fn args<T: DeserializeOwned>(value: Value) -> Resultado<T> {
    if !value.is_object() {
        return Err("Esperado um objeto JSON".into());
    }
    serde_path_to_error::deserialize(value).map_err(|e| format!("Entrada inválida em {e}"))
}
pub fn ler_limitado(reader: impl Read, limite: u64) -> Resultado<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(limite + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Não foi possível ler a entrada")?;
    if bytes.len() as u64 > limite {
        return Err(format!("Entrada excede o limite de {limite} bytes"));
    }
    Ok(bytes)
}
pub fn ler_arquivo(caminho: &Path, limite: u64) -> Resultado<Vec<u8>> {
    if !caminho.is_file() {
        return Err("Arquivo regular não encontrado".into());
    }
    ler_limitado(
        File::open(caminho).map_err(|_| "Não foi possível abrir o arquivo")?,
        limite,
    )
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

pub struct Contexto {
    dados: Option<PathBuf>,
    mcp: bool,
    pacote_bytes: Cow<'static, [u8]>,
    pacote_cache: OnceLock<Result<Pacote, String>>,
    fonte: Value,
}
impl Contexto {
    pub fn novo(mcp: bool, dados: Option<&Path>, pacote: Option<&Path>) -> Resultado<Self> {
        let dados = if let Some(p) = dados {
            if !p.is_dir() {
                return Err("--dados deve indicar uma pasta existente".into());
            }
            Some(p.canonicalize().map_err(|_| "Pasta inacessível")?)
        } else {
            None
        };
        let (pacote_bytes, origem) = if let Some(p) = pacote {
            (
                Cow::Owned(ler_arquivo(p, 16 * 1024 * 1024)?),
                "pacote externo",
            )
        } else {
            (
                Cow::Borrowed(TRT8),
                "TRT8, publicação de 11/12/2026, 2ª atualização",
            )
        };
        let fonte = json!({"origem":origem,"sha256":hash(&pacote_bytes)});
        Ok(Self {
            dados,
            mcp,
            pacote_bytes,
            pacote_cache: OnceLock::new(),
            fonte,
        })
    }
    fn pacote(&self) -> Resultado<&Pacote> {
        match self
            .pacote_cache
            .get_or_init(|| Pacote::abrir(&self.pacote_bytes))
        {
            Ok(p) => Ok(p),
            Err(e) => Err(e.clone()),
        }
    }
    pub fn pacote_tabelas(&self) -> Resultado<&Pacote> {
        self.pacote()
    }
    pub fn fonte_tabelas_str(&self) -> &str {
        self.fonte["origem"].as_str().unwrap_or("TRT8 local")
    }
    pub fn lista(&self) -> impl Iterator<Item = &'static Ferramenta> + '_ {
        FERRAMENTAS.iter().filter(|f| {
            !self.mcp
                || self.dados.is_some()
                || !matches!(
                    f.nome,
                    "inspecionar_pjc" | "auditar_pjc" | "importar_calculo" | "comparar_pjc"
                )
        })
    }
    fn ler_arquivo_calculo(&self, nome: &str) -> Resultado<Vec<u8>> {
        let arquivo = Path::new(nome);
        let ext = arquivo
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "pjc" | "json" | "csv" | "tsv" | "txt") {
            return Err("Informe um arquivo .pjc, .json, .csv ou .tsv".into());
        }
        if let Some(raiz) = &self.dados {
            if nome.contains(['/', '\\', ':', '\0'])
                || arquivo.file_name() != Some(arquivo.as_os_str())
            {
                return Err("Use apenas o nome do arquivo da pasta autorizada".into());
            }
            let caminho = raiz.join(arquivo);
            if caminho.is_symlink() {
                return Err("Links não são aceitos".into());
            }
            let real = caminho
                .canonicalize()
                .map_err(|_| "Arquivo não encontrado na pasta autorizada")?;
            if real.parent() != Some(raiz.as_path()) {
                return Err("Arquivo fora da pasta autorizada".into());
            }
            ler_arquivo(&real, LIMITE_PJC)
        } else if self.mcp {
            Err("Leitura de arquivos desabilitada. Configure --dados no servidor local.".into())
        } else {
            ler_arquivo(arquivo, LIMITE_PJC)
        }
    }
    fn ler_pjc(&self, nome: &str) -> Resultado<Vec<u8>> {
        let arquivo = Path::new(nome);
        if !arquivo
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("pjc"))
        {
            return Err("É necessário um arquivo .pjc".into());
        }
        if let Some(raiz) = &self.dados {
            if nome.contains(['/', '\\', ':', '\0'])
                || arquivo.file_name() != Some(arquivo.as_os_str())
            {
                return Err("Use apenas o nome do arquivo .pjc da pasta autorizada".into());
            }
            let caminho = raiz.join(arquivo);
            if caminho.is_symlink() {
                return Err("Links não são aceitos".into());
            }
            let real = caminho
                .canonicalize()
                .map_err(|_| "PJC não encontrado na pasta autorizada")?;
            if real.parent() != Some(raiz.as_path()) {
                return Err("PJC fora da pasta autorizada".into());
            }
            ler_arquivo(&real, LIMITE_PJC)
        } else if self.mcp {
            Err("Leitura PJC desabilitada. Configure --dados no servidor local.".into())
        } else {
            ler_arquivo(arquivo, LIMITE_PJC)
        }
    }
    pub fn executar(&self, nome: &str, entrada: Value) -> Resultado<Value> {
        let mut resultado = match nome {
            "ajuda" => {
                let a: Ajuda = args(entrada)?;
                if let Some(ref nome) = a.operacao {
                    let op = self
                        .lista()
                        .find(|o| o.nome == nome)
                        .ok_or("Operação indisponível")?;
                    return Ok(
                        json!({"operacao":nome,"descricao":op.descricao,"exemplo":op.exemplo()}),
                    );
                }
                return Ok(
                    json!({"versao":VERSAO,"referencia":"PJe-Calc Cidadão 2.16.0",
                    "operacoes":self.lista().map(|o|json!({"nome":o.nome,"descricao":o.descricao})).collect::<Vec<_>>(),
                    "orientacao":"Valores em texto com ponto decimal, datas AAAA-MM-DD. Use ajuda com operacao para ver um exemplo. Sem efeito oficial. Confirme parâmetros e resultados.",
                    "fonte_tabelas":self.fonte}),
                );
            }
            "calcular" => motor::calcular(&args(entrada)?)?,
            "horas_extras" => crate::horas::simular(&args(entrada)?)?,
            "jornada" => jornada::apurar_com_pacote(&args(entrada)?, Some(self.pacote()?))?,
            "periodos" => periodos::apurar_com_pacote(&args(entrada)?, self.pacote()?)?,
            "tabelas" => {
                let op: Tabela = args(entrada)?;
                self.pacote()?
                    .consultar(op.tabela.as_deref(), op.competencia.as_deref())?
            }
            "indices" => indices::calcular_com_pacote(&args(entrada)?, self.pacote()?)?,
            "encargos" => encargos::calcular_com_pacote(&args(entrada)?, self.pacote()?)?,
            "beneficios" => beneficios::calcular_com_pacote(&args(entrada)?, self.pacote()?)?,
            "fechamento" => fechamento::calcular_com_pacote(&args(entrada)?, self.pacote()?)?,
            "atualizar" => atualizacao::calcular_com_pacote(&args(entrada)?, self.pacote()?)?,
            "conformidade" => conformidade::consultar(&args(entrada)?)?,
            "lote" => lote::executar(self, &args(entrada)?)?,
            "exportar_pjc" => pjc_export::executar(&args(entrada)?)?,
            "falencia_rj" => {
                let req: falencia::RequisicaoFalencia = args(entrada)?;
                falencia::gerar_par_calculos(&req, self.pacote()?)?.resumo_json
            }
            "exportar_pdf" => {
                pdf_export::executar_api(&args(entrada)?, self.pacote()?, self.fonte_tabelas_str())?
            }
            "importar_calculo" => {
                let op: importar::RequisicaoImportar = args(entrada)?;
                let bytes = self.ler_arquivo_calculo(&op.arquivo)?;
                let anon = op.anonimizar.unwrap_or(self.mcp);
                let imp = importar::importar_bytes(&bytes, &op.arquivo, anon)?;
                let mut r = importar::para_json_resposta(&imp);
                r["sha256"] = json!(hash(&bytes));
                r
            }
            "auditar_pjc" | "inspecionar_pjc" => {
                let op: ConsultaPjc = args(entrada)?;
                let bytes = self.ler_pjc(&op.arquivo)?;
                let mut r = auditoria::consultar(&bytes, &op, nome == "auditar_pjc")?;
                r["sha256"] = json!(hash(&bytes));
                r
            }
            "comparar_pjc" => {
                let op: comparar::RequisicaoComparar = args(entrada)?;
                let ba = self.ler_arquivo_calculo(&op.arquivo_a)?;
                let bb = self.ler_arquivo_calculo(&op.arquivo_b)?;
                let anon = op.anonimizar.unwrap_or(self.mcp);
                let mut r = comparar::comparar_bytes(
                    &ba,
                    &op.arquivo_a,
                    op.rotulo_a.as_deref(),
                    &bb,
                    &op.arquivo_b,
                    op.rotulo_b.as_deref(),
                    anon,
                )?;
                r["sha256_a"] = json!(hash(&ba));
                r["sha256_b"] = json!(hash(&bb));
                r
            }
            _ => return Err("Operação desconhecida. Consulte ajuda.".into()),
        };
        if matches!(
            nome,
            "encargos" | "beneficios" | "tabelas" | "indices" | "fechamento" | "atualizar"
        ) {
            resultado["fonte_tabelas"] = self.fonte.clone()
        }
        Ok(resultado)
    }
}
