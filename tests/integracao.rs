use calculo_rs::{
    api::{Contexto, FERRAMENTAS},
    auditoria, mcp,
};
use serde_json::{Value, json};
use std::{io::Cursor, path::Path, process::Command};

fn local() -> Contexto {
    Contexto::novo(
        true,
        Some(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("exemplos")
                .as_path(),
        ),
        None,
    )
    .unwrap()
}

#[test]
fn exemplos_sao_consistentes_com_a_api() {
    let ctx = local();
    for f in FERRAMENTAS {
        let esquema = f.esquema();
        assert_eq!(esquema["type"], "object");
        let r = ctx
            .executar(f.nome, f.exemplo())
            .unwrap_or_else(|e| panic!("{}: {e}", f.nome));
        match f.nome {
            "horas_extras" => assert_eq!(r["quantidade_ocorrencias"], 4),
            "jornada" => {
                assert_eq!(r["totais"]["dias_trabalhados"], 21);
                assert_eq!(r["totais"]["horas_extras_50"], "42");
                assert_eq!(r["totais"]["horas_intrajornada_indenizatoria"], "10.5");
            }
            "calcular" => {
                assert_eq!(r["ocorrencias"][1]["devido"], "26.92");
                assert_eq!(r["principal"]["diferenca"], "236.92");
                assert_eq!(r["fgts"]["diferenca"], "13.35");
            }
            "tabelas" => assert_eq!(r["registros"][0]["IIDVERBA"], "16"),
            "indices" => {
                assert_eq!(r["quantidade_registros"], 6);
                assert_eq!(r["fatores"]["2026-06"], "1");
                assert!(
                    r["juros_percentuais"]["2026-01"]
                        .as_str()
                        .unwrap()
                        .parse::<f64>()
                        .unwrap()
                        > 0.0
                );
            }
            "encargos" => {
                assert_eq!(r["irpf"]["modo"], "mensal");
                assert_eq!(r["irpf"]["devido"], "385.11");
            }
            "beneficios" => assert_eq!(r["total"], "135.08"),
            "fechamento" => {
                assert_eq!(r["fgts"]["multa_fgts"], "320.00");
                assert_eq!(r["honorarios"]["devido_reclamado"], "1052.00");
                assert_eq!(r["custas"]["devido"], "222.40");
                assert_eq!(r["resumo"]["total_reclamado"], "14394.40");
            }
            "atualizar" => {
                assert_eq!(r["resumo"]["total_ja_pago"], "5220.00");
                assert_eq!(r["resumo"]["quitado"], false);
                assert_eq!(r["extrato"].as_array().unwrap().len(), 3);
            }
            "comparar_pjc" => {
                assert_eq!(r["resumo"]["verbas_identicas"], 1);
                assert_eq!(r["resumo"]["delta_total"], "0.00");
            }
            "conformidade" => {
                assert_eq!(r["resumo"]["diagnostico_cenario"]["nao_conformes"], 0);
                assert!(r["verbetes"].as_array().unwrap().len() >= 20);
            }
            "lote" => {
                assert_eq!(r["quantidade_etapas"], 4);
                assert!(r["resultado_final"]["resumo"]["total_reclamado"].is_string());
            }
            "exportar_pjc" => {
                assert_eq!(r["formato"], "PJC");
                assert_eq!(r["resumo"]["quantidade_verbas"], 3);
                assert!(
                    r["xml"]
                        .as_str()
                        .unwrap()
                        .starts_with("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><Calculo>")
                );
            }
            "falencia_rj" => {
                assert_eq!(r["tipo"], "recuperacao_judicial");
                assert_eq!(r["data_evento"], "2026-06-15");
                assert!(r["sem_limitacao"]["total_principal_e_fgts"].is_string());
                assert!(r["limitado"]["total_principal_e_fgts"].is_string());
                assert!(r["diferenca_limitacao"]["total_geral"].is_string());
            }
            "exportar_pdf" => {
                assert_eq!(r["formato"], "PDF");
                assert!(r["paginas"].as_u64().unwrap() >= 1);
                assert!(r["bytes"].as_u64().unwrap() > 1500);
                assert!(
                    r["pdf_base64"]
                        .as_str()
                        .unwrap()
                        .starts_with("JVBERi0xLjQK")
                );
            }
            "importar_calculo" => {
                assert_eq!(r["formato_origem"], "pjc");
                assert_eq!(r["quantidade_verbas"], 1);
                assert_eq!(r["projeto"]["verbas"][0]["titulo"], "HORAS EXTRAS 50%");
            }
            "periodos" => assert_eq!(r["aviso_previo"]["dias"], 30),
            "inspecionar_pjc" => assert_eq!(r["ocorrencias"][0]["diferenca"], "140.00"),
            "auditar_pjc" => assert_eq!(r["auditoria"]["conferidas"], 1),
            "ajuda" => assert!(r["exemplo"].is_object()),
            _ => panic!("Exemplo sem teste"),
        }
    }
}
#[test]
fn sem_pasta_nao_expoe_arquivos_e_rejeita_escape() {
    let sem = Contexto::novo(true, None, None).unwrap();
    assert!(!sem.lista().any(|t| matches!(
        t.nome,
        "inspecionar_pjc" | "auditar_pjc" | "importar_calculo" | "comparar_pjc"
    )));
    assert!(
        sem.executar("importar_calculo", json!({"arquivo":"amostra.pjc"}))
            .is_err()
    );
    assert!(
        sem.executar(
            "comparar_pjc",
            json!({"arquivo_a":"amostra.pjc","arquivo_b":"amostra.pjc"})
        )
        .is_err()
    );
    assert!(
        sem.executar("inspecionar_pjc", json!({"arquivo":"amostra.pjc"}))
            .is_err()
    );
    let ctx = local();
    for nome in [
        "../amostra.pjc",
        r"..\amostra.pjc",
        "C:amostra.pjc",
        "amostra.xml",
        "a:amostra.pjc",
        "/amostra.pjc",
    ] {
        assert!(
            ctx.executar("inspecionar_pjc", json!({"arquivo":nome}))
                .is_err()
        );
    }
}
#[test]
fn auditoria_distingue_desvio_e_ausencia_de_calculo() {
    let original = include_str!("../exemplos/amostra.pjc");
    let p = serde_json::from_value(json!({"arquivo":"a.pjc"})).unwrap();
    let alterado = original.replace(">150.00<", ">150.01<");
    let v = auditoria::consultar(alterado.as_bytes(), &p, true).unwrap();
    assert_eq!(v["auditoria"]["divergentes"], 1);
    assert_eq!(v["achados"][0]["desvio"], "-0.01");
    let manual = original.replace("CALCULADO", "INFORMADO");
    let v = auditoria::consultar(manual.as_bytes(), &p, true).unwrap();
    assert_eq!(v["auditoria"]["nao_verificadas"], 1);
    assert_eq!(v["auditoria"]["conferidas"], 0);
}
#[test]
fn validacao_rejeita_perda_de_precisao_e_dependencias_invalidas() {
    let ctx = local();
    let caso = || json!({"verba":"v","competencia":"2026-02","formula":{"tipo":"calculada","base":"2200"}});
    for (k, v) in [
        ("divisor", json!("0")),
        ("base", json!("1e500")),
        ("quantidade", json!(0.1)),
        ("base", json!("1,25")),
        ("base", json!("2.")),
        ("taxa", json!("0")),
    ] {
        let mut linha = caso();
        linha["formula"][k] = v;
        assert!(
            ctx.executar("calcular", json!({"ocorrencias":[linha]}))
                .is_err()
        )
    }
    for bases in [json!(["v", "v"]), json!(["futuro"]), json!([])] {
        let l = json!({"verba":"ref","competencia":"2026-02","formula":{"tipo":"reflexo","bases":bases,"divisor":"1","quantidade":"1"}});
        assert!(
            ctx.executar("calcular", json!({"ocorrencias":[caso(),l]}))
                .is_err()
        );
    }
    assert!(
        ctx.executar("calcular", json!({"ocorrencias":[caso(),caso()]}))
            .is_err()
    );
}
#[test]
fn mcp_se_recupera_apos_erro_e_nao_responde_a_notificacoes() {
    let mensagens = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{invalido}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"calcular","arguments":{"ocorrencias":[]}}}
{"jsonrpc":"2.0","id":"x","method":"tools/call","params":{"name":"auditar_pjc","arguments":{"arquivo":"amostra.pjc"}}}
{"jsonrpc":"2.0","id":4,"method":"ping"}
"#;
    let mut resposta = vec![];
    mcp::servir(&local(), Cursor::new(mensagens), &mut resposta).unwrap();
    let linhas: Vec<Value> = String::from_utf8(resposta)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(linhas.len(), 6);
    assert_eq!(linhas[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        linhas[1]["result"]["tools"].as_array().unwrap().len(),
        FERRAMENTAS.len()
    );
    assert_eq!(linhas[2]["error"]["code"], -32700);
    assert_eq!(linhas[3]["result"]["isError"], true);
    assert_eq!(linhas[4]["id"], "x");
    assert_eq!(
        linhas[4]["result"]["structuredContent"]["auditoria"]["divergentes"],
        0
    );
    assert_eq!(linhas[5]["result"], json!({}));
}
#[test]
fn cli_retorna_json_e_separa_erros() {
    let bin = env!("CARGO_BIN_EXE_calculo-rs");
    let ok = Command::new(bin)
        .args(["calcular", "exemplos/calcular.json", "--compacto"])
        .output()
        .unwrap();
    assert!(ok.status.success() && ok.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&ok.stdout).unwrap()["principal"]["diferenca"],
        "236.92"
    );
    let falha = Command::new(bin).args(["calcular", "{}"]).output().unwrap();
    assert_eq!(falha.status.code(), Some(2));
    assert!(falha.stdout.is_empty());
    assert!(serde_json::from_slice::<Value>(&falha.stderr).unwrap()["erro"].is_string());
}
