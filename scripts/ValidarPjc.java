import java.io.*;
import java.lang.reflect.*;
import java.nio.file.Files;
import java.sql.*;
import java.util.*;
import java.util.jar.*;
import javax.persistence.*;
import br.jus.trt8.pjecalc.base.comum.Utils;
import br.jus.trt8.pjecalc.negocio.comum.scan.ScanProcessorEngine;
import br.jus.trt8.pjecalc.negocio.comum.scan.meta.*;
import br.jus.trt8.pjecalc.negocio.comum.scan.proc.*;
import br.jus.trt8.pjecalc.negocio.dominio.assuntocnj.AssuntoCnj;
import br.jus.trt8.pjecalc.negocio.dominio.calculo.Calculo;
import br.jus.trt8.pjecalc.negocio.dominio.calculo.atualizacao.*;
import br.jus.trt8.pjecalc.negocio.dominio.calculo.fgts.*;
import br.jus.trt8.pjecalc.negocio.dominio.calculo.honorarios.*;
import br.jus.trt8.pjecalc.negocio.dominio.formula.*;
import br.jus.trt8.pjecalc.negocio.dominio.municipio.Municipio;
import br.jus.trt8.pjecalc.negocio.dominio.ocorrenciaverba.OcorrenciaDeVerba;
import br.jus.trt8.pjecalc.negocio.dominio.termo.ItemBaseVerba;
import br.jus.trt8.pjecalc.negocio.dominio.verbacalculo.*;

/**
 * Valida um arquivo .pjc gerado pelo calculo-rs usando o XMLImpScanProcessor oficial
 * da distribuicao PJe-Calc Cidadao 2.16.0 (sem alterar o banco nem iniciar o servidor web).
 *
 * Como XMLImpScanProcessor.toObject chama EntidadeBase.restaurar para EXT_REFERENCE
 * (Municipio), esta classe intercepta apenas a resolucao de EXT_REFERENCE conferindo o
 * codigo ICDMUNICIPIO no banco H2 oficial (somente leitura) quando fornecido como 2o arg.
 */
public class ValidarPjc {
    static void registerAll(ScanProcessor proc, String negocioJar) throws Exception {
        ScanProcessorEngine eng = new ScanProcessorEngine(proc);
        Method m = ScanProcessorEngine.class.getDeclaredMethod("classToMetaClass", Class.class);
        m.setAccessible(true);
        Field ft = ScanProcessorEngine.class.getDeclaredField("types");
        ft.setAccessible(true);
        try (JarFile jf = new JarFile(negocioJar)) {
            Enumeration<JarEntry> en = jf.entries();
            while (en.hasMoreElements()) {
                String name = en.nextElement().getName();
                if (!name.startsWith("br/jus/trt8/pjecalc/negocio/dominio/")
                        || !name.endsWith(".class")
                        || name.contains("$")) {
                    continue;
                }
                String cn = name.substring(0, name.length() - 6).replace('/', '.');
                try {
                    Class<?> cl = Class.forName(cn);
                    if (cl.isAnnotationPresent(Entity.class)
                            && ScanProcessorEngine.isInsidePackageDominio(cl.getPackage().getName())) {
                        m.invoke(eng, cl);
                    }
                } catch (Throwable ignored) {}
            }
        }
        @SuppressWarnings("unchecked")
        List<MetaType> types = (List<MetaType>) ft.get(eng);
        for (MetaType mt : types) {
            if (mt instanceof MetaEnum) {
                proc.scanEnum((MetaEnum) mt);
            } else {
                MetaClass mc = (MetaClass) mt;
                if (mc.getClazz().equals(Calculo.class)) {
                    mc.setOwner(null);
                }
                proc.scanClass(mc);
            }
        }
    }

    static void checkNotNull(Object o, String nome) {
        if (o == null) {
            throw new AssertionError("Campo obrigatorio ausente/nulo no .pjc: " + nome);
        }
    }

    static void checkMunicipioH2(String h2Path, Long cod) throws Exception {
        Class.forName("org.h2.Driver");
        try (Connection c = DriverManager.getConnection("jdbc:h2:" + h2Path + ";ACCESS_MODE_DATA=r", "pjecalc", "/pjecalc/");
             PreparedStatement ps = c.prepareStatement("SELECT SNMMUNICIPIO, SSGESTADO FROM TBMUNICIPIO WHERE ICDMUNICIPIO = ?")) {
            ps.setLong(1, cod);
            try (ResultSet rs = ps.executeQuery()) {
                if (!rs.next()) {
                    throw new AssertionError("ICDMUNICIPIO " + cod + " nao existe na tabela TBMUNICIPIO do H2 oficial!");
                }
                System.out.println("H2 Municipio verificado: " + cod + " = " + rs.getString(1) + "/" + rs.getString(2));
            }
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length < 2) {
            System.err.println("Uso: java ValidarPjc <arquivo.pjc> <pjecalc-negocio.jar> [caminho_h2_sem_ext]");
            System.exit(1);
        }
        File pjcFile = new File(args[0]);
        String negocioJar = args[1];
        String h2Path = args.length >= 3 ? args[2] : null;

        // Descompacta ZIP via Utils.unzip exatamente como ApresentadorImportacao.importarZip()!
        byte[] rawBytes = Files.readAllBytes(pjcFile.toPath());
        File xmlFile = pjcFile;
        if (rawBytes.length >= 2 && rawBytes[0] == 'P' && rawBytes[1] == 'K') {
            byte[] unzipped = Utils.unzip(rawBytes);
            if (unzipped == null || unzipped.length == 0) {
                throw new AssertionError("Utils.unzip retornou 0 bytes para arquivo .pjc ZIP!");
            }
            xmlFile = File.createTempFile("PJC_VALIDAR_", ".xml");
            xmlFile.deleteOnExit();
            Files.write(xmlFile.toPath(), unzipped);
        }

        final List<String> extRefs = new ArrayList<>();
        // Subclasse que executa o preProcess e toObject reais de XMLImpScanProcessor,
        // substituindo apenas o lookup Seam/Hibernate de EXT_REFERENCE por verificacao direta no H2.
        XMLImpScanProcessor imp = new XMLImpScanProcessor(xmlFile) {
            @Override
            public Object toObject(MetaNode node) throws Exception {
                if (MetaNodeType.EXT_REFERENCE.equals(node.getType())) {
                    String idStr = node.getIdValue();
                    extRefs.add(node.getMetaClass().getName() + ":" + idStr);
                    if (Municipio.class.equals(node.getMetaClass().getClazz())) {
                        Long cod = Long.valueOf(idStr);
                        if (h2Path != null) {
                            checkMunicipioH2(h2Path, cod);
                        }
                        Municipio m = new Municipio();
                        Field f = Municipio.class.getDeclaredField("id");
                        f.setAccessible(true);
                        f.set(m, cod);
                        return m;
                    }
                    if (AssuntoCnj.class.equals(node.getMetaClass().getClazz())) {
                        AssuntoCnj a = new AssuntoCnj(Long.valueOf(idStr));
                        return a;
                    }
                    return node.getMetaClass().getClazz().getDeclaredConstructor().newInstance();
                }
                return super.toObject(node);
            }
        };

        registerAll(imp, negocioJar);
        imp.process();
        Calculo c = imp.getCalculo();

        // 1. Campos NOT NULL de TBCALCULO
        checkNotNull(c, "Calculo");
        checkNotNull(c.getDataCriacao(), "Calculo.dataCriacao");
        checkNotNull(c.getDataAdmissao(), "Calculo.dataAdmissao");
        checkNotNull(c.getDataAjuizamento(), "Calculo.dataAjuizamento");
        checkNotNull(c.getMunicipio(), "Calculo.municipio");
        checkNotNull(c.getProcesso(), "Calculo.processo");
        String identProc = c.getProcesso().getIdentificacao();
        if (identProc != null && !identProc.isEmpty()) {
            System.out.println("Processo CNJ verificado: " + identProc);
        }
        checkNotNull(c.getSabadoDiaUtil(), "Calculo.sabadoDiaUtil");
        checkNotNull(c.getProjetaAvisoIndenizado(), "Calculo.projetaAvisoIndenizado");
        checkNotNull(c.getPrescricaoFgts(), "Calculo.prescricaoFgts");
        checkNotNull(c.getPrescricaoQuinquenal(), "Calculo.prescricaoQuinquenal");
        checkNotNull(c.getZeraValorNegativo(), "Calculo.zeraValorNegativo");
        checkNotNull(c.getTipoCalculo(), "Calculo.tipoCalculo");
        checkNotNull(c.getIndicesAcumulados(), "Calculo.indicesAcumulados");

        // 2. Dependencias invocadas por ServicoDeCalculo.configurarCalculoParaDependencias
        checkNotNull(c.getInss(), "Calculo.inss");
        checkNotNull(c.getInss().getInssSobreSalariosDevidos(), "Inss.inssSobreSalariosDevidos");
        checkNotNull(c.getInss().getInssSobreSalariosDevidos().getDataInicioPeriodo(), "InssDevidos.dataInicioPeriodo");
        checkNotNull(c.getInss().getInssSobreSalariosDevidos().getDataTerminoPeriodo(), "InssDevidos.dataTerminoPeriodo");
        checkNotNull(c.getInss().getInssSobreSalariosPagos(), "Inss.inssSobreSalariosPagos");
        checkNotNull(c.getInss().getInssSobreSalariosPagos().getDataInicioPeriodo(), "InssPagos.dataInicioPeriodo");
        checkNotNull(c.getInss().getInssSobreSalariosPagos().getDataTerminoPeriodo(), "InssPagos.dataTerminoPeriodo");
        checkNotNull(c.getFgts(), "Calculo.fgts");
        checkNotNull(c.getFgts().getPeriodoInicial(), "Fgts.periodoInicial");
        checkNotNull(c.getFgts().getPeriodoFinal(), "Fgts.periodoFinal");
        checkNotNull(c.getPrevidenciaPrivada(), "Calculo.previdenciaPrivada");
        checkNotNull(c.getPensaoAlimenticia(), "Calculo.pensaoAlimenticia");
        checkNotNull(c.getParametrosDeAtualizacao(), "Calculo.parametrosDeAtualizacao");
        checkNotNull(c.getIrpf(), "Calculo.irpf");
        checkNotNull(c.getCustasJudiciais(), "Calculo.custasJudiciais");
        checkNotNull(c.getSalarioFamilia(), "Calculo.salarioFamilia");
        checkNotNull(c.getSeguroDesemprego(), "Calculo.seguroDesemprego");

        // 3. Verificacao de referencias internas (internalRef) no grafo de objetos
        if (c.getFgts().getCalculo() != c) throw new AssertionError("Fgts.calculo internalRef quebrado");
        if (c.getInss().getCalculo() != c) throw new AssertionError("Inss.calculo internalRef quebrado");
        if (c.getIrpf().getCalculo() != c) throw new AssertionError("Irpf.calculo internalRef quebrado");
        if (c.getParametrosDeAtualizacao().getCalculo() != c) throw new AssertionError("ParamAtualizacao.calculo internalRef quebrado");

        int nVerbas = c.getVerbas().size();
        int nOcorr = 0;
        int nReflexosLigados = 0;
        for (VerbaDeCalculo v : c.getVerbas()) {
            if (v.getCalculo() != c) throw new AssertionError("Verba.calculo internalRef quebrado em " + v.getNome());
            checkNotNull(v.getAssuntoCnj(), "Verba.assuntoCnj (NOT NULL no H2) em " + v.getNome());
            checkNotNull(v.getFormula(), "Verba.formula em " + v.getNome());
            if (v.getFormula().getVerbaDeCalculo() != v) {
                throw new AssertionError("Formula.verbaDeCalculo internalRef quebrado em " + v.getNome());
            }
            if (v instanceof Reflexo) {
                FormulaReflexo fr = (FormulaReflexo) v.getFormula();
                for (ItemBaseVerba item : fr.getBaseVerba().getItens()) {
                    checkNotNull(item.getVerbaDeCalculo(), "ItemBaseVerba.verbaDeCalculo nulo em " + v.getNome());
                    if (!c.getVerbas().contains(item.getVerbaDeCalculo())) {
                        throw new AssertionError("ItemBaseVerba aponta para verba fora do calculo!");
                    }
                    nReflexosLigados++;
                }
            }
            for (OcorrenciaDeVerba o : v.getOcorrencias()) {
                if (o.getVerbaDeCalculo() != v) {
                    throw new AssertionError("OcorrenciaDeVerba.verbaDeCalculo internalRef quebrado!");
                }
                checkNotNull(o.getOcorrenciaOriginal(), "OcorrenciaDeVerba.ocorrenciaOriginal (exigido pelo @Where do Hibernate!)");
                checkNotNull(o.getDataInicial(), "Ocorrencia.dataInicial");
                checkNotNull(o.getDataFinal(), "Ocorrencia.dataFinal");
                checkNotNull(o.getDevido(), "Ocorrencia.devido");
                nOcorr++;
            }
        }

        int nFgts = c.getFgts().getOcorrencias() != null ? c.getFgts().getOcorrencias().size() : 0;
        if (c.getFgts().getOcorrencias() != null) {
            for (OcorrenciaDeFgts of : c.getFgts().getOcorrencias()) {
                if (of.getFgts() != c.getFgts()) throw new AssertionError("OcorrenciaDeFgts.fgts internalRef quebrado");
                checkNotNull(of.getOcorrenciaOriginal(), "OcorrenciaDeFgts.ocorrenciaOriginal (exigido pelo @Where do Hibernate!)");
            }
        }
        int nHon = c.getHonorarios() != null ? c.getHonorarios().size() : 0;
        if (c.getHonorarios() != null) {
            for (Honorario h : c.getHonorarios()) {
                if (h.getCalculo() != c) throw new AssertionError("Honorario.calculo internalRef quebrado");
                checkNotNull(h.getNomeCredor(), "Honorario.nomeCredor");
                checkNotNull(h.getTipoDeDevedor(), "Honorario.tipoDeDevedor");
            }
        }

        // 3b. Validacao das combinacoes multi-fase de indices e juros (Lei 14.905/2024 e ADC 58)
        ParametrosDeAtualizacao pa = c.getParametrosDeAtualizacao();
        int nCombInd = pa.getListaDeCombinacaoDeIndices() != null ? pa.getListaDeCombinacaoDeIndices().size() : 0;
        for (CombinacaoDeIndice ci : pa.getListaDeCombinacaoDeIndices()) {
            if (ci.getParametrosDeAtualizacao() != pa) {
                throw new AssertionError("CombinacaoDeIndice.parametrosDeAtualizacao internalRef quebrado");
            }
            checkNotNull(ci.getOutroIndiceTrabalhista(), "CombinacaoDeIndice.outroIndiceTrabalhista");
            checkNotNull(ci.getApartirDeOutroIndice(), "CombinacaoDeIndice.apartirDeOutroIndice");
        }
        int nCombJur = pa.getListaDeCombinacaoDeJuros() != null ? pa.getListaDeCombinacaoDeJuros().size() : 0;
        for (CombinacaoDeJuros cj : pa.getListaDeCombinacaoDeJuros()) {
            if (cj.getParametrosDeAtualizacao() != pa) {
                throw new AssertionError("CombinacaoDeJuros.parametrosDeAtualizacao internalRef quebrado");
            }
            checkNotNull(cj.getOutroJuros(), "CombinacaoDeJuros.outroJuros");
            checkNotNull(cj.getApartirDeOutroJuros(), "CombinacaoDeJuros.apartirDeOutroJuros");
        }
        new ValidadorParametrosDeAtualizacao(pa).checarDatas();
        Method mInd = ParametrosDeAtualizacao.class.getDeclaredMethod("consistirUsoDeOutroIndiceTrabalhista");
        mInd.setAccessible(true);
        mInd.invoke(pa);
        Method mJur = ParametrosDeAtualizacao.class.getDeclaredMethod("consistirUsoDeOutroJuros");
        mJur.setAccessible(true);
        mJur.invoke(pa);

        // 4. Confirma round-trip: re-exporta o Calculo deserializado usando XMLExpScanProcessor oficial
        // (atribuindo IDs temporarios como o Hibernate faria apos persistir)
        Field idCalc = Calculo.class.getDeclaredField("id");
        idCalc.setAccessible(true);
        idCalc.set(c, 1L);
        StringWriter sw = new StringWriter();
        XMLExpScanProcessor exp = new XMLExpScanProcessor(c, sw, null);
        registerAll(exp, negocioJar);
        exp.process();
        String reexport = sw.toString();
        if (!reexport.startsWith("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><Calculo>")) {
            throw new AssertionError("Re-exportacao Java nao iniciou com <Calculo>!");
        }

        System.out.println("PJC VALIDADO PELO XMLImpScanProcessor 2.16.0: versao=" + c.getVersaoDoSistema()
            + " verbas=" + nVerbas
            + " ocorrencias=" + nOcorr
            + " reflexos_ligados=" + nReflexosLigados
            + " fgts=" + nFgts
            + " honorarios=" + nHon
            + " combinacoes_indice=" + nCombInd
            + " combinacoes_juros=" + nCombJur
            + " juros=" + pa.getJuros()
            + " pre_judicial=" + pa.getAplicarJurosFasePreJudicial()
            + " dia_fechamento=" + c.getDiaFechamentoMes()
            + " extRefs=" + extRefs
            + " reexport_bytes=" + reexport.length());
    }
}
