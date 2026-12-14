//! Criador de poses: janela com o mapa do corpo, giro de cada articulação, espelhar, misturar e a biblioteca
//! (`poses.json`) organizada em categorias. Na cena, com a janela aberta, cada articulação do personagem
//! selecionado vira uma bolinha: clicar escolhe, arrastar gira (como o R do Blender). A IA faz o mesmo pelo MCP.
//!
//! Graus nos eixos do personagem (os mesmos de `Pose`): X = lado esquerdo, Y = para cima, Z = para a frente.

use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_egui::egui;

use crate::cena::{Cena, Peca, Pose};
use crate::estado::{Doc, Registro};
use crate::personagem::{cabeca_da, fk, graus_quat, mundo_para_personagem, quat_graus, BibliotecaPoses, Esqueleto, PoseBib};

/// Estado do criador de poses (a janela e as bolinhas na cena usam o mesmo).
#[derive(Resource)]
pub struct CriadorPoses {
    pub aberto: bool,
    /// Articulação escolhida (nome do osso).
    pub osso: Option<String>,
    /// Mexer um lado mexe o outro igual (espelhado).
    pub simetrico: bool,
    pub busca: String,
    /// Pose da biblioteca marcada na lista (para renomear, duplicar, apagar, atualizar).
    pub marcada: Option<String>,
    pub nome_nova: String,
    pub categoria_nova: String,
    pub renomear: String,
    pub misturar_com: Option<String>,
    pub mistura: f32,
    pub editando: bool,
    pub confirmar_apagar: bool,
}

impl Default for CriadorPoses {
    fn default() -> Self {
        CriadorPoses {
            aberto: false,
            osso: None,
            simetrico: false,
            busca: String::new(),
            marcada: None,
            nome_nova: String::new(),
            categoria_nova: String::new(),
            renomear: String::new(),
            misturar_com: None,
            mistura: 0.5,
            editando: false,
            confirmar_apagar: false,
        }
    }
}

pub struct Articulacao {
    pub osso: &'static str,
    pub nome: &'static str,
    /// Posição no mapa do corpo (x: -1 direita do personagem … 1 esquerda; y: 0 topo … 1 pés). O personagem olha para você.
    pub mapa: [f32; 2],
}

/// As articulações que o criador mostra (as de mão e pé também têm a alça de alcançar).
pub const ARTICULACOES: &[Articulacao] = &[
    Articulacao { osso: "Head", nome: "Cabeça", mapa: [0.0, 0.06] },
    Articulacao { osso: "Face_Jaw", nome: "Queixo", mapa: [0.0, 0.13] },
    Articulacao { osso: "Neck", nome: "Pescoço", mapa: [0.0, 0.18] },
    Articulacao { osso: "Spine2", nome: "Peito", mapa: [0.0, 0.26] },
    Articulacao { osso: "Spine1", nome: "Barriga", mapa: [0.0, 0.34] },
    Articulacao { osso: "Spine", nome: "Cintura", mapa: [0.0, 0.42] },
    Articulacao { osso: "Hips", nome: "Quadril", mapa: [0.0, 0.50] },
    Articulacao { osso: "LeftShoulder", nome: "Ombro esq.", mapa: [0.13, 0.21] },
    Articulacao { osso: "LeftArm", nome: "Braço esq.", mapa: [0.27, 0.24] },
    Articulacao { osso: "LeftForeArm", nome: "Antebraço esq.", mapa: [0.40, 0.36] },
    Articulacao { osso: "LeftHand", nome: "Mão esq.", mapa: [0.50, 0.48] },
    Articulacao { osso: "RightShoulder", nome: "Ombro dir.", mapa: [-0.13, 0.21] },
    Articulacao { osso: "RightArm", nome: "Braço dir.", mapa: [-0.27, 0.24] },
    Articulacao { osso: "RightForeArm", nome: "Antebraço dir.", mapa: [-0.40, 0.36] },
    Articulacao { osso: "RightHand", nome: "Mão dir.", mapa: [-0.50, 0.48] },
    Articulacao { osso: "LeftUpLeg", nome: "Coxa esq.", mapa: [0.12, 0.56] },
    Articulacao { osso: "LeftLeg", nome: "Joelho esq.", mapa: [0.14, 0.74] },
    Articulacao { osso: "LeftFoot", nome: "Pé esq.", mapa: [0.15, 0.91] },
    Articulacao { osso: "LeftToeBase", nome: "Dedos esq.", mapa: [0.17, 0.98] },
    Articulacao { osso: "RightUpLeg", nome: "Coxa dir.", mapa: [-0.12, 0.56] },
    Articulacao { osso: "RightLeg", nome: "Joelho dir.", mapa: [-0.14, 0.74] },
    Articulacao { osso: "RightFoot", nome: "Pé dir.", mapa: [-0.15, 0.91] },
    Articulacao { osso: "RightToeBase", nome: "Dedos dir.", mapa: [-0.17, 0.98] },
];

/// Linhas do mapa do corpo (pai → filho).
const LIGACOES: &[(&str, &str)] = &[
    ("Head", "Neck"), ("Neck", "Spine2"), ("Spine2", "Spine1"), ("Spine1", "Spine"), ("Spine", "Hips"),
    ("Spine2", "LeftShoulder"), ("LeftShoulder", "LeftArm"), ("LeftArm", "LeftForeArm"), ("LeftForeArm", "LeftHand"),
    ("Spine2", "RightShoulder"), ("RightShoulder", "RightArm"), ("RightArm", "RightForeArm"), ("RightForeArm", "RightHand"),
    ("Hips", "LeftUpLeg"), ("LeftUpLeg", "LeftLeg"), ("LeftLeg", "LeftFoot"), ("LeftFoot", "LeftToeBase"),
    ("Hips", "RightUpLeg"), ("RightUpLeg", "RightLeg"), ("RightLeg", "RightFoot"), ("RightFoot", "RightToeBase"),
];

pub fn nome_do_osso(osso: &str) -> &str {
    ARTICULACOES.iter().find(|a| a.osso == osso).map(|a| a.nome).unwrap_or(osso)
}

/// Aceita o nome do osso ("LeftArm") ou o nome em português ("Braço esq.", "braco esq").
pub fn osso_de_texto(s: &str) -> Option<&'static str> {
    let limpa = |t: &str| t.to_lowercase().replace(['.', ' '], "").replace('ç', "c").replace('ã', "a").replace('é', "e").replace('ê', "e");
    let alvo = limpa(s);
    crate::personagem::OSSOS
        .iter()
        .find(|o| limpa(o) == alvo)
        .copied()
        .or_else(|| ARTICULACOES.iter().find(|a| limpa(a.nome) == alvo).map(|a| a.osso))
}

pub fn eh_esquerdo(osso: &str) -> bool {
    osso.starts_with("Left") || (osso.starts_with("Face_") && osso.ends_with('L'))
}

/// O osso do outro lado (LeftArm ↔ RightArm, Face_EyeL ↔ Face_EyeR). Os do meio não têm.
pub fn espelho(osso: &str) -> Option<String> {
    if let Some(r) = osso.strip_prefix("Left") {
        return Some(format!("Right{r}"));
    }
    if let Some(r) = osso.strip_prefix("Right") {
        return Some(format!("Left{r}"));
    }
    if osso.starts_with("Face_") {
        if let Some(r) = osso.strip_suffix('L') {
            return Some(format!("{r}R"));
        }
        if let Some(r) = osso.strip_suffix('R') {
            return Some(format!("{r}L"));
        }
    }
    None
}

/// Giro visto no espelho (o personagem refletido de lado a lado: X fica, Y e Z trocam de sinal).
pub fn espelhar_graus(g: [f32; 3]) -> [f32; 3] {
    [g[0], -g[1] + 0.0, -g[2] + 0.0]
}

pub fn espelhar_loc(l: [f32; 3]) -> [f32; 3] {
    [-l[0] + 0.0, l[1], l[2]]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Espelho {
    /// O lado esquerdo do personagem é copiado para o direito.
    EsqParaDir,
    DirParaEsq,
    /// A pose inteira vira do outro lado.
    Inverter,
}

impl Espelho {
    pub fn de_texto(s: &str) -> Option<Espelho> {
        match s {
            "esq_para_dir" | "esquerda_para_direita" => Some(Espelho::EsqParaDir),
            "dir_para_esq" | "direita_para_esquerda" => Some(Espelho::DirParaEsq),
            "inverter" => Some(Espelho::Inverter),
            _ => None,
        }
    }
}

type Mapa = BTreeMap<String, [f32; 3]>;

/// Espelha uma pose completa (giros e deslocamentos).
pub fn espelhar(rot: &Mapa, loc: &Mapa, modo: Espelho) -> (Mapa, Mapa) {
    let um = |m: &Mapa, f: fn([f32; 3]) -> [f32; 3]| -> Mapa {
        match modo {
            Espelho::Inverter => m.iter().map(|(k, v)| (espelho(k).unwrap_or_else(|| k.clone()), f(*v))).collect(),
            Espelho::EsqParaDir | Espelho::DirParaEsq => {
                let de_esq = modo == Espelho::EsqParaDir;
                let origem = |k: &str| espelho(k).is_some() && eh_esquerdo(k) == de_esq;
                // o lado de destino é refeito do zero a partir do lado de origem
                let mut out: Mapa = m.iter().filter(|(k, _)| !(espelho(k).is_some() && !origem(k))).map(|(k, v)| (k.clone(), *v)).collect();
                for (k, v) in m.iter().filter(|(k, _)| origem(k)) {
                    if let Some(o) = espelho(k) {
                        out.insert(o, f(*v));
                    }
                }
                out
            }
        }
    };
    (um(rot, espelhar_graus), um(loc, espelhar_loc))
}

/// Mistura duas poses completas: t = 0 é `a`, t = 1 é `b` (giros pelo caminho mais curto).
pub fn misturar(a: (&Mapa, &Mapa), b: (&Mapa, &Mapa), t: f32) -> (Mapa, Mapa) {
    let t = t.clamp(0.0, 1.0);
    let mut rot = Mapa::new();
    for k in a.0.keys().chain(b.0.keys()) {
        let qa = quat_graus(a.0.get(k).copied().unwrap_or([0.0; 3]));
        let qb = quat_graus(b.0.get(k).copied().unwrap_or([0.0; 3]));
        rot.insert(k.clone(), graus_quat(qa.slerp(qb, t)));
    }
    let mut loc = Mapa::new();
    for k in a.1.keys().chain(b.1.keys()) {
        let la = Vec3::from(a.1.get(k).copied().unwrap_or([0.0; 3]));
        let lb = Vec3::from(b.1.get(k).copied().unwrap_or([0.0; 3]));
        let v = la.lerp(lb, t);
        loc.insert(k.clone(), [r3(v.x), r3(v.y), r3(v.z)]);
    }
    (rot, loc)
}

fn r3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0 + 0.0
}

/// Troca a pose da peça por uma pose completa (sem nome da biblioteca); a expressão fica.
pub fn por_completa(pose: &mut Pose, rot: &Mapa, loc: &Mapa, bib: &BibliotecaPoses) {
    pose.nome = None;
    let mut ossos: Mapa = rot.iter().filter(|(k, v)| bib.repouso.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), *v)).collect();
    for k in bib.repouso.keys() {
        if !rot.contains_key(k) {
            ossos.insert(k.clone(), [0.0; 3]);
        }
    }
    pose.ossos = ossos;
    pose.loc = loc.iter().filter(|(_, v)| **v != [0.0; 3]).map(|(k, v)| (k.clone(), *v)).collect();
}

/// Grava o giro de um osso (e do outro lado, espelhado, se simétrico).
pub fn definir_osso(pose: &mut Pose, osso: &str, g: [f32; 3], simetrico: bool) {
    pose.ossos.insert(osso.to_string(), g);
    if simetrico {
        if let Some(o) = espelho(osso) {
            pose.ossos.insert(o, espelhar_graus(g));
        }
    }
}

/// Uma pose da biblioteca a partir da pose atual (só o que difere do repouso).
pub fn pose_bib_de(bib: &BibliotecaPoses, pose: Option<&Pose>, categoria: &str) -> PoseBib {
    let (rot, loc) = bib.resolver(pose);
    let mut ossos: Mapa = rot.iter().filter(|(k, v)| bib.repouso.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), *v)).collect();
    // osso do repouso que a pose zerou: precisa ficar escrito, senão volta para o repouso
    for k in bib.repouso.keys() {
        if !rot.contains_key(k) {
            ossos.insert(k.clone(), [0.0; 3]);
        }
    }
    PoseBib { ossos, loc: loc.into_iter().filter(|(_, v)| *v != [0.0; 3]).collect(), categoria: categoria.trim().to_string() }
}

/// De um giro no espaço do personagem para os graus da pose (eixos do personagem, relativo ao repouso).
pub fn giro_da_pose(esq: &Esqueleto, nome: &str, global: Quat, pai_global: Quat) -> [f32; 3] {
    let local = pai_global.inverse() * global;
    let rest = esq.repouso[nome].rotation;
    let rg = esq.giro_repouso.get(nome).copied().unwrap_or(Quat::IDENTITY);
    graus_quat(rg * (rest.inverse() * local) * rg.inverse())
}

/// Gira um osso em volta de um eixo do mundo (Bevy), a partir da pose atual da peça. Devolve os graus novos.
pub fn girar_no_mundo(cena: &Cena, p: &Peca, esq: &Esqueleto, bib: &BibliotecaPoses, osso: &str, eixo_mundo: Vec3, angulo: f32) -> Option<[f32; 3]> {
    let (rot, loc) = bib.resolver(p.pose.as_ref());
    let rq = rot.iter().map(|(k, v)| (k.clone(), quat_graus(*v))).collect();
    let lv = loc.iter().map(|(k, v)| (k.clone(), Vec3::from(*v))).collect();
    let g = fk(esq, &rq, &lv, cabeca_da(cena, p));
    let (_, global, _) = g.get(osso)?.to_scale_rotation_translation();
    let pai = match esq.pai.get(osso)? {
        Some(pai) => g.get(pai)?.to_scale_rotation_translation().1,
        None => esq.base.get(osso).map(|b| b.to_scale_rotation_translation().1).unwrap_or(Quat::IDENTITY),
    };
    let eixo = mundo_para_personagem(cena, p).transform_vector3(eixo_mundo).normalize_or_zero();
    if eixo == Vec3::ZERO {
        return None;
    }
    let nova = Quat::from_axis_angle(eixo, angulo) * global;
    Some(giro_da_pose(esq, osso, nova, pai))
}

/// Onde fica cada articulação no mundo (Bevy), para as bolinhas da cena.
pub fn articulacoes_no_mundo(cena: &Cena, p: &Peca, esq: &Esqueleto, bib: &BibliotecaPoses) -> Vec<(&'static str, Vec3)> {
    let (rot, loc) = bib.resolver(p.pose.as_ref());
    let rq = rot.iter().map(|(k, v)| (k.clone(), quat_graus(*v))).collect();
    let lv = loc.iter().map(|(k, v)| (k.clone(), Vec3::from(*v))).collect();
    let g = fk(esq, &rq, &lv, cabeca_da(cena, p));
    let para_mundo = mundo_para_personagem(cena, p).inverse();
    ARTICULACOES
        .iter()
        .filter_map(|a| g.get(a.osso).map(|t| (a.osso, para_mundo.transform_point3(Vec3::from(t.translation)))))
        .collect()
}

pub fn categoria_de(p: &PoseBib) -> &str {
    if p.categoria.trim().is_empty() {
        "Geral"
    } else {
        p.categoria.trim()
    }
}

// ============================================================ janela

/// Janela "Criador de poses". `alvo` = peça selecionada que tem esqueleto (se houver).
pub fn janela(ctx: &egui::Context, cp: &mut CriadorPoses, doc: &mut Doc, bib: &mut BibliotecaPoses, registro: &mut Registro, alvo: Option<String>) {
    let mut aberta = cp.aberto;
    egui::Window::new("Criador de poses").open(&mut aberta).default_width(700.0).default_height(560.0).show(ctx, |ui| {
        let peca = alvo.as_deref().and_then(|id| doc.cena.peca(id)).cloned();
        match &peca {
            Some(p) => {
                ui.horizontal(|ui| {
                    ui.strong(format!("Posando: {}", p.nome));
                    let base = p.pose.as_ref().and_then(|x| x.nome.clone()).unwrap_or_else(|| "(sem pose da biblioteca)".into());
                    let ajustes = p.pose.as_ref().map(|x| x.ossos.len() + x.loc.len()).unwrap_or(0);
                    ui.weak(format!("· {base} · {ajustes} ajustes"));
                });
                ui.weak("Na cena: clique numa bolinha verde para escolher a articulação e arraste para girar (Shift: gira nos outros eixos).");
            }
            None => {
                ui.colored_label(egui::Color32::from_rgb(230, 170, 60), "Selecione um personagem na cena para posar. A biblioteca funciona mesmo assim.");
            }
        }
        ui.separator();
        let mut pose = peca.as_ref().and_then(|p| p.pose.clone()).unwrap_or_default();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(210.0);
                biblioteca(ui, cp, bib, registro, &mut pose, peca.is_some());
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(180.0);
                mapa_do_corpo(ui, cp, &pose);
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(250.0);
                if peca.is_some() {
                    editor_do_osso(ui, cp, bib, &mut pose);
                    ui.separator();
                    ferramentas(ui, cp, bib, &mut pose);
                } else {
                    ui.weak("(escolha um personagem)");
                }
            });
        });
        if let Some(p) = &peca {
            let antes = p.pose.clone().unwrap_or_default();
            if pose != antes {
                if !cp.editando {
                    doc.marcar_desfazer();
                    cp.editando = true;
                }
                let id = p.id.clone();
                doc.mexer(|c| {
                    if let Some(x) = c.peca_mut(&id) {
                        x.pose = if pose == Pose::default() { None } else { Some(pose) };
                    }
                });
            } else if !ui.ctx().egui_is_using_pointer() {
                cp.editando = false;
            }
        }
    });
    cp.aberto = aberta;
}

fn biblioteca(ui: &mut egui::Ui, cp: &mut CriadorPoses, bib: &mut BibliotecaPoses, registro: &mut Registro, pose: &mut Pose, tem_alvo: bool) {
    ui.strong("Biblioteca");
    ui.add(egui::TextEdit::singleline(&mut cp.busca).hint_text("buscar pose").desired_width(200.0));
    let busca = cp.busca.to_lowercase();
    let mut categorias: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (nome, p) in &bib.poses {
        if busca.is_empty() || nome.to_lowercase().contains(&busca) || categoria_de(p).to_lowercase().contains(&busca) {
            categorias.entry(categoria_de(p).to_string()).or_default().push(nome.clone());
        }
    }
    egui::ScrollArea::vertical().id_salt("bib_poses").max_height(250.0).auto_shrink([false, true]).show(ui, |ui| {
        if tem_alvo && ui.selectable_label(pose.nome.is_none() && pose.ossos.is_empty() && pose.loc.is_empty(), "(repouso)").clicked() {
            let expr = (pose.expressao.clone(), pose.intensidade);
            *pose = Pose { expressao: expr.0, intensidade: expr.1, ..Default::default() };
        }
        for (cat, nomes) in &categorias {
            egui::CollapsingHeader::new(format!("{cat} ({})", nomes.len())).id_salt(("cat", cat)).default_open(true).show(ui, |ui| {
                for nome in nomes {
                    let em_uso = pose.nome.as_deref() == Some(nome);
                    let marcada = cp.marcada.as_deref() == Some(nome);
                    let texto = if em_uso { format!("● {nome}") } else { nome.clone() };
                    let r = ui.selectable_label(marcada, texto).on_hover_text("clique: marca · duplo clique: põe no personagem");
                    if r.clicked() {
                        cp.marcada = Some(nome.clone());
                        cp.renomear = nome.clone();
                        cp.categoria_nova = bib.poses.get(nome).map(|p| p.categoria.clone()).unwrap_or_default();
                        cp.confirmar_apagar = false;
                    }
                    if r.double_clicked() && tem_alvo {
                        pose.nome = Some(nome.clone());
                        pose.ossos.clear();
                        pose.loc.clear();
                    }
                }
            });
        }
    });
    if let Some(m) = cp.marcada.clone().filter(|m| bib.poses.contains_key(m)) {
        ui.separator();
        ui.label(egui::RichText::new(format!("Pose \"{m}\"")).strong());
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(tem_alvo, egui::Button::new("Usar")).on_hover_text("põe esta pose no personagem (tira os ajustes)").clicked() {
                pose.nome = Some(m.clone());
                pose.ossos.clear();
                pose.loc.clear();
            }
            if ui.add_enabled(tem_alvo, egui::Button::new("Atualizar")).on_hover_text("grava a pose do personagem por cima desta").clicked() {
                let cat = bib.poses.get(&m).map(|p| p.categoria.clone()).unwrap_or_default();
                bib.poses.insert(m.clone(), pose_bib_de(bib, Some(pose), &cat));
                pose.nome = Some(m.clone());
                pose.ossos.clear();
                pose.loc.clear();
                gravar(bib, registro, format!("Pose '{m}' atualizada"));
            }
            if ui.button("Duplicar").clicked() {
                let mut n = 2;
                while bib.poses.contains_key(&format!("{m}_{n}")) {
                    n += 1;
                }
                let copia = bib.poses[&m].clone();
                bib.poses.insert(format!("{m}_{n}"), copia);
                cp.marcada = Some(format!("{m}_{n}"));
                gravar(bib, registro, format!("Pose '{m}' duplicada"));
            }
            if !cp.confirmar_apagar {
                if ui.button("Apagar").clicked() {
                    cp.confirmar_apagar = true;
                }
            } else if ui.button(egui::RichText::new("Apagar mesmo").color(egui::Color32::from_rgb(240, 110, 90))).clicked() {
                bib.poses.remove(&m);
                cp.marcada = None;
                cp.confirmar_apagar = false;
                gravar(bib, registro, format!("Pose '{m}' apagada da biblioteca"));
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut cp.renomear).desired_width(110.0));
            if ui.add_enabled(!cp.renomear.trim().is_empty() && cp.renomear.trim() != m, egui::Button::new("Renomear")).clicked() {
                let novo = cp.renomear.trim().to_string();
                if bib.poses.contains_key(&novo) {
                    registro.add(format!("Já existe a pose '{novo}'"));
                } else if let Some(p) = bib.poses.remove(&m) {
                    bib.poses.insert(novo.clone(), p);
                    if pose.nome.as_deref() == Some(m.as_str()) {
                        pose.nome = Some(novo.clone());
                    }
                    cp.marcada = Some(novo.clone());
                    gravar(bib, registro, format!("Pose '{m}' agora se chama '{novo}' (cenas que usam o nome antigo precisam escolher de novo)"));
                }
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut cp.categoria_nova).hint_text("categoria").desired_width(110.0));
            let atual = bib.poses.get(&m).map(|p| p.categoria.clone()).unwrap_or_default();
            if ui.add_enabled(cp.categoria_nova.trim() != atual, egui::Button::new("Mudar categoria")).clicked() {
                if let Some(p) = bib.poses.get_mut(&m) {
                    p.categoria = cp.categoria_nova.trim().to_string();
                }
                gravar(bib, registro, format!("Pose '{m}' na categoria '{}'", cp.categoria_nova.trim()));
            }
        });
    }
    if tem_alvo {
        ui.separator();
        ui.label(egui::RichText::new("Guardar a pose atual como nova").strong());
        ui.add(egui::TextEdit::singleline(&mut cp.nome_nova).hint_text("nome (ex.: apontando)").desired_width(200.0));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut cp.categoria_nova).hint_text("categoria (ex.: Mãos)").desired_width(110.0));
            let nome = cp.nome_nova.trim().to_string();
            if ui.add_enabled(!nome.is_empty(), egui::Button::new("Guardar")).clicked() {
                if bib.poses.contains_key(&nome) {
                    registro.add(format!("Já existe a pose '{nome}': marque-a e use Atualizar, ou escolha outro nome"));
                } else {
                    bib.poses.insert(nome.clone(), pose_bib_de(bib, Some(pose), &cp.categoria_nova));
                    pose.nome = Some(nome.clone());
                    pose.ossos.clear();
                    pose.loc.clear();
                    cp.marcada = Some(nome.clone());
                    cp.nome_nova.clear();
                    gravar(bib, registro, format!("Pose '{nome}' guardada"));
                }
            }
        });
    }
}

fn gravar(bib: &mut BibliotecaPoses, registro: &mut Registro, msg: String) {
    bib.revisao += 1;
    match bib.salvar() {
        Ok(()) => registro.add(msg),
        Err(e) => registro.add(format!("Não consegui gravar {}: {e}", bib.caminho.display())),
    }
}

fn mapa_do_corpo(ui: &mut egui::Ui, cp: &mut CriadorPoses, pose: &Pose) {
    ui.strong("Corpo");
    ui.weak("clique numa articulação");
    let (rect, _) = ui.allocate_exact_size(egui::vec2(170.0, 330.0), egui::Sense::hover());
    let pt = |m: [f32; 2]| egui::pos2(rect.center().x + m[0] * rect.width() * 0.9, rect.top() + 12.0 + m[1] * (rect.height() - 24.0));
    let pos = |o: &str| ARTICULACOES.iter().find(|a| a.osso == o).map(|a| pt(a.mapa));
    let pintor = ui.painter_at(rect);
    pintor.rect_filled(rect, 8.0, egui::Color32::from_gray(32));
    for (a, b) in LIGACOES {
        if let (Some(pa), Some(pb)) = (pos(a), pos(b)) {
            pintor.line_segment([pa, pb], egui::Stroke::new(3.0, egui::Color32::from_gray(90)));
        }
    }
    if let Some(c) = pos("Head") {
        pintor.circle_stroke(c, 13.0, egui::Stroke::new(2.0, egui::Color32::from_gray(90)));
    }
    pintor.text(egui::pos2(rect.left() + 6.0, rect.top() + 4.0), egui::Align2::LEFT_TOP, "dir.", egui::FontId::proportional(10.0), egui::Color32::from_gray(120));
    pintor.text(egui::pos2(rect.right() - 6.0, rect.top() + 4.0), egui::Align2::RIGHT_TOP, "esq.", egui::FontId::proportional(10.0), egui::Color32::from_gray(120));
    for a in ARTICULACOES {
        let c = pt(a.mapa);
        let r = egui::Rect::from_center_size(c, egui::vec2(16.0, 16.0));
        let resp = ui.interact(r, ui.id().with(("art", a.osso)), egui::Sense::click()).on_hover_text(a.nome);
        let escolhida = cp.osso.as_deref() == Some(a.osso);
        let par = cp.simetrico && cp.osso.as_deref().and_then(espelho).as_deref() == Some(a.osso);
        let ajustada = pose.ossos.contains_key(a.osso) || pose.loc.contains_key(a.osso);
        let cor = if escolhida {
            egui::Color32::from_rgb(255, 225, 60)
        } else if par {
            egui::Color32::from_rgb(200, 180, 80)
        } else if resp.hovered() {
            egui::Color32::WHITE
        } else if ajustada {
            egui::Color32::from_rgb(255, 150, 60)
        } else {
            egui::Color32::from_rgb(90, 200, 120)
        };
        pintor.circle_filled(c, if escolhida { 7.0 } else { 5.5 }, cor);
        if resp.clicked() {
            cp.osso = Some(a.osso.to_string());
        }
    }
    ui.horizontal(|ui| {
        ui.colored_label(egui::Color32::from_rgb(255, 150, 60), "●");
        ui.weak("ajustada");
        ui.colored_label(egui::Color32::from_rgb(255, 225, 60), "●");
        ui.weak("escolhida");
    });
}

fn editor_do_osso(ui: &mut egui::Ui, cp: &mut CriadorPoses, bib: &BibliotecaPoses, pose: &mut Pose) {
    let Some(osso) = cp.osso.clone() else {
        ui.weak("Escolha uma articulação no corpo (ou na cena).");
        ui.checkbox(&mut cp.simetrico, "Simétrico (mexe os dois lados)");
        return;
    };
    ui.strong(nome_do_osso(&osso));
    ui.weak(&osso);
    let (rot, loc) = bib.resolver(Some(pose));
    let mut g = rot.get(&osso).copied().unwrap_or([0.0; 3]);
    let antes = g;
    for (i, rotulo) in ["Frente / trás (X)", "Girar (Y)", "Inclinar de lado (Z)"].iter().enumerate() {
        ui.add(egui::Slider::new(&mut g[i], -180.0..=180.0).clamping(egui::SliderClamping::Never).step_by(1.0).suffix("°").text(*rotulo));
    }
    if g != antes {
        definir_osso(pose, &osso, g, cp.simetrico);
    }
    if osso == "Hips" {
        let mut l = loc.get("Hips").copied().unwrap_or([0.0; 3]);
        let antes = l;
        ui.add(egui::Slider::new(&mut l[1], -1.0..=0.5).clamping(egui::SliderClamping::Never).step_by(0.01).suffix(" m").text("Subir / descer"));
        ui.add(egui::Slider::new(&mut l[2], -0.5..=0.5).clamping(egui::SliderClamping::Never).step_by(0.01).suffix(" m").text("Frente / trás"));
        if l != antes {
            pose.loc.insert("Hips".into(), l);
        }
    }
    ui.horizontal(|ui| {
        if ui.button("Desfazer ajuste").on_hover_text("volta esta articulação para o que a pose da biblioteca diz").clicked() {
            pose.ossos.remove(&osso);
            pose.loc.remove(&osso);
            if cp.simetrico {
                if let Some(o) = espelho(&osso) {
                    pose.ossos.remove(&o);
                }
            }
        }
        if ui.button("Zerar").on_hover_text("articulação reta, como no modelo em T").clicked() {
            definir_osso(pose, &osso, [0.0; 3], cp.simetrico);
        }
    });
    ui.checkbox(&mut cp.simetrico, "Simétrico (mexe os dois lados)");
}

fn ferramentas(ui: &mut egui::Ui, cp: &mut CriadorPoses, bib: &BibliotecaPoses, pose: &mut Pose) {
    ui.strong("Espelhar");
    ui.horizontal(|ui| {
        for (rotulo, modo, dica) in [
            ("Esq. → Dir.", Espelho::EsqParaDir, "o lado esquerdo do personagem é copiado para o direito"),
            ("Dir. → Esq.", Espelho::DirParaEsq, "o lado direito do personagem é copiado para o esquerdo"),
            ("Inverter", Espelho::Inverter, "a pose inteira vira do outro lado"),
        ] {
            if ui.button(rotulo).on_hover_text(dica).clicked() {
                let (rot, loc) = bib.resolver(Some(pose));
                let (r, l) = espelhar(&rot, &loc, modo);
                por_completa(pose, &r, &l, bib);
            }
        }
    });
    ui.separator();
    ui.strong("Misturar com outra pose");
    let atual = cp.misturar_com.clone().unwrap_or_else(|| "(escolha)".into());
    egui::ComboBox::from_id_salt("misturar").selected_text(atual).width(200.0).show_ui(ui, |ui| {
        if ui.selectable_label(cp.misturar_com.as_deref() == Some(""), "(repouso)").clicked() {
            cp.misturar_com = Some(String::new());
        }
        for n in bib.poses.keys() {
            if ui.selectable_label(cp.misturar_com.as_deref() == Some(n), n).clicked() {
                cp.misturar_com = Some(n.clone());
            }
        }
    });
    ui.add(egui::Slider::new(&mut cp.mistura, 0.0..=1.0).step_by(0.05).text("quanto da outra"));
    if ui.add_enabled(cp.misturar_com.is_some(), egui::Button::new("Misturar")).clicked() {
        let outra = cp.misturar_com.clone().unwrap_or_default();
        let b = Pose { nome: (!outra.is_empty()).then_some(outra), ..Default::default() };
        let (ra, la) = bib.resolver(Some(pose));
        let (rb, lb) = bib.resolver(Some(&b));
        let (r, l) = misturar((&ra, &la), (&rb, &lb), cp.mistura);
        por_completa(pose, &r, &l, bib);
    }
    ui.separator();
    if ui.button("Tirar todos os ajustes").on_hover_text("fica só a pose da biblioteca escolhida").clicked() {
        pose.ossos.clear();
        pose.loc.clear();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn mapa(v: &[(&str, [f32; 3])]) -> Mapa {
        v.iter().map(|(k, g)| (k.to_string(), *g)).collect()
    }

    #[test]
    fn nomes_do_espelho() {
        assert_eq!(espelho("LeftForeArm").as_deref(), Some("RightForeArm"));
        assert_eq!(espelho("RightToeBase").as_deref(), Some("LeftToeBase"));
        assert_eq!(espelho("Face_EyeL").as_deref(), Some("Face_EyeR"));
        assert_eq!(espelho("Head"), None);
        assert_eq!(espelho("Face_Jaw"), None);
        assert_eq!(osso_de_texto("braço esq"), Some("LeftArm"));
        assert_eq!(osso_de_texto("leftarm"), Some("LeftArm"));
    }

    #[test]
    fn espelhar_copia_um_lado() {
        let rot = mapa(&[("LeftArm", [10.0, 20.0, -78.0]), ("RightArm", [0.0, 0.0, 78.0]), ("RightLeg", [5.0, 0.0, 0.0]), ("Head", [0.0, 30.0, 0.0])]);
        let (r, _) = espelhar(&rot, &Mapa::new(), Espelho::EsqParaDir);
        assert_eq!(r["RightArm"], [10.0, -20.0, 78.0]);
        assert_eq!(r["LeftArm"], [10.0, 20.0, -78.0]);
        assert!(!r.contains_key("RightLeg"), "o lado direito é refeito a partir do esquerdo");
        assert_eq!(r["Head"], [0.0, 30.0, 0.0]);
        // inverter duas vezes volta ao começo
        let (i, _) = espelhar(&rot, &Mapa::new(), Espelho::Inverter);
        assert_eq!(i["Head"], [0.0, -30.0, 0.0]);
        let (ii, _) = espelhar(&i, &Mapa::new(), Espelho::Inverter);
        assert_eq!(ii, rot);
    }

    #[test]
    fn misturar_nas_pontas_e_no_meio() {
        let a = mapa(&[("LeftArm", [0.0, 0.0, -80.0])]);
        let b = mapa(&[("LeftArm", [0.0, 0.0, 0.0]), ("Head", [20.0, 0.0, 0.0])]);
        let v = Mapa::new();
        assert_eq!(misturar((&a, &v), (&b, &v), 0.0).0["LeftArm"], [0.0, 0.0, -80.0]);
        assert_eq!(misturar((&a, &v), (&b, &v), 1.0).0["Head"], [20.0, 0.0, 0.0]);
        let meio = misturar((&a, &v), (&b, &v), 0.5).0;
        assert!((meio["LeftArm"][2] + 40.0).abs() < 0.05);
        assert!((meio["Head"][0] - 10.0).abs() < 0.05);
    }
}
