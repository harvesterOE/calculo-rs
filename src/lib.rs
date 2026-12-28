pub mod motor;
pub mod periodos;
pub mod tabelas;

pub mod api;
pub mod atualizacao;
pub mod auditoria;
pub mod autoupdate;
pub mod beneficios;
pub mod comparar;
pub mod conformidade;
pub mod encargos;
pub mod falencia;
pub mod fechamento;
pub mod horas;
pub mod importar;
pub mod indices;
pub mod jornada;
pub mod lote;
pub mod mcp;
pub mod pdf_export;
pub mod pjc;
pub mod pjc_export;

#[cfg(feature = "gui")]
pub mod gui;
