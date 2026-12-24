mod app;
mod boleto;
mod certificado;
mod danfe;
mod documento;
mod fiscal;
mod model;
mod pdf;
mod sefaz;
mod theme;

use std::sync::Arc;

use eframe::egui;

/// Gera o ícone da janela a partir da mesma logo usada na interface.
fn carregar_icone() -> Option<Arc<egui::IconData>> {
    let bytes = std::fs::read("assets/logo.png").ok()?;
    let imagem = image::load_from_memory(&bytes).ok()?;
    let miniatura = imagem.thumbnail(64, 64).to_rgba8();
    let (largura, altura) = miniatura.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: miniatura.into_raw(),
        width: largura,
        height: altura,
    }))
}

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Gerador de Notas Fiscais — Okamis")
        .with_inner_size([1200.0, 880.0])
        .with_min_inner_size([960.0, 660.0]);

    if let Some(icone) = carregar_icone() {
        viewport = viewport.with_icon(icone);
    }

    let opcoes = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Gerador de Notas Fiscais — Okamis",
        opcoes,
        Box::new(|cc| Ok(Box::new(app::AppNotas::novo(cc)))),
    )
}
