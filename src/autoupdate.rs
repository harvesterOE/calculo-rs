//! Verificação e instalação automática de atualizações via GitHub Releases.
//!
//! Usa WinHTTP nativo no Windows (TLS 1.2/1.3 via Schannel e proxy automático do sistema,
//! sem dependências extras de rede) e verifica estritamente o hash SHA-256 contra o arquivo
//! `SHA256SUMS.txt` da mesma release antes de executar qualquer instalador.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering as AtomicOrdering},
    },
};

pub const REPO_PADRAO: &str = "harvesterOE/calculo-rs";
pub const VERSAO_ATUAL: &str = env!("CARGO_PKG_VERSION");

const MAX_API_BYTES: u64 = 2 * 1024 * 1024;
const MAX_INSTALADOR_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InfoAtualizacao {
    pub versao_atual: String,
    pub versao_remota: String,
    pub disponivel: bool,
    pub repositorio: String,
    pub tag: String,
    pub titulo: String,
    pub publicado_em: String,
    pub url_release: String,
    pub notas: String,
    pub instalador_nome: Option<String>,
    pub instalador_url: Option<String>,
    pub instalador_bytes: Option<u64>,
    pub sha256sums_url: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResultadoDownload {
    pub caminho_instalador: PathBuf,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ProgressoDownload {
    baixados: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    etapa: Arc<Mutex<String>>,
}

impl ProgressoDownload {
    pub fn novo(etapa_inicial: impl Into<String>) -> Self {
        Self {
            baixados: Arc::new(AtomicU64::new(0)),
            total: Arc::new(AtomicU64::new(0)),
            etapa: Arc::new(Mutex::new(etapa_inicial.into())),
        }
    }

    pub fn definir_etapa(&self, texto: impl Into<String>) {
        if let Ok(mut g) = self.etapa.lock() {
            *g = texto.into();
        }
    }

    pub fn atualizar_bytes(&self, baixados: u64, total: Option<u64>) {
        self.baixados.store(baixados, AtomicOrdering::Relaxed);
        if let Some(t) = total {
            self.total.store(t, AtomicOrdering::Relaxed);
        }
    }

    pub fn snapshot(&self) -> (u64, u64, String) {
        let b = self.baixados.load(AtomicOrdering::Relaxed);
        let t = self.total.load(AtomicOrdering::Relaxed);
        let e = self.etapa.lock().map(|g| g.clone()).unwrap_or_default();
        (b, t, e)
    }
}

pub fn repositorio_configurado() -> String {
    env::var("CALCULO_RS_UPDATE_REPO")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s.contains('/'))
        .unwrap_or_else(|| REPO_PADRAO.to_owned())
}

fn token_github() -> Option<String> {
    env::var("CALCULO_RS_GITHUB_TOKEN")
        .or_else(|_| env::var("GITHUB_TOKEN"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub fn pasta_instalacao_padrao() -> PathBuf {
    if let Ok(exe) = env::current_exe()
        && let Some(pai) = exe.parent()
        && pai.join("desinstalar.exe").is_file()
    {
        return pai.to_path_buf();
    }
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("calculo-rs")
}

#[derive(Debug, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

fn parse_semver(s: &str) -> Option<SemVer> {
    let limpo = s.trim().trim_start_matches(['v', 'V']);
    let sem_build = limpo.split('+').next().unwrap_or(limpo);
    let (core, pre) = match sem_build.split_once('-') {
        Some((c, p)) => (c, Some(p.to_owned())),
        None => (sem_build, None),
    };
    let mut partes = core.split('.');
    let major = partes.next()?.parse().ok()?;
    let minor = partes.next().unwrap_or("0").parse().ok()?;
    let patch = partes.next().unwrap_or("0").parse().ok()?;
    if partes.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

/// Compara duas versões SemVer (`Ordering::Less` significa que `remota` é mais recente que `atual`).
pub fn comparar_versoes(atual: &str, remota: &str) -> Ordering {
    match (parse_semver(atual), parse_semver(remota)) {
        (Some(a), Some(b)) => (a.major, a.minor, a.patch)
            .cmp(&(b.major, b.minor, b.patch))
            .then_with(|| match (&a.pre, &b.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(pa), Some(pb)) => pa.cmp(pb),
            }),
        _ => atual
            .trim()
            .trim_start_matches(['v', 'V'])
            .cmp(remota.trim().trim_start_matches(['v', 'V'])),
    }
}

pub fn parse_sha256sums(texto: &str, nome_arquivo: &str) -> Option<String> {
    for linha in texto.lines() {
        let l = linha.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let mut partes = l.splitn(2, char::is_whitespace);
        let hash = partes.next()?.trim();
        let resto = partes.next()?.trim().trim_start_matches('*').trim();
        let base = Path::new(resto)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(resto);
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && (resto.eq_ignore_ascii_case(nome_arquivo) || base.eq_ignore_ascii_case(nome_arquivo))
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
}

/// Consulta a release mais recente no GitHub (ou em `CALCULO_RS_UPDATE_URL`).
pub fn verificar_atualizacao() -> Result<InfoAtualizacao, String> {
    let repo = repositorio_configurado();
    if let Ok(url) = env::var("CALCULO_RS_UPDATE_URL")
        && !url.trim().is_empty()
    {
        return verificar_atualizacao_em_url(url.trim(), &repo, true);
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    verificar_atualizacao_em_url(&url, &repo, false)
}

pub fn verificar_atualizacao_em_url(
    url: &str,
    repo: &str,
    permitir_http_local: bool,
) -> Result<InfoAtualizacao, String> {
    let mut buf = Vec::new();
    http_get_para_escritor(
        url,
        true,
        permitir_http_local,
        MAX_API_BYTES,
        &mut buf,
        None,
    )?;
    let rel: GhRelease = serde_json::from_slice(&buf)
        .map_err(|e| format!("Resposta inválida da API de releases: {e}"))?;

    let versao_remota = rel
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_owned();
    let disponivel = comparar_versoes(VERSAO_ATUAL, &versao_remota) == Ordering::Less;

    let nome_esperado = format!("calculo-rs-Instalador-{versao_remota}-x64.exe");
    let instalador = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&nome_esperado))
        .or_else(|| {
            rel.assets.iter().find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.ends_with(".exe") && n.contains("instalador")
            })
        });

    let sha = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"));

    Ok(InfoAtualizacao {
        versao_atual: VERSAO_ATUAL.to_owned(),
        versao_remota,
        disponivel,
        repositorio: repo.to_owned(),
        tag: rel.tag_name,
        titulo: rel.name.unwrap_or_default(),
        publicado_em: rel.published_at.unwrap_or_default(),
        url_release: rel
            .html_url
            .unwrap_or_else(|| format!("https://github.com/{repo}/releases")),
        notas: rel.body.unwrap_or_default(),
        instalador_nome: instalador.map(|a| a.name.clone()),
        instalador_url: instalador.map(|a| a.browser_download_url.clone()),
        instalador_bytes: instalador.and_then(|a| a.size),
        sha256sums_url: sha.map(|a| a.browser_download_url.clone()),
    })
}

/// Baixa o instalador oficial da release, valida o hash SHA-256 contra `SHA256SUMS.txt`
/// e grava o arquivo verificado em uma pasta temporária.
pub fn baixar_e_verificar_instalador(
    info: &InfoAtualizacao,
    progresso: Option<&ProgressoDownload>,
) -> Result<ResultadoDownload, String> {
    let permitir_http_local = env::var("CALCULO_RS_UPDATE_URL")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    baixar_e_verificar_instalador_interno(info, progresso, permitir_http_local)
}

pub fn baixar_e_verificar_instalador_interno(
    info: &InfoAtualizacao,
    progresso: Option<&ProgressoDownload>,
    permitir_http_local: bool,
) -> Result<ResultadoDownload, String> {
    let nome = info
        .instalador_nome
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or("A release não possui um instalador Windows (.exe) publicado.")?;
    let url_exe = info
        .instalador_url
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or("URL do instalador ausente na release.")?;
    let url_sha = info
        .sha256sums_url
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or("A release não possui SHA256SUMS.txt; atualização bloqueada por segurança.")?;

    if nome.contains('/') || nome.contains('\\') || nome.contains("..") {
        return Err("Nome de arquivo do instalador inválido.".into());
    }

    if let Some(p) = progresso {
        p.definir_etapa("Baixando SHA256SUMS.txt...");
    }
    let mut sha_buf = Vec::new();
    http_get_para_escritor(
        url_sha,
        false,
        permitir_http_local,
        MAX_API_BYTES,
        &mut sha_buf,
        None,
    )?;
    let sha_txt = String::from_utf8(sha_buf)
        .map_err(|_| "SHA256SUMS.txt não está em UTF-8 válido.".to_owned())?;
    let sha_esperado = parse_sha256sums(&sha_txt, nome)
        .ok_or_else(|| format!("SHA-256 para '{nome}' não encontrado em SHA256SUMS.txt."))?;

    let dir_temp = env::temp_dir().join("calculo-rs-update");
    fs::create_dir_all(&dir_temp)
        .map_err(|e| format!("Não foi possível criar pasta temporária: {e}"))?;
    let destino_final = dir_temp.join(nome);
    let destino_part = dir_temp.join(format!("{nome}.part"));
    let _ = fs::remove_file(&destino_part);

    if let Some(p) = progresso {
        p.definir_etapa(format!("Baixando {nome}..."));
        p.atualizar_bytes(0, info.instalador_bytes);
    }

    let mut arquivo = fs::File::create(&destino_part)
        .map_err(|e| format!("Falha ao criar arquivo temporário: {e}"))?;
    let mut hasher = Sha256::new();
    let mut writer = HashingWriter {
        inner: &mut arquivo,
        hasher: &mut hasher,
        bytes: 0,
    };

    let res = http_get_para_escritor(
        url_exe,
        false,
        permitir_http_local,
        MAX_INSTALADOR_BYTES,
        &mut writer,
        progresso,
    );
    let total_bytes = writer.bytes;
    drop(arquivo);
    if let Err(e) = res {
        let _ = fs::remove_file(&destino_part);
        return Err(e);
    }

    if let Some(p) = progresso {
        p.definir_etapa("Verificando integridade SHA-256...");
    }
    let sha_calculado = hex_lower(&hasher.finalize());
    if sha_calculado != sha_esperado {
        let _ = fs::remove_file(&destino_part);
        return Err(format!(
            "Falha na verificação SHA-256 do instalador (esperado {}, obtido {}). Arquivo descartado.",
            &sha_esperado[..16],
            &sha_calculado[..16]
        ));
    }

    let _ = fs::remove_file(&destino_final);
    fs::rename(&destino_part, &destino_final)
        .map_err(|e| format!("Falha ao finalizar instalador baixado: {e}"))?;

    Ok(ResultadoDownload {
        caminho_instalador: destino_final,
        sha256: sha_calculado,
        bytes: total_bytes,
    })
}

/// Inicia o instalador verificado em modo silencioso e desacoplado (usado pela GUI antes de encerrar).
pub fn iniciar_instalacao_atualizacao(
    instalador: &Path,
    pasta_destino: &Path,
    reabrir_app: bool,
) -> Result<(), String> {
    if !cfg!(target_os = "windows") {
        return Err("A instalação automática via .exe está disponível apenas no Windows.".into());
    }
    let pid = std::process::id().to_string();
    let mut cmd = Command::new(instalador);
    cmd.args([
        "--silencioso",
        "--pasta",
        &pasta_destino.to_string_lossy(),
        "--aguardar-pid",
        &pid,
    ]);
    if reabrir_app {
        cmd.arg("--reabrir");
    } else {
        cmd.arg("--sem-abrir");
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn()
        .map_err(|e| format!("Falha ao iniciar o instalador de atualização: {e}"))?;
    Ok(())
}

/// Executa o instalador verificado de forma síncrona (usado pela CLI para aguardar a conclusão
/// sem risco de encerramento precoce do processo filho; a troca atômica `.new`/`.old` permite
/// substituir `calculo-rs.exe` em execução no Windows).
pub fn executar_instalacao_atualizacao(
    instalador: &Path,
    pasta_destino: &Path,
    reabrir_app: bool,
) -> Result<(), String> {
    if !cfg!(target_os = "windows") {
        return Err("A instalação automática via .exe está disponível apenas no Windows.".into());
    }
    let mut cmd = Command::new(instalador);
    cmd.args(["--silencioso", "--pasta", &pasta_destino.to_string_lossy()]);
    if reabrir_app {
        cmd.arg("--reabrir");
    } else {
        cmd.arg("--sem-abrir");
    }
    let status = cmd
        .status()
        .map_err(|e| format!("Falha ao executar o instalador de atualização: {e}"))?;
    if !status.success() {
        return Err(format!(
            "O instalador de atualização encerrou com erro ({status})."
        ));
    }
    Ok(())
}

/// Abre uma URL HTTPS segura no navegador padrão do sistema.
pub fn abrir_url_navegador(url: &str) {
    if !url.starts_with("https://github.com/") {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = Command::new("cmd.exe")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

struct HashingWriter<'a, W: Write> {
    inner: &'a mut W,
    hasher: &'a mut Sha256,
    bytes: u64,
}

impl<W: Write> Write for HashingWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(url: &str, permitir_http_local: bool) -> Result<ParsedUrl, String> {
    let (https, resto) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("Esquema de URL não suportado: {url}"));
    };

    let (autoridade, path) = match resto.find('/') {
        Some(i) => (&resto[..i], &resto[i..]),
        None => (resto, "/"),
    };
    if autoridade.is_empty() || autoridade.contains('@') {
        return Err(format!("Host inválido na URL: {url}"));
    }
    let (host, port) = match autoridade.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) => {
            let port_num: u16 = p
                .parse()
                .map_err(|_| format!("Porta inválida na URL: {url}"))?;
            (h.to_owned(), port_num)
        }
        _ => (autoridade.to_owned(), if https { 443 } else { 80 }),
    };

    if !https {
        let local =
            host.eq_ignore_ascii_case("127.0.0.1") || host.eq_ignore_ascii_case("localhost");
        if !(permitir_http_local && local) {
            return Err(format!(
                "Conexão HTTP sem TLS bloqueada por segurança: {url}"
            ));
        }
    }

    Ok(ParsedUrl {
        https,
        host,
        port,
        path: path.to_owned(),
    })
}

fn resolver_redirecionamento(
    atual: &ParsedUrl,
    location: &str,
    permitir_http_local: bool,
) -> Result<ParsedUrl, String> {
    let loc = location.trim();
    let destino = if loc.starts_with("https://") || loc.starts_with("http://") {
        parse_url(loc, permitir_http_local)?
    } else if loc.starts_with('/') {
        ParsedUrl {
            https: atual.https,
            host: atual.host.clone(),
            port: atual.port,
            path: loc.to_owned(),
        }
    } else {
        return Err(format!("Redirecionamento inválido: {loc}"));
    };

    if atual.https && !destino.https {
        return Err("Redirecionamento de HTTPS para HTTP bloqueado por segurança.".into());
    }
    Ok(destino)
}

fn host_github_confiavel(host: &str) -> bool {
    host.eq_ignore_ascii_case("api.github.com") || host.eq_ignore_ascii_case("github.com")
}

#[cfg(target_os = "windows")]
fn http_get_para_escritor<W: Write>(
    url_inicial: &str,
    modo_api_github: bool,
    permitir_http_local: bool,
    max_bytes: u64,
    saida: &mut W,
    progresso: Option<&ProgressoDownload>,
) -> Result<(), String> {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };

    type HInternet = *mut c_void;

    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
    const WINHTTP_QUERY_LOCATION: u32 = 33;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
    const WINHTTP_ADDREQ_FLAG_REPLACE: u32 = 0x8000_0000;

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            agent: *const u16,
            access_type: u32,
            proxy: *const u16,
            proxy_bypass: *const u16,
            flags: u32,
        ) -> HInternet;
        fn WinHttpSetTimeouts(
            handle: HInternet,
            resolve: i32,
            connect: i32,
            send: i32,
            receive: i32,
        ) -> i32;
        fn WinHttpSetOption(
            handle: HInternet,
            option: u32,
            buffer: *const c_void,
            buffer_len: u32,
        ) -> i32;
        fn WinHttpConnect(
            session: HInternet,
            server_name: *const u16,
            server_port: u16,
            reserved: u32,
        ) -> HInternet;
        fn WinHttpOpenRequest(
            connect: HInternet,
            verb: *const u16,
            object_name: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept_types: *const *const u16,
            flags: u32,
        ) -> HInternet;
        fn WinHttpAddRequestHeaders(
            request: HInternet,
            headers: *const u16,
            headers_len: u32,
            modifiers: u32,
        ) -> i32;
        fn WinHttpSendRequest(
            request: HInternet,
            headers: *const u16,
            headers_len: u32,
            optional: *mut c_void,
            optional_len: u32,
            total_len: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(request: HInternet, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            request: HInternet,
            info_level: u32,
            name: *const u16,
            buffer: *mut c_void,
            buffer_len: *mut u32,
            index: *mut u32,
        ) -> i32;
        fn WinHttpReadData(
            request: HInternet,
            buffer: *mut c_void,
            to_read: u32,
            read: *mut u32,
        ) -> i32;
        fn WinHttpCloseHandle(handle: HInternet) -> i32;
    }

    struct Handle(HInternet);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let agent = wide(&format!("calculo-rs/{VERSAO_ATUAL}"));
    let sess_raw = unsafe {
        let h = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if h.is_null() {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            )
        } else {
            h
        }
    };
    if sess_raw.is_null() {
        return Err(format!(
            "Falha ao inicializar WinHTTP ({})",
            std::io::Error::last_os_error()
        ));
    }
    let session = Handle(sess_raw);
    unsafe {
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 45_000);
    }

    let token = token_github();
    let mut atual = parse_url(url_inicial, permitir_http_local)?;

    for _hop in 0..8 {
        let host_w = wide(&atual.host);
        let conn_raw = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), atual.port, 0) };
        if conn_raw.is_null() {
            return Err(format!(
                "Falha ao conectar em {}: {}",
                atual.host,
                std::io::Error::last_os_error()
            ));
        }
        let conn = Handle(conn_raw);

        let verb_w = wide("GET");
        let path_w = wide(&atual.path);
        let flags = if atual.https { WINHTTP_FLAG_SECURE } else { 0 };
        let req_raw = unsafe {
            WinHttpOpenRequest(
                conn.0,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            )
        };
        if req_raw.is_null() {
            return Err(format!(
                "Falha ao abrir requisição HTTP: {}",
                std::io::Error::last_os_error()
            ));
        }
        let req = Handle(req_raw);

        let no_redirect = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        unsafe {
            WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&raw const no_redirect).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            );
        }

        let mut headers = String::new();
        if modo_api_github && host_github_confiavel(&atual.host) {
            headers.push_str("Accept: application/vnd.github+json\r\n");
            headers.push_str("X-GitHub-Api-Version: 2022-11-28\r\n");
        }
        if let Some(tok) = &token
            && host_github_confiavel(&atual.host)
        {
            headers.push_str(&format!("Authorization: Bearer {tok}\r\n"));
        }
        if !headers.is_empty() {
            let hdr_w = wide(&headers);
            unsafe {
                WinHttpAddRequestHeaders(
                    req.0,
                    hdr_w.as_ptr(),
                    u32::MAX,
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                );
            }
        }

        let sent = unsafe { WinHttpSendRequest(req.0, null(), 0, null_mut(), 0, 0, 0) };
        if sent == 0 {
            return Err(format!(
                "Sem conexão com {} ({})",
                atual.host,
                std::io::Error::last_os_error()
            ));
        }
        if unsafe { WinHttpReceiveResponse(req.0, null_mut()) } == 0 {
            return Err(format!(
                "Falha ao receber resposta de {} ({})",
                atual.host,
                std::io::Error::last_os_error()
            ));
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut status).cast::<c_void>(),
                &raw mut status_len,
                null_mut(),
            )
        } == 0
        {
            return Err("Não foi possível ler o código HTTP da resposta.".into());
        }

        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let mut loc_len: u32 = 0;
            unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    null_mut(),
                    &raw mut loc_len,
                    null_mut(),
                );
            }
            if loc_len == 0 {
                return Err(format!(
                    "Redirecionamento HTTP {status} sem cabeçalho Location."
                ));
            }
            let mut buf = vec![0u16; (loc_len as usize).div_ceil(2)];
            if unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    buf.as_mut_ptr().cast::<c_void>(),
                    &raw mut loc_len,
                    null_mut(),
                )
            } == 0
            {
                return Err("Falha ao ler cabeçalho Location.".into());
            }
            let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let loc = String::from_utf16_lossy(&buf[..n]);
            atual = resolver_redirecionamento(&atual, &loc, permitir_http_local)?;
            continue;
        }

        match status {
            200 => {}
            404 => {
                return Err(if modo_api_github {
                    "Nenhuma release publicada foi encontrada neste repositório GitHub.".into()
                } else {
                    "Arquivo da release não encontrado (HTTP 404).".into()
                });
            }
            403 | 429 => {
                return Err(
                    "Limite de requisições da API do GitHub atingido (HTTP 403/429). Tente novamente mais tarde ou defina GITHUB_TOKEN."
                        .into(),
                );
            }
            outro => {
                return Err(format!(
                    "Servidor retornou HTTP {outro} ao consultar atualização."
                ));
            }
        }

        let mut cl_buf = [0u16; 32];
        let mut cl_len = (cl_buf.len() * 2) as u32;
        let total_opt = if unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_CONTENT_LENGTH,
                null(),
                cl_buf.as_mut_ptr().cast::<c_void>(),
                &raw mut cl_len,
                null_mut(),
            )
        } != 0
        {
            let n = cl_buf.iter().position(|&c| c == 0).unwrap_or(cl_buf.len());
            String::from_utf16_lossy(&cl_buf[..n])
                .trim()
                .parse::<u64>()
                .ok()
        } else {
            None
        };
        if let Some(t) = total_opt
            && t > max_bytes
        {
            return Err(format!(
                "Arquivo excede o limite de segurança ({max_bytes} bytes)."
            ));
        }

        let mut chunk = vec![0u8; 32 * 1024];
        let mut baixados: u64 = 0;
        loop {
            let mut lidos: u32 = 0;
            if unsafe {
                WinHttpReadData(
                    req.0,
                    chunk.as_mut_ptr().cast::<c_void>(),
                    chunk.len() as u32,
                    &raw mut lidos,
                )
            } == 0
            {
                return Err(format!(
                    "Erro durante o download ({})",
                    std::io::Error::last_os_error()
                ));
            }
            if lidos == 0 {
                break;
            }
            baixados += u64::from(lidos);
            if baixados > max_bytes {
                return Err(format!(
                    "Download excedeu o limite de segurança ({max_bytes} bytes)."
                ));
            }
            saida
                .write_all(&chunk[..lidos as usize])
                .map_err(|e| format!("Erro ao gravar dados baixados: {e}"))?;
            if let Some(p) = progresso {
                p.atualizar_bytes(baixados, total_opt);
            }
        }
        saida
            .flush()
            .map_err(|e| format!("Erro ao finalizar gravação: {e}"))?;
        return Ok(());
    }

    Err("Número máximo de redirecionamentos HTTP excedido.".into())
}

#[cfg(not(target_os = "windows"))]
fn http_get_para_escritor<W: Write>(
    url_inicial: &str,
    modo_api_github: bool,
    permitir_http_local: bool,
    max_bytes: u64,
    saida: &mut W,
    progresso: Option<&ProgressoDownload>,
) -> Result<(), String> {
    let parsed = parse_url(url_inicial, permitir_http_local)?;
    let mut cmd = Command::new("curl");
    cmd.args([
        "-fsSL",
        "--max-time",
        "45",
        "--max-filesize",
        &max_bytes.to_string(),
        "-A",
        &format!("calculo-rs/{VERSAO_ATUAL}"),
    ]);
    if modo_api_github && host_github_confiavel(&parsed.host) {
        cmd.args(["-H", "Accept: application/vnd.github+json"]);
    }
    cmd.arg(url_inicial);
    let out = cmd
        .output()
        .map_err(|e| format!("Falha ao executar curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Falha ao consultar {url_inicial}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    saida
        .write_all(&out.stdout)
        .map_err(|e| format!("Erro ao gravar resposta: {e}"))?;
    if let Some(p) = progresso {
        let len = out.stdout.len() as u64;
        p.atualizar_bytes(len, Some(len));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn compara_versoes_semver_corretamente() {
        assert_eq!(comparar_versoes("0.1.0", "0.2.0"), Ordering::Less);
        assert_eq!(comparar_versoes("0.1.0", "v0.1.0"), Ordering::Equal);
        assert_eq!(comparar_versoes("0.2.0", "0.10.0"), Ordering::Less);
        assert_eq!(comparar_versoes("1.0.0-rc.1", "1.0.0"), Ordering::Less);
        assert_eq!(comparar_versoes("1.0.0", "0.9.9"), Ordering::Greater);
    }

    #[test]
    fn interpreta_sha256sums_e_rejeita_formato_invalido() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        let txt = format!(
            "# comentario\n{h1}  calculo-rs-Instalador-0.2.0-x64.exe\n{h2} *calculo-rs-0.2.0-windows-x64-portatil.zip\n"
        );
        assert_eq!(
            parse_sha256sums(&txt, "calculo-rs-Instalador-0.2.0-x64.exe").as_deref(),
            Some(h1.as_str())
        );
        assert_eq!(
            parse_sha256sums(&txt, "CALCULO-RS-0.2.0-WINDOWS-X64-PORTATIL.ZIP").as_deref(),
            Some(h2.as_str())
        );
        assert_eq!(parse_sha256sums(&txt, "inexistente.exe"), None);
    }

    #[test]
    fn bloqueia_http_externo_e_downgrade_de_redirecionamento() {
        assert!(parse_url("http://example.com/file.exe", false).is_err());
        assert!(parse_url("http://example.com/file.exe", true).is_err());
        assert!(parse_url("http://127.0.0.1:8080/ok", true).is_ok());
        let https = parse_url("https://github.com/a/b", true).unwrap();
        assert!(resolver_redirecionamento(&https, "http://127.0.0.1/x", true).is_err());
    }

    #[test]
    fn fluxo_local_verifica_release_baixa_e_valida_sha256() {
        let payload = b"MZ-instalador-simulado-calculo-rs-v9.9.9".to_vec();
        let sha_ok = hex_lower(&Sha256::digest(&payload));
        let sha_bad = "0".repeat(64);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let payload_srv = payload.clone();
        let sha_ok_srv = sha_ok.clone();
        let sha_bad_srv = sha_bad.clone();
        let handle = thread::spawn(move || {
            for _ in 0..5 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut req = [0u8; 2048];
                let n = stream.read(&mut req).unwrap_or(0);
                let first = String::from_utf8_lossy(&req[..n]);
                let path = first
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (status, ctype, body): (&str, &str, Vec<u8>) = match path {
                    "/releases/latest" => {
                        let json = serde_json::json!({
                            "tag_name": "v9.9.9",
                            "name": "calculo-rs v9.9.9",
                            "body": "Novidades de teste",
                            "html_url": "https://github.com/harvesterOE/calculo-rs/releases/tag/v9.9.9",
                            "published_at": "2026-12-28T20:00:00Z",
                            "assets": [
                                {
                                    "name": "calculo-rs-Instalador-9.9.9-x64.exe",
                                    "browser_download_url": format!("http://{addr}/dl/instalador.exe"),
                                    "size": payload_srv.len()
                                },
                                {
                                    "name": "SHA256SUMS.txt",
                                    "browser_download_url": format!("http://{addr}/dl/SHA256SUMS.txt"),
                                    "size": 120
                                }
                            ]
                        });
                        ("200 OK", "application/json", json.to_string().into_bytes())
                    }
                    "/dl/SHA256SUMS.txt" => (
                        "200 OK",
                        "text/plain",
                        format!("{sha_ok_srv}  calculo-rs-Instalador-9.9.9-x64.exe\n").into_bytes(),
                    ),
                    "/dl/SHA256SUMS_BAD.txt" => (
                        "200 OK",
                        "text/plain",
                        format!("{sha_bad_srv}  calculo-rs-Instalador-9.9.9-x64.exe\n")
                            .into_bytes(),
                    ),
                    "/dl/instalador.exe" => {
                        ("200 OK", "application/octet-stream", payload_srv.clone())
                    }
                    _ => ("404 Not Found", "text/plain", b"not found".to_vec()),
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(&body);
            }
        });

        let info = verificar_atualizacao_em_url(
            &format!("http://{addr}/releases/latest"),
            REPO_PADRAO,
            true,
        )
        .unwrap();
        assert!(info.disponivel);
        assert_eq!(info.versao_remota, "9.9.9");

        let prog = ProgressoDownload::novo("Iniciando...");
        let dl = baixar_e_verificar_instalador_interno(&info, Some(&prog), true).unwrap();
        assert_eq!(dl.sha256, sha_ok);
        assert_eq!(dl.bytes, payload.len() as u64);
        assert!(dl.caminho_instalador.is_file());
        let _ = fs::remove_file(&dl.caminho_instalador);

        // Deve rejeitar SHA-256 adulterado
        let mut info_bad = info.clone();
        info_bad.sha256sums_url = Some(format!("http://{addr}/dl/SHA256SUMS_BAD.txt"));
        let err = baixar_e_verificar_instalador_interno(&info_bad, None, true).unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");

        let _ = handle.join();
    }
}
