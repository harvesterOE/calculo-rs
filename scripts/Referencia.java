import java.math.BigDecimal;
import java.io.*;
import br.jus.trt8.pjecalc.negocio.dominio.verbacalculo.Calculada;
import br.jus.trt8.pjecalc.negocio.dominio.ocorrenciaverba.OcorrenciaDeVerba;
import br.jus.trt8.pjecalc.negocio.dominio.calculo.fgts.OcorrenciaDeFgts;
import br.jus.trt8.pjecalc.negocio.constantes.*;
import br.jus.trt8.pjecalc.base.comum.Utils;

// Comparador de testes, sem servidor, persistência ou dados reais.
public final class Referencia {
    static BigDecimal n(String s) { return new BigDecimal(s); }
    public static void main(String[] args) throws Exception {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, "UTF-8"));
        String line;
        while ((line = in.readLine()) != null) {
            String[] x = line.split(" ");
            Calculada verba = new Calculada();
            verba.setZeraValorNegativo(Boolean.valueOf(x[6]));
            OcorrenciaDeVerba v = new OcorrenciaDeVerba();
            v.setVerbaDeCalculo(verba);
            v.setValor(ValorDaVerbaEnum.CALCULADO);
            v.setBase(n(x[0]));
            v.setDivisor(n(x[1]));
            v.setMultiplicador(n(x[2]));
            v.setQuantidade(n(x[3]));
            v.setQuantidadeIntegral(n(x[3]));
            v.setDobra(Boolean.valueOf(x[4]));
            v.setPago(n(x[5]));
            v.setAtivo(Boolean.valueOf(x[7]));
            v.setIndiceAcumulado(n(x[8]));
            v.calcularValorDevido();
            OcorrenciaDeFgts f = new OcorrenciaDeFgts();
            f.setBaseHistorico(n(x[9]));
            f.setBaseVerba(v.getDiferenca());
            f.setAliquotaDoFgtsEnum(x[10].equals("8") ? AliquotaDoFgtsEnum.OITO_POR_CENTO : AliquotaDoFgtsEnum.DOIS_POR_CENTO);
            f.setDepositado(n(x[11]));
            BigDecimal juros = Utils.aplicarJuros(n(x[12]), v.getDiferencaCorrigida());
            System.out.println(String.join(" ", v.getDevido().toPlainString(), v.getDiferenca().toPlainString(),
                v.getDiferencaCorrigida().toPlainString(), f.getValorDevido().toPlainString(),
                f.getDiferenca().toPlainString(), juros.toPlainString()));
        }
    }
}
