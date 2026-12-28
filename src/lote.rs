//! Execução encadeada (pipeline) de operações do calculo-rs com referências entre etapas.
//! Exemplo de referência: "$ind.fatores.2026-01" resolve o campo do resultado da etapa "ind".
use crate::{api::Contexto, motor::Resultado};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const MAX_ETAPAS: usize = 32;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lote {
    /// Nome opcional do fluxo de automação.
    pub nome: Option<String>,
    /// Lista ordenada de até 32 etapas. Strings no formato "$id.campo.subcampo" resolvem saídas anteriores.
    pub etapas: Vec<Etapa>,
    /// Se verdadeiro, retorna apenas o resumo e a saída da última etapa (economiza tokens).
    #[serde(default)]
    pub somente_final: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Etapa {
    /// Identificador curto único (letras, dígitos, _ ou -), usado em referências "$id.campo".
    pub id: String,
    /// Nome da operação a executar (qualquer operação exceto "lote").
    pub operacao: String,
    /// Objeto JSON de entrada da operação; pode conter referências "$etapa.caminho".
    pub entrada: Value,
}

fn id_valido(s: &str) -> bool {
    (1..=40).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn buscar_caminho<'a>(valor: &'a Value, partes: &[&str]) -> Option<&'a Value> {
    let mut atual = valor;
    for parte in partes {
        match atual {
            Value::Object(m) => atual = m.get(*parte)?,
            Value::Array(arr) => {
                let idx: usize = parte.parse().ok()?;
                atual = arr.get(idx)?;
            }
            _ => return None,
        }
    }
    Some(atual)
}

fn resolver(valor: &Value, saidas: &BTreeMap<String, Value>) -> Resultado<Value> {
    match valor {
        Value::String(s) if s.starts_with('$') && s.len() > 1 => {
            let caminho = &s[1..];
            let mut partes = caminho.split('.');
            let etapa = partes.next().ok_or("Referência vazia")?;
            let resto: Vec<&str> = partes.collect();
            let origem = saidas
                .get(etapa)
                .ok_or_else(|| format!("Referência '{s}': etapa '{etapa}' ainda não executada"))?;
            if resto.is_empty() {
                return Ok(origem.clone());
            }
            let alvo = buscar_caminho(origem, &resto).ok_or_else(|| {
                format!("Referência '{s}': caminho não encontrado na etapa '{etapa}'")
            })?;
            Ok(alvo.clone())
        }
        Value::Array(arr) => {
            let mut novo = Vec::with_capacity(arr.len());
            for item in arr {
                novo.push(resolver(item, saidas)?);
            }
            Ok(Value::Array(novo))
        }
        Value::Object(map) => {
            let mut novo = Map::with_capacity(map.len());
            for (k, v) in map {
                novo.insert(k.clone(), resolver(v, saidas)?);
            }
            Ok(Value::Object(novo))
        }
        _ => Ok(valor.clone()),
    }
}

pub fn executar(ctx: &Contexto, lote: &Lote) -> Resultado<Value> {
    if lote.etapas.is_empty() || lote.etapas.len() > MAX_ETAPAS {
        return Err(format!("etapas: informe de 1 a {MAX_ETAPAS} etapas"));
    }
    let mut saidas: BTreeMap<String, Value> = BTreeMap::new();
    let mut log = Vec::with_capacity(lote.etapas.len());

    for (i, etapa) in lote.etapas.iter().enumerate() {
        if !id_valido(&etapa.id) {
            return Err(format!(
                "etapas[{i}].id: use de 1 a 40 caracteres alfanuméricos, _ ou -"
            ));
        }
        if saidas.contains_key(&etapa.id) {
            return Err(format!(
                "etapas[{i}].id: identificador '{}' duplicado",
                etapa.id
            ));
        }
        if etapa.operacao == "lote" {
            return Err(format!("etapas[{i}]: lote aninhado não é permitido"));
        }
        if !ctx.lista().any(|f| f.nome == etapa.operacao) {
            return Err(format!(
                "etapas[{i}]: operação '{}' indisponível",
                etapa.operacao
            ));
        }
        let entrada = resolver(&etapa.entrada, &saidas)
            .map_err(|e| format!("etapas[{i}] ({}): {e}", etapa.id))?;
        let resultado = ctx
            .executar(&etapa.operacao, entrada)
            .map_err(|e| format!("etapas[{i}] ({} / {}): {e}", etapa.id, etapa.operacao))?;
        log.push(json!({"id": etapa.id, "operacao": etapa.operacao, "ok": true}));
        saidas.insert(etapa.id.clone(), resultado);
    }

    let ultimo_id = &lote.etapas.last().unwrap().id;
    let final_val = saidas.get(ultimo_id).cloned().unwrap_or(Value::Null);
    let mut resposta = json!({
        "nome": lote.nome,
        "quantidade_etapas": lote.etapas.len(),
        "ordem": log,
        "resultado_final": final_val,
    });
    if !lote.somente_final {
        resposta["etapas"] = json!(saidas);
    }
    Ok(resposta)
}
