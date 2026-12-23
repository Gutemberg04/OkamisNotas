//! Paleta de cores, estilos e botões reutilizáveis da interface.

use eframe::egui::{
    self, style::ScrollStyle, style::WidgetVisuals, vec2, Button, Color32, CornerRadius,
    FontFamily, FontId, Frame, Margin, Response, RichText, Stroke, TextStyle, Visuals,
};

// Paleta principal.
pub const FUNDO: Color32 = Color32::from_rgb(0x0B, 0x0B, 0x0F);
pub const PAINEL: Color32 = Color32::from_rgb(0x11, 0x18, 0x27);
pub const AZUL: Color32 = Color32::from_rgb(0x25, 0x63, 0xEB);
pub const AZUL_CLARO: Color32 = Color32::from_rgb(0x3B, 0x82, 0xF6);
pub const TEXTO: Color32 = Color32::from_rgb(0xF9, 0xFA, 0xFB);

// Tons de apoio.
pub const BORDA: Color32 = Color32::from_rgb(0x22, 0x2D, 0x40);
pub const BORDA_SUAVE: Color32 = Color32::from_rgb(0x1A, 0x22, 0x33);
pub const TEXTO_SUAVE: Color32 = Color32::from_rgb(0x9C, 0xA8, 0xBD);
pub const CAMPO: Color32 = Color32::from_rgb(0x0C, 0x12, 0x20);
pub const CAMPO_BORDA: Color32 = Color32::from_rgb(0x2A, 0x36, 0x4D);
pub const SUPERFICIE_LINHA: Color32 = Color32::from_rgb(0x0D, 0x14, 0x23);
pub const PRETO_LOGO: Color32 = Color32::from_rgb(0x03, 0x03, 0x05);
pub const BOTAO: Color32 = Color32::from_rgb(0x1A, 0x24, 0x38);
pub const BOTAO_HOVER: Color32 = Color32::from_rgb(0x23, 0x31, 0x4B);
pub const AZUL_PROFUNDO: Color32 = Color32::from_rgb(0x1E, 0x40, 0xAF);
pub const AZUL_GELO: Color32 = Color32::from_rgb(0xBF, 0xDB, 0xFE);
pub const VERMELHO: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
pub const AMARELO: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);

/// Aplica o tema escuro preto/azul em todo o contexto egui.
pub fn aplicar(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);

    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.override_text_color = Some(TEXTO);
    visuals.weak_text_color = Some(TEXTO_SUAVE);
    visuals.panel_fill = FUNDO;
    visuals.window_fill = PAINEL;
    visuals.extreme_bg_color = CAMPO;
    visuals.text_edit_bg_color = Some(CAMPO);
    visuals.faint_bg_color = SUPERFICIE_LINHA;
    visuals.hyperlink_color = AZUL_CLARO;
    visuals.warn_fg_color = AMARELO;
    visuals.error_fg_color = VERMELHO;
    visuals.window_stroke = Stroke::new(1.0, BORDA);
    visuals.selection.bg_fill = AZUL;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);

    let raio = CornerRadius::same(8);
    visuals.widgets.noninteractive = WidgetVisuals {
        bg_fill: PAINEL,
        weak_bg_fill: PAINEL,
        bg_stroke: Stroke::new(1.0, BORDA),
        fg_stroke: Stroke::new(1.0, TEXTO),
        corner_radius: raio,
        expansion: 0.0,
    };
    visuals.widgets.inactive = WidgetVisuals {
        bg_fill: BOTAO,
        weak_bg_fill: BOTAO,
        bg_stroke: Stroke::new(1.0, CAMPO_BORDA),
        fg_stroke: Stroke::new(1.0, TEXTO),
        corner_radius: raio,
        expansion: 0.0,
    };
    visuals.widgets.hovered = WidgetVisuals {
        bg_fill: BOTAO_HOVER,
        weak_bg_fill: BOTAO_HOVER,
        bg_stroke: Stroke::new(1.0, AZUL_CLARO),
        fg_stroke: Stroke::new(1.0, TEXTO),
        corner_radius: raio,
        expansion: 0.0,
    };
    visuals.widgets.active = WidgetVisuals {
        bg_fill: AZUL_PROFUNDO,
        weak_bg_fill: AZUL_PROFUNDO,
        bg_stroke: Stroke::new(1.0, AZUL_CLARO),
        fg_stroke: Stroke::new(1.0, Color32::WHITE),
        corner_radius: raio,
        expansion: 0.0,
    };
    visuals.widgets.open = visuals.widgets.active;

    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(16.0, 8.0);
        style.spacing.interact_size = vec2(40.0, 36.0);
        style.spacing.scroll = ScrollStyle::solid();

        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(22.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(14.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        );
    });
}

/// Cartão padrão dos blocos do formulário.
pub fn cartao() -> Frame {
    Frame::new()
        .fill(PAINEL)
        .stroke(Stroke::new(1.0, BORDA))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18))
}

/// Botão principal (ação "Gerar PDF").
pub fn botao_primario(ui: &mut egui::Ui, texto: &str) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = AZUL;
        widgets.inactive.bg_fill = AZUL;
        widgets.inactive.bg_stroke = Stroke::new(1.0, AZUL_CLARO);
        widgets.inactive.fg_stroke = Stroke::new(1.5, Color32::WHITE);

        widgets.hovered.weak_bg_fill = AZUL_CLARO;
        widgets.hovered.bg_fill = AZUL_CLARO;
        widgets.hovered.bg_stroke = Stroke::new(1.0, AZUL_GELO);
        widgets.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);

        widgets.active.weak_bg_fill = AZUL_PROFUNDO;
        widgets.active.bg_fill = AZUL_PROFUNDO;
        widgets.active.bg_stroke = Stroke::new(1.0, AZUL);
        widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);

        ui.add(
            Button::new(RichText::new(texto).size(15.0).strong())
                .min_size(vec2(160.0, 42.0))
                .corner_radius(CornerRadius::same(9)),
        )
    })
    .inner
}

/// Botão secundário de tamanho normal.
pub fn botao_secundario(ui: &mut egui::Ui, texto: &str) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = BOTAO;
        widgets.inactive.bg_fill = BOTAO;
        widgets.inactive.bg_stroke = Stroke::new(1.0, CAMPO_BORDA);
        widgets.inactive.fg_stroke = Stroke::new(1.0, TEXTO);

        widgets.hovered.weak_bg_fill = BOTAO_HOVER;
        widgets.hovered.bg_fill = BOTAO_HOVER;
        widgets.hovered.bg_stroke = Stroke::new(1.0, AZUL_CLARO);
        widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);

        widgets.active.weak_bg_fill = AZUL_PROFUNDO;
        widgets.active.bg_fill = AZUL_PROFUNDO;
        widgets.active.bg_stroke = Stroke::new(1.0, AZUL_CLARO);
        widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);

        ui.add(
            Button::new(RichText::new(texto).size(14.0))
                .min_size(vec2(0.0, 42.0))
                .corner_radius(CornerRadius::same(9)),
        )
    })
    .inner
}

/// Botão secundário compacto, usado dentro dos cartões.
pub fn botao_secundario_pequeno(ui: &mut egui::Ui, texto: &str) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = AZUL;
        widgets.inactive.bg_fill = AZUL;
        widgets.inactive.bg_stroke = Stroke::new(1.0, AZUL_CLARO);
        widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::WHITE);

        widgets.hovered.weak_bg_fill = AZUL_CLARO;
        widgets.hovered.bg_fill = AZUL_CLARO;
        widgets.hovered.bg_stroke = Stroke::new(1.0, AZUL_GELO);
        widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);

        widgets.active.weak_bg_fill = AZUL_PROFUNDO;
        widgets.active.bg_fill = AZUL_PROFUNDO;
        widgets.active.bg_stroke = Stroke::new(1.0, AZUL);
        widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);

        ui.add(
            Button::new(RichText::new(texto).size(13.0).strong())
                .min_size(vec2(0.0, 34.0))
                .corner_radius(CornerRadius::same(8)),
        )
    })
    .inner
}

/// Botão de remoção, com destaque em vermelho apenas no hover.
pub fn botao_perigo(ui: &mut egui::Ui, texto: &str) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = Color32::from_rgb(0x2A, 0x17, 0x1D);
        widgets.inactive.bg_fill = Color32::from_rgb(0x2A, 0x17, 0x1D);
        widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x5C, 0x2C, 0x37));
        widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(0xFC, 0xA5, 0xA5));

        widgets.hovered.weak_bg_fill = Color32::from_rgb(0x7F, 0x1D, 0x1D);
        widgets.hovered.bg_fill = Color32::from_rgb(0x7F, 0x1D, 0x1D);
        widgets.hovered.bg_stroke = Stroke::new(1.0, VERMELHO);
        widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);

        widgets.active.weak_bg_fill = Color32::from_rgb(0x99, 0x1B, 0x1B);
        widgets.active.bg_fill = Color32::from_rgb(0x99, 0x1B, 0x1B);
        widgets.active.bg_stroke = Stroke::new(1.0, VERMELHO);
        widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);

        ui.add(
            Button::new(RichText::new(texto).size(12.5))
                .min_size(vec2(76.0, 34.0))
                .corner_radius(CornerRadius::same(8)),
        )
    })
    .inner
}
