import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.math.BigDecimal;
import br.jus.trt8.pjecalc.negocio.comum.scan.meta.MetaClass;
import br.jus.trt8.pjecalc.negocio.comum.scan.proc.XMLExpScanProcessor;
import br.jus.trt8.pjecalc.negocio.dominio.calculo.Calculo;
import br.jus.trt8.pjecalc.negocio.dominio.verbacalculo.*;
import br.jus.trt8.pjecalc.negocio.dominio.ocorrenciaverba.OcorrenciaDeVerba;
import br.jus.trt8.pjecalc.negocio.constantes.*;

public class Amostra {
    static MetaClass modelo(Class<?> t, Class<?> owner, String campos) throws Exception {
        MetaClass m = new MetaClass(t.getSimpleName(), t);
        for(String nome : campos.split(" ")) m.addField(nome, null, owner.getDeclaredField(nome));
        return m;
    }
    public static void main(String[] args) throws Exception {
        Calculo c = new Calculo();
        c.setDataAdmissao(new Date(1704078000000L));
        c.setVersaoDoSistema("2.16.0");
        Calculada v = new Calculada(c);
        v.setNome("HORAS EXTRAS 50%");
        v.setComporPrincipal(LogicoEnum.SIM);
        v.setZeraValorNegativo(true);
        v.setAtivo(true);
        OcorrenciaDeVerba o = new OcorrenciaDeVerba();
        o.setVerbaDeCalculo(v);
        o.setValor(ValorDaVerbaEnum.CALCULADO);
        o.setDataInicial(new Date(1704078000000L));
        o.setDataFinal(new Date(1706670000000L));
        o.setBase(new BigDecimal("2200.00"));
        o.setDivisor(new BigDecimal("220"));
        o.setMultiplicador(new BigDecimal("1.50"));
        o.setQuantidade(new BigDecimal("10"));
        o.setDevido(new BigDecimal("150.00"));
        o.setPago(new BigDecimal("10.00"));
        o.setIndiceAcumulado(new BigDecimal("1.020"));
        v.setOcorrencias(new ArrayList<>(List.of(o)));
        c.setVerbas(new LinkedHashSet<>(List.of(v)));
        StringWriter out = new StringWriter();
        XMLExpScanProcessor p = new XMLExpScanProcessor(c,out,null);
        p.scanClass(modelo(Calculo.class, Calculo.class,"dataAdmissao dataDemissao versaoDoSistema verbas"));
        p.scanClass(modelo(Calculada.class,VerbaDeCalculo.class,"nome ativo zeraValorNegativo comporPrincipal caracteristica incidenciaINSS incidenciaFGTS gerarPrincipal ocorrencias"));
        p.scanClass(modelo(OcorrenciaDeVerba.class,OcorrenciaDeVerba.class,"dataInicial dataFinal ativo base divisor multiplicador quantidade dobra devido pago indiceAcumulado valor comporPrincipal"));
        p.process();
        Files.writeString(Path.of(args[0]),out.toString(),StandardCharsets.ISO_8859_1);
        System.out.println(out);
        System.out.println("diferenca="+o.getDiferenca());
    }
}
