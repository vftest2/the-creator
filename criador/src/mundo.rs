//! Liga o documento `.cena` à janela 3D: cada peça vira um modelo, e cada modelo é medido
//! (caixa em volta) para saber onde fica o "pé" dele e poder assentar no chão ou em cima de outra coisa.

use std::collections::{HashMap, HashSet};

use bevy::camera::primitives::Aabb;
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy::prelude::*;

use crate::cena::{blender_para_bevy, giro_para_bevy, Peca};
use crate::estado::Doc;

/// Marca a entidade raiz de uma peça do documento.
#[derive(Component)]
pub struct PecaId(pub String);

/// Arquivo carregado nesta raiz (para saber quando trocar o modelo).
#[derive(Component)]
pub struct ArquivoModelo(pub String);

/// Caixa do modelo no espaço dele mesmo (sem escala/giro da peça), no eixo do Bevy (Y para cima).
#[derive(Component, Default, Clone, Copy)]
pub struct Limites {
    pub min: Vec3,
    pub max: Vec3,
    pub prontos: bool,
}

impl Limites {
    /// Quanto a origem fica acima do pé do modelo, já com a escala.
    pub fn pe(&self, escala: f32) -> f32 {
        -self.min.y * escala
    }
    pub fn tamanho(&self, escala: f32) -> Vec3 {
        (self.max - self.min) * escala
    }
}

/// O "fantasma" que segue o mouse no modo Colocar.
#[derive(Component)]
pub struct Fantasma;

/// O chão (plano grande na altura 0).
#[derive(Component)]
pub struct Chao;

/// Última revisão do documento que a janela 3D já mostrou.
#[derive(Resource, Default)]
pub struct RevisaoVista(pub u64);

pub fn caminho_asset(arquivo: &str) -> String {
    arquivo.replace('\\', "/")
}

pub fn carregar_modelo(asset_server: &AssetServer, arquivo: &str) -> Handle<WorldAsset> {
    asset_server.load(GltfAssetLabel::Scene(0).from_asset(caminho_asset(arquivo)))
}

pub fn transform_da_peca(p: &Peca) -> Transform {
    Transform {
        translation: blender_para_bevy(p.pos),
        rotation: giro_para_bevy(p.giro),
        scale: Vec3::splat(p.escala.max(0.0001)) * p.esticar_bevy(),
    }
}

/// Mantém as entidades iguais ao documento: cria, troca, move e apaga.
pub fn sincronizar(
    mut commands: Commands,
    doc: Res<Doc>,
    mut vista: ResMut<RevisaoVista>,
    asset_server: Res<AssetServer>,
    mut pecas: Query<(Entity, &PecaId, &ArquivoModelo, &mut Transform)>,
) {
    if vista.0 == doc.revisao {
        return;
    }
    vista.0 = doc.revisao;

    let mut existentes: HashMap<String, Entity> = HashMap::new();
    for (e, id, arq, _) in &pecas {
        // Se o arquivo mudou, recria.
        match doc.cena.peca(&id.0) {
            Some(p) if p.arquivo == arq.0 => {
                existentes.insert(id.0.clone(), e);
            }
            _ => commands.entity(e).despawn(),
        }
    }

    for p in &doc.cena.mundo.pecas {
        let mut t = transform_da_peca(p);
        // a altura da ficha do personagem multiplica a escala da peça
        t.scale = doc.cena.escala_vec(p);
        match existentes.get(&p.id) {
            Some(&e) => {
                if let Ok((_, _, _, mut tr)) = pecas.get_mut(e) {
                    if *tr != t {
                        *tr = t;
                    }
                }
            }
            None => {
                commands.spawn((
                    Name::new(format!("{} ({})", p.nome, p.id)),
                    PecaId(p.id.clone()),
                    ArquivoModelo(p.arquivo.clone()),
                    Limites::default(),
                    WorldAssetRoot(carregar_modelo(&asset_server, &p.arquivo)),
                    // segura o arquivo inteiro (não só a cena): pedir o arquivo depois fazia o Bevy ler de novo
                    // e montar o modelo outra vez, e a pose ia para ossos que não existiam mais
                    crate::direcao::AnimacoesAtor { gltf: asset_server.load(caminho_asset(&p.arquivo)), pronto: None },
                    t,
                ));
            }
        }
    }
}

/// Mede a caixa de cada modelo assim que ele termina de carregar.
pub fn medir_limites(
    mut raizes: Query<(Entity, &GlobalTransform, &mut Limites)>,
    filhos: Query<&Children>,
    caixas: Query<(&Aabb, &GlobalTransform)>,
) {
    for (raiz, gt_raiz, mut lim) in &mut raizes {
        if lim.prontos {
            continue;
        }
        let inv = gt_raiz.affine().inverse();
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut achou = false;
        for d in filhos.iter_descendants(raiz) {
            let Ok((aabb, gt)) = caixas.get(d) else { continue };
            let c: Vec3 = aabb.center.into();
            let h: Vec3 = aabb.half_extents.into();
            for sx in [-1.0, 1.0] {
                for sy in [-1.0, 1.0] {
                    for sz in [-1.0, 1.0] {
                        let canto = c + h * Vec3::new(sx, sy, sz);
                        let no_mundo = gt.transform_point(canto);
                        let local = inv.transform_point3(no_mundo);
                        min = min.min(local);
                        max = max.max(local);
                    }
                }
            }
            achou = true;
        }
        if achou && min.is_finite() && max.is_finite() {
            *lim = Limites { min, max, prontos: true };
        }
    }
}

/// Todas as entidades dentro de uma raiz (para não acertar a própria peça com o raio).
pub fn descendentes(raiz: Entity, filhos: &Query<&Children>) -> HashSet<Entity> {
    let mut s: HashSet<Entity> = filhos.iter_descendants(raiz).collect();
    s.insert(raiz);
    s
}

/// Sobe na hierarquia até achar a raiz de uma peça.
pub fn raiz_da_peca(mut e: Entity, pais: &Query<&ChildOf>, ids: &Query<&PecaId>) -> Option<(Entity, String)> {
    loop {
        if let Ok(id) = ids.get(e) {
            return Some((e, id.0.clone()));
        }
        e = pais.get(e).ok()?.parent();
    }
}

/// Altura da superfície mais alta logo abaixo de `de` (no Bevy). Sem nada embaixo, o chão (0).
pub fn superficie_abaixo(ray_cast: &mut MeshRayCast, de: Vec3, ignorar: &HashSet<Entity>) -> f32 {
    let filtro = |e: Entity| !ignorar.contains(&e);
    let cfg = MeshRayCastSettings::default()
        .with_filter(&filtro)
        .with_visibility(RayCastVisibility::Any)
        .never_early_exit();
    let raio = Ray3d::new(de, Dir3::NEG_Y);
    for (_, hit) in ray_cast.cast_ray(raio, &cfg) {
        // o chão da janela, escondido lá embaixo quando a cena tem terreno, não serve de apoio
        if hit.point.y < ABAIXO_DE_TUDO {
            continue;
        }
        if hit.normal.normalize_or_zero().y.abs() > 0.3 {
            // o chão da janela fica 2 cm abaixo do zero (para não brigar com ruas em z=0): conta como 0
            if (hit.point.y - CHAO_Y).abs() < 1e-3 {
                return 0.0;
            }
            return hit.point.y;
        }
    }
    0.0
}

/// Altura em que o chão da janela é desenhado.
pub const CHAO_Y: f32 = -0.02;
/// Abaixo disso só existe o chão da janela escondido (ele desce para -5000 quando a cena tem terreno).
pub const ABAIXO_DE_TUDO: f32 = -1000.0;
