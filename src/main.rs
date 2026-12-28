use calculo_rs::{
    api::{self, Contexto},
    autoupdate, falencia, mcp, pdf_export, pjc_export,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const USO: &str = "calculo-rs • simulador trabalhista local
  calculo-rs ajuda | schema [operação] | exemplo OPERAÇÃO
  calculo-rs OPERAÇÃO [entrada.json | -] [--tabelas pacote.idc] [--compacto]
  calculo-rs exportar_pjc entrada.json [--saida arquivo.pjc]
  calculo-rs falencia_rj entrada.json [--saida-dir PASTA] [--prefixo NOME]
  calculo-rs exportar_pdf entrada.json [--saida demonstrativo.pdf]
  calculo-rs importar_calculo ARQUIVO.pjc|.json|.csv
  calculo-rs inspecionar_pjc | auditar_pjc ARQUIVO.pjc
  calculo-rs comparar_pjc ARQUIVO_A ARQUIVO_B
  calculo-rs atualizar_versao [--verificar | --instalar] [--abrir] [--pasta DIR]
  calculo-rs ui [--pjc arquivo.pjc] [--tabelas pacote.idc]
  calculo-rs mcp [--dados PASTA] [--tabelas pacote.idc]

Operações disponíveis
  calcular          Verbas, reflexos, correção, juros e FGTS
  horas_extras      Horas mensais com repouso, OJ 394, OJ 415 e FGTS
  jornada           Cartão de ponto (arbitrada/CSV): HE 50%/100%, noturna, intra e interjornada
  periodos          Calendário, aviso, férias, 13º, prescrição e feriados TBFERIADO
  tabelas           Catálogo ou consulta por competência
  indices           Acumulação de índices oficiais (IPCA-E, SELIC, ADC 58, etc.)
  encargos          INSS do empregado e IRPF mensal ou RRA (sem juros OJ 400)
  beneficios        Salário-família ou seguro-desemprego
  fechamento        Multa do FGTS, honorários, custas (piso/teto) e líquido
  atualizar         Atualização de execução com alvarás, depósitos recursais e cálculo externo
  conformidade      Auditoria de OJs SEEx/TRT4 e Súmulas/OJs do TST
  lote              Pipeline de automação com etapas encadeadas ($etapa.campo)
  exportar_pjc      Gera documento .pjc funcional (PJe-Calc Cidadão 2.16.0)
  falencia_rj       Gera 2 cálculos automáticos (com e sem limitação de Falência/RJ)
  exportar_pdf      Gera demonstrativo em PDF A4 nativo (Resumo + Memória)
  importar_calculo  Importa cálculo completo de .pjc, .json ou .csv/.tsv
  inspecionar_pjc   Resumo do arquivo ou página de ocorrências
  auditar_pjc       Compara valores registrados com o recálculo
  comparar_pjc      Confronta dois cálculos (.pjc/.json/.csv) para impugnação (art. 879 § 2º)

O sinal - lê um objeto JSON da entrada padrão. Valores decimais usam texto com ponto.
Use 'calculo-rs ui' (ou abra 'calculo-rs-app.exe') para iniciar a interface nativa. Sem efeito oficial.";

fn parametro(args: &mut Vec<String>, nome: &str) -> Result<Option<String>, String> {
    let Some(i) = args.iter().position(|a| a == nome) else {
        return Ok(None);
    };
    args.remove(i);
    if i >= args.len() || args[i].starts_with("--") {
        return Err(format!("Falta argumento de {nome}"));
    }
    Ok(Some(args.remove(i)))
}
fn entrada(arg: Option<&str>, op: &str) -> Result<Value, String> {
    let Some(arq) = arg else { return Ok(json!({})) };
    if matches!(op, "inspecionar_pjc" | "auditar_pjc") && arq.to_ascii_lowercase().ends_with(".pjc")
    {
        return Ok(json!({"arquivo":arq}));
    }
    if op == "importar_calculo" {
        let lower = arq.to_ascii_lowercase();
        if lower.ends_with(".pjc")
            || lower.ends_with(".csv")
            || lower.ends_with(".tsv")
            || lower.ends_with(".txt")
        {
            return Ok(json!({"arquivo": arq}));
        }
        if lower.ends_with(".json") && Path::new(arq).is_file() {
            let raw = api::ler_arquivo(Path::new(arq), api::MAX_JSON)?;
            let clean = raw.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&raw);
            if let Ok(v) = serde_json::from_slice::<Value>(clean)
                && v.get("arquivo").is_some()
            {
                return Ok(v);
            }
            return Ok(json!({"arquivo": arq}));
        }
    }
    let dados = match arq {
        "-" => api::ler_limitado(io::stdin().lock(), api::MAX_JSON)?,
        s if s.trim_start().starts_with('{') => s.as_bytes().to_vec(),
        s => api::ler_arquivo(Path::new(s), api::MAX_JSON)?,
    };
    let bytes = dados.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&dados);
    serde_json::from_slice(bytes).map_err(|e| {
        format!(
            "JSON inválido na linha {}, coluna {}. Use UTF-8.",
            e.line(),
            e.column()
        )
    })
}
fn executar() -> Result<(), String> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h") {
        println!("{USO}");
        return Ok(());
    }
    if args[0] == "--version" {
        println!("calculo-rs {}", api::VERSAO);
        return Ok(());
    }
    let dados = parametro(&mut args, "--dados")?;
    let pacote = parametro(&mut args, "--tabelas")?;
    let saida = parametro(&mut args, "--saida")?;
    let saida_dir = parametro(&mut args, "--saida-dir")?;
    let prefixo_falencia = parametro(&mut args, "--prefixo")?;
    let pjc_inicial = parametro(&mut args, "--pjc")?;
    let pasta_update = parametro(&mut args, "--pasta")?;
    let flag_instalar = if let Some(i) = args.iter().position(|s| s == "--instalar") {
        args.remove(i);
        true
    } else {
        false
    };
    let flag_verificar = if let Some(i) = args.iter().position(|s| s == "--verificar") {
        args.remove(i);
        true
    } else {
        false
    };
    let flag_abrir = if let Some(i) = args.iter().position(|s| s == "--abrir") {
        args.remove(i);
        true
    } else {
        false
    };
    let flag_forcar = if let Some(i) = args.iter().position(|s| s == "--forcar") {
        args.remove(i);
        true
    } else {
        false
    };
    let compacto = if let Some(i) = args.iter().position(|s| s == "--compacto") {
        args.remove(i);
        true
    } else {
        false
    };
    let op = args.first().ok_or("Falta operação")?.as_str();
    if matches!(
        op,
        "atualizar_versao" | "verificar_atualizacao" | "self-update"
    ) {
        if args.len() > 1 {
            return Err("Argumentos em excesso. Consulte --help.".into());
        }
        let info = autoupdate::verificar_atualizacao()?;
        let resposta = if flag_instalar && !flag_verificar {
            if !info.disponivel && !flag_forcar {
                json!({
                    "status": "atualizado",
                    "mensagem": format!("O calculo-rs já está na versão mais recente (v{}).", info.versao_atual),
                    "atualizacao": info,
                })
            } else {
                let dl = autoupdate::baixar_e_verificar_instalador(&info, None)?;
                let destino = pasta_update
                    .map(PathBuf::from)
                    .unwrap_or_else(autoupdate::pasta_instalacao_padrao);
                autoupdate::iniciar_instalacao_atualizacao(
                    &dl.caminho_instalador,
                    &destino,
                    flag_abrir,
                )?;
                json!({
                    "status": "instalacao_iniciada",
                    "versao_anterior": info.versao_atual,
                    "versao_nova": info.versao_remota,
                    "sha256": dl.sha256,
                    "bytes": dl.bytes,
                    "pasta_destino": destino,
                    "instalador": dl.caminho_instalador,
                })
            }
        } else {
            serde_json::to_value(&info).map_err(|e| e.to_string())?
        };
        let mut out = io::stdout().lock();
        if compacto {
            serde_json::to_writer(&mut out, &resposta)
        } else {
            serde_json::to_writer_pretty(&mut out, &resposta)
        }
        .map_err(|e| e.to_string())?;
        return writeln!(out).map_err(|e| e.to_string());
    }
    let max_args = if op == "comparar_pjc" { 3 } else { 2 };
    if args.len() > max_args || (matches!(op, "mcp" | "ui") && args.len() > 1) {
        return Err("Argumentos em excesso. Consulte --help.".into());
    }
    if op == "ui" {
        let exe = env::current_exe().map_err(|e| format!("Caminho do executável: {e}"))?;
        let nome_app = if cfg!(target_os = "windows") {
            "calculo-rs-app.exe"
        } else {
            "calculo-rs-app"
        };
        let app = exe
            .parent()
            .map(|p| p.join(nome_app))
            .filter(|p| p.is_file())
            .ok_or_else(|| {
                format!(
                    "Aplicativo nativo '{nome_app}' não encontrado ao lado de calculo-rs. Compile com 'cargo build --release --bin calculo-rs-app --features gui' ou execute scripts/empacotar_windows.py."
                )
            })?;
        let mut cmd = Command::new(&app);
        if let Some(pjc) = &pjc_inicial {
            cmd.args(["--pjc", pjc]);
        }
        if let Some(tab) = &pacote {
            cmd.args(["--tabelas", tab]);
        }
        cmd.spawn()
            .map_err(|e| format!("Falha ao iniciar '{}': {e}", app.display()))?;
        return Ok(());
    }
    let arg = args.get(1).map(String::as_str);
    let contexto = Contexto::novo(
        op == "mcp",
        dados.as_deref().map(Path::new),
        pacote.as_deref().map(Path::new),
    )?;
    let resposta = match op {
        "mcp" => {
            return mcp::servir(&contexto, io::stdin().lock(), io::stdout().lock())
                .map_err(|e| e.to_string());
        }
        "schema" => match arg {
            Some(n) => api::ferramenta(n)?.esquema(),
            None => json!({"tools":contexto.lista().map(|f|f.mcp()).collect::<Vec<_>>()}),
        },
        "exemplo" => api::ferramenta(arg.ok_or("Use exemplo OPERAÇÃO")?)?.exemplo(),
        "exportar_pdf" if saida.is_some() => {
            let val = entrada(arg, "exportar_pdf")?;
            let req: pdf_export::ExportarPdf = serde_path_to_error::deserialize(val)
                .map_err(|e| format!("Entrada inválida em {e}"))?;
            let gerado = pdf_export::gerar_de_requisicao(
                &req,
                contexto.pacote_tabelas()?,
                contexto.fonte_tabelas_str(),
            )?;
            let destino = saida.unwrap();
            fs::write(&destino, &gerado.bytes)
                .map_err(|e| format!("Não foi possível gravar '{destino}': {e}"))?;
            json!({
                "formato": "PDF",
                "paginas": gerado.paginas,
                "arquivo_gravado": destino,
                "bytes": gerado.bytes.len(),
                "sha256": gerado.sha256,
            })
        }
        "falencia_rj" if saida_dir.is_some() => {
            let val = entrada(arg, "falencia_rj")?;
            let req: falencia::RequisicaoFalencia = serde_path_to_error::deserialize(val)
                .map_err(|e| format!("Entrada inválida em {e}"))?;
            let par = falencia::gerar_par_calculos(&req, contexto.pacote_tabelas()?)?;
            let pasta = PathBuf::from(saida_dir.unwrap());
            let (arq_sem, arq_lim) =
                falencia::gravar_par_pjc(&par, &pasta, prefixo_falencia.as_deref())?;
            let mut resp = par.resumo_json;
            resp["arquivos_gravados"] = json!({
                "sem_limitacao": arq_sem,
                "limitado": arq_lim,
            });
            resp
        }
        "exportar_pjc" if saida.is_some() => {
            let val = entrada(arg, "exportar_pjc")?;
            let req: pjc_export::ExportarPjc = serde_path_to_error::deserialize(val)
                .map_err(|e| format!("Entrada inválida em {e}"))?;
            let gerado = pjc_export::gerar(&req)?;
            let destino = saida.unwrap();
            fs::write(&destino, &gerado.bytes)
                .map_err(|e| format!("Não foi possível gravar '{destino}': {e}"))?;
            json!({
                "formato": "PJC",
                "versao_compativel": "PJe-Calc Cidadão 2.16.0",
                "codificacao": "ISO-8859-1",
                "arquivo_gravado": destino,
                "bytes": gerado.bytes.len(),
                "sha256": gerado.sha256,
                "resumo": gerado.resumo,
            })
        }
        _ if op == "comparar_pjc" && args.len() == 3 => contexto.executar(
            "comparar_pjc",
            json!({"arquivo_a": args[1], "arquivo_b": args[2]}),
        )?,
        _ => {
            api::ferramenta(op)?;
            contexto.executar(op, entrada(arg, op)?)?
        }
    };
    let mut out = io::stdout().lock();
    if compacto {
        serde_json::to_writer(&mut out, &resposta)
    } else {
        serde_json::to_writer_pretty(&mut out, &resposta)
    }
    .map_err(|e| e.to_string())?;
    writeln!(out).map_err(|e| e.to_string())
}
fn main() -> ExitCode {
    match executar() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", json!({"erro":e}));
            ExitCode::from(2)
        }
    }
}
