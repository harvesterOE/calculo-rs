import java.math.BigDecimal;
import java.time.LocalDate;
import java.time.ZoneOffset;
import java.util.*;
import br.jus.trt8.pjecalc.negocio.comum.rotinasdecalculo.CalculadorDeIndices;
import br.jus.trt8.pjecalc.negocio.dominio.indices.api.IndiceDeCalculo;
import br.jus.trt8.pjecalc.negocio.dominio.indices.inpc.IndiceINPC;
import br.jus.trt8.pjecalc.negocio.dominio.indices.selic.IndiceSelicDiaria;
import br.jus.trt8.pjecalc.negocio.dominio.indices.selic.IndiceSelicFazenda;
import br.jus.trt8.pjecalc.negocio.dominio.juros.taxalegal.JurosTaxaLegal;

// Vetores de controle de acumulação com taxas oficiais de 2026 do pacote TRT8.
public class Indices {
    static Date d(String iso) {
        return Date.from(LocalDate.parse(iso).atStartOfDay().toInstant(ZoneOffset.UTC));
    }
    static String fmt(Date dt) {
        return dt.toInstant().atZone(ZoneOffset.UTC).toLocalDate().toString();
    }
    static void imprimir(String tag, List<IndiceDeCalculo> lista) {
        List<IndiceDeCalculo> copia = new ArrayList<>(lista);
        Collections.reverse(copia);
        for (IndiceDeCalculo it : copia) {
            System.out.println(tag + " " + fmt(it.getCompetencia()) + " "
                + it.getValorAcumulado().stripTrailingZeros().toPlainString());
        }
    }
    public static void main(String[] args) {
        String[][] inpcDados = {
            {"2026-01-01", "0.39"}, {"2026-02-01", "0.56"}, {"2026-03-01", "0.91"},
            {"2026-04-01", "0.81"}, {"2026-05-01", "0.65"}, {"2026-06-01", "0.14"},
            {"2026-07-01", "-0.01"}, {"2026-08-01", "-0.32"}, {"2026-09-01", "0.82"}
        };
        List<IndiceINPC> inpc = new ArrayList<>();
        for (String[] r : inpcDados) inpc.add(new IndiceINPC(d(r[0]), new BigDecimal(r[1])));
        imprimir("inpc_normal", CalculadorDeIndices.calcularIndiceAcumulado(inpc));
        imprimir("inpc_sem_neg", CalculadorDeIndices.obterTabelaDeIndicesIgnorandoTaxasNegativas(inpc));

        String[][] selicFazDados = {
            {"2026-01-01", "1.16"}, {"2026-02-01", "1"}, {"2026-03-01", "1.21"},
            {"2026-04-01", "1.09"}, {"2026-05-01", "1.07"}, {"2026-06-01", "1.12"},
            {"2026-07-01", "1.22"}, {"2026-08-01", "1.09"}, {"2026-09-01", "1.08"}
        };
        List<IndiceSelicFazenda> sf = new ArrayList<>();
        for (String[] r : selicFazDados) sf.add(new IndiceSelicFazenda(d(r[0]), new BigDecimal(r[1])));
        imprimir("selic_fazenda", CalculadorDeIndices.calcularIndiceAcumuladoComSomas(sf, Boolean.FALSE));

        String[][] selicDiaDados = {
            {"2026-01-01", "0"}, {"2026-01-02", "0.055131"}, {"2026-01-03", "0"},
            {"2026-01-04", "0"}, {"2026-01-05", "0.055131"}, {"2026-01-06", "0.055131"},
            {"2026-01-07", "0.055131"}, {"2026-01-08", "0.055131"}, {"2026-01-09", "0.055131"},
            {"2026-01-10", "0"}
        };
        List<IndiceSelicDiaria> sd = new ArrayList<>();
        for (String[] r : selicDiaDados) sd.add(new IndiceSelicDiaria(d(r[0]), new BigDecimal(r[1])));
        imprimir("selic_diaria", CalculadorDeIndices.calcularIndiceAcumulado(sd));

        String[][] taxaLegalDados = {
            {"2026-01-01", "0.03121"}, {"2026-01-02", "0.03121"}, {"2026-01-03", "0.03121"},
            {"2026-01-04", "0.03121"}, {"2026-01-05", "0.03121"}, {"2026-01-06", "0.03121"},
            {"2026-01-07", "0.03121"}, {"2026-01-08", "0.03121"}, {"2026-01-09", "0.03121"},
            {"2026-01-10", "0.03121"}
        };
        List<JurosTaxaLegal> tl = new ArrayList<>();
        for (String[] r : taxaLegalDados) tl.add(new JurosTaxaLegal(d(r[0]), new BigDecimal(r[1])));
        imprimir("taxa_legal", CalculadorDeIndices.calcularIndiceAcumuladoComSomas(tl, Boolean.TRUE));
    }
}
