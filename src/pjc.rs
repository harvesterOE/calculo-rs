//! Leitura seletiva do XML PJC. Apenas filhos diretos dos objetos reconhecidos
//! podem alimentar o resumo. Nenhum campo de identidade é copiado.
use bigdecimal::{BigDecimal, RoundingMode};
use chrono::DateTime;
use chrono_tz::America::Sao_Paulo;
use quick_xml::{Reader, events::Event};
use serde_json::{Map, Value, json};
use std::{
    borrow::Cow,
    io::{Cursor, Read},
    num::NonZeroU64,
};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_NOS: usize = 1_500_000;
const MAX_VERBAS: usize = 2_000;
const MAX_OCORRENCIAS: usize = 40_000;
type Objeto = Map<String, Value>;

#[derive(Clone, Copy, PartialEq)]
enum Bloco {
    Calculo,
    Dados,
    Verbas,
    ListaVerbas,
    Verba,
    Ocorrencias,
    ListaOcorrencias,
    Ocorrencia,
    Referencia,
    Ignorado,
}

#[derive(Clone, Copy)]
enum Tipo {
    Data,
    Numero,
    Booleano,
    Versao,
    Rotulo,
    Opcao(&'static [&'static str]),
}

// A lista de campos é intencionalmente fechada. Não enviar texto livre à LLM.
fn campo(pai: Bloco, tag: &str) -> Option<(&'static str, Tipo)> {
    use Bloco::*;
    use Tipo::*;
    Some(match (pai, tag) {
        (Calculo, "versaoDoSistema") => ("versao_do_sistema", Versao),
        (Calculo, "dataAdmissao") => ("data_admissao", Data),
        (Calculo, "dataDemissao") => ("data_demissao", Data),
        (Calculo, "dataAjuizamento") => ("data_ajuizamento", Data),
        (Calculo, "dataInicioCalculo") => ("data_inicio_calculo", Data),
        (Calculo, "dataTerminoCalculo") => ("data_termino_calculo", Data),
        (Calculo, "dataDeLiquidacao") | (Dados, "dataLiquidacao") => ("data_liquidacao", Data),
        (Calculo, "valorUltimaRemuneracao") => ("ultima_remuneracao", Numero),
        (Calculo, "valorMaiorRemuneracao") => ("maior_remuneracao", Numero),
        (Calculo, "valorCargaHorariaPadrao") => ("carga_horaria_padrao", Numero),
        (Calculo, "sabadoDiaUtil") => ("sabado_dia_util", Booleano),
        (Calculo, "calculoExterno") => ("calculo_externo", Booleano),
        (Dados, "valorPrincipal") => ("valor_principal", Numero),
        (Dados, "jurosMora") => ("juros_mora", Numero),
        (Dados, "inssReclamante") => ("inss_reclamante", Numero),
        (Dados, "inssReclamado") => ("inss_reclamado", Numero),
        (Dados, "impostoRenda") => ("imposto_renda", Numero),
        (Dados, "fgtsDepositoContaVinculada") => ("fgts_deposito_conta_vinculada", Numero),
        (Dados, "custasReclamado") => ("custas_reclamado", Numero),
        (Dados, "custasReclamante") => ("custas_reclamante", Numero),
        (Dados, "contrSocialDezPorcento") => ("contribuicao_social_10", Numero),
        (Dados, "contrSocialMeioPorcento") => ("contribuicao_social_0_5", Numero),
        (Dados, "debitoReclamantePensaoAlimenticia") => ("pensao_alimenticia", Numero),
        (Dados, "debitoReclamantePrevidenciaPrivada") => ("previdencia_privada", Numero),
        (Dados, "jurosPrevidenciaPrivada") => ("juros_previdencia_privada", Numero),
        (Verba, "nome") => ("nome", Rotulo),
        (Verba, "periodoInicial") => ("periodo_inicial", Data),
        (Verba, "periodoFinal") => ("periodo_final", Data),
        (Verba, "incidenciaINSS") => ("incidencia_inss", Booleano),
        (Verba, "incidenciaIRPF") => ("incidencia_irpf", Booleano),
        (Verba, "incidenciaFGTS") => ("incidencia_fgts", Booleano),
        (Verba, "gerarPrincipal") => ("gerar_principal", Opcao(&["DEVIDO", "DIFERENCA"])),
        (Calculo | Verba, "zeraValorNegativo") => ("zera_valor_negativo", Booleano),
        (Verba | Ocorrencia, "ativo") => ("ativo", Booleano),
        (Verba | Ocorrencia, "comporPrincipal") => ("compor_principal", Booleano),
        (Verba | Ocorrencia, "caracteristica") => (
            "caracteristica",
            Opcao(&["COMUM", "DECIMO_TERCEIRO_SALARIO", "AVISO_PREVIO", "FERIAS"]),
        ),
        (Verba | Ocorrencia, "ocorrenciaDePagamento") => (
            "ocorrencia_de_pagamento",
            Opcao(&["DESLIGAMENTO", "DEZEMBRO", "MENSAL", "PERIODO_AQUISITIVO"]),
        ),
        (Ocorrencia, "valor") => ("valor", Opcao(&["CALCULADO", "INFORMADO"])),
        (Ocorrencia, "dataInicial") => ("data_inicial", Data),
        (Ocorrencia, "dataFinal") => ("data_final", Data),
        (Ocorrencia, "base") => ("base", Numero),
        (Ocorrencia, "divisor") => ("divisor", Numero),
        (Ocorrencia, "multiplicador") => ("multiplicador", Numero),
        (Ocorrencia, "quantidade") => ("quantidade", Numero),
        (Ocorrencia, "dobra") => ("dobra", Booleano),
        (Ocorrencia, "devido") => ("devido", Numero),
        (Ocorrencia, "pago") => ("pago", Numero),
        (Ocorrencia, "indiceAcumulado") => ("indice_acumulado", Numero),
        _ => return None,
    })
}

fn rotulo_conhecido(texto: &str) -> Option<String> {
    let nome = texto
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase();
    let padrao = |parte: &str| {
        matches!(
            parte,
            "13º SALÁRIO"
                | "13° SALÁRIO"
                | "13º SALARIO"
                | "SALÁRIO"
                | "SALÁRIO RETIDO"
                | "DIFERENÇA SALARIAL"
                | "DIFERENÇAS SALARIAIS"
                | "SALDO DE SALÁRIO"
                | "SALÁRIO MATERNIDADE"
                | "AVISO PRÉVIO"
                | "FÉRIAS"
                | "FÉRIAS + 1/3"
                | "FÉRIAS +1/3"
                | "FÉRIAS PROPORCIONAIS"
                | "1/3 DE FÉRIAS"
                | "FÉRIAS - PAGAMENTO"
                | "HORAS EXTRAS"
                | "HORAS EXTRAS 50%"
                | "HORAS EXTRAS 100%"
                | "HORAS IN ITINERE"
                | "ADICIONAL DE HORAS EXTRAS 50%"
                | "ADICIONAL NOTURNO"
                | "ADICIONAL NOTURNO 20%"
                | "ADICIONAL DE PERICULOSIDADE 30%"
                | "ADICIONAL DE PRODUTIVIDADE 30%"
                | "ADICIONAL DE INSALUBRIDADE 10%"
                | "ADICIONAL DE INSALUBRIDADE 20%"
                | "ADICIONAL DE INSALUBRIDADE 40%"
                | "ADICIONAL DE RISCO 40%"
                | "ADICIONAL DE SOBREAVISO"
                | "INTERVALO INTERJORNADAS"
                | "INTERVALO INTRAJORNADA"
                | "FERIADO EM DOBRO"
                | "REPOUSO SEMANAL REMUNERADO"
                | "REPOUSO SEMANAL REMUNERADO E FERIADO"
                | "MULTA DO ARTIGO 467 DA CLT"
                | "MULTA DO ARTIGO 477 DA CLT"
                | "MULTA CONVENCIONAL"
                | "VALE TRANSPORTE"
                | "GORJETA"
                | "AJUDA DE CUSTO"
                | "FGTS"
                | "DSR"
        )
    };
    (padrao(&nome)
        || nome
            .split_once(" SOBRE ")
            .is_some_and(|(a, b)| padrao(a) && padrao(b)))
    .then_some(nome)
}

fn converter(chave: &str, tipo: Tipo, texto: &str) -> Result<Value, String> {
    let s = texto.trim();
    if s.is_empty() || s == "null" {
        return Ok(Value::Null);
    }
    let invalido = || format!("PJC contém valor inválido em {chave}.");
    Ok(match tipo {
        Tipo::Data => {
            let ms = s.parse::<i64>().map_err(|_| invalido())?;
            // Evitar transbordamento ao aplicar o deslocamento do fuso nos
            // extremos de DateTime. Aceitar apenas datas civis de quatro dígitos.
            if !(-62_135_510_400_000..=253_402_300_799_999).contains(&ms) {
                return Err(invalido());
            }
            let data = DateTime::from_timestamp_millis(ms).ok_or_else(invalido)?;
            Value::String(data.with_timezone(&Sao_Paulo).date_naive().to_string())
        }
        Tipo::Numero => {
            // Limitar antes da conversão evita expansões como 1E+99999999.
            if s.len() > 80
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b".eE+-".contains(&b))
                || s.split_once(['e', 'E'])
                    .is_some_and(|(_, e)| !e.parse::<i32>().is_ok_and(|n| (-64..=64).contains(&n)))
            {
                return Err(invalido());
            }
            Value::String(
                s.parse::<BigDecimal>()
                    .map_err(|_| invalido())?
                    .to_plain_string(),
            )
        }
        Tipo::Booleano => match s {
            "true" | "SIM" => Value::Bool(true),
            "false" | "NAO" => Value::Bool(false),
            _ => return Err(invalido()),
        },
        Tipo::Versao
            if s.split('.').count() == 3
                && s.split('.').all(|t| {
                    !t.is_empty() && t.len() <= 3 && t.bytes().all(|b| b.is_ascii_digit())
                }) =>
        {
            Value::String(s.into())
        }
        Tipo::Opcao(opcoes) if opcoes.contains(&s) => Value::String(s.into()),
        Tipo::Rotulo => rotulo_conhecido(s).map_or(Value::Null, Value::String),
        Tipo::Versao | Tipo::Opcao(_) => Value::Null,
    })
}

fn diferenca(oc: &Objeto, zerar: Option<bool>) -> Value {
    match oc.get("ativo").and_then(Value::as_bool) {
        Some(false) => return Value::String("0".into()),
        None => return Value::Null,
        _ => {}
    }
    let valor = |k: &str| oc.get(k)?.as_str()?.parse::<BigDecimal>().ok();
    let (Some(devido), Some(pago)) = (valor("devido"), valor("pago")) else {
        // Diferenciar um campo ausente de um null registrado no PJC.
        return if oc.contains_key("devido") && oc.contains_key("pago") {
            Value::String("0".into())
        } else {
            Value::Null
        };
    };
    let mut d = devido - pago;
    if d.digits() > 38 {
        d = d.with_precision_round(NonZeroU64::new(38).unwrap(), RoundingMode::HalfUp);
    }
    if d < 0 {
        match zerar {
            Some(true) => return Value::String("0".into()),
            None => return Value::Null,
            _ => {}
        }
    }
    Value::String(d.to_plain_string())
}

#[derive(Default)]
struct Resumo {
    calculo: Objeto,
    dados: Objeto,
    verbas: Vec<Value>,
    ocorrencias: usize,
    referencias: usize,
    nao_reconhecidos: usize,
    tem_verbas: bool,
    tem_dados: bool,
}

struct No {
    bloco: Bloco,
    campo: Option<(&'static str, Tipo)>,
    texto: String,
    objeto: Objeto,
    ocorrencias: Vec<Objeto>,
    referencia: bool,
    tem_lista: bool,
}

impl No {
    fn novo(pai: Option<&Self>, tag: &str, resumo: &mut Resumo) -> Result<Self, String> {
        use Bloco::*;
        let contexto = pai.map(|no| no.bloco);
        let mut objeto = Objeto::new();
        let bloco = match (contexto, tag) {
            (None, "Calculo") => Calculo,
            (None, _) => return Err("O XML PJC deve ter raiz Calculo.".into()),
            (Some(Calculo), "dadosEstruturados") => {
                if resumo.tem_dados {
                    return Err("PJC com dadosEstruturados repetidos.".into());
                }
                resumo.tem_dados = true;
                Dados
            }
            (Some(Calculo), "verbas") => {
                if resumo.tem_verbas {
                    return Err("PJC com coleções de verbas repetidas.".into());
                }
                resumo.tem_verbas = true;
                Verbas
            }
            (Some(Verba), "reflexos") => Verbas,
            (Some(Verbas), "Set" | "List" | "Collection") => ListaVerbas,
            (Some(ListaVerbas), "Calculada" | "Informada" | "Reflexo") => {
                objeto.insert("tipo".into(), Value::String(tag.to_ascii_lowercase()));
                Verba
            }
            (Some(Verba), "ocorrencias") => Ocorrencias,
            (Some(Ocorrencias), "Set" | "List" | "Collection") => ListaOcorrencias,
            (Some(ListaOcorrencias), "OcorrenciaDeVerba") => Ocorrencia,
            (
                Some(Verba | Ocorrencia | ListaVerbas | ListaOcorrencias),
                "internalRef" | "externalRef",
            ) => Referencia,
            (Some(ListaVerbas | ListaOcorrencias | Verbas | Ocorrencias), _) => {
                resumo.nao_reconhecidos += 1;
                Ignorado
            }
            _ => Ignorado,
        };
        if pai.is_some_and(|p| p.campo.is_some()) {
            return Err("Campo escalar do PJC contém elementos XML.".into());
        }
        Ok(Self {
            bloco,
            campo: contexto.and_then(|c| campo(c, tag)),
            texto: String::new(),
            objeto,
            ocorrencias: Vec::new(),
            referencia: false,
            tem_lista: false,
        })
    }

    fn concluir(mut self, pai: Option<&mut Self>, resumo: &mut Resumo) -> Result<(), String> {
        use Bloco::*;
        if self.bloco == Calculo {
            resumo.calculo = self.objeto;
            return Ok(());
        }
        let pai = pai.ok_or("Estrutura XML inválida.")?;
        if let Some((chave, tipo)) = self.campo {
            let valor = converter(chave, tipo, &self.texto)?;
            if pai.objeto.insert(chave.into(), valor).is_some() {
                return Err(format!("Campo repetido no PJC em {chave}."));
            }
        }
        match self.bloco {
            Dados => resumo.dados = self.objeto,
            Referencia => {
                resumo.referencias += 1;
                if matches!(pai.bloco, ListaVerbas | ListaOcorrencias) {
                    return Ok(());
                }
                if pai.referencia || !pai.ocorrencias.is_empty() {
                    return Err("Referência ambígua em verba ou ocorrência do PJC.".into());
                }
                pai.referencia = true;
            }
            Verba if !self.referencia => {
                if resumo.verbas.len() >= MAX_VERBAS {
                    return Err("PJC excede o limite de verbas.".into());
                }
                let zerar = self
                    .objeto
                    .get("zera_valor_negativo")
                    .and_then(Value::as_bool);
                let mut lista = Vec::with_capacity(self.ocorrencias.len());
                for mut oc in self.ocorrencias {
                    oc.insert("diferenca".into(), diferenca(&oc, zerar));
                    lista.push(Value::Object(oc));
                }
                self.objeto
                    .insert("numero".into(), (resumo.verbas.len() + 1).into());
                self.objeto
                    .insert("quantidade_ocorrencias".into(), lista.len().into());
                self.objeto
                    .insert("ocorrencias".into(), Value::Array(lista));
                resumo.verbas.push(Value::Object(self.objeto));
            }
            Ocorrencia if !self.referencia => {
                resumo.ocorrencias += 1;
                if resumo.ocorrencias > MAX_OCORRENCIAS {
                    return Err("PJC excede o limite de ocorrências.".into());
                }
                pai.ocorrencias.push(self.objeto);
            }
            ListaVerbas | ListaOcorrencias | Ocorrencias => {
                if pai.tem_lista || pai.referencia {
                    return Err("PJC com coleção ambígua ou repetida.".into());
                }
                pai.tem_lista = true;
                pai.ocorrencias.append(&mut self.ocorrencias);
            }
            _ => {}
        }
        Ok(())
    }
}

fn adicionar_texto(pilha: &mut [No], texto: &str) -> Result<(), String> {
    if let Some(no) = pilha.last_mut() {
        if no.campo.is_some() {
            if no.texto.len() + texto.len() > 1024 {
                return Err("Campo do PJC acima de 1 KiB.".into());
            }
            no.texto.push_str(texto);
        }
    } else if !texto.trim().is_empty() {
        return Err("Texto fora da raiz do PJC.".into());
    }
    Ok(())
}

/// Extrai os bytes XML de um arquivo `.pjc` compactado em ZIP (formato padrão do PJe-Calc Cidadão)
/// ou devolve diretamente os bytes quando o arquivo já está em XML puro (retrocompatibilidade).
pub(crate) fn extrair_xml_pjc(bytes: &[u8]) -> Result<Cow<'_, [u8]>, String> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err("PJC vazio ou acima de 32 MiB.".into());
    }
    if bytes.starts_with(b"PK\x03\x04") {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| "Arquivo .pjc ZIP corrompido ou inválido.".to_string())?;
        if archive.is_empty() {
            return Err("Arquivo .pjc ZIP vazio.".into());
        }
        let mut entry = archive
            .by_index(0)
            .map_err(|_| "Não foi possível ler o conteúdo do .pjc ZIP.".to_string())?;
        let mut buf = Vec::new();
        let mut limited = (&mut entry).take((MAX_BYTES as u64) + 1);
        limited
            .read_to_end(&mut buf)
            .map_err(|_| "Falha ao descompactar o arquivo .pjc.".to_string())?;
        if buf.is_empty() || buf.len() > MAX_BYTES {
            return Err("XML descompactado do PJC vazio ou acima de 32 MiB.".into());
        }
        Ok(Cow::Owned(buf))
    } else {
        Ok(Cow::Borrowed(bytes))
    }
}

/// Analisa a projeção contábil do arquivo, sem executar código ou acessar o disco.
pub fn inspecionar(bytes: &[u8]) -> Result<Value, String> {
    let xml_bytes = extrair_xml_pjc(bytes)?;
    let mut xml = Reader::from_reader(xml_bytes.as_ref());
    xml.config_mut().expand_empty_elements = true;
    xml.config_mut().check_comments = true;
    let mut pilha = Vec::new();
    let mut resumo = Resumo::default();
    let mut nos = 0;
    let mut declaracao = false;
    loop {
        let evento = xml
            .read_event()
            .map_err(|_| format!("XML inválido perto do byte {}.", xml.error_position()))?;
        match evento {
            Event::Decl(d) if nos == 0 && !declaracao => {
                declaracao = true;
                if let Some(enc) = d.encoding() {
                    let enc = enc.map_err(|_| "Declaração XML inválida.")?;
                    if !enc.eq_ignore_ascii_case(b"ISO-8859-1")
                        && !enc.eq_ignore_ascii_case(b"UTF-8")
                    {
                        return Err("O PJC deve usar ISO-8859-1 ou UTF-8.".into());
                    }
                }
            }
            Event::Start(tag) => {
                if pilha.is_empty() && nos != 0 {
                    return Err("PJC com mais de uma raiz XML.".into());
                }
                nos += 1;
                if nos > MAX_NOS || pilha.len() >= 96 {
                    return Err("PJC excede o limite de elementos ou de profundidade.".into());
                }
                let nome = tag.name();
                if nome.as_ref().len() > 160
                    || !tag.attributes_raw().iter().all(u8::is_ascii_whitespace)
                {
                    return Err("Elemento ou atributo inesperado no PJC.".into());
                }
                let nome =
                    std::str::from_utf8(nome.as_ref()).map_err(|_| "Tag inválida no PJC.")?;
                let no = No::novo(pilha.last(), nome, &mut resumo)?;
                pilha.push(no);
            }
            Event::Text(t) => adicionar_texto(
                &mut pilha,
                &t.decode().map_err(|_| "Texto inválido no PJC.")?,
            )?,
            Event::CData(t) if !pilha.is_empty() => adicionar_texto(
                &mut pilha,
                &t.decode().map_err(|_| "CDATA inválido no PJC.")?,
            )?,
            Event::GeneralRef(r) if !pilha.is_empty() => {
                let c = match r.as_ref() {
                    b"amp" => '&',
                    b"lt" => '<',
                    b"gt" => '>',
                    b"quot" => '"',
                    b"apos" => '\'',
                    _ => r
                        .resolve_char_ref()
                        .ok()
                        .flatten()
                        .ok_or("Entidade XML não permitida no PJC.")?,
                };
                adicionar_texto(&mut pilha, c.encode_utf8(&mut [0; 4]))?;
            }
            Event::End(_) => {
                let no = pilha.pop().ok_or("Fim de elemento inválido.")?;
                no.concluir(pilha.last_mut(), &mut resumo)?;
            }
            Event::Comment(_) => {}
            Event::Eof => break,
            _ => {
                return Err(
                    "DTD, instruções e declarações inesperadas não são permitidas no PJC.".into(),
                );
            }
        }
    }
    if !pilha.is_empty() || nos == 0 {
        return Err("XML PJC incompleto.".into());
    }
    if resumo.calculo.is_empty() && resumo.dados.is_empty() && !resumo.tem_verbas {
        return Err("Nenhum campo reconhecido de cálculo no PJC.".into());
    }
    let mut saida = json!({
        "formato": "PJC",
        "fuso_horario": "America/Sao_Paulo",
        "quantidade_verbas": resumo.verbas.len(),
        "quantidade_ocorrencias": resumo.ocorrencias,
        "referencias_omitidas": resumo.referencias,
        "itens_nao_reconhecidos": resumo.nao_reconhecidos,
    });
    saida["calculo"] = Value::Object(resumo.calculo);
    saida["dados_estruturados"] = Value::Object(resumo.dados);
    saida["verbas"] = Value::Array(resumo.verbas);
    Ok(saida)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Emitido pelo XMLExpScanProcessor.process() 2.16.0, com metadados
    // reduzidos e objetos Java sintéticos. O getDiferenca() retornou 140.00.
    const AMOSTRA: &[u8] = include_bytes!("../exemplos/amostra.pjc");

    #[test]
    fn le_saida_do_serializador_java() {
        let resumo = inspecionar(AMOSTRA).unwrap();
        assert_eq!(resumo["calculo"]["versao_do_sistema"], "2.16.0");
        assert_eq!(resumo["calculo"]["data_admissao"], "2024-01-01");
        assert!(resumo["calculo"]["data_demissao"].is_null());
        assert_eq!(resumo["quantidade_verbas"], 1);
        assert_eq!(resumo["quantidade_ocorrencias"], 1);
        let verba = &resumo["verbas"][0];
        assert_eq!(verba["tipo"], "calculada");
        assert_eq!(verba["nome"], "HORAS EXTRAS 50%");
        assert_eq!(verba["compor_principal"], true);
        assert_eq!(verba["zera_valor_negativo"], true);
        let o = &verba["ocorrencias"][0];
        assert_eq!(o["data_final"], "2024-01-31");
        assert_eq!(o["compor_principal"], false);
        assert_eq!(o["base"], "2200.00");
        assert_eq!(o["diferenca"], "140.00");
        assert_eq!(o["indice_acumulado"], "1.020");
    }

    #[test]
    fn latin1_dados_estruturados_e_horario_de_verao() {
        let bytes = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><Calculo>
          <dadosEstruturados><valorPrincipal>3.52E+3</valorPrincipal>
          <dataLiquidacao>1546308000000</dataLiquidacao><gprec>
          <nomeBeneficiario>SEGREDO</nomeBeneficiario><impostoRenda>888</impostoRenda>
          </gprec></dadosEstruturados><verbas><Set><Reflexo>
          <nome>F\xc9RIAS + 1/3 SOBRE HORAS EXTRAS 50&#37;</nome>
          </Reflexo></Set></verbas></Calculo>";
        let resumo = inspecionar(bytes).unwrap();
        assert_eq!(
            resumo["verbas"][0]["nome"],
            "FÉRIAS + 1/3 SOBRE HORAS EXTRAS 50%"
        );
        assert_eq!(resumo["dados_estruturados"]["valor_principal"], "3520");
        assert_eq!(
            resumo["dados_estruturados"]["data_liquidacao"],
            "2019-01-01"
        );
        assert!(!resumo.to_string().contains("SEGREDO"));
        assert!(!resumo.to_string().contains("888"));
    }

    #[test]
    fn ignora_texto_livre_referencias_e_ocorrencia_original() {
        let xml = b"<Calculo><processo><nome>SEGREDO</nome>
          <dataAdmissao>INVALIDA</dataAdmissao></processo>
          <verbas><Set><Informada><nome>SEGREDO</nome><comentarios>SEGREDO</comentarios>
          <ocorrencias><List><OcorrenciaDeVerba>
          <ativo>true</ativo><devido>1.0</devido><pago>2</pago><ocorrenciaOriginal>
          <OcorrenciaDeVerba><devido>999</devido></OcorrenciaDeVerba></ocorrenciaOriginal>
          </OcorrenciaDeVerba></List></ocorrencias><zeraValorNegativo>true</zeraValorNegativo>
          </Informada><Informada><internalRef>8501</internalRef></Informada></Set></verbas></Calculo>";
        let r = inspecionar(xml).unwrap();
        assert_eq!(r["quantidade_ocorrencias"], 1);
        assert_eq!(r["quantidade_verbas"], 1);
        assert_eq!(r["referencias_omitidas"], 1);
        assert!(r["verbas"][0]["nome"].is_null());
        assert_eq!(r["verbas"][0]["ocorrencias"][0]["diferenca"], "0");
        for s in ["SEGREDO", "8501", "999"] {
            assert!(!r.to_string().contains(s));
        }
    }

    #[test]
    fn diferencas_inativas_ausentes_e_negativas() {
        let xml = b"<Calculo><verbas><Set><Informada><zeraValorNegativo>false</zeraValorNegativo>
          <ocorrencias><List>
          <OcorrenciaDeVerba><ativo>false</ativo><devido>5</devido><pago>2</pago></OcorrenciaDeVerba>
          <OcorrenciaDeVerba><ativo>true</ativo><devido>1.01</devido><pago>2</pago></OcorrenciaDeVerba>
          <OcorrenciaDeVerba><ativo>true</ativo><devido>5</devido><pago>null</pago></OcorrenciaDeVerba>
          <OcorrenciaDeVerba><ativo>true</ativo><devido>5</devido></OcorrenciaDeVerba>
          </List></ocorrencias></Informada></Set></verbas></Calculo>";
        let r = inspecionar(xml).unwrap();
        let oc = &r["verbas"][0]["ocorrencias"];
        assert_eq!(oc[0]["diferenca"], "0");
        assert_eq!(oc[1]["diferenca"], "-0.99");
        assert_eq!(oc[2]["diferenca"], "0");
        assert_eq!(oc[3]["diferenca"], Value::Null);
    }

    #[test]
    fn rejeita_entrada_ambigua_ou_hostil_sem_ecoar_xml() {
        for s in [
            "",
            "<Outro/>",
            "<Calculo/>",
            "<Calculo><verbas/></Calculo><Calculo/>",
            "<Calculo><verbas/>",
            "<Calculo><verbas></SEGREDO>",
            "<Calculo><verbas/>&SEGREDO;</Calculo>",
            "<!DOCTYPE Calculo [<!ENTITY x SYSTEM 'file:///SEGREDO'>]><Calculo><verbas/></Calculo>",
            "<Calculo><valorUltimaRemuneracao>1e999999</valorUltimaRemuneracao></Calculo>",
            "<Calculo><dataAdmissao>SEGREDO</dataAdmissao></Calculo>",
            "<Calculo><dataAdmissao>1</dataAdmissao><dataAdmissao>2</dataAdmissao></Calculo>",
            "<Calculo><dataAdmissao><SEGREDO/></dataAdmissao></Calculo>",
            "<Calculo><verbas/><verbas/></Calculo>",
            "<Calculo><verbas><List/><Set/></verbas></Calculo>",
            "<Calculo><dadosEstruturados/><dadosEstruturados/><verbas/></Calculo>",
            "<Calculo><dataAdmissao>-8334601228800000</dataAdmissao></Calculo>",
        ] {
            let erro = inspecionar(s.as_bytes()).unwrap_err();
            assert!(!erro.contains("SEGREDO"));
        }
        let profundo = format!(
            "<Calculo>{}{}<verbas/></Calculo>",
            "<a>".repeat(96),
            "</a>".repeat(96)
        );
        assert!(inspecionar(profundo.as_bytes()).is_err());
    }
}
