//! O que a tempestade faz perto do chão: respingos da chuva, poças e folhas voando.
//!
//! - Respingos (aparecem com `clima.chuva`): a gota bate, abre um anel de água e joga gotinhas. Só onde a chuva chega:
//!   o ponto é o primeiro que a gota acha vindo de cima (em cima do telhado sim, embaixo dele não).
//! - Poças (`clima.pocas`): água nos lugares planos do chão, sem nada em cima.
//! - Água das rodas: o carro que passa numa poça joga água para os lados, e na rua molhada levanta uma névoa atrás dos pneus.
//! - Folhas (`clima.folhas`): folhas soltas rodando, na direção e na força do vento do clima.
//!
//! Tudo sai de sorteios presos ao lugar (`sorte`) e do tempo do vídeo: o mesmo segundo dá sempre a mesma imagem, e a
//! ponte do Blender (`montar_tempestade`) põe as mesmas gotas, poças e folhas nos mesmos lugares.
//! A ideia dos respingos presos à semente e ao tempo vem do Crucible (codepawl/crucible, licença MIT).

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy::prelude::*;

use crate::cena::{blender_para_bevy, sorte};
use crate::config::Config;
use crate::estado::Doc;
use crate::mundo::{Limites, PecaId};

/// Lado da célula de um respingo, e até onde eles aparecem em volta da câmera (metros).
const RESPINGO_LADO: f32 = 0.44;
const RESPINGO_RAIO: f32 = 12.0;
/// Quanto dura um respingo (segundos).
const RESPINGO_DURA: f32 = 0.42;
const POCA_LADO: f32 = 4.5;
const POCA_RAIO: f32 = 32.0;
/// Ladrilho de folhas (metros) e quantas cabem nele com `folhas` = 1.
const FOLHA_LADO: f32 = 24.0;
const FOLHA_ALTURA: f32 = 7.0;
const FOLHAS: f32 = 320.0;

/// Ponto onde uma gota bate (já medido): lugar, inclinação do chão e o ritmo dele.
#[derive(Clone, Copy)]
struct Batida {
    lugar: Vec3,
    normal: Vec3,
    fase: f32,
    periodo: f32,
    tamanho: f32,
}

/// Uma poça: o meio (na altura da água) e a borda (12 raios).
struct Poca {
    meio: Vec3,
    borda: Vec<Vec2>,
}

#[derive(Default)]
pub struct Medidas {
    chave: (u64, usize),
    quando: f32,
    /// malhas em que a chuva bate (tudo menos planta, gente e carro andando) e as que são chão
    tudo: HashSet<Entity>,
    chao: HashSet<Entity>,
    batidas: HashMap<(i32, i32), Option<Batida>>,
    pocas: HashMap<(i32, i32), Option<Poca>>,
    ladrilhos: HashMap<(i32, i32), f32>,
    ents: Option<[Entity; 5]>,
    pocas_feitas: (i32, i32, usize, u32),
}

fn celula(x: f32, lado: f32) -> i32 {
    (x / lado).floor() as i32
}

/// O primeiro ponto (de cima para baixo) das malhas de `so` no lugar (x, z do Bevy).
fn cai(ray_cast: &mut MeshRayCast, x: f32, z: f32, so: &HashSet<Entity>) -> Option<(Vec3, Vec3)> {
    let filtro = |e: Entity| so.contains(&e);
    let cfg = MeshRayCastSettings::default().with_filter(&filtro).with_visibility(RayCastVisibility::Visible);
    ray_cast.cast_ray(Ray3d::new(Vec3::new(x, 500.0, z), Dir3::NEG_Y), &cfg).first().map(|(_, h)| (h.point, h.normal.normalize_or(Vec3::Y)))
}

/// Contorno da poça (metros, eixos do chão do Blender), sorteado pela célula.
pub fn contorno(c: &str, raio: f32) -> Vec<[f32; 2]> {
    let s = |k: &str| sorte(&format!("{k}{c}:poca"));
    let (f1, f2, gira, estica) = (s("f") * 6.2832, s("g") * 6.2832, s("h") * 3.1416, 0.6 + 0.4 * s("e"));
    (0..24)
        .map(|i| {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            let r = raio * (1.0 + 0.22 * (2.0 * a + f1).sin() + 0.13 * (3.0 * a + f2).sin());
            let (x, y) = (r * a.cos(), r * a.sin() * estica);
            [x * gira.cos() - y * gira.sin(), x * gira.sin() + y * gira.cos()]
        })
        .collect()
}

/// Uma folha no segundo `t`: lugar dentro do ladrilho (x, y e altura, eixos do Blender), eixo e ângulo do giro, tamanho.
pub struct Folha {
    pub lugar: [f32; 3],
    pub eixo: Vec3,
    pub angulo: f32,
    pub tamanho: f32,
}

pub fn folha(i: usize, t: f32, vento: f32, rumo: [f32; 2]) -> Folha {
    let s = |k: &str| sorte(&format!("{k}{i}:folha"));
    let vel = (0.6 + 9.0 * vento) * (0.7 + 0.6 * s("v"));
    let fase = s("f") * 6.2832;
    let w = 1.1 + 1.3 * s("w");
    let de_lado = 0.9 * (w * t + fase).sin();
    let x = s("x") * FOLHA_LADO + rumo[0] * vel * t + rumo[1] * de_lado;
    let y = s("y") * FOLHA_LADO + rumo[1] * vel * t - rumo[0] * de_lado;
    let cai = s("z") * FOLHA_ALTURA - (0.35 + 0.5 * s("q")) * t + 0.5 * (0.8 * w * t + 1.7 * fase).sin();
    let z = cai.rem_euclid(FOLHA_ALTURA);
    // some (encolhendo) ao encostar no chão e volta a aparecer lá em cima
    let some = (z.min(FOLHA_ALTURA - z) / 0.5).clamp(0.0, 1.0);
    Folha {
        lugar: [x.rem_euclid(FOLHA_LADO), y.rem_euclid(FOLHA_LADO), z],
        eixo: Vec3::new(s("a") - 0.5, s("b") - 0.5, s("c") - 0.5).normalize_or(Vec3::Z),
        angulo: fase + (3.0 + 6.0 * s("r")) * t,
        tamanho: (0.09 + 0.08 * s("t")) * some,
    }
}

/// A gota voando aparece como um risco: quanto ela anda neste tempo (segundos) para cada lado.
const AGUA_RISCO: f32 = 0.011;
/// Quantas vezes por segundo cada roda joga água, e quanto uma gota pode durar.
const AGUA_RITMO: f32 = 40.0;
const AGUA_DURA: f32 = 0.9;

/// Uma gota (ou um tufo de névoa) jogada por uma roda. Eixos do Blender; `nasce` em segundos da ação.
#[derive(Clone, Copy, Debug)]
pub struct Gota {
    pub nasce: f32,
    pub vida: f32,
    pub lugar: [f32; 3],
    pub vel: [f32; 3],
    pub peso: f32,
    pub tamanho: f32,
    /// quanto cresce por segundo (névoa) e o quanto tampa; gota de verdade não cresce
    pub cresce: f32,
    pub alfa: f32,
}

impl Gota {
    /// (lugar, raio, quanto tampa) com esta idade em segundos.
    pub fn em(&self, idade: f32) -> ([f32; 3], f32, f32) {
        let u = idade / self.vida;
        let p = [0, 1, 2].map(|i| self.lugar[i] + self.vel[i] * idade);
        let some = if self.cresce > 0.0 { (u / 0.15).min(1.0) * (1.0 - u) } else { 1.0 - u * u };
        ([p[0], p[1], p[2] - 0.5 * self.peso * idade * idade], self.tamanho + self.cresce * idade, self.alfa * some)
    }
}

/// A água que as quatro rodas jogam no instante `n` (n / 40 s) da ação `k` do plano. `na_poca` diz se o ponto do chão está
/// dentro de uma poça. Igual a `agua_da_roda` na ponte.
pub fn agua_das_rodas(nome: &str, a: &crate::cena::Acao, c: &crate::conducao::Conducao, z_da_peca: f32, n: i32, molhado: f32, na_poca: &dyn Fn(f32, f32) -> bool) -> Vec<Gota> {
    let nasce = n as f32 / AGUA_RITMO;
    let v = c.vel(nasce as f64) as f32;
    if v < 1.5 {
        return vec![];
    }
    // antes do começo da ação, quem entra andando já vinha andando reto
    let s = if n < 0 { v * nasce } else { c.distancia(nasce as f64) as f32 };
    let (meio, rumo) = c.no_caminho(s as f64);
    let (rumo, meio) = (rumo as f32, [meio[0] as f32, meio[1] as f32]);
    let (frente, esquerda) = ([rumo.sin(), -rumo.cos()], [rumo.cos(), rumo.sin()]);
    let medido = a.alturas.is_empty() && crate::direcao::apoio_do_carro(&a.chao, 0.0).is_some();
    let (me, mb) = if medido { (a.chao.meio_eixo, a.chao.meia_bitola) } else { (1.3, 0.75) };
    let forca = (v / 9.0).clamp(0.35, 1.4);
    let mut gotas = vec![];
    for (w, (i, j)) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0f32)].into_iter().enumerate() {
        let x = meio[0] + frente[0] * i * me + esquerda[0] * j * mb;
        let y = meio[1] + frente[1] * i * me + esquerda[1] * j * mb;
        let z = if medido { crate::direcao::chao_da_roda(if j > 0.0 { &a.chao.esq } else { &a.chao.dir }, s + i * me) } else { z_da_peca };
        let poca = na_poca(x, y);
        let quantas = if poca { 30 } else if molhado > 0.4 && v > 4.0 { 2 } else { 0 };
        for q in 0..quantas {
            let r = |k: &str| sorte(&format!("{k}{nome}:{n}:{w}:{q}:agua"));
            // (para a frente, para fora, para cima), peso, tamanho, cresce, alfa, vida, atrás da roda
            let (vel, peso, tamanho, cresce, alfa, vida, atras) = if poca && q < 26 {
                let sobe = (1.0 + 3.4 * r("z")) * forca;
                ([v * (0.05 + 0.35 * r("t")), (0.8 + 3.4 * r("l")) * forca, sobe], 9.8, 0.004 + 0.011 * r("r"), 0.0, 0.8, 2.0 * sobe / 9.8, 0.0)
            } else if poca {
                ([v * (0.05 + 0.25 * r("t")), (0.6 + 1.2 * r("l")) * forca, (0.5 + 0.9 * r("z")) * forca], 2.2, 0.12 + 0.10 * r("r"), 0.45, 0.22, 0.75, 0.0)
            } else if q == 0 {
                let a = 0.11 * ((v - 4.0) / 6.0).min(1.0) * molhado;
                ([v * (0.3 + 0.25 * r("t")), -0.1 + 0.5 * r("l"), 0.35 + 0.6 * r("z")], 1.0, 0.07 + 0.06 * r("r"), 0.45, a, 0.6, 0.25)
            } else {
                let sobe = 0.6 + 1.5 * r("z");
                ([v * (0.4 + 0.3 * r("t")), -0.2 + 0.7 * r("l"), sobe], 9.8, 0.003 + 0.004 * r("r"), 0.0, 0.5 * molhado, 2.0 * sobe / 9.8, 0.25)
            };
            gotas.push(Gota {
                nasce,
                vida: vida.min(AGUA_DURA),
                lugar: [x - frente[0] * atras, y - frente[1] * atras, z + 0.02],
                vel: [frente[0] * vel[0] + esquerda[0] * j * vel[1], frente[1] * vel[0] + esquerda[1] * j * vel[1], vel[2]],
                peso,
                tamanho,
                cresce,
                alfa,
            });
        }
    }
    gotas
}

/// O ponto (x, z do Bevy) está dentro de alguma poça?
fn dentro_da_poca(pocas: &HashMap<(i32, i32), Option<Poca>>, x: f32, z: f32) -> bool {
    let (cx, cz) = (celula(x, POCA_LADO), celula(z, POCA_LADO));
    (-1..=1).flat_map(|i| (-1..=1).map(move |j| (cx + i, cz + j))).filter_map(|c| pocas.get(&c)?.as_ref()).any(|p| {
        let q = Vec2::new(x - p.meio.x, z - p.meio.z);
        let n = p.borda.len();
        (0..n).filter(|&k| {
            let (a, b) = (p.borda[k], p.borda[(k + 1) % n]);
            (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x
        }).count() % 2 == 1
    })
}

/// Cores de folha (sRGB): verde, verde seco, amarelo, marrom.
const CORES: [[f32; 3]; 4] = [[0.28, 0.42, 0.18], [0.45, 0.47, 0.20], [0.72, 0.55, 0.20], [0.46, 0.29, 0.15]];

#[derive(Default)]
struct Traco {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    cor: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Traco {
    fn quadro(&mut self, p: [Vec3; 4], n: Vec3, cor: [f32; 4]) {
        let i = self.pos.len() as u32;
        self.pos.extend(p.map(|v| v.to_array()));
        self.nor.extend([n.to_array(); 4]);
        self.uv.extend([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        self.cor.extend([cor; 4]);
        self.idx.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    }

    /// Põe os pontos na malha. Sem nenhum, fica um triângulo sem tamanho (malha vazia dá erro na placa de vídeo).
    fn por(mut self, m: &mut Mesh) {
        if self.idx.is_empty() {
            self.quadro([Vec3::new(0.0, -900.0, 0.0); 4], Vec3::Y, [0.0; 4]);
        }
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uv);
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.cor);
        m.insert_indices(Indices::U32(self.idx));
    }
}

/// Anel de água (transparente no meio e fora, claro na borda) ou bolinha macia (cheia no meio, some na borda).
fn textura_redonda(anel: bool) -> Image {
    let n = 64usize;
    let mut d = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / (n as f32 * 0.5) - Vec2::ONE;
            let a = if anel { 1.0 - ((p.length() - 0.8) / 0.16).powi(2) } else { (1.0 - p.length_squared()).max(0.0).powi(2) * 1.3 }.clamp(0.0, 1.0);
            d.extend([255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        d,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn tempestade(
    mut commands: Commands,
    doc: Res<Doc>,
    config: Res<Config>,
    tempo: Res<crate::direcao::Tempo>,
    relogio: Res<Time>,
    mut est: ResMut<crate::ambiente::Tempo>,
    mut m: Local<Medidas>,
    // o raio lê as malhas e as nossas são escritas: um de cada vez
    mut raio_ou_malhas: ParamSet<(MeshRayCast, ResMut<Assets<Mesh>>)>,
    camera: Query<&Transform, With<crate::construir::CameraPrincipal>>,
    pecas: Query<(Entity, &PecaId, &Limites, Has<crate::personagem::Esqueleto>)>,
    chao_liso: Query<Entity, With<crate::mundo::Chao>>,
    filhos: Query<&Children>,
    nossas: Query<&Mesh3d>,
    mut materiais: ResMut<Assets<StandardMaterial>>,
    mut imagens: ResMut<Assets<Image>>,
) {
    let clima = crate::clima::da_cena(&doc.cena, &config);
    let ligada = clima.chuva > 0.0 || clima.pocas > 0.0 || clima.folhas > 0.0 || clima.molhado > 0.4;
    if !ligada {
        if let Some(es) = m.ents.take() {
            for e in es {
                commands.entity(e).despawn();
            }
            *m = Medidas::default();
        }
        return;
    }
    let Some(cam) = camera.iter().next() else { return };
    // as malhas: anéis, gotinhas, poças, folhas e a água das rodas
    let Some(ents) = m.ents else {
        let vazia = || {
            let mut x = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            Traco::default().por(&mut x);
            x
        };
        let agua = StandardMaterial { base_color: Color::WHITE, alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.5, double_sided: true, cull_mode: None, ..default() };
        let mats = [
            StandardMaterial { base_color_texture: Some(imagens.add(textura_redonda(true))), depth_bias: 4.0, ..agua.clone() },
            agua.clone(),
            StandardMaterial { perceptual_roughness: 0.05, reflectance: 0.9, depth_bias: 2.0, ..agua.clone() },
            StandardMaterial { alpha_mode: AlphaMode::Opaque, perceptual_roughness: 0.8, ..agua.clone() },
            StandardMaterial { base_color_texture: Some(imagens.add(textura_redonda(false))), depth_bias: 6.0, ..agua },
        ];
        let nomes = ["Respingos", "Gotinhas", "Poças", "Folhas voando", "Água das rodas"];
        let mut i = 0;
        let mut malhas = raio_ou_malhas.p1();
        m.ents = Some(mats.map(|mat| {
            let h = materiais.add(mat);
            est.e_nosso(h.id());
            i += 1;
            // sem caixa de limites: não entra no "assentar no chão" nem some quando a câmera vira
            commands.spawn((Mesh3d(malhas.add(vazia())), MeshMaterial3d(h), Transform::default(), NoFrustumCulling, NotShadowCaster, Name::new(nomes[i - 1]))).id()
        }));
        return;
    };
    // a cena mudou (ou um modelo acabou de carregar): mede tudo de novo, no máximo uma vez por segundo
    let chave = (doc.revisao, pecas.iter().filter(|p| p.2.prontos).count());
    if m.chave != chave && (m.tudo.is_empty() || relogio.elapsed_secs() > m.quando + 1.0) {
        m.chave = chave;
        m.quando = relogio.elapsed_secs();
        m.batidas.clear();
        m.pocas.clear();
        m.ladrilhos.clear();
        m.tudo = chao_liso.iter().collect();
        m.chao = m.tudo.clone();
        let andam: HashSet<&str> = doc.cena.planos.iter().flat_map(|p| p.acoes.iter()).filter(|a| a.trilha.len() >= 2).map(|a| a.peca.as_str()).collect();
        for (e, id, lim, gente) in &pecas {
            let Some(p) = doc.cena.peca(&id.0) else { continue };
            if gente || p.ficha.is_some() || andam.contains(id.0.as_str()) || crate::vento::flexibilidade(&p.modelo, &p.nome).is_some() {
                continue;
            }
            let t = lim.tamanho(p.escala);
            let e_chao = crate::cenarios::eh_terreno(p) || lim.prontos && t.y < 0.35 && t.x.min(t.z) > 2.5;
            for d in crate::mundo::descendentes(e, &filhos) {
                m.tudo.insert(d);
                if e_chao {
                    m.chao.insert(d);
                }
            }
        }
    }
    let t = if tempo.plano.is_some() { tempo.t + crate::vento::inicio_do_plano(&doc.cena, tempo.plano.as_deref()) } else { relogio.elapsed_secs() };
    let frente = Vec3::new(cam.forward().x, 0.0, cam.forward().z).normalize_or_zero();
    let inicio = Instant::now();
    let m = &mut *m;
    let mut ray_cast = raio_ou_malhas.p0();

    // ------------------------------------------------ respingos
    let (mut aneis, mut gotas) = (Traco::default(), Traco::default());
    if clima.chuva > 0.0 {
        let meio = cam.translation + frente * (RESPINGO_RAIO * 0.75);
        let n = (RESPINGO_RAIO / RESPINGO_LADO).ceil() as i32;
        let (cx, cz) = (celula(meio.x, RESPINGO_LADO), celula(meio.z, RESPINGO_LADO));
        let quais: Vec<(i32, i32)> = (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i, j))).filter(|(i, j)| i * i + j * j <= n * n).map(|(i, j)| (cx + i, cz + j)).collect();
        // medir custa: um pouco por quadro; num corte de câmera (quase tudo novo), mede mais de uma vez
        let novas = quais.iter().filter(|c| !m.batidas.contains_key(c)).count();
        let limite = if novas > 500 { 0.12 } else { 0.008 };
        for c in quais {
            let b = match m.batidas.get(&c) {
                Some(b) => *b,
                None if inicio.elapsed().as_secs_f32() > limite => continue,
                None => {
                    // a célula no chão do Blender é (x, -z)
                    let nome = format!("{}:{}:respingo", c.0, -c.1);
                    let s = |k: &str| sorte(&format!("{k}{nome}"));
                    let (x, z) = ((c.0 as f32 + s("x")) * RESPINGO_LADO, (c.1 as f32 + 1.0 - s("y")) * RESPINGO_LADO);
                    let b = cai(&mut ray_cast, x, z, &m.tudo).filter(|(_, n)| n.y > 0.6).map(|(lugar, normal)| Batida {
                        lugar,
                        normal,
                        fase: s("f"),
                        periodo: 2.2 + 1.6 * s("p"),
                        tamanho: 0.08 + 0.10 * s("t"),
                    });
                    m.batidas.insert(c, b);
                    b
                }
            };
            let Some(b) = b else { continue };
            // com chuva fraca, menos lugares respingam
            if b.fase * 7.0 % 1.0 > clima.chuva {
                continue;
            }
            let idade = (t + b.fase * b.periodo).rem_euclid(b.periodo) / RESPINGO_DURA;
            if idade >= 1.0 {
                continue;
            }
            let gira = Quat::from_rotation_arc(Vec3::Y, b.normal);
            let r = b.tamanho * (0.15 + 0.85 * idade);
            let c = b.lugar + b.normal * 0.012;
            let forca = (1.0 - idade).powf(1.4);
            aneis.quadro([(-r, r), (r, r), (r, -r), (-r, -r)].map(|(x, z)| c + gira * Vec3::new(x, 0.0, z)), Vec3::Y, [0.85, 0.9, 0.97, 0.6 * forca]);
            // gotinhas pulando em volta
            let sobe = 4.0 * (0.05 + b.tamanho * 0.9) * idade * (1.0 - idade);
            for k in 0..4 {
                let a = (b.fase * 9.0 + k as f32 * 0.25) * std::f32::consts::TAU;
                let p = c + Vec3::new(a.cos(), 0.0, a.sin()) * (0.02 + b.tamanho * 0.7 * idade) + Vec3::Y * sobe * (0.7 + 0.3 * (k % 2) as f32);
                let (l, h) = (0.005, 0.012);
                for lado in [Vec3::X * l, Vec3::Z * l] {
                    gotas.quadro([p - lado - Vec3::Y * h, p + lado - Vec3::Y * h, p + lado + Vec3::Y * h, p - lado + Vec3::Y * h], Vec3::Y, [0.85, 0.9, 0.97, 0.7 * (1.0 - idade * idade)]);
                }
            }
        }
    }

    // ------------------------------------------------ poças (a malha só é refeita quando entra ou sai poça)
    let mut refazer = None;
    let n = (POCA_RAIO / POCA_LADO).ceil() as i32;
    let (cx, cz) = (celula(cam.translation.x, POCA_LADO), celula(cam.translation.z, POCA_LADO));
    if clima.pocas > 0.0 {
        for (i, j) in (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i, j))).filter(|(i, j)| i * i + j * j <= n * n) {
            if inicio.elapsed().as_secs_f32() > 0.02 {
                break;
            }
            let c = (cx + i, cz + j);
            if m.pocas.contains_key(&c) {
                continue;
            }
            let nome = format!("{}:{}", c.0, -c.1);
            let s = |k: &str| sorte(&format!("{k}{nome}:poca"));
            let p = (s("q") < clima.pocas * 0.75)
                .then(|| {
                    let (x, z) = ((c.0 as f32 + s("x")) * POCA_LADO, (c.1 as f32 + 1.0 - s("y")) * POCA_LADO);
                    let borda: Vec<Vec2> = contorno(&nome, 0.5 + 1.1 * s("r")).iter().map(|b| Vec2::new(b[0], -b[1])).collect();
                    // plano e sem nada em cima: o meio e oito pontos da borda
                    let (mut baixo, mut alto, mut soma) = (f32::MAX, f32::MIN, 0.0);
                    let pontos: Vec<Vec2> = std::iter::once(Vec2::ZERO).chain(borda.iter().step_by(3).copied()).collect();
                    for q in &pontos {
                        let (h, _) = cai(&mut ray_cast, x + q.x, z + q.y, &m.chao)?;
                        let (topo, _) = cai(&mut ray_cast, x + q.x, z + q.y, &m.tudo)?;
                        baixo = baixo.min(h.y);
                        alto = alto.max(h.y);
                        soma += h.y;
                        if alto - baixo > 0.06 || topo.y > h.y + 0.05 {
                            return None;
                        }
                    }
                    Some(Poca { meio: Vec3::new(x, soma / pontos.len() as f32 + 0.01, z), borda })
                })
                .flatten();
            m.pocas.insert(c, p);
        }
    }
    let feitas = (cx, cz, m.pocas.len(), (clima.pocas * 1000.0) as u32);
    if feitas.3 != m.pocas_feitas.3 {
        m.pocas.clear();
    }
    if feitas != m.pocas_feitas {
        m.pocas_feitas = feitas;
        let mut tr = Traco::default();
        for p in m.pocas.values().flatten().filter(|p| p.meio.distance(cam.translation) < POCA_RAIO + POCA_LADO * 2.0) {
            let i = tr.pos.len() as u32;
            let k = p.borda.len() as u32;
            // o meio, um anel a 86 % (ainda cheio) e a borda, que some aos poucos
            tr.pos.push(p.meio.to_array());
            tr.cor.push([0.035, 0.045, 0.055, 0.82]);
            for (f, alfa) in [(0.86, 0.8), (1.0, 0.0)] {
                for b in &p.borda {
                    tr.pos.push((p.meio + Vec3::new(b.x * f, 0.0, b.y * f)).to_array());
                    tr.cor.push([0.035, 0.045, 0.055, alfa]);
                }
            }
            for a in 0..k {
                let b = (a + 1) % k;
                tr.idx.extend([i, i + 1 + a, i + 1 + b, i + 1 + a, i + 1 + k + a, i + 1 + k + b, i + 1 + a, i + 1 + k + b, i + 1 + b]);
            }
        }
        tr.nor = vec![[0.0, 1.0, 0.0]; tr.pos.len()];
        tr.uv = vec![[0.0, 0.0]; tr.pos.len()];
        refazer = Some(tr);
    }

    // ------------------------------------------------ folhas
    let mut folhas = Traco::default();
    if clima.folhas > 0.0 {
        let rumo = crate::clima::rumo_do_vento(&clima);
        for i in 0..(FOLHAS * clima.folhas) as usize {
            let f = folha(i, t, clima.vento, rumo);
            // a cópia do ladrilho mais perto da câmera (no chão do Blender)
            let perto = |p: f32, c: f32| p + ((c - p) / FOLHA_LADO).round() * FOLHA_LADO;
            let (x, y) = (perto(f.lugar[0], cam.translation.x), perto(f.lugar[1], -cam.translation.z));
            let lad = (celula(x, FOLHA_LADO), celula(y, FOLHA_LADO));
            let base = match m.ladrilhos.get(&lad) {
                Some(b) => *b,
                None => {
                    let b = cai(&mut ray_cast, (lad.0 as f32 + 0.5) * FOLHA_LADO, -(lad.1 as f32 + 0.5) * FOLHA_LADO, &m.chao).map(|h| h.0.y).unwrap_or(0.0);
                    m.ladrilhos.insert(lad, b);
                    b
                }
            };
            let longe = (x - cam.translation.x).abs().max((y + cam.translation.z).abs());
            let c = blender_para_bevy([x, y, base + f.lugar[2]]);
            // some na ponta do ladrilho e colada na câmera (viraria um losango enorme no quadro)
            let tam = f.tamanho * ((FOLHA_LADO * 0.5 - longe) / 1.5).clamp(0.0, 1.0) * ((c.distance(cam.translation) - 1.0) / 0.8).clamp(0.0, 1.0);
            if tam <= 0.001 {
                continue;
            }
            let q = Quat::from_axis_angle(blender_para_bevy(f.eixo.to_array()), f.angulo);
            let (a, b) = (q * Vec3::X * tam, q * blender_para_bevy([0.0, 0.45, 0.0]) * tam);
            let cor = CORES[(sorte(&format!("k{i}:folha")) * 4.0) as usize % 4];
            let l = Color::srgb(cor[0], cor[1], cor[2]).to_linear();
            folhas.quadro([c - a, c - b, c + a, c + b], q * Vec3::Y, [l.red, l.green, l.blue, 1.0]);
        }
    }
    // ------------------------------------------------ água das rodas
    let mut rodas = Traco::default();
    if let Some(plano) = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id)) {
        let pocas = &m.pocas;
        let na_poca = |x: f32, y: f32| dentro_da_poca(pocas, x, -y);
        let (lado, cima) = (cam.right().as_vec3(), cam.up().as_vec3());
        for (k, a) in plano.acoes.iter().enumerate().filter(|(_, a)| a.trilha.len() >= 2) {
            let Some(p) = doc.cena.peca(&a.peca).filter(|p| crate::vento::eh_veiculo(&p.modelo, &p.nome)) else { continue };
            let Some(c) = crate::conducao::da_acao_no_plano(plano, a) else { continue };
            let l = tempo.t - a.de;
            let nome = format!("{}:{}:{k}", p.id, plano.id);
            let primeiro = if a.de <= 1e-3 { -(AGUA_DURA * AGUA_RITMO) as i32 } else { 0 };
            let ultimo = (c.duracao as f32).min(l) * AGUA_RITMO;
            for n in (((l - AGUA_DURA) * AGUA_RITMO).ceil() as i32).max(primeiro)..=(ultimo.floor() as i32) {
                for g in agua_das_rodas(&nome, a, &c, p.pos[2], n, clima.molhado, &na_poca) {
                    let idade = l - g.nasce;
                    if idade < 0.0 || idade >= g.vida {
                        continue;
                    }
                    let (q, r, alfa) = g.em(idade);
                    let q = blender_para_bevy(q);
                    let alfa = alfa * ((q.distance(cam.translation) - 0.5) / 0.7).clamp(0.0, 1.0);
                    // a névoa é um tufo virado para a câmera; a gota, um risco na direção em que voa
                    let (lado, cima) = if g.cresce > 0.0 {
                        (lado * r, cima * r)
                    } else {
                        let v = blender_para_bevy([g.vel[0], g.vel[1], g.vel[2] - g.peso * idade]);
                        (v.normalize_or_zero() * (r + v.length() * AGUA_RISCO), v.cross(cam.forward().as_vec3()).normalize_or_zero() * r)
                    };
                    if alfa > 0.004 {
                        rodas.quadro([q - lado - cima, q + lado - cima, q + lado + cima, q - lado + cima], Vec3::Y, [0.85, 0.9, 0.97, alfa]);
                    }
                }
            }
        }
    }
    let mut malhas = raio_ou_malhas.p1();
    for (e, tr) in ents.into_iter().zip([Some(aneis), Some(gotas), refazer, Some(folhas), Some(rodas)]) {
        if let (Some(tr), Ok(h)) = (tr, nossas.get(e)) {
            if let Some(mut malha) = malhas.get_mut(&h.0) {
                tr.por(&mut malha);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn folhas_vao_com_o_vento_e_ficam_no_ladrilho() {
        // vento de 5 m: em um décimo de segundo todas andam para o lado do vento (descontando a volta do ladrilho)
        let mut foram = 0;
        for i in 0..100 {
            let (a, b) = (folha(i, 4.0, 1.0, [1.0, 0.0]), folha(i, 4.1, 1.0, [1.0, 0.0]));
            let dx = (b.lugar[0] - a.lugar[0]).rem_euclid(FOLHA_LADO);
            assert!(a.lugar[0] >= 0.0 && a.lugar[0] < FOLHA_LADO && a.lugar[2] >= 0.0 && a.lugar[2] <= FOLHA_ALTURA);
            foram += (dx > 0.5 && dx < 1.5) as i32;
        }
        assert!(foram >= 98, "{foram}");
    }

    #[test]
    fn roda_joga_agua_na_poca_e_nevoa_na_rua_molhada() {
        let a: crate::cena::Acao = serde_json::from_value(serde_json::json!({"peca": "c", "trilha": [[0.0, 0.0], [0.0, -30.0]]})).unwrap();
        let c = crate::conducao::Conducao::nova(&a.trilha, 3.0, true, true).unwrap();
        let jogar = |molhado: f32, poca: bool| agua_das_rodas("c:001:0", &a, &c, 0.0, 40, molhado, &|_, _| poca);
        assert!(jogar(0.0, false).is_empty());
        assert_eq!(jogar(1.0, false).len(), 8);
        let na_poca = jogar(1.0, true);
        assert_eq!(na_poca.len(), 120);
        for g in &na_poca {
            // espirra para fora do carro e cai de volta no chão (a gota) antes de sumir
            assert!(g.lugar[0] * g.vel[0] > 0.0 && g.vel[2] > 0.0, "{g:?}");
            assert!(g.em(g.vida).0[2] < 2.5 && g.em(g.vida * 0.999).2 < 0.05, "{g:?}");
        }
        // números da ponte do Blender (`agua_das_rodas` com a mesma ação)
        let g = na_poca[0];
        let perto = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(perto(g.vida, 0.262774) && perto(g.lugar[0], 0.75) && perto(g.lugar[1], -11.3) && perto(g.tamanho, 0.012804), "{g:?}");
        assert!(perto(g.vel[0], 3.315687) && perto(g.vel[1], -0.637599) && perto(g.vel[2], 1.287593), "{g:?}");
    }

    #[test]
    fn poca_tem_contorno_fechado_e_do_tamanho_pedido() {
        let c = contorno("3:-2", 1.0);
        assert_eq!(c.len(), 24);
        assert!(c.iter().all(|p| (p[0] * p[0] + p[1] * p[1]).sqrt() < 1.4));
        assert_ne!(contorno("3:-2", 1.0), contorno("4:-2", 1.0));
    }
}
