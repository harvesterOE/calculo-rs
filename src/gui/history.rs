//! Histórico persistente local de cálculos abertos/salvos para a Tela Inicial (`Início`).
//!
//! Armazena até 30 cálculos recentes em JSON local (`%LOCALAPPDATA%\calculo-rs\historico.json`
//! no Windows ou `~/.local/share/calculo-rs/historico.json` em Unix), com snapshot completo
//! `CalculoImportado` para reabertura instantânea, suporte a fixar (pin), duplicar e buscar.
use crate::importar::CalculoImportado;
use chrono::DateTime;
use chrono_tz::America::Sao_Paulo;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_HISTORICO: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistroHistorico {
    pub id: String,
    pub titulo: String,
    #[serde(default)]
    pub numero_cnj: String,
    #[serde(default)]
    pub reclamante: String,
    #[serde(default)]
    pub reclamado: String,
    #[serde(default)]
    pub caminho_arquivo: Option<String>,
    pub atualizado_em: String,
    pub liquido_reclamante: String,
    pub total_reclamado: String,
    pub qtd_verbas: usize,
    #[serde(default)]
    pub fixado: bool,
    pub projeto: CalculoImportado,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ArquivoHistorico {
    versao: u32,
    registros: Vec<RegistroHistorico>,
}

/// Caminho padrão do histórico do aplicativo no perfil do usuário.
pub fn caminho_padrao() -> Option<PathBuf> {
    if let Ok(local) = env::var("LOCALAPPDATA")
        && !local.trim().is_empty()
    {
        return Some(
            PathBuf::from(local)
                .join("calculo-rs")
                .join("historico.json"),
        );
    }
    if let Ok(home) = env::var("HOME")
        && !home.trim().is_empty()
    {
        return Some(
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("calculo-rs")
                .join("historico.json"),
        );
    }
    None
}

pub fn carregar_de(path: &Path) -> Vec<RegistroHistorico> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice::<ArquivoHistorico>(&bytes)
        .map(|a| ordenar(a.registros))
        .unwrap_or_default()
}

pub fn salvar_em(path: &Path, registros: &[RegistroHistorico]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Pasta do histórico: {e}"))?;
    }
    let arq = ArquivoHistorico {
        versao: 1,
        registros: registros.to_vec(),
    };
    let json = serde_json::to_string_pretty(&arq).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| format!("Gravar histórico: {e}"))
}

pub fn carregar() -> Vec<RegistroHistorico> {
    caminho_padrao()
        .map(|p| carregar_de(&p))
        .unwrap_or_default()
}

pub fn salvar(registros: &[RegistroHistorico]) {
    if let Some(p) = caminho_padrao() {
        let _ = salvar_em(&p, registros);
    }
}

pub fn agora_br() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    DateTime::from_timestamp(secs, 0)
        .map(|dt| {
            dt.with_timezone(&Sao_Paulo)
                .format("%d/%m/%Y %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "Agora".into())
}

/// Mantém os itens fixados no topo preservando a recência dentro de cada grupo.
pub fn ordenar(mut lista: Vec<RegistroHistorico>) -> Vec<RegistroHistorico> {
    let mut fixados = Vec::new();
    let mut normais = Vec::new();
    for r in lista.drain(..) {
        if r.fixado {
            fixados.push(r);
        } else {
            normais.push(r);
        }
    }
    fixados.extend(normais);
    fixados.truncate(MAX_HISTORICO);
    fixados
}

/// Insere ou atualiza um registro no topo do histórico (preservando estado `fixado` se já existir).
pub fn registrar(lista: &mut Vec<RegistroHistorico>, mut item: RegistroHistorico) {
    if let Some(pos) = lista.iter().position(|r| {
        r.id == item.id
            || (item.caminho_arquivo.is_some() && r.caminho_arquivo == item.caminho_arquivo)
            || (!item.numero_cnj.trim().is_empty()
                && r.numero_cnj.trim() == item.numero_cnj.trim()
                && r.titulo == item.titulo)
    }) {
        item.fixado = item.fixado || lista[pos].fixado;
        lista.remove(pos);
    }
    lista.insert(0, item);
    *lista = ordenar(std::mem::take(lista));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::importar::{
        AtualizacaoImportada, ContratoImportado, EncargosImportados, FechamentoImportado,
        ProcessoImportado,
    };

    fn dummy_item(id: &str, titulo: &str) -> RegistroHistorico {
        RegistroHistorico {
            id: id.into(),
            titulo: titulo.into(),
            numero_cnj: String::new(),
            reclamante: "Maria Silva".into(),
            reclamado: "Empresa X".into(),
            caminho_arquivo: None,
            atualizado_em: "28/12/2026 15:00".into(),
            liquido_reclamante: "10000.00".into(),
            total_reclamado: "12500.00".into(),
            qtd_verbas: 4,
            fixado: false,
            projeto: CalculoImportado {
                formato_origem: "json_projeto_v2".into(),
                versao_origem: Some("0.1.0".into()),
                processo: ProcessoImportado::default(),
                contrato: ContratoImportado::default(),
                atualizacao: AtualizacaoImportada::default(),
                encargos: EncargosImportados::default(),
                fechamento: FechamentoImportado::default(),
                historico_salarial: Vec::new(),
                verbas: Vec::new(),
                fgts: Vec::new(),
                avisos: Vec::new(),
            },
        }
    }

    #[test]
    fn registra_fixa_e_persiste_historico_em_disco() {
        let mut lista = Vec::new();
        registrar(&mut lista, dummy_item("a", "Cálculo A"));
        registrar(&mut lista, dummy_item("b", "Cálculo B"));
        assert_eq!(lista[0].id, "b");
        lista[1].fixado = true;
        lista = ordenar(lista);
        assert_eq!(lista[0].id, "a");

        let tmp = env::temp_dir().join("calculo_rs_test_historico.json");
        salvar_em(&tmp, &lista).unwrap();
        let lido = carregar_de(&tmp);
        let _ = fs::remove_file(&tmp);
        assert_eq!(lido.len(), 2);
        assert_eq!(lido[0].id, "a");
        assert!(lido[0].fixado);
    }
}
