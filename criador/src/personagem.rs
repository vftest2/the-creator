//! Personagens: esqueleto, poses da biblioteca, mão/pé até um ponto (cinemática inversa), sentar, mãos dadas,
//! cores, partes de roupa escondidas e acessórios presos aos ossos.
//!
//! Espaço do personagem = espaço da raiz da peça (o do arquivo glTF): X = lado esquerdo do personagem,
//! Y = para cima, Z = para a frente. As poses usam esses eixos, como o `poses.py` do Blender.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use bevy::asset::RenderAssetUsages;
use bevy::math::{Affine3A, EulerRot};
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cena::{Cena, Ficha, Peca, Pose};
use crate::estado::Doc;
use crate::mundo::{carregar_modelo, transform_da_peca, Limites, PecaId};

pub const OSSOS: [&str; 31] = [
    "Hips", "Spine", "Spine1", "Spine2", "Neck", "Head", "LeftShoulder", "LeftArm", "LeftForeArm", "LeftHand",
    "RightShoulder", "RightArm", "RightForeArm", "RightHand", "LeftUpLeg", "LeftLeg", "LeftFoot", "LeftToeBase",
    "RightUpLeg", "RightLeg", "RightFoot", "RightToeBase", "Face_Jaw", "Face_EyeL", "Face_EyeR", "Face_LidL",
    "Face_LidR", "Face_BrowL", "Face_BrowR", "Face_MouthL", "Face_MouthR",
];

/// Ossos que aparecem para ajuste fino na interface.
pub const OSSOS_EDITAVEIS: [&str; 18] = [
    "Hips", "Spine", "Spine2", "Neck", "Head", "LeftArm", "LeftForeArm", "LeftHand", "RightArm", "RightForeArm",
    "RightHand", "LeftUpLeg", "LeftLeg", "LeftFoot", "RightUpLeg", "RightLeg", "RightFoot", "Face_Jaw",
];

// ============================================================ biblioteca de poses

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PoseBib {
    #[serde(default)]
    pub ossos: BTreeMap<String, [f32; 3]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub loc: BTreeMap<String, [f32; 3]>,
    /// Grupo na biblioteca do criador de poses (vazio = "Geral").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub categoria: String,
}

#[derive(Resource, Clone, Default)]
pub struct BibliotecaPoses {
    pub repouso: BTreeMap<String, [f32; 3]>,
    pub poses: BTreeMap<String, PoseBib>,
    pub caminho: PathBuf,
    leia: Option<Value>,
    pub revisao: u64,
}

impl BibliotecaPoses {
    pub fn carregar(caminho: &str) -> BibliotecaPoses {
        let mut b = BibliotecaPoses { caminho: PathBuf::from(caminho), revisao: 1, ..default() };
        if let Ok(t) = std::fs::read_to_string(caminho) {
            if let Ok(v) = serde_json::from_str::<Value>(&t) {
                b.leia = v.get("_leia").cloned();
                if let Ok(r) = serde_json::from_value(v.get("repouso").cloned().unwrap_or_default()) {
                    b.repouso = r;
                }
                if let Ok(p) = serde_json::from_value(v.get("poses").cloned().unwrap_or_default()) {
                    b.poses = p;
                }
            }
        }
        b
    }

    pub fn salvar(&self) -> Result<(), String> {
        let v = serde_json::json!({"_leia": self.leia, "repouso": self.repouso, "poses": self.poses});
        std::fs::write(&self.caminho, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    /// Pose final: repouso → pose da biblioteca → ajustes da peça.
    pub fn resolver(&self, pose: Option<&Pose>) -> (BTreeMap<String, [f32; 3]>, BTreeMap<String, [f32; 3]>) {
        let mut rot = self.repouso.clone();
        let mut loc = BTreeMap::new();
        if let Some(p) = pose {
            if let Some(b) = p.nome.as_deref().and_then(|n| self.poses.get(n)) {
                rot.extend(b.ossos.clone());
                loc.extend(b.loc.clone());
            }
            rot.extend(p.ossos.clone());
            loc.extend(p.loc.clone());
        }
        (rot, loc)
    }
}

pub fn quat_graus(g: [f32; 3]) -> Quat {
    // mesma ordem do Euler XYZ do Blender: aplica X, depois Y, depois Z
    Quat::from_euler(EulerRot::ZYX, g[2].to_radians(), g[1].to_radians(), g[0].to_radians())
}

pub fn graus_quat(q: Quat) -> [f32; 3] {
    let (z, y, x) = q.normalize().to_euler(EulerRot::ZYX);
    [r2(x.to_degrees()), r2(y.to_degrees()), r2(z.to_degrees())]
}

fn r2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0 + 0.0
}

// ============================================================ esqueleto

#[derive(Component, Clone)]
pub struct Esqueleto {
    pub ossos: HashMap<String, Entity>,
    pub repouso: HashMap<String, Transform>,
    pub pai: HashMap<String, Option<String>>,
    /// Para ossos sem osso-pai: onde fica o pai (nó comum) no espaço do personagem.
    pub base: HashMap<String, Affine3A>,
    /// Giro de cada osso no repouso, no espaço do personagem.
    pub giro_repouso: HashMap<String, Quat>,
    /// Pais antes dos filhos.
    pub ordem: Vec<String>,
    /// Partes de roupa (nós "attach-*").
    pub partes: HashMap<String, Entity>,
}

/// Peça que já recebeu pose (para voltar ao repouso do arquivo se a pose for tirada).
#[derive(Component)]
pub struct PoseAplicada;

/// Se o modelo foi montado de novo (os ossos achados sumiram), esquece o esqueleto para achar o novo.
/// Sem isto a pose ia para ossos apagados: o corpo ficava em T e as alças das mãos e dos pés fora do lugar.
pub fn revalidar_esqueletos(
    mut commands: Commands,
    mut raizes: Query<(Entity, &Esqueleto, Option<&mut crate::direcao::AnimacoesAtor>)>,
    vivos: Query<(), With<Transform>>,
) {
    for (raiz, esq, anims) in &mut raizes {
        if esq.ossos.values().any(|e| vivos.get(*e).is_err()) {
            commands.entity(raiz).remove::<(Esqueleto, PoseAplicada, Vestido, crate::direcao::PoseDoPlano)>();
            // o arquivo continua seguro (soltar o arquivo faria o Bevy ler e montar tudo de novo); só acha o tocador novo
            if let Some(mut a) = anims {
                a.pronto = None;
            }
        }
    }
}

/// Acha o esqueleto dos modelos assim que eles carregam.
pub fn achar_esqueletos(
    mut commands: Commands,
    raizes: Query<(Entity, &Limites), (With<PecaId>, Without<Esqueleto>, Without<SemEsqueleto>)>,
    filhos: Query<&Children>,
    nomes: Query<&Name>,
    transforms: Query<&Transform>,
    pais: Query<&ChildOf>,
) {
    for (raiz, lim) in &raizes {
        if !lim.prontos {
            continue;
        }
        let mut ossos = HashMap::new();
        let mut partes = HashMap::new();
        for d in filhos.iter_descendants(raiz) {
            if let Ok(n) = nomes.get(d) {
                let n = n.as_str();
                if OSSOS.contains(&n) {
                    ossos.entry(n.to_string()).or_insert(d);
                } else if n.starts_with("attach-") {
                    partes.entry(n.to_string()).or_insert(d);
                }
            }
        }
        if !(ossos.contains_key("Hips") && ossos.contains_key("LeftArm") && ossos.contains_key("RightUpLeg")) {
            commands.entity(raiz).insert(SemEsqueleto);
            continue;
        }
        let por_entidade: HashMap<Entity, String> = ossos.iter().map(|(k, v)| (*v, k.clone())).collect();
        let mut esq = Esqueleto {
            ossos: ossos.clone(),
            repouso: HashMap::new(),
            pai: HashMap::new(),
            base: HashMap::new(),
            giro_repouso: HashMap::new(),
            ordem: vec![],
            partes,
        };
        for (nome, &e) in &ossos {
            esq.repouso.insert(nome.clone(), transforms.get(e).copied().unwrap_or_default());
            // sobe até achar outro osso ou a raiz, acumulando os nós comuns no caminho
            let mut acima = Affine3A::IDENTITY;
            let mut atual = e;
            let mut pai_osso = None;
            while let Ok(p) = pais.get(atual) {
                let p = p.parent();
                if p == raiz {
                    break;
                }
                if let Some(n) = por_entidade.get(&p) {
                    pai_osso = Some(n.clone());
                    break;
                }
                acima = transforms.get(p).map(|t| t.compute_affine()).unwrap_or_default() * acima;
                atual = p;
            }
            if pai_osso.is_none() {
                esq.base.insert(nome.clone(), acima);
            }
            esq.pai.insert(nome.clone(), pai_osso);
        }
        // ordem: pais primeiro
        let mut feitos: HashSet<String> = HashSet::new();
        while esq.ordem.len() < ossos.len() {
            let antes = esq.ordem.len();
            for n in ossos.keys() {
                if feitos.contains(n) {
                    continue;
                }
                let pronto = match &esq.pai[n] {
                    None => true,
                    Some(p) => feitos.contains(p),
                };
                if pronto {
                    feitos.insert(n.clone());
                    esq.ordem.push(n.clone());
                }
            }
            if esq.ordem.len() == antes {
                break;
            }
        }
        // giro de repouso no espaço do personagem
        let globais = fk(&esq, &HashMap::new(), &HashMap::new(), 1.0);
        for (n, a) in &globais {
            let (_, r, _) = a.to_scale_rotation_translation();
            esq.giro_repouso.insert(n.clone(), r);
        }
        commands.entity(raiz).insert(esq);
    }
}

/// Modelo sem os 31 ossos (prédio, banco...): não procura de novo.
#[derive(Component)]
pub struct SemEsqueleto;

/// Transform local de cada osso para uma pose (giros já no espaço do personagem).
fn locais(esq: &Esqueleto, rot: &HashMap<String, Quat>, loc: &HashMap<String, Vec3>, cabeca: f32) -> HashMap<String, Transform> {
    let mut out = HashMap::new();
    for n in &esq.ordem {
        let mut t = esq.repouso[n];
        let rg = esq.giro_repouso.get(n).copied().unwrap_or(Quat::IDENTITY);
        if let Some(q) = rot.get(n) {
            // giro dado nos eixos do personagem, convertido para os eixos do osso
            t.rotation = t.rotation * (rg.inverse() * *q * rg);
        }
        if let Some(d) = loc.get(n) {
            let rg_pai = esq.pai[n].as_ref().and_then(|p| esq.giro_repouso.get(p)).copied().unwrap_or(Quat::IDENTITY);
            t.translation += rg_pai.inverse() * *d;
        }
        if n == "Head" && (cabeca - 1.0).abs() > 1e-4 {
            t.scale = esq.repouso[n].scale * cabeca;
        }
        out.insert(n.clone(), t);
    }
    out
}

/// Posição e giro de cada osso no espaço do personagem.
pub fn fk(esq: &Esqueleto, rot: &HashMap<String, Quat>, loc: &HashMap<String, Vec3>, cabeca: f32) -> HashMap<String, Affine3A> {
    let loc_t = locais(esq, rot, loc, cabeca);
    let mut g: HashMap<String, Affine3A> = HashMap::new();
    for n in &esq.ordem {
        let pai = match &esq.pai[n] {
            Some(p) => g[p],
            None => esq.base.get(n).copied().unwrap_or(Affine3A::IDENTITY),
        };
        g.insert(n.clone(), pai * loc_t[n].compute_affine());
    }
    g
}

fn para_quats(rot: &BTreeMap<String, [f32; 3]>) -> HashMap<String, Quat> {
    rot.iter().map(|(k, v)| (k.clone(), quat_graus(*v))).collect()
}
fn para_vecs(loc: &BTreeMap<String, [f32; 3]>) -> HashMap<String, Vec3> {
    loc.iter().map(|(k, v)| (k.clone(), Vec3::from(*v))).collect()
}

pub fn cabeca_da(cena: &Cena, p: &Peca) -> f32 {
    p.ficha.as_deref().and_then(|f| cena.ficha(f)).map(|f| f.cabeca).unwrap_or(1.0)
}

/// Aplica a pose do documento aos ossos (só peças com pose ou ficha; as outras ficam como vieram).
/// Roda depois das animações: com animação tocando, só os ossos citados na pose mudam (pose por cima).
pub fn aplicar_poses(
    mut commands: Commands,
    doc: Res<Doc>,
    bib: Res<BibliotecaPoses>,
    raizes: Query<(Entity, &PecaId, &Esqueleto, Has<PoseAplicada>, Option<&crate::direcao::PoseDoPlano>)>,
    mut ossos: Query<&mut Transform, Without<PecaId>>,
) {
    for (raiz, id, esq, ja, plano) in &raizes {
        let Some(p) = doc.cena.peca(&id.0) else { continue };
        // pose do plano (se houver) substitui a pose da peça
        let da_peca = if plano.is_none_or(|x| x.pose_da_peca) { p.pose.clone() } else { None };
        let pose_valida = plano.and_then(|x| x.pose.clone()).or_else(|| da_peca.clone());
        let animando = plano.is_some_and(|x| x.animando);
        let alvo: HashMap<String, Transform> = if animando {
            // só os ossos citados: os da pose da biblioteca escolhida e os ajustes
            let mut rot = BTreeMap::new();
            let mut loc = BTreeMap::new();
            for pose in [da_peca.as_ref(), plano.and_then(|x| x.pose.as_ref())].into_iter().flatten() {
                if let Some(b) = pose.nome.as_deref().and_then(|n| bib.poses.get(n)) {
                    rot.extend(b.ossos.clone());
                    loc.extend(b.loc.clone());
                }
                rot.extend(pose.ossos.clone());
                loc.extend(pose.loc.clone());
            }
            let todos = locais(esq, &para_quats(&rot), &para_vecs(&loc), cabeca_da(&doc.cena, p));
            let cabeca = cabeca_da(&doc.cena, p);
            todos
                .into_iter()
                .filter(|(n, _)| rot.contains_key(n) || loc.contains_key(n) || (n == "Head" && (cabeca - 1.0).abs() > 1e-4))
                .collect()
        } else if pose_valida.is_some() || p.ficha.is_some() {
            let (rot, loc) = bib.resolver(pose_valida.as_ref());
            if !ja {
                commands.entity(raiz).insert(PoseAplicada);
            }
            locais(esq, &para_quats(&rot), &para_vecs(&loc), cabeca_da(&doc.cena, p))
        } else if ja {
            commands.entity(raiz).remove::<PoseAplicada>();
            esq.repouso.clone()
        } else {
            continue;
        };
        for (n, t) in alvo {
            if let Some(&e) = esq.ossos.get(&n) {
                if let Ok(mut tr) = ossos.get_mut(e) {
                    if *tr != t {
                        *tr = t;
                    }
                }
            }
        }
    }
}

// ============================================================ cinemática inversa (dois ossos)

/// Resolve um membro de dois ossos (braço+antebraço ou coxa+canela) para a ponta chegar em `alvo`.
/// Pontos no espaço do personagem. Devolve as novas posições do cotovelo/joelho e da ponta.
pub fn ik_dois_ossos(a: Vec3, b: Vec3, c: Vec3, alvo: Vec3, polo: Vec3) -> (Vec3, Vec3, bool) {
    let l1 = (b - a).length();
    let l2 = (c - b).length();
    let para = alvo - a;
    let dist = para.length().max(1e-5);
    let dir = para / dist;
    let alcanca = dist <= l1 + l2 - 1e-4;
    let d = dist.clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4);
    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).sqrt();
    let mut u = polo - dir * polo.dot(dir);
    if u.length_squared() < 1e-8 {
        u = dir.any_orthonormal_vector();
    }
    let u = u.normalize();
    let nb = a + dir * (l1 * cos_a) + u * (l1 * sin_a);
    let nc = a + dir * d;
    (nb, nc, alcanca)
}

pub enum Membro {
    MaoEsq,
    MaoDir,
    PeEsq,
    PeDir,
}

impl Membro {
    pub fn de_texto(s: &str) -> Option<Membro> {
        match s {
            "mao_esquerda" | "esquerda" | "mao_esq" => Some(Membro::MaoEsq),
            "mao_direita" | "direita" | "mao_dir" => Some(Membro::MaoDir),
            "pe_esquerdo" | "pe_esq" => Some(Membro::PeEsq),
            "pe_direito" | "pe_dir" => Some(Membro::PeDir),
            _ => None,
        }
    }
    pub fn cadeia(&self) -> [&'static str; 3] {
        match self {
            Membro::MaoEsq => ["LeftArm", "LeftForeArm", "LeftHand"],
            Membro::MaoDir => ["RightArm", "RightForeArm", "RightHand"],
            Membro::PeEsq => ["LeftUpLeg", "LeftLeg", "LeftFoot"],
            Membro::PeDir => ["RightUpLeg", "RightLeg", "RightFoot"],
        }
    }
    /// Para onde dobra o cotovelo (para baixo e para trás) ou o joelho (para a frente).
    pub fn polo(&self) -> Vec3 {
        match self {
            Membro::MaoEsq => Vec3::new(0.3, -1.0, -0.5),
            Membro::MaoDir => Vec3::new(-0.3, -1.0, -0.5),
            Membro::PeEsq | Membro::PeDir => Vec3::new(0.0, 0.1, 1.0),
        }
    }
    pub const TODOS: [&'static str; 4] = ["mao_esquerda", "mao_direita", "pe_esquerdo", "pe_direito"];
}

/// Transformação mundo (Bevy) → espaço do personagem.
pub fn mundo_para_personagem(cena: &Cena, p: &Peca) -> Affine3A {
    let mut t = transform_da_peca(p);
    t.scale = Vec3::splat(cena.escala_final(p));
    t.compute_affine().inverse()
}

/// Faz a ponta do membro chegar em `alvo_mundo` (Bevy). Devolve os ossos a gravar na pose e se alcançou.
pub fn alcancar(cena: &Cena, p: &Peca, esq: &Esqueleto, bib: &BibliotecaPoses, membro: &Membro, alvo_mundo: Vec3) -> Result<(BTreeMap<String, [f32; 3]>, bool), String> {
    let (rot, loc) = bib.resolver(p.pose.as_ref());
    let rotq = para_quats(&rot);
    let locv = para_vecs(&loc);
    let cabeca = cabeca_da(cena, p);
    let g = fk(esq, &rotq, &locv, cabeca);
    let [na, nb, nc] = membro.cadeia();
    let (Some(ga), Some(gb), Some(gc)) = (g.get(na), g.get(nb), g.get(nc)) else {
        return Err("este modelo não tem os ossos do braço/perna".into());
    };
    let alvo = mundo_para_personagem(cena, p).transform_point3(alvo_mundo);
    let (a, b, c) = (Vec3::from(ga.translation), Vec3::from(gb.translation), Vec3::from(gc.translation));
    let (nb_pos, nc_pos, alcancou) = ik_dois_ossos(a, b, c, alvo, membro.polo());

    // giros globais novos
    let (_, rot_a, _) = ga.to_scale_rotation_translation();
    let (_, rot_b, _) = gb.to_scale_rotation_translation();
    let delta_a = Quat::from_rotation_arc((b - a).normalize(), (nb_pos - a).normalize());
    let nova_a = delta_a * rot_a;
    let filho = (delta_a * (c - b)).normalize();
    let delta_b = Quat::from_rotation_arc(filho, (nc_pos - nb_pos).normalize());
    let nova_b = delta_b * delta_a * rot_b;

    // de global para o giro da pose (eixos do personagem, relativo ao repouso)
    let giro_pose = |nome: &str, global: Quat, pai_global: Quat| -> [f32; 3] {
        let local = pai_global.inverse() * global;
        let rest = esq.repouso[nome].rotation;
        let rg = esq.giro_repouso.get(nome).copied().unwrap_or(Quat::IDENTITY);
        graus_quat(rg * (rest.inverse() * local) * rg.inverse())
    };
    let pai_a = esq.pai[na].as_ref().and_then(|p| g.get(p)).map(|a| a.to_scale_rotation_translation().1).unwrap_or(Quat::IDENTITY);
    let mut out = BTreeMap::new();
    out.insert(na.to_string(), giro_pose(na, nova_a, pai_a));
    out.insert(nb.to_string(), giro_pose(nb, nova_b, nova_a));
    Ok((out, alcancou))
}

/// Onde está cada ponta (mão/pé) no mundo (Bevy), para desenhar as alças.
pub fn pontas_no_mundo(cena: &Cena, p: &Peca, esq: &Esqueleto, bib: &BibliotecaPoses) -> Vec<(&'static str, Vec3)> {
    let (rot, loc) = bib.resolver(p.pose.as_ref());
    let g = fk(esq, &para_quats(&rot), &para_vecs(&loc), cabeca_da(cena, p));
    let para_mundo = mundo_para_personagem(cena, p).inverse();
    Membro::TODOS
        .iter()
        .filter_map(|m| {
            let membro = Membro::de_texto(m)?;
            let a = g.get(membro.cadeia()[2])?;
            Some((*m, para_mundo.transform_point3(Vec3::from(a.translation))))
        })
        .collect()
}

/// Posição de um osso no mundo (Bevy) com a pose atual.
pub fn osso_no_mundo(cena: &Cena, p: &Peca, esq: &Esqueleto, bib: &BibliotecaPoses, osso: &str) -> Option<Vec3> {
    let (rot, loc) = bib.resolver(p.pose.as_ref());
    let g = fk(esq, &para_quats(&rot), &para_vecs(&loc), cabeca_da(cena, p));
    let a = g.get(osso)?;
    Some(mundo_para_personagem(cena, p).inverse().transform_point3(Vec3::from(a.translation)))
}

/// Altura do quadril acima dos pés numa pose, em metros já com a escala (para sentar).
pub fn altura_quadril(cena: &Cena, p: &Peca, esq: &Esqueleto, bib: &BibliotecaPoses, pose: &Pose) -> f32 {
    let (rot, loc) = bib.resolver(Some(pose));
    let g = fk(esq, &para_quats(&rot), &para_vecs(&loc), cabeca_da(cena, p));
    g.get("Hips").map(|a| a.translation.y).unwrap_or(0.9) * cena.escala_final(p)
}

// ============================================================ roupa, cores e acessórios

/// Malha original (antes de trocar as cores), para poder voltar atrás.
#[derive(Component)]
pub struct MalhaOriginal(pub Handle<Mesh>);

/// Assinatura da ficha já aplicada nesta peça.
#[derive(Component)]
pub struct Vestido(pub u64);

/// Acessório criado pela ficha (apagado e refeito quando a ficha muda).
#[derive(Component)]
pub struct AcessorioDe(pub Entity);

fn assinatura(f: Option<&Ficha>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&f).unwrap_or_default().hash(&mut h);
    h.finish()
}

pub fn hex_de_linear(c: [f32; 4]) -> String {
    let s = Srgba::from(LinearRgba::new(c[0], c[1], c[2], c[3]));
    format!("#{:02x}{:02x}{:02x}", (s.red.clamp(0.0, 1.0) * 255.0).round() as u8, (s.green.clamp(0.0, 1.0) * 255.0).round() as u8, (s.blue.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn linear_de_hex(h: &str) -> Option<LinearRgba> {
    Srgba::hex(h.trim_start_matches('#')).ok().map(LinearRgba::from)
}

fn recolorida(original: &Mesh, cores: &BTreeMap<String, String>) -> Option<Mesh> {
    let mapa: HashMap<String, LinearRgba> = cores
        .iter()
        .filter_map(|(de, para)| Some((de.to_lowercase(), linear_de_hex(para)?)))
        .collect();
    let Some(VertexAttributeValues::Float32x4(cs)) = original.attribute(Mesh::ATTRIBUTE_COLOR) else { return None };
    let novas: Vec<[f32; 4]> = cs
        .iter()
        .map(|c| match mapa.get(&hex_de_linear(*c)) {
            Some(n) => [n.red, n.green, n.blue, c[3]],
            None => *c,
        })
        .collect();
    let mut m = original.clone();
    m.asset_usage = RenderAssetUsages::default();
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, novas);
    Some(m)
}

/// Aplica a ficha: esconde partes, troca cores, prende acessórios.
#[allow(clippy::too_many_arguments)]
pub fn vestir(
    mut commands: Commands,
    doc: Res<Doc>,
    asset_server: Res<AssetServer>,
    mut malhas: ResMut<Assets<Mesh>>,
    raizes: Query<(Entity, &PecaId, &Esqueleto, Option<&Vestido>)>,
    filhos: Query<&Children>,
    mut mesh3d: Query<(&mut Mesh3d, Option<&MalhaOriginal>)>,
    acessorios: Query<(Entity, &AcessorioDe)>,
    mut vis: Query<&mut Visibility>,
) {
    for (raiz, id, esq, vestido) in &raizes {
        let Some(p) = doc.cena.peca(&id.0) else { continue };
        let ficha = p.ficha.as_deref().and_then(|f| doc.cena.ficha(f));
        let sig = assinatura(ficha);
        if vestido.map(|v| v.0) == Some(sig) {
            continue;
        }
        commands.entity(raiz).insert(Vestido(sig));

        // partes escondidas
        let ocultar: HashSet<&str> = ficha.map(|f| f.ocultar.iter().map(|s| s.as_str()).collect()).unwrap_or_default();
        for (nome, &e) in &esq.partes {
            if let Ok(mut v) = vis.get_mut(e) {
                let novo = if ocultar.contains(nome.as_str()) { Visibility::Hidden } else { Visibility::Inherited };
                if *v != novo {
                    *v = novo;
                }
            }
        }

        // cores
        let cores = ficha.map(|f| f.cores.clone()).unwrap_or_default();
        for d in filhos.iter_descendants(raiz) {
            let Ok((mut m, orig)) = mesh3d.get_mut(d) else { continue };
            let original = match orig {
                Some(o) => o.0.clone(),
                None => {
                    commands.entity(d).insert(MalhaOriginal(m.0.clone()));
                    m.0.clone()
                }
            };
            if cores.is_empty() {
                if m.0 != original {
                    m.0 = original;
                }
                continue;
            }
            if let Some(nova) = malhas.get(&original).and_then(|o| recolorida(o, &cores)) {
                m.0 = malhas.add(nova);
            }
        }

        // acessórios
        for (e, de) in &acessorios {
            if de.0 == raiz {
                commands.entity(e).despawn();
            }
        }
        if let Some(f) = ficha {
            for a in &f.acessorios {
                let Some(&osso) = esq.ossos.get(&a.osso) else { continue };
                commands.spawn((
                    Name::new(format!("Acessório {}", a.nome)),
                    AcessorioDe(raiz),
                    WorldAssetRoot(carregar_modelo(&asset_server, &a.arquivo)),
                    Transform {
                        translation: Vec3::from(a.pos),
                        rotation: quat_graus(a.giro),
                        scale: Vec3::splat(a.escala.max(0.001)),
                    },
                    ChildOf(osso),
                ));
            }
        }
    }
}

// ============================================================ paleta (lida direto do arquivo)

#[derive(Clone, Debug, Serialize)]
pub struct CorDaPaleta {
    pub cor: String,
    pub vertices: usize,
    pub partes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct InfoCorpo {
    pub cores: Vec<CorDaPaleta>,
    pub partes: Vec<String>,
    pub animacoes: Vec<String>,
    pub altura_m: Option<f64>,
}

/// Cores por vértice e partes de roupa de um GLB, sem precisar carregar na cena.
pub fn info_do_corpo(arquivo: &str) -> Result<InfoCorpo, String> {
    let bytes = std::fs::read(arquivo).map_err(|e| format!("não consegui ler {arquivo}: {e}"))?;
    let g = gltf::Gltf::from_slice(&bytes).map_err(|e| e.to_string())?;
    let blob = g.blob.clone();
    let mut contagem: HashMap<String, (usize, HashSet<String>)> = HashMap::new();
    let mut partes = vec![];
    for no in g.document.nodes() {
        let nome = no.name().unwrap_or("").to_string();
        // partes de roupa: o nó "attach-coat" (o "attach-coat-mesh" dentro dele vai junto)
        if nome.starts_with("attach-") && !nome.ends_with("-mesh") && nome != "attach-lefthand" && nome != "attach-righthand" {
            partes.push(nome.clone());
        }
        let Some(malha) = no.mesh() else { continue };
        for prim in malha.primitives() {
            let leitor = prim.reader(|b| match b.source() {
                gltf::buffer::Source::Bin => blob.as_deref(),
                _ => None,
            });
            if let Some(cs) = leitor.read_colors(0) {
                for c in cs.into_rgba_f32() {
                    let e = contagem.entry(hex_de_linear(c)).or_default();
                    e.0 += 1;
                    e.1.insert(nome.clone());
                }
            }
        }
    }
    let mut cores: Vec<CorDaPaleta> = contagem
        .into_iter()
        .map(|(cor, (n, ps))| {
            let mut partes: Vec<String> = ps.into_iter().collect();
            partes.sort();
            CorDaPaleta { cor, vertices: n, partes }
        })
        .collect();
    cores.sort_by(|a, b| b.vertices.cmp(&a.vertices));
    partes.sort();
    let animacoes = g.document.animations().filter_map(|a| a.name().map(String::from)).collect();
    let altura_m = g
        .document
        .nodes()
        .find(|n| n.name() == Some("character"))
        .and_then(|n| n.extras().as_ref().and_then(|e| serde_json::from_str::<Value>(e.get()).ok()))
        .and_then(|v| v.get("height").and_then(|h| h.as_f64()));
    Ok(InfoCorpo { cores, partes, animacoes, altura_m })
}

/// Cache das paletas já lidas (a interface pede todo quadro).
#[derive(Resource, Default)]
pub struct CacheCorpos(pub HashMap<String, Result<InfoCorpo, String>>);

impl CacheCorpos {
    pub fn info(&mut self, arquivo: &str) -> &Result<InfoCorpo, String> {
        self.0.entry(arquivo.to_string()).or_insert_with(|| info_do_corpo(arquivo))
    }
}


#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn graus_ida_e_volta() {
        for g in [[0.0, 0.0, -75.0], [-88.0, 0.0, 0.0], [12.0, -40.0, 70.0]] {
            let v = graus_quat(quat_graus(g));
            let q1 = quat_graus(g);
            let q2 = quat_graus(v);
            assert!(q1.angle_between(q2) < 1e-3, "{g:?} -> {v:?}");
        }
    }

    #[test]
    fn ik_alcanca_ponto_possivel() {
        let a = Vec3::new(0.2, 1.34, 0.0);
        let b = Vec3::new(0.47, 1.34, 0.0);
        let c = Vec3::new(0.69, 1.34, 0.0);
        let alvo = Vec3::new(0.35, 1.0, 0.25);
        let (nb, nc, ok) = ik_dois_ossos(a, b, c, alvo, Vec3::new(0.3, -1.0, -0.5));
        assert!(ok);
        assert!((nc - alvo).length() < 1e-3);
        assert!(((nb - a).length() - (b - a).length()).abs() < 1e-4);
        assert!(((nc - nb).length() - (c - b).length()).abs() < 1e-3);
    }

    #[test]
    fn ik_longe_estica_na_direcao() {
        let a = Vec3::ZERO;
        let (_, nc, ok) = ik_dois_ossos(a, Vec3::X * 0.3, Vec3::X * 0.6, Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Y);
        assert!(!ok);
        assert!(nc.z > 0.59 && nc.x.abs() < 1e-3);
    }
}


