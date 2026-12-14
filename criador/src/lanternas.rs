//! Luzes de trás dos veículos: lanterna (com os faróis ligados), freio e ré.
//!
//! As lanternas são achadas no próprio modelo: a cor vermelha que só existe na traseira. Carro sem lanterna pintada ganha
//! duas, encostadas na lataria. Quem diz quando acendem é `conducao::sinais`.
//! A ponte do Blender (`lanternas_do_modelo`, `montar_lanternas`) faz a mesma conta.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use crate::estado::Doc;
use crate::mundo::{Limites, PecaId};

const PALAVRAS: [&str; 24] = [
    "car", "truck", "van", "bus", "taxi", "pickup", "sedan", "jeep", "ambulance", "suv", "lorry", "hatchback", "coupe", "minivan", "convertible", "limousine", "hearse", "carro", "onibus", "ônibus", "viatura",
    "caminhao", "caminhão", "caminhonete",
];
const FORA: [&str; 18] = ["jet", "railbus", "goods", "guard", "rail", "train", "tram", "cable", "hand", "mine", "helicopter", "air", "trailer", "hover", "toy", "bumper", "freight", "walker"];
/// Força da luz que cada lanterna joga no chão, no freio e na ré (a mesma unidade das outras luzes) e quanto vale a lanterna acesa só
/// porque os faróis estão ligados.
const FORCA: [f32; 2] = [6.0, 8.0];
pub const LANTERNA: f32 = 0.25;

type Tri = [Vec3; 3];

/// As luzes de trás de um modelo, no espaço dele (eixos do glTF: a traseira é -Z).
#[derive(Debug, Clone)]
pub struct Lanternas {
    pub vermelha: Vec<Tri>,
    pub re: Vec<Tri>,
    /// de onde sai o clarão de cada lanterna
    pub pontos: [Vec3; 2],
}

/// Triângulos do modelo com a cor de cada ponto. `sem_gente`: modelo com esqueleto não devolve nada.
pub fn triangulos(arquivo: &str, sem_gente: bool) -> Vec<(Tri, [[f32; 3]; 3])> {
    let Ok(bytes) = std::fs::read(arquivo) else { return vec![] };
    let Ok(g) = gltf::Gltf::from_slice(&bytes) else { return vec![] };
    if sem_gente && g.document.skins().next().is_some() {
        return vec![];
    }
    fn andar(no: gltf::Node, pai: Mat4, blob: Option<&[u8]>, saida: &mut Vec<(Tri, [[f32; 3]; 3])>) {
        let m = pai * Mat4::from_cols_array_2d(&no.transform().matrix());
        for prim in no.mesh().into_iter().flat_map(|x| x.primitives()) {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let leitor = prim.reader(|b| if matches!(b.source(), gltf::buffer::Source::Bin) { blob } else { None });
            let Some(ps) = leitor.read_positions() else { continue };
            let ps: Vec<Vec3> = ps.map(|p| m.transform_point3(Vec3::from(p))).collect();
            let bc = prim.material().pbr_metallic_roughness().base_color_factor();
            let mut cs: Vec<[f32; 3]> = leitor.read_colors(0).map(|c| c.into_rgb_f32().map(|c| [c[0] * bc[0], c[1] * bc[1], c[2] * bc[2]]).collect()).unwrap_or_default();
            cs.resize(ps.len(), [bc[0], bc[1], bc[2]]);
            let idx: Vec<usize> = leitor.read_indices().map(|i| i.into_u32().map(|x| x as usize).collect()).unwrap_or_else(|| (0..ps.len()).collect());
            for q in idx.chunks_exact(3).filter(|q| q.iter().all(|i| *i < ps.len())) {
                saida.push(([ps[q[0]], ps[q[1]], ps[q[2]]], [cs[q[0]], cs[q[1]], cs[q[2]]]));
            }
        }
        for f in no.children() {
            andar(f, m, blob, saida);
        }
    }
    let mut saida = vec![];
    if let Some(cena) = g.document.default_scene().or_else(|| g.document.scenes().next()) {
        for no in cena.nodes() {
            andar(no, Mat4::IDENTITY, g.blob.as_deref(), &mut saida);
        }
    }
    saida
}

/// (menor, maior) ponto.
fn caixa<'a>(ps: impl Iterator<Item = &'a Vec3>) -> (Vec3, Vec3) {
    ps.fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)))
}

/// Retângulo encostado na lataria, virado para trás. `z_padrao`: até onde ele pode entrar (a lanterna que já existe ali).
fn placa(tris: &[(Tri, [[f32; 3]; 3])], fundo: f32, x: (f32, f32), y: (f32, f32), folga: f32, z_padrao: Option<f32>) -> Vec<Tri> {
    let cantos = [(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)];
    let mut q = [Vec3::ZERO; 4];
    for (k, (x, y)) in cantos.into_iter().enumerate() {
        // z da lataria vista de trás neste ponto
        let mut melhor: Option<f32> = None;
        for ([a, b, c], _) in tris {
            let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
            if d.abs() < 1e-9 {
                continue;
            }
            let u = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
            let v = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
            if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                let z = u * a.z + v * b.z + (1.0 - u - v) * c.z;
                melhor = Some(melhor.map_or(z, |m| m.min(z)));
            }
        }
        let z = match (melhor, z_padrao) {
            (Some(z), Some(p)) => z.min(p),
            (Some(z), None) => z,
            (None, Some(p)) => p,
            (None, None) => return vec![],
        };
        q[k] = Vec3::new(x, y, z - folga);
    }
    let (menor, maior) = caixa(q.iter());
    if maior.z - menor.z > 0.25 || maior.z + folga > fundo {
        return vec![];
    }
    vec![[q[0], q[2], q[1]], [q[0], q[3], q[2]]]
}

pub fn achar(arquivo: &str, modelo: &str, nome: &str) -> Option<Lanternas> {
    let texto = format!("{modelo} {nome}").to_lowercase();
    let tem = |lista: &[&str]| texto.split(|c: char| !c.is_alphabetic()).any(|p| lista.contains(&p));
    if tem(&FORA) {
        return None;
    }
    let carro = tem(&PALAVRAS);
    let tris = triangulos(arquivo, false);
    if tris.is_empty() {
        return None;
    }
    let (mn, mx) = caixa(tris.iter().flat_map(|t| t.0.iter()));
    let fundo = mn.z + 0.15 * (mx.z - mn.z);
    let teto = mn.y + 0.7 * (mx.y - mn.y); // bandeirinha e luz de cima não são lanterna
    let chave = |c: &[f32; 3]| c.map(|x| (x * 48.0 + 0.5).floor() as i32);
    let mut grupos: HashMap<[i32; 3], Vec<Vec3>> = HashMap::new();
    for (t, cs) in &tris {
        for (p, c) in t.iter().zip(cs) {
            let [r, g, b] = *c;
            // vermelho, ou vermelho desbotado (o âmbar do pisca tem muito mais verde que azul)
            if r > 0.12 && (g.max(b) < 0.4 * r || g < 0.6 * r && b < 0.65 * r && g < 1.3 * b) {
                grupos.entry(chave(c)).or_default().push(*p);
            }
        }
    }
    // cabe numa lanterna de cada lado (as faixas da ambulância não cabem)
    let pequena = |ps: &[Vec3]| {
        [1.0, -1.0].iter().all(|s| {
            let (a, b) = caixa(ps.iter().filter(|p| p.x * s > 0.02));
            b.x < a.x || (b.x - a.x) * (b.y - a.y) <= 0.25
        })
    };
    let do_lado = |ts: &[Tri], s: f32| ts.iter().flatten().copied().filter(|p| p.x * s > 0.02).collect::<Vec<Vec3>>();
    let mut vermelha: Vec<Tri> = vec![];
    // primeiro a cor que só existe na traseira; depois a que também aparece noutro lugar (friso, emblema)
    for parte in if carro { &[0.8, 0.3][..] } else { &[0.8][..] } {
        let boas: Vec<[i32; 3]> = grupos
            .iter()
            .filter(|(_, ps)| {
                let tras: Vec<Vec3> = ps.iter().copied().filter(|p| p.z < fundo).collect();
                tras.len() as f32 >= parte * ps.len() as f32 && pequena(&tras)
            })
            .map(|(k, _)| *k)
            .collect();
        vermelha = tris.iter().filter(|(t, cs)| t.iter().zip(cs).all(|(p, c)| p.z < fundo && p.y < teto && boas.contains(&chave(c)))).map(|x| x.0).collect();
        if [1.0, -1.0].iter().all(|s| do_lado(&vermelha, *s).len() >= 3) {
            break;
        }
    }
    let lados = [do_lado(&vermelha, 1.0), do_lado(&vermelha, -1.0)];
    let mut caixas: Vec<(Vec3, Vec3)> = vec![];
    if lados.iter().all(|l| l.len() >= 3) {
        caixas.extend(lados.iter().map(|l| caixa(l.iter())));
        // um tiquinho para fora, para não brigar com a lanterna apagada que está embaixo
        vermelha = vermelha.iter().filter_map(|[a, b, c]| (*b - *a).cross(*c - *a).try_normalize().map(|n| [*a + n * 0.009, *b + n * 0.009, *c + n * 0.009])).collect();
    } else {
        if !carro {
            return None;
        }
        vermelha.clear();
        let (larg, alt, meio) = (mx.x - mn.x, mx.y - mn.y, (mn.x + mx.x) / 2.0);
        for k in [0.42, 0.36, 0.48, 0.30] {
            let y = mn.y + (k * alt).min(k * 2.4);
            let placas = [(meio + 0.30 * larg, meio + 0.40 * larg), (meio - 0.40 * larg, meio - 0.30 * larg)].map(|x| placa(&tris, fundo, x, (y - 0.05, y + 0.05), 0.012, None));
            if placas.iter().all(|p| !p.is_empty()) {
                caixas.extend(placas.iter().map(|p| caixa(p.iter().flatten())));
                vermelha = placas.concat();
                break;
            }
        }
        if vermelha.is_empty() {
            return None;
        }
    }
    let mut re = vec![];
    for (a, b) in &caixas {
        // a luz de ré ocupa a parte de dentro da lanterna
        let l = (0.35 * (b.x - a.x)).clamp(0.05, 0.14);
        let x = if a.x + b.x > 0.0 { (a.x, a.x + l) } else { (b.x - l, b.x) };
        let (y, h) = ((a.y + b.y) / 2.0, (0.3 * (b.y - a.y)).clamp(0.025, 0.06));
        re.extend(placa(&tris, fundo, x, (y - h, y + h), 0.02, Some(a.z + 0.1)));
    }
    let ponto = |(a, b): (Vec3, Vec3)| Vec3::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0, a.z - 0.2);
    Some(Lanternas { vermelha, re, pontos: [ponto(caixas[0]), ponto(caixas[1])] })
}

/// Peça acesa com os faróis ligados.
pub fn farois_ligados(p: &crate::cena::Peca) -> bool {
    crate::luzes::luz_da_peca(p).is_some_and(|l| l.get("como").and_then(|v| v.as_str()) == Some("farol") && l.get("ligada").and_then(|v| v.as_bool()) != Some(false))
}

/// As luzes de um carro na janela: [vermelha, ré] = (placa, material, clarões).
pub struct Postas {
    raiz: Entity,
    luzes: Option<[(Entity, Handle<StandardMaterial>, [Entity; 2]); 2]>,
    antes: [f32; 2],
}

/// Cor da placa com esta força (0 a 1): a lanterna é vermelho escuro, o freio estoura de claro.
fn brilho(qual: usize, s: f32) -> Color {
    let k = 0.3 + 2.6 * s.powf(1.5);
    let c = if qual == 0 { [1.0, 0.04, 0.02] } else { [0.9, 0.95, 1.0] };
    Color::LinearRgba(LinearRgba::new(c[0] * k, c[1] * k, c[2] * k, 1.0))
}

#[allow(clippy::too_many_arguments)]
pub fn acender(
    mut commands: Commands,
    doc: Res<Doc>,
    tempo: Res<crate::direcao::Tempo>,
    mut postas: Local<HashMap<String, Postas>>,
    mut modelos: Local<HashMap<String, Option<Arc<Lanternas>>>>,
    raizes: Query<(Entity, &PecaId, &Limites)>,
    mut malhas: ResMut<Assets<Mesh>>,
    mut materiais: ResMut<Assets<StandardMaterial>>,
    mut visiveis: Query<&mut Visibility>,
    mut luzes: Query<&mut PointLight>,
) {
    let plano = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id));
    for (raiz, id, lim) in &raizes {
        let Some(p) = doc.cena.peca(&id.0) else { continue };
        if !lim.prontos || !crate::vento::eh_veiculo(&p.modelo, &p.nome) {
            continue;
        }
        let s = plano.and_then(|pl| crate::conducao::sinais(pl, p, tempo.t)).unwrap_or_default();
        let quer = [s.freio.max(if farois_ligados(p) { LANTERNA } else { 0.0 }), s.re];
        // outra raiz (o modelo foi recarregado) ou as placas sumiram junto com ele: põe de novo
        let velha = postas.get(&id.0).is_some_and(|x| x.raiz != raiz || x.luzes.as_ref().is_some_and(|l| !visiveis.contains(l[0].0)) && x.antes != [-1.0; 2]);
        if velha {
            postas.remove(&id.0);
        }
        if !postas.contains_key(&id.0) {
            if quer == [0.0; 2] {
                continue;
            }
            let achada = modelos.entry(format!("{}|{}|{}", p.arquivo, p.modelo, p.nome)).or_insert_with(|| achar(&p.arquivo, &p.modelo, &p.nome).map(Arc::new)).clone();
            let luzes = achada.map(|l| {
                [(0, &l.vermelha), (1, &l.re)].map(|(qual, tris)| {
                    let mut pos: Vec<[f32; 3]> = tris.iter().flatten().map(|v| v.to_array()).collect();
                    if pos.is_empty() {
                        pos = vec![[0.0; 3]; 3];
                    }
                    let n = pos.len();
                    let malha = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos).with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, -1.0]; n]);
                    let mat = materiais.add(StandardMaterial { base_color: brilho(qual, 0.0), unlit: true, cull_mode: None, ..default() });
                    let tr = Transform::default();
                    let e = commands.spawn((Mesh3d(malhas.add(malha)), MeshMaterial3d(mat.clone()), tr, Visibility::Hidden, NoFrustumCulling, NotShadowCaster, crate::vento::Carona(tr), ChildOf(raiz), Name::new("Luz de trás"))).id();
                    let cor = if qual == 0 { Color::srgb(1.0, 0.12, 0.06) } else { Color::srgb(0.95, 0.97, 1.0) };
                    let luz = l.pontos.map(|q| {
                        let tr = Transform::from_translation(q);
                        commands.spawn((PointLight { color: cor, intensity: 0.0, range: 7.0, radius: 0.1, shadow_maps_enabled: false, ..default() }, tr, crate::vento::Carona(tr), ChildOf(raiz), Name::new("Clarão da luz de trás"))).id()
                    });
                    (e, mat, luz)
                })
            });
            postas.insert(id.0.clone(), Postas { raiz, luzes, antes: [-1.0; 2] });
            continue; // as entidades entram no próximo quadro
        }
        let Some(x) = postas.get_mut(&id.0) else { continue };
        let Some(ls) = &x.luzes else { continue };
        for (qual, (e, mat, luz)) in ls.iter().enumerate() {
            if x.antes[qual] == quer[qual] {
                continue;
            }
            x.antes[qual] = quer[qual];
            if let Ok(mut v) = visiveis.get_mut(*e) {
                *v = if quer[qual] > 0.01 { Visibility::Inherited } else { Visibility::Hidden };
            }
            if let Some(mut m) = materiais.get_mut(mat) {
                m.base_color = brilho(qual, quer[qual]);
            }
            for l in luz {
                let Ok(mut l) = luzes.get_mut(*l) else { continue };
                l.intensity = FORCA[qual] * quer[qual] * crate::luzes::WATT_EM_LUMEN;
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Um carro de caixas: lataria azul, duas lanternas vermelhas atrás (ou nenhuma).
    fn carro(com_lanterna: bool) -> String {
        let mut pos: Vec<f32> = vec![];
        let mut cor: Vec<f32> = vec![];
        let mut quadro = |x: (f32, f32), y: (f32, f32), z: f32, c: [f32; 3]| {
            for (a, b) in [(x.0, y.0), (x.1, y.1), (x.1, y.0), (x.0, y.0), (x.0, y.1), (x.1, y.1)] {
                pos.extend([a, b, z]);
                cor.extend(c);
            }
        };
        quadro((-0.9, 0.9), (0.2, 1.5), -2.0, [0.1, 0.2, 0.6]);
        quadro((-0.9, 0.9), (0.2, 1.5), 2.0, [0.1, 0.2, 0.6]);
        if com_lanterna {
            quadro((0.5, 0.8), (0.7, 0.9), -2.01, [0.6, 0.03, 0.02]);
            quadro((-0.8, -0.5), (0.7, 0.9), -2.01, [0.6, 0.03, 0.02]);
        }
        let n = pos.len() / 3;
        let mut bin: Vec<u8> = pos.iter().chain(&cor).flat_map(|v| v.to_le_bytes()).collect();
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let mut j = serde_json::json!({"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "COLOR_0": 1}}]}], "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": n * 12}, {"buffer": 0, "byteOffset": n * 12, "byteLength": n * 12}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": n, "type": "VEC3", "min": [-0.9, 0.2, -2.01], "max": [0.9, 1.5, 2.0]},
                          {"bufferView": 1, "componentType": 5126, "count": n, "type": "VEC3"}]})
        .to_string();
        while j.len() % 4 != 0 {
            j.push(' ');
        }
        let mut b: Vec<u8> = b"glTF".to_vec();
        for v in [2u32, (12 + 8 + j.len() + 8 + bin.len()) as u32, j.len() as u32, 0x4E4F534A] {
            b.extend(v.to_le_bytes());
        }
        b.extend(j.as_bytes());
        b.extend((bin.len() as u32).to_le_bytes());
        b.extend(0x004E4942u32.to_le_bytes());
        b.extend(bin);
        let q = std::env::temp_dir().join(format!("criador-carro-{com_lanterna}-{}.glb", std::process::id()));
        std::fs::write(&q, b).unwrap();
        q.to_string_lossy().into_owned()
    }

    #[test]
    fn acha_a_lanterna_pintada_ou_poe_uma() {
        let q = carro(true);
        let l = achar(&q, "city-taxi", "Táxi").unwrap();
        assert_eq!((l.vermelha.len(), l.re.len()), (4, 4));
        assert!(l.vermelha.iter().flatten().all(|p| p.x.abs() > 0.49 && p.x.abs() < 0.81 && (p.z + 2.019).abs() < 0.001), "{:?}", l.vermelha);
        assert!((l.pontos[0] - Vec3::new(0.65, 0.8, -2.21)).length() < 1e-3, "{:?}", l.pontos);
        // a de ré fica na parte de dentro
        assert!(l.re.iter().flatten().all(|p| p.x.abs() < 0.61 && p.z < -2.01));
        let _ = std::fs::remove_file(q);
        let q = carro(false);
        let l = achar(&q, "city-taxi", "Táxi").unwrap();
        assert!(l.vermelha.iter().flatten().all(|p| p.x.abs() > 0.5 && p.z < -2.0));
        // carroça não ganha lanterna
        assert!(achar(&q, "ox-cart", "Carroça").is_none());
        let _ = std::fs::remove_file(q);
    }
}
