//! Instalador e desinstalador nativo do calculo-rs para Windows (sem UAC/admin).
//!
//! Instala no escopo do usuário (`%LOCALAPPDATA%\calculo-rs`):
//! - `calculo-rs-app.exe` (aplicativo desktop 100% nativo em Rust — sem navegador/Edge)
//! - `calculo-rs.exe` (CLI JSON + servidor MCP para LLMs + exportador `.pjc`)
//! - `calculo-rs.ico`, documentação e exemplos
//! - Atalhos no Menu Iniciar e na Área de Trabalho
//! - Entrada em Configurações -> Aplicativos Instalados (Desinstalador limpo)
//! - Integração com arquivos `.pjc` ("Abrir e Auditar no calculo-rs" + Abrir com)
//! - Inclusão opcional da pasta no `PATH` do usuário
//!
//! Uso silencioso / automação:
//!   calculo-rs-Instalador.exe --silencioso [--pasta C:\dir] [--sem-atalho-desktop]
//!                             [--sem-atalho-menu] [--sem-path] [--sem-pjc]
//!                             [--sem-registro] [--sem-abrir] [--reabrir]
//!                             [--aguardar-pid PID]
//!   desinstalar.exe --desinstalar [--silencioso] [--pasta C:\dir]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use calculo_rs::api::VERSAO;
use std::{
    env, fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    thread,
    time::Duration,
};
use zip::ZipArchive;

#[cfg(feature = "instalador-embutido")]
const PAYLOAD: &[u8] = include_bytes!("../../target/payload-instalador.zip");
#[cfg(not(feature = "instalador-embutido"))]
const PAYLOAD: &[u8] = &[];

struct Config {
    desinstalar: bool,
    silencioso: bool,
    pasta: PathBuf,
    atalho_desktop: bool,
    atalho_menu: bool,
    registrar_path: bool,
    registrar_pjc: bool,
    registrar_uninstall: bool,
    abrir_ao_final: bool,
    reabrir_em_silencioso: bool,
    aguardar_pid: Option<u32>,
}

fn pasta_padrao() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("calculo-rs")
}

fn parse_args() -> Result<Config, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut cfg = Config {
        desinstalar: false,
        silencioso: false,
        pasta: pasta_padrao(),
        atalho_desktop: true,
        atalho_menu: true,
        registrar_path: true,
        registrar_pjc: true,
        registrar_uninstall: true,
        abrir_ao_final: true,
        reabrir_em_silencioso: false,
        aguardar_pid: None,
    };
    let mut pasta_explicita = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--desinstalar" => {
                cfg.desinstalar = true;
                i += 1;
            }
            "--silencioso" | "/S" | "/quiet" => {
                cfg.silencioso = true;
                i += 1;
            }
            "--pasta" => {
                let v = args.get(i + 1).ok_or("Falta caminho para --pasta")?;
                cfg.pasta = PathBuf::from(v);
                pasta_explicita = true;
                i += 2;
            }
            "--sem-atalho-desktop" => {
                cfg.atalho_desktop = false;
                i += 1;
            }
            "--sem-atalho-menu" => {
                cfg.atalho_menu = false;
                i += 1;
            }
            "--sem-path" => {
                cfg.registrar_path = false;
                i += 1;
            }
            "--sem-pjc" => {
                cfg.registrar_pjc = false;
                i += 1;
            }
            "--sem-registro" => {
                cfg.registrar_path = false;
                cfg.registrar_pjc = false;
                cfg.registrar_uninstall = false;
                cfg.atalho_desktop = false;
                cfg.atalho_menu = false;
                i += 1;
            }
            "--sem-abrir" => {
                cfg.abrir_ao_final = false;
                cfg.reabrir_em_silencioso = false;
                i += 1;
            }
            "--reabrir" => {
                cfg.abrir_ao_final = true;
                cfg.reabrir_em_silencioso = true;
                i += 1;
            }
            "--aguardar-pid" => {
                let v = args.get(i + 1).ok_or("Falta PID para --aguardar-pid")?;
                cfg.aguardar_pid = Some(v.parse::<u32>().map_err(|_| "PID inválido")?);
                i += 2;
            }
            outro => return Err(format!("Argumento desconhecido: {outro}")),
        }
    }
    if cfg.desinstalar
        && !pasta_explicita
        && let Ok(exe) = env::current_exe()
        && let Some(pai) = exe.parent()
        && pai.join("calculo-rs.exe").is_file()
    {
        cfg.pasta = pai.to_path_buf();
    }
    Ok(cfg)
}

#[cfg(target_os = "windows")]
mod win {
    use std::{
        ffi::c_void,
        os::windows::process::CommandExt,
        path::Path,
        process::Command,
        ptr::{null, null_mut},
    };

    type Hkey = isize;
    const HKEY_CURRENT_USER: Hkey = -2_147_483_647isize; // 0x80000001
    const KEY_READ: u32 = 0x20019;
    const KEY_WRITE: u32 = 0x20006;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;
    const REG_DWORD: u32 = 4;

    const MB_OK: u32 = 0x0000_0000;
    const MB_YESNO: u32 = 0x0000_0004;
    const MB_ICONERROR: u32 = 0x0000_0010;
    const MB_ICONQUESTION: u32 = 0x0000_0020;
    const MB_ICONINFORMATION: u32 = 0x0000_0040;
    const IDYES: i32 = 6;

    const HWND_BROADCAST: *mut c_void = 0xFFFFusize as *mut c_void;
    const WM_SETTINGCHANGE: u32 = 0x001A;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0x0000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, utype: u32)
        -> i32;
        fn SendMessageTimeoutW(
            hwnd: *mut c_void,
            msg: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout: u32,
            result: *mut usize,
        ) -> isize;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, item1: *const c_void, item2: *const c_void);
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, millis: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub fn aguardar_processo(pid: u32, timeout_ms: u32) {
        const SYNCHRONIZE: u32 = 0x0010_0000;
        unsafe {
            let h = OpenProcess(SYNCHRONIZE, 0, pid);
            if !h.is_null() {
                WaitForSingleObject(h, timeout_ms);
                CloseHandle(h);
            }
        }
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            hkey: Hkey,
            subkey: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            sec: *const c_void,
            result: *mut Hkey,
            disp: *mut u32,
        ) -> i32;
        fn RegOpenKeyExW(
            hkey: Hkey,
            subkey: *const u16,
            options: u32,
            sam: u32,
            result: *mut Hkey,
        ) -> i32;
        fn RegSetValueExW(
            hkey: Hkey,
            name: *const u16,
            reserved: u32,
            vtype: u32,
            data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: Hkey,
            name: *const u16,
            reserved: *mut u32,
            vtype: *mut u32,
            data: *mut u8,
            cb_data: *mut u32,
        ) -> i32;
        fn RegDeleteValueW(hkey: Hkey, name: *const u16) -> i32;
        fn RegDeleteTreeW(hkey: Hkey, subkey: *const u16) -> i32;
        fn RegCloseKey(hkey: Hkey) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn msg_info(titulo: &str, texto: &str) {
        let t = wide(texto);
        let c = wide(titulo);
        unsafe {
            MessageBoxW(
                null_mut(),
                t.as_ptr(),
                c.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    pub fn msg_erro(titulo: &str, texto: &str) {
        let t = wide(texto);
        let c = wide(titulo);
        unsafe {
            MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }

    pub fn confirmar(titulo: &str, texto: &str) -> bool {
        let t = wide(texto);
        let c = wide(titulo);
        unsafe {
            MessageBoxW(
                null_mut(),
                t.as_ptr(),
                c.as_ptr(),
                MB_YESNO | MB_ICONQUESTION,
            ) == IDYES
        }
    }

    pub fn reg_set_str(
        subkey: &str,
        nome: Option<&str>,
        valor: &str,
        expand: bool,
    ) -> Result<(), String> {
        let sk = wide(subkey);
        let mut hk: Hkey = 0;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sk.as_ptr(),
                0,
                null(),
                0,
                KEY_WRITE,
                null(),
                &mut hk,
                null_mut(),
            )
        };
        if rc != 0 {
            return Err(format!("Falha ao abrir chave HKCU\\{subkey} (código {rc})"));
        }
        let nm = nome.map(wide);
        let val = wide(valor);
        let rc2 = unsafe {
            let r = RegSetValueExW(
                hk,
                nm.as_ref().map_or(null(), |v| v.as_ptr()),
                0,
                if expand { REG_EXPAND_SZ } else { REG_SZ },
                val.as_ptr() as *const u8,
                (val.len() * 2) as u32,
            );
            RegCloseKey(hk);
            r
        };
        if rc2 != 0 {
            return Err(format!(
                "Falha ao gravar valor em HKCU\\{subkey} (código {rc2})"
            ));
        }
        Ok(())
    }

    pub fn reg_set_dword(subkey: &str, nome: &str, valor: u32) -> Result<(), String> {
        let sk = wide(subkey);
        let mut hk: Hkey = 0;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sk.as_ptr(),
                0,
                null(),
                0,
                KEY_WRITE,
                null(),
                &mut hk,
                null_mut(),
            )
        };
        if rc != 0 {
            return Err(format!("Falha ao abrir chave HKCU\\{subkey}"));
        }
        let nm = wide(nome);
        let bytes = valor.to_le_bytes();
        let rc2 = unsafe {
            let r = RegSetValueExW(hk, nm.as_ptr(), 0, REG_DWORD, bytes.as_ptr(), 4);
            RegCloseKey(hk);
            r
        };
        if rc2 != 0 {
            return Err(format!("Falha ao gravar DWORD em HKCU\\{subkey}"));
        }
        Ok(())
    }

    pub fn reg_get_str(subkey: &str, nome: Option<&str>) -> Option<String> {
        let sk = wide(subkey);
        let mut hk: Hkey = 0;
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sk.as_ptr(), 0, KEY_READ, &mut hk) } != 0 {
            return None;
        }
        let nm = nome.map(wide);
        let mut ty = 0u32;
        let mut len = 0u32;
        let ok = unsafe {
            RegQueryValueExW(
                hk,
                nm.as_ref().map_or(null(), |v| v.as_ptr()),
                null_mut(),
                &mut ty,
                null_mut(),
                &mut len,
            ) == 0
        };
        if !ok || len == 0 || !matches!(ty, REG_SZ | REG_EXPAND_SZ) {
            unsafe {
                RegCloseKey(hk);
            }
            return None;
        }
        let mut buf = vec![0u16; (len as usize).div_ceil(2)];
        let ok2 = unsafe {
            let r = RegQueryValueExW(
                hk,
                nm.as_ref().map_or(null(), |v| v.as_ptr()),
                null_mut(),
                &mut ty,
                buf.as_mut_ptr() as *mut u8,
                &mut len,
            );
            RegCloseKey(hk);
            r == 0
        };
        if !ok2 {
            return None;
        }
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]))
    }

    pub fn reg_delete_tree(subkey: &str) {
        let sk = wide(subkey);
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, sk.as_ptr());
        }
    }

    pub fn reg_delete_value(subkey: &str, nome: &str) {
        let sk = wide(subkey);
        let mut hk: Hkey = 0;
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sk.as_ptr(), 0, KEY_WRITE, &mut hk) } == 0 {
            let nm = wide(nome);
            unsafe {
                RegDeleteValueW(hk, nm.as_ptr());
                RegCloseKey(hk);
            }
        }
    }

    pub fn notificar_sistema() {
        let env_w = wide("Environment");
        let mut res = 0usize;
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                env_w.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                1000,
                &mut res,
            );
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, null(), null());
        }
    }

    pub fn criar_atalho(
        lnk: &Path,
        alvo: &Path,
        args: &str,
        dir: &Path,
        icone: &Path,
        descricao: &str,
    ) -> Result<(), String> {
        if let Some(pai) = lnk.parent() {
            std::fs::create_dir_all(pai).map_err(|e| format!("Pasta de atalho: {e}"))?;
        }
        let esc = |s: &str| s.replace('\'', "''");
        let script = format!(
            "$ws=New-Object -ComObject WScript.Shell;\
             $s=$ws.CreateShortcut('{}');\
             $s.TargetPath='{}';\
             $s.Arguments='{}';\
             $s.WorkingDirectory='{}';\
             $s.IconLocation='{},0';\
             $s.Description='{}';\
             $s.Save()",
            esc(&lnk.to_string_lossy()),
            esc(&alvo.to_string_lossy()),
            esc(args),
            esc(&dir.to_string_lossy()),
            esc(&icone.to_string_lossy()),
            esc(descricao),
        );
        let st = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &script,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Falha ao criar atalho: {e}"))?;
        if !st.success() {
            return Err("PowerShell não conseguiu criar o atalho .lnk".into());
        }
        Ok(())
    }

    pub fn agendar_remocao_pasta(pasta: &Path) {
        let p = pasta.to_string_lossy().replace('"', "");
        let cmd = format!("ping 127.0.0.1 -n 3 > NUL & rmdir /S /Q \"{p}\"");
        let _ = Command::new("cmd.exe")
            .args(["/C", &cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

fn limpar_executaveis_antigos(destino: &Path) {
    if let Ok(entries) = fs::read_dir(destino) {
        for e in entries.flatten() {
            let p = e.path();
            if matches!(
                p.extension().and_then(|s| s.to_str()),
                Some("old") | Some("new")
            ) {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

fn substituir_arquivo_atomico(temp: &Path, saida: &Path) -> Result<(), String> {
    let mut ultimo_erro = None;
    for tentativa in 0..15 {
        if fs::rename(temp, saida).is_ok() {
            return Ok(());
        }
        // No Windows, rename não sobrescreve destino existente nem um .exe em uso;
        // primeiro removemos o destino ou renomeamos o executável ativo para .old.
        if saida.is_file() {
            if fs::remove_file(saida).is_ok() && fs::rename(temp, saida).is_ok() {
                return Ok(());
            }
            let backup = PathBuf::from(format!("{}.old", saida.display()));
            let _ = fs::remove_file(&backup);
            if fs::rename(saida, &backup).is_ok() && fs::rename(temp, saida).is_ok() {
                return Ok(());
            }
        }
        match fs::rename(temp, saida) {
            Ok(()) => return Ok(()),
            Err(e) => {
                ultimo_erro = Some(e);
                if tentativa < 14 {
                    thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
    let _ = fs::remove_file(temp);
    Err(format!(
        "Não foi possível gravar '{}' (feche o calculo-rs e tente novamente): {}",
        saida.display(),
        ultimo_erro.map_or_else(|| "erro desconhecido".into(), |e| e.to_string())
    ))
}

fn gravar_arquivo_atomico<R: io::Read>(saida: &Path, reader: &mut R) -> Result<u64, String> {
    let temp = PathBuf::from(format!("{}.new", saida.display()));
    let _ = fs::remove_file(&temp);
    let mut f = fs::File::create(&temp).map_err(|e| {
        format!(
            "Falha ao criar arquivo temporário '{}': {e}",
            temp.display()
        )
    })?;
    let bytes = match io::copy(reader, &mut f) {
        Ok(n) => n,
        Err(e) => {
            drop(f);
            let _ = fs::remove_file(&temp);
            return Err(format!("Erro ao extrair '{}': {e}", saida.display()));
        }
    };
    if let Err(e) = f.sync_all() {
        drop(f);
        let _ = fs::remove_file(&temp);
        return Err(format!("Erro ao sincronizar '{}': {e}", temp.display()));
    }
    drop(f);
    substituir_arquivo_atomico(&temp, saida)?;
    Ok(bytes)
}

fn extrair_payload(destino: &Path) -> Result<u64, String> {
    if PAYLOAD.is_empty() {
        return Err(
            "Este executável foi compilado sem o pacote embutido. Execute scripts/empacotar_windows.py."
                .into(),
        );
    }
    fs::create_dir_all(destino)
        .map_err(|e| format!("Não foi possível criar '{}': {e}", destino.display()))?;
    limpar_executaveis_antigos(destino);
    let mut arq =
        ZipArchive::new(Cursor::new(PAYLOAD)).map_err(|e| format!("Pacote corrompido: {e}"))?;
    let mut total_bytes = 0u64;
    for i in 0..arq.len() {
        let mut entry = arq
            .by_index(i)
            .map_err(|e| format!("Falha ao ler pacote: {e}"))?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let saida = destino.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&saida).map_err(|e| format!("Criar pasta: {e}"))?;
        } else {
            if let Some(pai) = saida.parent() {
                fs::create_dir_all(pai).map_err(|e| format!("Criar subpasta: {e}"))?;
            }
            total_bytes += gravar_arquivo_atomico(&saida, &mut entry)?;
        }
    }
    Ok(total_bytes)
}

#[cfg(target_os = "windows")]
fn atualizar_path(pasta: &Path, adicionar: bool) -> Result<(), String> {
    let atual = win::reg_get_str("Environment", Some("Path")).unwrap_or_default();
    let alvo = pasta.to_string_lossy();
    let alvo_norm = alvo.trim_end_matches('\\');
    let mut partes: Vec<String> = atual
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    if adicionar {
        let ja_existe = partes
            .iter()
            .any(|p| p.trim_end_matches('\\').eq_ignore_ascii_case(alvo_norm));
        if !ja_existe {
            partes.push(alvo_norm.to_owned());
            win::reg_set_str("Environment", Some("Path"), &partes.join(";"), true)?;
        }
    } else {
        let antes = partes.len();
        partes.retain(|p| !p.trim_end_matches('\\').eq_ignore_ascii_case(alvo_norm));
        if partes.len() != antes {
            win::reg_set_str("Environment", Some("Path"), &partes.join(";"), true)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn instalar(cfg: &Config) -> Result<(), String> {
    if !cfg.silencioso {
        let msg = format!(
            "Instalar calculo-rs {VERSAO} (Simulador Trabalhista e Gerador .PJC)?\n\n\
             Pasta de destino (sem exigir administrador):\n  {}\n\n\
             O instalador configurará:\n\
             • Aplicativo desktop (calculo-rs-app.exe) + CLI e servidor MCP (calculo-rs.exe)\n\
             • Atalhos no Menu Iniciar e na Área de Trabalho\n\
             • Menu de contexto e abertura de arquivos .pjc\n\
             • Comando 'calculo-rs' no PATH do usuário\n\
             • Desinstalador limpo em Configurações > Aplicativos",
            cfg.pasta.display()
        );
        if !win::confirmar("Instalador — calculo-rs", &msg) {
            return Ok(());
        }
    }

    if let Some(pid) = cfg.aguardar_pid {
        win::aguardar_processo(pid, 20_000);
    }

    let total_bytes = extrair_payload(&cfg.pasta)?;

    // Copia o próprio instalador como desinstalador na pasta instalada (substituição atômica).
    let desinst = cfg.pasta.join("desinstalar.exe");
    if let Ok(atual) = env::current_exe()
        && atual != desinst
        && let Ok(mut origem) = fs::File::open(&atual)
    {
        let _ = gravar_arquivo_atomico(&desinst, &mut origem);
    }

    let app_exe = cfg.pasta.join("calculo-rs-app.exe");
    let ico = cfg.pasta.join("calculo-rs.ico");

    if cfg.atalho_menu
        && let Ok(appdata) = env::var("APPDATA")
    {
        let menu_dir =
            PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\calculo-rs");
        let _ = win::criar_atalho(
            &menu_dir.join("calculo-rs.lnk"),
            &app_exe,
            "",
            &cfg.pasta,
            &ico,
            "calculo-rs — Estação de Cálculo Trabalhista e Auditor .PJC",
        );
        let _ = win::criar_atalho(
            &menu_dir.join("Desinstalar calculo-rs.lnk"),
            &desinst,
            "--desinstalar",
            &cfg.pasta,
            &ico,
            "Desinstalar o calculo-rs",
        );
    }

    if cfg.atalho_desktop
        && let Ok(prof) = env::var("USERPROFILE")
    {
        let desk = PathBuf::from(prof).join("Desktop").join("calculo-rs.lnk");
        let _ = win::criar_atalho(
            &desk,
            &app_exe,
            "",
            &cfg.pasta,
            &ico,
            "calculo-rs — Estação de Cálculo Trabalhista e Auditor .PJC",
        );
    }

    if cfg.registrar_uninstall {
        let key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\calculo-rs";
        win::reg_set_str(
            key,
            Some("DisplayName"),
            "calculo-rs — Simulador Trabalhista",
            false,
        )?;
        win::reg_set_str(key, Some("DisplayVersion"), VERSAO, false)?;
        win::reg_set_str(key, Some("Publisher"), "calculo-rs", false)?;
        win::reg_set_str(key, Some("DisplayIcon"), &ico.to_string_lossy(), false)?;
        win::reg_set_str(
            key,
            Some("InstallLocation"),
            &cfg.pasta.to_string_lossy(),
            false,
        )?;
        win::reg_set_str(
            key,
            Some("UninstallString"),
            &format!("\"{}\" --desinstalar", desinst.display()),
            false,
        )?;
        win::reg_set_str(
            key,
            Some("QuietUninstallString"),
            &format!("\"{}\" --desinstalar --silencioso", desinst.display()),
            false,
        )?;
        let kb = ((total_bytes / 1024).max(1)) as u32;
        win::reg_set_dword(key, "EstimatedSize", kb)?;
        win::reg_set_dword(key, "NoModify", 1)?;
        win::reg_set_dword(key, "NoRepair", 1)?;
    }

    if cfg.registrar_pjc {
        let prog = r"Software\Classes\calculo-rs.pjc";
        let cmd_open = format!("\"{}\" \"%1\"", app_exe.display());
        win::reg_set_str(prog, None, "Cálculo Trabalhista PJe-Calc (.pjc)", false)?;
        win::reg_set_str(
            &format!(r"{prog}\DefaultIcon"),
            None,
            &ico.to_string_lossy(),
            false,
        )?;
        win::reg_set_str(
            &format!(r"{prog}\shell\open\command"),
            None,
            &cmd_open,
            false,
        )?;

        // Registra em OpenWithProgids e no menu de contexto sem sobrescrever outro app já associado.
        win::reg_set_str(
            r"Software\Classes\.pjc\OpenWithProgids",
            Some("calculo-rs.pjc"),
            "",
            false,
        )?;
        win::reg_set_str(
            r"Software\Classes\.pjc\shell\calculo-rs",
            None,
            "Abrir e Auditar no calculo-rs",
            false,
        )?;
        win::reg_set_str(
            r"Software\Classes\.pjc\shell\calculo-rs",
            Some("Icon"),
            &ico.to_string_lossy(),
            false,
        )?;
        win::reg_set_str(
            r"Software\Classes\.pjc\shell\calculo-rs\command",
            None,
            &cmd_open,
            false,
        )?;
        if win::reg_get_str(r"Software\Classes\.pjc", None).is_none() {
            win::reg_set_str(r"Software\Classes\.pjc", None, "calculo-rs.pjc", false)?;
        }
    }

    if cfg.registrar_path {
        atualizar_path(&cfg.pasta, true)?;
    }
    if cfg.registrar_uninstall || cfg.registrar_pjc || cfg.registrar_path {
        win::notificar_sistema();
    }

    if cfg.silencioso {
        if cfg.reabrir_em_silencioso {
            let _ = Command::new(&app_exe).spawn();
        }
    } else {
        let abrir = win::confirmar(
            "Instalação concluída — calculo-rs",
            &format!(
                "O calculo-rs {VERSAO} foi instalado com sucesso em:\n{}\n\n\
                 Deseja abrir o aplicativo agora?",
                cfg.pasta.display()
            ),
        );
        if abrir && cfg.abrir_ao_final {
            let _ = Command::new(&app_exe).spawn();
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn desinstalar(cfg: &Config) -> Result<(), String> {
    if !cfg.silencioso
        && !win::confirmar(
            "Desinstalar calculo-rs",
            &format!(
                "Deseja remover o calculo-rs de:\n{}\n\ne limpar atalhos, associação .pjc e entrada no PATH?",
                cfg.pasta.display()
            ),
        )
    {
        return Ok(());
    }

    if let Ok(appdata) = env::var("APPDATA") {
        let menu_dir =
            PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\calculo-rs");
        let _ = fs::remove_dir_all(menu_dir);
    }
    if let Ok(prof) = env::var("USERPROFILE") {
        let _ = fs::remove_file(PathBuf::from(prof).join("Desktop").join("calculo-rs.lnk"));
    }

    if cfg.registrar_uninstall {
        win::reg_delete_tree(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\calculo-rs");
    }
    if cfg.registrar_pjc {
        win::reg_delete_tree(r"Software\Classes\calculo-rs.pjc");
        win::reg_delete_tree(r"Software\Classes\.pjc\shell\calculo-rs");
        win::reg_delete_value(r"Software\Classes\.pjc\OpenWithProgids", "calculo-rs.pjc");
        if win::reg_get_str(r"Software\Classes\.pjc", None).as_deref() == Some("calculo-rs.pjc") {
            win::reg_delete_value(r"Software\Classes\.pjc", "");
        }
    }
    if cfg.registrar_path {
        let _ = atualizar_path(&cfg.pasta, false);
    }
    if cfg.registrar_uninstall || cfg.registrar_pjc || cfg.registrar_path {
        win::notificar_sistema();
    }

    // Remove arquivos (exceto o próprio desinstalar.exe em execução, removido logo após sair).
    if let Ok(entries) = fs::read_dir(&cfg.pasta) {
        for e in entries.flatten() {
            let p = e.path();
            if p.file_name().and_then(|s| s.to_str()) == Some("desinstalar.exe") {
                continue;
            }
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }
    if cfg.pasta.exists() && fs::remove_dir_all(&cfg.pasta).is_err() {
        win::agendar_remocao_pasta(&cfg.pasta);
    }

    if !cfg.silencioso {
        win::msg_info("calculo-rs", "O calculo-rs foi desinstalado com sucesso.");
    }
    Ok(())
}

fn executar() -> Result<(), String> {
    let cfg = parse_args()?;
    #[cfg(target_os = "windows")]
    {
        if cfg.desinstalar {
            desinstalar(&cfg)
        } else {
            instalar(&cfg)
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cfg;
        Err("O instalador gráfico é destinado ao Windows.".into())
    }
}

fn main() -> ExitCode {
    match executar() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            #[cfg(target_os = "windows")]
            {
                let sil =
                    env::args().any(|a| matches!(a.as_str(), "--silencioso" | "/S" | "/quiet"));
                if !sil {
                    win::msg_erro("Erro no instalador — calculo-rs", &e);
                } else {
                    eprintln!("Erro: {e}");
                }
            }
            #[cfg(not(target_os = "windows"))]
            eprintln!("Erro: {e}");
            ExitCode::from(2)
        }
    }
}
