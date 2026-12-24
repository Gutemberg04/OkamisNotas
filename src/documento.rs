//! Modelo tipado de emitente/destinatário, validação de CPF/CNPJ, séries por
//! tipo de emitente e conversão para os tipos do `fiscal-core`.
//!
//! Referências normativas:
//! - NT 2018.001: emissão de NF-e (modelo 55) por emitente pessoa física (CPF),
//!   com IE vinculada ao CPF, certificado e-CPF e séries reservadas.
//! - NT 2023.002 / Ajuste SINIEF 54/2022: NFC-e (modelo 65) para emitente CPF,
//!   também com séries reservadas (faixa 920–969 adotada aqui de forma
//!   conservadora; a SEFAZ pode aceitar faixas adicionais).
//! - NFF (Nota Fiscal Fácil, `tpEmis=3`): não usa série reservada e depende de
//!   assinatura pela SVRS; **não** é suportada por este aplicativo. A validação
//!   abaixo rejeita qualquer série fora da faixa do tipo de emitente e explica
//!   isso ao usuário.
//!
//! As faixas aplicadas por este app são:
//! - emitente CNPJ: 000–889;
//! - emitente CPF: 920–969 (software próprio, ex.: produtor rural).
//!
//! Rejeições SEFAZ relacionadas (ver `fiscal::explicar_cstat`):
//! - 401: CPF do emitente inválido;
//! - 495: CPF do emitente com série incompatível;
//! - 560: CNPJ base/CPF do emitente difere do da primeira NF-e do lote.

use std::fmt;

use fiscal_core::newtypes::IbgeCode;
use fiscal_core::types::{IssuerData, RecipientData, TaxRegime};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Faixa mínima de série para emitente CNPJ.
pub const SERIE_CNPJ_MIN: u32 = 0;
/// Faixa máxima de série para emitente CNPJ.
pub const SERIE_CNPJ_MAX: u32 = 889;
/// Faixa mínima de série para emitente CPF.
pub const SERIE_CPF_MIN: u32 = 920;
/// Faixa máxima de série para emitente CPF.
pub const SERIE_CPF_MAX: u32 = 969;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ErroDocumento {
    #[error("CPF inválido (informe 11 dígitos válidos): {0}")]
    CpfInvalido(String),
    #[error("CNPJ inválido (informe 14 dígitos válidos): {0}")]
    CnpjInvalido(String),
    #[error("Campo obrigatório não informado: {0}")]
    CampoObrigatorio(String),
    #[error("Série incompatível com o emitente: {0}")]
    SerieIncompativel(String),
    #[error("Endereço inválido: {0}")]
    EnderecoInvalido(String),
    #[error("Destinatário sem documento só é permitido em NFC-e (modelo 65) e com autorização explícita: {0}")]
    SemDocumentoNaoPermitido(String),
}

/// Remove tudo que não seja dígito ASCII.
pub fn somente_digitos(valor: &str) -> String {
    valor.chars().filter(char::is_ascii_digit).collect()
}

fn digitos_repetidos(digitos: &[u8]) -> bool {
    digitos.windows(2).all(|par| par[0] == par[1])
}

/// Valida um CPF (aceita pontuação; valida comprimento, repetição e os dois
/// dígitos verificadores pelo módulo 11).
pub fn validar_cpf(valor: &str) -> bool {
    let digitos = somente_digitos(valor);
    if digitos.len() != 11 {
        return false;
    }
    let bytes = digitos.as_bytes();
    if bytes.iter().any(|b| !b.is_ascii_digit()) || digitos_repetidos(bytes) {
        return false;
    }
    for posicao in [9usize, 10usize] {
        let mut soma = 0u32;
        for (indice, byte) in bytes[..posicao].iter().enumerate() {
            soma += u32::from(byte - b'0') * (posicao as u32 + 1 - indice as u32);
        }
        let resto = soma % 11;
        let digito = if resto < 2 { 0 } else { 11 - resto };
        if u32::from(bytes[posicao] - b'0') != digito {
            return false;
        }
    }
    true
}

/// Valida um CNPJ (aceita pontuação; valida comprimento, repetição e os dois
/// dígitos verificadores pelo módulo 11 com os pesos da Receita Federal).
pub fn validar_cnpj(valor: &str) -> bool {
    let digitos = somente_digitos(valor);
    if digitos.len() != 14 {
        return false;
    }
    let bytes = digitos.as_bytes();
    if bytes.iter().any(|b| !b.is_ascii_digit()) || digitos_repetidos(bytes) {
        return false;
    }
    const PESOS_1: [u32; 12] = [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    const PESOS_2: [u32; 13] = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    let calcular = |quantidade: usize, pesos: &[u32]| -> u8 {
        let soma: u32 = bytes[..quantidade]
            .iter()
            .zip(pesos.iter())
            .map(|(byte, peso)| u32::from(byte - b'0') * peso)
            .sum();
        let resto = soma % 11;
        if resto < 2 {
            b'0'
        } else {
            b'0' + (11 - resto) as u8
        }
    };
    calcular(12, &PESOS_1) == bytes[12] && calcular(13, &PESOS_2) == bytes[13]
}

/// Formata CPF como `000.000.000-00` (retorna o valor original se inválido no
/// tamanho, apenas para exibição).
pub fn formatar_cpf(valor: &str) -> String {
    let digitos = somente_digitos(valor);
    if digitos.len() != 11 {
        return valor.to_string();
    }
    format!(
        "{}.{}.{}-{}",
        &digitos[0..3],
        &digitos[3..6],
        &digitos[6..9],
        &digitos[9..11]
    )
}

/// Formata CNPJ como `00.000.000/0000-00`.
pub fn formatar_cnpj(valor: &str) -> String {
    let digitos = somente_digitos(valor);
    if digitos.len() != 14 {
        return valor.to_string();
    }
    format!(
        "{}.{}.{}/{}-{}",
        &digitos[0..2],
        &digitos[2..5],
        &digitos[5..8],
        &digitos[8..12],
        &digitos[12..14]
    )
}

/// Formata CEP como `00000-000`.
pub fn formatar_cep(valor: &str) -> String {
    let digitos = somente_digitos(valor);
    if digitos.len() != 8 {
        return valor.to_string();
    }
    format!("{}-{}", &digitos[0..5], &digitos[5..8])
}

/// Código IBGE da UF (duas primeiras posições do código de município).
pub fn codigo_ibge_uf(uf: &str) -> Option<&'static str> {
    match uf.trim().to_ascii_uppercase().as_str() {
        "RO" => Some("11"),
        "AC" => Some("12"),
        "AM" => Some("13"),
        "RR" => Some("14"),
        "PA" => Some("15"),
        "AP" => Some("16"),
        "TO" => Some("17"),
        "MA" => Some("21"),
        "PI" => Some("22"),
        "CE" => Some("23"),
        "RN" => Some("24"),
        "PB" => Some("25"),
        "PE" => Some("26"),
        "AL" => Some("27"),
        "SE" => Some("28"),
        "BA" => Some("29"),
        "MG" => Some("31"),
        "ES" => Some("32"),
        "RJ" => Some("33"),
        "SP" => Some("35"),
        "PR" => Some("41"),
        "SC" => Some("42"),
        "RS" => Some("43"),
        "MS" => Some("50"),
        "MT" => Some("51"),
        "GO" => Some("52"),
        "DF" => Some("53"),
        _ => None,
    }
}

/// UFs brasileiras válidas.
pub const UFS: [&str; 27] = [
    "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR",
    "PE", "PI", "RJ", "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO",
];

/// Modelo do documento fiscal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeloDocumento {
    #[default]
    Nfe,
    Nfce,
}

impl ModeloDocumento {
    pub fn codigo(self) -> u8 {
        match self {
            Self::Nfe => 55,
            Self::Nfce => 65,
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Nfe => "NF-e (55)",
            Self::Nfce => "NFC-e (65)",
        }
    }
}

/// Ambiente da SEFAZ. Homologação é o padrão seguro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ambiente {
    #[default]
    Homologacao,
    Producao,
}

impl Ambiente {
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Homologacao => "Homologação",
            Self::Producao => "Produção",
        }
    }

    pub fn para_sefaz(self) -> fiscal_core::types::SefazEnvironment {
        match self {
            Self::Homologacao => fiscal_core::types::SefazEnvironment::Homologation,
            Self::Producao => fiscal_core::types::SefazEnvironment::Production,
        }
    }
}

/// Regime tributário do emitente (CRT).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegimeTributario {
    SimplesNacional,
    SimplesExcesso,
    #[default]
    Normal,
}

impl RegimeTributario {
    pub fn codigo(self) -> u8 {
        match self {
            Self::SimplesNacional => 1,
            Self::SimplesExcesso => 2,
            Self::Normal => 3,
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            Self::SimplesNacional => "Simples Nacional (CRT 1)",
            Self::SimplesExcesso => "Simples Nacional, excesso de sublimite (CRT 2)",
            Self::Normal => "Regime Normal (CRT 3)",
        }
    }

    pub fn para_fiscal(self) -> TaxRegime {
        match self {
            Self::SimplesNacional => TaxRegime::SimplesNacional,
            Self::SimplesExcesso => TaxRegime::SimplesExcess,
            Self::Normal => TaxRegime::Normal,
        }
    }

    pub fn eh_simples(self) -> bool {
        matches!(self, Self::SimplesNacional | Self::SimplesExcesso)
    }
}

/// Indicador de contribuinte do ICMS do destinatário (`indIEDest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndicadorIeDestinatario {
    Contribuinte,
    Isento,
    #[default]
    NaoContribuinte,
}

impl IndicadorIeDestinatario {
    pub fn codigo(self) -> &'static str {
        match self {
            Self::Contribuinte => "1",
            Self::Isento => "2",
            Self::NaoContribuinte => "9",
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Contribuinte => "Contribuinte de ICMS (1)",
            Self::Isento => "Isento de IE (2)",
            Self::NaoContribuinte => "Não contribuinte (9)",
        }
    }
}

/// Endereço fiscal completo (emitente ou destinatário de NF-e).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnderecoFiscal {
    pub logradouro: String,
    pub numero: String,
    pub bairro: String,
    pub cidade: String,
    pub uf: String,
    pub codigo_ibge: String,
    pub cep: String,
    pub complemento: String,
    pub telefone: String,
}

impl EnderecoFiscal {
    /// Valida os campos usados no XML. `telefone` e `complemento` são opcionais.
    pub fn validar(&self) -> Result<(), ErroDocumento> {
        for (campo, valor) in [
            ("logradouro", &self.logradouro),
            ("número", &self.numero),
            ("bairro", &self.bairro),
            ("cidade", &self.cidade),
            ("UF", &self.uf),
            ("código IBGE do município", &self.codigo_ibge),
            ("CEP", &self.cep),
        ] {
            if valor.trim().is_empty() {
                return Err(ErroDocumento::CampoObrigatorio(format!(
                    "endereço: {campo}"
                )));
            }
        }
        let uf = self.uf.trim().to_ascii_uppercase();
        let codigo_uf = codigo_ibge_uf(&uf).ok_or_else(|| {
            ErroDocumento::EnderecoInvalido(format!("UF desconhecida: {}", self.uf.trim()))
        })?;
        let ibge = somente_digitos(&self.codigo_ibge);
        if ibge.len() != 7 {
            return Err(ErroDocumento::EnderecoInvalido(format!(
                "código IBGE deve ter 7 dígitos: {}",
                self.codigo_ibge
            )));
        }
        if !ibge.starts_with(codigo_uf) {
            return Err(ErroDocumento::EnderecoInvalido(format!(
                "código IBGE {ibge} não pertence à UF {uf}"
            )));
        }
        let cep = somente_digitos(&self.cep);
        if cep.len() != 8 {
            return Err(ErroDocumento::EnderecoInvalido(format!(
                "CEP deve ter 8 dígitos: {}",
                self.cep
            )));
        }
        let telefone = somente_digitos(&self.telefone);
        if !telefone.is_empty() && !(10..=11).contains(&telefone.len()) {
            return Err(ErroDocumento::EnderecoInvalido(format!(
                "telefone deve ter 10 ou 11 dígitos (DDD + número): {}",
                self.telefone
            )));
        }
        Ok(())
    }

    pub fn uf_normalizada(&self) -> String {
        self.uf.trim().to_ascii_uppercase()
    }

    pub fn codigo_ibge_limpo(&self) -> String {
        somente_digitos(&self.codigo_ibge)
    }

    pub fn cep_limpo(&self) -> String {
        somente_digitos(&self.cep)
    }

    pub fn telefone_limpo(&self) -> String {
        somente_digitos(&self.telefone)
    }
}

/// Dados comuns do emitente, independentes de ser PJ (CNPJ) ou PF (CPF).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DadosEmitente {
    pub razao_social: String,
    pub nome_fantasia: String,
    /// Inscrição Estadual. Obrigatória também para emitente CPF (IE vinculada
    /// ao CPF, conforme NT 2018.001 / NT 2023.002).
    pub inscricao_estadual: String,
    pub regime: RegimeTributario,
    pub endereco: EnderecoFiscal,
    pub inscricao_municipal: String,
    pub cnae: String,
}

/// Emitente tipado: pessoa jurídica (CNPJ) ou pessoa física (CPF).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Emitente {
    Cnpj { cnpj: String, dados: DadosEmitente },
    Cpf { cpf: String, dados: DadosEmitente },
}

impl Default for Emitente {
    fn default() -> Self {
        Self::Cnpj {
            cnpj: String::new(),
            dados: DadosEmitente::default(),
        }
    }
}

impl Emitente {
    pub fn dados(&self) -> &DadosEmitente {
        match self {
            Self::Cnpj { dados, .. } | Self::Cpf { dados, .. } => dados,
        }
    }

    pub fn dados_mut(&mut self) -> &mut DadosEmitente {
        match self {
            Self::Cnpj { dados, .. } | Self::Cpf { dados, .. } => dados,
        }
    }

    /// Documento do emitente somente com dígitos (CNPJ com 14 ou CPF com 11).
    pub fn documento(&self) -> String {
        match self {
            Self::Cnpj { cnpj, .. } => somente_digitos(cnpj),
            Self::Cpf { cpf, .. } => somente_digitos(cpf),
        }
    }

    pub fn eh_cpf(&self) -> bool {
        matches!(self, Self::Cpf { .. })
    }

    pub fn tipo_documento(&self) -> &'static str {
        if self.eh_cpf() {
            "CPF"
        } else {
            "CNPJ"
        }
    }

    /// Troca o tipo de emitente preservando os dados comuns.
    pub fn definir_tipo(&mut self, cpf: bool) {
        let dados = self.dados().clone();
        let documento = self.documento();
        *self = if cpf {
            Self::Cpf {
                cpf: documento,
                dados,
            }
        } else {
            Self::Cnpj {
                cnpj: documento,
                dados,
            }
        };
    }

    /// Acesso mutável ao documento (campo CPF/CNPJ conforme a variante).
    pub fn documento_mut(&mut self) -> &mut String {
        match self {
            Self::Cnpj { cnpj, .. } => cnpj,
            Self::Cpf { cpf, .. } => cpf,
        }
    }

    /// Valida documento (DV), dados cadastrais e endereço.
    pub fn validar(&self) -> Result<(), ErroDocumento> {
        match self {
            Self::Cnpj { cnpj, .. } => {
                if !validar_cnpj(cnpj) {
                    return Err(ErroDocumento::CnpjInvalido(cnpj.clone()));
                }
            }
            Self::Cpf { cpf, .. } => {
                if !validar_cpf(cpf) {
                    return Err(ErroDocumento::CpfInvalido(cpf.clone()));
                }
            }
        }
        let dados = self.dados();
        if dados.razao_social.trim().is_empty() {
            return Err(ErroDocumento::CampoObrigatorio(
                "razão social/nome do emitente".into(),
            ));
        }
        if dados.inscricao_estadual.trim().is_empty() {
            return Err(ErroDocumento::CampoObrigatorio(format!(
                "inscrição estadual do emitente ({})",
                if self.eh_cpf() {
                    "IE vinculada ao CPF é obrigatória para emitente pessoa física"
                } else {
                    "IE do emitente"
                }
            )));
        }
        if self.eh_cpf()
            && dados
                .inscricao_estadual
                .trim()
                .eq_ignore_ascii_case("ISENTO")
        {
            return Err(ErroDocumento::CampoObrigatorio(
                "emitente CPF deve informar IE vinculada ao CPF (não use ISENTO)".into(),
            ));
        }
        if !dados.inscricao_municipal.trim().is_empty() && dados.cnae.trim().is_empty() {
            return Err(ErroDocumento::CampoObrigatorio(
                "CNAE é obrigatório quando a inscrição municipal é informada".into(),
            ));
        }
        dados.endereco.validar()?;
        Ok(())
    }

    /// Confere a série contra a faixa do tipo de emitente. Para CPF, apenas a
    /// faixa 920–969 é aceita (NFF não é suportado por este app).
    pub fn validar_serie(&self, serie: u32) -> Result<(), ErroDocumento> {
        let (minima, maxima, faixa) = if self.eh_cpf() {
            (SERIE_CPF_MIN, SERIE_CPF_MAX, "920–969")
        } else {
            (SERIE_CNPJ_MIN, SERIE_CNPJ_MAX, "000–889")
        };
        if !(minima..=maxima).contains(&serie) {
            let detalhe = if self.eh_cpf() {
                format!(
                    "emitente CPF exige série {faixa} (NT 2018.001 / NT 2023.002; rejeição 495). \
                     A Nota Fiscal Fácil (NFF, tpEmis=3) não usa série reservada e não é suportada por este app."
                )
            } else {
                format!("emitente CNPJ exige série {faixa}.")
            };
            return Err(ErroDocumento::SerieIncompativel(format!(
                "série {serie:03} inválida: {detalhe}"
            )));
        }
        Ok(())
    }

    /// Converte para `IssuerData` (o `fiscal-core` escolhe `<CPF>` ou `<CNPJ>`
    /// conforme o tamanho do documento, após a validação de DV).
    pub fn para_issuer_data(&self) -> Result<IssuerData, ErroDocumento> {
        self.validar()?;
        let dados = self.dados();
        let endereco = &dados.endereco;
        let mut issuer = IssuerData::new(
            self.documento(),
            dados.inscricao_estadual.trim(),
            dados.razao_social.trim(),
            dados.regime.para_fiscal(),
            endereco.uf_normalizada(),
            IbgeCode(endereco.codigo_ibge_limpo()),
            endereco.cidade.trim(),
            endereco.logradouro.trim(),
            endereco.numero.trim(),
            endereco.bairro.trim(),
            endereco.cep_limpo(),
        );
        if !dados.nome_fantasia.trim().is_empty() {
            issuer = issuer.trade_name(dados.nome_fantasia.trim());
        }
        if !endereco.complemento.trim().is_empty() {
            issuer = issuer.address_complement(endereco.complemento.trim());
        }
        if !endereco.telefone_limpo().is_empty() {
            issuer = issuer.phone(endereco.telefone_limpo());
        }
        if !dados.inscricao_municipal.trim().is_empty() {
            issuer = issuer.im(dados.inscricao_municipal.trim());
            if !dados.cnae.trim().is_empty() {
                issuer = issuer.cnae(somente_digitos(&dados.cnae));
            }
        }
        Ok(issuer)
    }
}

/// Dados comuns do destinatário.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DadosDestinatario {
    pub nome: String,
    pub inscricao_estadual: String,
    pub indicador_ie: IndicadorIeDestinatario,
    pub email: String,
    /// Obrigatório para NF-e (modelo 55); ignorado/omitido em NFC-e (o layout
    /// da NFC-e não possui `enderDest`).
    pub endereco: Option<EnderecoFiscal>,
}

/// Destinatário tipado: CNPJ, CPF ou consumidor final sem documento (apenas
/// NFC-e, quando habilitado na configuração e permitido pela UF).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum Destinatario {
    Cnpj {
        cnpj: String,
        dados: DadosDestinatario,
    },
    Cpf {
        cpf: String,
        dados: DadosDestinatario,
    },
    SemDocumento {
        dados: DadosDestinatario,
    },
}

impl Default for Destinatario {
    fn default() -> Self {
        Self::Cnpj {
            cnpj: String::new(),
            dados: DadosDestinatario::default(),
        }
    }
}

impl Destinatario {
    pub fn dados(&self) -> &DadosDestinatario {
        match self {
            Self::Cnpj { dados, .. } | Self::Cpf { dados, .. } | Self::SemDocumento { dados } => {
                dados
            }
        }
    }

    pub fn dados_mut(&mut self) -> &mut DadosDestinatario {
        match self {
            Self::Cnpj { dados, .. } | Self::Cpf { dados, .. } | Self::SemDocumento { dados } => {
                dados
            }
        }
    }

    pub fn documento(&self) -> Option<String> {
        match self {
            Self::Cnpj { cnpj, .. } => Some(somente_digitos(cnpj)),
            Self::Cpf { cpf, .. } => Some(somente_digitos(cpf)),
            Self::SemDocumento { .. } => None,
        }
    }

    pub fn documento_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Cnpj { cnpj, .. } => Some(cnpj),
            Self::Cpf { cpf, .. } => Some(cpf),
            Self::SemDocumento { .. } => None,
        }
    }

    pub fn definir_tipo(&mut self, tipo: &str) {
        let dados = self.dados().clone();
        let documento = self.documento().unwrap_or_default();
        *self = match tipo {
            "cpf" => Self::Cpf {
                cpf: documento,
                dados,
            },
            "sem_documento" => Self::SemDocumento { dados },
            _ => Self::Cnpj {
                cnpj: documento,
                dados,
            },
        };
    }

    /// Valida documento/DV, nome e endereço conforme o modelo. Em NFC-e o
    /// destinatário sem documento só é aceito com `permitir_sem_documento`.
    pub fn validar(
        &self,
        modelo: ModeloDocumento,
        permitir_sem_documento: bool,
    ) -> Result<(), ErroDocumento> {
        match self {
            Self::Cnpj { cnpj, dados } => {
                if !validar_cnpj(cnpj) {
                    return Err(ErroDocumento::CnpjInvalido(cnpj.clone()));
                }
                if dados.nome.trim().is_empty() {
                    return Err(ErroDocumento::CampoObrigatorio(
                        "nome/razão social do destinatário".into(),
                    ));
                }
                if dados.indicador_ie == IndicadorIeDestinatario::Contribuinte
                    && dados.inscricao_estadual.trim().is_empty()
                {
                    return Err(ErroDocumento::CampoObrigatorio(
                        "inscrição estadual do destinatário contribuinte".into(),
                    ));
                }
            }
            Self::Cpf { cpf, dados } => {
                if !validar_cpf(cpf) {
                    return Err(ErroDocumento::CpfInvalido(cpf.clone()));
                }
                if dados.nome.trim().is_empty() {
                    return Err(ErroDocumento::CampoObrigatorio(
                        "nome do destinatário".into(),
                    ));
                }
                if dados.indicador_ie == IndicadorIeDestinatario::Contribuinte
                    && dados.inscricao_estadual.trim().is_empty()
                {
                    return Err(ErroDocumento::CampoObrigatorio(
                        "inscrição estadual do destinatário contribuinte".into(),
                    ));
                }
            }
            Self::SemDocumento { dados } => {
                if modelo != ModeloDocumento::Nfce {
                    return Err(ErroDocumento::SemDocumentoNaoPermitido(format!(
                        "modelo {} exige CNPJ ou CPF do destinatário",
                        modelo.codigo()
                    )));
                }
                if !permitir_sem_documento {
                    return Err(ErroDocumento::SemDocumentoNaoPermitido(
                        "habilite explicitamente a opção de NFC-e sem identificação do destinatário e confirme que a UF permite"
                            .into(),
                    ));
                }
                if dados.nome.trim().is_empty() {
                    return Err(ErroDocumento::CampoObrigatorio(
                        "nome do destinatário (use \"Consumidor final\" se não houver identificação)"
                            .into(),
                    ));
                }
            }
        }
        let dados = self.dados();
        if modelo == ModeloDocumento::Nfe {
            match &dados.endereco {
                Some(endereco) => endereco.validar()?,
                None => {
                    return Err(ErroDocumento::CampoObrigatorio(format!(
                        "endereço do destinatário (obrigatório na NF-e modelo {})",
                        modelo.codigo()
                    )))
                }
            }
        } else if let Some(endereco) = &dados.endereco {
            endereco.validar()?;
        }
        if !dados.email.trim().is_empty() && !dados.email.contains('@') {
            return Err(ErroDocumento::CampoObrigatorio(
                "e-mail do destinatário inválido".into(),
            ));
        }
        Ok(())
    }

    /// Converte para `RecipientData`. Retorna `None` somente para
    /// `SemDocumento` (o grupo `<dest>` é omitido na NFC-e). Em homologação o
    /// `fiscal-core` substitui `xNome` pela frase padrão de sem valor fiscal.
    pub fn para_recipient_data(
        &self,
        modelo: ModeloDocumento,
        permitir_sem_documento: bool,
    ) -> Result<Option<RecipientData>, ErroDocumento> {
        self.validar(modelo, permitir_sem_documento)?;
        let Some(documento) = self.documento() else {
            return Ok(None);
        };
        let dados = self.dados();
        let mut recipient = RecipientData::new(documento, dados.nome.trim());
        let indicador = match self {
            Self::Cpf { .. } => IndicadorIeDestinatario::NaoContribuinte,
            _ => dados.indicador_ie,
        };
        recipient = recipient.ind_ie_dest(indicador.codigo());
        if indicador == IndicadorIeDestinatario::Contribuinte {
            let ie = dados.inscricao_estadual.trim();
            if !ie.is_empty() {
                recipient = recipient.state_tax_id(ie);
            }
        }
        if !dados.email.trim().is_empty() {
            recipient = recipient.email(dados.email.trim());
        }
        if modelo == ModeloDocumento::Nfe {
            if let Some(endereco) = &dados.endereco {
                recipient = recipient
                    .state_code(endereco.uf_normalizada())
                    .street(endereco.logradouro.trim())
                    .street_number(endereco.numero.trim())
                    .district(endereco.bairro.trim())
                    .city_code(IbgeCode(endereco.codigo_ibge_limpo()))
                    .city_name(endereco.cidade.trim())
                    .zip_code(endereco.cep_limpo());
                if !endereco.complemento.trim().is_empty() {
                    recipient = recipient.complement(endereco.complemento.trim());
                }
                if !endereco.telefone_limpo().is_empty() {
                    recipient = recipient.phone(endereco.telefone_limpo());
                }
            }
        }
        Ok(Some(recipient))
    }
}

impl fmt::Display for ModeloDocumento {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.rotulo())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endereco_valido() -> EnderecoFiscal {
        EnderecoFiscal {
            logradouro: "Rua XV de Novembro".into(),
            numero: "100".into(),
            bairro: "Centro".into(),
            cidade: "Curitiba".into(),
            uf: "PR".into(),
            codigo_ibge: "4106902".into(),
            cep: "80020-310".into(),
            complemento: "Sala 1".into(),
            telefone: "(41) 3333-4444".into(),
        }
    }

    fn emitente_cnpj() -> Emitente {
        Emitente::Cnpj {
            cnpj: "11.222.333/0001-81".into(),
            dados: DadosEmitente {
                razao_social: "Okamis Comércio Ltda".into(),
                nome_fantasia: "Okamis".into(),
                inscricao_estadual: "1234567890".into(),
                regime: RegimeTributario::SimplesNacional,
                endereco: endereco_valido(),
                ..Default::default()
            },
        }
    }

    fn emitente_cpf() -> Emitente {
        Emitente::Cpf {
            cpf: "529.982.247-25".into(),
            dados: DadosEmitente {
                razao_social: "Produtor Rural Exemplo".into(),
                nome_fantasia: String::new(),
                inscricao_estadual: "9876543210".into(),
                regime: RegimeTributario::Normal,
                endereco: endereco_valido(),
                ..Default::default()
            },
        }
    }

    #[test]
    fn valida_cpf_com_e_sem_pontuacao() {
        assert!(validar_cpf("52998224725"));
        assert!(validar_cpf("529.982.247-25"));
        assert!(!validar_cpf("529.982.247-24"));
        assert!(!validar_cpf("111.111.111-11"));
        assert!(!validar_cpf("123"));
        assert!(!validar_cpf("5299822472a"));
    }

    #[test]
    fn valida_cnpj_com_e_sem_pontuacao() {
        assert!(validar_cnpj("11222333000181"));
        assert!(validar_cnpj("11.222.333/0001-81"));
        assert!(!validar_cnpj("11.222.333/0001-82"));
        assert!(!validar_cnpj("00.000.000/0000-00"));
        assert!(!validar_cnpj("1122233300018"));
    }

    #[test]
    fn formata_documentos_e_cep() {
        assert_eq!(formatar_cpf("52998224725"), "529.982.247-25");
        assert_eq!(formatar_cnpj("11222333000181"), "11.222.333/0001-81");
        assert_eq!(formatar_cep("80020310"), "80020-310");
    }

    #[test]
    fn serie_por_tipo_de_emitente() {
        let cnpj = emitente_cnpj();
        assert!(cnpj.validar_serie(0).is_ok());
        assert!(cnpj.validar_serie(889).is_ok());
        assert!(cnpj.validar_serie(890).is_err());
        assert!(cnpj.validar_serie(920).is_err());

        let cpf = emitente_cpf();
        assert!(cpf.validar_serie(920).is_ok());
        assert!(cpf.validar_serie(969).is_ok());
        assert!(cpf.validar_serie(0).is_err());
        assert!(cpf.validar_serie(919).is_err());
        assert!(cpf.validar_serie(970).is_err());
        let erro = cpf.validar_serie(1).unwrap_err().to_string();
        assert!(erro.contains("495"));
        assert!(erro.contains("920–969"));
    }

    #[test]
    fn emitente_cpf_exige_ie_vinculada() {
        let mut emitente = emitente_cpf();
        emitente.dados_mut().inscricao_estadual.clear();
        assert!(emitente.validar().is_err());
        emitente.dados_mut().inscricao_estadual = "ISENTO".into();
        assert!(emitente.validar().is_err());
        emitente.dados_mut().inscricao_estadual = "9876543210".into();
        assert!(emitente.validar().is_ok());
    }

    #[test]
    fn endereco_confere_ibge_com_uf() {
        let valido = endereco_valido();
        assert!(valido.validar().is_ok());
        let mut invalido = valido.clone();
        invalido.uf = "SP".into();
        let erro = invalido.validar().unwrap_err().to_string();
        assert!(erro.contains("não pertence à UF SP"));
        let mut cep = valido;
        cep.cep = "123".into();
        assert!(cep.validar().is_err());
    }

    #[test]
    fn destinatario_sem_documento_so_em_nfce_com_permissao() {
        let destinatario = Destinatario::SemDocumento {
            dados: DadosDestinatario {
                nome: "Consumidor final".into(),
                ..Default::default()
            },
        };
        assert!(destinatario.validar(ModeloDocumento::Nfe, true).is_err());
        assert!(destinatario.validar(ModeloDocumento::Nfce, false).is_err());
        assert!(destinatario.validar(ModeloDocumento::Nfce, true).is_ok());
        assert!(destinatario
            .para_recipient_data(ModeloDocumento::Nfce, true)
            .unwrap()
            .is_none());
    }

    #[test]
    fn destinatario_cpf_e_cnpj_ind_ie_dest() {
        let cpf = Destinatario::Cpf {
            cpf: "529.982.247-25".into(),
            dados: DadosDestinatario {
                nome: "Maria Exemplo".into(),
                ..Default::default()
            },
        };
        let recipiente = cpf
            .para_recipient_data(ModeloDocumento::Nfce, false)
            .unwrap()
            .expect("recipient");
        assert_eq!(recipiente.tax_id, "52998224725");
        assert_eq!(recipiente.ind_ie_dest.as_deref(), Some("9"));
        assert!(recipiente.endereco_ausente_para_teste());

        let mut dados = DadosDestinatario {
            nome: "Empresa Destino Ltda".into(),
            inscricao_estadual: "1234567890".into(),
            indicador_ie: IndicadorIeDestinatario::Contribuinte,
            ..Default::default()
        };
        dados.endereco = Some(endereco_valido());
        let cnpj = Destinatario::Cnpj {
            cnpj: "11222333000181".into(),
            dados,
        };
        let recipiente = cnpj
            .para_recipient_data(ModeloDocumento::Nfe, false)
            .unwrap()
            .expect("recipient");
        assert_eq!(recipiente.tax_id, "11222333000181");
        assert_eq!(recipiente.ind_ie_dest.as_deref(), Some("1"));
        assert_eq!(recipiente.state_tax_id.as_deref(), Some("1234567890"));
        assert_eq!(
            recipiente.city_code.as_ref().map(|c| c.0.as_str()),
            Some("4106902")
        );

        let invalido = Destinatario::Cpf {
            cpf: "111.111.111-11".into(),
            dados: DadosDestinatario::default(),
        };
        assert!(invalido.validar(ModeloDocumento::Nfce, false).is_err());
    }

    // Helper apenas para deixar explícita a ausência de endereço em NFC-e.
    trait RecipientTeste {
        fn endereco_ausente_para_teste(&self) -> bool;
    }
    impl RecipientTeste for RecipientData {
        fn endereco_ausente_para_teste(&self) -> bool {
            self.street.is_none() && self.city_code.is_none()
        }
    }
}
