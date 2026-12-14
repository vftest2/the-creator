//! Efeitos do plano no Criador: céu ficando branco, exposição (o branco engolindo a tela), fumaça e foco.
//! As contas são as mesmas da ponte do Blender (`montar_efeitos` em criador_ponte.py), para a foto bater com o render.

use bevy::camera::Exposure;
use bevy::post_process::dof::{DepthOfField, DepthOfFieldMode};
use bevy::prelude::*;

use crate::cena::{blender_para_bevy, sorte, valor_nas_chaves, Plano, FUMACA_SOBE, FUMACA_SOME};
use crate::config::{cor_hex, Config};
use crate::direcao::Tempo;
use crate::estado::Doc;

/// Quanto o céu branco (1) clareia a cena, em stops.
const CEU_STOPS: f32 = 1.5;
const RAIO_BOLINHA: f32 = 0.12;
const MENOR: f32 = 0.01;

#[derive(Component)]
pub struct BolinhaFumaca;

/// Uma bolinha de fumaça (coordenadas do Blender).
#[derive(Clone, Debug)]
pub struct Bolinha {
    pub origem: [f32; 3],
    /// segundo do plano em que sai
    pub sai: f32,
    pub desvio: [f32; 2],
    pub altura: f32,
    pub escala: f32,
    pub cor: String,
}

/// Todas as bolinhas do plano, como a `fumaca()` do EP001: uma a cada (fim - início) / n quadros.
pub fn bolinhas_do_plano(p: &Plano, fps: f32) -> Vec<Bolinha> {
    let mut v = vec![];
    for (k, f) in p.efeitos.fumaca.iter().enumerate() {
        let n = f.bolinhas.max(1);
        let q0 = (f.de * fps).round() as i64;
        let q1 = (f.ate * fps).round() as i64;
        let passo = ((q1 - q0) / n as i64).max(1);
        for i in 0..n {
            let chave = format!("{}:{}:{}", p.id, k, i);
            v.push(Bolinha {
                origem: f.origem,
                sai: (q0 + i as i64 * passo) as f32 / fps,
                desvio: [sorte(&format!("{chave}:x")) * 0.6 - 0.3, sorte(&format!("{chave}:y")) * 0.6 - 0.3],
                altura: f.altura,
                escala: 2.0 + 1.5 * sorte(&format!("{chave}:s")),
                cor: f.cor.clone(),
            });
        }
    }
    v
}

fn suave(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Onde a bolinha está (Blender) e o tamanho no segundo t.
pub fn bolinha_no_tempo(b: &Bolinha, t: f32) -> ([f32; 3], f32) {
    let topo = [b.origem[0] + b.desvio[0], b.origem[1] + b.desvio[1], b.origem[2] + b.altura];
    if t <= b.sai {
        return (b.origem, MENOR);
    }
    if t <= b.sai + FUMACA_SOBE {
        let k = suave((t - b.sai) / FUMACA_SOBE);
        let p = [0, 1, 2].map(|i| b.origem[i] + (topo[i] - b.origem[i]) * k);
        return (p, MENOR + (b.escala - MENOR) * k);
    }
    let k = suave((t - b.sai - FUMACA_SOBE) / FUMACA_SOME);
    (topo, b.escala + (MENOR - b.escala) * k)
}

#[derive(Resource, Default)]
pub struct Fumacas {
    chave: String,
    bolinhas: Vec<(Entity, Bolinha)>,
    malha: Option<Handle<Mesh>>,
}

#[allow(clippy::too_many_arguments)]
pub fn aplicar_efeitos(
    mut commands: Commands,
    doc: Res<Doc>,
    tempo: Res<Tempo>,
    config: Res<Config>,
    mut ceu: ResMut<ClearColor>,
    mut ambiente: ResMut<GlobalAmbientLight>,
    cameras: Query<(Entity, Option<&Exposure>, Option<&DepthOfField>), With<Camera3d>>,
    mut fumacas: ResMut<Fumacas>,
    mut malhas: ResMut<Assets<Mesh>>,
    mut materiais: ResMut<Assets<StandardMaterial>>,
    mut bolas: Query<(&mut Transform, &mut Visibility), With<BolinhaFumaca>>,
) {
    let plano = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id));
    let t = tempo.t;

    // céu: a cor de sempre misturada com branco; o ambiente clareia junto (no Blender: força do fundo 1 → 3,5)
    let branco = plano.and_then(|p| valor_nas_chaves(&p.efeitos.ceu, t)).unwrap_or(0.0).clamp(0.0, 1.0);
    let clima = crate::clima::da_cena(&doc.cena, &config);
    let base = cor_hex(&clima.ceu).to_linear();
    let cor = Color::from(base.mix(&LinearRgba::WHITE, branco));
    if ceu.0 != cor {
        ceu.0 = cor;
    }
    let brilho = clima.ambiente * (1.0 + 2.5 * branco);
    if (ambiente.brightness - brilho).abs() > 1e-3 {
        ambiente.brightness = brilho;
    }
    let cor_ambiente = cor_hex(&clima.ambiente_cor);
    if ambiente.color != cor_ambiente {
        ambiente.color = cor_ambiente;
    }

    // exposição em stops (como o Blender) e foco, nas câmeras da janela e da foto
    let stops = plano.and_then(|p| valor_nas_chaves(&p.efeitos.exposicao, t)).unwrap_or(0.0);
    // no Blender o céu branco (força 3,5) ilumina tudo e a cena "lava"; o ambiente sozinho não chega lá,
    // então o céu branco também sobe a exposição (medido comparando a foto com o render: ~1,5 stop)
    let ev = Exposure::EV100_BLENDER - stops - clima.exposicao - CEU_STOPS * branco;
    let foco = plano
        .filter(|_| tempo.vista)
        .and_then(|p| valor_nas_chaves(&p.camera.foco, t).map(|d| (d, p.camera.abertura.unwrap_or(2.8))));
    for (e, exp, dof) in &cameras {
        if exp.is_none_or(|x| (x.ev100 - ev).abs() > 1e-4) {
            commands.entity(e).insert(Exposure { ev100: ev });
        }
        match foco {
            Some((d, f)) => {
                if dof.is_none_or(|x| (x.focal_distance - d).abs() > 1e-4 || (x.aperture_f_stops - f).abs() > 1e-4) {
                    commands.entity(e).insert(DepthOfField {
                        mode: DepthOfFieldMode::Gaussian,
                        focal_distance: d.max(0.05),
                        // sensor de 36 mm na altura do quadro 9:16, como a câmera do Blender em "Auto"
                        sensor_height: 0.036,
                        aperture_f_stops: f.max(0.5),
                        ..default()
                    });
                }
            }
            None => {
                if dof.is_some() {
                    commands.entity(e).remove::<DepthOfField>();
                }
            }
        }
    }

    // fumaça: refaz as bolinhas quando o plano (ou a fumaça dele) muda
    let fps = doc.cena.fps.max(1.0);
    let chave = plano.map(|p| format!("{}|{}", p.id, serde_json::to_string(&p.efeitos.fumaca).unwrap_or_default())).unwrap_or_default();
    if chave != fumacas.chave {
        for (e, _) in fumacas.bolinhas.drain(..) {
            commands.entity(e).despawn();
        }
        fumacas.chave = chave;
        if let Some(p) = plano {
            let malha = fumacas
                .malha
                .get_or_insert_with(|| {
                    let mut m = Sphere::new(RAIO_BOLINHA).mesh().ico(1).unwrap();
                    m.duplicate_vertices();
                    m.compute_flat_normals();
                    malhas.add(m)
                })
                .clone();
            let mut novas = vec![];
            for b in bolinhas_do_plano(p, fps) {
                let mat = materiais.add(StandardMaterial {
                    base_color: cor_hex(&b.cor).with_alpha(0.7),
                    alpha_mode: AlphaMode::Blend,
                    perceptual_roughness: 1.0,
                    ..default()
                });
                // nasce já no lugar certo (a foto pode sair no quadro seguinte)
                let (pos, esc) = bolinha_no_tempo(&b, t);
                let e = commands
                    .spawn((
                        Mesh3d(malha.clone()),
                        MeshMaterial3d(mat),
                        Transform::from_translation(blender_para_bevy(pos)).with_scale(Vec3::splat(esc)),
                        if esc > MENOR * 2.0 { Visibility::Inherited } else { Visibility::Hidden },
                        BolinhaFumaca,
                        Name::new("Fumaça"),
                    ))
                    .id();
                novas.push((e, b));
            }
            fumacas.bolinhas = novas;
        }
    }
    for (e, b) in &fumacas.bolinhas {
        let Ok((mut tr, mut vis)) = bolas.get_mut(*e) else { continue };
        let (pos, esc) = bolinha_no_tempo(b, t);
        tr.translation = blender_para_bevy(pos);
        tr.scale = Vec3::splat(esc);
        let ver = if esc > MENOR * 2.0 { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != ver {
            *vis = ver;
        }
    }
}
