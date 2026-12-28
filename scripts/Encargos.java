import java.math.BigDecimal;
import java.sql.Date;
import br.jus.trt8.pjecalc.negocio.dominio.inss.seguradoempregado.TabelaPrevidenciariaSeguradoEmpregado;
import br.jus.trt8.pjecalc.negocio.dominio.inss.faixas.*;
import br.jus.trt8.pjecalc.negocio.dominio.irpf.TabelaIrpf;
import br.jus.trt8.pjecalc.negocio.dominio.irpf.faixas.*;
import br.jus.trt8.pjecalc.negocio.dominio.calculo.irpf.OcorrenciaDeIrpf;
import br.jus.trt8.pjecalc.base.comum.Utils;

// Parâmetros extraídos do pacote TRT8, competência 2026-01.
public class Encargos {
    static BigDecimal n(String valor) {return new BigDecimal(valor);}
    public static void main(String[] args) {
        Date mes = Date.valueOf("2026-01-01");
        TabelaPrevidenciariaSeguradoEmpregado t = new TabelaPrevidenciariaSeguradoEmpregado(mes);
        t.setPrimeiraFaixaPrevidenciaria(new PrimeiraFaixaPrevidenciaria(n("0"),n("1621"),n("7.5")));
        t.setSegundaFaixaPrevidenciaria(new SegundaFaixaPrevidenciaria(n("1621.01"),n("2902.84"),n("9")));
        t.setTerceiraFaixaPrevidenciaria(new TerceiraFaixaPrevidenciaria(n("2902.85"),n("4354.27"),n("12")));
        t.setQuartaFaixaPrevidenciaria(new QuartaFaixaPrevidenciaria(n("4354.28"),null,n("14")));
        t.setQuintaFaixaPrevidenciaria(null);
        t.setValorTetoMaximo(n("988.09"));
        t.setValorTetoBeneficio(n("8475.55"));
        TabelaIrpf ir = new TabelaIrpf();
        ir.setCompetencia(mes);
        ir.setValorDeducaoPorDependente(n("189.59"));
        ir.setPrimeiraFaixaFiscal(new PrimeiraFaixaFiscal(n("0"),n("2428.8"),n("0"),n("0")));
        ir.setSegundaFaixaFiscal(new SegundaFaixaFiscal(n("2428.81"),n("2826.65"),n("7.5"),n("182.16")));
        ir.setTerceiraFaixaFiscal(new TerceiraFaixaFiscal(n("2826.66"),n("3751.05"),n("15"),n("394.16")));
        ir.setQuartaFaixaFiscal(new QuartaFaixaFiscal(n("3751.06"),n("4664.68"),n("22.5"),n("675.49")));
        ir.setQuintaFaixaFiscal(new QuintaFaixaFiscal(n("4664.69"),null,n("27.5"),n("908.73")));
        ir.setValorTetoFaixaIsencao(n("5000"));
        ir.setValorTetoFaixaReducao(n("7350"));
        ir.setValorParcelaFaixaReducao(n("978.62"));
        for (String input : "0 1621 1621.01 2200 2902.84 3000 4354.27 5000 5000.01 6000 7349.99 7350 8475.54 8475.55 10000".split(" ")) {
            BigDecimal renda=n(input);
            BigDecimal base=renda.min(t.getValorTetoBeneficio());
            BigDecimal inss=Utils.arredondarValorMonetario(Utils.aplicarTaxa(t.obterAliquotaParaValor(base),base));
            OcorrenciaDeIrpf o = new OcorrenciaDeIrpf();
            o.setValorVerbas(renda);
            o.setValorJuros(n("0"));
            o.setValorContribuicaoSocial(inss);
            o.atualizarValoresDaTabela(ir);
            o.atualizaBase();
            FaixaFiscal f = ir.obterFaixaParaValor(o.getValorBase());
            o.setValorInicialFaixa(f.getValorInicial());
            o.setValorAliquota(f.getAliquota());
            o.setValorDeducao(f.getDeducao());
            o.atualizaValorDevido();
            System.out.println(input+" "+inss+" "+o.getValorBase()+" "+Utils.arredondarValorMonetario(o.getValorDevido()));
        }
        // Vetores RRA (art. 12-A Lei 7.713/88): bruto meses dependentes outras_deducoes
        String[][] rra = {
            {"30000.00", "12", "0", "2500.00"},
            {"60000.00", "12", "0", "5000.00"},
            {"72000.00", "12", "2", "6000.00"},
            {"88200.00", "12", "0", "8000.00"},
            {"120000.00", "12", "1", "10000.00"},
            {"150000.00", "24", "2", "12000.00"},
            {"200000.00", "24", "0", "0.00"}
        };
        for (String[] caso : rra) {
            int meses = Integer.parseInt(caso[1]);
            int deps = Integer.parseInt(caso[2]);
            BigDecimal m = new BigDecimal(meses);
            OcorrenciaDeIrpf o = new OcorrenciaDeIrpf();
            o.setQuantidadeCompetencias(meses);
            o.setValorVerbas(n(caso[0]));
            o.setValorJuros(n("0"));
            o.setValorContribuicaoSocial(n(caso[3]));
            if (deps > 0) {
                o.setValorDependentes(ir.getValorDeducaoPorDependente().multiply(new BigDecimal(deps), Utils.CONTEXTO_MATEMATICO));
            }
            o.atualizarValoresDaTabela(ir);
            o.atualizaBase();
            FaixaFiscal f = ir.obterFaixaParaValor(o.getValorBase(), m);
            BigDecimal ini = f.getValorInicial().subtract(n("0.01"), Utils.CONTEXTO_MATEMATICO)
                .multiply(m, Utils.CONTEXTO_MATEMATICO).add(n("0.01"), Utils.CONTEXTO_MATEMATICO);
            if (ini.compareTo(BigDecimal.ZERO) < 0) ini = BigDecimal.ZERO;
            o.setValorInicialFaixa(ini);
            o.setValorAliquota(f.getAliquota());
            o.setValorDeducao(f.getDeducao().multiply(m, Utils.CONTEXTO_MATEMATICO));
            o.atualizaValorDevido();
            System.out.println("rra " + caso[0] + " " + meses + " " + deps + " " + caso[3] + " "
                + o.getValorBase() + " " + Utils.arredondarValorMonetario(o.getValorDevido()));
        }
    }
}
