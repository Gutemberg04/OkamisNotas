//! DANFE (NF-e modelo 55) e DANFE NFC-e (modelo 65) em PDF, com QR Code,
//! chave de acesso, itens, totais, protocolo de autorização e avisos de
//! homologação / contingência offline / documento não autorizado.
//!
//! O DANFE não substitui o XML autorizado: ele é apenas o documento auxiliar
//! impresso. O QR Code da NFC-e é o mesmo gravado em `<infNFeSupl>` no XML.

use std::path::PathBuf;

use printpdf::{Mm, Op, PdfDocument, PdfPage, PdfSaveOptions};
use qrcode::{Color as QrColor, EcLevel, QrCode};

use crate::documento::{Ambiente, Destinatario, ModeloDocumento};
use crate::fiscal::{formatar_chave, DocumentoFiscalGerado};
use crate::model::{self, NotaFiscal};
use crate::pdf::{
    desenhar_logo, linha_horizontal, preparar_logo, quebrar_texto, retangulo_contorno,
    retangulo_preenchido, texto, Alinhamento, Fonte, Medidor, PdfGerado,
};

const LARGURA_PAGINA: f32 = 210.0;
const ALTURA_PAGINA: f32 = 297.0;
const MARGEM: f32 = 10.0;
const LARGURA_CONTEUDO: f32 = 190.0;
const X_DIREITA: f32 = LARGURA_PAGINA - MARGEM;

// Colunas da tabela de itens (mm, a partir da esquerda).
const COL_CODIGO_X: f32 = 10.0;
const COL_DESCRICAO_X: f32 = 28.0;
const COL_DESCRICAO_L: f32 = 78.0;
const COL_QTD_X: f32 = 108.0;
const COL_QTD_L: f32 = 16.0;
const COL_UN_X: f32 = 126.0;
const COL_UN_L: f32 = 12.0;
const COL_UNIT_X: f32 = 140.0;
const COL_UNIT_L: f32 = 26.0;
const COL_TOTAL_X: f32 = 168.0;
const COL_TOTAL_L: f32 = 32.0;

// Limites verticais (de cima para baixo, em mm).
const Y_FIM_ITENS: f32 = 224.0;
const Y_INICIO_ITENS_PAGINA_1: f32 = 151.0;
const Y_INICIO_ITENS_CONTINUACAO: f32 = 28.0;
const Y_TOPO_TOTAIS: f32 = 228.0;
const Y_TOPO_PROTOCOLO: f32 = 255.0;

type Cor = (u8, u8, u8);

const PRETO_FAIXA: Cor = (5, 7, 12);
const AZUL: Cor = (37, 99, 235);
const AZUL_GELO: Cor = (147, 197, 253);
const TINTA: Cor = (15, 23, 42);
const TINTA_SUAVE: Cor = (71, 85, 105);
const CINZA_FUNDO: Cor = (245, 247, 250);
const CINZA_LISTRA: Cor = (248, 250, 252);
const BORDA: Cor = (203, 213, 225);
const BRANCO: Cor = (255, 255, 255);
const AMARELO_FUNDO: Cor = (254, 249, 195);
const AMARELO_BORDA: Cor = (234, 179, 8);
const AMARELO_TINTA: Cor = (113, 63, 18);
const VERMELHO_FUNDO: Cor = (254, 226, 226);
const VERMELHO_BORDA: Cor = (220, 38, 38);
const VERMELHO_TINTA: Cor = (127, 29, 29);

/// Dados do protocolo de autorização retornados pela SEFAZ.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DadosAutorizacao {
    pub protocolo: String,
    pub cstat: String,
    pub xmotivo: String,
    pub data_autorizacao: String,
}

impl DadosAutorizacao {
    pub fn novo(
        protocolo: impl Into<String>,
        cstat: impl Into<String>,
        xmotivo: impl Into<String>,
        data_autorizacao: impl Into<String>,
    ) -> Self {
        Self {
            protocolo: protocolo.into(),
            cstat: cstat.into(),
            xmotivo: xmotivo.into(),
            data_autorizacao: data_autorizacao.into(),
        }
    }
}

/// Caminho padrão do DANFE gerado: `danfe_<chave>.pdf`.
pub fn caminho_danfe(chave_acesso: &str) -> PathBuf {
    let digitos: String = chave_acesso.chars().filter(char::is_ascii_digit).collect();
    PathBuf::from(format!("danfe_{digitos}.pdf"))
}

struct ItemPagina {
    indice: usize,
    altura: f32,
}

/// Gera o DANFE em memória (A4 retrato). `autorizacao` deve trazer o protocolo
/// real retornado pela SEFAZ; quando `None`, o documento é marcado como não
/// protocolado (ex.: contingência offline pendente de envio).
pub fn gerar_danfe(
    nota: &NotaFiscal,
    documento: &DocumentoFiscalGerado,
    autorizacao: Option<&DadosAutorizacao>,
    logo_png: Option<&[u8]>,
) -> Result<PdfGerado, String> {
    if documento.chave_acesso.chars().count() != 44 {
        return Err("Chave de acesso inválida para o DANFE (esperados 44 dígitos).".into());
    }
    let medidor = Medidor::novo();
    let (paginas_itens, total_paginas) = planejar_paginas(nota, &medidor);

    let titulo = match documento.modelo {
        ModeloDocumento::Nfe => format!("DANFE NF-e {}", documento.chave_acesso),
        ModeloDocumento::Nfce => format!("DANFE NFC-e {}", documento.chave_acesso),
    };
    let mut pdf = PdfDocument::new(&titulo);
    let logo = preparar_logo(&mut pdf, logo_png);

    let mut paginas_pdf = Vec::with_capacity(total_paginas);
    for (indice_pagina, itens_pagina) in paginas_itens.iter().enumerate() {
        let ultima = indice_pagina + 1 == total_paginas;
        let mut ops = Vec::new();
        desenhar_cabecalho_pagina(
            &mut ops,
            &medidor,
            nota,
            documento,
            logo.as_ref(),
            indice_pagina,
            total_paginas,
        );

        if indice_pagina == 0 {
            desenhar_avisos(&mut ops, &medidor, nota, documento, autorizacao);
            desenhar_chave_e_qr(&mut ops, &medidor, documento, autorizacao);
            desenhar_emitente(&mut ops, &medidor, nota, documento);
            desenhar_destinatario(&mut ops, &medidor, nota, documento);
        }

        let inicio_tabela = if indice_pagina == 0 {
            Y_INICIO_ITENS_PAGINA_1
        } else {
            Y_INICIO_ITENS_CONTINUACAO
        };
        let y_fim = desenhar_itens(&mut ops, &medidor, nota, itens_pagina, inicio_tabela);

        if ultima {
            desenhar_totais(&mut ops, &medidor, nota, documento, autorizacao, y_fim);
            desenhar_protocolo(&mut ops, &medidor, documento, autorizacao);
        }

        desenhar_rodape(
            &mut ops,
            &medidor,
            nota,
            documento,
            indice_pagina + 1,
            total_paginas,
        );

        paginas_pdf.push(PdfPage::new(Mm(LARGURA_PAGINA), Mm(ALTURA_PAGINA), ops));
    }

    let mut avisos = Vec::new();
    let bytes = pdf
        .with_pages(paginas_pdf)
        .save(&PdfSaveOptions::default(), &mut avisos);
    if bytes.len() < 5 || &bytes[..5] != b"%PDF-" {
        return Err("Não foi possível gerar o PDF do DANFE.".to_string());
    }
    Ok(PdfGerado {
        bytes,
        logo_embutida: logo.is_some(),
        paginas: total_paginas,
    })
}

/// Altura de uma linha de item no DANFE (descrição em até 3 linhas).
fn altura_item(descricao: &str, medidor: &Medidor) -> f32 {
    let linhas = quebrar_texto(
        descricao,
        Fonte::Normal,
        6.8,
        COL_DESCRICAO_L - 2.0,
        3,
        medidor,
    );
    (linhas.len() as f32 * 3.2 + 4.4).max(8.2)
}

/// Distribui os itens entre as páginas respeitando o espaço vertical.
fn planejar_paginas(nota: &NotaFiscal, medidor: &Medidor) -> (Vec<Vec<ItemPagina>>, usize) {
    let mut paginas: Vec<Vec<ItemPagina>> = Vec::new();
    let mut atual: Vec<ItemPagina> = Vec::new();
    let mut y = Y_INICIO_ITENS_PAGINA_1;

    for (indice, item) in nota.itens.iter().enumerate() {
        let altura = altura_item(&item.descricao, medidor);
        // Sempre cabe ao menos um item por página.
        if !atual.is_empty() && y + altura > Y_FIM_ITENS {
            paginas.push(std::mem::take(&mut atual));
            y = Y_INICIO_ITENS_CONTINUACAO;
        }
        atual.push(ItemPagina { indice, altura });
        y += altura;
    }
    paginas.push(atual);
    let total = paginas.len();
    (paginas, total)
}

#[allow(clippy::too_many_arguments)]
fn desenhar_cabecalho_pagina(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    documento: &DocumentoFiscalGerado,
    logo: Option<&crate::pdf::RecursoLogo>,
    pagina: usize,
    total_paginas: usize,
) {
    let cfg = &nota.fiscal;
    if pagina == 0 {
        let altura_azul = 1.5;
        retangulo_preenchido(
            ops,
            0.0,
            0.0,
            LARGURA_PAGINA,
            30.0 - altura_azul,
            PRETO_FAIXA,
        );
        retangulo_preenchido(
            ops,
            0.0,
            30.0 - altura_azul,
            LARGURA_PAGINA,
            altura_azul,
            AZUL,
        );
        desenhar_logo(ops, medidor, logo, 11.0, 4.4, 21.0, false);

        let titulo = match documento.modelo {
            ModeloDocumento::Nfe => "DANFE — NF-e",
            ModeloDocumento::Nfce => "DANFE — NFC-e",
        };
        texto(
            ops,
            medidor,
            35.0,
            12.0,
            titulo,
            Fonte::Negrito,
            15.0,
            BRANCO,
            Alinhamento::Esquerda,
        );
        let subtitulo = match documento.modelo {
            ModeloDocumento::Nfe => "Documento Auxiliar da Nota Fiscal Eletrônica (modelo 55)",
            ModeloDocumento::Nfce => {
                "Documento Auxiliar da Nota Fiscal de Consumidor Eletrônica (modelo 65)"
            }
        };
        texto(
            ops,
            medidor,
            35.0,
            17.6,
            subtitulo,
            Fonte::Normal,
            7.4,
            AZUL_GELO,
            Alinhamento::Esquerda,
        );
        let ambiente = format!(
            "Ambiente: {}  •  Série {}  •  Nº {:09}  •  Emissão {}",
            cfg.ambiente.rotulo(),
            cfg.serie,
            nota.numero,
            documento.emitido_em
        );
        texto(
            ops,
            medidor,
            35.0,
            23.2,
            &ambiente,
            Fonte::Normal,
            7.4,
            BRANCO,
            Alinhamento::Esquerda,
        );

        let emitente = cfg.emitente.dados();
        texto(
            ops,
            medidor,
            X_DIREITA,
            11.0,
            emitente.razao_social.trim(),
            Fonte::Negrito,
            8.2,
            BRANCO,
            Alinhamento::Direita,
        );
        texto(
            ops,
            medidor,
            X_DIREITA,
            17.0,
            &format!(
                "{}: {}",
                cfg.emitente.tipo_documento(),
                cfg.emitente.documento()
            ),
            Fonte::Normal,
            7.2,
            AZUL_GELO,
            Alinhamento::Direita,
        );
        texto(
            ops,
            medidor,
            X_DIREITA,
            22.6,
            &format!("Folha {pagina}/{total_paginas}"),
            Fonte::Normal,
            7.2,
            AZUL_GELO,
            Alinhamento::Direita,
        );
    } else {
        retangulo_preenchido(ops, 0.0, 0.0, LARGURA_PAGINA, 12.0, PRETO_FAIXA);
        retangulo_preenchido(ops, 0.0, 12.0, LARGURA_PAGINA, 1.2, AZUL);
        desenhar_logo(ops, medidor, logo, 10.0, 2.0, 8.0, true);
        let titulo = match documento.modelo {
            ModeloDocumento::Nfe => "DANFE — NF-e (continuação)",
            ModeloDocumento::Nfce => "DANFE — NFC-e (continuação)",
        };
        texto(
            ops,
            medidor,
            21.0,
            7.8,
            titulo,
            Fonte::Negrito,
            8.6,
            BRANCO,
            Alinhamento::Esquerda,
        );
        let emitente = cfg.emitente.dados();
        texto(
            ops,
            medidor,
            X_DIREITA,
            7.8,
            &format!(
                "{} • Folha {pagina}/{total_paginas}",
                emitente.razao_social.trim()
            ),
            Fonte::Normal,
            7.2,
            AZUL_GELO,
            Alinhamento::Direita,
        );
    }
}

fn desenhar_avisos(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    documento: &DocumentoFiscalGerado,
    autorizacao: Option<&DadosAutorizacao>,
) {
    let mut avisos: Vec<(String, Cor, Cor, Cor)> = Vec::new();
    if documento.ambiente == Ambiente::Homologacao {
        avisos.push((
            "AMBIENTE DE HOMOLOGAÇÃO — SEM VALOR FISCAL".to_string(),
            AMARELO_FUNDO,
            AMARELO_BORDA,
            AMARELO_TINTA,
        ));
    }
    if nota.fiscal.contingencia_offline && autorizacao.is_none() {
        avisos.push((
            "EMITIDA EM CONTINGÊNCIA OFFLINE — PENDENTE DE ENVIO/AUTORIZAÇÃO NA SEFAZ".to_string(),
            AMARELO_FUNDO,
            AMARELO_BORDA,
            AMARELO_TINTA,
        ));
    }
    match autorizacao {
        None if !nota.fiscal.contingencia_offline => avisos.push((
            "DOCUMENTO AINDA NÃO PROTOCOLADO NA SEFAZ — SEM VALIDADE FISCAL".to_string(),
            VERMELHO_FUNDO,
            VERMELHO_BORDA,
            VERMELHO_TINTA,
        )),
        Some(dados) if !crate::fiscal::cstat_autorizado(&dados.cstat) => avisos.push((
            format!(
                "DOCUMENTO NÃO AUTORIZADO (cStat {}) — SEM VALIDADE FISCAL",
                dados.cstat
            ),
            VERMELHO_FUNDO,
            VERMELHO_BORDA,
            VERMELHO_TINTA,
        )),
        _ => {}
    }

    let mut y = 33.0;
    for (texto_aviso, fundo, borda, tinta) in avisos {
        let linhas = quebrar_texto(
            &texto_aviso,
            Fonte::Negrito,
            7.2,
            LARGURA_CONTEUDO - 6.0,
            2,
            medidor,
        );
        let altura = (linhas.len() as f32 * 3.4 + 3.6).max(7.4);
        retangulo_preenchido(ops, MARGEM, y, LARGURA_CONTEUDO, altura, fundo);
        retangulo_contorno(ops, MARGEM, y, LARGURA_CONTEUDO, altura, borda, 0.6);
        for (i, linha) in linhas.iter().enumerate() {
            texto(
                ops,
                medidor,
                LARGURA_PAGINA / 2.0,
                y + 4.5 + i as f32 * 3.4,
                linha,
                Fonte::Negrito,
                7.2,
                tinta,
                Alinhamento::Centro,
            );
        }
        y += altura + 1.5;
    }
}

fn desenhar_chave_e_qr(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    documento: &DocumentoFiscalGerado,
    autorizacao: Option<&DadosAutorizacao>,
) {
    let y = 46.0;
    let altura = 36.0;
    retangulo_preenchido(ops, MARGEM, y, LARGURA_CONTEUDO, altura, CINZA_FUNDO);
    retangulo_contorno(ops, MARGEM, y, LARGURA_CONTEUDO, altura, BORDA, 0.6);

    let x_texto = MARGEM + 4.0;
    texto(
        ops,
        medidor,
        x_texto,
        y + 5.2,
        "CHAVE DE ACESSO",
        Fonte::Negrito,
        6.6,
        TINTA_SUAVE,
        Alinhamento::Esquerda,
    );
    let chave = formatar_chave(&documento.chave_acesso);
    let linhas_chave = quebrar_texto(&chave, Fonte::Negrito, 8.4, 142.0, 2, medidor);
    for (i, linha) in linhas_chave.iter().enumerate() {
        texto(
            ops,
            medidor,
            x_texto,
            y + 11.2 + i as f32 * 4.6,
            linha,
            Fonte::Negrito,
            8.4,
            TINTA,
            Alinhamento::Esquerda,
        );
    }

    let protocolo_texto = match autorizacao {
        Some(dados) if !dados.protocolo.trim().is_empty() => {
            format!(
                "Protocolo de autorização: {}  •  cStat {}  •  {}",
                dados.protocolo.trim(),
                dados.cstat.trim(),
                dados.data_autorizacao.trim()
            )
        }
        Some(dados) => format!("cStat {} — {}", dados.cstat.trim(), dados.xmotivo.trim()),
        None => "Sem protocolo de autorização (documento não protocolado).".to_string(),
    };
    let linhas_protocolo = quebrar_texto(&protocolo_texto, Fonte::Normal, 6.6, 142.0, 2, medidor);
    for (i, linha) in linhas_protocolo.iter().enumerate() {
        texto(
            ops,
            medidor,
            x_texto,
            y + 21.0 + i as f32 * 3.1,
            linha,
            Fonte::Normal,
            6.6,
            TINTA_SUAVE,
            Alinhamento::Esquerda,
        );
    }

    let modelo_txt = match documento.modelo {
        ModeloDocumento::Nfe => {
            "NF-e modelo 55 — consulte pela chave de acesso no portal da SEFAZ."
        }
        ModeloDocumento::Nfce => "NFC-e modelo 65 — consulte pela chave de acesso ou pelo QR Code.",
    };
    texto(
        ops,
        medidor,
        x_texto,
        y + 28.6,
        modelo_txt,
        Fonte::Normal,
        6.4,
        TINTA_SUAVE,
        Alinhamento::Esquerda,
    );
    if let Some(url) = &documento.qr_code_url {
        if documento.modelo == ModeloDocumento::Nfce {
            texto(
                ops,
                medidor,
                x_texto,
                y + 32.4,
                "QR Code: leia com o aplicativo da SEFAZ/consumidor.",
                Fonte::Normal,
                6.4,
                TINTA_SUAVE,
                Alinhamento::Esquerda,
            );
            let tam_qr = 30.0;
            let x_qr = X_DIREITA - tam_qr - 2.5;
            let y_qr = y + 3.0;
            if let Ok(()) = desenhar_qr(ops, url, x_qr, y_qr, tam_qr) {
                retangulo_contorno(ops, x_qr, y_qr, tam_qr, tam_qr, BORDA, 0.5);
            } else {
                texto(
                    ops,
                    medidor,
                    x_qr + tam_qr / 2.0,
                    y_qr + tam_qr / 2.0,
                    "QR indisponível",
                    Fonte::Negrito,
                    6.5,
                    VERMELHO_TINTA,
                    Alinhamento::Centro,
                );
            }
        }
    }
}

/// Desenha o QR Code em módulos preenchidos (sem depender de imagem).
fn desenhar_qr(
    ops: &mut Vec<Op>,
    conteudo: &str,
    x: f32,
    y_topo: f32,
    tamanho_mm: f32,
) -> Result<(), String> {
    let qr = QrCode::with_error_correction_level(conteudo.as_bytes(), EcLevel::M)
        .map_err(|erro| format!("QR Code inválido para o DANFE: {erro}"))?;
    let largura = qr.width();
    let zona_quieta = 4usize;
    let total = (largura + 2 * zona_quieta) as f32;
    let celula = tamanho_mm / total;
    retangulo_preenchido(ops, x, y_topo, tamanho_mm, tamanho_mm, BRANCO);
    let modulos = qr.to_colors();
    let preto = (0, 0, 0);
    for linha in 0..largura {
        let mut coluna = 0usize;
        while coluna < largura {
            if modulos[linha * largura + coluna] == QrColor::Dark {
                let inicio = coluna;
                while coluna < largura && modulos[linha * largura + coluna] == QrColor::Dark {
                    coluna += 1;
                }
                let px = x + (inicio + zona_quieta) as f32 * celula;
                let py = y_topo + (linha + zona_quieta) as f32 * celula;
                let largura_mod = (coluna - inicio) as f32 * celula + 0.02;
                retangulo_preenchido(ops, px, py, largura_mod, celula + 0.02, preto);
            } else {
                coluna += 1;
            }
        }
    }
    Ok(())
}

fn desenhar_caixa_secao(
    ops: &mut Vec<Op>,
    x: f32,
    y: f32,
    largura: f32,
    altura: f32,
    titulo: &str,
    medidor: &Medidor,
) {
    retangulo_preenchido(ops, x, y, largura, altura, BRANCO);
    retangulo_contorno(ops, x, y, largura, altura, BORDA, 0.6);
    let altura_titulo = 5.0;
    retangulo_preenchido(ops, x, y, largura, altura_titulo, (241, 245, 249));
    linha_horizontal(ops, x, x + largura, y + altura_titulo, BORDA, 0.5);
    texto(
        ops,
        medidor,
        x + 2.4,
        y + 3.5,
        titulo,
        Fonte::Negrito,
        6.4,
        TINTA_SUAVE,
        Alinhamento::Esquerda,
    );
}

fn desenhar_emitente(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    documento: &DocumentoFiscalGerado,
) {
    let y = 85.0;
    let altura = 29.0;
    let cfg = &nota.fiscal;
    let emitente = cfg.emitente.dados();
    desenhar_caixa_secao(
        ops,
        MARGEM,
        y,
        LARGURA_CONTEUDO,
        altura,
        "EMITENTE",
        medidor,
    );
    if documento.ambiente == Ambiente::Homologacao {
        texto(
            ops,
            medidor,
            X_DIREITA - 2.4,
            y + 3.5,
            "HOMOLOGAÇÃO — SEM VALOR FISCAL",
            Fonte::Negrito,
            6.0,
            VERMELHO_TINTA,
            Alinhamento::Direita,
        );
    }
    let x = MARGEM + 2.4;
    let mut cursor = y + 9.2;
    texto(
        ops,
        medidor,
        x,
        cursor,
        &format!(
            "{}  •  {} {}  •  IE {}  •  CRT {}",
            emitente.razao_social.trim(),
            cfg.emitente.tipo_documento(),
            cfg.emitente.documento(),
            emitente.inscricao_estadual.trim(),
            emitente.regime.codigo()
        ),
        Fonte::Negrito,
        7.4,
        TINTA,
        Alinhamento::Esquerda,
    );
    cursor += 4.2;
    let endereco = &emitente.endereco;
    let complemento = if endereco.complemento.trim().is_empty() {
        String::new()
    } else {
        format!(" - {}", endereco.complemento.trim())
    };
    let linha_endereco = format!(
        "{}, {}{}  •  {}  •  {}/{}  •  CEP {}",
        endereco.logradouro.trim(),
        endereco.numero.trim(),
        complemento,
        endereco.bairro.trim(),
        endereco.cidade.trim(),
        endereco.uf_normalizada(),
        crate::documento::formatar_cep(&endereco.cep)
    );
    for linha in quebrar_texto(
        &linha_endereco,
        Fonte::Normal,
        6.8,
        LARGURA_CONTEUDO - 6.0,
        2,
        medidor,
    ) {
        texto(
            ops,
            medidor,
            x,
            cursor,
            &linha,
            Fonte::Normal,
            6.8,
            TINTA_SUAVE,
            Alinhamento::Esquerda,
        );
        cursor += 3.2;
    }
    let regime = format!(
        "Regime tributário: {}  •  Natureza da operação: {}",
        emitente.regime.rotulo(),
        cfg.natureza_operacao.trim()
    );
    texto(
        ops,
        medidor,
        x,
        cursor,
        &regime,
        Fonte::Normal,
        6.6,
        TINTA_SUAVE,
        Alinhamento::Esquerda,
    );
}

fn desenhar_destinatario(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    documento: &DocumentoFiscalGerado,
) {
    let y = 116.0;
    let altura = 25.0;
    let cfg = &nota.fiscal;
    desenhar_caixa_secao(
        ops,
        MARGEM,
        y,
        LARGURA_CONTEUDO,
        altura,
        "DESTINATÁRIO / CONSUMIDOR",
        medidor,
    );
    let x = MARGEM + 2.4;
    let mut cursor = y + 9.2;

    match &cfg.destinatario {
        Destinatario::SemDocumento { dados } => {
            texto(
                ops,
                medidor,
                x,
                cursor,
                &format!(
                    "{}  •  CONSUMIDOR FINAL NÃO IDENTIFICADO (NFC-e sem CPF/CNPJ)",
                    dados.nome.trim()
                ),
                Fonte::Negrito,
                7.2,
                TINTA,
                Alinhamento::Esquerda,
            );
            cursor += 4.0;
            texto(
                ops,
                medidor,
                x,
                cursor,
                "Documento emitido sem identificação do destinatário, conforme autorização da UF.",
                Fonte::Normal,
                6.6,
                TINTA_SUAVE,
                Alinhamento::Esquerda,
            );
        }
        outro => {
            let dados = outro.dados();
            let documento_dest = outro.documento().unwrap_or_default();
            let tipo = match outro {
                Destinatario::Cnpj { .. } => "CNPJ",
                Destinatario::Cpf { .. } => "CPF",
                Destinatario::SemDocumento { .. } => "SEM DOCUMENTO",
            };
            let ie = if dados.inscricao_estadual.trim().is_empty() {
                "ISENTO/NÃO CONTRIBUINTE".to_string()
            } else {
                dados.inscricao_estadual.trim().to_string()
            };
            texto(
                ops,
                medidor,
                x,
                cursor,
                &format!(
                    "{}  •  {} {}  •  IE {}  •  indIEDest {}",
                    dados.nome.trim(),
                    tipo,
                    documento_dest,
                    ie,
                    dados.indicador_ie.codigo()
                ),
                Fonte::Negrito,
                7.2,
                TINTA,
                Alinhamento::Esquerda,
            );
            cursor += 4.0;
            match (documento.modelo, &dados.endereco) {
                (ModeloDocumento::Nfe, Some(endereco)) => {
                    let complemento = if endereco.complemento.trim().is_empty() {
                        String::new()
                    } else {
                        format!(" - {}", endereco.complemento.trim())
                    };
                    let linha = format!(
                        "{}, {}{}  •  {}  •  {}/{}  •  CEP {}",
                        endereco.logradouro.trim(),
                        endereco.numero.trim(),
                        complemento,
                        endereco.bairro.trim(),
                        endereco.cidade.trim(),
                        endereco.uf_normalizada(),
                        crate::documento::formatar_cep(&endereco.cep)
                    );
                    for linha in quebrar_texto(
                        &linha,
                        Fonte::Normal,
                        6.7,
                        LARGURA_CONTEUDO - 6.0,
                        2,
                        medidor,
                    ) {
                        texto(
                            ops,
                            medidor,
                            x,
                            cursor,
                            &linha,
                            Fonte::Normal,
                            6.7,
                            TINTA_SUAVE,
                            Alinhamento::Esquerda,
                        );
                        cursor += 3.1;
                    }
                }
                (ModeloDocumento::Nfce, _) => {
                    texto(
                        ops,
                        medidor,
                        x,
                        cursor,
                        "NFC-e: endereço do destinatário não exigido pelo layout (informe CPF na nota para consulta).",
                        Fonte::Normal,
                        6.6,
                        TINTA_SUAVE,
                        Alinhamento::Esquerda,
                    );
                }
                (ModeloDocumento::Nfe, None) => {
                    texto(
                        ops,
                        medidor,
                        x,
                        cursor,
                        "Endereço do destinatário não informado.",
                        Fonte::Normal,
                        6.6,
                        TINTA_SUAVE,
                        Alinhamento::Esquerda,
                    );
                }
            }
        }
    }
}

fn desenhar_itens(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    itens: &[ItemPagina],
    inicio: f32,
) -> f32 {
    let y_cabecalho = inicio - 6.0;
    retangulo_preenchido(
        ops,
        MARGEM,
        y_cabecalho,
        LARGURA_CONTEUDO,
        6.0,
        (30, 41, 59),
    );
    let y_texto_cabecalho = y_cabecalho + 4.2;
    texto(
        ops,
        medidor,
        COL_CODIGO_X + 1.4,
        y_texto_cabecalho,
        "CÓD.",
        Fonte::Negrito,
        6.3,
        BRANCO,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        COL_DESCRICAO_X + 1.4,
        y_texto_cabecalho,
        "DESCRIÇÃO",
        Fonte::Negrito,
        6.3,
        BRANCO,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        COL_QTD_X + COL_QTD_L - 1.4,
        y_texto_cabecalho,
        "QTD.",
        Fonte::Negrito,
        6.3,
        BRANCO,
        Alinhamento::Direita,
    );
    texto(
        ops,
        medidor,
        COL_UN_X + COL_UN_L / 2.0,
        y_texto_cabecalho,
        "UN",
        Fonte::Negrito,
        6.3,
        BRANCO,
        Alinhamento::Centro,
    );
    texto(
        ops,
        medidor,
        COL_UNIT_X + COL_UNIT_L - 1.4,
        y_texto_cabecalho,
        "VL. UNIT.",
        Fonte::Negrito,
        6.3,
        BRANCO,
        Alinhamento::Direita,
    );
    texto(
        ops,
        medidor,
        COL_TOTAL_X + COL_TOTAL_L - 1.4,
        y_texto_cabecalho,
        "VL. TOTAL",
        Fonte::Negrito,
        6.3,
        BRANCO,
        Alinhamento::Direita,
    );

    let cfg = &nota.fiscal;
    let mut y = inicio;
    for (posicao, item_pagina) in itens.iter().enumerate() {
        let Some(item) = nota.itens.get(item_pagina.indice) else {
            continue;
        };
        if posicao % 2 == 0 {
            retangulo_preenchido(
                ops,
                MARGEM,
                y,
                LARGURA_CONTEUDO,
                item_pagina.altura,
                CINZA_LISTRA,
            );
        }
        linha_horizontal(ops, MARGEM, X_DIREITA, y + item_pagina.altura, BORDA, 0.35);

        let base = y + 4.2;
        texto(
            ops,
            medidor,
            COL_CODIGO_X + 1.4,
            base,
            &format!("{:03}", item_pagina.indice + 1),
            Fonte::Normal,
            6.7,
            TINTA_SUAVE,
            Alinhamento::Esquerda,
        );
        let linhas = quebrar_texto(
            item.descricao.trim(),
            Fonte::Normal,
            6.8,
            COL_DESCRICAO_L - 2.0,
            3,
            medidor,
        );
        for (i, linha) in linhas.iter().enumerate() {
            texto(
                ops,
                medidor,
                COL_DESCRICAO_X + 1.4,
                base + i as f32 * 3.2,
                linha,
                Fonte::Normal,
                6.8,
                TINTA,
                Alinhamento::Esquerda,
            );
        }
        texto(
            ops,
            medidor,
            COL_QTD_X + COL_QTD_L - 1.4,
            base,
            &model::formatar_quantidade(item.quantidade),
            Fonte::Normal,
            6.7,
            TINTA,
            Alinhamento::Direita,
        );
        texto(
            ops,
            medidor,
            COL_UN_X + COL_UN_L / 2.0,
            base,
            cfg.unidade_comercial.trim(),
            Fonte::Normal,
            6.7,
            TINTA_SUAVE,
            Alinhamento::Centro,
        );
        texto(
            ops,
            medidor,
            COL_UNIT_X + COL_UNIT_L - 1.4,
            base,
            &model::formatar_moeda(item.valor_unitario),
            Fonte::Normal,
            6.7,
            TINTA,
            Alinhamento::Direita,
        );
        texto(
            ops,
            medidor,
            COL_TOTAL_X + COL_TOTAL_L - 1.4,
            base,
            &model::formatar_moeda(item.total()),
            Fonte::Negrito,
            6.9,
            TINTA,
            Alinhamento::Direita,
        );
        y += item_pagina.altura;
    }

    if itens.is_empty() {
        texto(
            ops,
            medidor,
            LARGURA_PAGINA / 2.0,
            inicio + 8.0,
            "Nenhum item informado.",
            Fonte::Normal,
            7.5,
            TINTA_SUAVE,
            Alinhamento::Centro,
        );
    }

    y
}

fn desenhar_totais(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    documento: &DocumentoFiscalGerado,
    autorizacao: Option<&DadosAutorizacao>,
    y_itens: f32,
) {
    let y = Y_TOPO_TOTAIS.max(y_itens + 2.0).min(246.0);
    let altura = 23.0;
    let largura = LARGURA_CONTEUDO;
    let colunas = 4.0;
    let largura_coluna = largura / colunas;

    retangulo_preenchido(ops, MARGEM, y, largura, altura, CINZA_FUNDO);
    retangulo_contorno(ops, MARGEM, y, largura, altura, BORDA, 0.6);
    for i in 1..4 {
        let x = MARGEM + largura_coluna * i as f32;
        // Linha vertical desenhada como retângulo fino.
        retangulo_preenchido(ops, x, y, 0.35, altura, BORDA);
    }

    let cfg = &nota.fiscal;
    let qtd_itens = nota.itens.len();
    let celulas = [
        ("QTD. DE ITENS", format!("{qtd_itens}")),
        ("VALOR DOS PRODUTOS", model::formatar_moeda(nota.subtotal())),
        (
            "TOTAL DA NOTA (vNF)",
            model::formatar_moeda(documento.valor_total),
        ),
        (
            "PAGAMENTO (tPag)",
            format!(
                "{} — {}",
                cfg.forma_pagamento.trim(),
                match documento.ambiente {
                    Ambiente::Homologacao => "HOMOLOGAÇÃO",
                    Ambiente::Producao => "PRODUÇÃO",
                }
            ),
        ),
    ];
    for (i, (rotulo, valor)) in celulas.iter().enumerate() {
        let x_centro = MARGEM + largura_coluna * (i as f32 + 0.5);
        texto(
            ops,
            medidor,
            x_centro,
            y + 6.0,
            rotulo,
            Fonte::Negrito,
            5.8,
            TINTA_SUAVE,
            Alinhamento::Centro,
        );
        texto(
            ops,
            medidor,
            x_centro,
            y + 13.0,
            valor,
            Fonte::Negrito,
            10.0,
            TINTA,
            Alinhamento::Centro,
        );
    }
    let regime = format!(
        "CSOSN/CST ICMS: {}  •  Alíquota ICMS: {}  •  CRT: {}  •  {}",
        cfg.cst_icms_efetivo().unwrap_or_else(|_| "-".into()),
        model::formatar_percentual(cfg.aliquota_icms_efetiva(nota)),
        cfg.emitente.dados().regime.codigo(),
        match autorizacao {
            Some(dados) => format!("cStat {}", dados.cstat),
            None => "sem protocolo".to_string(),
        }
    );
    texto(
        ops,
        medidor,
        LARGURA_PAGINA / 2.0,
        y + 19.6,
        &regime,
        Fonte::Normal,
        6.4,
        TINTA_SUAVE,
        Alinhamento::Centro,
    );
}

fn desenhar_protocolo(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    documento: &DocumentoFiscalGerado,
    autorizacao: Option<&DadosAutorizacao>,
) {
    let y = Y_TOPO_PROTOCOLO;
    let altura = 20.0;
    desenhar_caixa_secao(
        ops,
        MARGEM,
        y,
        LARGURA_CONTEUDO,
        altura,
        "PROTOCOLO / SITUAÇÃO NA SEFAZ",
        medidor,
    );
    let x = MARGEM + 2.4;
    let mut cursor = y + 9.2;

    match autorizacao {
        Some(dados) => {
            texto(
                ops,
                medidor,
                x,
                cursor,
                &format!(
                    "Protocolo {}  •  cStat {}  •  {}",
                    if dados.protocolo.trim().is_empty() {
                        "(sem número)"
                    } else {
                        dados.protocolo.trim()
                    },
                    dados.cstat.trim(),
                    dados.data_autorizacao.trim()
                ),
                Fonte::Negrito,
                7.0,
                TINTA,
                Alinhamento::Esquerda,
            );
            cursor += 3.7;
            for linha in quebrar_texto(
                dados.xmotivo.trim(),
                Fonte::Normal,
                6.8,
                LARGURA_CONTEUDO - 6.0,
                2,
                medidor,
            ) {
                texto(
                    ops,
                    medidor,
                    x,
                    cursor,
                    &linha,
                    Fonte::Normal,
                    6.8,
                    TINTA_SUAVE,
                    Alinhamento::Esquerda,
                );
                cursor += 3.1;
            }
        }
        None => {
            texto(
                ops,
                medidor,
                x,
                cursor,
                "Documento não protocolado na SEFAZ.",
                Fonte::Negrito,
                7.0,
                VERMELHO_TINTA,
                Alinhamento::Esquerda,
            );
            cursor += 3.7;
            let aviso = if documento.ambiente == Ambiente::Homologacao {
                "Em homologação, o documento só tem validade após autorização; em produção, aguarde o envio e a protocolação."
            } else {
                "Aguarde o envio à SEFAZ e a consulta do protocolo antes de usar o documento."
            };
            texto(
                ops,
                medidor,
                x,
                cursor,
                aviso,
                Fonte::Normal,
                6.6,
                TINTA_SUAVE,
                Alinhamento::Esquerda,
            );
        }
    }
}

fn desenhar_rodape(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    documento: &DocumentoFiscalGerado,
    pagina: usize,
    total_paginas: usize,
) {
    let y = 279.5;
    linha_horizontal(ops, MARGEM, X_DIREITA, y - 1.5, BORDA, 0.5);

    let uf = nota.fiscal.emitente.dados().endereco.uf_normalizada();
    let consulta = fiscal_sefaz::urls::get_nfce_consult_url(&uf, documento.ambiente.para_sefaz());
    let linha_consulta = match (documento.modelo, consulta) {
        (ModeloDocumento::Nfce, Ok(url)) if documento.ambiente == Ambiente::Producao => {
            format!("Consulta NFC-e pela chave de acesso: {url}")
        }
        (ModeloDocumento::Nfce, Ok(url)) => {
            format!("Consulta NFC-e (homologação) pela chave de acesso: {url}")
        }
        (ModeloDocumento::Nfe, _) => {
            "Consulte a NF-e pela chave de acesso no portal da SEFAZ da UF (Portal Nacional: nfe.fazenda.gov.br)."
                .to_string()
        }
        _ => "Consulte o documento pela chave de acesso no portal da SEFAZ da UF.".to_string(),
    };
    texto(
        ops,
        medidor,
        MARGEM,
        y + 1.0,
        &linha_consulta,
        Fonte::Normal,
        6.2,
        TINTA_SUAVE,
        Alinhamento::Esquerda,
    );
    let nota_fiscal = match documento.modelo {
        ModeloDocumento::Nfce => {
            "DANFE NFC-e — não permite aproveitamento de crédito de ICMS. Documento auxiliar; o XML autorizado é o documento fiscal."
        }
        ModeloDocumento::Nfe => {
            "DANFE NF-e — documento auxiliar; o XML autorizado (nfeProc) é o documento fiscal."
        }
    };
    texto(
        ops,
        medidor,
        MARGEM,
        y + 4.8,
        nota_fiscal,
        Fonte::Normal,
        6.0,
        TINTA_SUAVE,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        X_DIREITA,
        y + 4.8,
        &format!("Página {pagina} de {total_paginas}"),
        Fonte::Negrito,
        6.4,
        TINTA_SUAVE,
        Alinhamento::Direita,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documento::{
        DadosDestinatario, DadosEmitente, Emitente, EnderecoFiscal, RegimeTributario,
    };
    use crate::fiscal::{montar_xml_nao_assinado, ConfiguracaoFiscal};
    use crate::model::{Empresa, Item};
    use chrono::TimeZone;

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

    fn nota_danfe(modelo: ModeloDocumento, itens: usize) -> NotaFiscal {
        let emitente = Emitente::Cnpj {
            cnpj: "11222333000181".into(),
            dados: DadosEmitente {
                razao_social: "Okamis Comercio Ltda".into(),
                nome_fantasia: "Okamis".into(),
                inscricao_estadual: "1234567890".into(),
                regime: RegimeTributario::SimplesNacional,
                endereco: endereco(),
                ..Default::default()
            },
        };
        let destinatario = Destinatario::Cnpj {
            cnpj: "45997418000153".into(),
            dados: DadosDestinatario {
                nome: "Empresa Destino Ltda".into(),
                indicador_ie: crate::documento::IndicadorIeDestinatario::NaoContribuinte,
                endereco: Some(endereco()),
                ..Default::default()
            },
        };
        let cfg = ConfiguracaoFiscal {
            emitente,
            destinatario,
            modelo,
            ambiente: Ambiente::Homologacao,
            serie: 1,
            ncm: "84715010".into(),
            aliquota_icms: Some(18.0),
            csc_id: "000001".into(),
            csc_token: "CSC-TOKEN-EXEMPLO".into(),
            ibs_cbs_cst: "000".into(),
            ibs_cbs_class_trib: "000001".into(),
            aliquota_ibs_uf: 0.1,
            aliquota_ibs_municipio: 0.0,
            aliquota_cbs: 0.9,
            ..ConfiguracaoFiscal::default()
        };
        let mut nota = NotaFiscal::nova(7, chrono::NaiveDate::from_ymd_opt(2026, 12, 23).unwrap());
        nota.emitente = Empresa {
            razao_social: "Okamis Comercio Ltda".into(),
            cnpj: "11222333000181".into(),
            endereco: "Rua XV de Novembro, 100".into(),
        };
        nota.destinatario = Empresa {
            razao_social: "Empresa Destino Ltda".into(),
            cnpj: "45997418000153".into(),
            endereco: "Rua XV de Novembro, 100".into(),
        };
        nota.itens = (0..itens)
            .map(|i| Item {
                descricao: format!(
                    "Item de teste {:02} com descrição detalhada para conferir quebra de linha no DANFE",
                    i + 1
                ),
                quantidade: (i + 1) as f64,
                valor_unitario: 10.0 + i as f64,
            })
            .collect();
        nota.aliquota_imposto = 18.0;
        nota.fiscal = cfg;
        nota
    }

    fn documento_simulado(nota: &NotaFiscal) -> DocumentoFiscalGerado {
        let offset = chrono::FixedOffset::west_opt(3 * 3600).unwrap();
        let emitido_em = offset
            .with_ymd_and_hms(2026, 12, 23, 10, 30, 0)
            .single()
            .unwrap();
        let xml = montar_xml_nao_assinado(nota, emitido_em).unwrap();
        let qr = if nota.fiscal.modelo == ModeloDocumento::Nfce {
            Some(format!(
                "https://nfce.sefaz.ce.gov.br/pages/ShowNFCe.html?p={}|2|2|000001|HASHEXEMPLO",
                xml.chave_acesso
            ))
        } else {
            None
        };
        DocumentoFiscalGerado {
            modelo: nota.fiscal.modelo,
            ambiente: nota.fiscal.ambiente,
            chave_acesso: xml.chave_acesso.clone(),
            xml_assinado: xml.xml,
            qr_code_url: qr,
            valor_total: xml.valor_total,
            emitido_em: "2026-12-23T10:30:00-03:00".into(),
        }
    }

    #[test]
    fn caminho_danfe_usa_apenas_digitos_da_chave() {
        let caminho = caminho_danfe("41-26");
        assert_eq!(caminho, PathBuf::from("danfe_4126.pdf"));
    }

    #[test]
    fn gera_danfe_nfce_com_qr_e_protocolo() {
        let nota = nota_danfe(ModeloDocumento::Nfce, 2);
        let documento = documento_simulado(&nota);
        assert!(documento.qr_code_url.is_some());
        let autorizacao = DadosAutorizacao::novo(
            "141260000000001",
            "100",
            "Autorizado o uso da NF-e",
            "2026-12-23T10:31:00-03:00",
        );
        let dados = gerar_danfe(&nota, &documento, Some(&autorizacao), None).unwrap();
        assert!(dados.bytes.starts_with(b"%PDF-"));
        assert!(dados.bytes.len() > 5_000);
        assert_eq!(dados.paginas, 1);
        assert!(!dados.logo_embutida);
    }

    #[test]
    fn gera_danfe_nfe_sem_protocolo_e_paginado() {
        let nota = nota_danfe(ModeloDocumento::Nfe, 30);
        let documento = documento_simulado(&nota);
        assert!(documento.qr_code_url.is_none());
        let dados = gerar_danfe(&nota, &documento, None, None).unwrap();
        assert!(dados.bytes.starts_with(b"%PDF-"));
        assert!(
            dados.paginas >= 2,
            "itens deveriam ocupar mais de uma página"
        );
    }

    #[test]
    fn gera_danfe_com_logo_e_rejeita_chave_invalida() {
        let nota = nota_danfe(ModeloDocumento::Nfce, 1);
        let mut documento = documento_simulado(&nota);
        let caminho = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/logo.png");
        let logo = std::fs::read(caminho).unwrap();
        let dados = gerar_danfe(&nota, &documento, None, Some(&logo)).unwrap();
        assert!(dados.logo_embutida);
        assert!(dados.bytes.starts_with(b"%PDF-"));

        documento.chave_acesso = "123".into();
        let erro = gerar_danfe(&nota, &documento, None, None).err().unwrap();
        assert!(erro.contains("Chave de acesso inválida"));
    }
}
