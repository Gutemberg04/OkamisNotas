//! Leitura e validação de códigos de pagamento de boletos bancários e
//! codificação Interleaved 2 of 5 (ITF) usada no código de barras.

/// Dados normalizados de um boleto bancário.
#[derive(Debug, Clone, PartialEq)]
pub struct CodigoPagamento {
    /// Código de barras com 44 dígitos (é o que o leitor óptico lê).
    pub codigo_barras: String,
    /// Linha digitável com 47 dígitos, sem separadores.
    pub linha_digitavel: String,
    /// Código do banco (três primeiros dígitos).
    pub banco: String,
    /// Valor codificado no boleto, em reais. `0.0` indica valor aberto.
    pub valor: f64,
}

impl CodigoPagamento {
    /// Linha digitável no formato usual: `00190.50095 40144.816069 ...`.
    pub fn linha_formatada(&self) -> String {
        formatar_linha_digitavel(&self.linha_digitavel)
    }
}

/// Interpreta um código de barras (44 dígitos) ou uma linha digitável (47 dígitos)
/// de boleto bancário, validando os dígitos verificadores.
pub fn interpretar(entrada: &str) -> Result<CodigoPagamento, String> {
    let entrada = entrada.trim();
    if entrada.is_empty() {
        return Err(
            "Código de pagamento inválido: informe o código de barras (44 dígitos) ou a linha digitável (47 dígitos)."
                .to_string(),
        );
    }
    if entrada.chars().any(|caractere| caractere.is_alphabetic()) {
        return Err(
            "Código de pagamento inválido: use apenas números, pontos e espaços.".to_string(),
        );
    }

    let digitos: String = entrada
        .chars()
        .filter(|caractere| caractere.is_ascii_digit())
        .collect();

    match digitos.len() {
        47 => interpretar_linha_digitavel(&digitos),
        44 => interpretar_codigo_barras(&digitos),
        encontrados => Err(format!(
            "Código de pagamento inválido: informe 44 dígitos (código de barras) ou 47 dígitos (linha digitável); foram encontrados {encontrados}."
        )),
    }
}

fn interpretar_linha_digitavel(linha: &str) -> Result<CodigoPagamento, String> {
    let bytes = linha.as_bytes();
    let campo1 = &linha[0..9];
    let campo2 = &linha[10..20];
    let campo3 = &linha[21..31];
    let dv_geral = bytes[32] - b'0';

    for (numero, (campo, indice_dv)) in [(campo1, 9usize), (campo2, 20usize), (campo3, 31usize)]
        .into_iter()
        .enumerate()
    {
        if digito_mod10(campo) != bytes[indice_dv] - b'0' {
            return Err(format!(
                "Código de pagamento inválido: dígito verificador do campo {} da linha digitável não confere.",
                numero + 1
            ));
        }
    }

    let codigo_barras = format!(
        "{}{}{}{}{}{}",
        &linha[0..4],
        &linha[32..33],
        &linha[33..47],
        &linha[4..9],
        &linha[10..20],
        &linha[21..31]
    );
    if digito_mod11(&codigo_barras) != dv_geral {
        return Err(
            "Código de pagamento inválido: dígito verificador geral do boleto não confere."
                .to_string(),
        );
    }

    Ok(montar(codigo_barras, linha.to_string()))
}

fn interpretar_codigo_barras(codigo: &str) -> Result<CodigoPagamento, String> {
    let dv_informado = codigo.as_bytes()[4] - b'0';
    if digito_mod11(codigo) != dv_informado {
        return Err(
            "Código de pagamento inválido: dígito verificador do código de barras não confere."
                .to_string(),
        );
    }

    let livre = &codigo[19..44];
    let campo1 = format!("{}{}", &codigo[0..4], &livre[0..5]);
    let campo2 = &livre[5..15];
    let campo3 = &livre[15..25];
    let linha_digitavel = format!(
        "{}{}{}{}{}{}{}{}",
        campo1,
        digito_mod10(&campo1),
        campo2,
        digito_mod10(campo2),
        campo3,
        digito_mod10(campo3),
        &codigo[4..5],
        &codigo[5..19]
    );

    Ok(montar(codigo.to_string(), linha_digitavel))
}

fn montar(codigo_barras: String, linha_digitavel: String) -> CodigoPagamento {
    let banco = codigo_barras[0..3].to_string();
    let centavos = codigo_barras[9..19].parse::<u64>().unwrap_or(0);
    CodigoPagamento {
        codigo_barras,
        linha_digitavel,
        banco,
        valor: centavos as f64 / 100.0,
    }
}

fn formatar_linha_digitavel(linha: &str) -> String {
    if linha.len() != 47 || !linha.bytes().all(|byte| byte.is_ascii_digit()) {
        return linha.to_string();
    }
    format!(
        "{}.{} {}.{} {}.{} {} {}",
        &linha[0..5],
        &linha[5..10],
        &linha[10..15],
        &linha[15..21],
        &linha[21..26],
        &linha[26..32],
        &linha[32..33],
        &linha[33..47]
    )
}

/// Dígito verificador módulo 10 usado nos campos da linha digitável.
fn digito_mod10(digitos: &str) -> u8 {
    let mut soma = 0u32;
    let mut peso = 2u32;
    for byte in digitos.bytes().rev() {
        let mut produto = u32::from(byte - b'0') * peso;
        if produto > 9 {
            produto -= 9;
        }
        soma += produto;
        peso = if peso == 2 { 1 } else { 2 };
    }
    ((10 - (soma % 10)) % 10) as u8
}

/// Dígito verificador módulo 11 do código de barras (posição 5, índice 4).
fn digito_mod11(codigo_barras: &str) -> u8 {
    let mut soma = 0u32;
    let mut peso = 2u32;
    for (indice, byte) in codigo_barras.bytes().enumerate().rev() {
        if indice == 4 {
            continue;
        }
        soma += u32::from(byte - b'0') * peso;
        peso = if peso == 9 { 2 } else { peso + 1 };
    }
    let digito = 11 - (soma % 11);
    if digito == 0 || digito >= 10 {
        1
    } else {
        digito as u8
    }
}

const PADROES_ITF: [[u8; 5]; 10] = [
    [0, 0, 1, 1, 0],
    [1, 0, 0, 0, 1],
    [0, 1, 0, 0, 1],
    [1, 1, 0, 0, 0],
    [0, 0, 1, 0, 1],
    [1, 0, 1, 0, 0],
    [0, 1, 1, 0, 0],
    [0, 0, 0, 1, 1],
    [1, 0, 0, 1, 0],
    [0, 1, 0, 1, 0],
];

/// Converte um código numérico de quantidade par de dígitos na sequência de
/// módulos do código Interleaved 2 of 5: `true` é barra e `false` é espaço.
/// A zona de silêncio (margens brancas) não faz parte do vetor retornado.
pub fn modulos_itf(codigo_barras: &str) -> Option<Vec<bool>> {
    if codigo_barras.is_empty()
        || !codigo_barras.len().is_multiple_of(2)
        || !codigo_barras.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    let mut modulos = Vec::with_capacity(4 + (codigo_barras.len() / 2) * 18 + 5);
    modulos.extend([true, false, true, false]);

    for par in codigo_barras.as_bytes().as_chunks::<2>().0 {
        let barras = PADROES_ITF[usize::from(par[0] - b'0')];
        let espacos = PADROES_ITF[usize::from(par[1] - b'0')];
        for posicao in 0..5 {
            let largura_barra = if barras[posicao] == 1 { 3 } else { 1 };
            let largura_espaco = if espacos[posicao] == 1 { 3 } else { 1 };
            modulos.extend(std::iter::repeat_n(true, largura_barra));
            modulos.extend(std::iter::repeat_n(false, largura_espaco));
        }
    }

    // Parada: barra larga, espaço estreito, barra estreita.
    modulos.extend([true, true, true, false, true]);
    Some(modulos)
}

#[cfg(test)]
mod testes {
    use super::*;

    const LINHA_EXEMPLO: &str = "00190500954014481606906809350314337370000000100";
    const CODIGO_EXEMPLO: &str = "00193373700000001000500940144816060680935031";

    fn barcode_valido(banco: &str, fator: &str, centavos: u64, livre: &str) -> String {
        let livre = format!("{livre:0>25}");
        let base = format!("{banco}90{fator}{centavos:010}{livre}");
        let digito = digito_mod11(&base);
        let mut bytes = base.into_bytes();
        bytes[4] = b'0' + digito;
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn converte_linha_digitavel_conhecida() {
        let codigo = interpretar(LINHA_EXEMPLO).unwrap();
        assert_eq!(codigo.codigo_barras, CODIGO_EXEMPLO);
        assert_eq!(codigo.linha_digitavel, LINHA_EXEMPLO);
        assert_eq!(codigo.banco, "001");
        assert_eq!(codigo.valor, 1.0);
        assert_eq!(
            codigo.linha_formatada(),
            "00190.50095 40144.816069 06809.350314 3 37370000000100"
        );
    }

    #[test]
    fn aceita_codigo_de_barras_e_gera_linha_digitavel() {
        let codigo = interpretar(CODIGO_EXEMPLO).unwrap();
        assert_eq!(codigo.codigo_barras, CODIGO_EXEMPLO);
        assert_eq!(codigo.linha_digitavel, LINHA_EXEMPLO);
        assert_eq!(
            interpretar("00190.50095 40144.816069 06809.350314 3 37370000000100").unwrap(),
            codigo
        );
    }

    #[test]
    fn le_banco_e_valor_do_codigo_de_barras() {
        let barcode = barcode_valido("341", "1234", 123_456, "1234567890123456789012345");
        let codigo = interpretar(&barcode).unwrap();
        assert_eq!(codigo.banco, "341");
        assert_eq!(codigo.valor, 1234.56);
        assert_eq!(codigo.codigo_barras, barcode);
        assert_eq!(codigo.linha_digitavel.len(), 47);

        let aberto = interpretar(&barcode_valido("237", "9999", 0, "1")).unwrap();
        assert_eq!(aberto.valor, 0.0);
    }

    #[test]
    fn rejeita_digitos_verificadores_invalidos() {
        let mut codigo = CODIGO_EXEMPLO.to_string();
        codigo.replace_range(43..44, if codigo.ends_with('0') { "1" } else { "0" });
        let erro = interpretar(&codigo).unwrap_err();
        assert!(erro.contains("dígito verificador do código de barras"));

        let mut linha = LINHA_EXEMPLO.to_string();
        linha.replace_range(9..10, "0");
        let erro = interpretar(&linha).unwrap_err();
        assert!(erro.contains("campo 1 da linha digitável"));

        let mut linha = LINHA_EXEMPLO.to_string();
        linha.replace_range(20..21, "0");
        let erro = interpretar(&linha).unwrap_err();
        assert!(erro.contains("campo 2 da linha digitável"));

        let mut linha = LINHA_EXEMPLO.to_string();
        linha.replace_range(31..32, "0");
        let erro = interpretar(&linha).unwrap_err();
        assert!(erro.contains("campo 3 da linha digitável"));

        let mut linha = LINHA_EXEMPLO.to_string();
        linha.replace_range(32..33, "9");
        let erro = interpretar(&linha).unwrap_err();
        assert!(erro.contains("dígito verificador geral do boleto"));
    }

    #[test]
    fn rejeita_entrada_vazia_letras_e_tamanho_invalido() {
        assert!(interpretar("   ").unwrap_err().contains("informe o código"));
        assert!(interpretar("123")
            .unwrap_err()
            .contains("foram encontrados 3"));
        assert!(interpretar(&format!("{CODIGO_EXEMPLO}0"))
            .unwrap_err()
            .contains("foram encontrados 45"));
        assert!(interpretar("00190.50095 abc")
            .unwrap_err()
            .contains("apenas números"));
    }

    #[test]
    fn itf_codifica_pares_com_barra_larga_e_estreita() {
        let modulos = modulos_itf("00").unwrap();
        assert_eq!(
            modulos,
            vec![
                true, false, true, false, // início
                true, false, // barra 1 e espaço 1 estreitos
                true, false, // barra 2 e espaço 2 estreitos
                true, true, true, // barra 3 larga
                false, false, false, // espaço 3 largo
                true, true, true, // barra 4 larga
                false, false, false, // espaço 4 largo
                true, false, // barra 5 e espaço 5 estreitos
                true, true, true, false, true, // parada
            ]
        );
        assert_eq!(modulos.len(), 4 + 18 + 5);
    }

    #[test]
    fn itf_do_codigo_de_barras_tem_405_modulos() {
        let modulos = modulos_itf(CODIGO_EXEMPLO).unwrap();
        assert_eq!(modulos.len(), 405);
        assert_eq!(&modulos[..4], &[true, false, true, false]);
        assert_eq!(&modulos[400..], &[true, true, true, false, true]);
        assert!(modulos_itf("123").is_none());
        assert!(modulos_itf("12a4").is_none());
        assert!(modulos_itf("").is_none());
    }
}
