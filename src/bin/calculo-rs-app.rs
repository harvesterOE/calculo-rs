//! Aplicativo Desktop 100% nativo em Rust do `calculo-rs` (sem janela de console no Windows,
//! sem navegador, sem Microsoft Edge e sem WebView2).
//!
//! Aceita opcionalmente um arquivo `.pjc` como argumento (associação de arquivo do Windows Explorer),
//! `--pjc ARQUIVO.pjc`, `--tabelas PACOTE.idc`, `--tela NOME` e `--tema claro|escuro`.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use calculo_rs::{
    api::Contexto,
    gui::{
        self, OpcoesInicioGui,
        state::{VerbaModo, View},
        theme::ThemeMode,
    },
};
use std::{env, path::PathBuf, process::ExitCode};

struct Opcoes {
    tabelas: Option<PathBuf>,
    pjc: Option<PathBuf>,
    tela: Option<View>,
    tema: Option<ThemeMode>,
    ui: OpcoesInicioGui,
}

fn parse_args() -> Result<Opcoes, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut tabelas = None;
    let mut pjc = None;
    let mut tela = None;
    let mut tema = None;
    let mut ui = OpcoesInicioGui::default();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tabelas" => {
                let v = args.get(i + 1).ok_or("Falta caminho para --tabelas")?;
                tabelas = Some(PathBuf::from(v));
                i += 2;
            }
            "--pjc" => {
                let v = args.get(i + 1).ok_or("Falta caminho para --pjc")?;
                pjc = Some(PathBuf::from(v));
                i += 2;
            }
            "--tela" => {
                let v = args.get(i + 1).ok_or("Falta nome para --tela")?;
                match v.to_ascii_lowercase().as_str() {
                    "cartao_ponto" | "cartao" | "ponto" | "jornada" => {
                        tela = Some(View::Verbas);
                        ui.verba_modo = Some(VerbaModo::CartaoPonto);
                    }
                    "horas_extras" => {
                        tela = Some(View::Verbas);
                        ui.verba_modo = Some(VerbaModo::HorasExtras);
                    }
                    "planilha" => {
                        tela = Some(View::Verbas);
                        ui.verba_modo = Some(VerbaModo::Planilha);
                    }
                    _ => {
                        tela = View::from_arg(v);
                    }
                }
                i += 2;
            }
            "--fechamento" => {
                let v = args.get(i + 1).ok_or("Falta dia para --fechamento")?;
                if let Ok(d) = v.parse::<u8>()
                    && (1..=31).contains(&d)
                {
                    ui.dia_fechamento = Some(d);
                }
                i += 2;
            }
            "--jornada-periodo" => {
                let v = args
                    .get(i + 1)
                    .ok_or("Falta intervalo para --jornada-periodo")?;
                if let Some((a, b)) = v.split_once(':') {
                    ui.jornada_inicio = Some(a.to_owned());
                    ui.jornada_fim = Some(b.to_owned());
                }
                i += 2;
            }
            "--regras-jornada" => {
                ui.abrir_regras_jornada = true;
                i += 1;
            }
            "--terceiro-turno" => {
                ui.terceiro_turno = true;
                i += 1;
            }
            "--capturar" => {
                let v = args.get(i + 1).ok_or("Falta caminho para --capturar")?;
                ui.capturar_png = Some(PathBuf::from(v));
                i += 2;
            }
            "--scroll" => {
                let v = args.get(i + 1).ok_or("Falta valor para --scroll")?;
                if let Ok(px) = v.parse::<f32>() {
                    ui.scroll_y = Some(px.max(0.0));
                }
                i += 2;
            }
            "--tema" => {
                let v = args.get(i + 1).ok_or("Falta valor para --tema")?;
                tema = match v.to_ascii_lowercase().as_str() {
                    "escuro" | "dark" => Some(ThemeMode::Dark),
                    "claro" | "light" => Some(ThemeMode::Light),
                    _ => None,
                };
                i += 2;
            }
            outro if !outro.starts_with("--") && pjc.is_none() => {
                pjc = Some(PathBuf::from(outro));
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    Ok(Opcoes {
        tabelas,
        pjc,
        tela,
        tema,
        ui,
    })
}

#[cfg(target_os = "windows")]
fn mostrar_erro_win(msg: &str) {
    use std::{ffi::c_void, ptr::null_mut};
    const MB_ICONERROR: u32 = 0x0000_0010;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, utype: u32)
        -> i32;
    }
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let t = wide(msg);
    let c = wide("calculo-rs — Erro ao iniciar");
    unsafe {
        MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_ICONERROR);
    }
}

fn executar() -> Result<(), String> {
    let op = parse_args()?;
    let ctx = Contexto::novo(false, None, op.tabelas.as_deref())?;
    gui::executar_com_opcoes(ctx, op.pjc.as_deref(), op.tela, op.tema, op.ui)
}

fn main() -> ExitCode {
    match executar() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            #[cfg(target_os = "windows")]
            mostrar_erro_win(&e);
            #[cfg(not(target_os = "windows"))]
            eprintln!("Erro: {e}");
            ExitCode::from(2)
        }
    }
}
