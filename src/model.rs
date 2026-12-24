//! Modelo de dados da nota, regras de cálculo, validação, persistência em JSON
//! e contador persistente de numeração.

use std::fs;
use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::boleto;

/// Nome do arquivo que guarda o último número de nota utilizado.
pub const ARQUIVO_CONTADOR: &str = "contador.json";

/// Arredonda um valor monetário para duas casas decimais.
pub fn arredondar_centavos(valor: f64) -> f64 {
    (valor * 100.0).round() / 100.0
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Empresa {
    pub razao_social: String,
    pub cnpj: String,
    pub endereco: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub descricao: String,
    pub quantidade: f64,
    pub valor_unitario: f64,
}

impl Default for Item {
    fn default() -> Self {
        Self {
            descricao: String::new(),
            quantidade: 1.0,
            valor_unitario: 0.0,
        }
    }
}

impl Item {
    pub fn novo() -> Self {
        Self::default()
    }

    /// Total da linha, arredondado para duas casas decimais.
    pub fn total(&self) -> f64 {
        arredondar_centavos(self.quantidade * self.valor_unitario)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotaFiscal {
    pub numero: u32,
    pub serie: String,
    pub data_emissao: NaiveDate,
    pub emitente: Empresa,
    pub destinatario: Empresa,
    pub itens: Vec<Item>,
    /// Percentual em pontos percentuais (ex.: `10.0` = 10%).
    pub aliquota_imposto: f64,
    /// Configuração fiscal (emitente/destinatário, ambiente, certificado,
    /// série, tributos). Persistida sem senha nem segredos.
    #[serde(default)]
    pub fiscal: crate::fiscal::ConfiguracaoFiscal,
    /// Código de barras do boleto (44 dígitos) ou linha digitável (47 dígitos).
    /// Opcional: quando vazio, o PDF não inclui o bloco de pagamento.
    #[serde(default)]
    pub codigo_barras_pagamento: String,
}

impl NotaFiscal {
    /// Cria uma nota em branco com um item vazio, pronta para preenchimento.
    pub fn nova(numero: u32, data_emissao: NaiveDate) -> Self {
        Self {
            numero,
            serie: "1".to_string(),
            data_emissao,
            emitente: Empresa::default(),
            destinatario: Empresa::default(),
            itens: vec![Item::novo()],
            aliquota_imposto: 0.0,
            fiscal: crate::fiscal::ConfiguracaoFiscal::default(),
            codigo_barras_pagamento: String::new(),
        }
    }

    /// Interpreta o código de pagamento informado, se houver.
    pub fn codigo_pagamento(&self) -> Result<Option<boleto::CodigoPagamento>, String> {
        if self.codigo_barras_pagamento.trim().is_empty() {
            Ok(None)
        } else {
            boleto::interpretar(&self.codigo_barras_pagamento).map(Some)
        }
    }

    /// Soma dos totais de cada linha (cada linha já arredondada a duas casas).
    pub fn subtotal(&self) -> f64 {
        arredondar_centavos(self.itens.iter().map(Item::total).sum())
    }

    /// Imposto simplificado: `subtotal * aliquota / 100`, arredondado a duas casas.
    pub fn imposto(&self) -> f64 {
        arredondar_centavos(self.subtotal() * self.aliquota_imposto / 100.0)
    }

    pub fn total(&self) -> f64 {
        arredondar_centavos(self.subtotal() + self.imposto())
    }

    /// Valida os campos obrigatórios antes de gerar o PDF.
    pub fn validar(&self) -> Result<(), String> {
        if self.numero == 0 {
            return Err("O número da nota deve ser maior que zero.".to_string());
        }
        if self.serie.trim().is_empty() {
            return Err("Informe a série da nota.".to_string());
        }
        validar_empresa(&self.emitente, "emitente")?;
        validar_empresa(&self.destinatario, "destinatário")?;

        if !self.aliquota_imposto.is_finite() || !(0.0..=100.0).contains(&self.aliquota_imposto) {
            return Err("A alíquota do imposto deve estar entre 0% e 100%.".to_string());
        }

        if self.itens.is_empty() {
            return Err("Adicione pelo menos um item à nota.".to_string());
        }

        for (indice, item) in self.itens.iter().enumerate() {
            let numero_item = indice + 1;
            if item.descricao.trim().is_empty() {
                return Err(format!("Preencha a descrição do item {numero_item}."));
            }
            if !item.quantidade.is_finite() || item.quantidade <= 0.0 {
                return Err(format!(
                    "A quantidade do item {numero_item} deve ser maior que zero."
                ));
            }
            if !item.valor_unitario.is_finite() || item.valor_unitario < 0.0 {
                return Err(format!(
                    "O valor unitário do item {numero_item} não pode ser negativo."
                ));
            }
        }

        self.codigo_pagamento()?;

        Ok(())
    }

    pub fn para_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|erro| format!("Não foi possível converter a nota para JSON: {erro}."))
    }

    pub fn de_json(texto: &str) -> Result<Self, String> {
        serde_json::from_str::<Self>(texto)
            .map_err(|erro| format!("Arquivo JSON inválido para uma nota fiscal: {erro}."))
    }

    pub fn salvar_json(&self, caminho: &Path) -> Result<(), String> {
        let json = self.para_json()?;
        fs::write(caminho, json)
            .map_err(|erro| format!("Não foi possível gravar o arquivo: {erro}."))
    }

    pub fn carregar_json(caminho: &Path) -> Result<Self, String> {
        let texto = fs::read_to_string(caminho)
            .map_err(|erro| format!("Não foi possível ler o arquivo: {erro}."))?;
        Self::de_json(&texto)
    }
}

fn validar_empresa(empresa: &Empresa, papel: &str) -> Result<(), String> {
    if empresa.razao_social.trim().is_empty() {
        return Err(format!("Informe a razão social do {papel}."));
    }
    if empresa.cnpj.trim().is_empty() {
        return Err(format!("Informe o CNPJ do {papel}."));
    }
    if empresa.endereco.trim().is_empty() {
        return Err(format!("Informe o endereço do {papel}."));
    }
    Ok(())
}

/// Conteúdo de `contador.json`: último número de nota já emitido em PDF.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContadorNotas {
    pub ultimo_numero: u32,
}

impl ContadorNotas {
    /// Carrega o contador; se o arquivo não existir, começa em zero.
    pub fn carregar_ou_padrao(caminho: &Path) -> Result<Self, String> {
        if !caminho.exists() {
            return Ok(Self::default());
        }
        let texto = fs::read_to_string(caminho)
            .map_err(|erro| format!("Não foi possível ler {}: {erro}", caminho.display()))?;
        serde_json::from_str::<Self>(&texto)
            .map_err(|erro| format!("{} está corrompido: {erro}", caminho.display()))
    }

    pub fn salvar(&self, caminho: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|erro| format!("Não foi possível serializar o contador: {erro}"))?;
        fs::write(caminho, json)
            .map_err(|erro| format!("Não foi possível salvar {}: {erro}", caminho.display()))
    }

    pub fn proximo_numero(&self) -> u32 {
        self.ultimo_numero.saturating_add(1)
    }

    /// Registra um número emitido, sem nunca retroceder o contador.
    pub fn registrar(&mut self, numero: u32) {
        if numero > self.ultimo_numero {
            self.ultimo_numero = numero;
        }
    }
}

/// Formata uma data no padrão brasileiro `dd/mm/aaaa`.
pub fn formatar_data(data: NaiveDate) -> String {
    data.format("%d/%m/%Y").to_string()
}

/// Lê uma data no formato `dd/mm/aaaa`.
pub fn parse_data(texto: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(texto.trim(), "%d/%m/%Y")
        .map_err(|_| "Data inválida. Use o formato dd/mm/aaaa.".to_string())
}

/// Formata um número com separador de milhar `.` e decimal `,`.
pub fn formatar_numero_br(valor: f64, casas: usize) -> String {
    let valor = if valor == 0.0 { 0.0 } else { valor };
    let texto = format!("{valor:.casas$}");
    let (sinal, sem_sinal) = match texto.strip_prefix('-') {
        Some(resto) => ("-", resto),
        None => ("", texto.as_str()),
    };
    let (inteiro, decimais) = match sem_sinal.split_once('.') {
        Some((inteiro, decimais)) => (inteiro, Some(decimais)),
        None => (sem_sinal, None),
    };

    let mut inteiro_formatado = String::with_capacity(inteiro.len() + inteiro.len() / 3);
    for (indice, caractere) in inteiro.chars().enumerate() {
        if indice > 0 && (inteiro.len() - indice) % 3 == 0 {
            inteiro_formatado.push('.');
        }
        inteiro_formatado.push(caractere);
    }

    match decimais {
        Some(decimais) => format!("{sinal}{inteiro_formatado},{decimais}"),
        None => format!("{sinal}{inteiro_formatado}"),
    }
}

fn formatar_numero_curto(valor: f64, casas: usize) -> String {
    let mut texto = formatar_numero_br(valor, casas);
    if texto.contains(',') {
        while texto.ends_with('0') {
            texto.pop();
        }
        if texto.ends_with(',') {
            texto.pop();
        }
    }
    texto
}

/// Formata um valor monetário: `R$ 1.234,56`.
pub fn formatar_moeda(valor: f64) -> String {
    let numero = formatar_numero_br(valor, 2);
    match numero.strip_prefix('-') {
        Some(resto) => format!("-R$ {resto}"),
        None => format!("R$ {numero}"),
    }
}

/// Formata uma quantidade com até três casas decimais, sem zeros à direita.
pub fn formatar_quantidade(valor: f64) -> String {
    formatar_numero_curto(valor, 3)
}

/// Formata uma alíquota/percentual com até duas casas decimais: `10%` ou `7,5%`.
pub fn formatar_percentual(valor: f64) -> String {
    format!("{}%", formatar_numero_curto(valor, 2))
}

/// Lê um número digitado em pt-BR (`1.234,56`) ou no formato com ponto decimal (`1234.56`).
pub fn parse_numero_br(texto: &str) -> Option<f64> {
    let limpo: String = texto
        .chars()
        .filter(|c| !c.is_whitespace() && *c != 'R' && *c != '$' && *c != '%')
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect();
    if limpo.is_empty() {
        return None;
    }

    let normalizado = match (limpo.rfind(','), limpo.rfind('.')) {
        (Some(virgula), Some(ponto)) if virgula > ponto => limpo.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => limpo.replace(',', ""),
        (Some(_), None) => {
            if limpo.matches(',').count() > 1 {
                return None;
            }
            limpo.replace(',', ".")
        }
        (None, _) => limpo,
    };

    normalizado
        .parse::<f64>()
        .ok()
        .filter(|valor| valor.is_finite())
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn data(ano: i32, mes: u32, dia: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(ano, mes, dia).expect("data válida")
    }

    fn nota_valida() -> NotaFiscal {
        NotaFiscal {
            numero: 7,
            serie: "1".to_string(),
            data_emissao: data(2026, 12, 23),
            emitente: Empresa {
                razao_social: "Okamis Comércio Ltda.".to_string(),
                cnpj: "12.345.678/0001-99".to_string(),
                endereco: "Rua das Flores, 100, Centro, São Paulo/SP".to_string(),
            },
            destinatario: Empresa {
                razao_social: "Cliente Exemplo S.A.".to_string(),
                cnpj: "98.765.432/0001-10".to_string(),
                endereco: "Av. Principal, 200, Rio de Janeiro/RJ".to_string(),
            },
            itens: vec![
                Item {
                    descricao: "Produto A".to_string(),
                    quantidade: 2.0,
                    valor_unitario: 10.0,
                },
                Item {
                    descricao: "Produto B".to_string(),
                    quantidade: 3.0,
                    valor_unitario: 5.5,
                },
            ],
            aliquota_imposto: 10.0,
            fiscal: crate::fiscal::ConfiguracaoFiscal::default(),
            codigo_barras_pagamento: String::new(),
        }
    }

    fn caminho_temporario(nome: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("relógio do sistema")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "okamis-notas-teste-{}-{nanos}-{nome}",
            std::process::id()
        ))
    }

    #[test]
    fn calcula_subtotal_imposto_e_total() {
        let nota = nota_valida();
        assert_eq!(nota.itens[0].total(), 20.0);
        assert_eq!(nota.itens[1].total(), 16.5);
        assert_eq!(nota.subtotal(), 36.5);
        assert_eq!(nota.imposto(), 3.65);
        assert_eq!(nota.total(), 40.15);
    }

    #[test]
    fn nota_sem_itens_tem_totais_zerados() {
        let mut nota = nota_valida();
        nota.itens.clear();
        assert_eq!(nota.subtotal(), 0.0);
        assert_eq!(nota.imposto(), 0.0);
        assert_eq!(nota.total(), 0.0);
    }

    #[test]
    fn aliquota_zero_nao_gera_imposto() {
        let mut nota = nota_valida();
        nota.aliquota_imposto = 0.0;
        nota.itens = vec![Item {
            descricao: "Serviço".to_string(),
            quantidade: 1.0,
            valor_unitario: 19.99,
        }];
        assert_eq!(nota.subtotal(), 19.99);
        assert_eq!(nota.imposto(), 0.0);
        assert_eq!(nota.total(), 19.99);
    }

    #[test]
    fn arredonda_linhas_imposto_e_total() {
        let mut nota = nota_valida();
        nota.itens = vec![
            Item {
                descricao: "Item fracionado".to_string(),
                quantidade: 3.0,
                valor_unitario: 0.333,
            },
            Item {
                descricao: "Outro item".to_string(),
                quantidade: 1.0,
                valor_unitario: 10.01,
            },
        ];
        nota.aliquota_imposto = 7.5;

        // 3 x 0,333 = 0,999 -> 1,00; subtotal = 1,00 + 10,01 = 11,01.
        assert_eq!(nota.itens[0].total(), 1.0);
        assert_eq!(nota.subtotal(), 11.01);
        // 11,01 x 7,5% = 0,82575 -> 0,83.
        assert_eq!(nota.imposto(), 0.83);
        assert_eq!(nota.total(), 11.84);
    }

    #[test]
    fn valida_nota_completa() {
        assert_eq!(nota_valida().validar(), Ok(()));
    }

    #[test]
    fn rejeita_campos_obrigatorios() {
        let mut nota = nota_valida();
        nota.numero = 0;
        assert!(nota.validar().unwrap_err().contains("número da nota"));

        let mut nota = nota_valida();
        nota.serie = "   ".to_string();
        assert!(nota.validar().unwrap_err().contains("série"));

        let mut nota = nota_valida();
        nota.emitente.razao_social.clear();
        assert!(nota
            .validar()
            .unwrap_err()
            .contains("razão social do emitente"));

        let mut nota = nota_valida();
        nota.emitente.cnpj.clear();
        assert!(nota.validar().unwrap_err().contains("CNPJ do emitente"));

        let mut nota = nota_valida();
        nota.emitente.endereco.clear();
        assert!(nota.validar().unwrap_err().contains("endereço do emitente"));

        let mut nota = nota_valida();
        nota.destinatario.razao_social = " ".to_string();
        assert!(nota
            .validar()
            .unwrap_err()
            .contains("razão social do destinatário"));

        let mut nota = nota_valida();
        nota.destinatario.cnpj.clear();
        assert!(nota.validar().unwrap_err().contains("CNPJ do destinatário"));

        let mut nota = nota_valida();
        nota.destinatario.endereco.clear();
        assert!(nota
            .validar()
            .unwrap_err()
            .contains("endereço do destinatário"));
    }

    #[test]
    fn rejeita_itens_e_imposto_invalidos() {
        let mut nota = nota_valida();
        nota.itens.clear();
        assert!(nota.validar().unwrap_err().contains("pelo menos um item"));

        let mut nota = nota_valida();
        nota.itens[1].descricao = "  ".to_string();
        assert!(nota.validar().unwrap_err().contains("descrição do item 2"));

        let mut nota = nota_valida();
        nota.itens[0].quantidade = 0.0;
        assert!(nota.validar().unwrap_err().contains("quantidade do item 1"));

        let mut nota = nota_valida();
        nota.itens[0].quantidade = -2.0;
        assert!(nota.validar().unwrap_err().contains("quantidade do item 1"));

        let mut nota = nota_valida();
        nota.itens[0].valor_unitario = -0.01;
        assert!(nota
            .validar()
            .unwrap_err()
            .contains("valor unitário do item 1"));

        let mut nota = nota_valida();
        nota.aliquota_imposto = 100.01;
        assert!(nota.validar().unwrap_err().contains("alíquota"));

        let mut nota = nota_valida();
        nota.aliquota_imposto = f64::NAN;
        assert!(nota.validar().unwrap_err().contains("alíquota"));
    }

    #[test]
    fn item_sem_valor_e_aceito() {
        let mut nota = nota_valida();
        nota.itens = vec![Item {
            descricao: "Brinde".to_string(),
            quantidade: 1.0,
            valor_unitario: 0.0,
        }];
        assert_eq!(nota.validar(), Ok(()));
        assert_eq!(nota.total(), 0.0);
    }

    #[test]
    fn json_ida_e_volta() {
        let nota = nota_valida();
        let json = nota.para_json().unwrap();
        assert!(json.contains("\"numero\": 7"));
        assert!(json.contains("\"data_emissao\": \"2026-12-23\""));
        assert!(json.contains("\"codigo_barras_pagamento\": \"\""));
        assert_eq!(NotaFiscal::de_json(&json).unwrap(), nota);
        assert!(NotaFiscal::de_json("{}").is_err());
        assert!(NotaFiscal::de_json("isto não é json").is_err());
    }

    #[test]
    fn json_antigo_sem_codigo_de_pagamento_e_aceito() {
        let json = nota_valida().para_json().unwrap();
        let mut valor: serde_json::Value = serde_json::from_str(&json).unwrap();
        valor
            .as_object_mut()
            .unwrap()
            .remove("codigo_barras_pagamento");
        let nota = NotaFiscal::de_json(&valor.to_string()).unwrap();
        assert_eq!(nota.codigo_barras_pagamento, "");
        assert!(nota.codigo_pagamento().unwrap().is_none());
    }

    #[test]
    fn aceita_codigo_de_pagamento_valido() {
        let mut nota = nota_valida();
        assert!(nota.codigo_pagamento().unwrap().is_none());

        nota.codigo_barras_pagamento =
            "00190.50095 40144.816069 06809.350314 3 37370000000100".to_string();
        assert_eq!(nota.validar(), Ok(()));
        let codigo = nota.codigo_pagamento().unwrap().unwrap();
        assert_eq!(
            codigo.codigo_barras,
            "00193373700000001000500940144816060680935031"
        );

        nota.codigo_barras_pagamento = codigo.codigo_barras;
        assert_eq!(nota.validar(), Ok(()));

        let json = nota.para_json().unwrap();
        assert_eq!(NotaFiscal::de_json(&json).unwrap(), nota);
    }

    #[test]
    fn rejeita_codigo_de_pagamento_invalido() {
        let mut nota = nota_valida();
        nota.codigo_barras_pagamento = "12345".to_string();
        assert!(nota
            .validar()
            .unwrap_err()
            .contains("Código de pagamento inválido"));

        nota.codigo_barras_pagamento =
            "00190.50095 40144.816069 06809.350314 3 37370000000101".to_string();
        assert!(nota
            .validar()
            .unwrap_err()
            .contains("Código de pagamento inválido"));
    }

    #[test]
    fn salva_e_carrega_json_em_arquivo() {
        let caminho = caminho_temporario("nota.json");
        let nota = nota_valida();
        nota.salvar_json(&caminho).unwrap();
        assert_eq!(NotaFiscal::carregar_json(&caminho).unwrap(), nota);
        fs::remove_file(&caminho).ok();
        assert!(NotaFiscal::carregar_json(&caminho).is_err());
    }

    #[test]
    fn contador_avanca_e_persiste() {
        let caminho = caminho_temporario("contador.json");
        let inicial = ContadorNotas::carregar_ou_padrao(&caminho).unwrap();
        assert_eq!(inicial, ContadorNotas::default());
        assert_eq!(inicial.proximo_numero(), 1);

        let mut contador = inicial;
        contador.registrar(1);
        contador.registrar(0);
        assert_eq!(contador.ultimo_numero, 1);
        contador.salvar(&caminho).unwrap();

        let lido = ContadorNotas::carregar_ou_padrao(&caminho).unwrap();
        assert_eq!(lido.ultimo_numero, 1);
        assert_eq!(lido.proximo_numero(), 2);

        let mut contador = lido;
        contador.registrar(5);
        assert_eq!(contador.ultimo_numero, 5);
        contador.registrar(3);
        assert_eq!(contador.ultimo_numero, 5);
        assert_eq!(contador.proximo_numero(), 6);

        fs::remove_file(&caminho).ok();
    }

    #[test]
    fn contador_corrompido_retorna_erro() {
        let caminho = caminho_temporario("contador-corrompido.json");
        fs::write(&caminho, "{ isto não é json").unwrap();
        assert!(ContadorNotas::carregar_ou_padrao(&caminho).is_err());
        fs::remove_file(&caminho).ok();
    }

    #[test]
    fn formata_e_interpreta_moeda() {
        assert_eq!(formatar_moeda(0.0), "R$ 0,00");
        assert_eq!(formatar_moeda(1234.5), "R$ 1.234,50");
        assert_eq!(formatar_moeda(1234567.89), "R$ 1.234.567,89");
        assert_eq!(formatar_moeda(-40.15), "-R$ 40,15");
        assert_eq!(formatar_numero_br(10.0, 2), "10,00");
        assert_eq!(formatar_numero_br(999.999, 2), "1.000,00");
        assert_eq!(parse_numero_br("1.234,56"), Some(1234.56));
        assert_eq!(parse_numero_br("R$ 1.234,56"), Some(1234.56));
        assert_eq!(parse_numero_br("10,5"), Some(10.5));
        assert_eq!(parse_numero_br("10.5"), Some(10.5));
        assert_eq!(parse_numero_br("1,234.56"), Some(1234.56));
        assert_eq!(parse_numero_br(""), None);
        assert_eq!(parse_numero_br("abc"), None);
        assert_eq!(parse_numero_br("1,2,3"), None);
    }

    #[test]
    fn formata_quantidade_e_percentual() {
        assert_eq!(formatar_quantidade(2.0), "2");
        assert_eq!(formatar_quantidade(1.5), "1,5");
        assert_eq!(formatar_quantidade(1.23456), "1,235");
        assert_eq!(formatar_quantidade(1000.0), "1.000");
        assert_eq!(formatar_percentual(10.0), "10%");
        assert_eq!(formatar_percentual(7.5), "7,5%");
    }

    #[test]
    fn formata_e_interpreta_data() {
        let dia = data(2026, 12, 23);
        assert_eq!(formatar_data(dia), "23/12/2026");
        assert_eq!(parse_data("23/12/2026"), Ok(dia));
        assert_eq!(parse_data(" 01/02/2026 "), Ok(data(2026, 2, 1)));
        assert!(parse_data("31/02/2026").is_err());
        assert!(parse_data("2026-12-23").is_err());
        assert!(parse_data("").is_err());
    }
}
