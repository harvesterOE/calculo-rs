//! Subconjunto MCP via stdio. Cada linha é uma mensagem JSON-RPC UTF-8.
use crate::api::{Contexto, MAX_JSON, VERSAO};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};

const VERSOES: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn erro(id: &Value, codigo: i32, mensagem: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":codigo,"message":mensagem}})
}

fn atender(ctx: &Contexto, msg: Value, versao: &mut Option<&'static str>) -> Option<Value> {
    let id = &msg["id"];
    if msg["jsonrpc"] != "2.0"
        || !msg["method"].is_string()
        || (msg.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64()))
    {
        return Some(erro(&Value::Null, -32600, "Requisição JSON-RPC inválida"));
    }
    msg.get("id")?;
    let p = &msg["params"];
    let metodo = msg["method"].as_str()?;
    let resultado = match metodo {
        "ping" => json!({}),
        "initialize" => {
            let Some(cliente) = p["protocolVersion"].as_str() else {
                return Some(erro(id, -32602, "Falta protocolVersion"));
            };
            let v = VERSOES
                .iter()
                .copied()
                .find(|v| *v == cliente)
                .unwrap_or(VERSOES[0]);
            *versao = Some(v);
            json!({"protocolVersion":v,"capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"calculo-rs","version":VERSAO},
                "instructions":"Simulador independente. Comece com ajuda. Use decimais como texto e confirme campos e limites. Não forneça identificadores pessoais. As tabelas são locais."})
        }
        _ if versao.is_none() => return Some(erro(id, -32002, "Inicialize o servidor primeiro")),
        "tools/list" => json!({"tools":ctx.lista().map(|o|o.mcp()).collect::<Vec<_>>()}),
        "tools/call" => {
            let Some(nome) = p["name"].as_str() else {
                return Some(erro(id, -32602, "Informe name"));
            };
            if !ctx.lista().any(|o| o.nome == nome) {
                return Some(erro(id, -32602, "Ferramenta indisponível"));
            }
            let args = p.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let resposta = ctx.executar(nome, args).and_then(|v| {
                let texto = v.to_string();
                if texto.len() > 512 * 1024 {
                    return Err(
                        "Resposta acima de 512 KiB. Use resumo=true, paginação ou um lote menor."
                            .into(),
                    );
                }
                Ok((texto, v))
            });
            match resposta {
                Ok((texto, v)) => {
                    let mut saida =
                        json!({"content":[{"type":"text","text":texto}],"isError":false});
                    if matches!(*versao, Some("2025-11-25" | "2025-06-18")) {
                        saida["structuredContent"] = v;
                    }
                    saida
                }
                Err(e) => json!({"isError":true,"content":[{"type":"text","text":e}]}),
            }
        }
        _ => return Some(erro(id, -32601, "Método desconhecido")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":resultado}))
}

pub fn servir(ctx: &Contexto, mut entrada: impl BufRead, mut saida: impl Write) -> io::Result<()> {
    let mut versao = None;
    let mut linha = Vec::new();
    loop {
        linha.clear();
        let n = entrada
            .by_ref()
            .take(MAX_JSON + 1)
            .read_until(b'\n', &mut linha)?;
        if n == 0 {
            break;
        }
        let resposta = if n as u64 > MAX_JSON {
            if !linha.ends_with(b"\n") {
                entrada.skip_until(b'\n')?;
            }
            Some(erro(&Value::Null, -32600, "Mensagem acima de 4 MiB"))
        } else if linha.iter().all(u8::is_ascii_whitespace) {
            continue;
        } else {
            match serde_json::from_slice(&linha) {
                Ok(msg) => atender(ctx, msg, &mut versao),
                Err(_) => Some(erro(&Value::Null, -32700, "JSON inválido")),
            }
        };
        if let Some(r) = resposta {
            serde_json::to_writer(&mut saida, &r)?;
            saida.write_all(b"\n")?;
            saida.flush()?;
        }
    }
    Ok(())
}
