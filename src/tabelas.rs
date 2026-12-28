//! Consultas locais ao arquivo de sincronização OFFLINE/NACIONAL do PJe-Calc.
//! O arquivo contém registros em um dialeto de SQL. Nenhuma instrução é executada.
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use zip::ZipArchive;

const MAX_ZIP: usize = 16 * 1024 * 1024;
const MAX_SQL: u64 = 64 * 1024 * 1024;
const MAX_REGISTROS: usize = 512;

#[derive(Clone, Copy)]
enum Filtro {
    Data(&'static str),
    Vigencia(&'static str, &'static str),
    Todos,
}

use Filtro::{Data, Todos, Vigencia};
const INDICE: Filtro = Data("DDTCOMPETENCIAINDICE");
const MENSAL: Filtro = Data("DDTCOMPETENCIAREGISTRO");
const DIA: Filtro = Data("DDTDIAINDICE");
const VIGENCIA: Filtro = Vigencia("DDTINICIOVIGENCIA", "DDTFIMVIGENCIA");
const PERIODO: Filtro = Vigencia("DDTINICIO", "DDTFIM");
const TABELAS: &[(&str, &str, Filtro)] = &[
    (
        "salario_minimo",
        "TBSALARIOMINIMONACIONAL",
        Data("DDTCOMPETENCIA"),
    ),
    ("inss", "TBTABELAINSSSEGURADOEMPREGADO", MENSAL),
    ("inss_domestico", "TBTABELAINSSEMPREGADODOMESTICO", MENSAL),
    ("irpf", "TBTABELAIMPOSTORENDA", MENSAL),
    ("salario_familia", "TBTABELASALARIOFAMILIA", MENSAL),
    ("seguro_desemprego", "TBTABELASEGURODESEMPREGO", MENSAL),
    ("igpm", "TBIGPM", INDICE),
    ("inpc", "TBINPC", INDICE),
    ("ipc", "TBIPC", INDICE),
    ("ipca", "TBIPCA", INDICE),
    ("ipcae", "TBIPCAE", INDICE),
    ("ipcaetr", "TBIPCAETR", INDICE),
    ("tr", "TBTR", INDICE),
    ("jam", "TBJAM", DIA),
    ("juros_fazenda", "TBJUROSFAZENDAPUBLICA", PERIODO),
    ("juros_padrao", "TBJUROSPADRAO", PERIODO),
    ("selic_inss", "TBJUROSSELICINSS", Data("DDTCOMPETENCIA")),
    ("selic_irpf", "TBJUROSSELICIRPF", Data("DDTCOMPETENCIA")),
    ("taxa_legal", "TBJUROSTAXALEGAL", DIA),
    ("custas", "TBPARAMETROCUSTAS", VIGENCIA),
    ("selic_diaria", "TBSELICDIARIA", DIA),
    ("selic_fazenda", "TBSELICFAZENDA", INDICE),
    ("unica_jt_diaria", "TBTABELAUNICAJTDIARIA", DIA),
    ("unica_jt_mensal", "TBTABELAUNICAJTMENSAL", INDICE),
    ("tuacdt", "TBTUACDT", DIA),
    ("multa_inss", "TBTAXAMULTAINSS", PERIODO),
    ("verbas", "TBVERBA", Todos),
    ("bases_verbas", "TBVERBABASE", Todos),
    ("feriados_vigentes", "TBFERIADO", VIGENCIA),
    (
        "excecoes_feriados",
        "TBEXCECAOFERIADO",
        Data("DDTEXCECAOFERIADO"),
    ),
    ("vale_transporte", "TBVALETRANSPORTE", Todos),
    ("tarifas_transporte", "TBOCORRENCIAVALETRANSPORTE", VIGENCIA),
    ("categorias", "TBSALARIOCATEGORIA", Todos),
    (
        "salarios_categoria",
        "TBOCORRENCIASALARIOCATEGORIA",
        VIGENCIA,
    ),
];

fn extrair(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > MAX_ZIP {
        return Err("O pacote de tabelas excede 16 MiB.".into());
    }
    let mut arquivo =
        ZipArchive::new(Cursor::new(bytes)).map_err(|_| "ZIP de tabelas inválido.")?;
    if arquivo.len() != 1 {
        return Err("Esperado um único arquivo .sql no ZIP de tabelas.".into());
    }
    let entrada = arquivo
        .by_index(0)
        .map_err(|_| "Não foi possível ler o ZIP de tabelas.")?;
    if !entrada.is_file()
        || !entrada.name().to_ascii_lowercase().ends_with(".sql")
        || entrada.size() > MAX_SQL
    {
        return Err("Esperado arquivo .sql de até 64 MiB.".into());
    }
    let mut dados = Vec::new();
    entrada
        .take(MAX_SQL + 1)
        .read_to_end(&mut dados)
        .map_err(|_| "Conteúdo de tabelas corrompido.")?;
    if dados.len() as u64 > MAX_SQL {
        return Err("Tabelas descompactadas excedem 64 MiB.".into());
    }
    // O gerador do PJe-Calc usa ISO-8859-1, com mapeamento direto para Unicode.
    Ok(encoding_rs::mem::decode_latin1(&dados).into_owned())
}

fn identificador(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn decimal(s: &str) -> Result<String, String> {
    let abs = s.strip_prefix('-').unwrap_or(s);
    let (inteiro, fracao) = abs.split_once('.').unwrap_or((abs, ""));
    if abs.is_empty()
        || abs.ends_with('.')
        || abs.len() > 80
        || !inteiro
            .bytes()
            .chain(fracao.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err("Número inválido na tabela.".into());
    }
    Ok(if inteiro.is_empty() {
        format!("{}0.{fracao}", if s.starts_with('-') { "-" } else { "" })
    } else {
        s.to_owned()
    })
}

/// Consome um literal inteiro, inclusive vírgulas dentro de texto e to_date.
fn literal(s: &str) -> Result<(Value, &str), String> {
    let s = s.trim_start();
    if let Some(resto) = s.strip_prefix("to_date('") {
        let (data, fim) = resto
            .split_once("','mm/dd/yyyy hh24:mi')")
            .ok_or("Formato to_date inválido.")?;
        let data = NaiveDateTime::parse_from_str(data, "%m/%d/%Y %H:%M")
            .map_err(|_| "Data inválida na tabela.")?;
        let formato = if data.time() == chrono::NaiveTime::MIN {
            "%Y-%m-%d"
        } else {
            "%Y-%m-%dT%H:%M"
        };
        return Ok((Value::String(data.format(formato).to_string()), fim));
    }
    if let Some(mut resto) = s.strip_prefix('\'') {
        let mut texto = String::new();
        loop {
            let (parte, fim) = resto
                .split_once('\'')
                .ok_or("Texto sem fechamento na tabela.")?;
            texto.push_str(parte);
            if let Some(mais) = fim.strip_prefix('\'') {
                texto.push('\'');
                resto = mais;
            } else {
                return Ok((Value::String(texto), fim));
            }
        }
    }
    let (valor, resto) = s.split_at(s.find(',').unwrap_or(s.len()));
    let valor = valor.trim();
    Ok((
        if valor.eq_ignore_ascii_case("null") {
            Value::Null
        } else {
            Value::String(decimal(valor)?)
        },
        resto,
    ))
}

fn registro(corpo: &str) -> Result<Value, String> {
    let (colunas, mut dados) = corpo
        .split_once(") (")
        .ok_or("Registro sem colunas ou valores.")?;
    let mut obj = Map::new();
    for (i, campo) in colunas.split(',').enumerate() {
        let campo = campo.trim();
        if i >= 128 || !identificador(campo) || obj.contains_key(campo) {
            return Err("Colunas inválidas ou duplicadas na tabela.".into());
        }
        if i > 0 {
            dados = dados
                .trim_start()
                .strip_prefix(',')
                .ok_or("Faltam valores no registro.")?;
        }
        let (valor, resto) = literal(dados)?;
        if campo.starts_with("DDT")
            && !valor.is_null()
            && !dados.trim_start().starts_with("to_date('")
        {
            return Err("Campo de data com valor inválido.".into());
        }
        obj.insert(campo.into(), valor);
        dados = resto;
    }
    if !dados.trim().is_empty() {
        return Err("Valores excedentes no registro.".into());
    }
    Ok(Value::Object(obj))
}

fn incluir(r: &Value, filtro: Filtro, mes: &str) -> Result<bool, String> {
    let periodo = |campo: &str| {
        r[campo]
            .as_str()
            .and_then(|s| s.get(..7))
            .ok_or_else(|| format!("Data obrigatória em {campo}."))
    };
    match filtro {
        Data(campo) => Ok(periodo(campo)? == mes),
        Vigencia(inicio, fim) => Ok(periodo(inicio)? <= mes
            && match r.get(fim) {
                Some(Value::Null) => true,
                _ => periodo(fim)? >= mes,
            }),
        Todos => Ok(true),
    }
}

fn adicionar(lista: &mut Vec<Value>, v: Value) -> Result<(), String> {
    if lista.len() >= MAX_REGISTROS {
        return Err("Mais de 512 resultados. Selecione uma consulta mais específica.".into());
    }
    lista.push(v);
    Ok(())
}

/// Pacote de tabelas descompactado e indexado por seção em memória.
pub struct Pacote {
    tipo: String,
    sql: String,
    secoes: BTreeMap<String, Vec<(usize, usize)>>,
}

/// Feriado efetivo resolvido a partir de `TBFERIADO` + `TBEXCECAOFERIADO`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FeriadoEfetivo {
    pub data: String,
    pub nome: String,
    pub abrangencia: String,
    pub tipo: String,
}

impl Pacote {
    pub fn abrir(bytes: &[u8]) -> Result<Self, String> {
        let sql = extrair(bytes)?;
        let base = sql.as_ptr() as usize;
        let mut linhas = sql.lines().map(str::trim).filter(|s| !s.is_empty());
        let tipo = linhas
            .next()
            .filter(|s| matches!(*s, "OFFLINE" | "NACIONAL"))
            .ok_or("Cabeçalho de sincronização inválido.")?
            .to_owned();
        let mut secoes: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
        let mut secao: Option<&str> = None;
        for linha in linhas {
            if linha.len() > 16_384 {
                return Err("Linha da tabela excede 16 KiB.".into());
            }
            if let Some(tag) = linha.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
                if let Some(nome) = tag.strip_prefix('/') {
                    if secao.take() != Some(nome) {
                        return Err("Fechamento de seção inválido.".into());
                    }
                } else if secao.is_some()
                    || !tag.starts_with("TB")
                    || !identificador(tag)
                    || secoes.len() >= 128
                    || secoes.insert(tag.to_owned(), Vec::new()).is_some()
                {
                    return Err("Seção de tabela inválida ou repetida.".into());
                } else {
                    secao = Some(tag);
                }
                continue;
            }
            let atual = secao.ok_or("Registro fora de uma seção de tabela.")?;
            let corpo = linha
                .strip_prefix(atual)
                .and_then(|s| s.strip_prefix(" ("))
                .and_then(|s| s.strip_suffix(");"))
                .ok_or("Registro de tabela malformado.")?;
            let inicio = corpo.as_ptr() as usize - base;
            secoes
                .get_mut(atual)
                .ok_or("Seção ausente.")?
                .push((inicio, inicio + corpo.len()));
        }
        if secao.is_some() || secoes.is_empty() {
            return Err("Arquivo de tabelas incompleto.".into());
        }
        Ok(Self { tipo, sql, secoes })
    }

    pub fn consultar(
        &self,
        tabela: Option<&str>,
        competencia: Option<&str>,
    ) -> Result<Value, String> {
        let id = tabela.and_then(|t| t.strip_prefix("verba:"));
        if let Some(id) = id
            && (id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) || id.len() > 18)
        {
            return Err("Informe um identificador numérico após verba:".into());
        }
        let (tabela, filtro) = if let Some(nome) = tabela {
            let (_, tecnica, filtro) = TABELAS
                .iter()
                .find(|(apelido, tecnica, _)| {
                    if id.is_some() {
                        *tecnica == "TBVERBA"
                    } else {
                        nome.eq_ignore_ascii_case(apelido) || nome.eq_ignore_ascii_case(tecnica)
                    }
                })
                .ok_or("Tabela desconhecida. Consulte o catálogo sem informar tabela.")?;
            (Some(*tecnica), *filtro)
        } else {
            (None, Todos)
        };
        match (filtro, competencia) {
            (Todos, None) => {}
            (Todos, Some(_)) => {
                return Err("Esta consulta dispensa competência. Remova o parâmetro.".into());
            }
            (_, Some(mes))
                if mes.len() == 7
                    && mes.as_bytes()[4] == b'-'
                    && mes
                        .bytes()
                        .enumerate()
                        .all(|(i, b)| i == 4 || b.is_ascii_digit())
                    && NaiveDate::parse_from_str(&format!("{mes}-01"), "%Y-%m-%d").is_ok() => {}
            _ => return Err("Informe uma competência válida em AAAA-MM.".into()),
        }
        let Some(nome) = tabela else {
            let tabelas: Vec<_> = self
                .secoes
                .iter()
                .map(|(nome, itens)| {
                    let info = TABELAS.iter().find(|(_, tecnico, _)| tecnico == nome);
                    json!({"tabela":nome, "alias":info.map(|v| v.0), "registros":itens.len(),
                    "exige_competencia":info.map(|v| !matches!(v.2, Todos))})
                })
                .collect();
            return Ok(json!({"tipo":self.tipo,"tabelas":tabelas}));
        };
        let Some(faixas) = self.secoes.get(nome) else {
            return Err(format!("{nome} não consta neste pacote."));
        };
        let mut registros = Vec::new();
        let (mut bases, mut reflexos) = (Vec::new(), Vec::new());
        if let Some(id) = id
            && let Some(relacoes) = self.secoes.get("TBVERBABASE")
        {
            for &(ini, fim) in relacoes {
                let r = registro(&self.sql[ini..fim])?;
                if r["IIDVERBA"] == id {
                    adicionar(&mut bases, r["IIDVERBABASE"].clone())?;
                }
                if r["IIDVERBABASE"] == id {
                    adicionar(&mut reflexos, r["IIDVERBA"].clone())?;
                }
            }
        }
        let mes = competencia.unwrap_or_default();
        for &(ini, fim) in faixas {
            let r = registro(&self.sql[ini..fim])?;
            if !incluir(&r, filtro, mes)? {
                continue;
            }
            if nome == "TBVERBA" && id.is_none() {
                let rotulo = r["SNMCOMPLETOVERBA"]
                    .as_str()
                    .or_else(|| r["SNMVERBA"].as_str());
                adicionar(&mut registros, json!({"id":r["IIDVERBA"],"nome":rotulo}))?;
            } else if id.is_none_or(|id| r["IIDVERBA"] == id) {
                adicionar(&mut registros, r)?;
            }
        }
        match filtro {
            Data(c) | Vigencia(c, _) => registros.sort_by(|a, b| a[c].as_str().cmp(&b[c].as_str())),
            Todos if nome == "TBVERBA" && id.is_none() => {
                registros.sort_by_key(|r| r["id"].as_str().and_then(|s| s.parse::<u64>().ok()))
            }
            _ => (),
        }
        if id.is_some() && registros.len() != 1 {
            return Err("Identificador de verba ausente ou duplicado.".into());
        }
        let mut resposta = json!({"tipo":self.tipo,"tabela":nome, "competencia":competencia, "quantidade":registros.len(), "registros":registros});
        if id.is_some() {
            resposta["bases"] = Value::Array(bases);
            resposta["reflexos"] = Value::Array(reflexos);
        } else if nome == "TBFERIADO" {
            resposta["aviso"] = json!(
                "Feriados vigentes no mês. As datas efetivas dependem de abrangência, recorrência e exceções."
            );
        }
        Ok(resposta)
    }

    /// Extrai uma série ordenada (data ISO, valor decimal) em um intervalo inclusivo.
    pub(crate) fn serie(
        &self,
        tabela: &str,
        campo_data: &str,
        campo_valor: &str,
        inicio: &str,
        fim: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let Some(faixas) = self.secoes.get(tabela) else {
            return Err(format!("{tabela} não consta neste pacote."));
        };
        let mut saida = Vec::new();
        for &(ini, end) in faixas {
            let r = registro(&self.sql[ini..end])?;
            let data = r[campo_data]
                .as_str()
                .ok_or_else(|| format!("Data ausente em {campo_data} de {tabela}."))?;
            if data < inicio || data > fim {
                continue;
            }
            let valor = r[campo_valor]
                .as_str()
                .ok_or_else(|| format!("Valor ausente em {campo_valor} de {tabela}."))?;
            if saida.len() >= 25_000 {
                return Err("Série de índices excede 25.000 registros.".into());
            }
            saida.push((data.to_owned(), valor.to_owned()));
        }
        saida.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(saida)
    }

    /// Expande os feriados efetivos de `TBFERIADO` + `TBEXCECAOFERIADO` no intervalo `[inicio, fim]`.
    ///
    /// - Sempre inclui feriados nacionais fixos (`STPABRANGENCIA='F'`, `STPFERIADO='F'`) vigentes na data
    ///   e Sexta-Feira Santa (`IIDFERIADO='93'`, feriado nacional pela Lei 9.093/1995).
    /// - Inclui feriados estaduais (`'E'`) quando `uf` coincide com `SSGESTADO` e municipais (`'M'`)
    ///   quando `municipio_id` coincide com `ICDMUNICIPIO` no pacote carregado.
    /// - Pontos facultativos móveis (`STPFERIADO='P'`, como Carnaval e Corpus Christi) só entram quando
    ///   `incluir_pontos_facultativos` for verdadeiro.
    pub fn feriados_periodo(
        &self,
        inicio: NaiveDate,
        fim: NaiveDate,
        uf: Option<&str>,
        municipio_id: Option<u32>,
        incluir_pontos_facultativos: bool,
    ) -> Result<Vec<FeriadoEfetivo>, String> {
        if fim < inicio {
            return Ok(Vec::new());
        }
        let Some(fer_rows) = self.secoes.get("TBFERIADO") else {
            return Ok(Vec::new());
        };
        let uf_norm = uf.map(|u| u.trim().to_ascii_uppercase());
        let mun_str = municipio_id.map(|m| m.to_string());

        // Mapa id_feriado -> datas de exceção/ocorrência móvel em TBEXCECAOFERIADO
        let mut excecoes: BTreeMap<String, Vec<NaiveDate>> = BTreeMap::new();
        if let Some(exc_rows) = self.secoes.get("TBEXCECAOFERIADO") {
            for &(ini, end) in exc_rows {
                let r = registro(&self.sql[ini..end])?;
                if let (Some(id), Some(dt_s)) =
                    (r["IIDFERIADO"].as_str(), r["DDTEXCECAOFERIADO"].as_str())
                    && let Ok(dt) = NaiveDate::parse_from_str(dt_s, "%Y-%m-%d")
                    && dt >= inicio
                    && dt <= fim
                {
                    excecoes.entry(id.to_owned()).or_default().push(dt);
                }
            }
        }

        let mut por_data: BTreeMap<NaiveDate, FeriadoEfetivo> = BTreeMap::new();
        for &(ini, end) in fer_rows {
            let r = registro(&self.sql[ini..end])?;
            let id = r["IIDFERIADO"].as_str().unwrap_or("");
            let abrang = r["STPABRANGENCIA"].as_str().unwrap_or("");
            let tipo = r["STPFERIADO"].as_str().unwrap_or("");
            let movel = r["SFLFERIADOMOVEL"].as_str() == Some("S");
            let nome = r["SNMFERIADO"].as_str().unwrap_or("Feriado").trim();

            let escopo_ok = match abrang {
                "F" => true,
                "E" => uf_norm.as_deref().is_some_and(|u| {
                    r["SSGESTADO"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(u))
                }),
                "M" => mun_str
                    .as_deref()
                    .is_some_and(|m| r["ICDMUNICIPIO"].as_str() == Some(m)),
                _ => false,
            };
            if !escopo_ok {
                continue;
            }
            let tipo_ok = match tipo {
                "F" => true,
                "P" => id == "93" || incluir_pontos_facultativos,
                _ => false,
            };
            if !tipo_ok {
                continue;
            }

            let vig_ini = r["DDTINICIOVIGENCIA"]
                .as_str()
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
            let vig_fim = r["DDTFIMVIGENCIA"]
                .as_str()
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
            let vigente =
                |d: NaiveDate| vig_ini.is_none_or(|v| d >= v) && vig_fim.is_none_or(|v| d <= v);

            let mut datas_hit = Vec::new();
            if movel {
                if let Some(lista) = excecoes.get(id) {
                    for &d in lista {
                        if vigente(d) {
                            datas_hit.push(d);
                        }
                    }
                }
            } else if let Some(ref_dt) = r["DDTFERIADO"]
                .as_str()
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            {
                for ano in inicio.year()..=fim.year() {
                    if let Some(d) = NaiveDate::from_ymd_opt(ano, ref_dt.month(), ref_dt.day())
                        && d >= inicio
                        && d <= fim
                        && vigente(d)
                    {
                        datas_hit.push(d);
                    }
                }
            }

            let abrang_lbl = match abrang {
                "F" => "nacional",
                "E" => "estadual",
                "M" => "municipal",
                _ => "outro",
            };
            let tipo_lbl = if tipo == "F" || id == "93" {
                "feriado"
            } else {
                "ponto_facultativo"
            };
            for d in datas_hit {
                por_data.entry(d).or_insert_with(|| FeriadoEfetivo {
                    data: d.to_string(),
                    nome: nome.to_owned(),
                    abrangencia: abrang_lbl.to_owned(),
                    tipo: tipo_lbl.to_owned(),
                });
            }
        }
        Ok(por_data.into_values().collect())
    }
}

/// Sem tabela, lista o catálogo. Para séries no tempo, usa competência AAAA-MM.
/// `verba:16`, por exemplo, devolve o modelo de verba e suas relações.
pub fn consultar(
    bytes: &[u8],
    tabela: Option<&str>,
    competencia: Option<&str>,
) -> Result<Value, String> {
    Pacote::abrir(bytes)?.consultar(tabela, competencia)
}

/// (limite superior ou vazio, alíquota percentual, dedução). Tetos e redutores
/// ficam no registro de origem e devem ser aplicados pelo chamador.
pub fn faixas_do_registro(
    registro: &Value,
    tabela: &str,
) -> Result<Vec<(String, String, String)>, String> {
    let fiscal = match tabela {
        "irpf" | "TBTABELAIMPOSTORENDA" => true,
        "inss"
        | "inss_domestico"
        | "TBTABELAINSSSEGURADOEMPREGADO"
        | "TBTABELAINSSEMPREGADODOMESTICO" => false,
        _ => return Err("Esperada tabela de INSS ou IRPF.".into()),
    };
    let mut faixas = Vec::new();
    let mut fechou = false;
    let mut anterior = Decimal::ZERO;
    for (i, ordem) in ["UM", "DOIS", "TRES", "QUATRO", "CINCO"]
        .into_iter()
        .enumerate()
    {
        let campo = |nome: &str| &registro[format!("RVL{nome}FAIXA{ordem}")];
        if campo("ALIQUOTA").is_null() {
            if !campo("INICIAL").is_null()
                || !campo("FINAL").is_null()
                || (fiscal && !campo("DEDUCAO").is_null())
            {
                return Err("Faixa sem alíquota.".into());
            }
            continue;
        }
        let ler = |nome: &str| -> Result<(&str, Decimal), String> {
            let s = campo(nome).as_str().ok_or("Faixa incompleta.")?;
            let d = Decimal::from_str_exact(&decimal(s)?)
                .map_err(|_| "Valor de faixa fora de precisão.")?;
            if d.is_sign_negative() {
                return Err("Valor de faixa negativo.".into());
            }
            Ok((s, d))
        };
        let (aliquota, taxa) = ler("ALIQUOTA")?;
        let (_, inicial) = ler("INICIAL")?;
        if fechou
            || i != faixas.len()
            || registro.get(format!("RVLFINALFAIXA{ordem}")).is_none()
            || taxa > Decimal::from(100)
            || (faixas.is_empty() && !inicial.is_zero())
            || (!faixas.is_empty()
                && inicial != anterior
                && inicial.checked_sub(anterior) != Some(Decimal::new(1, 2)))
        {
            return Err("Faixas inconsistentes, descontínuas ou fora de ordem.".into());
        }
        let limite = if campo("FINAL").is_null() {
            fechou = true;
            ""
        } else {
            let (s, valor) = ler("FINAL")?;
            if valor < inicial || valor <= anterior {
                return Err("Limites inválidos na tabela.".into());
            }
            anterior = valor;
            s
        };
        let deducao = if fiscal { ler("DEDUCAO")?.0 } else { "0" };
        faixas.push((limite.into(), aliquota.into(), deducao.into()));
    }
    if !fechou {
        return Err("Tabela sem faixa final aberta.".into());
    }
    Ok(faixas)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn pacote(sql: &str) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("EXEMPLO.sql", SimpleFileOptions::default())
            .unwrap();
        let latin1: Vec<_> = sql.chars().map(|c| u8::try_from(c).unwrap()).collect();
        zip.write_all(&latin1).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn catalogo_e_modelo_trt8_de_11_12_2026() {
        let bytes = include_bytes!("../dados/trt8-20261211.idc");
        let c = consultar(bytes, None, None).unwrap();
        let tabelas = c["tabelas"].as_array().unwrap();
        assert_eq!(tabelas.len(), 34);
        assert_eq!(
            tabelas
                .iter()
                .map(|t| t["registros"].as_u64().unwrap())
                .sum::<u64>(),
            70_796
        );
        assert!(tabelas.iter().all(|t| t["alias"].is_string()));
        let r = consultar(bytes, Some("verba:16"), None).unwrap();
        assert_eq!(r["registros"][0]["RVLMULTIPLICADOR"], "1.5");
        assert_eq!(r["registros"][0]["SNMVERBA"], "HORAS EXTRAS 50%");
        assert_eq!(r["reflexos"], json!(["28", "30", "36", "42", "94"]));
    }

    #[test]
    fn catalogo_data_brasileira_e_precisao() {
        let dados = pacote(
            "OFFLINE\r\n<TBIPCAE>\r\n\
            TBIPCAE (DDTCOMPETENCIAINDICE,RVLINDICE) (to_date('03/01/2024 00:00','mm/dd/yyyy hh24:mi'),-.002500000000000000000001);\n\
            TBIPCAE (DDTCOMPETENCIAINDICE,RVLINDICE) (to_date('01/03/2024 00:00','mm/dd/yyyy hh24:mi'),.3);\n\
            </TBIPCAE>\n<TBVALETRANSPORTE>\n</TBVALETRANSPORTE>",
        );
        let c = consultar(&dados, None, None).unwrap();
        assert_eq!(c["tabelas"][0]["registros"], 2);
        assert_eq!(c["tabelas"][1]["registros"], 0);
        let r = consultar(&dados, Some("ipcae"), Some("2024-03")).unwrap();
        assert_eq!(r["quantidade"], 1);
        assert_eq!(r["registros"][0]["DDTCOMPETENCIAINDICE"], "2024-03-01");
        assert_eq!(
            r["registros"][0]["RVLINDICE"],
            "-0.002500000000000000000001"
        );
        assert_eq!(
            consultar(&dados, Some("TBIPCAE"), Some("2024-06")).unwrap()["quantidade"],
            0
        );
        for comp in [None, Some("2024-13"), Some("2024-2"), Some("2024/02")] {
            assert!(consultar(&dados, Some("ipcae"), comp).is_err());
        }
    }

    #[test]
    fn verba_preserva_texto_e_vinculos() {
        let dados = pacote(
            "NACIONAL\n<TBVERBA>\n\
            TBVERBA (IIDVERBA,SNMVERBA,RVLMULTIPLICADOR) (16,'ADICIONAL, D''ÁGUA',1.5);\n\
            </TBVERBA>\n<TBVERBABASE>\n\
            TBVERBABASE (IIDVERBA,IIDVERBABASE) (28,16);\n\
            TBVERBABASE (IIDVERBA,IIDVERBABASE) (16,4);\n</TBVERBABASE>",
        );
        let r = consultar(&dados, Some("verba:16"), None).unwrap();
        assert_eq!(r["bases"], json!(["4"]));
        assert_eq!(r["reflexos"], json!(["28"]));
        assert_eq!(r["registros"][0]["SNMVERBA"], "ADICIONAL, D'ÁGUA");
        assert_eq!(
            consultar(&dados, Some("verbas"), None).unwrap()["registros"][0]["id"],
            "16"
        );
        assert!(consultar(&dados, Some("verba:99"), None).is_err());
        assert!(consultar(&dados, Some("verba:16"), Some("2024-02")).is_err());
    }

    #[test]
    fn vigencias_inclusivas_e_nulas() {
        let dados = pacote(
            "OFFLINE\n<TBJUROSPADRAO>\n\
            TBJUROSPADRAO (DDTINICIO,DDTFIM,RVLTAXA) (to_date('02/15/2024 00:00','mm/dd/yyyy hh24:mi'),Null,.75);\n\
            TBJUROSPADRAO (DDTINICIO,DDTFIM,RVLTAXA) (to_date('01/01/2024 00:00','mm/dd/yyyy hh24:mi'),to_date('02/14/2024 00:00','mm/dd/yyyy hh24:mi'),1);\n\
            </TBJUROSPADRAO>",
        );
        let r = consultar(&dados, Some("juros_padrao"), Some("2024-02")).unwrap();
        assert_eq!(r["quantidade"], 2);
        assert_eq!(r["registros"][0]["RVLTAXA"], "1");
        let r = consultar(&dados, Some("juros_padrao"), Some("2024-03")).unwrap();
        assert_eq!(r["quantidade"], 1);
        assert_eq!(r["registros"][0]["RVLTAXA"], "0.75");
        assert!(r["registros"][0]["DDTFIM"].is_null());
    }

    #[test]
    fn recusa_pacotes_invalidos_e_expressao_sql() {
        assert!(consultar(b"texto puro", None, None).is_err());
        for s in [
            "DESCONHECIDO\n<TBVERBA>\n</TBVERBA>",
            "NACIONAL\n<TBVERBA>\n</TBOUTRA>",
            "NACIONAL\n<TBVERBA>",
            "NACIONAL\n<TBVERBA>\n TBVERBA (IIDVERBA) (SELECT 1);\n</TBVERBA>",
            "NACIONAL\n<TBVERBA>\n TBVERBA (IIDVERBA,NOME) (1);\n</TBVERBA>",
            "NACIONAL\n<TBVERBA>\n TBVERBA (IIDVERBA,IIDVERBA) (1,2);\n</TBVERBA>",
            "NACIONAL\n<TBVERBA>\n TBVERBA (IIDVERBA) (1); DELETE FROM TESTE;\n</TBVERBA>",
        ] {
            assert!(consultar(&pacote(s), Some("verbas"), None).is_err(), "{s}");
        }
        let s = format!(
            "OFFLINE\n<TBVERBA>\n{}</TBVERBA>",
            " TBVERBA (IIDVERBA) (1);\n".repeat(MAX_REGISTROS + 1)
        );
        assert!(consultar(&pacote(&s), Some("verbas"), None).is_err());
    }

    #[test]
    fn faixas_e_validacao_de_continuidade() {
        let mut r = json!({
            "RVLINICIALFAIXAUM":"0", "RVLFINALFAIXAUM":"1000", "RVLALIQUOTAFAIXAUM":"0", "RVLDEDUCAOFAIXAUM":"0",
            "RVLINICIALFAIXADOIS":"1000.01", "RVLFINALFAIXADOIS":null, "RVLALIQUOTAFAIXADOIS":"10", "RVLDEDUCAOFAIXADOIS":"100"
        });
        let f = faixas_do_registro(&r, "irpf").unwrap();
        assert_eq!(f[1], ("".into(), "10".into(), "100".into()));
        assert_eq!(faixas_do_registro(&r, "inss").unwrap()[1].2, "0");
        r["RVLINICIALFAIXADOIS"] = json!("1001");
        assert!(faixas_do_registro(&r, "irpf").is_err());
        r["RVLINICIALFAIXADOIS"] = json!("1000.01");
        r["RVLALIQUOTAFAIXADOIS"] = json!("120");
        assert!(faixas_do_registro(&r, "inss").is_err());
    }

    #[test]
    fn expande_feriados_oficiais_e_vigencia_da_consciencia_negra() {
        let p = Pacote::abrir(include_bytes!("../dados/trt8-20261211.idc")).unwrap();
        let d_ini = NaiveDate::from_ymd_opt(2023, 1, 1).unwrap();
        let d_fim = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let lista = p
            .feriados_periodo(d_ini, d_fim, Some("RS"), Some(8801), false)
            .unwrap();
        let datas: std::collections::BTreeSet<&str> =
            lista.iter().map(|f| f.data.as_str()).collect();
        // Feriados fixos + Sexta-Feira Santa móvel
        assert!(datas.contains("2025-01-01"));
        assert!(datas.contains("2025-04-18"));
        assert!(datas.contains("2026-04-03"));
        // Lei 14.759/2023 (Consciência Negra): vigência em 22/12/2023 -> não entra em 2023, entra em 2024+
        assert!(!datas.contains("2023-11-20"));
        assert!(datas.contains("2024-11-20"));
        assert!(datas.contains("2025-11-20"));
        // Carnaval só entra se incluir_pontos_facultativos = true
        assert!(!datas.contains("2026-02-17"));
        let com_fac = p
            .feriados_periodo(d_ini, d_fim, Some("RS"), Some(8801), true)
            .unwrap();
        assert!(com_fac.iter().any(|f| f.data == "2026-02-17"));
    }
}
