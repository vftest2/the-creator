//! Gerador de terrenos: planície, colinas, montanhas, vale, ilha e praia, com água, estradas e platôs.
//!
//! O terreno é feito por conta (ruído com semente): o mesmo pedido dá sempre o mesmo chão.
//! Sai como GLB low poly (cada triângulo com a cor dele), em metros, pronto para o Criador e para o Blender.
//! As coordenadas do pedido são as do Blender (X direita, Y fundo, Z para cima); o centro do terreno é (0, 0).

use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct Caminho {
    pub pontos: Vec<[f32; 2]>,
    /// os mesmos pontos com as quinas arredondadas (é por aqui que a estrada passa de verdade)
    pub suaves: Vec<[f32; 2]>,
    pub largura: f32,
    pub tipo: String,
}

#[derive(Clone, Debug)]
pub struct Plato {
    pub centro: [f32; 2],
    pub raio: f32,
    pub altura: Option<f32>,
}

/// Mapa de altura: uma imagem cinza (PNG de 8 ou 16 bits) ou RAW de 16 bits (o da Unreal, `.r16`/`.raw`, quadrado).
/// Branco = `alto`, preto = `baixo` (metros). A imagem cobre o terreno inteiro; o topo dela é o fundo (+Y).
#[derive(Clone)]
pub struct Mapa {
    pub arquivo: String,
    pub baixo: f32,
    pub alto: f32,
    pub largura: u32,
    pub altura: u32,
    dados: std::sync::Arc<Vec<f32>>,
}

impl std::fmt::Debug for Mapa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mapa({} {}x{} {}..{} m)", self.arquivo, self.largura, self.altura, self.baixo, self.alto)
    }
}

impl Mapa {
    pub fn ler(arquivo: &str, baixo: f32, alto: f32) -> Result<Mapa, String> {
        let ext = std::path::Path::new(arquivo).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let (largura, altura, dados) = if ext == "r16" || ext == "raw" {
            let b = std::fs::read(arquivo).map_err(|e| format!("não consegui ler {arquivo}: {e}"))?;
            let n = b.len() / 2;
            let lado = (n as f64).sqrt().round() as usize;
            if lado < 2 || lado * lado != n || b.len() % 2 != 0 {
                return Err("o RAW precisa ser quadrado, 16 bits (como o da Unreal)".into());
            }
            let d: Vec<f32> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as f32 / 65535.0).collect();
            (lado as u32, lado as u32, d)
        } else {
            let img = image::open(arquivo).map_err(|e| format!("não consegui abrir a imagem {arquivo}: {e} (use PNG de 8 ou 16 bits, ou RAW de 16 bits)"))?;
            let g = img.to_luma32f();
            let (w, h) = g.dimensions();
            (w, h, g.into_raw())
        };
        if largura < 2 || altura < 2 {
            return Err("a imagem é pequena demais".into());
        }
        Ok(Mapa { arquivo: arquivo.to_string(), baixo, alto, largura, altura, dados: std::sync::Arc::new(dados) })
    }
    /// Altura em (u, v) de 0 a 1 (u da esquerda para a direita, v de cima para baixo), com a média dos 4 pixels.
    pub fn amostra(&self, u: f32, v: f32) -> f32 {
        let fx = (u.clamp(0.0, 1.0) * (self.largura - 1) as f32).min((self.largura - 1) as f32);
        let fy = (v.clamp(0.0, 1.0) * (self.altura - 1) as f32).min((self.altura - 1) as f32);
        let (i, j) = ((fx.floor() as u32).min(self.largura - 2), (fy.floor() as u32).min(self.altura - 2));
        let (a, b) = (fx - i as f32, fy - j as f32);
        let px = |x: u32, y: u32| self.dados[(y * self.largura + x) as usize];
        let t = (px(i, j) * (1.0 - a) + px(i + 1, j) * a) * (1.0 - b) + (px(i, j + 1) * (1.0 - a) + px(i + 1, j + 1) * a) * b;
        self.baixo + t * (self.alto - self.baixo)
    }
}

/// Copia a imagem do mapa para `pasta` com um nome pela assinatura do conteúdo (a cena não depende do arquivo original).
pub fn guardar_mapa(origem: &str, pasta: &std::path::Path) -> Result<String, String> {
    let b = std::fs::read(origem).map_err(|e| format!("não consegui ler {origem}: {e}"))?;
    let mut h: u32 = 0x811c_9dc5;
    for x in &b {
        h ^= *x as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    let ext = std::path::Path::new(origem).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "png".into());
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    let destino = pasta.join(format!("mapa-{h:08x}.{ext}"));
    if !destino.exists() {
        std::fs::write(&destino, &b).map_err(|e| format!("não consegui copiar o mapa: {e}"))?;
    }
    Ok(destino.display().to_string())
}

/// Um lago: enche o buraco onde fica `centro` (coordenadas do terreno). `nivel` None = cheio até a borda
/// (se o chão em volta mudar, o lago acompanha).
#[derive(Clone, Debug, PartialEq)]
pub struct Lago {
    pub centro: [f32; 2],
    pub nivel: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Pedido {
    pub tipo: String,
    pub tamanho: [f32; 2],
    pub celula: f32,
    pub relevo: f32,
    pub semente: u32,
    pub agua: Option<f32>,
    pub paleta: String,
    pub caminhos: Vec<Caminho>,
    pub platos: Vec<Plato>,
    pub lagos: Vec<Lago>,
    pub mapa: Option<Mapa>,
}

pub const TIPOS: &[(&str, &str)] = &[
    ("planicie", "quase plano, com ondulação leve (campo, pasto, base de cidade)"),
    ("colinas", "morros suaves"),
    ("montanhas", "serra alta com cristas e rocha"),
    ("vale", "fundo plano entre duas encostas (corre ao longo do Y)"),
    ("ilha", "terra no meio, cercada de água"),
    ("praia", "areia e mar na frente (-Y), terra subindo para o fundo"),
];

fn par(v: Option<&Value>) -> Option<[f32; 2]> {
    let a = v?.as_array()?;
    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32])
}

impl Pedido {
    pub fn de_json(a: &Value) -> Result<Pedido, String> {
        let num = |k: &str| a.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
        let tipo = a.get("tipo").and_then(|v| v.as_str()).unwrap_or("colinas").to_lowercase();
        let tipo = match tipo.as_str() {
            "planície" | "plano" | "campo" => "planicie".to_string(),
            "montanha" | "serra" => "montanhas".to_string(),
            "colina" | "morros" => "colinas".to_string(),
            t => t.to_string(),
        };
        let mapa = match a.get("mapa") {
            Some(m) if m.is_object() => {
                let arq = m.get("arquivo").and_then(|v| v.as_str()).ok_or("mapa: falta 'arquivo' (imagem cinza PNG ou RAW 16 bits)")?;
                let baixo = m.get("baixo").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let alto = m.get("alto").and_then(|v| v.as_f64()).unwrap_or(30.0) as f32;
                Some(Mapa::ler(arq, baixo, alto)?)
            }
            _ => None,
        };
        let tipo = if mapa.is_some() { "mapa".to_string() } else { tipo };
        if mapa.is_none() && !TIPOS.iter().any(|(t, _)| *t == tipo) {
            return Err(format!("tipo '{tipo}' não existe; use: {}", TIPOS.iter().map(|(t, _)| *t).collect::<Vec<_>>().join(", ")));
        }
        let tamanho = match a.get("tamanho") {
            Some(Value::Number(n)) => {
                let v = n.as_f64().unwrap_or(120.0) as f32;
                [v, v]
            }
            Some(v) => par(Some(v)).ok_or("tamanho deve ser um número ou [x, y] em metros")?,
            None => [120.0, 120.0],
        };
        if tamanho[0] < 4.0 || tamanho[1] < 4.0 || tamanho[0] > 2000.0 || tamanho[1] > 2000.0 {
            return Err("tamanho de 4 a 2000 metros".into());
        }
        let maior = tamanho[0].max(tamanho[1]);
        // no máximo 160 células de lado: fica leve e com cara de low poly
        let celula = num("celula").unwrap_or((maior / 100.0).max(1.0)).max(maior / 160.0).max(0.25);
        let relevo = num("relevo").unwrap_or(match tipo.as_str() {
            "planicie" => 0.8,
            "colinas" => 8.0,
            "montanhas" => 35.0,
            "vale" => 18.0,
            "ilha" => 9.0,
            _ => 6.0,
        });
        let agua = match a.get("agua") {
            Some(Value::Bool(false)) | Some(Value::Null) => None,
            Some(Value::Bool(true)) => Some(0.0),
            Some(v) => v.as_f64().map(|v| v as f32),
            None if tipo == "ilha" || tipo == "praia" => Some(0.0),
            None => None,
        };
        let mut caminhos = vec![];
        for c in a.get("caminhos").and_then(|v| v.as_array()).into_iter().flatten() {
            let pontos: Vec<[f32; 2]> = c.get("pontos").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|p| par(Some(p))).collect();
            if pontos.len() < 2 {
                return Err("cada caminho precisa de 'pontos' com pelo menos 2 [x, y]".into());
            }
            caminhos.push(Caminho {
                suaves: arredondar(&pontos),
                pontos,
                largura: c.get("largura").and_then(|v| v.as_f64()).unwrap_or(4.0) as f32,
                tipo: c.get("tipo").and_then(|v| v.as_str()).unwrap_or("terra").to_string(),
            });
        }
        let mut platos = vec![];
        for p in a.get("platos").and_then(|v| v.as_array()).into_iter().flatten() {
            platos.push(Plato {
                centro: par(p.get("centro")).ok_or("cada platô precisa de 'centro' [x, y]")?,
                raio: p.get("raio").and_then(|v| v.as_f64()).unwrap_or(8.0) as f32,
                altura: p.get("altura").and_then(|v| v.as_f64()).map(|v| v as f32),
            });
        }
        let mut lagos = vec![];
        for l in a.get("lagos").and_then(|v| v.as_array()).into_iter().flatten() {
            lagos.push(Lago {
                centro: par(l.get("centro")).ok_or("cada lago precisa de 'centro' [x, y]")?,
                nivel: l.get("nivel").and_then(|v| v.as_f64()).map(|v| v as f32),
            });
        }
        Ok(Pedido {
            mapa,
            lagos,
            tipo,
            tamanho,
            celula,
            relevo,
            semente: a.get("semente").and_then(|v| v.as_u64()).unwrap_or(1) as u32,
            agua,
            paleta: a.get("paleta").and_then(|v| v.as_str()).unwrap_or("verao").to_lowercase(),
            caminhos,
            platos,
        })
    }

    pub fn para_json(&self) -> Value {
        let mut v = json!({
            "tipo": self.tipo, "tamanho": self.tamanho, "celula": self.celula, "relevo": self.relevo, "semente": self.semente,
            "agua": self.agua, "paleta": self.paleta,
            "caminhos": self.caminhos.iter().map(|c| json!({"pontos": c.pontos, "largura": c.largura, "tipo": c.tipo})).collect::<Vec<_>>(),
            "platos": self.platos.iter().map(|p| json!({"centro": p.centro, "raio": p.raio, "altura": p.altura})).collect::<Vec<_>>(),
        });
        if let Some(m) = &self.mapa {
            v["mapa"] = json!({"arquivo": m.arquivo, "baixo": m.baixo, "alto": m.alto});
        }
        // só quando há lagos (os terrenos antigos continuam com a mesma assinatura)
        if !self.lagos.is_empty() {
            v["lagos"] = json!(self.lagos.iter().map(|l| json!({"centro": l.centro, "nivel": l.nivel})).collect::<Vec<_>>());
        }
        v
    }
}

// ---------------------------------------------------------------- ruído

fn sorteio(ix: i32, iy: i32, semente: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(0x8da6_b343) ^ (iy as u32).wrapping_mul(0xd816_3841) ^ semente.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn suave(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Ruído de valor entre 0 e 1.
fn ruido(x: f32, y: f32, semente: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (suave(x - ix), suave(y - iy));
    let (ix, iy) = (ix as i32, iy as i32);
    let a = sorteio(ix, iy, semente);
    let b = sorteio(ix + 1, iy, semente);
    let c = sorteio(ix, iy + 1, semente);
    let d = sorteio(ix + 1, iy + 1, semente);
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}

/// Várias camadas de ruído (0 a 1): `onda` é o tamanho da maior ondulação, em metros.
fn camadas(x: f32, y: f32, onda: f32, semente: u32, n: u32) -> f32 {
    let (mut soma, mut peso, mut amp, mut freq) = (0.0, 0.0, 1.0, 1.0 / onda);
    for i in 0..n {
        soma += ruido(x * freq + 31.7 * i as f32, y * freq - 17.3 * i as f32, semente.wrapping_add(i * 101)) * amp;
        peso += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    soma / peso
}

// ---------------------------------------------------------------- altura

/// Arredonda as quinas de uma linha quebrada (corta cada canto duas vezes) e põe um ponto a cada ~1,5 m.
fn arredondar(pontos: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut v = pontos.to_vec();
    for _ in 0..2 {
        if v.len() < 3 {
            break;
        }
        let mut n = vec![v[0]];
        for w in v.windows(2) {
            let (a, b) = (w[0], w[1]);
            n.push([a[0] * 0.75 + b[0] * 0.25, a[1] * 0.75 + b[1] * 0.25]);
            n.push([a[0] * 0.25 + b[0] * 0.75, a[1] * 0.25 + b[1] * 0.75]);
        }
        n.push(v[v.len() - 1]);
        v = n;
    }
    let mut fino = vec![v[0]];
    for w in v.windows(2) {
        let l = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        let partes = (l / 1.5).ceil().max(1.0) as usize;
        for k in 1..=partes {
            let t = k as f32 / partes as f32;
            fino.push([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]);
        }
    }
    fino
}

/// Ponto mais perto numa linha quebrada: (distância, ponto).
pub fn perto_da_linha(pontos: &[[f32; 2]], x: f32, y: f32) -> (f32, [f32; 2]) {
    let mut melhor = (f32::MAX, pontos[0]);
    for w in pontos.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((x - a[0]) * dx + (y - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let p = [a[0] + dx * t, a[1] + dy * t];
        let d = ((x - p[0]).powi(2) + (y - p[1]).powi(2)).sqrt();
        if d < melhor.0 {
            melhor = (d, p);
        }
    }
    melhor
}

impl Pedido {
    /// Altura do terreno "natural", sem estradas nem platôs.
    fn natural(&self, x: f32, y: f32) -> f32 {
        // do mapa de altura: a imagem cobre o terreno inteiro, o topo dela no fundo (+Y)
        if let Some(m) = &self.mapa {
            let u = (x + self.tamanho[0] * 0.5) / self.tamanho[0];
            let v = 1.0 - (y + self.tamanho[1] * 0.5) / self.tamanho[1];
            return m.amostra(u, v);
        }
        let s = self.semente;
        let r = self.relevo;
        let (mx, my) = (self.tamanho[0] * 0.5, self.tamanho[1] * 0.5);
        match self.tipo.as_str() {
            "planicie" => (camadas(x, y, 70.0, s, 3) - 0.5) * 2.0 * r,
            "colinas" => (camadas(x, y, 75.0, s, 4) - 0.35) * r * 1.4,
            "montanhas" => {
                let n = camadas(x, y, 140.0, s, 5);
                let crista = 1.0 - (2.0 * camadas(x, y, 90.0, s.wrapping_add(7), 4) - 1.0).abs();
                (n * 0.55 + crista * crista * 0.6) * r - r * 0.25
            }
            "vale" => {
                // o rio de terra faz curvas leves ao longo do Y
                let meio = (camadas(0.0, y, 120.0, s.wrapping_add(3), 2) - 0.5) * mx * 0.5;
                let lado = ((x - meio).abs() / (mx * 0.9)).clamp(0.0, 1.0);
                let parede = suave((lado - 0.18) / 0.82);
                parede * r * (0.7 + 0.6 * camadas(x, y, 60.0, s, 4)) + (camadas(x, y, 40.0, s.wrapping_add(9), 3) - 0.5) * 0.8
            }
            "ilha" => {
                let d = ((x / mx).powi(2) + (y / my).powi(2)).sqrt();
                let borda = d + (camadas(x, y, 45.0, s.wrapping_add(5), 3) - 0.5) * 0.35;
                let terra = suave((0.78 - borda) / 0.55);
                -3.0 + terra * (3.6 + r * (0.25 + 0.75 * camadas(x, y, 70.0, s, 4)) * terra)
            }
            _ => {
                // praia: mar na frente (-Y), areia, e a terra subindo para o fundo
                let linha = -my * 0.35 + (camadas(x, 0.0, 60.0, s.wrapping_add(5), 2) - 0.5) * my * 0.3;
                let t = (y - linha) / (my * 1.35);
                let sobe = if t < 0.0 { t * 9.0 } else { suave(t) * r };
                sobe.max(-4.0) + (camadas(x, y, 35.0, s, 3) - 0.5) * 0.5 * (1.0 + t.max(0.0) * 3.0)
            }
        }
    }

    /// Altura final (Z do Blender) e que tipo de caminho passa ali (se passar).
    pub fn altura(&self, x: f32, y: f32) -> (f32, Option<&str>) {
        let mut h = self.natural(x, y);
        for p in &self.platos {
            let d = ((x - p.centro[0]).powi(2) + (y - p.centro[1]).powi(2)).sqrt();
            let margem = (p.raio * 0.6).max(2.0);
            if d < p.raio + margem {
                let alvo = p.altura.unwrap_or_else(|| self.natural(p.centro[0], p.centro[1]));
                let k = 1.0 - suave((d - p.raio) / margem);
                h += (alvo - h) * k;
            }
        }
        let mut tipo = None;
        for c in &self.caminhos {
            let (d, perto) = perto_da_linha(&c.suaves, x, y);
            let meia = c.largura * 0.5;
            let margem = (c.largura * 0.8).max(1.5);
            if d < meia + margem {
                let mut alvo = self.natural(perto[0], perto[1]);
                // a estrada não entra na água
                if let Some(a) = self.agua {
                    alvo = alvo.max(a + 0.25);
                }
                let k = 1.0 - suave((d - meia) / margem);
                h += (alvo - h) * k;
                if d <= meia {
                    tipo = Some(c.tipo.as_str());
                }
            }
        }
        (h, tipo)
    }
}

// ---------------------------------------------------------------- cores

fn hex(c: &str) -> [f32; 3] {
    let c = c.trim_start_matches('#');
    let v = u32::from_str_radix(c, 16).unwrap_or(0x808080);
    let canal = |n: u32| {
        let s = ((v >> n) & 255) as f32 / 255.0;
        // sRGB → linear (as cores por vértice do glTF são lineares)
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    [canal(16), canal(8), canal(0)]
}

struct Paleta {
    grama: [&'static str; 2],
    rocha: &'static str,
    areia: &'static str,
    neve: Option<&'static str>,
    agua: &'static str,
    /// Cor da trilha de terra (None = a de sempre).
    terra: Option<&'static str>,
}

fn paleta(nome: &str) -> Paleta {
    match nome {
        "outono" => Paleta { grama: ["#8c8a3e", "#a57f38"], rocha: "#7a746c", areia: "#c2ad85", neve: None, agua: "#4d7388", terra: None },
        "inverno" => Paleta { grama: ["#e6edf2", "#d3dde6"], rocha: "#6e737a", areia: "#c9d2d9", neve: Some("#f4f7f9"), agua: "#6f8fa6", terra: None },
        "seca" => Paleta { grama: ["#a89f5c", "#93904e"], rocha: "#857a6b", areia: "#cdb98c", neve: None, agua: "#5a7f8a", terra: None },
        "deserto" => Paleta { grama: ["#d9b97a", "#c9a565"], rocha: "#a37a52", areia: "#e2c88e", neve: None, agua: "#4f8c96", terra: None },
        "tropical" => Paleta { grama: ["#4f9a3f", "#6bb04a"], rocha: "#6f6a62", areia: "#ecdcae", neve: None, agua: "#3fa7b5", terra: None },
        // desenho animado: verdes vivos e quentes, pedra cor de barro, água turquesa, trilha alaranjada
        "cartoon" => Paleta { grama: ["#4fae35", "#7cc943"], rocha: "#9a8a7c", areia: "#f2d59a", neve: None, agua: "#2fbfd0", terra: Some("#c9783f") },
        _ => Paleta { grama: ["#6f8f3c", "#86a04a"], rocha: "#7b766f", areia: "#c9b88a", neve: None, agua: "#4f7f9f", terra: None },
    }
}

/// Cor da água da paleta (sRGB, "#rrggbb").
pub fn cor_da_agua(p: &Pedido) -> &'static str {
    paleta(&p.paleta).agua
}

fn cor_do_caminho(tipo: &str, pal: &Paleta) -> &'static str {
    match tipo {
        "asfalto" | "rua" | "estrada" => "#3d3e42",
        "pedra" | "calcada" | "calçada" => "#9c968c",
        "areia" => "#cdb98c",
        "grama" => "#7d9a44",
        _ => pal.terra.unwrap_or("#8a6f4d"),
    }
}

// ---------------------------------------------------------------- GLB

pub struct Pronto {
    pub glb: Vec<u8>,
    pub triangulos: usize,
    pub menor: f32,
    pub maior: f32,
}

/// A grade de alturas do terreno (Z do Blender em cada ponto), no espaço do próprio terreno:
/// o ponto (i, j) fica em x = x0 + i·dx, y = y0 + j·dy. É o que os pincéis mudam.
#[derive(Clone, Debug, PartialEq)]
pub struct Grade {
    pub nx: usize,
    pub ny: usize,
    pub x0: f32,
    pub y0: f32,
    pub dx: f32,
    pub dy: f32,
    pub h: Vec<f32>,
    /// chão pintado em cada ponto: 0 = a cor sai sozinha, 1 grama, 2 terra, 3 areia, 4 pedra
    pub tinta: Vec<u8>,
}

/// Os jeitos de pintar o chão (o índice é o valor guardado na grade).
pub const TINTAS: [&str; 5] = ["automático", "grama", "terra", "areia", "pedra"];

impl Caminho {
    /// Estrada ou trilha nova pelos `pontos` (coordenadas do terreno).
    pub fn novo(pontos: Vec<[f32; 2]>, largura: f32, tipo: &str) -> Caminho {
        Caminho { suaves: arredondar(&pontos), pontos, largura, tipo: tipo.to_string() }
    }
}

/// O chão que o pedido dá, antes de qualquer pincel.
pub fn grade(p: &Pedido) -> Grade {
    let nx = (p.tamanho[0] / p.celula).round().max(2.0) as usize;
    let ny = (p.tamanho[1] / p.celula).round().max(2.0) as usize;
    let (dx, dy) = (p.tamanho[0] / nx as f32, p.tamanho[1] / ny as f32);
    let (x0, y0) = (-p.tamanho[0] * 0.5, -p.tamanho[1] * 0.5);
    let mut h = vec![0.0f32; (nx + 1) * (ny + 1)];
    for j in 0..=ny {
        for i in 0..=nx {
            let (a, c) = p.altura(x0 + i as f32 * dx, y0 + j as f32 * dy);
            // debaixo da estrada o chão desce um pouco: quem aparece é a faixa lisa, posta por cima
            h[j * (nx + 1) + i] = if c.is_some() { a - 0.18 } else { a };
        }
    }
    let tinta = vec![0; h.len()];
    Grade { nx, ny, x0, y0, dx, dy, h, tinta }
}

/// As três ferramentas que mexem só numa roda em volta do pincel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pincel {
    Subir,
    Baixar,
    Nivelar,
    Suavizar,
}

/// Peso do pincel: 1 no meio, some suave até a borda.
fn peso(d: f32, raio: f32) -> f32 {
    if d >= raio {
        return 0.0;
    }
    let t = 1.0 - d / raio;
    t * t * (3.0 - 2.0 * t)
}

impl Grade {
    pub fn indice(&self, i: usize, j: usize) -> usize {
        j * (self.nx + 1) + i
    }
    /// Altura em qualquer ponto (entre os pontos da grade, a média dos quatro em volta).
    pub fn amostra(&self, x: f32, y: f32) -> f32 {
        let fx = ((x - self.x0) / self.dx).clamp(0.0, self.nx as f32);
        let fy = ((y - self.y0) / self.dy).clamp(0.0, self.ny as f32);
        let (i, j) = ((fx.floor() as usize).min(self.nx - 1), (fy.floor() as usize).min(self.ny - 1));
        let (u, v) = (fx - i as f32, fy - j as f32);
        let a = self.h[self.indice(i, j)];
        let b = self.h[self.indice(i + 1, j)];
        let c = self.h[self.indice(i, j + 1)];
        let d = self.h[self.indice(i + 1, j + 1)];
        (a * (1.0 - u) + b * u) * (1.0 - v) + (c * (1.0 - u) + d * u) * v
    }
    /// Altura EXATA do chão desenhado em (x, y): a dos triângulos da malha (a diagonal troca em xadrez, como em `malha`).
    /// É onde as coisas pousam; `amostra` é a média macia, boa para pincel e estrada.
    pub fn superficie(&self, x: f32, y: f32) -> f32 {
        let fx = ((x - self.x0) / self.dx).clamp(0.0, self.nx as f32);
        let fy = ((y - self.y0) / self.dy).clamp(0.0, self.ny as f32);
        let (i, j) = ((fx.floor() as usize).min(self.nx - 1), (fy.floor() as usize).min(self.ny - 1));
        let (u, v) = (fx - i as f32, fy - j as f32);
        let a = self.h[self.indice(i, j)];
        let b = self.h[self.indice(i + 1, j)];
        let c = self.h[self.indice(i + 1, j + 1)];
        let d = self.h[self.indice(i, j + 1)];
        if (i + j) % 2 == 0 {
            // triângulos (a, b, c) e (a, c, d): diagonal de a até c
            if u >= v {
                a + (b - a) * u + (c - b) * v
            } else {
                a + (c - d) * u + (d - a) * v
            }
        } else if u + v <= 1.0 {
            // triângulos (a, b, d) e (b, c, d): diagonal de b até d
            a + (b - a) * u + (d - a) * v
        } else {
            c + (c - d) * (u - 1.0) + (c - b) * (v - 1.0)
        }
    }
    /// (x, y) cai dentro da grade?
    pub fn dentro(&self, x: f32, y: f32) -> bool {
        let (lx, ly) = (x - self.x0, y - self.y0);
        lx >= 0.0 && ly >= 0.0 && lx <= self.nx as f32 * self.dx && ly <= self.ny as f32 * self.dy
    }
    /// Os pontos da grade perto de (x, y), com o peso do pincel. Devolve (índice, peso).
    fn na_roda(&self, x: f32, y: f32, raio: f32) -> Vec<(usize, f32)> {
        let i0 = (((x - raio - self.x0) / self.dx).floor().max(0.0) as usize).min(self.nx);
        let i1 = (((x + raio - self.x0) / self.dx).ceil().max(0.0) as usize).min(self.nx);
        let j0 = (((y - raio - self.y0) / self.dy).floor().max(0.0) as usize).min(self.ny);
        let j1 = (((y + raio - self.y0) / self.dy).ceil().max(0.0) as usize).min(self.ny);
        let mut v = vec![];
        for j in j0..=j1 {
            for i in i0..=i1 {
                let (px, py) = (self.x0 + i as f32 * self.dx, self.y0 + j as f32 * self.dy);
                let w = peso(((px - x).powi(2) + (py - y).powi(2)).sqrt(), raio);
                if w > 0.0 {
                    v.push((self.indice(i, j), w));
                }
            }
        }
        v
    }
    /// Uma passada do pincel em (x, y).
    /// Subir/Baixar: `quanto` em metros no meio do pincel. Nivelar/Suavizar: `quanto` de 0 a 1 (o quanto chega lá).
    /// Nivelar leva até `alvo`. Devolve se mudou alguma coisa.
    pub fn pincelar(&mut self, pincel: Pincel, x: f32, y: f32, raio: f32, quanto: f32, alvo: f32) -> bool {
        let roda = self.na_roda(x, y, raio.max(0.1));
        if roda.is_empty() {
            return false;
        }
        match pincel {
            Pincel::Subir | Pincel::Baixar => {
                let s = if pincel == Pincel::Subir { quanto } else { -quanto };
                for (k, w) in roda {
                    self.h[k] += s * w;
                }
            }
            Pincel::Nivelar => {
                let q = quanto.clamp(0.0, 1.0);
                for (k, w) in roda {
                    self.h[k] += (alvo - self.h[k]) * q * w;
                }
            }
            Pincel::Suavizar => {
                let q = quanto.clamp(0.0, 1.0);
                let antes = self.h.clone();
                let linha = self.nx + 1;
                for (k, w) in roda {
                    let (i, j) = (k % linha, k / linha);
                    let mut soma = antes[k];
                    let mut n = 1.0;
                    for (di, dj) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                        let (a, b) = (i as i32 + di, j as i32 + dj);
                        if a >= 0 && b >= 0 && a as usize <= self.nx && b as usize <= self.ny {
                            soma += antes[self.indice(a as usize, b as usize)];
                            n += 1.0;
                        }
                    }
                    self.h[k] += (soma / n - antes[k]) * q * w;
                }
            }
        }
        true
    }
    /// Rampa reta de `a` (altura `ha`) até `b` (altura `hb`), com a largura do pincel.
    pub fn rampa(&mut self, a: [f32; 2], ha: f32, b: [f32; 2], hb: f32, raio: f32) -> bool {
        let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = (vx * vx + vy * vy).max(1e-6);
        let mut mudou = false;
        for j in 0..=self.ny {
            for i in 0..=self.nx {
                let (px, py) = (self.x0 + i as f32 * self.dx, self.y0 + j as f32 * self.dy);
                let t = (((px - a[0]) * vx + (py - a[1]) * vy) / l2).clamp(0.0, 1.0);
                let (qx, qy) = (a[0] + vx * t, a[1] + vy * t);
                let d = ((px - qx).powi(2) + (py - qy).powi(2)).sqrt();
                // cheio até 60% da largura, depois se mistura com o chão de volta
                let w = if d <= raio * 0.6 { 1.0 } else { peso(d - raio * 0.6, raio * 0.4) };
                if w > 0.0 {
                    let k = self.indice(i, j);
                    self.h[k] += (ha + (hb - ha) * t - self.h[k]) * w;
                    mudou = true;
                }
            }
        }
        mudou
    }

    // ---------------- água

    fn vizinhos(&self, k: usize) -> impl Iterator<Item = usize> + '_ {
        let linha = self.nx + 1;
        let (i, j) = (k % linha, k / linha);
        [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)].into_iter().filter_map(move |(di, dj)| {
            let (a, b) = (i as i32 + di, j as i32 + dj);
            (a >= 0 && b >= 0 && a as usize <= self.nx && b as usize <= self.ny).then(|| self.indice(a as usize, b as usize))
        })
    }
    pub fn perto(&self, x: f32, y: f32) -> usize {
        let i = (((x - self.x0) / self.dx).round().max(0.0) as usize).min(self.nx);
        let j = (((y - self.y0) / self.dy).round().max(0.0) as usize).min(self.ny);
        self.indice(i, j)
    }
    /// Desce o morro a partir de (x, y) até o fundo do buraco (o ponto mais baixo por perto).
    fn fundo(&self, x: f32, y: f32) -> usize {
        let mut k = self.perto(x, y);
        loop {
            let menor = self.vizinhos(k).min_by(|a, b| self.h[*a].total_cmp(&self.h[*b])).unwrap_or(k);
            if self.h[menor] >= self.h[k] {
                return k;
            }
            k = menor;
        }
    }
    /// Até que altura a água sobe no buraco de (x, y) antes de transbordar (pela borda mais baixa, ou para fora do mapa).
    /// None: não junta água ali (não é buraco).
    pub fn nivel_cheio(&self, x: f32, y: f32) -> Option<f32> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let ini = self.fundo(x, y);
        let chave = |h: f32| Reverse((h as f64 * 10000.0).round() as i64);
        let mut visto = vec![false; self.h.len()];
        let mut fila = BinaryHeap::new();
        visto[ini] = true;
        fila.push((chave(self.h[ini]), ini));
        let mut nivel = self.h[ini];
        let linha = self.nx + 1;
        let mut transborda = None;
        while let Some((_, k)) = fila.pop() {
            // a fila sempre tira o mais baixo da beira: se ele está abaixo do nível, a água desceu para outro lado
            if self.h[k] < nivel - 1e-4 {
                transborda = Some(nivel);
                break;
            }
            nivel = nivel.max(self.h[k]);
            let (i, j) = (k % linha, k / linha);
            if i == 0 || j == 0 || i == self.nx || j == self.ny {
                transborda = Some(nivel);
                break;
            }
            for n in self.vizinhos(k).collect::<Vec<_>>() {
                if !visto[n] {
                    visto[n] = true;
                    fila.push((chave(self.h[n]), n));
                }
            }
        }
        // um tiquinho abaixo da borda, para não vazar
        transborda.map(|n| n - 0.05).filter(|n| *n > self.h[ini] + 0.05)
    }
    /// Os pontos da grade que ficam debaixo d'água num lago de nível `nivel` que começa no buraco de (x, y).
    pub fn area_do_lago(&self, x: f32, y: f32, nivel: f32) -> Vec<bool> {
        let ini = self.fundo(x, y);
        let mut dentro = vec![false; self.h.len()];
        if self.h[ini] >= nivel {
            return dentro;
        }
        let mut pilha = vec![ini];
        dentro[ini] = true;
        while let Some(k) = pilha.pop() {
            for n in self.vizinhos(k).collect::<Vec<_>>() {
                if !dentro[n] && self.h[n] < nivel {
                    dentro[n] = true;
                    pilha.push(n);
                }
            }
        }
        dentro
    }
    /// Nível de cada lago (o dado ou o cheio) e a área dele. Lago que não junta água fica de fora.
    pub fn lagos(&self, lagos: &[Lago]) -> Vec<(f32, Vec<bool>)> {
        lagos
            .iter()
            .filter_map(|l| {
                let n = l.nivel.or_else(|| self.nivel_cheio(l.centro[0], l.centro[1]))?;
                let a = self.area_do_lago(l.centro[0], l.centro[1], n);
                a.iter().any(|d| *d).then_some((n, a))
            })
            .collect()
    }
    /// Triângulos de água dos lagos (no espaço do glTF): cada quadrado da grade que toca o lago, na altura dele.
    pub fn agua_dos_lagos(&self, lagos: &[Lago]) -> Vec<[f32; 3]> {
        let mut v = vec![];
        for (n, dentro) in self.lagos(lagos) {
            for j in 0..self.ny {
                for i in 0..self.nx {
                    let cantos = [self.indice(i, j), self.indice(i + 1, j), self.indice(i + 1, j + 1), self.indice(i, j + 1)];
                    if !cantos.iter().any(|k| dentro[*k]) {
                        continue;
                    }
                    let p = |a: usize, b: usize| [self.x0 + a as f32 * self.dx, n, -(self.y0 + b as f32 * self.dy)];
                    let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
                    v.extend([a, b, c, a, c, d]);
                }
            }
        }
        v
    }
    /// Altura da água em cada ponto da grade e em volta (a beira), para pintar a areia.
    fn beira(&self, lagos: &[Lago]) -> Vec<Option<f32>> {
        let mut b = vec![None; self.h.len()];
        for (n, dentro) in self.lagos(lagos) {
            for (k, d) in dentro.iter().enumerate() {
                if *d {
                    for m in std::iter::once(k).chain(self.vizinhos(k)) {
                        b[m] = Some(b[m].map_or(n, |x: f32| x.max(n)));
                    }
                }
            }
        }
        b
    }

    /// Nível da água em cada ponto que está debaixo d'água (mar ou lago), para nada nascer dentro dela.
    pub fn agua_por_ponto(&self, lagos: &[Lago], mar: Option<f32>) -> Vec<Option<f32>> {
        let mut v: Vec<Option<f32>> = self.h.iter().map(|h| mar.filter(|m| h < m)).collect();
        for (n, dentro) in self.lagos(lagos) {
            for (k, d) in dentro.iter().enumerate() {
                if *d {
                    v[k] = Some(v[k].map_or(n, |x| x.max(n)));
                }
            }
        }
        v
    }
    /// Pinta o chão (valor de `TINTAS`) onde o pincel passar com força. Devolve se mudou.
    pub fn pintar_chao(&mut self, x: f32, y: f32, raio: f32, valor: u8) -> bool {
        let mut mudou = false;
        for (k, w) in self.na_roda(x, y, raio.max(0.1)) {
            if w > 0.25 && self.tinta[k] != valor {
                self.tinta[k] = valor;
                mudou = true;
            }
        }
        mudou
    }
    /// Inclinação do chão em graus perto de (x, y).
    pub fn inclinacao(&self, x: f32, y: f32) -> f32 {
        let (ex, ey) = (self.dx, self.dy);
        let gx = (self.amostra(x + ex, y) - self.amostra(x - ex, y)) / (2.0 * ex);
        let gy = (self.amostra(x, y + ey) - self.amostra(x, y - ey)) / (2.0 * ey);
        (gx * gx + gy * gy).sqrt().atan().to_degrees()
    }
    /// Aplaina o chão por onde a estrada passa: a altura dela é a do chão suavizada ao longo do caminho
    /// (sem subir e descer a cada morrinho), nunca dentro da água. Dos lados, o chão desce ou sobe macio até ela.
    pub fn estrada(&mut self, c: &Caminho, agua: Option<f32>) -> bool {
        let n = c.suaves.len();
        if n < 2 {
            return false;
        }
        // altura do chão em cada ponto do caminho, depois suavizada (média com os vizinhos, várias vezes)
        let mut alt: Vec<f32> = c.suaves.iter().map(|q| self.amostra(q[0], q[1]) + 0.18).collect();
        for _ in 0..12 {
            let v = alt.clone();
            for k in 1..n - 1 {
                alt[k] = (v[k - 1] + v[k] * 2.0 + v[k + 1]) / 4.0;
            }
        }
        if let Some(a) = agua {
            for h in alt.iter_mut() {
                *h = h.max(a + 0.25);
            }
        }
        // o leito plano vai meio quadrado além da faixa: assim os triângulos que tocam a borda dela ficam planos
        // (senão, com quadrados maiores que a estrada, um lado da faixa fica no ar e o outro enterrado)
        let meia = c.largura * 0.5 + 0.6 * self.dx.max(self.dy);
        let margem = (c.largura * 0.8).max(1.5);
        let mut mudou = false;
        for j in 0..=self.ny {
            for i in 0..=self.nx {
                let (px, py) = (self.x0 + i as f32 * self.dx, self.y0 + j as f32 * self.dy);
                // o ponto do caminho mais perto (segmento e quanto dele)
                let mut melhor = (f32::MAX, 0usize, 0.0f32);
                for k in 0..n - 1 {
                    let (a, b) = (c.suaves[k], c.suaves[k + 1]);
                    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
                    let l2 = (vx * vx + vy * vy).max(1e-6);
                    let t = (((px - a[0]) * vx + (py - a[1]) * vy) / l2).clamp(0.0, 1.0);
                    let d = ((px - a[0] - vx * t).powi(2) + (py - a[1] - vy * t).powi(2)).sqrt();
                    if d < melhor.0 {
                        melhor = (d, k, t);
                    }
                }
                let (d, k, t) = melhor;
                if d >= meia + margem {
                    continue;
                }
                let alvo = alt[k] + (alt[k + 1] - alt[k]) * t;
                let ix = self.indice(i, j);
                if d <= meia {
                    // debaixo da estrada o chão fica 0,18 m abaixo dela (quem aparece é a faixa lisa)
                    self.h[ix] = alvo - 0.18;
                } else {
                    // dos lados, o chão vai até a altura da estrada, macio
                    let w = 1.0 - suave((d - meia) / margem);
                    self.h[ix] += (alvo - self.h[ix]) * w;
                }
                mudou = true;
            }
        }
        mudou
    }

    // ---------------- arquivo .alturas (pequeno, binário): "ALT2", nx, ny, x0, y0, dx, dy, as alturas e a tinta do chão
    // ("ALT1" é o antigo, sem tinta)
    pub fn para_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(28 + self.h.len() * 5);
        b.extend_from_slice(b"ALT2");
        b.extend_from_slice(&(self.nx as u32).to_le_bytes());
        b.extend_from_slice(&(self.ny as u32).to_le_bytes());
        for f in [self.x0, self.y0, self.dx, self.dy] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        for f in &self.h {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&self.tinta);
        b
    }
    pub fn de_bytes(b: &[u8]) -> Option<Grade> {
        if b.len() < 28 || (&b[0..4] != b"ALT1" && &b[0..4] != b"ALT2") {
            return None;
        }
        let com_tinta = &b[0..4] == b"ALT2";
        let u = |k: usize| u32::from_le_bytes(b[k..k + 4].try_into().unwrap());
        let f = |k: usize| f32::from_le_bytes(b[k..k + 4].try_into().unwrap());
        let (nx, ny) = (u(4) as usize, u(8) as usize);
        let n = (nx + 1) * (ny + 1);
        if nx < 1 || ny < 1 || b.len() != 28 + n * 4 + if com_tinta { n } else { 0 } {
            return None;
        }
        let h = (0..n).map(|k| f(28 + k * 4)).collect();
        let tinta = if com_tinta { b[28 + n * 4..].to_vec() } else { vec![0; n] };
        Some(Grade { nx, ny, x0: f(12), y0: f(16), dx: f(20), dy: f(24), h, tinta })
    }
    /// Assinatura das alturas (para o nome do arquivo).
    pub fn assinatura(&self) -> String {
        let mut h: u32 = 0x811c_9dc5;
        for b in self.para_bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        format!("{h:08x}")
    }
}

/// Os triângulos do chão e das estradas, já com normal e cor, no espaço do glTF (x, z, -y do Blender).
/// É a mesma lista, na mesma ordem, que vai para o GLB: dá para trocar as posições da malha carregada na janela.
pub struct Malha {
    pub pos: Vec<[f32; 3]>,
    pub nor: Vec<[f32; 3]>,
    pub cor: Vec<[f32; 4]>,
    pub menor: f32,
    pub maior: f32,
}

/// `esculpida`: a grade já passou por pincéis (as estradas acompanham a grade, não o chão do pedido).
pub fn malha(p: &Pedido, g: &Grade, esculpida: bool) -> Malha {
    let (nx, ny, dx, dy, x0, y0) = (g.nx, g.ny, g.dx, g.dy, g.x0, g.y0);
    let alturas = &g.h;
    let pal = paleta(&p.paleta);
    let montanha = p.tipo == "montanhas";
    let (mut menor, mut maior) = (f32::MAX, f32::MIN);
    for &h in alturas {
        menor = menor.min(h);
        maior = maior.max(h);
    }

    // posições no glTF: (x, z, -y) do Blender
    let ponto = |i: usize, j: usize| -> [f32; 3] { [x0 + i as f32 * dx, alturas[j * (nx + 1) + i], -(y0 + j as f32 * dy)] };
    // nível da água em volta de cada ponto (mar ou lago): a beira vira areia
    let beira = g.beira(&p.lagos);
    let agua_em = |x: f32, y: f32| -> Option<f32> {
        let k = g.perto(x, y);
        match (p.agua, beira[k]) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    };
    let mut pos: Vec<[f32; 3]> = Vec::with_capacity(nx * ny * 6);
    let mut nor: Vec<[f32; 3]> = Vec::with_capacity(nx * ny * 6);
    let mut cor: Vec<[f32; 4]> = Vec::with_capacity(nx * ny * 6);
    let mut triangulo = |a: [f32; 3], b: [f32; 3], c: [f32; 3], chave: (i32, i32)| {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
        n = [n[0] / l, n[1] / l, n[2] / l];
        let h = (a[1] + b[1] + c[1]) / 3.0;
        let inclinacao = n[1].clamp(-1.0, 1.0).acos().to_degrees();
        let cx = (a[0] + b[0] + c[0]) / 3.0;
        let cy = -(a[2] + b[2] + c[2]) / 3.0;
        let mancha = camadas(cx, cy, 22.0, p.semente.wrapping_add(77), 2);
        // a cor sai sozinha: areia na beira da água, pedra no barranco, neve no alto, grama no resto
        // chão pintado com o pincel vale por cima de tudo
        let pintado = g.tinta[g.perto(cx, cy)];
        let base = if pintado == 1 {
            hex(pal.grama[(mancha > 0.5) as usize])
        } else if pintado == 2 {
            hex(pal.terra.unwrap_or("#8f7350"))
        } else if pintado == 3 {
            hex(pal.areia)
        } else if pintado == 4 {
            hex(pal.rocha)
        } else if agua_em(cx, cy).is_some_and(|w| h < w + 0.45) {
            hex(pal.areia)
        } else if inclinacao > 38.0 {
            hex(pal.rocha)
        } else if let Some(neve) = pal.neve.or(montanha.then_some("#f2f5f7")).filter(|_| pal.neve.is_some() || h > menor + (maior - menor) * 0.72) {
            hex(neve)
        } else {
            hex(pal.grama[(mancha > 0.5) as usize])
        };
        // cada triângulo um tiquinho mais claro ou escuro: é o que dá a cara de low poly
        let k = 0.93 + 0.14 * sorteio(chave.0, chave.1, p.semente.wrapping_add(13));
        for q in [a, b, c] {
            pos.push(q);
            nor.push(n);
            cor.push([base[0] * k, base[1] * k, base[2] * k, 1.0]);
        }
    };
    for j in 0..ny {
        for i in 0..nx {
            let (a, b, c, d) = (ponto(i, j), ponto(i + 1, j), ponto(i + 1, j + 1), ponto(i, j + 1));
            // a diagonal troca de lado em xadrez, para não riscar o terreno todo na mesma direção
            if (i + j) % 2 == 0 {
                triangulo(a, b, c, (i as i32 * 2, j as i32));
                triangulo(a, c, d, (i as i32 * 2 + 1, j as i32));
            } else {
                triangulo(a, b, d, (i as i32 * 2, j as i32));
                triangulo(b, c, d, (i as i32 * 2 + 1, j as i32));
            }
        }
    }
    // estradas: uma faixa lisa de borda certinha por cima do chão, acompanhando a subida e a descida
    // A faixa é uma malha fininha DEITADA no chão: cada ponto dela fica na altura exata do chão ali + um tiquinho.
    // Assim ela nunca fica no ar nem some, nem de lado num morro, e acompanha o pincel depois.
    let _ = esculpida;
    for c in &p.caminhos {
        let base = hex(cor_do_caminho(&c.tipo, &pal));
        let meia = c.largura * 0.5;
        let n = c.suaves.len();
        if n < 2 {
            continue;
        }
        let passo = (dx.min(dy) / 3.0).max(0.25);
        let colunas = ((c.largura / passo).ceil() as usize).clamp(1, 16);
        let rumo = |k: usize| {
            let a = c.suaves[k.saturating_sub(1)];
            let b = c.suaves[(k + 1).min(n - 1)];
            let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-6);
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        };
        // pontos ao longo do meio (com o rumo), no máximo `passo` um do outro
        let mut meio: Vec<([f32; 2], [f32; 2])> = vec![];
        for k in 0..n - 1 {
            let (a, b) = (c.suaves[k], c.suaves[k + 1]);
            let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            let partes = ((l / passo).ceil() as usize).max(1);
            let (ra, rb) = (rumo(k), rumo(k + 1));
            for s in 0..partes {
                let t = s as f32 / partes as f32;
                let r = [ra[0] + (rb[0] - ra[0]) * t, ra[1] + (rb[1] - ra[1]) * t];
                let lr = (r[0] * r[0] + r[1] * r[1]).sqrt().max(1e-6);
                meio.push(([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], [r[0] / lr, r[1] / lr]));
            }
        }
        meio.push((c.suaves[n - 1], rumo(n - 1)));
        let fileiras: Vec<Vec<[f32; 3]>> = meio
            .iter()
            .map(|(q, r)| {
                (0..=colunas)
                    .map(|m| {
                        let o = -meia + 2.0 * meia * m as f32 / colunas as f32;
                        let (x, y) = (q[0] - r[1] * o, q[1] + r[0] * o);
                        let mut h = g.superficie(x, y) + 0.1;
                        if let Some(w) = p.agua {
                            h = h.max(w + 0.1);
                        }
                        [x, h, -y]
                    })
                    .collect()
            })
            .collect();
        for k in 0..fileiras.len() - 1 {
            let tom = 0.96 + 0.08 * sorteio(k as i32 / 3, 7, p.semente);
            let quads: Vec<[[f32; 3]; 4]> = (0..colunas).map(|m| [fileiras[k][m], fileiras[k][m + 1], fileiras[k + 1][m + 1], fileiras[k + 1][m]]).collect();
            for [d0, e0, e1, d1] in quads {
            for tri in [[d0, d1, e1], [d0, e1, e0]] {
                let u = [tri[1][0] - tri[0][0], tri[1][1] - tri[0][1], tri[1][2] - tri[0][2]];
                let v = [tri[2][0] - tri[0][0], tri[2][1] - tri[0][1], tri[2][2] - tri[0][2]];
                let mut nrm = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let l = (nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2]).sqrt().max(1e-9);
                nrm = [nrm[0] / l, nrm[1] / l, nrm[2] / l];
                // se a ordem saiu virada para baixo, troca
                let tri = if nrm[1] < 0.0 { [tri[0], tri[2], tri[1]] } else { tri };
                let nrm = if nrm[1] < 0.0 { [-nrm[0], -nrm[1], -nrm[2]] } else { nrm };
                for q in tri {
                    pos.push(q);
                    nor.push(nrm);
                    cor.push([base[0] * tom, base[1] * tom, base[2] * tom, 1.0]);
                }
            }
            }
        }
    }
    Malha { pos, nor, cor, menor, maior }
}

pub fn gerar(p: &Pedido) -> Pronto {
    gerar_com(p, &grade(p), false)
}

/// O GLB de uma grade (a do pedido ou uma já esculpida).
pub fn gerar_com(p: &Pedido, g: &Grade, esculpida: bool) -> Pronto {
    let Malha { pos, nor, cor, menor, maior } = malha(p, g, esculpida);
    let pal = paleta(&p.paleta);
    let (x0, y0) = (g.x0, g.y0);
    let triangulos = pos.len() / 3;

    // água: um plano só, na altura pedida
    let mut agua_pos: Vec<[f32; 3]> = vec![];
    if let Some(w) = p.agua.filter(|w| *w > menor) {
        let (x1, y1) = (-x0, -y0);
        for q in [[x0, w, -y0], [x1, w, -y0], [x1, w, -y1], [x0, w, -y0], [x1, w, -y1], [x0, w, -y1]] {
            agua_pos.push(q);
        }
    }

    let mut bin: Vec<u8> = vec![];
    let mut vistas = vec![];
    let mut por = |dados: &[u8], bin: &mut Vec<u8>| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        vistas.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": dados.len(), "target": 34962}));
        bin.extend_from_slice(dados);
        vistas.len() - 1
    };
    let bytes3 = |v: &[[f32; 3]]| v.iter().flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes())).collect::<Vec<u8>>();
    let bytes4 = |v: &[[f32; 4]]| v.iter().flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes())).collect::<Vec<u8>>();
    let limites = |v: &[[f32; 3]]| {
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for p in v {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
        (mn, mx)
    };
    let v_pos = por(&bytes3(&pos), &mut bin);
    let v_nor = por(&bytes3(&nor), &mut bin);
    let v_cor = por(&bytes4(&cor), &mut bin);
    let (mn, mx) = limites(&pos);
    let mut acessores = vec![
        json!({"bufferView": v_pos, "componentType": 5126, "count": pos.len(), "type": "VEC3", "min": mn, "max": mx}),
        json!({"bufferView": v_nor, "componentType": 5126, "count": nor.len(), "type": "VEC3"}),
        json!({"bufferView": v_cor, "componentType": 5126, "count": cor.len(), "type": "VEC4"}),
    ];
    let mut malhas = vec![json!({"name": "chao", "primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1, "COLOR_0": 2}, "material": 0, "mode": 4}]})];
    let mut nos = vec![json!({"name": "chao", "mesh": 0})];
    let mut materiais = vec![json!({"name": "terreno", "pbrMetallicRoughness": {"baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 1.0}})];
    if !agua_pos.is_empty() {
        let v = por(&bytes3(&agua_pos), &mut bin);
        let n: Vec<[f32; 3]> = agua_pos.iter().map(|_| [0.0, 1.0, 0.0]).collect();
        let vn = por(&bytes3(&n), &mut bin);
        let (mn, mx) = limites(&agua_pos);
        acessores.push(json!({"bufferView": v, "componentType": 5126, "count": agua_pos.len(), "type": "VEC3", "min": mn, "max": mx}));
        acessores.push(json!({"bufferView": vn, "componentType": 5126, "count": n.len(), "type": "VEC3"}));
        malhas.push(json!({"name": "agua", "primitives": [{"attributes": {"POSITION": 3, "NORMAL": 4}, "material": 1, "mode": 4}]}));
        nos.push(json!({"name": "agua", "mesh": 1}));
        let c = hex(pal.agua);
        materiais.push(json!({"name": "agua", "pbrMetallicRoughness": {"baseColorFactor": [c[0], c[1], c[2], 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.25}}));
    }
    // lagos: outra malha, com o mesmo material da água
    let lagos_pos = g.agua_dos_lagos(&p.lagos);
    if !lagos_pos.is_empty() {
        let v = por(&bytes3(&lagos_pos), &mut bin);
        let n: Vec<[f32; 3]> = lagos_pos.iter().map(|_| [0.0, 1.0, 0.0]).collect();
        let vn = por(&bytes3(&n), &mut bin);
        let (mn, mx) = limites(&lagos_pos);
        let k = acessores.len();
        acessores.push(json!({"bufferView": v, "componentType": 5126, "count": lagos_pos.len(), "type": "VEC3", "min": mn, "max": mx}));
        acessores.push(json!({"bufferView": vn, "componentType": 5126, "count": n.len(), "type": "VEC3"}));
        if materiais.len() < 2 {
            let c = hex(pal.agua);
            materiais.push(json!({"name": "agua", "pbrMetallicRoughness": {"baseColorFactor": [c[0], c[1], c[2], 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.25}}));
        }
        malhas.push(json!({"name": "lagos", "primitives": [{"attributes": {"POSITION": k, "NORMAL": k + 1}, "material": 1, "mode": 4}]}));
        nos.push(json!({"name": "lagos", "mesh": malhas.len() - 1}));
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let filhos: Vec<usize> = (1..=nos.len()).collect();
    let mut todos = vec![json!({"name": "terreno", "children": filhos})];
    todos.extend(nos);
    let doc = json!({
        "asset": {"version": "2.0", "generator": "Criador de Cena 3D (terreno)"},
        "scene": 0, "scenes": [{"nodes": [0]}], "nodes": todos, "meshes": malhas, "materials": materiais,
        "accessors": acessores, "bufferViews": vistas, "buffers": [{"byteLength": bin.len()}],
    });
    let mut texto = serde_json::to_vec(&doc).unwrap_or_default();
    while texto.len() % 4 != 0 {
        texto.push(b' ');
    }
    let total = 12 + 8 + texto.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(texto.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    glb.extend_from_slice(&texto);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    glb.extend_from_slice(&bin);
    Pronto { glb, triangulos, menor, maior }
}

/// Assinatura curta do pedido, para o nome do arquivo (pedido igual = arquivo igual).
pub fn assinatura(p: &Pedido) -> String {
    let texto = p.para_json().to_string();
    let mut h: u32 = 0x811c_9dc5;
    for b in texto.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mesmo_pedido_mesmo_terreno_e_glb_valido() {
        let p = Pedido::de_json(&json!({"tipo": "ilha", "tamanho": 60, "semente": 4})).unwrap();
        let a = gerar(&p);
        let b = gerar(&p);
        assert_eq!(a.glb, b.glb);
        assert_eq!(&a.glb[0..4], b"glTF");
        assert_eq!(u32::from_le_bytes(a.glb[8..12].try_into().unwrap()) as usize, a.glb.len());
        // a ilha tem terra acima da água e fundo abaixo dela
        assert!(a.menor < 0.0 && a.maior > 1.0, "{} {}", a.menor, a.maior);
        let outro = gerar(&Pedido::de_json(&json!({"tipo": "ilha", "tamanho": 60, "semente": 5})).unwrap());
        assert_ne!(a.glb, outro.glb);
    }

    #[test]
    fn estrada_fica_nivelada_de_lado_e_plato_fica_plano() {
        let p = Pedido::de_json(&json!({
            "tipo": "colinas", "tamanho": 100, "relevo": 12, "semente": 2,
            "caminhos": [{"pontos": [[-40, 0], [40, 0]], "largura": 6, "tipo": "asfalto"}],
            "platos": [{"centro": [20, 30], "raio": 8, "altura": 5}],
        }))
        .unwrap();
        // dois pontos na mesma "fatia" da estrada têm a mesma altura (ela não tomba de lado)
        let (a, ta) = p.altura(10.0, -2.0);
        let (b, tb) = p.altura(10.0, 2.0);
        assert!((a - b).abs() < 1e-4, "{a} {b}");
        assert_eq!(ta, Some("asfalto"));
        assert_eq!(tb, Some("asfalto"));
        assert_eq!(p.altura(10.0, 30.0).1, None);
        // dentro do platô a altura é a pedida
        assert!((p.altura(20.0, 30.0).0 - 5.0).abs() < 1e-4);
        assert!((p.altura(24.0, 33.0).0 - 5.0).abs() < 1e-4);
    }

    #[test]
    fn superficie_e_a_dos_triangulos_e_a_estrada_deita_no_chao() {
        let mut p = Pedido::de_json(&json!({"tipo": "montanhas", "tamanho": 120, "relevo": 40, "semente": 5, "celula": 3})).unwrap();
        let mut g = grade(&p);
        // nos pontos da grade, a superfície é a própria altura
        for (i, j) in [(0, 0), (3, 7), (10, 11), (g.nx, g.ny)] {
            let (x, y) = (g.x0 + i as f32 * g.dx, g.y0 + j as f32 * g.dy);
            assert!((g.superficie(x, y) - g.h[g.indice(i, j)]).abs() < 1e-3);
        }
        // estrada estreita (4 m, menor que dois quadrados) atravessando morro de lado, depois o pincel passa por cima
        let c = Caminho::novo(vec![[-50.0, -20.0], [-10.0, 5.0], [30.0, -15.0], [50.0, 20.0]], 4.0, "terra");
        g.estrada(&c, None);
        p.caminhos.push(c);
        g.pincelar(Pincel::Subir, 0.0, 0.0, 15.0, 6.0, 0.0);
        // como o `guardar` do esculpir: depois do pincel a estrada segura o leito de novo
        let c = p.caminhos[0].clone();
        g.estrada(&c, None);
        let m = malha(&p, &g, true);
        let chao = g.nx * g.ny * 6;
        assert!(m.pos.len() > chao);
        let mut pior = (f32::MAX, f32::MIN);
        // os cantos e também o meio de cada triângulo e de cada lado (onde o chão poderia furar a faixa)
        for t in m.pos[chao..].chunks(3) {
            let mut amostras = t.to_vec();
            amostras.push([(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0]);
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                amostras.push([(t[a][0] + t[b][0]) / 2.0, (t[a][1] + t[b][1]) / 2.0, (t[a][2] + t[b][2]) / 2.0]);
            }
            for q in amostras {
                let d = q[1] - g.superficie(q[0], -q[2]);
                pior = (pior.0.min(d), pior.1.max(d));
            }
        }
        // cada ponto da faixa fica rente: nem enterrado, nem no ar
        assert!(pior.0 > -0.001 && pior.1 < 0.2, "faixa fora do chão: {pior:?}");
    }

    #[test]
    fn tipo_errado_avisa() {
        assert!(Pedido::de_json(&json!({"tipo": "lua"})).is_err());
        assert_eq!(Pedido::de_json(&json!({"tipo": "Planície"})).unwrap().tipo, "planicie");
    }
}
