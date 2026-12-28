//! Exportador funcional de documentos `.pjc` compatíveis com o PJe-Calc Cidadão 2.16.0.
//!
//! Gera XML compacto em `ISO-8859-1` seguindo integralmente o grafo de entidades esperado por
//! `XMLImpScanProcessor`, `Importador.importar`, `ServicoDeCalculo.importarCalculo` e pelas
//! restrições `NOT NULL` do banco H2 da distribuição oficial 2.16.0.
//!
//! Regra crítica observada no bytecode de `XMLImpScanProcessor.getFirstNode`: o XML não pode
//! conter quebras de linha ou espaços de indentação entre tags, pois nós `Text` entre elementos
//! fazem `getFirstNode()` retornar `null` ao abrir coleções (`<Set>`/`<List>`) e subobjetos.
use crate::{
    encargos::{PeriodoAliquotaEmpregador, PeriodoSimples, TipoAliquotaEmpregador},
    motor::{self, Calculo, Deposito, Formula, Ocorrencia, Resultado, competencia, positivo},
};
use chrono::{DateTime, Datelike, Months, NaiveDate, TimeZone, Utc};
use chrono_tz::America::Sao_Paulo;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Write},
    time::{SystemTime, UNIX_EPOCH},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

/// Códigos oficiais `ICDMUNICIPIO` das 27 capitais brasileiras extraídos da tabela
/// `TBMUNICIPIO` do banco H2 oficial do PJe-Calc Cidadão 2.16.0.
pub const CAPITAIS_PJECALC: &[(&str, u32, &str)] = &[
    ("AC", 139, "RIO BRANCO"),
    ("AL", 2785, "MACEIO"),
    ("AM", 255, "MANAUS"),
    ("AP", 605, "MACAPA"),
    ("BA", 3849, "SALVADOR"),
    ("CE", 1389, "FORTALEZA"),
    ("DF", 9701, "BRASILIA"),
    ("ES", 5705, "VITORIA"),
    ("GO", 9373, "GOIANIA"),
    ("MA", 921, "SAO LUIS"),
    ("MG", 4123, "BELO HORIZONTE"),
    ("MS", 9051, "CAMPO GRANDE"),
    ("MT", 9067, "CUIABA"),
    ("PA", 427, "BELEM"),
    ("PB", 2051, "JOAO PESSOA"),
    ("PE", 2531, "RECIFE"),
    ("PI", 1219, "TERESINA"),
    ("PR", 7535, "CURITIBA"),
    ("RJ", 6001, "RIO DE JANEIRO"),
    ("RN", 1761, "NATAL"),
    ("RO", 3, "PORTO VELHO"),
    ("RR", 301, "BOA VISTA"),
    ("RS", 8801, "PORTO ALEGRE"),
    ("SC", 8105, "FLORIANOPOLIS"),
    ("SE", 3105, "ARACAJU"),
    ("SP", 7107, "SAO PAULO"),
    ("TO", 9733, "PALMAS"),
];

fn sim() -> bool {
    true
}
fn carga_padrao() -> String {
    "220.0".into()
}
fn uf_padrao() -> String {
    "RS".into()
}
fn aliq_fgts_padrao() -> String {
    "8".into()
}
fn zero_str() -> String {
    "0".into()
}
fn dia_fechamento_pjc_padrao() -> u8 {
    31
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegraIndicePjc {
    /// Mês subsequente ao vencimento (Súmula 381 TST — padrão do PJe-Calc).
    #[default]
    MesSubsequente,
    /// Próprio mês do vencimento.
    MesVencimento,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IndicePjc {
    #[default]
    Ipcae,
    Ipca,
    Inpc,
    Igpm,
    Ipc,
    Tr,
    Ipcaetr,
    Jam,
    SelicFazenda,
    SelicBacen,
    Selic,
    TabelaUnicaJtMensal,
    TabelaUnicaJtDiario,
    Tuacdt,
    SemCorrecao,
}

impl IndicePjc {
    fn xml(self) -> &'static str {
        match self {
            Self::Ipcae => "IPCAE",
            Self::Ipca => "IPCA",
            Self::Inpc => "INPC",
            Self::Igpm => "IGPM",
            Self::Ipc => "IPC",
            Self::Tr => "TR",
            Self::Ipcaetr => "IPCAETR",
            Self::Jam => "JAM",
            Self::SelicFazenda => "SELIC_FAZENDA",
            Self::SelicBacen => "SELIC_BACEN",
            Self::Selic => "SELIC",
            Self::TabelaUnicaJtMensal => "TABELA_UNICA_JT_MENSAL",
            Self::TabelaUnicaJtDiario => "TABELA_UNICA_JT_DIARIO",
            Self::Tuacdt => "TUACDT",
            Self::SemCorrecao => "SEM_CORRECAO",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JurosPjc {
    #[default]
    TrdSimples,
    JurosPadrao,
    SelicFazenda,
    Selic,
    TaxaLegal,
    FazendaPublica,
    SemJuros,
}

impl JurosPjc {
    fn xml(self) -> &'static str {
        match self {
            Self::TrdSimples => "TRD_SIMPLES",
            Self::JurosPadrao => "JUROS_PADRAO",
            Self::SelicFazenda => "SELIC_FAZENDA",
            Self::Selic => "SELIC",
            Self::TaxaLegal => "TAXA_LEGAL",
            Self::FazendaPublica => "FAZENDA_PUBLICA",
            Self::SemJuros => "SEM_JUROS",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProcessoPjc {
    /// Número CNJ no formato NNNNNNN-DD.AAAA.J.TR.OOOO (opcional).
    pub numero_cnj: Option<String>,
    /// Nome do reclamante (opcional).
    pub reclamante: Option<String>,
    /// CPF ou CNPJ do reclamante (opcional; somente dígitos ou formatado).
    pub documento_reclamante: Option<String>,
    /// Nome do reclamado (opcional).
    pub reclamado: Option<String>,
    /// CNPJ ou CPF do reclamado (opcional).
    pub documento_reclamado: Option<String>,
    /// Valor da causa em reais (opcional).
    pub valor_causa: Option<String>,
    /// Data de autuação AAAA-MM-DD (opcional).
    pub data_autuacao: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombinacaoIndicePjc {
    pub indice: IndicePjc,
    pub a_partir_de: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombinacaoJurosPjc {
    pub juros: JurosPjc,
    pub a_partir_de: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PeriodoDatasPjc {
    /// Data inicial AAAA-MM-DD (ou AAAA-MM).
    pub inicio: String,
    /// Data final AAAA-MM-DD (ou AAAA-MM).
    pub fim: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AtualizacaoPjc {
    /// Índice principal da 1ª fase (padrão ipcae).
    #[serde(default)]
    pub indice_principal: IndicePjc,
    /// Segundo índice mensal a partir de a_partir_de (atalho de 2 fases).
    pub combinar_com: Option<IndicePjc>,
    /// Data de transição AAAA-MM-DD do atalho combinar_com. Se omitida com combinar_com, usa ajuizamento.
    pub a_partir_de: Option<String>,
    /// Lista opcional de múltiplas transições de índice (ex.: SELIC no ajuizamento + IPCA em 30/08/2024 pela Lei 14.905/2024).
    #[serde(default)]
    pub combinacoes_indices: Vec<CombinacaoIndicePjc>,
    /// Juros da 1ª fase (padrão trd_simples).
    #[serde(default)]
    pub juros: JurosPjc,
    /// Lista opcional de múltiplas transições de juros (ex.: SEM_JUROS no ajuizamento + TAXA_LEGAL em 30/08/2024).
    #[serde(default)]
    pub combinacoes_juros: Vec<CombinacaoJurosPjc>,
    /// Períodos opcionais de exceção/suspensão de juros (`ExcecaoDeJurosDaAtualizacao`, ex.: massa falida).
    #[serde(default)]
    pub excecoes_juros: Vec<PeriodoDatasPjc>,
    /// Quando combinar_com é SELIC, zera juros após a_partir_de (padrão verdadeiro — ADC 58).
    #[serde(default = "sim")]
    pub sem_juros_apos_marco: bool,
    /// Aplicar juros na fase pré-judicial (padrão falso).
    #[serde(default)]
    pub juros_fase_pre_judicial: bool,
    /// Ignorar taxas mensais negativas (padrão falso).
    #[serde(default)]
    pub ignorar_taxa_negativa: bool,
    /// Correção do FGTS: "indice_trabalhista" (padrão) ou "jam" (OJ 10 SEEx/TRT4).
    #[serde(default)]
    pub fgts_usar_jam: bool,
}

impl Default for AtualizacaoPjc {
    fn default() -> Self {
        Self {
            indice_principal: IndicePjc::Ipcae,
            combinar_com: None,
            a_partir_de: None,
            combinacoes_indices: Vec::new(),
            juros: JurosPjc::TrdSimples,
            combinacoes_juros: Vec::new(),
            excecoes_juros: Vec::new(),
            sem_juros_apos_marco: true,
            juros_fase_pre_judicial: false,
            ignorar_taxa_negativa: false,
            fgts_usar_jam: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FgtsParametrosPjc {
    /// Alíquota padrão do FGTS: "8" (padrão) ou "2".
    #[serde(default = "aliq_fgts_padrao")]
    pub aliquota: String,
    /// Destino: "depositar" (padrão) ou "pagar".
    pub destino: Option<String>,
    /// Alíquota da multa rescisória do FGTS: "0", "20" ou "40". Padrão "0".
    #[serde(default = "zero_str")]
    pub aliquota_multa: String,
    /// Multa de 50% do art. 467 da CLT sobre a multa do FGTS.
    #[serde(default)]
    pub multa_art_467: bool,
    /// Se verdadeiro, FGTS compõe o principal (padrão verdadeiro).
    #[serde(default = "sim")]
    pub compor_principal: bool,
    /// Excluir aviso prévio indenizado da multa do FGTS (padrão falso).
    #[serde(default)]
    pub excluir_aviso_da_multa: bool,
}

impl Default for FgtsParametrosPjc {
    fn default() -> Self {
        Self {
            aliquota: "8".into(),
            destino: None,
            aliquota_multa: "0".into(),
            multa_art_467: false,
            compor_principal: true,
            excluir_aviso_da_multa: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InssParametrosPjc {
    #[serde(default = "sim")]
    pub apurar_segurado: bool,
    #[serde(default = "sim")]
    pub cobrar_reclamante: bool,
    #[serde(default = "sim")]
    pub limitar_teto: bool,
    /// Modalidade da cota patronal: fixa (padrão) ou por_periodo (Desoneração/CPRB, Lei 14.973/2024, FAP/RAT).
    #[serde(default)]
    pub tipo_aliquota_empregador: TipoAliquotaEmpregador,
    /// Alíquota patronal da empresa em % (padrão "20.0000").
    pub aliquota_empresa: Option<String>,
    /// Alíquota RAT/SAT em % (padrão "3.0000").
    pub aliquota_rat: Option<String>,
    /// Alíquota de terceiros em % (opcional).
    pub aliquota_terceiros: Option<String>,
    /// Períodos em que a reclamada foi optante pelo Simples Nacional (`periodosComOpcaoSimples`).
    #[serde(default)]
    pub periodos_simples: Vec<PeriodoSimples>,
    /// Alíquotas patronais por período (`aliquotasPorPeriodos` — Desoneração da Folha / reoneração gradual).
    #[serde(default)]
    pub aliquotas_por_periodos: Vec<PeriodoAliquotaEmpregador>,
    #[serde(default)]
    pub apurar_salarios_pagos: bool,
    /// Aplicar correção e juros SELIC previdenciários (fato gerador Lei 11.941/2009 / Súmula 368 V TST).
    #[serde(default)]
    pub aplicar_lei_11941: bool,
    /// Aplicar multa previdenciária (0,33%/dia até 20%) junto com Lei 11.941/2009.
    #[serde(default)]
    pub aplicar_multa_lei_11941: bool,
}

impl Default for InssParametrosPjc {
    fn default() -> Self {
        Self {
            apurar_segurado: true,
            cobrar_reclamante: true,
            limitar_teto: true,
            tipo_aliquota_empregador: TipoAliquotaEmpregador::Fixa,
            aliquota_empresa: Some("20.0000".into()),
            aliquota_rat: Some("3.0000".into()),
            aliquota_terceiros: None,
            periodos_simples: Vec::new(),
            aliquotas_por_periodos: Vec::new(),
            apurar_salarios_pagos: false,
            aplicar_lei_11941: false,
            aplicar_multa_lei_11941: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IrpfParametrosPjc {
    #[serde(default = "sim")]
    pub apurar: bool,
    /// Por padrão falso, conforme OJ 400 SDI-1 TST e Tema 808 STF.
    #[serde(default)]
    pub incidir_sobre_juros_mora: bool,
    #[serde(default = "sim")]
    pub deduzir_inss_reclamante: bool,
    /// Apurar 13º salário em tributação exclusiva na fonte (`considerarTributacaoExclusiva`).
    #[serde(default)]
    pub tributacao_exclusiva: bool,
    /// Isenção adicional para aposentado/pensionista com 65 anos ou mais (`aposentadoMaiorQue65Anos`).
    #[serde(default)]
    pub aposentado_maior_65: bool,
    #[serde(default)]
    pub dependentes: u16,
    /// Quantidade opcional de meses RRA gravada no cálculo.
    pub meses_rra: Option<u32>,
}

impl Default for IrpfParametrosPjc {
    fn default() -> Self {
        Self {
            apurar: true,
            incidir_sobre_juros_mora: false,
            deduzir_inss_reclamante: true,
            tributacao_exclusiva: false,
            aposentado_maior_65: false,
            dependentes: 0,
            meses_rra: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CustaPagaPjc {
    /// Data do recolhimento (AAAA-MM-DD).
    pub data: String,
    /// Valor recolhido em reais (ex.: "150.00").
    pub valor: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CustasParametrosPjc {
    /// Calcular custas de conhecimento de 2% para o reclamado (padrão verdadeiro).
    #[serde(default = "sim")]
    pub calcular_reclamado: bool,
    /// Base: "bruto_mais_debitos" (padrão PJe-Calc) ou "bruto_reclamante".
    pub base: Option<String>,
    /// Custas já recolhidas pelo reclamado na fase de conhecimento (`custasPagasDoReclamado`).
    #[serde(default)]
    pub custas_pagas_reclamado: Vec<CustaPagaPjc>,
}

impl Default for CustasParametrosPjc {
    fn default() -> Self {
        Self {
            calcular_reclamado: true,
            base: None,
            custas_pagas_reclamado: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MultaPjc {
    /// Descrição da multa ou indenização (até 60 caracteres no PJe-Calc).
    pub descricao: String,
    /// Valor informado em reais.
    pub valor: String,
    /// Data de vencimento AAAA-MM-DD (se omitida, usa data de liquidação ou demissão).
    #[serde(default)]
    pub data_vencimento: Option<String>,
    /// Devedor: "reclamado" (padrão) ou "reclamante".
    #[serde(default)]
    pub devedor: Option<String>,
    /// Aplicar juros de mora sobre a multa (padrão falso).
    #[serde(default)]
    pub aplicar_juros: bool,
    /// Data inicial dos juros (opcional, ex.: data do ajuizamento na Súmula 439 TST).
    #[serde(default)]
    pub data_inicio_juros: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeriasPjc {
    /// Início do período aquisitivo (AAAA-MM-DD).
    pub aquisitivo_inicio: String,
    /// Fim do período aquisitivo (AAAA-MM-DD).
    pub aquisitivo_fim: String,
    /// Início do período concessivo (AAAA-MM-DD; opcional, inferido se omitido).
    #[serde(default)]
    pub concessivo_inicio: Option<String>,
    /// Fim do período concessivo (AAAA-MM-DD; opcional, inferido se omitido).
    #[serde(default)]
    pub concessivo_fim: Option<String>,
    /// Prazo em dias (padrão 30).
    #[serde(default = "trinta_u32")]
    pub prazo: u32,
    /// Situação: "GOZADAS", "GOZADAS_PARCIALMENTE", "NAO_GOZADAS", "INDENIZADAS" ou "PERDIDAS".
    #[serde(default = "situacao_ferias_padrao")]
    pub situacao: String,
    /// Início do 1º período de gozo (opcional).
    #[serde(default)]
    pub gozo1_inicio: Option<String>,
    /// Fim do 1º período de gozo (opcional).
    #[serde(default)]
    pub gozo1_fim: Option<String>,
    /// Abono pecuniário (venda de dias de férias).
    #[serde(default)]
    pub abono: bool,
    /// Dias de abono pecuniário (padrão 10 quando `abono = true`).
    #[serde(default)]
    pub dias_abono: Option<u32>,
    /// Dobra geral do período.
    #[serde(default)]
    pub dobra: bool,
}

fn trinta_u32() -> u32 {
    30
}
fn situacao_ferias_padrao() -> String {
    "GOZADAS".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaltaPjc {
    /// Data inicial da falta ou afastamento (AAAA-MM-DD).
    pub inicio: String,
    /// Data final da falta ou afastamento (AAAA-MM-DD).
    pub fim: String,
    /// Se verdadeiro, falta justificada; se falso, injustificada.
    #[serde(default)]
    pub justificada: bool,
    /// Justificativa opcional.
    #[serde(default)]
    pub justificativa: Option<String>,
    /// Se verdadeiro, reinicia período aquisitivo de férias (ex.: afastamento > 180 dias).
    #[serde(default)]
    pub reiniciar_ferias: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExcecaoCargaHorariaPjc {
    /// Início da exceção de carga horária (AAAA-MM-DD).
    pub inicio: String,
    /// Fim da exceção de carga horária (AAAA-MM-DD).
    pub fim: String,
    /// Carga horária mensal no período (ex.: "180.0" ou "220.0").
    pub carga_horaria: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HonorarioPjc {
    /// Descrição (padrão "Honorários Advocatícios").
    pub descricao: Option<String>,
    /// Devedor: "reclamado" (padrão) ou "reclamante".
    pub devedor: Option<String>,
    /// Nome do credor (obrigatório no H2; padrão "ADVOGADO DO RECLAMANTE").
    pub nome_credor: Option<String>,
    /// Percentual (ex.: "10" ou "15").
    pub percentual: Option<String>,
    /// Valor informado fixo em reais (se fornecido, substitui percentual).
    pub valor_fixo: Option<String>,
    /// Base de apuração: "bruto" (padrão OJ 348 / OJ 18 SEEx), "bruto_menos_inss" ou "bruto_menos_inss_e_previdencia".
    pub base: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MetadadoVerbaPjc {
    /// Nome exibido no PJe-Calc (ex.: "HORAS EXTRAS 50%").
    pub titulo: Option<String>,
    /// Código numérico `ICDASSUNTO` da tabela `TBASSUNTOCNJ` do PJe-Calc (opcional; inferido automaticamente se omitido).
    pub assunto_cnj: Option<u32>,
    #[serde(default)]
    pub incidencia_inss: bool,
    #[serde(default)]
    pub incidencia_irpf: bool,
    #[serde(default)]
    pub incidencia_fgts: bool,
    /// "COMUM" (padrão), "DECIMO_TERCEIRO_SALARIO", "AVISO_PREVIO" ou "FERIAS".
    pub caracteristica: Option<String>,
    /// "MENSAL" (padrão), "DEZEMBRO", "DESLIGAMENTO" ou "PERIODO_AQUISITIVO".
    pub ocorrencia_pagamento: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportarPjc {
    /// Data de admissão AAAA-MM-DD (obrigatória no TBCALCULO).
    pub admissao: String,
    /// Data de demissão AAAA-MM-DD (opcional).
    pub demissao: Option<String>,
    /// Data de ajuizamento AAAA-MM-DD (obrigatória no TBCALCULO).
    pub ajuizamento: String,
    /// Início do período do cálculo AAAA-MM-DD (se omitido, usa 1º dia da primeira competência ou admissão).
    pub inicio_calculo: Option<String>,
    /// Término do período do cálculo AAAA-MM-DD (se omitido, usa último dia da última competência ou demissão).
    pub termino_calculo: Option<String>,
    /// Data da liquidação AAAA-MM-DD (opcional).
    pub data_liquidacao: Option<String>,
    /// Sigla da UF (ex.: "RS", "SP", "PA", "RJ", "DF") para resolver automaticamente o código da capital no PJe-Calc. Padrão "RS".
    #[serde(default = "uf_padrao")]
    pub uf: String,
    /// Código numérico `ICDMUNICIPIO` de 1 a 9999 do PJe-Calc (se informado, sobrepõe `uf`).
    pub codigo_municipio: Option<u32>,
    /// Carga horária mensal padrão (ex.: "220.0", "200.0", "180.0").
    #[serde(default = "carga_padrao")]
    pub carga_horaria: String,
    #[serde(default = "sim")]
    pub sabado_util: bool,
    #[serde(default = "sim")]
    pub projetar_aviso: bool,
    #[serde(default = "sim")]
    pub zerar_negativo: bool,
    #[serde(default)]
    pub regime_parcial: bool,
    #[serde(default)]
    pub prescricao_quinquenal: bool,
    #[serde(default)]
    pub prescricao_fgts: bool,
    #[serde(default)]
    pub regra_indice: RegraIndicePjc,
    /// Dia de fechamento do cartão de ponto no mês (1 a 31; padrão 31 = mês civil).
    /// Ex.: 15 corresponde à apuração de 16 do mês anterior até 15 do mês da competência.
    #[serde(default = "dia_fechamento_pjc_padrao")]
    pub dia_fechamento_mes: u8,
    /// Última remuneração em reais (opcional; inferida das verbas calculadas se omitida).
    pub ultima_remuneracao: Option<String>,
    /// Maior remuneração em reais (opcional).
    pub maior_remuneracao: Option<String>,
    /// Comentários livres gravados no cálculo (opcional).
    pub comentarios: Option<String>,
    /// Dados opcionais do processo e partes.
    #[serde(default)]
    pub processo: ProcessoPjc,
    /// Parâmetros de correção monetária e juros (compatível com ADC 58 + OJ 111 SEEx/TRT4).
    #[serde(default)]
    pub atualizacao: AtualizacaoPjc,
    /// Ocorrências de verbas no mesmo formato da operação `calcular`.
    pub ocorrencias: Vec<Ocorrencia>,
    /// Lançamentos mensais de FGTS no mesmo formato da operação `calcular`.
    #[serde(default)]
    pub fgts: Vec<Deposito>,
    /// Metadados opcionais por identificador de verba (título, incidências INSS/IRPF/FGTS, característica).
    #[serde(default)]
    pub metadados_verbas: BTreeMap<String, MetadadoVerbaPjc>,
    #[serde(default)]
    pub fgts_parametros: FgtsParametrosPjc,
    #[serde(default)]
    pub inss_parametros: InssParametrosPjc,
    #[serde(default)]
    pub irpf_parametros: IrpfParametrosPjc,
    #[serde(default)]
    pub custas_parametros: CustasParametrosPjc,
    #[serde(default)]
    pub honorarios: Vec<HonorarioPjc>,
    /// Multas e indenizações (ex.: Dano Moral Súmula 439, Multa art. 467, Litigância de Má-fé).
    #[serde(default)]
    pub multas: Vec<MultaPjc>,
    /// Períodos de férias gozadas/indenizadas/perdidas gravados em `listaDeFerias`.
    #[serde(default)]
    pub ferias: Vec<FeriasPjc>,
    /// Períodos de faltas ou afastamentos gravados em `faltas`.
    #[serde(default)]
    pub faltas: Vec<FaltaPjc>,
    /// Exceções de carga horária por período (ex.: mudança de 180h para 220h).
    #[serde(default)]
    pub excecoes_carga_horaria: Vec<ExcecaoCargaHorariaPjc>,
    /// Exceções de sábado útil por período.
    #[serde(default)]
    pub excecoes_sabado: Vec<PeriodoDatasPjc>,
}

pub struct PjcGerado {
    pub bytes: Vec<u8>,
    pub xml: String,
    pub nome_sugerido: String,
    pub sha256: String,
    pub resumo: Value,
}

struct IdGen(u64);
impl IdGen {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// Construtor de XML compacto (sem espaços entre tags) estritamente compatível com ISO-8859-1.
struct XmlBuf {
    texto: String,
    bytes: Vec<u8>,
}

impl XmlBuf {
    fn novo() -> Self {
        let decl = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>";
        Self {
            texto: String::from(decl),
            bytes: decl.as_bytes().to_vec(),
        }
    }

    fn raw(&mut self, s: &str) {
        self.texto.push_str(s);
        self.bytes.extend_from_slice(s.as_bytes());
    }

    fn open(&mut self, tag: &str) {
        self.raw("<");
        self.raw(tag);
        self.raw(">");
    }

    fn close(&mut self, tag: &str) {
        self.raw("</");
        self.raw(tag);
        self.raw(">");
    }

    fn empty(&mut self, tag: &str) {
        self.raw("<");
        self.raw(tag);
        self.raw("/>");
    }

    fn text_escaped(&mut self, val: &str) {
        for ch in val.chars() {
            match ch {
                '&' => self.raw("&amp;"),
                '<' => self.raw("&lt;"),
                '>' => self.raw("&gt;"),
                '"' => self.raw("&quot;"),
                '\'' => self.raw("&apos;"),
                c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
                c if (c as u32) <= 0xFF => {
                    self.texto.push(c);
                    self.bytes.push(c as u8);
                }
                c => {
                    let ent = format!("&#x{:X};", c as u32);
                    self.raw(&ent);
                }
            }
        }
    }

    fn elem(&mut self, tag: &str, val: &str) {
        self.open(tag);
        self.text_escaped(val);
        self.close(tag);
    }

    fn elem_opt(&mut self, tag: &str, val: Option<&str>) {
        match val {
            Some(v) => self.elem(tag, v),
            None => self.elem(tag, "null"),
        }
    }

    fn elem_bool(&mut self, tag: &str, val: bool) {
        self.elem(tag, if val { "true" } else { "false" });
    }

    fn elem_u64(&mut self, tag: &str, val: u64) {
        self.elem(tag, &val.to_string());
    }

    fn elem_date(&mut self, tag: &str, val: Option<NaiveDate>) {
        match val {
            Some(d) => self.elem(tag, &data_ms(d).to_string()),
            None => self.elem(tag, "null"),
        }
    }

    fn internal_ref(&mut self, field: &str, class_tag: &str, id: u64) {
        self.open(field);
        self.open(class_tag);
        self.elem_u64("internalRef", id);
        self.close(class_tag);
        self.close(field);
    }

    fn external_ref(&mut self, field: &str, class_tag: &str, id: &str) {
        self.open(field);
        self.open(class_tag);
        self.elem("externalRef", id);
        self.close(class_tag);
        self.close(field);
    }

    fn empty_set(&mut self, field: &str) {
        self.open(field);
        self.empty("Set");
        self.close(field);
    }

    fn empty_list(&mut self, field: &str) {
        self.open(field);
        self.empty("List");
        self.close(field);
    }
}

fn parse_data(s: &str, campo: &str) -> Resultado<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .filter(|d| (1900..=2200).contains(&d.year()) && d.to_string() == s)
        .ok_or_else(|| {
            format!("{campo}: use uma data válida entre 1900 e 2200, no formato AAAA-MM-DD")
        })
}

fn parse_data_flex(s: &str, fim_mes: bool, campo: &str) -> Resultado<NaiveDate> {
    let t = s.trim();
    if t.len() == 7 {
        let (ini, fim) = limites_competencia(t)?;
        return Ok(if fim_mes { fim } else { ini });
    }
    parse_data(t, campo)
}

/// Converte data civil em milissegundos Unix à 00:00:00 no fuso `America/Sao_Paulo`,
/// igual ao `HelperDate` do PJe-Calc Cidadão.
fn data_ms(d: NaiveDate) -> i64 {
    let naive = d.and_hms_opt(0, 0, 0).unwrap();
    match Sao_Paulo.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) => dt.timestamp_millis(),
        chrono::LocalResult::Ambiguous(a, _) => a.timestamp_millis(),
        chrono::LocalResult::None => {
            // Dia de início de horário de verão no Brasil (00:00 não existiu -> 01:00).
            let alt = d.and_hms_opt(1, 0, 0).unwrap();
            Sao_Paulo
                .from_local_datetime(&alt)
                .earliest()
                .map(|dt| dt.timestamp_millis())
                .unwrap_or_else(|| Utc.from_utc_datetime(&naive).timestamp_millis())
        }
    }
}

fn limites_competencia(comp: &str) -> Resultado<(NaiveDate, NaiveDate)> {
    competencia(comp)?;
    let ini = NaiveDate::parse_from_str(&format!("{comp}-01"), "%Y-%m-%d")
        .map_err(|_| format!("competencia inválida: {comp}"))?;
    let fim = (ini + Months::new(1)) - chrono::Days::new(1);
    Ok((ini, fim))
}

fn resolver_municipio(uf: &str, codigo: Option<u32>) -> Resultado<(u32, String)> {
    if let Some(cod) = codigo {
        if !(1..=9999).contains(&cod) {
            return Err("codigo_municipio: informe um código PJe-Calc entre 1 e 9999".into());
        }
        let rotulo = CAPITAIS_PJECALC
            .iter()
            .find(|(_, c, _)| *c == cod)
            .map(|(u, _, n)| format!("{n}/{u}"))
            .unwrap_or_else(|| format!("Município #{cod}"));
        return Ok((cod, rotulo));
    }
    let u = uf.trim().to_ascii_uppercase();
    CAPITAIS_PJECALC
        .iter()
        .find(|(sigla, _, _)| *sigla == u)
        .map(|(sigla, cod, nome)| (*cod, format!("{nome}/{sigla}")))
        .ok_or_else(|| format!("uf: sigla brasileira inválida '{uf}'"))
}

struct CnjPartes {
    numero: u32,
    digito: u32,
    ano: u32,
    justica: u32,
    regiao: u32,
    vara: u32,
    compacto: String,
}

fn cnj_digito_esperado(digitos20: &str) -> u32 {
    let sem_dv = format!("{}{}00", &digitos20[0..7], &digitos20[9..20]);
    let mut rem: u32 = 0;
    for b in sem_dv.bytes() {
        rem = (rem * 10 + (b - b'0') as u32) % 97;
    }
    98 - rem
}

fn parse_cnj(s: &str) -> Resultado<CnjPartes> {
    let digs: String = s.chars().filter(char::is_ascii_digit).collect();
    if digs.len() != 20 {
        return Err(
            "processo.numero_cnj: informe 20 dígitos no padrão NNNNNNN-DD.AAAA.J.TR.OOOO".into(),
        );
    }
    if !cnj_digito_valido(&digs) {
        let esp = cnj_digito_esperado(&digs);
        return Err(format!(
            "processo.numero_cnj: dígito verificador '{}' inválido pela Res. CNJ 65/2008 (esperado '{:02}'). O PJe-Calc rejeita a importação com dígito CNJ incorreto.",
            &digs[7..9],
            esp
        ));
    }
    Ok(CnjPartes {
        numero: digs[0..7].parse().unwrap(),
        digito: digs[7..9].parse().unwrap(),
        ano: digs[9..13].parse().unwrap(),
        justica: digs[13..14].parse().unwrap(),
        regiao: digs[14..16].parse().unwrap(),
        vara: digs[16..20].parse().unwrap(),
        compacto: digs,
    })
}

/// Resolve um código `ICDASSUNTO` oficial da tabela `TBASSUNTOCNJ`/`TBVERBA` do PJe-Calc 2.16.0.
/// `VerbaDeCalculo.assuntoCnj` é obrigatório (`NOT NULL`) na persistência Hibernate/H2.
fn assunto_cnj_padrao(chave: &str, titulo: &str, caract: &str) -> u32 {
    let c = chave.trim().to_ascii_lowercase();
    let t = titulo.trim().to_ascii_uppercase();
    if c.contains("intrajornada") || t.contains("INTRAJORNADA") {
        2140
    } else if c.contains("interjornada") || t.contains("INTERJORNADA") {
        2139
    } else if c.contains("noturn") || t.contains("NOTURN") {
        1663
    } else if c.contains("insalubr") || t.contains("INSALUBR") {
        1666
    } else if c.contains("periculos") || t.contains("PERICULOS") {
        1681
    } else if c.contains("repouso") || c == "dsr" || t.contains("REPOUSO") || t.contains("DSR") {
        2426
    } else if c.contains("he50") || c.contains("he100") || c.contains("hora") || t.contains("HORA")
    {
        2086
    } else if caract == "AVISO_PREVIO" || c.contains("aviso") || t.contains("AVISO") {
        2641
    } else if caract == "FERIAS"
        || c.contains("ferias")
        || c.contains("terco")
        || t.contains("FÉRIA")
        || t.contains("FERIA")
    {
        2662
    } else if caract == "DECIMO_TERCEIRO_SALARIO"
        || c.contains("decimo")
        || c.contains("13")
        || t.contains("13º")
        || t.contains("DÉCIMO")
    {
        2666
    } else if c.contains("477") || t.contains("477") {
        2212
    } else if c.contains("467") || t.contains("467") {
        2210
    } else if c.contains("multa") || t.contains("MULTA") {
        2215
    } else if c.contains("saldo") || t.contains("SALDO DE SAL") {
        8823
    } else if c.contains("vale_transporte") || t.contains("VALE TRANSPORTE") {
        2540
    } else if c.contains("dano_moral") || t.contains("DANO MORAL") {
        1855
    } else if c.contains("dano_material") || t.contains("DANO MATERIAL") {
        8808
    } else {
        // 2458 = DIFERENÇA SALARIAL (código genérico presente em todas as instalações PJe-Calc)
        2458
    }
}

fn tipo_doc_fiscal(doc: &str) -> (&'static str, String) {
    let digs: String = doc.chars().filter(char::is_ascii_digit).collect();
    if digs.len() > 11 {
        ("CNPJ", digs)
    } else {
        ("CPF", digs)
    }
}

fn titulo_padrao_verba(id: &str) -> String {
    match id.trim().to_ascii_lowercase().as_str() {
        "he50" | "horas_extras" | "horas_extras_50" => "HORAS EXTRAS 50%".into(),
        "he100" | "horas_extras_100" => "HORAS EXTRAS 100%".into(),
        "repouso" | "dsr" | "repouso_sobre_horas_extras" => "REPOUSO SEMANAL REMUNERADO".into(),
        "aviso_previo" => "AVISO PRÉVIO".into(),
        "ferias" | "ferias_prop" | "ferias_proporcionais" => "FÉRIAS + 1/3".into(),
        "terco_ferias" => "FÉRIAS + 1/3".into(),
        "decimo_terceiro" | "13_salario" => "13º SALÁRIO".into(),
        "adicional_noturno" => "ADICIONAL NOTURNO".into(),
        "insalubridade" => "ADICIONAL DE INSALUBRIDADE 20%".into(),
        "periculosidade" => "ADICIONAL DE PERICULOSIDADE 30%".into(),
        "intervalo_intrajornada" => "INTERVALO INTRAJORNADA".into(),
        "multa_477" => "MULTA DO ARTIGO 477 DA CLT".into(),
        "multa_467" => "MULTA DO ARTIGO 467 DA CLT".into(),
        _ => id.replace('_', " ").to_uppercase(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModVerba {
    Calculada,
    Reflexo,
    Informada,
}

impl ModVerba {
    fn class_tag(self) -> &'static str {
        match self {
            Self::Calculada => "Calculada",
            Self::Reflexo => "Reflexo",
            Self::Informada => "Informada",
        }
    }
}

struct GrupoVerba {
    chave: String,
    modalidade: ModVerba,
    id: u64,
    indices_ocorrencias: Vec<usize>,
    bases_reflexo: Vec<String>,
}

fn validar_enum<'a>(
    val: Option<&'a str>,
    padrao: &'a str,
    permitidos: &[&str],
    campo: &str,
) -> Resultado<&'a str> {
    let s = val.unwrap_or(padrao);
    if !permitidos.contains(&s) {
        return Err(format!("{campo}: valor inválido '{s}'"));
    }
    Ok(s)
}

pub fn gerar(p: &ExportarPjc) -> Resultado<PjcGerado> {
    let admissao = parse_data(&p.admissao, "admissao")?;
    let demissao = p
        .demissao
        .as_deref()
        .map(|s| parse_data(s, "demissao"))
        .transpose()?;
    if let Some(dem) = demissao
        && dem < admissao
    {
        return Err("demissao: deve ser igual ou posterior à admissao".into());
    }
    let ajuizamento = parse_data(&p.ajuizamento, "ajuizamento")?;
    let data_liquidacao = p
        .data_liquidacao
        .as_deref()
        .map(|s| parse_data(s, "data_liquidacao"))
        .transpose()?;
    let carga = positivo(&p.carga_horaria, "carga_horaria")?;
    if carga <= 0 {
        return Err("carga_horaria: deve ser maior que zero".into());
    }
    let (cod_municipio, nome_municipio) = resolver_municipio(&p.uf, p.codigo_municipio)?;
    let cnj = p
        .processo
        .numero_cnj
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(parse_cnj)
        .transpose()?;
    let data_autuacao = p
        .processo
        .data_autuacao
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| parse_data(s, "processo.data_autuacao"))
        .transpose()?;
    if let Some(vc) = &p.processo.valor_causa {
        positivo(vc, "processo.valor_causa")?;
    }

    // Executa o motor aritmético exato para obter devido, diferença, corrigido, juros e FGTS.
    let calculo_entrada = Calculo {
        ocorrencias: p.ocorrencias.clone(),
        fgts: p.fgts.clone(),
        resumo: false,
    };
    let apurado = motor::calcular(&calculo_entrada)?;
    let ocorr_calc = apurado["ocorrencias"]
        .as_array()
        .ok_or("Falha interna ao apurar ocorrências")?;
    let deps_calc = apurado["depositos"]
        .as_array()
        .ok_or("Falha interna ao apurar FGTS")?;

    // Determina período do cálculo a partir das competências ou datas informadas.
    let mut min_data: Option<NaiveDate> = None;
    let mut max_data: Option<NaiveDate> = None;
    let mut verbas_no_fgts: BTreeSet<String> = BTreeSet::new();
    for dep in &p.fgts {
        let (di, df) = limites_competencia(&dep.competencia)?;
        min_data = Some(min_data.map_or(di, |m| m.min(di)));
        max_data = Some(max_data.map_or(df, |m| m.max(df)));
        for b in &dep.bases {
            verbas_no_fgts.insert(b.clone());
        }
    }
    for o in &p.ocorrencias {
        let (di, df) = limites_competencia(&o.competencia)?;
        min_data = Some(min_data.map_or(di, |m| m.min(di)));
        max_data = Some(max_data.map_or(df, |m| m.max(df)));
    }
    let inicio_calculo = match &p.inicio_calculo {
        Some(s) => parse_data(s, "inicio_calculo")?,
        None => min_data.unwrap_or(admissao),
    };
    let termino_calculo = match &p.termino_calculo {
        Some(s) => parse_data(s, "termino_calculo")?,
        None => max_data
            .or(demissao)
            .unwrap_or(ajuizamento)
            .max(inicio_calculo),
    };
    if termino_calculo < inicio_calculo {
        return Err("termino_calculo: deve ser igual ou posterior a inicio_calculo".into());
    }

    // Infere última remuneração a partir das verbas calculadas se omitida.
    let ultima_rem = match &p.ultima_remuneracao {
        Some(s) => {
            positivo(s, "ultima_remuneracao")?;
            Some(s.clone())
        }
        None => p.ocorrencias.iter().rev().find_map(|o| match &o.formula {
            Formula::Calculada { base, .. } => Some(base.clone()),
            _ => None,
        }),
    };
    if let Some(mr) = &p.maior_remuneracao {
        positivo(mr, "maior_remuneracao")?;
    }

    // Agrupa ocorrências por verba preservando a ordem (bases antes de reflexos).
    let mut ids = IdGen(0);
    let id_calculo = ids.next(); // 1
    let id_processo = ids.next(); // 2
    let id_param_at = ids.next(); // 3
    let id_fgts = ids.next(); // 4
    let id_inss = ids.next(); // 5
    let id_inss_dev = ids.next(); // 6
    let id_inss_pag = ids.next(); // 7
    let id_irpf = ids.next(); // 8
    let id_custas = ids.next(); // 9
    let id_prev = ids.next(); // 10
    let id_pens = ids.next(); // 11
    let id_sf = ids.next(); // 12
    let id_sd = ids.next(); // 13

    let mut grupos: Vec<GrupoVerba> = Vec::new();
    let mut mapa_verba: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, o) in p.ocorrencias.iter().enumerate() {
        let mod_atual = match &o.formula {
            Formula::Calculada { .. } => ModVerba::Calculada,
            Formula::Reflexo { .. } => ModVerba::Reflexo,
            Formula::Informada { .. } => ModVerba::Informada,
        };
        if let Some(&pos) = mapa_verba.get(&o.verba) {
            if grupos[pos].modalidade != mod_atual {
                return Err(format!(
                    "verba '{}': todas as ocorrências da mesma verba no .pjc devem ter o mesmo tipo de fórmula (calculada, reflexo ou informada)",
                    o.verba
                ));
            }
            grupos[pos].indices_ocorrencias.push(idx);
            if let Formula::Reflexo { bases, .. } = &o.formula {
                for b in bases {
                    if !grupos[pos].bases_reflexo.contains(b) {
                        grupos[pos].bases_reflexo.push(b.clone());
                    }
                }
            }
        } else {
            let bases_reflexo = match &o.formula {
                Formula::Reflexo { bases, .. } => bases.clone(),
                _ => Vec::new(),
            };
            let pos = grupos.len();
            mapa_verba.insert(o.verba.clone(), pos);
            grupos.push(GrupoVerba {
                chave: o.verba.clone(),
                modalidade: mod_atual,
                id: ids.next(),
                indices_ocorrencias: vec![idx],
                bases_reflexo,
            });
        }
    }

    // Validação de parâmetros de atualização, FGTS e honorários.
    let marco_combinacao = match &p.atualizacao.a_partir_de {
        Some(s) => Some(parse_data(s, "atualizacao.a_partir_de")?),
        None if p.atualizacao.combinar_com.is_some() => Some(ajuizamento),
        None => None,
    };
    let aliq_fgts_enum = match p.fgts_parametros.aliquota.as_str() {
        "8" => "OITO_POR_CENTO",
        "2" => "DOIS_POR_CENTO",
        _ => return Err("fgts_parametros.aliquota: informe \"8\" ou \"2\"".into()),
    };
    let destino_fgts_enum = match p.fgts_parametros.destino.as_deref().unwrap_or("depositar") {
        "depositar" => "DEPOSITAR",
        "pagar" => "PAGAR",
        outro => {
            return Err(format!(
                "fgts_parametros.destino: use \"depositar\" ou \"pagar\" (recebido '{outro}')"
            ));
        }
    };
    let (tem_multa_fgts, multa_fgts_enum) = match p.fgts_parametros.aliquota_multa.as_str() {
        "0" => (false, "QUARENTA_POR_CENTO"),
        "20" => (true, "VINTE_POR_CENTO"),
        "40" => (true, "QUARENTA_POR_CENTO"),
        _ => return Err("fgts_parametros.aliquota_multa: informe \"0\", \"20\" ou \"40\"".into()),
    };

    let mut xml = XmlBuf::novo();
    let agora_seg = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let hoje = DateTime::from_timestamp(agora_seg, 0)
        .map(|dt| dt.with_timezone(&Sao_Paulo).date_naive())
        .unwrap_or(ajuizamento);

    xml.open("Calculo");
    xml.elem_u64("id", id_calculo);
    xml.elem("versao", "0");
    xml.elem("atualizacao", "null");
    xml.elem("hashCodeLiquidacao", "null");
    xml.elem_date("dataCriacao", Some(hoje));
    xml.elem_date("dataAdmissao", Some(admissao));
    xml.elem_date("dataDemissao", demissao);
    xml.elem_date("dataAjuizamento", Some(ajuizamento));
    xml.elem_opt("valorUltimaRemuneracao", ultima_rem.as_deref());
    xml.elem_opt("valorMaiorRemuneracao", p.maior_remuneracao.as_deref());
    xml.elem_date("dataInicioCalculo", Some(inicio_calculo));
    xml.elem_date("dataTerminoCalculo", Some(termino_calculo));
    xml.elem("valorCargaHorariaPadrao", &p.carga_horaria);
    xml.elem_bool("sabadoDiaUtil", p.sabado_util);
    xml.elem_bool("projetaAvisoIndenizado", p.projetar_aviso);
    xml.elem_bool("consideraFeriadoEstadual", true);
    xml.elem_bool("prescricaoFgts", p.prescricao_fgts);
    xml.elem_bool("prescricaoQuinquenal", p.prescricao_quinquenal);
    xml.elem_bool("limitarAvosAoPeriodoDoCalculo", false);
    xml.elem_bool("zeraValorNegativo", p.zerar_negativo);
    xml.elem_bool("consideraFeriadoMunicipal", true);
    xml.elem("tipoCalculo", "ADVOGADO");
    if p.ferias.is_empty() {
        xml.elem("listaDeFerias", "null");
    } else {
        xml.open("listaDeFerias");
        xml.open("Set");
        for fer in &p.ferias {
            let aq_ini = parse_data(&fer.aquisitivo_inicio, "ferias.aquisitivo_inicio")?;
            let aq_fim = parse_data(&fer.aquisitivo_fim, "ferias.aquisitivo_fim")?;
            let conc_ini = match &fer.concessivo_inicio {
                Some(s) => parse_data(s, "ferias.concessivo_inicio")?,
                None => aq_fim + chrono::Days::new(1),
            };
            let conc_fim = match &fer.concessivo_fim {
                Some(s) => parse_data(s, "ferias.concessivo_fim")?,
                None => {
                    conc_ini
                        .checked_add_months(Months::new(12))
                        .unwrap_or(conc_ini)
                        - chrono::Days::new(1)
                }
            };
            let gozo1_ini = fer
                .gozo1_inicio
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|s| parse_data(s, "ferias.gozo1_inicio"))
                .transpose()?;
            let gozo1_fim = fer
                .gozo1_fim
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|s| parse_data(s, "ferias.gozo1_fim"))
                .transpose()?;
            let sit = match fer.situacao.trim().to_ascii_uppercase().as_str() {
                "GOZADAS" | "GOZADAS_PARCIALMENTE" | "NAO_GOZADAS" | "INDENIZADAS" | "PERDIDAS" => {
                    fer.situacao.trim().to_ascii_uppercase()
                }
                outro => return Err(format!("ferias.situacao inválida: '{outro}'")),
            };
            let relativa = format!("{}/{}", aq_ini.year(), aq_fim.year());
            xml.open("Ferias");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.internal_ref("calculo", "Calculo", id_calculo);
            xml.elem("relativa", &relativa);
            xml.elem_date("dataInicialDoPeriodoAquisitivo", Some(aq_ini));
            xml.elem_date("dataFinalDoPeriodoAquisitivo", Some(aq_fim));
            xml.elem_date("dataInicialDoPeriodoConcessivo", Some(conc_ini));
            xml.elem_date("dataFinalDoPeriodoConcessivo", Some(conc_fim));
            xml.elem("prazo", &fer.prazo.to_string());
            xml.elem("situacao", &sit);
            xml.elem_bool("dobraGeral", fer.dobra);
            xml.elem_bool("abono", fer.abono);
            let dias_ab = if fer.abono {
                fer.dias_abono.unwrap_or(10).to_string()
            } else {
                "0".into()
            };
            xml.elem("quantidadeDiasAbono", &dias_ab);
            xml.elem_date("dataInicialDoPeriodoDeGozo1", gozo1_ini);
            xml.elem_date("dataFinalDoPeriodoDeGozo1", gozo1_fim);
            xml.elem_bool("dobraDoPeriodoDeGozo1", false);
            xml.elem("dataInicialDoPeriodoDeGozo2", "null");
            xml.elem("dataFinalDoPeriodoDeGozo2", "null");
            xml.elem_bool("dobraDoPeriodoDeGozo2", false);
            xml.elem("dataInicialDoPeriodoDeGozo3", "null");
            xml.elem("dataFinalDoPeriodoDeGozo3", "null");
            xml.elem_bool("dobraDoPeriodoDeGozo3", false);
            xml.close("Ferias");
        }
        xml.close("Set");
        xml.close("listaDeFerias");
    }
    xml.elem("prazoFeriasProporcional", "null");
    xml.elem_date("dataDeLiquidacao", data_liquidacao);
    if p.faltas.is_empty() {
        xml.elem("faltas", "null");
    } else {
        xml.open("faltas");
        xml.open("Set");
        for fl in &p.faltas {
            let fi = parse_data(&fl.inicio, "faltas.inicio")?;
            let ff = parse_data(&fl.fim, "faltas.fim")?;
            if ff < fi {
                return Err("faltas: fim anterior ao início.".into());
            }
            xml.open("Falta");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.internal_ref("calculo", "Calculo", id_calculo);
            xml.elem_date("dataInicioPeriodoFalta", Some(fi));
            xml.elem_date("dataTerminoPeriodoFalta", Some(ff));
            xml.elem_bool("faltaJustificada", fl.justificada);
            let just: Option<String> = fl
                .justificativa
                .as_deref()
                .map(|s| s.chars().take(100).collect());
            xml.elem_opt("justificativaDaFalta", just.as_deref());
            xml.elem_bool("reiniciarFerias", fl.reiniciar_ferias);
            xml.close("Falta");
        }
        xml.close("Set");
        xml.close("faltas");
    }
    xml.elem(
        "regimeDoContrato",
        if p.regime_parcial {
            "TEMPO_PARCIAL"
        } else {
            "INTEGRAL"
        },
    );
    xml.elem(
        "indicesAcumulados",
        match p.regra_indice {
            RegraIndicePjc::MesSubsequente => "MES_SUBSEQUENTE_AO_VENCIMENTO",
            RegraIndicePjc::MesVencimento => "MES_DO_VENCIMENTO",
        },
    );
    if p.multas.is_empty() {
        xml.elem("multas", "null");
    } else {
        xml.open("multas");
        xml.open("Set");
        for m in &p.multas {
            let val_m = positivo(&m.valor, "multas.valor")?;
            let venc = match m
                .data_vencimento
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                Some(s) => parse_data(s, "multas.data_vencimento")?,
                None => data_liquidacao.or(demissao).unwrap_or(termino_calculo),
            };
            let ini_jur = m
                .data_inicio_juros
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|s| parse_data(s, "multas.data_inicio_juros"))
                .transpose()?;
            let cred_dev = match m.devedor.as_deref().unwrap_or("reclamado") {
                "reclamado" => "RECLAMANTE_RECLAMADO",
                "reclamante" => "RECLAMADO_RECLAMANTE",
                outro => return Err(format!("multas.devedor inválido: '{outro}'")),
            };
            let desc: String = m.descricao.trim().chars().take(60).collect();
            let desc = if desc.is_empty() {
                "Multa / Indenização".into()
            } else {
                desc
            };
            xml.open("Multa");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.internal_ref("calculo", "Calculo", id_calculo);
            xml.elem("descricao", &desc);
            xml.elem("tipoCredorDevedor", cred_dev);
            xml.elem("nomeTerceiro", "null");
            xml.elem("tipoValorDaMulta", "INFORMADO");
            xml.elem("valorMulta", &val_m.with_scale(2).to_plain_string());
            xml.elem("valorJurosCalcExterno", "null");
            xml.elem_date("dataVencimentoMulta", Some(venc));
            xml.elem(
                "opcaoIndiceDeCorrecaoDaMulta",
                "UTILIZAR_INDICE_TRABALHISTA",
            );
            xml.elem("outroIndiceDeCorrecaoDaMulta", "null");
            xml.elem_bool("aplicarJurosSobreMulta", m.aplicar_juros);
            xml.elem_date("dataApartirDeAplicarJuros", ini_jur);
            xml.elem("aliquotaMulta", "null");
            xml.elem("tipoBaseMulta", "null");
            xml.elem("baseMulta", "null");
            xml.elem("indiceCorrecaoMulta", "null");
            xml.elem("taxaJurosMulta", "null");
            xml.elem("origemRegistro", "CALCULO");
            xml.elem("tipoCobrancaReclamante", "DESCONTAR_CREDITO");
            xml.elem("dataEvento", "null");
            xml.elem("folhaDoEvento", "null");
            xml.close("Multa");
        }
        xml.close("Set");
        xml.close("multas");
    }
    xml.elem("usuarioCriador", "null");
    xml.elem("apuracaoPrazoDoAvisoPrevio", "APURACAO_CALCULADA");
    xml.elem("prazoAvisoInformado", "null");
    xml.elem_bool("ativo", true);
    xml.elem_bool("processoInformadoManualmente", true);
    xml.elem_opt("comentarios", p.comentarios.as_deref());
    xml.elem("idSetor", "null");
    xml.elem("instancia", "null");
    xml.elem_bool("validado", false);
    xml.elem_bool("hashCalculoCorreto", false);
    xml.elem_bool("hashAtualizacaoCorreto", false);
    if !(1..=31).contains(&p.dia_fechamento_mes) {
        return Err("dia_fechamento_mes: informe um dia entre 1 e 31.".into());
    }
    xml.elem("pagamentos", "null");
    xml.elem("diaFechamentoMes", &p.dia_fechamento_mes.to_string());
    xml.elem_bool("calculoExterno", false);
    xml.elem("parcelasAtualizaveisCreditosReclamante", "null");
    xml.elem("parcelasAtualizaveisDescontoCreditosReclamante", "null");
    xml.elem("parcelasAtualizaveisOutrosDebitosReclamado", "null");
    xml.elem("parcelasAtualizaveisDebitosReclamante", "null");
    xml.elem("versaoDoSistema", "2.16.0");

    // Processo
    xml.open("processo");
    xml.open("Processo");
    xml.elem_u64("id", id_processo);
    xml.elem("versao", "0");
    xml.elem_opt("valorDaCausa", p.processo.valor_causa.as_deref());
    xml.elem_date("dataAutuacao", data_autuacao);
    if let Some(ref n) = cnj {
        xml.open("identificador");
        xml.open("IdentificadorDoProcesso");
        xml.elem("numero", &n.numero.to_string());
        xml.elem("ano", &n.ano.to_string());
        xml.elem("justica", &n.justica.to_string());
        xml.elem("regiao", &n.regiao.to_string());
        xml.elem("vara", &n.vara.to_string());
        xml.elem("digito", &n.digito.to_string());
        xml.close("IdentificadorDoProcesso");
        xml.close("identificador");
    } else {
        xml.elem("identificador", "null");
    }
    xml.internal_ref("calculo", "Calculo", id_calculo);
    xml.open("reclamante");
    xml.open("Reclamante");
    xml.elem("tipoDocumentoPrevidenciario", "null");
    xml.elem("numeroDocumentoPrevidenciario", "null");
    xml.elem_opt("nome", p.processo.reclamante.as_deref());
    if let Some(doc) = p
        .processo
        .documento_reclamante
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let (tipo, digs) = tipo_doc_fiscal(doc);
        xml.elem("tipoDocumentoFiscal", tipo);
        xml.elem("numeroDocumentoFiscal", &digs);
    } else {
        xml.elem("tipoDocumentoFiscal", "null");
        xml.elem("numeroDocumentoFiscal", "null");
    }
    xml.close("Reclamante");
    xml.close("reclamante");
    xml.open("reclamado");
    xml.open("Reclamado");
    xml.elem_opt("nome", p.processo.reclamado.as_deref());
    if let Some(doc) = p
        .processo
        .documento_reclamado
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let (tipo, digs) = tipo_doc_fiscal(doc);
        xml.elem("tipoDocumentoFiscal", tipo);
        xml.elem("numeroDocumentoFiscal", &digs);
    } else {
        xml.elem("tipoDocumentoFiscal", "null");
        xml.elem("numeroDocumentoFiscal", "null");
    }
    xml.close("Reclamado");
    xml.close("reclamado");
    xml.empty_list("advogadosReclamante");
    xml.empty_list("advogadosReclamado");
    xml.close("Processo");
    xml.close("processo");

    // Município (referência externa obrigatória no TBCALCULO)
    xml.external_ref("municipio", "Municipio", &cod_municipio.to_string());

    // Identifica verbas Calculada com base variável (ou distinta da ultima_remuneracao) e gera
    // um HistoricoSalarial dedicado (sem incidência de FGTS/INSS) para preservar cada base mensal na liquidação.
    let ultima_rem_dec = ultima_rem
        .as_deref()
        .and_then(|s| positivo(s, "ultima_remuneracao").ok());
    struct PlanoHistorico {
        id: u64,
        nome: String,
        ocorrencias: Vec<(NaiveDate, String)>,
    }
    let mut hist_por_verba: BTreeMap<usize, u64> = BTreeMap::new();
    let mut hist_planos: Vec<PlanoHistorico> = Vec::new();
    for (ordem, g) in grupos.iter().enumerate() {
        if g.modalidade != ModVerba::Calculada {
            continue;
        }
        let mut bases_mes: BTreeMap<NaiveDate, String> = BTreeMap::new();
        let mut difere_ultima = false;
        for &idx in &g.indices_ocorrencias {
            let o = &p.ocorrencias[idx];
            if let Formula::Calculada { base, .. } = &o.formula {
                let (di, _) = limites_competencia(&o.competencia)?;
                let b_dec = positivo(base, "base")?;
                if ultima_rem_dec.as_ref() != Some(&b_dec) {
                    difere_ultima = true;
                }
                bases_mes.insert(di, motor::reais(&b_dec));
            }
        }
        if difere_ultima && !bases_mes.is_empty() {
            let hid = ids.next();
            let meta = p.metadados_verbas.get(&g.chave);
            let titulo = meta
                .and_then(|m| m.titulo.as_deref())
                .filter(|s| !s.trim().is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| titulo_padrao_verba(&g.chave));
            let mut nome_h = format!("BASE {} - {}", ordem + 1, titulo);
            if nome_h.chars().count() > 118 {
                nome_h = nome_h.chars().take(118).collect();
            }
            hist_por_verba.insert(ordem, hid);
            hist_planos.push(PlanoHistorico {
                id: hid,
                nome: nome_h,
                ocorrencias: bases_mes.into_iter().collect(),
            });
        }
    }

    // Históricos Salariais (emitidos antes de <verbas> para que internalRef em HistoricoSalarialDaVerba resolva de primeira)
    if hist_planos.is_empty() {
        xml.empty_set("historicosSalariais");
    } else {
        xml.open("historicosSalariais");
        xml.open("Set");
        for plano in &hist_planos {
            let h_ini = plano.ocorrencias.first().map(|(d, _)| *d);
            let h_fim = plano.ocorrencias.last().map(|(d, _)| *d);
            xml.open("HistoricoSalarial");
            xml.elem_u64("id", plano.id);
            xml.elem("versao", "0");
            xml.internal_ref("calculo", "Calculo", id_calculo);
            xml.elem("nome", &plano.nome);
            xml.elem("tipoVariacaoParcela", "FIXA");
            xml.elem_bool("incidenciaFGTS", false);
            xml.elem_bool("aplicarProporcionalidadeFGTS", false);
            xml.elem_bool("incidenciaINSS", false);
            xml.elem_bool("aplicarProporcionalidadeINSS", false);
            xml.elem_date("competenciaInicial", h_ini);
            xml.elem_date("competenciaFinal", h_fim);
            xml.elem("valorParaBaseDeCalculo", "null");
            xml.elem_bool("sinalizacaoINSSRecolhido", false);
            xml.elem_bool("sinalizacaoFGTSRecolhido", false);
            xml.elem("tipoValor", "INFORMADO");
            xml.elem("baseDeReferencia", "null");
            xml.elem("categoria", "null");
            xml.elem("quantidade", "null");
            xml.open("ocorrencias");
            xml.open("List");
            for (d_oc, val_oc) in &plano.ocorrencias {
                xml.open("OcorrenciaDoHistoricoSalarial");
                xml.elem_u64("id", ids.next());
                xml.elem("versao", "0");
                xml.internal_ref("historicoSalarial", "HistoricoSalarial", plano.id);
                xml.elem_date("dataOcorrencia", Some(*d_oc));
                xml.elem("valor", val_oc);
                xml.elem_bool("recolhidoFGTS", false);
                xml.elem_bool("recolhidoINSS", false);
                xml.elem_bool("incidenciaFGTS", false);
                xml.elem_bool("incidenciaINSS", false);
                xml.close("OcorrenciaDoHistoricoSalarial");
            }
            xml.close("List");
            xml.close("ocorrencias");
            xml.close("HistoricoSalarial");
        }
        xml.close("Set");
        xml.close("historicosSalariais");
    }

    // Verbas
    xml.open("verbas");
    xml.open("Set");
    for (ordem, g) in grupos.iter().enumerate() {
        let meta = p.metadados_verbas.get(&g.chave);
        let titulo = meta
            .and_then(|m| m.titulo.as_deref())
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| titulo_padrao_verba(&g.chave));
        let inc_inss = meta.is_some_and(|m| m.incidencia_inss);
        let inc_irpf = meta.is_some_and(|m| m.incidencia_irpf);
        let inc_fgts = meta.is_some_and(|m| m.incidencia_fgts) || verbas_no_fgts.contains(&g.chave);
        let caract = validar_enum(
            meta.and_then(|m| m.caracteristica.as_deref()),
            "COMUM",
            &["COMUM", "DECIMO_TERCEIRO_SALARIO", "AVISO_PREVIO", "FERIAS"],
            "caracteristica",
        )?;
        let ocor_pag = validar_enum(
            meta.and_then(|m| m.ocorrencia_pagamento.as_deref()),
            "MENSAL",
            &["MENSAL", "DEZEMBRO", "DESLIGAMENTO", "PERIODO_AQUISITIVO"],
            "ocorrencia_pagamento",
        )?;
        let cod_assunto = meta
            .and_then(|m| m.assunto_cnj)
            .unwrap_or_else(|| assunto_cnj_padrao(&g.chave, &titulo, caract));

        let first_idx = g.indices_ocorrencias[0];
        let first_o = &p.ocorrencias[first_idx];
        let mut p_ini = inicio_calculo;
        let mut p_fim = termino_calculo;
        for (k, &idx) in g.indices_ocorrencias.iter().enumerate() {
            let (mut di, mut df) = limites_competencia(&p.ocorrencias[idx].competencia)?;
            if ocor_pag == "DESLIGAMENTO"
                && let Some(dem) = demissao
                && dem >= di
                && dem <= df
            {
                di = dem;
                df = dem;
            }
            if k == 0 || di < p_ini {
                p_ini = di;
            }
            if k == 0 || df > p_fim {
                p_fim = df;
            }
        }
        let zera_neg = g
            .indices_ocorrencias
            .iter()
            .any(|&i| p.ocorrencias[i].zerar_negativo);
        let compor = g
            .indices_ocorrencias
            .iter()
            .any(|&i| p.ocorrencias[i].compor_principal);
        let ativa = g
            .indices_ocorrencias
            .iter()
            .any(|&i| p.ocorrencias[i].ativo);

        let tag = g.modalidade.class_tag();
        xml.open(tag);
        if g.modalidade == ModVerba::Reflexo {
            xml.elem("comportamentoDoReflexo", "VALOR_MENSAL");
            xml.elem("periodoMediaReflexo", "PERIODO_AQUISITIVO");
            xml.elem("tratamentoDaFracaoDeMesDoReflexo", "MANTER");
        }
        xml.elem_u64("id", g.id);
        xml.elem("versao", "0");
        xml.elem("nome", &titulo);
        xml.elem("descricao", &titulo);
        xml.external_ref("assuntoCnj", "AssuntoCnj", &cod_assunto.to_string());
        xml.elem("tipoVariacaoParcela", "FIXA");
        xml.elem_bool("incidenciaINSS", inc_inss);
        xml.elem_bool("incidenciaIRPF", inc_irpf);
        xml.elem_bool("incidenciaFGTS", inc_fgts);
        xml.elem_bool("incidenciaPrevidenciaPrivada", false);
        xml.elem_bool("incidenciaPensaoAlimenticia", false);
        xml.elem("caracteristica", caract);
        xml.elem("ocorrenciaDePagamento", ocor_pag);
        xml.elem("jurosDoAjuizamento", "OCORRENCIAS_VENCIDAS");
        xml.elem("gerarPrincipal", "DIFERENCA");
        xml.elem_date("periodoInicial", Some(p_ini));
        xml.elem_date("periodoFinal", Some(p_fim));
        xml.elem_bool("zeraValorNegativo", zera_neg);
        xml.elem("comentarios", "null");
        xml.elem("gerarReflexo", "DIFERENCA");
        xml.elem_bool("aplicarProporcionalidade", false);
        xml.elem_bool("ativo", ativa);
        xml.elem("comporPrincipal", if compor { "SIM" } else { "NAO" });
        xml.elem_bool("verbaAlterada", false);
        xml.elem("salarioCategoriaValorDevido", "null");
        xml.elem("salarioCategoriaValorPago", "null");
        xml.elem_bool("excluirFaltaJustificada", false);
        xml.elem_bool("excluirFaltaNaoJustificada", false);
        xml.elem_bool("excluirFeriasGozadas", false);
        xml.elem("ordem", &ordem.to_string());
        xml.internal_ref("calculo", "Calculo", id_calculo);

        // Formula
        let id_formula = ids.next();
        let hist_id_opt = hist_por_verba.get(&ordem).copied();
        xml.open("formula");
        match &first_o.formula {
            Formula::Calculada {
                divisor,
                multiplicador,
                quantidade,
                dobra,
                ..
            } => {
                xml.open("FormulaCalculada");
                xml.elem_bool("dobra", *dobra);
                xml.elem_u64("id", id_formula);
                xml.elem("versao", "0");
                xml.open("baseTabelada");
                xml.open("BaseTabelada");
                xml.elem(
                    "tipo",
                    if hist_id_opt.is_some() {
                        "HISTORICO_SALARIAL"
                    } else {
                        "ULTIMA_REMUNERACAO"
                    },
                );
                xml.elem_bool("aplicarProporcionalidade", false);
                xml.close("BaseTabelada");
                xml.close("baseTabelada");
                xml.open("baseVerba");
                xml.open("BaseVerba");
                xml.empty_list("itens");
                xml.close("BaseVerba");
                xml.close("baseVerba");
                xml.open("divisor");
                xml.open("Divisor");
                xml.elem_u64("id", ids.next());
                xml.elem("tipo", "OUTRO_VALOR");
                xml.elem("outroValor", divisor);
                xml.close("Divisor");
                xml.close("divisor");
                xml.open("multiplicador");
                xml.open("Multiplicador");
                xml.elem("outroValor", multiplicador);
                xml.close("Multiplicador");
                xml.close("multiplicador");
                xml.open("quantidade");
                xml.open("Quantidade");
                xml.elem_u64("id", ids.next());
                xml.elem("tipo", "INFORMADA");
                xml.elem("valorInformado", quantidade);
                xml.elem("tipoImportadadoDoCartaoDePonto", "null");
                xml.elem("tipoImportadaCalendarioEnum", "null");
                xml.elem_bool("aplicarProporcionalidade", false);
                xml.close("Quantidade");
                xml.close("quantidade");
                xml.internal_ref("verbaDeCalculo", "Calculada", g.id);
                xml.open("valorPago");
                xml.open("ValorPago");
                xml.elem_u64("id", ids.next());
                xml.elem("tipo", "INFORMADO");
                xml.elem("valorInformado", &first_o.pago);
                xml.elem("quantidade", "null");
                xml.elem_bool("aplicarProporcionalidade", false);
                xml.elem("baseTabelada", "null");
                xml.close("ValorPago");
                xml.close("valorPago");
                xml.close("FormulaCalculada");
            }
            Formula::Reflexo {
                divisor,
                multiplicador,
                quantidade,
                dobra,
                ..
            } => {
                xml.open("FormulaReflexo");
                xml.elem_bool("dobra", *dobra);
                xml.elem_u64("id", id_formula);
                xml.elem("versao", "0");
                xml.open("baseVerba");
                xml.open("BaseVerba");
                xml.open("itens");
                xml.open("List");
                for base_chave in &g.bases_reflexo {
                    if let Some(&pos_b) = mapa_verba.get(base_chave) {
                        let gb = &grupos[pos_b];
                        xml.open("ItemBaseVerba");
                        xml.elem_u64("id", ids.next());
                        xml.elem("integralizar", "NAO");
                        xml.internal_ref("verbaDeCalculo", gb.modalidade.class_tag(), gb.id);
                        xml.internal_ref("formula", "FormulaReflexo", id_formula);
                        xml.close("ItemBaseVerba");
                    }
                }
                xml.close("List");
                xml.close("itens");
                xml.close("BaseVerba");
                xml.close("baseVerba");
                xml.open("divisor");
                xml.open("Divisor");
                xml.elem_u64("id", ids.next());
                xml.elem("tipo", "OUTRO_VALOR");
                xml.elem("outroValor", divisor);
                xml.close("Divisor");
                xml.close("divisor");
                xml.open("multiplicador");
                xml.open("Multiplicador");
                xml.elem("outroValor", multiplicador);
                xml.close("Multiplicador");
                xml.close("multiplicador");
                xml.open("quantidade");
                xml.open("Quantidade");
                xml.elem_u64("id", ids.next());
                xml.elem("tipo", "INFORMADA");
                xml.elem("valorInformado", quantidade);
                xml.elem("tipoImportadadoDoCartaoDePonto", "null");
                xml.elem("tipoImportadaCalendarioEnum", "null");
                xml.elem_bool("aplicarProporcionalidade", false);
                xml.close("Quantidade");
                xml.close("quantidade");
                xml.internal_ref("verbaDeCalculo", "Reflexo", g.id);
                xml.open("valorPago");
                xml.open("ValorPago");
                xml.elem_u64("id", ids.next());
                xml.elem("tipo", "INFORMADO");
                xml.elem("valorInformado", &first_o.pago);
                xml.elem("quantidade", "null");
                xml.elem_bool("aplicarProporcionalidade", false);
                xml.elem("baseTabelada", "null");
                xml.close("ValorPago");
                xml.close("valorPago");
                xml.close("FormulaReflexo");
            }
            Formula::Informada { devido } => {
                xml.open("FormulaInformada");
                xml.elem_u64("id", id_formula);
                xml.elem("versao", "0");
                xml.open("constante");
                xml.open("Constante");
                xml.elem("valor", devido);
                xml.close("Constante");
                xml.close("constante");
                xml.internal_ref("verbaDeCalculo", "Informada", g.id);
                xml.open("valorPago");
                xml.open("ValorPago");
                xml.elem_u64("id", ids.next());
                xml.elem("tipo", "INFORMADO");
                xml.elem("valorInformado", &first_o.pago);
                xml.elem("quantidade", "null");
                xml.elem_bool("aplicarProporcionalidade", false);
                xml.elem("baseTabelada", "null");
                xml.close("ValorPago");
                xml.close("valorPago");
                xml.close("FormulaInformada");
            }
        }
        xml.close("formula");

        // Ocorrências da verba (cada OcorrenciaDeVerba exige <ocorrenciaOriginal> aninhada porque
        // VerbaDeCalculo.ocorrencias usa @Where(clause="IIDOCORRENCIAVERBAORIGINAL IS NOT NULL"))
        xml.open("ocorrencias");
        xml.open("List");
        for &idx in &g.indices_ocorrencias {
            let o = &p.ocorrencias[idx];
            let calc_o = &ocorr_calc[idx];
            let (mut di, mut df) = limites_competencia(&o.competencia)?;
            // Em verbas pagas no DESLIGAMENTO (ex.: Férias Proporcionais, 1/3 de Férias, Aviso Prévio),
            // o PJe-Calc usa dataInicial = dataFinal = dataDemissao para evitar proporcionalização 31/30 em FERIAS,
            // e exige dataInicialPeriodoAquisitivo/dataFinalPeriodoAquisitivo não nulos em FERIAS.
            let mut aq_ini: Option<NaiveDate> = None;
            let mut aq_fim: Option<NaiveDate> = None;
            let mut ferias_ind = false;
            if ocor_pag == "DESLIGAMENTO"
                && let Some(dem) = demissao
                && dem >= di
                && dem <= df
            {
                di = dem;
                df = dem;
                if caract == "FERIAS" {
                    let mut cur = admissao;
                    while let Some(prox) = cur.checked_add_months(Months::new(12)) {
                        if prox <= dem {
                            cur = prox;
                        } else {
                            break;
                        }
                    }
                    aq_ini = Some(cur);
                    aq_fim = Some(dem);
                    ferias_ind = true;
                }
            }
            let devido_str = calc_o["devido"].as_str().unwrap_or("0.00");
            let pago_str = calc_o["pago"].as_str().unwrap_or("0.00");
            let (base_opt, div_opt, mult_opt, qtd_opt, dobra, valor_enum) = match &o.formula {
                Formula::Calculada {
                    base,
                    divisor,
                    multiplicador,
                    quantidade,
                    dobra,
                } => (
                    Some(base.as_str()),
                    Some(divisor.as_str()),
                    Some(multiplicador.as_str()),
                    Some(quantidade.as_str()),
                    *dobra,
                    "CALCULADO",
                ),
                Formula::Reflexo {
                    divisor,
                    multiplicador,
                    quantidade,
                    dobra,
                    ..
                } => {
                    // Extrai a base exata somada pelo motor a partir da expressão "<base> / ..."
                    let expr = calc_o["formula"]["expressao"].as_str().unwrap_or("0");
                    let base_soma = expr.split_whitespace().next().unwrap_or("0");
                    (
                        Some(base_soma),
                        Some(divisor.as_str()),
                        Some(multiplicador.as_str()),
                        Some(quantidade.as_str()),
                        *dobra,
                        "CALCULADO",
                    )
                }
                Formula::Informada { .. } => (None, None, None, None, false, "INFORMADO"),
            };

            let id_oc = ids.next();
            let id_oc_orig = ids.next();
            let compor_str = if o.compor_principal { "SIM" } else { "NAO" };
            let escrever_campos_oc = |xml: &mut XmlBuf, oid: u64, eh_orig: bool| {
                xml.open("OcorrenciaDeVerba");
                xml.elem_u64("id", oid);
                xml.elem("versao", "0");
                xml.elem_date("dataInicial", Some(di));
                xml.elem_date("dataFinal", Some(df));
                xml.elem_opt("divisor", div_opt);
                xml.elem_opt("multiplicador", mult_opt);
                xml.elem_opt("quantidade", qtd_opt);
                xml.elem_opt("quantidadeIntegral", qtd_opt);
                xml.elem_bool("dobra", dobra);
                xml.elem("devido", devido_str);
                xml.elem("devidoIntegral", devido_str);
                xml.elem("pago", pago_str);
                xml.elem("pagoIntegral", pago_str);
                xml.elem_bool("ativo", o.ativo);
                if eh_orig {
                    xml.elem("ocorrenciaOriginal", "null");
                }
                xml.elem("valor", valor_enum);
                xml.elem("comporPrincipal", compor_str);
                xml.elem_opt("base", base_opt);
                xml.elem_opt("baseIntegral", base_opt);
                xml.elem_date("dataInicialPeriodoAquisitivo", aq_ini);
                xml.elem_date("dataFinalPeriodoAquisitivo", aq_fim);
                xml.elem_bool("feriasIndenizadas", ferias_ind);
                xml.elem_bool("feriasComAbono", false);
                xml.elem("indiceAcumulado", &o.indice);
                xml.elem("caracteristica", caract);
                xml.elem("ocorrenciaDePagamento", ocor_pag);
                xml.internal_ref("verbaDeCalculo", tag, g.id);
            };
            escrever_campos_oc(&mut xml, id_oc, false);
            xml.open("ocorrenciaOriginal");
            escrever_campos_oc(&mut xml, id_oc_orig, true);
            xml.close("OcorrenciaDeVerba");
            xml.close("ocorrenciaOriginal");
            xml.close("OcorrenciaDeVerba");
        }
        xml.close("List");
        xml.close("ocorrencias");

        if let Some(hid) = hist_id_opt {
            xml.open("historicosDaVerbaDoValorDevido");
            xml.open("List");
            xml.open("HistoricoSalarialDaVerba");
            xml.elem_u64("id", ids.next());
            xml.internal_ref("verbaDeCalculo", tag, g.id);
            xml.internal_ref("historicoSalarial", "HistoricoSalarial", hid);
            xml.elem("tipoVinculoHistorico", "BASE");
            xml.elem_bool("aplicarProporcionalidade", false);
            xml.close("HistoricoSalarialDaVerba");
            xml.close("List");
            xml.close("historicosDaVerbaDoValorDevido");
        } else {
            xml.empty_list("historicosDaVerbaDoValorDevido");
        }
        xml.empty_list("historicosDaVerbaDoValorPago");
        xml.empty_list("cartoesDePontoDaVerbaQuantidade");
        xml.empty_list("cartoesDePontoDaVerbaDivisor");
        xml.empty_list("valesTransportesDoValorDevido");
        xml.empty_list("valesTransportesDoValorPago");
        xml.close(tag);
    }
    xml.close("Set");
    xml.close("verbas");

    xml.empty_set("apuracoesDeJuros");
    if p.excecoes_carga_horaria.is_empty() {
        xml.empty_set("excecoesDaCargaHoraria");
    } else {
        xml.open("excecoesDaCargaHoraria");
        xml.open("Set");
        for ex in &p.excecoes_carga_horaria {
            let di = parse_data_flex(&ex.inicio, false, "excecoes_carga_horaria.inicio")?;
            let df = parse_data_flex(&ex.fim, true, "excecoes_carga_horaria.fim")?;
            if df < di {
                return Err("excecoes_carga_horaria: fim anterior ao início.".into());
            }
            let ch = positivo(&ex.carga_horaria, "excecoes_carga_horaria.carga_horaria")?;
            xml.open("ExcecaoDaCargaHorariaDoCalculo");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.internal_ref("calculo", "Calculo", id_calculo);
            xml.elem_date("dataInicioExcecao", Some(di));
            xml.elem_date("dataTerminoExcecao", Some(df));
            xml.elem("valorCargaHoraria", &ch.with_scale(4).to_plain_string());
            xml.close("ExcecaoDaCargaHorariaDoCalculo");
        }
        xml.close("Set");
        xml.close("excecoesDaCargaHoraria");
    }
    if p.excecoes_sabado.is_empty() {
        xml.empty_set("excecoesDoSabado");
    } else {
        xml.open("excecoesDoSabado");
        xml.open("Set");
        for ex in &p.excecoes_sabado {
            let di = parse_data_flex(&ex.inicio, false, "excecoes_sabado.inicio")?;
            let df = parse_data_flex(&ex.fim, true, "excecoes_sabado.fim")?;
            if df < di {
                return Err("excecoes_sabado: fim anterior ao início.".into());
            }
            xml.open("ExcecaoDoSabadoDoCalculo");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.internal_ref("calculo", "Calculo", id_calculo);
            xml.elem_date("dataInicioExcecaoSabado", Some(di));
            xml.elem_date("dataTerminoExcecaoSabado", Some(df));
            xml.close("ExcecaoDoSabadoDoCalculo");
        }
        xml.close("Set");
        xml.close("excecoesDoSabado");
    }

    // FGTS (obrigatório em configurarCalculoParaDependencias)
    xml.open("fgts");
    xml.open("Fgts");
    xml.elem_u64("id", id_fgts);
    xml.elem("versao", "0");
    xml.elem_date("periodoInicial", Some(inicio_calculo));
    xml.elem_date("periodoFinal", Some(termino_calculo));
    xml.elem("destinoDoFgts", destino_fgts_enum);
    xml.elem("aliquota", aliq_fgts_enum);
    xml.elem_bool("multa", tem_multa_fgts);
    xml.elem_bool(
        "excluirAvisoDaMulta",
        p.fgts_parametros.excluir_aviso_da_multa,
    );
    xml.elem("tipoDoValorDaMulta", "CALCULADA");
    xml.elem("valorInformadoDaMulta", "null");
    xml.elem("multaDoFgts", multa_fgts_enum);
    xml.elem("incidenciaDoFgts", "SOBRE_O_TOTAL_DEVIDO");
    xml.elem_bool("multaDoArtigo467", p.fgts_parametros.multa_art_467);
    xml.elem_bool("multa10", false);
    xml.elem_bool("contribuicaoSocial05", false);
    xml.elem_bool("deduzirDoFGTS", false);
    xml.elem_bool("incidenciaPensaoAlimenticia", false);
    xml.elem_bool("incidenciaPensaoAlimenticiaSobreMulta", false);
    xml.elem("indiceMulta", "null");
    xml.elem("indiceMulta467", "null");
    xml.elem("taxaDeJurosParaDataDemissao", "null");
    xml.elem(
        "comporPrincipal",
        if p.fgts_parametros.compor_principal {
            "SIM"
        } else {
            "NAO"
        },
    );
    xml.internal_ref("calculo", "Calculo", id_calculo);
    xml.empty_set("operacoesDeFgts");
    xml.open("ocorrencias");
    if p.fgts.is_empty() {
        xml.empty("Set");
    } else {
        xml.open("Set");
        for (i, dep) in p.fgts.iter().enumerate() {
            let (di, _) = limites_competencia(&dep.competencia)?;
            let dep_c = &deps_calc[i];
            let base_total = positivo(dep_c["base"].as_str().unwrap_or("0"), "base")?;
            let base_hist = positivo(&dep.base_historico, "base_historico")?;
            let base_verba = (&base_total - &base_hist).max(bigdecimal::BigDecimal::from(0));
            let aliq_o = if dep.aliquota == "2" {
                "DOIS_POR_CENTO"
            } else {
                "OITO_POR_CENTO"
            };
            let tipo_base_fgts = if base_hist > 0 {
                "INFORMADA"
            } else {
                "CALCULADA"
            };
            let base_verba_str = motor::reais(&base_verba);
            let id_fo = ids.next();
            let id_fo_orig = ids.next();
            let escrever_fgts = |xml: &mut XmlBuf, fid: u64, eh_orig: bool| {
                xml.open("OcorrenciaDeFgts");
                xml.elem_u64("id", fid);
                xml.elem("versao", "0");
                xml.elem_date("ocorrencia", Some(di));
                xml.elem("baseHistorico", &dep.base_historico);
                xml.elem("tipoDeBaseDoFgts", tipo_base_fgts);
                xml.elem("baseVerba", &base_verba_str);
                xml.elem("baseVerbaSemAvisoPrevio", "null");
                xml.elem("aliquotaDoFgtsEnum", aliq_o);
                xml.elem("depositado", &dep.depositado);
                xml.elem("tipoDeDepositadoDoFgts", "INFORMADA");
                if eh_orig {
                    xml.elem("ocorrenciaOriginal", "null");
                    xml.elem("indiceAcumulado", "null");
                    xml.elem("indiceAcumuladoDaMulta", "null");
                    xml.elem("taxaDeJuros", "null");
                } else {
                    xml.elem("indiceAcumulado", &dep.indice);
                    xml.elem("indiceAcumuladoDaMulta", "null");
                    xml.elem("taxaDeJuros", "null");
                }
                xml.internal_ref("fgts", "Fgts", id_fgts);
            };
            escrever_fgts(&mut xml, id_fo, false);
            xml.open("ocorrenciaOriginal");
            escrever_fgts(&mut xml, id_fo_orig, true);
            xml.close("OcorrenciaDeFgts");
            xml.close("ocorrenciaOriginal");
            xml.close("OcorrenciaDeFgts");
        }
        xml.close("Set");
    }
    xml.close("ocorrencias");
    xml.close("Fgts");
    xml.close("fgts");

    // INSS (obrigatório em configurarCalculoParaDependencias; datas NOT NULL no H2)
    let usar_por_periodo = p.inss_parametros.tipo_aliquota_empregador
        == TipoAliquotaEmpregador::PorPeriodo
        || !p.inss_parametros.aliquotas_por_periodos.is_empty();
    xml.open("inss");
    xml.open("Inss");
    xml.elem_u64("id", id_inss);
    xml.elem("versao", "0");
    xml.elem("tipoAliquotaSegurado", "SEGURADO_EMPREGADO");
    xml.elem("aliquotaSeguradoFixa", "null");
    xml.elem_bool("limitarTeto", p.inss_parametros.limitar_teto);
    xml.elem(
        "tipoAliquotaEmpregador",
        if usar_por_periodo {
            "POR_PERIODO"
        } else {
            "FIXA"
        },
    );
    if usar_por_periodo {
        xml.elem("aliquotaEmpresaFixa", "null");
        xml.elem("aliquotaRATFixa", "null");
        xml.elem("aliquotaTerceirosFixa", "null");
    } else {
        xml.elem_opt(
            "aliquotaEmpresaFixa",
            p.inss_parametros.aliquota_empresa.as_deref(),
        );
        xml.elem_opt("aliquotaRATFixa", p.inss_parametros.aliquota_rat.as_deref());
        xml.elem_opt(
            "aliquotaTerceirosFixa",
            p.inss_parametros.aliquota_terceiros.as_deref(),
        );
    }
    xml.elem_bool("apurarEmpresaPorAtividade", false);
    xml.elem_bool("apurarRATPorAtividade", false);
    xml.elem_bool("apurarTerceirosPorAtividade", false);
    xml.elem("atividadeEconomica", "null");
    xml.elem_bool(
        "apurarInssSobreSalariosPagos",
        p.inss_parametros.apurar_salarios_pagos,
    );
    xml.internal_ref("calculo", "Calculo", id_calculo);
    if !usar_por_periodo || p.inss_parametros.aliquotas_por_periodos.is_empty() {
        xml.empty_list("aliquotasPorPeriodos");
    } else {
        xml.open("aliquotasPorPeriodos");
        xml.open("List");
        for faixa in &p.inss_parametros.aliquotas_por_periodos {
            let di = parse_data_flex(&faixa.inicio, false, "aliquotas_por_periodos.inicio")?;
            let df = parse_data_flex(&faixa.fim, true, "aliquotas_por_periodos.fim")?;
            if df < di {
                return Err("aliquotas_por_periodos: fim anterior ao início.".into());
            }
            let emp = positivo(&faixa.empresa, "aliquotas_por_periodos.empresa")?;
            let rat = positivo(&faixa.rat, "aliquotas_por_periodos.rat")?;
            let ter = positivo(&faixa.terceiros, "aliquotas_por_periodos.terceiros")?;
            xml.open("AliquotasDoEmpregadorPorPeriodo");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.internal_ref("inss", "Inss", id_inss);
            xml.elem_date("dataInicioPeriodo", Some(di));
            xml.elem_date("dataTerminoPeriodo", Some(df));
            xml.elem("aliquotaEmpresa", &emp.with_scale(4).to_plain_string());
            xml.elem("aliquotaRAT", &rat.with_scale(4).to_plain_string());
            xml.elem("aliquotaTerceiros", &ter.with_scale(4).to_plain_string());
            xml.close("AliquotasDoEmpregadorPorPeriodo");
        }
        xml.close("List");
        xml.close("aliquotasPorPeriodos");
    }
    let simples_ativos: Vec<&PeriodoSimples> = p
        .inss_parametros
        .periodos_simples
        .iter()
        .filter(|ps| !ps.anexo_iv)
        .collect();
    if simples_ativos.is_empty() {
        xml.empty_list("periodosComOpcaoSimples");
    } else {
        xml.open("periodosComOpcaoSimples");
        xml.open("List");
        for ps in simples_ativos {
            let di = parse_data_flex(&ps.inicio, false, "periodos_simples.inicio")?;
            let df = parse_data_flex(&ps.fim, true, "periodos_simples.fim")?;
            if df < di {
                return Err("periodos_simples: fim anterior ao início.".into());
            }
            xml.open("PeriodoDoINSSComOpcaoSimples");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.internal_ref("inss", "Inss", id_inss);
            xml.elem_date("dataInicioSimples", Some(di));
            xml.elem_date("dataTerminoSimples", Some(df));
            xml.close("PeriodoDoINSSComOpcaoSimples");
        }
        xml.close("List");
        xml.close("periodosComOpcaoSimples");
    }
    xml.open("inssSobreSalariosDevidos");
    xml.open("InssSobreSalariosDevidos");
    xml.elem_u64("id", id_inss_dev);
    xml.elem_bool("apurarInssSegurado", p.inss_parametros.apurar_segurado);
    xml.elem_bool(
        "cobrarInssDoReclamante",
        p.inss_parametros.cobrar_reclamante,
    );
    xml.elem_bool("corrigirDescontoReclamante", false);
    xml.elem("ocorrenciasAtualizacao", "null");
    xml.elem("versao", "0");
    xml.elem_date("dataInicioPeriodo", Some(inicio_calculo));
    xml.elem_date("dataTerminoPeriodo", Some(termino_calculo));
    xml.empty_set("ocorrencias");
    xml.internal_ref("inss", "Inss", id_inss);
    xml.close("InssSobreSalariosDevidos");
    xml.close("inssSobreSalariosDevidos");
    xml.open("inssSobreSalariosPagos");
    xml.open("InssSobreSalariosPagos");
    xml.elem_u64("id", id_inss_pag);
    xml.elem("ocorrenciasAtualizacao", "null");
    xml.elem("versao", "0");
    xml.elem_date("dataInicioPeriodo", Some(inicio_calculo));
    xml.elem_date("dataTerminoPeriodo", Some(termino_calculo));
    xml.empty_set("ocorrencias");
    xml.internal_ref("inss", "Inss", id_inss);
    xml.close("InssSobreSalariosPagos");
    xml.close("inssSobreSalariosPagos");
    xml.close("Inss");
    xml.close("inss");

    // Previdência Privada (obrigatório em configurarCalculoParaDependencias)
    xml.open("previdenciaPrivada");
    xml.open("PrevidenciaPrivada");
    xml.elem_u64("id", id_prev);
    xml.elem("versao", "0");
    xml.elem_bool("apurarPrevidenciaPrivada", false);
    xml.internal_ref("calculo", "Calculo", id_calculo);
    xml.empty_set("aliquotas");
    xml.empty_set("ocorrencias");
    xml.close("PrevidenciaPrivada");
    xml.close("previdenciaPrivada");

    // Pensão Alimentícia (obrigatório em configurarCalculoParaDependencias)
    xml.open("pensaoAlimenticia");
    xml.open("PensaoAlimenticia");
    xml.elem_u64("id", id_pens);
    xml.elem("versao", "0");
    xml.elem_bool("apurarPensaoAlimenticia", false);
    xml.elem("aliquota", "null");
    xml.elem_bool("incidirSobreJuros", false);
    xml.elem("valorBaseVerbas", "null");
    xml.elem("valorBaseVerbasTributaveis", "null");
    xml.elem("valorBaseFgts", "null");
    xml.elem("valorBaseMultaDoFgts", "null");
    xml.elem("origemRegistro", "CALCULO");
    xml.elem("dataEvento", "null");
    xml.elem("folhaDoEvento", "null");
    xml.elem("percPrincipalTributavel", "null");
    xml.elem("percPrincipalNaoTributavel", "null");
    xml.elem_bool("incidirSobrePrincipalTributavel", true);
    xml.elem_bool("incidirSobrePrincipalNaoTributavel", false);
    xml.internal_ref("calculo", "Calculo", id_calculo);
    xml.close("PensaoAlimenticia");
    xml.close("pensaoAlimenticia");

    // Parâmetros de Atualização (múltiplas fases de índices e juros — Lei 14.905/2024 / ADC 58 / PJe-Calc 2.16.0)
    let mut combs_ind: Vec<(IndicePjc, NaiveDate)> = Vec::new();
    for (idx, ci) in p.atualizacao.combinacoes_indices.iter().enumerate() {
        let d = parse_data(
            &ci.a_partir_de,
            &format!("atualizacao.combinacoes_indices[{idx}].a_partir_de"),
        )?;
        combs_ind.push((ci.indice, d));
    }
    if combs_ind.is_empty()
        && let (Some(ind2), Some(marco)) = (p.atualizacao.combinar_com, marco_combinacao)
    {
        combs_ind.push((ind2, marco));
    }

    let mut combs_jur: Vec<(JurosPjc, NaiveDate)> = Vec::new();
    for (idx, cj) in p.atualizacao.combinacoes_juros.iter().enumerate() {
        let d = parse_data(
            &cj.a_partir_de,
            &format!("atualizacao.combinacoes_juros[{idx}].a_partir_de"),
        )?;
        combs_jur.push((cj.juros, d));
    }
    if combs_jur.is_empty()
        && p.atualizacao.sem_juros_apos_marco
        && let Some(marco) = marco_combinacao
        && matches!(
            p.atualizacao.combinar_com,
            Some(IndicePjc::SelicFazenda | IndicePjc::Selic | IndicePjc::SelicBacen)
        )
    {
        combs_jur.push((JurosPjc::SemJuros, marco));
    }

    let combinar_ind = !combs_ind.is_empty();
    let combinar_juros = !combs_jur.is_empty();
    xml.open("parametrosDeAtualizacao");
    xml.open("ParametrosDeAtualizacao");
    xml.elem_u64("id", id_param_at);
    xml.elem("versao", "0");
    xml.elem("indiceTrabalhista", p.atualizacao.indice_principal.xml());
    xml.elem("outroIndiceTrabalhista", "null");
    xml.elem_bool("combinarOutroIndice", combinar_ind);
    xml.elem("apartirDeOutroIndice", "null");
    xml.elem_bool("ignorarTaxaNegativa", p.atualizacao.ignorar_taxa_negativa);
    xml.elem("jurosPadrao", "null");
    xml.elem("entePublico", "null");
    xml.elem("apertirDe", "null");
    xml.elem("juros", p.atualizacao.juros.xml());
    xml.elem_bool(
        "aplicarJurosFasePreJudicial",
        p.atualizacao.juros_fase_pre_judicial,
    );
    xml.elem_bool("combinarOutroJuros", combinar_juros);
    if p.atualizacao.excecoes_juros.is_empty() {
        xml.elem("listaDeExcecaoDeJurosDaAtualizacao", "null");
    } else {
        xml.open("listaDeExcecaoDeJurosDaAtualizacao");
        xml.open("Set");
        for ex in &p.atualizacao.excecoes_juros {
            let di = parse_data_flex(&ex.inicio, false, "excecoes_juros.inicio")?;
            let df = parse_data_flex(&ex.fim, true, "excecoes_juros.fim")?;
            if df < di {
                return Err("excecoes_juros: fim anterior ao início.".into());
            }
            xml.open("ExcecaoDeJurosDaAtualizacao");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.internal_ref(
                "parametrosDeAtualizacao",
                "ParametrosDeAtualizacao",
                id_param_at,
            );
            xml.elem_date("dataInicio", Some(di));
            xml.elem_date("dataFim", Some(df));
            xml.close("ExcecaoDeJurosDaAtualizacao");
        }
        xml.close("Set");
        xml.close("listaDeExcecaoDeJurosDaAtualizacao");
    }
    xml.elem("baseDeJurosDasVerbas", "VERBA_INSS");
    xml.elem(
        "indiceDeCorrecaoDoFGTS",
        if p.atualizacao.fgts_usar_jam {
            "UTILIZAR_INDICE_JAM"
        } else {
            "UTILIZAR_INDICE_TRABALHISTA"
        },
    );
    xml.elem_bool("jurosDeFgtsComJam", false);
    xml.elem(
        "indiceDeCorrecaoDePrevidenciaPrivada",
        "UTILIZAR_INDICE_TRABALHISTA",
    );
    xml.elem("outroIndiceDeCorrecaoDePrevidenciaPrivada", "null");
    xml.elem_bool("jurosDePrevidenciaPrivada", false);
    xml.elem("indiceDeCorrecaoDasCustas", "UTILIZAR_INDICE_TRABALHISTA");
    xml.elem("outroIndiceDeCorrecaoDasCustas", "null");
    xml.elem_bool("jurosDeCustas", false);
    let lei_11941 = p.inss_parametros.aplicar_lei_11941;
    let lei_11941_multa = lei_11941 && p.inss_parametros.aplicar_multa_lei_11941;
    xml.elem_bool("correcaoTrabalhistaDosSalariosDevidosDoINSS", !lei_11941);
    xml.elem_bool("jurosTrabalhistasDosSalariosDevidosDoINSS", false);
    xml.elem("aplicarAteDosSalariosDevidosDoINSS", "null");
    xml.elem_bool("correcaoPrevidenciariaDosSalariosDevidosDoINSS", lei_11941);
    xml.elem_bool("jurosPrevidenciariosDosSalariosDevidosDoINSS", lei_11941);
    xml.elem_bool("aplicarMultaDosSalariosDevidosDoINSS", lei_11941_multa);
    xml.elem("tipoDeMultaDosSalariosDevidosDoINSS", "URBANA");
    xml.elem("pagamentoDaMultaDosSalariosDevidosDoINSS", "INTEGRAL");
    xml.elem("salarioDevidoFormaAplicacao", "null");
    xml.elem("salarioPagoFormaAplicacao", "MES_A_MES");
    xml.elem_bool("correcaoTrabalhistaDosSalariosPagosDoINSS", false);
    xml.elem_bool("jurosTrabalhistasDosSalariosPagosDoINSS", false);
    xml.elem("aplicarAteDosSalariosPagosDoINSS", "null");
    xml.elem_bool("correcaoPrevidenciariaDosSalariosPagosDoINSS", true);
    xml.elem_bool("jurosPrevidenciariosDosSalariosPagosDoINSS", true);
    xml.elem_bool("aplicarMultaDosSalariosPagosDoINSS", true);
    xml.elem("tipoDeMultaDosSalariosPagosDoINSS", "URBANA");
    xml.elem("pagamentoDaMultaDosSalariosPagosDoINSS", "INTEGRAL");
    xml.elem("dataInicialDoJurosPadrao", "null");
    xml.elem("dataFinalDoJurosPadrao", "null");
    xml.elem("dataInicialDoJurosFazendaPublica", "null");
    xml.elem("dataFinalDoJurosFazendaPublica", "null");
    xml.elem_bool("correcaoDasCustas", true);
    xml.elem_bool("lei11941", true);
    xml.elem("apartirDeLei11941", "1236222000000");
    xml.elem("apartirDeLei11941Multa", "null");
    xml.elem_bool("lei11941Pago", false);
    xml.elem_bool("lei11941Multa", true);
    xml.elem("apartirDeLei11941Pago", "1236222000000");
    xml.elem_bool("lei11941PagoMulta", false);
    xml.elem("apartirDeLei11941PagoMulta", "null");
    xml.empty("informacaoUltimoIndice");
    xml.empty("informacaoUltimoIndiceAtualizacao");
    xml.internal_ref("calculo", "Calculo", id_calculo);
    if !combs_ind.is_empty() {
        xml.open("listaDeCombinacaoDeIndices");
        xml.open("Set");
        for (ind2, marco) in &combs_ind {
            xml.open("CombinacaoDeIndice");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.elem("outroIndiceTrabalhista", ind2.xml());
            xml.elem_date("apartirDeOutroIndice", Some(*marco));
            xml.internal_ref(
                "parametrosDeAtualizacao",
                "ParametrosDeAtualizacao",
                id_param_at,
            );
            xml.close("CombinacaoDeIndice");
        }
        xml.close("Set");
        xml.close("listaDeCombinacaoDeIndices");
    } else {
        xml.empty_set("listaDeCombinacaoDeIndices");
    }
    if !combs_jur.is_empty() {
        xml.open("listaDeCombinacaoDeJuros");
        xml.open("Set");
        for (jur2, marco) in &combs_jur {
            xml.open("CombinacaoDeJuros");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.elem("outroJuros", jur2.xml());
            xml.elem_date("apartirDeOutroJuros", Some(*marco));
            xml.internal_ref(
                "parametrosDeAtualizacao",
                "ParametrosDeAtualizacao",
                id_param_at,
            );
            xml.close("CombinacaoDeJuros");
        }
        xml.close("Set");
        xml.close("listaDeCombinacaoDeJuros");
    } else {
        xml.empty_set("listaDeCombinacaoDeJuros");
    }
    xml.close("ParametrosDeAtualizacao");
    xml.close("parametrosDeAtualizacao");

    // Honorários
    xml.open("honorarios");
    if p.honorarios.is_empty() {
        xml.empty("Set");
    } else {
        xml.open("Set");
        for h in &p.honorarios {
            let devedor = match h.devedor.as_deref().unwrap_or("reclamado") {
                "reclamado" => "RECLAMADO",
                "reclamante" => "RECLAMANTE",
                outro => {
                    return Err(format!(
                        "honorarios.devedor: use \"reclamado\" ou \"reclamante\" (recebido '{outro}')"
                    ));
                }
            };
            let base_h = match h.base.as_deref().unwrap_or("bruto") {
                "bruto" => "BRUTO",
                "bruto_menos_inss" => "BRUTO_MENOS_CONTRIBUICAO_SOCIAL",
                "bruto_menos_inss_e_previdencia" => {
                    "BRUTO_MENOS_CONTRIBUICAO_SOCIAL_MENOS_PREVIDENCIA_PRIVADA"
                }
                outro => return Err(format!("honorarios.base inválida: '{outro}'")),
            };
            let (tipo_val, aliq_opt, val_opt) = if let Some(vf) = &h.valor_fixo {
                positivo(vf, "honorarios.valor_fixo")?;
                ("INFORMADO", None, Some(vf.as_str()))
            } else {
                let pct = h.percentual.as_deref().unwrap_or("10");
                positivo(pct, "honorarios.percentual")?;
                ("CALCULADO", Some(pct), None)
            };
            xml.open("Honorario");
            xml.elem_u64("id", ids.next());
            xml.elem("versao", "0");
            xml.elem(
                "descricao",
                h.descricao
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Honorários Advocatícios"),
            );
            xml.elem("tipoHonorario", "ADVOCATICIOS");
            xml.elem("tipoDeDevedor", devedor);
            xml.elem(
                "nomeCredor",
                h.nome_credor
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("ADVOGADO DO RECLAMANTE"),
            );
            xml.elem("tipoDocumentoFiscalCredor", "CPF");
            xml.elem("numeroDocumentoFiscalCredor", "null");
            xml.elem_bool("apurarIRRF", false);
            xml.elem("tipoImpostoRenda", "null");
            xml.elem("tipoValor", tipo_val);
            xml.elem_opt("valor", val_opt);
            xml.elem("valorJurosCalcExterno", "null");
            xml.elem("dataVencimento", "null");
            xml.elem("tipoDeIndiceDeCorrecao", "UTILIZAR_INDICE_TRABALHISTA");
            xml.elem("outroIndiceDeCorrecao", "null");
            xml.elem_bool("aplicarJuros", false);
            xml.elem("dataApartirDeAplicarJuros", "null");
            xml.elem_opt("aliquota", aliq_opt);
            xml.elem("baseParaApuracao", base_h);
            xml.elem("baseHonorario", "null");
            xml.elem("indiceCorrecaoHonorario", "null");
            xml.elem("taxaJurosHonorario", "null");
            xml.elem("valorInicialFaixaIrpf", "null");
            xml.elem("valorFinalFaixaIrpf", "null");
            xml.elem("valorAliquotaIrpf", "null");
            xml.elem("valorDeducaoIrpf", "null");
            xml.elem("valorDescontoSimplificadoIrpf", "null");
            xml.elem("valorTetoFaixaIsencaoIrpf", "null");
            xml.elem("valorTetoFaixaReducaoIrpf", "null");
            xml.elem("valorParcelaFaixaReducaoIrpf", "null");
            xml.elem("valorImpostoRenda", "null");
            xml.elem_bool("apurarIRPFSobreJuros", false);
            xml.elem("tipoCobrancaReclamante", "DESCONTAR_CREDITO");
            xml.elem("origemRegistro", "CALCULO");
            xml.elem("dataEvento", "null");
            xml.elem("folhaDoEvento", "null");
            xml.internal_ref("calculo", "Calculo", id_calculo);
            xml.empty_list("verbasSelecionadas");
            xml.close("Honorario");
        }
        xml.close("Set");
    }
    xml.close("honorarios");

    // IRPF (obrigatório em configurarCalculoParaDependencias)
    xml.open("irpf");
    xml.open("Irpf");
    xml.elem_u64("id", id_irpf);
    xml.elem("versao", "0");
    xml.elem_bool("apurarImpostoRenda", p.irpf_parametros.apurar);
    xml.elem_bool(
        "incidirSobreJurosDeMora",
        p.irpf_parametros.incidir_sobre_juros_mora,
    );
    xml.elem_bool("cobrarDoReclamado", false);
    xml.elem_bool(
        "considerarTributacaoExclusiva",
        p.irpf_parametros.tributacao_exclusiva,
    );
    xml.elem_bool("considerarTributacaoEmSeparado", false);
    xml.elem_bool("regimeDeCaixa", false);
    xml.elem_bool(
        "deduzirContribuicaoSocialDevidaPeloReclamante",
        p.irpf_parametros.deduzir_inss_reclamante,
    );
    xml.elem_bool("deduzirPrevidenciaPrivada", true);
    xml.elem_bool("deduzirPensaoAlimenticia", true);
    xml.elem_bool("deduzirHonorariosDevidosPeloReclamante", true);
    xml.elem_bool(
        "aposentadoMaiorQue65Anos",
        p.irpf_parametros.aposentado_maior_65,
    );
    xml.elem_bool("possuiDependentes", p.irpf_parametros.dependentes > 0);
    xml.elem(
        "quantidadeDependentes",
        &p.irpf_parametros.dependentes.to_string(),
    );
    xml.elem("dataInicioAnosAnteriores", "null");
    xml.elem("dataFimAnosAnteriores", "null");
    xml.elem("dataInicioAnoRecebimento", "null");
    xml.elem("dataFimAnoRecebimento", "null");
    xml.elem("ocorrenciasPagamento", "null");
    let meses_rra_str = p.irpf_parametros.meses_rra.map(|n| n.to_string());
    xml.elem_opt("qtdMesesRendimentoTributaveis", meses_rra_str.as_deref());
    xml.internal_ref("calculo", "Calculo", id_calculo);
    xml.empty_set("ocorrencias");
    xml.empty_set("ocorrenciasAtualizacao");
    xml.close("Irpf");
    xml.close("irpf");

    // Custas Judiciais
    let base_custas = match p
        .custas_parametros
        .base
        .as_deref()
        .unwrap_or("bruto_mais_debitos")
    {
        "bruto_mais_debitos" => "BRUTO_DEVIDO_AO_RECLAMANTE_MAIS_DEBITOS_RECLAMADO",
        "bruto_reclamante" => "BRUTO_DEVIDO_AO_RECLAMANTE",
        outro => return Err(format!("custas_parametros.base inválida: '{outro}'")),
    };
    xml.open("custasJudiciais");
    xml.open("CustasJudiciais");
    xml.elem_u64("id", id_custas);
    xml.elem("versao", "0");
    xml.elem("baseParaCustasCalculadas", base_custas);
    xml.elem("tipoDeCustasDeConhecimentoDoReclamante", "NAO_SE_APLICA");
    xml.elem("dataVencimentoConhecimentoDoReclamante", "null");
    xml.elem("valorDeConhecimentoDoReclamante", "null");
    xml.elem(
        "tipoDeCustasDeConhecimentoDoReclamado",
        if p.custas_parametros.calcular_reclamado {
            "CALCULADA_2_POR_CENTO"
        } else {
            "NAO_SE_APLICA"
        },
    );
    xml.elem("dataVencimentoConhecimentoDoReclamado", "null");
    xml.elem("valorConhecimentoDoReclamado", "null");
    xml.elem("tipoDeCustasDeLiquidacao", "NAO_SE_APLICA");
    xml.elem("dataVencimentoCustasDeLiquidacao", "null");
    xml.elem("valorCustasDeLiquidacao", "null");
    xml.elem("dataVencimentoCustasFixas", "null");
    xml.elem("qtdeAtosUrbanos", "null");
    xml.elem("qtdeAtosRurais", "null");
    xml.elem("qtdeAgravosDeInstrumento", "null");
    xml.elem("qtdeAgravosDePeticao", "null");
    xml.elem("qtdeImpugnacaoSentenca", "null");
    xml.elem("qtdeEmbargosArrematacao", "null");
    xml.elem("qtdeEmbargosExecucao", "null");
    xml.elem("qtdeEmbargosTerceiros", "null");
    xml.elem("qtdeRecursoRevista", "null");
    xml.elem("custasFixasAtualizacao", "null");
    xml.elem("valorBaseCustasCalculadas", "null");
    xml.elem("indiceCorrecaoCustasConhecimentoReclamante", "null");
    xml.elem("taxaJurosCustasConhecimentoReclamante", "null");
    xml.elem("indiceCorrecaoCustasConhecimentoReclamado", "null");
    xml.elem("taxaJurosCustasConhecimentoReclamado", "null");
    xml.elem("indiceCorrecaoCustasLiquidacao", "null");
    xml.elem("taxaJurosCustasLiquidacao", "null");
    xml.elem("indiceCorrecaoCustasFixas", "null");
    xml.elem("taxaJurosCustasFixas", "null");
    xml.elem("pisoCustasConhecimentoReclamante", "null");
    xml.elem("pisoCustasConhecimentoReclamado", "null");
    xml.elem("tetoCustasConhecimentoReclamante", "null");
    xml.elem("tetoCustasConhecimentoReclamado", "null");
    xml.elem("tetoCustasLiquidacao", "null");
    xml.elem("valorAtosUrbanos", "null");
    xml.elem("valorAtosRurais", "null");
    xml.elem("valorAgravoInstrumento", "null");
    xml.elem("valorAgravoPeticao", "null");
    xml.elem("valorImpuganacaoSentenca", "null");
    xml.elem("valorEmbargosArrematacao", "null");
    xml.elem("valorEmbargosExecucao", "null");
    xml.elem("valorEmbargosTerceiros", "null");
    xml.elem("valorRecursoRevista", "null");
    xml.elem("folhaDoEvento", "null");
    xml.elem("tipoCobrancaReclamante", "DESCONTAR_CREDITO");
    xml.elem_bool("aplicarTetoCustasConhecimentoCalcExterno", false);
    xml.internal_ref("calculo", "Calculo", id_calculo);
    xml.empty_set("autosJudiciais");
    xml.empty_set("armazenamentos");
    if p.custas_parametros.custas_pagas_reclamado.is_empty() {
        xml.empty_set("custasPagasDoReclamado");
    } else {
        xml.open("custasPagasDoReclamado");
        xml.open("Set");
        for cp in &p.custas_parametros.custas_pagas_reclamado {
            let dt = parse_data(&cp.data, "custas_pagas_reclamado.data")?;
            let val = positivo(&cp.valor, "custas_pagas_reclamado.valor")?;
            xml.open("CustaPaga");
            xml.elem_u64("id", ids.next());
            xml.internal_ref("custasJudiciais", "CustasJudiciais", id_custas);
            xml.elem("versao", "0");
            xml.elem("tipoDePagante", "RECLAMADO");
            xml.elem("valor", &val.with_scale(2).to_plain_string());
            xml.elem_date("dataVencimento", Some(dt));
            xml.elem("indiceCorrecao", "null");
            xml.elem("taxaJuros", "null");
            xml.close("CustaPaga");
        }
        xml.close("Set");
        xml.close("custasPagasDoReclamado");
    }
    xml.empty_set("custasPagasDoReclamante");
    xml.close("CustasJudiciais");
    xml.close("custasJudiciais");

    // Seguro-Desemprego
    xml.open("seguroDesemprego");
    xml.open("SeguroDesemprego");
    xml.elem_u64("id", id_sd);
    xml.elem("versao", "0");
    xml.elem_bool("apurarSeguroDesemprego", false);
    xml.elem_bool("empregadoDomestico", false);
    xml.elem("tipoValorDoSeguroDesemprego", "CALCULADO");
    xml.elem("tipoSolicitacao", "null");
    xml.elem("numeroDeParcelas", "0");
    xml.elem("tipoSalarioPago", "HISTORICO_SALARIAL");
    xml.elem("remuneracaoMensal", "0");
    xml.elem("limiteFaixa1", "0");
    xml.elem("valorPercentualFaixa1", "0");
    xml.elem("valorPercentualFaixa2", "0");
    xml.elem("somaFaixa2", "0");
    xml.elem("valorPiso", "0");
    xml.elem("valorTeto", "0");
    xml.elem("valorSeguroDesemprego", "0");
    xml.elem("indiceDeCorrecao", "0");
    xml.elem("taxaDeJuros", "0");
    xml.elem("comporPrincipal", "SIM");
    xml.internal_ref("calculo", "Calculo", id_calculo);
    xml.empty_set("itensHistoricoSalarialDeSegudoDesemprego");
    xml.empty_set("itensSalarioDevidoDeSeguroDesemprego");
    xml.close("SeguroDesemprego");
    xml.close("seguroDesemprego");

    // Salário-Família
    xml.open("salarioFamilia");
    xml.open("SalarioFamilia");
    xml.elem_u64("id", id_sf);
    xml.elem("versao", "0");
    xml.elem_bool("apurarSalarioFamilia", false);
    xml.elem("quantFilhosMenores14Anos", "null");
    xml.elem("dataInicial", "null");
    xml.elem("dataFinal", "null");
    xml.elem("tipoSalarioPago", "HISTORICO_SALARIAL");
    xml.elem("comporPrincipal", "SIM");
    xml.internal_ref("calculo", "Calculo", id_calculo);
    xml.empty_list("variacaoQuantidadesFilhos");
    xml.empty_set("itensHistoricoSalarial");
    xml.empty_set("itensSalarioDevido");
    xml.empty_set("ocorrencias");
    xml.close("SalarioFamilia");
    xml.close("salarioFamilia");

    xml.empty_set("pontosFacultativos");
    xml.empty_set("historicosValidacao");
    xml.empty_set("historicosValidacaoAtualizacao");
    xml.empty_set("cartoesDePonto");
    xml.empty_set("apuracoesCartaoDePonto");
    xml.empty_set("apuracoesDiariasCartaoDePonto");
    xml.open("excecoesDoFechamentoDeCartaoDePonto");
    xml.empty("Collection");
    xml.close("excecoesDoFechamentoDeCartaoDePonto");
    xml.close("Calculo");

    let data_tag = format!("{:02}{:02}{:04}", hoje.day(), hoje.month(), hoje.year());
    let nome_sugerido = match &cnj {
        Some(n) => format!("PROCESSO_{}_CALCULO_{data_tag}.pjc", n.compacto),
        None => format!("CALCULO_RS_{data_tag}.pjc"),
    };

    // O PJe-Calc Cidadão 2.16.0 exige que o arquivo .pjc seja um arquivo ZIP contendo o XML
    // em ISO-8859-1 (ApresentadorImportacao.importarZip chama Utils.unzip antes de Importador.importar).
    let mut zip_buf = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut zip_buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zw.start_file(&nome_sugerido, opts)
            .map_err(|e| format!("Falha ao iniciar ZIP .pjc: {e}"))?;
        zw.write_all(&xml.bytes)
            .map_err(|e| format!("Falha ao gravar XML no ZIP .pjc: {e}"))?;
        zw.finish()
            .map_err(|e| format!("Falha ao finalizar ZIP .pjc: {e}"))?;
    }
    let bytes = zip_buf.into_inner();
    let sha256 = format!("{:x}", Sha256::digest(&bytes));

    let resumo = json!({
        "versao_pjc": "2.16.0",
        "formato_arquivo": "ZIP (PJe-Calc .pjc)",
        "codificacao": "ISO-8859-1",
        "municipio": {"codigo": cod_municipio, "nome": nome_municipio},
        "periodo_calculo": {"inicio": inicio_calculo.to_string(), "termino": termino_calculo.to_string()},
        "quantidade_verbas": grupos.len(),
        "quantidade_ocorrencias": p.ocorrencias.len(),
        "quantidade_depositos_fgts": p.fgts.len(),
        "quantidade_honorarios": p.honorarios.len(),
        "quantidade_multas": p.multas.len(),
        "quantidade_periodos_simples": p.inss_parametros.periodos_simples.len(),
        "quantidade_aliquotas_empregador": p.inss_parametros.aliquotas_por_periodos.len(),
        "quantidade_ferias": p.ferias.len(),
        "quantidade_faltas": p.faltas.len(),
        "principal": apurado["principal"],
        "fgts": apurado["fgts"],
    });

    Ok(PjcGerado {
        bytes,
        xml: xml.texto,
        nome_sugerido,
        sha256,
        resumo,
    })
}

/// Alerta ou erro detectado na conferência pré-exportação do documento `.pjc`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AvisoPreExportacao {
    /// "erro" (impede importação válida) ou "alerta" (recomenda conferência antes de juntar no PJe).
    pub nivel: String,
    pub campo: String,
    pub mensagem: String,
}

fn cnj_digito_valido(digitos20: &str) -> bool {
    if digitos20.len() != 20 || !digitos20.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    // Res. CNJ 65/2008: R = (NNNNNNN + AAAA + J + TR + OOOO + DD) mod 97 deve ser 1
    let reord = format!(
        "{}{}{}",
        &digitos20[0..7],
        &digitos20[9..20],
        &digitos20[7..9]
    );
    let mut rem: u32 = 0;
    for b in reord.bytes() {
        rem = (rem * 10 + (b - b'0') as u32) % 97;
    }
    rem == 1
}

fn cpf_valido(d: &str) -> bool {
    if d.len() != 11
        || !d.bytes().all(|b| b.is_ascii_digit())
        || d.bytes().all(|b| b == d.as_bytes()[0])
    {
        return false;
    }
    let dig: Vec<u32> = d.bytes().map(|b| (b - b'0') as u32).collect();
    let s1: u32 = dig[..9]
        .iter()
        .enumerate()
        .map(|(i, &v)| v * (10 - i as u32))
        .sum();
    let d1 = match (s1 * 10) % 11 {
        10 => 0,
        x => x,
    };
    let s2: u32 = dig[..10]
        .iter()
        .enumerate()
        .map(|(i, &v)| v * (11 - i as u32))
        .sum();
    let d2 = match (s2 * 10) % 11 {
        10 => 0,
        x => x,
    };
    dig[9] == d1 && dig[10] == d2
}

fn cnpj_valido(d: &str) -> bool {
    if d.len() != 14
        || !d.bytes().all(|b| b.is_ascii_digit())
        || d.bytes().all(|b| b == d.as_bytes()[0])
    {
        return false;
    }
    let dig: Vec<u32> = d.bytes().map(|b| (b - b'0') as u32).collect();
    let w1 = [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    let s1: u32 = dig[..12].iter().zip(w1).map(|(&v, w)| v * w).sum();
    let d1 = if s1 % 11 < 2 { 0 } else { 11 - (s1 % 11) };
    let w2 = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    let s2: u32 = dig[..13].iter().zip(w2).map(|(&v, w)| v * w).sum();
    let d2 = if s2 % 11 < 2 { 0 } else { 11 - (s2 % 11) };
    dig[12] == d1 && dig[13] == d2
}

/// Valida preventivamente o cálculo antes da geração/juntada do `.pjc` no PJe-Calc Cidadão.
pub fn validar_pre_exportacao(p: &ExportarPjc) -> Vec<AvisoPreExportacao> {
    let mut avisos = Vec::new();
    let mut push = |nivel: &str, campo: &str, msg: String| {
        avisos.push(AvisoPreExportacao {
            nivel: nivel.into(),
            campo: campo.into(),
            mensagem: msg,
        });
    };

    if !CAPITAIS_PJECALC
        .iter()
        .any(|(u, _, _)| u.eq_ignore_ascii_case(p.uf.trim()))
    {
        push(
            "erro",
            "uf",
            format!(
                "UF '{}' não reconhecida para o município do PJe-Calc.",
                p.uf
            ),
        );
    }
    if p.ocorrencias.is_empty() && p.fgts.is_empty() {
        push(
            "erro",
            "ocorrencias",
            "Nenhuma verba ou depósito de FGTS lançado no cálculo.".into(),
        );
    }

    let proc = &p.processo;
    if let Some(cnj) = proc
        .numero_cnj
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let dig: String = cnj.chars().filter(|c| c.is_ascii_digit()).collect();
        if dig.len() != 20 {
            push(
                "erro",
                "numero_cnj",
                "Número CNJ deve conter exatamente 20 dígitos (NNNNNNN-DD.AAAA.J.TR.OOOO).".into(),
            );
        } else if !cnj_digito_valido(&dig) {
            let esp = cnj_digito_esperado(&dig);
            push(
                "erro",
                "numero_cnj",
                format!(
                    "Dígito verificador '{}' do número CNJ é inválido pela Res. CNJ 65/2008 (esperado '{:02}'). O PJe-Calc rejeita a importação com CNJ inválido.",
                    &dig[7..9],
                    esp
                ),
            );
        }
    } else {
        push(
            "alerta",
            "numero_cnj",
            "Número do processo (CNJ) em branco. Preencha se for juntar o .pjc nos autos.".into(),
        );
    }
    for (campo, label, val) in [
        ("reclamante", "Reclamante", proc.reclamante.as_deref()),
        ("reclamado", "Reclamado", proc.reclamado.as_deref()),
    ] {
        let txt = val.map(str::trim).unwrap_or("");
        if txt.is_empty() {
            push(
                "alerta",
                campo,
                format!("{label} em branco — o PJe recomenda nome idêntico ao da autuação."),
            );
        } else if txt.chars().any(|c| (c as u32) > 0xFF) {
            push(
                "alerta",
                campo,
                format!(
                    "{label} contém caractere fora de ISO-8859-1 (ex.: aspas curvas ou travessão) que pode causar erro no PJe."
                ),
            );
        }
    }
    for (campo, label, val) in [
        (
            "documento_reclamante",
            "CPF/CNPJ do reclamante",
            proc.documento_reclamante.as_deref(),
        ),
        (
            "documento_reclamado",
            "CPF/CNPJ do reclamado",
            proc.documento_reclamado.as_deref(),
        ),
    ] {
        if let Some(raw) = val.map(str::trim).filter(|s| !s.is_empty()) {
            let d: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
            let ok = (d.len() == 11 && cpf_valido(&d)) || (d.len() == 14 && cnpj_valido(&d));
            if !ok {
                push(
                    "alerta",
                    campo,
                    format!("{label} ({raw}) falhou na conferência de dígito verificador."),
                );
            }
        }
    }

    let adm = NaiveDate::parse_from_str(p.admissao.trim(), "%Y-%m-%d").ok();
    let dem = p
        .demissao
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());
    let aju = NaiveDate::parse_from_str(p.ajuizamento.trim(), "%Y-%m-%d").ok();
    if let (Some(a), Some(d)) = (adm, dem)
        && d < a
    {
        push(
            "erro",
            "demissao",
            "Data de demissão anterior à admissão.".into(),
        );
    }
    if let (Some(a), Some(j)) = (adm, aju)
        && j < a
    {
        push(
            "alerta",
            "ajuizamento",
            "Data de ajuizamento anterior à admissão.".into(),
        );
    }

    let ativas = p.ocorrencias.iter().filter(|o| o.ativo).count();
    let sem_indice = p
        .ocorrencias
        .iter()
        .filter(|o| o.ativo && matches!(o.indice.trim(), "" | "1" | "1.0" | "1.00"))
        .count();
    if ativas > 0 && sem_indice == ativas {
        push("alerta", "indices", "Todas as verbas ativas estão com índice 1,00 (sem atualização monetária). Confirme em '3. Encargos e correção'.".into());
    }

    avisos
}

pub fn executar(p: &ExportarPjc) -> Resultado<Value> {
    let alertas_validacao = validar_pre_exportacao(p);
    let g = gerar(p)?;
    Ok(json!({
        "formato": "PJC",
        "versao_compativel": "PJe-Calc Cidadão 2.16.0",
        "codificacao": "ISO-8859-1",
        "nome_sugerido": g.nome_sugerido,
        "bytes": g.bytes.len(),
        "sha256": g.sha256,
        "resumo": g.resumo,
        "alertas_validacao": alertas_validacao,
        "xml": g.xml,
        "orientacao": "Para gravar diretamente em disco pela CLI use --saida arquivo.pjc. No aplicativo desktop, clique em Exportar .pjc. Ao importar no PJe-Calc Cidadão, confira os parâmetros e execute Liquidar."
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{auditoria, pjc};

    fn exemplo() -> ExportarPjc {
        serde_json::from_str(include_str!("../exemplos/exportar_pjc.json")).unwrap()
    }

    #[test]
    fn gera_pjc_funcional_com_roundtrip_e_auditoria_zero_desvios() {
        let g = gerar(&exemplo()).unwrap();
        // Formato oficial PJe-Calc Cidadão: ZIP contendo o XML compacto em ISO-8859-1
        assert!(g.bytes.starts_with(b"PK\x03\x04"));
        assert!(
            g.xml
                .starts_with("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><Calculo>")
        );
        // Sem quebras de linha entre tags (requisito crítico de XMLImpScanProcessor.getFirstNode)
        assert!(!g.xml.contains(">\n<"));
        assert!(!g.xml.contains("> <"));
        // Toda verba possui AssuntoCnj obrigatório no H2 e toda ocorrência possui ocorrenciaOriginal
        assert!(!g.xml.contains("<assuntoCnj>null</assuntoCnj>"));
        assert!(
            g.xml
                .contains("<AssuntoCnj><externalRef>2086</externalRef></AssuntoCnj>")
        );
        assert!(g.xml.contains("<ocorrenciaOriginal><OcorrenciaDeVerba>"));
        assert!(g.xml.contains("<ocorrenciaOriginal><OcorrenciaDeFgts>"));

        // Leitura direta do .pjc ZIP pelo próprio inspecionar_pjc sem itens desconhecidos
        let insp = pjc::inspecionar(&g.bytes).unwrap();
        assert_eq!(insp["calculo"]["versao_do_sistema"], "2.16.0");
        assert_eq!(insp["calculo"]["data_admissao"], "2024-01-01");
        assert_eq!(insp["quantidade_verbas"], 3);
        assert_eq!(insp["quantidade_ocorrencias"], 3);
        assert_eq!(insp["itens_nao_reconhecidos"], 0);
        assert_eq!(insp["referencias_omitidas"], 0);

        // Roundtrip pelo importador unificado (ZIP + ocorrenciaOriginal em verbas e FGTS)
        let imp = crate::importar::importar_bytes(&g.bytes, &g.nome_sugerido, false).unwrap();
        assert_eq!(imp.verbas.len(), 3);
        assert_eq!(imp.fgts.len(), 1);
        assert_eq!(imp.fgts[0].base_historico, "2200.00");

        // Auditoria de recálculo: 2 calculadas/reflexo conferidas com 0 divergências
        let aud = auditoria::consultar(
            &g.bytes,
            &auditoria::ConsultaPjc {
                arquivo: "gerado.pjc".into(),
                verba: None,
                inicio: 0,
                limite: Some(50),
            },
            true,
        )
        .unwrap();
        assert_eq!(aud["auditoria"]["conferidas"], 2);
        assert_eq!(aud["auditoria"]["divergentes"], 0);
        assert_eq!(aud["auditoria"]["nao_verificadas"], 1);

        // Confirma presença de ADC 58 + OJ 111 SEEx/TRT4, Município RS (8801), OJ 400 e refs
        assert!(g.xml.contains("<externalRef>8801</externalRef>"));
        assert!(
            g.xml
                .contains("<outroIndiceTrabalhista>SELIC_FAZENDA</outroIndiceTrabalhista>")
        );
        assert!(g.xml.contains("<outroJuros>SEM_JUROS</outroJuros>"));
        assert!(
            g.xml
                .contains("<incidirSobreJurosDeMora>false</incidirSobreJurosDeMora>")
        );
        assert!(g.xml.contains("<ItemBaseVerba>"));
    }

    #[test]
    fn rejeita_cnj_com_digito_verificador_invalido() {
        let mut e = exemplo();
        e.processo.numero_cnj = Some("0001234-56.2026.5.04.0001".into());
        let err = gerar(&e).err().unwrap();
        assert!(err.contains("70"));
        let avisos = validar_pre_exportacao(&e);
        assert!(
            avisos
                .iter()
                .any(|a| a.campo == "numero_cnj" && a.nivel == "erro")
        );
    }

    #[test]
    fn gera_historico_salarial_para_bases_variaveis_e_desligamento_em_data_unica() {
        let mut e = exemplo();
        e.fgts.clear();
        e.demissao = Some("2026-01-31".into());
        e.ultima_remuneracao = Some("3000.00".into());
        e.ocorrencias = vec![
            serde_json::from_value(json!({
                "verba": "he50",
                "competencia": "2025-12",
                "formula": {"tipo": "calculada", "base": "2000.00", "divisor": "220", "multiplicador": "1.5", "quantidade": "10"}
            }))
            .unwrap(),
            serde_json::from_value(json!({
                "verba": "he50",
                "competencia": "2026-01",
                "formula": {"tipo": "calculada", "base": "3000.00", "divisor": "220", "multiplicador": "1.5", "quantidade": "10"}
            }))
            .unwrap(),
            serde_json::from_value(json!({
                "verba": "ferias_prop",
                "competencia": "2026-01",
                "formula": {"tipo": "calculada", "base": "3000.00", "divisor": "12", "multiplicador": "1", "quantidade": "2"}
            }))
            .unwrap(),
        ];
        e.metadados_verbas.insert(
            "ferias_prop".into(),
            MetadadoVerbaPjc {
                titulo: Some("FÉRIAS PROPORCIONAIS".into()),
                caracteristica: Some("FERIAS".into()),
                ocorrencia_pagamento: Some("DESLIGAMENTO".into()),
                ..Default::default()
            },
        );
        let g = gerar(&e).unwrap();
        assert!(g.xml.contains("<HistoricoSalarial>"));
        assert!(g.xml.contains("<tipo>HISTORICO_SALARIAL</tipo>"));
        assert!(g.xml.contains("<HistoricoSalarialDaVerba>"));
        let dem_ms = data_ms(NaiveDate::from_ymd_opt(2026, 1, 31).unwrap());
        assert!(g.xml.contains(&format!(
            "<dataInicial>{dem_ms}</dataInicial><dataFinal>{dem_ms}</dataFinal>"
        )));
    }

    #[test]
    fn rejeita_verba_com_modalidades_mistas_e_uf_invalida() {
        let mut e = exemplo();
        e.uf = "XX".into();
        assert!(gerar(&e).is_err());

        let mut e2 = exemplo();
        e2.ocorrencias.push(
            serde_json::from_value(json!({
                "verba": "he50",
                "competencia": "2026-02",
                "formula": {"tipo": "informada", "devido": "100.00"}
            }))
            .unwrap(),
        );
        assert!(gerar(&e2).is_err());
    }

    #[test]
    fn validador_pre_exportacao_detecta_cnj_e_caracteres_fora_latin1() {
        let mut e = exemplo();
        e.processo = ProcessoPjc {
            numero_cnj: Some("0020662-24.2026.5.04.0523".into()),
            reclamante: Some("Maria “Silva”".into()),
            documento_reclamante: Some("111.111.111-11".into()),
            reclamado: Some("Empresa Ltda.".into()),
            documento_reclamado: None,
            valor_causa: None,
            data_autuacao: None,
        };
        let avisos = validar_pre_exportacao(&e);
        // CNJ real Menno passa no módulo 97
        assert!(!avisos.iter().any(|a| a.campo == "numero_cnj"));
        // Aspas curvas fora de ISO-8859-1 e CPF repetido devem disparar alerta
        assert!(avisos.iter().any(|a| a.campo == "reclamante"));
        assert!(avisos.iter().any(|a| a.campo == "documento_reclamante"));
    }
}
