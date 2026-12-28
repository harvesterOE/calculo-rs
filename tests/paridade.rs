use bigdecimal::BigDecimal;
use calculo_rs::motor::calcular;
use serde_json::json;

#[test]
fn compara_256_cenarios_com_java_2160() {
    let casos = include_str!("referencia.txt");
    assert_eq!(casos.lines().count(), 256);
    for (i, linha) in casos.lines().enumerate() {
        let (entrada, referencia) = linha.split_once(" | ").unwrap();
        let x: Vec<_> = entrada.split_whitespace().collect();
        let esperado: Vec<_> = referencia.split_whitespace().collect();
        let dados = json!({
            "ocorrencias":[{"verba":"v","competencia":"2026-01",
                "formula":{"tipo":"calculada","base":x[0],"divisor":x[1],"multiplicador":x[2],"quantidade":x[3],"dobra":x[4]=="true"},
                "pago":x[5],"zerar_negativo":x[6]=="true","ativo":x[7]=="true","indice":x[8],"juros_percentual":x[12]}],
            "fgts":[{"competencia":"2026-01","bases":["v"],"base_historico":x[9],"aliquota":x[10],"depositado":x[11]}]});
        let r = calcular(&serde_json::from_value(dados).unwrap()).unwrap();
        let v = &r["ocorrencias"][0];
        let f = &r["depositos"][0];
        let saida = [
            &v["devido"],
            &v["diferenca"],
            &v["corrigido"],
            &f["devido"],
            &f["diferenca"],
            &v["juros"],
        ];
        assert_eq!(esperado.len(), saida.len());
        for (j, (a, b)) in saida.iter().zip(esperado).enumerate() {
            assert_eq!(
                a.as_str().unwrap().parse::<BigDecimal>().unwrap(),
                b.parse::<BigDecimal>().unwrap(),
                "caso {}, coluna {}: {}",
                i + 1,
                j + 1,
                entrada
            );
        }
    }
}
