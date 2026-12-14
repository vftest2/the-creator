//! Pintura automática dos modelos: dá cara de "pintado à mão" aos modelos de cor chapada (Polyfork e outros que
//! guardam a cor nos vértices), sem refazer nenhum.
//!
//! - Quinas claras: onde a forma faz uma quina para fora, a cor clareia e esquenta (como borda de tábua gasta).
//! - Cantos escuros: onde a forma faz um canto para dentro (fresta, encontro de peças), a cor escurece e esfria.
//! - Degradê: a parte de cima de cada modelo mais clara que a de baixo.
//! - Manchas: variação suave de claro e de tom, para não parecer plástico.
//!
//! É calculado uma vez por malha (as cópias de um modelo dividem a mesma malha) e gravado na cor dos vértices.
//! O terreno fica de fora (ele já tem a pintura dele). Fica guardado na cena em `mundo.extra["pintura"]`;
//! sem a chave, a pintura fica desligada e as cores voltam às originais. Vale na janela, na foto e no vídeo
//! gravado pelo Criador; o Blender ainda não usa.

use std::collections::{HashMap, HashSet};

use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{json, Map, Value};

use crate::cena::Cena;
use crate::estado::{Doc, Registro};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pintura {
    pub ligada: bool,
    /// Quinas para fora mais claras, 0 a 1.
    pub quinas: f32,
    /// Cantos para dentro mais escuros, 0 a 1.
    pub cantos: f32,
    /// Topo mais claro que a base, 0 a 1.
    pub degrade: f32,
    /// Manchas suaves de claro e de tom, 0 a 1.
    pub manchas: f32,
}

impl Default for Pintura {
    fn default() -> Self {
        Pintura { ligada: false, quinas: 0.7, cantos: 0.6, degrade: 0.5, manchas: 0.5 }
    }
}

impl Pintura {
    fn limpo(mut self) -> Self {
        self.quinas = self.quinas.clamp(0.0, 1.0);
        self.cantos = self.cantos.clamp(0.0, 1.0);
        self.degrade = self.degrade.clamp(0.0, 1.0);
        self.manchas = self.manchas.clamp(0.0, 1.0);
        self
    }
    pub fn json(&self) -> Value {
        let r = |v: f32| (v as f64 * 100.0).round() / 100.0;
        json!({"ligada": self.ligada, "quinas": r(self.quinas), "cantos": r(self.cantos), "degrade": r(self.degrade), "manchas": r(self.manchas)})
    }
}

pub fn da_cena(cena: &Cena) -> Pintura {
    let mut p = Pintura::default();
    if let Some(g) = cena.mundo.extra.get("pintura").and_then(|v| v.as_object()) {
        p.ligada = g.get("ligada").and_then(|v| v.as_bool()).unwrap_or(true);
        let num = |k: &str| g.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
        if let Some(v) = num("quinas") { p.quinas = v }
        if let Some(v) = num("cantos") { p.cantos = v }
        if let Some(v) = num("degrade") { p.degrade = v }
        if let Some(v) = num("manchas") { p.manchas = v }
    }
    p.limpo()
}

/// Desligada = tira a chave. Ligada guarda só o que é diferente do padrão.
pub fn guardar(cena: &mut Cena, p: Pintura) {
    let p = p.limpo();
    if !p.ligada {
        cena.mundo.extra.remove("pintura");
        return;
    }
    let d = Pintura::default();
    let r = |v: f32| json!((v as f64 * 100.0).round() / 100.0);
    let mut m = Map::new();
    m.insert("ligada".into(), json!(true));
    if (p.quinas - d.quinas).abs() > 1e-3 { m.insert("quinas".into(), r(p.quinas)); }
    if (p.cantos - d.cantos).abs() > 1e-3 { m.insert("cantos".into(), r(p.cantos)); }
    if (p.degrade - d.degrade).abs() > 1e-3 { m.insert("degrade".into(), r(p.degrade)); }
    if (p.manchas - d.manchas).abs() > 1e-3 { m.insert("manchas".into(), r(p.manchas)); }
    cena.mundo.extra.insert("pintura".into(), Value::Object(m));
}

// ================================================================ o cálculo

/// O que a forma de cada vértice pede: quanto é quina (para fora), quanto é canto (para dentro), a altura no
/// modelo (0 embaixo, 1 em cima) e a mancha (-1 a 1). Não depende dos ajustes: é calculado uma vez por malha.
#[derive(Clone)]
struct Forma {
    quina: Vec<f32>,
    canto: Vec<f32>,
    altura: Vec<f32>,
    mancha: Vec<f32>,
}

fn suave(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sorteio3(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// Ruído suave em 3D, -1 a 1.
fn ruido(p: [f32; 3]) -> f32 {
    let (fx, fy, fz) = (p[0].floor(), p[1].floor(), p[2].floor());
    let (ix, iy, iz) = (fx as i32, fy as i32, fz as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty, tz) = (s(p[0] - fx), s(p[1] - fy), s(p[2] - fz));
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let c = |dx: i32, dy: i32, dz: i32| sorteio3(ix + dx, iy + dy, iz + dz);
    let x00 = l(c(0, 0, 0), c(1, 0, 0), tx);
    let x10 = l(c(0, 1, 0), c(1, 1, 0), tx);
    let x01 = l(c(0, 0, 1), c(1, 0, 1), tx);
    let x11 = l(c(0, 1, 1), c(1, 1, 1), tx);
    l(l(x00, x10, ty), l(x01, x11, ty), tz) * 2.0 - 1.0
}

fn forma(pos: &[[f32; 3]], nor: &[[f32; 3]], tri: &[u32]) -> Forma {
    let n = pos.len();
    let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in pos {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    let tam = ((mx[0] - mn[0]).powi(2) + (mx[1] - mn[1]).powi(2) + (mx[2] - mn[2]).powi(2)).sqrt().max(1e-6);
    // junta os vértices do mesmo lugar (o low poly repete o ponto em cada face, com a normal da face)
    let eps = tam * 1e-4;
    let mut lugar: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut de: Vec<u32> = Vec::with_capacity(n);
    let mut pontos: Vec<[f32; 3]> = vec![];
    for p in pos {
        let chave = ((p[0] / eps).round() as i64, (p[1] / eps).round() as i64, (p[2] / eps).round() as i64);
        let id = *lugar.entry(chave).or_insert_with(|| {
            pontos.push(*p);
            pontos.len() as u32 - 1
        });
        de.push(id);
    }
    let m = pontos.len();
    // normal média de cada ponto e os vizinhos dele (pelas arestas dos triângulos)
    let mut media = vec![[0.0f32; 3]; m];
    for (i, nn) in nor.iter().enumerate() {
        let a = &mut media[de[i] as usize];
        a[0] += nn[0];
        a[1] += nn[1];
        a[2] += nn[2];
    }
    for a in &mut media {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-9);
        *a = [a[0] / l, a[1] / l, a[2] / l];
    }
    let mut vizinhos: Vec<HashSet<u32>> = vec![HashSet::new(); m];
    for t in tri.chunks_exact(3) {
        let (a, b, c) = (de[t[0] as usize], de[t[1] as usize], de[t[2] as usize]);
        for (x, y) in [(a, b), (b, c), (c, a)] {
            if x != y {
                vizinhos[x as usize].insert(y);
                vizinhos[y as usize].insert(x);
            }
        }
    }
    // curvatura: os vizinhos ficam abaixo do plano do ponto (quina, para fora) ou acima (canto, para dentro)
    let mut curva = vec![0.0f32; m];
    for i in 0..m {
        if vizinhos[i].is_empty() {
            continue;
        }
        let (p, nn) = (pontos[i], media[i]);
        let mut soma = 0.0;
        for &j in &vizinhos[i] {
            let q = pontos[j as usize];
            let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
            soma += (d[0] * nn[0] + d[1] * nn[1] + d[2] * nn[2]) / l;
        }
        curva[i] = soma / vizinhos[i].len() as f32;
    }
    let alto = (mx[1] - mn[1]).max(1e-6);
    let escala = 1.0 / (tam * 0.3);
    let mut f = Forma { quina: vec![0.0; n], canto: vec![0.0; n], altura: vec![0.0; n], mancha: vec![0.0; n] };
    for i in 0..n {
        let c = curva[de[i] as usize];
        f.quina[i] = suave(0.04, 0.35, -c);
        f.canto[i] = suave(0.04, 0.35, c);
        f.altura[i] = (pos[i][1] - mn[1]) / alto;
        let p = pos[i];
        f.mancha[i] = ruido([p[0] * escala, p[1] * escala + 17.0, p[2] * escala - 5.0]);
    }
    f
}

fn pintar(orig: &[[f32; 4]], f: &Forma, a: &Pintura) -> Vec<[f32; 4]> {
    orig.iter()
        .enumerate()
        .map(|(i, c)| {
            // trabalha na cor como o olho vê (sRGB aproximado) e volta para linear
            let mut s = [c[0].max(0.0).powf(1.0 / 2.2), c[1].max(0.0).powf(1.0 / 2.2), c[2].max(0.0).powf(1.0 / 2.2)];
            let h = f.quina[i] * a.quinas;
            let d = f.canto[i] * a.cantos;
            // quina: clareia sem lavar a cor (multiplica, não mistura com branco) e esquenta um tiquinho
            let quente = [0.07f32, 0.05, 0.0];
            for k in 0..3 {
                s[k] = s[k] * (1.0 + 0.4 * h) + quente[k] * h;
            }
            // canto: escurece e esfria um pouco (sombra pintada)
            let frio = [0.9f32, 0.9, 1.06];
            for k in 0..3 {
                s[k] *= 1.0 - 0.45 * d;
                s[k] *= 1.0 + (frio[k] - 1.0) * d;
            }
            // degradê de baixo para cima
            let g = 1.0 + a.degrade * (f.altura[i] - 0.5) * 0.36;
            // manchas: claro e tom (mais quente ou mais frio)
            let m = f.mancha[i] * a.manchas;
            let tom = [1.0 + 0.05 * m, 1.0, 1.0 - 0.05 * m];
            for k in 0..3 {
                s[k] *= g * (1.0 + 0.1 * m) * tom[k];
            }
            [s[0].clamp(0.0, 1.0).powf(2.2), s[1].clamp(0.0, 1.0).powf(2.2), s[2].clamp(0.0, 1.0).powf(2.2), c[3]]
        })
        .collect()
}

/// Lê o que a pintura precisa de uma malha (só triângulos com cor nos vértices).
fn ler(m: &Mesh) -> Option<(Vec<[f32; 4]>, Forma)> {
    if m.primitive_topology() != PrimitiveTopology::TriangleList {
        return None;
    }
    let cor = match m.attribute(Mesh::ATTRIBUTE_COLOR)? {
        VertexAttributeValues::Float32x4(c) => c.clone(),
        _ => return None,
    };
    let pos = match m.attribute(Mesh::ATTRIBUTE_POSITION)? {
        VertexAttributeValues::Float32x3(p) => p.clone(),
        _ => return None,
    };
    let nor = match m.attribute(Mesh::ATTRIBUTE_NORMAL)? {
        VertexAttributeValues::Float32x3(n) => n.clone(),
        _ => return None,
    };
    if cor.len() != pos.len() || nor.len() != pos.len() || pos.len() < 3 {
        return None;
    }
    let tri: Vec<u32> = match m.indices() {
        Some(Indices::U16(i)) => i.iter().map(|&v| v as u32).collect(),
        Some(Indices::U32(i)) => i.clone(),
        None => (0..pos.len() as u32).collect(),
    };
    Some((cor.clone(), forma(&pos, &nor, &tri)))
}

// ================================================================ na janela

/// As malhas que a pintura conhece: a cor original e a forma de cada uma.
#[derive(Resource, Default)]
pub struct Pintadas {
    malhas: HashMap<AssetId<Mesh>, (Vec<[f32; 4]>, Forma)>,
    /// Malhas que ficam de fora (terreno, sem cor nos vértices).
    fora: HashSet<AssetId<Mesh>>,
    ajuste: Option<Pintura>,
    /// Muda quando a pintura reescreve malhas que já existiam (a neve relê a cor de base delas).
    pub revisao: u64,
}

impl Pintadas {
    /// A cor original de uma malha (antes da pintura), se a pintura mexeu nela.
    pub fn original(&self, id: AssetId<Mesh>) -> Option<&Vec<[f32; 4]>> {
        self.malhas.get(&id).map(|t| &t.0)
    }
}

/// Pinta as malhas novas das peças e repinta tudo quando o ajuste muda. Roda antes da neve.
pub fn pintar_malhas(
    doc: Res<Doc>,
    mut est: ResMut<Pintadas>,
    mut malhas: ResMut<Assets<Mesh>>,
    todas: Query<(Entity, &Mesh3d)>,
    novas: Query<(Entity, &Mesh3d), Added<Mesh3d>>,
    pais: Query<&ChildOf>,
    ids: Query<&crate::mundo::PecaId>,
) {
    let a = da_cena(&doc.cena);
    let quero = a.ligada.then_some(a);
    let mudou = quero != est.ajuste;
    if quero.is_none() && !mudou {
        return;
    }
    // as malhas das peças que ainda não vimos (o terreno fica de fora)
    let mut achadas: Vec<AssetId<Mesh>> = vec![];
    let fonte: Vec<(Entity, AssetId<Mesh>)> = if mudou { todas.iter().map(|(e, m)| (e, m.0.id())).collect() } else { novas.iter().map(|(e, m)| (e, m.0.id())).collect() };
    for (e, id) in fonte {
        if est.malhas.contains_key(&id) || est.fora.contains(&id) || achadas.contains(&id) {
            continue;
        }
        let Some((_, peca)) = crate::mundo::raiz_da_peca(e, &pais, &ids) else { continue };
        if doc.cena.peca(&peca).is_none_or(crate::cenarios::eh_terreno) {
            est.fora.insert(id);
            continue;
        }
        achadas.push(id);
    }
    for id in &achadas {
        match malhas.get(*id).and_then(ler) {
            Some(t) => {
                est.malhas.insert(*id, t);
            }
            None => {
                est.fora.insert(*id);
            }
        }
    }
    let quais: Vec<AssetId<Mesh>> = if mudou { est.malhas.keys().copied().collect() } else { achadas };
    for id in &quais {
        let Some((orig, f)) = est.malhas.get(id) else { continue };
        let cores = match &quero {
            Some(a) => pintar(orig, f, a),
            None => orig.clone(),
        };
        if let Some(mut m) = malhas.get_mut(*id) {
            if m.attribute(Mesh::ATTRIBUTE_COLOR).is_some_and(|c| c.len() == cores.len()) {
                m.insert_attribute(Mesh::ATTRIBUTE_COLOR, cores);
            }
        }
    }
    if mudou {
        est.ajuste = quero;
        est.revisao = est.revisao.wrapping_add(1);
    }
}

// ================================================================ faixa de cima

pub fn faixa(ui: &mut egui::Ui, doc: &mut Doc) {
    use crate::inicio::{botao, grupo, icone};
    let atual = da_cena(&doc.cena);
    let mut p = atual;
    grupo(ui, "Pintura", |ui| {
        if botao(ui, icone::PAINT_ROLLER, "Pintado", "pintura automática nos modelos: quinas claras, cantos escuros, topo mais claro e manchas suaves (cara de pintado à mão)", atual.ligada).clicked() {
            p.ligada = !p.ligada;
        }
        if atual.ligada {
            ui.vertical(|ui| {
                ui.add_space(4.0);
                let mut arrasto = |ui: &mut egui::Ui, nome: &str, v: &mut f32, dica: &str| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(nome).size(10.5).weak());
                        let r = ui.add(egui::DragValue::new(v).range(0.0..=1.0).speed(0.01).fixed_decimals(2)).on_hover_text(dica);
                        if r.drag_started() {
                            doc.marcar_desfazer();
                        }
                    });
                };
                arrasto(ui, "quinas", &mut p.quinas, "quinas para fora mais claras");
                arrasto(ui, "cantos", &mut p.cantos, "cantos e frestas mais escuros");
                arrasto(ui, "degradê", &mut p.degrade, "topo de cada modelo mais claro que a base");
                arrasto(ui, "manchas", &mut p.manchas, "manchas suaves de claro e de tom");
            });
        }
    });
    if p != atual {
        if p.ligada != atual.ligada {
            doc.editar(|c| guardar(c, p));
        } else {
            doc.mexer(|c| guardar(c, p));
        }
    }
}

// ================================================================ IA

pub fn ferramentas() -> Value {
    json!([
        {"name":"pintura","description":"Pintura automática nos modelos desta cena: cara de pintado à mão nos modelos de cor chapada (Polyfork e outros com cor nos vértices). Quinas para fora clareiam, cantos para dentro escurecem, o topo de cada modelo fica mais claro e há manchas suaves. O terreno fica de fora. Vale na janela, na foto e no vídeo do Criador; o Blender ainda não usa. Sem argumentos mostra o atual. Só muda o que vier. Confira com foto.",
         "inputSchema":{"type":"object","properties":{
            "ligada":{"type":"boolean"},
            "quinas":{"type":"number","description":"0 a 1 (padrão 0.7)"},
            "cantos":{"type":"number","description":"0 a 1 (padrão 0.6)"},
            "degrade":{"type":"number","description":"0 a 1 (padrão 0.5)"},
            "manchas":{"type":"number","description":"0 a 1 (padrão 0.5)"}}}},
    ])
}

pub fn executar(a: &Value, doc: &mut Doc, registro: &mut Registro) -> Result<Value, String> {
    let antes = da_cena(&doc.cena);
    let mut p = antes;
    let num = |k: &str| a.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let algum_numero = ["quinas", "cantos", "degrade", "manchas"].iter().any(|k| a.get(*k).is_some());
    if let Some(v) = a.get("ligada").and_then(|v| v.as_bool()) {
        p.ligada = v;
    } else if algum_numero {
        p.ligada = true;
    }
    if let Some(v) = num("quinas") { p.quinas = v }
    if let Some(v) = num("cantos") { p.cantos = v }
    if let Some(v) = num("degrade") { p.degrade = v }
    if let Some(v) = num("manchas") { p.manchas = v }
    let p = p.limpo();
    if p != antes {
        doc.editar(|c| guardar(c, p));
        registro.add(format!("IA mudou a pintura dos modelos: {}", if p.ligada { "ligada" } else { "desligada" }));
    }
    Ok(json!({"pintura": p.json(), "mudou": p != antes}))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Um cubo low poly (cada face com os seus vértices): as quinas clareiam, o centro das faces não.
    #[test]
    fn cubo_tem_quinas() {
        let mut pos = vec![];
        let mut nor = vec![];
        let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
        ];
        let mut tri = vec![];
        for (n, u, v) in faces {
            let b = pos.len() as u32;
            // centro da face + 4 cantos (leque), para ter um ponto plano no meio
            let ponto = |a: f32, c: f32| [n[0] + u[0] * a + v[0] * c, n[1] + u[1] * a + v[1] * c, n[2] + u[2] * a + v[2] * c];
            pos.push(ponto(0.0, 0.0));
            for (a, c) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                pos.push(ponto(a, c));
            }
            for _ in 0..5 {
                nor.push(n);
            }
            for k in 0..4u32 {
                tri.extend([b, b + 1 + k, b + 1 + (k + 1) % 4]);
            }
        }
        let f = forma(&pos, &nor, &tri);
        assert!(f.quina[1] > 0.9, "canto do cubo devia ser quina: {}", f.quina[1]);
        assert!(f.quina[0] < 0.05 && f.canto[0] < 0.05, "centro da face devia ser plano");
        let orig = vec![[0.2f32, 0.4, 0.1, 1.0]; pos.len()];
        let a = Pintura { ligada: true, ..Default::default() };
        let c = pintar(&orig, &f, &a);
        assert!(c[1][0] > c[0][0], "a quina devia ficar mais clara que o centro");
    }

    #[test]
    fn guarda_e_desliga() {
        let mut c = Cena::default();
        guardar(&mut c, Pintura { ligada: true, quinas: 0.9, ..Default::default() });
        assert_eq!(c.mundo.extra.get("pintura"), Some(&json!({"ligada": true, "quinas": 0.9})));
        assert!(da_cena(&c).ligada);
        guardar(&mut c, Pintura::default());
        assert!(c.mundo.extra.get("pintura").is_none());
    }
}
