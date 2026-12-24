//! Transporte SOAP 1.2 com TLS mútuo (certificado A1 do emitente) para os
//! serviços da SEFAZ: status do serviço, autorização síncrona, consulta de
//! recibo, consulta de protocolo e inutilização de faixa de numeração.
//!
//! - Envelope SOAP 1.2 e `Content-Type` seguem o WSDL oficial de cada serviço
//!   (`fiscal_sefaz::services::SefazService`);
//! - o cliente HTTP é `ureq` + `native-tls` (no Windows, Schannel), com
//!   identidade PKCS#12 em memória; nenhum segredo é registrado em log;
//! - os parsers de resposta ficam em `fiscal-sefaz` (sem a feature `client`,
//!   que usaria `reqwest`/`rustls`).
//!
//! Homologação é o ambiente padrão da configuração; a produção só é usada
//! quando o usuário escolhe explicitamente e confirma na interface.

use std::sync::Arc;
use std::time::Duration;

use fiscal_sefaz::request_builders::{
    build_autorizacao_request, build_consulta_recibo_request, build_consulta_request,
    build_inutilizacao_request, build_status_request,
};
use fiscal_sefaz::response_parsers::{
    parse_autorizacao_response, parse_consulta_recibo_response, parse_consulta_situacao_response,
    parse_inutilizacao_response, parse_status_response, AuthorizationResponse,
    ConsultaReciboResponse, ConsultaSituacaoResponse, InutilizacaoResponse, StatusResponse,
};
use fiscal_sefaz::services::SefazService;
use fiscal_sefaz::urls::get_sefaz_url_for_model;
use fiscal_sefaz::validate::{is_valid_xml, validate_nfe_xml};
use thiserror::Error;

use crate::certificado::Certificado;
use crate::documento::Ambiente;

/// Namespace SOAP 1.2.
pub const SOAP_NS: &str = "http://www.w3.org/2003/05/soap-envelope";
/// Namespace do portal fiscal da NF-e/NFC-e.
pub const NFE_PORTAL: &str = "http://www.portalfiscal.inf.br/nfe";
/// Versão do schema NF-e/NFC-e 4.00.
pub const NFE_VERSAO: &str = "4.00";

/// Erros de comunicação com a SEFAZ (sem senha, chave ou certificado).
#[derive(Debug, Error)]
pub enum ErroSefaz {
    #[error("Falha ao preparar a identidade TLS mútua com o certificado: {0}")]
    Tls(String),
    #[error("Falha de rede ao comunicar com a SEFAZ: {0}")]
    Rede(String),
    #[error("A SEFAZ respondeu HTTP {status}: {detalhe}")]
    Http { status: u16, detalhe: String },
    #[error("Endereço do serviço SEFAZ indisponível: {0}")]
    Configuracao(String),
    #[error("Resposta da SEFAZ inválida: {0}")]
    Resposta(String),
    #[error("XML inválido antes do envio: {0}")]
    Validacao(String),
}

impl ErroSefaz {
    fn de_ureq(erro: ureq::Error) -> Self {
        match erro {
            ureq::Error::Status(status, resposta) => {
                let corpo = resposta.into_string().unwrap_or_default();
                let detalhe = resumir_corpo(&corpo);
                Self::Http { status, detalhe }
            }
            ureq::Error::Transport(transporte) => Self::Rede(transporte.to_string()),
        }
    }
}

/// Limita o texto de erro a um tamanho seguro e remove quebras de linha.
fn resumir_corpo(corpo: &str) -> String {
    let texto = corpo.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut resumido: String = texto.chars().take(400).collect();
    if texto.chars().count() > 400 {
        resumido.push('…');
    }
    resumido
}

/// Endereço do serviço para a UF, ambiente e modelo (`55`/`65`).
pub fn endpoint(
    uf: &str,
    ambiente: Ambiente,
    modelo: u8,
    servico: SefazService,
) -> Result<String, ErroSefaz> {
    let uf = uf.trim().to_ascii_uppercase();
    if uf.len() != 2 {
        return Err(ErroSefaz::Configuracao(format!(
            "UF inválida para endpoint SEFAZ: `{uf}`"
        )));
    }
    let url = get_sefaz_url_for_model(&uf, ambiente.para_sefaz(), servico.url_key(), modelo)
        .map_err(|erro| ErroSefaz::Configuracao(erro.to_string()))?;
    Ok(url)
}

/// Monta o envelope SOAP 1.2 oficial (`nfeDadosMsg`) para o serviço.
pub fn montar_envelope_soap(servico: SefazService, dados_xml: &str) -> String {
    let meta = servico.meta();
    let namespace = format!("{NFE_PORTAL}/wsdl/{}", meta.operation);
    let mut envelope = String::with_capacity(dados_xml.len() + 420);
    envelope.push_str(
        "<soap:Envelope xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:soap=\"",
    );
    envelope.push_str(SOAP_NS);
    envelope.push_str("\"><soap:Body><nfeDadosMsg xmlns=\"");
    envelope.push_str(&namespace);
    envelope.push_str("\">");
    envelope.push_str(dados_xml);
    envelope.push_str("</nfeDadosMsg></soap:Body></soap:Envelope>");
    envelope
}

/// Cabeçalho `Content-Type` com a SOAP action oficial do serviço.
pub fn content_type_soap(servico: SefazService) -> String {
    let meta = servico.meta();
    format!(
        "application/soap+xml; charset=utf-8; action=\"{NFE_PORTAL}/wsdl/{}/{}\"",
        meta.operation, meta.method
    )
}

/// Cliente SOAP síncrono autenticado com o certificado do emitente.
pub struct ClienteSefaz {
    agent: ureq::Agent,
}

impl ClienteSefaz {
    /// Cria o cliente TLS mútuo a partir do PKCS#12 do certificado. A senha é
    /// usada apenas para abrir o PKCS#12 em memória e não é armazenada.
    pub fn novo(
        certificado: &Certificado,
        senha_pfx: &str,
        timeout: Duration,
    ) -> Result<Self, ErroSefaz> {
        let identidade = native_tls::Identity::from_pkcs12(certificado.bytes_pkcs12(), senha_pfx)
            .map_err(|erro| ErroSefaz::Tls(erro.to_string()))?;
        let conector = native_tls::TlsConnector::builder()
            .identity(identidade)
            .min_protocol_version(Some(native_tls::Protocol::Tlsv12))
            .build()
            .map_err(|erro| ErroSefaz::Tls(erro.to_string()))?;
        let agent = ureq::AgentBuilder::new()
            .tls_connector(Arc::new(conector))
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(timeout)
            .timeout_write(timeout)
            .try_proxy_from_env(false)
            .build();
        Ok(Self { agent })
    }

    /// Envia o XML de dados no envelope SOAP 1.2 e devolve o corpo da resposta
    /// (envelope SOAP completo ou XML fiscal).
    pub fn enviar(
        &self,
        url: &str,
        servico: SefazService,
        dados_xml: &str,
    ) -> Result<String, ErroSefaz> {
        let envelope = montar_envelope_soap(servico, dados_xml);
        let content_type = content_type_soap(servico);
        let resposta = self
            .agent
            .post(url)
            .set("Content-Type", &content_type)
            .set(
                "Accept",
                "application/soap+xml, application/xml, text/xml, */*",
            )
            .set("Accept-Encoding", "identity")
            .send_string(&envelope)
            .map_err(ErroSefaz::de_ureq)?;
        let status = resposta.status();
        let corpo = resposta.into_string().map_err(|erro| {
            ErroSefaz::Rede(format!("falha ao ler resposta HTTP {status}: {erro}"))
        })?;
        if !is_valid_xml(&corpo) {
            return Err(ErroSefaz::Resposta(format!(
                "HTTP {status}: resposta não contém XML válido ({})",
                resumir_corpo(&corpo)
            )));
        }
        Ok(corpo)
    }

    /// Consulta o status do serviço (`nfeStatusServicoNF`).
    pub fn consultar_status(
        &self,
        uf: &str,
        ambiente: Ambiente,
        modelo: u8,
    ) -> Result<StatusResponse, ErroSefaz> {
        let servico = SefazService::StatusServico;
        let url = endpoint(uf, ambiente, modelo, servico)?;
        let requisicao =
            build_status_request(&uf.trim().to_ascii_uppercase(), ambiente.para_sefaz());
        let resposta = self.enviar(&url, servico, &requisicao)?;
        parse_status_response(&resposta).map_err(|erro| ErroSefaz::Resposta(erro.to_string()))
    }

    /// Envia **um** documento assinado em autorização síncrona (`indSinc=1`).
    /// A NFC-e sempre usa lote de 1 documento (evita a rejeição 126).
    pub fn autorizar_xml(
        &self,
        uf: &str,
        ambiente: Ambiente,
        modelo: u8,
        xml_assinado: &str,
        id_lote: &str,
    ) -> Result<AuthorizationResponse, ErroSefaz> {
        validate_nfe_xml(xml_assinado, NFE_VERSAO)
            .map_err(|erro| ErroSefaz::Validacao(erro.to_string()))?;
        let servico = SefazService::Autorizacao;
        let url = endpoint(uf, ambiente, modelo, servico)?;
        let requisicao = build_autorizacao_request(xml_assinado, id_lote, true, false);
        let resposta = self.enviar(&url, servico, &requisicao)?;
        parse_autorizacao_response(&resposta).map_err(|erro| ErroSefaz::Resposta(erro.to_string()))
    }

    /// Consulta o resultado de um lote assíncrono pelo recibo (`nRec`),
    /// devolvendo também os blocos `<protNFe>` brutos encontrados na resposta
    /// (para anexar ao XML autorizado local).
    pub fn consultar_recibo_com_protocolos(
        &self,
        uf: &str,
        ambiente: Ambiente,
        modelo: u8,
        recibo: &str,
    ) -> Result<(ConsultaReciboResponse, Vec<String>), ErroSefaz> {
        if recibo.trim().is_empty() {
            return Err(ErroSefaz::Validacao("nRec vazio".into()));
        }
        let servico = SefazService::RetAutorizacao;
        let url = endpoint(uf, ambiente, modelo, servico)?;
        let requisicao = build_consulta_recibo_request(recibo.trim(), ambiente.para_sefaz());
        let resposta = self.enviar(&url, servico, &requisicao)?;
        let parsed = parse_consulta_recibo_response(&resposta)
            .map_err(|erro| ErroSefaz::Resposta(erro.to_string()))?;
        let protocolos = extrair_blocos_xml(&resposta, "protNFe");
        Ok((parsed, protocolos))
    }

    /// Consulta a situação de uma NF-e/NFC-e pela chave de acesso.
    pub fn consultar_protocolo(
        &self,
        uf: &str,
        ambiente: Ambiente,
        modelo: u8,
        chave_acesso: &str,
    ) -> Result<ConsultaSituacaoResponse, ErroSefaz> {
        let chave: String = chave_acesso.chars().filter(char::is_ascii_digit).collect();
        if chave.len() != 44 {
            return Err(ErroSefaz::Validacao(format!(
                "chave de acesso deve ter 44 dígitos (tem {})",
                chave.len()
            )));
        }
        let servico = SefazService::ConsultaProtocolo;
        let url = endpoint(uf, ambiente, modelo, servico)?;
        let requisicao = build_consulta_request(&chave, ambiente.para_sefaz());
        let resposta = self.enviar(&url, servico, &requisicao)?;
        parse_consulta_situacao_response(&resposta)
            .map_err(|erro| ErroSefaz::Resposta(erro.to_string()))
    }

    /// Envia um XML de inutilização já assinado (`<inutNFe>` com `<Signature>`)
    /// e devolve a resposta parseada junto com o `<retInutNFe>` limpo (sem
    /// envelope SOAP) para anexar e persistir.
    pub fn enviar_inutilizacao_bruto(
        &self,
        uf: &str,
        ambiente: Ambiente,
        modelo: u8,
        xml_inut_assinado: &str,
    ) -> Result<(InutilizacaoResponse, String), ErroSefaz> {
        let servico = SefazService::Inutilizacao;
        let url = endpoint(uf, ambiente, modelo, servico)?;
        let resposta = self.enviar(&url, servico, xml_inut_assinado)?;
        let parsed = parse_inutilizacao_response(&resposta)
            .map_err(|erro| ErroSefaz::Resposta(erro.to_string()))?;
        let limpo = extrair_xml_fiscal(&resposta, "retInutNFe");
        Ok((parsed, limpo))
    }
}

/// Monta e assina o XML de inutilização de faixa (`<inutNFe>`), usando o
/// certificado do emitente. O ano é o ano corrente com dois dígitos.
#[allow(clippy::too_many_arguments)]
pub fn montar_inutilizacao_assinada(
    uf: &str,
    ambiente: Ambiente,
    modelo: u8,
    documento_emitente: &str,
    serie: u32,
    numero_inicial: u32,
    numero_final: u32,
    justificativa: &str,
    certificado: &Certificado,
) -> Result<String, ErroSefaz> {
    if numero_inicial == 0 || numero_final < numero_inicial {
        return Err(ErroSefaz::Validacao(
            "faixa de numeração inválida para inutilização (início deve ser ≥ 1 e fim ≥ início)"
                .into(),
        ));
    }
    let justificativa = justificativa.trim();
    let tamanho = justificativa.chars().count();
    if !(15..=255).contains(&tamanho) {
        return Err(ErroSefaz::Validacao(format!(
            "justificativa da inutilização deve ter de 15 a 255 caracteres (tem {tamanho})"
        )));
    }
    let uf = uf.trim().to_ascii_uppercase();
    let ano = (chrono::Local::now().format("%y").to_string())
        .parse::<u16>()
        .unwrap_or(0);
    let modelo_str = format!("{modelo:02}");
    let xml = build_inutilizacao_request(
        ano,
        &documento_emitente
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>(),
        &modelo_str,
        serie,
        numero_inicial,
        numero_final,
        justificativa,
        ambiente.para_sefaz(),
        &uf,
    );
    certificado
        .assinar_inutilizacao(&xml)
        .map_err(|erro| ErroSefaz::Validacao(format!("falha ao assinar inutilização: {erro}")))
}

/// Extrai todos os blocos `<nome_local ...>...</nome_local>` de um XML,
/// aceitando prefixos de namespace (`nfe:`, `nfeResultMsg:`) e envelope SOAP.
fn extrair_blocos_xml(xml: &str, nome_local: &str) -> Vec<String> {
    let mut blocos = Vec::new();
    let mut i = 0usize;
    while i < xml.len() {
        if xml.as_bytes()[i] == b'<' {
            let rest = &xml[i + 1..];
            let fim_nome = rest
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .unwrap_or(rest.len());
            let tag = &rest[..fim_nome];
            let local = tag.rsplit(':').next().unwrap_or(tag);
            let invalido = tag.starts_with('/')
                || tag.starts_with('!')
                || tag.starts_with('?')
                || tag.is_empty();
            if !invalido && local == nome_local {
                if let Some(gt) = xml[i..].find('>') {
                    let cabecalho = &xml[i..i + gt];
                    let inicio_conteudo = i + gt + 1;
                    if !cabecalho.ends_with('/') {
                        if let Some(fim) = achar_fechamento_xml(xml, inicio_conteudo, nome_local) {
                            blocos.push(xml[i..fim].to_string());
                            i = fim;
                            continue;
                        }
                    } else {
                        blocos.push(xml[i..inicio_conteudo].to_string());
                        i = inicio_conteudo;
                        continue;
                    }
                }
            }
        }
        let passo = xml[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        i += passo;
    }
    blocos
}

fn achar_fechamento_xml(xml: &str, inicio: usize, nome_local: &str) -> Option<usize> {
    let mut i = inicio;
    while i + 1 < xml.len() {
        if &xml.as_bytes()[i..i + 2] == b"</" {
            let rest = &xml[i + 2..];
            let fim = rest.find('>')?;
            let tag = rest[..fim].trim();
            let local = tag.rsplit(':').next().unwrap_or(tag);
            if local == nome_local {
                return Some(i + 2 + fim + 1);
            }
        }
        let passo = xml[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        i += passo;
    }
    None
}

/// Extrai o primeiro bloco `<nome_local>` de uma resposta SOAP/XML (usado
/// para persistir `<protNFe>` e `<retInutNFe>`). Se não encontrar, devolve a
/// resposta original sem espaços nas pontas.
pub fn extrair_xml_fiscal(resposta: &str, nome_local: &str) -> String {
    extrair_blocos_xml(resposta, nome_local)
        .into_iter()
        .next()
        .unwrap_or_else(|| resposta.trim().to_string())
}

/// Extrai o texto interno do primeiro bloco `<nome_local>` (ex.: `nProt`,
/// `dhRecbto`) de uma resposta SOAP/XML. Devolve `None` se o bloco não existir
/// ou estiver vazio.
pub fn extrair_valor_tag(xml: &str, nome_local: &str) -> Option<String> {
    let bloco = extrair_blocos_xml(xml, nome_local).into_iter().next()?;
    let inicio = bloco.find('>')? + 1;
    let fim = bloco.rfind("</")?;
    if fim < inicio {
        return None;
    }
    let valor = bloco[inicio..fim].trim();
    if valor.is_empty() {
        None
    } else {
        Some(valor.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_soap_contem_namespace_e_operacao() {
        let dados = "<consStatServ xmlns=\"http://www.portalfiscal.inf.br/nfe\" versao=\"4.00\"><cUF>41</cUF></consStatServ>";
        let envelope = montar_envelope_soap(SefazService::StatusServico, dados);
        assert!(envelope.starts_with("<soap:Envelope xmlns:xsi="));
        assert!(envelope.contains("xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\""));
        assert!(envelope.contains(
            "<nfeDadosMsg xmlns=\"http://www.portalfiscal.inf.br/nfe/wsdl/NFeStatusServico4\">"
        ));
        assert!(envelope.contains(dados));
        assert!(envelope.ends_with("</nfeDadosMsg></soap:Body></soap:Envelope>"));
    }

    #[test]
    fn content_type_tem_soap_action_oficial() {
        assert_eq!(
            content_type_soap(SefazService::Autorizacao),
            "application/soap+xml; charset=utf-8; action=\"http://www.portalfiscal.inf.br/nfe/wsdl/NFeAutorizacao4/nfeAutorizacaoLote\""
        );
        assert_eq!(
            content_type_soap(SefazService::Inutilizacao),
            "application/soap+xml; charset=utf-8; action=\"http://www.portalfiscal.inf.br/nfe/wsdl/NFeInutilizacao4/nfeInutilizacaoNF\""
        );
    }

    #[test]
    fn endpoint_usa_autorizador_por_uf_e_modelo() {
        let nfe_pr = endpoint("PR", Ambiente::Homologacao, 55, SefazService::Autorizacao)
            .expect("endpoint PR NF-e");
        assert!(nfe_pr.contains("pr.gov.br") || nfe_pr.contains("fazenda.pr.gov.br"));
        let nfce_sp = endpoint("SP", Ambiente::Homologacao, 65, SefazService::Autorizacao)
            .expect("endpoint SP NFC-e");
        assert!(nfce_sp.starts_with("https://"));
        assert!(endpoint("XX", Ambiente::Homologacao, 55, SefazService::StatusServico).is_err());
    }

    #[test]
    fn parseia_respostas_com_rejeicoes_relevantes() {
        let casos = [
            ("401", "CPF do remetente inválido"),
            ("495", "Série do remetente inválida para CPF"),
            ("560", "CNPJ/CPF do remetente difere do primeiro da lote"),
            ("781", "NFC-e rejeitada"),
            ("126", "Lote com mais de uma NFC-e"),
            ("225", "Falha no Schema XML"),
        ];
        for (cstat, motivo) in casos {
            let xml = format!(
                "<soap:Envelope xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\"><soap:Body><retEnviNFe xmlns=\"http://www.portalfiscal.inf.br/nfe\"><cStat>104</cStat><protNFe versao=\"4.00\"><infProt><cStat>{cstat}</cStat><xMotivo>{motivo}</xMotivo><chNFe>{}</chNFe></infProt></protNFe></retEnviNFe></soap:Body></soap:Envelope>",
                "0".repeat(44)
            );
            let resposta = parse_autorizacao_response(&xml).expect("parse");
            assert_eq!(resposta.status_code, cstat);
            assert_eq!(resposta.status_message, motivo);
            assert!(resposta.protocol_number.is_none());
            assert!(!crate::fiscal::cstat_autorizado(&resposta.status_code));
        }
    }

    #[test]
    fn extrai_valor_e_bloco_de_resposta_soap() {
        let soap = "<soap:Envelope><soap:Body><nfeResultMsg><retConsSitNFe><protNFe versao=\"4.00\"><infProt><nProt>141260000000001</nProt><dhRecbto>2026-12-23T10:31:00-03:00</dhRecbto><cStat>100</cStat></infProt></protNFe></retConsSitNFe></nfeResultMsg></soap:Body></soap:Envelope>";
        assert_eq!(
            extrair_valor_tag(soap, "nProt").as_deref(),
            Some("141260000000001")
        );
        assert_eq!(
            extrair_valor_tag(soap, "dhRecbto").as_deref(),
            Some("2026-12-23T10:31:00-03:00")
        );
        assert!(extrair_valor_tag(soap, "xInexistente").is_none());
        let bloco = extrair_xml_fiscal(soap, "protNFe");
        assert!(bloco.starts_with("<protNFe"));
        assert!(bloco.ends_with("</protNFe>"));
    }

    #[test]
    fn parseia_status_e_inutilizacao_com_soap() {
        let status = "<soap:Envelope xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\"><soap:Body><retConsStatServ xmlns=\"http://www.portalfiscal.inf.br/nfe\"><cStat>107</cStat><xMotivo>Servico em Operacao</xMotivo><tMed>1</tMed></retConsStatServ></soap:Body></soap:Envelope>";
        let resposta = parse_status_response(status).expect("status");
        assert_eq!(resposta.status_code, "107");

        let inut = "<soap:Envelope xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\"><soap:Body><retInutNFe xmlns=\"http://www.portalfiscal.inf.br/nfe\"><infInut><cStat>102</cStat><xMotivo>Inutilizacao de numero homologado</xMotivo><nProt>135260000000001</nProt></infInut></retInutNFe></soap:Body></soap:Envelope>";
        let resposta = parse_inutilizacao_response(inut).expect("inut");
        assert_eq!(resposta.c_stat, "102");
        assert_eq!(resposta.n_prot.as_deref(), Some("135260000000001"));
    }
}
