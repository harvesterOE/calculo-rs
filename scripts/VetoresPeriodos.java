import java.util.Date;
import java.time.LocalDate;
import java.time.ZoneOffset;
import br.jus.trt8.pjecalc.base.comum.Periodo;
import br.jus.trt8.pjecalc.negocio.comum.rotinasdecalculo.*;
import br.jus.trt8.pjecalc.negocio.constantes.*;
import br.jus.trt8.pjecalc.negocio.dominio.calculo.Calculo;
import br.jus.trt8.pjecalc.negocio.dominio.termo.*;
import br.jus.trt8.pjecalc.negocio.dominio.verbacalculo.Calculada;

public class VetoresPeriodos {
    static Date data(String s) {
        return Date.from(LocalDate.parse(s).atStartOfDay().toInstant(ZoneOffset.UTC));
    }
    public static void main(String[] args) {
        for (String fim : new String[]{"2021-02-26", "2021-02-27", "2043-02-28"}) {
            var p = new Periodo(data("2020-02-29"), data(fim));
            var a = new CalculoDaQuantidadeApuradaDoPrazoAvisoPrevio(p);
            a.executar();
            System.out.println("aviso " + fim + " " + a.getQuantidade());
        }
        for (var fim : new String[]{"2017-11-10", "2017-11-11"}) {
            for (int faltas : new int[]{5,6,7,8,14,15,23,24,32,33}) {
                var f = CalculoDoPrazoDeFerias.getInstance().parametros(
                    data(fim), RegimeDoContratoEnum.PARCIAL, faltas);
                f.executar();
                System.out.println("prazo " + fim + " " + faltas + " " + f.getResultado());
            }
        }
        Date inicio = data("2024-01-31");
        for (var fim : new String[]{"2024-03-13","2024-03-14","2024-04-13","2024-04-14"}) {
            var periodo = new Periodo(inicio, data(fim));
            Calculo c = new Calculo();
            c.setDataAdmissao(inicio);
            c.setDataDemissao(data(fim));
            c.setProjetaAvisoIndenizado(false);
            c.setLimitarAvosAoPeriodoDoCalculo(false);
            c.setFaltas(null);
            var v = new Calculada(c);
            v.setPeriodoInicial(inicio);
            var p = new ParametroDoTermo(c, v, periodo, null, null, periodo, null);
            var q = new Quantidade();
            q.setTipo(TipoDeQuantidadeEnum.AVOS);
            v.setOcorrenciaDePagamento(OcorrenciaDePagamentoEnum.PERIODO_AQUISITIVO);
            var ferias = q.resolverValor(p);
            v.setOcorrenciaDePagamento(OcorrenciaDePagamentoEnum.DEZEMBRO);
            var decimo = q.resolverValor(p);
            var meses = c.obterQuantidadeDeMesesEntreAdmissaoEDemissaoParaSeguroDesemprego();
            System.out.println("avos " + fim + " " + ferias + " " + decimo + " " + meses);
        }
    }
}
