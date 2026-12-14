//! Janela "Mapa de altura": cria o terreno de uma imagem cinza (PNG de 8 ou 16 bits, ou RAW de 16 bits da Unreal).
//! Serve para lugares reais: baixe o mapa de altura do lugar num site de mapas de altura e diga o tamanho e as alturas.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use serde_json::json;

use crate::catalogo::Catalogo;
use crate::config::Config;
use crate::esculpir::Escultura;
use crate::estado::{Doc, Registro};

pub struct Form {
    arquivo: String,
    info: String,
    nome: String,
    lado: f32,
    baixo: f32,
    alto: f32,
    agua: bool,
    nivel_agua: f32,
}

impl Default for Form {
    fn default() -> Self {
        Form { arquivo: String::new(), info: String::new(), nome: "Terreno".into(), lado: 500.0, baixo: 0.0, alto: 60.0, agua: false, nivel_agua: 2.0 }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn janela(
    mut contexts: EguiContexts,
    mut est: ResMut<Escultura>,
    mut doc: ResMut<Doc>,
    mut catalogo: ResMut<Catalogo>,
    config: Res<Config>,
    mut registro: ResMut<Registro>,
    mut f: Local<Form>,
) -> Result {
    if !est.mapa_aberto {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let mut aberta = true;
    let mut criar = false;
    egui::Window::new("Mapa de altura").open(&mut aberta).default_width(460.0).show(&ctx, |ui| {
        ui.label("Uma imagem cinza vira o terreno: branco é o mais alto, preto o mais baixo.");
        ui.weak("PNG de 8 ou 16 bits (16 é mais liso), ou RAW de 16 bits quadrado (.r16 / .raw, o da Unreal).");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Escolher imagem…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Mapa de altura", &["png", "r16", "raw"]).pick_file() {
                    f.arquivo = p.display().to_string();
                    f.info = match crate::terreno::Mapa::ler(&f.arquivo, 0.0, 1.0) {
                        Ok(m) => format!("{} × {} pixels", m.largura, m.altura),
                        Err(e) => e,
                    };
                }
            }
            ui.label(if f.arquivo.is_empty() { "nenhuma".to_string() } else { std::path::Path::new(&f.arquivo).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() });
        });
        if !f.info.is_empty() {
            ui.weak(&f.info);
        }
        ui.add_space(6.0);
        egui::Grid::new("mapa_form").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label("Nome");
            ui.text_edit_singleline(&mut f.nome);
            ui.end_row();
            ui.label("Tamanho do lado");
            ui.add(egui::DragValue::new(&mut f.lado).range(20.0..=2000.0).speed(5.0).suffix(" m"))
                .on_hover_text("quanto a imagem cobre no mundo (até 2 km). Lugar real: use o tamanho que o site informa");
            ui.end_row();
            ui.label("Preto (mais baixo)");
            ui.add(egui::DragValue::new(&mut f.baixo).speed(0.5).suffix(" m"));
            ui.end_row();
            ui.label("Branco (mais alto)");
            ui.add(egui::DragValue::new(&mut f.alto).speed(0.5).suffix(" m"))
                .on_hover_text("lugar real: a diferença entre o ponto mais alto e o mais baixo que o site informa");
            ui.end_row();
            ui.label("Mar");
            ui.horizontal(|ui| {
                ui.checkbox(&mut f.agua, "");
                ui.add_enabled(f.agua, egui::DragValue::new(&mut f.nivel_agua).speed(0.1).suffix(" m"));
            });
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.weak("O terreno fica com até 160 quadrados de lado (cara low poly); detalhes menores que isso somem.");
        ui.weak("Com o mesmo nome de um terreno da cena, ele é trocado (perde o que foi esculpido).");
        ui.add_space(6.0);
        if ui.add_enabled(!f.arquivo.is_empty() && f.alto > f.baixo, egui::Button::new("Criar terreno")).clicked() {
            criar = true;
        }
    });
    if criar {
        let a = json!({
            "nome": f.nome, "tamanho": f.lado,
            "mapa": {"arquivo": f.arquivo, "baixo": f.baixo, "alto": f.alto},
            "agua": if f.agua { json!(f.nivel_agua) } else { json!(false) },
        });
        match crate::cenarios::criar_terreno(&a, &mut doc, &mut catalogo, &config, &mut registro) {
            Ok(_) => {
                registro.add(format!("Terreno feito do mapa de altura ({} m)", f.lado));
                aberta = false;
            }
            Err(e) => registro.add(format!("Mapa de altura: {e}")),
        }
    }
    est.mapa_aberto = aberta;
    Ok(())
}
