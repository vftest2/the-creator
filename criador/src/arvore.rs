//! Lista "Na cena" em árvore, como o Outliner do Blender: coleções que abrem e fecham, peças iguais juntas,
//! olho para esconder, busca, arrastar para outra coleção e renomear com dois cliques.

use bevy::prelude::*;
use bevy_egui::egui;

use crate::estado::{Doc, Registro, Selecao};
use crate::inicio::icone;
use crate::mundo::PecaId;

/// Nome da coleção das peças que não têm nenhuma.
const SEM: &str = "Sem coleção";

/// O que está sendo arrastado na lista: ids de peças.
#[derive(Clone)]
struct Arrasto(Vec<String>);

/// O que está sendo renomeado: ("p", id) peça, ("c", coleção) coleção; e o texto.
#[derive(Clone, Default)]
struct Renomear {
    tipo: String,
    chave: String,
    texto: String,
    focou: bool,
}

struct Linha {
    id: String,
    nome: String,
    oculta: bool,
}

struct Grupo {
    nome: String,
    pecas: Vec<Linha>,
}

struct Colecao {
    nome: String,
    grupos: Vec<Grupo>,
}

impl Colecao {
    fn ids(&self) -> Vec<String> {
        self.grupos.iter().flat_map(|g| g.pecas.iter().map(|p| p.id.clone())).collect()
    }
    fn quantas(&self) -> usize {
        self.grupos.iter().map(|g| g.pecas.len()).sum()
    }
    fn todas_ocultas(&self) -> bool {
        self.grupos.iter().all(|g| g.pecas.iter().all(|p| p.oculta))
    }
}

/// Esconde ou mostra na janela 3D as peças marcadas com o olho. Como o olho do Blender, só vale para trabalhar:
/// durante a gravação do vídeo (e no render do Blender) todas aparecem.
pub fn aplicar_ocultas(
    doc: Res<Doc>,
    gravacao: Res<crate::gravar::Gravacao>,
    mut pecas: Query<(&PecaId, &mut Visibility)>,
    novas: Query<(), Added<PecaId>>,
    mut visto: Local<(u64, bool)>,
) {
    let gravando = gravacao.gravando();
    if (doc.revisao, gravando) == *visto && novas.is_empty() {
        return;
    }
    *visto = (doc.revisao, gravando);
    let ocultas: std::collections::HashSet<&str> =
        if gravando { Default::default() } else { doc.cena.mundo.pecas.iter().filter(|p| p.oculta()).map(|p| p.id.as_str()).collect() };
    for (id, mut v) in &mut pecas {
        let quer = if ocultas.contains(id.0.as_str()) { Visibility::Hidden } else { Visibility::Inherited };
        if *v != quer {
            *v = quer;
        }
    }
}

fn montar(doc: &Doc, busca: &str) -> Vec<Colecao> {
    let q = busca.trim().to_lowercase();
    let mut cols: Vec<Colecao> = vec![];
    for p in &doc.cena.mundo.pecas {
        let col = p.colecao.clone().unwrap_or_else(|| SEM.to_string());
        if !q.is_empty() {
            let bate = [&p.nome, &p.id, &p.modelo, &col].iter().any(|t| t.to_lowercase().contains(&q));
            if !bate {
                continue;
            }
        }
        let ci = match cols.iter().position(|c| c.nome == col) {
            Some(i) => i,
            None => {
                cols.push(Colecao { nome: col, grupos: vec![] });
                cols.len() - 1
            }
        };
        let c = &mut cols[ci];
        let gi = match c.grupos.iter().position(|g| g.nome == p.nome) {
            Some(i) => i,
            None => {
                c.grupos.push(Grupo { nome: p.nome.clone(), pecas: vec![] });
                c.grupos.len() - 1
            }
        };
        c.grupos[gi].pecas.push(Linha { id: p.id.clone(), nome: p.nome.clone(), oculta: p.oculta() });
    }
    cols
}

fn escolher(selecao: &mut Selecao, ids: Vec<String>, juntar: bool) {
    if juntar {
        let mut todos = selecao.todos();
        if ids.len() == 1 && selecao.contem(&ids[0]) {
            todos.retain(|x| x != &ids[0]); // Ctrl+clique de novo tira da seleção
        } else {
            for id in ids {
                if !todos.contains(&id) {
                    todos.push(id);
                }
            }
        }
        selecao.definir(todos);
    } else {
        selecao.definir(ids);
    }
}

fn olho(ui: &mut egui::Ui, oculta: bool, dica: &str) -> bool {
    let txt = egui::RichText::new(if oculta { icone::EYE_SLASH } else { icone::EYE }).size(13.0);
    let txt = if oculta { txt.weak() } else { txt };
    ui.add(egui::Button::new(txt).frame(false)).on_hover_text(dica).clicked()
}

fn texto_linha(nome: String, oculta: bool) -> egui::RichText {
    let t = egui::RichText::new(nome);
    if oculta {
        t.weak().italics()
    } else {
        t
    }
}

enum Pedido {
    Olho(Vec<String>, bool),
    Mover(Vec<String>, String),
    RenomearPeca(String, String),
    RenomearColecao(String, String),
}

/// A lista inteira (cabeçalho, busca e árvore).
pub fn lista(ui: &mut egui::Ui, doc: &mut Doc, selecao: &mut Selecao, registro: &mut Registro) {
    let id_busca = egui::Id::new("arvore_busca");
    let id_ren = egui::Id::new("arvore_renomear");
    let mut busca: String = ui.data_mut(|d| d.get_temp::<String>(id_busca)).unwrap_or_default();
    let mut ren: Option<Renomear> = ui.data_mut(|d| d.get_temp::<Option<Renomear>>(id_ren)).flatten();
    let juntar = ui.input(|i| i.modifiers.command || i.modifiers.shift);
    let mut pedidos: Vec<Pedido> = vec![];

    ui.heading(format!("Na cena ({})", doc.cena.mundo.pecas.len()));
    ui.horizontal(|ui| {
        let largura = (ui.available_width() - 30.0).max(60.0);
        ui.add(egui::TextEdit::singleline(&mut busca).hint_text(format!("{} buscar por nome, id ou modelo", icone::MAGNIFYING_GLASS)).desired_width(largura));
        let escolhidas = selecao.todos();
        let nova = ui
            .add_enabled(!escolhidas.is_empty(), egui::Button::new(icone::FOLDER_PLUS).frame(false))
            .on_hover_text("nova coleção com as peças escolhidas");
        if nova.clicked() {
            let existentes: Vec<String> = doc.cena.mundo.pecas.iter().filter_map(|p| p.colecao.clone()).collect();
            let mut n = 1;
            while existentes.contains(&format!("Coleção {n}")) {
                n += 1;
            }
            let nome = format!("Coleção {n}");
            pedidos.push(Pedido::Mover(escolhidas, nome.clone()));
            ren = Some(Renomear { tipo: "c".into(), chave: nome.clone(), texto: nome, focou: false });
        }
    });
    let filtrando = !busca.trim().is_empty();
    let cols = montar(doc, &busca);
    if filtrando && cols.is_empty() {
        ui.weak("nada com esse nome");
    }

    egui::ScrollArea::vertical().id_salt("lista").max_height(320.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for col in &cols {
            let cid = egui::Id::new(("arvore_col", &col.nome, filtrando));
            let estado = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), cid, filtrando);
            let ids_col = col.ids();
            let marcada = !ids_col.is_empty() && ids_col.iter().all(|id| selecao.contem(id));
            estado
                .show_header(ui, |ui| {
                    if olho(ui, col.todas_ocultas(), "esconde ou mostra a coleção inteira na janela") {
                        pedidos.push(Pedido::Olho(ids_col.clone(), !col.todas_ocultas()));
                    }
                    if let Some(r) = ren.as_mut().filter(|r| r.tipo == "c" && r.chave == col.nome) {
                        campo_renomear(ui, r, &mut pedidos, |de, para| Pedido::RenomearColecao(de, para));
                    } else {
                        let rotulo = egui::RichText::new(format!("{} {}  ({})", icone::FOLDER_SIMPLE, col.nome, col.quantas())).strong();
                        let r = ui.add(egui::Button::selectable(marcada, rotulo).frame_when_inactive(false)).on_hover_text(
                            "clique: escolhe todas · Ctrl+clique: junta à seleção · dois cliques: renomear · solte peças aqui para mudar de coleção",
                        );
                        soltar_aqui(ui, &r, &col.nome, &mut pedidos);
                        if r.double_clicked() {
                            ren = Some(Renomear { tipo: "c".into(), chave: col.nome.clone(), texto: col.nome.clone(), focou: false });
                        } else if r.clicked() {
                            escolher(selecao, ids_col.clone(), juntar);
                        }
                    }
                })
                .body(|ui| {
                    for g in &col.grupos {
                        if g.pecas.len() == 1 {
                            linha_peca(ui, &g.pecas[0], selecao, juntar, &mut ren, &mut pedidos);
                            continue;
                        }
                        // várias peças com o mesmo nome: um grupo que abre e fecha
                        let gid = egui::Id::new(("arvore_grupo", &col.nome, &g.nome, filtrando));
                        let ids_g: Vec<String> = g.pecas.iter().map(|p| p.id.clone()).collect();
                        let ocultas = g.pecas.iter().all(|p| p.oculta);
                        let marcado = ids_g.iter().all(|id| selecao.contem(id));
                        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), gid, false)
                            .show_header(ui, |ui| {
                                if olho(ui, ocultas, "esconde ou mostra todas estas") {
                                    pedidos.push(Pedido::Olho(ids_g.clone(), !ocultas));
                                }
                                let rotulo = texto_linha(format!("{} {}  ({})", icone::STACK, g.nome, g.pecas.len()), ocultas);
                                let r = linha_arrastavel(ui, marcado, rotulo, &ids_g)
                                    .on_hover_text("clique: escolhe todas · Ctrl+clique: junta à seleção · arraste para outra coleção");
                                if r.clicked() {
                                    escolher(selecao, ids_g.clone(), juntar);
                                }
                            })
                            .body(|ui| {
                                for p in &g.pecas {
                                    linha_peca(ui, p, selecao, juntar, &mut ren, &mut pedidos);
                                }
                            });
                    }
                });
        }
    });

    if let Some(a) = egui::DragAndDrop::payload::<Arrasto>(ui.ctx()) {
        if let Some(pos) = ui.ctx().pointer_latest_pos() {
            egui::Area::new(egui::Id::new("arvore_arrasto")).order(egui::Order::Tooltip).fixed_pos(pos + egui::vec2(14.0, 8.0)).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(format!("{} {} peça(s) · solte no nome de uma coleção", icone::CUBE, a.0.len()));
                });
            });
        }
    }

    // aplica o que foi pedido (cada coisa é um passo no Ctrl+Z)
    for p in pedidos {
        match p {
            Pedido::Olho(ids, esconder) => {
                let n = ids.len();
                doc.editar(|c| {
                    for id in &ids {
                        if let Some(p) = c.peca_mut(id) {
                            p.mudar_oculta(esconder);
                        }
                    }
                });
                registro.add(format!("{} {n} peça(s) na janela", if esconder { "Escondeu" } else { "Mostrou" }));
            }
            Pedido::Mover(ids, col) => {
                let n = ids.len();
                let nova = if col == SEM { None } else { Some(col.clone()) };
                doc.editar(|c| {
                    for id in &ids {
                        if let Some(p) = c.peca_mut(id) {
                            p.colecao = nova.clone();
                        }
                    }
                });
                registro.add(format!("{n} peça(s) foram para a coleção {col}"));
            }
            Pedido::RenomearPeca(id, nome) => {
                if !nome.trim().is_empty() {
                    doc.editar(|c| {
                        if let Some(p) = c.peca_mut(&id) {
                            p.nome = nome.trim().to_string();
                        }
                    });
                }
            }
            Pedido::RenomearColecao(de, para) => {
                let para = para.trim().to_string();
                if !para.is_empty() && para != de {
                    doc.editar(|c| {
                        for p in &mut c.mundo.pecas {
                            let atual = p.colecao.clone().unwrap_or_else(|| SEM.to_string());
                            if atual == de {
                                p.colecao = if para == SEM { None } else { Some(para.clone()) };
                            }
                        }
                    });
                    registro.add(format!("Coleção {de} agora se chama {para}"));
                }
            }
        }
    }
    ui.data_mut(|d| {
        d.insert_temp(id_busca, busca);
        d.insert_temp(id_ren, ren);
    });
}

fn linha_peca(ui: &mut egui::Ui, p: &Linha, selecao: &mut Selecao, juntar: bool, ren: &mut Option<Renomear>, pedidos: &mut Vec<Pedido>) {
    ui.horizontal(|ui| {
        if olho(ui, p.oculta, "esconde ou mostra esta peça na janela") {
            pedidos.push(Pedido::Olho(vec![p.id.clone()], !p.oculta));
        }
        if let Some(r) = ren.as_mut().filter(|r| r.tipo == "p" && r.chave == p.id) {
            campo_renomear(ui, r, pedidos, Pedido::RenomearPeca);
            return;
        }
        let sel = selecao.contem(&p.id);
        // arrastando uma peça escolhida, vão todas as escolhidas
        let leva = if sel { selecao.todos() } else { vec![p.id.clone()] };
        let rotulo = texto_linha(format!("{}  ·  {}", p.nome, p.id), p.oculta);
        let r = linha_arrastavel(ui, sel, rotulo, &leva);
        if r.double_clicked() {
            *ren = Some(Renomear { tipo: "p".into(), chave: p.id.clone(), texto: p.nome.clone(), focou: false });
        } else if r.clicked() {
            escolher(selecao, vec![p.id.clone()], juntar);
        }
    });
}

/// Linha que se escolhe com clique (como no Blender) e só vira arrasto quando o mouse anda segurando.
fn linha_arrastavel(ui: &mut egui::Ui, marcada: bool, rotulo: egui::RichText, leva: &[String]) -> egui::Response {
    let r = ui.add(egui::Button::selectable(marcada, rotulo).frame_when_inactive(false).sense(egui::Sense::click_and_drag()));
    if r.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), Arrasto(leva.to_vec()));
    }
    if r.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    r
}

fn campo_renomear(ui: &mut egui::Ui, r: &mut Renomear, pedidos: &mut Vec<Pedido>, fazer: impl Fn(String, String) -> Pedido) {
    let campo = ui.add(egui::TextEdit::singleline(&mut r.texto).desired_width(160.0));
    if !r.focou {
        campo.request_focus();
        r.focou = true;
    }
    let cancelar = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if campo.lost_focus() || cancelar {
        if !cancelar {
            pedidos.push(fazer(r.chave.clone(), r.texto.clone()));
        }
        // fecha o campo no próximo quadro (o texto é guardado abaixo)
        r.tipo.clear();
    }
}

fn soltar_aqui(ui: &egui::Ui, r: &egui::Response, colecao: &str, pedidos: &mut Vec<Pedido>) {
    if r.dnd_hover_payload::<Arrasto>().is_some() {
        ui.painter().rect_stroke(r.rect.expand(1.0), 3.0, egui::Stroke::new(1.5, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
    }
    if let Some(a) = r.dnd_release_payload::<Arrasto>() {
        pedidos.push(Pedido::Mover(a.0.clone(), colecao.to_string()));
    }
}
