//! Cenários prontos e montagem rápida.
//!
//! - Biblioteca de cenários (`cenarios/*.cena` + foto): os lugares dos kits do Polyfork já montados e os que
//!   você guardar. Um cenário abre como CENA NOVA (cópia; o modelo nunca é mexido) ou é juntado à cena aberta.
//! - Ferramentas para a IA montar um lugar em poucos passos: criar_terreno, espalhar (floresta, pedras, mato),
//!   fileira (postes, cercas, árvores de rua) e altura_do_chao.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy::prelude::*;
use serde_json::{json, Value};

use crate::cena::{arredonda, Cena, Peca};
use crate::config::Config;
use crate::estado::{Doc, Registro};
use crate::mcp::{num, texto, Contexto, FotosPendentes, Resposta};
use crate::mundo::{descendentes, Chao, CHAO_Y};

pub const GUIA: &str = include_str!("../../CENARIOS.md");

// ================================================================ biblioteca

#[derive(Clone, Debug)]
pub struct Info {
    pub arquivo: PathBuf,
    pub nome: String,
    pub categoria: String,
    pub descricao: String,
    pub pecas: usize,
    pub tamanho: [f32; 2],
    pub foto: Option<PathBuf>,
}

impl Info {
    pub fn para_json(&self) -> Value {
        json!({
            "nome": self.nome, "categoria": self.categoria, "descricao": self.descricao, "pecas": self.pecas,
            "tamanho_m": self.tamanho, "arquivo": self.arquivo.display().to_string(),
            "foto": self.foto.as_ref().map(|f| f.display().to_string()),
        })
    }
}

#[derive(Resource, Default)]
pub struct Cenarios {
    pub aberto: bool,
    pub lista: Vec<Info>,
    pub lida: bool,
    pub categoria: String,
    pub busca: String,
    pub nome_novo: String,
    pub categoria_nova: String,
    pub descricao_nova: String,
    pub aviso: String,
}

/// Fotos que vão para um arquivo (a foto do cenário guardado).
#[derive(Resource, Default, Clone)]
pub struct FotosCenario(pub std::sync::Arc<Mutex<Vec<(Receiver<Resposta>, PathBuf)>>>);

#[derive(bevy::ecs::system::SystemParam)]
pub struct CenariosUi<'w> {
    pub lib: ResMut<'w, Cenarios>,
    pub fotos: ResMut<'w, FotosPendentes>,
    pub para_arquivo: Res<'w, FotosCenario>,
    pub inicio: ResMut<'w, crate::inicio::EstadoInicio>,
}

pub fn pasta(config: &Config) -> PathBuf {
    PathBuf::from(&config.pasta_cenarios)
}

fn ler_info(arquivo: &Path) -> Option<Info> {
    let v: Value = serde_json::from_slice(&std::fs::read(arquivo).ok()?).ok()?;
    let c = v.get("cenario");
    let txt = |k: &str| c.and_then(|c| c.get(k)).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let foto = arquivo.with_extension("png");
    let tamanho = c
        .and_then(|c| c.get("tamanho"))
        .and_then(|t| t.as_array())
        .map(|t| [t.first().and_then(|x| x.as_f64()).unwrap_or(0.0) as f32, t.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32])
        .unwrap_or([0.0, 0.0]);
    Some(Info {
        arquivo: arquivo.to_path_buf(),
        nome: v.get("nome").and_then(|x| x.as_str()).filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| arquivo.file_stem().unwrap_or_default().to_string_lossy().to_string()),
        categoria: Some(txt("categoria")).filter(|t| !t.is_empty()).unwrap_or_else(|| "Meus cenários".into()),
        descricao: txt("descricao"),
        pecas: v.pointer("/mundo/pecas").and_then(|p| p.as_array()).map(|p| p.len()).unwrap_or(0),
        tamanho,
        foto: foto.exists().then_some(foto),
    })
}

pub fn listar(config: &Config) -> Vec<Info> {
    let mut v: Vec<Info> = std::fs::read_dir(pasta(config))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "cena"))
        .filter_map(|p| ler_info(&p))
        .collect();
    v.sort_by(|a, b| (a.categoria.to_lowercase(), a.nome.to_lowercase()).cmp(&(b.categoria.to_lowercase(), b.nome.to_lowercase())));
    v
}

fn sem_acento(t: &str) -> String {
    t.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

pub fn slug(t: &str) -> String {
    let s: String = sem_acento(t).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let partes: Vec<&str> = s.split('-').filter(|p| !p.is_empty()).collect();
    if partes.is_empty() { "cenario".into() } else { partes.join("-") }
}

/// Acha um cenário pelo nome, pelo nome do arquivo ou por um pedaço do nome.
pub fn achar(config: &Config, nome: &str) -> Result<Info, String> {
    let lista = listar(config);
    let alvo = slug(nome);
    let stem = |i: &Info| i.arquivo.file_stem().unwrap_or_default().to_string_lossy().to_string();
    if let Some(i) = lista.iter().find(|i| slug(&i.nome) == alvo || stem(i) == alvo || i.arquivo.display().to_string() == nome) {
        return Ok(i.clone());
    }
    let parecidos: Vec<&Info> = lista.iter().filter(|i| slug(&i.nome).contains(&alvo) || stem(i).contains(&alvo)).collect();
    match parecidos.len() {
        1 => Ok(parecidos[0].clone()),
        0 => Err(format!("não achei o cenário '{nome}'; veja listar_cenarios")),
        _ => Err(format!("'{nome}' serve para vários: {}", parecidos.iter().map(|i| i.nome.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

fn caminho_livre(pasta: &Path, base: &str) -> PathBuf {
    let primeiro = pasta.join(format!("{base}.cena"));
    if !primeiro.exists() {
        return primeiro;
    }
    (2..).map(|n| pasta.join(format!("{base}-{n}.cena"))).find(|p| !p.exists()).unwrap()
}

/// Abre o cenário como cena nova (uma cópia na pasta das cenas; o cenário guardado não é mexido).
pub fn abrir_como_nova(info: &Info, nome_da_cena: Option<&str>, doc: &mut Doc, config: &mut Config) -> Result<PathBuf, String> {
    let mut cena = Cena::ler(&info.arquivo)?;
    if let Some(n) = nome_da_cena.filter(|n| !n.trim().is_empty()) {
        cena.nome = n.trim().to_string();
    }
    if let Some(c) = cena.extra.remove("cenario") {
        cena.extra.insert("veio_do_cenario".into(), json!({"nome": info.nome, "categoria": c.get("categoria"), "licenca": c.get("licenca"), "fonte": c.get("fonte")}));
    }
    let destino = caminho_livre(Path::new(&config.pasta_cenas), &slug(&cena.nome));
    cena.salvar(&destino)?;
    if doc.modificado() {
        let _ = doc.salvar();
    }
    doc.trocar(cena, destino.clone());
    config.cena_inicial = destino.display().to_string();
    let _ = config.salvar();
    Ok(destino)
}

/// Junta as peças do cenário à cena aberta, com o centro do cenário em `onde` e girado em volta do Z.
pub fn juntar(info: &Info, doc: &mut Doc, onde: [f32; 3], giro: f32, agrupar: bool) -> Result<Vec<String>, String> {
    let origem = Cena::ler(&info.arquivo)?;
    let centro = origem
        .extra
        .get("cenario")
        .and_then(|c| c.get("centro"))
        .and_then(|c| c.as_array())
        .map(|c| [c.first().and_then(|x| x.as_f64()).unwrap_or(0.0) as f32, c.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32])
        .unwrap_or([0.0, 0.0]);
    let (s, c) = giro.to_radians().sin_cos();
    let mut ids = vec![];
    doc.editar(|cena| {
        let grupo = agrupar.then(|| cena.novo_grupo());
        for mut p in origem.mundo.pecas.clone() {
            let (x, y) = (p.pos[0] - centro[0], p.pos[1] - centro[1]);
            p.pos = [arredonda(onde[0] + x * c - y * s), arredonda(onde[1] + x * s + y * c), arredonda(p.pos[2] + onde[2])];
            p.giro[2] = arredonda(p.giro[2] + giro);
            p.id = cena.novo_id();
            p.ficha = None;
            if grupo.is_some() {
                p.grupo = grupo.clone();
            }
            ids.push(p.id.clone());
            cena.mundo.pecas.push(p);
        }
        // um cenário com terreno próprio esconde o chão liso da janela
        if origem.mundo.extra.get("chao") == Some(&json!(false)) {
            cena.mundo.extra.insert("chao".into(), json!(false));
        }
    });
    Ok(ids)
}

/// Guarda a cena aberta na biblioteca de cenários.
pub fn guardar(doc: &Doc, config: &Config, nome: &str, categoria: &str, descricao: &str, substituir: bool) -> Result<PathBuf, String> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err("dê um nome ao cenário".into());
    }
    let pasta = pasta(config);
    std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
    let destino = pasta.join(format!("{}.cena", slug(nome)));
    if destino.exists() && !substituir {
        return Err(format!("já existe um cenário '{nome}'; use outro nome ou substituir=true"));
    }
    let mut cena = doc.cena.clone();
    cena.nome = nome.to_string();
    // o cenário é o lugar: planos e ligação com o Blender ficam na cena de origem
    cena.planos.clear();
    cena.blender.clear();
    cena.extra.remove("veio_do_cenario");
    let fixas: Vec<&Peca> = cena.mundo.pecas.iter().filter(|p| !eh_terreno(p)).collect();
    let (mut mn, mut mx) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &fixas {
        for k in 0..2 {
            mn[k] = mn[k].min(p.pos[k]);
            mx[k] = mx[k].max(p.pos[k]);
        }
    }
    if fixas.is_empty() {
        (mn, mx) = ([0.0; 2], [0.0; 2]);
    }
    cena.extra.insert(
        "cenario".into(),
        json!({
            "categoria": if categoria.trim().is_empty() { "Meus cenários" } else { categoria.trim() },
            "descricao": descricao.trim(),
            "centro": [arredonda((mn[0] + mx[0]) * 0.5), arredonda((mn[1] + mx[1]) * 0.5), 0.0],
            "tamanho": [arredonda(mx[0] - mn[0]), arredonda(mx[1] - mn[1])],
        }),
    );
    cena.salvar(&destino)?;
    Ok(destino)
}

/// Pede uma foto pela câmera atual e grava no arquivo.
pub fn fotografar_para(arquivo: PathBuf, fotos: &mut FotosPendentes, para_arquivo: &FotosCenario) {
    let (tx, rx) = channel();
    fotos.0.push((tx, 0));
    if let Ok(mut v) = para_arquivo.0.lock() {
        v.push((rx, arquivo));
    }
}

pub fn guardar_fotos(para_arquivo: Res<FotosCenario>, mut lib: ResMut<Cenarios>) {
    let Ok(mut v) = para_arquivo.0.lock() else { return };
    if v.is_empty() {
        return;
    }
    let mut ficam = vec![];
    for (rx, arquivo) in v.drain(..) {
        match rx.try_recv() {
            Ok(r) => {
                for c in r.conteudo {
                    if let crate::mcp::Conteudo::Imagem { png_base64 } = c {
                        use base64::Engine;
                        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(png_base64) {
                            let _ = std::fs::write(&arquivo, bytes);
                            lib.lida = false;
                        }
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ficam.push((rx, arquivo)),
            Err(_) => {}
        }
    }
    *v = ficam;
}

/// O chão liso da janela some quando a cena tem terreno próprio (`mundo.chao = false`).
pub fn chao_da_cena(doc: Res<Doc>, mut chao: Query<(&mut Transform, &mut Visibility), With<Chao>>) {
    let quer = doc.cena.mundo.extra.get("chao") != Some(&json!(false));
    for (mut t, mut v) in &mut chao {
        let y = if quer { CHAO_Y } else { crate::mundo::ABAIXO_DE_TUDO * 5.0 };
        if (t.translation.y - y).abs() > 1e-3 {
            t.translation.y = y;
            *v = if quer { Visibility::Inherited } else { Visibility::Hidden };
        }
    }
}

// ================================================================ chão e áreas

pub fn eh_terreno(p: &Peca) -> bool {
    p.colecao.as_deref() == Some("Terreno") || p.modelo.contains("terrain") || p.modelo.contains("terreno") || p.extra.contains_key("terreno")
}

/// As entidades (malhas) das peças que servem de chão: as de `sobre`, ou os terrenos da cena.
fn entidades_do_chao(ctx: &Contexto, sobre: &[String]) -> Option<HashSet<Entity>> {
    let ids: Vec<String> = if sobre.is_empty() {
        ctx.doc.cena.mundo.pecas.iter().filter(|p| eh_terreno(p)).map(|p| p.id.clone()).collect()
    } else {
        sobre.to_vec()
    };
    if ids.is_empty() {
        return None;
    }
    let mut s = HashSet::new();
    for (e, id, _) in ctx.pecas.iter() {
        if ids.contains(&id.0) {
            s.extend(descendentes(e, &ctx.filhos));
        }
    }
    Some(s)
}

/// Altura (Z do Blender) e inclinação em graus do chão no ponto (x, y) do Blender. `so` = só estas malhas contam.
pub fn chao_em(ray_cast: &mut MeshRayCast, x: f32, y: f32, so: Option<&HashSet<Entity>>) -> Option<(f32, f32)> {
    let Some(so) = so else { return Some((0.0, 0.0)) };
    let filtro = |e: Entity| so.contains(&e);
    let cfg = MeshRayCastSettings::default().with_filter(&filtro).with_visibility(RayCastVisibility::Any).never_early_exit();
    let raio = Ray3d::new(Vec3::new(x, 2000.0, -y), Dir3::NEG_Y);
    let mut melhor: Option<(f32, f32)> = None;
    for (_, hit) in ray_cast.cast_ray(raio, &cfg) {
        let n = hit.normal.normalize_or_zero();
        if melhor.is_none_or(|m| hit.point.y > m.0) {
            melhor = Some((hit.point.y, n.y.abs().clamp(0.0, 1.0).acos().to_degrees()));
        }
    }
    melhor
}

/// O chão para a IA: sem `sobre`, vale a grade dos terrenos esculpíveis (o chão de verdade, mesmo antes de a janela
/// redesenhar); fora deles, ou com `sobre`, o raio na malha.
fn chao_ctx(ctx: &mut Contexto, pela_grade: bool, x: f32, y: f32, so: Option<&HashSet<Entity>>) -> Option<(f32, f32)> {
    if pela_grade {
        if let Some(c) = crate::esculpir::chao_da_grade(&mut ctx.escultura, &ctx.doc, x, y) {
            return Some(c);
        }
    }
    chao_em(&mut ctx.ray_cast, x, y, so)
}

/// Como `chao_em`, mas diz também qual malha foi achada (para saber de que peça é o chão).
pub fn chao_e_malha(ray_cast: &mut MeshRayCast, x: f32, y: f32, so: &HashSet<Entity>) -> Option<(f32, Entity)> {
    let filtro = |e: Entity| so.contains(&e);
    let cfg = MeshRayCastSettings::default().with_filter(&filtro).with_visibility(RayCastVisibility::Any).never_early_exit();
    let raio = Ray3d::new(Vec3::new(x, 2000.0, -y), Dir3::NEG_Y);
    let mut melhor: Option<(f32, Entity)> = None;
    for (e, hit) in ray_cast.cast_ray(raio, &cfg) {
        if melhor.is_none_or(|m| hit.point.y > m.0) {
            melhor = Some((hit.point.y, *e));
        }
    }
    melhor
}

fn ponto(v: Option<&Value>) -> Option<[f32; 2]> {
    let a = v?.as_array()?;
    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32])
}

fn pontos(v: Option<&Value>) -> Vec<[f32; 2]> {
    v.and_then(|v| v.as_array()).into_iter().flatten().filter_map(|p| ponto(Some(p))).collect()
}

#[derive(Clone, Debug)]
pub enum Area {
    Circulo([f32; 2], f32),
    Caixa([f32; 2], [f32; 2]),
    Poligono(Vec<[f32; 2]>),
    Caminho(Vec<[f32; 2]>, f32),
}

impl Area {
    pub fn de_json(v: &Value) -> Result<Area, String> {
        if let (Some(c), Some(r)) = (ponto(v.get("centro")), v.get("raio").and_then(|r| r.as_f64())) {
            return Ok(Area::Circulo(c, r as f32));
        }
        if let (Some(a), Some(b)) = (ponto(v.get("min")), ponto(v.get("max"))) {
            return Ok(Area::Caixa([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]));
        }
        let pol = pontos(v.get("poligono"));
        if pol.len() >= 3 {
            return Ok(Area::Poligono(pol));
        }
        let cam = pontos(v.get("caminho"));
        if cam.len() >= 2 {
            return Ok(Area::Caminho(cam, v.get("largura").and_then(|l| l.as_f64()).unwrap_or(4.0) as f32));
        }
        Err("área: use {centro:[x,y], raio} ou {min:[x,y], max:[x,y]} ou {poligono:[[x,y],...]} ou {caminho:[[x,y],...], largura}".into())
    }

    pub fn contem(&self, x: f32, y: f32) -> bool {
        match self {
            Area::Circulo(c, r) => (x - c[0]).powi(2) + (y - c[1]).powi(2) <= r * r,
            Area::Caixa(a, b) => x >= a[0] && x <= b[0] && y >= a[1] && y <= b[1],
            Area::Poligono(p) => {
                let mut dentro = false;
                let mut j = p.len() - 1;
                for i in 0..p.len() {
                    if (p[i][1] > y) != (p[j][1] > y) && x < (p[j][0] - p[i][0]) * (y - p[i][1]) / (p[j][1] - p[i][1]) + p[i][0] {
                        dentro = !dentro;
                    }
                    j = i;
                }
                dentro
            }
            Area::Caminho(p, largura) => distancia_da_linha(p, x, y) <= largura * 0.5,
        }
    }

    pub fn caixa(&self) -> ([f32; 2], [f32; 2]) {
        let de_pontos = |p: &[[f32; 2]], folga: f32| {
            let (mut a, mut b) = ([f32::MAX; 2], [f32::MIN; 2]);
            for q in p {
                for k in 0..2 {
                    a[k] = a[k].min(q[k] - folga);
                    b[k] = b[k].max(q[k] + folga);
                }
            }
            (a, b)
        };
        match self {
            Area::Circulo(c, r) => ([c[0] - r, c[1] - r], [c[0] + r, c[1] + r]),
            Area::Caixa(a, b) => (*a, *b),
            Area::Poligono(p) => de_pontos(p, 0.0),
            Area::Caminho(p, l) => de_pontos(p, l * 0.5),
        }
    }
}

fn distancia_da_linha(p: &[[f32; 2]], x: f32, y: f32) -> f32 {
    let mut melhor = f32::MAX;
    for w in p.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((x - a[0]) * dx + (y - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        melhor = melhor.min(((x - a[0] - dx * t).powi(2) + (y - a[1] - dy * t).powi(2)).sqrt());
    }
    melhor
}

/// Sorteio com semente (o mesmo pedido dá sempre o mesmo resultado).
pub struct Sorte(u64);

impl Sorte {
    pub fn nova(semente: u64) -> Sorte {
        Sorte(semente.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    pub fn proximo(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / 16_777_216.0
    }
    pub fn entre(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.proximo()
    }
}

struct Opcao {
    item: crate::catalogo::Item,
    peso: f32,
    escala: Option<[f32; 2]>,
}

fn opcoes(a: &Value, ctx: &Contexto) -> Result<Vec<Opcao>, String> {
    let mut v = vec![];
    let lista = match a.get("modelos") {
        Some(Value::Array(l)) => l.clone(),
        Some(Value::String(s)) => vec![json!(s)],
        _ => a.get("modelo").map(|m| vec![m.clone()]).unwrap_or_default(),
    };
    for m in lista {
        let (id, peso, escala) = match &m {
            Value::String(s) => (s.clone(), 1.0, None),
            Value::Object(_) => (
                m.get("modelo").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                m.get("peso").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                ponto(m.get("escala")),
            ),
            _ => return Err("modelos: lista de ids do catálogo ou de {modelo, peso, escala:[min,max]}".into()),
        };
        let item = ctx.catalogo.por_id(&id).cloned().ok_or_else(|| format!("modelo '{id}' não está no catálogo; use buscar_catalogo"))?;
        if item.converter {
            return Err(format!("'{id}' ainda não foi convertido: use importar_arquivo"));
        }
        v.push(Opcao { item, peso: peso.max(0.0001), escala });
    }
    if v.is_empty() {
        return Err("faltam os 'modelos' (ids do catálogo)".into());
    }
    Ok(v)
}

fn escolher<'a>(ops: &'a [Opcao], sorte: &mut Sorte) -> &'a Opcao {
    let total: f32 = ops.iter().map(|o| o.peso).sum();
    let mut alvo = sorte.proximo() * total;
    for o in ops {
        alvo -= o.peso;
        if alvo <= 0.0 {
            return o;
        }
    }
    &ops[ops.len() - 1]
}

fn faixa(v: Option<&Value>) -> Option<[f32; 2]> {
    match v? {
        Value::Number(n) => {
            let x = n.as_f64()? as f32;
            Some([x, x])
        }
        outro => ponto(Some(outro)),
    }
}

fn nova_peca(cena: &Cena, o: &Opcao, nome: Option<&str>, pos: [f32; 3], giro: f32, escala: f32, colecao: Option<&str>, grupo: Option<&str>) -> Peca {
    Peca {
        id: cena.novo_id(),
        nome: nome.map(String::from).unwrap_or_else(|| o.item.titulo.clone()),
        modelo: o.item.id.clone(),
        arquivo: o.item.arquivo.clone(),
        pos: [arredonda(pos[0]), arredonda(pos[1]), arredonda(pos[2])],
        giro: [0.0, 0.0, arredonda(giro)],
        escala: arredonda(escala),
        esticar: crate::cena::um3(),
        grupo: grupo.map(String::from),
        colecao: colecao.map(String::from),
        notas: String::new(),
        ficha: None,
        pose: None,
        extra: Default::default(),
    }
}

// ================================================================ MCP

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    let area = "{centro:[x,y], raio} ou {min:[x,y], max:[x,y]} ou {poligono:[[x,y],...]} ou {caminho:[[x,y],...], largura}";
    json!([
        {"name":"guia_cenarios","description":"LEIA ANTES de montar um lugar: o plano de ação para criar um cenário rápido (terreno, estradas, construções, natureza, clima, conferir e guardar), com receitas de floresta, planície, floresta com rua e cidade.",
         "inputSchema":{"type":"object","properties":{}}},
        {"name":"listar_cenarios","description":"Cenários prontos da biblioteca: os lugares dos kits do Polyfork já montados (acampamento com lago, vila medieval, floresta, escritório, cidade...) e os guardados aqui. Devolve nome, categoria, descrição, peças, tamanho e foto.",
         "inputSchema":{"type":"object","properties":{"texto":{"type":"string","description":"filtra pelo nome ou categoria"}}}},
        {"name":"usar_cenario","description":"Usa um cenário pronto. modo 'nova' (padrão): abre uma CÓPIA como cena nova (o cenário guardado não muda). modo 'juntar': põe as peças do cenário na cena aberta, com o centro em x,y (z soma na altura) e girado; serve para repetir um lugar várias vezes ou juntar dois.",
         "inputSchema":{"type":"object","required":["nome"],"properties":{
            "nome":{"type":"string","description":"nome do cenário (ou um pedaço)"},
            "modo":{"type":"string","enum":["nova","juntar"]},
            "nome_da_cena":{"type":"string","description":"modo nova: nome da cena criada"},
            "x":num("modo juntar: metros"),"y":num("metros"),"z":num("metros a somar na altura"),"giro":num("graus em volta do Z"),
            "agrupar":{"type":"boolean","description":"modo juntar: as peças ficam num grupo só (padrão true)"}}}},
        {"name":"guardar_cenario","description":"Guarda a cena aberta na biblioteca de cenários, com uma foto pela câmera atual (enquadre antes com `camera`). Planos e ligação com o Blender não vão junto.",
         "inputSchema":{"type":"object","required":["nome"],"properties":{
            "nome":{"type":"string"},"categoria":{"type":"string","description":"ex.: Florestas, Cidades, Planícies, Interiores"},
            "descricao":{"type":"string"},"substituir":{"type":"boolean"},"foto":{"type":"boolean","description":"padrão true"}}}},
        {"name":"criar_terreno","description":"Faz um terreno novo por conta (ruído com semente) e põe na cena no ponto 0,0: vira um modelo low poly com cor por triângulo, que também vai para o Blender. Estradas (caminhos) ficam niveladas e pintadas; platôs são áreas planas para construir. Com o mesmo 'nome', troca o terreno que já está na cena. O chão liso da janela some. Depois use altura_do_chao e espalhar.",
         "inputSchema":{"type":"object","properties":{
            "nome":{"type":"string","description":"ex.: 'Floresta do rio' (padrão: Terreno)"},
            "tipo":{"type":"string","enum":["planicie","colinas","montanhas","vale","ilha","praia"]},
            "mapa":{"type":"object","description":"terreno de um MAPA DE ALTURA (imagem cinza): {arquivo: caminho do PNG 8/16 bits ou RAW 16 bits quadrado, baixo: metros do preto, alto: metros do branco}. A imagem cobre o 'tamanho' inteiro (topo da imagem = fundo, +Y). Com mapa, 'tipo' e 'relevo' não valem. A imagem é copiada para meus-modelos/terrenos/mapas."},
            "tamanho":{"description":"metros: um número ou [x, y] (padrão 120)"},
            "relevo":num("altura do relevo em metros (planície 0.8, colinas 8, montanhas 35)"),
            "semente":{"type":"integer","description":"outro número = outro terreno"},
            "agua":{"description":"nível da água em metros (Z), true = 0, false = sem água"},
            "paleta":{"type":"string","enum":["verao","outono","inverno","seca","deserto","tropical","cartoon"]},
            "caminhos":{"type":"array","description":"estradas e trilhas: [{pontos:[[x,y],...], largura, tipo: terra|asfalto|pedra|areia}]"},
            "platos":{"type":"array","description":"áreas planas: [{centro:[x,y], raio, altura}] (sem altura = a do terreno ali)"},
            "celula":num("tamanho do triângulo em metros (padrão: tamanho/80)")}}},
        {"name":"altura_do_chao","description":"Altura (Z) e inclinação do terreno em pontos, ou numa grade (min, max, passo): para saber onde é plano, onde é água e onde é morro antes de pôr coisas. Só os terrenos contam (ou as peças de 'sobre'); sem terreno a altura é 0.",
         "inputSchema":{"type":"object","properties":{
            "pontos":{"type":"array","description":"[[x,y],...]"},
            "min":{"type":"array"},"max":{"type":"array"},"passo":num("metros entre os pontos da grade"),
            "sobre":{"type":"array","items":{"type":"string"},"description":"ids das peças que servem de chão"}}}},
        {"name":"espalhar","description":"Espalha muitas cópias de modelos numa área, de uma vez (floresta, pedras, mato, carros num pátio): sorteia lugar, giro e tamanho, assenta cada uma no terreno e respeita a distância mínima. Um passo só no desfazer. Com a mesma semente o resultado é igual.",
         "inputSchema":{"type":"object","required":["modelos","area","quantidade"],"properties":{
            "modelos":{"type":"array","description":"ids do catálogo, ou {modelo, peso, escala:[min,max]} para uns aparecerem mais"},
            "area":{"type":"object","description":area},
            "quantidade":{"type":"integer","description":"quantas tentar pôr (até 3000)"},
            "distancia":num("metros entre uma e outra, no mínimo (padrão 2)"),
            "evitar":{"type":"array","description":format!("áreas onde não pôr (estrada, clareira, casa): lista de {area}")},
            "longe_de_pecas":num("metros de distância das peças que já estão na cena (0 = não olha)"),
            "altura":{"type":"array","description":"[min, max] do Z do chão onde pode pôr (ex.: [0.3, 99] para não pôr na água)"},
            "inclinacao_max":num("graus: não põe em barranco mais inclinado que isso (padrão 35)"),
            "giro":{"description":"'livre' (padrão), 'grade' (0/90/180/270) ou um número fixo em graus"},
            "escala":{"description":"um número ou [min, max] (padrão [0.85, 1.15])"},
            "afundar":num("metros para enterrar a base (árvore em barranco: 0.1)"),
            "semente":{"type":"integer"},
            "sobre":{"type":"array","items":{"type":"string"},"description":"ids das peças que servem de chão (padrão: os terrenos)"},
            "colecao":{"type":"string"},"grupo":{"type":"boolean","description":"todas num grupo (padrão false)"},"nome":{"type":"string"}}}},
        {"name":"fileira","description":"Põe modelos em fila ao longo de uma linha (postes, cercas, árvores de rua, casas de frente para a rua), no espaçamento pedido, assentados no terreno e virados para acompanhar a linha.",
         "inputSchema":{"type":"object","required":["modelos","pontos","espacamento"],"properties":{
            "modelos":{"type":"array","description":"ids do catálogo (vários = vão alternando; com peso, sorteia)"},
            "pontos":{"type":"array","description":"a linha: [[x,y],[x,y],...]"},
            "espacamento":num("metros entre uma peça e a outra"),
            "lado":num("metros para o lado da linha: positivo = esquerda de quem anda nela, negativo = direita"),
            "dos_dois_lados":{"type":"boolean","description":"repete do outro lado (espelhado)"},
            "giro":num("graus a mais em cada peça (0 = o X da peça segue a linha; 90 = a frente olha para a linha vinda da esquerda)"),
            "olhar_para_a_linha":{"type":"boolean","description":"vira a frente de cada peça para a linha (casas de frente para a rua)"},
            "sortear":{"type":"boolean","description":"sorteia o modelo em vez de alternar"},
            "escala":{"description":"um número ou [min, max]"},
            "semente":{"type":"integer"},"sobre":{"type":"array","items":{"type":"string"}},
            "colecao":{"type":"string"},"grupo":{"type":"boolean"},"nome":{"type":"string"}}}},
        {"name":"firmeza","description":"Firmeza do chão de 0 a 100 % (padrão 100 = nada afunda). Carros e pessoas que andam por uma trilha em cima afundam (1 - firmeza)² × a própria altura: 80 % = neve fofa (uma van de 1,7 m afunda ~7 cm), 50 % = lama funda (~42 cm), 0 % = atravessa o chão. O Blender recebe o mesmo. Sem 'id'/'ids' muda os terrenos da cena.",
         "inputSchema":{"type":"object","required":["valor"],"properties":{
            "valor":num("0 a 100 (%)"),
            "id":{"type":"string"},"ids":{"type":"array","items":{"type":"string"}}}}},
        crate::miudezas::ferramenta(),
        crate::areas::ferramenta()
    ])
}

pub const NOMES: &[&str] = &["guia_cenarios", "listar_cenarios", "usar_cenario", "guardar_cenario", "criar_terreno", "altura_do_chao", "espalhar", "fileira", "firmeza", "coisas_no_chao", "area_do_chao"];

fn lista_de_textos(v: Option<&Value>) -> Vec<String> {
    v.and_then(|v| v.as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}


/// Faz um terreno novo (por conta, ou de um mapa de altura) e põe na cena. Usado pela IA e pela janela do mapa.
pub fn criar_terreno(a: &Value, doc: &mut Doc, catalogo: &mut crate::catalogo::Catalogo, config: &Config, registro: &mut Registro) -> Result<Value, String> {

            let pasta = PathBuf::from(config.pastas_meus_modelos.first().ok_or("falta a pasta dos seus modelos nas configurações")?).join("terrenos");
            // o mapa de altura é copiado para a pasta dos terrenos (a cena não depende do arquivo original)
            let mut a = a.clone();
            if let Some(arq) = a.get("mapa").and_then(|m| m.get("arquivo")).and_then(|v| v.as_str()).map(String::from) {
                let dentro = Path::new(&arq).starts_with(pasta.join("mapas"));
                if !dentro {
                    a["mapa"]["arquivo"] = json!(crate::terreno::guardar_mapa(&arq, &pasta.join("mapas"))?);
                }
            }
            let a = &a;
            let pedido = crate::terreno::Pedido::de_json(a)?;
            let nome = texto(a, "nome").unwrap_or("Terreno").to_string();
            let pronto = crate::terreno::gerar(&pedido);
            std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
            let stem = format!("terreno-{}--{}", slug(&nome), crate::terreno::assinatura(&pedido));
            let arquivo = pasta.join(format!("{stem}.glb"));
            std::fs::write(&arquivo, &pronto.glb).map_err(|e| e.to_string())?;
            *catalogo = crate::catalogo::Catalogo::carregar_com(&config);
            let modelo = format!("meus/{stem}");
            let arq = arquivo.display().to_string();
            let mut id = String::new();
            let mut trocou = false;
            let guardado = pedido.para_json();
            doc.editar(|c| {
                if let Some(p) = c.mundo.pecas.iter_mut().find(|p| p.nome == nome && eh_terreno(p)) {
                    p.modelo = modelo.clone();
                    p.arquivo = arq.clone();
                    p.extra.insert("terreno".into(), guardado.clone());
                    id = p.id.clone();
                    trocou = true;
                } else {
                    id = c.novo_id();
                    let mut extra = serde_json::Map::new();
                    extra.insert("terreno".into(), guardado.clone());
                    c.mundo.pecas.insert(
                        0,
                        Peca {
                            id: id.clone(),
                            nome: nome.clone(),
                            modelo: modelo.clone(),
                            arquivo: arq.clone(),
                            pos: [0.0; 3],
                            giro: [0.0; 3],
                            escala: 1.0,
                            esticar: crate::cena::um3(),
                            grupo: None,
                            colecao: Some("Terreno".into()),
                            notas: String::new(),
                            ficha: None,
                            pose: None,
                            extra,
                        },
                    );
                }
                c.mundo.extra.insert("chao".into(), json!(false));
            });
            registro.add(format!("IA {} o terreno {nome}", if trocou { "trocou" } else { "criou" }));
            Ok(json!({
                "id": id, "modelo": modelo, "trocou_o_anterior": trocou, "triangulos": pronto.triangulos,
                "tamanho_m": pedido.tamanho, "altura_menor": arredonda(pronto.menor), "altura_maior": arredonda(pronto.maior),
                "agua": pedido.agua, "dica": "o modelo carrega em 1 a 2 segundos; depois use altura_do_chao, espalhar e foto",
            }))
        }

pub fn executar(f: &str, a: &Value, ctx: &mut Contexto, fotos_cenario: &FotosCenario) -> Resposta {
    let r: Result<Resposta, String> = (|| match f {
        "guia_cenarios" => Ok(Resposta::texto(GUIA)),
        "listar_cenarios" => {
            let filtro = texto(a, "texto").map(slug).unwrap_or_default();
            let lista: Vec<Value> = listar(&ctx.config)
                .iter()
                .filter(|i| filtro.is_empty() || slug(&i.nome).contains(&filtro) || slug(&i.categoria).contains(&filtro))
                .map(|i| i.para_json())
                .collect();
            Ok(Resposta::json(json!({"pasta": ctx.config.pasta_cenarios, "cenarios": lista})))
        }
        "usar_cenario" => {
            let info = achar(&ctx.config, texto(a, "nome").ok_or("falta 'nome'")?)?;
            if texto(a, "modo").unwrap_or("nova") == "juntar" {
                let onde = [num(a, "x").unwrap_or(0.0), num(a, "y").unwrap_or(0.0), num(a, "z").unwrap_or(0.0)];
                let agrupar = a.get("agrupar").and_then(|v| v.as_bool()).unwrap_or(true);
                let ids = juntar(&info, &mut ctx.doc, onde, num(a, "giro").unwrap_or(0.0), agrupar)?;
                ctx.registro.add(format!("IA juntou o cenário {} ({} peças)", info.nome, ids.len()));
                Ok(Resposta::json(json!({"juntado": info.nome, "pecas": ids.len(), "primeiro_id": ids.first(), "ultimo_id": ids.last()})))
            } else {
                let destino = abrir_como_nova(&info, texto(a, "nome_da_cena"), &mut ctx.doc, &mut ctx.config)?;
                ctx.selecao.so(None);
                ctx.modo.0 = crate::estado::Modo::Normal;
                ctx.registro.add(format!("IA abriu o cenário {} como cena nova", info.nome));
                Ok(Resposta::json(json!({
                    "cena": destino.display().to_string(), "pecas": ctx.doc.cena.mundo.pecas.len(), "tamanho_m": info.tamanho,
                    "dica": "os modelos carregam em alguns segundos; use camera e foto para ver",
                })))
            }
        }
        "guardar_cenario" => {
            let nome = texto(a, "nome").ok_or("falta 'nome'")?;
            let destino = guardar(&ctx.doc, &ctx.config, nome, texto(a, "categoria").unwrap_or(""), texto(a, "descricao").unwrap_or(""), a.get("substituir").and_then(|v| v.as_bool()).unwrap_or(false))?;
            if a.get("foto").and_then(|v| v.as_bool()).unwrap_or(true) {
                fotografar_para(destino.with_extension("png"), &mut ctx.fotos, fotos_cenario);
            }
            ctx.registro.add(format!("IA guardou o cenário {nome}"));
            Ok(Resposta::texto(format!("cenário guardado em {}", destino.display())))
        }
        "criar_terreno" => {
            let v = criar_terreno(a, &mut ctx.doc, &mut ctx.catalogo, &ctx.config, &mut ctx.registro)?;
            Ok(Resposta::json(v))
        }
        "altura_do_chao" => {
            let so = entidades_do_chao(ctx, &lista_de_textos(a.get("sobre")));
            let pela_grade = lista_de_textos(a.get("sobre")).is_empty();
            let r1 = |v: f32| (v as f64 * 10.0).round() / 10.0;
            let ps = pontos(a.get("pontos"));
            if !ps.is_empty() {
                let v: Vec<Value> = ps
                    .iter()
                    .map(|p| match chao_ctx(ctx, pela_grade, p[0], p[1], so.as_ref()) {
                        Some((z, inc)) => json!({"x": p[0], "y": p[1], "z": arredonda(z), "inclinacao": r1(inc)}),
                        None => json!({"x": p[0], "y": p[1], "z": null, "fora_do_terreno": true}),
                    })
                    .collect();
                return Ok(Resposta::json(json!({"pontos": v, "tem_terreno": so.is_some()})));
            }
            let (mn, mx) = (ponto(a.get("min")).ok_or("dê 'pontos' ou 'min', 'max' e 'passo'")?, ponto(a.get("max")).ok_or("falta 'max'")?);
            let mut passo = num(a, "passo").unwrap_or(((mx[0] - mn[0]).max(mx[1] - mn[1]) / 20.0).max(1.0)).max(0.25);
            while ((mx[0] - mn[0]) / passo + 1.0) * ((mx[1] - mn[1]) / passo + 1.0) > 2500.0 {
                passo *= 1.5;
            }
            // linhas do fundo (Y maior) para a frente, como um mapa visto de cima
            let mut linhas = vec![];
            let (mut menor, mut maior) = (f32::MAX, f32::MIN);
            let mut y = mx[1];
            while y >= mn[1] - 1e-3 {
                let mut linha = vec![];
                let mut x = mn[0];
                while x <= mx[0] + 1e-3 {
                    match chao_ctx(ctx, pela_grade, x, y, so.as_ref()) {
                        Some((z, _)) => {
                            menor = menor.min(z);
                            maior = maior.max(z);
                            linha.push(json!(r1(z)));
                        }
                        None => linha.push(Value::Null),
                    }
                    x += passo;
                }
                linhas.push(json!({"y": arredonda(y), "z": linha}));
                y -= passo;
            }
            Ok(Resposta::json(json!({
                "x_de": mn[0], "passo": arredonda(passo), "linhas": linhas, "tem_terreno": so.is_some(),
                "menor": if menor <= maior { json!(arredonda(menor)) } else { Value::Null }, "maior": if menor <= maior { json!(arredonda(maior)) } else { Value::Null },
                "como_ler": "cada linha é um Y (do fundo para a frente); os valores são o Z de x_de em diante, de passo em passo; null = fora do terreno",
            })))
        }
        "espalhar" => {
            let ops = opcoes(a, ctx)?;
            let area = Area::de_json(a.get("area").ok_or("falta 'area'")?)?;
            let evitar: Vec<Area> = a.get("evitar").and_then(|v| v.as_array()).into_iter().flatten().map(Area::de_json).collect::<Result<_, _>>()?;
            let quantidade = a.get("quantidade").and_then(|v| v.as_u64()).ok_or("falta 'quantidade'")?.min(3000) as usize;
            let distancia = num(a, "distancia").unwrap_or(2.0).max(0.0);
            let longe = num(a, "longe_de_pecas").unwrap_or(0.0);
            let alturas = ponto(a.get("altura"));
            let inc_max = num(a, "inclinacao_max").unwrap_or(35.0);
            let escala = faixa(a.get("escala")).unwrap_or([0.85, 1.15]);
            let afundar = num(a, "afundar").unwrap_or(0.0);
            let mut sorte = Sorte::nova(a.get("semente").and_then(|v| v.as_u64()).unwrap_or(1));
            let so = entidades_do_chao(ctx, &lista_de_textos(a.get("sobre")));
            let pela_grade = lista_de_textos(a.get("sobre")).is_empty();
            let outras: Vec<[f32; 2]> = if longe > 0.0 { ctx.doc.cena.mundo.pecas.iter().filter(|p| !eh_terreno(p)).map(|p| [p.pos[0], p.pos[1]]).collect() } else { vec![] };
            let (mn, mx) = area.caixa();
            let mut postos: Vec<([f32; 3], f32, f32, usize)> = vec![];
            let (mut fora, mut agua, mut barranco) = (0, 0, 0);
            let mut tentativas = 0;
            while postos.len() < quantidade && tentativas < quantidade * 40 + 200 {
                tentativas += 1;
                let (x, y) = (sorte.entre(mn[0], mx[0]), sorte.entre(mn[1], mx[1]));
                if !area.contem(x, y) || evitar.iter().any(|e| e.contem(x, y)) {
                    continue;
                }
                if postos.iter().any(|(p, ..)| (p[0] - x).powi(2) + (p[1] - y).powi(2) < distancia * distancia) {
                    continue;
                }
                if outras.iter().any(|p| (p[0] - x).powi(2) + (p[1] - y).powi(2) < longe * longe) {
                    continue;
                }
                let Some((z, inc)) = chao_ctx(ctx, pela_grade, x, y, so.as_ref()) else {
                    fora += 1;
                    continue;
                };
                if alturas.is_some_and(|h| z < h[0] || z > h[1]) {
                    agua += 1;
                    continue;
                }
                if inc > inc_max {
                    barranco += 1;
                    continue;
                }
                let qual = {
                    let o = escolher(&ops, &mut sorte);
                    ops.iter().position(|x| std::ptr::eq(x, o)).unwrap_or(0)
                };
                let giro = match a.get("giro") {
                    Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) as f32,
                    Some(Value::String(s)) if s == "grade" => (sorte.proximo() * 4.0).floor() * 90.0,
                    _ => sorte.entre(0.0, 360.0),
                };
                let e = ops[qual].escala.unwrap_or(escala);
                postos.push(([x, y, z - afundar], giro, sorte.entre(e[0], e[1]), qual));
            }
            let colecao = texto(a, "colecao").map(String::from);
            let nome = texto(a, "nome").map(String::from);
            let em_grupo = a.get("grupo").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut ids = vec![];
            ctx.doc.editar(|c| {
                let grupo = em_grupo.then(|| c.novo_grupo());
                for (pos, giro, esc, qual) in &postos {
                    let p = nova_peca(c, &ops[*qual], nome.as_deref(), *pos, *giro, *esc, colecao.as_deref(), grupo.as_deref());
                    ids.push(p.id.clone());
                    c.mundo.pecas.push(p);
                }
            });
            ctx.registro.add(format!("IA espalhou {} peças", ids.len()));
            let mut v = json!({
                "postas": ids.len(), "pedidas": quantidade, "primeiro_id": ids.first(), "ultimo_id": ids.last(),
                "tem_terreno": so.is_some(),
                "recusadas": {"fora_do_terreno": fora, "fora_da_altura": agua, "barranco": barranco},
            });
            if ids.len() < quantidade {
                v["aviso"] = json!(if fora > quantidade { "quase tudo caiu fora do terreno: ele pode ainda estar carregando (espere 2 s e tente de novo) ou a área está fora dele" } else { "não coube tudo: diminua a distância, aumente a área ou afrouxe altura/inclinação" });
            }
            Ok(Resposta::json(v))
        }
        "area_do_chao" => Ok(Resposta::json(crate::areas::executar(a, &mut ctx.doc, &mut ctx.registro)?)),
        "coisas_no_chao" => {
            let v = crate::miudezas::executar(a, &mut ctx.doc)?;
            ctx.registro.add("IA mudou as coisas pequenas do chão (capim, pedrinhas, folhas)");
            Ok(Resposta::json(v))
        }
        "firmeza" => {
            let valor = num(a, "valor").ok_or("falta 'valor' (0 a 100)")?.clamp(0.0, 100.0);
            let mut ids = lista_de_textos(a.get("ids"));
            if let Some(id) = texto(a, "id") {
                ids.push(id.to_string());
            }
            if ids.is_empty() {
                ids = ctx.doc.cena.mundo.pecas.iter().filter(|p| eh_terreno(p)).map(|p| p.id.clone()).collect();
                if ids.is_empty() {
                    return Err("a cena não tem terreno: passe o 'id' da peça que serve de chão".into());
                }
            }
            if let Some(falta) = ids.iter().find(|id| ctx.doc.cena.peca(id).is_none()) {
                return Err(format!("não há peça {falta}"));
            }
            ctx.doc.editar(|c| {
                for id in &ids {
                    if let Some(p) = c.peca_mut(id) {
                        p.mudar_firmeza(valor);
                    }
                }
            });
            ctx.registro.add(format!("IA pôs firmeza {valor:.0} % no chão ({} peça(s))", ids.len()));
            Ok(Resposta::json(json!({
                "ids": ids, "firmeza": valor,
                "dica": "as trilhas em cima são medidas de novo em meio segundo; confira com ver_plano e foto",
            })))
        }
        "fileira" => {
            let ops = opcoes(a, ctx)?;
            let linha = pontos(a.get("pontos"));
            if linha.len() < 2 {
                return Err("'pontos' precisa de pelo menos 2 [x, y]".into());
            }
            let passo = num(a, "espacamento").ok_or("falta 'espacamento'")?.max(0.05);
            let lado = num(a, "lado").unwrap_or(0.0);
            let dois = a.get("dos_dois_lados").and_then(|v| v.as_bool()).unwrap_or(false);
            let giro_extra = num(a, "giro").unwrap_or(0.0);
            let olhar = a.get("olhar_para_a_linha").and_then(|v| v.as_bool()).unwrap_or(false);
            let sortear = a.get("sortear").and_then(|v| v.as_bool()).unwrap_or(false);
            let escala = faixa(a.get("escala")).unwrap_or([1.0, 1.0]);
            let mut sorte = Sorte::nova(a.get("semente").and_then(|v| v.as_u64()).unwrap_or(1));
            let so = entidades_do_chao(ctx, &lista_de_textos(a.get("sobre")));
            let pela_grade = lista_de_textos(a.get("sobre")).is_empty();
            let total: f32 = linha.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
            if total / passo > 3000.0 {
                return Err("fileira longa demais para esse espaçamento (mais de 3000 peças)".into());
            }
            let mut postos: Vec<([f32; 3], f32, f32, usize)> = vec![];
            let mut fora = 0;
            let mut n = 0usize;
            let mut s = 0.0;
            while s <= total + 1e-3 {
                // acha o trecho onde cai a distância s
                let (mut resto, mut k) = (s, 0);
                while k < linha.len() - 2 {
                    let l = ((linha[k + 1][0] - linha[k][0]).powi(2) + (linha[k + 1][1] - linha[k][1]).powi(2)).sqrt();
                    if resto <= l {
                        break;
                    }
                    resto -= l;
                    k += 1;
                }
                let (p0, p1) = (linha[k], linha[k + 1]);
                let l = ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2)).sqrt().max(1e-6);
                let (dx, dy) = ((p1[0] - p0[0]) / l, (p1[1] - p0[1]) / l);
                let (cx, cy) = (p0[0] + dx * resto, p0[1] + dy * resto);
                let rumo = dy.atan2(dx).to_degrees();
                let lados: Vec<f32> = if dois { vec![lado.abs().max(0.01), -lado.abs().max(0.01)] } else { vec![lado] };
                for ld in lados {
                    let (x, y) = (cx - dy * ld, cy + dx * ld);
                    let Some((z, _)) = chao_ctx(ctx, pela_grade, x, y, so.as_ref()) else {
                        fora += 1;
                        continue;
                    };
                    let qual = if sortear {
                        let o = escolher(&ops, &mut sorte);
                        ops.iter().position(|x| std::ptr::eq(x, o)).unwrap_or(0)
                    } else {
                        n % ops.len()
                    };
                    // com giro 0 a frente do modelo olha para -Y; "olhar para a linha" vira essa frente para o meio
                    let giro = if olhar && ld.abs() > 1e-3 {
                        crate::mcp::giro_olhando([x, y], [cx, cy]).unwrap_or(rumo)
                    } else if dois && ld < 0.0 {
                        rumo + 180.0
                    } else {
                        rumo
                    } + giro_extra;
                    let e = ops[qual].escala.unwrap_or(escala);
                    postos.push(([x, y, z], giro, sorte.entre(e[0], e[1]), qual));
                }
                n += 1;
                s += passo;
            }
            let colecao = texto(a, "colecao").map(String::from);
            let nome = texto(a, "nome").map(String::from);
            let em_grupo = a.get("grupo").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut ids = vec![];
            ctx.doc.editar(|c| {
                let grupo = em_grupo.then(|| c.novo_grupo());
                for (pos, giro, esc, qual) in &postos {
                    let p = nova_peca(c, &ops[*qual], nome.as_deref(), *pos, *giro, *esc, colecao.as_deref(), grupo.as_deref());
                    ids.push(p.id.clone());
                    c.mundo.pecas.push(p);
                }
            });
            ctx.registro.add(format!("IA pôs uma fileira de {} peças", ids.len()));
            Ok(Resposta::json(json!({"postas": ids.len(), "comprimento_m": arredonda(total), "fora_do_terreno": fora, "primeiro_id": ids.first(), "ultimo_id": ids.last()})))
        }
        outro => Err(format!("ferramenta desconhecida: {outro}")),
    })();
    r.unwrap_or_else(Resposta::erro)
}

// ================================================================ janela

#[allow(clippy::too_many_arguments)]
pub fn janela(
    ctx: &bevy_egui::egui::Context,
    cen: &mut CenariosUi,
    doc: &mut Doc,
    config: &mut Config,
    registro: &mut Registro,
    foco: Vec3,
    mini: &mut crate::miniaturas::Miniaturas,
    asset_server: &AssetServer,
    contexts: &mut bevy_egui::EguiContexts,
) {
    use bevy_egui::egui;
    let CenariosUi { lib, fotos, para_arquivo, .. } = cen;
    if !lib.lida {
        lib.lista = listar(config);
        lib.lida = true;
    }
    let mut aberta = lib.aberto;
    let mut abrir: Option<Info> = None;
    let mut juntar_qual: Option<Info> = None;
    let mut reler = false;
    egui::Window::new("Cenários prontos").open(&mut aberta).default_width(760.0).default_height(560.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("🔎");
            ui.add(egui::TextEdit::singleline(&mut lib.busca).hint_text("procurar (floresta, vila, cidade...)").desired_width(220.0));
            if ui.button("↻").on_hover_text("ler a pasta de cenários de novo").clicked() {
                reler = true;
            }
            ui.weak(format!("{} cenários em {}", lib.lista.len(), config.pasta_cenarios));
        });
        let mut categorias: Vec<String> = lib.lista.iter().map(|i| i.categoria.clone()).collect();
        categorias.dedup();
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(lib.categoria.is_empty(), "Todos").clicked() {
                lib.categoria.clear();
            }
            for c in &categorias {
                if ui.selectable_label(&lib.categoria == c, c).clicked() {
                    lib.categoria = c.clone();
                }
            }
        });
        ui.separator();
        let filtro = slug(&lib.busca);
        let visiveis: Vec<Info> = lib
            .lista
            .iter()
            .filter(|i| lib.categoria.is_empty() || i.categoria == lib.categoria)
            .filter(|i| lib.busca.trim().is_empty() || slug(&i.nome).contains(&filtro) || slug(&i.descricao).contains(&filtro))
            .cloned()
            .collect();
        let altura_lista = (ui.available_height() - 96.0).max(120.0);
        egui::ScrollArea::vertical().max_height(altura_lista).auto_shrink([false, false]).show(ui, |ui| {
            if visiveis.is_empty() {
                ui.weak("Nenhum cenário aqui ainda. Monte uma cena e guarde embaixo, ou peça à IA.");
            }
            ui.horizontal_wrapped(|ui| {
                for info in &visiveis {
                    ui.allocate_ui(egui::vec2(232.0, 236.0), |ui| {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.set_width(220.0);
                            ui.vertical(|ui| {
                                let tamanho = egui::vec2(220.0, 124.0);
                                match info.foto.as_ref().and_then(|f| textura_da_foto(f, mini, asset_server, contexts)) {
                                    Some(t) => {
                                        ui.add(egui::Image::new(egui::load::SizedTexture::new(t, tamanho)).corner_radius(4.0));
                                    }
                                    None => {
                                        let (r, _) = ui.allocate_exact_size(tamanho, egui::Sense::hover());
                                        ui.painter().rect_filled(r, 4.0, egui::Color32::from_gray(48));
                                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "sem foto", egui::FontId::proportional(13.0), egui::Color32::GRAY);
                                    }
                                }
                                ui.add(egui::Label::new(egui::RichText::new(&info.nome).strong()).truncate()).on_hover_text(&info.descricao);
                                ui.weak(format!("{} · {} peças · {:.0} × {:.0} m", info.categoria, info.pecas, info.tamanho[0], info.tamanho[1]));
                                ui.horizontal(|ui| {
                                    if ui.button("Abrir como cena nova").on_hover_text("faz uma cópia; o cenário guardado não muda").clicked() {
                                        abrir = Some(info.clone());
                                    }
                                    if ui.button("Juntar").on_hover_text("põe este cenário na cena aberta, no ponto para onde a câmera olha").clicked() {
                                        juntar_qual = Some(info.clone());
                                    }
                                });
                            });
                        });
                    });
                }
            });
        });
        ui.separator();
        ui.strong("Guardar a cena aberta como cenário");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut lib.nome_novo).hint_text("nome").desired_width(180.0));
            ui.add(egui::TextEdit::singleline(&mut lib.categoria_nova).hint_text("categoria (Florestas, Cidades...)").desired_width(180.0));
            ui.add(egui::TextEdit::singleline(&mut lib.descricao_nova).hint_text("descrição").desired_width(200.0));
            if ui.button("Guardar").on_hover_text("a foto sai pelo ângulo da câmera de agora").clicked() {
                let existe = pasta(config).join(format!("{}.cena", slug(&lib.nome_novo))).exists();
                match guardar(doc, config, &lib.nome_novo, &lib.categoria_nova, &lib.descricao_nova, existe && lib.aviso.starts_with("Já existe")) {
                    Ok(destino) => {
                        fotografar_para(destino.with_extension("png"), fotos, para_arquivo);
                        registro.add(format!("Cenário guardado: {}", lib.nome_novo));
                        lib.aviso = format!("Guardado: {}", lib.nome_novo);
                        lib.nome_novo.clear();
                        reler = true;
                    }
                    Err(e) if existe => lib.aviso = format!("Já existe um cenário com esse nome. Clique em Guardar de novo para trocar. ({e})"),
                    Err(e) => lib.aviso = e,
                }
            }
        });
        if !lib.aviso.is_empty() {
            ui.weak(&lib.aviso);
        }
    });
    lib.aberto = aberta;
    if reler {
        lib.lida = false;
    }
    if let Some(info) = abrir {
        match abrir_como_nova(&info, None, doc, config) {
            Ok(destino) => {
                registro.add(format!("Cenário {} aberto como cena nova: {}", info.nome, destino.display()));
                lib.aberto = false;
            }
            Err(e) => lib.aviso = e,
        }
    }
    if let Some(info) = juntar_qual {
        let onde = crate::cena::bevy_para_blender(foco);
        match juntar(&info, doc, [onde[0], onde[1], 0.0], 0.0, true) {
            Ok(ids) => registro.add(format!("Cenário {} juntado à cena ({} peças, num grupo)", info.nome, ids.len())),
            Err(e) => lib.aviso = e,
        }
    }
}

fn textura_da_foto(
    foto: &Path,
    mini: &mut crate::miniaturas::Miniaturas,
    asset_server: &AssetServer,
    contexts: &mut bevy_egui::EguiContexts,
) -> Option<bevy_egui::egui::TextureId> {
    // a foto pode ser trocada: a data entra na chave
    let quando = std::fs::metadata(foto).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let chave = format!("cenario:{}:{quando}", foto.display());
    if let Some((_, t)) = mini.texturas.get(&chave) {
        return Some(*t);
    }
    let h: Handle<Image> = asset_server.load(foto.display().to_string().replace('\\', "/"));
    let t = contexts.add_image(bevy_egui::EguiTextureHandle::Strong(h.clone()));
    mini.texturas.insert(chave, (h, t));
    Some(t)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn areas_e_slug() {
        assert_eq!(slug("Floresta com rua – Verão"), "floresta-com-rua-verao");
        let c = Area::de_json(&json!({"centro": [10, 0], "raio": 5})).unwrap();
        assert!(c.contem(13.0, 0.0) && !c.contem(16.0, 0.0));
        let p = Area::de_json(&json!({"poligono": [[0, 0], [10, 0], [10, 10], [0, 10]]})).unwrap();
        assert!(p.contem(5.0, 5.0) && !p.contem(11.0, 5.0));
        let r = Area::de_json(&json!({"caminho": [[0, 0], [20, 0]], "largura": 6})).unwrap();
        assert!(r.contem(10.0, 2.9) && !r.contem(10.0, 3.1));
        assert_eq!(r.caixa(), ([-3.0, -3.0], [23.0, 3.0]));
        assert!(Area::de_json(&json!({"raio": 3})).is_err());
    }

    #[test]
    fn sorteio_repete_com_a_mesma_semente() {
        let (mut a, mut b, mut c) = (Sorte::nova(7), Sorte::nova(7), Sorte::nova(8));
        let va: Vec<f32> = (0..5).map(|_| a.proximo()).collect();
        let vb: Vec<f32> = (0..5).map(|_| b.proximo()).collect();
        let vc: Vec<f32> = (0..5).map(|_| c.proximo()).collect();
        assert_eq!(va, vb);
        assert_ne!(va, vc);
        assert!(va.iter().all(|v| (0.0..1.0).contains(v)));
    }
}
