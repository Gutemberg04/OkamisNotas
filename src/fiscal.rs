//! Configuração fiscal, montagem do XML da NF-e/NFC-e, assinatura, QR Code,
//! protocolação e persistência dos documentos autorizados.
//!
//! O layout usado é o vigente da SEFAZ (NF-e/NFC-e 4.00). Por padrão o app usa
//! o schema **PL_010** (NT 2025.002 — IBS/CBS), com os campos de CST,
//! classificação tributária e alíquotas informados pelo emitente; é possível
//! optar pelo PL_009 quando a UF ainda exigir o layout anterior. O QR Code da
//! NFC-e usa por padrão a **versão 2** (com CSC), conforme exigido pelo MOC;
//! a versão 3 (NT 2025.001) também pode ser selecionada para emissão online.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset, Local};
use fiscal_core::complement;
use fiscal_core::constants::payment_types;
use fiscal_core::newtypes::{Cents, Rate};
use fiscal_core::qrcode::put_qr_tag;
use fiscal_core::tax_ibs_cbs::{
    GCbsData, GIbsCbsData, GIbsMunData, GIbsUfData, IbsCbsData, IbsCbsTotData,
};
use fiscal_core::types::{
    ContingencyData, ContingencyType, EmissionType, InvoiceItemData, InvoiceModel, PaymentData,
    SefazEnvironment,
};
use fiscal_core::types::{PutQRTagParams, SchemaVersion};
use fiscal_core::xml_builder::InvoiceBuilder;
use fiscal_core::xml_utils::extract_xml_tag_value;
use fiscal_sefaz::urls::{get_nfce_consult_url, get_nfce_qr_url};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::certificado::{Certificado, ErroCertificado};
use crate::documento::{
    somente_digitos, Ambiente, Destinatario, Emitente, ErroDocumento, ModeloDocumento,
};
use crate::model::NotaFiscal;

/// Pasta local onde os XMLs fiscais (assinados, protocolados e respostas) são
/// gravados. Não contém senha, certificado nem CSC.
pub const PASTA_DOCUMENTOS_FISCAIS: &str = "documentos_fiscais";

/// Erros da emissão fiscal.
#[derive(Debug, Error)]
pub enum ErroFiscal {
    #[error("Documento inválido: {0}")]
    Documento(#[from] ErroDocumento),
    #[error("Certificado inválido: {0}")]
    Certificado(#[from] ErroCertificado),
    #[error("Dados da nota inválidos: {0}")]
    Nota(String),
    #[error("Configuração fiscal inválida: {0}")]
    Configuracao(String),
    #[error("Falha ao gerar XML fiscal: {0}")]
    Xml(String),
    #[error("Falha ao assinar XML fiscal: {0}")]
    Assinatura(String),
    #[error("Falha ao gerar QR Code da NFC-e: {0}")]
    QrCode(String),
    #[error("Falha ao gravar documento fiscal: {0}")]
    Persistencia(String),
}

/// Configuração fiscal persistida junto com a nota (sem senha nem segredos).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfiguracaoFiscal {
    pub emitente: Emitente,
    pub destinatario: Destinatario,
    pub modelo: ModeloDocumento,
    pub ambiente: Ambiente,
    /// Série fiscal (CNPJ: 000–889; CPF: 920–969).
    pub serie: u32,
    pub natureza_operacao: String,
    pub cfop: String,
    pub ncm: String,
    pub unidade_comercial: String,
    /// CSOSN (Simples/CRT 1-2) ou CST de ICMS (Regime Normal/CRT 3).
    /// Vazio = escolhe 102 (Simples) ou 00 (Normal).
    pub cst_icms: String,
    /// Alíquota de ICMS em %. `None` usa `NotaFiscal::aliquota_imposto`.
    pub aliquota_icms: Option<f64>,
    pub pis_cst: String,
    pub cofins_cst: String,
    /// `tPag`: 01 dinheiro, 03 crédito, 04 débito, 17 Pix, 99 outros...
    pub forma_pagamento: String,
    /// Permite NFC-e sem CPF/CNPJ do destinatário (somente quando a UF aceita).
    pub permitir_sem_documento: bool,
    /// Emite em contingência offline (`tpEmis=9`, NFC-e).
    pub contingencia_offline: bool,
    pub justificativa_contingencia: String,
    /// CSC da NFC-e (identificador e token). Necessários para o QR Code v2.
    /// O token é segredo da UF e **não** é gravado no JSON da nota.
    pub csc_id: String,
    #[serde(skip)]
    pub csc_token: String,
    /// Versão do QR Code: 200 (v2, padrão com CSC) ou 300 (v3, online).
    pub qr_code_versao: u16,
    /// Layout do XML: PL_010 (IBS/CBS, vigente) ou PL_009 (legado).
    pub usar_pl010: bool,
    /// IBS/CBS: CST (3 dígitos) e classificação tributária (6 dígitos).
    pub ibs_cbs_cst: String,
    pub ibs_cbs_class_trib: String,
    /// Alíquotas em % (IBS UF, IBS Município, CBS).
    pub aliquota_ibs_uf: f64,
    pub aliquota_ibs_municipio: f64,
    pub aliquota_cbs: f64,
    /// Caminho local do certificado `.pfx/.p12` (nunca versionado).
    pub certificado_caminho: String,
    /// Nome da variável de ambiente/arquivo `.env` com a senha do certificado.
    /// Vazio usa `OKAMIS_CERT_SENHA`.
    pub certificado_senha_variavel: String,
    pub inutilizacao_justificativa: String,
}

impl Default for ConfiguracaoFiscal {
    fn default() -> Self {
        Self {
            emitente: Emitente::default(),
            destinatario: Destinatario::default(),
            modelo: ModeloDocumento::Nfe,
            ambiente: Ambiente::Homologacao,
            serie: 1,
            natureza_operacao: "VENDA DE MERCADORIA".to_string(),
            cfop: "5102".to_string(),
            ncm: String::new(),
            unidade_comercial: "UN".to_string(),
            cst_icms: String::new(),
            aliquota_icms: None,
            pis_cst: "07".to_string(),
            cofins_cst: "07".to_string(),
            forma_pagamento: payment_types::CASH.to_string(),
            permitir_sem_documento: false,
            contingencia_offline: false,
            justificativa_contingencia: "Contingencia offline por indisponibilidade da SEFAZ"
                .to_string(),
            csc_id: String::new(),
            csc_token: String::new(),
            qr_code_versao: 200,
            usar_pl010: true,
            ibs_cbs_cst: String::new(),
            ibs_cbs_class_trib: String::new(),
            aliquota_ibs_uf: 0.0,
            aliquota_ibs_municipio: 0.0,
            aliquota_cbs: 0.0,
            certificado_caminho: String::new(),
            certificado_senha_variavel: String::new(),
            inutilizacao_justificativa: "Numeracao nao utilizada por falha no sistema emissor"
                .to_string(),
        }
    }
}

impl ConfiguracaoFiscal {
    pub fn aliquota_icms_efetiva(&self, nota: &NotaFiscal) -> f64 {
        self.aliquota_icms.unwrap_or(nota.aliquota_imposto)
    }

    /// Resolve o código de ICMS a aplicar conforme o regime do emitente.
    pub fn cst_icms_efetivo(&self) -> Result<String, ErroFiscal> {
        let simples = self.emitente.dados().regime.eh_simples();
        let informado = self.cst_icms.trim();
        let codigo = if informado.is_empty() {
            if simples {
                "102"
            } else {
                "00"
            }
        } else {
            informado
        };
        const CSOSN_SUPORTADOS: &[&str] = &["101", "102", "103", "300", "400", "500", "900"];
        const CST_SUPORTADOS: &[&str] = &["00", "20", "40", "41", "50", "60", "90"];
        if simples {
            if !CSOSN_SUPORTADOS.contains(&codigo) {
                return Err(ErroFiscal::Configuracao(format!(
                    "CSOSN `{codigo}` não suportado para Simples Nacional neste app. \
                     Use um destes: {}. (CSOSN com ST — 201/202/203 — exigem campos de \
                     substituição tributária que não são coletados aqui.)",
                    CSOSN_SUPORTADOS.join(", ")
                )));
            }
        } else if !CST_SUPORTADOS.contains(&codigo) {
            return Err(ErroFiscal::Configuracao(format!(
                "CST de ICMS `{codigo}` não suportado para Regime Normal neste app. \
                 Use um destes: {} (CST com ST — 10/30/70 — exigem campos de ST).",
                CST_SUPORTADOS.join(", ")
            )));
        }
        Ok(codigo.to_string())
    }

    /// Valida os campos fiscais antes de gerar o XML.
    pub fn validar_para(&self, nota: &NotaFiscal) -> Result<(), ErroFiscal> {
        self.emitente
            .validar_serie(self.serie)
            .map_err(ErroFiscal::Documento)?;
        self.emitente.validar().map_err(ErroFiscal::Documento)?;
        self.destinatario
            .validar(self.modelo, self.permitir_sem_documento)
            .map_err(ErroFiscal::Documento)?;

        let ncm = somente_digitos(&self.ncm);
        if ncm.len() != 8 {
            return Err(ErroFiscal::Configuracao(format!(
                "NCM deve ter 8 dígitos (informado: `{}`).",
                self.ncm
            )));
        }
        let cfop = somente_digitos(&self.cfop);
        if cfop.len() != 4 {
            return Err(ErroFiscal::Configuracao(format!(
                "CFOP deve ter 4 dígitos (informado: `{}`).",
                self.cfop
            )));
        }
        if self.unidade_comercial.trim().is_empty() {
            return Err(ErroFiscal::Configuracao(
                "unidade comercial (ex.: UN, KG) é obrigatória".into(),
            ));
        }
        if self.natureza_operacao.trim().is_empty() {
            return Err(ErroFiscal::Configuracao(
                "natureza da operação é obrigatória".into(),
            ));
        }
        self.cst_icms_efetivo()?;
        let aliquota = self.aliquota_icms_efetiva(nota);
        if !aliquota.is_finite() || !(0.0..=100.0).contains(&aliquota) {
            return Err(ErroFiscal::Configuracao(
                "alíquota de ICMS deve estar entre 0% e 100%".into(),
            ));
        }
        for (nome, cst) in [("PIS", &self.pis_cst), ("COFINS", &self.cofins_cst)] {
            let codigo = if cst.trim().is_empty() {
                "07"
            } else {
                cst.trim()
            };
            if codigo.len() != 2 || !codigo.chars().all(|c| c.is_ascii_digit()) {
                return Err(ErroFiscal::Configuracao(format!(
                    "CST de {nome} deve ter 2 dígitos (informado: `{cst}`)."
                )));
            }
        }
        let forma = self.forma_pagamento.trim();
        if forma.is_empty() || forma.len() > 2 || !forma.chars().all(|c| c.is_ascii_digit()) {
            return Err(ErroFiscal::Configuracao(format!(
                "forma de pagamento (tPag) inválida: `{}`.",
                self.forma_pagamento
            )));
        }
        if self.contingencia_offline {
            if self.modelo != ModeloDocumento::Nfce {
                return Err(ErroFiscal::Configuracao(
                    "contingência offline (tpEmis=9) é suportada apenas para NFC-e (modelo 65) neste app"
                        .into(),
                ));
            }
            let tamanho = self.justificativa_contingencia.trim().chars().count();
            if !(15..=256).contains(&tamanho) {
                return Err(ErroFiscal::Configuracao(format!(
                    "justificativa da contingência offline deve ter de 15 a 256 caracteres (tem {tamanho})"
                )));
            }
        }
        if self.modelo == ModeloDocumento::Nfce {
            if self.qr_code_versao != 200 && self.qr_code_versao != 300 {
                return Err(ErroFiscal::Configuracao(format!(
                    "versão do QR Code deve ser 200 ou 300 (informado: {})",
                    self.qr_code_versao
                )));
            }
            if self.qr_code_versao == 200
                && (self.csc_token.trim().is_empty() || self.csc_id.trim().is_empty())
            {
                return Err(ErroFiscal::Configuracao(
                    "NFC-e com QR Code versão 2 exige CSC (token e id) cadastrados na SEFAZ da UF"
                        .into(),
                ));
            }
            if self.qr_code_versao == 300 && self.contingencia_offline {
                return Err(ErroFiscal::Configuracao(
                    "QR Code versão 3 offline exige assinatura RSA específica; \
                     use a versão 2 (padrão) para contingência offline"
                        .into(),
                ));
            }
        }
        if self.usar_pl010 {
            let cst = self.ibs_cbs_cst.trim();
            if cst.len() != 3 || !cst.chars().all(|c| c.is_ascii_digit()) {
                return Err(ErroFiscal::Configuracao(format!(
                    "layout PL_010 (IBS/CBS, NT 2025.002) exige CST de IBS/CBS com 3 dígitos \
                     (informado: `{}`). Preencha os dados reais do IBS/CBS ou desmarque o \
                     layout PL_010 apenas se a UF aceitar o layout anterior.",
                    self.ibs_cbs_cst
                )));
            }
            let class_trib = self.ibs_cbs_class_trib.trim();
            if class_trib.len() != 6 || !class_trib.chars().all(|c| c.is_ascii_digit()) {
                return Err(ErroFiscal::Configuracao(format!(
                    "layout PL_010 exige cClassTrib com 6 dígitos (informado: `{}`).",
                    self.ibs_cbs_class_trib
                )));
            }
            for (nome, valor) in [
                ("alíquota IBS UF", self.aliquota_ibs_uf),
                ("alíquota IBS Município", self.aliquota_ibs_municipio),
                ("alíquota CBS", self.aliquota_cbs),
            ] {
                if !valor.is_finite() || !(0.0..=100.0).contains(&valor) {
                    return Err(ErroFiscal::Configuracao(format!(
                        "{nome} deve estar entre 0% e 100%"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Documento fiscal assinado (pronto para envio ou para gravação local).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentoFiscalGerado {
    pub modelo: ModeloDocumento,
    pub ambiente: Ambiente,
    pub chave_acesso: String,
    /// XML assinado, já com `<infNFeSupl>` (QR Code) quando NFC-e.
    pub xml_assinado: String,
    pub qr_code_url: Option<String>,
    /// Total dos itens em reais (`vNF`).
    pub valor_total: f64,
    pub emitido_em: String,
}

fn centavos(valor_reais: f64) -> i64 {
    (valor_reais * 100.0).round() as i64
}

fn formatar_4(valor: f64) -> String {
    format!("{valor:.4}")
}

fn montar_item(
    numero: u32,
    item: &crate::model::Item,
    cfg: &ConfiguracaoFiscal,
    nota: &NotaFiscal,
    cst: &str,
) -> Result<InvoiceItemData, ErroFiscal> {
    let aliquota = cfg.aliquota_icms_efetiva(nota);
    let total_centavos = centavos(item.total());
    let unitario_centavos = centavos(item.valor_unitario);
    let icms_centavos = (total_centavos as f64 * aliquota / 100.0).round() as i64;
    let rate = Rate((aliquota * 100.0).round() as i64);
    let pis_cst = if cfg.pis_cst.trim().is_empty() {
        "07"
    } else {
        cfg.pis_cst.trim()
    };
    let cofins_cst = if cfg.cofins_cst.trim().is_empty() {
        "07"
    } else {
        cfg.cofins_cst.trim()
    };
    let mut dados = InvoiceItemData::new(
        numero,
        format!("PROD{numero:03}"),
        item.descricao.trim(),
        somente_digitos(&cfg.ncm),
        somente_digitos(&cfg.cfop),
        cfg.unidade_comercial.trim(),
        item.quantidade,
        Cents(unitario_centavos),
        Cents(total_centavos),
        cst,
        rate,
        Cents(icms_centavos),
        pis_cst,
        cofins_cst,
    )
    .orig("0");
    if cst == "101" {
        dados = dados
            .icms_p_cred_sn(rate)
            .icms_v_cred_icms_sn(Cents(icms_centavos));
    }
    if cfg.usar_pl010 {
        let base = total_centavos as f64 / 100.0;
        let valor_ibs_uf = (base * cfg.aliquota_ibs_uf / 100.0 * 100.0).round() / 100.0;
        let valor_ibs_mun = (base * cfg.aliquota_ibs_municipio / 100.0 * 100.0).round() / 100.0;
        let valor_cbs = (base * cfg.aliquota_cbs / 100.0 * 100.0).round() / 100.0;
        let valor_ibs = ((valor_ibs_uf + valor_ibs_mun) * 100.0).round() / 100.0;
        let g_ibs_cbs = GIbsCbsData::new(
            format!("{base:.2}"),
            GIbsUfData::new(
                formatar_4(cfg.aliquota_ibs_uf),
                format!("{valor_ibs_uf:.2}"),
            ),
            GIbsMunData::new(
                formatar_4(cfg.aliquota_ibs_municipio),
                format!("{valor_ibs_mun:.2}"),
            ),
            GCbsData::new(formatar_4(cfg.aliquota_cbs), format!("{valor_cbs:.2}")),
        )
        .v_ibs(format!("{valor_ibs:.2}"));
        let ibs_cbs = IbsCbsData::new(cfg.ibs_cbs_cst.trim(), cfg.ibs_cbs_class_trib.trim())
            .g_ibs_cbs(g_ibs_cbs);
        dados = dados.ibs_cbs(ibs_cbs);
    }
    Ok(dados)
}

fn montar_totais_ibs_cbs(cfg: &ConfiguracaoFiscal, total_centavos: i64) -> IbsCbsTotData {
    let base = total_centavos as f64 / 100.0;
    let valor_ibs_uf = (base * cfg.aliquota_ibs_uf / 100.0 * 100.0).round() / 100.0;
    let valor_ibs_mun = (base * cfg.aliquota_ibs_municipio / 100.0 * 100.0).round() / 100.0;
    let valor_cbs = (base * cfg.aliquota_cbs / 100.0 * 100.0).round() / 100.0;
    let valor_ibs = ((valor_ibs_uf + valor_ibs_mun) * 100.0).round() / 100.0;
    let mut totais = IbsCbsTotData::new(format!("{base:.2}"));
    totais.g_ibs_uf_v_ibs_uf = Some(format!("{valor_ibs_uf:.2}"));
    totais.g_ibs_mun_v_ibs_mun = Some(format!("{valor_ibs_mun:.2}"));
    totais.g_ibs_v_ibs = Some(format!("{valor_ibs:.2}"));
    totais.g_cbs_v_cbs = Some(format!("{valor_cbs:.2}"));
    totais
}

/// Data/hora de emissão com offset local (a UF é ajustada pelo `fiscal-core`).
pub fn agora_emissao() -> DateTime<FixedOffset> {
    Local::now().fixed_offset()
}

/// Monta, assina e (para NFC-e) insere o QR Code no XML.
pub fn preparar_documento(
    nota: &NotaFiscal,
    certificado: &Certificado,
) -> Result<DocumentoFiscalGerado, ErroFiscal> {
    preparar_documento_em(nota, certificado, agora_emissao())
}

/// Valida apenas os dados usados no XML fiscal (itens, número, alíquota).
/// Os campos comerciais de emitente/destinatário da nota são validados à
/// parte no fluxo do PDF comercial.
fn validar_nota_para_xml(nota: &NotaFiscal) -> Result<(), ErroFiscal> {
    if nota.numero == 0 {
        return Err(ErroFiscal::Nota(
            "o número da nota deve ser maior que zero".into(),
        ));
    }
    if !nota.aliquota_imposto.is_finite() || !(0.0..=100.0).contains(&nota.aliquota_imposto) {
        return Err(ErroFiscal::Nota(
            "a alíquota do imposto deve estar entre 0% e 100%".into(),
        ));
    }
    if nota.itens.is_empty() {
        return Err(ErroFiscal::Nota(
            "adicione pelo menos um item à nota".into(),
        ));
    }
    for (indice, item) in nota.itens.iter().enumerate() {
        let numero = indice + 1;
        if item.descricao.trim().is_empty() {
            return Err(ErroFiscal::Nota(format!(
                "preencha a descrição do item {numero}"
            )));
        }
        if !item.quantidade.is_finite() || item.quantidade <= 0.0 {
            return Err(ErroFiscal::Nota(format!(
                "a quantidade do item {numero} deve ser maior que zero"
            )));
        }
        if !item.valor_unitario.is_finite() || item.valor_unitario < 0.0 {
            return Err(ErroFiscal::Nota(format!(
                "o valor unitário do item {numero} não pode ser negativo"
            )));
        }
    }
    Ok(())
}

/// XML ainda sem assinatura, com a chave de acesso já calculada.
#[derive(Debug, Clone, PartialEq)]
pub struct XmlNaoAssinado {
    pub xml: String,
    pub chave_acesso: String,
    pub valor_total: f64,
}

/// Valida a configuração fiscal e monta o XML (sem assinatura). Separado de
/// [`preparar_documento_em`] para permitir testes do XML sem certificado.
pub fn montar_xml_nao_assinado(
    nota: &NotaFiscal,
    emitido_em: DateTime<FixedOffset>,
) -> Result<XmlNaoAssinado, ErroFiscal> {
    let cfg = &nota.fiscal;
    validar_nota_para_xml(nota)?;
    cfg.validar_para(nota)?;

    let issuer = cfg
        .emitente
        .para_issuer_data()
        .map_err(ErroFiscal::Documento)?;
    let recipient = cfg
        .destinatario
        .para_recipient_data(cfg.modelo, cfg.permitir_sem_documento)
        .map_err(ErroFiscal::Documento)?;
    let cst = cfg.cst_icms_efetivo()?;
    let mut itens = Vec::with_capacity(nota.itens.len());
    for (indice, item) in nota.itens.iter().enumerate() {
        itens.push(montar_item(indice as u32 + 1, item, cfg, nota, &cst)?);
    }
    let total_centavos = centavos(nota.subtotal());
    let modelo = match cfg.modelo {
        ModeloDocumento::Nfe => InvoiceModel::Nfe,
        ModeloDocumento::Nfce => InvoiceModel::Nfce,
    };
    let ambiente = cfg.ambiente.para_sefaz();
    let schema = if cfg.usar_pl010 {
        SchemaVersion::PL010
    } else {
        SchemaVersion::PL009
    };
    let forma_pagamento = cfg.forma_pagamento.trim();
    let final_consumer = match cfg.modelo {
        ModeloDocumento::Nfce => "1",
        ModeloDocumento::Nfe => match cfg.destinatario {
            Destinatario::Cpf { .. } | Destinatario::SemDocumento { .. } => "1",
            Destinatario::Cnpj { .. } => {
                if cfg.destinatario.dados().indicador_ie.codigo().eq("9") {
                    "1"
                } else {
                    "0"
                }
            }
        },
    };
    let print_format = match cfg.modelo {
        ModeloDocumento::Nfe => "1",
        ModeloDocumento::Nfce => "4",
    };

    let mut builder = InvoiceBuilder::new(issuer, ambiente, modelo)
        .schema_version(schema)
        .series(cfg.serie)
        .invoice_number(nota.numero)
        .issued_at(emitido_em)
        .operation_nature(cfg.natureza_operacao.trim())
        .items(itens)
        .payments(vec![PaymentData::new(
            forma_pagamento,
            Cents(total_centavos),
        )])
        .consumer_type(final_consumer)
        .buyer_presence("1")
        .print_format(print_format)
        .ver_proc("OkamisNotas 0.1.0");
    if let Some(destinatario) = recipient {
        builder = builder.recipient(destinatario);
    }
    if cfg.usar_pl010 {
        builder = builder.ibs_cbs_tot(montar_totais_ibs_cbs(cfg, total_centavos));
    }
    if cfg.contingencia_offline {
        builder = builder
            .emission_type(EmissionType::Offline)
            .contingency(ContingencyData::new(
                ContingencyType::Offline,
                cfg.justificativa_contingencia.trim(),
                emitido_em,
            ));
    }

    let built = builder
        .build()
        .map_err(|erro| ErroFiscal::Xml(erro.to_string()))?;
    Ok(XmlNaoAssinado {
        xml: built.xml().to_string(),
        chave_acesso: built.access_key().to_string(),
        valor_total: total_centavos as f64 / 100.0,
    })
}

/// Variante com data/hora determinística (usada em testes).
pub fn preparar_documento_em(
    nota: &NotaFiscal,
    certificado: &Certificado,
    emitido_em: DateTime<FixedOffset>,
) -> Result<DocumentoFiscalGerado, ErroFiscal> {
    let cfg = &nota.fiscal;
    certificado
        .conferir_emitente(&cfg.emitente)
        .map_err(ErroFiscal::Certificado)?;
    let nao_assinado = montar_xml_nao_assinado(nota, emitido_em)?;
    let chave_acesso = nao_assinado.chave_acesso.clone();
    let assinado = certificado
        .assinar_xml(&nao_assinado.xml)
        .map_err(|erro| ErroFiscal::Assinatura(erro.to_string()))?;
    let mut xml_final = assinado;
    let mut qr_code_url = None;

    if cfg.modelo == ModeloDocumento::Nfce {
        let ambiente_sefaz = match cfg.ambiente {
            Ambiente::Homologacao => SefazEnvironment::Homologation,
            Ambiente::Producao => SefazEnvironment::Production,
        };
        let uf = cfg.emitente.dados().endereco.uf_normalizada();
        let qr_base = get_nfce_qr_url(&uf, ambiente_sefaz)
            .map_err(|erro| ErroFiscal::QrCode(erro.to_string()))?;
        let consulta = get_nfce_consult_url(&uf, ambiente_sefaz)
            .map_err(|erro| ErroFiscal::QrCode(erro.to_string()))?;
        qr_code_url = Some(build_nfce_qr(&mut xml_final, cfg, &qr_base, &consulta)?);
    }

    Ok(DocumentoFiscalGerado {
        modelo: cfg.modelo,
        ambiente: cfg.ambiente,
        chave_acesso,
        xml_assinado: xml_final,
        qr_code_url,
        valor_total: nao_assinado.valor_total,
        emitido_em: emitido_em.format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
    })
}

fn build_nfce_qr(
    xml_final: &mut String,
    cfg: &ConfiguracaoFiscal,
    qr_base: &str,
    consulta: &str,
) -> Result<String, ErroFiscal> {
    if cfg.qr_code_versao == 300 && cfg.contingencia_offline {
        return Err(ErroFiscal::QrCode(
            "QR Code versão 3 em contingência offline não é suportado; use a versão 2".into(),
        ));
    }
    let params = PutQRTagParams::new(
        xml_final.clone(),
        cfg.csc_token.trim(),
        cfg.csc_id.trim(),
        cfg.qr_code_versao.to_string(),
        qr_base,
        consulta,
    );
    let com_qr = put_qr_tag(&params).map_err(|erro| ErroFiscal::QrCode(erro.to_string()))?;
    let qr = extract_xml_tag_value(&com_qr, "qrCode")
        .ok_or_else(|| ErroFiscal::QrCode("tag <qrCode> não encontrada no XML".into()))?;
    *xml_final = com_qr;
    Ok(qr)
}

/// `true` quando o cStat autoriza o uso da NF-e/NFC-e.
pub fn cstat_autorizado(cstat: &str) -> bool {
    matches!(cstat.trim(), "100" | "150")
}

/// `true` quando o cStat é de uso denegado (sem validade fiscal).
pub fn cstat_denegado(cstat: &str) -> bool {
    matches!(cstat.trim(), "110" | "205" | "301" | "302" | "303")
}

/// `true` quando o protocolo pode ser anexado ao XML (`<nfeProc>`), inclusive
/// para denegações (uso denegado — sem valor fiscal).
pub fn cstat_protocolavel(cstat: &str) -> bool {
    matches!(
        cstat.trim(),
        "100" | "150" | "110" | "205" | "301" | "302" | "303"
    )
}

/// Explica os cStat mais relevantes para o usuário.
pub fn explicar_cstat(cstat: &str) -> String {
    let descricao = match cstat.trim() {
        "100" | "150" => "Autorizado o uso da NF-e/NFC-e.",
        "101" | "151" | "155" => "Cancelamento homologado.",
        "102" => "Inutilização de numeração homologada.",
        "103" => "Lote recebido e processado.",
        "104" => "Lote processado.",
        "105" => "Lote em processamento: consulte o recibo (nRec) mais tarde.",
        "107" => "Serviço da SEFAZ em operação.",
        "108" | "109" => "Serviço da SEFAZ paralisado/em manutenção.",
        "110" | "205" | "301" | "302" | "303" => {
            "Uso denegado: a nota foi rejeitada por irregularidade fiscal do emitente ou \
             destinatário e NÃO tem validade fiscal. Corrija o cadastro antes de reemitir."
        }
        "126" => {
            "Rejeição 126: lote com mais de uma NF-e em processamento síncrono. \
             Este app envia sempre um único documento por lote (indSinc=1)."
        }
        "204" => "Duplicidade de NF-e: a chave já foi autorizada anteriormente.",
        "225" => {
            "Rejeição 225: falha no Schema XML. Confira o layout (PL_010/IBS-CBS), \
             campos obrigatórios, certificado e assinatura RSA-SHA1."
        }
        "401" => {
            "Rejeição 401: CPF do emitente inválido. Confira o CPF, o DV e o certificado e-CPF."
        }
        "495" => {
            "Rejeição 495: série incompatível com emitente CPF. Use a faixa 920–969 \
             (NT 2018.001 / NT 2023.002). A NFF não usa série reservada e não é suportada."
        }
        "560" => {
            "Rejeição 560: CNPJ/CPF do emitente difere do informado na primeira NF-e do lote. \
             Confira o documento e envie apenas um documento por lote."
        }
        "781" => {
            "Rejeição 781: NFC-e rejeitada (não há denegação para NFC-e). \
             Confira destinatário, dados fiscais e a regra da UF antes de reemitir."
        }
        _ => "Consulte o xMotivo retornado pela SEFAZ.",
    };
    format!("[{cstat}] {descricao}")
}

/// Grava o XML assinado em `raiz/{chave}-nfe.xml`.
pub fn persistir_assinado(
    raiz: &Path,
    documento: &DocumentoFiscalGerado,
) -> Result<PathBuf, ErroFiscal> {
    fs::create_dir_all(raiz)
        .map_err(|erro| ErroFiscal::Persistencia(format!("{}: {erro}", raiz.display())))?;
    let caminho = raiz.join(format!("{}-nfe.xml", documento.chave_acesso));
    fs::write(&caminho, &documento.xml_assinado)
        .map_err(|erro| ErroFiscal::Persistencia(format!("{}: {erro}", caminho.display())))?;
    Ok(caminho)
}

/// Anexa o protocolo (`protNFe`) ao XML assinado e grava `<nfeProc>` e o
/// protocolo separado. Só grava `nfeProc` quando o cStat permite protocolação.
pub fn persistir_autorizado(
    raiz: &Path,
    chave_acesso: &str,
    xml_assinado: &str,
    protocolo_xml: &str,
) -> Result<Option<PathBuf>, ErroFiscal> {
    let protocolo = protocolo_xml.trim();
    if protocolo.is_empty() {
        return Ok(None);
    }
    fs::create_dir_all(raiz)
        .map_err(|erro| ErroFiscal::Persistencia(format!("{}: {erro}", raiz.display())))?;
    let caminho_protocolo = raiz.join(format!("{chave_acesso}-protNFe.xml"));
    fs::write(&caminho_protocolo, protocolo).map_err(|erro| {
        ErroFiscal::Persistencia(format!("{}: {erro}", caminho_protocolo.display()))
    })?;
    let processado = complement::to_authorize(xml_assinado, protocolo)
        .map_err(|erro| ErroFiscal::Persistencia(format!("nfeProc: {erro}")))?;
    let caminho_proc = raiz.join(format!("{chave_acesso}-procNFe.xml"));
    fs::write(&caminho_proc, processado)
        .map_err(|erro| ErroFiscal::Persistencia(format!("{}: {erro}", caminho_proc.display())))?;
    Ok(Some(caminho_proc))
}

/// Anexa a resposta de inutilização (`retInutNFe`) ao `inutNFe` assinado e
/// grava o `<ProcInutNFe>` local.
pub fn persistir_inutilizacao(
    raiz: &Path,
    nome: &str,
    inut_assinado: &str,
    resposta_xml: &str,
) -> Result<PathBuf, ErroFiscal> {
    fs::create_dir_all(raiz)
        .map_err(|erro| ErroFiscal::Persistencia(format!("{}: {erro}", raiz.display())))?;
    let processado = complement::to_authorize(inut_assinado, resposta_xml)
        .map_err(|erro| ErroFiscal::Persistencia(format!("ProcInutNFe: {erro}")))?;
    let caminho = raiz.join(format!("{nome}-procInutNFe.xml"));
    fs::write(&caminho, processado)
        .map_err(|erro| ErroFiscal::Persistencia(format!("{}: {erro}", caminho.display())))?;
    Ok(caminho)
}

/// Resumo legível de uma chave de acesso (grupos de 4 dígitos).
pub fn formatar_chave(chave: &str) -> String {
    let mut formatada = String::with_capacity(chave.len() + chave.len() / 4);
    for (indice, caractere) in chave.chars().enumerate() {
        if indice > 0 && indice % 4 == 0 {
            formatada.push(' ');
        }
        formatada.push(caractere);
    }
    formatada
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documento::{
        DadosDestinatario, DadosEmitente, EnderecoFiscal, IndicadorIeDestinatario, RegimeTributario,
    };
    use crate::model::{Empresa, Item};
    use chrono::TimeZone;

    const CNPJ_EMIT: &str = "11222333000181";
    const CPF_EMIT: &str = "52998224725";
    const CNPJ_DEST: &str = "45997418000153";
    const CPF_DEST: &str = "52998224725";

    fn endereco() -> EnderecoFiscal {
        EnderecoFiscal {
            logradouro: "Rua XV de Novembro".into(),
            numero: "100".into(),
            bairro: "Centro".into(),
            cidade: "Curitiba".into(),
            uf: "PR".into(),
            codigo_ibge: "4106902".into(),
            cep: "80020310".into(),
            complemento: "Sala 1".into(),
            telefone: "4133334444".into(),
        }
    }

    fn emitente_cnpj() -> Emitente {
        Emitente::Cnpj {
            cnpj: CNPJ_EMIT.into(),
            dados: DadosEmitente {
                razao_social: "Okamis Comercio Ltda".into(),
                nome_fantasia: "Okamis".into(),
                inscricao_estadual: "1234567890".into(),
                regime: RegimeTributario::SimplesNacional,
                endereco: endereco(),
                ..Default::default()
            },
        }
    }

    fn emitente_cpf() -> Emitente {
        Emitente::Cpf {
            cpf: CPF_EMIT.into(),
            dados: DadosEmitente {
                razao_social: "Produtor Rural Exemplo".into(),
                inscricao_estadual: "9876543210".into(),
                regime: RegimeTributario::Normal,
                endereco: endereco(),
                ..Default::default()
            },
        }
    }

    fn destinatario_cpf() -> Destinatario {
        Destinatario::Cpf {
            cpf: CPF_DEST.into(),
            dados: DadosDestinatario {
                nome: "Maria Exemplo".into(),
                endereco: Some(endereco()),
                ..Default::default()
            },
        }
    }

    fn destinatario_cnpj(contribuinte: bool) -> Destinatario {
        Destinatario::Cnpj {
            cnpj: CNPJ_DEST.into(),
            dados: DadosDestinatario {
                nome: "Empresa Destino Ltda".into(),
                inscricao_estadual: if contribuinte {
                    "1234567890".into()
                } else {
                    String::new()
                },
                indicador_ie: if contribuinte {
                    IndicadorIeDestinatario::Contribuinte
                } else {
                    IndicadorIeDestinatario::NaoContribuinte
                },
                email: "destino@exemplo.com.br".into(),
                endereco: Some(endereco()),
            },
        }
    }

    fn configuracao(
        emitente: Emitente,
        destinatario: Destinatario,
        modelo: ModeloDocumento,
    ) -> ConfiguracaoFiscal {
        ConfiguracaoFiscal {
            emitente,
            destinatario,
            modelo,
            ambiente: Ambiente::Homologacao,
            serie: 1,
            cfop: "5102".into(),
            ncm: "84715010".into(),
            unidade_comercial: "UN".into(),
            aliquota_icms: Some(18.0),
            csc_id: "000001".into(),
            csc_token: "CSC-TOKEN-EXEMPLO".into(),
            usar_pl010: true,
            ibs_cbs_cst: "000".into(),
            ibs_cbs_class_trib: "000001".into(),
            aliquota_ibs_uf: 0.1,
            aliquota_ibs_municipio: 0.0,
            aliquota_cbs: 0.9,
            ..ConfiguracaoFiscal::default()
        }
    }

    fn nota(cfg: ConfiguracaoFiscal) -> NotaFiscal {
        let mut nota = NotaFiscal::nova(1, chrono::NaiveDate::from_ymd_opt(2026, 12, 23).unwrap());
        nota.emitente = Empresa {
            razao_social: cfg.emitente.dados().razao_social.clone(),
            cnpj: cfg.emitente.documento(),
            endereco: "Rua XV de Novembro, 100".into(),
        };
        nota.destinatario = Empresa {
            razao_social: cfg.destinatario.dados().nome.clone(),
            cnpj: cfg
                .destinatario
                .documento()
                .unwrap_or_else(|| "00000000000".into()),
            endereco: "Rua XV de Novembro, 100".into(),
        };
        nota.itens = vec![Item {
            descricao: "Produto Exemplo".into(),
            quantidade: 1.0,
            valor_unitario: 100.0,
        }];
        nota.aliquota_imposto = 18.0;
        nota.fiscal = cfg;
        nota
    }

    fn data_emissao() -> DateTime<FixedOffset> {
        let offset = FixedOffset::west_opt(3 * 3600).unwrap();
        offset
            .with_ymd_and_hms(2026, 12, 23, 10, 30, 0)
            .single()
            .unwrap()
    }

    #[test]
    fn emitente_cnpj_gera_emit_cnpj_e_chave_com_cnpj() {
        let cfg = configuracao(emitente_cnpj(), destinatario_cpf(), ModeloDocumento::Nfe);
        let xml = montar_xml_nao_assinado(&nota(cfg), data_emissao()).unwrap();
        assert!(xml.xml.contains("<emit><CNPJ>11222333000181</CNPJ>"));
        assert!(!xml.xml.contains("<emit><CPF>"));
        assert_eq!(xml.chave_acesso.len(), 44);
        assert_eq!(&xml.chave_acesso[0..2], "41");
        assert_eq!(&xml.chave_acesso[2..6], "2612");
        assert_eq!(&xml.chave_acesso[6..20], CNPJ_EMIT);
        assert_eq!(&xml.chave_acesso[20..22], "55");
        assert_eq!(&xml.chave_acesso[22..25], "001");
        assert_eq!(&xml.chave_acesso[25..34], "000000001");
        assert_eq!(&xml.chave_acesso[34..35], "1");
    }

    #[test]
    fn emitente_cpf_preenche_chave_com_zeros_a_esquerda() {
        let mut cfg = configuracao(emitente_cpf(), destinatario_cpf(), ModeloDocumento::Nfe);
        cfg.serie = 920;
        let xml = montar_xml_nao_assinado(&nota(cfg), data_emissao()).unwrap();
        assert!(xml.xml.contains("<emit><CPF>52998224725</CPF>"));
        assert!(!xml.xml.contains("<emit><CNPJ>"));
        assert!(xml.xml.contains("<IE>9876543210</IE>"));
        assert_eq!(xml.chave_acesso.len(), 44);
        assert_eq!(&xml.chave_acesso[6..20], "00052998224725");
        assert_eq!(&xml.chave_acesso[20..22], "55");
        assert_eq!(&xml.chave_acesso[22..25], "920");
    }

    #[test]
    fn nfce_emitente_cpf_usa_modelo_65_tpimp_4_e_indiedest_9() {
        let mut cfg = configuracao(emitente_cpf(), destinatario_cpf(), ModeloDocumento::Nfce);
        cfg.serie = 921;
        let xml = montar_xml_nao_assinado(&nota(cfg), data_emissao()).unwrap();
        assert!(xml.xml.contains("<emit><CPF>52998224725</CPF>"));
        assert!(xml.xml.contains("<mod>65</mod>"));
        assert!(xml.xml.contains("<tpImp>4</tpImp>"));
        assert!(xml.xml.contains("<dest><CPF>52998224725</CPF>"));
        assert!(xml.xml.contains("<indIEDest>9</indIEDest>"));
        assert!(!xml.xml.contains("<enderDest>"));
        assert_eq!(&xml.chave_acesso[6..20], "00052998224725");
        assert_eq!(&xml.chave_acesso[20..22], "65");
        assert_eq!(&xml.chave_acesso[22..25], "921");
    }

    #[test]
    fn dest_cnpj_contribuinte_e_nao_contribuinte() {
        let cfg = configuracao(
            emitente_cnpj(),
            destinatario_cnpj(true),
            ModeloDocumento::Nfe,
        );
        let xml = montar_xml_nao_assinado(&nota(cfg), data_emissao()).unwrap();
        assert!(xml.xml.contains("<dest><CNPJ>45997418000153</CNPJ>"));
        assert!(xml.xml.contains("<indIEDest>1</indIEDest>"));
        assert!(xml.xml.contains("<IE>1234567890</IE>"));
        assert!(xml.xml.contains("<enderDest>"));

        let cfg = configuracao(
            emitente_cnpj(),
            destinatario_cnpj(false),
            ModeloDocumento::Nfe,
        );
        let xml = montar_xml_nao_assinado(&nota(cfg), data_emissao()).unwrap();
        assert!(xml.xml.contains("<dest><CNPJ>45997418000153</CNPJ>"));
        assert!(xml.xml.contains("<indIEDest>9</indIEDest>"));
        assert!(!xml.xml.contains("<dest><CPF>"));
    }

    #[test]
    fn layout_pl010_emite_ibscbs_e_pl009_nao() {
        let cfg = configuracao(emitente_cnpj(), destinatario_cpf(), ModeloDocumento::Nfe);
        assert!(cfg.usar_pl010);
        let xml = montar_xml_nao_assinado(&nota(cfg), data_emissao()).unwrap();
        assert!(xml.xml.contains("<IBSCBS>"));
        assert!(xml.xml.contains("<CST>000</CST>"));
        assert!(xml.xml.contains("<cClassTrib>000001</cClassTrib>"));
        assert!(xml.xml.contains("<IBSCBSTot>"));

        let mut cfg = configuracao(emitente_cnpj(), destinatario_cpf(), ModeloDocumento::Nfe);
        cfg.usar_pl010 = false;
        let xml = montar_xml_nao_assinado(&nota(cfg), data_emissao()).unwrap();
        assert!(!xml.xml.contains("<IBSCBS>"));
        assert!(!xml.xml.contains("<IBSCBSTot>"));
    }

    #[test]
    fn validacoes_de_regime_serie_csc_e_contingencia() {
        let mut cfg = configuracao(emitente_cpf(), destinatario_cpf(), ModeloDocumento::Nfe);
        cfg.serie = 1;
        assert!(montar_xml_nao_assinado(&nota(cfg), data_emissao()).is_err());

        let mut cfg = configuracao(emitente_cpf(), destinatario_cpf(), ModeloDocumento::Nfce);
        cfg.serie = 920;
        cfg.qr_code_versao = 300;
        cfg.contingencia_offline = true;
        assert!(montar_xml_nao_assinado(&nota(cfg), data_emissao()).is_err());

        let mut cfg = configuracao(emitente_cpf(), destinatario_cpf(), ModeloDocumento::Nfe);
        cfg.serie = 920;
        cfg.cst_icms = "102".into();
        assert!(montar_xml_nao_assinado(&nota(cfg), data_emissao()).is_err());

        let mut cfg = configuracao(emitente_cnpj(), destinatario_cpf(), ModeloDocumento::Nfce);
        cfg.csc_token.clear();
        assert!(montar_xml_nao_assinado(&nota(cfg), data_emissao()).is_err());
    }

    #[test]
    fn contingencia_offline_nfce_emite_tpemis_9_e_qr_v2() {
        let mut cfg = configuracao(
            emitente_cnpj(),
            destinatario_cnpj(false),
            ModeloDocumento::Nfce,
        );
        cfg.contingencia_offline = true;
        cfg.justificativa_contingencia = "SEFAZ indisponivel no momento da venda".into();
        let nao_assinado = montar_xml_nao_assinado(&nota(cfg.clone()), data_emissao()).unwrap();
        assert!(nao_assinado.xml.contains("<tpEmis>9</tpEmis>"));
        assert!(nao_assinado.xml.contains("<dhCont>"));
        assert!(nao_assinado
            .xml
            .contains("<xJust>SEFAZ indisponivel no momento da venda</xJust>"));

        let mut xml_com_assinatura_fake = nao_assinado.xml.clone();
        xml_com_assinatura_fake
            .push_str("<Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\"></Signature>");
        let qr = build_nfce_qr(
            &mut xml_com_assinatura_fake,
            &cfg,
            "https://nfce.sefaz.ce.gov.br/pages/ShowNFCe.html",
            "https://nfce.sefaz.ce.gov.br/pages/consultaNFCe",
        )
        .unwrap();
        assert!(qr.contains(&nao_assinado.chave_acesso));
        assert!(qr.contains("|2|2|"));
        assert!(xml_com_assinatura_fake.contains("<infNFeSupl><qrCode>"));
        let pos_supl = xml_com_assinatura_fake.find("<infNFeSupl>").unwrap();
        let pos_sig = xml_com_assinatura_fake.find("<Signature").unwrap();
        assert!(pos_supl < pos_sig);
    }

    #[test]
    fn cstat_autorizado_denegacao_e_mensagens() {
        assert!(cstat_autorizado("100"));
        assert!(cstat_autorizado("150"));
        assert!(!cstat_autorizado("110"));
        assert!(!cstat_autorizado("781"));
        assert!(cstat_protocolavel("100"));
        assert!(cstat_protocolavel("302"));
        assert!(!cstat_protocolavel("225"));
        for codigo in ["401", "495", "560", "126", "781", "225", "302"] {
            let texto = explicar_cstat(codigo);
            assert!(texto.contains(codigo));
        }
        assert_eq!(
            formatar_chave("12345678901234567890123456789012345678901234")
                .chars()
                .filter(|c| *c == ' ')
                .count(),
            10
        );
    }

    #[test]
    fn quatro_casos_emitente_e_modelo_em_homologacao() {
        let casos: [(Emitente, u32, ModeloDocumento, &str, &str, &str); 4] = [
            (
                emitente_cnpj(),
                1,
                ModeloDocumento::Nfe,
                "<emit><CNPJ>11222333000181</CNPJ>",
                "55",
                CNPJ_EMIT,
            ),
            (
                emitente_cnpj(),
                1,
                ModeloDocumento::Nfce,
                "<emit><CNPJ>11222333000181</CNPJ>",
                "65",
                CNPJ_EMIT,
            ),
            (
                emitente_cpf(),
                920,
                ModeloDocumento::Nfe,
                "<emit><CPF>52998224725</CPF>",
                "55",
                "00052998224725",
            ),
            (
                emitente_cpf(),
                920,
                ModeloDocumento::Nfce,
                "<emit><CPF>52998224725</CPF>",
                "65",
                "00052998224725",
            ),
        ];
        for (emitente, serie, modelo, tag_emit, mod_esperado, doc_chave) in casos {
            let mut cfg = configuracao(emitente, destinatario_cpf(), modelo);
            cfg.serie = serie;
            let xml = montar_xml_nao_assinado(&nota(cfg), data_emissao()).unwrap();
            assert!(xml.xml.contains("<tpAmb>2</tpAmb>"));
            assert!(xml.xml.contains(tag_emit), "faltou {tag_emit}");
            assert!(xml.xml.contains(&format!("<mod>{mod_esperado}</mod>")));
            assert_eq!(&xml.chave_acesso[6..20], doc_chave);
            assert_eq!(&xml.chave_acesso[20..22], mod_esperado);
            assert_eq!(&xml.chave_acesso[22..25], format!("{serie:03}"));
            assert!(xml.xml.contains("<dest><CPF>52998224725</CPF>"));
            assert!(xml.xml.contains("<indIEDest>9</indIEDest>"));
        }
    }

    #[test]
    fn qr_code_v2_e_v3_online_e_rejeita_v3_offline() {
        let mut cfg = configuracao(
            emitente_cnpj(),
            destinatario_cnpj(false),
            ModeloDocumento::Nfce,
        );
        let base = montar_xml_nao_assinado(&nota(cfg.clone()), data_emissao()).unwrap();
        let xml_fake = format!(
            "{}{}",
            base.xml, "<Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\"></Signature>"
        );

        cfg.qr_code_versao = 200;
        let mut xml_v2 = xml_fake.clone();
        let qr_v2 = build_nfce_qr(
            &mut xml_v2,
            &cfg,
            "https://nfce.sefaz.ce.gov.br/pages/ShowNFCe.html",
            "https://nfce.sefaz.ce.gov.br/pages/consultaNFCe",
        )
        .unwrap();
        assert!(qr_v2.contains("|2|2|1|"));
        assert!(xml_v2.contains("<qrCode>"));

        cfg.qr_code_versao = 300;
        cfg.contingencia_offline = false;
        let mut xml_v3 = xml_fake.clone();
        let qr_v3 = build_nfce_qr(
            &mut xml_v3,
            &cfg,
            "https://nfce.sefaz.ce.gov.br/pages/ShowNFCe.html",
            "https://nfce.sefaz.ce.gov.br/pages/consultaNFCe",
        )
        .unwrap();
        assert!(qr_v3.ends_with("|3|2"), "qr_v3 = {qr_v3}");
        assert!(xml_v3.contains("<qrCode>"));

        cfg.contingencia_offline = true;
        cfg.justificativa_contingencia = "SEFAZ indisponivel no momento da venda".into();
        let mut xml_off = xml_fake;
        let erro = build_nfce_qr(
            &mut xml_off,
            &cfg,
            "https://nfce.sefaz.ce.gov.br/pages/ShowNFCe.html",
            "https://nfce.sefaz.ce.gov.br/pages/consultaNFCe",
        )
        .expect_err("v3 offline deve falhar");
        assert!(erro.to_string().contains("versão 3"));
    }

    #[test]
    fn persistencia_grava_assinado_protocolado_e_inutilizacao() {
        let base =
            std::env::temp_dir().join(format!("okamis_fiscal_persist_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let chave = "41261211222333000181550010000000011123456780";
        let xml_assinado = format!(
            "<NFe xmlns=\"http://www.portalfiscal.inf.br/nfe\"><infNFe versao=\"4.00\" Id=\"NFe{chave}\"><ide><cUF>41</cUF></ide><DigestValue>DIGEST123</DigestValue></infNFe><Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\"></Signature></NFe>"
        );
        let protocolo = format!(
            "<protNFe versao=\"4.00\"><infProt><tpAmb>2</tpAmb><verAplic>SVRS</verAplic><chNFe>{chave}</chNFe><dhRecbto>2026-12-23T10:31:00-03:00</dhRecbto><nProt>141260000000001</nProt><digVal>DIGEST123</digVal><cStat>100</cStat><xMotivo>Autorizado o uso da NF-e</xMotivo></infProt></protNFe>"
        );
        let documento = DocumentoFiscalGerado {
            modelo: ModeloDocumento::Nfe,
            ambiente: Ambiente::Homologacao,
            chave_acesso: chave.into(),
            xml_assinado: xml_assinado.clone(),
            qr_code_url: None,
            valor_total: 100.0,
            emitido_em: "2026-12-23T10:30:00-03:00".into(),
        };
        let caminho_assinado = persistir_assinado(&base, &documento).unwrap();
        assert!(caminho_assinado.exists());
        assert_eq!(fs::read_to_string(&caminho_assinado).unwrap(), xml_assinado);

        let caminho_proc = persistir_autorizado(&base, chave, &xml_assinado, &protocolo)
            .unwrap()
            .expect("nfeProc gerado");
        let proc_texto = fs::read_to_string(&caminho_proc).unwrap();
        assert!(proc_texto.contains("<nfeProc"));
        assert!(proc_texto.contains("<protNFe"));
        assert!(base.join(format!("{chave}-protNFe.xml")).exists());
        assert!(persistir_autorizado(&base, chave, &xml_assinado, "  ")
            .unwrap()
            .is_none());

        let inut = "<inutNFe versao=\"4.00\"><infInut><tpAmb>2</tpAmb><cUF>41</cUF><ano>26</ano><CNPJ>11222333000181</CNPJ><mod>55</mod><serie>1</serie><nNFIni>1</nNFIni><nNFFin>5</nNFFin><xJust>Numeracao nao utilizada por falha local</xJust></infInut><Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\"></Signature></inutNFe>";
        let ret_inut = "<retInutNFe versao=\"4.00\"><infInut><tpAmb>2</tpAmb><cUF>41</cUF><ano>26</ano><CNPJ>11222333000181</CNPJ><mod>55</mod><serie>1</serie><nNFIni>1</nNFIni><nNFFin>5</nNFFin><cStat>102</cStat><xMotivo>Inutilizacao de numero homologado</xMotivo><nProt>141260000000002</nProt></infInut></retInutNFe>";
        let caminho_inut = persistir_inutilizacao(&base, "inut-teste", inut, ret_inut).unwrap();
        let inut_texto = fs::read_to_string(&caminho_inut).unwrap();
        assert!(inut_texto.contains("<ProcInutNFe"));
        assert!(inut_texto.contains("<retInutNFe"));

        let _ = fs::remove_dir_all(&base);
    }
}
