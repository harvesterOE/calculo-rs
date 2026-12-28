//! Uma ocorrência nominal, sem decisão sobre direito, juros ou correção.
use crate::motor::{competencia, contexto, exato, positivo, reais};
use crate::tabelas::Pacote;
use bigdecimal::{BigDecimal as D, Zero};
use chrono::{Datelike, Months, NaiveDate};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Tipo {
    SalarioFamilia,
    SeguroDesemprego,
    SeguroDomestico,
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct Beneficio {
    pub tipo: Tipo,
    /// Mês do salário-família ou da demissão no seguro, AAAA-MM.
    pub competencia: String,
    /// Remuneração mensal ou média do seguro já apurada. Omitir em seguro_domestico.
    pub remuneracao: Option<String>,
    /// Filhos habilitados no mês ou número de parcelas do seguro.
    pub quantidade: u16,
    /// Condições pessoais de elegibilidade confirmadas por quem fornece os dados.
    pub elegivel: bool,
    /// Data AAAA-MM-DD para proporcionalidade do salário-família, se aplicável.
    pub admissao: Option<String>,
    /// Data AAAA-MM-DD para proporcionalidade do salário-família, se aplicável.
    pub demissao: Option<String>,
}

fn valor(r: &Value, campo: &str) -> Result<D, String> {
    let s = r[campo]
        .as_str()
        .ok_or_else(|| format!("Falta o campo numérico {campo} na tabela."))?;
    positivo(s, campo)
}

fn data(s: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .filter(|d| d.to_string() == s)
        .ok_or_else(|| "Data inválida. Use AAAA-MM-DD.".into())
}

fn proporcoes(b: &Beneficio) -> Result<Vec<(u32, u32)>, String> {
    let primeiro = data(&format!("{}-01", b.competencia))?;
    let ultimo = primeiro
        .checked_add_months(Months::new(1))
        .and_then(|d| d.pred_opt())
        .ok_or("Mês inválido.")?;
    let admissao = b.admissao.as_deref().map(data).transpose()?;
    let demissao = b.demissao.as_deref().map(data).transpose()?;
    if admissao.is_some_and(|d| d > ultimo)
        || demissao.is_some_and(|d| d < primeiro)
        || matches!((admissao, demissao), (Some(a), Some(d)) if a > d)
    {
        return Err("Intervalo do contrato incompatível com a competência.".into());
    }
    let divisor = ultimo.day().min(30);
    let mut fatores = Vec::new();
    // Há dois testes independentes no bytecode, até se ambos os eventos
    // ocorrem na mesma competência. Cada multiplicação usa precisão de 38 dígitos.
    if let Some(a) = admissao.filter(|a| *a >= primeiro) {
        fatores.push(((ultimo.day() - a.day() + 1).min(30), divisor));
    }
    if let Some(d) = demissao.filter(|d| *d <= ultimo) {
        fatores.push((d.day().min(30), divisor));
    }
    Ok(fatores)
}

fn familia(r: &Value, base: &D, fatores: &[(u32, u32)]) -> Result<(D, Value), String> {
    for (i, faixa) in ["UM", "DOIS"].into_iter().enumerate() {
        let campo = format!("RVLFINALFAIXA{faixa}");
        if r.get(&campo)
            .ok_or("Falta o limite da faixa de salário-família.")?
            .is_null()
        {
            continue;
        }
        if *base <= valor(r, &campo)? {
            let cota = valor(r, &format!("RVLSALARIOFAIXA{faixa}"))?;
            let mut unitario = cota.clone();
            for &(dias, divisor) in fatores {
                let razao = contexto(D::from(dias) / D::from(divisor));
                unitario = contexto(razao * unitario);
            }
            return Ok((
                unitario,
                json!({"faixa":i+1, "cota_integral":exato(&cota), "proporcoes_dias_divisor":fatores}),
            ));
        }
    }
    // A tabela Java devolve null nessa situação. A API explicita o motivo.
    Ok((
        D::zero(),
        json!({"faixa":null, "motivo":"sem_faixa_aplicavel"}),
    ))
}

fn seguro(r: &Value, base: &D) -> Result<(D, Value), String> {
    let limite = match r.get("RVLFINALFAIXAUM") {
        Some(Value::Null) => D::from(9_999_999_999_999_i64),
        _ => valor(r, "RVLFINALFAIXAUM")?,
    };
    let (faixa, excedente, taxa, soma) = if base <= &limite {
        (
            1,
            base.clone(),
            valor(r, "RVLPERCENTUALFAIXAUM")?,
            D::zero(),
        )
    } else {
        (
            2,
            contexto(base - &limite),
            valor(r, "RVLPERCENTUALFAIXADOIS")?,
            valor(r, "RVLSOMAFAIXADOIS")?,
        )
    };
    let piso = valor(r, "RVLPISO")?;
    let teto = valor(r, "RVLTETO")?;
    if piso > teto || taxa > 100 {
        return Err("Piso, teto ou percentual inconsistente na tabela de seguro.".into());
    }
    let bruto = contexto(contexto(&excedente * (&taxa / D::from(100))) + &soma);
    let memoria = json!({"faixa":faixa, "base_da_faixa":exato(&excedente), "percentual":exato(&taxa),
        "soma":exato(&soma),"antes_dos_limites":exato(&bruto), "piso":exato(&piso),"teto":exato(&teto)});
    Ok((bruto.clamp(piso, teto), memoria))
}

pub fn calcular_com_pacote(b: &Beneficio, pacote: &Pacote) -> Result<Value, String> {
    competencia(&b.competencia)?;
    if b.quantidade == 0 && b.elegivel {
        return Err("Informe a quantidade de filhos habilitados ou de parcelas.".into());
    }
    if b.tipo != Tipo::SalarioFamilia && (b.admissao.is_some() || b.demissao.is_some()) {
        return Err("Para o seguro, informe apenas a competência da demissão, sem datas.".into());
    }
    let (tipo, tabela) = match b.tipo {
        Tipo::SalarioFamilia => ("salario_familia", "salario_familia"),
        Tipo::SeguroDesemprego => ("seguro_desemprego", "seguro_desemprego"),
        Tipo::SeguroDomestico => ("seguro_domestico", "salario_minimo"),
    };
    let base = match (b.tipo, b.remuneracao.as_deref()) {
        (Tipo::SeguroDomestico, Some(_)) => {
            return Err("Omita remuneracao no seguro doméstico.".into());
        }
        (Tipo::SeguroDomestico, None) => D::zero(),
        (_, Some(s)) => positivo(s, "remuneracao")?,
        _ => return Err("Informe remuneracao como texto decimal.".into()),
    };
    let fatores = proporcoes(b)?;
    let consulta = pacote.consultar(Some(tabela), Some(&b.competencia))?;
    if consulta["quantidade"] != 1 {
        return Err(format!(
            "Esperado um único registro de {tabela} em {}.",
            b.competencia
        ));
    }
    let r = &consulta["registros"][0];
    let (unitario, memoria) = if !b.elegivel {
        (D::zero(), json!({"motivo":"inelegibilidade_informada"}))
    } else {
        match b.tipo {
            Tipo::SalarioFamilia => familia(r, &base, &fatores)?,
            Tipo::SeguroDesemprego => seguro(r, &base)?,
            Tipo::SeguroDomestico => (
                valor(r, "RVLSALARIO")?,
                json!({"referencia":"salario_minimo"}),
            ),
        }
    };
    let total = contexto(&unitario * D::from(b.quantidade));
    Ok(
        json!({"tipo":tipo,"competencia":b.competencia, "tabela":consulta["tabela"], "registro":r,
        "remuneracao":b.remuneracao, "elegivel_informado":b.elegivel,"quantidade":b.quantidade,
        "valor_unitario_sem_arredondamento_monetario":exato(&unitario),
        "total":reais(&total), "memoria":memoria,
        "escopo":"Valor nominal. Elegibilidade, remuneração e quantidade informadas. Sem juros nem atualização."}),
    )
}

pub fn calcular(b: &Beneficio, bytes: &[u8]) -> Result<Value, String> {
    calcular_com_pacote(b, &Pacote::abrir(bytes)?)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn pacote() -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("AMOSTRA.sql", SimpleFileOptions::default())
            .unwrap();
        let sql = "OFFLINE
<TBTABELASALARIOFAMILIA>
 TBTABELASALARIOFAMILIA (DDTCOMPETENCIAREGISTRO,RVLFINALFAIXAUM,RVLSALARIOFAIXAUM,RVLFINALFAIXADOIS,RVLSALARIOFAIXADOIS) (to_date('02/01/2024 00:00','mm/dd/yyyy hh24:mi'),1000,58,2000,29);
</TBTABELASALARIOFAMILIA>
<TBTABELASEGURODESEMPREGO>
 TBTABELASEGURODESEMPREGO (DDTCOMPETENCIAREGISTRO,RVLFINALFAIXAUM,RVLPERCENTUALFAIXAUM,RVLPERCENTUALFAIXADOIS,RVLSOMAFAIXADOIS,RVLPISO,RVLTETO) (to_date('02/01/2024 00:00','mm/dd/yyyy hh24:mi'),2000,80,50,1600,1200,2400);
</TBTABELASEGURODESEMPREGO>
<TBSALARIOMINIMONACIONAL>
 TBSALARIOMINIMONACIONAL (DDTCOMPETENCIA,RVLSALARIO) (to_date('02/01/2024 00:00','mm/dd/yyyy hh24:mi'),1200);
</TBSALARIOMINIMONACIONAL>";
        zip.write_all(sql.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn entrada(tipo: Tipo) -> Beneficio {
        Beneficio {
            tipo,
            competencia: "2024-02".into(),
            quantidade: 2,
            elegivel: true,
            remuneracao: Some("1000".into()),
            admissao: None,
            demissao: None,
        }
    }

    #[test]
    fn exemplos_com_pacote_do_trt8() {
        let bytes = include_bytes!("../dados/trt8-20261211.idc");
        let mut b: Beneficio =
            serde_json::from_str(include_str!("../exemplos/beneficios.json")).unwrap();
        assert_eq!(calcular(&b, bytes).unwrap()["total"], "135.08");
        b.tipo = Tipo::SeguroDesemprego;
        b.remuneracao = Some("3000.00".into());
        b.quantidade = 3;
        assert_eq!(calcular(&b, bytes).unwrap()["total"], "6499.96");
        b.tipo = Tipo::SeguroDomestico;
        b.remuneracao = None;
        assert_eq!(calcular(&b, bytes).unwrap()["total"], "4863.00");
    }

    #[test]
    fn cota_por_filho_e_proporcionalidade() {
        let dados = pacote();
        let mut b = entrada(Tipo::SalarioFamilia);
        assert_eq!(calcular(&b, &dados).unwrap()["total"], "116.00");
        b.admissao = Some("2024-02-15".into());
        assert_eq!(calcular(&b, &dados).unwrap()["total"], "60.00");
        b.demissao = Some("2024-02-20".into());
        assert_eq!(calcular(&b, &dados).unwrap()["total"], "41.38");
        b.admissao = None;
        b.demissao = None;
        b.remuneracao = Some("1000.01".into());
        assert_eq!(calcular(&b, &dados).unwrap()["total"], "58.00");
        b.remuneracao = Some("2001".into());
        assert_eq!(
            calcular(&b, &dados).unwrap()["memoria"]["motivo"],
            "sem_faixa_aplicavel"
        );
    }

    #[test]
    fn seguro_aplica_limites_e_arredonda_so_o_total() {
        let dados = pacote();
        let mut b = entrada(Tipo::SeguroDesemprego);
        for (remuneracao, total) in [
            ("900", "2400.00"),
            ("2000", "3200.00"),
            ("2000.01", "3200.01"),
            ("4000", "4800.00"),
        ] {
            b.remuneracao = Some(remuneracao.into());
            assert_eq!(calcular(&b, &dados).unwrap()["total"], total);
        }
        b.elegivel = false;
        assert_eq!(calcular(&b, &dados).unwrap()["total"], "0.00");
    }

    #[test]
    fn seguro_domestico_consulta_minimo_e_valida_entrada() {
        let dados = pacote();
        let mut b = entrada(Tipo::SeguroDomestico);
        assert!(calcular(&b, &dados).is_err());
        b.remuneracao = None;
        assert_eq!(calcular(&b, &dados).unwrap()["total"], "2400.00");
        b.competencia = "2024-03".into();
        assert!(calcular(&b, &dados).is_err());
        b.tipo = Tipo::SalarioFamilia;
        b.remuneracao = Some("500".into());
        b.admissao = Some("2024-04-01".into());
        assert!(calcular(&b, &dados).is_err());
    }
}
