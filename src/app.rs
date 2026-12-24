//! Interface gráfica do gerador de notas: formulário, itens, rodapé fixo com
//! totais e ações (gerar PDF, salvar/carregar JSON e nova nota).

use std::fs;
use std::path::Path;
use std::time::Duration;

use chrono::Local;
use eframe::egui::{
    self, vec2, Align, CentralPanel, Color32, CornerRadius, DragValue, Frame, Label, Layout,
    Margin, Panel, RichText, ScrollArea, Stroke, TextEdit, Ui,
};

use crate::boleto::{self, CodigoPagamento};
use crate::certificado::{self, Certificado};
use crate::danfe::{self, DadosAutorizacao};
use crate::documento::{
    Ambiente, Destinatario, IndicadorIeDestinatario, ModeloDocumento, RegimeTributario, UFS,
};
use crate::fiscal::{self, DocumentoFiscalGerado, PASTA_DOCUMENTOS_FISCAIS};
use crate::model::{self, ContadorNotas, Empresa, Item, NotaFiscal, ARQUIVO_CONTADOR};
use crate::pdf;
use crate::sefaz::ClienteSefaz;
use crate::theme;

const ARQUIVO_LOGO: &str = "assets/logo.png";
const LARGURA_MAX_CONTEUDO: f32 = 1120.0;

// Larguras fixas das colunas da tabela de itens.
const LARGURA_INDICE: f32 = 28.0;
const LARGURA_QTD: f32 = 100.0;
const LARGURA_UNIT: f32 = 150.0;
const LARGURA_TOTAL: f32 = 120.0;
const LARGURA_REMOVER: f32 = 92.0;
const ESPACO_COLUNAS: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TipoStatus {
    Info,
    Sucesso,
    Erro,
}

struct Status {
    tipo: TipoStatus,
    mensagem: String,
}

impl Status {
    fn info(mensagem: impl Into<String>) -> Self {
        Self {
            tipo: TipoStatus::Info,
            mensagem: mensagem.into(),
        }
    }

    fn sucesso(mensagem: impl Into<String>) -> Self {
        Self {
            tipo: TipoStatus::Sucesso,
            mensagem: mensagem.into(),
        }
    }

    fn erro(mensagem: impl Into<String>) -> Self {
        Self {
            tipo: TipoStatus::Erro,
            mensagem: mensagem.into(),
        }
    }
}

#[derive(Clone, Copy)]
enum Acao {
    AdicionarItem,
    RemoverItem(usize),
    GerarPdf,
    SalvarJson,
    CarregarJson,
    NovaNota,
    EmitirFiscal,
    TransmitirDocumento,
    ConsultarRecibo,
    ConsultarProtocolo,
    ConsultarStatus,
    InutilizarFaixa,
    GerarDanfe,
    SalvarXmlFiscal,
}

/// Resultado exibido no painel fiscal após uma operação na SEFAZ.
struct ResultadoFiscal {
    tipo: TipoStatus,
    titulo: String,
    linhas: Vec<String>,
}

impl ResultadoFiscal {
    fn info(titulo: impl Into<String>, linhas: Vec<String>) -> Self {
        Self {
            tipo: TipoStatus::Info,
            titulo: titulo.into(),
            linhas,
        }
    }

    fn sucesso(titulo: impl Into<String>, linhas: Vec<String>) -> Self {
        Self {
            tipo: TipoStatus::Sucesso,
            titulo: titulo.into(),
            linhas,
        }
    }

    fn erro(titulo: impl Into<String>, linhas: Vec<String>) -> Self {
        Self {
            tipo: TipoStatus::Erro,
            titulo: titulo.into(),
            linhas,
        }
    }
}

struct LogoInterface {
    textura: egui::TextureHandle,
    tamanho: egui::Vec2,
}

pub struct AppNotas {
    nota: NotaFiscal,
    data_texto: String,
    contador: ContadorNotas,
    proximo_numero: u32,
    logo: Option<LogoInterface>,
    status: Option<Status>,
    /// Senha do certificado digitada na sessão (nunca é persistida).
    senha_certificado: String,
    /// Confirmação explícita obrigatória para operar em PRODUÇÃO.
    confirmar_producao: bool,
    resultado_fiscal: Option<ResultadoFiscal>,
    ultimo_documento: Option<DocumentoFiscalGerado>,
    ultima_autorizacao: Option<DadosAutorizacao>,
    chave_consulta: String,
    recibo_pendente: String,
    inut_inicio: String,
    inut_fim: String,
    aviso_certificado: Option<String>,
}

impl AppNotas {
    pub fn novo(cc: &eframe::CreationContext<'_>) -> Self {
        theme::aplicar(&cc.egui_ctx);

        let logo = carregar_logo(&cc.egui_ctx);
        let hoje = Local::now().date_naive();

        let (contador, status) = match ContadorNotas::carregar_ou_padrao(Path::new(ARQUIVO_CONTADOR)) {
            Ok(contador) => (contador, None),
            Err(erro) => (
                ContadorNotas::default(),
                Some(Status::erro(format!(
                    "Não foi possível ler o contador de notas ({erro}). A numeração foi reiniciada em 1."
                ))),
            ),
        };
        let proximo_numero = contador.proximo_numero();

        Self {
            nota: NotaFiscal::nova(proximo_numero, hoje),
            data_texto: model::formatar_data(hoje),
            contador,
            proximo_numero,
            logo,
            status,
            senha_certificado: String::new(),
            confirmar_producao: false,
            resultado_fiscal: None,
            ultimo_documento: None,
            ultima_autorizacao: None,
            chave_consulta: String::new(),
            recibo_pendente: String::new(),
            inut_inicio: String::new(),
            inut_fim: String::new(),
            aviso_certificado: None,
        }
    }

    fn mostrar_cabecalho(&self, ui: &mut Ui) {
        Panel::top("cabecalho")
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(0x0D, 0x12, 0x1E))
                    .stroke(Stroke::new(1.0, theme::BORDA_SUAVE))
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;

                    match &self.logo {
                        Some(logo) => {
                            let tamanho = logo.tamanho;
                            ui.allocate_ui_with_layout(
                                tamanho + vec2(2.0, 2.0),
                                Layout::centered_and_justified(egui::Direction::TopDown),
                                |ui| {
                                    Frame::new()
                                        .fill(theme::PRETO_LOGO)
                                        .stroke(Stroke::new(1.0, theme::BORDA))
                                        .corner_radius(CornerRadius::same(16))
                                        .inner_margin(Margin::same(1))
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::Image::from_texture(&logo.textura)
                                                    .fit_to_exact_size(tamanho)
                                                    .corner_radius(CornerRadius::same(15)),
                                            );
                                        });
                                },
                            );
                        }
                        None => {
                            let (retangulo, _) =
                                ui.allocate_exact_size(vec2(80.0, 80.0), egui::Sense::hover());
                            ui.painter().rect_filled(retangulo, CornerRadius::same(18), theme::AZUL);
                            ui.painter().text(
                                retangulo.center(),
                                egui::Align2::CENTER_CENTER,
                                "OK",
                                egui::FontId::new(27.0, egui::FontFamily::Proportional),
                                Color32::WHITE,
                            );
                            ui.label(
                                RichText::new("Logo não encontrada em assets/logo.png • usando a identificação padrão")
                                    .size(10.5)
                                    .color(theme::TEXTO_SUAVE),
                            );
                        }
                    }

                    ui.label(RichText::new("Gerador de Notas Fiscais").size(23.0).strong());
                    ui.label(
                        RichText::new("Documento comercial em PDF • sem validade fiscal")
                            .size(12.5)
                            .color(theme::TEXTO_SUAVE),
                    );
                });
            });
    }

    fn mostrar_formulario(&mut self, ui: &mut Ui, acao: &mut Option<Acao>) {
        CentralPanel::no_frame()
            .frame(Frame::new().fill(theme::FUNDO))
            .show(ui, |ui| {
                conteudo_centralizado_com_altura(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("formulario_nota")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .show(ui, |ui| {
                            ui.add_space(12.0);

                            theme::cartao().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 6.0;
                                titulo_secao(
                                    ui,
                                    "Dados da nota",
                                    Some("Identificação, imposto e pagamento"),
                                );

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(18.0, 6.0);

                                    campo_fixo(ui, 130.0, "Número", |ui| {
                                        Frame::new()
                                            .fill(theme::CAMPO)
                                            .stroke(Stroke::new(1.0, theme::CAMPO_BORDA))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(10, 8))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Nº {:04}",
                                                        self.nota.numero
                                                    ))
                                                    .strong()
                                                    .color(theme::AZUL_GELO),
                                                );
                                            });
                                    });

                                    campo_fixo(ui, 120.0, "Série", |ui| {
                                        ui.add(
                                            TextEdit::singleline(&mut self.nota.serie)
                                                .hint_text("Ex.: 1")
                                                .desired_width(ui.available_width())
                                                .margin(Margin::symmetric(10, 8)),
                                        );
                                    });

                                    campo_fixo(ui, 150.0, "Data de emissão", |ui| {
                                        let resposta_data = ui.add(
                                            TextEdit::singleline(&mut self.data_texto)
                                                .hint_text("dd/mm/aaaa")
                                                .desired_width(ui.available_width())
                                                .margin(Margin::symmetric(10, 8)),
                                        );
                                        if resposta_data.changed() {
                                            if let Ok(data) = model::parse_data(&self.data_texto) {
                                                self.nota.data_emissao = data;
                                            }
                                        }
                                    });

                                    campo_fixo(ui, 150.0, "Alíquota do imposto", |ui| {
                                        let resposta_aliquota = ui.add(
                                            DragValue::new(&mut self.nota.aliquota_imposto)
                                                .range(0.0..=100.0)
                                                .speed(0.1)
                                                .suffix(" %")
                                                .custom_formatter(|valor, _| {
                                                    model::formatar_numero_br(valor, 2)
                                                })
                                                .custom_parser(model::parse_numero_br)
                                                .min_size(vec2(ui.available_width(), 36.0)),
                                        );
                                        if resposta_aliquota.changed() {
                                            self.nota.aliquota_imposto = model::arredondar_centavos(
                                                self.nota.aliquota_imposto,
                                            );
                                        }
                                    });
                                });

                                ui.add_space(4.0);
                                campo_pagamento(ui, &mut self.nota.codigo_barras_pagamento);
                            });

                            ui.add_space(12.0);

                            ui.columns(2, |colunas| {
                                cartao_empresa(
                                    &mut colunas[0],
                                    "Emitente",
                                    &mut self.nota.emitente,
                                );
                                cartao_empresa(
                                    &mut colunas[1],
                                    "Destinatário",
                                    &mut self.nota.destinatario,
                                );
                            });

                            ui.add_space(12.0);

                            theme::cartao().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 6.0;

                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Itens").size(16.0).strong());
                                    let quantidade = self.nota.itens.len();
                                    let rotulo = if quantidade == 1 {
                                        "1 item".to_string()
                                    } else {
                                        format!("{quantidade} itens")
                                    };
                                    ui.label(
                                        RichText::new(rotulo)
                                            .size(12.0)
                                            .color(theme::TEXTO_SUAVE),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if theme::botao_secundario_pequeno(ui, "Adicionar item")
                                            .clicked()
                                        {
                                            *acao = Some(Acao::AdicionarItem);
                                        }
                                    });
                                });

                                Frame::new()
                                    .inner_margin(Margin::symmetric(10, 2))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.x = ESPACO_COLUNAS;
                                        ui.horizontal(|ui| {
                                            let largura_desc = largura_descricao(ui);
                                            celula_cabecalho(ui, LARGURA_INDICE, "#", false);
                                            celula_cabecalho(
                                                ui,
                                                largura_desc,
                                                "Descrição",
                                                false,
                                            );
                                            celula_cabecalho(ui, LARGURA_QTD, "Qtd.", true);
                                            celula_cabecalho(
                                                ui,
                                                LARGURA_UNIT,
                                                "Valor unitário",
                                                true,
                                            );
                                            celula_cabecalho(ui, LARGURA_TOTAL, "Total", true);
                                            ui.add_space(LARGURA_REMOVER);
                                        });
                                    });

                                if self.nota.itens.is_empty() {
                                    Frame::new()
                                        .fill(theme::SUPERFICIE_LINHA)
                                        .stroke(Stroke::new(1.0, theme::BORDA_SUAVE))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::symmetric(16, 18))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.vertical_centered(|ui| {
                                                ui.label(
                                                    RichText::new("Nenhum item na nota")
                                                        .size(14.0)
                                                        .strong(),
                                                );
                                                ui.label(
                                                    RichText::new(
                                                        "Clique em \"Adicionar item\" para incluir produtos ou serviços.",
                                                    )
                                                    .size(12.5)
                                                    .color(theme::TEXTO_SUAVE),
                                                );
                                            });
                                        });
                                }

                                let mut remover = None;
                                for (indice, item) in self.nota.itens.iter_mut().enumerate() {
                                    Frame::new()
                                        .fill(theme::SUPERFICIE_LINHA)
                                        .stroke(Stroke::new(1.0, theme::BORDA_SUAVE))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.spacing_mut().item_spacing.x = ESPACO_COLUNAS;
                                            ui.horizontal(|ui| {
                                                let largura_desc = largura_descricao(ui);

                                                let (celula_indice, _) = ui.allocate_exact_size(
                                                    vec2(LARGURA_INDICE, 36.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().text(
                                                    celula_indice.left_center(),
                                                    egui::Align2::LEFT_CENTER,
                                                    format!("{:02}", indice + 1),
                                                    egui::FontId::new(
                                                        12.5,
                                                        egui::FontFamily::Proportional,
                                                    ),
                                                    theme::TEXTO_SUAVE,
                                                );

                                                ui.add(
                                                    TextEdit::singleline(&mut item.descricao)
                                                        .hint_text(
                                                            "Descrição do produto ou serviço",
                                                        )
                                                        .desired_width(largura_desc)
                                                        .margin(Margin::symmetric(10, 8)),
                                                );

                                                let resposta_qtd = ui.add(
                                                    DragValue::new(&mut item.quantidade)
                                                        .range(0.0..=99_999_999.0)
                                                        .speed(0.1)
                                                        .custom_formatter(|valor, _| {
                                                            model::formatar_quantidade(valor)
                                                        })
                                                        .custom_parser(model::parse_numero_br)
                                                        .min_size(vec2(LARGURA_QTD, 36.0)),
                                                );
                                                if resposta_qtd.changed() {
                                                    item.quantidade =
                                                        arredondar_quantidade(item.quantidade);
                                                }

                                                let resposta_unit = ui.add(
                                                    DragValue::new(&mut item.valor_unitario)
                                                        .range(0.0..=99_999_999.99)
                                                        .speed(0.1)
                                                        .prefix("R$ ")
                                                        .custom_formatter(|valor, _| {
                                                            model::formatar_numero_br(valor, 2)
                                                        })
                                                        .custom_parser(model::parse_numero_br)
                                                        .min_size(vec2(LARGURA_UNIT, 36.0)),
                                                );
                                                if resposta_unit.changed() {
                                                    item.valor_unitario = model::arredondar_centavos(
                                                        item.valor_unitario,
                                                    );
                                                }

                                                let (celula_total, _) = ui.allocate_exact_size(
                                                    vec2(LARGURA_TOTAL, 36.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().text(
                                                    celula_total.right_center(),
                                                    egui::Align2::RIGHT_CENTER,
                                                    model::formatar_moeda(item.total()),
                                                    egui::FontId::new(
                                                        14.0,
                                                        egui::FontFamily::Proportional,
                                                    ),
                                                    theme::TEXTO,
                                                );

                                                if theme::botao_perigo(ui, "Remover").clicked() {
                                                    remover = Some(indice);
                                                }
                                            });
                                        });
                                }
                                if let Some(indice) = remover {
                                    *acao = Some(Acao::RemoverItem(indice));
                                }
                            });

                            ui.add_space(12.0);

                            self.mostrar_painel_fiscal(ui, acao);

                            ui.add_space(16.0);
                        });
                });
            });
    }

    fn mostrar_painel_fiscal(&mut self, ui: &mut Ui, acao: &mut Option<Acao>) {
        theme::cartao().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            titulo_secao(
                ui,
                "Emissão fiscal (SEFAZ)",
                Some("NF-e 55 / NFC-e 65 • XML 4.00 assinado com certificado A1"),
            );

            let aliquota_nota = self.nota.aliquota_imposto;
            let cfg = &mut self.nota.fiscal;

            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Ambiente:").strong());
                ui.selectable_value(
                    &mut cfg.ambiente,
                    Ambiente::Homologacao,
                    "Homologação (testes)",
                );
                ui.selectable_value(
                    &mut cfg.ambiente,
                    Ambiente::Producao,
                    "Produção (valor fiscal)",
                );
                ui.separator();
                ui.label(RichText::new("Modelo:").strong());
                ui.selectable_value(&mut cfg.modelo, ModeloDocumento::Nfe, "NF-e (55)");
                ui.selectable_value(&mut cfg.modelo, ModeloDocumento::Nfce, "NFC-e (65)");
            });

            if cfg.ambiente == Ambiente::Homologacao {
                aviso_fiscal(
                    ui,
                    "AMBIENTE DE HOMOLOGAÇÃO — SEM VALOR FISCAL. Use apenas dados de teste.",
                    false,
                );
            } else {
                aviso_fiscal(
                    ui,
                    "AMBIENTE DE PRODUÇÃO — os documentos emitidos terão valor fiscal. Confirme com dados reais.",
                    true,
                );
                ui.checkbox(
                    &mut self.confirmar_producao,
                    "Confirmo que estou em PRODUÇÃO e assumo a emissão com validade fiscal",
                );
            }

            // ---------------- Emitente fiscal ----------------
            ui.separator();
            ui.label(RichText::new("Emitente fiscal").strong());
            let mut emitente_cpf = cfg.emitente.eh_cpf();
            ui.horizontal(|ui| {
                ui.selectable_value(&mut emitente_cpf, false, "Pessoa jurídica (CNPJ)");
                ui.selectable_value(&mut emitente_cpf, true, "Pessoa física (CPF)");
            });
            if emitente_cpf != cfg.emitente.eh_cpf() {
                cfg.emitente.definir_tipo(emitente_cpf);
            }
            if cfg.emitente.eh_cpf() {
                ui.label(
                    RichText::new(
                        "Emitente CPF (ex.: produtor rural): exige IE vinculada ao CPF, certificado e-CPF, série 920–969 e QR v2 na NFC-e. NFF (tpEmis=3) não é suportado.",
                    )
                    .size(11.5)
                    .color(theme::TEXTO_SUAVE),
                );
            }
            ui.columns(2, |cols| {
                let tipo_doc = cfg.emitente.tipo_documento();
                let dica_doc = if cfg.emitente.eh_cpf() {
                    "CPF com 11 dígitos (DV validado)"
                } else {
                    "CNPJ com 14 dígitos (DV validado)"
                };
                campo_texto(
                    &mut cols[0],
                    &format!("{tipo_doc} do emitente"),
                    cfg.emitente.documento_mut(),
                    dica_doc,
                );
                let dados = cfg.emitente.dados_mut();
                campo_texto(
                    &mut cols[0],
                    "Razão social / nome",
                    &mut dados.razao_social,
                    "Nome do emitente",
                );
                campo_texto(
                    &mut cols[1],
                    "Nome fantasia (opcional)",
                    &mut dados.nome_fantasia,
                    "Aparece no XML quando informado",
                );
                campo_texto(
                    &mut cols[0],
                    "Inscrição estadual (IE)",
                    &mut dados.inscricao_estadual,
                    "IE do emitente (obrigatória; PF: IE vinculada ao CPF)",
                );
                cols[1].label(caption("Regime tributário (CRT)"));
                egui::ComboBox::from_id_salt("regime_emitente")
                    .selected_text(dados.regime.rotulo())
                    .show_ui(&mut cols[1], |ui| {
                        for regime in [
                            RegimeTributario::SimplesNacional,
                            RegimeTributario::SimplesExcesso,
                            RegimeTributario::Normal,
                        ] {
                            ui.selectable_value(&mut dados.regime, regime, regime.rotulo());
                        }
                    });
                cols[1].add_space(2.0);
            });
            ui.columns(2, |cols| {
                let endereco = &mut cfg.emitente.dados_mut().endereco;
                campo_texto(
                    &mut cols[0],
                    "Logradouro",
                    &mut endereco.logradouro,
                    "Rua / avenida",
                );
                campo_texto(&mut cols[1], "Número", &mut endereco.numero, "Ex.: 100");
                campo_texto(
                    &mut cols[0],
                    "Complemento (opcional)",
                    &mut endereco.complemento,
                    "Sala, andar...",
                );
                campo_texto(&mut cols[1], "Bairro", &mut endereco.bairro, "Bairro");
                campo_texto(
                    &mut cols[0],
                    "Cidade",
                    &mut endereco.cidade,
                    "Município do emitente",
                );
                combo_uf(&mut cols[1], "UF do emitente", &mut endereco.uf);
                campo_texto(
                    &mut cols[0],
                    "Código IBGE do município",
                    &mut endereco.codigo_ibge,
                    "7 dígitos (ex.: 4106902)",
                );
                campo_texto(
                    &mut cols[1],
                    "CEP",
                    &mut endereco.cep,
                    "8 dígitos",
                );
                campo_texto(
                    &mut cols[0],
                    "Telefone (opcional)",
                    &mut endereco.telefone,
                    "DDD + número (10 ou 11 dígitos)",
                );
                campo_texto(
                    &mut cols[1],
                    "Inscrição municipal (opcional)",
                    &mut cfg.emitente.dados_mut().inscricao_municipal,
                    "Exige CNAE",
                );
            });

            // ---------------- Destinatário fiscal ----------------
            ui.separator();
            ui.label(RichText::new("Destinatário fiscal").strong());
            if cfg.modelo == ModeloDocumento::Nfe && cfg.destinatario.dados().endereco.is_none() {
                cfg.destinatario.dados_mut().endereco =
                    Some(crate::documento::EnderecoFiscal::default());
            }
            let tipo_atual: u8 = match &cfg.destinatario {
                Destinatario::Cnpj { .. } => 0,
                Destinatario::Cpf { .. } => 1,
                Destinatario::SemDocumento { .. } => 2,
            };
            let mut tipo = tipo_atual;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut tipo, 0, "CNPJ");
                ui.selectable_value(&mut tipo, 1, "CPF");
                ui.selectable_value(&mut tipo, 2, "Sem documento (só NFC-e)");
            });
            if tipo != tipo_atual {
                cfg.destinatario.definir_tipo(match tipo {
                    1 => "cpf",
                    2 => "sem_documento",
                    _ => "cnpj",
                });
            }
            if tipo == 2 {
                ui.label(
                    RichText::new(
                        "Sem documento: o grupo <dest> é omitido (apenas NFC-e, com a opção abaixo marcada e se a UF permitir).",
                    )
                    .size(11.5)
                    .color(theme::TEXTO_SUAVE),
                );
            }
            ui.columns(2, |cols| {
                if tipo != 2 {
                    let rotulo_doc = if tipo == 1 { "CPF do destinatário" } else { "CNPJ do destinatário" };
                    if let Some(documento) = cfg.destinatario.documento_mut() {
                        campo_texto(
                            &mut cols[0],
                            rotulo_doc,
                            documento,
                            "DV validado",
                        );
                    }
                } else {
                    cols[0].label(caption("Destinatário sem CPF/CNPJ"));
                    cols[0].label(
                        RichText::new("Consumidor final não identificado (NFC-e).")
                            .size(12.0)
                            .color(theme::TEXTO_SUAVE),
                    );
                }
                let dados = cfg.destinatario.dados_mut();
                campo_texto(
                    &mut cols[0],
                    "Nome / razão social do destinatário",
                    &mut dados.nome,
                    "Nome ou \"Consumidor final\"",
                );
                campo_texto(
                    &mut cols[1],
                    "E-mail (opcional)",
                    &mut dados.email,
                    "destinatario@exemplo.com.br",
                );
                if tipo == 0 {
                    campo_texto(
                        &mut cols[0],
                        "Inscrição estadual do destinatário",
                        &mut dados.inscricao_estadual,
                        "Obrigatória se contribuinte",
                    );
                    cols[1].label(caption("Indicador de IE do destinatário (indIEDest)"));
                    egui::ComboBox::from_id_salt("ind_ie_destinatario")
                        .selected_text(dados.indicador_ie.rotulo())
                        .show_ui(&mut cols[1], |ui| {
                            for indicador in [
                                IndicadorIeDestinatario::Contribuinte,
                                IndicadorIeDestinatario::Isento,
                                IndicadorIeDestinatario::NaoContribuinte,
                            ] {
                                ui.selectable_value(
                                    &mut dados.indicador_ie,
                                    indicador,
                                    indicador.rotulo(),
                                );
                            }
                        });
                    cols[1].add_space(2.0);
                } else if tipo == 1 {
                    cols[1].label(caption("Indicador de IE"));
                    cols[1].label(
                        RichText::new("CPF sempre usa indIEDest = 9 (não contribuinte).")
                            .size(12.0)
                            .color(theme::TEXTO_SUAVE),
                    );
                }
            });
            if tipo != 2 {
                match cfg.destinatario.dados_mut().endereco.as_mut() {
                    Some(endereco) => {
                        ui.columns(2, |cols| {
                            campo_texto(
                                &mut cols[0],
                                "Endereço do destinatário — logradouro",
                                &mut endereco.logradouro,
                                "Obrigatório na NF-e; ignorado na NFC-e",
                            );
                            campo_texto(&mut cols[1], "Número", &mut endereco.numero, "Ex.: 200");
                            campo_texto(&mut cols[0], "Bairro", &mut endereco.bairro, "Bairro");
                            campo_texto(
                                &mut cols[1],
                                "Cidade",
                                &mut endereco.cidade,
                                "Município do destinatário",
                            );
                            combo_uf(&mut cols[0], "UF do destinatário", &mut endereco.uf);
                            campo_texto(
                                &mut cols[0],
                                "Código IBGE do município",
                                &mut endereco.codigo_ibge,
                                "7 dígitos",
                            );
                            campo_texto(&mut cols[1], "CEP", &mut endereco.cep, "8 dígitos");
                        });
                    }
                    None => {
                        if cfg.modelo == ModeloDocumento::Nfce
                            && theme::botao_secundario_pequeno(
                                ui,
                                "Informar endereço do destinatário (opcional na NFC-e)",
                            )
                            .clicked()
                        {
                            cfg.destinatario.dados_mut().endereco =
                                Some(crate::documento::EnderecoFiscal::default());
                        }
                    }
                }
            }

            // ---------------- Parâmetros fiscais ----------------
            ui.separator();
            ui.label(RichText::new("Parâmetros fiscais").strong());
            ui.columns(2, |cols| {
                cols[0].label(caption("Série fiscal (CNPJ: 000–889 • CPF: 920–969)"));
                cols[0].add(
                    DragValue::new(&mut cfg.serie)
                        .range(0..=999)
                        .speed(1.0)
                        .min_size(vec2(cols[0].available_width(), 36.0)),
                );
                cols[0].add_space(2.0);
                campo_texto(
                    &mut cols[0],
                    "Natureza da operação",
                    &mut cfg.natureza_operacao,
                    "Ex.: VENDA DE MERCADORIA",
                );
                campo_texto(
                    &mut cols[1],
                    "CFOP",
                    &mut cfg.cfop,
                    "4 dígitos (ex.: 5102)",
                );
                campo_texto(&mut cols[1], "NCM", &mut cfg.ncm, "8 dígitos (ex.: 84715010)");
                campo_texto(
                    &mut cols[0],
                    "Unidade comercial",
                    &mut cfg.unidade_comercial,
                    "Ex.: UN, KG, CX",
                );
                campo_texto(
                    &mut cols[1],
                    "CSOSN (Simples) ou CST de ICMS (Regime Normal)",
                    &mut cfg.cst_icms,
                    "Vazio = 102 (Simples) / 00 (Normal). Ex.: 102, 00",
                );
                let mut propria = cfg.aliquota_icms.is_some();
                if cols[0]
                    .checkbox(&mut propria, "Alíquota de ICMS própria")
                    .changed()
                {
                    cfg.aliquota_icms = if propria {
                        Some(aliquota_nota)
                    } else {
                        None
                    };
                }
                match cfg.aliquota_icms.as_mut() {
                    Some(valor) => campo_aliquota(&mut cols[0], "Alíquota de ICMS", valor),
                    None => {
                        cols[0].label(
                            RichText::new(format!(
                                "Usando a alíquota da nota: {}",
                                model::formatar_percentual(aliquota_nota)
                            ))
                            .size(12.0)
                            .color(theme::TEXTO_SUAVE),
                        );
                    }
                }
                campo_texto(
                    &mut cols[1],
                    "CST de PIS",
                    &mut cfg.pis_cst,
                    "2 dígitos (padrão 07)",
                );
                campo_texto(
                    &mut cols[1],
                    "CST de COFINS",
                    &mut cfg.cofins_cst,
                    "2 dígitos (padrão 07)",
                );
                campo_texto(
                    &mut cols[0],
                    "Forma de pagamento (tPag)",
                    &mut cfg.forma_pagamento,
                    "01 dinheiro, 03 crédito, 04 débito, 17 Pix, 99 outros",
                );
            });

            // ---------------- NFC-e: CSC, QR e contingência ----------------
            if cfg.modelo == ModeloDocumento::Nfce {
                ui.separator();
                ui.label(RichText::new("NFC-e — QR Code e contingência").strong());
                ui.horizontal_wrapped(|ui| {
                    ui.label(caption("Versão do QR Code:"));
                    ui.selectable_value(&mut cfg.qr_code_versao, 200, "v2 (com CSC, padrão)");
                    ui.selectable_value(&mut cfg.qr_code_versao, 300, "v3 (online, sem CSC)");
                });
                ui.columns(2, |cols| {
                    campo_texto(
                        &mut cols[0],
                        "CSC — identificador (cIdToken)",
                        &mut cfg.csc_id,
                        "Ex.: 000001",
                    );
                    campo_texto(
                        &mut cols[1],
                        "CSC — token (cHashCSGO, não salvo no JSON)",
                        &mut cfg.csc_token,
                        "Informe o token a cada sessão (não é gravado no JSON)",
                    );
                });
                ui.checkbox(
                    &mut cfg.permitir_sem_documento,
                    "Permitir NFC-e sem CPF/CNPJ do destinatário (somente se a UF permitir)",
                );
                ui.checkbox(
                    &mut cfg.contingencia_offline,
                    "Contingência offline (tpEmis=9) — emita e transmita depois",
                );
                if cfg.contingencia_offline {
                    campo_texto(
                        ui,
                        "Justificativa da contingência (15 a 256 caracteres)",
                        &mut cfg.justificativa_contingencia,
                        "Ex.: SEFAZ indisponível no momento da venda",
                    );
                    if cfg.qr_code_versao == 300 {
                        ui.label(
                            RichText::new(
                                "QR Code v3 não é suportado em contingência offline; use a versão 2.",
                            )
                            .size(11.5)
                            .color(theme::VERMELHO),
                        );
                    }
                }
            }

            // ---------------- Layout PL_010 (IBS/CBS) ----------------
            ui.separator();
            ui.label(RichText::new("Layout e IBS/CBS (NT 2025.002 / PL_010)").strong());
            ui.checkbox(
                &mut cfg.usar_pl010,
                "Usar layout PL_010 (IBS/CBS vigente). Desmarque apenas se a UF aceitar o PL_009 legado",
            );
            if cfg.usar_pl010 {
                ui.columns(2, |cols| {
                    campo_texto(
                        &mut cols[0],
                        "CST de IBS/CBS (3 dígitos)",
                        &mut cfg.ibs_cbs_cst,
                        "Ex.: 000",
                    );
                    campo_texto(
                        &mut cols[1],
                        "cClassTrib (6 dígitos)",
                        &mut cfg.ibs_cbs_class_trib,
                        "Ex.: 000001",
                    );
                    campo_aliquota(&mut cols[0], "Alíquota IBS UF (%)", &mut cfg.aliquota_ibs_uf);
                    campo_aliquota(
                        &mut cols[1],
                        "Alíquota IBS Município (%)",
                        &mut cfg.aliquota_ibs_municipio,
                    );
                    campo_aliquota(&mut cols[0], "Alíquota CBS (%)", &mut cfg.aliquota_cbs);
                });
            }

            // ---------------- Certificado e senha ----------------
            ui.separator();
            ui.label(RichText::new("Certificado digital A1 e senha").strong());
            ui.columns(2, |cols| {
                cols[0].label(caption("Caminho do certificado (.pfx/.p12 — nunca versionar)"));
                cols[0].horizontal(|ui| {
                    let largura = (ui.available_width() - 108.0).max(120.0);
                    ui.add(
                        TextEdit::singleline(&mut cfg.certificado_caminho)
                            .hint_text("C:\\caminho\\certificado.pfx")
                            .desired_width(largura)
                            .margin(Margin::symmetric(10, 8)),
                    );
                    if theme::botao_secundario_pequeno(ui, "Escolher...").clicked() {
                        if let Some(caminho) = rfd::FileDialog::new()
                            .add_filter("Certificado A1", &["pfx", "p12"])
                            .pick_file()
                        {
                            cfg.certificado_caminho = caminho.display().to_string();
                        }
                    }
                });
                cols[0].add_space(2.0);
                campo_texto(
                    &mut cols[0],
                    "Variável de ambiente/.env com a senha (opcional)",
                    &mut cfg.certificado_senha_variavel,
                    "Vazio = OKAMIS_CERT_SENHA",
                );
                cols[1].label(caption("Senha do certificado (somente nesta sessão)"));
                cols[1].add(
                    TextEdit::singleline(&mut self.senha_certificado)
                        .password(true)
                        .hint_text("Prioridade: campo > variável de ambiente > .env")
                        .desired_width(cols[1].available_width())
                        .margin(Margin::symmetric(10, 8)),
                );
                cols[1].add_space(2.0);
            });
            ui.label(
                RichText::new(
                    "A senha nunca é gravada no JSON, no código, no XML ou em logs; o certificado e o token CSC não devem ir para o repositório.",
                )
                .size(11.5)
                .color(theme::TEXTO_SUAVE),
            );
            if let Some(aviso) = &self.aviso_certificado {
                aviso_fiscal(ui, aviso, false);
            }

            // ---------------- Inutilização ----------------
            ui.separator();
            ui.label(RichText::new("Inutilização de faixa de numeração").strong());
            ui.columns(2, |cols| {
                campo_texto(
                    &mut cols[0],
                    "Número inicial",
                    &mut self.inut_inicio,
                    "Ex.: 1",
                );
                campo_texto(
                    &mut cols[1],
                    "Número final",
                    &mut self.inut_fim,
                    "Ex.: 10",
                );
                campo_texto(
                    &mut cols[0],
                    "Justificativa (15 a 255 caracteres)",
                    &mut cfg.inutilizacao_justificativa,
                    "Motivo da inutilização",
                );
                let uf = cfg.emitente.dados().endereco.uf_normalizada();
                let serie = cfg.serie;
                let modelo = cfg.modelo;
                let ambiente_rotulo = cfg.ambiente.rotulo();
                cols[1].label(caption("Faixa / documento"));
                cols[1].label(
                    RichText::new(format!(
                        "UF {} • série {} • modelo {} • ambiente {}",
                        if uf.is_empty() { "-" } else { &uf },
                        serie,
                        modelo.codigo(),
                        ambiente_rotulo
                    ))
                    .size(12.0)
                    .color(theme::TEXTO_SUAVE),
                );
            });

            // ---------------- Ações ----------------
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                if theme::botao_primario(ui, "Emitir / gerar XML").clicked() {
                    *acao = Some(Acao::EmitirFiscal);
                }
                if theme::botao_secundario(ui, "Transmitir pendente").clicked() {
                    *acao = Some(Acao::TransmitirDocumento);
                }
                if theme::botao_secundario(ui, "Consultar recibo").clicked() {
                    *acao = Some(Acao::ConsultarRecibo);
                }
                if theme::botao_secundario(ui, "Consultar protocolo").clicked() {
                    *acao = Some(Acao::ConsultarProtocolo);
                }
                if theme::botao_secundario(ui, "Status SEFAZ").clicked() {
                    *acao = Some(Acao::ConsultarStatus);
                }
                if theme::botao_secundario(ui, "Gerar DANFE").clicked() {
                    *acao = Some(Acao::GerarDanfe);
                }
                if theme::botao_secundario(ui, "Salvar XML...").clicked() {
                    *acao = Some(Acao::SalvarXmlFiscal);
                }
                if theme::botao_perigo(ui, "Inutilizar faixa").clicked() {
                    *acao = Some(Acao::InutilizarFaixa);
                }
            });

            ui.columns(2, |cols| {
                campo_texto(
                    &mut cols[0],
                    "Chave de acesso para consulta (44 dígitos)",
                    &mut self.chave_consulta,
                    "Preenchida automaticamente ao emitir",
                );
                campo_texto(
                    &mut cols[1],
                    "Recibo pendente (nRec)",
                    &mut self.recibo_pendente,
                    "Preenchido quando a SEFAZ devolve lote assíncrono",
                );
            });

            if let Some(resultado) = &self.resultado_fiscal {
                desenhar_resultado_fiscal(ui, resultado);
            }
        });
    }

    fn mostrar_rodape(&self, ui: &mut Ui, acao: &mut Option<Acao>) {
        Panel::bottom("rodape")
            .frame(
                Frame::new()
                    .fill(theme::PAINEL)
                    .stroke(Stroke::new(1.0, theme::BORDA))
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ui, |ui| {
                conteudo_centralizado(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;

                    let subtotal = self.nota.subtotal();
                    let imposto = self.nota.imposto();
                    let total = self.nota.total();

                    ui.columns(3, |colunas| {
                        cartao_total(
                            &mut colunas[0],
                            "Subtotal",
                            model::formatar_moeda(subtotal),
                            false,
                        );
                        cartao_total(
                            &mut colunas[1],
                            &format!(
                                "Imposto ({})",
                                model::formatar_percentual(self.nota.aliquota_imposto)
                            ),
                            model::formatar_moeda(imposto),
                            false,
                        );
                        cartao_total(&mut colunas[2], "Total", model::formatar_moeda(total), true);
                    });

                    ui.add_space(2.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                        if theme::botao_primario(ui, "Gerar PDF").clicked() {
                            *acao = Some(Acao::GerarPdf);
                        }
                        if theme::botao_secundario(ui, "Salvar nota (JSON)").clicked() {
                            *acao = Some(Acao::SalvarJson);
                        }
                        if theme::botao_secundario(ui, "Carregar nota").clicked() {
                            *acao = Some(Acao::CarregarJson);
                        }
                        if theme::botao_secundario(ui, "Nova nota").clicked() {
                            *acao = Some(Acao::NovaNota);
                        }
                    });

                    if let Some(status) = &self.status {
                        let (fundo, borda, texto) = match status.tipo {
                            TipoStatus::Info => (
                                Color32::from_rgb(0x0E, 0x1D, 0x36),
                                theme::AZUL_CLARO,
                                theme::AZUL_GELO,
                            ),
                            TipoStatus::Sucesso => (
                                Color32::from_rgb(0x0C, 0x27, 0x1B),
                                Color32::from_rgb(0x22, 0xC5, 0x5E),
                                Color32::from_rgb(0xBB, 0xF7, 0xD0),
                            ),
                            TipoStatus::Erro => (
                                Color32::from_rgb(0x2B, 0x12, 0x17),
                                Color32::from_rgb(0xEF, 0x44, 0x44),
                                Color32::from_rgb(0xFE, 0xCA, 0xCA),
                            ),
                        };
                        Frame::new()
                            .fill(fundo)
                            .stroke(Stroke::new(1.0, borda))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    Label::new(
                                        RichText::new(&status.mensagem).size(13.0).color(texto),
                                    )
                                    .wrap(),
                                );
                            });
                    }
                });
            });
    }

    fn executar(&mut self, acao: Acao) {
        match acao {
            Acao::AdicionarItem => {
                self.nota.itens.push(Item::novo());
                self.status = None;
            }
            Acao::RemoverItem(indice) => {
                if indice < self.nota.itens.len() {
                    self.nota.itens.remove(indice);
                }
                self.status = None;
            }
            Acao::GerarPdf => self.gerar_pdf(),
            Acao::SalvarJson => self.salvar_json(),
            Acao::CarregarJson => self.carregar_json(),
            Acao::NovaNota => {
                let hoje = Local::now().date_naive();
                self.nota = NotaFiscal::nova(self.proximo_numero, hoje);
                self.data_texto = model::formatar_data(hoje);
                self.status = Some(Status::info(format!(
                    "Nova nota iniciada com o número {:04}.",
                    self.nota.numero
                )));
                self.ultimo_documento = None;
                self.ultima_autorizacao = None;
                self.resultado_fiscal = None;
                self.chave_consulta.clear();
                self.recibo_pendente.clear();
            }
            Acao::EmitirFiscal => self.emitir_fiscal(),
            Acao::TransmitirDocumento => self.transmitir_documento(),
            Acao::ConsultarRecibo => self.consultar_recibo(),
            Acao::ConsultarProtocolo => self.consultar_protocolo(),
            Acao::ConsultarStatus => self.consultar_status(),
            Acao::InutilizarFaixa => self.inutilizar_faixa(),
            Acao::GerarDanfe => self.gerar_danfe_fiscal(),
            Acao::SalvarXmlFiscal => self.salvar_xml_fiscal(),
        }
    }

    fn preparar_estado_fiscal(&mut self) -> Result<(), String> {
        let data = model::parse_data(&self.data_texto)?;
        self.nota.data_emissao = data;
        Ok(())
    }

    fn validar_confirmacao_producao(&self) -> Result<(), String> {
        if self.nota.fiscal.ambiente == Ambiente::Producao && !self.confirmar_producao {
            return Err(
                "Ambiente de PRODUÇÃO selecionado: marque a confirmação explícita antes de qualquer operação na SEFAZ."
                    .into(),
            );
        }
        Ok(())
    }

    /// Carrega o certificado A1 e cria o cliente SOAP mútuo. A senha é
    /// resolvida na ordem: campo da UI > variável de ambiente > `.env`.
    fn cliente_sefaz(&mut self) -> Result<(Certificado, ClienteSefaz), String> {
        self.validar_confirmacao_producao()?;
        let caminho_texto = self.nota.fiscal.certificado_caminho.trim().to_string();
        if caminho_texto.is_empty() {
            return Err(
                "Informe o caminho do certificado digital A1 (.pfx/.p12) em \"Certificado digital A1 e senha\"."
                    .into(),
            );
        }
        let senha = certificado::resolver_senha(
            Some(&self.senha_certificado),
            &self.nota.fiscal.certificado_senha_variavel,
            Path::new(".env"),
        )
        .map_err(|erro| erro.to_string())?;
        let certificado =
            Certificado::carregar(Path::new(&caminho_texto), &senha).map_err(|e| e.to_string())?;
        certificado
            .conferir_emitente(&self.nota.fiscal.emitente)
            .map_err(|e| e.to_string())?;
        let resumo = certificado.resumo();
        if resumo.dias_para_expirar <= certificado::DIAS_AVISO_VENCIMENTO {
            self.aviso_certificado = Some(format!(
                "Certificado válido até {} ({} dias restantes). Renove antes de emitir em produção.",
                resumo.valido_ate, resumo.dias_para_expirar
            ));
        } else {
            self.aviso_certificado = None;
        }
        let cliente = ClienteSefaz::novo(&certificado, &senha, Duration::from_secs(60))
            .map_err(|e| e.to_string())?;
        Ok((certificado, cliente))
    }

    fn definir_resultado(&mut self, tipo: TipoStatus, titulo: &str, linhas: Vec<String>) {
        self.resultado_fiscal = Some(ResultadoFiscal {
            tipo,
            titulo: titulo.to_string(),
            linhas,
        });
    }

    fn emitir_fiscal(&mut self) {
        self.resultado_fiscal = None;
        if let Err(erro) = self.preparar_estado_fiscal() {
            self.definir_resultado(TipoStatus::Erro, "Data de emissão inválida", vec![erro]);
            return;
        }
        if let Err(erro) = self.validar_confirmacao_producao() {
            self.definir_resultado(
                TipoStatus::Erro,
                "Confirmação de produção obrigatória",
                vec![erro],
            );
            return;
        }
        if let Err(erro) = self.nota.fiscal.validar_para(&self.nota) {
            self.definir_resultado(
                TipoStatus::Erro,
                "Configuração fiscal inválida",
                vec![erro.to_string()],
            );
            return;
        }
        let (certificado, cliente) = match self.cliente_sefaz() {
            Ok(par) => par,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Certificado ou ambiente inválido",
                    vec![erro],
                );
                return;
            }
        };
        let documento = match fiscal::preparar_documento(&self.nota, &certificado) {
            Ok(documento) => documento,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao gerar o XML fiscal",
                    vec![erro.to_string()],
                );
                return;
            }
        };
        let raiz = Path::new(PASTA_DOCUMENTOS_FISCAIS);
        let caminho_xml = match fiscal::persistir_assinado(raiz, &documento) {
            Ok(caminho) => caminho,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao gravar o XML assinado",
                    vec![erro.to_string()],
                );
                return;
            }
        };

        let mut linhas = vec![
            format!(
                "{} • ambiente {}",
                documento.modelo.rotulo(),
                documento.ambiente.rotulo()
            ),
            format!(
                "Chave de acesso: {}",
                fiscal::formatar_chave(&documento.chave_acesso)
            ),
            format!("XML assinado salvo em {}.", caminho_xml.display()),
        ];
        if let Some(qr) = &documento.qr_code_url {
            linhas.push(format!("QR Code / URL de consulta: {qr}"));
        }

        self.chave_consulta = documento.chave_acesso.clone();
        self.recibo_pendente.clear();
        self.ultima_autorizacao = None;
        self.ultimo_documento = Some(documento.clone());

        if self.nota.fiscal.contingencia_offline {
            linhas.push(
                "Contingência offline: documento gerado e salvo, AINDA NÃO enviado à SEFAZ. Use \"Transmitir pendente\" quando houver conexão."
                    .into(),
            );
            self.definir_resultado(
                TipoStatus::Info,
                "Documento em contingência offline (não transmitido)",
                linhas,
            );
            return;
        }

        let uf = self.nota.fiscal.emitente.dados().endereco.uf_normalizada();
        let ambiente = self.nota.fiscal.ambiente;
        let modelo = self.nota.fiscal.modelo.codigo();
        let lote = gerar_id_lote();
        match cliente.autorizar_xml(&uf, ambiente, modelo, &documento.xml_assinado, &lote) {
            Ok(resposta) => {
                let resultado = self.processar_autorizacao(resposta, linhas, raiz);
                self.resultado_fiscal = Some(resultado);
            }
            Err(erro) => {
                linhas.push(format!("Erro de comunicação: {erro}"));
                linhas.push(
                    "O XML assinado foi salvo localmente. Corrija o problema e use \"Transmitir pendente\"."
                        .into(),
                );
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha na comunicação com a SEFAZ",
                    linhas,
                );
            }
        }
    }

    fn processar_autorizacao(
        &mut self,
        resposta: fiscal_sefaz::response_parsers::AuthorizationResponse,
        mut linhas: Vec<String>,
        raiz: &Path,
    ) -> ResultadoFiscal {
        linhas.push(format!(
            "cStat {} — {}",
            resposta.status_code, resposta.status_message
        ));
        linhas.push(fiscal::explicar_cstat(&resposta.status_code));
        if let Some(protocolo) = &resposta.protocol_number {
            linhas.push(format!("Protocolo (nProt): {protocolo}"));
        }
        if let Some(data) = &resposta.authorized_at {
            linhas.push(format!("Data de recebimento/autorização: {data}"));
        }
        if let Some(recibo) = &resposta.receipt_number {
            self.recibo_pendente = recibo.clone();
            linhas.push(format!(
                "Recibo do lote (nRec): {recibo} — use \"Consultar recibo\"."
            ));
        }

        let protocolo_xml = resposta.protocol_xml.as_deref().unwrap_or("").trim();
        let protocolavel =
            fiscal::cstat_protocolavel(&resposta.status_code) && !protocolo_xml.is_empty();
        if protocolavel {
            if let Some(documento) = self.ultimo_documento.as_ref() {
                let chave = documento.chave_acesso.clone();
                let xml_assinado = documento.xml_assinado.clone();
                match fiscal::persistir_autorizado(raiz, &chave, &xml_assinado, protocolo_xml) {
                    Ok(Some(caminho)) => {
                        linhas.push(format!(
                            "XML autorizado (nfeProc) salvo em {}.",
                            caminho.display()
                        ));
                    }
                    Ok(None) => {}
                    Err(erro) => linhas.push(format!(
                        "Aviso: protocolo recebido, mas não foi possível gravar o nfeProc ({erro})."
                    )),
                }
                self.ultima_autorizacao = Some(DadosAutorizacao::novo(
                    resposta.protocol_number.clone().unwrap_or_default(),
                    resposta.status_code.clone(),
                    resposta.status_message.clone(),
                    resposta.authorized_at.clone().unwrap_or_default(),
                ));
                linhas.push(
                    "Use \"Gerar DANFE\" para imprimir o DANFE com o protocolo de autorização."
                        .into(),
                );
            }
        }

        if fiscal::cstat_autorizado(&resposta.status_code) {
            return ResultadoFiscal::sucesso("Documento autorizado pela SEFAZ", linhas);
        }
        if fiscal::cstat_denegado(&resposta.status_code) {
            return ResultadoFiscal::erro("Uso denegado — documento SEM validade fiscal", linhas);
        }
        if resposta.receipt_number.is_some()
            || matches!(resposta.status_code.as_str(), "103" | "105")
        {
            return ResultadoFiscal::info(
                "Lote recebido pela SEFAZ (aguardando processamento)",
                linhas,
            );
        }
        ResultadoFiscal::erro("Documento rejeitado ou não autorizado", linhas)
    }

    fn transmitir_documento(&mut self) {
        let Some(documento) = self.ultimo_documento.clone() else {
            self.definir_resultado(
                TipoStatus::Erro,
                "Nenhum documento pendente",
                vec!["Gere o XML em \"Emitir / gerar XML\" antes de transmitir.".into()],
            );
            return;
        };
        let (_certificado, cliente) = match self.cliente_sefaz() {
            Ok(par) => par,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Certificado ou ambiente inválido",
                    vec![erro],
                );
                return;
            }
        };
        let uf = self.nota.fiscal.emitente.dados().endereco.uf_normalizada();
        let ambiente = self.nota.fiscal.ambiente;
        let modelo = self.nota.fiscal.modelo.codigo();
        let raiz = Path::new(PASTA_DOCUMENTOS_FISCAIS);
        let mut linhas = vec![
            format!(
                "Chave de acesso: {}",
                fiscal::formatar_chave(&documento.chave_acesso)
            ),
            format!("XML assinado: {}", documento.xml_assinado.len()),
        ];
        linhas.pop();
        linhas.push(
            "Enviando o XML assinado já gerado para autorização síncrona (lote único).".into(),
        );
        self.recibo_pendente.clear();
        match cliente.autorizar_xml(
            &uf,
            ambiente,
            modelo,
            &documento.xml_assinado,
            &gerar_id_lote(),
        ) {
            Ok(resposta) => {
                let resultado = self.processar_autorizacao(resposta, linhas, raiz);
                self.resultado_fiscal = Some(resultado);
            }
            Err(erro) => {
                linhas.push(format!("Erro de comunicação: {erro}"));
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha na comunicação com a SEFAZ",
                    linhas,
                );
            }
        }
    }

    fn xml_assinado_para(&self, chave: &str) -> Option<String> {
        if let Some(documento) = &self.ultimo_documento {
            if documento.chave_acesso == chave {
                return Some(documento.xml_assinado.clone());
            }
        }
        let caminho = Path::new(PASTA_DOCUMENTOS_FISCAIS).join(format!("{chave}-nfe.xml"));
        fs::read_to_string(caminho).ok()
    }

    fn consultar_recibo(&mut self) {
        let recibo = self.recibo_pendente.trim().to_string();
        if recibo.is_empty() {
            self.definir_resultado(
                TipoStatus::Erro,
                "Recibo vazio",
                vec![
                    "Informe o nRec retornado pela SEFAZ no campo \"Recibo pendente (nRec)\"."
                        .into(),
                ],
            );
            return;
        }
        let (_certificado, cliente) = match self.cliente_sefaz() {
            Ok(par) => par,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Certificado ou ambiente inválido",
                    vec![erro],
                );
                return;
            }
        };
        let uf = self.nota.fiscal.emitente.dados().endereco.uf_normalizada();
        let ambiente = self.nota.fiscal.ambiente;
        let modelo = self.nota.fiscal.modelo.codigo();
        let raiz = Path::new(PASTA_DOCUMENTOS_FISCAIS);
        match cliente.consultar_recibo_com_protocolos(&uf, ambiente, modelo, &recibo) {
            Ok((resposta, protocolos)) => {
                let mut linhas = vec![format!(
                    "Recibo {} — cStat {} — {}",
                    resposta.n_rec, resposta.c_stat, resposta.x_motivo
                )];
                let mut autorizado = false;
                let mut tem_protocolo = false;
                let mut denegado = false;
                for protocolo in &resposta.protocols {
                    linhas.push(format!(
                        "Chave {} • cStat {} — {} • nProt {} • {}",
                        fiscal::formatar_chave(&protocolo.ch_nfe),
                        protocolo.c_stat,
                        protocolo.x_motivo,
                        protocolo.n_prot.clone().unwrap_or_else(|| "-".into()),
                        protocolo.dh_recbto.clone().unwrap_or_default()
                    ));
                    linhas.push(fiscal::explicar_cstat(&protocolo.c_stat));
                    if fiscal::cstat_autorizado(&protocolo.c_stat) {
                        autorizado = true;
                    }
                    if fiscal::cstat_denegado(&protocolo.c_stat) {
                        denegado = true;
                    }
                    if fiscal::cstat_protocolavel(&protocolo.c_stat) {
                        tem_protocolo = true;
                        if let Some(xml_protocolo) = protocolos
                            .iter()
                            .find(|bloco| bloco.contains(&protocolo.ch_nfe))
                        {
                            match self.xml_assinado_para(&protocolo.ch_nfe) {
                                Some(xml_assinado) => {
                                    match fiscal::persistir_autorizado(
                                        raiz,
                                        &protocolo.ch_nfe,
                                        &xml_assinado,
                                        xml_protocolo,
                                    ) {
                                        Ok(Some(caminho)) => linhas.push(format!(
                                            "XML autorizado (nfeProc) salvo em {}.",
                                            caminho.display()
                                        )),
                                        Ok(None) => {}
                                        Err(erro) => linhas.push(format!(
                                            "Aviso: falha ao gravar nfeProc ({erro})."
                                        )),
                                    }
                                }
                                None => linhas.push(
                                    "XML assinado local não encontrado para anexar o protocolo; salve o XML gerado antes de consultar."
                                        .into(),
                                ),
                            }
                        }
                        if self
                            .ultimo_documento
                            .as_ref()
                            .map(|doc| doc.chave_acesso.as_str())
                            == Some(protocolo.ch_nfe.as_str())
                        {
                            self.ultima_autorizacao = Some(DadosAutorizacao::novo(
                                protocolo.n_prot.clone().unwrap_or_default(),
                                protocolo.c_stat.clone(),
                                protocolo.x_motivo.clone(),
                                protocolo.dh_recbto.clone().unwrap_or_default(),
                            ));
                        }
                    }
                }
                if tem_protocolo {
                    self.recibo_pendente.clear();
                }
                let (tipo, titulo) = if autorizado {
                    (TipoStatus::Sucesso, "Documento autorizado pela SEFAZ")
                } else if denegado {
                    (
                        TipoStatus::Erro,
                        "Uso denegado — documento SEM validade fiscal",
                    )
                } else if tem_protocolo {
                    (TipoStatus::Erro, "Documento rejeitado ou não autorizado")
                } else {
                    (TipoStatus::Info, "Lote ainda em processamento")
                };
                self.definir_resultado(tipo, titulo, linhas);
            }
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao consultar o recibo",
                    vec![erro.to_string()],
                );
            }
        }
    }

    fn consultar_protocolo(&mut self) {
        let chave: String = self
            .chave_consulta
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        if chave.len() != 44 {
            self.definir_resultado(
                TipoStatus::Erro,
                "Chave de acesso inválida",
                vec!["Informe a chave de acesso com 44 dígitos.".into()],
            );
            return;
        }
        let (_certificado, cliente) = match self.cliente_sefaz() {
            Ok(par) => par,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Certificado ou ambiente inválido",
                    vec![erro],
                );
                return;
            }
        };
        let uf = self.nota.fiscal.emitente.dados().endereco.uf_normalizada();
        let ambiente = self.nota.fiscal.ambiente;
        let modelo = self.nota.fiscal.modelo.codigo();
        let raiz = Path::new(PASTA_DOCUMENTOS_FISCAIS);
        match cliente.consultar_protocolo(&uf, ambiente, modelo, &chave) {
            Ok(resposta) => {
                let mut linhas = vec![
                    format!("Chave: {}", fiscal::formatar_chave(&chave)),
                    format!("cStat {} — {}", resposta.c_stat, resposta.x_motivo),
                    fiscal::explicar_cstat(&resposta.c_stat),
                ];
                if !resposta.event_xmls.is_empty() {
                    linhas.push(format!(
                        "Eventos encontrados: {}",
                        resposta.event_xmls.len()
                    ));
                }
                if let Some(protocolo_xml) = &resposta.protocol_xml {
                    if fiscal::cstat_protocolavel(&resposta.c_stat) {
                        match self.xml_assinado_para(&chave) {
                            Some(xml_assinado) => {
                                match fiscal::persistir_autorizado(
                                    raiz,
                                    &chave,
                                    &xml_assinado,
                                    protocolo_xml,
                                ) {
                                    Ok(Some(caminho)) => linhas.push(format!(
                                        "XML autorizado (nfeProc) salvo em {}.",
                                        caminho.display()
                                    )),
                                    Ok(None) => {}
                                    Err(erro) => {
                                        linhas.push(format!("Aviso: falha ao gravar nfeProc ({erro})."))
                                    }
                                }
                            }
                            None => linhas.push(
                                "XML assinado local não encontrado em documentos_fiscais/; o protocolo foi apenas consultado."
                                    .into(),
                            ),
                        }
                        let n_prot = crate::sefaz::extrair_valor_tag(protocolo_xml, "nProt")
                            .unwrap_or_default();
                        let dh_recbto = crate::sefaz::extrair_valor_tag(protocolo_xml, "dhRecbto")
                            .unwrap_or_default();
                        if n_prot.chars().all(|c| c.is_ascii_digit()) && !n_prot.is_empty() {
                            linhas.push(format!("Protocolo (nProt): {n_prot}"));
                        }
                        if !dh_recbto.is_empty() {
                            linhas.push(format!("Data de recebimento: {dh_recbto}"));
                        }
                        if self
                            .ultimo_documento
                            .as_ref()
                            .map(|doc| doc.chave_acesso.as_str())
                            == Some(chave.as_str())
                        {
                            let protocolo = if n_prot.chars().all(|c| c.is_ascii_digit()) {
                                n_prot
                            } else {
                                String::new()
                            };
                            self.ultima_autorizacao = Some(DadosAutorizacao::novo(
                                protocolo,
                                resposta.c_stat.clone(),
                                resposta.x_motivo.clone(),
                                dh_recbto,
                            ));
                        }
                    }
                }
                let (tipo, titulo) = if fiscal::cstat_autorizado(&resposta.c_stat) {
                    (TipoStatus::Sucesso, "Documento autorizado pela SEFAZ")
                } else if fiscal::cstat_denegado(&resposta.c_stat) {
                    (
                        TipoStatus::Erro,
                        "Uso denegado — documento SEM validade fiscal",
                    )
                } else {
                    (TipoStatus::Info, "Situação do documento na SEFAZ")
                };
                self.definir_resultado(tipo, titulo, linhas);
            }
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao consultar o protocolo",
                    vec![erro.to_string()],
                );
            }
        }
    }

    fn consultar_status(&mut self) {
        let (_certificado, cliente) = match self.cliente_sefaz() {
            Ok(par) => par,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Certificado ou ambiente inválido",
                    vec![erro],
                );
                return;
            }
        };
        let uf = self.nota.fiscal.emitente.dados().endereco.uf_normalizada();
        let ambiente = self.nota.fiscal.ambiente;
        let modelo = self.nota.fiscal.modelo.codigo();
        match cliente.consultar_status(&uf, ambiente, modelo) {
            Ok(resposta) => {
                let mut linhas = vec![
                    format!("UF {} • {} • modelo {}", uf, ambiente.rotulo(), modelo),
                    format!(
                        "cStat {} — {}",
                        resposta.status_code, resposta.status_message
                    ),
                    fiscal::explicar_cstat(&resposta.status_code),
                ];
                if let Some(tempo) = &resposta.average_time {
                    linhas.push(format!("Tempo médio de resposta (tMed): {tempo} s"));
                }
                let (tipo, titulo) = if resposta.status_code.trim() == "107" {
                    (TipoStatus::Sucesso, "Serviço da SEFAZ em operação")
                } else {
                    (TipoStatus::Info, "Status do serviço da SEFAZ")
                };
                self.definir_resultado(tipo, titulo, linhas);
            }
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao consultar o status da SEFAZ",
                    vec![erro.to_string()],
                );
            }
        }
    }

    fn inutilizar_faixa(&mut self) {
        let inicio: u32 = match self.inut_inicio.trim().replace(['.', ' '], "").parse() {
            Ok(valor) => valor,
            Err(_) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Faixa inválida",
                    vec!["Informe o número inicial da faixa (inteiro maior que zero).".into()],
                );
                return;
            }
        };
        let fim: u32 = match self.inut_fim.trim().replace(['.', ' '], "").parse() {
            Ok(valor) => valor,
            Err(_) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Faixa inválida",
                    vec![
                        "Informe o número final da faixa (inteiro maior ou igual ao inicial)."
                            .into(),
                    ],
                );
                return;
            }
        };
        let (certificado, cliente) = match self.cliente_sefaz() {
            Ok(par) => par,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Certificado ou ambiente inválido",
                    vec![erro],
                );
                return;
            }
        };
        let uf = self.nota.fiscal.emitente.dados().endereco.uf_normalizada();
        let ambiente = self.nota.fiscal.ambiente;
        let modelo = self.nota.fiscal.modelo.codigo();
        let documento = self.nota.fiscal.emitente.documento();
        let serie = self.nota.fiscal.serie;
        let justificativa = self.nota.fiscal.inutilizacao_justificativa.clone();
        let xml = match crate::sefaz::montar_inutilizacao_assinada(
            &uf,
            ambiente,
            modelo,
            &documento,
            serie,
            inicio,
            fim,
            &justificativa,
            &certificado,
        ) {
            Ok(xml) => xml,
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao montar/assinar a inutilização",
                    vec![erro.to_string()],
                );
                return;
            }
        };
        match cliente.enviar_inutilizacao_bruto(&uf, ambiente, modelo, &xml) {
            Ok((resposta, retorno_xml)) => {
                let mut linhas = vec![
                    format!(
                        "Faixa {}-{} • série {} • modelo {} • {}",
                        inicio,
                        fim,
                        serie,
                        modelo,
                        ambiente.rotulo()
                    ),
                    format!("cStat {} — {}", resposta.c_stat, resposta.x_motivo),
                    fiscal::explicar_cstat(&resposta.c_stat),
                ];
                if let Some(protocolo) = &resposta.n_prot {
                    linhas.push(format!("Protocolo (nProt): {protocolo}"));
                }
                let autorizada =
                    matches!(resposta.c_stat.as_str(), "102" | "103") && resposta.n_prot.is_some();
                if autorizada {
                    let nome = format!("inut-{}-{}-{}-{}", documento, modelo, serie, inicio);
                    match fiscal::persistir_inutilizacao(
                        Path::new(PASTA_DOCUMENTOS_FISCAIS),
                        &nome,
                        &xml,
                        &retorno_xml,
                    ) {
                        Ok(caminho) => linhas.push(format!(
                            "XML da inutilização (ProcInutNFe) salvo em {}.",
                            caminho.display()
                        )),
                        Err(erro) => {
                            linhas.push(format!("Aviso: falha ao gravar ProcInutNFe ({erro})."))
                        }
                    }
                }
                let (tipo, titulo) = if autorizada {
                    (TipoStatus::Sucesso, "Inutilização homologada pela SEFAZ")
                } else {
                    (TipoStatus::Erro, "Inutilização não homologada")
                };
                self.definir_resultado(tipo, titulo, linhas);
            }
            Err(erro) => {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao enviar a inutilização",
                    vec![erro.to_string()],
                );
            }
        }
    }

    fn gerar_danfe_fiscal(&mut self) {
        let Some(documento) = self.ultimo_documento.as_ref() else {
            self.definir_resultado(
                TipoStatus::Erro,
                "Nenhum documento fiscal gerado",
                vec!["Use \"Emitir / gerar XML\" (ou \"Transmitir pendente\") antes de gerar o DANFE.".into()],
            );
            return;
        };
        let logo = fs::read(ARQUIVO_LOGO).ok();
        let gerado = match danfe::gerar_danfe(
            &self.nota,
            documento,
            self.ultima_autorizacao.as_ref(),
            logo.as_deref(),
        ) {
            Ok(gerado) => gerado,
            Err(erro) => {
                self.definir_resultado(TipoStatus::Erro, "Falha ao gerar o DANFE", vec![erro]);
                return;
            }
        };
        let caminho =
            Path::new(PASTA_DOCUMENTOS_FISCAIS).join(danfe::caminho_danfe(&documento.chave_acesso));
        if let Some(pai) = caminho.parent() {
            if let Err(erro) = fs::create_dir_all(pai) {
                self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao criar a pasta de documentos fiscais",
                    vec![format!("{}: {erro}", pai.display())],
                );
                return;
            }
        }
        if let Err(erro) = fs::write(&caminho, &gerado.bytes) {
            self.definir_resultado(
                TipoStatus::Erro,
                "Falha ao gravar o DANFE",
                vec![format!("{}: {erro}", caminho.display())],
            );
            return;
        }
        let situacao = match &self.ultima_autorizacao {
            Some(dados) if fiscal::cstat_autorizado(&dados.cstat) => {
                format!("protocolo {} (cStat {})", dados.protocolo, dados.cstat)
            }
            Some(dados) => format!("SEM validade fiscal (cStat {})", dados.cstat),
            None => "sem protocolo de autorização".to_string(),
        };
        self.definir_resultado(
            TipoStatus::Sucesso,
            "DANFE gerado",
            vec![
                format!(
                    "Arquivo: {} ({} página(s)).",
                    caminho.display(),
                    gerado.paginas
                ),
                format!("Situação: {situacao}."),
            ],
        );
    }

    fn salvar_xml_fiscal(&mut self) {
        let Some(documento) = self.ultimo_documento.clone() else {
            self.definir_resultado(
                TipoStatus::Erro,
                "Nenhum XML fiscal gerado",
                vec!["Use \"Emitir / gerar XML\" antes de salvar o XML.".into()],
            );
            return;
        };
        let proc = Path::new(PASTA_DOCUMENTOS_FISCAIS)
            .join(format!("{}-procNFe.xml", documento.chave_acesso));
        let (conteudo, nome_sugerido) = if let Ok(processado) = fs::read_to_string(&proc) {
            (
                processado,
                format!("{}-procNFe.xml", documento.chave_acesso),
            )
        } else {
            (
                documento.xml_assinado.clone(),
                format!("{}-nfe.xml", documento.chave_acesso),
            )
        };
        let mut dialogo = rfd::FileDialog::new()
            .add_filter("XML fiscal", &["xml"])
            .set_file_name(&nome_sugerido);
        if let Ok(diretorio) = std::env::current_dir() {
            dialogo = dialogo.set_directory(diretorio);
        }
        if let Some(mut caminho) = dialogo.save_file() {
            if caminho.extension().is_none() {
                caminho.set_extension("xml");
            }
            match fs::write(&caminho, conteudo) {
                Ok(()) => self.definir_resultado(
                    TipoStatus::Sucesso,
                    "XML fiscal salvo",
                    vec![format!("Arquivo: {}", caminho.display())],
                ),
                Err(erro) => self.definir_resultado(
                    TipoStatus::Erro,
                    "Falha ao salvar o XML fiscal",
                    vec![format!("{}: {erro}", caminho.display())],
                ),
            }
        }
    }

    fn gerar_pdf(&mut self) {
        match model::parse_data(&self.data_texto) {
            Ok(data) => self.nota.data_emissao = data,
            Err(erro) => {
                self.status = Some(Status::erro(erro));
                return;
            }
        }

        if let Err(erro) = self.nota.validar() {
            self.status = Some(Status::erro(erro));
            return;
        }

        let logo = fs::read(ARQUIVO_LOGO).ok();
        let logo_disponivel = logo.is_some();

        let gerado = match pdf::gerar_pdf(&self.nota, logo.as_deref()) {
            Ok(gerado) => gerado,
            Err(erro) => {
                self.status = Some(Status::erro(erro));
                return;
            }
        };

        let caminho = pdf::caminho_pdf(self.nota.numero);
        if let Err(erro) = fs::write(&caminho, &gerado.bytes) {
            self.status = Some(Status::erro(format!(
                "Não foi possível gravar {}: {erro}.",
                caminho.display()
            )));
            return;
        }

        self.contador.registrar(self.nota.numero);
        self.proximo_numero = self.proximo_numero.max(self.nota.numero.saturating_add(1));

        let mut mensagem = format!(
            "PDF gerado com sucesso: {} ({} {}).",
            caminho.display(),
            gerado.paginas,
            if gerado.paginas == 1 {
                "página"
            } else {
                "páginas"
            }
        );

        if !gerado.logo_embutida {
            mensagem.push_str(if logo_disponivel {
                " A logo em assets/logo.png não pôde ser lida; o PDF usou a identificação padrão."
            } else {
                " A logo não foi encontrada em assets/logo.png; o PDF usou a identificação padrão."
            });
        }

        match self.contador.salvar(Path::new(ARQUIVO_CONTADOR)) {
            Ok(()) => self.status = Some(Status::sucesso(mensagem)),
            Err(erro) => {
                mensagem.push_str(&format!(
                    " Atenção: o PDF foi salvo, mas o contador não foi atualizado ({erro})."
                ));
                self.status = Some(Status::info(mensagem));
            }
        }
    }

    fn salvar_json(&mut self) {
        if let Ok(data) = model::parse_data(&self.data_texto) {
            self.nota.data_emissao = data;
        }

        let nome = format!("nota_{}.json", self.nota.numero);
        let mut dialogo = rfd::FileDialog::new()
            .add_filter("Nota fiscal (JSON)", &["json"])
            .set_file_name(&nome);
        if let Ok(diretorio) = std::env::current_dir() {
            dialogo = dialogo.set_directory(diretorio);
        }

        if let Some(mut caminho) = dialogo.save_file() {
            if caminho.extension().is_none() {
                caminho.set_extension("json");
            }
            match self.nota.salvar_json(&caminho) {
                Ok(()) => {
                    self.status = Some(Status::sucesso(format!(
                        "Nota salva em {}.",
                        caminho.display()
                    )))
                }
                Err(erro) => self.status = Some(Status::erro(erro)),
            }
        }
    }

    fn carregar_json(&mut self) {
        let mut dialogo = rfd::FileDialog::new().add_filter("Nota fiscal (JSON)", &["json"]);
        if let Ok(diretorio) = std::env::current_dir() {
            dialogo = dialogo.set_directory(diretorio);
        }

        if let Some(caminho) = dialogo.pick_file() {
            match NotaFiscal::carregar_json(&caminho) {
                Ok(nota) => {
                    self.proximo_numero = self.proximo_numero.max(nota.numero.saturating_add(1));
                    self.data_texto = model::formatar_data(nota.data_emissao);
                    self.nota = nota;
                    self.status = Some(Status::sucesso(format!(
                        "Nota Nº {:04} carregada de {}.",
                        self.nota.numero,
                        caminho.display()
                    )));
                }
                Err(erro) => self.status = Some(Status::erro(erro)),
            }
        }
    }
}

impl eframe::App for AppNotas {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let mut acao = None;

        self.mostrar_cabecalho(ui);
        self.mostrar_rodape(ui, &mut acao);
        self.mostrar_formulario(ui, &mut acao);

        if let Some(acao) = acao {
            self.executar(acao);
            ui.ctx().request_repaint();
        }
    }
}

// ---------------------------------------------------------------------------
// Componentes visuais
// ---------------------------------------------------------------------------

fn carregar_logo(ctx: &egui::Context) -> Option<LogoInterface> {
    let bytes = fs::read(ARQUIVO_LOGO).ok()?;
    let imagem = image::load_from_memory(&bytes).ok()?;
    let miniatura = imagem.thumbnail(512, 512).to_rgba8();
    let (largura, altura) = miniatura.dimensions();
    let colorida = egui::ColorImage::from_rgba_unmultiplied(
        [largura as usize, altura as usize],
        miniatura.as_raw(),
    );
    let textura = ctx.load_texture("logo_okamis", colorida, egui::TextureOptions::LINEAR);

    let altura_exibida = 78.0_f32;
    let proporcao = largura as f32 / altura.max(1) as f32;
    let largura_exibida = (altura_exibida * proporcao).clamp(32.0, 140.0);
    let tamanho = vec2(largura_exibida, altura_exibida);

    Some(LogoInterface { textura, tamanho })
}

fn conteudo_centralizado(ui: &mut Ui, adicionar: impl FnOnce(&mut Ui)) {
    let disponivel = ui.available_width();
    let largura = disponivel.min(LARGURA_MAX_CONTEUDO);
    let margem = ((disponivel - largura) / 2.0).max(0.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(margem);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(largura);
            adicionar(ui);
        });
    });
}

fn conteudo_centralizado_com_altura(ui: &mut Ui, adicionar: impl FnOnce(&mut Ui)) {
    let disponivel = ui.available_width();
    let largura = disponivel.min(LARGURA_MAX_CONTEUDO);
    let margem = ((disponivel - largura) / 2.0).max(0.0);
    let altura = ui.available_height();

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(margem);
        ui.allocate_ui_with_layout(vec2(largura, altura), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            adicionar(ui);
        });
    });
}

fn caption(texto: &str) -> RichText {
    RichText::new(texto).size(12.0).color(theme::TEXTO_SUAVE)
}

fn titulo_secao(ui: &mut Ui, titulo: &str, descricao: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(titulo).size(16.0).strong());
        if let Some(descricao) = descricao {
            ui.label(
                RichText::new(descricao)
                    .size(12.0)
                    .color(theme::TEXTO_SUAVE),
            );
        }
    });
}

fn campo_fixo(ui: &mut Ui, largura: f32, rotulo: &str, adicionar: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.set_width(largura);
        ui.label(caption(rotulo));
        adicionar(ui);
    });
}

fn campo_texto(ui: &mut Ui, rotulo: &str, valor: &mut String, dica: &str) {
    ui.label(caption(rotulo));
    let largura = ui.available_width();
    ui.add(
        TextEdit::singleline(valor)
            .hint_text(dica)
            .desired_width(largura)
            .margin(Margin::symmetric(10, 8)),
    );
    ui.add_space(2.0);
}

fn cartao_empresa(ui: &mut Ui, titulo: &str, empresa: &mut Empresa) {
    theme::cartao().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        titulo_secao(ui, titulo, None);
        ui.add_space(2.0);
        campo_texto(
            ui,
            "Razão social",
            &mut empresa.razao_social,
            "Nome ou razão social",
        );
        campo_texto(ui, "CNPJ", &mut empresa.cnpj, "00.000.000/0000-00");
        campo_texto(
            ui,
            "Endereço",
            &mut empresa.endereco,
            "Rua, número, bairro, cidade/UF, CEP",
        );
    });
}

fn cartao_total(ui: &mut Ui, rotulo: &str, valor: String, destaque: bool) {
    let (fundo, borda) = if destaque {
        (theme::AZUL, theme::AZUL_CLARO)
    } else {
        (theme::CAMPO, theme::BORDA)
    };
    Frame::new()
        .fill(fundo)
        .stroke(Stroke::new(1.0, borda))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(rotulo).size(11.5).color(if destaque {
                theme::AZUL_GELO
            } else {
                theme::TEXTO_SUAVE
            }));
            ui.label(
                RichText::new(valor)
                    .size(if destaque { 20.0 } else { 17.0 })
                    .strong()
                    .color(if destaque {
                        Color32::WHITE
                    } else {
                        theme::TEXTO
                    }),
            );
        });
}

fn campo_pagamento(ui: &mut Ui, codigo: &mut String) {
    ui.label(caption("Código de barras para pagamento (boleto)"));
    ui.add(
        TextEdit::singleline(codigo)
            .hint_text("Linha digitável (47 dígitos) ou código de barras (44 dígitos)")
            .desired_width(ui.available_width())
            .margin(Margin::symmetric(10, 8)),
    );

    let digitado = codigo.trim();
    if digitado.is_empty() {
        ui.label(
            RichText::new("Opcional. Cole o código do boleto; ele é validado e impresso no PDF.")
                .size(12.0)
                .color(theme::TEXTO_SUAVE),
        );
        return;
    }

    match boleto::interpretar(digitado) {
        Ok(codigo) => {
            let valor = if codigo.valor == 0.0 {
                "valor aberto".to_string()
            } else {
                format!("valor {}", model::formatar_moeda(codigo.valor))
            };
            ui.label(
                RichText::new(format!(
                    "Boleto válido • Banco {} • {}",
                    codigo.banco, valor
                ))
                .size(12.5)
                .strong()
                .color(Color32::from_rgb(0x86, 0xEF, 0xAC)),
            );
            previa_boleto(ui, &codigo);
        }
        Err(erro) => {
            ui.label(RichText::new(erro).size(12.0).color(theme::VERMELHO));
        }
    }
}

fn previa_boleto(ui: &mut Ui, codigo: &CodigoPagamento) {
    let Some(modulos) = boleto::modulos_itf(&codigo.codigo_barras) else {
        return;
    };

    Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let largura_disponivel = ui.available_width();
            let (retangulo, _) =
                ui.allocate_exact_size(vec2(largura_disponivel, 56.0), egui::Sense::hover());

            let largura_barras = (largura_disponivel - 28.0).min(560.0);
            let largura_modulo = largura_barras / modulos.len() as f32;
            let x_inicio = retangulo.center().x - largura_barras / 2.0;
            let y_topo = retangulo.top() + 3.0;
            let altura = retangulo.height() - 6.0;
            let tinta = Color32::from_rgb(0x05, 0x07, 0x0C);

            let mut indice = 0usize;
            while indice < modulos.len() {
                if modulos[indice] {
                    let inicio = indice;
                    while indice < modulos.len() && modulos[indice] {
                        indice += 1;
                    }
                    let x = x_inicio + inicio as f32 * largura_modulo;
                    let largura = (indice - inicio) as f32 * largura_modulo;
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            egui::pos2(x, y_topo),
                            vec2(largura + 0.25, altura),
                        ),
                        0.0,
                        tinta,
                    );
                } else {
                    indice += 1;
                }
            }
        });

    ui.add_space(2.0);
    ui.label(
        RichText::new(codigo.linha_formatada())
            .monospace()
            .size(12.5)
            .color(theme::AZUL_GELO),
    );
}

fn largura_descricao(ui: &Ui) -> f32 {
    let fixas = LARGURA_INDICE
        + LARGURA_QTD
        + LARGURA_UNIT
        + LARGURA_TOTAL
        + LARGURA_REMOVER
        + 5.0 * ESPACO_COLUNAS;
    (ui.available_width() - fixas).max(180.0)
}

fn celula_cabecalho(ui: &mut Ui, largura: f32, texto: &str, a_direita: bool) {
    let (retangulo, _) = ui.allocate_exact_size(vec2(largura, 16.0), egui::Sense::hover());
    let (posicao, alinhamento) = if a_direita {
        (retangulo.right_center(), egui::Align2::RIGHT_CENTER)
    } else {
        (retangulo.left_center(), egui::Align2::LEFT_CENTER)
    };
    ui.painter().text(
        posicao,
        alinhamento,
        texto,
        egui::FontId::new(11.5, egui::FontFamily::Proportional),
        theme::TEXTO_SUAVE,
    );
}

fn arredondar_quantidade(valor: f64) -> f64 {
    (valor * 1000.0).round() / 1000.0
}

fn aviso_fiscal(ui: &mut Ui, texto: &str, alerta: bool) {
    let (fundo, borda, tinta) = if alerta {
        (
            Color32::from_rgba_unmultiplied(0x7F, 0x1D, 0x1D, 70),
            theme::VERMELHO,
            Color32::from_rgb(0xFE, 0xCA, 0xCA),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(0x78, 0x46, 0x0A, 80),
            theme::AMARELO,
            Color32::from_rgb(0xFD, 0xE6, 0x8A),
        )
    };
    Frame::new()
        .fill(fundo)
        .stroke(Stroke::new(1.0, borda))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(texto).size(12.0).strong().color(tinta));
        });
}

fn combo_uf(ui: &mut Ui, rotulo: &str, uf: &mut String) {
    ui.label(caption(rotulo));
    let atual = uf.trim().to_uppercase();
    let texto = if atual.is_empty() {
        "Selecione a UF".to_string()
    } else {
        atual.clone()
    };
    egui::ComboBox::from_id_salt(format!("combo_uf_{rotulo}"))
        .selected_text(texto)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for sigla in UFS {
                ui.selectable_value(uf, sigla.to_string(), sigla);
            }
        });
    ui.add_space(2.0);
}

fn campo_aliquota(ui: &mut Ui, rotulo: &str, valor: &mut f64) {
    ui.label(caption(rotulo));
    let resposta = ui.add(
        DragValue::new(valor)
            .range(0.0..=100.0)
            .speed(0.1)
            .suffix(" %")
            .custom_formatter(|v, _| model::formatar_numero_br(v, 2))
            .custom_parser(model::parse_numero_br)
            .min_size(vec2(ui.available_width(), 36.0)),
    );
    if resposta.changed() {
        *valor = model::arredondar_centavos(*valor);
    }
    ui.add_space(2.0);
}

fn desenhar_resultado_fiscal(ui: &mut Ui, resultado: &ResultadoFiscal) {
    let (fundo, borda, tinta) = match resultado.tipo {
        TipoStatus::Sucesso => (
            Color32::from_rgba_unmultiplied(0x14, 0x53, 0x2D, 80),
            Color32::from_rgb(0x4A, 0xDE, 0x80),
            Color32::from_rgb(0xBB, 0xF7, 0xD0),
        ),
        TipoStatus::Erro => (
            Color32::from_rgba_unmultiplied(0x7F, 0x1D, 0x1D, 80),
            theme::VERMELHO,
            Color32::from_rgb(0xFE, 0xCA, 0xCA),
        ),
        TipoStatus::Info => (
            Color32::from_rgba_unmultiplied(0x1E, 0x3A, 0x8A, 80),
            theme::AZUL_CLARO,
            theme::AZUL_GELO,
        ),
    };
    ui.add_space(4.0);
    Frame::new()
        .fill(fundo)
        .stroke(Stroke::new(1.0, borda))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(&resultado.titulo)
                    .size(14.0)
                    .strong()
                    .color(tinta),
            );
            for linha in &resultado.linhas {
                ui.label(
                    RichText::new(linha)
                        .size(12.0)
                        .color(theme::TEXTO)
                        .monospace(),
                );
            }
        });
}

/// Identificador do lote (até 15 dígitos). Usa o relógio em nanossegundos para
/// evitar colisões entre envios no mesmo segundo.
fn gerar_id_lote() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let id = (nanos % 999_999_999_999_999).max(1);
    format!("{id:015}")
}
