//! Carregamento seguro do certificado digital A1 (`.pfx`/`.p12`), assinatura
//! XML-DSig e conferência entre o certificado e o emitente (e-CNPJ ↔ CNPJ,
//! e-CPF ↔ CPF).
//!
//! Segurança:
//! - o caminho do certificado vem da configuração local (nunca versionada);
//! - a senha vem do campo da interface, da variável de ambiente
//!   `OKAMIS_CERT_SENHA` (configurável) ou de um arquivo `.env` local ignorado
//!   pelo Git — **nunca** é gravada em `config_fiscal.json`, em logs ou em
//!   mensagens de erro;
//! - `Certificado` não implementa `Debug`, evitando vazamento acidental de
//!   chave privada/senha em logs;
//! - o arquivo `.pfx/.p12` e chaves são ignorados pelo `.gitignore`.
//!
//! A assinatura usa `fiscal-crypto` (Rust puro): XML-DSig com C14N 1.0 do
//! `<infNFe>` e RSA-SHA1, algoritmo fixado pelo schema da NF-e/NFC-e (SHA-256
//! provoca rejeição 225 - falha no schema). A validação completa da cadeia
//! ICP-Brasil não é feita offline; a SEFAZ valida o certificado no TLS mútuo e
//! na assinatura. Para o TLS mútuo usamos o mesmo PKCS#12 via `native-tls`
//! (Schannel no Windows).

use std::fs;
use std::path::Path;

use chrono::{Local, NaiveDate};
use fiscal_core::types::{CertificateData, CertificateInfo};
use fiscal_crypto::certificate::{
    get_certificate_info, load_certificate, sign_inutilizacao_xml, sign_xml,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::documento::{somente_digitos, validar_cnpj, validar_cpf, Emitente};

/// Nome padrão da variável de ambiente (ou chave no `.env`) da senha do PFX.
pub const VARIAVEL_SENHA_PADRAO: &str = "OKAMIS_CERT_SENHA";
/// Tamanho máximo aceito para um arquivo PKCS#12 (evita leitura acidental de
/// arquivos enormes).
const TAMANHO_MAXIMO_PFX: u64 = 20 * 1024 * 1024;
/// Dias para avisar sobre expiração próxima.
pub const DIAS_AVISO_VENCIMENTO: i64 = 30;

#[derive(Debug, Error)]
pub enum ErroCertificado {
    #[error("Certificado não encontrado em `{0}`.")]
    ArquivoNaoEncontrado(String),
    #[error("Não foi possível ler o certificado: {0}")]
    Leitura(String),
    #[error("Certificado inválido ou senha incorreta (verifique o arquivo .pfx/.p12 e a senha). Detalhe técnico: {0}")]
    SenhaOuFormatoInvalido(String),
    #[error(
        "Certificado expirado em {validade} (hoje é {hoje}). Renove o certificado antes de emitir."
    )]
    Expirado {
        validade: NaiveDate,
        hoje: NaiveDate,
    },
    #[error("Certificado ainda não é válido: início da validade em {inicio} (hoje é {hoje}).")]
    AindaNaoValido { inicio: NaiveDate, hoje: NaiveDate },
    #[error("Certificado não corresponde ao emitente: {0}")]
    TitularDivergente(String),
    #[error("Não foi possível localizar o documento (CNPJ/CPF) no Common Name (CN) do certificado: `{0}`. Use um certificado ICP-Brasil e-CNPJ ou e-CPF cujo CN contenha o documento do titular.")]
    DocumentoAusenteNoCertificado(String),
    #[error("Senha do certificado não informada. Digite a senha na tela, defina a variável de ambiente `{variavel}` ou crie um arquivo `.env` local com `{variavel}=...` (nunca versione a senha).")]
    SenhaAusente { variavel: String },
    #[error("Falha ao assinar o XML: {0}")]
    Assinatura(String),
}

/// Resumo público do certificado para exibição (sem chave privada/senha).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumoCertificado {
    pub common_name: String,
    pub emissor: String,
    pub numero_serie: String,
    pub valido_de: NaiveDate,
    pub valido_ate: NaiveDate,
    pub dias_para_expirar: i64,
}

/// Certificado carregado em memória, pronto para assinatura XML e TLS mútuo.
///
/// Intencionalmente **não** implementa `Debug`/`Display` para não expor chave
/// privada ou senha em logs.
pub struct Certificado {
    /// Conteúdo PKCS#12 original; usado apenas para criar a identidade TLS
    /// mútua em memória (nunca é gravado nem registrado em log).
    pkcs12: Vec<u8>,
    dados: CertificateData,
    info: CertificateInfo,
}

impl Certificado {
    /// Lê o arquivo `.pfx/.p12`, valida a senha e extrai chave/certificado/info.
    pub fn carregar(caminho: &Path, senha: &str) -> Result<Self, ErroCertificado> {
        if !caminho.is_file() {
            return Err(ErroCertificado::ArquivoNaoEncontrado(
                caminho.display().to_string(),
            ));
        }
        let metadados = fs::metadata(caminho).map_err(|erro| {
            ErroCertificado::Leitura(format!("falha ao consultar {}: {erro}", caminho.display()))
        })?;
        if metadados.len() == 0 {
            return Err(ErroCertificado::Leitura(format!(
                "arquivo {} está vazio",
                caminho.display()
            )));
        }
        if metadados.len() > TAMANHO_MAXIMO_PFX {
            return Err(ErroCertificado::Leitura(format!(
                "arquivo {} excede o limite de {} MB",
                caminho.display(),
                TAMANHO_MAXIMO_PFX / (1024 * 1024)
            )));
        }
        let bytes = fs::read(caminho).map_err(|erro| {
            ErroCertificado::Leitura(format!("falha ao ler {}: {erro}", caminho.display()))
        })?;
        let dados = load_certificate(&bytes, senha).map_err(|erro| {
            // Não inclui senha; `FiscalError` descreve apenas o formato/parse.
            ErroCertificado::SenhaOuFormatoInvalido(erro.to_string())
        })?;
        let info = get_certificate_info(&bytes, senha)
            .map_err(|erro| ErroCertificado::SenhaOuFormatoInvalido(erro.to_string()))?;
        Ok(Self {
            pkcs12: bytes,
            dados,
            info,
        })
    }

    /// Bytes PKCS#12 originais para montar a identidade TLS mútua com
    /// `native_tls::Identity::from_pkcs12(bytes, senha)`. A senha não é
    /// armazenada no `Certificado`.
    pub fn bytes_pkcs12(&self) -> &[u8] {
        &self.pkcs12
    }

    pub fn resumo(&self) -> ResumoCertificado {
        resumo_de_info(&self.info, Local::now().date_naive())
    }

    /// Confere validade e vínculo do CN do certificado com o documento do
    /// emitente (e-CNPJ ↔ CNPJ, e-CPF ↔ CPF).
    pub fn conferir_emitente(&self, emitente: &Emitente) -> Result<(), ErroCertificado> {
        conferir_info_emitente(&self.info, emitente, Local::now().date_naive())
    }

    /// Assina o XML da NF-e/NFC-e (`<infNFe>`), inserindo `<Signature>`.
    pub fn assinar_xml(&self, xml: &str) -> Result<String, ErroCertificado> {
        sign_xml(xml, &self.dados.private_key, &self.dados.certificate)
            .map_err(|erro| ErroCertificado::Assinatura(erro.to_string()))
    }

    /// Assina o XML de inutilização (`<inutNFe>`), inserindo `<Signature>`.
    pub fn assinar_inutilizacao(&self, xml: &str) -> Result<String, ErroCertificado> {
        sign_inutilizacao_xml(xml, &self.dados.private_key, &self.dados.certificate)
            .map_err(|erro| ErroCertificado::Assinatura(erro.to_string()))
    }
}

fn resumo_de_info(info: &CertificateInfo, hoje: NaiveDate) -> ResumoCertificado {
    ResumoCertificado {
        common_name: info.common_name.clone(),
        emissor: info.issuer.clone(),
        numero_serie: info.serial_number.clone(),
        valido_de: info.valid_from,
        valido_ate: info.valid_until,
        dias_para_expirar: (info.valid_until - hoje).num_days(),
    }
}

/// Resolve a senha do certificado sem persistir segredos: prioridade para o
/// campo da UI; depois variável de ambiente; por último arquivo `.env`.
pub fn resolver_senha(
    senha_informada: Option<&str>,
    variavel_ambiente: &str,
    arquivo_env: &Path,
) -> Result<String, ErroCertificado> {
    if let Some(senha) = senha_informada {
        if !senha.is_empty() {
            return Ok(senha.to_string());
        }
    }
    let variavel = if variavel_ambiente.trim().is_empty() {
        VARIAVEL_SENHA_PADRAO
    } else {
        variavel_ambiente.trim()
    };
    if let Ok(valor) = std::env::var(variavel) {
        if !valor.is_empty() {
            return Ok(valor);
        }
    }
    if let Ok(conteudo) = fs::read_to_string(arquivo_env) {
        for linha in conteudo.lines() {
            let linha = linha.trim();
            if linha.is_empty() || linha.starts_with('#') {
                continue;
            }
            let sem_export = linha.strip_prefix("export ").unwrap_or(linha).trim();
            if let Some((chave, valor)) = sem_export.split_once('=') {
                if chave.trim() == variavel {
                    let valor = valor.trim().trim_matches('"').trim_matches('\'');
                    if !valor.is_empty() {
                        return Ok(valor.to_string());
                    }
                }
            }
        }
    }
    Err(ErroCertificado::SenhaAusente {
        variavel: variavel.to_string(),
    })
}

/// Confere `CertificateInfo` contra o emitente e a data de referência.
/// Função pura para permitir testes sem certificado real.
pub fn conferir_info_emitente(
    info: &CertificateInfo,
    emitente: &Emitente,
    hoje: NaiveDate,
) -> Result<(), ErroCertificado> {
    if hoje < info.valid_from {
        return Err(ErroCertificado::AindaNaoValido {
            inicio: info.valid_from,
            hoje,
        });
    }
    if hoje > info.valid_until {
        return Err(ErroCertificado::Expirado {
            validade: info.valid_until,
            hoje,
        });
    }
    let documento = emitente.documento();
    conferir_cn_documento(&info.common_name, emitente.eh_cpf(), &documento)?;
    Ok(())
}

fn conferir_cn_documento(
    common_name: &str,
    eh_cpf_esperado: bool,
    documento_esperado: &str,
) -> Result<(), ErroCertificado> {
    let digitos_cn = somente_digitos(common_name);
    if !documento_esperado.is_empty() && digitos_cn.contains(documento_esperado) {
        return Ok(());
    }
    let encontrados = documentos_no_texto(common_name);
    let mesmo_tipo: Vec<&String> = encontrados
        .iter()
        .filter(|(eh_cpf, _)| *eh_cpf == eh_cpf_esperado)
        .map(|(_, doc)| doc)
        .collect();
    if !mesmo_tipo.is_empty() {
        let rotulo = if eh_cpf_esperado { "CPF" } else { "CNPJ" };
        let formatado = if eh_cpf_esperado {
            crate::documento::formatar_cpf(documento_esperado)
        } else {
            crate::documento::formatar_cnpj(documento_esperado)
        };
        return Err(ErroCertificado::TitularDivergente(format!(
            "o CN do certificado contém {rotulo} diferente do {rotulo} do emitente ({formatado})."
        )));
    }
    if !encontrados.is_empty() {
        let tipo_encontrado = if encontrados[0].0 {
            "e-CPF (CPF)"
        } else {
            "e-CNPJ (CNPJ)"
        };
        let tipo_esperado = if eh_cpf_esperado {
            "e-CPF (CPF)"
        } else {
            "e-CNPJ (CNPJ)"
        };
        return Err(ErroCertificado::TitularDivergente(format!(
            "o certificado é do tipo {tipo_encontrado}, mas o emitente é {tipo_esperado} (certificado ↔ emitente incompatíveis)."
        )));
    }
    Err(ErroCertificado::DocumentoAusenteNoCertificado(
        common_name.to_string(),
    ))
}

/// Extrai documentos válidos (CPF/CNPJ) presentes no texto (ex.: CN do
/// certificado). Aceita sufixo contínuo ou formatado.
fn documentos_no_texto(texto: &str) -> Vec<(bool, String)> {
    let mut encontrados: Vec<(bool, String)> = Vec::new();
    let mut atual = String::new();
    let empurrar = |bruto: &mut String, encontrados: &mut Vec<(bool, String)>| {
        let digitos = somente_digitos(bruto);
        bruto.clear();
        if digitos.len() == 11 && validar_cpf(&digitos) {
            encontrados.push((true, digitos));
        } else if digitos.len() == 14 && validar_cnpj(&digitos) {
            encontrados.push((false, digitos));
        }
    };
    for caractere in texto.chars() {
        if caractere.is_ascii_digit() || matches!(caractere, '.' | '-' | '/' | ' ') {
            atual.push(caractere);
        } else {
            empurrar(&mut atual, &mut encontrados);
        }
    }
    empurrar(&mut atual, &mut encontrados);
    // Fallback: CN pode conter o documento em trechos separados por pontuação
    // ou outros números; tenta o sufixo numérico completo.
    if encontrados.is_empty() {
        let todos = somente_digitos(texto);
        for tamanho in [14usize, 11usize] {
            if todos.len() >= tamanho {
                let sufixo = &todos[todos.len() - tamanho..];
                let valido = if tamanho == 14 {
                    validar_cnpj(sufixo)
                } else {
                    validar_cpf(sufixo)
                };
                if valido {
                    encontrados.push((tamanho == 11, sufixo.to_string()));
                    break;
                }
            }
        }
    }
    encontrados
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documento::{DadosEmitente, RegimeTributario};

    fn data(ano: i32, mes: u32, dia: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(ano, mes, dia).expect("data válida")
    }

    fn emitente_cnpj() -> Emitente {
        Emitente::Cnpj {
            cnpj: "11.222.333/0001-81".into(),
            dados: DadosEmitente {
                razao_social: "Okamis Comércio Ltda".into(),
                regime: RegimeTributario::SimplesNacional,
                ..Default::default()
            },
        }
    }

    fn emitente_cpf() -> Emitente {
        Emitente::Cpf {
            cpf: "529.982.247-25".into(),
            dados: DadosEmitente {
                razao_social: "Produtor Rural Exemplo".into(),
                regime: RegimeTributario::Normal,
                ..Default::default()
            },
        }
    }

    fn info(cn: &str, de: NaiveDate, ate: NaiveDate) -> CertificateInfo {
        CertificateInfo::new(cn, de, ate, "01", "AC Exemplo")
    }

    #[test]
    fn confere_ecnpj_com_emitente_cnpj() {
        let info = info(
            "OKAMIS COMERCIO LTDA:11222333000181",
            data(2025, 1, 1),
            data(2027, 1, 1),
        );
        assert!(conferir_info_emitente(&info, &emitente_cnpj(), data(2026, 6, 1)).is_ok());
    }

    #[test]
    fn confere_ecpf_com_emitente_cpf() {
        let info = info(
            "PRODUTOR RURAL EXEMPLO:52998224725",
            data(2025, 1, 1),
            data(2027, 1, 1),
        );
        assert!(conferir_info_emitente(&info, &emitente_cpf(), data(2026, 6, 1)).is_ok());
    }

    #[test]
    fn rejeita_cnpj_divergente_no_certificado() {
        let info = info(
            "OUTRA EMPRESA LTDA:45997418000153",
            data(2025, 1, 1),
            data(2027, 1, 1),
        );
        let erro = conferir_info_emitente(&info, &emitente_cnpj(), data(2026, 6, 1))
            .unwrap_err()
            .to_string();
        assert!(erro.contains("diferente do CNPJ do emitente"));
    }

    #[test]
    fn rejeita_certificado_ecpf_para_emitente_cnpj() {
        let info = info(
            "PRODUTOR RURAL EXEMPLO:52998224725",
            data(2025, 1, 1),
            data(2027, 1, 1),
        );
        let erro = conferir_info_emitente(&info, &emitente_cnpj(), data(2026, 6, 1))
            .unwrap_err()
            .to_string();
        assert!(erro.contains("e-CPF") && erro.contains("e-CNPJ"));
    }

    #[test]
    fn rejeita_certificado_expirado_e_futuro() {
        let expirado = info(
            "OKAMIS COMERCIO LTDA:11222333000181",
            data(2025, 1, 1),
            data(2025, 12, 31),
        );
        let erro = conferir_info_emitente(&expirado, &emitente_cnpj(), data(2026, 6, 1))
            .unwrap_err()
            .to_string();
        assert!(erro.contains("expirado"));
        let futuro = info(
            "OKAMIS COMERCIO LTDA:11222333000181",
            data(2026, 7, 1),
            data(2027, 7, 1),
        );
        let erro = conferir_info_emitente(&futuro, &emitente_cnpj(), data(2026, 6, 1))
            .unwrap_err()
            .to_string();
        assert!(erro.contains("ainda não é válido"));
    }

    #[test]
    fn rejeita_cn_sem_documento() {
        let info = info("OKAMIS COMERCIO LTDA", data(2025, 1, 1), data(2027, 1, 1));
        let erro = conferir_info_emitente(&info, &emitente_cnpj(), data(2026, 6, 1))
            .unwrap_err()
            .to_string();
        assert!(erro.contains("Common Name"));
    }

    #[test]
    fn resolve_senha_priorizando_campo_depois_env_depois_env_file() {
        let caminho_env =
            std::env::temp_dir().join(format!("okamis_env_teste_{}.env", std::process::id()));
        let variavel = format!("OKAMIS_TESTE_SENHA_{}", std::process::id());
        fs::write(
            &caminho_env,
            format!("# comentario\n{variavel}=do_env_file\n"),
        )
        .unwrap();

        assert_eq!(
            resolver_senha(Some("digitada"), &variavel, &caminho_env).unwrap(),
            "digitada"
        );

        std::env::set_var(&variavel, "do_ambiente");
        assert_eq!(
            resolver_senha(Some(""), &variavel, &caminho_env).unwrap(),
            "do_ambiente"
        );
        std::env::remove_var(&variavel);

        assert_eq!(
            resolver_senha(None, &variavel, &caminho_env).unwrap(),
            "do_env_file"
        );

        let _ = fs::remove_file(&caminho_env);
        let erro = resolver_senha(None, &variavel, Path::new("nao_existe.env"))
            .unwrap_err()
            .to_string();
        assert!(erro.contains(&variavel));
        assert!(!erro.contains("do_env_file"));
    }

    #[test]
    fn carregar_inexistente_falha_sem_expor_senha() {
        let erro = Certificado::carregar(Path::new("nao_existe.pfx"), "segredo123")
            .err()
            .expect("erro")
            .to_string();
        assert!(erro.contains("não encontrado"));
        assert!(!erro.contains("segredo123"));
    }
}
