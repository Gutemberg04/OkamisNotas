//! Interface gráfica do gerador de notas: formulário, itens, rodapé fixo com
//! totais e ações (gerar PDF, salvar/carregar JSON e nova nota).

use std::fs;
use std::path::Path;

use chrono::Local;
use eframe::egui::{
    self, vec2, Align, CentralPanel, Color32, CornerRadius, DragValue, Frame, Label, Layout,
    Margin, Panel, RichText, ScrollArea, Stroke, TextEdit, Ui,
};

use crate::boleto::{self, CodigoPagamento};
use crate::model::{self, ContadorNotas, Empresa, Item, NotaFiscal, ARQUIVO_CONTADOR};
use crate::pdf;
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

                            ui.add_space(16.0);
                        });
                });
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
