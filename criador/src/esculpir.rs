//! Esculpir o terreno com o mouse: Subir, Baixar, Nivelar, Suavizar e Rampa.
//!
//! O terreno (feito por `criar_terreno`) é uma grade de alturas. Enquanto o botão está apertado, o pincel muda a grade
//! e a malha da janela muda junto (as posições são trocadas na própria malha carregada, sem recarregar o arquivo).
//! Ao soltar, a grade vai para um arquivo `.alturas` (pequeno) e o terreno vira um GLB `-esculpido` (para o Blender e
//! para abrir de novo); a cena guarda o nome do `.alturas` em `extra.terreno.alturas`, e o Ctrl+Z volta a grade.
//! A grade também é o que a Unreal usa (Landscape = mapa de alturas).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use bevy::camera::primitives::Aabb;
use bevy::mesh::VertexAttributeValues;
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui;
use serde_json::{json, Value};

use crate::cena::Peca;
use crate::construir::{CameraPrincipal, MouseNaInterface};
use crate::estado::{Doc, EstadoModo, Modo, Registro};
use crate::mundo::PecaId;
use crate::terreno::{Grade, Pedido, Pincel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ferramenta {
    Subir,
    Baixar,
    Nivelar,
    Suavizar,
    Rampa,
    /// clique num buraco: enche de água até a borda
    Lago,
    /// clique num lago: tira a água
    Secar,
    /// cliques marcam a estrada; botão direito ou Enter termina e o chão se aplaina
    Estrada,
    /// pincel que põe árvores, pedras ou mato
    Plantar,
    /// pincel que tira o que o Plantar põe
    Arrancar,
    /// pincel que pinta o chão (grama, terra, areia, pedra)
    Pintar,
}

/// O que o pincel Plantar põe: (nome, [(id do catálogo, peso)], distância mínima entre um e outro, inclinação máxima).
pub const NATUREZA: [(&str, &[(&str, f32)], f32, f32); 3] = [
    ("Árvores", &[("tall-pine-tree-ab4108", 3.0), ("young-pine-0d7695", 2.0), ("birch-tree-181b33", 1.0), ("broad-canopy-shade-tree-e7c4a2", 1.0)], 3.2, 32.0),
    ("Pedras", &[("small-rock-db33a7", 3.0), ("medium-rock-e08405", 2.0), ("large-boulder-a29b99", 0.7)], 2.0, 50.0),
    ("Mato", &[("round-bush-cd2ac0", 2.0), ("fern-plant-1559b8", 2.0), ("wildflower-68d3a1", 1.5), ("tree-stump-ec3f48", 0.3), ("fallen-log-1685fb", 0.3)], 1.4, 38.0),
];

fn eh_natureza(modelo: &str) -> bool {
    NATUREZA.iter().any(|(_, l, _, _)| l.iter().any(|(id, _)| *id == modelo))
}

pub const TIPOS_DE_ESTRADA: [&str; 4] = ["terra", "asfalto", "pedra", "areia"];

impl Ferramenta {
    pub const TODAS: [Ferramenta; 11] = [
        Ferramenta::Subir,
        Ferramenta::Baixar,
        Ferramenta::Nivelar,
        Ferramenta::Suavizar,
        Ferramenta::Rampa,
        Ferramenta::Lago,
        Ferramenta::Secar,
        Ferramenta::Estrada,
        Ferramenta::Plantar,
        Ferramenta::Arrancar,
        Ferramenta::Pintar,
    ];
    pub fn chave(self) -> &'static str {
        match self {
            Ferramenta::Subir => "subir",
            Ferramenta::Baixar => "baixar",
            Ferramenta::Nivelar => "nivelar",
            Ferramenta::Suavizar => "suavizar",
            Ferramenta::Rampa => "rampa",
            Ferramenta::Lago => "lago",
            Ferramenta::Secar => "secar",
            Ferramenta::Estrada => "estrada",
            Ferramenta::Plantar => "plantar",
            Ferramenta::Arrancar => "arrancar",
            Ferramenta::Pintar => "pintar",
        }
    }
    fn de(s: &str) -> Option<Ferramenta> {
        Ferramenta::TODAS.into_iter().find(|f| f.chave() == s)
    }
    fn pincel(self) -> Option<Pincel> {
        match self {
            Ferramenta::Subir => Some(Pincel::Subir),
            Ferramenta::Baixar => Some(Pincel::Baixar),
            Ferramenta::Nivelar => Some(Pincel::Nivelar),
            Ferramenta::Suavizar => Some(Pincel::Suavizar),
            _ => None,
        }
    }
}

/// Um traço do mouse (do aperto até soltar), num terreno.
struct Traco {
    peca: String,
    /// altura onde começou (o Nivelar leva tudo até ela; a Rampa sai dela)
    alvo: f32,
    inicio: [f32; 2],
    fim: [f32; 2],
    mudou: bool,
}

#[derive(Resource)]
pub struct Escultura {
    pub ferramenta: Ferramenta,
    /// raio do pincel, em metros
    pub raio: f32,
    /// força, 0 a 1
    pub forca: f32,
    traco: Option<Traco>,
    /// grade que está valendo em cada terreno (id da peça → (chave, pedido, grade))
    grades: HashMap<String, (String, Pedido, Grade)>,
    /// malha (entidade) → chave da grade que já está nela
    aplicado: HashMap<Entity, String>,
    /// arquivo -esculpido → chave da grade que está escrita nele
    escrito: HashMap<String, String>,
    desde_malha: f32,
    /// onde o pincel está no mundo, o raio no mundo e (na rampa) de onde saiu
    pub cursor: Option<(Vec3, f32, Option<Vec3>)>,
    /// malha nova calculada no traço, esperando `sincronizar` pôr na janela (raiz do terreno, malha)
    pendente: Option<(Entity, crate::terreno::Malha)>,
    /// altura do mar sendo arrastada na faixa (vai para o terreno ao soltar)
    mar_editando: Option<f32>,
    /// a janela "Mapa de altura" (criar terreno de uma imagem cinza) está aberta
    pub mapa_aberto: bool,
    /// estrada sendo marcada: (terreno, pontos no espaço do terreno, os mesmos no mundo)
    estrada: Option<(String, Vec<[f32; 2]>, Vec<Vec3>)>,
    pub largura_estrada: f32,
    pub tipo_estrada: usize,
    /// o que o Plantar põe (índice em NATUREZA)
    pub natureza: usize,
    /// a tinta do Pintar (índice em terreno::TINTAS)
    pub tinta: u8,
    /// plantar: onde já tem coisa (x, y do Blender), água por ponto da grade e o que sobrou de tentativas
    ocupados: Vec<[f32; 2]>,
    agua_traco: Vec<Option<f32>>,
    sobra: f32,
    sorte: u64,
}

impl Default for Escultura {
    fn default() -> Self {
        Escultura {
            ferramenta: Ferramenta::Subir,
            raio: 8.0,
            forca: 0.5,
            traco: None,
            grades: HashMap::new(),
            aplicado: HashMap::new(),
            escrito: HashMap::new(),
            desde_malha: 0.0,
            cursor: None,
            pendente: None,
            mar_editando: None,
            mapa_aberto: false,
            estrada: None,
            largura_estrada: 6.0,
            tipo_estrada: 0,
            natureza: 0,
            tinta: 2,
            ocupados: vec![],
            agua_traco: vec![],
            sobra: 0.0,
            sorte: 7,
        }
    }
}

// ================================================================ a grade de cada terreno

/// Terreno que dá para esculpir: veio do `criar_terreno` (tem o pedido guardado).
pub fn esculpivel(p: &Peca) -> bool {
    p.extra.get("terreno").is_some_and(|t| t.is_object())
}

/// Nome do arquivo `.alturas` guardado na cena ("" = o chão do pedido, sem pincel).
fn arquivo_alturas(p: &Peca) -> String {
    p.extra.get("terreno").and_then(|t| t.get("alturas")).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

/// O que define o chão e a água do terreno agora: grade + mar + lagos (muda = refazer a malha da janela).
fn chave_da_peca(p: &Peca) -> String {
    let t = p.extra.get("terreno");
    let agua = t.and_then(|t| t.get("agua")).map(|v| v.to_string()).unwrap_or_default();
    let lagos = t.and_then(|t| t.get("lagos")).map(|v| v.to_string()).unwrap_or_default();
    // a paleta também: trocar as cores refaz a malha da janela e o GLB
    let paleta = t.and_then(|t| t.get("paleta")).map(|v| v.to_string()).unwrap_or_default();
    format!("{}|{agua}|{lagos}|{paleta}", arquivo_alturas(p))
}

fn pasta_da_peca(p: &Peca) -> PathBuf {
    Path::new(&p.arquivo).parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Pedido e grade que valem agora para a peça (lê o `.alturas` se houver; se não servir, volta ao chão do pedido).
pub(crate) fn carregar(p: &Peca) -> Result<(String, Pedido, Grade), String> {
    let pedido = Pedido::de_json(p.extra.get("terreno").ok_or("a peça não é um terreno")?)?;
    let original = crate::terreno::grade(&pedido);
    let chave = chave_da_peca(p);
    let arq = arquivo_alturas(p);
    if arq.is_empty() {
        return Ok((chave, pedido, original));
    }
    let lida = std::fs::read(pasta_da_peca(p).join(&arq)).ok().and_then(|b| Grade::de_bytes(&b));
    match lida {
        Some(g) if g.nx == original.nx && g.ny == original.ny => Ok((chave, pedido, g)),
        _ => {
            warn!("terreno {}: não consegui ler {arq}; uso o chão do pedido", p.id);
            Ok((chave, pedido, original))
        }
    }
}

/// Nome base dos arquivos do terreno (sem "-esculpido" e sem extensão).
fn base_do_arquivo(p: &Peca) -> String {
    let stem = Path::new(&p.arquivo).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "terreno".into());
    stem.split("-esculpido").next().unwrap_or(&stem).to_string()
}

/// Escreve o GLB esculpido de uma grade (se ainda não estiver escrito com ela).
fn escrever_glb(est: &mut Escultura, arquivo: &Path, chave: &str, pedido: &Pedido, g: &Grade) -> Result<(), String> {
    let nome = arquivo.display().to_string();
    if est.escrito.get(&nome).map(String::as_str) == Some(chave) {
        return Ok(());
    }
    let pronto = crate::terreno::gerar_com(pedido, g, true);
    std::fs::write(arquivo, &pronto.glb).map_err(|e| format!("não consegui gravar {nome}: {e}"))?;
    est.escrito.insert(nome, chave.to_string());
    Ok(())
}

/// O arquivo GLB esculpido de um terreno. As estradas mudam o número de triângulos: aí o modelo precisa ser lido
/// de novo, e o nome muda junto (pelas estradas e pelo jeito de desenhar a faixa, `FAIXA`).
fn glb_do_terreno(p: &Peca, caminhos: &Value) -> PathBuf {
    let (pasta, base) = (pasta_da_peca(p), base_do_arquivo(p));
    if caminhos.as_array().is_none_or(|a| a.is_empty()) {
        return pasta.join(format!("{base}-esculpido.glb"));
    }
    let mut h: u32 = 0x811c_9dc5;
    for b in caminhos.to_string().bytes().chain(FAIXA.bytes()) {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    pasta.join(format!("{base}-esculpido-{h:08x}.glb"))
}

/// Muda quando o desenho da faixa da estrada muda: os terrenos antigos ganham a faixa nova ao abrir.
const FAIXA: &str = "faixa-deitada-2";

/// Guarda o terreno novo (grade, mar e lagos do `pedido`): `.alturas`, GLB esculpido e a cena (um passo de desfazer).
fn guardar(est: &mut Escultura, doc: &mut Doc, peca_id: &str, pedido: &Pedido, g: &Grade) -> Result<String, String> {
    let p = doc.cena.peca(peca_id).ok_or("o terreno sumiu da cena")?.clone();
    // o chão de antes (o que está guardado na cena): para o que está em cima dele acompanhar
    let antiga = carregar(&p).ok().map(|t| t.2).filter(|a| a.nx == g.nx && a.ny == g.ny);
    let mut g = g.clone();
    let mexeu_chao = antiga.as_ref().is_none_or(|a| a.h != g.h);
    if mexeu_chao {
        // as estradas seguram o chão delas: o pincel passou por cima, o leito volta a ficar plano
        for c in &pedido.caminhos {
            g.estrada(c, pedido.agua);
        }
    }
    let g = &g;
    let pasta = pasta_da_peca(&p);
    let base = base_do_arquivo(&p);
    let arq = format!("{base}-{}.alturas", g.assinatura());
    std::fs::write(pasta.join(&arq), g.para_bytes()).map_err(|e| format!("não consegui gravar {arq}: {e}"))?;
    let pj = pedido.para_json();
    let glb = glb_do_terreno(&p, &pj["caminhos"]);
    let arquivo = glb.display().to_string();
    doc.editar(|c| {
        if let Some(q) = c.mundo.pecas.iter_mut().find(|q| q.id == peca_id) {
            q.arquivo = arquivo.clone();
            if let Some(t) = q.extra.get_mut("terreno").and_then(|t| t.as_object_mut()) {
                t.insert("alturas".into(), json!(arq));
                t.insert("agua".into(), pj["agua"].clone());
                match pj.get("lagos") {
                    Some(l) => t.insert("lagos".into(), l.clone()),
                    None => t.remove("lagos"),
                };
                t.insert("caminhos".into(), pj["caminhos"].clone());
            }
        }
        // o que estava pousado no chão (árvore, pedra, casa...) sobe ou desce junto com ele
        if let Some(a) = antiga.as_ref().filter(|_| mexeu_chao) {
            acompanhar_chao(c, &p, a, g);
        }
    });
    let chave = doc.cena.peca(peca_id).map(chave_da_peca).unwrap_or_default();
    escrever_glb(est, &glb, &chave, pedido, g)?;
    est.grades.insert(peca_id.to_string(), (chave, pedido.clone(), g.clone()));
    Ok(arq)
}

// ================================================================ o que fica em cima do chão

/// Ponto do mundo (Blender) → espaço da grade do terreno `t` (tira a posição, o giro em Z e a escala).
fn local_da_peca(t: &Peca, x: f32, y: f32) -> [f32; 2] {
    let (giro, esc) = (t.giro[2].to_radians(), t.escala.max(1e-3));
    let (dx, dy) = (x - t.pos[0], y - t.pos[1]);
    let (c, s) = (giro.cos(), giro.sin());
    [(dx * c + dy * s) / esc, (-dx * s + dy * c) / esc]
}

/// As peças que podem pousar no chão (não terrenos, não personagens presos a outra coisa).
fn pousavel(q: &Peca, terreno: &Peca) -> bool {
    q.id != terreno.id && !crate::cenarios::eh_terreno(q)
}

/// Depois do chão mudar de `antes` para `depois`: cada peça que estava nele (até 1 m acima ou abaixo)
/// anda o mesmo tanto que o chão andou embaixo dela. Quem estava no ar (passarinho, lâmpada) fica onde está.
fn acompanhar_chao(c: &mut crate::cena::Cena, t: &Peca, antes: &Grade, depois: &Grade) {
    let esc = t.escala.max(1e-3);
    for q in c.mundo.pecas.iter_mut().filter(|q| pousavel(q, t)) {
        let l = local_da_peca(t, q.pos[0], q.pos[1]);
        if !depois.dentro(l[0], l[1]) {
            continue;
        }
        let ha = t.pos[2] + antes.superficie(l[0], l[1]) * esc;
        let hd = t.pos[2] + depois.superficie(l[0], l[1]) * esc;
        if (q.pos[2] - ha).abs() <= 1.0 && (hd - ha).abs() > 0.003 {
            q.pos[2] = crate::cena::arredonda(q.pos[2] + hd - ha);
        }
    }
}

/// Altura (Z do mundo) e inclinação do chão dos terrenos esculpíveis em (x, y), pela grade guardada:
/// é o chão de verdade (a malha da janela pode estar um quadro atrasada logo depois de um pincel).
pub fn chao_da_grade(est: &mut Escultura, doc: &Doc, x: f32, y: f32) -> Option<(f32, f32)> {
    let mut melhor: Option<(f32, f32)> = None;
    for p in doc.cena.mundo.pecas.iter().filter(|p| esculpivel(p) && !p.oculta()) {
        if p.giro[0].abs() > 0.01 || p.giro[1].abs() > 0.01 {
            continue;
        }
        let chave = chave_da_peca(p);
        if est.grades.get(&p.id).is_none_or(|(c, _, _)| *c != chave) && est.traco.as_ref().is_none_or(|t| t.peca != p.id) {
            let Ok(t) = carregar(p) else { continue };
            est.grades.insert(p.id.clone(), t);
        }
        let Some((_, _, g)) = est.grades.get(&p.id) else { continue };
        let l = local_da_peca(p, x, y);
        if !g.dentro(l[0], l[1]) {
            continue;
        }
        let z = p.pos[2] + g.superficie(l[0], l[1]) * p.escala.max(1e-3);
        if melhor.is_none_or(|m| z > m.0) {
            melhor = Some((z, g.inclinacao(l[0], l[1])));
        }
    }
    melhor
}

/// Põe no chão a natureza (árvores, pedras, mato, troncos) que ficou no ar ou enterrada demais (mais de `folga`
/// metros). Casas e objetos não: podem estar de propósito num deque ou em cima de outra peça. Um passo de desfazer.
pub fn assentar_tudo(est: &mut Escultura, doc: &mut Doc, folga: f32) -> usize {
    let mut novas: Vec<(String, f32)> = vec![];
    let pecas: Vec<(String, [f32; 3])> =
        doc.cena.mundo.pecas.iter().filter(|q| !crate::cenarios::eh_terreno(q) && eh_natureza(&q.modelo)).map(|q| (q.id.clone(), q.pos)).collect();
    for (id, pos) in pecas {
        let Some((z, _)) = chao_da_grade(est, doc, pos[0], pos[1]) else { continue };
        // um tiquinho enterrada (raiz, base da pedra)
        let alvo = z - 0.05;
        if (pos[2] - alvo).abs() > folga {
            novas.push((id, alvo));
        }
    }
    let n = novas.len();
    if n > 0 {
        doc.editar(|c| {
            for (id, z) in &novas {
                if let Some(q) = c.mundo.pecas.iter_mut().find(|q| q.id == *id) {
                    q.pos[2] = crate::cena::arredonda(*z);
                }
            }
        });
    }
    n
}

// ================================================================ malha da janela

/// Troca as posições, normais e cores da malha do chão (a que tem o mesmo número de pontos).
/// Devolve a entidade da malha trocada.
fn trocar_malha(raiz: Entity, filhos: &Query<&Children>, malhas: &Query<&Mesh3d>, meshes: &mut Assets<Mesh>, commands: &mut Commands, nova: &crate::terreno::Malha) -> Option<Entity> {
    for e in filhos.iter_descendants(raiz) {
        let Ok(m) = malhas.get(e) else { continue };
        let Some(mut mesh) = meshes.get_mut(&m.0) else { continue };
        if mesh.count_vertices() != nova.pos.len() || mesh.indices().is_some() {
            continue;
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, nova.pos.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nova.nor.clone());
        if matches!(mesh.attribute(Mesh::ATTRIBUTE_COLOR), Some(VertexAttributeValues::Float32x4(_))) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, nova.cor.clone());
        }
        // a caixa da malha muda de altura: sem ela o Bevy mede de novo (senão o clique e o corte de tela erram)
        commands.entity(e).remove::<Aabb>();
        return Some(e);
    }
    None
}

/// A malha do chão de um terreno (a entidade), se já carregou.
fn malha_do_chao(raiz: Entity, filhos: &Query<&Children>, malhas: &Query<&Mesh3d>, meshes: &Assets<Mesh>, pontos: usize) -> Option<Entity> {
    filhos.iter_descendants(raiz).find(|e| {
        malhas.get(*e).ok().and_then(|m| meshes.get(&m.0)).is_some_and(|mesh| mesh.count_vertices() == pontos && mesh.indices().is_none())
    })
}

// ================================================================ coordenadas

/// Ponto do mundo (Bevy) → ponto no terreno (x, y do Blender, no espaço da peça) e altura local.
fn no_terreno(gt: &GlobalTransform, p: Vec3) -> ([f32; 2], f32) {
    let l = gt.affine().inverse().transform_point3(p);
    ([l.x, -l.z], l.y)
}

fn do_terreno(gt: &GlobalTransform, xy: [f32; 2], h: f32) -> Vec3 {
    gt.transform_point(Vec3::new(xy[0], h, -xy[1]))
}

// ================================================================ sistemas

#[derive(bevy::ecs::system::SystemParam)]
pub struct Mundo<'w, 's> {
    raizes: Query<'w, 's, (Entity, &'static PecaId, &'static GlobalTransform)>,
    filhos: Query<'w, 's, &'static Children>,
    malhas: Query<'w, 's, &'static Mesh3d>,
    meshes: ResMut<'w, Assets<Mesh>>,
}

/// O pincel no mouse. Roda depois de `construir::interagir` (que não faz nada no modo Esculpir).
#[allow(clippy::too_many_arguments)]
pub fn esculpir(
    mut est: ResMut<Escultura>,
    mut doc: ResMut<Doc>,
    mut modo: ResMut<EstadoModo>,
    mut registro: ResMut<Registro>,
    botoes: Res<ButtonInput<MouseButton>>,
    teclas: Res<ButtonInput<KeyCode>>,
    ui: Res<MouseNaInterface>,
    tempo: Res<Time>,
    janela: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<CameraPrincipal>>,
    mut ray_cast: MeshRayCast,
    raizes: Query<(Entity, &PecaId, &GlobalTransform)>,
    filhos: Query<&Children>,
    aguas: Query<(), With<AguaDoTerreno>>,
    catalogo: Res<crate::catalogo::Catalogo>,
) {
    let est = &mut *est;
    if !matches!(modo.0, Modo::Esculpir) {
        est.cursor = None;
        if est.traco.is_some() {
            terminar(est, &mut doc, &mut registro);
        }
        return;
    }
    if teclas.just_pressed(KeyCode::Escape) {
        // Esc: primeiro cancela a estrada sendo marcada; de novo, sai do pincel
        if est.estrada.take().is_none() {
            modo.0 = Modo::Normal;
        }
        return;
    }
    if est.ferramenta != Ferramenta::Estrada {
        est.estrada = None;
    } else {
        if teclas.just_pressed(KeyCode::Backspace) && !ui.teclado {
            if let Some((_, l, m)) = est.estrada.as_mut() {
                l.pop();
                m.pop();
            }
        }
        if (botoes.just_pressed(MouseButton::Right) || (teclas.just_pressed(KeyCode::Enter) && !ui.teclado)) && est.estrada.is_some() {
            let (id, pontos, _) = est.estrada.take().unwrap();
            let r = fazer_estrada(est, &mut doc, &id, pontos);
            registro.add(match r {
                Ok(t) | Err(t) => t,
            });
            return;
        }
    }
    // terrenos esculpíveis carregados: raiz → id
    let terrenos: HashMap<Entity, (String, GlobalTransform)> = raizes
        .iter()
        .filter(|(_, id, _)| doc.cena.peca(&id.0).is_some_and(esculpivel))
        .map(|(e, id, gt)| (e, (id.0.clone(), *gt)))
        .collect();
    let mut dono: HashMap<Entity, Entity> = HashMap::new();
    for raiz in terrenos.keys() {
        // a água não conta: o pincel mexe no chão embaixo dela
        for e in filhos.iter_descendants(*raiz).filter(|e| !aguas.contains(*e)) {
            dono.insert(e, *raiz);
        }
    }
    let alvo = (|| {
        let j = janela.single().ok()?;
        let (cam, cam_gt) = camera.single().ok()?;
        let raio = crate::construir::raio_do_cursor(j, cam, cam_gt)?;
        let so: HashSet<Entity> = dono.keys().copied().collect();
        let filtro = |e: Entity| so.contains(&e);
        let cfg = MeshRayCastSettings::default().with_filter(&filtro).with_visibility(RayCastVisibility::Visible);
        let (e, hit) = ray_cast.cast_ray(raio, &cfg).first().cloned()?;
        Some((*dono.get(&e)?, hit.point))
    })();
    let Some((raiz, ponto)) = alvo.filter(|_| !ui.ponteiro || est.traco.is_some()) else {
        est.cursor = None;
        if !botoes.pressed(MouseButton::Left) && est.traco.is_some() {
            terminar(est, &mut doc, &mut registro);
        }
        return;
    };
    let (peca_id, gt) = terrenos[&raiz].clone();
    let escala = gt.scale().x.abs().max(1e-3);
    let (xy, h) = no_terreno(&gt, ponto);
    let raio = est.raio / escala;

    // grade do terreno embaixo do mouse (lida uma vez e guardada)
    let chave_atual = doc.cena.peca(&peca_id).map(chave_da_peca).unwrap_or_default();
    if est.grades.get(&peca_id).is_none_or(|(c, _, _)| *c != chave_atual) {
        match doc.cena.peca(&peca_id).map(carregar) {
            Some(Ok(t)) => {
                est.grades.insert(peca_id.clone(), t);
            }
            Some(Err(e)) => {
                registro.add(format!("Esculpir: {e}"));
                modo.0 = Modo::Normal;
                return;
            }
            None => return,
        }
    }

    if botoes.just_pressed(MouseButton::Left) && !ui.ponteiro && matches!(est.ferramenta, Ferramenta::Lago | Ferramenta::Secar) {
        let r = if est.ferramenta == Ferramenta::Lago { por_lago(est, &mut doc, &peca_id, xy, None) } else { secar(est, &mut doc, &peca_id, xy) };
        registro.add(match r {
            Ok(t) | Err(t) => t,
        });
        est.cursor = Some((ponto, 1.5, None));
        return;
    }
    if est.ferramenta == Ferramenta::Estrada {
        if botoes.just_pressed(MouseButton::Left) && !ui.ponteiro {
            if est.estrada.as_ref().is_some_and(|(id, _, _)| *id != peca_id) {
                est.estrada = None;
            }
            let (_, l, m) = est.estrada.get_or_insert_with(|| (peca_id.clone(), vec![], vec![]));
            l.push(xy);
            m.push(ponto);
        }
        est.cursor = Some((ponto, est.largura_estrada * 0.5, None));
        return;
    }
    if botoes.just_pressed(MouseButton::Left) && !ui.ponteiro {
        let g = &est.grades[&peca_id].2;
        est.traco = Some(Traco { peca: peca_id.clone(), alvo: g.amostra(xy[0], xy[1]), inicio: xy, fim: xy, mudou: false });
        if matches!(est.ferramenta, Ferramenta::Plantar | Ferramenta::Arrancar) {
            // um traço inteiro é um passo de desfazer
            doc.marcar_desfazer();
            let (_, pedido, g) = &est.grades[&peca_id];
            est.agua_traco = g.agua_por_ponto(&pedido.lagos, pedido.agua);
            est.ocupados = doc.cena.mundo.pecas.iter().filter(|p| eh_natureza(&p.modelo)).map(|p| [p.pos[0], p.pos[1]]).collect();
            est.sobra = 0.0;
        }
    }
    if botoes.pressed(MouseButton::Left) && est.traco.as_ref().is_some_and(|t| t.peca == peca_id) && matches!(est.ferramenta, Ferramenta::Plantar | Ferramenta::Arrancar) {
        let centro = crate::cena::bevy_para_blender(ponto);
        let n = if est.ferramenta == Ferramenta::Plantar {
            plantar(est, &mut doc, &catalogo, &peca_id, &gt, xy, tempo.delta_secs().min(0.1))
        } else {
            let r2 = est.raio * est.raio;
            let antes = doc.cena.mundo.pecas.len();
            doc.mexer(|c| c.mundo.pecas.retain(|p| !(eh_natureza(&p.modelo) && (p.pos[0] - centro[0]).powi(2) + (p.pos[1] - centro[1]).powi(2) < r2)));
            antes - doc.cena.mundo.pecas.len()
        };
        if let Some(t) = est.traco.as_mut() {
            t.alvo += n as f32; // conta o que mudou no traço (só para o recado do fim)
        }
        est.cursor = Some((ponto, est.raio, None));
        return;
    }
    let rampa_de = est.traco.as_ref().filter(|t| t.peca == peca_id && est.ferramenta == Ferramenta::Rampa).map(|t| do_terreno(&gt, t.inicio, t.alvo));
    est.cursor = Some((ponto, est.raio, rampa_de));

    if botoes.pressed(MouseButton::Left) && est.traco.as_ref().is_some_and(|t| t.peca == peca_id) {
        let dt = tempo.delta_secs().min(0.1);
        let (ferramenta, forca) = (est.ferramenta, est.forca);
        let alvo_h = est.traco.as_ref().map(|t| t.alvo).unwrap_or(h);
        let est_tinta = est.tinta;
        let mudou = {
            let g = &mut est.grades.get_mut(&peca_id).unwrap().2;
            let tinta = est_tinta;
            match ferramenta.pincel() {
                None if ferramenta == Ferramenta::Pintar => g.pintar_chao(xy[0], xy[1], raio, tinta),
                // subir/baixar: até 6 m por segundo no meio do pincel, com força 100%
                Some(p @ (Pincel::Subir | Pincel::Baixar)) => g.pincelar(p, xy[0], xy[1], raio, forca * 6.0 * dt / escala, 0.0),
                Some(p) => g.pincelar(p, xy[0], xy[1], raio, (forca * 6.0 * dt).min(1.0), alvo_h),
                None => false,
            }
        };
        if let Some(t) = est.traco.as_mut() {
            t.fim = xy;
            t.mudou |= mudou;
        }
        est.desde_malha += tempo.delta_secs();
        // a malha da janela muda junto (até 30 vezes por segundo)
        if mudou && est.desde_malha >= 1.0 / 30.0 {
            est.desde_malha = 0.0;
            let (_, pedido, g) = &est.grades[&peca_id];
            est.pendente = Some((raiz, crate::terreno::malha(pedido, g, true)));
        }
    } else if est.traco.is_some() {
        // soltou: a rampa é feita agora, de onde apertou até onde soltou
        if est.ferramenta == Ferramenta::Rampa {
            if let Some(t) = est.traco.as_mut().filter(|t| t.peca == peca_id) {
                t.fim = xy;
                let g = &mut est.grades.get_mut(&peca_id).unwrap().2;
                let hb = g.amostra(xy[0], xy[1]);
                let feita = ((t.fim[0] - t.inicio[0]).powi(2) + (t.fim[1] - t.inicio[1]).powi(2)).sqrt() > raio * 0.2;
                t.mudou |= feita && g.rampa(t.inicio, t.alvo, t.fim, hb, raio);
            }
        }
        terminar(est, &mut doc, &mut registro);
    }
}

/// Uma passada do pincel Plantar: põe algumas peças em volta de `xy` (espaço do terreno), longe da água,
/// da estrada, do barranco e umas das outras. Devolve quantas pôs.
fn plantar(est: &mut Escultura, doc: &mut Doc, catalogo: &crate::catalogo::Catalogo, peca_id: &str, gt: &GlobalTransform, xy: [f32; 2], dt: f32) -> usize {
    let (nome, lista, dist, inc_max) = NATUREZA[est.natureza.min(NATUREZA.len() - 1)];
    let itens: Vec<(crate::catalogo::Item, f32)> = lista.iter().filter_map(|(id, w)| catalogo.por_id(id).cloned().map(|i| (i, *w))).collect();
    if itens.is_empty() {
        return 0;
    }
    let Some((_, pedido, g)) = est.grades.get(peca_id).cloned() else { return 0 };
    let escala = gt.scale().x.abs().max(1e-3);
    // quantas cabem na roda do pincel; com força 100% enche em ~1 segundo
    let area = std::f32::consts::PI * est.raio * est.raio;
    est.sobra += area / (dist * dist * 1.3) * est.forca * 1.5 * dt;
    let mut sorte = crate::cenarios::Sorte::nova(est.sorte);
    est.sorte = est.sorte.wrapping_add(1);
    let total_w: f32 = itens.iter().map(|(_, w)| w).sum();
    let mut novas = vec![];
    while est.sobra >= 1.0 {
        est.sobra -= 1.0;
        let (a, r) = (sorte.entre(0.0, std::f32::consts::TAU), est.raio * sorte.proximo().sqrt());
        let local = [xy[0] + a.cos() * r / escala, xy[1] + a.sin() * r / escala];
        let (lx, ly) = (local[0] - g.x0, local[1] - g.y0);
        if lx < 0.0 || ly < 0.0 || lx > g.nx as f32 * g.dx || ly > g.ny as f32 * g.dy {
            continue;
        }
        let h = g.superficie(local[0], local[1]);
        if g.inclinacao(local[0], local[1]) > inc_max {
            continue;
        }
        if est.agua_traco.get(g.perto(local[0], local[1])).copied().flatten().is_some_and(|w| h < w + 0.15) {
            continue;
        }
        if pedido.caminhos.iter().any(|c| crate::terreno::perto_da_linha(&c.suaves, local[0], local[1]).0 < c.largura * 0.5 + 1.0) {
            continue;
        }
        let w = crate::cena::bevy_para_blender(do_terreno(gt, local, h));
        if est.ocupados.iter().any(|o| (o[0] - w[0]).powi(2) + (o[1] - w[1]).powi(2) < dist * dist) {
            continue;
        }
        let mut alvo = sorte.proximo() * total_w;
        let item = itens.iter().find(|(_, p)| {
            alvo -= p;
            alvo <= 0.0
        }).unwrap_or(&itens[0]).0.clone();
        est.ocupados.push([w[0], w[1]]);
        novas.push((item, [w[0], w[1], w[2] - 0.08], sorte.entre(0.0, 360.0), sorte.entre(0.85, 1.15)));
    }
    let n = novas.len();
    if n > 0 {
        doc.mexer(|c| {
            for (item, pos, giro, esc) in novas {
                let id = c.novo_id();
                c.mundo.pecas.push(Peca {
                    id,
                    nome: item.titulo.clone(),
                    modelo: item.id.clone(),
                    arquivo: item.arquivo.clone(),
                    pos: [crate::cena::arredonda(pos[0]), crate::cena::arredonda(pos[1]), crate::cena::arredonda(pos[2])],
                    giro: [0.0, 0.0, crate::cena::arredonda(giro)],
                    escala: crate::cena::arredonda(esc),
                    esticar: crate::cena::um3(),
                    grupo: None,
                    colecao: Some(nome.to_string()),
                    notas: String::new(),
                    ficha: None,
                    pose: None,
                    extra: Default::default(),
                });
            }
        });
    }
    n
}

/// Faz a estrada pelos `pontos` (espaço do terreno): o chão se aplaina e a faixa aparece por cima.
fn fazer_estrada(est: &mut Escultura, doc: &mut Doc, peca_id: &str, pontos: Vec<[f32; 2]>) -> Result<String, String> {
    if pontos.len() < 2 {
        return Err("a estrada precisa de pelo menos 2 pontos".into());
    }
    if est.grades.get(peca_id).is_none() {
        let p = doc.cena.peca(peca_id).ok_or("terreno sumiu")?;
        est.grades.insert(peca_id.to_string(), carregar(p)?);
    }
    let (_, mut pedido, mut g) = est.grades.get(peca_id).cloned().unwrap();
    let tipo = TIPOS_DE_ESTRADA[est.tipo_estrada.min(TIPOS_DE_ESTRADA.len() - 1)];
    let c = crate::terreno::Caminho::novo(pontos, est.largura_estrada.clamp(1.0, 30.0), tipo);
    let m: f32 = c.pontos.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
    g.estrada(&c, pedido.agua);
    pedido.caminhos.push(c);
    guardar(est, doc, peca_id, &pedido, &g)?;
    Ok(format!("Estrada de {tipo} feita ({m:.0} m)"))
}

/// Põe um lago no buraco de `xy` (espaço do terreno). `nivel` None = cheio até a borda.
fn por_lago(est: &mut Escultura, doc: &mut Doc, peca_id: &str, xy: [f32; 2], nivel: Option<f32>) -> Result<String, String> {
    let (_, mut pedido, g) = est.grades.get(peca_id).cloned().ok_or("terreno não carregado")?;
    let n = nivel.or_else(|| g.nivel_cheio(xy[0], xy[1])).ok_or("aqui a água escorre: clique num buraco (ou cave um com Baixar)")?;
    let lago = crate::terreno::Lago { centro: xy, nivel };
    if g.area_do_lago(xy[0], xy[1], n).iter().all(|d| !d) {
        return Err("aqui não junta água".into());
    }
    // o mesmo buraco não ganha dois lagos: troca o que já estava lá
    let k = g.perto(xy[0], xy[1]);
    pedido.lagos.retain(|l| {
        let nl = l.nivel.or_else(|| g.nivel_cheio(l.centro[0], l.centro[1]));
        !nl.is_some_and(|nl| g.area_do_lago(l.centro[0], l.centro[1], nl.max(n))[k])
    });
    pedido.lagos.push(lago);
    guardar(est, doc, peca_id, &pedido, &g)?;
    Ok(format!("Lago posto: água a {:.1} m", n))
}

/// Tira o lago que cobre `xy` (ou o mais perto, até 3 pontos da grade).
fn secar(est: &mut Escultura, doc: &mut Doc, peca_id: &str, xy: [f32; 2]) -> Result<String, String> {
    let (_, mut pedido, g) = est.grades.get(peca_id).cloned().ok_or("terreno não carregado")?;
    let k = g.perto(xy[0], xy[1]);
    let linha = g.nx + 1;
    let (ki, kj) = ((k % linha) as i32, (k / linha) as i32);
    let antes = pedido.lagos.len();
    pedido.lagos.retain(|l| {
        let Some(n) = l.nivel.or_else(|| g.nivel_cheio(l.centro[0], l.centro[1])) else { return false };
        let a = g.area_do_lago(l.centro[0], l.centro[1], n);
        !a.iter().enumerate().any(|(m, d)| *d && ((m % linha) as i32 - ki).abs() <= 3 && ((m / linha) as i32 - kj).abs() <= 3)
    });
    if pedido.lagos.len() == antes {
        return Err("não há lago aqui".into());
    }
    guardar(est, doc, peca_id, &pedido, &g)?;
    Ok("Lago tirado".into())
}

/// Liga, muda ou tira o mar (água no terreno inteiro, até a altura `nivel`).
fn mudar_mar(est: &mut Escultura, doc: &mut Doc, peca_id: &str, nivel: Option<f32>) -> Result<String, String> {
    if est.grades.get(peca_id).is_none() {
        let p = doc.cena.peca(peca_id).ok_or("terreno sumiu")?;
        est.grades.insert(peca_id.to_string(), carregar(p)?);
    }
    let (_, mut pedido, g) = est.grades.get(peca_id).cloned().unwrap();
    pedido.agua = nivel;
    guardar(est, doc, peca_id, &pedido, &g)?;
    Ok(match nivel {
        Some(n) => format!("Mar a {n:.1} m"),
        None => "Sem mar".into(),
    })
}

/// Fim do traço: guarda a grade (vira um passo de desfazer).
fn terminar(est: &mut Escultura, doc: &mut Doc, registro: &mut Registro) {
    let Some(t) = est.traco.take() else { return };
    if matches!(est.ferramenta, Ferramenta::Plantar | Ferramenta::Arrancar) {
        registro.add(if est.ferramenta == Ferramenta::Plantar { "Plantado" } else { "Arrancado" });
        return;
    }
    if !t.mudou {
        return;
    }
    let Some((_, pedido, g)) = est.grades.get(&t.peca).cloned() else { return };
    match guardar(est, doc, &t.peca, &pedido, &g) {
        Ok(_) => registro.add(format!("Terreno: {}", est.ferramenta.chave())),
        Err(e) => registro.add(format!("Esculpir: {e}")),
    }
}

/// Deixa a malha da janela igual à grade guardada na cena (depois de desfazer, refazer, abrir a cena ou a IA esculpir).
pub fn sincronizar(mut commands: Commands, mut est: ResMut<Escultura>, mut doc: ResMut<Doc>, mut mundo: Mundo) {
    let est = &mut *est;
    // terreno com estrada feito antes da faixa nova: grava o GLB com ela e troca o arquivo (sem passo de desfazer)
    if est.traco.is_none() {
        let velhos: Vec<(String, PathBuf)> = doc
            .cena
            .mundo
            .pecas
            .iter()
            .filter(|p| esculpivel(p) && p.arquivo.contains("-esculpido-"))
            .filter_map(|p| {
                let novo = glb_do_terreno(p, p.extra.get("terreno")?.get("caminhos")?);
                (Path::new(&p.arquivo) != novo).then(|| (p.id.clone(), novo))
            })
            .collect();
        for (id, novo) in velhos {
            let Some(p) = doc.cena.peca(&id).cloned() else { continue };
            let Ok((_, pedido, antiga)) = carregar(&p) else { continue };
            // o leito das estradas também fica do jeito novo (mais largo que a faixa); o que está em cima acompanha
            let mut g = antiga.clone();
            for c in &pedido.caminhos {
                g.estrada(c, pedido.agua);
            }
            let arq = format!("{}-{}.alturas", base_do_arquivo(&p), g.assinatura());
            if let Err(e) = std::fs::write(pasta_da_peca(&p).join(&arq), g.para_bytes()) {
                warn!("não consegui gravar {arq}: {e}");
                continue;
            }
            let arquivo = novo.display().to_string();
            doc.mexer(|c| {
                if let Some(q) = c.mundo.pecas.iter_mut().find(|q| q.id == id) {
                    q.arquivo = arquivo;
                    if let Some(t) = q.extra.get_mut("terreno").and_then(|t| t.as_object_mut()) {
                        t.insert("alturas".into(), json!(arq));
                    }
                }
                acompanhar_chao(c, &p, &antiga, &g);
            });
            let chave = doc.cena.peca(&id).map(chave_da_peca).unwrap_or_default();
            if let Err(e) = escrever_glb(est, &novo, &chave, &pedido, &g) {
                warn!("{e}");
            }
            est.grades.insert(id.clone(), (chave, pedido, g));
        }
    }
    // o que o pincel acabou de calcular vai para a janela
    if let Some((raiz, nova)) = est.pendente.take() {
        if let Some(e) = trocar_malha(raiz, &mundo.filhos, &mundo.malhas, &mut mundo.meshes, &mut commands, &nova) {
            est.aplicado.insert(e, "(traço)".into());
        }
    }
    if est.traco.is_some() {
        return;
    }
    let raizes: Vec<(Entity, String)> = mundo.raizes.iter().map(|(e, id, _)| (e, id.0.clone())).collect();
    for (raiz, id) in raizes {
        let Some(p) = doc.cena.peca(&id).filter(|p| esculpivel(p)) else { continue };
        let chave = chave_da_peca(p);
        // ainda sem pincel e com o arquivo do pedido: a malha carregada já é a certa
        if arquivo_alturas(p).is_empty() && !p.arquivo.contains("-esculpido") {
            continue;
        }
        if est.grades.get(&id).is_none_or(|(c, _, _)| *c != chave) {
            match carregar(p) {
                Ok(t) => {
                    est.grades.insert(id.clone(), t);
                }
                Err(_) => continue,
            }
        }
        let (c, pedido, g) = est.grades[&id].clone();
        let nova = crate::terreno::malha(&pedido, &g, true);
        let Some(e) = malha_do_chao(raiz, &mundo.filhos, &mundo.malhas, &mundo.meshes, nova.pos.len()) else { continue };
        if est.aplicado.get(&e) == Some(&c) {
            continue;
        }
        trocar_malha(raiz, &mundo.filhos, &mundo.malhas, &mut mundo.meshes, &mut commands, &nova);
        est.aplicado.insert(e, c.clone());
        // o arquivo -esculpido acompanha (o Blender e a próxima abertura usam ele)
        if p.arquivo.contains("-esculpido") {
            if let Err(e) = escrever_glb(est, Path::new(&p.arquivo), &c, &pedido, &g) {
                warn!("{e}");
            }
        }
    }
}

// ================================================================ água na janela

/// A água desenhada na janela para um terreno (mar e lagos), com a chave do que ela mostra.
/// A água que vem dentro do GLB (nós "agua" e "lagos", para o Blender) fica escondida na janela.
#[derive(Component)]
pub struct AguaDoTerreno(String);

#[allow(clippy::too_many_arguments)]
pub fn mostrar_agua(
    mut commands: Commands,
    mut est: ResMut<Escultura>,
    doc: Res<Doc>,
    raizes: Query<(Entity, &PecaId)>,
    filhos: Query<&Children>,
    nomes: Query<&Name>,
    aguas: Query<(Entity, &AguaDoTerreno, &ChildOf)>,
    mut vis: Query<&mut Visibility, Without<AguaDoTerreno>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materiais: ResMut<Assets<StandardMaterial>>,
) {
    let est = &mut *est;
    for (raiz, id) in &raizes {
        let Some(p) = doc.cena.peca(&id.0).filter(|p| esculpivel(p)) else { continue };
        for e in filhos.iter_descendants(raiz) {
            if nomes.get(e).is_ok_and(|n| n.as_str() == "agua" || n.as_str() == "lagos") {
                if let Ok(mut v) = vis.get_mut(e) {
                    if *v != Visibility::Hidden {
                        *v = Visibility::Hidden;
                    }
                }
            }
        }
        let chave = chave_da_peca(p);
        let atual = aguas.iter().find(|(_, _, c)| c.parent() == raiz);
        if atual.is_some_and(|(_, a, _)| a.0 == chave) {
            continue;
        }
        if est.grades.get(&id.0).is_none_or(|(c, _, _)| *c != chave) {
            match carregar(p) {
                Ok(t) => {
                    est.grades.insert(id.0.clone(), t);
                }
                Err(_) => continue,
            }
        }
        if let Some((e, _, _)) = atual {
            commands.entity(e).despawn();
        }
        let (_, pedido, g) = &est.grades[&id.0];
        let mut pos = g.agua_dos_lagos(&pedido.lagos);
        let menor = g.h.iter().copied().fold(f32::MAX, f32::min);
        if let Some(w) = pedido.agua.filter(|w| *w > menor) {
            let (x0, y0) = (g.x0, g.y0);
            let (x1, y1) = (g.x0 + g.nx as f32 * g.dx, g.y0 + g.ny as f32 * g.dy);
            pos.extend([[x0, w, -y0], [x1, w, -y0], [x1, w, -y1], [x0, w, -y0], [x1, w, -y1], [x0, w, -y1]]);
        }
        let mut ent = commands.spawn((AguaDoTerreno(chave), Name::new("água (janela)"), Transform::default(), Visibility::default(), ChildOf(raiz)));
        if !pos.is_empty() {
            let n = pos.len();
            let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
            m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]);
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            // com índices: assim a troca da malha do chão (que procura a malha sem índices) nunca pega a água
            m.insert_indices(bevy::mesh::Indices::U32((0..n as u32).collect()));
            let cor = crate::config::cor_hex(crate::terreno::cor_da_agua(pedido));
            let mat = StandardMaterial { base_color: cor.with_alpha(0.93), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.12, reflectance: 0.5, ..default() };
            ent.insert((Mesh3d(meshes.add(m)), MeshMaterial3d(materiais.add(mat))));
        }
    }
}

/// O círculo do pincel no chão (e a linha da rampa).
pub fn desenhar(est: Res<Escultura>, mut gizmos: Gizmos) {
    // estrada sendo marcada: a linha pelos pontos e até o mouse
    if let Some((_, _, m)) = &est.estrada {
        let cor = Color::srgb(1.0, 0.6, 0.2);
        for w in m.windows(2) {
            gizmos.line(w[0] + Vec3::Y * 0.3, w[1] + Vec3::Y * 0.3, cor);
        }
        for q in m {
            gizmos.sphere(Isometry3d::from_translation(*q + Vec3::Y * 0.3), 0.4, cor);
        }
        if let (Some(u), Some((c, _, _))) = (m.last(), est.cursor) {
            gizmos.line(*u + Vec3::Y * 0.3, c + Vec3::Y * 0.3, cor.with_alpha(0.5));
        }
    }
    let Some((p, r, rampa)) = est.cursor else { return };
    let cor = match est.ferramenta {
        Ferramenta::Baixar => Color::srgb(1.0, 0.55, 0.3),
        Ferramenta::Nivelar => Color::srgb(0.4, 0.8, 1.0),
        Ferramenta::Suavizar => Color::srgb(0.7, 1.0, 0.6),
        _ => Color::srgb(1.0, 0.95, 0.4),
    };
    let deitado = Quat::from_rotation_arc(Vec3::Z, Vec3::Y);
    gizmos.circle(Isometry3d::new(p + Vec3::Y * 0.15, deitado), r, cor);
    gizmos.circle(Isometry3d::new(p + Vec3::Y * 0.15, deitado), r * 0.5, cor.with_alpha(0.5));
    if let Some(a) = rampa {
        gizmos.line(a + Vec3::Y * 0.2, p + Vec3::Y * 0.2, cor);
    }
}

// ================================================================ faixa de cima

/// Um botão de ferramenta do pincel: liga o modo Esculpir com ela (clicar de novo desliga).
fn botao_ferramenta(ui: &mut egui::Ui, est: &mut Escultura, modo: &mut Modo, f: Ferramenta, ic: &str, nome: &str, dica: &str, tem_terreno: bool) {
    let ativo = matches!(modo, Modo::Esculpir) && est.ferramenta == f;
    let dica = if tem_terreno { dica.to_string() } else { "a cena ainda não tem terreno: use Mapa, ou peça à IA (criar_terreno)".to_string() };
    let r = ui.add_enabled_ui(tem_terreno, |ui| crate::inicio::botao(ui, ic, nome, &dica, ativo)).inner;
    if r.clicked() {
        if ativo {
            *modo = Modo::Normal;
        } else {
            est.ferramenta = f;
            *modo = Modo::Esculpir;
        }
    }
}

fn rotulo(ui: &mut egui::Ui, t: &str) {
    ui.label(egui::RichText::new(t).size(10.5).weak());
}

/// A aba Terreno inteira: terreno, água, estrada, natureza e chão (como um editor de mapas de jogo).
pub fn faixa(ui: &mut egui::Ui, est: &mut Escultura, modo: &mut Modo, doc: &mut Doc, registro: &mut Registro) {
    use crate::inicio::{botao, grupo, icone};
    let terreno = doc.cena.mundo.pecas.iter().find(|p| esculpivel(p)).map(|p| (p.id.clone(), Pedido::de_json(&p.extra["terreno"]).ok().and_then(|q| q.agua)));
    let tem = terreno.is_some();
    let pincel = |ui: &mut egui::Ui, est: &mut Escultura| {
        ui.vertical(|ui| {
            ui.add_space(4.0);
            rotulo(ui, "tamanho");
            ui.add(egui::DragValue::new(&mut est.raio).range(1.0..=80.0).speed(0.2).suffix(" m")).on_hover_text("raio do pincel");
            rotulo(ui, "força");
            let mut f = est.forca * 100.0;
            if ui.add(egui::DragValue::new(&mut f).range(5.0..=100.0).speed(1.0).suffix(" %")).changed() {
                est.forca = f / 100.0;
            }
        });
    };
    grupo(ui, "Mouse", |ui| {
        // volta o mouse ao normal: clicar e arrastar peças (sai de qualquer pincel)
        let normal = !matches!(modo, Modo::Esculpir);
        if botao(ui, icone::CURSOR, "Selecionar", "o mouse volta a clicar e arrastar as peças (sai do pincel). Atalho: Esc", normal).clicked() {
            est.estrada = None;
            *modo = Modo::Normal;
        }
    });
    grupo(ui, "Terreno", |ui| {
        if botao(ui, icone::MAP_TRIFOLD, "Mapa", "criar o terreno de uma imagem cinza (mapa de altura), inclusive de um lugar real", est.mapa_aberto).clicked() {
            est.mapa_aberto = !est.mapa_aberto;
        }
        botao_ferramenta(ui, est, modo, Ferramenta::Subir, icone::ARROW_FAT_UP, "Subir", "levanta o chão onde passar o mouse (segure o botão)", tem);
        botao_ferramenta(ui, est, modo, Ferramenta::Baixar, icone::ARROW_FAT_DOWN, "Baixar", "afunda o chão onde passar o mouse", tem);
        botao_ferramenta(ui, est, modo, Ferramenta::Nivelar, icone::EQUALS, "Nivelar", "deixa o chão na altura de onde você apertou (bom para fazer platôs)", tem);
        botao_ferramenta(ui, est, modo, Ferramenta::Suavizar, icone::WAVES, "Suavizar", "tira os bicos e degraus", tem);
        botao_ferramenta(ui, est, modo, Ferramenta::Rampa, icone::LINE_SEGMENT, "Rampa", "aperte num ponto, arraste e solte em outro: faz uma subida reta entre os dois", tem);
        pincel(ui, est);
    });
    grupo(ui, "Água", |ui| {
        botao_ferramenta(ui, est, modo, Ferramenta::Lago, icone::DROP, "Lago", "clique num buraco: a água enche até a borda (se mudar o chão em volta, o lago acompanha)", tem);
        botao_ferramenta(ui, est, modo, Ferramenta::Secar, icone::DROP_SLASH, "Secar", "clique num lago para tirar a água", tem);
        // mar: água no terreno inteiro até uma altura
        if let Some((id, agua)) = terreno.clone() {
            ui.vertical(|ui| {
                ui.add_space(4.0);
                let mut ligado = agua.is_some();
                let mut pedir = None;
                if ui.checkbox(&mut ligado, "mar").on_hover_text("água no terreno inteiro até a altura abaixo (a beira vira areia)").changed() {
                    pedir = Some(ligado.then_some(agua.unwrap_or(0.0)));
                }
                // o número muda na hora na caixa; o terreno só é refeito ao soltar
                let mut n = est.mar_editando.unwrap_or(agua.unwrap_or(0.0));
                let r = ui.add_enabled(ligado, egui::DragValue::new(&mut n).speed(0.05).range(-200.0..=500.0).suffix(" m")).on_hover_text("altura do mar");
                if r.changed() {
                    est.mar_editando = Some(n);
                }
                if (r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged())) && est.mar_editando.is_some() {
                    pedir = Some(est.mar_editando.take());
                }
                if let Some(nivel) = pedir {
                    match mudar_mar(est, doc, &id, nivel) {
                        Ok(t) | Err(t) => registro.add(t),
                    }
                }
            });
        }
    });
    grupo(ui, "Estrada", |ui| {
        botao_ferramenta(ui, est, modo, Ferramenta::Estrada, icone::ROAD_HORIZON, "Estrada", "clique no chão para marcar os pontos; botão direito ou Enter faz a estrada e o chão se aplaina. Backspace volta um ponto, Esc cancela", tem);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            rotulo(ui, "largura");
            ui.add(egui::DragValue::new(&mut est.largura_estrada).range(1.0..=30.0).speed(0.1).suffix(" m")).on_hover_text("carro: 7 a 8 m · trilha: 2 a 3 m");
            rotulo(ui, "de");
            egui::ComboBox::from_id_salt("tipo_estrada").selected_text(TIPOS_DE_ESTRADA[est.tipo_estrada]).width(70.0).show_ui(ui, |ui| {
                for (i, t) in TIPOS_DE_ESTRADA.iter().enumerate() {
                    ui.selectable_value(&mut est.tipo_estrada, i, *t);
                }
            });
        });
    });
    grupo(ui, "Natureza", |ui| {
        botao_ferramenta(ui, est, modo, Ferramenta::Plantar, icone::TREE_EVERGREEN, "Plantar", "segure e passe o mouse: põe o que estiver escolhido ao lado (nunca na água, na estrada ou no barranco)", tem);
        botao_ferramenta(ui, est, modo, Ferramenta::Arrancar, icone::SHOVEL, "Arrancar", "segure e passe o mouse: tira árvores, pedras e mato do pincel", tem);
        let r = ui.add_enabled_ui(tem, |ui| botao(ui, icone::ARROW_LINE_DOWN, "Assentar", "põe no chão as árvores, pedras e mato que ficaram no ar ou enterrados", false)).inner;
        if r.clicked() {
            let n = assentar_tudo(est, doc, 0.25);
            registro.add(if n == 0 { "Tudo já está no chão".to_string() } else { format!("{n} peças postas no chão") });
        }
        ui.vertical(|ui| {
            ui.add_space(4.0);
            rotulo(ui, "o quê");
            egui::ComboBox::from_id_salt("natureza").selected_text(NATUREZA[est.natureza].0).width(80.0).show_ui(ui, |ui| {
                for (i, (n, ..)) in NATUREZA.iter().enumerate() {
                    ui.selectable_value(&mut est.natureza, i, *n);
                }
            });
        });
    });
    grupo(ui, "Chão", |ui| {
        botao_ferramenta(ui, est, modo, Ferramenta::Pintar, icone::PAINT_ROLLER, "Pintar", "segure e passe o mouse: pinta o chão com a cor escolhida ao lado (o capim e as pedrinhas acompanham)", tem);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            rotulo(ui, "cor");
            egui::ComboBox::from_id_salt("tinta_chao").selected_text(crate::terreno::TINTAS[est.tinta as usize]).width(90.0).show_ui(ui, |ui| {
                for (i, t) in crate::terreno::TINTAS.iter().enumerate() {
                    ui.selectable_value(&mut est.tinta, i as u8, *t);
                }
            });
        });
    });
}

// ================================================================ IA

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    json!([
        {"name":"esculpir","description":"Esculpe o terreno (o feito por criar_terreno), como os pincéis da faixa: subir, baixar, nivelar, suavizar ou rampa; a estrada ({pontos, largura, tipo}: o chão se aplaina por onde ela passa), pintar o chão ({x, y, raio, tinta}) e a água: lago (enche o buraco de x, y até a borda, ou até 'nivel'; o lago acompanha o chão se ele mudar), secar (tira o lago de x, y) e mar ({nivel: altura} ou {nivel: false}). Coordenadas do Blender (x, y em metros). Cada chamada é um passo de desfazer; o terreno muda na janela, vai para o Blender e a grade de alturas fica guardada (serve também para a Unreal). Confira com foto ou altura_do_chao.",
         "inputSchema":{"type":"object","required":["ferramenta"],"properties":{
            "ferramenta":{"type":"string","enum":["subir","baixar","nivelar","suavizar","rampa","lago","secar","mar","estrada","pintar","assentar"],"description":"assentar: põe no chão as árvores, pedras e mato que ficaram no ar ou enterrados mais que 'folga' (padrão 0.25 m). O que está no chão já sobe e desce sozinho com o pincel."},
            "folga":num("assentar: metros de folga antes de mexer (padrão 0.25)"),
            "pontos":{"type":"array","items":{"type":"array","items":{"type":"number"}},"description":"estrada: [[x,y], ...] por onde ela passa (o chão se aplaina)"},
            "largura":num("estrada: largura em metros (padrão 6; carro 7 a 8, trilha 2 a 3)"),
            "tipo":{"type":"string","enum":["terra","asfalto","pedra","areia"],"description":"estrada: de quê"},
            "tinta":{"type":"string","enum":["automático","grama","terra","areia","pedra"],"description":"pintar: a cor do chão no raio do pincel (automático volta ao normal)"},
            "nivel":{"description":"lago: altura da água (sem ela, cheio até a borda). mar: altura do mar, ou false para tirar"},
            "x":num("centro do pincel (ou começo da rampa)"),
            "y":num("centro do pincel (ou começo da rampa)"),
            "raio":num("raio do pincel em metros (padrão 8; na rampa é a meia largura)"),
            "quanto":num("subir/baixar: metros no meio do pincel (padrão 2). nivelar/suavizar: 0 a 1, o quanto chega lá (padrão 1 / 0.6)"),
            "altura":num("nivelar: altura (Z) para onde levar; sem ela, a do centro"),
            "ate":{"type":"array","items":{"type":"number"},"description":"rampa: [x, y] do fim"},
            "altura_ate":num("rampa: altura do fim (sem ela, a do chão lá)"),
            "id":{"type":"string","description":"id do terreno (sem ele, o primeiro terreno da cena)"}}}},
    ])
}

pub fn executar(a: &Value, est: &mut Escultura, doc: &mut Doc, registro: &mut Registro) -> Result<Value, String> {
    let nome = a.get("ferramenta").and_then(|v| v.as_str()).unwrap_or("");
    let num = |k: &str| a.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let p = match a.get("id").and_then(|v| v.as_str()) {
        Some(id) => doc.cena.peca(id).filter(|p| esculpivel(p)).ok_or(format!("{id} não é um terreno feito por criar_terreno"))?,
        None => doc.cena.mundo.pecas.iter().find(|p| esculpivel(p)).ok_or("a cena não tem terreno feito por criar_terreno")?,
    }
    .clone();
    let (giro, esc) = (p.giro[2].to_radians(), p.escala.max(1e-3));
    let h_local = |z: f32| (z - p.pos[2]) / esc;
    if nome == "mar" {
        let nivel = match a.get("nivel") {
            Some(Value::Bool(false)) | Some(Value::Null) => None,
            Some(v) => Some(h_local(v.as_f64().ok_or("mar: 'nivel' é a altura (número) ou false para tirar")? as f32)),
            None => return Err("mar: dê 'nivel' (altura em metros) ou false para tirar".into()),
        };
        let t = mudar_mar(est, doc, &p.id, nivel)?;
        registro.add(format!("IA: {t}"));
        return Ok(json!({"id": p.id, "mar": nivel, "feito": t}));
    }
    if nome == "assentar" {
        let n = assentar_tudo(est, doc, num("folga").unwrap_or(0.25).max(0.02));
        registro.add(format!("IA: {n} peças postas no chão"));
        return Ok(json!({"assentadas": n, "feito": if n == 0 { "tudo já estava no chão".to_string() } else { format!("{n} peças de natureza postas no chão") }}));
    }
    let f = Ferramenta::de(nome).ok_or("ferramenta: subir, baixar, nivelar, suavizar, rampa, lago, secar, mar, estrada, pintar ou assentar")?;
    if matches!(f, Ferramenta::Plantar | Ferramenta::Arrancar) {
        return Err("para pôr árvores, pedras e mato pela IA use espalhar (com 'evitar' nas estradas); para tirar, apagar".into());
    }
    let local_de = |wx: f32, wy: f32| {
        let (giro, esc) = (p.giro[2].to_radians(), p.escala.max(1e-3));
        let (dx, dy) = (wx - p.pos[0], wy - p.pos[1]);
        let (c, s) = (giro.cos(), giro.sin());
        [(dx * c + dy * s) / esc, (-dx * s + dy * c) / esc]
    };
    if f == Ferramenta::Estrada {
        let pontos: Vec<[f32; 2]> = a
            .get("pontos")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|q| Some(local_de(q.get(0)?.as_f64()? as f32, q.get(1)?.as_f64()? as f32)))
            .collect();
        est.grades.insert(p.id.clone(), carregar(&p)?);
        let (antes_l, antes_t) = (est.largura_estrada, est.tipo_estrada);
        est.largura_estrada = num("largura").unwrap_or(6.0) / esc;
        if let Some(t) = a.get("tipo").and_then(|v| v.as_str()) {
            est.tipo_estrada = TIPOS_DE_ESTRADA.iter().position(|x| *x == t).ok_or("tipo da estrada: terra, asfalto, pedra ou areia")?;
        }
        let r = fazer_estrada(est, doc, &p.id, pontos);
        (est.largura_estrada, est.tipo_estrada) = (antes_l, antes_t);
        let t = r?;
        registro.add(format!("IA: {t}"));
        return Ok(json!({"id": p.id, "feito": t, "dica": "o chão foi aplainado por onde a estrada passa; para árvores fora dela use espalhar com evitar"}));
    }
    let (x, y) = (num("x").ok_or("falta x")?, num("y").ok_or("falta y")?);
    let (_, pedido, mut g) = carregar(&p)?;
    // do mundo (Blender) para o espaço do terreno: tira a posição, o giro em Z e a escala
    let local = |wx: f32, wy: f32| {
        let (dx, dy) = (wx - p.pos[0], wy - p.pos[1]);
        let (c, s) = (giro.cos(), giro.sin());
        [(dx * c + dy * s) / esc, (-dx * s + dy * c) / esc]
    };
    let c = local(x, y);
    if matches!(f, Ferramenta::Lago | Ferramenta::Secar) {
        est.grades.insert(p.id.clone(), (chave_da_peca(&p), pedido, g));
        let t = if f == Ferramenta::Lago { por_lago(est, doc, &p.id, c, num("nivel").map(h_local))? } else { secar(est, doc, &p.id, c)? };
        registro.add(format!("IA: {t}"));
        let lagos = doc.cena.peca(&p.id).and_then(|q| q.extra.get("terreno")).and_then(|t| t.get("lagos")).cloned().unwrap_or(json!([]));
        return Ok(json!({"id": p.id, "feito": t, "lagos": lagos}));
    }
    let raio = num("raio").unwrap_or(8.0).clamp(0.5, 500.0) / esc;
    let mudou = match f {
        Ferramenta::Subir | Ferramenta::Baixar => g.pincelar(f.pincel().unwrap(), c[0], c[1], raio, num("quanto").unwrap_or(2.0) / esc, 0.0),
        Ferramenta::Nivelar => {
            let alvo = num("altura").map(h_local).unwrap_or_else(|| g.amostra(c[0], c[1]));
            g.pincelar(Pincel::Nivelar, c[0], c[1], raio, num("quanto").unwrap_or(1.0), alvo)
        }
        Ferramenta::Suavizar => {
            let mut m = false;
            // algumas passadas: uma só mal se nota
            for _ in 0..6 {
                m |= g.pincelar(Pincel::Suavizar, c[0], c[1], raio, num("quanto").unwrap_or(0.6), 0.0);
            }
            m
        }
        Ferramenta::Pintar => {
            let t = a.get("tinta").and_then(|v| v.as_str()).unwrap_or("terra");
            let v = crate::terreno::TINTAS.iter().position(|x| *x == t).ok_or("tinta: automático, grama, terra, areia ou pedra")? as u8;
            g.pintar_chao(c[0], c[1], raio, v)
        }
        Ferramenta::Lago | Ferramenta::Secar | Ferramenta::Estrada | Ferramenta::Plantar | Ferramenta::Arrancar => false,
        Ferramenta::Rampa => {
            let ate = a.get("ate").and_then(|v| v.as_array()).and_then(|v| Some([v.first()?.as_f64()? as f32, v.get(1)?.as_f64()? as f32])).ok_or("rampa: falta 'ate' [x, y]")?;
            let b = local(ate[0], ate[1]);
            let ha = g.amostra(c[0], c[1]);
            let hb = num("altura_ate").map(h_local).unwrap_or_else(|| g.amostra(b[0], b[1]));
            g.rampa(c, ha, b, hb, raio)
        }
    };
    if !mudou {
        return Err("o pincel ficou fora do terreno".into());
    }
    let chave = guardar(est, doc, &p.id, &pedido, &g)?;
    registro.add(format!("IA esculpiu o terreno: {}", f.chave()));
    let (mn, mx) = g.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
    Ok(json!({"id": p.id, "ferramenta": f.chave(), "alturas": chave, "altura_menor": (mn * 10.0).round() / 10.0, "altura_maior": (mx * 10.0).round() / 10.0,
              "dica": "a janela mostra o chão novo no próximo quadro; Ctrl+Z (ou desfazer) volta"}))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedido() -> Pedido {
        Pedido::de_json(&json!({"tipo": "planicie", "tamanho": 40, "semente": 3})).unwrap()
    }

    #[test]
    fn pinceis_mexem_so_na_roda_e_a_grade_vai_e_volta_do_arquivo() {
        let p = pedido();
        let mut g = crate::terreno::grade(&p);
        let antes = g.clone();
        let longe = g.amostra(18.0, 18.0);
        assert!(g.pincelar(Pincel::Subir, 0.0, 0.0, 5.0, 3.0, 0.0));
        assert!(g.amostra(0.0, 0.0) > antes.amostra(0.0, 0.0) + 2.5);
        assert_eq!(g.amostra(18.0, 18.0), longe);
        g.pincelar(Pincel::Nivelar, 0.0, 0.0, 5.0, 1.0, 10.0);
        assert!((g.amostra(0.0, 0.0) - 10.0).abs() < 0.01);
        let volta = Grade::de_bytes(&g.para_bytes()).unwrap();
        assert_eq!(volta, g);
        assert!(g.rampa([-10.0, 0.0], 0.0, [10.0, 0.0], 5.0, 3.0));
        assert!((g.amostra(0.0, 0.0) - 2.5).abs() < 0.3);
        // um buraco enche até a borda e fica só nele
        let mut b = crate::terreno::grade(&p);
        for h in b.h.iter_mut() {
            *h = 5.0;
        }
        b.pincelar(Pincel::Baixar, 0.0, 0.0, 6.0, 3.0, 0.0);
        let n = b.nivel_cheio(1.0, 1.0).expect("o buraco junta água");
        assert!((n - 4.95).abs() < 0.02, "nível {n}");
        let area = b.area_do_lago(1.0, 1.0, n);
        assert!(area[b.perto(0.0, 0.0)] && !area[b.perto(15.0, 15.0)]);
        assert!(b.nivel_cheio(15.0, 15.0).is_none(), "chão plano não junta água");
        // a estrada aplaina o chão: debaixo dela fica liso (0,18 m abaixo da faixa) e a tinta vai e volta do arquivo
        let mut e = crate::terreno::grade(&p);
        e.pincelar(Pincel::Subir, 0.0, 0.0, 6.0, 4.0, 0.0);
        let c = crate::terreno::Caminho::novo(vec![[-15.0, 0.0], [15.0, 0.0]], 4.0, "terra");
        assert!(e.estrada(&c, None));
        let (a1, a2) = (e.amostra(-1.0, 0.0), e.amostra(1.0, 0.0));
        assert!((a1 - a2).abs() < 0.3, "estrada torta: {a1} {a2}");
        assert!(e.pintar_chao(10.0, 10.0, 3.0, 3));
        let volta = Grade::de_bytes(&e.para_bytes()).unwrap();
        assert_eq!(volta.tinta[volta.perto(10.0, 10.0)], 3);
        // a malha tem o mesmo número de pontos esculpida ou não (é o que deixa trocar na janela)
        assert_eq!(crate::terreno::malha(&p, &g, true).pos.len(), crate::terreno::malha(&p, &antes, false).pos.len());
    }
}
