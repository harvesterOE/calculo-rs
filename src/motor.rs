//! Cálculo por ocorrência. Quantias e fatores nunca passam por ponto flutuante.
use bigdecimal::{BigDecimal as D, RoundingMode, Zero};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU64,
};

pub(crate) type Resultado<T> = Result<T, String>;

pub(crate) fn decimal(s: &str, campo: &str) -> Resultado<D> {
    let n = s.strip_prefix('-').unwrap_or(s);
    let (a, b) = n.split_once('.').unwrap_or((n, "0"));
    if a.is_empty()
        || b.is_empty()
        || a.len() > 16
        || b.len() > 38
        || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit())
    {
        return Err(format!(
            "{campo}: use texto decimal com ponto, até 16 inteiros e 38 casas, sem expoente"
        ));
    }
    s.parse().map_err(|_| format!("{campo}: decimal inválido"))
}
pub(crate) fn positivo(s: &str, campo: &str) -> Resultado<D> {
    let d = decimal(s, campo)?;
    if d < D::zero() {
        return Err(format!("{campo}: não pode ser negativo"));
    }
    Ok(d)
}
pub(crate) fn competencia(s: &str) -> Resultado<()> {
    if s.len() != 7
        || !s.is_ascii()
        || s.as_bytes()[4] != b'-'
        || !matches!(s[..4].parse::<u16>(), Ok(1900..=2200))
        || !s[5..].bytes().all(|b| b.is_ascii_digit())
        || !matches!(s[5..].parse::<u8>(), Ok(1..=12))
    {
        return Err("competencia: use AAAA-MM entre 1900 e 2200".into());
    }
    Ok(())
}
pub(crate) fn contexto(x: D) -> D {
    x.with_precision_round(NonZeroU64::new(38).unwrap(), RoundingMode::HalfUp)
        .normalized()
}
pub(crate) fn centavos(x: &D) -> D {
    x.with_scale_round(2, RoundingMode::HalfEven)
}
pub(crate) fn reais(x: &D) -> String {
    centavos(x).to_plain_string()
}
pub(crate) fn exato(x: &D) -> String {
    x.normalized().to_plain_string()
}
fn sim() -> bool {
    true
}
fn um() -> String {
    "1".into()
}
fn zero() -> String {
    "0".into()
}

#[derive(Clone, Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct Calculo {
    /// Uma ocorrência por verba e competência. Declare as bases de reflexos antes de usá-las.
    pub ocorrencias: Vec<Ocorrencia>,
    /// Um lançamento por mês. Só as verbas indicadas em bases entram na incidência.
    #[serde(default)]
    pub fgts: Vec<Deposito>,
    /// Retorna apenas totais por verba e do cenário.
    #[serde(default)]
    pub resumo: bool,
}
#[derive(Clone, Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct Ocorrencia {
    /// Identificador curto, sem dados pessoais. Deve ser único no mês.
    pub verba: String,
    /// Mês no formato AAAA-MM.
    pub competencia: String,
    pub formula: Formula,
    /// Valor pago em reais. Padrão 0.
    #[serde(default = "zero")]
    pub pago: String,
    /// Zera a diferença se o pago superar o devido. Padrão falso.
    #[serde(default)]
    pub zerar_negativo: bool,
    #[serde(default = "sim")]
    pub ativo: bool,
    /// Incluir a diferença nos totais. Mesmo se falso ela pode servir de base para outro item.
    #[serde(default = "sim")]
    pub compor_principal: bool,
    /// Fator acumulado já aplicável ao mês, por exemplo 1.025. Padrão 1.
    #[serde(default = "um")]
    pub indice: String,
    /// Taxa acumulada em percentual aplicada à diferença corrigida. Padrão 0.
    #[serde(default = "zero")]
    pub juros_percentual: String,
}
#[derive(Clone, Deserialize, JsonSchema, Debug)]
#[serde(tag = "tipo", rename_all = "snake_case", deny_unknown_fields)]
pub enum Formula {
    /// Valor previamente apurado em reais.
    Informada { devido: String },
    /// Base / divisor × multiplicador × quantidade, com dobra opcional.
    Calculada {
        base: String,
        #[serde(default = "um")]
        divisor: String,
        #[serde(default = "um")]
        multiplicador: String,
        #[serde(default = "um")]
        quantidade: String,
        #[serde(default)]
        dobra: bool,
    },
    /// Soma das diferenças nominais indicadas no mesmo mês, seguida dos fatores informados.
    Reflexo {
        bases: Vec<String>,
        divisor: String,
        #[serde(default = "um")]
        multiplicador: String,
        quantidade: String,
        #[serde(default)]
        dobra: bool,
    },
}
#[derive(Clone, Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct Deposito {
    pub competencia: String,
    /// Percentual 2 ou 8, como texto.
    pub aliquota: String,
    /// Diferenças nominais das verbas do mês que integram a base.
    #[serde(default)]
    pub bases: Vec<String>,
    #[serde(default = "zero")]
    pub base_historico: String,
    #[serde(default = "zero")]
    pub depositado: String,
    #[serde(default = "um")]
    pub indice: String,
}
type Meses = BTreeMap<String, BTreeMap<String, D>>;
fn somar_bases(meses: &Meses, mes: &str, bases: &[String]) -> Resultado<D> {
    let mut vistos = BTreeSet::new();
    let mut total = D::zero();
    for chave in bases {
        if !vistos.insert(chave) {
            return Err(format!("bases: referência repetida a {chave}"));
        }
        total += meses
            .get(mes)
            .and_then(|m| m.get(chave))
            .ok_or_else(|| format!("bases: declare {chave} antes do uso na competência {mes}"))?;
    }
    Ok(total)
}
pub(crate) fn calcular_devido(
    base: &D,
    div: &str,
    mult: &str,
    qtd: &str,
    dobra: bool,
) -> Resultado<D> {
    let divisor = positivo(div, "divisor")?;
    if divisor.is_zero() {
        return Err("divisor: deve ser maior que zero".into());
    }
    let valor_unitario = contexto(base / &divisor);
    let valor = contexto(
        contexto(valor_unitario * decimal(mult, "multiplicador")?) * decimal(qtd, "quantidade")?,
    );
    Ok(centavos(&if dobra { contexto(valor * 2) } else { valor }))
}
fn devido(f: &Formula, mes: &str, meses: &Meses) -> Resultado<(D, Value)> {
    let (base, div, mult, qtd, dobra, origem) = match f {
        Formula::Informada { devido } => {
            let valor = decimal(devido, "devido")?;
            if valor != centavos(&valor) {
                return Err("devido: informe centavos inteiros".into());
            }
            return Ok((valor, json!({"tipo":"informada"})));
        }
        Formula::Calculada {
            base,
            divisor,
            multiplicador,
            quantidade,
            dobra,
        } => (
            decimal(base, "base")?,
            divisor,
            multiplicador,
            quantidade,
            *dobra,
            json!({"tipo":"calculada"}),
        ),
        Formula::Reflexo {
            bases,
            divisor,
            multiplicador,
            quantidade,
            dobra,
        } => {
            if bases.is_empty() {
                return Err("bases: indique ao menos uma verba".into());
            }
            (
                somar_bases(meses, mes, bases)?,
                divisor,
                multiplicador,
                quantidade,
                *dobra,
                json!({"tipo":"reflexo","bases":bases}),
            )
        }
    };
    let valor = calcular_devido(&base, div, mult, qtd, dobra)?;
    let mut memoria = origem;
    memoria["expressao"] = json!(format!(
        "{} / {div} × {mult} × {qtd} × {}",
        exato(&base),
        if dobra { 2 } else { 1 }
    ));
    Ok((valor, memoria))
}

#[derive(Default)]
struct Totais {
    nominal: D,
    corrigido: D,
    juros: D,
}
impl Totais {
    fn somar(&mut self, nominal: &D, corrigido: &D, juros: &D) {
        self.nominal += nominal;
        self.corrigido += corrigido;
        self.juros += juros;
    }
    fn json(&self) -> Value {
        json!({"diferenca":reais(&self.nominal),"corrigido":reais(&self.corrigido),
            "juros":reais(&self.juros),"com_juros":reais(&(&self.corrigido+&self.juros))})
    }
}

fn lancar(
    o: &Ocorrencia,
    meses: &mut Meses,
    geral: &mut Totais,
    por_verba: &mut BTreeMap<String, Totais>,
) -> Resultado<Value> {
    let mes = &o.competencia;
    competencia(mes)?;
    if o.verba.trim().is_empty()
        || o.verba.trim() != o.verba
        || o.verba.len() > 120
        || o.verba.chars().any(char::is_control)
    {
        return Err("verba: use de 1 a 120 bytes, sem controles ou espaços nas pontas".into());
    }
    let (valor, memoria) = devido(&o.formula, mes, meses)?;
    let pago = decimal(&o.pago, "pago")?;
    if centavos(&pago) != pago {
        return Err("pago: informe centavos inteiros".into());
    }
    let indice = positivo(&o.indice, "indice")?;
    if indice.is_zero() {
        return Err("indice: deve ser maior que zero".into());
    }
    let taxa = positivo(&o.juros_percentual, "juros_percentual")?;
    let mut dif = if o.ativo { &valor - &pago } else { D::zero() };
    if o.zerar_negativo {
        dif = dif.max(D::zero())
    }
    let corrigido = contexto(&dif * &indice);
    let juros = contexto(&corrigido * &taxa / 100);
    if meses
        .entry(mes.clone())
        .or_default()
        .insert(o.verba.clone(), dif.clone())
        .is_some()
    {
        return Err("verba repetida no mês. Use identificadores distintos".into());
    }
    if o.compor_principal {
        por_verba
            .entry(o.verba.clone())
            .or_default()
            .somar(&dif, &corrigido, &juros);
        geral.somar(&dif, &corrigido, &juros);
    }
    Ok(
        json!({"verba":o.verba,"competencia":mes,"ativo":o.ativo,"compor_principal":o.compor_principal,
        "formula":memoria,"devido":reais(&valor),"pago":reais(&pago),"diferenca":reais(&dif),
        "zerar_negativo":o.zerar_negativo,"indice":o.indice,"corrigido":exato(&corrigido),
        "juros_percentual":o.juros_percentual,"juros":exato(&juros),"com_juros":reais(&(corrigido+juros))}),
    )
}

fn depositar(f: &Deposito, meses: &Meses, totais: &mut Totais) -> Resultado<Value> {
    competencia(&f.competencia)?;
    let aliquota = match f.aliquota.as_str() {
        "2" => 2,
        "8" => 8,
        _ => return Err("aliquota: use \"2\" ou \"8\"".into()),
    };
    let historico = positivo(&f.base_historico, "base_historico")?;
    let base_verbas = somar_bases(meses, &f.competencia, &f.bases)?;
    let base = &historico + &base_verbas;
    let devido = contexto(&base * aliquota / 100);
    let pago = positivo(&f.depositado, "depositado")?;
    let dif = (&devido - &pago).max(D::zero());
    let indice = positivo(&f.indice, "indice")?;
    if indice.is_zero() {
        return Err("indice: deve ser maior que zero".into());
    }
    let atualizado = contexto(&dif * indice);
    totais.somar(&dif, &atualizado, &D::zero());
    Ok(
        json!({"competencia":f.competencia,"base_historico":f.base_historico,"bases":f.bases,
        "base_verbas":exato(&base_verbas),"base":exato(&base),"aliquota":f.aliquota,
        "devido":exato(&devido),"depositado":exato(&pago),"diferenca":exato(&dif),
        "indice":f.indice,"corrigido":exato(&atualizado)}),
    )
}

pub fn calcular(c: &Calculo) -> Resultado<Value> {
    if c.ocorrencias.is_empty() && c.fgts.is_empty() {
        return Err("informe ao menos uma ocorrência ou um depósito".into());
    }
    if c.ocorrencias.len() > 10000 || c.fgts.len() > 1200 {
        return Err("limite de 10.000 ocorrências e 1.200 lançamentos de FGTS".into());
    }
    let mut meses = Meses::new();
    let mut geral = Totais::default();
    let mut fundo = Totais::default();
    let mut por_verba = BTreeMap::new();
    let mut linhas = Vec::new();
    let mut depositos = Vec::new();
    for (i, o) in c.ocorrencias.iter().enumerate() {
        let v = lancar(o, &mut meses, &mut geral, &mut por_verba)
            .map_err(|e| format!("ocorrencias[{i}]: {e}"))?;
        if !c.resumo {
            linhas.push(v)
        }
    }
    let mut vistos = BTreeSet::new();
    for (i, f) in c.fgts.iter().enumerate() {
        if !vistos.insert(&f.competencia) {
            return Err(format!("fgts[{i}]: competência duplicada"));
        }
        let v = depositar(f, &meses, &mut fundo).map_err(|e| format!("fgts[{i}]: {e}"))?;
        if !c.resumo {
            depositos.push(v)
        }
    }
    let grupos = por_verba
        .into_iter()
        .map(|(k, v)| (k, v.json()))
        .collect::<serde_json::Map<_, _>>();
    let mut r = json!({"moeda":"BRL","quantidade_ocorrencias":c.ocorrencias.len(),"por_verba":grupos,
        "principal":geral.json(),"fgts":{"diferenca":reais(&fundo.nominal),"corrigido":reais(&fundo.corrigido)},
        "escopo":"Valores brutos. FGTS separado. Índices, juros e incidências fornecidos pelo solicitante. Sem descontos automáticos."});
    if !c.resumo {
        r["ocorrencias"] = json!(linhas);
        r["depositos"] = json!(depositos)
    }
    Ok(r)
}
