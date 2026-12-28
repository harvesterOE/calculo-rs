use crate::motor::{Resultado, calcular_devido, decimal, reais};
use bigdecimal::BigDecimal;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsultaPjc {
    /// Nome do arquivo .pjc. No MCP precisa estar diretamente na pasta liberada pelo operador.
    pub arquivo: String,
    /// Número da verba a detalhar (começa em 1). Sem ele, retorna o catálogo de verbas.
    pub verba: Option<usize>,
    /// Quantos itens ignorar antes da página (padrão 0).
    #[serde(default)]
    pub inicio: usize,
    /// Tamanho da página, de 1 a 200. Padrão 40.
    pub limite: Option<usize>,
}

fn conferir(o: &Value) -> Resultado<(BigDecimal, BigDecimal)> {
    if o["valor"] != "CALCULADO" {
        return Err("Valor informado ou sem modalidade calculada explícita".into());
    }
    let campo = |nome: &str| {
        o[nome]
            .as_str()
            .ok_or_else(|| format!("Campo ausente: {nome}"))
    };
    let original = decimal(campo("devido")?, "devido")?;
    let novo = calcular_devido(
        &decimal(campo("base")?, "base")?,
        campo("divisor")?,
        campo("multiplicador")?,
        campo("quantidade")?,
        o["dobra"].as_bool().unwrap_or(false),
    )?;
    Ok((original, novo))
}

pub fn consultar(bytes: &[u8], op: &ConsultaPjc, auditar: bool) -> Resultado<Value> {
    let limite = op.limite.unwrap_or(40);
    if !(1..=200).contains(&limite) {
        return Err("limite: use de 1 a 200".into());
    }
    let mut r = crate::pjc::inspecionar(bytes)?;
    let mut verbas = r["verbas"].take();
    let vs = verbas.as_array_mut().ok_or("Verbas inválidas")?;
    if let Some(n) = op.verba
        && (n == 0 || n > vs.len())
    {
        return Err("Número de verba inexistente".into());
    }
    let mut itens = Vec::new();
    let mut conferidas = 0;
    let mut ignoradas = 0;
    let mut divergentes = 0;
    for v in vs {
        if op.verba.is_some_and(|n| v["numero"] != n) {
            continue;
        }
        let mut ocorrencias = v
            .as_object_mut()
            .and_then(|obj| obj.remove("ocorrencias"))
            .ok_or("Ocorrências ausentes")?;
        if !auditar {
            if op.verba.is_none() {
                itens.push(v.take())
            } else {
                r["verba"] = v.take();
                itens = std::mem::take(ocorrencias.as_array_mut().ok_or("Ocorrências inválidas")?);
            }
            continue;
        }
        for (i, o) in ocorrencias
            .as_array()
            .ok_or("Ocorrências inválidas")?
            .iter()
            .enumerate()
        {
            let mut item =
                json!({"verba":v["numero"],"ocorrencia":i+1,"data_inicial":o["data_inicial"]});
            match conferir(o) {
                Ok((antes, depois)) => {
                    conferidas += 1;
                    if antes == depois {
                        continue;
                    }
                    divergentes += 1;
                    item["registrado"] = json!(reais(&antes));
                    item["recalculado"] = json!(reais(&depois));
                    item["desvio"] = json!(reais(&(&depois - &antes)));
                    item["situacao"] = json!("divergente");
                }
                Err(e) => {
                    ignoradas += 1;
                    item["situacao"] = json!("nao_verificada");
                    item["motivo"] = json!(e)
                }
            }
            itens.push(item);
        }
    }
    if auditar {
        r["auditoria"] = json!({"conferidas":conferidas,"divergentes":divergentes,"nao_verificadas":ignoradas,
            "verba_filtrada":op.verba,"escopo":"Compara o devido com os fatores gravados, inclusive em ocorrências inativas. Não valida origem das bases, incidências ou liquidação."});
    }
    let n = itens.len();
    let proxima = op.inicio.saturating_add(limite);
    r["pagina"] =
        json!({"inicio":op.inicio,"total":n,"proximo_inicio":(proxima<n).then_some(proxima)});
    let nome = if auditar {
        "achados"
    } else if op.verba.is_some() {
        "ocorrencias"
    } else {
        "verbas"
    };
    r[nome] = Value::Array(itens.into_iter().skip(op.inicio).take(limite).collect());
    Ok(r)
}
