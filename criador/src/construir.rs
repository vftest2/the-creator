//! Modo construção, como no The Sims: câmera, fantasma que segue o mouse, grade, assentar, selecionar, arrastar.
//!
//! Mouse:  esquerdo = pôr / selecionar / arrastar · direito = girar a câmera · meio = mover a câmera · roda = zoom
//! Teclas: R girar · Delete apagar · Ctrl+D duplicar · Ctrl+Z desfazer · Ctrl+Y refazer · Ctrl+S salvar
//!         Esc cancelar · F focar na peça · WASD/setas mover a câmera · Q/E girar a câmera
//!         Alt solta da grade · Shift ao pôr continua pondo a mesma peça

use std::collections::{HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::cena::{arredonda, bevy_para_blender, blender_para_bevy, Peca};
use crate::catalogo::Catalogo;
use crate::config::Config;
use crate::estado::{Doc, EstadoModo, Modo, Orbita, Registro, Selecao};
use crate::mundo::{
    carregar_modelo, descendentes, raiz_da_peca, superficie_abaixo, transform_da_peca, ArquivoModelo, Chao, Fantasma, Limites, PecaId,
};

/// Se o mouse está em cima da interface (painéis), a janela 3D não reage.
#[derive(Resource, Default)]
pub struct MouseNaInterface {
    pub ponteiro: bool,
    pub teclado: bool,
}

/// Grade ligada/desligada e tamanho atual (pode mudar na barra de cima).
#[derive(Resource)]
pub struct Grade {
    pub ligada: bool,
    pub tamanho: f32,
    /// As pontas das peças se encaixam ao arrastar (Alt solta).
    pub encaixe: bool,
    /// Ao puxar a alça da ponta: true = Repartir (cópias lado a lado), false = Inteiro (estica o modelo).
    pub repartir: bool,
}

pub fn raio_do_cursor(janela: &Window, camera: &Camera, gt: &GlobalTransform) -> Option<Ray3d> {
    let cursor = janela.cursor_position()?;
    camera.viewport_to_world(gt, cursor).ok()
}

pub fn encaixar(v: f32, grade: &Grade, solto: bool) -> f32 {
    if !grade.ligada || solto || grade.tamanho <= 0.0 {
        v
    } else {
        (v / grade.tamanho).round() * grade.tamanho
    }
}

/// Ponto no mundo embaixo do cursor (o que o raio acertar primeiro, ou o plano do chão).
fn ponto_sob_cursor(ray_cast: &mut MeshRayCast, raio: Ray3d, ignorar: &HashSet<Entity>) -> Option<Vec3> {
    let filtro = |e: Entity| !ignorar.contains(&e);
    let cfg = MeshRayCastSettings::default().with_filter(&filtro).with_visibility(RayCastVisibility::Any).never_early_exit();
    // o chão da janela escondido lá embaixo (cena com terreno) não conta
    if let Some((_, hit)) = ray_cast.cast_ray(raio, &cfg).iter().find(|(_, h)| h.point.y > crate::mundo::ABAIXO_DE_TUDO) {
        let mut p = hit.point;
        if (p.y - crate::mundo::CHAO_Y).abs() < 1e-3 {
            p.y = 0.0;
        }
        return Some(p);
    }
    // nada acertado: cruza com o chão y = 0
    if raio.direction.y.abs() < 1e-5 {
        return None;
    }
    let t = -raio.origin.y / raio.direction.y;
    (t > 0.0).then(|| raio.origin + raio.direction * t)
}

/// Onde a peça fica se o cursor está aqui: encaixa na grade e assenta na superfície embaixo.
fn alvo_assentado(
    ray_cast: &mut MeshRayCast,
    raio: Ray3d,
    ignorar: &HashSet<Entity>,
    grade: &Grade,
    solto: bool,
    pe: f32,
) -> Option<Vec3> {
    let p = ponto_sob_cursor(ray_cast, raio, ignorar)?;
    let x = encaixar(p.x, grade, solto);
    let z = encaixar(p.z, grade, solto);
    let y = superficie_abaixo(ray_cast, Vec3::new(x, p.y + 0.3, z), ignorar);
    Some(Vec3::new(x, y + pe, z))
}

pub fn iniciar_cena(mut commands: Commands, mut egui_cfg: ResMut<bevy_egui::EguiGlobalSettings>, mut meshes: ResMut<Assets<Mesh>>, mut materiais: ResMut<Assets<StandardMaterial>>, config: Res<Config>) {
    egui_cfg.auto_create_primary_context = false;
    commands.insert_resource(ClearColor(crate::config::cor_hex(&config.cor_ceu)));
    commands.insert_resource(GlobalAmbientLight { color: Color::WHITE, brightness: 600.0, ..default() });

    // a interface (egui) fica presa nesta câmera, nunca na câmera da foto
    commands.spawn((
        Camera3d::default(),
        CameraPrincipal,
        bevy_egui::PrimaryEguiContext,
        bevy::camera::visibility::RenderLayers::from_layers(&[0, 1]),
        Orbita::default().transform(),
        Name::new("Câmera"),
    ));

    commands.spawn((
        DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, ..default() },
        Transform::from_xyz(30.0, 60.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y),
        Name::new("Sol"),
        crate::clima::Sol,
    ));

    commands.spawn((
        Chao,
        Name::new("Chão"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(400.0, 400.0))),
        MeshMaterial3d(materiais.add(StandardMaterial {
            base_color: crate::config::cor_hex(&config.cor_chao),
            perceptual_roughness: 1.0,
            ..default()
        })),
        Transform::from_xyz(0.0, crate::mundo::CHAO_Y, 0.0),
    ));
}

pub fn controlar_camera(
    mut orbita: ResMut<Orbita>,
    mut cam: Query<&mut Transform, With<CameraPrincipal>>,
    botoes: Res<ButtonInput<MouseButton>>,
    teclas: Res<ButtonInput<KeyCode>>,
    movimento: Res<AccumulatedMouseMotion>,
    rolagem: Res<AccumulatedMouseScroll>,
    ui: Res<MouseNaInterface>,
    tempo: Res<Time>,
) {
    let dt = tempo.delta_secs();
    if !ui.ponteiro {
        if botoes.pressed(MouseButton::Right) {
            orbita.angulo -= movimento.delta.x * 0.3;
            orbita.altura = (orbita.altura + movimento.delta.y * 0.3).clamp(-5.0, 89.0);
        }
        if botoes.pressed(MouseButton::Middle) {
            let a = orbita.angulo.to_radians();
            let direita = Vec3::new(a.cos(), 0.0, -a.sin());
            let frente = Vec3::new(-a.sin(), 0.0, -a.cos());
            let k = orbita.distancia * 0.0015;
            orbita.foco += (-direita * movimento.delta.x + frente * movimento.delta.y) * k;
        }
        if rolagem.delta.y != 0.0 {
            orbita.distancia = (orbita.distancia * (1.0 - rolagem.delta.y * 0.1)).clamp(0.5, 400.0);
        }
    }
    if !ui.teclado && !teclas.pressed(KeyCode::ControlLeft) && !teclas.pressed(KeyCode::ControlRight) {
        let a = orbita.angulo.to_radians();
        let direita = Vec3::new(a.cos(), 0.0, -a.sin());
        let frente = Vec3::new(-a.sin(), 0.0, -a.cos());
        let mut d = Vec3::ZERO;
        if teclas.pressed(KeyCode::KeyW) || teclas.pressed(KeyCode::ArrowUp) {
            d += frente;
        }
        if teclas.pressed(KeyCode::KeyS) || teclas.pressed(KeyCode::ArrowDown) {
            d -= frente;
        }
        if teclas.pressed(KeyCode::KeyD) || teclas.pressed(KeyCode::ArrowRight) {
            d += direita;
        }
        if teclas.pressed(KeyCode::KeyA) || teclas.pressed(KeyCode::ArrowLeft) {
            d -= direita;
        }
        let passo = orbita.distancia * 0.8 * dt;
        orbita.foco += d * passo;
        if teclas.pressed(KeyCode::KeyQ) {
            orbita.angulo += 90.0 * dt;
        }
        if teclas.pressed(KeyCode::KeyE) {
            orbita.angulo -= 90.0 * dt;
        }
    }
    if let Ok(mut t) = cam.single_mut() {
        let novo = orbita.transform();
        if *t != novo {
            *t = novo;
        }
    }
}

/// Cria/troca/remove o fantasma conforme o modo.
pub fn manter_fantasma(
    mut commands: Commands,
    modo: Res<EstadoModo>,
    asset_server: Res<AssetServer>,
    fantasmas: Query<(Entity, &ArquivoModelo), With<Fantasma>>,
) {
    let quero = match &modo.0 {
        Modo::Colocar { arquivo, .. } => Some(arquivo.clone()),
        _ => None,
    };
    let mut tem = false;
    for (e, arq) in &fantasmas {
        if Some(&arq.0) == quero.as_ref() {
            tem = true;
        } else {
            commands.entity(e).despawn();
        }
    }
    if let (Some(arquivo), false) = (quero, tem) {
        commands.spawn((
            Fantasma,
            Name::new("Fantasma"),
            ArquivoModelo(arquivo.clone()),
            Limites::default(),
            WorldAssetRoot(carregar_modelo(&asset_server, &arquivo)),
            Transform::from_xyz(0.0, -1000.0, 0.0),
        ));
    }
}

/// Mouse, teclado, janela e câmera num pacote só.
#[derive(SystemParam)]
pub struct Entrada<'w, 's> {
    pub ui: Res<'w, MouseNaInterface>,
    pub botoes: Res<'w, ButtonInput<MouseButton>>,
    pub teclas: Res<'w, ButtonInput<KeyCode>>,
    pub janela: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    pub camera: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<CameraPrincipal>>,
    pub config: Res<'w, Config>,
}

#[derive(SystemParam)]
pub struct ExtraInteragir<'w> {
    pub caixa: ResMut<'w, crate::estado::CaixaSelecao>,
    pub formato: Res<'w, crate::estado::Formato>,
    pub encaixe: ResMut<'w, crate::encaixe::PontoEncaixe>,
    pub areas: ResMut<'w, crate::areas::JanelaAreas>,
}

#[allow(clippy::too_many_arguments)]
pub fn interagir(
    mut doc: ResMut<Doc>,
    mut modo: ResMut<EstadoModo>,
    mut selecao: ResMut<Selecao>,
    mut registro: ResMut<Registro>,
    catalogo: Res<Catalogo>,
    grade: Res<Grade>,
    entrada: Entrada,
    mut ray_cast: MeshRayCast,
    filhos: Query<&Children>,
    pais: Query<&ChildOf>,
    ids: Query<&PecaId>,
    pecas: Query<(Entity, &PecaId, &Limites)>,
    mut fantasma: Query<(Entity, &mut Transform, &Limites), With<Fantasma>>,
    mut extra: ExtraInteragir,
) {
    let (caixa, formato) = (&mut extra.caixa, &extra.formato);
    extra.encaixe.0 = None;
    // limites de cada peça (para o encaixe das pontas)
    let limites: HashMap<String, Limites> = pecas.iter().map(|(_, id, l)| (id.0.clone(), *l)).collect();
    let Ok(janela) = entrada.janela.single() else { return };
    let Ok((cam, cam_gt)) = entrada.camera.single() else { return };
    let (ui, botoes, teclas) = (&entrada.ui, &entrada.botoes, &entrada.teclas);
    let raio = raio_do_cursor(janela, cam, cam_gt);
    let solto = teclas.pressed(KeyCode::AltLeft) || teclas.pressed(KeyCode::AltRight);
    let shift = teclas.pressed(KeyCode::ShiftLeft) || teclas.pressed(KeyCode::ShiftRight);
    let passo_giro = entrada.config.giro_tecla_r;

    match modo.0.clone() {
        Modo::Colocar { item_id, arquivo, giro } => {
            if teclas.just_pressed(KeyCode::Escape) {
                modo.0 = Modo::Normal;
                return;
            }
            if !ui.teclado && teclas.just_pressed(KeyCode::KeyR) {
                let passo = if shift { -passo_giro } else { passo_giro };
                modo.0 = Modo::Colocar { item_id: item_id.clone(), arquivo: arquivo.clone(), giro: (giro + passo).rem_euclid(360.0) };
            }
            let Ok((fe, mut ft, flim)) = fantasma.single_mut() else { return };
            let ignorar = descendentes(fe, &filhos);
            let pe = if flim.prontos { flim.pe(1.0) } else { 0.0 };
            let giro_atual = if let Modo::Colocar { giro, .. } = &modo.0 { *giro } else { giro };
            let alvo = if ui.ponteiro { None } else { raio.and_then(|r| alvo_assentado(&mut ray_cast, r, &ignorar, &grade, solto, pe)) };
            // encaixe: a ponta do que vai ser posto puxa a ponta da peça mais perto
            let livre = if ui.ponteiro { None } else { raio.and_then(|r| alvo_assentado(&mut ray_cast, r, &ignorar, &grade, true, pe)) };
            let alvo = match (alvo, livre) {
                (Some(_), Some(p)) if flim.prontos && grade.encaixe && !solto => {
                    let rot = crate::cena::giro_para_bevy([0.0, 0.0, giro_atual]);
                    let fixas: Vec<_> = doc
                        .cena
                        .mundo
                        .pecas
                        .iter()
                        .filter(|q| crate::encaixe::encaixavel(q))
                        .filter_map(|q| limites.get(&q.id).and_then(|l| crate::encaixe::pontas_da_peca(&doc.cena, q, l)))
                        .collect();
                    match crate::encaixe::pontas(p, rot, Vec3::ONE, &flim).and_then(|m| crate::encaixe::melhor_encaixe(&[m], &fixas, crate::encaixe::LIMIAR_MOUSE)) {
                        Some((d, junta, dy)) => {
                            extra.encaixe.0 = Some(junta);
                            Some(p + Vec3::new(d.x, dy, d.y))
                        }
                        None => alvo,
                    }
                }
                (outro, _) => outro,
            };
            match alvo {
                Some(p) if flim.prontos => {
                    ft.translation = p;
                    ft.rotation = crate::cena::giro_para_bevy([0.0, 0.0, giro_atual]);
                    ft.scale = Vec3::ONE;
                }
                _ => {
                    ft.translation = Vec3::new(0.0, -1000.0, 0.0);
                }
            }
            if !ui.ponteiro && flim.prontos && botoes.just_pressed(MouseButton::Left) {
                if let Some(p) = alvo {
                    // "ficha:kaio" = personagem do elenco; o resto = item do catálogo
                    let ficha = item_id.strip_prefix("ficha:").and_then(|f| doc.cena.ficha(f)).cloned();
                    let item = catalogo.por_id(&item_id);
                    let nome = match &ficha {
                        Some(f) => f.nome.clone(),
                        None => item.map(|i| i.titulo.clone()).unwrap_or_else(|| item_id.clone()),
                    };
                    let modelo = ficha.as_ref().map(|f| f.corpo.clone()).unwrap_or_else(|| item_id.clone());
                    let colecao = ficha.as_ref().map(|f| format!("Elenco_{}", f.nome));
                    let mut novo_id = String::new();
                    doc.editar(|c| {
                        novo_id = c.novo_id();
                        let mut pos = bevy_para_blender(p);
                        pos = pos.map(arredonda);
                        c.mundo.pecas.push(Peca {
                            id: novo_id.clone(),
                            nome: nome.clone(),
                            modelo: modelo.clone(),
                            arquivo: arquivo.clone(),
                            pos,
                            giro: [0.0, 0.0, giro_atual],
                            escala: 1.0,
                            esticar: crate::cena::um3(),
                            grupo: None,
                            colecao: colecao.clone(),
                            notas: String::new(),
                            ficha: ficha.as_ref().map(|f| f.id.clone()),
                            pose: None,
                            extra: Default::default(),
                        });
                    });
                    registro.add(format!("Você pôs {nome} ({novo_id})"));
                    selecao.so(Some(novo_id));
                    if !shift {
                        modo.0 = Modo::Normal;
                    }
                }
            }
        }
        Modo::Arrastar { id, comecou, inicio_cursor, origens } => {
            if !botoes.pressed(MouseButton::Left) {
                modo.0 = Modo::Normal;
                if comecou {
                    let n = origens.len();
                    if let Some(p) = doc.cena.peca(&id) {
                        let msg = if n > 1 { format!("Você moveu {n} peças") } else { format!("Você moveu {} ({id})", p.nome) };
                        registro.add(msg);
                    }
                }
                return;
            }
            let cursor = janela.cursor_position().unwrap_or(inicio_cursor);
            if !comecou {
                if cursor.distance(inicio_cursor) < 5.0 {
                    return;
                }
                doc.marcar_desfazer();
                modo.0 = Modo::Arrastar { id: id.clone(), comecou: true, inicio_cursor, origens: origens.clone() };
            }
            let Some((ent, _, lim)) = pecas.iter().find(|(_, pid, _)| pid.0 == id) else { return };
            let Some(peca) = doc.cena.peca(&id).cloned() else { return };
            // o raio ignora todas as peças que estão sendo arrastadas
            let mut ignorar = descendentes(ent, &filhos);
            for (oid, _) in &origens {
                if let Some((e, _, _)) = pecas.iter().find(|(_, pid, _)| &pid.0 == oid) {
                    ignorar.extend(descendentes(e, &filhos));
                }
            }
            let pe = if lim.prontos { lim.pe(doc.cena.escala_vec(&peca).y) } else { 0.0 };
            if let Some(p) = raio.and_then(|r| alvo_assentado(&mut ray_cast, r, &ignorar, &grade, solto, pe)) {
                let pos = bevy_para_blender(p).map(arredonda);
                let base = origens.iter().find(|(o, _)| *o == id).map(|(_, b)| *b).unwrap_or(peca.pos);
                let mut d = [pos[0] - base[0], pos[1] - base[1], pos[2] - base[2]];
                // encaixe: alguma ponta do que se mexe chega perto da ponta de uma peça parada.
                // A busca parte do ponto livre do mouse (sem grade), senão a grade pula por cima do encaixe.
                let livre = if grade.encaixe && !solto { raio.and_then(|r| alvo_assentado(&mut ray_cast, r, &ignorar, &grade, true, pe)) } else { None };
                if let Some(pl) = livre {
                    let pos_livre = bevy_para_blender(pl);
                    let d_livre = [pos_livre[0] - base[0], pos_livre[1] - base[1], pos_livre[2] - base[2]];
                    let movendo: HashSet<&str> = origens.iter().map(|(o, _)| o.as_str()).collect();
                    let moveis: Vec<_> = origens
                        .iter()
                        .filter_map(|(oid, o)| {
                            let mut q = doc.cena.peca(oid)?.clone();
                            if !crate::encaixe::encaixavel(&q) {
                                return None;
                            }
                            q.pos = [o[0] + d_livre[0], o[1] + d_livre[1], o[2] + d_livre[2]];
                            crate::encaixe::pontas_da_peca(&doc.cena, &q, limites.get(oid)?)
                        })
                        .collect();
                    let fixas: Vec<_> = doc
                        .cena
                        .mundo
                        .pecas
                        .iter()
                        .filter(|q| !movendo.contains(q.id.as_str()) && crate::encaixe::encaixavel(q))
                        .filter_map(|q| limites.get(&q.id).and_then(|l| crate::encaixe::pontas_da_peca(&doc.cena, q, l)))
                        .collect();
                    if let Some((dd, junta, dz)) = crate::encaixe::melhor_encaixe(&moveis, &fixas, crate::encaixe::LIMIAR_MOUSE) {
                        // x do Bevy = x do Blender; z do Bevy = -y do Blender; e a mesma altura de chão da peça parada
                        d = [d_livre[0] + dd.x, d_livre[1] - dd.y, d_livre[2] + dz];
                        extra.encaixe.0 = Some(junta);
                    }
                }
                let nova = [arredonda(base[0] + d[0]), arredonda(base[1] + d[1]), arredonda(base[2] + d[2])];
                if nova != peca.pos {
                    doc.mexer(|c| {
                        for (oid, o) in &origens {
                            if let Some(pp) = c.peca_mut(oid) {
                                pp.pos = [arredonda(o[0] + d[0]), arredonda(o[1] + d[1]), arredonda(o[2] + d[2])];
                            }
                        }
                    });
                }
            }
        }
        Modo::Caixa { inicio, somar } => {
            let cursor = janela.cursor_position().unwrap_or(inicio);
            if botoes.pressed(MouseButton::Left) {
                caixa.0 = Some((inicio.min(cursor), inicio.max(cursor)));
                return;
            }
            caixa.0 = None;
            modo.0 = Modo::Normal;
            if cursor.distance(inicio) < 5.0 {
                // foi só um clique no vazio
                if !somar {
                    selecao.so(None);
                }
                return;
            }
            let (min, max) = (inicio.min(cursor), inicio.max(cursor));
            let mut dentro = if somar { selecao.todos() } else { vec![] };
            // terreno travado não entra na caixa (um Delete depois não apaga o chão)
            for p in doc.cena.mundo.pecas.iter().filter(|p| !p.travado()) {
                // o centro da peça (meio da caixa dela) cai dentro do retângulo?
                let centro = pecas
                    .iter()
                    .find(|(_, pid, _)| pid.0 == p.id)
                    .filter(|(_, _, l)| l.prontos)
                    .map(|(_, _, l)| blender_para_bevy(p.pos) + Vec3::Y * (l.min.y + l.max.y) * 0.5 * doc.cena.escala_vec(p).y)
                    .unwrap_or_else(|| blender_para_bevy(p.pos));
                if let Ok(t) = cam.world_to_viewport(cam_gt, centro) {
                    if t.x >= min.x && t.x <= max.x && t.y >= min.y && t.y <= max.y && !dentro.contains(&p.id) {
                        dentro.push(p.id.clone());
                    }
                }
            }
            // quem está num grupo traz o grupo inteiro
            for i in dentro.clone() {
                for m in doc.cena.membros(&i) {
                    if !dentro.contains(&m) {
                        dentro.push(m);
                    }
                }
            }
            let n = dentro.len();
            selecao.definir(dentro);
            registro.add(format!("{n} peça(s) selecionada(s)"));
        }
        Modo::Pincel => {
            if botoes.just_pressed(MouseButton::Right) {
                modo.0 = Modo::Normal;
                return;
            }
            if !ui.ponteiro && botoes.just_pressed(MouseButton::Left) {
                let mut achou = None;
                if let Some(r) = raio {
                    let cfg = MeshRayCastSettings::default().with_visibility(RayCastVisibility::Any);
                    for (e, _) in ray_cast.cast_ray(r, &cfg) {
                        if let Some((_, id)) = raiz_da_peca(*e, &pais, &ids).filter(|(_, id)| !doc.cena.peca(id).is_some_and(|p| p.oculta())) {
                            achou = Some(id);
                            break;
                        }
                    }
                }
                if let Some(id) = achou {
                    let mut ok = false;
                    doc.editar(|c| {
                        if let Some(p) = c.peca_mut(&id) {
                            ok = formato.aplicar(p);
                        }
                    });
                    if ok {
                        registro.add(format!("Formato de {} aplicado em {id}", formato.copiado.as_ref().map(|f| f.de.as_str()).unwrap_or("")));
                        selecao.so(Some(id));
                    }
                }
                // como no Word: um clique; com Shift, continua pintando
                if !shift {
                    modo.0 = Modo::Normal;
                }
            }
        }
        Modo::PontoDeLuz => {
            if botoes.just_pressed(MouseButton::Right) || teclas.just_pressed(KeyCode::Escape) {
                modo.0 = Modo::Normal;
                return;
            }
            if !ui.ponteiro && botoes.just_pressed(MouseButton::Left) {
                let mut achou = None;
                if let Some(r) = raio {
                    let cfg = MeshRayCastSettings::default().with_visibility(RayCastVisibility::Any);
                    for (e, toque) in ray_cast.cast_ray(r, &cfg) {
                        if let Some((_, id)) = raiz_da_peca(*e, &pais, &ids).filter(|(_, id)| !doc.cena.peca(id).is_some_and(|p| p.oculta())) {
                            // um pouco para fora da superfície, para a lâmpada não ficar enterrada no modelo
                            achou = Some((id, toque.point + toque.normal.normalize_or_zero() * 0.04));
                            break;
                        }
                    }
                }
                match achou {
                    Some((id, ponto)) => {
                        let tipo = doc.cena.peca(&id).and_then(|p| catalogo.por_id(&p.modelo)).map(|i| i.tipo.clone()).unwrap_or_default();
                        let mut resultado = Err(String::new());
                        doc.editar(|c| resultado = crate::luzes::acender_no_ponto(c, &id, ponto, shift, None, &tipo, &serde_json::json!({})));
                        match resultado {
                            Ok(l) => {
                                let n = l["pontos"].as_array().map(|a| a.len()).unwrap_or(1);
                                registro.add(if n > 1 { format!("Luz presa em {id}: {n} pontos") } else { format!("Luz presa em {id}, no ponto clicado") });
                                selecao.so(Some(id));
                            }
                            Err(e) => registro.add(format!("Não consegui pôr a luz: {e}")),
                        }
                        // um clique e pronto; com Shift, continua pondo mais pontos
                        if !shift {
                            modo.0 = Modo::Normal;
                        }
                    }
                    None => registro.add("Clique em cima de uma peça: a luz sai do ponto clicado"),
                }
            }
        }
        Modo::Normal => {
            if !ui.ponteiro && botoes.just_pressed(MouseButton::Left) {
                let mut achou = None;
                if let Some(r) = raio {
                    let cfg = MeshRayCastSettings::default().with_visibility(RayCastVisibility::Any);
                    for (e, _) in ray_cast.cast_ray(r, &cfg) {
                        // escondida ou terreno travado: o clique atravessa
                        if let Some((_, id)) = raiz_da_peca(*e, &pais, &ids).filter(|(_, id)| !doc.cena.peca(id).is_some_and(|p| p.oculta() || p.travado())) {
                            achou = Some(id);
                            break;
                        }
                    }
                }
                let ctrl = teclas.pressed(KeyCode::ControlLeft) || teclas.pressed(KeyCode::ControlRight);
                let cursor = janela.cursor_position().unwrap_or_default();
                // grupo (como no Figma): o clique pega o grupo inteiro; Alt+clique pega só a peça de dentro
                let grupo = |id: &String| if solto { vec![id.clone()] } else { doc.cena.membros(id) };
                match achou {
                    // Ctrl+clique: põe ou tira da seleção (o grupo junto)
                    Some(id) if ctrl => {
                        let g = grupo(&id);
                        if selecao.contem(&id) {
                            let resto: Vec<String> = selecao.todos().into_iter().filter(|x| !g.contains(x)).collect();
                            selecao.definir(resto);
                        } else {
                            let mut v = vec![id.clone()];
                            v.extend(selecao.todos());
                            v.extend(g.into_iter().filter(|x| *x != id));
                            selecao.definir(v);
                        }
                    }
                    Some(id) => {
                        // clicou numa peça já selecionada junto com outras: arrasta todas
                        if !selecao.contem(&id) {
                            let mut v = vec![id.clone()];
                            v.extend(grupo(&id).into_iter().filter(|x| *x != id));
                            selecao.definir(v);
                        }
                        // terreno travado nunca vai junto no arrasto, mesmo se estiver na seleção
                        let origens: Vec<(String, [f32; 3])> =
                            selecao.todos().into_iter().filter_map(|s| doc.cena.peca(&s).filter(|p| !p.travado()).map(|p| (s.clone(), p.pos))).collect();
                        modo.0 = Modo::Arrastar { id, comecou: false, inicio_cursor: cursor, origens };
                    }
                    // vazio: começa a caixa azul (a seleção só muda quando soltar)
                    None => modo.0 = Modo::Caixa { inicio: cursor, somar: ctrl },
                }
            }
        }
        // tratados em `alcas` e em `encaixe::alcas_esticar`
        Modo::ArrastarAlca { .. } | Modo::Esticar { .. } | Modo::GirarOsso { .. } => {}
        // tratado em `esculpir::esculpir`
        Modo::Esculpir => {}
        Modo::AreaDoChao { jeito, refazer, mut pontos } => {
            if botoes.just_pressed(MouseButton::Right) || teclas.just_pressed(KeyCode::Enter) {
                modo.0 = Modo::Normal;
                if let Some(id) = crate::areas::terminar(&mut doc, &mut registro, jeito, refazer, pontos) {
                    extra.areas.escolhida = Some(id);
                }
                return;
            }
            if teclas.just_pressed(KeyCode::Backspace) && pontos.pop().is_some() {
                modo.0 = Modo::AreaDoChao { jeito, refazer, pontos };
            } else if !ui.ponteiro && botoes.just_pressed(MouseButton::Left) {
                if let Some(p) = raio.and_then(|r| ponto_sob_cursor(&mut ray_cast, r, &HashSet::new())) {
                    let b = bevy_para_blender(p);
                    pontos.push([arredonda(b[0]), arredonda(b[1])]);
                    modo.0 = Modo::AreaDoChao { jeito, refazer, pontos };
                }
            }
        }
        Modo::Trilha { plano, acao } => {
            if botoes.just_pressed(MouseButton::Right) || teclas.just_pressed(KeyCode::Enter) {
                modo.0 = Modo::Normal;
                registro.add("Trilha pronta");
                return;
            }
            if !ui.ponteiro && botoes.just_pressed(MouseButton::Left) {
                if let Some(p) = raio.and_then(|r| ponto_sob_cursor(&mut ray_cast, r, &HashSet::new())) {
                    let b = bevy_para_blender(p);
                    let xy = [arredonda(encaixar(b[0], &grade, true)), arredonda(encaixar(b[1], &grade, true))];
                    doc.editar(|c| {
                        if let Some(a) = c.plano_mut(&plano).and_then(|pl| pl.acoes.get_mut(acao)) {
                            a.trilha.push(xy);
                        }
                    });
                }
            }
        }
    }
}

/// Alças nas mãos e nos pés do personagem selecionado: arrastar leva o membro até o mouse
/// (o cotovelo/joelho dobra sozinho). Roda antes de `interagir` para o clique na alça não virar seleção.
#[allow(clippy::too_many_arguments)]
pub fn alcas(
    mut doc: ResMut<Doc>,
    mut modo: ResMut<EstadoModo>,
    selecao: Res<Selecao>,
    mut registro: ResMut<Registro>,
    bib: Res<crate::personagem::BibliotecaPoses>,
    entrada: Entrada,
    esqueletos: Query<(&PecaId, &crate::personagem::Esqueleto)>,
    mut gizmos: Gizmos<GizmoAlcas>,
    mut criador: ResMut<crate::poses::CriadorPoses>,
) {
    use crate::personagem::{alcancar, pontas_no_mundo, Membro};
    let Ok(janela) = entrada.janela.single() else { return };
    let Ok((cam, cam_gt)) = entrada.camera.single() else { return };

    // girando uma articulação (criador de poses): em volta do eixo da câmera, como o R do Blender;
    // com Shift, arrastar de lado gira em volta do "para cima" da tela e para cima/baixo em volta do "lado".
    if let Modo::GirarOsso { id, osso, anterior } = modo.0.clone() {
        if !entrada.botoes.pressed(MouseButton::Left) {
            modo.0 = Modo::Normal;
            if let Some(p) = doc.cena.peca(&id) {
                registro.add(format!("Você girou {} de {}", crate::poses::nome_do_osso(&osso), p.nome));
            }
            return;
        }
        let Some(cursor) = janela.cursor_position() else { return };
        if cursor == anterior {
            return;
        }
        let (Some(p), Some((_, esq))) = (doc.cena.peca(&id).cloned(), esqueletos.iter().find(|(pid, _)| pid.0 == id)) else { return };
        let Some(centro_mundo) = crate::personagem::osso_no_mundo(&doc.cena, &p, esq, &bib, &osso) else { return };
        let shift = entrada.teclas.pressed(KeyCode::ShiftLeft) || entrada.teclas.pressed(KeyCode::ShiftRight);
        let giro = if shift {
            let d = cursor - anterior;
            if d.x.abs() >= d.y.abs() {
                Some((cam_gt.up().as_vec3(), d.x * 0.012))
            } else {
                Some((cam_gt.right().as_vec3(), d.y * 0.012))
            }
        } else {
            let Ok(centro) = cam.world_to_viewport(cam_gt, centro_mundo) else { return };
            let (a0, a1) = (anterior - centro, cursor - centro);
            if a0.length() < 4.0 || a1.length() < 4.0 {
                None
            } else {
                // na tela o y cresce para baixo: o giro visto (anti-horário) é o ângulo com o sinal trocado
                Some(((cam_gt.translation() - centro_mundo).normalize_or_zero(), -a0.angle_to(a1)))
            }
        };
        if let Some((eixo, ang)) = giro {
            if let Some(g) = crate::poses::girar_no_mundo(&doc.cena, &p, esq, &bib, &osso, eixo, ang) {
                let sim = criador.simetrico;
                doc.mexer(|c| {
                    if let Some(x) = c.peca_mut(&id) {
                        crate::poses::definir_osso(x.pose.get_or_insert_with(Default::default), &osso, g, sim);
                    }
                });
            }
        }
        modo.0 = Modo::GirarOsso { id, osso, anterior: cursor };
        return;
    }

    if let Modo::ArrastarAlca { id, membro, plano } = modo.0.clone() {
        if !entrada.botoes.pressed(MouseButton::Left) {
            modo.0 = Modo::Normal;
            if let Some(p) = doc.cena.peca(&id) {
                registro.add(format!("Você moveu {} de {}", membro.replace('_', " "), p.nome));
            }
            return;
        }
        let (Some(p), Some((_, esq))) = (doc.cena.peca(&id).cloned(), esqueletos.iter().find(|(pid, _)| pid.0 == id)) else { return };
        let Some(raio) = raio_do_cursor(janela, cam, cam_gt) else { return };
        // plano de frente para a câmera, passando pelo ponto onde a alça estava
        let normal = (cam_gt.translation() - plano).normalize_or_zero();
        let den = raio.direction.dot(normal);
        if den.abs() < 1e-5 {
            return;
        }
        let t = (plano - raio.origin).dot(normal) / den;
        if t <= 0.0 {
            return;
        }
        let alvo = raio.origin + raio.direction * t;
        let Some(m) = Membro::de_texto(&membro) else { return };
        if let Ok((ossos, _)) = alcancar(&doc.cena, &p, esq, &bib, &m, alvo) {
            doc.mexer(|c| {
                if let Some(x) = c.peca_mut(&id) {
                    x.pose.get_or_insert_with(Default::default).ossos.extend(ossos);
                }
            });
        }
        return;
    }

    if !matches!(modo.0, Modo::Normal) {
        return;
    }
    let Some(id) = selecao.id.clone() else { return };
    let (Some(p), Some((_, esq))) = (doc.cena.peca(&id).cloned(), esqueletos.iter().find(|(pid, _)| pid.0 == id)) else { return };
    let pontas = pontas_no_mundo(&doc.cena, &p, esq, &bib);
    let cursor = janela.cursor_position();
    let mut perto: Option<(&str, Vec3)> = None;
    for (nome, pos) in &pontas {
        let tela = cam.world_to_viewport(cam_gt, *pos).ok();
        let sob = matches!((cursor, tela), (Some(c), Some(t)) if c.distance(t) < 14.0);
        let cor = if sob { Color::srgb(1.0, 0.95, 0.2) } else if nome.starts_with("mao") { Color::srgb(0.2, 0.9, 1.0) } else { Color::srgb(1.0, 0.5, 0.3) };
        gizmos.sphere(Isometry3d::from_translation(*pos), 0.06, cor);
        if sob {
            perto = Some((nome, *pos));
        }
    }
    if let Some((nome, pos)) = perto {
        if !entrada.ui.ponteiro && entrada.botoes.just_pressed(MouseButton::Left) {
            doc.marcar_desfazer();
            modo.0 = Modo::ArrastarAlca { id, membro: nome.to_string(), plano: pos };
        }
        return;
    }
    // criador de poses aberto: uma bolinha verde em cada articulação
    if !criador.aberto {
        return;
    }
    let mut sob: Option<(&str, f32)> = None;
    let juntas = crate::poses::articulacoes_no_mundo(&doc.cena, &p, esq, &bib);
    for (osso, pos) in &juntas {
        if let (Some(c), Ok(t)) = (cursor, cam.world_to_viewport(cam_gt, *pos)) {
            let d = c.distance(t);
            if d < 10.0 && sob.is_none_or(|(_, m)| d < m) {
                sob = Some((osso, d));
            }
        }
    }
    let par = criador.osso.as_deref().filter(|_| criador.simetrico).and_then(crate::poses::espelho);
    for (osso, pos) in &juntas {
        let cor = if sob.is_some_and(|(o, _)| o == *osso) {
            Color::WHITE
        } else if criador.osso.as_deref() == Some(*osso) {
            Color::srgb(1.0, 0.9, 0.2)
        } else if par.as_deref() == Some(*osso) {
            Color::srgb(0.8, 0.7, 0.3)
        } else {
            Color::srgb(0.35, 0.85, 0.45)
        };
        gizmos.sphere(Isometry3d::from_translation(*pos), 0.035, cor);
    }
    if let (Some((osso, _)), Some(c)) = (sob, cursor) {
        if !entrada.ui.ponteiro && entrada.botoes.just_pressed(MouseButton::Left) {
            doc.marcar_desfazer();
            criador.osso = Some(osso.to_string());
            modo.0 = Modo::GirarOsso { id, osso: osso.to_string(), anterior: c };
        }
    }
}

/// Atalhos de teclado que valem fora do modo Colocar (valem para todas as peças selecionadas).
#[allow(clippy::too_many_arguments)]
pub fn atalhos(
    mut doc: ResMut<Doc>,
    mut modo: ResMut<EstadoModo>,
    mut selecao: ResMut<Selecao>,
    mut registro: ResMut<Registro>,
    mut orbita: ResMut<Orbita>,
    ui: Res<MouseNaInterface>,
    teclas: Res<ButtonInput<KeyCode>>,
    config: Res<Config>,
    pecas: Query<(&PecaId, &Limites)>,
    mut transf: ResMut<crate::estado::AreaTransferencia>,
    mut formato: ResMut<crate::estado::Formato>,
) {
    if ui.teclado {
        return;
    }
    let ctrl = teclas.pressed(KeyCode::ControlLeft) || teclas.pressed(KeyCode::ControlRight);
    let shift = teclas.pressed(KeyCode::ShiftLeft) || teclas.pressed(KeyCode::ShiftRight);

    if ctrl && teclas.just_pressed(KeyCode::KeyZ) {
        if doc.desfazer() {
            registro.add("Desfeito");
        }
        return;
    }
    if ctrl && teclas.just_pressed(KeyCode::KeyY) {
        if doc.refazer() {
            registro.add("Refeito");
        }
        return;
    }
    if ctrl && teclas.just_pressed(KeyCode::KeyS) {
        match doc.salvar() {
            Ok(()) => registro.add(format!("Salvo em {}", doc.caminho.display())),
            Err(e) => registro.add(format!("Erro ao salvar: {e}")),
        }
        return;
    }
    if teclas.just_pressed(KeyCode::Escape) {
        if matches!(modo.0, Modo::Normal) {
            selecao.so(None);
        }
        modo.0 = Modo::Normal;
        return;
    }
    if !matches!(modo.0, Modo::Normal) {
        return;
    }
    if ctrl && teclas.just_pressed(KeyCode::KeyA) {
        let todas: Vec<String> = doc.cena.mundo.pecas.iter().map(|p| p.id.clone()).collect();
        registro.add(format!("{} peças selecionadas", todas.len()));
        selecao.definir(todas);
        return;
    }
    // Ctrl+V cola mesmo sem nada selecionado: logo ao lado do que foi copiado (os grupos viram grupos novos)
    if ctrl && !shift && teclas.just_pressed(KeyCode::KeyV) && !transf.0.is_empty() {
        let passo = transf.1;
        let copias = transf.0.clone();
        let novos = colar(&mut doc, copias, passo);
        // a próxima colagem cai mais um passo para o lado
        for p in transf.0.iter_mut() {
            p.pos[0] += passo;
        }
        registro.add(format!("Colado: {} peça(s), {:.2} m para o lado", novos.len(), passo));
        selecao.definir(novos);
        return;
    }
    let todos: Vec<String> = selecao.todos().into_iter().filter(|i| doc.cena.peca(i).is_some()).collect();
    if todos.len() != selecao.quantas() {
        selecao.definir(todos.clone());
    }
    let Some(id) = todos.first().cloned() else { return };

    if ctrl && !shift && teclas.just_pressed(KeyCode::KeyC) {
        transf.0 = todos.iter().filter_map(|i| doc.cena.peca(i).cloned()).collect();
        transf.1 = largura_x(&doc.cena, &todos, &pecas);
        registro.add(format!("Copiado: {} peça(s) (Ctrl+V cola ao lado)", transf.0.len()));
        return;
    }
    // Ctrl+G agrupa; Ctrl+Shift+G desagrupa
    if ctrl && teclas.just_pressed(KeyCode::KeyG) {
        if shift {
            doc.editar(|c| {
                for i in &todos {
                    if let Some(p) = c.peca_mut(i) {
                        p.grupo = None;
                    }
                }
            });
            registro.add(format!("Desagrupado: {} peça(s)", todos.len()));
        } else if todos.len() >= 2 {
            let g = doc.cena.novo_grupo();
            doc.editar(|c| {
                for i in &todos {
                    if let Some(p) = c.peca_mut(i) {
                        p.grupo = Some(g.clone());
                    }
                }
            });
            registro.add(format!("Grupo {g}: {} peças (clique pega todas · Alt+clique pega uma · Ctrl+Shift+G desagrupa)", todos.len()));
        }
        return;
    }
    // pincel de formato pelo teclado
    if ctrl && shift && teclas.just_pressed(KeyCode::KeyC) {
        if let Some(p) = doc.cena.peca(&id) {
            formato.copiar(p);
            registro.add(format!("Formato de {} copiado (altura, giro, tamanho): Ctrl+Shift+V aplica", p.nome));
        }
        return;
    }
    if ctrl && shift && teclas.just_pressed(KeyCode::KeyV) && formato.copiado.is_some() {
        let alvo: Vec<String> = todos.clone();
        let f = &*formato;
        doc.editar(|c| {
            for i in &alvo {
                if let Some(p) = c.peca_mut(i) {
                    f.aplicar(p);
                }
            }
        });
        registro.add(format!("Formato aplicado em {} peça(s)", alvo.len()));
        return;
    }
    if teclas.just_pressed(KeyCode::KeyR) && !ctrl {
        let passo = if shift { -config.giro_tecla_r } else { config.giro_tecla_r };
        doc.editar(|c| {
            for i in &todos {
                if let Some(p) = c.peca_mut(i) {
                    p.giro[2] = (p.giro[2] + passo).rem_euclid(360.0);
                }
            }
        });
    }
    // + e − mudam o tamanho em 10%
    let maior = teclas.just_pressed(KeyCode::Equal) || teclas.just_pressed(KeyCode::NumpadAdd);
    let menor = teclas.just_pressed(KeyCode::Minus) || teclas.just_pressed(KeyCode::NumpadSubtract);
    if (maior || menor) && !ctrl {
        let k = if maior { 1.1 } else { 1.0 / 1.1 };
        doc.editar(|c| {
            for i in &todos {
                if let Some(p) = c.peca_mut(i) {
                    p.escala = (p.escala * k).clamp(0.0001, 10000.0);
                }
            }
        });
        registro.add(format!("Tamanho {} 10% ({} peça(s))", if maior { "+" } else { "−" }, todos.len()));
    }
    if teclas.just_pressed(KeyCode::Delete) || teclas.just_pressed(KeyCode::Backspace) {
        let alvo: std::collections::HashSet<String> = todos.iter().cloned().collect();
        doc.editar(|c| c.mundo.pecas.retain(|p| !alvo.contains(&p.id)));
        registro.add(format!("Você apagou {} peça(s)", alvo.len()));
        selecao.so(None);
    }
    if ctrl && teclas.just_pressed(KeyCode::KeyD) {
        let passo = largura_x(&doc.cena, &todos, &pecas);
        let copias: Vec<Peca> = todos.iter().filter_map(|i| doc.cena.peca(i).cloned()).collect();
        let novos = colar(&mut doc, copias, passo);
        registro.add(format!("Duplicado: {} peça(s), logo ao lado", novos.len()));
        selecao.definir(novos);
    }
    if teclas.just_pressed(KeyCode::KeyF) {
        if let Some(p) = doc.cena.peca(&id) {
            let base = blender_para_bevy(p.pos);
            let lim = pecas.iter().find(|(pid, _)| pid.0 == id).map(|(_, l)| *l);
            let (centro, raio) = match lim {
                Some(l) if l.prontos => (base + Vec3::Y * (l.max.y + l.min.y) * 0.5 * p.escala, l.tamanho(p.escala).length()),
                _ => (base, 4.0),
            };
            orbita.foco = centro;
            orbita.distancia = (raio * 1.6).max(2.0);
        }
    }
}

/// Largura das peças juntas no eixo X (para a cópia cair logo ao lado), com uma folga de 30 cm.
fn largura_x(cena: &crate::cena::Cena, ids: &[String], pecas: &Query<(&PecaId, &Limites)>) -> f32 {
    let mut mn = f32::MAX;
    let mut mx = f32::MIN;
    for i in ids {
        let (Some(p), Some((_, l))) = (cena.peca(i), pecas.iter().find(|(pid, _)| &pid.0 == i)) else { continue };
        if let Some((a, b)) = crate::encaixe::caixa_mundo(cena, p, l) {
            mn = mn.min(a.x);
            mx = mx.max(b.x);
        }
    }
    if mx > mn {
        arredonda(mx - mn + 0.3)
    } else {
        1.0
    }
}

/// Põe cópias das peças `passo` metros para o lado (em X); cada grupo copiado vira um grupo novo.
fn colar(doc: &mut Doc, copias: Vec<Peca>, passo: f32) -> Vec<String> {
    let mut novos = vec![];
    doc.editar(|c| {
        let mut grupos: HashMap<String, String> = HashMap::new();
        for mut p in copias {
            p.id = c.novo_id();
            p.pos[0] = arredonda(p.pos[0] + passo);
            if let Some(g) = p.grupo.take() {
                let ng = match grupos.get(&g) {
                    Some(n) => n.clone(),
                    None => {
                        let n = c.novo_grupo();
                        grupos.insert(g, n.clone());
                        n
                    }
                };
                p.grupo = Some(ng);
            }
            novos.push(p.id.clone());
            c.mundo.pecas.push(p);
        }
    });
    novos
}

/// Desenha a grade, a caixa da seleção e a do fantasma.
pub fn desenhar(
    mut gizmos: Gizmos,
    orbita: Res<Orbita>,
    grade: Res<Grade>,
    selecao: Res<Selecao>,
    doc: Res<Doc>,
    pecas: Query<(&PecaId, &Limites)>,
    fantasma: Query<(&Transform, &Limites), With<Fantasma>>,
    encaixe: Res<crate::encaixe::PontoEncaixe>,
) {
    // junta que encaixou
    if let Some(p) = encaixe.0 {
        gizmos.sphere(Isometry3d::from_translation(p), 0.12, Color::srgb(0.2, 1.0, 0.4));
    }
    // caixa roxa em volta de cada grupo selecionado (como no Figma)
    let mut grupos: HashMap<String, (Vec3, Vec3)> = HashMap::new();
    for id in selecao.todos() {
        let Some(p) = doc.cena.peca(&id) else { continue };
        let (Some(g), Some((_, l))) = (p.grupo.clone(), pecas.iter().find(|(pid, _)| pid.0 == id)) else { continue };
        if let Some((a, b)) = crate::encaixe::caixa_mundo(&doc.cena, p, l) {
            let e = grupos.entry(g).or_insert((a, b));
            e.0 = e.0.min(a);
            e.1 = e.1.max(b);
        }
    }
    for (a, b) in grupos.values() {
        let folga = Vec3::splat(0.05);
        let (a, b) = (*a - folga, *b + folga);
        gizmos.cube(Transform::from_translation((a + b) * 0.5).with_scale(b - a), Color::srgb(0.75, 0.4, 1.0));
    }
    if grade.ligada && grade.tamanho > 0.0 {
        let n = ((orbita.distancia * 1.5 / grade.tamanho) as u32).clamp(10, 200);
        let centro = Vec3::new(
            (orbita.foco.x / grade.tamanho).round() * grade.tamanho,
            0.005,
            (orbita.foco.z / grade.tamanho).round() * grade.tamanho,
        );
        gizmos.grid(
            Isometry3d::new(centro, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            UVec2::splat(n),
            Vec2::splat(grade.tamanho),
            Color::srgba(1.0, 1.0, 1.0, 0.12),
        );
    }
    for (i, id) in selecao.todos().iter().enumerate() {
        if let (Some(p), Some((_, l))) = (doc.cena.peca(id), pecas.iter().find(|(pid, _)| &pid.0 == id)) {
            if l.prontos {
                let mut t = transform_da_peca(p);
                t.scale = doc.cena.escala_vec(p);
                // a principal em amarelo; as outras em laranja
                let cor = if i == 0 { Color::srgb(1.0, 0.85, 0.1) } else { Color::srgb(1.0, 0.55, 0.15) };
                caixa(&mut gizmos, &t, l, cor);
            }
        }
    }
    for (t, l) in &fantasma {
        if l.prontos && t.translation.y > -100.0 {
            caixa(&mut gizmos, t, l, Color::srgb(0.2, 0.8, 1.0));
        }
    }
}

fn caixa(gizmos: &mut Gizmos, t: &Transform, l: &Limites, cor: Color) {
    let centro = (l.min + l.max) * 0.5;
    let tam = (l.max - l.min).max(Vec3::splat(0.01));
    let local = Transform::from_translation(centro).with_scale(tam);
    gizmos.cube(t.mul_transform(local), cor);
}

/// Mantém o título da janela com o nome da cena e um * se não foi salvo.
pub fn titulo_janela(doc: Res<Doc>, mut janela: Query<&mut Window, With<PrimaryWindow>>) {
    if !doc.is_changed() {
        return;
    }
    if let Ok(mut j) = janela.single_mut() {
        let nome = doc.caminho.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let t = format!("Criador de Cena 3D — {}{}", nome, if doc.modificado() { " *" } else { "" });
        if j.title != t {
            j.title = t;
        }
    }
}

pub fn iniciar_grade(mut commands: Commands, config: Res<Config>) {
    commands.insert_resource(Grade { ligada: true, tamanho: config.grade, encaixe: true, repartir: true });
}

/// A câmera da janela (a da foto é outra).
#[derive(Component)]
pub struct CameraPrincipal;

/// As alças das mãos e pés ficam por cima de tudo (senão a própria mão as esconde).
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct GizmoAlcas;

pub fn configurar_alcas(mut loja: ResMut<GizmoConfigStore>) {
    let (cfg, _) = loja.config_mut::<GizmoAlcas>();
    cfg.depth_bias = -1.0;
    cfg.line.width = 3.0;
    // grade, caixas, alças e trilhas: só na janela, nunca na foto nem no render
    cfg.render_layers = bevy::camera::visibility::RenderLayers::layer(1);
    let (padrao, _) = loja.config_mut::<DefaultGizmoConfigGroup>();
    padrao.render_layers = bevy::camera::visibility::RenderLayers::layer(1);
}

/// No modo Assistir a janela mostra o vídeo limpo: sem grade, trilhas, caixas nem alças.
pub fn guias_no_assistir(tempo: Res<crate::direcao::Tempo>, mut loja: ResMut<GizmoConfigStore>) {
    let ligar = !tempo.sequencia;
    let (padrao, _) = loja.config_mut::<DefaultGizmoConfigGroup>();
    if padrao.enabled != ligar {
        padrao.enabled = ligar;
    }
    let (alcas, _) = loja.config_mut::<GizmoAlcas>();
    if alcas.enabled != ligar {
        alcas.enabled = ligar;
    }
}
