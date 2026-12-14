//! Coisas pequenas no chão: capim, pedrinhas e folhas caídas, para o terreno não ficar liso.
//!
//! Não são peças: saem de sorteios presos ao lugar, em volta da câmera, então não pesam no arquivo nem na lista. Cada
//! coisa olha a cor do terreno onde cai: capim na grama (com a cor dela), pedrinhas na terra e na beira da rua, folhas
//! quase em todo lugar. Nada nasce embaixo de casa, calçada ou outra peça posta no terreno. O capim balança no vento.
//! Quantidades em `mundo.coisas_no_chao` {capim, pedras, folhas}, de 0 a 1; dentro das áreas desenhadas (`areas.rs`)
//! valem as quantidades delas, e pode haver uma plantação em fileiras.
//! A ponte do Blender (`montar_miudezas`) põe as mesmas coisas nos mesmos lugares.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task};
use serde_json::{json, Value};

use crate::areas::Area;
use crate::cena::{blender_para_bevy, giro_para_bevy, sorte, Cena};
use crate::config::Config;
use crate::estado::Doc;

/// Lado de um ladrilho (uma malha) e até onde eles aparecem em volta da câmera.
pub const LADRILHO: f32 = 6.0;
const RAIO: f32 = 42.0;
/// O mesmo para as plantações, que são altas e aparecem de mais longe.
pub const CAMPO: f32 = 12.0;
const RAIO_CAMPO: f32 = 130.0;
/// Lado da célula de cada coisa: no máximo uma por célula.
const CAPIM: f32 = 0.4;
const PEDRA: f32 = 0.75;
const FOLHA: f32 = 0.6;
const CORES_DE_FOLHA: [[f32; 3]; 4] = [[0.045, 0.10, 0.02], [0.17, 0.16, 0.03], [0.36, 0.19, 0.03], [0.14, 0.055, 0.015]];

/// O chão medido agora (o contorno das áreas acompanha o terreno por ele).
static CHAO: RwLock<Option<Arc<Superficie>>> = RwLock::new(None);

pub fn chao_medido() -> Option<Arc<Superficie>> {
    CHAO.read().ok().and_then(|c| c.clone())
}

/// Tudo o que devia estar no chão em volta da câmera já está? (a gravação espera)
pub static PRONTAS: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quanto {
    pub capim: f32,
    pub pedras: f32,
    pub folhas: f32,
}

impl Quanto {
    pub fn da_cena(cena: &Cena) -> Quanto {
        let v = cena.mundo.extra.get("coisas_no_chao");
        let n = |k: &str| v.and_then(|v| v.get(k)).and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        Quanto { capim: n("capim"), pedras: n("pedras"), folhas: n("folhas") }
    }

    pub fn json(self) -> Value {
        let r = |v: f32| (v as f64 * 100.0).round() / 100.0;
        json!({"capim": r(self.capim), "pedras": r(self.pedras), "folhas": r(self.folhas)})
    }

    pub fn por(self, cena: &mut Cena) {
        if self == Quanto::default() {
            cena.mundo.extra.remove("coisas_no_chao");
        } else {
            cena.mundo.extra.insert("coisas_no_chao".into(), self.json());
        }
    }
}

// ================================================================ o chão, para perguntar altura e cor

/// Triângulos do terreno e do que está em cima dele (eixos do Blender), separados por quadrados do chão.
#[derive(Default)]
pub struct Superficie {
    tris: Vec<([Vec3; 3], [f32; 3], bool)>,
    grade: HashMap<(i32, i32), Vec<u32>>,
}

const GRADE: f32 = 1.5;

impl Superficie {
    fn juntar(&mut self, t: [Vec3; 3], cor: [f32; 3], terreno: bool) {
        // de lado não dá para cair em cima
        if (t[1] - t[0]).cross(t[2] - t[0]).z.abs() < 1e-7 {
            return;
        }
        let (a, b) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
        let c = |v: f32| (v / GRADE).floor() as i32;
        if (c(b.x) - c(a.x)) as i64 * (c(b.y) - c(a.y)) as i64 > 40_000 {
            return;
        }
        let i = self.tris.len() as u32;
        self.tris.push((t, cor, terreno));
        for x in c(a.x)..=c(b.x) {
            for y in c(a.y)..=c(b.y) {
                self.grade.entry((x, y)).or_default().push(i);
            }
        }
    }

    /// Só a altura do terreno no ponto (mesmo com uma peça em cima).
    pub fn altura(&self, x: f32, y: f32) -> Option<f32> {
        self.achar(x, y).map(|c| c.0)
    }

    /// Altura, inclinação e cor do terreno no ponto. None: não há terreno, ou há uma peça em cima dele.
    pub fn em(&self, x: f32, y: f32) -> Option<(f32, Vec3, [f32; 3])> {
        let (z, i, topo) = self.achar(x, y)?;
        if topo > z + 0.05 {
            return None;
        }
        let (t, cor, _) = &self.tris[i as usize];
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Z);
        Some((z, if n.z < 0.0 { -n } else { n }, *cor))
    }

    /// (altura do terreno, triângulo dele, altura do que está mais alto)
    fn achar(&self, x: f32, y: f32) -> Option<(f32, u32, f32)> {
        let mut chao: Option<(f32, u32)> = None;
        let mut topo = f32::MIN;
        for &i in self.grade.get(&((x / GRADE).floor() as i32, (y / GRADE).floor() as i32))? {
            let ([a, b, c], _, terreno) = &self.tris[i as usize];
            let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
            let u = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
            let v = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
            if !(u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001) {
                continue;
            }
            let z = u * a.z + v * b.z + (1.0 - u - v) * c.z;
            topo = topo.max(z);
            if *terreno && chao.is_none_or(|q| z > q.0) {
                chao = Some((z, i));
            }
        }
        chao.map(|(z, i)| (z, i, topo))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Solo {
    Grama,
    Terra,
    Pedra,
    /// água, neve: não nasce nada
    Nada,
}

/// Que chão é este, pela cor (linear).
pub fn solo(c: [f32; 3]) -> Solo {
    let [r, g, b] = c;
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let cheia = (mx - mn) / mx.max(1e-4);
    if cheia < 0.25 {
        if mx > 0.5 { Solo::Nada } else { Solo::Pedra }
    } else if b >= g {
        Solo::Nada
    } else if g >= r {
        Solo::Grama
    } else {
        Solo::Terra
    }
}

/// O mato cresce em manchas: 0 (ralo) a 1 (cheio), mudando devagar pelo chão.
pub fn mancha(x: f32, y: f32) -> f32 {
    0.5 + 0.5 * (0.31 * x + 1.7 * (0.17 * y).sin()).sin() * (0.27 * y + 1.3 * (0.21 * x + 2.0).sin()).cos()
}

/// Quanto de cada coisa em cada lugar: as áreas desenhadas e, fora delas, o geral.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Regras {
    pub geral: Quanto,
    pub areas: Vec<Area>,
    /// a neve cobre o que é pequeno (1 = nada coberto)
    pub sobra: f32,
}

impl Regras {
    /// A área que manda neste ponto (a última desenhada que o contém).
    fn dona(&self, x: f32, y: f32) -> Option<usize> {
        self.areas.iter().rposition(|a| a.dentro(x, y))
    }

    /// (quantidades, altura do capim, está numa área)
    fn em(&self, x: f32, y: f32) -> (Quanto, f32, bool) {
        let (q, altura, area) = match self.dona(x, y).map(|i| &self.areas[i]) {
            Some(a) => (da_area(a), a.altura, true),
            None => (self.geral, 1.0, false),
        };
        (Quanto { capim: q.capim * self.sobra, pedras: q.pedras * self.sobra, folhas: q.folhas * self.sobra }, altura, area)
    }

    /// O maior valor que pode aparecer neste ladrilho.
    fn maximo(&self, menor: Vec2, maior: Vec2) -> Quanto {
        self.areas.iter().filter(|a| toca(a, menor, maior)).map(da_area).fold(self.geral, |q, a| Quanto { capim: q.capim.max(a.capim), pedras: q.pedras.max(a.pedras), folhas: q.folhas.max(a.folhas) })
    }

    fn vazia(&self) -> bool {
        self.geral == Quanto::default() && self.areas.iter().all(|a| a.capim + a.pedras + a.folhas <= 0.0)
    }

    fn com_plantas(&self) -> bool {
        self.areas.iter().any(|a| a.planta.is_some())
    }
}

/// As quantidades de uma área. Pedrinha é pequena: para cobrir o chão, 100 % numa área vale por quatro de fora dela.
fn da_area(a: &Area) -> Quanto {
    Quanto { capim: a.capim, pedras: a.pedras * 4.0, folhas: a.folhas * 1.5 }
}

fn toca(a: &Area, menor: Vec2, maior: Vec2) -> bool {
    let (p, q) = a.caixa();
    p.x < maior.x && q.x > menor.x && p.y < maior.y && q.y > menor.y
}

/// Pontos soltos de uma malha (eixos do Blender). `alto`: quanto o ponto está acima do pé (o vento dobra por isto).
#[derive(Default)]
pub struct Monte {
    pub pos: Vec<[f32; 3]>,
    pub nor: Vec<[f32; 3]>,
    pub cor: Vec<[f32; 3]>,
    pub alto: Vec<f32>,
    /// quanto o vento dobra este ponto (capim = 1)
    pub mole: Vec<f32>,
    /// quantos capins, pedras e folhas
    pub conta: [usize; 3],
}

impl Monte {
    fn tri(&mut self, p: [Vec3; 3], n: Option<Vec3>, cor: [[f32; 3]; 3], alto: [f32; 3]) {
        let n = n.unwrap_or_else(|| (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Z));
        for i in 0..3 {
            self.pos.push(p[i].to_array());
            self.nor.push(n.to_array());
            self.cor.push(cor[i]);
            self.alto.push(alto[i]);
            self.mole.push(1.0);
        }
    }
}

/// O que há num ladrilho (`lx`, `ly`: a conta dele no chão do Blender).
pub fn ladrilho(s: &Superficie, lx: i32, ly: i32, regras: &Regras) -> Monte {
    let mut m = Monte::default();
    let canto = Vec2::new(lx as f32, ly as f32) * LADRILHO;
    let q = regras.maximo(canto, canto + LADRILHO);
    let tau = std::f32::consts::TAU;
    // passa por todas as células de uma coisa: (sorteio, lugar, camada). Acima de 100 %, mais camadas por cima
    let celulas = |lado: f32, oque: &'static str, quanto: f32| {
        let n = (LADRILHO / lado).round() as i32;
        (0..quanto.ceil() as i32 * n * n).map(move |k| {
            let (camada, k) = (k / (n * n), k % (n * n));
            // a camada vem na frente: no fim do nome ela quase não muda o sorteio
            let nome = format!("{}{}:{}:{oque}", if camada > 0 { format!("{}camada", camada * 7919) } else { String::new() }, lx * n + k % n, ly * n + k / n);
            let r = move |k: &str| sorte(&format!("{k}{nome}"));
            let (x, y) = ((lx * n + k % n) as f32 * lado + r("x") * lado, (ly * n + k / n) as f32 * lado + r("y") * lado);
            (r, x, y, camada as f32)
        })
    };
    // perto de outro tipo de chão (a beira da rua, do caminho)
    let na_beira = |x: f32, y: f32, aqui: Solo| [(0.6, 0.0), (-0.6, 0.0), (0.0, 0.6), (0.0, -0.6)].iter().any(|d| s.em(x + d.0, y + d.1).is_some_and(|v| solo(v.2) != aqui && solo(v.2) != Solo::Nada));

    for (r, x, y, camada) in celulas(CAPIM, "capim", q.capim) {
        let (aqui, altura, area) = regras.em(x, y);
        let quanto = (aqui.capim - camada).min(1.0);
        if r("q") >= quanto {
            continue;
        }
        let Some((z, n, c)) = s.em(x, y) else { continue };
        // fora das áreas o mato cresce em manchas; numa área, cheio por igual
        let cheio = if area { 0.6 + 0.4 * mancha(x, y) } else { mancha(x, y) };
        let chance = match solo(c) {
            Solo::Grama | Solo::Terra if area => 0.95,
            Solo::Grama => 0.25 + 0.75 * cheio,
            Solo::Terra => 0.10,
            _ => 0.0,
        };
        if r("q") >= quanto * chance || n.z < 0.6 {
            continue;
        }
        m.conta[0] += 1;
        // a cor do próprio chão, mais escura no pé e puxando para o verde cheio (ou para o seco) na ponta
        let (seco, claro) = (r("s") * r("s") * 0.7, 0.75 + 0.4 * r("c"));
        let pe = [c[0] * 0.42, c[1] * 0.55, c[2] * 0.5];
        let ponta = [c[0] * (0.72 + seco) * claro, c[1] * (1.02 + 0.2 * seco) * claro, c[2] * 0.85 * claro];
        let altura = (0.12 + 0.20 * r("a")) * (0.6 + 0.7 * cheio) * altura;
        let fios = 5 + (r("n") * 4.0) as usize;
        for i in 0..fios {
            let ang = (i as f32 / fios as f32 + r("g")) * tau;
            let f = sorte(&format!("{i}{}", (r("f") * 1e6) as i32));
            let (dx, dy) = (ang.cos(), ang.sin());
            let h = altura * (0.65 + 0.6 * f);
            let (longe, abre, larg) = (0.015 + 0.05 * f, h * (0.2 + 0.45 * f), 0.013 + 0.012 * f);
            let b = Vec3::new(x + dx * longe, y + dy * longe, z - 0.01);
            let lado = Vec3::new(-dy, dx, 0.0) * larg;
            m.tri([b - lado, b + lado, b + Vec3::new(dx * abre, dy * abre, h)], Some(n), [pe, pe, ponta], [0.0, 0.0, h]);
        }
    }

    for (r, x, y, camada) in celulas(PEDRA, "pedra", q.pedras) {
        let (aqui, _, area) = regras.em(x, y);
        let quanto = (aqui.pedras - camada).min(1.0);
        if r("q") >= quanto {
            continue;
        }
        let Some((z, n, c)) = s.em(x, y) else { continue };
        let tipo = solo(c);
        let beira = na_beira(x, y, tipo);
        let chance = match tipo {
            Solo::Nada => 0.0,
            _ if area => 0.9,
            _ if beira => 1.0,
            Solo::Grama => 0.2,
            Solo::Terra => 0.7,
            Solo::Pedra => 0.04,
        };
        if r("q") >= quanto * chance || n.z < 0.6 {
            continue;
        }
        m.conta[1] += 1;
        let t = r("t");
        // quase todas pequenas, uma ou outra maior; no asfalto, só cascalho
        let tam = if tipo == Solo::Pedra { 0.02 + 0.03 * t } else { 0.03 + 0.11 * t * t * if beira { 1.0 } else { t } };
        let claro = 0.55 + 0.6 * r("c");
        let cor = [0.24, 0.22, 0.19].map(|v: f32| v * claro);
        let cor = [0, 1, 2].map(|i| cor[i] * 0.75 + c[i] * 0.25);
        let gira = r("g") * tau;
        let alto = tam * (0.5 + 0.4 * r("h"));
        let base = Vec3::new(x, y, z);
        let anel = |k: f32, zz: f32| -> [Vec3; 5] {
            [0, 1, 2, 3, 4].map(|i: i32| {
                let a = gira + i as f32 * tau / 5.0;
                let raio = tam * k * (0.75 + 0.5 * sorte(&format!("{i}{}", (t * 1e6) as i32)));
                base + Vec3::new(a.cos() * raio, a.sin() * raio, zz)
            })
        };
        let (em_baixo, em_cima) = (anel(1.0, -0.01), anel(0.8, alto * 0.65));
        let topo = base + Vec3::new(gira.cos() * tam * 0.15, gira.sin() * tam * 0.15, alto);
        for i in 0..5 {
            let j = (i + 1) % 5;
            for p in [[em_baixo[i], em_baixo[j], em_cima[j]], [em_baixo[i], em_cima[j], em_cima[i]], [em_cima[i], em_cima[j], topo]] {
                m.tri(p, None, [cor; 3], [0.0; 3]);
            }
        }
    }

    for (r, x, y, camada) in celulas(FOLHA, "caida", q.folhas) {
        let (aqui, _, area) = regras.em(x, y);
        let quanto = (aqui.folhas - camada).min(1.0);
        if r("q") >= quanto {
            continue;
        }
        let Some((z, n, c)) = s.em(x, y) else { continue };
        let tipo = solo(c);
        let chance = match tipo {
            Solo::Nada => 0.0,
            _ if area => 0.9,
            _ if na_beira(x, y, tipo) => 0.75,
            Solo::Pedra => 0.10,
            _ => 0.2 + 0.5 * mancha(y + 40.0, x),
        };
        if r("q") >= quanto * chance || n.z < 0.6 {
            continue;
        }
        m.conta[2] += 1;
        let tam = 0.055 + 0.045 * r("t");
        let a = r("g") * tau;
        let claro = 0.65 + 0.5 * r("c");
        let cor = CORES_DE_FOLHA[(r("k") * 4.0) as usize % 4].map(|v| v * claro);
        let escura = cor.map(|v| v * 0.8);
        // deitada no chão (acompanha a ladeira), com as beiradas levantadas
        let em = |comprido: f32, largo: f32, sobe: f32| {
            let (dx, dy) = (a.cos() * comprido - a.sin() * largo, a.sin() * comprido + a.cos() * largo);
            Vec3::new(x + dx, y + dy, z - (n.x * dx + n.y * dy) / n.z + sobe)
        };
        let curva = tam * (0.1 + 0.5 * r("v"));
        let (p0, p1) = (em(-tam, 0.0, 0.008), em(tam, 0.0, 0.008 + curva * 0.5));
        m.tri([p0, em(0.0, -tam * 0.45, 0.01 + curva * 0.6), p1], Some(n), [cor; 3], [0.0; 3]);
        m.tri([p0, p1, em(0.0, tam * 0.45, 0.01 + curva * 0.4)], Some(n), [escura; 3], [0.0; 3]);
    }
    m
}

/// As plantações num ladrilho grande. `longe`: com poucos triângulos.
pub fn plantacao(s: &Superficie, lx: i32, ly: i32, regras: &Regras, longe: bool) -> Monte {
    let mut m = Monte::default();
    let menor = Vec2::new(lx as f32, ly as f32) * CAMPO;
    let maior = menor + CAMPO;
    for (k, area) in regras.areas.iter().enumerate().filter(|(_, a)| toca(a, menor, maior)) {
        let Some((tipo, p)) = area.planta.as_ref().and_then(|t| crate::areas::plantas().get_key_value(t)) else { continue };
        // u: ao longo da fileira, v: de uma fileira para a outra. A conta é a do chão inteiro, não a do ladrilho
        let (sen, cos) = area.fileiras.to_radians().sin_cos();
        let cantos = [(menor.x, menor.y), (maior.x, menor.y), (maior.x, maior.y), (menor.x, maior.y)].map(|(x, y)| Vec2::new(x * cos + y * sen, y * cos - x * sen));
        let (a, b) = cantos.iter().fold((cantos[0], cantos[0]), |(a, b), c| (a.min(*c), b.max(*c)));
        let faixa = |a: f32, b: f32, l: f32| ((a / l).floor() as i32 - 1)..=((b / l).floor() as i32 + 1);
        let finas = p.fileira < 0.5; // trigo e flores: de longe, um pé sim, outro não
        for j in faixa(a.y, b.y, p.fileira) {
            for i in faixa(a.x, b.x, p.pe) {
                if longe && finas && (i + j) % 2 != 0 {
                    continue;
                }
                let nome = format!("{i}:{j}:{tipo}");
                let r = |k: &str| sorte(&format!("{k}{nome}"));
                let u = (i as f32 + 0.5 + (r("x") - 0.5) * p.solto) * p.pe;
                let v = (j as f32 + 0.5 + (r("y") - 0.5) * p.solto) * p.fileira;
                let (x, y) = (u * cos - v * sen, u * sen + v * cos);
                if x < menor.x || y < menor.y || x >= maior.x || y >= maior.y || r("q") >= area.cheio || regras.dona(x, y) != Some(k) {
                    continue;
                }
                let Some((z, n, c)) = s.em(x, y) else { continue };
                if !matches!(solo(c), Solo::Grama | Solo::Terra) || n.z < 0.6 {
                    continue;
                }
                m.conta[0] += 1;
                let gira = if p.vira >= 1.0 { r("g") * std::f32::consts::TAU } else { area.fileiras.to_radians() + (r("g") - 0.5) * p.vira * std::f32::consts::TAU };
                let escala = area.altura_planta * (0.85 + 0.3 * r("a"));
                let claro = 0.8 + 0.35 * r("c");
                let (sg, cg) = gira.sin_cos();
                for t in &(if longe { &p.de_longe } else { &p.de_perto })[(r("v") * 6.0) as usize % 6] {
                    let cor = p.cores[t[9] as usize].map(|v| v * claro);
                    for q in [0, 3, 6] {
                        let (px, py, pz) = (t[q] as f32 * 0.001 * escala, t[q + 1] as f32 * 0.001 * escala, t[q + 2] as f32 * 0.001 * escala);
                        let (dx, dy) = (px * cg - py * sg, px * sg + py * cg);
                        m.pos.push([x + dx, y + dy, z - 0.02 + pz]);
                        // a luz bate na planta como num tufo redondo (folha por folha, ela ficaria toda manchada)
                        m.nor.push(Vec3::new(dx * 0.9 / escala, dy * 0.9 / escala, 0.8).normalize().to_array());
                        m.cor.push(cor);
                        m.alto.push(pz.max(0.0));
                        m.mole.push(p.mole * (pz / (p.altura * escala)).clamp(0.0, 1.0));
                    }
                }
            }
        }
    }
    m
}

// ================================================================ na janela

/// As peças que fazem o chão: (arquivo, lugar, é terreno).
type Pecas = Vec<(String, Mat4, bool)>;

fn pecas_do_chao(cena: &Cena) -> Pecas {
    let andam: std::collections::HashSet<&str> = cena.planos.iter().flat_map(|p| p.acoes.iter()).filter(|a| a.trilha.len() >= 2).map(|a| a.peca.as_str()).collect();
    cena.mundo
        .pecas
        .iter()
        .filter(|p| !p.oculta() && p.ficha.is_none() && !andam.contains(p.id.as_str()))
        .filter_map(|p| {
            let terreno = crate::cenarios::eh_terreno(p);
            (terreno || crate::vento::flexibilidade(&p.modelo, &p.nome).is_none())
                // terreno esculpido: o arquivo -esculpido tem sempre o mesmo nome; a grade de alturas vai junto
                // na chave ("arquivo|grade") para o chão ser medido de novo quando o pincel mudar
                .then(|| (match p.extra.get("terreno").and_then(|v| v.get("alturas")).and_then(|v| v.as_str()) {
                    Some(g) => format!("{}|{g}", p.arquivo),
                    None => p.arquivo.clone(),
                }, Transform { translation: blender_para_bevy(p.pos), rotation: giro_para_bevy(p.giro), scale: cena.escala_vec(p) }.to_matrix(), terreno))
        })
        .collect()
}

fn fazer_superficie(pecas: Pecas) -> Superficie {
    let mut s = Superficie::default();
    let mut lidos: HashMap<String, Vec<([Vec3; 3], [[f32; 3]; 3])>> = HashMap::new();
    for (arquivo, m, terreno) in &pecas {
        // gente (modelo com esqueleto) não conta como chão
        let tris = lidos.entry(arquivo.clone()).or_insert_with(|| crate::lanternas::triangulos(arquivo.split('|').next().unwrap_or(arquivo), !terreno));
        for (t, c) in tris.iter() {
            let q = t.map(|v| {
                let v = m.transform_point3(v);
                Vec3::new(v.x, -v.z, v.y)
            });
            s.juntar(q, [0, 1, 2].map(|i| (c[0][i] + c[1][i] + c[2][i]) / 3.0), *terreno);
        }
    }
    s
}

#[derive(Default)]
pub struct Estado {
    revisao: u64,
    pecas: Pecas,
    mudou_em: f32,
    fazendo: Option<Task<Superficie>>,
    chao: Option<Arc<Superficie>>,
    regras: Regras,
    /// aumenta quando algo muda: os ladrilhos velhos ficam na tela até o novo ficar pronto
    versao: u32,
    /// (conta x, y, é plantação) → (malha, versão, de longe)
    postos: HashMap<(i32, i32, bool), (Option<Entity>, u32, bool)>,
    material: Option<Handle<crate::vento::MaterialComVento>>,
}

#[allow(clippy::too_many_arguments)]
pub fn espalhar(
    mut commands: Commands,
    doc: Res<Doc>,
    config: Res<Config>,
    relogio: Res<Time>,
    tempo: Res<crate::direcao::Tempo>,
    mut e: Local<Estado>,
    camera: Query<&Transform, With<crate::construir::CameraPrincipal>>,
    mut malhas: ResMut<Assets<Mesh>>,
    mut ventos: ResMut<Assets<crate::vento::MaterialComVento>>,
) {
    let e = &mut *e;
    let clima = crate::clima::da_cena(&doc.cena, &config);
    if e.revisao != doc.revisao || e.regras.sobra != 1.0 - clima.neve_chao.clamp(0.0, 1.0) {
        let novas = Regras { geral: Quanto::da_cena(&doc.cena), areas: crate::areas::da_cena(&doc.cena), sobra: 1.0 - clima.neve_chao.clamp(0.0, 1.0) };
        if novas != e.regras {
            e.regras = novas;
            e.versao += 1;
        }
    }
    let na_tela = crate::areas::NA_TELA.load(Ordering::Relaxed);
    if e.regras.vazia() && !e.regras.com_plantas() && !na_tela {
        for x in e.postos.drain().filter_map(|x| x.1 .0) {
            commands.entity(x).despawn();
        }
        if e.chao.is_some() || e.fazendo.is_some() {
            *e = Estado { material: e.material.take(), regras: std::mem::take(&mut e.regras), revisao: doc.revisao, versao: e.versao, ..default() };
            if let Ok(mut c) = CHAO.write() {
                *c = None;
            }
        }
        e.revisao = doc.revisao;
        PRONTAS.store(true, Ordering::Relaxed);
        return;
    }
    // o terreno ou as peças mudaram: refaz o chão em segundo plano, quando param de mexer
    if e.revisao != doc.revisao || e.chao.is_none() && e.fazendo.is_none() {
        e.revisao = doc.revisao;
        let novas = pecas_do_chao(&doc.cena);
        if novas != e.pecas {
            e.pecas = novas;
            e.mudou_em = relogio.elapsed_secs().max(0.001);
        }
    }
    if e.mudou_em > 0.0 && (e.chao.is_none() || relogio.elapsed_secs() > e.mudou_em + 0.6) {
        e.mudou_em = 0.0;
        let pecas = e.pecas.clone();
        e.fazendo = Some(AsyncComputeTaskPool::get().spawn(async move { fazer_superficie(pecas) }));
    }
    if let Some(s) = e.fazendo.as_mut().and_then(|t| block_on(future::poll_once(t))) {
        e.fazendo = None;
        e.chao = Some(Arc::new(s));
        e.versao += 1;
        if let Ok(mut c) = CHAO.write() {
            *c = e.chao.clone();
        }
    }
    let Some(cam) = camera.iter().next() else { return };
    let Some(chao) = e.chao.clone() else {
        PRONTAS.store(false, Ordering::Relaxed);
        return;
    };
    let material = e
        .material
        .get_or_insert_with(|| {
            ventos.add(crate::vento::MaterialComVento {
                base: StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.9, reflectance: 0.2, cull_mode: None, ..default() },
                extension: crate::vento::VentoMaterial { vento: crate::vento::VentoUniforme { capim: 1.0, ..default() } },
            })
        })
        .clone();
    // o vento de agora
    let (rumo, t) = (crate::clima::rumo_do_vento(&clima), if tempo.plano.is_some() { tempo.t + crate::vento::inicio_do_plano(&doc.cena, tempo.plano.as_deref()) } else { relogio.elapsed_secs() });
    let quer = crate::vento::VentoUniforme { tempo: if clima.vento > 0.0 { t } else { 0.0 }, forca: clima.vento, rumo_x: rumo[0], rumo_z: -rumo[1], capim: 1.0, ..default() };
    if ventos.get(&material).is_some_and(|m| m.extension.vento != quer) {
        if let Some(mut m) = ventos.get_mut(&material) {
            m.extension.vento = quer;
        }
    }
    // ladrilhos em volta da câmera, os mais perto primeiro; os que ficaram longe saem
    let aqui = Vec2::new(cam.translation.x, -cam.translation.z);
    let lado = |campo: bool| if campo { CAMPO } else { LADRILHO };
    let dist = |l: &(i32, i32, bool)| (Vec2::new(l.0 as f32 + 0.5, l.1 as f32 + 0.5) * lado(l.2)).distance(aqui);
    let raio = |campo: bool| if campo { RAIO_CAMPO } else { RAIO };
    e.postos.retain(|l, x| {
        let fica = dist(l) < raio(l.2) + 2.0 * lado(l.2);
        if let (false, Some(x)) = (fica, x.0) {
            commands.entity(x).despawn();
        }
        fica
    });
    // a plantação mais perto da câmera que `perto` tem todos os detalhes
    let detalhe = e.regras.areas.iter().filter_map(|a| crate::areas::plantas().get(a.planta.as_ref()?)).map(|p| p.perto).fold(0.0, f32::max);
    let mut faltam: Vec<(i32, i32, bool)> = vec![];
    for campo in [false, true] {
        let l = lado(campo);
        let n = (raio(campo) / l).ceil() as i32;
        let c = (aqui / l).floor().as_ivec2();
        let vazias = if campo { !e.regras.com_plantas() } else { e.regras.vazia() };
        for (i, j) in (-n..=n).flat_map(|i| (-n..=n).map(move |j| (c.x + i, c.y + j))) {
            let k = (i, j, campo);
            let d = dist(&k);
            let canto = Vec2::new(i as f32, j as f32) * l;
            // plantação só onde há área
            let nada = d >= raio(campo) || vazias || campo && !e.regras.areas.iter().any(|a| a.planta.is_some() && toca(a, canto, canto + l));
            match e.postos.get(&k) {
                Some(p) if p.1 == e.versao && (!campo || nada || p.2 == (d >= detalhe)) => {}
                None if nada => {}
                _ => faltam.push(k),
            }
        }
    }
    faltam.sort_by(|a, b| dist(a).total_cmp(&dist(b)));
    // os cliques e o "assentar no chão" passam direto (a malha para cliques não existe): senão a peça pousaria na folha do milho
    let sem_clique = bevy::picking::mesh_picking::ray_cast::SimplifiedMesh(Handle::default());
    let inicio = Instant::now();
    let mut feitos = 0;
    for l in &faltam {
        if inicio.elapsed().as_secs_f32() > 0.006 {
            break;
        }
        feitos += 1;
        let d = dist(l);
        let m = if l.2 { plantacao(&chao, l.0, l.1, &e.regras, d >= detalhe) } else { ladrilho(&chao, l.0, l.1, &e.regras) };
        let nova = (!m.pos.is_empty()).then(|| {
            let uv: Vec<[f32; 2]> = m.alto.iter().zip(&m.mole).map(|(h, q)| [*q, *h]).collect();
            let malha = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, m.pos.iter().map(|p| blender_para_bevy(*p).to_array()).collect::<Vec<_>>())
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, m.nor.iter().map(|p| blender_para_bevy(*p).to_array()).collect::<Vec<_>>())
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, m.cor.iter().map(|c| [c[0], c[1], c[2], 1.0]).collect::<Vec<[f32; 4]>>());
            let mut x = commands.spawn((Mesh3d(malhas.add(malha)), MeshMaterial3d(material.clone()), Transform::default(), sem_clique.clone(), Name::new("Coisas no chão")));
            // só a plantação de perto faz sombra
            if !l.2 || d >= detalhe {
                x.insert(NotShadowCaster);
            }
            x.id()
        });
        if let Some((Some(velha), _, _)) = e.postos.insert(*l, (nova, e.versao, d >= detalhe)) {
            commands.entity(velha).despawn();
        }
    }
    PRONTAS.store(feitos == faltam.len() && e.fazendo.is_none() && e.mudou_em == 0.0, Ordering::Relaxed);
}

// ================================================================ IA

pub fn ferramenta() -> Value {
    let n = |d: &str| json!({"type": "number", "description": d});
    json!({"name": "coisas_no_chao", "description": "Capim, pedrinhas e folhas caídas no terreno da cena, para o chão não ficar liso. Nascem sozinhos no lugar certo, pela cor do chão: capim na grama (em manchas, com a cor dela, balançando no vento do clima), pedrinhas na terra e na beira da rua, folhas quase em todo lugar; nada embaixo de casas e calçadas. Não são peças (não pesam no arquivo). Só aparecem em cima de TERRENO. Vão para o Blender iguais. Só os campos dados mudam; 0 tira. Bom começo: capim 0.6, pedras 0.5, folhas 0.4 (outono: folhas 1). Para quantidades diferentes em cada lugar, chão limpo, mato alto e plantações (milho, trigo, flores) use area_do_chao; para arbustos e pedras grandes, espalhar.",
        "inputSchema": {"type": "object", "properties": {"capim": n("0 a 1"), "pedras": n("0 a 1"), "folhas": n("0 a 1: caídas no chão (as que voam são clima 'folhas')")}}})
}

pub fn executar(a: &Value, doc: &mut Doc) -> Result<Value, String> {
    let mut q = Quanto::da_cena(&doc.cena);
    let n = |k: &str, antes: f32| a.get(k).and_then(|v| v.as_f64()).map(|v| (v as f32).clamp(0.0, 1.0)).unwrap_or(antes);
    q = Quanto { capim: n("capim", q.capim), pedras: n("pedras", q.pedras), folhas: n("folhas", q.folhas) };
    if q != Quanto::da_cena(&doc.cena) {
        doc.editar(|c| q.por(c));
    }
    let mut r = json!({"capim": q.capim, "pedras": q.pedras, "folhas": q.folhas});
    if !doc.cena.mundo.pecas.iter().any(crate::cenarios::eh_terreno) {
        r["aviso"] = json!("a cena não tem terreno: nada aparece até criar_terreno");
    }
    Ok(r)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Metade grama (x < 0), metade asfalto, com uma laje em cima de um pedaço da grama.
    fn chao() -> Superficie {
        let mut s = Superficie::default();
        let mut quadro = |x: (f32, f32), y: (f32, f32), z: f32, c: [f32; 3], t: bool| {
            let p = [Vec3::new(x.0, y.0, z), Vec3::new(x.1, y.0, z), Vec3::new(x.1, y.1, z), Vec3::new(x.0, y.1, z)];
            s.juntar([p[0], p[1], p[2]], c, t);
            s.juntar([p[0], p[2], p[3]], c, t);
        };
        quadro((-12.0, 0.0), (-12.0, 12.0), 1.0, [0.23, 0.34, 0.07], true);
        quadro((0.0, 12.0), (-12.0, 12.0), 1.0, [0.047, 0.048, 0.054], true);
        quadro((-6.0, -3.0), (0.0, 6.0), 1.3, [0.5, 0.5, 0.5], false);
        s
    }

    #[test]
    fn cada_coisa_no_chao_certo() {
        assert_eq!(solo([0.23, 0.34, 0.07]), Solo::Grama);
        assert_eq!(solo([0.047, 0.048, 0.054]), Solo::Pedra);
        assert_eq!(solo([0.25, 0.15, 0.07]), Solo::Terra);
        assert_eq!(solo([0.8, 0.85, 0.9]), Solo::Nada);
        assert_eq!(solo([0.05, 0.2, 0.35]), Solo::Nada);
        let s = chao();
        let tudo = Regras { geral: Quanto { capim: 1.0, pedras: 1.0, folhas: 1.0 }, areas: vec![], sobra: 1.0 };
        let (grama, rua) = (ladrilho(&s, -1, 0, &tudo), ladrilho(&s, 0, 0, &tudo));
        assert!(grama.conta[0] > 40 && rua.conta[0] == 0, "{:?} {:?}", grama.conta, rua.conta);
        assert!(rua.conta[1] > 0, "pedrinhas na beira da rua: {:?}", rua.conta);
        // nada nasce debaixo da laje
        assert!(grama.pos.iter().all(|p| !(p[0] > -5.8 && p[0] < -3.2 && p[1] > 0.2)), "nasceu debaixo da laje");
        // o capim sai do chão e o pé fica preso
        assert!(grama.pos.iter().zip(&grama.alto).all(|(p, h)| (p[2] - 1.0 - h).abs() < 0.1));
        assert_eq!(ladrilho(&s, -1, 0, &Regras { sobra: 1.0, ..Default::default() }).pos.len(), 0);
        // números da ponte do Blender (`_ladrilho_de_miudezas` no mesmo chão)
        assert_eq!((grama.conta, rua.conta), ([59, 14, 26], [0, 9, 15]));
        let perto = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-3);
        assert!(perto(grama.pos[2], [-1.4903, 0.2319, 1.2446]) && perto(*grama.pos.last().unwrap(), [-0.3681, 5.4741, 1.0163]));
    }

    #[test]
    fn area_muda_so_o_que_esta_dentro_e_o_milho_nasce_em_fileiras() {
        let s = chao();
        let geral = Regras { geral: Quanto { capim: 1.0, pedras: 0.0, folhas: 0.0 }, areas: vec![], sobra: 1.0 };
        let quadrado = |x: f32| vec![[x, -6.0], [x + 5.0, -6.0], [x + 5.0, 0.0], [x, 0.0]];
        let jeito = |c: &str| crate::areas::JEITOS.iter().find(|j| j.chave == c).unwrap();
        // "sem nada": some o capim de dentro, o de fora continua igual
        let limpa = Regras { areas: vec![jeito("nada").area("a".into(), quadrado(-6.0))], ..geral.clone() };
        let (antes, depois) = (ladrilho(&s, -1, -1, &geral), ladrilho(&s, -1, -1, &limpa));
        assert!(depois.conta[0] < antes.conta[0] / 2 && depois.pos.iter().all(|p| p[0] > -1.2), "{:?} {:?}", antes.conta, depois.conta);
        // milho: só dentro, com 2 m, e nada no asfalto
        let campo = Regras { areas: vec![jeito("milho").area("a".into(), vec![[-12.0, -12.0], [12.0, -12.0], [12.0, 0.0], [-12.0, 0.0]])], ..geral };
        let perto = plantacao(&s, -1, -1, &campo, false);
        assert!((400..580).contains(&perto.conta[0]), "{:?}", perto.conta);
        assert_eq!(plantacao(&s, 0, -1, &campo, false).conta[0], 0, "asfalto");
        let alto = perto.pos.iter().map(|p| p[2] - 1.0).fold(0.0, f32::max);
        assert!(alto > 2.0 && alto < 2.9, "{alto}");
        let longe = plantacao(&s, -1, -1, &campo, true);
        assert!(longe.conta == perto.conta && longe.pos.len() * 3 < perto.pos.len());
        // números da ponte do Blender (`_pes_da_plantacao` e `_ladrilho_de_miudezas` no mesmo chão)
        assert_eq!((perto.conta[0], perto.pos.len(), ladrilho(&s, -1, -1, &campo).conta), (526, 69306, [26, 20, 0]));
        assert!((perto.pos[0][0] + 11.70992).abs() < 1e-3 && (perto.pos[0][1] + 11.69731).abs() < 1e-3);
    }
}
