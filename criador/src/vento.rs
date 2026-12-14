//! Vento e veículos: árvores, palmeiras e mato balançando na direção do vento do clima, rodas dos carros girando
//! conforme a distância andada, o carro balançando de leve quando anda e o desfoque de movimento do plano.
//!
//! As contas (balanço, giro das rodas, sacolejo) são as mesmas na ponte do Blender (`criador_ponte.py`), para a prévia
//! e o render baterem.

use std::collections::HashMap;

use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;

use crate::cena::{sorte, Cena, Plano};
use crate::config::Config;
use crate::estado::Doc;
use crate::mundo::PecaId;

// ================================================================ vento nas plantas

/// Quanto a peça balança no vento (1 = árvore), ou None se ela não é planta.
pub fn flexibilidade(modelo: &str, nome: &str) -> Option<f32> {
    let m = format!("{} {}", modelo, nome).to_lowercase();
    let tem = |ps: &[&str]| ps.iter().any(|p| m.contains(p));
    // o que tem nome de planta mas não balança
    if tem(&["terreno", "terrain", "street", "stump", "log", "house", "trunk", "fallen", "sign", "lamp", "lantern", "cut-tree", "lumber", "toco", "tronco", "casa", "carved", "statue", "planter-box", "fence"]) {
        return None;
    }
    if tem(&["grass", "reed", "wheat", "fern", "flower", "tuft", "weed", "capim", "mato", "trigo", "flor", "samambaia", "crop", "corn"]) {
        Some(1.8)
    } else if tem(&["bush", "shrub", "hedge", "arbusto", "plant", "planta", "bamboo", "bambu"]) {
        Some(1.35)
    } else if tem(&["palm", "palmeira", "coconut", "coqueiro"]) {
        Some(1.2)
    } else if tem(&["tree", "pine", "birch", "oak", "willow", "maple", "spruce", "fir", "cypress", "cedar", "poplar", "arvore", "árvore", "pinheiro", "conifer", "sapling", "canopy"]) {
        Some(1.0)
    } else {
        None
    }
}

/// Onde o plano começa no vídeo inteiro (o vento segue de um plano para o outro sem pular).
pub fn inicio_do_plano(cena: &Cena, plano: Option<&str>) -> f32 {
    let Some(id) = plano else { return 0.0 };
    crate::direcao::linha_do_video(cena).iter().find(|x| x.0 == id).map(|x| x.1).unwrap_or(0.0)
}

// ================================================================ veículos

/// Peça que é veículo (pelo nome do modelo): carro, caminhão, ônibus, moto.
pub fn eh_veiculo(modelo: &str, nome: &str) -> bool {
    let m = format!("{} {}", modelo, nome).to_lowercase();
    let tem = |ps: &[&str]| ps.iter().any(|p| m.contains(p));
    tem(&["car", "truck", "van", "bus", "taxi", "pickup", "sedan", "jeep", "ambulance", "suv", "motorcycle", "scooter", "tractor", "lorry", "hatchback", "coupe", "wagon", "carro", "caminh", "onibus", "ônibus", "moto", "trator", "viatura"])
        && !tem(&["cart", "carpet", "card", "scar", "carton", "caravan-park", "cargo-net", "carousel", "vanity", "bush", "busk", "lift-car", "diner-car"])
}

/// Nome de nó que é roda (os carros do Polyfork têm "wheel-fl", "tyre-fl"...).
pub fn eh_roda(nome: &str) -> bool {
    let n = nome.to_lowercase();
    n.starts_with("wheel") || n.starts_with("tyre") || n.starts_with("tire") || n.starts_with("roda") || n.starts_with("pneu")
}

/// Metros andados pela peça até o segundo `t` do plano (soma das trilhas das ações). As rodas giram por isto.
pub fn distancia_andada(plano: &Plano, peca: &str, t: f32) -> f32 {
    plano
        .acoes
        .iter()
        .filter(|a| a.peca == peca && a.trilha.len() >= 2)
        .map(|a| {
            let dur = crate::direcao::duracao(a, plano).max(1e-3);
            crate::direcao::comprimento(&a.trilha) * ((t - a.de) / dur).clamp(0.0, 1.0)
        })
        .sum()
}

/// Velocidade (m/s) da peça no segundo `t`.
pub fn velocidade(plano: &Plano, peca: &str, t: f32) -> f32 {
    let d = 0.05;
    (distancia_andada(plano, peca, t + d) - distancia_andada(plano, peca, (t - d).max(0.0))) / (t + d - (t - d).max(0.0))
}

/// Sacolejo do carro andando (metros para cima): mais forte quanto mais rápido. Igual no Blender.
pub fn sacolejo(id: &str, t: f32, vel: f32) -> f32 {
    if vel <= 0.05 {
        return 0.0;
    }
    let ph = sorte(&format!("{id}:sacolejo")) * std::f32::consts::TAU;
    let forca = (vel / 8.0).min(1.0) * 0.014;
    forca * (0.6 * (std::f32::consts::TAU * 1.6 * t + ph).sin() + 0.4 * (std::f32::consts::TAU * 3.7 * t + 2.0 * ph).sin())
}

/// Parte da carroceria (o que não é roda nem carrega roda): o lugar de repouso, onde ela está ligada no carro e o ponto
/// em volta do qual balança na suspensão. As rodas não balançam: ficam no chão.
#[derive(Component)]
pub struct Carroceria {
    base: Transform,
    pai: Mat4,
    pivo: Vec3,
}

/// Coisa posta por cima da carroceria (as luzes de trás), filha direta da peça: balança junto. Guarda o lugar de repouso.
#[derive(Component)]
pub struct Carona(pub Transform);

/// Uma roda achada no modelo: giro de repouso, raio (altura do eixo), quanto ela fica à esquerda do meio do carro
/// (as de dentro da curva rodam menos), se é da frente (vira com o volante) e a distância entre os eixos do carro.
/// Tudo em metros do mundo.
#[derive(Component)]
pub struct Roda {
    base: Quat,
    lugar: Vec3,
    /// "para cima" do carro, um metro do mundo, visto do pai da roda (a roda sobe e desce no chão torcido)
    cima: Vec3,
    raio: f32,
    esquerda: f32,
    frente: bool,
    entre_eixos: f32,
}

/// Rodas e carroceria de cada carro (raiz da peça: partes), achadas quando o modelo termina de carregar.
#[derive(Default)]
pub struct PartesDosCarros {
    por_raiz: HashMap<Entity, (Vec<Entity>, Vec<Entity>)>,
    mexendo: bool,
}

/// Gira e vira as rodas das peças que andam no plano e balança a carroceria na suspensão. As rodas não balançam: quem
/// põe o carro no chão é `direcao::apoio_do_carro`; aqui só a carroceria inclina e sacoleja por cima delas.
#[allow(clippy::too_many_arguments)]
pub fn girar_rodas(
    mut commands: Commands,
    doc: Res<Doc>,
    tempo: Res<crate::direcao::Tempo>,
    mut achadas: Local<PartesDosCarros>,
    raizes: Query<(Entity, &PecaId)>,
    filhos: Query<&Children>,
    pais: Query<&ChildOf>,
    nomes: Query<&Name>,
    globais: Query<&GlobalTransform>,
    rodas: Query<&Roda>,
    corpos: Query<&Carroceria>,
    caronas: Query<&Carona>,
    mut trs: Query<&mut Transform>,
) {
    let plano = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id));
    // quem anda neste plano
    let andam: Vec<&str> = plano.map(|p| p.acoes.iter().filter(|a| a.trilha.len() >= 2).map(|a| a.peca.as_str()).collect()).unwrap_or_default();
    // quem não anda (ou parou de andar) volta ao repouso
    if achadas.mexendo {
        for (raiz, id) in &raizes {
            if andam.contains(&id.0.as_str()) {
                continue;
            }
            let Some((lista, corpo)) = achadas.por_raiz.get(&raiz) else { continue };
            for &e in lista {
                if let (Ok(r), Ok(mut tr)) = (rodas.get(e), trs.get_mut(e)) {
                    if tr.rotation != r.base || tr.translation != r.lugar {
                        tr.rotation = r.base;
                        tr.translation = r.lugar;
                    }
                }
            }
            for &e in corpo {
                if let (Ok(c), Ok(mut tr)) = (corpos.get(e), trs.get_mut(e)) {
                    if *tr != c.base {
                        *tr = c.base;
                    }
                }
            }
            for e in filhos.get(raiz).into_iter().flat_map(|c| c.iter()) {
                if let (Ok(c), Ok(mut tr)) = (caronas.get(e), trs.get_mut(e)) {
                    if *tr != c.0 {
                        *tr = c.0;
                    }
                }
            }
        }
    }
    achadas.mexendo = !andam.is_empty();
    let Some(plano) = plano else { return };
    for (raiz, id) in &raizes {
        if !andam.contains(&id.0.as_str()) {
            continue;
        }
        // acha as partes uma vez (roda: só a de cima, "wheel-fl" gira e a "tyre-fl" dentro dela vai junto)
        if !achadas.por_raiz.get(&raiz).is_some_and(|l| !l.0.is_empty()) {
            let e_roda = |e: Entity| nomes.get(e).is_ok_and(|n| eh_roda(n.as_str()));
            let tem_roda = |e: Entity| e_roda(e) || filhos.iter_descendants(e).any(e_roda);
            let (mut lista, mut corpo) = (vec![], vec![]);
            let mut pilha: Vec<Entity> = filhos.get(raiz).map(|c| c.iter().collect()).unwrap_or_default();
            while let Some(e) = pilha.pop() {
                if e_roda(e) {
                    lista.push(e);
                } else if tem_roda(e) {
                    pilha.extend(filhos.get(e).into_iter().flat_map(|c| c.iter()));
                } else if trs.contains(e) && !caronas.contains(e) {
                    corpo.push(e);
                }
            }
            if lista.is_empty() {
                continue;
            }
            // onde cada roda fica no carro (no espaço do modelo: X para a esquerda, Z para a frente)
            let g_raiz = globais.get(raiz).map(|g| g.affine()).unwrap_or_default();
            let inversa = g_raiz.inverse();
            let escala = g_raiz.matrix3.y_axis.length().max(1e-3);
            let locais: Vec<Vec3> = lista.iter().map(|&e| globais.get(e).map(|g| inversa.transform_point3(g.translation())).unwrap_or(Vec3::ZERO)).collect();
            let meio_z = locais.iter().map(|l| l.z).sum::<f32>() / locais.len() as f32;
            let altura_eixo = locais.iter().map(|l| l.y).sum::<f32>() / locais.len() as f32;
            let media = |frente: bool| {
                let zs: Vec<f32> = locais.iter().map(|l| l.z).filter(|z| (*z > meio_z + 0.05) == frente).collect();
                if zs.is_empty() { meio_z } else { zs.iter().sum::<f32>() / zs.len() as f32 }
            };
            let entre_eixos = ((media(true) - media(false)) * escala).max(0.5);
            // o pai de cada parte, visto do carro (os nós do meio ficam parados, então vale sempre)
            let pai_de = |e: Entity| pais.get(e).ok().and_then(|p| globais.get(p.parent()).ok()).map(|g| Mat4::from(inversa * g.affine())).unwrap_or(Mat4::IDENTITY);
            for (&e, l) in lista.iter().zip(&locais) {
                let Ok(tr) = trs.get(e) else { continue };
                commands.entity(e).insert(Roda {
                    base: tr.rotation,
                    lugar: tr.translation,
                    cima: pai_de(e).inverse().transform_vector3(Vec3::Y / escala),
                    raio: (l.y * escala).clamp(0.12, 1.5),
                    esquerda: l.x * escala,
                    frente: l.z > meio_z + 0.05,
                    entre_eixos,
                });
            }
            for &e in &corpo {
                let Ok(tr) = trs.get(e) else { continue };
                commands.entity(e).insert(Carroceria { base: *tr, pai: pai_de(e), pivo: Vec3::new(0.0, altura_eixo, meio_z) });
            }
            achadas.por_raiz.insert(raiz, (lista, corpo));
            continue; // os componentes entram no próximo quadro
        }
        // a condução do Crucible (ver `conducao.rs`): metros andados, quanto o carro já virou e a velocidade;
        // peça que não é veículo mas tem rodas (carrinho) anda na trilha reta
        let peca = doc.cena.peca(&id.0);
        let conduz = peca.and_then(|p| crate::conducao::pose_no_plano(plano, p, tempo.t));
        let (anda, virou, vel) = match &conduz {
            Some((p, total)) => (*total as f32, p.virou as f32, p.vel as f32),
            None => (distancia_andada(plano, &id.0, tempo.t), 0.0, velocidade(plano, &id.0, tempo.t)),
        };
        let torcao = conduz.as_ref().and_then(|(p, _)| crate::conducao::chao_da_peca(plano, &id.0, tempo.t).and_then(|c| crate::direcao::apoio_do_carro(c, p.distancia as f32))).map(|a| a.torcao).unwrap_or(0.0);
        let Some((lista, corpo)) = achadas.por_raiz.get(&raiz) else { continue };
        for &e in lista {
            if let (Ok(r), Ok(mut tr)) = (rodas.get(e), trs.get_mut(e)) {
                // a frente do modelo é +Z: rolar para a frente é girar em volta do X, positivo; numa curva a roda de
                // dentro anda menos (a da esquerda, numa curva à esquerda). As da frente viram com o volante.
                let giro = (anda - r.esquerda * virou) / r.raio;
                let volante = conduz.as_ref().filter(|_| r.frente).map(|(p, _)| p.esterco(r.entre_eixos as f64) as f32).unwrap_or(0.0);
                tr.rotation = r.base * Quat::from_rotation_y(volante) * Quat::from_rotation_x(giro);
                // chão torcido: duas rodas na diagonal sobem, as outras duas descem
                tr.translation = r.lugar + r.cima * if r.frente == (r.esquerda > 0.0) { torcao } else { -torcao };
            }
        }
        // a carroceria por cima das rodas: afunda ao acelerar e frear, inclina na curva e sacoleja
        let (arfagem, rolagem) = conduz.as_ref().map(|(p, _)| (p.arfagem as f32, p.rolagem as f32)).unwrap_or((0.0, 0.0));
        let sobe = sacolejo(&id.0, tempo.t, vel);
        let gira = Quat::from_rotation_z(rolagem) * Quat::from_rotation_x(-arfagem);
        let balanco_em = |pivo: Vec3| Mat4::from_translation(pivo + Vec3::Y * sobe) * Mat4::from_quat(gira) * Mat4::from_translation(-pivo);
        let pivo = corpo.iter().find_map(|&e| corpos.get(e).ok()).map(|c| c.pivo);
        for e in filhos.get(raiz).into_iter().flat_map(|c| c.iter()) {
            if let (Ok(c), Ok(mut tr), Some(pivo)) = (caronas.get(e), trs.get_mut(e), pivo) {
                *tr = Transform::from_matrix(balanco_em(pivo) * c.0.to_matrix());
            }
        }
        for &e in corpo {
            if let (Ok(c), Ok(mut tr)) = (corpos.get(e), trs.get_mut(e)) {
                let balanco = balanco_em(c.pivo);
                *tr = Transform::from_matrix(c.pai.inverse() * balanco * c.pai * c.base.to_matrix());
            }
        }
    }
}

/// Desfoque de movimento nas câmeras quando o plano pede (efeito "borrão"): o fundo borra quando a câmera segue o carro.
pub fn desfoque(
    mut commands: Commands,
    doc: Res<Doc>,
    tempo: Res<crate::direcao::Tempo>,
    cameras: Query<(Entity, Option<&MotionBlur>), With<Camera3d>>,
) {
    let b = tempo
        .plano
        .as_ref()
        .filter(|_| tempo.vista)
        .and_then(|id| doc.cena.plano(id))
        .and_then(|p| p.efeitos.borrao)
        .unwrap_or(0.0);
    for (e, atual) in &cameras {
        match (b > 0.0, atual) {
            (true, Some(m)) if (m.shutter_angle - b * 1.25).abs() < 1e-3 => {}
            (true, _) => {
                commands.entity(e).insert(MotionBlur { shutter_angle: b * 1.25, samples: 3 });
            }
            (false, Some(_)) => {
                commands.entity(e).remove::<MotionBlur>();
            }
            (false, None) => {}
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn quem_balanca_no_vento() {
        assert_eq!(flexibilidade("tall-pine-tree-ab4108", "Tall Pine Tree"), Some(1.0));
        assert_eq!(flexibilidade("grass-tuft-5ccff0", "Grass Tuft"), Some(1.8));
        assert!(flexibilidade("tree-stump-123", "Tree Stump").is_none());
        assert!(flexibilidade("cobra-head-street-light", "Street light").is_none());
        assert!(flexibilidade("family-minivan", "Minivan").is_none());
        assert_eq!(flexibilidade("meus/arvore", "Árvore"), Some(1.0));
    }

    #[test]
    fn terreno_nao_balanca() {
        // "floresta" contém "flor": o terreno da floresta balançava inteiro com a rua
        assert_eq!(flexibilidade("meus/terreno-floresta-com-rua--414c378a", "Terreno Floresta com rua"), None);
        assert_eq!(flexibilidade("big-terrain-flowers", "x"), None);
        assert!(flexibilidade("flower-pot-red", "Flor").is_some());
    }

    #[test]
    fn rodas_e_sacolejo() {
        let p: Plano = serde_json::from_value(serde_json::json!({
            "id": "001", "segundos": 4.0,
            "acoes": [{"peca": "carro", "de": 1.0, "ate": 3.0, "trilha": [[0.0, 0.0], [20.0, 0.0]]}]
        }))
        .unwrap();
        assert_eq!(distancia_andada(&p, "carro", 0.5), 0.0);
        assert!((distancia_andada(&p, "carro", 2.0) - 10.0).abs() < 1e-3);
        assert!((distancia_andada(&p, "carro", 3.5) - 20.0).abs() < 1e-3);
        assert!((velocidade(&p, "carro", 2.0) - 10.0).abs() < 0.1);
        assert_eq!(sacolejo("carro", 0.5, 0.0), 0.0);
        assert!(sacolejo("carro", 2.0, 10.0).abs() <= 0.015);
        assert!(eh_roda("wheel-fl") && eh_roda("tyre-fr") && !eh_roda("door-left"));
        assert!(eh_veiculo("family-minivan-924de0", "Family Minivan") && eh_veiculo("meus/carro", "Carro"));
        assert!(!eh_veiculo("wooden-hand-cart-3ae5b5", "Wooden Hand Cart") && !eh_veiculo("tall-pine-tree", "Pine"));
    }
}

// ================================================================ vento ponto a ponto (sombreador)

/// O vento no material das plantas (`vento.wesl`): cada ponto do modelo anda conforme a altura dele, o pé fica preso.
/// As contas vêm do Crucible (codepawl/crucible, licença MIT); a ponte do Blender faz a mesma conta em nós.
#[derive(Asset, bevy::render::render_resource::AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct VentoMaterial {
    #[uniform(100)]
    pub vento: VentoUniforme,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, bevy::render::render_resource::ShaderType)]
pub struct VentoUniforme {
    pub tempo: f32,
    pub forca: f32,
    pub rumo_x: f32,
    pub rumo_z: f32,
    pub flex: f32,
    pub altura: f32,
    /// onde fica o pé da planta, visto desta parte do modelo (a copa é uma parte separada, com o zero dela no alto)
    pub pe_x: f32,
    pub pe_y: f32,
    pub pe_z: f32,
    /// 1 = capim das miudezas: muitos pés na mesma malha, a altura de cada ponto vem no UV
    pub capim: f32,
    pub _b: f32,
    pub _c: f32,
}

impl bevy::pbr::MaterialExtension for VentoMaterial {
    fn vertex_shader() -> bevy::shader::ShaderRef {
        "embedded://criador_cena/vento.wesl".into()
    }
    fn prepass_vertex_shader() -> bevy::shader::ShaderRef {
        "embedded://criador_cena/vento_prepass.wesl".into()
    }
    // com a qualidade alta o Criador desenha em modo adiado (deferred): o vértice desse passe também precisa do vento
    fn deferred_vertex_shader() -> bevy::shader::ShaderRef {
        "embedded://criador_cena/vento_prepass.wesl".into()
    }
}

pub type MaterialComVento = bevy::pbr::ExtendedMaterial<StandardMaterial, VentoMaterial>;

/// Malha de planta que já ganhou o material com vento.
#[derive(Component)]
pub struct ComVento;

/// Liga o material com vento e os sombreadores embutidos.
pub fn plugin_vento(app: &mut App) {
    bevy::asset::embedded_asset!(app, "vento.wesl");
    bevy::asset::embedded_asset!(app, "vento_prepass.wesl");
    app.add_plugins(bevy::pbr::MaterialPlugin::<MaterialComVento>::default()).add_systems(Update, vento_nas_plantas);
}

#[derive(Default)]
pub struct MateriaisDoVento {
    /// (material original, flexibilidade, altura, onde está o pé) → material com vento
    feitos: HashMap<(AssetId<StandardMaterial>, u32, u32, [i32; 3]), Handle<MaterialComVento>>,
    /// raízes de plantas já trocadas
    raizes: std::collections::HashSet<Entity>,
}

/// Troca o material das plantas pelo material com vento (uma vez, quando o modelo carrega) e põe o tempo, a força e a
/// direção do vento em todos eles a cada quadro (com o plano aberto, no tempo do plano: a foto bate com o render).
#[allow(clippy::too_many_arguments)]
pub fn vento_nas_plantas(
    mut commands: Commands,
    doc: Res<Doc>,
    config: Res<Config>,
    tempo: Res<crate::direcao::Tempo>,
    relogio: Res<Time>,
    mut feitos: Local<MateriaisDoVento>,
    raizes: Query<(Entity, &PecaId, &crate::mundo::Limites)>,
    filhos: Query<&Children>,
    globais: Query<&GlobalTransform>,
    padroes_nas_malhas: Query<&MeshMaterial3d<StandardMaterial>, Without<ComVento>>,
    padroes: Res<Assets<StandardMaterial>>,
    mut ventos: ResMut<Assets<MaterialComVento>>,
) {
    // plantas novas: troca o material
    for (raiz, id, lim) in &raizes {
        if feitos.raizes.contains(&raiz) || !lim.prontos {
            continue;
        }
        let Some(p) = doc.cena.peca(&id.0) else { continue };
        let extra = p.extra.get("vento");
        if extra.and_then(|v| v.as_bool()) == Some(false) {
            feitos.raizes.insert(raiz);
            continue;
        }
        let Some(flex) = extra.and_then(|v| v.as_f64()).map(|v| v as f32).or_else(|| flexibilidade(&p.modelo, &p.nome)) else {
            feitos.raizes.insert(raiz);
            continue;
        };
        let altura = (lim.max.y - lim.min.y.min(0.0)).max(0.2);
        let pe_no_mundo = globais.get(raiz).map(|g| g.translation()).unwrap_or_default();
        let mut pilha = vec![raiz];
        let mut achou = false;
        while let Some(e) = pilha.pop() {
            if let Ok(c) = filhos.get(e) {
                pilha.extend(c.iter());
            }
            let Ok(m) = padroes_nas_malhas.get(e) else { continue };
            // o pé da planta visto desta parte (igual em todas as cópias do modelo)
            let pe = globais.get(e).map(|g| g.affine().inverse().transform_point3(pe_no_mundo)).unwrap_or_default();
            let chave = (m.0.id(), flex.to_bits(), altura.to_bits(), (pe * 1000.0).round().as_ivec3().to_array());
            let h = match feitos.feitos.get(&chave) {
                Some(h) => h.clone(),
                None => {
                    let Some(base) = padroes.get(&m.0) else { continue };
                    let h = ventos.add(MaterialComVento {
                        base: base.clone(),
                        extension: VentoMaterial { vento: VentoUniforme { flex, altura, pe_x: pe.x, pe_y: pe.y, pe_z: pe.z, ..default() } },
                    });
                    feitos.feitos.insert(chave, h.clone());
                    h
                }
            };
            commands.entity(e).remove::<MeshMaterial3d<StandardMaterial>>().insert((MeshMaterial3d(h), ComVento));
            achou = true;
        }
        if achou {
            feitos.raizes.insert(raiz);
        }
    }
    // o vento de agora em todos os materiais
    let clima = crate::clima::da_cena(&doc.cena, &config);
    let rumo = crate::clima::rumo_do_vento(&clima);
    let t = if tempo.plano.is_some() { tempo.t + inicio_do_plano(&doc.cena, tempo.plano.as_deref()) } else { relogio.elapsed_secs() };
    // no Bevy o chão é x, z (z = -y do Blender)
    let (rx, rz) = (rumo[0], -rumo[1]);
    for h in feitos.feitos.values() {
        let Some(m) = ventos.get(h) else { continue };
        let v = m.extension.vento;
        if v.forca == clima.vento && v.rumo_x == rx && v.rumo_z == rz && (clima.vento <= 0.0 || v.tempo == t) {
            continue;
        }
        if let Some(mut m) = ventos.get_mut(h) {
            m.extension.vento.tempo = t;
            m.extension.vento.forca = clima.vento;
            m.extension.vento.rumo_x = rx;
            m.extension.vento.rumo_z = rz;
        }
    }
}
