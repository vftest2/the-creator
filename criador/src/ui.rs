//! A interface: catálogo à esquerda, cena e peça à direita, arquivo em cima, registro embaixo.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::catalogo::{Catalogo, ABAS};
use crate::cena::Cena;
use crate::config::Config;
use crate::construir::{Grade, MouseNaInterface};
use crate::estado::{Doc, EstadoModo, Modo, Orbita, Registro, Selecao};
use crate::mcp::CanalMcp;
use crate::mundo::{Limites, PecaId};
use crate::inicio::icone;

#[derive(Default)]
pub struct EstadoUi {
    busca: String,
    aba: String,
    kit: String,
    ajuda: bool,
    editando: bool,
    editando_notas: bool,
    elenco_aberto: bool,
    ficha_sel: Option<String>,
    editando_ficha: bool,
    nome_pose_nova: String,
    busca_corpo: String,
    trocar_corpo: bool,
    busca_acessorio: String,
    ossos_abertos: bool,
    planos_aberto: bool,
    catalogo_lista: bool,
    botoes_de: Option<String>,
    botoes_valores: serde_json::Value,
    nova_tarefa: String,
    /// Modo Assistir ligado (a barra de vídeo embaixo).
    assistir: bool,
    escrevendo_nota: bool,
    nota_nova: String,
    /// Quando cada miniatura de plano foi lida (para recarregar a foto refeita).
    fotos_vistas: std::collections::HashMap<PathBuf, u64>,
    iniciado: bool,
}

/// Liga ou desliga o modo Assistir: todos os planos em sequência, pela câmera de cada um.
fn alternar_assistir(est: &mut EstadoUi, doc: &Doc, tempo: &mut crate::direcao::Tempo, registro: &mut Registro) {
    est.assistir = !est.assistir;
    if est.assistir {
        if doc.cena.planos.is_empty() {
            registro.add("Esta cena ainda não tem planos: crie um em Direção › Planos");
        }
        if tempo.plano.as_ref().and_then(|id| doc.cena.plano(id)).is_none() {
            tempo.plano = doc.cena.planos.first().map(|p| p.id.clone());
            tempo.t = 0.0;
        }
        tempo.vista = true;
        tempo.sequencia = true;
        tempo.tocando = tempo.plano.is_some();
    } else {
        tempo.sequencia = false;
        tempo.tocando = false;
        est.escrevendo_nota = false;
    }
}

/// "1:05,3" — minutos e segundos com um décimo.
fn relogio(s: f32) -> String {
    let s = s.max(0.0);
    format!("{}:{}", (s / 60.0) as u32, format!("{:04.1}", s % 60.0).replace('.', ","))
}

/// Textura de uma foto que muda no disco (miniatura do plano): recarrega quando o arquivo é refeito.
fn textura_viva(
    foto: &std::path::Path,
    vistas: &mut std::collections::HashMap<PathBuf, u64>,
    mini: &mut crate::miniaturas::Miniaturas,
    asset_server: &AssetServer,
    contexts: &mut EguiContexts,
) -> Option<egui::TextureId> {
    let quando = std::fs::metadata(foto).and_then(|m| m.modified()).ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
    let caminho = foto.display().to_string().replace('\\', "/");
    let chave = format!("plano:{caminho}");
    match (mini.texturas.get(&chave), vistas.get(foto)) {
        (Some((h, t)), Some(antes)) if *antes == quando => {
            let _ = h;
            Some(*t)
        }
        (Some((h, t)), _) => {
            // a foto foi refeita: o Bevy relê o arquivo e a mesma textura mostra a nova
            asset_server.reload(caminho.clone());
            let t = *t;
            let _ = h;
            vistas.insert(foto.to_path_buf(), quando);
            Some(t)
        }
        (None, _) => {
            let h: Handle<Image> = asset_server.load(caminho);
            let t = contexts.add_image(bevy_egui::EguiTextureHandle::Strong(h.clone()));
            mini.texturas.insert(chave, (h, t));
            vistas.insert(foto.to_path_buf(), quando);
            Some(t)
        }
    }
}

/// A faixa do modo Assistir (fixa embaixo, como os "slides" de um apresentador de 3D): os botões de tocar no meio,
/// os planos em miniatura lado a lado (clique vai para ele; o "+" cria um plano com a vista atual), a linha do tempo
/// com as notas e, à direita, as notas do plano que está passando.
#[allow(clippy::too_many_arguments)]
fn painel_assistir(
    ui: &mut egui::Ui,
    est: &mut EstadoUi,
    doc: &mut Doc,
    tempo: &mut crate::direcao::Tempo,
    registro: &mut Registro,
    orbita: &Orbita,
    config: &Config,
    mini: &mut crate::miniaturas::Miniaturas,
    asset_server: &AssetServer,
    contexts: &mut EguiContexts,
) {
    let linha = crate::direcao::linha_do_video(&doc.cena);
    let total: f32 = linha.last().map(|(_, a, d)| a + d).unwrap_or(0.0);
    let mut sair = false;
    if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Space)) && !linha.is_empty() {
        tempo.tocando = !tempo.tocando;
    }
    let atual = tempo.plano.clone().filter(|id| doc.cena.plano(id).is_some()).or_else(|| linha.first().map(|x| x.0.clone()));
    let idx = atual.as_ref().and_then(|a| linha.iter().position(|x| &x.0 == a)).unwrap_or(0);
    let agora = linha.get(idx).map(|x| x.1).unwrap_or(0.0) + tempo.t;
    let plano = atual.as_ref().and_then(|a| doc.cena.plano(a)).cloned();

    // ------------------------------------------------ cabeçalho: nome, botões de tocar no meio, opções à direita
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("{} Vídeo dos planos", icone::MONITOR_PLAY)).strong());
        if let Some(p) = &plano {
            ui.separator();
            ui.label(egui::RichText::new(format!("Plano {}", p.id)).strong().color(egui::Color32::WHITE));
            if !p.titulo.is_empty() {
                ui.label(&p.titulo);
            }
        }
        // os botões no meio da faixa
        let largura_botoes = 250.0;
        let meio = ui.max_rect().center().x - largura_botoes / 2.0;
        let falta = (meio - ui.cursor().min.x).max(8.0);
        ui.add_space(falta);
        if ui.add_enabled(!linha.is_empty(), egui::Button::new(egui::RichText::new(icone::SKIP_BACK).size(17.0))).on_hover_text("começo do plano; de novo: plano anterior").clicked() {
            if tempo.t > 0.6 || idx == 0 {
                tempo.t = 0.0;
            } else {
                tempo.plano = Some(linha[idx - 1].0.clone());
                tempo.t = 0.0;
            }
        }
        let tocar = if tempo.tocando { icone::PAUSE } else { icone::PLAY };
        if ui.add_enabled(!linha.is_empty(), egui::Button::new(egui::RichText::new(tocar).size(20.0)).min_size(egui::vec2(40.0, 28.0))).on_hover_text("tocar / pausar (espaço)").clicked() {
            if !tempo.tocando && idx + 1 == linha.len() && tempo.t >= linha[idx].2 - 1e-3 {
                tempo.plano = Some(linha[0].0.clone());
                tempo.t = 0.0;
            } else if tempo.plano.is_none() {
                tempo.plano = atual.clone();
            }
            tempo.vista = true;
            tempo.tocando = !tempo.tocando;
        }
        if ui.add_enabled(idx + 1 < linha.len(), egui::Button::new(egui::RichText::new(icone::SKIP_FORWARD).size(17.0))).on_hover_text("próximo plano").clicked() {
            tempo.plano = Some(linha[idx + 1].0.clone());
            tempo.t = 0.0;
        }
        ui.label(egui::RichText::new(format!("{} / {}", relogio(agora), relogio(total))).monospace());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(egui::RichText::new(icone::X).size(15.0)).on_hover_text("fechar o vídeo dos planos").clicked() {
                sair = true;
            }
            if ui.add_enabled(plano.is_some(), egui::Button::new(format!("{} Nota aqui", icone::NOTE_PENCIL))).on_hover_text("pausa e escreve uma nota neste plano, neste segundo; a IA lê pelo MCP (notas_planos)").clicked() {
                tempo.tocando = false;
                est.escrevendo_nota = true;
            }
            ui.checkbox(&mut tempo.vista, "pela câmera").on_hover_text("desligado: câmera livre, para olhar em volta no mesmo momento");
            ui.checkbox(&mut tempo.repetir, "repetir");
        });
    });
    // a fala do plano, como legenda
    if let Some(p) = &plano {
        let texto = if !p.fala.is_empty() { format!("“{}”", p.fala) } else { p.o_que_acontece.clone() };
        if !texto.is_empty() {
            ui.label(egui::RichText::new(texto).italics().color(egui::Color32::from_rgb(235, 225, 190)));
        }
    }

    // ------------------------------------------------ linha do tempo de todos os planos, com as notas
    if total > 0.0 {
        let (resp, pintor) = ui.allocate_painter(egui::vec2(ui.available_width(), 16.0), egui::Sense::click_and_drag());
        let r = resp.rect;
        let x_de = |s: f32| r.min.x + (s / total) * r.width();
        let mut dica = None;
        for (i, (id, a, d)) in linha.iter().enumerate() {
            let seg = egui::Rect::from_min_max(egui::pos2(x_de(*a) + 1.0, r.min.y + 6.0), egui::pos2((x_de(a + d) - 1.0).max(x_de(*a) + 2.0), r.max.y));
            let cor = if Some(id) == atual.as_ref() {
                egui::Color32::from_rgb(60, 120, 215)
            } else if i % 2 == 0 {
                egui::Color32::from_rgb(62, 64, 74)
            } else {
                egui::Color32::from_rgb(80, 82, 94)
            };
            pintor.rect_filled(seg, 2.0, cor);
            if let Some(p) = doc.cena.plano(id) {
                for n in p.falta_fazer.iter().filter(|n| !n.feito) {
                    if let Some(t) = n.t {
                        let c = egui::pos2(x_de(a + t.min(*d)), r.min.y + 3.5);
                        pintor.circle_filled(c, 3.5, egui::Color32::from_rgb(250, 200, 60));
                        if resp.hover_pos().is_some_and(|m| m.distance(c) < 7.0) {
                            dica = Some(format!("{id} · {} s: {}", format!("{t:.1}").replace('.', ","), n.texto));
                        }
                    }
                }
            }
        }
        let x = x_de(agora);
        pintor.line_segment([egui::pos2(x, r.min.y), egui::pos2(x, r.max.y)], egui::Stroke::new(2.0, egui::Color32::WHITE));
        if let Some(m) = resp.interact_pointer_pos() {
            if resp.clicked() || resp.dragged() {
                let s = ((m.x - r.min.x) / r.width()).clamp(0.0, 1.0) * total;
                if let Some((id, t)) = crate::direcao::no_video(&doc.cena, s) {
                    tempo.plano = Some(id);
                    tempo.t = t;
                    tempo.vista = true;
                }
            }
        }
        if let Some(d) = dica {
            resp.on_hover_text(d);
        }
    }
    ui.add_space(2.0);

    // ------------------------------------------------ os planos em miniatura (esquerda) e as notas (direita)
    let largura_notas = 330.0_f32.min(ui.available_width() * 0.4);
    ui.horizontal_top(|ui| {
        let largura_cartoes = (ui.available_width() - largura_notas - 12.0).max(200.0);
        ui.allocate_ui(egui::vec2(largura_cartoes, ui.available_height()), |ui| {
            egui::ScrollArea::horizontal().id_salt("cartoes_planos").show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (lw, lh) = (68.0, 112.0); // foto em pé (9:16)
                    for (id, _, d) in &linha {
                        let p = doc.cena.plano(id);
                        let abertas = p.map(|p| p.falta_fazer.iter().filter(|n| !n.feito).count()).unwrap_or(0);
                        let foto = crate::direcao::foto_do_plano(config, &doc.caminho, id);
                        let tex = if foto.exists() { textura_viva(&foto, &mut est.fotos_vistas, mini, asset_server, contexts) } else { None };
                        let e_atual = Some(id) == atual.as_ref();
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(lw + 8.0, lh + 30.0), egui::Sense::click());
                        let pintor = ui.painter_at(rect);
                        let caixa = egui::Rect::from_min_size(rect.min + egui::vec2(4.0, 2.0), egui::vec2(lw, lh));
                        pintor.rect_filled(caixa, 4.0, egui::Color32::from_rgb(38, 40, 48));
                        match tex {
                            Some(t) => {
                                egui::Image::new(egui::load::SizedTexture::new(t, caixa.size())).corner_radius(4.0).paint_at(ui, caixa);
                            }
                            None => {
                                pintor.text(caixa.center(), egui::Align2::CENTER_CENTER, icone::FILM_SLATE, egui::FontId::proportional(22.0), egui::Color32::from_gray(120));
                            }
                        }
                        // quanto já passou deste plano
                        if e_atual && *d > 0.0 {
                            let f = (tempo.t / d).clamp(0.0, 1.0);
                            let barra = egui::Rect::from_min_size(egui::pos2(caixa.min.x, caixa.max.y - 4.0), egui::vec2(caixa.width() * f, 4.0));
                            pintor.rect_filled(barra, 0.0, egui::Color32::WHITE);
                        }
                        let borda = if e_atual {
                            egui::Stroke::new(2.5, egui::Color32::from_rgb(70, 140, 235))
                        } else if resp.hovered() {
                            egui::Stroke::new(1.5, egui::Color32::from_gray(160))
                        } else {
                            egui::Stroke::new(1.0, egui::Color32::from_gray(70))
                        };
                        pintor.rect_stroke(caixa, 4.0, borda, egui::StrokeKind::Outside);
                        if abertas > 0 {
                            let c = egui::pos2(caixa.max.x - 9.0, caixa.min.y + 9.0);
                            pintor.circle_filled(c, 8.0, egui::Color32::from_rgb(250, 200, 60));
                            pintor.text(c, egui::Align2::CENTER_CENTER, abertas.to_string(), egui::FontId::proportional(10.5), egui::Color32::BLACK);
                        }
                        let nome = format!("{id} · {}s", format!("{d:.1}").replace('.', ",").trim_end_matches(",0"));
                        pintor.text(egui::pos2(caixa.center().x, caixa.max.y + 9.0), egui::Align2::CENTER_CENTER, nome, egui::FontId::proportional(11.5), if e_atual { egui::Color32::WHITE } else { egui::Color32::from_gray(190) });
                        if let Some(p) = p {
                            if !p.titulo.is_empty() {
                                let titulo: String = p.titulo.chars().take(13).collect();
                                pintor.text(egui::pos2(caixa.center().x, caixa.max.y + 22.0), egui::Align2::CENTER_CENTER, titulo, egui::FontId::proportional(10.0), egui::Color32::from_gray(140));
                            }
                        }
                        let resp = resp.on_hover_text(p.map(|p| format!("{} {}\n{}", p.id, p.titulo, p.o_que_acontece)).unwrap_or_default());
                        if resp.clicked() {
                            tempo.plano = Some(id.clone());
                            tempo.t = 0.0;
                            tempo.vista = true;
                        }
                        if resp.double_clicked() {
                            est.planos_aberto = true;
                        }
                    }
                    // "+" cria um plano com a vista atual da câmera livre
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(lw + 8.0, lh + 30.0), egui::Sense::click());
                    let caixa = egui::Rect::from_min_size(rect.min + egui::vec2(4.0, 2.0), egui::vec2(lw, lh));
                    let pintor = ui.painter_at(rect);
                    pintor.rect_stroke(caixa, 4.0, egui::Stroke::new(1.0, egui::Color32::from_gray(if resp.hovered() { 170 } else { 90 })), egui::StrokeKind::Outside);
                    pintor.text(caixa.center() - egui::vec2(0.0, 8.0), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(26.0), egui::Color32::from_gray(190));
                    pintor.text(caixa.center() + egui::vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, "Plano", egui::FontId::proportional(11.5), egui::Color32::from_gray(190));
                    if resp.on_hover_text("novo plano de 4 s com a vista atual da câmera livre (desligue 'pela câmera' para enquadrar)").clicked() {
                        let n = doc.cena.planos.len() + 1;
                        let mut id = format!("{n:03}");
                        while doc.cena.plano(&id).is_some() {
                            id.push('b');
                        }
                        let mut p: crate::cena::Plano = serde_json::from_value(serde_json::json!({"id": id, "segundos": 4.0})).unwrap();
                        p.camera.chaves.push(crate::direcao::chave_da_vista(orbita, 0.0));
                        doc.editar(|c| c.planos.push(p));
                        registro.add(format!("Plano {id} criado com a vista atual"));
                        tempo.plano = Some(id);
                        tempo.t = 0.0;
                        tempo.vista = true;
                        tempo.tocando = false;
                    }
                });
            });
        });
        ui.separator();
        // ------------------------------------------------ notas do plano que está passando
        ui.vertical(|ui| {
            ui.set_width(largura_notas);
            let Some(p) = &plano else {
                ui.weak("Sem planos ainda: clique no + para criar o primeiro com a vista da câmera.");
                return;
            };
            let alvo = p.id.clone();
            if est.escrevendo_nota {
                ui.label(format!("Nota no plano {alvo}, em {} s:", format!("{:.1}", tempo.t).replace('.', ",")));
                ui.horizontal(|ui| {
                    let campo = ui.add(egui::TextEdit::singleline(&mut est.nota_nova).hint_text("o que está errado ou o que mudar aqui").desired_width(largura_notas - 120.0));
                    if !campo.has_focus() && est.nota_nova.is_empty() {
                        campo.request_focus();
                    }
                    let enter = campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.button("Guardar").clicked() || enter) && !est.nota_nova.trim().is_empty() {
                        let nova = crate::cena::Tarefa { texto: est.nota_nova.trim().to_string(), feito: false, t: Some((tempo.t * 100.0).round() / 100.0), resposta: String::new() };
                        doc.editar(|c| {
                            if let Some(p) = c.plano_mut(&alvo) {
                                p.falta_fazer.push(nova);
                            }
                        });
                        registro.add(format!("Nota guardada no plano {alvo}"));
                        est.nota_nova.clear();
                        est.escrevendo_nota = false;
                    }
                    if ui.button(icone::X).on_hover_text("cancelar").clicked() {
                        est.nota_nova.clear();
                        est.escrevendo_nota = false;
                    }
                });
            }
            let abertas = p.falta_fazer.iter().filter(|n| !n.feito).count();
            ui.label(egui::RichText::new(format!("Notas do plano {alvo} ({abertas} aberta(s))")).strong());
            if p.falta_fazer.is_empty() {
                ui.weak("Nenhuma nota. Viu algo para mudar? Pause e clique em Nota aqui.");
            }
            let mut feito_mudou = None;
            let mut apagar = None;
            egui::ScrollArea::vertical().id_salt("notas_plano").max_height(ui.available_height().max(60.0)).show(ui, |ui| {
                for (i, n) in p.falta_fazer.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        let mut feito = n.feito;
                        if ui.checkbox(&mut feito, "").on_hover_text("resolvida").changed() {
                            feito_mudou = Some((i, feito));
                        }
                        if let Some(t) = n.t {
                            if ui.small_button(format!("{} s", format!("{t:.1}").replace('.', ","))).on_hover_text("ir para este momento").clicked() {
                                tempo.t = t;
                                tempo.tocando = false;
                                tempo.vista = true;
                            }
                        }
                        let txt = if n.feito { egui::RichText::new(&n.texto).strikethrough().weak() } else { egui::RichText::new(&n.texto) };
                        ui.label(txt);
                        if ui.small_button(icone::TRASH).on_hover_text("apagar a nota").clicked() {
                            apagar = Some(i);
                        }
                    });
                    if !n.resposta.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(24.0);
                            ui.colored_label(egui::Color32::from_rgb(140, 200, 255), format!("IA: {}", n.resposta));
                        });
                    }
                }
            });
            if let Some((i, f)) = feito_mudou {
                doc.editar(|c| {
                    if let Some(x) = c.plano_mut(&alvo).and_then(|p| p.falta_fazer.get_mut(i)) {
                        x.feito = f;
                    }
                });
            }
            if let Some(i) = apagar {
                doc.editar(|c| {
                    if let Some(p) = c.plano_mut(&alvo) {
                        if i < p.falta_fazer.len() {
                            p.falta_fazer.remove(i);
                        }
                    }
                });
            }
        });
    });
    if sair {
        alternar_assistir(est, doc, tempo, registro);
    }
}

pub fn proximo_caminho_livre(pasta: &str) -> PathBuf {
    let pasta = PathBuf::from(pasta);
    for n in 1.. {
        let p = pasta.join(format!("cena-{n}.cena"));
        if !p.exists() {
            return p;
        }
    }
    unreachable!()
}

#[allow(clippy::too_many_arguments)]
pub fn desenhar_ui(
    mut contexts: EguiContexts,
    mut est: Local<EstadoUi>,
    mut doc: ResMut<Doc>,
    mut modo: ResMut<EstadoModo>,
    mut selecao: ResMut<Selecao>,
    mut registro: ResMut<Registro>,
    mut grade: ResMut<Grade>,
    mut orbita: ResMut<Orbita>,
    mut mouse_ui: ResMut<MouseNaInterface>,
    mut config: ResMut<Config>,
    mut catalogo: ResMut<Catalogo>,
    canal: Res<CanalMcp>,
    limites: Query<(&PecaId, &Limites)>,
    tarefas: Res<crate::ponte::Tarefas>,
    mut bl: ResMut<crate::ponte::UiBlender>,
    mut pc: Personagens,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    // CRIADOR_ABRIR=assistir já abre o vídeo dos planos (para conferir a interface por foto)
    if !est.iniciado {
        est.iniciado = true;
        if std::env::var("CRIADOR_ABRIR").is_ok_and(|v| v.split(',').any(|j| j.trim() == "assistir")) {
            alternar_assistir(&mut est, &doc, &mut pc.tempo, &mut registro);
            pc.tempo.tocando = false;
        }
    }
    let mut raiz = egui::Ui::new(
        ctx.clone(),
        "raiz".into(),
        egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()),
    );
    let mut areas: Vec<egui::Rect> = vec![];

    // ------------------------------------------------------------ faixa de funções (abas e botões com ícone)
    use crate::inicio::{botao, grupo, icone, Aba};
    crate::inicio::por_fontes(&ctx, &mut pc.cen.inicio);
    #[derive(Default)]
    struct Acoes {
        novo: bool,
        abrir: bool,
        abrir_arquivo: Option<PathBuf>,
        salvar: bool,
        salvar_como: bool,
        blender_trazer: bool,
        blender_atualizar: bool,
        blender_mandar: bool,
        blender_abrir: bool,
        guia: Option<&'static str>,
        pasta_das_cenas: bool,
        acender: Vec<String>,
        ligar: Option<(Vec<String>, bool)>,
        tirar_luz: Vec<String>,
    }
    let mut acoes = Acoes::default();
    let origem_blender = (
        doc.cena.blender.get("arquivo").and_then(|v| v.as_str()).map(String::from),
        doc.cena.blender.get("cena").and_then(|v| v.as_str()).map(String::from),
    );
    let ultimo_blend = bl.ultimo_envio.as_ref().and_then(|r| r["saida"].as_str()).map(String::from);
    let topo = egui::Panel::top("topo").show(&mut raiz, |ui| {
        // linha das abas
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (aba, nome) in crate::inicio::ABAS {
                let marcada = pc.cen.inicio.aba == aba && !pc.cen.inicio.aberta;
                let texto = egui::RichText::new(format!(" {nome} ")).size(13.5);
                if ui.selectable_label(marcada, texto).clicked() {
                    pc.cen.inicio.aba = aba;
                    pc.cen.inicio.aberta = false;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pc.vivo.conectado() {
                    ui.colored_label(egui::Color32::from_rgb(90, 200, 120), format!("{} Blender ao vivo", icone::BROADCAST))
                        .on_hover_text(format!("o Blender está ligado a esta cena: {} atualizações mandadas, {} mexidas recebidas", pc.vivo.enviadas, pc.vivo.recebidas));
                    ui.separator();
                }
                let (cor, texto) = match &canal.erro() {
                    None => (egui::Color32::from_rgb(90, 200, 120), format!("{} IA ligável", icone::ROBOT)),
                    Some(_) => (egui::Color32::from_rgb(230, 90, 80), format!("{} IA desligada", icone::ROBOT)),
                };
                ui.colored_label(cor, texto).on_hover_text(match &canal.erro() {
                    None => format!("o Claude pode se ligar a esta janela em {}", canal.endereco),
                    Some(e) => format!("MCP desligado: {e}"),
                });
                ui.separator();
                let nome = doc.caminho.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                ui.weak(format!("{}{}", nome, if doc.modificado() { " *" } else { "" })).on_hover_text(doc.caminho.display().to_string());
            });
        });
        ui.separator();
        // linha dos botões da aba
        ui.horizontal(|ui| {
            ui.set_height(76.0);
            let desfazer_refazer = |ui: &mut egui::Ui, doc: &mut Doc| {
                grupo(ui, "Editar", |ui| {
                    if ui.add_enabled_ui(doc.pode_desfazer(), |ui| botao(ui, icone::ARROW_U_UP_LEFT, "Desfazer", "Ctrl+Z", false)).inner.clicked() {
                        doc.desfazer();
                    }
                    if ui.add_enabled_ui(doc.pode_refazer(), |ui| botao(ui, icone::ARROW_U_UP_RIGHT, "Refazer", "Ctrl+Y", false)).inner.clicked() {
                        doc.refazer();
                    }
                });
            };
            match pc.cen.inicio.aba {
                Aba::Inicio => {
                    grupo(ui, "Projeto", |ui| {
                        if botao(ui, icone::HOUSE, "Início", "a tela inicial, com os projetos recentes", pc.cen.inicio.aberta).clicked() {
                            pc.cen.inicio.aberta = !pc.cen.inicio.aberta;
                        }
                        acoes.novo |= botao(ui, icone::FILE_PLUS, "Novo", "começa uma cena vazia", false).clicked();
                        acoes.abrir |= botao(ui, icone::FOLDER_OPEN, "Abrir", "abre um arquivo .cena", false).clicked();
                        acoes.salvar |= botao(ui, icone::FLOPPY_DISK, "Salvar", "Ctrl+S", false).clicked();
                        acoes.salvar_como |= botao(ui, icone::FLOPPY_DISK_BACK, "Salvar como", "guarda com outro nome", false).clicked();
                    });
                    desfazer_refazer(ui, &mut doc);
                    grupo(ui, "Janelas", |ui| {
                        if botao(ui, icone::MOUNTAINS, "Cenários", "lugares prontos para abrir ou juntar à cena", pc.cen.lib.aberto).clicked() {
                            pc.cen.lib.aberto = !pc.cen.lib.aberto;
                        }
                        if botao(ui, icone::CLOUD_SUN, "Clima", "hora do dia, chuva, chão molhado, névoa e luzes", pc.ambiente.aberta).clicked() {
                            pc.ambiente.aberta = !pc.ambiente.aberta;
                        }
                        if botao(ui, icone::USERS, "Personagens", "fichas: corpo, cores, roupa, acessórios", est.elenco_aberto).clicked() {
                            est.elenco_aberto = !est.elenco_aberto;
                        }
                        if botao(ui, icone::PERSON_ARMS_SPREAD, "Poses", "criador de poses", pc.criador.aberto).clicked() {
                            pc.criador.aberto = !pc.criador.aberto;
                        }
                        if botao(ui, icone::FILM_SLATE, "Planos", "câmera, ações, efeitos e falas de cada plano", est.planos_aberto).clicked() {
                            est.planos_aberto = !est.planos_aberto;
                            if !est.planos_aberto {
                                pc.tempo.plano = None;
                                pc.tempo.vista = false;
                                pc.tempo.tocando = false;
                            }
                        }
                    });
                    grupo(ui, "IA", |ui| {
                        if ui.add_enabled_ui(canal.erro().is_none(), |ui| botao(ui, icone::COPY, "Copiar endereço", &format!("endereço para ligar o Claude a esta janela: {}", canal.endereco), false)).inner.clicked() {
                            ui.ctx().copy_text(canal.endereco.clone());
                            registro.add("Endereço da IA copiado");
                        }
                    });
                }
                Aba::Construir => {
                    grupo(ui, "Grade", |ui| {
                        if botao(ui, icone::GRID_FOUR, "Grade", "as peças andam de grade em grade (Alt solta)", grade.ligada).clicked() {
                            grade.ligada = !grade.ligada;
                        }
                        ui.vertical(|ui| {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new("tamanho").size(10.5).weak());
                            ui.add(egui::DragValue::new(&mut grade.tamanho).range(0.05..=10.0).clamp_existing_to_range(false).speed(0.05).suffix(" m"));
                        });
                        if botao(ui, icone::MAGNET, "Encaixe", "as pontas das peças se juntam ao arrastar, em linha ou em canto (Alt solta)", grade.encaixe).clicked() {
                            grade.encaixe = !grade.encaixe;
                        }
                    });
                    grupo(ui, "Esticar pela ponta", |ui| {
                        if botao(ui, icone::COPY_SIMPLE, "Repartir", "puxando a alça da ponta, a peça se repete lado a lado (as cópias ficam num grupo)", grade.repartir).clicked() {
                            grade.repartir = true;
                        }
                        if botao(ui, icone::ARROWS_OUT_LINE_HORIZONTAL, "Inteiro", "puxando a alça da ponta, a peça estica inteira, sem repetir", !grade.repartir).clicked() {
                            grade.repartir = false;
                        }
                    });
                    desfazer_refazer(ui, &mut doc);
                    grupo(ui, "Modelos", |ui| {
                        if botao(ui, icone::CUBE, "Modelar", "criar um modelo 3D escrevendo o programa dele (sand3d): mude números e textos, clique em Fazer e veja a foto", pc.modelar.aberta).clicked() {
                            pc.modelar.aberta = !pc.modelar.aberta;
                        }
                        if botao(ui, icone::BLUEPRINT, "Receitas", "construir um objeto por receita (peças simples com medidas: caixa, cilindro, torre, telhado, corpo de carro...): a receita vira modelo na aba Meus", pc.receitas.aberta).clicked() {
                            pc.receitas.aberta = !pc.receitas.aberta;
                        }
                    });
                    grupo(ui, "Lugares", |ui| {
                        if botao(ui, icone::MOUNTAINS, "Cenários", "juntar um lugar pronto à cena", pc.cen.lib.aberto).clicked() {
                            pc.cen.lib.aberto = !pc.cen.lib.aberto;
                        }
                    });
                }
                Aba::Personagens => {
                    grupo(ui, "Elenco", |ui| {
                        if botao(ui, icone::USERS, "Personagens", "fichas: corpo, cores, roupa, acessórios, rosto e movimentos", est.elenco_aberto).clicked() {
                            est.elenco_aberto = !est.elenco_aberto;
                        }
                    });
                    grupo(ui, "Corpo", |ui| {
                        if botao(ui, icone::PERSON_ARMS_SPREAD, "Poses", "escolher, girar articulações, espelhar, misturar e guardar poses", pc.criador.aberto).clicked() {
                            pc.criador.aberto = !pc.criador.aberto;
                        }
                    });
                }
                Aba::Direcao => {
                    grupo(ui, "Planos", |ui| {
                        if botao(ui, icone::MONITOR_PLAY, "Assistir", "passa todos os planos em sequência, como um vídeo, sempre com a versão atual da cena: mostra qual plano é e deixa você pausar e escrever notas para a IA", est.assistir).clicked() {
                            alternar_assistir(&mut est, &doc, &mut pc.tempo, &mut registro);
                        }
                        if botao(ui, icone::FILM_SLATE, "Planos", "a ficha de cada plano: câmera no tempo, ações, efeitos e falas", est.planos_aberto).clicked() {
                            est.planos_aberto = !est.planos_aberto;
                            if !est.planos_aberto && !est.assistir {
                                pc.tempo.plano = None;
                                pc.tempo.vista = false;
                                pc.tempo.tocando = false;
                            }
                        }
                    });
                    grupo(ui, "Vídeo", |ui| {
                        if pc.gravacao.gravando() {
                            if botao(ui, icone::STOP, "Parar", "para a gravação (os planos já terminados ficam)", true).clicked() {
                                pc.gravacao.parar = true;
                            }
                            if let Some((feitos, total, _, texto)) = pc.gravacao.progresso() {
                                ui.vertical(|ui| {
                                    ui.add_space(6.0);
                                    ui.add(egui::ProgressBar::new(feitos as f32 / total.max(1) as f32).desired_width(190.0).show_percentage());
                                    ui.small(texto);
                                });
                            }
                        } else {
                            if ui
                                .add_enabled_ui(!doc.cena.planos.is_empty(), |ui| {
                                    botao(ui, icone::VIDEO_CAMERA, "Gravar vídeo", "grava todos os planos direto no Criador, sem o Blender, quadro a quadro pela câmera de cada plano, no formato escolhido ao lado (9:16, 16:9 ou os dois de uma vez). Sai um MP4 por plano e um com todos juntos", false)
                                })
                                .inner
                                .clicked()
                            {
                                pc.gravacao.pedido = Some(crate::gravar::PedidoGravacao { planos: vec![], escala: 1.0, juntar: true, legenda: pc.gravacao.legenda, formatos: pc.gravacao.formatos });
                            }
                            if ui
                                .add_enabled_ui(!doc.cena.planos.is_empty(), |ui| botao(ui, icone::LIGHTNING, "Rascunho", "o mesmo vídeo na metade do tamanho (540×960 / 960×540): sai bem mais rápido, para conferir", false))
                                .inner
                                .clicked()
                            {
                                pc.gravacao.pedido = Some(crate::gravar::PedidoGravacao { planos: vec![], escala: 0.5, juntar: true, legenda: pc.gravacao.legenda, formatos: pc.gravacao.formatos });
                            }
                            let n_sons = crate::sons::da_cena(&doc.cena).len();
                            if botao(ui, icone::MUSIC_NOTES, "Sons", "música e efeitos sonoros do vídeo (as falas ficam na ficha de cada plano)", pc.gravacao.sons_aberto || n_sons > 0).clicked() {
                                pc.gravacao.sons_aberto = !pc.gravacao.sons_aberto;
                            }
                            ui.vertical(|ui| {
                                ui.add_space(16.0);
                                ui.checkbox(&mut pc.gravacao.legenda, "Legenda").on_hover_text("escreve a fala de cada plano (o texto da ficha) embaixo, na imagem, enquanto a voz toca");
                            });
                            ui.vertical(|ui| {
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new("formato").size(10.5).weak());
                                egui::ComboBox::from_id_salt("formatos_video").selected_text(pc.gravacao.formatos.nome()).width(92.0).show_ui(ui, |ui| {
                                    for f in crate::gravar::Formatos::TODOS {
                                        let dica = match f {
                                            crate::gravar::Formatos::Vertical => "em pé, para celular (Reels, TikTok, Shorts): 1080×1920",
                                            crate::gravar::Formatos::Horizontal => "deitado, para YouTube e TV: 1920×1080",
                                            crate::gravar::Formatos::Os2 => "os dois de uma vez, na mesma gravação (o 16:9 sai com -16x9 no nome)",
                                        };
                                        ui.selectable_value(&mut pc.gravacao.formatos, f, f.nome()).on_hover_text(dica);
                                    }
                                })
                                .response
                                .on_hover_text("9:16 em pé (celular), 16:9 deitado (YouTube) ou os dois de uma vez");
                            });
                            let pasta = crate::gravar::pasta_da_cena(&config, &doc);
                            if ui
                                .add_enabled_ui(pasta.exists(), |ui| botao(ui, icone::FOLDER_OPEN, "Pasta", &pasta.display().to_string(), false))
                                .inner
                                .clicked()
                            {
                                crate::inicio::abrir_no_windows(&pasta);
                            }
                        }
                    });
                    desfazer_refazer(ui, &mut doc);
                }
                Aba::Terreno => {
                    crate::esculpir::faixa(ui, &mut pc.escultura, &mut modo.0, &mut doc, &mut registro);
                }
                Aba::Cenario => {
                    grupo(ui, "Lugares", |ui| {
                        if botao(ui, icone::MOUNTAINS, "Cenários", "lugares prontos (kits, floresta, bairro, cidade) para abrir ou juntar", pc.cen.lib.aberto).clicked() {
                            pc.cen.lib.aberto = !pc.cen.lib.aberto;
                        }
                    });
                    crate::estilo::faixa(ui, &mut doc);
                    crate::pintura::faixa(ui, &mut doc);
                    grupo(ui, "Clima e luz", |ui| {
                        if botao(ui, icone::CLOUD_SUN, "Clima e luzes", "ajustes de chuva, chão molhado, neblina, sol, luzes postas e névoa", pc.ambiente.aberta).clicked() {
                            pc.ambiente.aberta = !pc.ambiente.aberta;
                        }
                        ui.vertical(|ui| {
                            ui.add_space(14.0);
                            crate::clima::escolher(ui, &mut doc, &config, &mut registro);
                        });
                    });
                    grupo(ui, "Chão", |ui| {
                        // firmeza: das peças escolhidas, ou (nada escolhido) dos terrenos
                        let escolhidas = selecao.todos();
                        let alvos: Vec<String> = if escolhidas.is_empty() {
                            doc.cena.mundo.pecas.iter().filter(|p| crate::cenarios::eh_terreno(p)).map(|p| p.id.clone()).collect()
                        } else {
                            escolhidas.clone()
                        };
                        let atual = alvos.first().and_then(|id| doc.cena.peca(id)).map(|p| p.firmeza());
                        ui.vertical(|ui| {
                            ui.add_space(8.0);
                            let de = if escolhidas.is_empty() { "do terreno" } else { "da peça" };
                            ui.label(egui::RichText::new(format!("{} Firmeza {de}", icone::FOOTPRINTS)).size(12.0)).on_hover_text(
                                "100 % = nada afunda. Menos que isso, o carro e as pessoas que andam por uma trilha em cima afundam: \
                                 80 % neve fofa, 50 % lama funda, 0 % atravessa o chão. Vale também no Blender. \
                                 Sem nada escolhido, muda o terreno.",
                            );
                            let mut v = atual.unwrap_or(100.0);
                            let r = ui.add_enabled(atual.is_some(), egui::Slider::new(&mut v, 0.0..=100.0).step_by(5.0).suffix(" %"));
                            if r.changed() {
                                let muda = |c: &mut crate::cena::Cena| {
                                    for id in &alvos {
                                        if let Some(p) = c.peca_mut(id) {
                                            p.mudar_firmeza(v);
                                        }
                                    }
                                };
                                if r.drag_started() || !r.dragged() {
                                    doc.editar(muda);
                                } else {
                                    doc.mexer(muda);
                                }
                            }
                        });
                    });
                    grupo(ui, "Coisas no chão", |ui| {
                        let tem = doc.cena.mundo.pecas.iter().any(crate::cenarios::eh_terreno);
                        if ui.add_enabled_ui(tem, |ui| botao(ui, icone::PLANT, "Áreas", "desenhe no terreno uma área com as suas próprias quantidades, sem nada, ou com plantação: milho, trigo, girassol, flores", pc.areas.aberta)).inner.clicked() {
                            pc.areas.aberta = !pc.areas.aberta;
                        }
                        let antes = crate::miudezas::Quanto::da_cena(&doc.cena);
                        let mut q = antes;
                        let mut comecou = false;
                        ui.vertical(|ui| {
                            if !tem {
                                ui.disable();
                            }
                            // três linhas na altura de um botão da faixa
                            ui.spacing_mut().slider_width = 90.0;
                            ui.spacing_mut().interact_size.y = 14.0;
                            ui.spacing_mut().button_padding.y = 0.0;
                            ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
                            ui.style_mut().drag_value_text_style = egui::TextStyle::Small;
                            egui::Grid::new("coisas_no_chao").num_columns(2).spacing([6.0, 1.0]).min_row_height(14.0).show(ui, |ui| {
                                for (nome, v, dica) in [
                                    ("Capim", &mut q.capim, "tufos na grama do terreno, com a cor dela; balançam no vento do clima"),
                                    ("Pedrinhas", &mut q.pedras, "na terra e na beira da rua"),
                                    ("Folhas", &mut q.folhas, "caídas no chão (as que voam ficam em Clima e luzes)"),
                                ] {
                                    ui.small(nome).on_hover_text(dica);
                                    let r = ui.add(egui::Slider::new(v, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.0 { "sem".into() } else { format!("{:.0} %", v * 100.0) })).on_hover_text(dica).on_disabled_hover_text("só aparece em cima de terreno: crie um terreno primeiro");
                                    comecou |= r.drag_started() || r.changed() && !r.dragged();
                                    ui.end_row();
                                }
                            });
                        });
                        if q != antes {
                            // arrastar o controle é um passo só no desfazer
                            if comecou {
                                doc.editar(|c| q.por(c));
                            } else {
                                doc.mexer(|c| q.por(c));
                            }
                        }
                    });
                    grupo(ui, "Luzes das peças", |ui| {
                        let escolhidas = selecao.todos();
                        let tem = !escolhidas.is_empty();
                        let principal = selecao.id.clone().and_then(|id| doc.cena.peca(&id).cloned());
                        let acesa = principal.as_ref().and_then(crate::luzes::luz_da_peca).map(|l| l.get("ligada").and_then(|v| v.as_bool()) != Some(false));
                        if ui.add_enabled_ui(tem, |ui| botao(ui, icone::LIGHTBULB, "Acender", "acende a peça escolhida (poste, lanterna, fogueira, carro...): o programa acha a lâmpada e prende a luz na peça", acesa == Some(true))).inner.clicked() {
                            acoes.acender = escolhidas.clone();
                        }
                        if ui.add_enabled_ui(principal.is_some(), |ui| botao(ui, icone::STACK, "Acender iguais", "acende todas as peças do mesmo modelo que a escolhida (todos os postes da rua)", false)).inner.clicked() {
                            if let Some(p) = &principal {
                                acoes.acender = doc.cena.mundo.pecas.iter().filter(|x| x.modelo == p.modelo).map(|x| x.id.clone()).collect();
                            }
                        }
                        if ui.add_enabled_ui(acesa.is_some(), |ui| botao(ui, icone::POWER, if acesa == Some(false) { "Ligar" } else { "Desligar" }, "liga ou desliga a luz sem tirar ela da peça", false)).inner.clicked() {
                            acoes.ligar = Some((escolhidas.clone(), acesa == Some(false)));
                        }
                        if botao(ui, icone::CROSSHAIR, "Escolher ponto", "você escolhe de onde a luz sai: clique neste botão e depois no ponto da peça (qualquer peça). Shift+clique põe mais pontos na mesma peça · botão direito sai", matches!(modo.0, Modo::PontoDeLuz)).clicked() {
                            modo.0 = if matches!(modo.0, Modo::PontoDeLuz) { Modo::Normal } else { Modo::PontoDeLuz };
                        }
                        if ui.add_enabled_ui(acesa.is_some(), |ui| botao(ui, icone::TRASH, "Tirar luz", "tira a luz da peça escolhida", false)).inner.clicked() {
                            acoes.tirar_luz = escolhidas.clone();
                        }
                        if botao(ui, icone::LAMP_PENDANT, "Luz solta", "luz que não fica presa em peça (loja acesa, cobertura do posto, celular): abre Clima e luzes", false).clicked() {
                            pc.ambiente.aberta = true;
                        }
                    });
                }
                Aba::Unreal => {
                    grupo(ui, "Mandar", |ui| {
                        if botao(ui, icone::GAME_CONTROLLER, "Mandar para a Unreal", "faz o pacote desta cena para a Unreal Engine: terreno (mapa de altura para o Landscape), peças nos lugares e câmeras dos planos. Na Unreal, rode unreal/importar_criador.py (ou peça à IA)", false).clicked() {
                            let pasta = crate::unreal::pasta_do_pacote(&config, &doc);
                            match crate::unreal::exportar(&doc.cena, &pasta) {
                                Ok(v) => registro.add(format!("Pacote para a Unreal pronto: {} peças, {} terreno(s), {} câmera(s) em {}", v["pecas"], v["terrenos"], v["cameras"], pasta.display())),
                                Err(e) => registro.add(format!("Unreal: {e}")),
                            }
                        }
                        let pasta = crate::unreal::pasta_do_pacote(&config, &doc);
                        if ui.add_enabled_ui(pasta.exists(), |ui| botao(ui, icone::FOLDER_OPEN, "Pasta", &pasta.display().to_string(), false)).inner.clicked() {
                            crate::inicio::abrir_no_windows(&pasta);
                        }
                    });
                }
                Aba::Blender => {
                    grupo(ui, "Trazer", |ui| {
                        acoes.blender_trazer |= botao(ui, icone::DOWNLOAD_SIMPLE, "Trazer cena", "traz uma cena de um arquivo .blend para o Criador", false).clicked();
                        acoes.blender_atualizar |= ui
                            .add_enabled_ui(origem_blender.0.is_some() && origem_blender.1.is_some(), |ui| {
                                botao(ui, icone::ARROWS_CLOCKWISE, "Atualizar", "traz de novo os modelos e as animações do Blender; suas posições, fichas, planos e peças novas ficam", false)
                            })
                            .inner
                            .clicked();
                    });
                    grupo(ui, "Mandar", |ui| {
                        acoes.blender_mandar |= botao(ui, icone::UPLOAD_SIMPLE, "Mandar cena", "monta esta cena no Blender, num arquivo novo (o original nunca é sobrescrito)", false).clicked();
                        acoes.blender_abrir |= ui
                            .add_enabled_ui(ultimo_blend.is_some(), |ui| botao(ui, icone::ARROW_SQUARE_OUT, "Abrir no Blender", ultimo_blend.as_deref().unwrap_or("o último .blend mandado (ainda nenhum)"), false))
                            .inner
                            .clicked();
                    });
                    grupo(ui, "Ao vivo", |ui| {
                        ui.vertical(|ui| {
                            ui.add_space(12.0);
                            if pc.vivo.conectado() {
                                ui.colored_label(egui::Color32::from_rgb(90, 200, 120), format!("{} ligado", icone::BROADCAST));
                            } else {
                                ui.weak(format!("{} desligado", icone::BROADCAST)).on_hover_text("no Blender: barra lateral (N) › Criador › Ao vivo com o Criador");
                            }
                        });
                    });
                }
                Aba::Ajuda => {
                    grupo(ui, "Aprender", |ui| {
                        if botao(ui, icone::KEYBOARD, "Atalhos", "teclas e cliques", est.ajuda).clicked() {
                            est.ajuda = !est.ajuda;
                        }
                        if botao(ui, icone::BOOK_OPEN, "Guia", "abre o LEIA-ME do programa", false).clicked() {
                            acoes.guia = Some("LEIA-ME.md");
                        }
                        if botao(ui, icone::MAP_TRIFOLD, "Guia de cenários", "como montar um lugar rápido (o plano de ação da IA)", false).clicked() {
                            acoes.guia = Some("CENARIOS.md");
                        }
                    });
                    grupo(ui, "Arquivos", |ui| {
                        acoes.pasta_das_cenas |= botao(ui, icone::FOLDER, "Pasta das cenas", "abre a pasta onde as cenas ficam guardadas", false).clicked();
                    });
                }
            }
        });
    });
    areas.push(topo.response.rect);

    // ------------------------------------------------------------ tela inicial (projetos recentes)
    if pc.cen.inicio.aberta {
        let Personagens { cen, mini, asset_server, .. } = &mut pc;
        let pedidos = crate::inicio::tela(&mut raiz, &mut cen.inicio, &config, &doc.caminho, mini, asset_server, &mut contexts);
        acoes.novo |= pedidos.novo;
        acoes.abrir |= pedidos.abrir_dialogo;
        if pedidos.abrir.is_some() {
            acoes.abrir_arquivo = pedidos.abrir;
        }
        if pedidos.guia.is_some() {
            acoes.guia = pedidos.guia;
        }
        acoes.pasta_das_cenas |= pedidos.pasta;
        if pedidos.continuar {
            cen.inicio.aberta = false;
        }
        if pedidos.cenarios {
            cen.inicio.aberta = false;
            cen.inicio.aba = Aba::Cenario;
            cen.lib.aberto = true;
        }
    }

    // ------------------------------------------------------------ o que os botões pediram
    if acoes.novo {
        if doc.modificado() {
            let _ = doc.salvar();
        }
        let caminho = proximo_caminho_livre(&config.pasta_cenas);
        doc.trocar(Cena::default(), caminho.clone());
        let _ = doc.salvar();
        selecao.so(None);
        modo.0 = Modo::Normal;
        config.cena_inicial = caminho.display().to_string();
        let _ = config.salvar();
        registro.add(format!("Nova cena: {}", caminho.display()));
        pc.cen.inicio.aberta = false;
        pc.cen.inicio.aba = Aba::Construir;
    }
    if acoes.abrir {
        acoes.abrir_arquivo = rfd::FileDialog::new().add_filter("Cena", &["cena", "json"]).set_directory(&config.pasta_cenas).pick_file();
    }
    if let Some(arq) = acoes.abrir_arquivo.take() {
        match Cena::ler(&arq) {
            Ok(c) => {
                if doc.modificado() {
                    let _ = doc.salvar();
                }
                doc.trocar(c, arq.clone());
                selecao.so(None);
                modo.0 = Modo::Normal;
                config.cena_inicial = arq.display().to_string();
                let _ = config.salvar();
                registro.add(format!("Aberta: {}", arq.display()));
                pc.cen.inicio.aberta = false;
            }
            Err(e) => registro.add(e),
        }
    }
    if acoes.salvar {
        match doc.salvar() {
            Ok(()) => registro.add(format!("Salvo em {}", doc.caminho.display())),
            Err(e) => registro.add(format!("Erro ao salvar: {e}")),
        }
    }
    if acoes.salvar_como {
        if let Some(arq) = rfd::FileDialog::new().add_filter("Cena", &["cena"]).set_directory(&config.pasta_cenas).save_file() {
            let arq = if arq.extension().is_none() { arq.with_extension("cena") } else { arq };
            doc.caminho = arq.clone();
            match doc.salvar() {
                Ok(()) => {
                    config.cena_inicial = arq.display().to_string();
                    let _ = config.salvar();
                    registro.add(format!("Salvo em {}", arq.display()));
                }
                Err(e) => registro.add(format!("Erro ao salvar: {e}")),
            }
        }
    }
    if acoes.blender_trazer {
        if let Some(arq) = rfd::FileDialog::new().add_filter("Blender", &["blend"]).pick_file() {
            crate::ponte::listar(&tarefas, &config, &arq.display().to_string(), None);
            registro.add(format!("Lendo as cenas de {}…", arq.display()));
        }
    }
    if acoes.blender_atualizar {
        if let (Some(arq), Some(cena)) = (&origem_blender.0, &origem_blender.1) {
            crate::ponte::trazer_com(&tarefas, &config, arq, cena, false, true, None);
            registro.add(format!("Atualizando '{cena}' do Blender…"));
        }
    }
    if acoes.blender_mandar {
        bl.enviar_aberto = true;
        bl.base = doc.cena.blender.get("arquivo").and_then(|v| v.as_str()).unwrap_or("").to_string();
        bl.cena_destino = doc.cena.blender.get("cena").and_then(|v| v.as_str()).unwrap_or("").to_string();
        bl.previa = true;
    }
    if acoes.blender_abrir {
        if let Some(saida) = &ultimo_blend {
            if let Err(e) = crate::ponte::abrir_no_blender(&config, saida) {
                registro.add(format!("Não consegui abrir o Blender: {e}"));
            }
        }
    }
    if !acoes.acender.is_empty() {
        let tipos: Vec<String> = acoes.acender.iter().map(|id| doc.cena.peca(id).and_then(|p| catalogo.por_id(&p.modelo)).map(|i| i.tipo.clone()).unwrap_or_default()).collect();
        let (mut feitas, mut erro) = (0, None);
        let nada = serde_json::json!({});
        doc.editar(|c| {
            for (id, tipo) in acoes.acender.iter().zip(&tipos) {
                // peça que já tem luz só é ligada; a que não tem ganha a luz do jeito que combina com o modelo
                match crate::luzes::acender(c, id, None, tipo, &nada) {
                    Ok(_) => feitas += 1,
                    Err(e) => erro = Some(e),
                }
            }
        });
        let claro = crate::clima::da_cena(&doc.cena, &config).sol_forca > 3000.0;
        registro.add(match erro {
            Some(e) if feitas == 0 => format!("Não consegui acender: {e}"),
            _ if claro => format!("{feitas} peça(s) acesa(s). De dia a luz aparece pouco: escolha um clima de noite para ver."),
            _ => format!("{feitas} peça(s) acesa(s)"),
        });
    }
    if let Some((ids, ligada)) = acoes.ligar.take() {
        doc.editar(|c| {
            for id in &ids {
                crate::luzes::ligar(c, id, ligada);
            }
        });
        registro.add(if ligada { "Luz ligada" } else { "Luz desligada" });
    }
    if !acoes.tirar_luz.is_empty() {
        doc.editar(|c| {
            for id in &acoes.tirar_luz {
                crate::luzes::apagar(c, id);
            }
        });
        registro.add("Luz tirada da peça");
    }
    if let Some(qual) = acoes.guia {
        // os guias ficam na pasta do projeto, um nível acima das cenas
        let raiz_do_projeto = std::path::Path::new(&config.pasta_cenas).parent().map(|p| p.to_path_buf()).unwrap_or_default();
        crate::inicio::abrir_no_windows(&raiz_do_projeto.join(qual));
    }
    if acoes.pasta_das_cenas {
        crate::inicio::abrir_no_windows(std::path::Path::new(&config.pasta_cenas));
    }
    if pc.cen.inicio.aberta {
        // com a tela inicial na frente, o mouse e o teclado não mexem na cena de trás
        mouse_ui.ponteiro = true;
        mouse_ui.teclado = true;
        return Ok(());
    }

    // ------------------------------------------------------------ barra de baixo
    let baixo = egui::Panel::bottom("baixo").show(&mut raiz, |ui| {
        ui.horizontal(|ui| {
            let dica = match &modo.0 {
                Modo::Colocar { .. } => "Clique para pôr · R gira · Shift+clique põe vários · Alt solta da grade · Esc cancela",
                Modo::Arrastar { .. } => "Arrastando · Alt solta da grade",
                Modo::ArrastarAlca { .. } => "Arrastando o membro: o cotovelo/joelho dobra sozinho",
                Modo::GirarOsso { .. } => "Girando a articulação: rode o mouse em volta dela (Shift: outros eixos)",
                Modo::Esticar { .. } => "Esticando: Repartir põe cópias lado a lado (num grupo) · Inteiro estica o modelo · Alt solta da grade",
                Modo::Caixa { .. } => "Selecionando: solte o botão para escolher as peças dentro da caixa (Ctrl soma)",
                Modo::PontoDeLuz => "Escolher ponto da luz: clique no lugar da peça de onde a luz sai · Shift+clique põe mais pontos · botão direito ou Esc sai",
                Modo::Pincel => "Pincel de formato: clique na peça que recebe altura, giro e tamanho · Shift continua · botão direito sai",
                Modo::AreaDoChao { .. } => "Desenhando a área: clique no chão marcando o contorno (dois cantos = retângulo) · Backspace volta um ponto · botão direito ou Enter termina · Esc cancela",
                Modo::Trilha { .. } => "Desenhando a trilha: clique no chão para cada ponto · botão direito ou Enter termina",
                Modo::Esculpir => "Esculpindo o terreno: segure o botão e passe o mouse · Rampa: aperte, arraste e solte · tamanho e força na faixa · Ctrl+Z desfaz · Esc sai",
                Modo::Normal if selecao.id.is_some() => "Arraste para mover (as pontas encaixam) · puxe as bolinhas das pontas para esticar · Ctrl+G agrupa · Alt+clique pega uma do grupo · Ctrl+C/Ctrl+V cola ao lado",
                Modo::Normal => "Escolha algo no catálogo · botão direito gira a câmera · meio move · roda aproxima",
            };
            ui.label(dica);
            for (id, desc, prog) in tarefas.rodando() {
                ui.separator();
                ui.spinner();
                ui.label(format!("Blender #{id}: {desc} — {prog}"));
            }
            ui.separator();
            if let Some(u) = registro.ultima() {
                ui.weak(u);
            }
        });
    });
    areas.push(baixo.response.rect);

    // ------------------------------------------------------------ vídeo dos planos (modo Assistir)
    if est.assistir {
        let Personagens { mini, asset_server, tempo, .. } = &mut pc;
        let faixa = egui::Panel::bottom("assistir").resizable(true).default_size(236.0).show(&mut raiz, |ui| {
            painel_assistir(ui, &mut est, &mut doc, tempo, &mut registro, &orbita, &config, mini, asset_server, &mut contexts);
        });
        areas.push(faixa.response.rect);
    }

    // ------------------------------------------------------------ catálogo
    let esquerda = egui::Panel::left("catalogo").resizable(true).default_size(300.0).show(&mut raiz, |ui| {
        ui.heading("Catálogo");
        ui.add(egui::TextEdit::singleline(&mut est.busca).hint_text("buscar (em inglês: bench, lamp, car…)"));
        ui.horizontal_wrapped(|ui| {
            for (tipo, nome) in ABAS {
                if ui.selectable_label(est.aba == *tipo, *nome).clicked() {
                    est.aba = tipo.to_string();
                }
            }
        });
        let kit_atual = if est.kit.is_empty() { "Todos os kits".to_string() } else { catalogo.titulo_kit(&est.kit).unwrap_or(&est.kit).to_string() };
        egui::ComboBox::from_id_salt("kit").selected_text(kit_atual).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
            if ui.selectable_label(est.kit.is_empty(), "Todos os kits").clicked() {
                est.kit.clear();
            }
            for k in &catalogo.kits {
                if ui.selectable_label(est.kit == k.id, &k.titulo).clicked() {
                    est.kit = k.id.clone();
                }
            }
        });
        if ui.button("Importar arquivo 3D…").on_hover_text("GLB, glTF, FBX, OBJ, PLY, STL, USD, Alembic, .blend, .bbmodel (Blockbench)").clicked() {
            let exts: Vec<&str> = crate::conversao::FORMATOS.iter().copied().chain(["glb"]).collect();
            if let Some(arq) = rfd::FileDialog::new().add_filter("3D", &exts).pick_file() {
                let s = arq.display().to_string();
                if !config.arquivos_importados.contains(&s) {
                    config.arquivos_importados.push(s.clone());
                    let _ = config.salvar();
                }
                *catalogo = Catalogo::carregar_com(&config);
                if crate::conversao::precisa_converter(&arq) {
                    match crate::conversao::converter(&tarefas, &config, &s, serde_json::json!({"colocar": true}), None) {
                        Ok(_) => registro.add(format!("Convertendo {s}…")),
                        Err(e) => registro.add(e),
                    }
                } else {
                    modo.0 = Modo::Colocar { item_id: format!("arquivo:{s}"), arquivo: s, giro: 0.0 };
                }
                est.aba = "meus".into();
            }
        }
        let itens = catalogo.filtrar(&est.busca, &est.aba, &est.kit);
        ui.horizontal(|ui| {
            ui.weak(format!("{} modelos", itens.len()));
            let n = pc.mini.na_fila();
            if n > 0 {
                ui.spinner();
                ui.weak(format!("{n} fotos"));
            }
            let falhas = pc.mini.estado.values().filter(|e| matches!(e, crate::miniaturas::EstadoMini::Falhou)).count();
            if falhas > 0 && ui.small_button("↻").on_hover_text(format!("{falhas} fotos não vieram: tentar de novo")).clicked() {
                pc.mini.tentar_de_novo();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.selectable_value(&mut est.catalogo_lista, true, "☰ lista");
                ui.selectable_value(&mut est.catalogo_lista, false, "▦ imagens");
            });
        });
        for a in &catalogo.avisos {
            ui.colored_label(egui::Color32::from_rgb(230, 170, 60), a);
        }
        ui.separator();
        let colocando = match &modo.0 {
            Modo::Colocar { item_id, .. } => Some(item_id.clone()),
            _ => None,
        };
        let mut clicado: Option<crate::catalogo::Item> = None;
        if !est.catalogo_lista {
            // grade de miniaturas, como o catálogo de compras do The Sims
            let lado = 84.0;
            let colunas = ((ui.available_width() / (lado + 8.0)).floor() as usize).max(1);
            let linhas = itens.len().div_ceil(colunas);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, lado + 26.0, linhas, |ui, faixa| {
                for linha in faixa {
                    ui.horizontal(|ui| {
                        for item in itens.iter().skip(linha * colunas).take(colunas) {
                            let marcado = colocando.as_deref() == Some(item.id.as_str());
                            if cartao_do_item(ui, item, marcado, lado, &mut pc, &mut contexts, &catalogo).clicked() {
                                clicado = Some((*item).clone());
                            }
                        }
                    });
                }
            });
        }
        let altura = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        if est.catalogo_lista {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, altura, itens.len(), |ui, faixa| {
            for item in &itens[faixa] {
                let marcado = colocando.as_deref() == Some(item.id.as_str());
                let rotulo = if item.converter { format!("{}  · converter", item.titulo) } else { item.titulo.clone() };
                let r = ui.selectable_label(marcado, rotulo).on_hover_ui(|ui| {
                    ui.label(format!("id: {}", item.id));
                    ui.label(format!("tipo: {}", crate::catalogo::nome_aba(&item.tipo)));
                    if let Some(k) = item.kit.as_deref().and_then(|k| catalogo.titulo_kit(k)) {
                        ui.label(format!("kit: {k}"));
                    }
                    if let Some(t) = item.triangulos {
                        ui.label(format!("{t} triângulos"));
                    }
                });
                if r.clicked() {
                    clicado = Some((*item).clone());
                }
            }
        });
        }
        if let Some(item) = clicado {
            if item.converter {
                // primeira vez: converte e já entra no modo de pôr
                let original = item.original.clone().unwrap_or_default();
                match crate::conversao::converter(&tarefas, &config, &original, serde_json::json!({"colocar": true}), None) {
                    Ok(_) => registro.add(format!("Convertendo {original}…")),
                    Err(e) => registro.add(e),
                }
            } else {
                modo.0 = Modo::Colocar { item_id: item.id.clone(), arquivo: item.arquivo.clone(), giro: 0.0 };
            }
            selecao.so(None);
        }
    });
    areas.push(esquerda.response.rect);

    // ------------------------------------------------------------ cena e peça
    let mut mudou_algo = false;
    let direita = egui::Panel::right("cena").resizable(true).default_size(290.0).show(&mut raiz, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            crate::arvore::lista(ui, &mut doc, &mut selecao, &mut registro);
            ui.separator();

            if selecao.quantas() > 1 {
                painel_varias(ui, &mut doc, &mut selecao, &mut registro, &mut pc.formato);
                ui.separator();
            }
            if let Some(id) = selecao.id.clone() {
                if let Some(original) = doc.cena.peca(&id).cloned() {
                    let mut p = original.clone();
                    ui.heading(if selecao.quantas() > 1 { "Peça principal" } else { "Peça" });
                    egui::Grid::new("peca").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                        ui.label("Nome");
                        ui.text_edit_singleline(&mut p.nome);
                        ui.end_row();
                        ui.label("Id");
                        ui.monospace(&p.id);
                        ui.end_row();
                        ui.label("Modelo");
                        ui.monospace(&p.modelo).on_hover_text(&p.arquivo);
                        ui.end_row();
                        for (i, eixo) in ["X", "Y", "Z (altura)"].iter().enumerate() {
                            ui.label(*eixo);
                            ui.add(egui::DragValue::new(&mut p.pos[i]).speed(0.02).suffix(" m").max_decimals(3));
                            ui.end_row();
                        }
                        ui.label("Giro");
                        ui.add(egui::DragValue::new(&mut p.giro[2]).speed(1.0).suffix("°").max_decimals(1));
                        ui.end_row();
                        ui.label("Escala");
                        ui.add(egui::DragValue::new(&mut p.escala).speed(0.01).range(0.0001..=10000.0).clamp_existing_to_range(false).max_decimals(4));
                        ui.end_row();
                        ui.label("Esticar").on_hover_text("quanto a peça está esticada em cada eixo dela (1 = normal); puxe as alças das pontas");
                        ui.horizontal(|ui| {
                            for (i, e) in ["X", "Y", "Z"].iter().enumerate() {
                                ui.add(egui::DragValue::new(&mut p.esticar[i]).speed(0.01).range(0.01..=1000.0).clamp_existing_to_range(false).prefix(format!("{e} ")).max_decimals(3));
                            }
                            if p.esticar != [1.0; 3] && ui.small_button("1").on_hover_text("volta ao tamanho normal").clicked() {
                                p.esticar = [1.0; 3];
                            }
                        });
                        ui.end_row();
                        if pc.animacoes.iter().any(|(pid, a)| pid.0 == id && crate::movimentos::abre(a)) {
                            ui.label("Aberto").on_hover_text("portas, tampas e gavetas do objeto (0 = fechado, 1 = aberto). Num plano, a ação \"abrir\" ou \"fechar\" abre na hora certa");
                            let mut v = crate::movimentos::aberto(&p);
                            if ui.add(egui::Slider::new(&mut v, 0.0..=1.0).fixed_decimals(2)).changed() {
                                crate::movimentos::por_aberto(&mut p, v);
                            }
                            ui.end_row();
                        }
                        ui.label("Coleção");
                        let mut col = p.colecao.clone().unwrap_or_default();
                        if ui.add(egui::TextEdit::singleline(&mut col).hint_text("no Blender")).changed() {
                            p.colecao = if col.is_empty() { None } else { Some(col) };
                        }
                        ui.end_row();
                        if crate::cenarios::eh_terreno(&p) {
                            ui.label("Travado");
                            let mut t = p.travado();
                            if ui.checkbox(&mut t, "o mouse não arrasta").on_hover_text("terreno travado: clicar nele é como clicar no vazio (começa a caixa de seleção) e ele nunca vai junto num arrasto. Desmarque para mover com o mouse").changed() {
                                if t {
                                    p.extra.remove("travado");
                                } else {
                                    p.extra.insert("travado".into(), serde_json::json!(false));
                                }
                            }
                            ui.end_row();
                        }
                    });
                    if let Some((_, l)) = limites.iter().find(|(pid, _)| pid.0 == id) {
                        if l.prontos {
                            let t = (l.max - l.min) * doc.cena.escala_vec(&p);
                            ui.weak(format!("Tamanho: {:.2} × {:.2} × {:.2} m (largura × fundo × altura)", t.x, t.z, t.y));
                        }
                    }
                    ui.label("Notas");
                    ui.add(egui::TextEdit::multiline(&mut p.notas).desired_rows(2).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        if ui.button("Focar").clicked() {
                            orbita.foco = crate::cena::blender_para_bevy(p.pos);
                        }
                        if ui.button("Duplicar").clicked() {
                            let mut novo = String::new();
                            doc.editar(|c| {
                                let mut q = original.clone();
                                novo = c.novo_id();
                                q.id = novo.clone();
                                q.pos[0] += 1.0;
                                c.mundo.pecas.push(q);
                            });
                            selecao.so(Some(novo));
                        }
                        if ui.button("Apagar").clicked() {
                            doc.editar(|c| c.mundo.pecas.retain(|x| x.id != id));
                            registro.add(format!("Você apagou {} ({id})", original.nome));
                            selecao.so(None);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tamanho");
                        if ui.small_button("−10%").clicked() {
                            p.escala = (p.escala / 1.1).max(0.0001);
                        }
                        if ui.small_button("+10%").clicked() {
                            p.escala = (p.escala * 1.1).min(10000.0);
                        }
                        if ui.small_button("×2").clicked() {
                            p.escala = (p.escala * 2.0).min(10000.0);
                        }
                        if ui.small_button("½").clicked() {
                            p.escala = (p.escala * 0.5).max(0.0001);
                        }
                    });
                    if let Some(g) = p.grupo.clone() {
                        ui.horizontal(|ui| {
                            let n = doc.cena.membros(&id).len();
                            ui.label(format!("No grupo {g} ({n} peças)")).on_hover_text("clique numa peça pega o grupo; Alt+clique pega só ela");
                            if ui.small_button("Tirar do grupo").clicked() {
                                p.grupo = None;
                            }
                        });
                    }
                    painel_pincel(ui, &p, &mut modo, &mut pc.formato, &mut registro);
                    ui.separator();
                    let tipo_do_catalogo = catalogo.por_id(&p.modelo).map(|i| i.tipo.clone()).unwrap_or_default();
                    if let Some(recado) = crate::luzes::painel(ui, &mut p, &tipo_do_catalogo, &mut modo.0) {
                        registro.add(recado);
                    }
                    ui.separator();
                    if let Some(fid) = p.ficha.clone() {
                        ui.horizontal(|ui| {
                            ui.label(format!("Personagem: {}", doc.cena.ficha(&fid).map(|f| f.nome.as_str()).unwrap_or(&fid)));
                            if ui.small_button("editar").clicked() {
                                est.elenco_aberto = true;
                                est.ficha_sel = Some(fid.clone());
                            }
                        });
                    }
                    if pc.esqueletos.iter().any(|pid| pid.0 == id) {
                        if ui.button("Abrir o criador de poses").on_hover_text("girar cada articulação na cena, espelhar, misturar e guardar poses").clicked() {
                            pc.criador.aberto = true;
                        }
                        painel_pose(ui, &mut p, &mut pc.bib, &mut est, &mut registro);
                        let preparado = p.ficha.as_deref().and_then(|f| doc.cena.ficha(f)).is_some_and(crate::atuacao::esta_preparado);
                        ui.separator();
                        ui.heading("Rosto e movimento");
                        if !preparado {
                            ui.weak("Este personagem ainda não tem rosto nem movimentos: abra 'editar' (Personagens) e clique em 'Instalar rosto e movimentos'.");
                        } else {
                            let mut pose = p.pose.clone().unwrap_or_default();
                            ui.horizontal(|ui| {
                                ui.label("Expressão");
                                if let Some(e) = escolher_expressao(ui, "expr_peca", pose.expressao.as_deref(), &pc.atuacao, "neutro") {
                                    pose.expressao = e;
                                }
                            });
                            if pose.expressao.is_some() {
                                let mut i = pose.intensidade.unwrap_or(1.0);
                                if ui.add(egui::Slider::new(&mut i, 0.0..=1.0).text("intensidade")).on_hover_text("0,25 sutil · 0,5 moderada · 0,75 forte · 1 exagerada").changed() {
                                    pose.intensidade = Some(i);
                                }
                            }
                            if p.pose.clone().unwrap_or_default() != pose {
                                p.pose = Some(pose);
                            }
                            ui.horizontal(|ui| {
                                ui.label("Ver movimento");
                                let vendo = pc.previa.peca.as_deref() == Some(id.as_str());
                                let atual = if vendo { Some(pc.previa.movimento.trim_start_matches("MV_").to_string()) } else { None };
                                if let Some(m) = escolher_movimento(ui, "mov_peca", atual.as_deref(), &pc.atuacao, "parado") {
                                    match m {
                                        Some(m) => {
                                            pc.previa.movimento = pc.atuacao.movimento(&m).map(|x| x.acao.clone()).unwrap_or(m);
                                            pc.previa.peca = Some(id.clone());
                                            pc.previa.desde = -1.0;
                                        }
                                        None => pc.previa.peca = None,
                                    }
                                }
                                if vendo && ui.small_button("■ parar").clicked() {
                                    pc.previa.peca = None;
                                }
                            });
                        }
                    }
                    let item_original = catalogo.por_id(&p.modelo).filter(|i| !matches!(i.tipo.as_str(), "meus" | "blender")).cloned();
                    if let Some(item) = item_original {
                        painel_botoes(ui, &mut p, &item, &pc.botoes, &tarefas, &config, &mut est, &mut registro);
                    }
                    if p != original && doc.cena.peca(&id).is_some() {
                        mudou_algo = true;
                        if !est.editando {
                            doc.marcar_desfazer();
                            est.editando = true;
                        }
                        // a luz mexida no painel vale para todas as peças escolhidas, não só a principal
                        let (luz_antes, luz_depois) = (original.extra.get("luz").cloned(), p.extra.get("luz").cloned());
                        let outras: Vec<(String, String)> = if luz_antes != luz_depois {
                            selecao.outros.iter().filter_map(|o| doc.cena.peca(o).map(|x| (o.clone(), catalogo.por_id(&x.modelo).map(|i| i.tipo.clone()).unwrap_or_default()))).collect()
                        } else {
                            vec![]
                        };
                        let mut junto = 0;
                        doc.mexer(|c| {
                            if let Some(alvo) = c.peca_mut(&id) {
                                *alvo = p;
                            }
                            junto = crate::luzes::repetir_nas_outras(c, &outras, luz_antes.as_ref(), luz_depois.as_ref());
                        });
                        if junto > 0 && (luz_antes.is_none() || luz_depois.is_none()) {
                            registro.add(format!("A luz valeu também para as outras {junto} peça(s) escolhida(s)"));
                        }
                    }
                }
            } else {
                ui.weak("Clique numa peça para ver e mudar os detalhes dela.");
            }

            ui.separator();
            ui.heading("Notas da cena");
            ui.weak("O que é para fazer aqui. A IA lê e escreve neste campo.");
            let mut notas = doc.cena.notas.clone();
            let r = ui.add(egui::TextEdit::multiline(&mut notas).desired_rows(6).desired_width(f32::INFINITY));
            if notas != doc.cena.notas {
                if !est.editando_notas {
                    doc.marcar_desfazer();
                    est.editando_notas = true;
                }
                doc.mexer(|c| c.notas = notas);
            }
            if !r.has_focus() {
                est.editando_notas = false;
            }
        });
    });
    areas.push(direita.response.rect);

    if !mudou_algo && !ctx.egui_is_using_pointer() && ctx.memory(|m| m.focused().is_none()) {
        est.editando = false;
    }

    // ------------------------------------------------------------ Blender: escolher cena para trazer
    if let Some((arquivo, cenas)) = bl.escolher_cena.clone() {
        let mut aberta = true;
        let mut fechar = false;
        egui::Window::new("Trazer do Blender").open(&mut aberta).collapsible(false).show(&ctx, |ui| {
            ui.label(format!("Arquivo: {arquivo}"));
            ui.weak("Escolha a cena. Cada objeto vira uma peça; o arquivo do Blender não é alterado.");
            ui.separator();
            for c in &cenas {
                let nome = c["nome"].as_str().unwrap_or("");
                let n = c["objetos"].as_u64().unwrap_or(0);
                if ui.button(format!("{nome}  ({n} objetos)")).clicked() {
                    crate::ponte::trazer(&tarefas, &config, &arquivo, nome, true, None);
                    registro.add(format!("Trazendo '{nome}' do Blender…"));
                    fechar = true;
                }
            }
        });
        if !aberta || fechar {
            bl.escolher_cena = None;
        }
    }

    // ------------------------------------------------------------ Blender: mandar
    if bl.enviar_aberto {
        let mut aberta = true;
        let mut mandar = false;
        egui::Window::new("Mandar para o Blender").open(&mut aberta).collapsible(false).show(&ctx, |ui| {
            ui.weak("Monta esta cena no Blender e salva num arquivo .blend NOVO. O arquivo de base nunca é sobrescrito.");
            ui.horizontal(|ui| {
                ui.label("Base:");
                ui.add(egui::TextEdit::singleline(&mut bl.base).hint_text("vazio = arquivo novo").desired_width(320.0));
                if ui.button("…").clicked() {
                    if let Some(a) = rfd::FileDialog::new().add_filter("Blender", &["blend"]).pick_file() {
                        bl.base = a.display().to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Cena no Blender:");
                ui.add(egui::TextEdit::singleline(&mut bl.cena_destino).hint_text("vazio = a cena ativa").desired_width(200.0));
            });
            ui.checkbox(&mut bl.previa, "Renderizar uma prévia do mesmo ângulo da janela");
            ui.add_enabled(!doc.cena.planos.is_empty(), egui::Checkbox::new(&mut bl.planos, "Renderizar começo, meio e fim de cada plano (9:16)"));
            ui.weak(format!("Sai em: {}", config.pasta_blender_saida));
            if ui.button("Mandar").clicked() {
                mandar = true;
            }
            if let Some(r) = &bl.ultimo_envio {
                ui.separator();
                ui.label(format!("Último: {}", r["saida"].as_str().unwrap_or("")));
                ui.horizontal(|ui| {
                    if let Some(s) = r["saida"].as_str() {
                        if ui.button("Abrir no Blender").clicked() {
                            let _ = crate::ponte::abrir_no_blender(&config, s);
                        }
                    }
                    if let Some(p) = r["previa"].as_str() {
                        if ui.button("Ver prévia").clicked() {
                            crate::ponte::abrir_no_sistema(p);
                        }
                    }
                    if let Some(p) = r["folha"].as_str() {
                        if ui.button("Ver quadros dos planos").clicked() {
                            crate::ponte::abrir_no_sistema(p);
                        }
                    }
                });
            }
        });
        if mandar {
            let pedido = crate::ponte::PedidoEnvio {
                base: Some(bl.base.clone()),
                cena_destino: Some(bl.cena_destino.clone()),
                saida: None,
                previa: bl.previa,
                renderizar_planos: bl.planos,
            };
            match crate::ponte::enviar(&tarefas, &config, &mut doc, &orbita, pedido, None) {
                Ok(_) => registro.add("Mandando para o Blender…"),
                Err(e) => registro.add(format!("Não deu para mandar: {e}")),
            }
        }
        bl.enviar_aberto = aberta;
    }

    // ------------------------------------------------------------ caixa azul de seleção
    if let Some((a, b)) = pc.caixa.0 {
        let r = egui::Rect::from_min_max(egui::pos2(a.x, a.y), egui::pos2(b.x, b.y));
        let pintor = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("caixa_selecao")));
        pintor.rect_filled(r, 0.0, egui::Color32::from_rgba_unmultiplied(60, 140, 255, 45));
        pintor.rect_stroke(r, 0.0, egui::Stroke::new(1.0, egui::Color32::from_rgb(80, 160, 255)), egui::StrokeKind::Inside);
    }

    // ------------------------------------------------------------ quadro 9:16 da câmera do plano
    if pc.tempo.vista && pc.tempo.plano.is_some() {
        moldura_9x16(&raiz, &areas);
    }

    // ------------------------------------------------------------ planos (direção)
    if est.planos_aberto {
        janela_planos(&ctx, &mut est, &mut doc, &mut modo, &mut orbita, &mut registro, &mut pc);
    }

    // ------------------------------------------------------------ cenários prontos, clima e luzes
    if pc.cen.lib.aberto {
        let Personagens { cen, mini, asset_server, .. } = &mut pc;
        crate::cenarios::janela(&ctx, cen, &mut doc, &mut config, &mut registro, orbita.foco, mini, asset_server, &mut contexts);
    }
    if pc.areas.aberta {
        crate::areas::janela(&ctx, &mut pc.areas, &mut doc, &mut modo.0);
    }
    if pc.ambiente.aberta {
        crate::ambiente::janela(&ctx, &mut pc.ambiente, &mut doc, &config, &mut registro, orbita.foco);
        if let Some(leve) = pc.ambiente.pedir_janela_leve.take() {
            config.janela_leve = leve;
            let _ = config.salvar();
            registro.add(if leve { "Janela leve: a foto e o vídeo continuam caprichados" } else { "Janela caprichada de novo" });
        }
    }
    if pc.gravacao.sons_aberto {
        let mut aberta = true;
        crate::sons::janela(&ctx, &mut aberta, &mut doc, &config, &mut registro, &pc.tempo);
        pc.gravacao.sons_aberto = aberta;
    }

    // ------------------------------------------------------------ criador de poses
    if pc.criador.aberto {
        let alvo = selecao.id.clone().filter(|id| pc.esqueletos.iter().any(|pid| &pid.0 == id));
        let Personagens { criador, bib, .. } = &mut pc;
        crate::poses::janela(&ctx, criador, &mut doc, bib, &mut registro, alvo);
    }

    // ------------------------------------------------------------ personagens ("Criar um Sim")
    if est.elenco_aberto {
        janela_elenco(&ctx, &mut est, &mut doc, &mut modo, &mut selecao, &mut registro, &catalogo, &mut pc, &tarefas, &config, &mut contexts);
    }

    // ------------------------------------------------------------ ajuda
    if est.ajuda {
        let mut aberta = true;
        egui::Window::new("Atalhos").open(&mut aberta).resizable(false).show(&ctx, |ui| {
            egui::Grid::new("atalhos").num_columns(2).striped(true).show(ui, |ui| {
                for (k, d) in [
                    ("Clique no catálogo", "pega a peça (ela segue o mouse)"),
                    ("Clique na cena", "põe a peça / seleciona"),
                    ("Arrastar peça", "move, assentando no que estiver embaixo"),
                    ("R / Shift+R", "gira a peça"),
                    ("Alt", "solta da grade"),
                    ("Shift+clique", "põe várias iguais"),
                    ("Delete", "apaga"),
                    ("Ctrl+D", "duplica"),
                    ("Ctrl+clique", "põe ou tira da seleção"),
                    ("Arrastar no vazio", "caixa azul: seleciona o que estiver dentro"),
                    ("Ctrl+A", "seleciona tudo"),
                    ("Ctrl+C / Ctrl+V", "copia e cola (1 m para o lado)"),
                    ("+ / −", "aumenta / diminui o tamanho em 10%"),
                    ("Ctrl+Shift+C / V", "pincel de formato: copia / aplica altura, giro e tamanho"),
                    ("Ctrl+Z / Ctrl+Y", "desfaz / refaz"),
                    ("Ctrl+S", "salva"),
                    ("F", "foca na peça"),
                    ("Esc", "cancela / tira a seleção"),
                    ("Botão direito", "gira a câmera"),
                    ("Botão do meio", "move a câmera"),
                    ("Roda", "aproxima / afasta"),
                    ("WASD / setas", "move a câmera"),
                    ("Q / E", "gira a câmera"),
                ] {
                    ui.strong(k);
                    ui.label(d);
                    ui.end_row();
                }
            });
            ui.separator();
            ui.weak(format!("Configurações: {}", std::fs::canonicalize(crate::config::caminho_config()).map(|p| p.display().to_string()).unwrap_or_default()));
        });
        est.ajuda = aberta;
    }

    // ------------------------------------------------------------ o mouse está na interface?
    let ponteiro = ctx.pointer_hover_pos();
    let em_painel = ponteiro.is_some_and(|p| areas.iter().any(|r| r.contains(p)));
    // Janelas e listas que abrem (ajuda, escolha de kit) ficam numa camada acima do fundo.
    let em_janela = ponteiro.is_some_and(|p| ctx.layer_id_at(p).is_some_and(|l| l.order != egui::Order::Background));
    mouse_ui.ponteiro = em_painel || em_janela || ctx.egui_is_using_pointer();
    mouse_ui.teclado = ctx.egui_wants_keyboard_input();
    Ok(())
}

// ================================================================ personagens

#[derive(bevy::ecs::system::SystemParam)]
pub struct Personagens<'w, 's> {
    pub vivo: Res<'w, crate::mcp::Vivo>,
    pub mini: ResMut<'w, crate::miniaturas::Miniaturas>,
    pub asset_server: Res<'w, AssetServer>,
    pub caixa: Res<'w, crate::estado::CaixaSelecao>,
    pub formato: ResMut<'w, crate::estado::Formato>,
    pub botoes: Res<'w, crate::conversao::CacheBotoes>,
    pub tempo: ResMut<'w, crate::direcao::Tempo>,
    pub conferir: ResMut<'w, crate::direcao::ConferirUi>,
    pub bib: ResMut<'w, crate::personagem::BibliotecaPoses>,
    pub corpos: ResMut<'w, crate::personagem::CacheCorpos>,
    pub esqueletos: Query<'w, 's, &'static PecaId, With<crate::personagem::Esqueleto>>,
    pub atuacao: Res<'w, crate::atuacao::Atuacao>,
    pub previa: ResMut<'w, crate::atuacao::Previa>,
    pub criador: ResMut<'w, crate::poses::CriadorPoses>,
    pub cen: crate::cenarios::CenariosUi<'w>,
    pub ambiente: ResMut<'w, crate::ambiente::JanelaAmbiente>,
    pub areas: ResMut<'w, crate::areas::JanelaAreas>,
    pub gravacao: ResMut<'w, crate::gravar::Gravacao>,
    pub modelar: ResMut<'w, crate::modelar_ui::JanelaModelar>,
    pub escultura: ResMut<'w, crate::esculpir::Escultura>,
    pub receitas: ResMut<'w, crate::receitas_ui::JanelaReceitas>,
    pub animacoes: Query<'w, 's, (&'static PecaId, &'static crate::direcao::AnimacoesAtor)>,
}

/// Lista de expressões por grupo, com a cor do grupo. Devolve a escolhida (Some(None) = neutro).
fn escolher_expressao(ui: &mut egui::Ui, sal: impl std::hash::Hash + std::fmt::Debug, atual: Option<&str>, at: &crate::atuacao::Atuacao, vazio: &str) -> Option<Option<String>> {
    let texto = atual.and_then(|c| at.expressao(c)).map(|e| format!("{} {}", e.codigo, e.nome)).unwrap_or_else(|| vazio.to_string());
    let mut escolha = None;
    egui::ComboBox::from_id_salt(sal).selected_text(texto).width(170.0).height(420.0).show_ui(ui, |ui| {
        if ui.selectable_label(atual.is_none(), vazio).clicked() {
            escolha = Some(None);
        }
        let mut grupo = "";
        for e in &at.expressoes {
            if e.grupo != grupo {
                grupo = &e.grupo;
                let cor = at.grupos.iter().find(|g| g.0 == e.grupo).map(|g| crate::config::cor_hex(&g.1).to_srgba()).map(|c| {
                    egui::Color32::from_rgb((c.red * 255.0) as u8, (c.green * 255.0) as u8, (c.blue * 255.0) as u8)
                });
                ui.separator();
                ui.colored_label(cor.unwrap_or(egui::Color32::GRAY), egui::RichText::new(grupo).strong());
            }
            let r = ui.selectable_label(atual == Some(e.codigo.as_str()), format!("{} {}", e.codigo, e.nome));
            let r = if e.nota.is_empty() { r } else { r.on_hover_text(&e.nota) };
            if r.clicked() {
                escolha = Some(Some(e.codigo.clone()));
            }
        }
    });
    escolha
}

/// Lista de movimentos por grupo (mais Walk/Run/Idle do corpo). Devolve o escolhido (Some(None) = nenhum).
fn escolher_movimento(ui: &mut egui::Ui, sal: impl std::hash::Hash + std::fmt::Debug, atual: Option<&str>, at: &crate::atuacao::Atuacao, vazio: &str) -> Option<Option<String>> {
    let mut escolha = None;
    egui::ComboBox::from_id_salt(sal).selected_text(atual.unwrap_or(vazio)).width(140.0).height(420.0).show_ui(ui, |ui| {
        if ui.selectable_label(atual.is_none(), vazio).clicked() {
            escolha = Some(None);
        }
        ui.weak("Do corpo");
        for n in ["Walk", "Run", "Idle"] {
            if ui.selectable_label(atual == Some(n), n).clicked() {
                escolha = Some(Some(n.to_string()));
            }
        }
        let mut grupo = "";
        for m in &at.movimentos {
            if m.grupo != grupo {
                grupo = &m.grupo;
                ui.separator();
                ui.strong(grupo);
            }
            let dica = format!("{:.1} s{}{}{}", m.segundos, if m.repete { ", repete" } else { "" },
                if m.expressao.is_empty() { String::new() } else { format!(", rosto {}", m.expressao) },
                if m.nota.is_empty() { String::new() } else { format!(" · {}", m.nota) });
            if ui.selectable_label(atual == Some(m.nome.as_str()), &m.nome).on_hover_text(dica).clicked() {
                escolha = Some(Some(m.nome.clone()));
            }
        }
    });
    escolha
}

/// Pose da peça selecionada: escolher da biblioteca, ajustar osso a osso, guardar como nova.
fn painel_pose(ui: &mut egui::Ui, p: &mut crate::cena::Peca, bib: &mut crate::personagem::BibliotecaPoses, est: &mut EstadoUi, registro: &mut Registro) {
    ui.separator();
    ui.heading("Pose");
    ui.weak("Arraste as bolinhas nas mãos (azul) e nos pés (laranja) na cena.");
    let mut pose = p.pose.clone().unwrap_or_default();
    let atual = pose.nome.clone().unwrap_or_else(|| "(repouso)".into());
    egui::ComboBox::from_id_salt("pose_bib").selected_text(atual).width(200.0).show_ui(ui, |ui| {
        if ui.selectable_label(pose.nome.is_none(), "(repouso)").clicked() {
            pose.nome = None;
        }
        for nome in bib.poses.keys() {
            if ui.selectable_label(pose.nome.as_deref() == Some(nome), nome).clicked() {
                pose.nome = Some(nome.clone());
            }
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Tirar ajustes").on_hover_text("volta para a pose escolhida, sem os ajustes por osso").clicked() {
            pose.ossos.clear();
            pose.loc.clear();
        }
        ui.label(format!("{} ajustes", pose.ossos.len() + pose.loc.len()));
    });
    if ui.small_button(if est.ossos_abertos { "esconder ossos" } else { "ajustar ossos (graus)" }).clicked() {
        est.ossos_abertos = !est.ossos_abertos;
    }
    if est.ossos_abertos {
        let (rot, _) = bib.resolver(Some(&pose));
        egui::Grid::new("ossos").num_columns(4).spacing([4.0, 2.0]).show(ui, |ui| {
            for osso in crate::personagem::OSSOS_EDITAVEIS {
                let mut v = rot.get(osso).copied().unwrap_or([0.0; 3]);
                let antes = v;
                ui.label(osso);
                for c in v.iter_mut() {
                    ui.add(egui::DragValue::new(c).speed(1.0).range(-180.0..=180.0).clamp_existing_to_range(false).max_decimals(0));
                }
                ui.end_row();
                if v != antes {
                    pose.ossos.insert(osso.to_string(), v);
                }
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut est.nome_pose_nova).hint_text("nome da pose").desired_width(130.0));
        if ui.add_enabled(!est.nome_pose_nova.trim().is_empty(), egui::Button::new("Guardar na biblioteca")).clicked() {
            let (rot, loc) = bib.resolver(Some(&pose));
            let ossos = rot.into_iter().filter(|(k, v)| bib.repouso.get(k) != Some(v)).collect();
            let nome = est.nome_pose_nova.trim().to_string();
            let categoria = bib.poses.get(&nome).map(|p| p.categoria.clone()).unwrap_or_default();
            bib.poses.insert(nome.clone(), crate::personagem::PoseBib { ossos, loc, categoria });
            bib.revisao += 1;
            match bib.salvar() {
                Ok(()) => registro.add(format!("Pose '{nome}' guardada em {}", bib.caminho.display())),
                Err(e) => registro.add(format!("Não consegui guardar a pose: {e}")),
            }
            est.nome_pose_nova.clear();
        }
    });
    if p.pose.as_ref() != Some(&pose) {
        p.pose = Some(pose);
    }
}

/// Janela "Personagens": a lista do elenco e o editor de ficha, como o "Criar um Sim".
#[allow(clippy::too_many_arguments)]
fn janela_elenco(
    ctx: &egui::Context,
    est: &mut EstadoUi,
    doc: &mut Doc,
    modo: &mut EstadoModo,
    selecao: &mut Selecao,
    registro: &mut Registro,
    catalogo: &Catalogo,
    pc: &mut Personagens,
    tarefas: &crate::ponte::Tarefas,
    config: &Config,
    contexts: &mut EguiContexts,
) {
    let mut aberta = true;
    egui::Window::new("Personagens").open(&mut aberta).default_width(560.0).default_height(560.0).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            // --- lista
            ui.vertical(|ui| {
                ui.set_width(150.0);
                ui.strong("Elenco");
                for f in doc.cena.elenco.clone() {
                    if ui.selectable_label(est.ficha_sel.as_deref() == Some(f.id.as_str()), &f.nome).clicked() {
                        est.ficha_sel = Some(f.id.clone());
                    }
                }
                ui.separator();
                if ui.button("+ Novo personagem").clicked() {
                    let corpo = catalogo.filtrar("", "character", "").first().map(|i| (*i).clone());
                    if let Some(item) = corpo {
                        let mut n = doc.cena.elenco.len() + 1;
                        while doc.cena.ficha(&format!("personagem{n}")).is_some() {
                            n += 1;
                        }
                        let ficha = crate::cena::Ficha {
                            id: format!("personagem{n}"),
                            nome: format!("Personagem {n}"),
                            corpo: item.id.clone(),
                            arquivo: item.arquivo.clone(),
                            cores: Default::default(),
                            ocultar: vec![],
                            altura: 1.0,
                            cabeca: 1.0,
                            acessorios: vec![],
                            notas: String::new(),
                            extra: Default::default(),
                        };
                        est.ficha_sel = Some(ficha.id.clone());
                        doc.editar(|c| c.elenco.push(ficha));
                    }
                }
            });
            ui.separator();
            // --- editor
            ui.vertical(|ui| {
                let Some(fid) = est.ficha_sel.clone() else {
                    ui.weak("Escolha um personagem ou crie um novo.");
                    return;
                };
                let Some(original) = doc.cena.ficha(&fid).cloned() else {
                    est.ficha_sel = None;
                    return;
                };
                let mut f = original.clone();
                egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                    egui::Grid::new("ficha").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                        ui.label("Nome");
                        ui.text_edit_singleline(&mut f.nome);
                        ui.end_row();
                        ui.label("Corpo");
                        let titulo = catalogo.por_id(&f.corpo).map(|i| i.titulo.clone()).unwrap_or_else(|| f.corpo.clone());
                        ui.horizontal(|ui| {
                            let foto = catalogo.por_id(&f.corpo).and_then(|i| miniatura_do_item(i, pc, contexts));
                            if let Some(t) = foto {
                                ui.add(egui::Image::new(egui::load::SizedTexture::new(t, egui::vec2(56.0, 56.0))).corner_radius(4.0));
                            }
                            ui.vertical(|ui| {
                                ui.strong(titulo);
                                let rotulo = if est.trocar_corpo { "Fechar a lista" } else { "Trocar boneco…" };
                                if ui.button(rotulo).on_hover_text("ver todos os bonecos e escolher outro corpo para este personagem").clicked() {
                                    est.trocar_corpo = !est.trocar_corpo;
                                }
                            });
                        });
                        ui.end_row();
                        ui.label("Altura");
                        ui.add(egui::Slider::new(&mut f.altura, 0.4..=1.6).clamping(egui::SliderClamping::Never).step_by(0.01));
                        ui.end_row();
                        ui.label("Cabeça");
                        ui.add(egui::Slider::new(&mut f.cabeca, 0.6..=1.6).clamping(egui::SliderClamping::Never).step_by(0.01));
                        ui.end_row();
                    });
                    if est.trocar_corpo {
                        if let Some(item) = grade_de_bonecos(ui, est, catalogo, pc, contexts, &f.corpo) {
                            f.corpo = item.id.clone();
                            f.arquivo = item.arquivo.clone();
                            f.extra.remove("corpo_original"); // corpo novo: precisa preparar de novo
                            f.cores.clear();
                            f.ocultar.clear();
                            est.trocar_corpo = false;
                            registro.add(format!("{} agora usa o corpo {}", f.nome, item.titulo));
                        }
                        ui.separator();
                    }
                    // rosto e movimentos (kits do THEIR RETURN)
                    ui.horizontal(|ui| {
                        if crate::atuacao::esta_preparado(&f) {
                            ui.label(format!("✔ Rosto ({} expressões) e {} movimentos instalados", pc.atuacao.expressoes.len(), pc.atuacao.movimentos.len()));
                        } else {
                            let rodando = tarefas.rodando().iter().any(|t| t.1 == format!("preparar {}", f.id));
                            if rodando {
                                ui.spinner();
                                ui.label("instalando no Blender…");
                            } else if ui.button("Instalar rosto e movimentos").on_hover_text("o Blender põe o rosto de 51 controles e os 74 movimentos do kit (uns 25 s, uma vez)").clicked() {
                                let original = crate::atuacao::corpo_original(&f);
                                match crate::atuacao::preparar(tarefas, config, &f.id, &original, None, None) {
                                    Ok(Some(_)) => registro.add(format!("Instalando rosto e movimentos em {}…", f.nome)),
                                    Ok(None) => {
                                        let pronto = crate::atuacao::destino_preparado(config, &original).display().to_string();
                                        let fid = f.id.clone();
                                        doc.editar(|c| {
                                            crate::atuacao::usar_preparado(c, &fid, &original, &pronto);
                                        });
                                        f = doc.cena.ficha(&fid).cloned().unwrap_or(f.clone());
                                        registro.add(format!("{}: rosto e movimentos (já estavam prontos)", f.nome));
                                    }
                                    Err(e) => registro.add(format!("Não deu para instalar: {e}")),
                                }
                            }
                        }
                    });
                    let info = pc.corpos.info(&f.arquivo).clone();
                    match info {
                        Err(e) => {
                            ui.colored_label(egui::Color32::from_rgb(230, 120, 80), e);
                        }
                        Ok(info) => {
                            if let Some(h) = info.altura_m {
                                ui.weak(format!("Altura do corpo: {:.2} m × {:.2} = {:.2} m", h, f.altura, h * f.altura as f64));
                            }
                            ui.separator();
                            ui.strong("Roupa (desmarque para esconder)");
                            ui.horizontal_wrapped(|ui| {
                                for parte in &info.partes {
                                    let mut visivel = !f.ocultar.contains(parte);
                                    if ui.checkbox(&mut visivel, parte.trim_start_matches("attach-")).changed() {
                                        if visivel {
                                            f.ocultar.retain(|x| x != parte);
                                        } else {
                                            f.ocultar.push(parte.clone());
                                        }
                                    }
                                }
                            });
                            ui.separator();
                            ui.strong("Cores");
                            ui.weak("Cada cor do corpo, e para qual cor ela vai.");
                            egui::Grid::new("cores").num_columns(4).spacing([6.0, 3.0]).show(ui, |ui| {
                                for c in info.cores.iter().take(40) {
                                    let origem = cor32(&c.cor);
                                    ui.add(egui::Button::new("    ").fill(origem).sense(egui::Sense::hover()))
                                        .on_hover_text(format!("{} · {} vértices · {}", c.cor, c.vertices, c.partes.join(", ")));
                                    ui.label("→");
                                    let atual = f.cores.get(&c.cor).cloned().unwrap_or_else(|| c.cor.clone());
                                    let mut rgb = cor32(&atual);
                                    if ui.color_edit_button_srgba(&mut rgb).changed() {
                                        let hex = format!("#{:02x}{:02x}{:02x}", rgb.r(), rgb.g(), rgb.b());
                                        if hex == c.cor {
                                            f.cores.remove(&c.cor);
                                        } else {
                                            f.cores.insert(c.cor.clone(), hex);
                                        }
                                    }
                                    let partes = c.partes.iter().map(|p| p.trim_start_matches("attach-")).collect::<Vec<_>>().join(", ");
                                    ui.weak(partes);
                                    ui.end_row();
                                }
                            });
                            if !f.cores.is_empty() && ui.small_button("Voltar às cores originais").clicked() {
                                f.cores.clear();
                            }
                        }
                    }
                    ui.separator();
                    ui.strong("Acessórios (presos a um osso)");
                    let mut tirar = None;
                    for (i, a) in f.acessorios.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(&a.nome);
                            egui::ComboBox::from_id_salt(("osso", i)).selected_text(a.osso.clone()).width(110.0).show_ui(ui, |ui| {
                                for o in crate::personagem::OSSOS.iter().take(22) {
                                    ui.selectable_value(&mut a.osso, o.to_string(), *o);
                                }
                            });
                            if ui.small_button("✕").clicked() {
                                tirar = Some(i);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("pos");
                            for v in a.pos.iter_mut() {
                                ui.add(egui::DragValue::new(v).speed(0.005).max_decimals(3));
                            }
                            ui.label("giro");
                            for v in a.giro.iter_mut() {
                                ui.add(egui::DragValue::new(v).speed(1.0).max_decimals(0));
                            }
                            ui.label("esc");
                            ui.add(egui::DragValue::new(&mut a.escala).speed(0.01).range(0.001..=1000.0).clamp_existing_to_range(false));
                        });
                    }
                    if let Some(i) = tirar {
                        f.acessorios.remove(i);
                    }
                    ui.add(egui::TextEdit::singleline(&mut est.busca_acessorio).hint_text("buscar acessório: cap, hat, watch…").desired_width(220.0));
                    if !est.busca_acessorio.trim().is_empty() {
                        egui::ScrollArea::vertical().id_salt("acess").max_height(120.0).show(ui, |ui| {
                            for item in catalogo.filtrar(&est.busca_acessorio, "", "").into_iter().filter(|i| i.tipo != "building" && i.tipo != "terrain").take(40) {
                                if ui.small_button(format!("+ {}", item.titulo)).clicked() {
                                    f.acessorios.push(crate::cena::Acessorio {
                                        nome: item.titulo.clone(),
                                        modelo: item.id.clone(),
                                        arquivo: item.arquivo.clone(),
                                        osso: "Head".into(),
                                        pos: [0.0, 0.15, 0.0],
                                        giro: [0.0; 3],
                                        escala: 1.0,
                                    });
                                    est.busca_acessorio.clear();
                                }
                            }
                        });
                    }
                    ui.separator();
                    ui.label("Notas");
                    ui.add(egui::TextEdit::multiline(&mut f.notas).desired_rows(2).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        if ui.button("Pôr na cena").clicked() {
                            modo.0 = Modo::Colocar { item_id: format!("ficha:{}", f.id), arquivo: f.arquivo.clone(), giro: 0.0 };
                            selecao.so(None);
                        }
                        let usados = doc.cena.mundo.pecas.iter().filter(|p| p.ficha.as_deref() == Some(fid.as_str())).count();
                        ui.weak(format!("{usados} na cena"));
                        if ui.add_enabled(usados == 0, egui::Button::new("Apagar personagem")).on_hover_text("só dá para apagar quando não estiver na cena").clicked() {
                            doc.editar(|c| c.elenco.retain(|x| x.id != fid));
                            est.ficha_sel = None;
                            registro.add(format!("Personagem {} apagado", f.nome));
                        }
                    });
                });
                if doc.cena.ficha(&fid).is_some() && f != original {
                    if !est.editando_ficha {
                        doc.marcar_desfazer();
                        est.editando_ficha = true;
                    }
                    let (arquivo, corpo) = (f.arquivo.clone(), f.corpo.clone());
                    doc.mexer(|c| {
                        if let Some(x) = c.ficha_mut(&fid) {
                            *x = f;
                        }
                        for p in c.mundo.pecas.iter_mut().filter(|p| p.ficha.as_deref() == Some(fid.as_str())) {
                            p.arquivo = arquivo.clone();
                            p.modelo = corpo.clone();
                        }
                    });
                } else if !ui.ctx().egui_is_using_pointer() {
                    est.editando_ficha = false;
                }
            });
        });
    });
    est.elenco_aberto = aberta;
}

/// Todos os bonecos com foto, para escolher o corpo de um personagem. Devolve o escolhido.
fn grade_de_bonecos(
    ui: &mut egui::Ui,
    est: &mut EstadoUi,
    catalogo: &Catalogo,
    pc: &mut Personagens,
    contexts: &mut EguiContexts,
    atual: &str,
) -> Option<crate::catalogo::Item> {
    let mut escolhido = None;
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut est.busca_corpo).hint_text("buscar boneco (pessoa, knight, chef…)").desired_width(220.0));
        if !est.busca_corpo.is_empty() && ui.small_button("✖").clicked() {
            est.busca_corpo.clear();
        }
    });
    let bonecos = catalogo.filtrar(&est.busca_corpo, "character", "");
    ui.horizontal(|ui| {
        ui.weak(format!("{} bonecos", bonecos.len()));
        let n = pc.mini.na_fila();
        if n > 0 {
            ui.spinner();
            ui.weak(format!("carregando {n} fotos"));
        }
    });
    let lado = 76.0;
    let colunas = ((ui.available_width() / (lado + 8.0)).floor() as usize).max(1);
    let linhas = bonecos.len().div_ceil(colunas);
    egui::ScrollArea::vertical().id_salt("bonecos").max_height(330.0).auto_shrink([false, true]).show_rows(ui, lado + 22.0, linhas, |ui, faixa| {
        for linha in faixa {
            ui.horizontal(|ui| {
                for item in bonecos.iter().skip(linha * colunas).take(colunas) {
                    if cartao_do_item(ui, item, item.id == atual, lado, pc, contexts, catalogo).clicked() {
                        escolhido = Some((*item).clone());
                    }
                }
            });
        }
    });
    escolhido
}

/// Um cartão com a foto e o nome do modelo (passando o mouse, a foto grande).
fn cartao_do_item(
    ui: &mut egui::Ui,
    item: &crate::catalogo::Item,
    marcado: bool,
    lado: f32,
    pc: &mut Personagens,
    contexts: &mut EguiContexts,
    catalogo: &Catalogo,
) -> egui::Response {
    let textura = miniatura_do_item(item, pc, contexts);
    let carregando = matches!(pc.mini.estado.get(&item.id), Some(crate::miniaturas::EstadoMini::Baixando));
    ui.vertical(|ui| {
        ui.set_width(lado + 2.0);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(lado, lado), egui::Sense::click());
        let fundo = if marcado { egui::Color32::from_rgb(60, 110, 170) } else if resp.hovered() { egui::Color32::from_gray(70) } else { egui::Color32::from_gray(45) };
        ui.painter().rect_filled(rect, 6.0, fundo);
        match textura {
            Some(t) => {
                egui::Image::new(egui::load::SizedTexture::new(t, egui::vec2(lado - 6.0, lado - 6.0))).corner_radius(4.0).paint_at(ui, rect.shrink(3.0));
            }
            None => {
                let letra = item.titulo.chars().next().unwrap_or('?').to_string();
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, letra, egui::FontId::proportional(28.0), egui::Color32::from_gray(150));
                if carregando {
                    ui.painter().text(rect.center_bottom() + egui::vec2(0.0, -6.0), egui::Align2::CENTER_BOTTOM, "carregando…", egui::FontId::proportional(10.0), egui::Color32::from_gray(170));
                }
            }
        }
        if item.converter {
            ui.painter().text(rect.right_top() + egui::vec2(-4.0, 4.0), egui::Align2::RIGHT_TOP, "converter", egui::FontId::proportional(10.0), egui::Color32::from_rgb(255, 200, 80));
        }
        let resp = resp.on_hover_ui(|ui| {
            if let Some(t) = textura {
                ui.add(egui::Image::new(egui::load::SizedTexture::new(t, egui::vec2(220.0, 220.0))).corner_radius(6.0));
            }
            ui.strong(&item.titulo);
            ui.label(format!("id: {}", item.id));
            if let Some(k) = item.kit.as_deref().and_then(|k| catalogo.titulo_kit(k)) {
                ui.label(format!("kit: {k}"));
            }
            if let Some(t) = item.triangulos {
                ui.label(format!("{t} triângulos"));
            }
        });
        ui.add(egui::Label::new(egui::RichText::new(&item.titulo).small()).truncate());
        resp
    })
    .inner
}

fn cor32(hex: &str) -> egui::Color32 {
    let h = hex.trim_start_matches('#');
    let v = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
    egui::Color32::from_rgb(v(0), v(2), v(4))
}

// ================================================================ direção (planos)

/// Escurece o que fica fora do quadro 9:16 e marca a faixa da legenda.
fn moldura_9x16(raiz: &egui::Ui, areas: &[egui::Rect]) {
    let ctx = raiz.ctx();
    let tela = ctx.viewport_rect();
    // a câmera ocupa a janela inteira; o quadro 9:16 tem a altura da janela, no centro
    let h = tela.height();
    let w = h * 9.0 / 16.0;
    let quadro = egui::Rect::from_center_size(tela.center(), egui::vec2(w, h));
    // área livre entre os painéis
    let mut livre = tela;
    for r in areas {
        if r.width() < tela.width() * 0.9 {
            if r.center().x < tela.center().x {
                livre.min.x = livre.min.x.max(r.max.x);
            } else {
                livre.max.x = livre.max.x.min(r.min.x);
            }
        } else if r.center().y < tela.center().y {
            livre.min.y = livre.min.y.max(r.max.y);
        } else {
            livre.max.y = livre.max.y.min(r.min.y);
        }
    }
    let pintor = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("moldura"))).with_clip_rect(livre);
    let escuro = egui::Color32::from_black_alpha(170);
    pintor.rect_filled(egui::Rect::from_min_max(livre.min, egui::pos2(quadro.min.x, livre.max.y)), 0.0, escuro);
    pintor.rect_filled(egui::Rect::from_min_max(egui::pos2(quadro.max.x, livre.min.y), livre.max), 0.0, escuro);
    pintor.rect_stroke(quadro, 0.0, egui::Stroke::new(1.5, egui::Color32::WHITE), egui::StrokeKind::Inside);
    // legenda: o quarto de baixo do quadro (o mesmo limite da conferência)
    let y = quadro.max.y - 0.225 * h;
    pintor.line_segment([egui::pos2(quadro.min.x, y), egui::pos2(quadro.max.x, y)], egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 220, 80, 160)));
    pintor.text(egui::pos2(quadro.min.x + 6.0, y + 4.0), egui::Align2::LEFT_TOP, "área da legenda", egui::FontId::proportional(12.0), egui::Color32::from_rgb(255, 220, 80));
}

#[allow(clippy::too_many_arguments)]
/// Lista de chaves [[t, valor]] de um efeito, com "+" que grava o valor no segundo atual.
fn chaves_efeito(ui: &mut egui::Ui, id: &str, nome: &str, ajuda: &str, chaves: &mut Vec<[f32; 2]>, faixa: std::ops::RangeInclusive<f32>, t: f32) {
    ui.horizontal_wrapped(|ui| {
        ui.label(nome).on_hover_text(ajuda);
        let mut tirar = None;
        for (i, c) in chaves.iter_mut().enumerate() {
            ui.push_id((id, i), |ui| {
                ui.add(egui::DragValue::new(&mut c[0]).speed(0.05).range(0.0..=600.0).clamp_existing_to_range(false).suffix(" s"));
                ui.add(egui::DragValue::new(&mut c[1]).speed(0.02).range(faixa.clone()).clamp_existing_to_range(false));
                if ui.small_button("✕").clicked() {
                    tirar = Some(i);
                }
            });
        }
        if let Some(i) = tirar {
            chaves.remove(i);
        }
        if ui.small_button("+").on_hover_text(format!("chave em {t:.2} s")).clicked() {
            let v = crate::cena::valor_nas_chaves(chaves, t).unwrap_or(*faixa.start());
            chaves.push([t, v]);
            chaves.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
        }
    });
}

fn janela_planos(
    ctx: &egui::Context,
    est: &mut EstadoUi,
    doc: &mut Doc,
    modo: &mut EstadoModo,
    orbita: &mut Orbita,
    registro: &mut Registro,
    pc: &mut Personagens,
) {
    let mut aberta = true;
    egui::Window::new("Planos").open(&mut aberta).default_width(620.0).default_height(620.0).show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            // --- lista
            ui.vertical(|ui| {
                ui.set_width(120.0);
                ui.strong("Planos");
                if ui.add_enabled(!doc.cena.planos.is_empty(), egui::Button::new(format!("{} Assistir", icone::MONITOR_PLAY))).on_hover_text("todos os planos em sequência, como vídeo").clicked() {
                    alternar_assistir(est, doc, &mut pc.tempo, registro);
                }
                for p in doc.cena.planos.clone() {
                    let sel = pc.tempo.plano.as_deref() == Some(p.id.as_str());
                    if ui.selectable_label(sel, format!("{} · {:.0}s", p.id, p.segundos)).on_hover_text(&p.titulo).clicked() {
                        pc.tempo.plano = Some(p.id.clone());
                        pc.tempo.t = 0.0;
                        pc.tempo.tocando = false;
                    }
                }
                ui.separator();
                if ui.button("+ Novo plano").clicked() {
                    let n = doc.cena.planos.len() + 1;
                    let mut id = format!("{n:03}");
                    while doc.cena.plano(&id).is_some() {
                        id.push('b');
                    }
                    let mut p: crate::cena::Plano = serde_json::from_value(serde_json::json!({"id": id, "segundos": 4.0})).unwrap();
                    p.camera.chaves.push(crate::direcao::chave_da_vista(orbita, 0.0));
                    doc.editar(|c| c.planos.push(p));
                    pc.tempo.plano = Some(id);
                    pc.tempo.t = 0.0;
                }
            });
            ui.separator();
            // --- editor
            ui.vertical(|ui| {
                let Some(id) = pc.tempo.plano.clone() else {
                    ui.weak("Escolha um plano ou crie um novo. A câmera atual vira a primeira posição dele.");
                    return;
                };
                let Some(original) = doc.cena.plano(&id).cloned() else {
                    pc.tempo.plano = None;
                    return;
                };
                let mut p = original.clone();
                // tempo
                ui.horizontal(|ui| {
                    if ui.button(if pc.tempo.tocando { "⏸" } else { "▶" }).clicked() {
                        if pc.tempo.t >= p.segundos - 1e-3 {
                            pc.tempo.t = 0.0;
                        }
                        pc.tempo.tocando = !pc.tempo.tocando;
                    }
                    if ui.button("⏮").clicked() {
                        pc.tempo.t = 0.0;
                        pc.tempo.tocando = false;
                    }
                    ui.add(egui::Slider::new(&mut pc.tempo.t, 0.0..=p.segundos).clamping(egui::SliderClamping::Never).step_by(1.0 / doc.cena.fps as f64).suffix(" s"));
                    ui.checkbox(&mut pc.tempo.vista, "pela câmera (9:16)");
                });
                egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| {
                    egui::Grid::new("plano").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                        ui.label("Título");
                        ui.text_edit_singleline(&mut p.titulo);
                        ui.end_row();
                        ui.label("Duração");
                        ui.add(egui::DragValue::new(&mut p.segundos).speed(0.1).range(0.2..=600.0).clamp_existing_to_range(false).suffix(" s"));
                        ui.end_row();
                        ui.label("Locação");
                        ui.text_edit_singleline(&mut p.locacao);
                        ui.end_row();
                        ui.label("O que acontece");
                        ui.add(egui::TextEdit::multiline(&mut p.o_que_acontece).desired_rows(2).desired_width(380.0));
                        ui.end_row();
                        ui.label("Fala");
                        ui.add(egui::TextEdit::multiline(&mut p.fala).desired_rows(2).desired_width(380.0));
                        ui.end_row();
                    });
                    // câmera
                    ui.separator();
                    ui.strong("Câmera");
                    ui.horizontal(|ui| {
                        ui.label("Lente");
                        ui.add(egui::Slider::new(&mut p.camera.lente, 12.0..=135.0).clamping(egui::SliderClamping::Never).suffix(" mm"));
                        ui.label("Na mão");
                        ui.add(egui::Slider::new(&mut p.camera.tremor, 0.0..=1.0).clamping(egui::SliderClamping::Never));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Seguir").on_hover_text("câmera presa numa peça (o carro): as posições ficam em volta dela e ela vai junto quando a peça anda; o mundo passa em volta");
                        let nome_de = |id: &str| doc.cena.peca(id).map(|x| format!("{} ({id})", x.nome)).unwrap_or_else(|| id.to_string());
                        let atual = p.camera.seguir.clone();
                        let mut novo = atual.clone();
                        egui::ComboBox::from_id_salt("seguir_peca")
                            .selected_text(atual.as_deref().map(nome_de).unwrap_or_else(|| "nada (câmera parada)".into()))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut novo, None, "nada (câmera parada)");
                                // primeiro quem anda neste plano, depois os veículos da cena
                                let mut ids: Vec<String> = p.acoes.iter().map(|a| a.peca.clone()).collect();
                                ids.extend(doc.cena.mundo.pecas.iter().filter(|x| crate::vento::eh_veiculo(&x.modelo, &x.nome)).map(|x| x.id.clone()));
                                ids.dedup();
                                let mut vistos = std::collections::HashSet::new();
                                for id in ids {
                                    if vistos.insert(id.clone()) {
                                        let r = nome_de(&id);
                                        ui.selectable_value(&mut novo, Some(id), r);
                                    }
                                }
                            });
                        if novo != atual {
                            p.camera.seguir = novo;
                        }
                        if p.camera.seguir.is_some() {
                            ui.checkbox(&mut p.camera.girar_junto, "vira junto").on_hover_text("a câmera também vira nas curvas (presa no carro); sem isto, só acompanha");
                        }
                    });
                    let mut tirar = None;
                    for (i, c) in p.camera.chaves.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut c.t).speed(0.05).range(0.0..=600.0).clamp_existing_to_range(false).suffix(" s"));
                            ui.weak(format!("de ({:.1}, {:.1}, {:.1}) para ({:.1}, {:.1}, {:.1})", c.pos[0], c.pos[1], c.pos[2], c.alvo[0], c.alvo[1], c.alvo[2]));
                            if ui.small_button("ir").on_hover_text("leva a câmera livre para esta posição").clicked() {
                                let pos = crate::cena::blender_para_bevy(c.pos);
                                let alvo = crate::cena::blender_para_bevy(c.alvo);
                                let d = pos - alvo;
                                orbita.foco = alvo;
                                orbita.distancia = d.length().max(0.5);
                                orbita.altura = (d.y / d.length().max(1e-4)).asin().to_degrees();
                                orbita.angulo = d.x.atan2(d.z).to_degrees();
                                pc.tempo.vista = false;
                            }
                            if ui.small_button("✕").clicked() {
                                tirar = Some(i);
                            }
                        });
                    }
                    if let Some(i) = tirar {
                        p.camera.chaves.remove(i);
                    }
                    if ui.button(format!("Gravar a vista da câmera livre em {:.2} s", pc.tempo.t)).on_hover_text("desligue 'pela câmera', enquadre com o mouse e grave").clicked() {
                        let t = pc.tempo.t;
                        p.camera.chaves.retain(|c| (c.t - t).abs() > 1e-3);
                        p.camera.chaves.push(crate::direcao::chave_na_cena(&doc.cena, &p, orbita, t));
                        p.camera.chaves.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
                    }
                    // efeitos
                    ui.separator();
                    ui.strong("Efeitos").on_hover_text("iguais na foto do Criador e no render do Blender");
                    let t_agora = pc.tempo.t;
                    chaves_efeito(ui, "ceu", "Céu branco", "0 = céu de sempre, 1 = branco ofuscante", &mut p.efeitos.ceu, 0.0..=1.0, t_agora);
                    chaves_efeito(ui, "exp", "Exposição", "stops, como no Blender: 7 = o branco engole a tela", &mut p.efeitos.exposicao, 0.0..=8.0, t_agora);
                    chaves_efeito(ui, "foco", "Foco (m)", "distância do que fica nítido; o resto borra (só pela câmera do plano)", &mut p.camera.foco, 0.1..=100.0, t_agora);
                    if !p.camera.foco.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label("Abertura f/");
                            let mut f = p.camera.abertura.unwrap_or(2.8);
                            if ui.add(egui::DragValue::new(&mut f).speed(0.05).range(0.5..=32.0)).changed() {
                                p.camera.abertura = Some(f);
                            }
                        });
                    }
                    let mut tirar = None;
                    for (i, f) in p.efeitos.fumaca.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label("Fumaça em");
                            for c in 0..3 {
                                ui.add(egui::DragValue::new(&mut f.origem[c]).speed(0.05));
                            }
                            ui.label("de");
                            ui.add(egui::DragValue::new(&mut f.de).speed(0.05).range(0.0..=600.0).suffix(" s"));
                            ui.label("até");
                            ui.add(egui::DragValue::new(&mut f.ate).speed(0.05).range(0.0..=600.0).suffix(" s"));
                            ui.add(egui::DragValue::new(&mut f.bolinhas).range(1..=80).suffix(" bolinhas"));
                            if ui.small_button("✕").clicked() {
                                tirar = Some(i);
                            }
                        });
                    }
                    if let Some(i) = tirar {
                        p.efeitos.fumaca.remove(i);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("+ fumaça").on_hover_text("sai do ponto para onde a câmera olha; ajuste x, y, z").clicked() {
                            let alvo = p.camera.chaves.first().map(|c| c.alvo).unwrap_or([0.0, 0.0, 0.0]);
                            p.efeitos.fumaca.push(crate::cena::Fumaca {
                                origem: [alvo[0], alvo[1], 2.2],
                                de: 0.3,
                                ate: p.segundos.min(4.0),
                                bolinhas: 14,
                                altura: 3.0,
                                cor: "#8a8a8a".into(),
                            });
                        }
                        ui.horizontal(|ui| {
                            let mut b = p.efeitos.borrao.unwrap_or(0.0);
                            ui.label("Borrão de movimento").on_hover_text("o que passa rápido pela câmera borra, como num filme; com a câmera seguindo o carro, o fundo borra e dá velocidade");
                            if ui.add(egui::Slider::new(&mut b, 0.0..=1.0)).changed() {
                                p.efeitos.borrao = if b > 0.001 { Some((b * 100.0).round() / 100.0) } else { None };
                            }
                        });
                        let mut corre = p.efeitos.multidao.is_some();
                        if ui.checkbox(&mut corre, "Multidão corre").on_hover_text("quem veio andando do Blender larga o que fazia e corre para o lado do giro").changed() {
                            p.efeitos.multidao = if corre {
                                Some(serde_json::from_value(serde_json::json!({})).expect("multidão padrão"))
                            } else {
                                None
                            };
                        }
                        if let Some(m) = &mut p.efeitos.multidao {
                            ui.label("para");
                            ui.add(egui::DragValue::new(&mut m.giro).speed(1.0).suffix("°"));
                            ui.add(egui::DragValue::new(&mut m.segundos).speed(0.1).range(0.5..=60.0).prefix("em ").suffix(" s"));
                        }
                    });
                    // ações
                    ui.separator();
                    ui.strong("Quem faz o quê");
                    let atores: Vec<(String, String)> = doc
                        .cena
                        .mundo
                        .pecas
                        .iter()
                        .filter(|x| x.ficha.is_some() || pc.esqueletos.iter().any(|e| e.0 == x.id) || crate::vento::eh_veiculo(&x.modelo, &x.nome))
                        .map(|x| (x.id.clone(), x.nome.clone()))
                        .collect();
                    let doc_veiculos: Vec<String> = doc.cena.mundo.pecas.iter().filter(|x| crate::vento::eh_veiculo(&x.modelo, &x.nome)).map(|x| x.id.clone()).collect();
                    let mut tirar = None;
                    let mut desenhar = None;
                    for (i, a) in p.acoes.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            let nome = atores.iter().find(|x| x.0 == a.peca).map(|x| x.1.clone()).unwrap_or_else(|| a.peca.clone());
                            egui::ComboBox::from_id_salt(("ator", i)).selected_text(nome).width(110.0).show_ui(ui, |ui| {
                                for (pid, n) in &atores {
                                    ui.selectable_value(&mut a.peca, pid.clone(), n);
                                }
                            });
                            ui.label("de");
                            ui.add(egui::DragValue::new(&mut a.de).speed(0.05).range(0.0..=600.0).clamp_existing_to_range(false).suffix(" s"));
                            ui.label("até");
                            let mut ate = a.ate.unwrap_or(p.segundos);
                            if ui.add(egui::DragValue::new(&mut ate).speed(0.05).range(0.0..=600.0).clamp_existing_to_range(false).suffix(" s")).changed() {
                                a.ate = Some(ate);
                            }
                            let vazio = if a.trilha.len() >= 2 { "Walk" } else { "—" };
                            if let Some(m) = escolher_movimento(ui, ("anim", i), a.animacao.as_deref(), &pc.atuacao, vazio) {
                                // movimento de atuação traz a expressão que combina, se a ação ainda não tem uma
                                let sugerida = m.as_deref().and_then(|n| pc.atuacao.movimento(n)).map(|x| x.expressao.clone()).filter(|e| !e.is_empty());
                                if let Some(e) = sugerida {
                                    if a.pose.as_ref().and_then(|x| x.expressao.as_ref()).is_none() {
                                        let mut ps = a.pose.clone().unwrap_or_default();
                                        ps.expressao = Some(e);
                                        a.pose = Some(ps);
                                    }
                                }
                                a.animacao = m;
                            }
                            if ui.small_button("✕").clicked() {
                                tirar = Some(i);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.weak(format!("trilha: {} pontos, {:.1} m", a.trilha.len(), crate::direcao::comprimento(&a.trilha)));
                            if ui.small_button("desenhar").clicked() {
                                desenhar = Some(i);
                            }
                            if !a.trilha.is_empty() && ui.small_button("limpar").clicked() {
                                a.trilha.clear();
                            }
                            if doc_veiculos.contains(&a.peca) {
                                ui.checkbox(&mut a.re, "de ré").on_hover_text("o carro faz a trilha de ré: a traseira vai na frente e a luz branca acende");
                            }
                            let pose = a.pose.as_ref().and_then(|x| x.nome.clone()).unwrap_or_else(|| "pose da peça".into());
                            egui::ComboBox::from_id_salt(("pose", i)).selected_text(pose).width(120.0).show_ui(ui, |ui| {
                                if ui.selectable_label(a.pose.is_none(), "pose da peça").clicked() {
                                    a.pose = None;
                                }
                                for n in pc.bib.poses.keys() {
                                    if ui.selectable_label(a.pose.as_ref().and_then(|x| x.nome.as_deref()) == Some(n), n).clicked() {
                                        let mut ps = a.pose.clone().unwrap_or_default();
                                        ps.nome = Some(n.clone());
                                        ps.ossos.clear();
                                        ps.loc.clear();
                                        a.pose = Some(ps);
                                    }
                                }
                            });
                            let atual = a.pose.as_ref().and_then(|x| x.expressao.clone());
                            if let Some(e) = escolher_expressao(ui, ("expr", i), atual.as_deref(), &pc.atuacao, "rosto: continua") {
                                let mut ps = a.pose.clone().unwrap_or_default();
                                ps.expressao = e;
                                a.pose = if ps == crate::cena::Pose::default() { None } else { Some(ps) };
                            }
                        });
                    }
                    if let Some(i) = tirar {
                        p.acoes.remove(i);
                    }
                    if let Some(i) = desenhar {
                        modo.0 = Modo::Trilha { plano: id.clone(), acao: i };
                        registro.add("Clique no chão para cada ponto da trilha; botão direito termina");
                    }
                    if !atores.is_empty() && ui.button("+ Ação").clicked() {
                        p.acoes.push(crate::cena::Acao { peca: atores[0].0.clone(), de: 0.0, ate: None, trilha: vec![], alturas: vec![], re: false, chao: Default::default(), animacao: None, pose: None });
                    }
                    // o que falta
                    ui.separator();
                    ui.strong("Falta fazer e notas");
                    let mut tirar = None;
                    for (i, t) in p.falta_fazer.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            if let Some(s) = t.t {
                                if ui.small_button(format!("{} s", format!("{s:.1}").replace('.', ","))).on_hover_text("ir para este momento").clicked() {
                                    pc.tempo.t = s;
                                    pc.tempo.tocando = false;
                                }
                            }
                            ui.checkbox(&mut t.feito, &t.texto);
                            if !t.resposta.is_empty() {
                                ui.colored_label(egui::Color32::from_rgb(140, 200, 255), format!("IA: {}", t.resposta));
                            }
                            if ui.small_button("✕").clicked() {
                                tirar = Some(i);
                            }
                        });
                    }
                    if let Some(i) = tirar {
                        p.falta_fazer.remove(i);
                    }
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut est.nova_tarefa).hint_text("nova tarefa").desired_width(260.0));
                        if ui.add_enabled(!est.nova_tarefa.trim().is_empty(), egui::Button::new("+")).clicked() {
                            p.falta_fazer.push(crate::cena::Tarefa { texto: est.nova_tarefa.trim().into(), feito: false, t: None, resposta: String::new() });
                            est.nova_tarefa.clear();
                        }
                    });
                    ui.separator();
                    ui.strong("Pedido para a IA");
                    ui.weak("Escreva aqui; a IA lê pelo MCP (resumo_plano / planos).");
                    ui.add(egui::TextEdit::multiline(&mut p.pedido_ia).desired_rows(2).desired_width(f32::INFINITY));
                    ui.separator();
                    egui::CollapsingHeader::new("Resumo do plano").default_open(true).show(ui, |ui| {
                        ui.label(crate::direcao::resumo(&doc.cena, &p));
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Conferir este plano").clicked() {
                            pc.conferir.pedido = Some(Some(id.clone()));
                        }
                        if ui.button("Conferir tudo").clicked() {
                            pc.conferir.pedido = Some(None);
                        }
                        if ui.add_enabled(doc.cena.planos.len() > 0, egui::Button::new("Apagar plano")).clicked() {
                            let alvo = id.clone();
                            doc.editar(|c| c.planos.retain(|x| x.id != alvo));
                            pc.tempo.plano = None;
                        }
                    });
                    if let Some(probs) = &pc.conferir.resultado {
                        if probs.is_empty() {
                            ui.colored_label(egui::Color32::from_rgb(90, 200, 120), "Tudo certo.");
                        }
                        for pr in probs {
                            let cor = if pr.nivel == "erro" { egui::Color32::from_rgb(235, 90, 80) } else { egui::Color32::from_rgb(235, 180, 60) };
                            ui.colored_label(cor, format!("{} {}", pr.plano.as_deref().map(|x| format!("[{x}]")).unwrap_or_default(), pr.texto));
                        }
                    }
                });
                if doc.cena.plano(&id).is_some() && p != original {
                    if !est.editando {
                        doc.marcar_desfazer();
                        est.editando = true;
                    }
                    doc.mexer(|c| {
                        if let Some(x) = c.planos.iter_mut().find(|x| x.id == id) {
                            *x = p;
                        }
                    });
                }
            });
        });
    });
    if !aberta {
        est.planos_aberto = false;
        if !est.assistir {
            pc.tempo.plano = None;
            pc.tempo.vista = false;
            pc.tempo.tocando = false;
        }
    }
}

// ================================================================ botões do modelo JS

/// Os "botões" de um modelo do Polyfork: ele é um programa, então cor, estação, portas e desgaste mudam de verdade.
#[allow(clippy::too_many_arguments)]
fn painel_botoes(
    ui: &mut egui::Ui,
    p: &mut crate::cena::Peca,
    item: &crate::catalogo::Item,
    cache: &crate::conversao::CacheBotoes,
    tarefas: &crate::ponte::Tarefas,
    config: &Config,
    est: &mut EstadoUi,
    registro: &mut Registro,
) {
    use serde_json::{json, Value};
    ui.separator();
    ui.heading("Botões do modelo");
    let Some(info) = cache.0.get(&p.modelo) else {
        if ui.button("Mostrar os botões (modelo JS)").on_hover_text("baixa o modelo JS do Polyfork e lê o que dá para mudar").clicked() {
            match crate::conversao::botoes_info(tarefas, config, &p.modelo, None) {
                Ok(_) => registro.add(format!("Lendo os botões de {}…", p.modelo)),
                Err(e) => registro.add(e),
            }
        }
        return;
    };
    if est.botoes_de.as_deref() != Some(p.id.as_str()) {
        est.botoes_de = Some(p.id.clone());
        est.botoes_valores = p.extra.get("botoes").cloned().unwrap_or(json!({}));
    }
    let params = info["params"].as_object().cloned().unwrap_or_default();
    if let Some(presets) = info["presets"].as_object() {
        if !presets.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Prontos:");
                for (nome, vals) in presets {
                    if ui.small_button(nome).clicked() {
                        if let (Some(dst), Some(src)) = (est.botoes_valores.as_object_mut(), vals.as_object()) {
                            for (k, v) in src {
                                dst.insert(k.clone(), v.clone());
                            }
                        }
                    }
                }
            });
        }
    }
    egui::Grid::new("botoes").num_columns(2).spacing([6.0, 3.0]).show(ui, |ui| {
        for (k, def) in &params {
            let rotulo = def["label"].as_str().unwrap_or(k);
            let atual = est.botoes_valores.get(k).cloned().unwrap_or_else(|| def["default"].clone());
            ui.label(rotulo).on_hover_text(def["describe"].as_str().unwrap_or(""));
            let novo: Option<Value> = match def["type"].as_str().unwrap_or("") {
                "choice" => {
                    let mut escolhido = atual.as_str().unwrap_or("").to_string();
                    let antes = escolhido.clone();
                    egui::ComboBox::from_id_salt(("botao", k.as_str())).selected_text(escolhido.clone()).show_ui(ui, |ui| {
                        for op in def["options"].as_array().into_iter().flatten().filter_map(|o| o.as_str()) {
                            ui.selectable_value(&mut escolhido, op.to_string(), op);
                        }
                    });
                    (escolhido != antes).then(|| json!(escolhido))
                }
                "range" => {
                    let mut v = atual.as_f64().unwrap_or(0.0);
                    let (min, max) = (def["min"].as_f64().unwrap_or(0.0), def["max"].as_f64().unwrap_or(1.0));
                    let passo = def["step"].as_f64().unwrap_or(0.01);
                    ui.add(egui::Slider::new(&mut v, min..=max).clamping(egui::SliderClamping::Never).step_by(passo)).changed().then(|| json!(v))
                }
                "color" => {
                    let h = atual.as_str().unwrap_or("#808080").trim_start_matches('#').to_string();
                    let c = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
                    let mut cor = egui::Color32::from_rgb(c(0), c(2), c(4));
                    ui.color_edit_button_srgba(&mut cor)
                        .changed()
                        .then(|| json!(format!("#{:02x}{:02x}{:02x}", cor.r(), cor.g(), cor.b())))
                }
                "toggle" | "bool" | "boolean" => {
                    let mut b = atual.as_bool().unwrap_or(false);
                    ui.checkbox(&mut b, "").changed().then(|| json!(b))
                }
                _ => {
                    ui.weak(atual.to_string());
                    None
                }
            };
            if let (Some(v), Some(m)) = (novo, est.botoes_valores.as_object_mut()) {
                m.insert(k.clone(), v);
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Aplicar").clicked() {
            match crate::conversao::botoes_gerar(tarefas, config, &p.modelo, &est.botoes_valores, Some(&p.id), None) {
                Ok(_) => registro.add(format!("Gerando {} com os botões…", p.nome)),
                Err(e) => registro.add(e),
            }
        }
        if p.extra.contains_key("botoes") && ui.button("Voltar ao original").clicked() {
            p.arquivo = item.arquivo.clone();
            p.extra.remove("botoes");
            est.botoes_valores = json!({});
        }
    });
}

// ================================================================ várias peças e pincel de formato

/// Pincel de formato (como o do Word): copia altura, giro e tamanho desta peça para outras.
fn painel_pincel(ui: &mut egui::Ui, p: &crate::cena::Peca, modo: &mut EstadoModo, formato: &mut crate::estado::Formato, registro: &mut Registro) {
    ui.horizontal(|ui| {
        let ativo = matches!(modo.0, Modo::Pincel);
        if ui
            .selectable_label(ativo, "🖌 Copiar formato")
            .on_hover_text("copia a altura, o giro e o tamanho desta peça; depois clique na peça que vai receber (Ctrl+Shift+C / Ctrl+Shift+V)")
            .clicked()
        {
            formato.copiar(p);
            modo.0 = Modo::Pincel;
            registro.add(format!("Formato de {} copiado: clique na peça que vai receber", p.nome));
        }
        ui.checkbox(&mut formato.altura, "altura");
        ui.checkbox(&mut formato.giro, "giro");
        ui.checkbox(&mut formato.escala, "tamanho");
    });
    if let Some(f) = &formato.copiado {
        ui.weak(format!("Formato copiado de {}: altura {:.2} m, giro {:.0}°, tamanho {:.3}", f.de, f.z, f.giro[2], f.escala));
    }
}

/// Várias peças selecionadas: ações para todas de uma vez.
fn painel_varias(ui: &mut egui::Ui, doc: &mut Doc, selecao: &mut Selecao, registro: &mut Registro, formato: &mut crate::estado::Formato) {
    let todos = selecao.todos();
    let g0 = todos.first().and_then(|i| doc.cena.peca(i)).and_then(|p| p.grupo.clone());
    if g0.is_some() && todos.iter().all(|i| doc.cena.peca(i).is_some_and(|q| q.grupo == g0)) {
        ui.heading(format!("Grupo {} · {} peças", g0.unwrap_or_default(), todos.len()));
    } else {
        ui.heading(format!("{} peças selecionadas", todos.len()));
    }
    ui.weak("Arraste uma delas para mover todas juntas. Ctrl+clique tira ou põe; Esc limpa.");
    let principal = todos.first().and_then(|i| doc.cena.peca(i)).cloned();
    ui.horizontal_wrapped(|ui| {
        if ui.button("Apagar todas").clicked() {
            let alvo: std::collections::HashSet<String> = todos.iter().cloned().collect();
            doc.editar(|c| c.mundo.pecas.retain(|p| !alvo.contains(&p.id)));
            registro.add(format!("Você apagou {} peças", alvo.len()));
            selecao.so(None);
            return;
        }
        let grupo = principal.as_ref().and_then(|p| p.grupo.clone());
        let mesmo = grupo.is_some() && todos.iter().all(|i| doc.cena.peca(i).is_some_and(|q| q.grupo == grupo));
        if mesmo {
            if ui.button("Desagrupar").on_hover_text("Ctrl+Shift+G").clicked() {
                doc.editar(|c| {
                    for i in &todos {
                        if let Some(p) = c.peca_mut(i) {
                            p.grupo = None;
                        }
                    }
                });
                registro.add(format!("Desagrupado: {} peças", todos.len()));
            }
        } else if ui.button("Agrupar").on_hover_text("Ctrl+G: viram um grupo, como no Figma").clicked() {
            let g = doc.cena.novo_grupo();
            doc.editar(|c| {
                for i in &todos {
                    if let Some(p) = c.peca_mut(i) {
                        p.grupo = Some(g.clone());
                    }
                }
            });
            registro.add(format!("Grupo {g}: {} peças", todos.len()));
        }
        if ui.button("Duplicar todas").clicked() {
            let mut novos = vec![];
            doc.editar(|c| {
                for i in &todos {
                    if let Some(mut p) = c.peca(i).cloned() {
                        p.id = c.novo_id();
                        p.pos[0] = crate::cena::arredonda(p.pos[0] + 1.0);
                        novos.push(p.id.clone());
                        c.mundo.pecas.push(p);
                    }
                }
            });
            selecao.definir(novos);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Tamanho de todas:");
        for (rot, k) in [("½", 0.5), ("−10%", 1.0 / 1.1), ("+10%", 1.1), ("×2", 2.0)] {
            if ui.small_button(rot).clicked() {
                doc.editar(|c| {
                    for i in &todos {
                        if let Some(p) = c.peca_mut(i) {
                            p.escala = (p.escala * k).clamp(0.0001, 10000.0);
                        }
                    }
                });
            }
        }
    });
    if let Some(pr) = principal {
        ui.horizontal_wrapped(|ui| {
            ui.label("Igualar à principal:");
            let aplicar = |doc: &mut Doc, altura: bool, giro: bool, escala: bool| {
                let f = crate::estado::Formato {
                    copiado: Some(crate::estado::FormatoCopiado { de: pr.nome.clone(), z: pr.pos[2], giro: pr.giro, escala: pr.escala, esticar: pr.esticar }),
                    altura,
                    giro,
                    escala,
                };
                doc.editar(|c| {
                    for i in todos.iter().skip(1) {
                        if let Some(p) = c.peca_mut(i) {
                            f.aplicar(p);
                        }
                    }
                });
            };
            if ui.small_button("altura").clicked() {
                aplicar(doc, true, false, false);
            }
            if ui.small_button("giro").clicked() {
                aplicar(doc, false, true, false);
            }
            if ui.small_button("tamanho").clicked() {
                aplicar(doc, false, false, true);
            }
            if ui.small_button("tudo").clicked() {
                aplicar(doc, true, true, true);
            }
        });
    }
    if formato.copiado.is_some() && ui.button("Aplicar o formato copiado em todas").clicked() {
        let f = &*formato;
        doc.editar(|c| {
            for i in &todos {
                if let Some(p) = c.peca_mut(i) {
                    f.aplicar(p);
                }
            }
        });
        registro.add(format!("Formato aplicado em {} peças", todos.len()));
    }
}

/// Textura da miniatura de um item (pede o download se ainda não tem; None enquanto não chega).
fn miniatura_do_item(item: &crate::catalogo::Item, pc: &mut Personagens, contexts: &mut EguiContexts) -> Option<egui::TextureId> {
    if let Some((_, t)) = pc.mini.texturas.get(&item.id) {
        return Some(*t);
    }
    match item.miniatura.as_deref() {
        Some(url) => pc.mini.pedir(&item.id, url),
        None if !item.converter => pc.mini.pedir_local(&item.id, &item.arquivo),
        None => return None,
    }
    if let Some(crate::miniaturas::EstadoMini::Pronta(p)) = pc.mini.estado.get(&item.id).cloned() {
        let h: Handle<Image> = pc.asset_server.load(p.display().to_string().replace('\\', "/"));
        let t = contexts.add_image(bevy_egui::EguiTextureHandle::Strong(h.clone()));
        pc.mini.texturas.insert(item.id.clone(), (h, t));
        return Some(t);
    }
    None
}
