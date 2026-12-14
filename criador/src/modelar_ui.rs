//! Janela "Modelar": a pessoa (ou a IA) escreve ou muda o programa sand3d de um modelo,
//! clica em Fazer, o Blender monta por trás e a janela mostra a foto. Depois é só pôr na cena.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::catalogo::Catalogo;
use crate::config::Config;
use crate::estado::{EstadoModo, Modo, Registro};
use crate::mcp::{Conteudo, Resposta};

const EM_BRANCO: &str = r##"import sand3d as s3d

# Medidas em metros. Frente do modelo para -Y.
s3d.units("m")
s3d.facets(8)


def caixote(largura=0.8, fundo=0.6, altura=0.5):
    caixa = s3d.box("caixa", largura, fundo, altura)
    s3d.material(caixa, "oak", color="#b07a45")
    return caixa
"##;

#[derive(Resource, Default)]
pub struct JanelaModelar {
    pub aberta: bool,
    nome: String,
    programa: String,
    esperando: Option<Mutex<Receiver<Resposta>>>,
    erro: Option<String>,
    feito: Option<Feito>,
    foto: Option<egui::TextureHandle>,
    /// O programa mudou depois do último Fazer.
    mudou: bool,
}

impl JanelaModelar {
    pub fn nova(aberta: bool) -> Self {
        Self { aberta, ..Default::default() }
    }
}

struct Feito {
    id: Option<String>,
    tamanho: String,
    triangulos: String,
}

fn pasta_docs(config: &Config) -> PathBuf {
    Path::new(&config.script_ponte).parent().map(|p| p.join("vendor").join("sand3d-docs")).unwrap_or_default()
}

fn exemplos(config: &Config) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(pasta_docs(config).join("exemplos"))
        .map(|d| d.flatten().filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().to_string())).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Um exemplo pronto, com a linha que diz qual função montar (nos exemplos a principal vem primeiro).
fn ler_exemplo(config: &Config, nome: &str) -> Option<String> {
    let mut t = std::fs::read_to_string(pasta_docs(config).join("exemplos").join(format!("{nome}.py"))).ok()?;
    if t.contains(&format!("\ndef {nome}(")) || t.starts_with(&format!("def {nome}(")) {
        t = format!("{}\n\nresultado = {nome}()\n", t.trim_end());
    }
    Some(t)
}

/// Nome sem a assinatura: "banco--a1b2c3" vira "banco".
fn sem_assinatura(stem: &str) -> String {
    stem.split("--").next().unwrap_or(stem).to_string()
}

fn carregar_foto(ctx: &egui::Context, png: &Path) -> Option<egui::TextureHandle> {
    let img = image::open(png).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let cor = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture(format!("modelar:{}", png.display()), cor, egui::TextureOptions::LINEAR))
}

pub fn janela(
    mut contexts: EguiContexts,
    mut est: ResMut<JanelaModelar>,
    tarefas: Res<crate::ponte::Tarefas>,
    config: Res<Config>,
    catalogo: Res<Catalogo>,
    mut modo: ResMut<EstadoModo>,
    mut registro: ResMut<Registro>,
) -> Result {
    if !est.aberta {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let est = &mut *est;
    if est.programa.is_empty() {
        est.programa = EM_BRANCO.to_string();
        est.nome = "caixote".into();
    }

    // ---------------- chegou a resposta do Blender?
    let chegou = est.esperando.as_ref().and_then(|rx| rx.lock().ok().and_then(|r| match r.try_recv() {
        Ok(resp) => Some(resp),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Resposta::erro("o Blender parou sem dar resposta")),
    }));
    if let Some(resp) = chegou {
        est.esperando = None;
        let texto: String = resp.conteudo.iter().filter_map(|c| if let Conteudo::Texto(t) = c { Some(t.as_str()) } else { None }).collect::<Vec<_>>().join("\n");
        if resp.erro {
            est.erro = Some(texto);
        } else {
            let v: serde_json::Value = serde_json::from_str(&texto).unwrap_or_default();
            let arquivo = v["arquivo"].as_str().unwrap_or("").to_string();
            est.foto = carregar_foto(&ctx, &Path::new(&arquivo).with_extension("png"));
            let tam = v["tamanho_m"].as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| format!("{x:.2}")).collect::<Vec<_>>().join(" × ")).unwrap_or_default();
            est.feito = Some(Feito {
                id: v["id_no_catalogo"].as_str().map(String::from),
                tamanho: if tam.is_empty() { v["tamanho_m"].to_string() } else { format!("{tam} m") },
                triangulos: v["triangulos"].to_string(),
            });
            est.erro = None;
        }
    }

    let mut aberta = true;
    let mut fazer = false;
    egui::Window::new("Modelar").open(&mut aberta).default_width(820.0).default_height(600.0).show(&ctx, |ui| {
        // ---------------- topo: nome e de onde começar
        ui.horizontal(|ui| {
            ui.label("Nome");
            ui.add(egui::TextEdit::singleline(&mut est.nome).desired_width(180.0));
            ui.separator();
            ui.label("Começar de");
            egui::ComboBox::from_id_salt("modelar_comecar").selected_text("escolher…").width(200.0).height(420.0).show_ui(ui, |ui| {
                if ui.selectable_label(false, "Em branco (caixote)").clicked() {
                    est.programa = EM_BRANCO.to_string();
                    est.nome = "caixote".into();
                    est.mudou = true;
                }
                let meus: Vec<_> = catalogo.itens.iter().filter(|i| i.tipo == "meus").filter_map(|i| {
                    let py = PathBuf::from(&i.arquivo).with_extension("py");
                    py.exists().then(|| (i.titulo.clone(), py))
                }).collect();
                if !meus.is_empty() {
                    ui.separator();
                    ui.weak("Meus modelos");
                    for (titulo, py) in meus {
                        if ui.selectable_label(false, &titulo).clicked() {
                            if let Ok(t) = std::fs::read_to_string(&py) {
                                est.programa = t;
                                est.nome = sem_assinatura(&py.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(titulo));
                                est.mudou = true;
                            }
                        }
                    }
                }
                ui.separator();
                ui.weak("Exemplos da sand3d (em mm)");
                for nome in exemplos(&config) {
                    if ui.selectable_label(false, &nome).clicked() {
                        if let Some(t) = ler_exemplo(&config, &nome) {
                            est.programa = t;
                            est.nome = nome.clone();
                            est.mudou = true;
                        }
                    }
                }
            });
        });
        ui.add_space(4.0);

        let fazendo = est.esperando.is_some();
        ui.horizontal(|ui| {
            let b = ui.add_enabled(!fazendo, egui::Button::new(format!("{}  Fazer", crate::inicio::icone::HAMMER)))
                .on_hover_text("o Blender monta o modelo, tira uma foto e guarda na aba \"Meus\" (Ctrl+Enter)");
            if b.clicked() {
                fazer = true;
            }
            if fazendo {
                ui.spinner();
                ui.label("o Blender está montando…");
            } else if est.mudou && est.feito.is_some() {
                ui.weak("o programa mudou: clique em Fazer de novo");
            }
            if let Some(id) = est.feito.as_ref().and_then(|f| f.id.clone()) {
                if !fazendo && ui.button(format!("{}  Pôr na cena", crate::inicio::icone::HAND_POINTING)).on_hover_text("o modelo segue o mouse; clique no chão para colocar").clicked() {
                    if let Some(item) = catalogo.por_id(&id) {
                        modo.0 = Modo::Colocar { item_id: id.clone(), arquivo: item.arquivo.clone(), giro: 0.0 };
                    } else {
                        registro.add(format!("Não achei {id} no catálogo"));
                    }
                }
            }
        });
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) && !fazendo {
            fazer = true;
        }
        ui.separator();

        // ---------------- programa à esquerda, foto à direita
        ui.columns(2, |col| {
            egui::ScrollArea::both().id_salt("modelar_programa").auto_shrink([false, false]).show(&mut col[0], |ui| {
                let r = ui.add(egui::TextEdit::multiline(&mut est.programa).code_editor().desired_rows(28).desired_width(f32::INFINITY));
                if r.changed() {
                    est.mudou = true;
                }
            });
            let ui = &mut col[1];
            if let Some(e) = &est.erro {
                ui.colored_label(egui::Color32::from_rgb(230, 90, 80), "Não deu certo:");
                egui::ScrollArea::vertical().id_salt("modelar_erro").max_height(220.0).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(e).monospace().size(11.0)).wrap());
                });
                ui.separator();
            }
            if let Some(t) = &est.foto {
                let tam = t.size_vec2();
                let larg = ui.available_width().min(tam.x);
                ui.add(egui::Image::new(egui::load::SizedTexture::new(t.id(), egui::vec2(larg, larg * tam.y / tam.x.max(1.0)))));
            } else if est.erro.is_none() {
                ui.weak("Clique em Fazer para ver a foto do modelo aqui.");
            }
            if let Some(f) = &est.feito {
                ui.label(format!("Tamanho: {}", f.tamanho));
                ui.label(format!("Triângulos: {}", f.triangulos));
                if let Some(id) = &f.id {
                    ui.weak(format!("No catálogo: {id}"));
                }
            }
        });
    });

    if fazer {
        let (tx, rx) = channel();
        let nome = if est.nome.trim().is_empty() { "modelo".to_string() } else { est.nome.trim().to_string() };
        match crate::conversao::modelar(&tarefas, &config, &nome, &est.programa, None, true, Some(tx)) {
            Ok(_) => {
                est.esperando = Some(Mutex::new(rx));
                est.erro = None;
                est.mudou = false;
                registro.add(format!("Modelando {nome} no Blender…"));
            }
            Err(e) => est.erro = Some(e),
        }
    }
    est.aberta = aberta;
    Ok(())
}
