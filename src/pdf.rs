//! Geração do PDF da nota (A4) com `printpdf`: cabeçalho preto/azul com logo,
//! dados das partes, tabela de itens paginada, totais e rodapé.

use std::path::PathBuf;

use printpdf::{
    BuiltinFont, Color, ImageCompression, ImageOptimizationOptions, Line, LinePoint, Mm, Op,
    PaintMode, ParsedFont, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions, Point, Polygon,
    PolygonRing, Pt, RawImage, Rgb, TextItem, WindingOrder, XObjectId, XObjectTransform,
};

use crate::boleto::{self, CodigoPagamento};
use crate::model::{self, NotaFiscal};

const LARGURA_PAGINA: f32 = 210.0;
const ALTURA_PAGINA: f32 = 297.0;
const MARGEM_LATERAL: f32 = 15.0;
const LARGURA_CONTEUDO: f32 = 180.0;
const MM_POR_PT: f32 = 25.4 / 72.0;

// Limites verticais (medidos de cima para baixo, em mm).
const LIMITE_ITENS: f32 = 236.0;
const LIMITE_TOPO_TOTAIS: f32 = 243.0;
const Y_LINHA_RODAPE: f32 = 277.5;
const Y_BASE_RODAPE: f32 = 283.0;

// Cabeçalho principal e de continuação.
const ALTURA_FAIXA_PRINCIPAL: f32 = 46.0;
const ALTURA_FAIXA_CONTINUACAO: f32 = 19.0;
const Y_CABECALHO_TABELA_CONTINUACAO: f32 = 25.0;

// Cartões de emitente/destinatário.
const Y_TOPO_CARTOES: f32 = 53.0;
const ESPACO_CARTOES_TABELA: f32 = 8.0;
const LARGURA_CARTAO: f32 = 88.0;
const CARTAO_ESQUERDO_X: f32 = 15.0;
const CARTAO_DIREITO_X: f32 = 107.0;
const CARTAO_TEXTO_X: f32 = 5.0;
const LARGURA_TEXTO_CARTAO: f32 = 79.4;
const CARTAO_BASE_NOME: f32 = 12.4;
const CARTAO_PASSO_NOME: f32 = 4.7;
const CARTAO_PASSO_ENDERECO: f32 = 4.1;

// Tabela de itens.
const ALTURA_CABECALHO_TABELA: f32 = 7.6;
const COLUNA_INDICE_X: f32 = 15.0;
const COLUNA_INDICE_L: f32 = 9.0;
const COLUNA_DESC_X: f32 = 24.0;
const COLUNA_DESC_L: f32 = 85.0;
const COLUNA_QTD_X: f32 = 109.0;
const COLUNA_QTD_L: f32 = 17.0;
const COLUNA_UNIT_X: f32 = 126.0;
const COLUNA_UNIT_L: f32 = 35.0;
const COLUNA_TOTAL_X: f32 = 161.0;
const COLUNA_TOTAL_L: f32 = 34.0;
const PADDING_COLUNA: f32 = 2.8;
const LINHA_TOPO_TEXTO: f32 = 4.9;
const LINHA_TOPO_INDICE: f32 = 4.85;
const PASSO_LINHA_TEXTO: f32 = 4.1;
const PADDING_TOPO_LINHA: f32 = 3.0;
const PADDING_BASE_LINHA: f32 = 0.9;

// Bloco de totais.
const TOTAL_X: f32 = 113.0;
const TOTAL_LARGURA: f32 = 82.0;
const TOTAL_ALTURA_RESUMO: f32 = 17.0;
const TOTAL_ALTURA_BARRA: f32 = 10.0;

// Bloco de pagamento (boleto), desenhado à esquerda dos totais na última página.
// O ITF tem 405 módulos para 44 dígitos; 0,22 mm por módulo cabe na coluna esquerda.
const PAGAMENTO_MODULO_MM: f32 = 0.22;
const PAGAMENTO_ALTURA_BARRAS: f32 = 13.0;
const PAGAMENTO_ZONA_QUIETA_MODULOS: f32 = 10.0;

type Cor = (u8, u8, u8);

const PRETO_FAIXA: Cor = (5, 7, 12);
const PRETO_BARRA: Cor = (0, 0, 0);
const AZUL: Cor = (37, 99, 235);
const AZUL_GELO: Cor = (147, 197, 253);
const TINTA: Cor = (15, 23, 42);
const TINTA_MEDIA: Cor = (51, 65, 85);
const TINTA_SUAVE: Cor = (100, 116, 139);
const CINZA_FUNDO: Cor = (245, 247, 250);
const CINZA_LISTRA: Cor = (248, 250, 252);
const BORDA_CLARA: Cor = (226, 232, 240);
const BRANCO: Cor = (255, 255, 255);

/// Resultado da geração do PDF.
pub struct PdfGerado {
    pub bytes: Vec<u8>,
    /// `true` quando a logo de `assets/logo.png` foi decodificada e embutida.
    pub logo_embutida: bool,
    pub paginas: usize,
}

/// Caminho do PDF gerado, relativo ao diretório atual: `nota_<numero>.pdf`.
pub fn caminho_pdf(numero: u32) -> PathBuf {
    PathBuf::from(format!("nota_{numero}.pdf"))
}

/// Gera o PDF completo em memória. Se `logo_png` for `None` ou não puder ser
/// decodificada como imagem, o cabeçalho usa uma identificação azul de reserva.
pub fn gerar_pdf(nota: &NotaFiscal, logo_png: Option<&[u8]>) -> Result<PdfGerado, String> {
    let pagamento = nota.codigo_pagamento()?;
    let medidor = Medidor::novo();
    let cartoes = preparar_cartoes(nota, &medidor);

    let inicio_linhas_pagina_1 =
        Y_TOPO_CARTOES + cartoes.altura + ESPACO_CARTOES_TABELA + ALTURA_CABECALHO_TABELA;
    let inicio_linhas_continuacao = Y_CABECALHO_TABELA_CONTINUACAO + ALTURA_CABECALHO_TABELA;

    let capacidade_continuacao = LIMITE_ITENS - inicio_linhas_continuacao;
    let max_linhas_descricao = (((capacidade_continuacao - PADDING_TOPO_LINHA - PADDING_BASE_LINHA)
        / PASSO_LINHA_TEXTO)
        .floor() as usize)
        .max(1);

    let linhas_itens = montar_linhas_itens(nota, &medidor, max_linhas_descricao);
    let paginas = distribuir_paginas(
        &linhas_itens,
        inicio_linhas_pagina_1,
        inicio_linhas_continuacao,
        capacidade_continuacao,
    );

    let titulo = format!("Nota Fiscal Comercial Nº {:04}", nota.numero);
    let mut documento = PdfDocument::new(&titulo);
    let logo = preparar_logo(&mut documento, logo_png);

    let total_paginas = paginas.len();
    let mut paginas_pdf = Vec::with_capacity(total_paginas);
    for (indice, plano) in paginas.iter().enumerate() {
        let ops = desenhar_pagina(
            nota,
            &cartoes,
            plano,
            indice,
            total_paginas,
            logo.as_ref(),
            pagamento.as_ref(),
            &medidor,
        );
        paginas_pdf.push(PdfPage::new(Mm(LARGURA_PAGINA), Mm(ALTURA_PAGINA), ops));
    }

    let mut avisos = Vec::new();
    let bytes = documento.with_pages(paginas_pdf).save(
        &PdfSaveOptions {
            // PNG da logo comprimido sem perdas (Flate), sem redução por vizinho mais próximo.
            image_optimization: Some(ImageOptimizationOptions {
                format: Some(ImageCompression::Flate),
                max_image_size: None,
                ..Default::default()
            }),
            ..Default::default()
        },
        &mut avisos,
    );

    if bytes.len() < 5 || &bytes[..5] != b"%PDF-" {
        return Err("Não foi possível gerar o PDF.".to_string());
    }

    Ok(PdfGerado {
        bytes,
        logo_embutida: logo.is_some(),
        paginas: total_paginas,
    })
}

// ---------------------------------------------------------------------------
// Medição de texto e utilidades de desenho
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fonte {
    Normal,
    Negrito,
}

impl Fonte {
    pub(crate) fn builtin(self) -> BuiltinFont {
        match self {
            Fonte::Normal => BuiltinFont::Helvetica,
            Fonte::Negrito => BuiltinFont::HelveticaBold,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Alinhamento {
    Esquerda,
    Centro,
    Direita,
}

/// Mede a largura do texto com as métricas das fontes Helvetica embutidas no PDF.
pub(crate) struct Medidor {
    normal: Option<ParsedFont>,
    negrito: Option<ParsedFont>,
}

impl Medidor {
    pub(crate) fn novo() -> Self {
        Self {
            normal: BuiltinFont::Helvetica.get_parsed_font(),
            negrito: BuiltinFont::HelveticaBold.get_parsed_font(),
        }
    }

    fn largura_pt(&self, texto: &str, fonte: Fonte, tamanho_pt: f32) -> f32 {
        let parsed = match fonte {
            Fonte::Normal => self.normal.as_ref(),
            Fonte::Negrito => self.negrito.as_ref(),
        };
        let Some(fonte_medida) = parsed else {
            return texto.chars().count() as f32 * tamanho_pt * 0.52;
        };
        let unidades_por_em = f32::from(fonte_medida.units_per_em.max(1));
        let mut largura_em_unidades = 0.0f32;
        for caractere in texto.chars() {
            let largura = fonte_medida
                .lookup_glyph_index(caractere as u32)
                .and_then(|gid| fonte_medida.get_glyph_width(gid))
                .map(f32::from)
                .unwrap_or(unidades_por_em * 0.52);
            largura_em_unidades += largura;
        }
        largura_em_unidades / unidades_por_em * tamanho_pt
    }

    pub(crate) fn largura_mm(&self, texto: &str, fonte: Fonte, tamanho_pt: f32) -> f32 {
        self.largura_pt(texto, fonte, tamanho_pt) * MM_POR_PT
    }
}

/// Mantém apenas caracteres representáveis no WinAnsi (usado pelas fontes padrão do PDF).
fn winansi_suportado(caractere: char) -> bool {
    matches!(u32::from(caractere), 0x20..=0x7E | 0xA0..=0xFF)
        || matches!(
            caractere,
            '\u{20AC}'
                | '\u{201A}'
                | '\u{0192}'
                | '\u{201E}'
                | '\u{2026}'
                | '\u{2020}'
                | '\u{2021}'
                | '\u{02C6}'
                | '\u{2030}'
                | '\u{0160}'
                | '\u{2039}'
                | '\u{0152}'
                | '\u{017D}'
                | '\u{2018}'
                | '\u{2019}'
                | '\u{201C}'
                | '\u{201D}'
                | '\u{2022}'
                | '\u{2013}'
                | '\u{2014}'
                | '\u{02DC}'
                | '\u{2122}'
                | '\u{0161}'
                | '\u{203A}'
                | '\u{0153}'
                | '\u{017E}'
                | '\u{0178}'
        )
}

pub(crate) fn sanitizar_texto(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    for caractere in texto.chars() {
        match caractere {
            '\n' | '\r' | '\t' => saida.push(' '),
            '\u{00A0}' => saida.push(' '),
            '\u{2013}' | '\u{2014}' | '\u{2212}' => saida.push('-'),
            '\u{2018}' | '\u{2019}' => saida.push('\''),
            '\u{201C}' | '\u{201D}' => saida.push('"'),
            '\u{2026}' => saida.push_str("..."),
            _ if winansi_suportado(caractere) => saida.push(caractere),
            _ => saida.push('?'),
        }
    }
    saida
}

/// Quebra o texto em linhas que cabem em `largura_mm`, respeitando palavras e
/// cortando palavras gigantes caractere a caractere. Nunca retorna vazio.
pub(crate) fn quebrar_texto(
    texto: &str,
    fonte: Fonte,
    tamanho_pt: f32,
    largura_mm: f32,
    max_linhas: usize,
    medidor: &Medidor,
) -> Vec<String> {
    let mut linhas: Vec<String> = Vec::new();

    for paragrafo in texto.split('\n') {
        let paragrafo = sanitizar_texto(paragrafo);
        let mut atual = String::new();

        for palavra in paragrafo.split_whitespace() {
            if medidor.largura_mm(palavra, fonte, tamanho_pt) > largura_mm {
                if !atual.is_empty() {
                    linhas.push(std::mem::take(&mut atual));
                }
                let mut pedaco = String::new();
                for caractere in palavra.chars() {
                    let mut tentativa = pedaco.clone();
                    tentativa.push(caractere);
                    if !pedaco.is_empty()
                        && medidor.largura_mm(&tentativa, fonte, tamanho_pt) > largura_mm
                    {
                        linhas.push(std::mem::take(&mut pedaco));
                        pedaco.push(caractere);
                    } else {
                        pedaco = tentativa;
                    }
                }
                atual = pedaco;
                continue;
            }

            let candidato = if atual.is_empty() {
                palavra.to_string()
            } else {
                format!("{atual} {palavra}")
            };
            if !atual.is_empty() && medidor.largura_mm(&candidato, fonte, tamanho_pt) > largura_mm {
                linhas.push(std::mem::take(&mut atual));
                atual = palavra.to_string();
            } else {
                atual = candidato;
            }
        }

        if !atual.is_empty() {
            linhas.push(atual);
        }
    }

    if linhas.is_empty() {
        linhas.push(String::new());
    }

    let max_linhas = max_linhas.max(1);
    if linhas.len() > max_linhas {
        linhas.truncate(max_linhas);
        if let Some(ultima) = linhas.last_mut() {
            while !ultima.is_empty()
                && medidor.largura_mm(&format!("{ultima}..."), fonte, tamanho_pt) > largura_mm
            {
                ultima.pop();
            }
            while ultima.ends_with(' ') {
                ultima.pop();
            }
            ultima.push_str("...");
        }
    }

    linhas
}

pub(crate) fn cor_rgb(cor: Cor) -> Color {
    Color::Rgb(Rgb::new(
        f32::from(cor.0) / 255.0,
        f32::from(cor.1) / 255.0,
        f32::from(cor.2) / 255.0,
        None,
    ))
}

fn poligono_retangular(x: f32, y_topo: f32, largura: f32, altura: f32) -> Polygon {
    let y_base = ALTURA_PAGINA - (y_topo + altura);
    let y_cima = ALTURA_PAGINA - y_topo;
    let pontos = [
        (x, y_base),
        (x + largura, y_base),
        (x + largura, y_cima),
        (x, y_cima),
    ];
    Polygon {
        rings: vec![PolygonRing {
            points: pontos
                .into_iter()
                .map(|(px, py)| LinePoint {
                    p: Point::new(Mm(px), Mm(py)),
                    bezier: false,
                })
                .collect(),
        }],
        mode: PaintMode::Fill,
        winding_order: WindingOrder::NonZero,
    }
}

pub(crate) fn retangulo_preenchido(
    ops: &mut Vec<Op>,
    x: f32,
    y_topo: f32,
    largura: f32,
    altura: f32,
    fundo: Cor,
) {
    ops.push(Op::SetFillColor {
        col: cor_rgb(fundo),
    });
    ops.push(Op::DrawPolygon {
        polygon: poligono_retangular(x, y_topo, largura, altura),
    });
}

pub(crate) fn retangulo_contorno(
    ops: &mut Vec<Op>,
    x: f32,
    y_topo: f32,
    largura: f32,
    altura: f32,
    cor_borda: Cor,
    espessura_pt: f32,
) {
    let mut poligono = poligono_retangular(x, y_topo, largura, altura);
    poligono.mode = PaintMode::Stroke;
    ops.push(Op::SetOutlineColor {
        col: cor_rgb(cor_borda),
    });
    ops.push(Op::SetOutlineThickness {
        pt: Pt(espessura_pt),
    });
    ops.push(Op::DrawPolygon { polygon: poligono });
}

pub(crate) fn linha_horizontal(
    ops: &mut Vec<Op>,
    x1: f32,
    x2: f32,
    y_topo: f32,
    cor_linha: Cor,
    espessura_pt: f32,
) {
    let y = ALTURA_PAGINA - y_topo;
    ops.push(Op::SetOutlineColor {
        col: cor_rgb(cor_linha),
    });
    ops.push(Op::SetOutlineThickness {
        pt: Pt(espessura_pt),
    });
    ops.push(Op::DrawLine {
        line: Line {
            points: vec![
                LinePoint {
                    p: Point::new(Mm(x1), Mm(y)),
                    bezier: false,
                },
                LinePoint {
                    p: Point::new(Mm(x2), Mm(y)),
                    bezier: false,
                },
            ],
            is_closed: false,
        },
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn texto(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    x: f32,
    base_topo: f32,
    conteudo: &str,
    fonte: Fonte,
    tamanho_pt: f32,
    cor_texto: Cor,
    alinhamento: Alinhamento,
) {
    let limpo = sanitizar_texto(conteudo);
    if limpo.trim().is_empty() {
        return;
    }
    let largura = medidor.largura_mm(&limpo, fonte, tamanho_pt);
    let x_inicial = match alinhamento {
        Alinhamento::Esquerda => x,
        Alinhamento::Centro => x - largura / 2.0,
        Alinhamento::Direita => x - largura,
    };
    ops.push(Op::StartTextSection);
    ops.push(Op::SetTextCursor {
        pos: Point::new(Mm(x_inicial), Mm(ALTURA_PAGINA - base_topo)),
    });
    ops.push(Op::SetFont {
        font: PdfFontHandle::Builtin(fonte.builtin()),
        size: Pt(tamanho_pt),
    });
    ops.push(Op::SetFillColor {
        col: cor_rgb(cor_texto),
    });
    ops.push(Op::ShowText {
        items: vec![TextItem::Text(limpo)],
    });
    ops.push(Op::EndTextSection);
}

// ---------------------------------------------------------------------------
// Logo
// ---------------------------------------------------------------------------

pub(crate) struct RecursoLogo {
    pub(crate) id: XObjectId,
    pub(crate) largura_px: f32,
    pub(crate) altura_px: f32,
}

pub(crate) fn preparar_logo(
    documento: &mut PdfDocument,
    logo_png: Option<&[u8]>,
) -> Option<RecursoLogo> {
    let bytes = logo_png?;
    let mut avisos = Vec::new();
    let imagem = RawImage::decode_from_bytes(bytes, &mut avisos).ok()?;
    if imagem.width == 0 || imagem.height == 0 {
        return None;
    }
    let id = documento.add_image(&imagem);
    Some(RecursoLogo {
        id,
        largura_px: imagem.width as f32,
        altura_px: imagem.height as f32,
    })
}

pub(crate) fn desenhar_logo(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    logo: Option<&RecursoLogo>,
    x: f32,
    y_topo: f32,
    tamanho: f32,
    compacto: bool,
) {
    match logo {
        Some(recurso) => {
            let dpi = 72.0f32;
            let alvo_pt = tamanho / MM_POR_PT;
            let largura_base_pt = recurso.largura_px * 72.0 / dpi;
            let altura_base_pt = recurso.altura_px * 72.0 / dpi;
            let escala = (alvo_pt / largura_base_pt).min(alvo_pt / altura_base_pt);
            let largura_final = largura_base_pt * escala;
            let altura_final = altura_base_pt * escala;
            let x_pt: Pt = Mm(x).into();
            let y_pt: Pt = Mm(ALTURA_PAGINA - (y_topo + tamanho)).into();
            ops.push(Op::UseXobject {
                id: recurso.id.clone(),
                transform: XObjectTransform {
                    translate_x: Some(Pt(x_pt.0 + (alvo_pt - largura_final) / 2.0)),
                    translate_y: Some(Pt(y_pt.0 + (alvo_pt - altura_final) / 2.0)),
                    scale_x: Some(escala),
                    scale_y: Some(escala),
                    dpi: Some(dpi),
                    ..Default::default()
                },
            });
        }
        None => {
            // Reserva: bloco azul com "OK" (e "NOTAS" no cabeçalho principal).
            let margem = if compacto { 0.2 } else { 1.0 };
            let lado = tamanho - 2.0 * margem;
            let bloco_x = x + margem;
            let bloco_y = y_topo + margem;
            retangulo_preenchido(ops, bloco_x, bloco_y, lado, lado, AZUL);
            let centro_x = bloco_x + lado / 2.0;

            if compacto {
                texto(
                    ops,
                    medidor,
                    centro_x,
                    bloco_y + lado * 0.64,
                    "OK",
                    Fonte::Negrito,
                    6.8,
                    BRANCO,
                    Alinhamento::Centro,
                );
            } else {
                texto(
                    ops,
                    medidor,
                    centro_x,
                    bloco_y + lado * 0.57,
                    "OK",
                    Fonte::Negrito,
                    15.0,
                    BRANCO,
                    Alinhamento::Centro,
                );
                texto(
                    ops,
                    medidor,
                    centro_x,
                    bloco_y + lado * 0.82,
                    "NOTAS",
                    Fonte::Normal,
                    5.2,
                    BRANCO,
                    Alinhamento::Centro,
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Cabeçalhos, cartões e rodapé
// ---------------------------------------------------------------------------

fn serie_exibida(nota: &NotaFiscal) -> String {
    let serie = sanitizar_texto(nota.serie.trim());
    if serie.is_empty() {
        "-".to_string()
    } else {
        serie
    }
}

fn desenhar_cabecalho_principal(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    logo: Option<&RecursoLogo>,
) {
    let altura_faixa_azul = 1.5;
    retangulo_preenchido(
        ops,
        0.0,
        0.0,
        LARGURA_PAGINA,
        ALTURA_FAIXA_PRINCIPAL - altura_faixa_azul,
        PRETO_FAIXA,
    );
    retangulo_preenchido(
        ops,
        0.0,
        ALTURA_FAIXA_PRINCIPAL - altura_faixa_azul,
        LARGURA_PAGINA,
        altura_faixa_azul,
        AZUL,
    );

    desenhar_logo(ops, medidor, logo, 14.5, 5.75, 33.0, false);

    let x_texto = 53.0;
    texto(
        ops,
        medidor,
        x_texto,
        20.2,
        "NOTA FISCAL COMERCIAL",
        Fonte::Negrito,
        15.5,
        BRANCO,
        Alinhamento::Esquerda,
    );
    let subtitulo = format!(
        "Série {}  •  Emissão {}",
        serie_exibida(nota),
        model::formatar_data(nota.data_emissao)
    );
    texto(
        ops,
        medidor,
        x_texto,
        28.4,
        &subtitulo,
        Fonte::Normal,
        8.8,
        AZUL_GELO,
        Alinhamento::Esquerda,
    );

    let x_direita = LARGURA_PAGINA - MARGEM_LATERAL;
    texto(
        ops,
        medidor,
        x_direita,
        17.2,
        "NÚMERO",
        Fonte::Negrito,
        7.2,
        AZUL_GELO,
        Alinhamento::Direita,
    );
    texto(
        ops,
        medidor,
        x_direita,
        28.2,
        &format!("Nº {:04}", nota.numero),
        Fonte::Negrito,
        19.0,
        BRANCO,
        Alinhamento::Direita,
    );
}

fn desenhar_cabecalho_continuacao(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    logo: Option<&RecursoLogo>,
) {
    let altura_faixa_azul = 1.0;
    retangulo_preenchido(
        ops,
        0.0,
        0.0,
        LARGURA_PAGINA,
        ALTURA_FAIXA_CONTINUACAO - altura_faixa_azul,
        PRETO_FAIXA,
    );
    retangulo_preenchido(
        ops,
        0.0,
        ALTURA_FAIXA_CONTINUACAO - altura_faixa_azul,
        LARGURA_PAGINA,
        altura_faixa_azul,
        AZUL,
    );

    desenhar_logo(ops, medidor, logo, MARGEM_LATERAL, 2.6, 13.0, true);

    let x_texto = MARGEM_LATERAL + 17.5;
    texto(
        ops,
        medidor,
        x_texto,
        8.7,
        "NOTA FISCAL COMERCIAL",
        Fonte::Negrito,
        9.6,
        BRANCO,
        Alinhamento::Esquerda,
    );
    let subtitulo = format!(
        "Nº {:04}  •  Série {}  •  Emissão {}",
        nota.numero,
        serie_exibida(nota),
        model::formatar_data(nota.data_emissao)
    );
    texto(
        ops,
        medidor,
        x_texto,
        14.4,
        &subtitulo,
        Fonte::Normal,
        7.8,
        AZUL_GELO,
        Alinhamento::Esquerda,
    );

    texto(
        ops,
        medidor,
        LARGURA_PAGINA - MARGEM_LATERAL,
        11.8,
        "CONTINUAÇÃO",
        Fonte::Negrito,
        7.2,
        AZUL_GELO,
        Alinhamento::Direita,
    );
}

struct DadosCartao {
    nome: Vec<String>,
    cnpj: String,
    endereco: Vec<String>,
    base_cnpj: f32,
    base_endereco: f32,
    altura_necessaria: f32,
}

struct LayoutCartoes {
    topo: f32,
    altura: f32,
    emitente: DadosCartao,
    destinatario: DadosCartao,
}

fn preparar_cartao(empresa: &crate::model::Empresa, medidor: &Medidor) -> DadosCartao {
    let nome = quebrar_texto(
        empresa.razao_social.trim(),
        Fonte::Negrito,
        9.8,
        LARGURA_TEXTO_CARTAO,
        3,
        medidor,
    );
    let cnpj_texto = sanitizar_texto(empresa.cnpj.trim());
    let cnpj = if cnpj_texto.is_empty() {
        String::new()
    } else {
        format!("CNPJ: {cnpj_texto}")
    };
    let endereco = quebrar_texto(
        empresa.endereco.trim(),
        Fonte::Normal,
        8.2,
        LARGURA_TEXTO_CARTAO,
        4,
        medidor,
    );

    let base_cnpj = CARTAO_BASE_NOME + (nome.len() as f32 - 1.0) * CARTAO_PASSO_NOME + 5.0;
    let base_endereco = base_cnpj + CARTAO_PASSO_ENDERECO;
    let ultima_base_endereco =
        base_endereco + (endereco.len() as f32 - 1.0) * CARTAO_PASSO_ENDERECO;
    let altura_necessaria = (ultima_base_endereco + 3.6).max(28.0);

    DadosCartao {
        nome,
        cnpj,
        endereco,
        base_cnpj,
        base_endereco,
        altura_necessaria,
    }
}

fn preparar_cartoes(nota: &NotaFiscal, medidor: &Medidor) -> LayoutCartoes {
    let emitente = preparar_cartao(&nota.emitente, medidor);
    let destinatario = preparar_cartao(&nota.destinatario, medidor);
    let altura = emitente
        .altura_necessaria
        .max(destinatario.altura_necessaria);
    LayoutCartoes {
        topo: Y_TOPO_CARTOES,
        altura,
        emitente,
        destinatario,
    }
}

fn desenhar_cartao(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    x: f32,
    topo: f32,
    altura: f32,
    titulo: &str,
    dados: &DadosCartao,
) {
    retangulo_preenchido(ops, x, topo, LARGURA_CARTAO, altura, CINZA_FUNDO);
    retangulo_contorno(ops, x, topo, LARGURA_CARTAO, altura, BORDA_CLARA, 0.6);
    retangulo_preenchido(ops, x, topo, 1.3, altura, AZUL);

    let x_texto = x + CARTAO_TEXTO_X;
    texto(
        ops,
        medidor,
        x_texto,
        topo + 6.6,
        titulo,
        Fonte::Negrito,
        7.4,
        AZUL,
        Alinhamento::Esquerda,
    );

    for (indice, linha) in dados.nome.iter().enumerate() {
        texto(
            ops,
            medidor,
            x_texto,
            topo + CARTAO_BASE_NOME + indice as f32 * CARTAO_PASSO_NOME,
            linha,
            Fonte::Negrito,
            9.8,
            TINTA,
            Alinhamento::Esquerda,
        );
    }

    texto(
        ops,
        medidor,
        x_texto,
        topo + dados.base_cnpj,
        &dados.cnpj,
        Fonte::Normal,
        8.4,
        TINTA_MEDIA,
        Alinhamento::Esquerda,
    );

    for (indice, linha) in dados.endereco.iter().enumerate() {
        texto(
            ops,
            medidor,
            x_texto,
            topo + dados.base_endereco + indice as f32 * CARTAO_PASSO_ENDERECO,
            linha,
            Fonte::Normal,
            8.2,
            TINTA_SUAVE,
            Alinhamento::Esquerda,
        );
    }
}

fn desenhar_cartoes(ops: &mut Vec<Op>, medidor: &Medidor, cartoes: &LayoutCartoes) {
    desenhar_cartao(
        ops,
        medidor,
        CARTAO_ESQUERDO_X,
        cartoes.topo,
        cartoes.altura,
        "EMITENTE",
        &cartoes.emitente,
    );
    desenhar_cartao(
        ops,
        medidor,
        CARTAO_DIREITO_X,
        cartoes.topo,
        cartoes.altura,
        "DESTINATÁRIO",
        &cartoes.destinatario,
    );
}

fn desenhar_rodape(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    pagina: usize,
    total: usize,
) {
    linha_horizontal(
        ops,
        MARGEM_LATERAL,
        MARGEM_LATERAL + LARGURA_CONTEUDO,
        Y_LINHA_RODAPE,
        BORDA_CLARA,
        0.6,
    );

    texto(
        ops,
        medidor,
        MARGEM_LATERAL,
        Y_BASE_RODAPE,
        "Documento sem validade fiscal",
        Fonte::Normal,
        7.6,
        TINTA_SUAVE,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        LARGURA_PAGINA / 2.0,
        Y_BASE_RODAPE,
        &format!("Nº {:04}  •  Série {}", nota.numero, serie_exibida(nota)),
        Fonte::Normal,
        7.4,
        TINTA_SUAVE,
        Alinhamento::Centro,
    );
    texto(
        ops,
        medidor,
        LARGURA_PAGINA - MARGEM_LATERAL,
        Y_BASE_RODAPE,
        &format!("Página {pagina} de {total}"),
        Fonte::Normal,
        7.6,
        TINTA_SUAVE,
        Alinhamento::Direita,
    );
}

// ---------------------------------------------------------------------------
// Tabela de itens
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct LinhaTabela {
    indice: usize,
    descricao: Vec<String>,
    quantidade: String,
    valor_unitario: String,
    total: String,
    altura: f32,
}

struct PaginaPlano {
    continuacao: bool,
    linhas: Vec<LinhaTabela>,
    y_cabecalho_tabela: f32,
    y_fim_tabela: f32,
}

fn montar_linhas_itens(
    nota: &NotaFiscal,
    medidor: &Medidor,
    max_linhas: usize,
) -> Vec<LinhaTabela> {
    let largura_descricao = COLUNA_DESC_L - 2.0 * PADDING_COLUNA;
    nota.itens
        .iter()
        .enumerate()
        .map(|(indice, item)| {
            let descricao = quebrar_texto(
                item.descricao.trim(),
                Fonte::Normal,
                8.8,
                largura_descricao,
                max_linhas,
                medidor,
            );
            let altura = (PADDING_TOPO_LINHA
                + descricao.len() as f32 * PASSO_LINHA_TEXTO
                + PADDING_BASE_LINHA)
                .max(ALTURA_CABECALHO_TABELA);
            LinhaTabela {
                indice,
                descricao,
                quantidade: model::formatar_quantidade(item.quantidade),
                valor_unitario: model::formatar_moeda(item.valor_unitario),
                total: model::formatar_moeda(item.total()),
                altura,
            }
        })
        .collect()
}

fn distribuir_paginas(
    linhas_itens: &[LinhaTabela],
    inicio_pagina_1: f32,
    inicio_continuacao: f32,
    capacidade_continuacao: f32,
) -> Vec<PaginaPlano> {
    let mut paginas = Vec::new();
    let mut indice = 0usize;
    let mut continuacao = false;
    let mut inicio_linhas = inicio_pagina_1;

    loop {
        let mut y = inicio_linhas;
        let mut linhas_na_pagina = Vec::new();

        while indice < linhas_itens.len() {
            let linha = &linhas_itens[indice];
            let nao_cabe = y + linha.altura > LIMITE_ITENS + 0.001;
            // Linhas maiores que uma página de continuação inteira só são aceitas
            // para garantir progresso; as descrições já são limitadas em `max_linhas`.
            let excede_ate_continuacao = linha.altura > capacidade_continuacao + 0.01;
            if nao_cabe && !excede_ate_continuacao {
                break;
            }
            y += linha.altura;
            linhas_na_pagina.push(linha.clone());
            indice += 1;
        }

        paginas.push(PaginaPlano {
            continuacao,
            linhas: linhas_na_pagina,
            y_cabecalho_tabela: inicio_linhas - ALTURA_CABECALHO_TABELA,
            y_fim_tabela: y,
        });

        if indice >= linhas_itens.len() {
            break;
        }
        continuacao = true;
        inicio_linhas = inicio_continuacao;
    }

    paginas
}

fn desenhar_tabela(ops: &mut Vec<Op>, medidor: &Medidor, plano: &PaginaPlano) {
    let x_esquerda = MARGEM_LATERAL;
    let x_direita = MARGEM_LATERAL + LARGURA_CONTEUDO;
    let y_cabecalho = plano.y_cabecalho_tabela;
    let base_cabecalho = y_cabecalho + 4.95;

    retangulo_preenchido(
        ops,
        x_esquerda,
        y_cabecalho,
        LARGURA_CONTEUDO,
        ALTURA_CABECALHO_TABELA,
        AZUL,
    );

    let centro_indice = COLUNA_INDICE_X + COLUNA_INDICE_L / 2.0;
    let x_desc = COLUNA_DESC_X + PADDING_COLUNA;
    let x_qtd = COLUNA_QTD_X + COLUNA_QTD_L - PADDING_COLUNA;
    let x_unit = COLUNA_UNIT_X + COLUNA_UNIT_L - PADDING_COLUNA;
    let x_total = COLUNA_TOTAL_X + COLUNA_TOTAL_L - PADDING_COLUNA;

    texto(
        ops,
        medidor,
        centro_indice,
        base_cabecalho,
        "#",
        Fonte::Negrito,
        7.6,
        BRANCO,
        Alinhamento::Centro,
    );
    texto(
        ops,
        medidor,
        x_desc,
        base_cabecalho,
        "DESCRIÇÃO",
        Fonte::Negrito,
        7.6,
        BRANCO,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        x_qtd,
        base_cabecalho,
        "QTD.",
        Fonte::Negrito,
        7.6,
        BRANCO,
        Alinhamento::Direita,
    );
    texto(
        ops,
        medidor,
        x_unit,
        base_cabecalho,
        "VALOR UNITÁRIO",
        Fonte::Negrito,
        7.6,
        BRANCO,
        Alinhamento::Direita,
    );
    texto(
        ops,
        medidor,
        x_total,
        base_cabecalho,
        "TOTAL",
        Fonte::Negrito,
        7.6,
        BRANCO,
        Alinhamento::Direita,
    );

    let mut y = y_cabecalho + ALTURA_CABECALHO_TABELA;

    for (posicao, linha) in plano.linhas.iter().enumerate() {
        if posicao % 2 == 1 {
            retangulo_preenchido(
                ops,
                x_esquerda,
                y,
                LARGURA_CONTEUDO,
                linha.altura,
                CINZA_LISTRA,
            );
        }

        let base = y + LINHA_TOPO_TEXTO;
        texto(
            ops,
            medidor,
            centro_indice,
            y + LINHA_TOPO_INDICE,
            &format!("{:02}", linha.indice + 1),
            Fonte::Normal,
            7.8,
            TINTA_SUAVE,
            Alinhamento::Centro,
        );

        for (numero_linha, parte) in linha.descricao.iter().enumerate() {
            texto(
                ops,
                medidor,
                x_desc,
                base + numero_linha as f32 * PASSO_LINHA_TEXTO,
                parte,
                Fonte::Normal,
                8.8,
                TINTA,
                Alinhamento::Esquerda,
            );
        }

        texto(
            ops,
            medidor,
            x_qtd,
            base,
            &linha.quantidade,
            Fonte::Normal,
            8.8,
            TINTA_MEDIA,
            Alinhamento::Direita,
        );
        texto(
            ops,
            medidor,
            x_unit,
            base,
            &linha.valor_unitario,
            Fonte::Normal,
            8.8,
            TINTA_MEDIA,
            Alinhamento::Direita,
        );
        texto(
            ops,
            medidor,
            x_total,
            base,
            &linha.total,
            Fonte::Negrito,
            8.8,
            TINTA,
            Alinhamento::Direita,
        );

        y += linha.altura;
        linha_horizontal(ops, x_esquerda, x_direita, y, BORDA_CLARA, 0.5);
    }

    linha_horizontal(ops, x_esquerda, x_direita, plano.y_fim_tabela, AZUL, 0.9);
}

// ---------------------------------------------------------------------------
// Totais e página
// ---------------------------------------------------------------------------

fn desenhar_totais(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    nota: &NotaFiscal,
    y_fim_tabela: f32,
    pagamento: Option<&CodigoPagamento>,
) {
    let y = (y_fim_tabela + 6.0).min(LIMITE_TOPO_TOTAIS);
    let x_direita = TOTAL_X + TOTAL_LARGURA;
    let y_barra = y + TOTAL_ALTURA_RESUMO;
    let margem_interna = 4.5;

    // Bloco de totais.
    retangulo_preenchido(
        ops,
        TOTAL_X,
        y,
        TOTAL_LARGURA,
        TOTAL_ALTURA_RESUMO,
        CINZA_FUNDO,
    );
    retangulo_preenchido(
        ops,
        TOTAL_X,
        y_barra,
        TOTAL_LARGURA,
        TOTAL_ALTURA_BARRA,
        AZUL,
    );
    retangulo_contorno(
        ops,
        TOTAL_X,
        y,
        TOTAL_LARGURA,
        TOTAL_ALTURA_RESUMO + TOTAL_ALTURA_BARRA,
        BORDA_CLARA,
        0.6,
    );

    let base_subtotal = y + 5.4;
    let base_imposto = y + 11.4;
    texto(
        ops,
        medidor,
        TOTAL_X + margem_interna,
        base_subtotal,
        "Subtotal",
        Fonte::Normal,
        8.5,
        TINTA_MEDIA,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        x_direita - margem_interna,
        base_subtotal,
        &model::formatar_moeda(nota.subtotal()),
        Fonte::Negrito,
        8.8,
        TINTA,
        Alinhamento::Direita,
    );
    texto(
        ops,
        medidor,
        TOTAL_X + margem_interna,
        base_imposto,
        &format!(
            "Imposto ({})",
            model::formatar_percentual(nota.aliquota_imposto)
        ),
        Fonte::Normal,
        8.5,
        TINTA_MEDIA,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        x_direita - margem_interna,
        base_imposto,
        &model::formatar_moeda(nota.imposto()),
        Fonte::Negrito,
        8.8,
        TINTA,
        Alinhamento::Direita,
    );

    let base_total = y_barra + 6.4;
    texto(
        ops,
        medidor,
        TOTAL_X + margem_interna,
        base_total,
        "TOTAL",
        Fonte::Negrito,
        9.0,
        BRANCO,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        x_direita - margem_interna,
        base_total + 0.2,
        &model::formatar_moeda(nota.total()),
        Fonte::Negrito,
        11.5,
        BRANCO,
        Alinhamento::Direita,
    );

    // Resumo à esquerda ou, quando há boleto, código de barras para pagamento.
    if let Some(codigo) = pagamento {
        desenhar_pagamento(ops, medidor, codigo, nota, y);
    } else {
        let quantidade_total: f64 = nota.itens.iter().map(|item| item.quantidade).sum();
        texto(
            ops,
            medidor,
            MARGEM_LATERAL,
            y + 5.4,
            "RESUMO",
            Fonte::Negrito,
            7.4,
            AZUL,
            Alinhamento::Esquerda,
        );
        texto(
            ops,
            medidor,
            MARGEM_LATERAL,
            y + 11.4,
            &format!("Itens: {}", nota.itens.len()),
            Fonte::Normal,
            8.5,
            TINTA_MEDIA,
            Alinhamento::Esquerda,
        );
        texto(
            ops,
            medidor,
            MARGEM_LATERAL,
            y + 17.0,
            &format!(
                "Quantidade total: {}",
                model::formatar_quantidade(quantidade_total)
            ),
            Fonte::Normal,
            8.5,
            TINTA_MEDIA,
            Alinhamento::Esquerda,
        );
    }
}

fn desenhar_pagamento(
    ops: &mut Vec<Op>,
    medidor: &Medidor,
    codigo: &CodigoPagamento,
    nota: &NotaFiscal,
    y: f32,
) {
    let x_esquerda = MARGEM_LATERAL;
    let x_direita = TOTAL_X - 2.5;
    let largura_bloco = x_direita - x_esquerda;
    let base_topo = y + 5.4;

    texto(
        ops,
        medidor,
        x_esquerda,
        base_topo,
        "PAGAMENTO",
        Fonte::Negrito,
        7.4,
        AZUL,
        Alinhamento::Esquerda,
    );
    texto(
        ops,
        medidor,
        x_esquerda + 19.0,
        base_topo,
        &format!("Boleto • Banco {}", codigo.banco),
        Fonte::Normal,
        6.8,
        TINTA_SUAVE,
        Alinhamento::Esquerda,
    );

    let quantidade_total: f64 = nota.itens.iter().map(|item| item.quantidade).sum();
    let resumo = format!(
        "Itens: {}  •  Qtd.: {}",
        nota.itens.len(),
        model::formatar_quantidade(quantidade_total)
    );
    texto(
        ops,
        medidor,
        x_direita,
        base_topo,
        &resumo,
        Fonte::Normal,
        6.8,
        TINTA_SUAVE,
        Alinhamento::Direita,
    );

    let Some(modulos) = boleto::modulos_itf(&codigo.codigo_barras) else {
        return;
    };

    let zona_quieta = PAGAMENTO_ZONA_QUIETA_MODULOS * PAGAMENTO_MODULO_MM;
    let largura_barras = modulos.len() as f32 * PAGAMENTO_MODULO_MM;
    let largura_total = largura_barras + 2.0 * zona_quieta;
    let x_inicio = x_esquerda + (largura_bloco - largura_total) / 2.0;
    let y_barras = y + 7.1;

    // Fundo branco garante a zona de silêncio mesmo se o bloco ficar sobre outra cor.
    retangulo_preenchido(
        ops,
        x_inicio,
        y_barras,
        largura_total,
        PAGAMENTO_ALTURA_BARRAS,
        BRANCO,
    );

    let x_barras = x_inicio + zona_quieta;
    let mut indice = 0usize;
    while indice < modulos.len() {
        if modulos[indice] {
            let inicio = indice;
            while indice < modulos.len() && modulos[indice] {
                indice += 1;
            }
            let x = x_barras + inicio as f32 * PAGAMENTO_MODULO_MM;
            let largura = (indice - inicio) as f32 * PAGAMENTO_MODULO_MM;
            retangulo_preenchido(
                ops,
                x,
                y_barras,
                largura,
                PAGAMENTO_ALTURA_BARRAS,
                PRETO_BARRA,
            );
        } else {
            indice += 1;
        }
    }

    texto(
        ops,
        medidor,
        x_esquerda + largura_bloco / 2.0,
        y + 24.0,
        &codigo.linha_formatada(),
        Fonte::Normal,
        7.2,
        TINTA,
        Alinhamento::Centro,
    );
}

#[allow(clippy::too_many_arguments)]
fn desenhar_pagina(
    nota: &NotaFiscal,
    cartoes: &LayoutCartoes,
    plano: &PaginaPlano,
    indice_pagina: usize,
    total_paginas: usize,
    logo: Option<&RecursoLogo>,
    pagamento: Option<&CodigoPagamento>,
    medidor: &Medidor,
) -> Vec<Op> {
    let mut ops = Vec::new();

    if plano.continuacao {
        desenhar_cabecalho_continuacao(&mut ops, medidor, nota, logo);
    } else {
        desenhar_cabecalho_principal(&mut ops, medidor, nota, logo);
        desenhar_cartoes(&mut ops, medidor, cartoes);
    }

    desenhar_tabela(&mut ops, medidor, plano);

    if indice_pagina + 1 == total_paginas {
        desenhar_totais(&mut ops, medidor, nota, plano.y_fim_tabela, pagamento);
    }

    desenhar_rodape(&mut ops, medidor, nota, indice_pagina + 1, total_paginas);
    ops
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::model::{Empresa, Item};
    use chrono::NaiveDate;

    fn nota_teste(itens: Vec<Item>) -> NotaFiscal {
        NotaFiscal {
            numero: 7,
            serie: "1".to_string(),
            data_emissao: NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(),
            emitente: Empresa {
                razao_social: "Okamis Comércio Ltda.".to_string(),
                cnpj: "12.345.678/0001-99".to_string(),
                endereco: "Rua das Flores, 100, Centro, São Paulo/SP, 01000-000".to_string(),
            },
            destinatario: Empresa {
                razao_social: "Cliente Exemplo S.A.".to_string(),
                cnpj: "98.765.432/0001-10".to_string(),
                endereco: "Avenida Principal, 200, Bairro Novo, Rio de Janeiro/RJ, 20000-000"
                    .to_string(),
            },
            itens,
            aliquota_imposto: 10.0,
            fiscal: crate::fiscal::ConfiguracaoFiscal::default(),
            codigo_barras_pagamento: String::new(),
        }
    }

    fn item(descricao: &str, quantidade: f64, valor_unitario: f64) -> Item {
        Item {
            descricao: descricao.to_string(),
            quantidade,
            valor_unitario,
        }
    }

    #[test]
    fn caminho_do_pdf_segue_o_padrao() {
        assert_eq!(caminho_pdf(1), PathBuf::from("nota_1.pdf"));
        assert_eq!(caminho_pdf(1234), PathBuf::from("nota_1234.pdf"));
    }

    #[test]
    fn gera_pdf_de_uma_pagina_sem_logo() {
        let nota = nota_teste(vec![
            item("Produto A", 2.0, 10.0),
            item(
                "Produto B com descrição mais longa para testar a quebra de linha na tabela do PDF",
                3.0,
                5.5,
            ),
        ]);
        let pdf = gerar_pdf(&nota, None).unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-"));
        assert!(pdf.bytes.len() > 2_000);
        assert_eq!(pdf.paginas, 1);
        assert!(!pdf.logo_embutida);
    }

    #[test]
    fn embute_logo_png_quando_disponivel() {
        let caminho = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/logo.png");
        let logo = std::fs::read(caminho).unwrap();
        let nota = nota_teste(vec![item("Produto A", 1.0, 25.0)]);
        let pdf = gerar_pdf(&nota, Some(&logo)).unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-"));
        assert!(pdf.logo_embutida);
        assert_eq!(pdf.paginas, 1);
    }

    #[test]
    fn logo_invalida_usa_reserva() {
        let nota = nota_teste(vec![item("Produto A", 1.0, 25.0)]);
        let pdf = gerar_pdf(&nota, Some(b"isto nao e uma imagem")).unwrap();
        assert!(!pdf.logo_embutida);
        assert_eq!(pdf.paginas, 1);
    }

    #[test]
    fn pagina_itens_em_varias_paginas() {
        let itens: Vec<Item> = (0..45)
            .map(|i| {
                item(
                    &format!(
                        "Item {:02} — equipamento de escritório com especificação detalhada para ocupar mais de uma linha na descrição",
                        i + 1
                    ),
                    i as f64 + 1.0,
                    12.34 + i as f64,
                )
            })
            .collect();
        let nota = nota_teste(itens);
        let pdf = gerar_pdf(&nota, None).unwrap();
        assert!(pdf.paginas >= 3, "páginas geradas: {}", pdf.paginas);
        assert!(pdf.bytes.starts_with(b"%PDF-"));
    }

    #[test]
    fn descricao_gigante_e_limitada_sem_travar() {
        let gigante = "palavra ".repeat(4000);
        let outra = "x".repeat(5000);
        let nota = nota_teste(vec![item(&gigante, 1.0, 1.0), item(&outra, 2.0, 2.0)]);
        let pdf = gerar_pdf(&nota, None).unwrap();
        assert!(pdf.paginas >= 2);
        assert!(pdf.bytes.starts_with(b"%PDF-"));
    }

    #[test]
    fn quebra_texto_respeita_largura_e_limite() {
        let medidor = Medidor::novo();
        let linhas = quebrar_texto(
            "Uma descrição razoavelmente longa para ser dividida em várias linhas dentro da coluna",
            Fonte::Normal,
            8.8,
            40.0,
            10,
            &medidor,
        );
        assert!(linhas.len() > 1);
        for linha in &linhas {
            assert!(
                medidor.largura_mm(linha, Fonte::Normal, 8.8) <= 40.01,
                "linha larga demais: {linha}"
            );
        }

        let limitadas = quebrar_texto(
            &"palavra ".repeat(200),
            Fonte::Normal,
            8.8,
            40.0,
            3,
            &medidor,
        );
        assert_eq!(limitadas.len(), 3);
        assert!(limitadas[2].ends_with("..."));
    }

    #[test]
    fn gera_pdf_com_codigo_de_barras_de_pagamento() {
        let mut nota = nota_teste(vec![item("Produto A", 2.0, 10.0)]);
        nota.codigo_barras_pagamento =
            "00190.50095 40144.816069 06809.350314 3 37370000000100".to_string();
        let pdf = gerar_pdf(&nota, None).unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-"));
        assert_eq!(pdf.paginas, 1);

        nota.codigo_barras_pagamento.clear();
        let sem_codigo = gerar_pdf(&nota, None).unwrap();
        assert!(pdf.bytes.len() > sem_codigo.bytes.len());
    }

    #[test]
    fn rejeita_codigo_de_barras_invalido_no_pdf() {
        let mut nota = nota_teste(vec![item("Produto A", 2.0, 10.0)]);
        nota.codigo_barras_pagamento = "00193373700000001000500940144816060680935030".to_string();
        let erro = gerar_pdf(&nota, None).err().unwrap();
        assert!(erro.contains("Código de pagamento inválido"));
    }

    #[test]
    fn sanitiza_caracteres_fora_do_winansi() {
        assert_eq!(sanitizar_texto("Ação — “teste”…"), "Ação - \"teste\"...");
        assert_eq!(sanitizar_texto("Café ☕"), "Café ?");
        assert_eq!(sanitizar_texto("linha1\nlinha2"), "linha1 linha2");
    }
}
