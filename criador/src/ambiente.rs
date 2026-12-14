//! O que dá o "ar" da cena além do clima: luzes postas à mão, chuva, névoa em volume e chão molhado.
//!
//! - Luzes (`mundo.luzes`): pontos e focos com cor, força (watts do Blender), alcance e sombra.
//!   Com a cena escura (clima noite), cada luz vira uma ilha de claridade: a cobertura do posto, a loja, o farol, o celular.
//! - Chuva (`clima.chuva`, 0 a 1): riscos caindo em volta da câmera.
//! - Molhado (`clima.molhado`, 0 a 1): tudo fica mais escuro e brilhante, e as luzes riscam o asfalto.
//! - Névoa (`mundo.nevoas`): caixas de névoa de verdade (volume), para pôr entre as árvores ou rente ao chão.
//!
//! A ponte do Blender lê os mesmos campos e faz o equivalente lá.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::cluster::{ClusterConfig, ClusterFarZMode, ClusterZConfig};
use bevy::light::{FogVolume, NotShadowCaster, VolumetricFog, VolumetricLight};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use serde_json::{json, Map, Value};

use crate::cena::{arredonda, blender_para_bevy, sorte, Cena};
use crate::clima::{da_cena, Sol};
use crate::config::{cor_hex, Config};
use crate::estado::{Doc, Registro};

/// Watts do Blender → lumens do Bevy (683 lm/W repartidos em 4π).
const WATT_EM_LUMEN: f32 = 54.35 * 10.0;

// ================================================================ luzes

pub const PRONTAS: &[(&str, &str, &str)] = &[
    ("poste", "Poste de rua", r##"{"tipo":"ponto","cor":"#ffd9a0","forca":1500,"alcance":25,"sombra":true}"##),
    ("cobertura", "Cobertura (posto, marquise): luz branca de cima", r##"{"tipo":"foco","cor":"#e8f2ff","forca":5000,"alcance":22,"angulo":150,"sombra":true,"para_baixo":true}"##),
    ("loja", "Loja ou sala acesa por dentro", r##"{"tipo":"ponto","cor":"#fff1d6","forca":900,"alcance":14,"sombra":true}"##),
    ("janela", "Janela acesa", r##"{"tipo":"ponto","cor":"#ffe2b0","forca":300,"alcance":8,"sombra":false}"##),
    ("farol", "Farol de carro", r##"{"tipo":"foco","cor":"#fff6e0","forca":3000,"alcance":45,"angulo":40,"sombra":true}"##),
    ("celular", "Brilho do celular no rosto", r##"{"tipo":"ponto","cor":"#a8c8ff","forca":5,"alcance":1.6,"sombra":false}"##),
    ("fogueira", "Fogueira", r##"{"tipo":"ponto","cor":"#ff8a3c","forca":700,"alcance":12,"sombra":true}"##),
    ("neon", "Letreiro de neon", r##"{"tipo":"ponto","cor":"#ff4fd8","forca":400,"alcance":10,"sombra":false}"##),
    ("lanterna", "Lanterna de mão", r##"{"tipo":"foco","cor":"#fff8e8","forca":400,"alcance":20,"angulo":30,"sombra":true}"##),
];

fn pronta(nome: &str) -> Option<Map<String, Value>> {
    PRONTAS.iter().find(|(n, ..)| *n == nome).and_then(|(_, _, j)| serde_json::from_str::<Value>(j).ok()).and_then(|v| v.as_object().cloned())
}

pub fn luzes(cena: &Cena) -> Vec<Value> {
    cena.mundo.extra.get("luzes").and_then(|v| v.as_array()).cloned().unwrap_or_default()
}

pub fn nevoas(cena: &Cena) -> Vec<Value> {
    cena.mundo.extra.get("nevoas").and_then(|v| v.as_array()).cloned().unwrap_or_default()
}

fn tres(v: Option<&Value>) -> Option<[f32; 3]> {
    let a = v?.as_array()?;
    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32])
}

fn novo_id(lista: &[Value], prefixo: &str) -> String {
    (1..).map(|n| format!("{prefixo}{n}")).find(|id| !lista.iter().any(|l| l.get("id").and_then(|x| x.as_str()) == Some(id))).unwrap()
}

/// Cria ou muda uma luz. `a` pode trazer: id, como (luz pronta), nome, tipo, x/y/z ou pos, cor, forca, alcance, alvo, angulo, sombra, ligada.
pub fn definir_luz(cena: &mut Cena, a: &Value) -> Result<Value, String> {
    let mut lista = luzes(cena);
    let id = a.get("id").and_then(|v| v.as_str()).map(String::from);
    let existente = id.as_ref().and_then(|id| lista.iter().position(|l| l.get("id").and_then(|x| x.as_str()) == Some(id)));
    if id.is_some() && existente.is_none() {
        return Err(format!("não existe a luz '{}'", id.unwrap()));
    }
    let mut luz: Map<String, Value> = match existente {
        Some(i) => lista[i].as_object().cloned().unwrap_or_default(),
        None => {
            let mut m = Map::new();
            m.insert("id".into(), json!(novo_id(&lista, "luz")));
            m.insert("tipo".into(), json!("ponto"));
            m.insert("cor".into(), json!("#fff1d6"));
            m.insert("forca".into(), json!(800));
            m.insert("alcance".into(), json!(15));
            m.insert("sombra".into(), json!(true));
            m.insert("ligada".into(), json!(true));
            m.insert("pos".into(), json!([0.0, 0.0, 3.0]));
            m
        }
    };
    let mut para_baixo = false;
    if let Some(como) = a.get("como").and_then(|v| v.as_str()) {
        let p = pronta(como).ok_or_else(|| format!("não conheço a luz pronta '{como}'; as prontas são: {}", PRONTAS.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")))?;
        for (k, v) in p {
            if k == "para_baixo" {
                para_baixo = true;
            } else {
                luz.insert(k, v);
            }
        }
        if !luz.contains_key("nome") || existente.is_none() {
            luz.insert("nome".into(), json!(PRONTAS.iter().find(|p| p.0 == como).map(|p| p.1.split(':').next().unwrap_or(p.1)).unwrap_or(como)));
        }
        luz.insert("como".into(), json!(como));
    }
    let mut pos = tres(luz.get("pos")).unwrap_or([0.0, 0.0, 3.0]);
    if let Some(p) = tres(a.get("pos")) {
        pos = p;
    }
    for (k, i) in [("x", 0), ("y", 1), ("z", 2)] {
        if let Some(v) = a.get(k).and_then(|v| v.as_f64()) {
            pos[i] = v as f32;
        }
    }
    luz.insert("pos".into(), json!([arredonda(pos[0]), arredonda(pos[1]), arredonda(pos[2])]));
    for k in ["nome", "tipo", "cor", "forca", "alcance", "alvo", "angulo", "sombra", "ligada"] {
        if let Some(v) = a.get(k) {
            luz.insert(k.into(), v.clone());
        }
    }
    let tipo = luz.get("tipo").and_then(|v| v.as_str()).unwrap_or("ponto").to_string();
    if tipo != "ponto" && tipo != "foco" {
        return Err("tipo da luz: 'ponto' (para todo lado) ou 'foco' (cone apontado para 'alvo')".into());
    }
    if tipo == "foco" && (para_baixo || luz.get("alvo").is_none()) {
        // sem alvo, o foco aponta para o chão logo embaixo
        luz.insert("alvo".into(), json!([arredonda(pos[0]), arredonda(pos[1]), 0.0]));
    }
    if !luz.contains_key("nome") {
        luz.insert("nome".into(), json!("Luz"));
    }
    let v = Value::Object(luz);
    match existente {
        Some(i) => lista[i] = v.clone(),
        None => lista.push(v.clone()),
    }
    cena.mundo.extra.insert("luzes".into(), Value::Array(lista));
    Ok(v)
}

fn apagar_da_lista(cena: &mut Cena, campo: &str, id: &str) -> bool {
    let Some(lista) = cena.mundo.extra.get_mut(campo).and_then(|v| v.as_array_mut()) else { return false };
    let antes = lista.len();
    lista.retain(|l| l.get("id").and_then(|x| x.as_str()) != Some(id));
    let apagou = lista.len() < antes;
    if lista.is_empty() {
        cena.mundo.extra.remove(campo);
    }
    apagou
}

/// Cria ou muda uma caixa de névoa: id, nome, centro [x,y,z] (z = a base), tamanho [x,y], altura, densidade (0 a 1), cor.
pub fn definir_nevoa(cena: &mut Cena, a: &Value) -> Result<Value, String> {
    let mut lista = nevoas(cena);
    let id = a.get("id").and_then(|v| v.as_str()).map(String::from);
    let existente = id.as_ref().and_then(|id| lista.iter().position(|l| l.get("id").and_then(|x| x.as_str()) == Some(id)));
    if id.is_some() && existente.is_none() {
        return Err(format!("não existe a névoa '{}'", id.unwrap()));
    }
    let mut n: Map<String, Value> = match existente {
        Some(i) => lista[i].as_object().cloned().unwrap_or_default(),
        None => json!({"id": novo_id(&lista, "nevoa"), "nome": "Névoa", "centro": [0.0, 0.0, 0.0], "tamanho": [40.0, 40.0], "altura": 3.0, "densidade": 0.4, "cor": "#dfe6ec"})
            .as_object()
            .cloned()
            .unwrap_or_default(),
    };
    for k in ["nome", "centro", "tamanho", "altura", "densidade", "cor"] {
        if let Some(v) = a.get(k) {
            n.insert(k.into(), v.clone());
        }
    }
    if let Some(Value::Number(t)) = n.get("tamanho").cloned() {
        n.insert("tamanho".into(), json!([t, t]));
    }
    if tres(n.get("centro")).is_none() {
        return Err("névoa: 'centro' deve ser [x, y, z] (z = a altura da base)".into());
    }
    let v = Value::Object(n);
    match existente {
        Some(i) => lista[i] = v.clone(),
        None => lista.push(v.clone()),
    }
    cena.mundo.extra.insert("nevoas".into(), Value::Array(lista));
    Ok(v)
}

/// Densidade do volume no Bevy para a névoa mais fechada (densidade 1).
pub const NEVOA_DENSIDADE: f32 = 0.03;

/// A "forma" da névoa (0 a 1) num ponto da caixa: x e z de 0 a 1 no chão, h de 0 (base) a 1 (topo).
/// Mais fechada embaixo, some para cima e perto das bordas, com tufos mais ralos e mais cheios.
pub fn forma_da_nevoa_em(x: f32, h: f32, z: f32) -> f32 {
    let suave = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let sobe = 1.0 - suave((h - 0.15) / 0.85);
    let borda = suave(x.min(1.0 - x) / 0.12) * suave(z.min(1.0 - z) / 0.12);
    // tufos: duas ondas de tamanhos diferentes, deslocadas com a altura
    let onda = |f: f32, a: f32, b: f32| ((x * f + a + h * 0.7).sin() * (z * f + b - h * 0.5).cos() + 1.0) * 0.5;
    let tufos = 0.45 + 0.55 * (0.6 * onda(9.0, 0.3, 1.7) + 0.4 * onda(23.0, 2.1, 0.4));
    (sobe * borda * tufos).clamp(0.0, 1.0)
}

fn textura_da_nevoa() -> Image {
    use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let (lx, ly, lz) = (48u32, 16u32, 48u32);
    let mut dados = Vec::with_capacity((lx * ly * lz) as usize);
    for k in 0..lz {
        for j in 0..ly {
            for i in 0..lx {
                let v = forma_da_nevoa_em((i as f32 + 0.5) / lx as f32, (j as f32 + 0.5) / ly as f32, (k as f32 + 0.5) / lz as f32);
                dados.push((v * 255.0).round() as u8);
            }
        }
    }
    let mut img = Image::new(Extent3d { width: lx, height: ly, depth_or_array_layers: lz }, TextureDimension::D3, dados, TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    img
}

#[derive(Component)]
pub struct LuzDaCena;

/// Câmera já configurada para desenhar luzes distantes.
#[derive(Component)]
pub struct VeLuzDeLonge;

#[derive(Component)]
pub struct NevoaDaCena;

/// Mantém as luzes e as névoas da janela iguais às da cena.
#[allow(clippy::too_many_arguments)]
pub fn sincronizar(
    mut commands: Commands,
    doc: Res<Doc>,
    mut ultima: Local<String>,
    antigas: Query<Entity, Or<(With<LuzDaCena>, With<NevoaDaCena>)>>,
    config: Res<Config>,
    cameras: Query<(Entity, Option<&VolumetricFog>), With<Camera3d>>,
    sois: Query<Entity, (With<Sol>, Without<VolumetricLight>)>,
    sem_alcance: Query<Entity, (With<Camera3d>, Without<VeLuzDeLonge>)>,
    mut imagens: ResMut<Assets<Image>>,
    mut forma_da_nevoa: Local<Option<Handle<Image>>>,
) {
    for e in &sois {
        commands.entity(e).insert(VolumetricLight);
    }
    // por padrão o Bevy só desenha luzes até a distância do alcance da maior luz: um poste de 25 m de alcance
    // sumia quando a câmera ficava a mais de 25 m dele. Com distância fixa, a luz aparece de longe.
    for e in &sem_alcance {
        commands.entity(e).insert((
            VeLuzDeLonge,
            ClusterConfig::FixedZ {
                total: 4096,
                z_slices: 24,
                z_config: ClusterZConfig { first_slice_depth: 5.0, far_z_mode: ClusterFarZMode::Constant(800.0) },
                dynamic_resizing: true,
            },
        ));
    }
    let nev = nevoas(&doc.cena);
    // a névoa em volume só aparece para câmeras com VolumetricFog (a da foto nasce depois: confere sempre)
    // de noite a névoa também escurece: o brilho dela acompanha a luz do ambiente do clima
    let clima = da_cena(&doc.cena, &config);
    let brilho = 0.35 * (clima.ambiente / 600.0).clamp(0.03, 1.6);
    for (e, tem) in &cameras {
        if !nev.is_empty() && tem.is_none_or(|v| (v.ambient_intensity - brilho).abs() > 1e-3) {
            commands.entity(e).insert(VolumetricFog { ambient_color: cor_hex(&clima.ambiente_cor), ambient_intensity: brilho, step_count: 128, jitter: 0.6 });
        } else if nev.is_empty() && tem.is_some() {
            commands.entity(e).remove::<VolumetricFog>();
        }
    }
    let lz = luzes(&doc.cena);
    let chave = format!("{}|{}", Value::Array(lz.clone()), Value::Array(nev.clone()));
    if chave == *ultima {
        return;
    }
    *ultima = chave;
    for e in &antigas {
        commands.entity(e).despawn();
    }
    for l in &lz {
        if l.get("ligada").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        let num = |k: &str, padrao: f32| l.get(k).and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(padrao);
        let pos = blender_para_bevy(tres(l.get("pos")).unwrap_or([0.0, 0.0, 3.0]));
        let cor = cor_hex(l.get("cor").and_then(|v| v.as_str()).unwrap_or("#ffffff"));
        let forca = num("forca", 800.0).max(0.0) * WATT_EM_LUMEN;
        let alcance = num("alcance", 15.0).max(0.1);
        let sombra = l.get("sombra").and_then(|v| v.as_bool()).unwrap_or(true);
        let nome = Name::new(format!("Luz {}", l.get("nome").and_then(|v| v.as_str()).unwrap_or("")));
        if l.get("tipo").and_then(|v| v.as_str()) == Some("foco") {
            let alvo = blender_para_bevy(tres(l.get("alvo")).unwrap_or([0.0, 0.0, 0.0]));
            let para_cima = if (alvo - pos).normalize_or_zero().y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
            // o ângulo guardado é o do cone inteiro; o Bevy quer a metade, abaixo de 90°
            let meio = (num("angulo", 45.0) * 0.5).clamp(1.0, 88.0).to_radians();
            commands.spawn((
                SpotLight { color: cor, intensity: forca, range: alcance, radius: 0.05, shadow_maps_enabled: sombra, outer_angle: meio, inner_angle: meio * 0.7, ..default() },
                Transform::from_translation(pos).looking_at(alvo, para_cima),
                LuzDaCena,
                nome,
            ));
        } else {
            commands.spawn((
                PointLight { color: cor, intensity: forca, range: alcance, radius: 0.05, shadow_maps_enabled: sombra, ..default() },
                Transform::from_translation(pos),
                LuzDaCena,
                nome,
            ));
        }
    }
    for n in &nev {
        let num = |k: &str, padrao: f32| n.get(k).and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(padrao);
        let c = tres(n.get("centro")).unwrap_or([0.0; 3]);
        let t = n.get("tamanho").and_then(|v| v.as_array()).map(|t| [t.first().and_then(|x| x.as_f64()).unwrap_or(40.0) as f32, t.get(1).and_then(|x| x.as_f64()).unwrap_or(40.0) as f32]).unwrap_or([40.0, 40.0]);
        let altura = num("altura", 3.0).max(0.1);
        let cor = cor_hex(n.get("cor").and_then(|v| v.as_str()).unwrap_or("#dfe6ec"));
        let densidade = num("densidade", 0.4).clamp(0.0, 1.0) * NEVOA_DENSIDADE;
        // uma caixa só, com a "forma" da névoa numa textura: mais fechada embaixo, sumindo para cima e para as
        // bordas, e em tufos. Sem as três camadas de antes, que deixavam faixas retas na prévia.
        let forma = forma_da_nevoa.get_or_insert_with(|| imagens.add(textura_da_nevoa())).clone();
        let meio = blender_para_bevy([c[0], c[1], c[2] + altura * 0.5]);
        commands.spawn((
            FogVolume { fog_color: cor, density_factor: densidade, density_texture: Some(forma), ..default() },
            Transform::from_translation(meio).with_scale(Vec3::new(t[0].max(0.1), altura, t[1].max(0.1))),
            NevoaDaCena,
            Name::new("Névoa"),
        ));
    }
}

// ================================================================ chuva

/// Caixa de chuva em volta da câmera (metros).
pub const CHUVA_LADO: f32 = 44.0;
pub const CHUVA_ALTURA: f32 = 18.0;
pub const CHUVA_VELOCIDADE: f32 = 11.0;
pub const CHUVA_RISCOS: f32 = 2600.0;

/// Os riscos da chuva (no Blender: x, y, z da ponta de baixo e comprimento). Sorteio igual ao da ponte.
pub fn riscos(forca: f32) -> Vec<[f32; 4]> {
    let n = (forca.clamp(0.0, 1.0) * CHUVA_RISCOS) as usize;
    (0..n)
        .map(|i| {
            [
                // a letra vai na frente: no fim, o sorteio de x e o de y sairiam quase iguais (tudo numa linha)
                (sorte(&format!("x{i}:chuva")) - 0.5) * CHUVA_LADO,
                (sorte(&format!("y{i}:chuva")) - 0.5) * CHUVA_LADO,
                sorte(&format!("z{i}:chuva")) * CHUVA_ALTURA,
                0.35 + 0.5 * sorte(&format!("c{i}:chuva")),
            ]
        })
        .collect()
}

fn malha_da_chuva(forca: f32) -> Mesh {
    let mut pos: Vec<[f32; 3]> = vec![];
    let mut idx: Vec<u32> = vec![];
    let larg = 0.011;
    for r in riscos(forca) {
        // duas cópias empilhadas: a caixa desce uma altura e recomeça sem dar para notar
        for copia in 0..2 {
            let base = blender_para_bevy([r[0], r[1], r[2] + copia as f32 * CHUVA_ALTURA]);
            for (dx, dz) in [(larg, 0.0), (0.0, larg)] {
                let i = pos.len() as u32;
                pos.push([base.x - dx, base.y, base.z - dz]);
                pos.push([base.x + dx, base.y, base.z + dz]);
                pos.push([base.x + dx, base.y + r[3], base.z + dz]);
                pos.push([base.x - dx, base.y + r[3], base.z - dz]);
                idx.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
            }
        }
    }
    let n = pos.len();
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; n]);
    m.insert_indices(Indices::U32(idx));
    m
}

#[derive(Component)]
pub struct Chuva;

/// Estado da chuva e do molhado na janela.
#[derive(Resource, Default)]
pub struct Tempo {
    forca: f32,
    chuva: Option<Entity>,
    molhado: f32,
    neve: f32,
    neve_ent: Option<Entity>,
    neve_chao: f32,
    chao: std::collections::HashSet<AssetId<StandardMaterial>>,
    revisao_chao: u64,
    originais: HashMap<AssetId<StandardMaterial>, (f32, Color)>,
    proprios: Vec<AssetId<StandardMaterial>>,
    /// O reflexo no molhado estava ligado (os materiais são desenhados de outro jeito).
    reflexo: bool,
}

impl Tempo {
    /// Material da própria chuva (respingo, poça, folha): o "molhado" não mexe nele.
    pub fn e_nosso(&mut self, id: AssetId<StandardMaterial>) {
        self.proprios.push(id);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn chover(
    mut commands: Commands,
    doc: Res<Doc>,
    config: Res<Config>,
    relogio: Res<Time>,
    plano: Res<crate::direcao::Tempo>,
    mut est: ResMut<Tempo>,
    mut malhas: ResMut<Assets<Mesh>>,
    mut materiais: ResMut<Assets<StandardMaterial>>,
    camera: Query<&Transform, (With<crate::construir::CameraPrincipal>, Without<Chuva>)>,
    mut chuvas: Query<&mut Transform, With<Chuva>>,
) {
    let clima = da_cena(&doc.cena, &config);
    if (clima.chuva - est.forca).abs() > 1e-3 {
        if let Some(e) = est.chuva.take() {
            commands.entity(e).despawn();
        }
        est.forca = clima.chuva;
        if clima.chuva > 0.0 {
            let mat = materiais.add(StandardMaterial {
                base_color: Color::srgba(0.82, 0.88, 0.96, 0.32),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            est.proprios.push(mat.id());
            // sem caixa de limites: não entra no "assentar no chão" nem some quando a câmera vira
            let e = commands
                .spawn((Mesh3d(malhas.add(malha_da_chuva(clima.chuva))), MeshMaterial3d(mat), Transform::default(), NoFrustumCulling, NotShadowCaster, Chuva, Name::new("Chuva")))
                .id();
            est.chuva = Some(e);
        }
    }
    // neve: flocos brancos, mais devagar
    if (clima.neve - est.neve).abs() > 1e-3 {
        if let Some(e) = est.neve_ent.take() {
            commands.entity(e).despawn();
        }
        est.neve = clima.neve;
        if clima.neve > 0.0 {
            let mat = materiais.add(StandardMaterial {
                base_color: Color::srgba(0.96, 0.97, 1.0, 0.9),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            est.proprios.push(mat.id());
            let e = commands
                .spawn((Mesh3d(malhas.add(malha_da_neve(clima.neve))), MeshMaterial3d(mat), Transform::default(), NoFrustumCulling, NotShadowCaster, Chuva, Name::new("Neve")))
                .id();
            est.neve_ent = Some(e);
        }
    }
    if est.chuva.is_none() && est.neve_ent.is_none() {
        return;
    }
    // com um plano aberto a chuva segue o tempo do plano (a foto do segundo 3 é sempre igual)
    let t = if plano.plano.is_some() { plano.t } else { relogio.elapsed_secs() };
    let Some(cam) = camera.iter().next() else { return };
    let rumo = crate::clima::rumo_do_vento(&clima);
    let lado_do_vento = blender_para_bevy([rumo[0], rumo[1], 0.0]);
    for (ent, lado, altura, queda, sopro) in [
        (est.chuva, CHUVA_LADO, CHUVA_ALTURA, CHUVA_VELOCIDADE, 9.0 * clima.vento),
        (est.neve_ent, NEVE_LADO, NEVE_ALTURA, NEVE_VELOCIDADE, 3.2 * clima.vento),
    ] {
        let Some(e) = ent else { continue };
        let Ok(mut tr) = chuvas.get_mut(e) else { continue };
        let (rot, rumo_queda, vel) = queda_no_vento(lado_do_vento, queda, sopro);
        let desce = (t * vel).rem_euclid(altura);
        // a caixa fica uns metros à frente da câmera, com a base abaixo dela; com vento, ela cai de lado
        let frente = cam.forward().as_vec3();
        let centro = cam.translation + Vec3::new(frente.x, 0.0, frente.z).normalize_or_zero() * (lado * 0.3);
        let meio = Vec3::new(centro.x, cam.translation.y.max(-2.0 + altura * 0.55), centro.z);
        tr.rotation = rot;
        tr.translation = meio - rot * Vec3::new(0.0, altura * 0.55, 0.0) + rumo_queda * desce;
    }
}

/// Giro da caixa de chuva/neve para cair de lado no vento: (giro, direção da queda, velocidade ao longo dela).
pub fn queda_no_vento(lado_do_vento: Vec3, queda: f32, sopro: f32) -> (Quat, Vec3, f32) {
    let v = Vec3::new(lado_do_vento.x * sopro, -queda, lado_do_vento.z * sopro);
    let rumo = v.normalize_or(Vec3::NEG_Y);
    (Quat::from_rotation_arc(Vec3::NEG_Y, rumo), rumo, v.length().max(0.01))
}

// ================================================================ neve

pub const NEVE_LADO: f32 = 40.0;
pub const NEVE_ALTURA: f32 = 14.0;
pub const NEVE_VELOCIDADE: f32 = 1.3;
pub const NEVE_FLOCOS: f32 = 5000.0;

/// Os flocos (x, y, z e tamanho, eixos do Blender). Sorteio igual ao da ponte.
pub fn flocos(forca: f32) -> Vec<[f32; 4]> {
    let n = (forca.clamp(0.0, 1.0) * NEVE_FLOCOS) as usize;
    (0..n)
        .map(|i| {
            [
                (sorte(&format!("x{i}:neve")) - 0.5) * NEVE_LADO,
                (sorte(&format!("y{i}:neve")) - 0.5) * NEVE_LADO,
                sorte(&format!("z{i}:neve")) * NEVE_ALTURA,
                0.025 + 0.035 * sorte(&format!("t{i}:neve")),
            ]
        })
        .collect()
}

fn malha_da_neve(forca: f32) -> Mesh {
    let mut pos: Vec<[f32; 3]> = vec![];
    let mut idx: Vec<u32> = vec![];
    for f in flocos(forca) {
        for copia in 0..2 {
            let c = blender_para_bevy([f[0], f[1], f[2] + copia as f32 * NEVE_ALTURA]);
            let s = f[3];
            // dois quadradinhos cruzados: parece um floco de qualquer lado
            for (a, b) in [(Vec3::X, Vec3::Y), (Vec3::Z, Vec3::Y)] {
                let i = pos.len() as u32;
                for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let p = c + (a * u + b * v) * s;
                    pos.push([p.x, p.y, p.z]);
                }
                idx.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
            }
        }
    }
    let n = pos.len();
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; n]);
    m.insert_indices(Indices::U32(idx));
    m
}

/// Chão e objetos molhados (menos ásperos, as luzes riscam, um pouco mais escuros) e neve no chão: o chão e os
/// terrenos ficam brancos; o resto ganha uma geada clara (no Blender a neve fica só no alto de cada coisa).
#[allow(clippy::too_many_arguments)]
pub fn molhar(
    doc: Res<Doc>,
    config: Res<Config>,
    mut est: ResMut<Tempo>,
    mut materiais: ResMut<Assets<StandardMaterial>>,
    chao: Query<&MeshMaterial3d<StandardMaterial>, With<crate::mundo::Chao>>,
    raizes: Query<(Entity, &crate::mundo::PecaId)>,
    filhos: Query<&Children>,
    mats: Query<&MeshMaterial3d<StandardMaterial>>,
) {
    let clima = da_cena(&doc.cena, &config);
    let m = clima.molhado.clamp(0.0, 1.0);
    let nc = clima.neve_chao.clamp(0.0, 1.0);
    let reflexo = crate::qualidade::reflexo_ligado(&doc.cena, &config);
    let mudou = (m - est.molhado).abs() > 1e-3 || (nc - est.neve_chao).abs() > 1e-3 || (nc > 0.0 && est.revisao_chao != doc.revisao) || reflexo != est.reflexo;
    let novos: Vec<AssetId<StandardMaterial>> = if m > 0.0 || nc > 0.0 || mudou { materiais.ids().filter(|id| !est.originais.contains_key(id) && !est.proprios.contains(id)).collect() } else { vec![] };
    if !mudou && novos.is_empty() {
        return;
    }
    for id in &novos {
        if let Some(mat) = materiais.get(*id) {
            let original = (mat.perceptual_roughness, mat.base_color);
            est.originais.insert(*id, original);
        }
    }
    // os materiais do chão: o chão liso e os terrenos
    if nc > 0.0 {
        let mut ids: std::collections::HashSet<AssetId<StandardMaterial>> = chao.iter().map(|h| h.0.id()).collect();
        for (e, pid) in &raizes {
            if doc.cena.peca(&pid.0).is_some_and(crate::cenarios::eh_terreno) {
                for d in crate::mundo::descendentes(e, &filhos) {
                    if let Ok(h) = mats.get(d) {
                        ids.insert(h.0.id());
                    }
                }
            }
        }
        est.chao = ids;
        est.revisao_chao = doc.revisao;
    }
    est.molhado = m;
    est.neve_chao = nc;
    est.reflexo = reflexo;
    let jeito = if reflexo { bevy::material::OpaqueRendererMethod::Deferred } else { bevy::material::OpaqueRendererMethod::Auto };
    let quais: Vec<AssetId<StandardMaterial>> = if mudou { est.originais.keys().copied().collect() } else { novos };
    let neve = LinearRgba::new(0.93, 0.95, 0.99, 1.0);
    for id in quais {
        let Some((aspero, cor)) = est.originais.get(&id).copied() else { continue };
        let e_chao = est.chao.contains(&id);
        let Some(mut mat) = materiais.get_mut(id) else { continue };
        if mat.unlit {
            continue;
        }
        if mat.opaque_render_method != jeito {
            mat.opaque_render_method = jeito;
        }
        let c = cor.to_linear();
        let k = 1.0 - 0.3 * m;
        let molhada = LinearRgba::new(c.red * k, c.green * k, c.blue * k, c.alpha);
        let branco = nc * if e_chao { 0.92 } else { 0.12 };
        mat.base_color = Color::LinearRgba(LinearRgba::new(
            molhada.red + (neve.red - molhada.red) * branco,
            molhada.green + (neve.green - molhada.green) * branco,
            molhada.blue + (neve.blue - molhada.blue) * branco,
            c.alpha,
        ));
        let r_molhado = (aspero * (1.0 - 0.82 * m)).max(0.06);
        mat.perceptual_roughness = r_molhado + (0.92 - r_molhado) * branco;
    }
}

/// Neve no alto das coisas: os modelos pintam a cor nos vértices, então a neve clareia a cor de cada vértice conforme
/// a face olha para cima (a mesma faixa do Blender: normal de 0,45 a 0,8 para cima). Chão, telhado e copa ficam brancos.
#[derive(Default)]
pub struct NeveNasMalhas {
    originais: HashMap<AssetId<Mesh>, Vec<[f32; 4]>>,
    vistos: std::collections::HashSet<AssetId<Mesh>>,
    quanto: f32,
    /// A revisão da pintura dos modelos já vista: quando ela repinta, a cor de base das malhas muda.
    pintura: u64,
}

pub fn nevar_malhas(doc: Res<Doc>, config: Res<Config>, mut est: Local<NeveNasMalhas>, mut malhas: ResMut<Assets<Mesh>>, pintura: Res<crate::pintura::Pintadas>) {
    use bevy::mesh::VertexAttributeValues;
    let nc = da_cena(&doc.cena, &config).neve_chao.clamp(0.0, 1.0);
    let mut mudou = (nc - est.quanto).abs() > 1e-3;
    // a pintura dos modelos acabou de reescrever as cores (roda antes daqui): elas viram a nova base da neve
    if est.pintura != pintura.revisao {
        est.pintura = pintura.revisao;
        let ids: Vec<AssetId<Mesh>> = est.originais.keys().copied().filter(|id| pintura.original(*id).is_some()).collect();
        for id in ids {
            if let Some(VertexAttributeValues::Float32x4(c)) = malhas.get(id).and_then(|m| m.attribute(Mesh::ATTRIBUTE_COLOR)) {
                est.originais.insert(id, c.clone());
            }
        }
        mudou = mudou || nc > 0.0;
    }
    if nc <= 0.0 && !mudou {
        return;
    }
    // guarda a cor original das malhas novas (as que têm cor nos vértices)
    let novos: Vec<AssetId<Mesh>> = malhas.ids().filter(|id| !est.vistos.contains(id)).collect();
    let mut com_cor = vec![];
    for id in novos {
        est.vistos.insert(id);
        if let Some(m) = malhas.get(id) {
            if let Some(VertexAttributeValues::Float32x4(c)) = m.attribute(Mesh::ATTRIBUTE_COLOR) {
                if m.attribute(Mesh::ATTRIBUTE_NORMAL).is_some() {
                    est.originais.insert(id, c.clone());
                    com_cor.push(id);
                }
            }
        }
    }
    est.quanto = nc;
    let quais: Vec<AssetId<Mesh>> = if mudou { est.originais.keys().copied().collect() } else { com_cor };
    let neve = [0.86_f32, 0.89, 0.95];
    for id in quais {
        let Some(orig) = est.originais.get(&id).cloned() else { continue };
        let Some(mut m) = malhas.get_mut(id) else { continue };
        let normais: Vec<[f32; 3]> = match m.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(n)) => n.clone(),
            _ => continue,
        };
        if normais.len() != orig.len() {
            continue;
        }
        let cores: Vec<[f32; 4]> = orig
            .iter()
            .zip(&normais)
            .map(|(c, n)| {
                let k = nc * ((n[1] - 0.45) / 0.35).clamp(0.0, 1.0);
                [c[0] + (neve[0] - c[0]) * k, c[1] + (neve[1] - c[1]) * k, c[2] + (neve[2] - c[2]) * k, c[3]]
            })
            .collect();
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, cores);
    }
}

// ================================================================ MCP

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    let prontas: Vec<&str> = PRONTAS.iter().map(|p| p.0).collect();
    json!([
        {"name":"luz","description":"Luzes postas na cena (além do sol do clima). Sem argumentos, lista as luzes e as prontas. Sem 'id', cria; com 'id', muda; apagar=true tira. Com o clima 'noite' ou 'noite_chuva', cada luz vira uma ilha de claridade: cobertura do posto, loja acesa por dentro, farol do carro, celular no rosto. 'como' já traz cor, força e alcance certos. Vale na janela, na foto e no Blender.",
         "inputSchema":{"type":"object","properties":{
            "id":{"type":"string"},
            "como":{"type":"string","enum":prontas,"description":"luz pronta"},
            "nome":{"type":"string"},
            "tipo":{"type":"string","enum":["ponto","foco"],"description":"ponto = para todo lado; foco = cone apontado para 'alvo'"},
            "x":num("metros"),"y":num("metros"),"z":num("altura em metros"),
            "cor":{"type":"string","description":"hex"},
            "forca":num("watts do Blender: celular 5, janela 300, poste 1500, farol 3000, cobertura 5000"),
            "alcance":num("metros até onde ilumina"),
            "alvo":{"type":"array","description":"foco: [x,y,z] para onde aponta (sem alvo: o chão embaixo)"},
            "angulo":num("foco: abertura do cone em graus (até 175)"),
            "sombra":{"type":"boolean"},"ligada":{"type":"boolean"},"apagar":{"type":"boolean"}}}},
        {"name":"nevoa","description":"Névoa de verdade (em volume) numa caixa: entre as árvores, rente ao chão, num vale. Sem argumentos, lista. Sem 'id', cria; com 'id', muda; apagar=true tira. A luz do sol e a da lua atravessam e desenham raios. Para o ar todo ficar esbranquiçado ao longe use `clima` com 'neblina' (metros de visão). Vale na janela, na foto e no Blender.",
         "inputSchema":{"type":"object","properties":{
            "id":{"type":"string"},"nome":{"type":"string"},
            "centro":{"type":"array","description":"[x, y, z]: o meio da caixa no chão (z = altura da base)"},
            "tamanho":{"description":"[x, y] em metros (ou um número)"},
            "altura":num("metros de altura da névoa (rente ao chão: 1.5; entre árvores: 4 a 6)"),
            "densidade":num("0 a 1 (0.3 leve, 0.6 fechada)"),
            "cor":{"type":"string","description":"hex (padrão branco azulado)"},
            "apagar":{"type":"boolean"}}}}
    ])
}

pub fn executar(f: &str, a: &Value, doc: &mut Doc, registro: &mut Registro) -> Result<Value, String> {
    let (campo, o_que) = if f == "luz" { ("luzes", "a luz") } else { ("nevoas", "a névoa") };
    let vazio = a.as_object().is_none_or(|o| o.is_empty());
    if vazio {
        return Ok(if f == "luz" {
            json!({"luzes": luzes(&doc.cena), "prontas": PRONTAS.iter().map(|p| json!({"como": p.0, "o_que_e": p.1})).collect::<Vec<_>>()})
        } else {
            json!({"nevoas": nevoas(&doc.cena)})
        });
    }
    if a.get("apagar").and_then(|v| v.as_bool()) == Some(true) {
        let id = a.get("id").and_then(|v| v.as_str()).ok_or("para apagar, diga o 'id'")?.to_string();
        let mut apagou = false;
        doc.editar(|c| apagou = apagar_da_lista(c, campo, &id));
        if !apagou {
            return Err(format!("não existe {o_que} '{id}'"));
        }
        registro.add(format!("IA apagou {o_que} {id}"));
        return Ok(json!({"apagada": id}));
    }
    let mut r = Err(String::new());
    doc.editar(|c| r = if f == "luz" { definir_luz(c, a) } else { definir_nevoa(c, a) });
    let v = r?;
    registro.add(format!("IA {} {o_que} {}", if a.get("id").is_some() { "mudou" } else { "criou" }, v.get("nome").and_then(|n| n.as_str()).unwrap_or("")));
    Ok(v)
}

// ================================================================ janela

#[derive(Resource, Default)]
pub struct JanelaAmbiente {
    pub aberta: bool,
    pub como: String,
    /// A pessoa marcou ou desmarcou "Janela leve" (quem desenha a janela grava na configuração).
    pub pedir_janela_leve: Option<bool>,
}

pub fn janela(ctx: &bevy_egui::egui::Context, est: &mut JanelaAmbiente, doc: &mut Doc, config: &Config, registro: &mut Registro, foco: Vec3) {
    use bevy_egui::egui;
    let mut aberta = est.aberta;
    egui::Window::new("Clima e luzes").open(&mut aberta).default_width(520.0).default_height(520.0).show(ctx, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // ---------------- clima
            ui.horizontal(|ui| {
                crate::clima::escolher(ui, doc, config, registro);
                if ui.button("Voltar ao pronto").on_hover_text("tira os ajustes feitos à mão").clicked() {
                    let nome = da_cena(&doc.cena, config).nome;
                    doc.editar(|c| {
                        let _ = crate::clima::definir(c, &nome, Map::new());
                    });
                }
            });
            let atual = da_cena(&doc.cena, config);
            let mut c = atual.clone();
            egui::Grid::new("clima-ajustes").num_columns(2).show(ui, |ui| {
                ui.label("Chuva");
                ui.add(egui::Slider::new(&mut c.chuva, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.0 { "sem chuva".into() } else if v < 0.4 { "fraca".into() } else if v < 0.8 { "média".into() } else { "forte".into() }));
                ui.end_row();
                ui.label("Chão molhado");
                ui.add(egui::Slider::new(&mut c.molhado, 0.0..=1.0));
                ui.end_row();
                ui.label("Vento");
                ui.add(egui::Slider::new(&mut c.vento, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.0 { "parado".into() } else if v < 0.35 { "brisa".into() } else if v < 0.7 { "vento".into() } else { "ventania".into() }))
                    .on_hover_text("árvores, palmeiras e mato balançam e se curvam; chuva e neve caem de lado");
                ui.end_row();
                ui.label("Vento vem de");
                ui.add(egui::Slider::new(&mut c.vento_direcao, -180.0..=180.0).suffix("°")).on_hover_text("como o sol: 0 = da frente, 90 = da direita; as árvores se curvam para o outro lado");
                ui.end_row();
                ui.label("Neve caindo");
                ui.add(egui::Slider::new(&mut c.neve, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.0 { "sem neve".into() } else if v < 0.4 { "flocos".into() } else if v < 0.8 { "nevando".into() } else { "nevasca".into() }));
                ui.end_row();
                ui.label("Neve no chão");
                ui.add(egui::Slider::new(&mut c.neve_chao, 0.0..=1.0)).on_hover_text("chão e terreno brancos (no Blender, o alto de tudo)");
                ui.end_row();
                ui.label("Poças");
                ui.add(egui::Slider::new(&mut c.pocas, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.0 { "sem poças".into() } else if v < 0.4 { "poucas".into() } else { "muitas".into() })).on_hover_text("água nos lugares planos do chão; os respingos aparecem sozinhos com a chuva");
                ui.end_row();
                ui.label("Folhas voando");
                ui.add(egui::Slider::new(&mut c.folhas, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.0 { "sem folhas".into() } else if v < 0.4 { "algumas".into() } else { "muitas".into() })).on_hover_text("folhas soltas na direção e na força do vento");
                ui.end_row();
                ui.label("Neblina ao longe");
                ui.add(egui::Slider::new(&mut c.neblina, 0.0..=600.0).suffix(" m").custom_formatter(|v, _| if v <= 0.0 { "sem".into() } else { format!("vê até {v:.0}") }));
                ui.end_row();
                ui.label("Sol: força");
                ui.add(egui::Slider::new(&mut c.sol_forca, 0.0..=15000.0).logarithmic(true).suffix(" lux"));
                ui.end_row();
                ui.label("Sol: altura");
                ui.add(egui::Slider::new(&mut c.sol_altura, 1.0..=90.0).suffix("°"));
                ui.end_row();
                ui.label("Sol: de onde vem");
                ui.add(egui::Slider::new(&mut c.sol_direcao, -180.0..=180.0).suffix("°"));
                ui.end_row();
                ui.label("Luz do ambiente");
                ui.add(egui::Slider::new(&mut c.ambiente, 0.0..=1500.0));
                ui.end_row();
                ui.label("Claridade da foto");
                ui.add(egui::Slider::new(&mut c.exposicao, -3.0..=3.0).suffix(" stops"));
                ui.end_row();
            });
            if c != atual {
                let mut aj = doc.cena.mundo.extra.get("clima").and_then(|v| v.as_object()).cloned().unwrap_or_default();
                aj.remove("nome");
                let pares: [(&str, f32, f32); 14] = [
                    ("pocas", c.pocas, atual.pocas), ("folhas", c.folhas, atual.folhas),
                    ("vento", c.vento, atual.vento), ("vento_direcao", c.vento_direcao, atual.vento_direcao), ("neve", c.neve, atual.neve), ("neve_chao", c.neve_chao, atual.neve_chao),
                    ("chuva", c.chuva, atual.chuva), ("molhado", c.molhado, atual.molhado), ("neblina", c.neblina, atual.neblina), ("sol_forca", c.sol_forca, atual.sol_forca),
                    ("sol_altura", c.sol_altura, atual.sol_altura), ("sol_direcao", c.sol_direcao, atual.sol_direcao), ("ambiente", c.ambiente, atual.ambiente), ("exposicao", c.exposicao, atual.exposicao),
                ];
                for (k, novo, velho) in pares {
                    if (novo - velho).abs() > 1e-4 {
                        aj.insert(k.into(), json!(arredonda(novo)));
                    }
                }
                let nome = atual.nome.clone();
                // arrastar o controle é um passo só no desfazer
                doc.mexer(|cena| {
                    let _ = crate::clima::definir(cena, &nome, aj);
                });
            }
            ui.separator();

            // ---------------- imagem (luz e sombra)
            crate::qualidade::controles(ui, doc, config, &mut est.pedir_janela_leve);
            ui.separator();

            // ---------------- luzes
            ui.horizontal(|ui| {
                ui.strong("Luzes");
                if est.como.is_empty() {
                    est.como = "poste".into();
                }
                egui::ComboBox::from_id_salt("luz-pronta").selected_text(PRONTAS.iter().find(|p| p.0 == est.como).map(|p| p.1.split(':').next().unwrap_or(p.1)).unwrap_or("")).show_ui(ui, |ui| {
                    for p in PRONTAS {
                        ui.selectable_value(&mut est.como, p.0.to_string(), p.1);
                    }
                });
                if ui.button("➕ Pôr onde a câmera olha").clicked() {
                    let onde = crate::cena::bevy_para_blender(foco);
                    let como = est.como.clone();
                    let z = if como == "celular" { 1.5 } else if como == "farol" { 0.7 } else { 4.0 };
                    let mut r = Ok(Value::Null);
                    doc.editar(|c| r = definir_luz(c, &json!({"como": como, "x": onde[0], "y": onde[1], "z": z})));
                    if let Ok(v) = r {
                        registro.add(format!("Luz nova: {}", v.get("nome").and_then(|n| n.as_str()).unwrap_or("")));
                    }
                }
            });
            let mut mudar: Option<Value> = None;
            let mut apagar: Option<(&str, String)> = None;
            for l in luzes(&doc.cena) {
                let id = l.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let mut nome = l.get("nome").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let mut ligada = l.get("ligada").and_then(|v| v.as_bool()).unwrap_or(true);
                let mut forca = l.get("forca").and_then(|v| v.as_f64()).unwrap_or(800.0) as f32;
                let mut alcance = l.get("alcance").and_then(|v| v.as_f64()).unwrap_or(15.0) as f32;
                let mut pos = tres(l.get("pos")).unwrap_or([0.0; 3]);
                let cor_txt = l.get("cor").and_then(|v| v.as_str()).unwrap_or("#ffffff").to_string();
                let s = cor_hex(&cor_txt).to_srgba();
                let mut cor = [s.red, s.green, s.blue];
                let antes = (nome.clone(), ligada, forca, alcance, pos, cor);
                egui::CollapsingHeader::new(format!("{} {nome}  ·  {id}", if ligada { "💡" } else { "○" })).id_salt(format!("luz-{id}")).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut ligada, "ligada");
                        ui.add(egui::TextEdit::singleline(&mut nome).desired_width(160.0));
                        ui.color_edit_button_rgb(&mut cor);
                        if ui.button("🗑").on_hover_text("apagar a luz").clicked() {
                            apagar = Some(("luzes", id.clone()));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("força");
                        ui.add(egui::DragValue::new(&mut forca).range(0.0..=100000.0).clamp_existing_to_range(false).speed(10.0).suffix(" W"));
                        ui.label("alcance");
                        ui.add(egui::DragValue::new(&mut alcance).range(0.1..=500.0).clamp_existing_to_range(false).speed(0.2).suffix(" m"));
                    });
                    ui.horizontal(|ui| {
                        ui.label("lugar");
                        for (k, v) in ["x", "y", "z"].iter().zip(pos.iter_mut()) {
                            ui.add(egui::DragValue::new(v).speed(0.05).prefix(format!("{k} ")).suffix(" m"));
                        }
                    });
                });
                if antes != (nome.clone(), ligada, forca, alcance, pos, cor) {
                    let hex = format!("#{:02x}{:02x}{:02x}", (cor[0] * 255.0).round() as u8, (cor[1] * 255.0).round() as u8, (cor[2] * 255.0).round() as u8);
                    let mut v = json!({"id": id, "nome": nome, "ligada": ligada, "forca": arredonda(forca), "alcance": arredonda(alcance), "pos": pos});
                    if antes.5 != cor {
                        v["cor"] = json!(hex);
                    }
                    mudar = Some(v);
                }
            }
            if let Some(v) = mudar {
                doc.mexer(|c| {
                    let _ = definir_luz(c, &v);
                });
            }
            ui.separator();

            // ---------------- névoa
            ui.horizontal(|ui| {
                ui.strong("Névoa");
                if ui.button("➕ Pôr onde a câmera olha").on_hover_text("uma caixa de névoa de 40 × 40 m e 3 m de altura").clicked() {
                    let onde = crate::cena::bevy_para_blender(foco);
                    doc.editar(|c| {
                        let _ = definir_nevoa(c, &json!({"centro": [arredonda(onde[0]), arredonda(onde[1]), 0.0]}));
                    });
                    registro.add("Névoa nova");
                }
            });
            let mut mudar_nevoa: Option<Value> = None;
            for n in nevoas(&doc.cena) {
                let id = n.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let mut dens = n.get("densidade").and_then(|v| v.as_f64()).unwrap_or(0.4) as f32;
                let mut altura = n.get("altura").and_then(|v| v.as_f64()).unwrap_or(3.0) as f32;
                let mut lado = n.get("tamanho").and_then(|v| v.as_array()).and_then(|t| t.first()).and_then(|x| x.as_f64()).unwrap_or(40.0) as f32;
                let antes = (dens, altura, lado);
                ui.horizontal(|ui| {
                    ui.label(format!("🌫 {id}"));
                    ui.add(egui::Slider::new(&mut dens, 0.0..=1.0).text("densidade"));
                    ui.add(egui::DragValue::new(&mut altura).range(0.2..=60.0).speed(0.1).prefix("altura ").suffix(" m"));
                    ui.add(egui::DragValue::new(&mut lado).range(1.0..=600.0).speed(0.5).prefix("lado ").suffix(" m"));
                    if ui.button("🗑").clicked() {
                        apagar = Some(("nevoas", id.clone()));
                    }
                });
                if antes != (dens, altura, lado) {
                    mudar_nevoa = Some(json!({"id": id, "densidade": arredonda(dens), "altura": arredonda(altura), "tamanho": [arredonda(lado), arredonda(lado)]}));
                }
            }
            if let Some(v) = mudar_nevoa {
                doc.mexer(|c| {
                    let _ = definir_nevoa(c, &v);
                });
            }
            if let Some((campo, id)) = apagar {
                doc.editar(|c| {
                    apagar_da_lista(c, campo, &id);
                });
            }
        });
    });
    est.aberta = aberta;
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn luz_pronta_criar_mudar_apagar() {
        let mut cena = Cena::default();
        let v = definir_luz(&mut cena, &json!({"como": "cobertura", "x": 2, "y": -3, "z": 5})).unwrap();
        assert_eq!(v["id"], "luz1");
        assert_eq!(v["tipo"], "foco");
        // cobertura aponta para o chão embaixo dela
        assert_eq!(v["alvo"], json!([2.0, -3.0, 0.0]));
        let v2 = definir_luz(&mut cena, &json!({"como": "celular", "pos": [0, 0, 1.5]})).unwrap();
        assert_eq!(v2["id"], "luz2");
        assert_eq!(v2["sombra"], false);
        let v3 = definir_luz(&mut cena, &json!({"id": "luz1", "forca": 100, "ligada": false})).unwrap();
        assert_eq!(v3["forca"], 100);
        assert_eq!(v3["cor"], "#e8f2ff");
        assert_eq!(luzes(&cena).len(), 2);
        assert!(definir_luz(&mut cena, &json!({"id": "luz9", "forca": 1})).is_err());
        assert!(definir_luz(&mut cena, &json!({"como": "disco voador"})).is_err());
        assert!(apagar_da_lista(&mut cena, "luzes", "luz1"));
        assert!(apagar_da_lista(&mut cena, "luzes", "luz2"));
        assert!(!cena.mundo.extra.contains_key("luzes"));
    }

    #[test]
    fn forma_da_nevoa_some_no_topo_e_nas_bordas() {
        assert!(forma_da_nevoa_em(0.5, 0.05, 0.5) > 0.3);
        assert!(forma_da_nevoa_em(0.5, 0.98, 0.5) < 0.02);
        assert_eq!(forma_da_nevoa_em(0.0, 0.05, 0.5), 0.0);
        assert!(forma_da_nevoa_em(0.5, 0.1, 0.5) > forma_da_nevoa_em(0.5, 0.7, 0.5));
    }

    #[test]
    fn nevoa_e_riscos_da_chuva() {
        let mut cena = Cena::default();
        let n = definir_nevoa(&mut cena, &json!({"centro": [5, 5, 0], "tamanho": 30, "densidade": 0.6})).unwrap();
        assert_eq!(n["tamanho"], json!([30, 30]));
        assert!(definir_nevoa(&mut cena, &json!({"centro": [1, 2]})).is_err());
        assert_eq!(riscos(0.0).len(), 0);
        let r = riscos(0.5);
        assert_eq!(r.len(), (0.5 * CHUVA_RISCOS) as usize);
        assert_eq!(r, riscos(0.5));
        assert!(r.iter().all(|p| p[0].abs() <= CHUVA_LADO * 0.5 && p[2] >= 0.0 && p[2] <= CHUVA_ALTURA));
    }
}
