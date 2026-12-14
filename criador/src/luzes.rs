//! Luz presa numa peça: poste, lanterna, abajur, fogueira, letreiro, farol de carro.
//!
//! "Acender" olha o modelo, acha onde fica a lâmpada e guarda a luz NA PEÇA (`peca.luz`), então mover, copiar,
//! espalhar ou guardar num cenário leva a luz junto. Cada luz desenha também uma bolinha acesa com halo, para
//! a lâmpada parecer ligada. Fogo treme. A ponte do Blender lê o mesmo campo e faz a luz e a bolinha lá.
//!
//! `peca.luz = {como, tipo, cor, forca, alcance, angulo, sombra, ligada, pisca, direcao, pontos}`
//!   pontos: [[x, y, z], ...] no espaço da peça, eixos do Blender (x direita, y fundo, z cima), antes da escala;
//!   direcao: "todos" (luz de ponto), "baixo" (foco para o chão) ou "frente" (foco para onde a peça olha).

use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use serde_json::{json, Map, Value};

use crate::cena::{blender_para_bevy, giro_para_bevy, Cena, Peca};
use crate::config::cor_hex;
use crate::estado::Doc;

/// Watts do Blender → lumens do Bevy (o mesmo fator das luzes soltas).
pub const WATT_EM_LUMEN: f32 = 54.35 * 10.0;
/// Só as primeiras luzes fazem sombra (cada sombra custa caro).
const MAX_COM_SOMBRA: usize = 8;

// ================================================================ jeitos de acender

/// (nome, o que é, tipo, cor, força em watts, alcance, ângulo, sombra, pisca, raio da bolinha)
pub const JEITOS: &[(&str, &str, &str, &str, f32, f32, f32, bool, &str, f32)] = &[
    ("poste", "Poste de rua: ilumina o chão embaixo", "foco", "#ffd9a0", 1800.0, 24.0, 150.0, true, "", 0.13),
    ("poste_branco", "Poste de luz branca (LED)", "foco", "#e8f2ff", 2000.0, 24.0, 150.0, true, "", 0.13),
    ("abajur", "Abajur, lanterna, luminária: luz quente para todo lado", "ponto", "#ffdcae", 260.0, 9.0, 0.0, true, "", 0.07),
    ("fogueira", "Fogueira, tocha, vela: laranja e tremendo", "ponto", "#ff8a3c", 700.0, 12.0, 0.0, true, "fogo", 0.16),
    ("neon", "Letreiro de neon", "ponto", "#ff4fd8", 420.0, 10.0, 0.0, false, "", 0.10),
    ("tela", "Tela de TV, monitor, celular", "ponto", "#a8c8ff", 30.0, 3.5, 0.0, false, "", 0.04),
    ("farol", "Faróis de carro: dois focos para a frente", "foco", "#fff6e0", 2600.0, 45.0, 42.0, true, "", 0.07),
    ("janela", "Janela ou vitrine acesa", "ponto", "#ffe2b0", 350.0, 9.0, 0.0, false, "", 0.09),
];

fn jeito(nome: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str, f32, f32, f32, bool, &'static str, f32)> {
    JEITOS.iter().find(|j| j.0 == nome)
}

/// Que jeito de luz combina com o modelo, pelo nome dele e pela altura.
pub fn jeito_pelo_modelo(modelo: &str, tipo_do_catalogo: &str, altura: f32) -> &'static str {
    let m = modelo.to_lowercase();
    let tem = |ps: &[&str]| ps.iter().any(|p| m.contains(p));
    if tem(&["fire", "torch", "brazier", "candle", "bonfire", "ember", "stove", "furnace", "forge"]) {
        "fogueira"
    } else if tem(&["neon", "sign", "billboard", "marquee", "arcade", "slot"]) {
        "neon"
    } else if tem(&["monitor", "screen", "television", "tv-", "laptop", "phone", "tablet", "computer"]) {
        "tela"
    } else if tipo_do_catalogo == "vehicle" || tem(&["car", "truck", "van", "bus", "suv", "taxi", "pickup", "sedan", "jeep", "ambulance"]) && !tem(&["cart", "carpet", "card", "scar"]) {
        "farol"
    } else if tem(&["window", "storefront", "vitrine"]) {
        "janela"
    } else if altura > 2.2 {
        if tem(&["cobra", "led", "arc-street", "modern", "highway"]) { "poste_branco" } else { "poste" }
    } else {
        "abajur"
    }
}

// ================================================================ achar a lâmpada no modelo

#[derive(Clone, Debug, PartialEq)]
pub struct Achado {
    /// pontos no espaço da peça, eixos do Blender
    pub pontos: Vec<[f32; 3]>,
    pub altura: f32,
    pub largura: f32,
}

/// Todos os vértices do modelo, no espaço dele (eixos do glTF: Y para cima, frente em +Z).
pub fn vertices_do_modelo(arquivo: &str) -> Result<Vec<Vec3>, String> {
    let bytes = std::fs::read(arquivo).map_err(|e| format!("não consegui ler {arquivo}: {e}"))?;
    let g = gltf::Gltf::from_slice(&bytes).map_err(|e| e.to_string())?;
    let blob = g.blob.clone();
    let mut pontos = vec![];
    fn andar(no: gltf::Node, pai: Mat4, blob: &Option<Vec<u8>>, pontos: &mut Vec<Vec3>) {
        let m = pai * Mat4::from_cols_array_2d(&no.transform().matrix());
        if let Some(malha) = no.mesh() {
            for prim in malha.primitives() {
                let leitor = prim.reader(|b| match b.source() {
                    gltf::buffer::Source::Bin => blob.as_deref(),
                    _ => None,
                });
                if let Some(ps) = leitor.read_positions() {
                    pontos.extend(ps.map(|p| m.transform_point3(Vec3::from(p))));
                }
            }
        }
        for f in no.children() {
            andar(f, m, blob, pontos);
        }
    }
    let cena = g.document.default_scene().or_else(|| g.document.scenes().next()).ok_or("o modelo não tem cena")?;
    for no in cena.nodes() {
        andar(no, Mat4::IDENTITY, &blob, &mut pontos);
    }
    if pontos.is_empty() {
        return Err("o modelo não tem malha".into());
    }
    Ok(pontos)
}

fn para_blender(v: Vec3) -> [f32; 3] {
    let r = |x: f32| (x * 1000.0).round() / 1000.0 + 0.0;
    [r(v.x), r(-v.z), r(v.y)]
}

/// Poste de fiação (de luz, de telefone): não tem lâmpada nem braço; os fios vão longe para o lado.
pub fn eh_poste_de_fiacao(nome: &str) -> bool {
    let n = nome.to_lowercase();
    ["utility-pole", "utility pole", "power-pole", "power pole", "telephone", "electric-pole", "electric pole", "poste-de-fiacao"].iter().any(|k| n.contains(k))
}

/// Só os vértices do tronco do poste (perto do eixo do pé): tira fios e travessas.
fn so_o_tronco(vertices: Vec<Vec3>) -> Vec<Vec3> {
    let (mn, mx) = vertices.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v.y), b.max(v.y)));
    let h = (mx - mn).max(1e-3);
    let pe: Vec<Vec3> = vertices.iter().copied().filter(|v| v.y < mn + (h * 0.1).max(0.02)).collect();
    if pe.is_empty() {
        return vertices;
    }
    let eixo = pe.iter().copied().sum::<Vec3>() / pe.len() as f32;
    let tronco: Vec<Vec3> = vertices.iter().copied().filter(|v| ((v.x - eixo.x).powi(2) + (v.z - eixo.z).powi(2)).sqrt() < 0.6).collect();
    if tronco.len() < 4 {
        vertices
    } else {
        tronco
    }
}

/// Onde pôr a luz num modelo, conforme o jeito.
pub fn achar_lampada(vertices: &[Vec3], como: &str) -> Achado {
    let (mut mn, mut mx) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for v in vertices {
        mn = mn.min(*v);
        mx = mx.max(*v);
    }
    let h = (mx.y - mn.y).max(1e-3);
    let largura = (mx.x - mn.x).max(mx.z - mn.z);
    let meio = (mn + mx) * 0.5;
    let media = |vs: &[Vec3]| vs.iter().copied().sum::<Vec3>() / vs.len().max(1) as f32;
    let pontos = match como {
        "farol" => {
            // dois faróis na frente (a frente do modelo é +Z no glTF), a um terço da altura
            let frente = mx.z - 0.04;
            let y = mn.y + h * 0.36;
            let lado = (mx.x - mn.x) * 0.32;
            vec![Vec3::new(meio.x - lado, y, frente), Vec3::new(meio.x + lado, y, frente)]
        }
        "fogueira" => {
            // fogo no chão: no meio, a um terço da altura; tocha e vela: perto do topo
            let y = if h < 1.0 || largura > h { mn.y + h * 0.45 } else { mx.y - h * 0.08 };
            let topo: Vec<Vec3> = vertices.iter().copied().filter(|v| v.y > mx.y - (h * 0.15).max(0.03)).collect();
            let c = if largura > h { meio } else { media(&topo) };
            vec![Vec3::new(c.x, y, c.z)]
        }
        "tela" | "janela" | "neon" => {
            // na frente do modelo, no meio
            vec![Vec3::new(meio.x, meio.y, mx.z + 0.05)]
        }
        _ => {
            // poste, abajur: a cabeça da lâmpada. Poste com braço: a ponta do braço (o ponto alto mais longe do pé)
            let pe: Vec<Vec3> = vertices.iter().copied().filter(|v| v.y < mn.y + (h * 0.1).max(0.02)).collect();
            let eixo = media(&pe);
            // braço de poste de rua tem até ~3,5 m; mais longe que isso é fio de luz (poste de fiação), não lâmpada
            let braco_max = (h * 0.45).clamp(1.0, 3.5);
            let perto_do_eixo = |v: &Vec3| ((v.x - eixo.x).powi(2) + (v.z - eixo.z).powi(2)).sqrt() <= braco_max;
            let de_cima: Vec<Vec3> = vertices.iter().copied().filter(|v| v.y > mn.y + h * 0.65 && perto_do_eixo(v)).collect();
            let longe = de_cima
                .iter()
                .copied()
                .max_by(|a, b| {
                    let da = (a.x - eixo.x).powi(2) + (a.z - eixo.z).powi(2);
                    let db = (b.x - eixo.x).powi(2) + (b.z - eixo.z).powi(2);
                    da.total_cmp(&db)
                })
                .unwrap_or(meio);
            let distancia = ((longe.x - eixo.x).powi(2) + (longe.z - eixo.z).powi(2)).sqrt();
            if h > 2.2 && distancia > 0.45 && distancia > largura * 0.3 {
                let cabeca: Vec<Vec3> = de_cima.iter().copied().filter(|v| v.distance(longe) < (distancia * 0.45).clamp(0.25, 0.8)).collect();
                let c = media(&cabeca);
                let baixo = cabeca.iter().map(|v| v.y).fold(f32::MAX, f32::min);
                vec![Vec3::new(c.x, baixo - 0.04, c.z)]
            } else {
                let alto = if de_cima.is_empty() { mx.y } else { de_cima.iter().map(|v| v.y).fold(f32::MIN, f32::max) };
                let topo: Vec<Vec3> = vertices.iter().copied().filter(|v| perto_do_eixo(v) && v.y > alto - (h * 0.12).max(0.04)).collect();
                let c = if topo.is_empty() { meio } else { media(&topo) };
                // poste reto: logo abaixo do topo; abajur e lanterna: um pouco abaixo do topo, no miolo
                let y = if h > 2.2 { alto - h * 0.06 } else { alto - h * 0.22 };
                vec![Vec3::new(c.x, y, c.z)]
            }
        }
    };
    Achado { pontos: pontos.into_iter().map(para_blender).collect(), altura: h, largura }
}

// ================================================================ acender, apagar

pub fn luz_da_peca(p: &Peca) -> Option<&Map<String, Value>> {
    p.extra.get("luz").and_then(|v| v.as_object())
}

/// Monta o campo `luz` de uma peça: o jeito pronto mais o que veio em `ajustes` (cor, forca, alcance, angulo...).
pub fn montar_luz(como: &str, pontos: &[[f32; 3]], ajustes: &Value) -> Result<Value, String> {
    let j = jeito(como).ok_or_else(|| format!("não conheço o jeito de luz '{como}'; os que existem: {}", JEITOS.iter().map(|j| j.0).collect::<Vec<_>>().join(", ")))?;
    let direcao = match (como, j.2) {
        ("farol", _) => "frente",
        (_, "foco") => "baixo",
        _ => "todos",
    };
    let mut l = json!({
        "como": j.0, "tipo": j.2, "cor": j.3, "forca": j.4, "alcance": j.5, "sombra": j.7, "ligada": true,
        "direcao": direcao, "pontos": pontos, "bolinha": j.9,
    });
    if j.6 > 0.0 {
        l["angulo"] = json!(j.6);
    }
    if !j.8.is_empty() {
        l["pisca"] = json!(j.8);
    }
    for k in ["cor", "forca", "alcance", "angulo", "sombra", "ligada", "pisca", "direcao", "tipo", "bolinha", "pontos"] {
        if let Some(v) = ajustes.get(k) {
            l[k] = v.clone();
        }
    }
    Ok(l)
}

/// Acende uma peça (ou muda a luz dela). `como` vazio = escolhe pelo modelo. Devolve o campo `luz` posto.
pub fn acender(cena: &mut Cena, id: &str, como: Option<&str>, tipo_do_catalogo: &str, ajustes: &Value) -> Result<Value, String> {
    let p = cena.peca(id).ok_or_else(|| format!("não existe peça '{id}'"))?;
    let antiga = luz_da_peca(p).cloned();
    // só ajustes numa peça já acesa: mantém o resto como está
    if como.is_none() {
        if let Some(mut l) = antiga.clone() {
            for k in ["cor", "forca", "alcance", "angulo", "sombra", "ligada", "pisca", "direcao", "tipo", "bolinha", "pontos"] {
                if let Some(v) = ajustes.get(k) {
                    l.insert(k.into(), v.clone());
                }
            }
            l.insert("ligada".into(), ajustes.get("ligada").cloned().unwrap_or(json!(true)));
            let v = Value::Object(l);
            cena.peca_mut(id).unwrap().extra.insert("luz".into(), v.clone());
            return Ok(v);
        }
    }
    let v = luz_nova(p, como, tipo_do_catalogo, ajustes)?;
    cena.peca_mut(id).unwrap().extra.insert("luz".into(), v.clone());
    Ok(v)
}

/// A luz que combina com uma peça ainda sem luz: escolhe o jeito e acha a lâmpada no modelo.
pub fn luz_nova(p: &Peca, como: Option<&str>, tipo_do_catalogo: &str, ajustes: &Value) -> Result<Value, String> {
    // gente não é lâmpada (o "Campfire Parent" tem fogueira no nome): para o celular no rosto, use a luz solta "celular"
    if como.is_none() && tipo_do_catalogo == "character" {
        return Err(format!("{} é um personagem; use 'Escolher ponto' ou a luz solta 'celular'", p.nome));
    }
    let mut vertices = vertices_do_modelo(&p.arquivo)?;
    if eh_poste_de_fiacao(&format!("{} {}", p.modelo, p.nome)) {
        vertices = so_o_tronco(vertices);
    }
    let altura = {
        let (mn, mx) = vertices.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v.y), b.max(v.y)));
        mx - mn
    };
    let como = como.map(String::from).unwrap_or_else(|| jeito_pelo_modelo(&format!("{} {}", p.modelo, p.nome), tipo_do_catalogo, altura).to_string());
    let achado = achar_lampada(&vertices, &como);
    montar_luz(&como, &achado.pontos, ajustes)
}

/// A mudança de luz feita na peça principal repetida nas outras escolhidas: acender (cada uma acha a própria
/// lâmpada), tirar, ou os ajustes que mudaram (cor, força, alcance, ligada...). O lugar da lâmpada ("pontos")
/// só é copiado para peças do mesmo jeito que já têm luz quando foi ele que mudou. Devolve quantas mudaram.
pub fn repetir_nas_outras(cena: &mut Cena, outras: &[(String, String)], antes: Option<&Value>, depois: Option<&Value>) -> usize {
    let mut n = 0;
    for (id, tipo) in outras {
        match (antes, depois) {
            (_, None) => {
                if apagar(cena, id) {
                    n += 1;
                }
            }
            (None, Some(_)) => {
                if acender(cena, id, None, tipo, &json!({})).is_ok() {
                    n += 1;
                }
            }
            (Some(a), Some(d)) => {
                let Some(d) = d.as_object() else { continue };
                let mudados: Vec<(&String, &Value)> = d.iter().filter(|(k, v)| a.get(k.as_str()) != Some(*v)).collect();
                let tirados: Vec<&String> = a.as_object().map(|a| a.keys().filter(|k| !d.contains_key(k.as_str())).collect()).unwrap_or_default();
                let Some(p) = cena.peca_mut(id) else { continue };
                let Some(l) = p.extra.get_mut("luz").and_then(|v| v.as_object_mut()) else { continue };
                for (k, v) in &mudados {
                    l.insert((*k).clone(), (*v).clone());
                }
                for k in &tirados {
                    l.remove(k.as_str());
                }
                if !mudados.is_empty() || !tirados.is_empty() {
                    n += 1;
                }
            }
        }
    }
    n
}

/// A parte "Luz" do painel da peça: acender, escolher o ponto, mexer no lugar da lâmpada com números, cor, força.
/// Mexe direto em `p` (a cópia que o painel grava de volta). Devolve um recado para a barra de baixo.
pub fn painel(ui: &mut bevy_egui::egui::Ui, p: &mut Peca, tipo_do_catalogo: &str, modo: &mut crate::estado::Modo) -> Option<String> {
    use bevy_egui::egui;
    let mut recado = None;
    ui.heading("Luz");
    let escolhendo = matches!(modo, crate::estado::Modo::PontoDeLuz);
    let tem = luz_da_peca(p).is_some();
    let mut tirar = false;
    ui.horizontal_wrapped(|ui| {
        if !tem && ui.button("💡 Acender").on_hover_text("o programa acha a lâmpada no modelo e prende a luz na peça").clicked() {
            match luz_nova(p, None, tipo_do_catalogo, &json!({})) {
                Ok(v) => {
                    p.extra.insert("luz".into(), v);
                    recado = Some("Peça acesa (de dia a luz aparece pouco: use um clima de noite)".to_string());
                }
                Err(e) => recado = Some(format!("Não consegui acender: {e}")),
            }
        }
        if ui.selectable_label(escolhendo, "⌖ Escolher ponto").on_hover_text("clique aqui e depois no lugar da peça de onde a luz sai · Shift+clique põe mais pontos · botão direito sai").clicked() {
            *modo = if escolhendo { crate::estado::Modo::Normal } else { crate::estado::Modo::PontoDeLuz };
        }
        if tem && ui.button("🗑 Tirar luz").clicked() {
            tirar = true;
        }
    });
    if tirar {
        p.extra.remove("luz");
        return Some("Luz tirada da peça".into());
    }
    let Some(l) = p.extra.get_mut("luz").and_then(|v| v.as_object_mut()) else {
        ui.weak("Esta peça não tem luz.");
        return recado;
    };
    let num = |l: &Map<String, Value>, k: &str, padrao: f32| l.get(k).and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(padrao);
    let r3 = |x: f32| ((x as f64) * 1000.0).round() / 1000.0;
    let mut ligada = l.get("ligada").and_then(|v| v.as_bool()) != Some(false);
    let mut forca = num(l, "forca", 800.0);
    let mut alcance = num(l, "alcance", 15.0);
    let mut bolinha = num(l, "bolinha", 0.09);
    let s = cor_hex(l.get("cor").and_then(|v| v.as_str()).unwrap_or("#ffffff")).to_srgba();
    let mut cor = [s.red, s.green, s.blue];
    let mut direcao = l.get("direcao").and_then(|v| v.as_str()).unwrap_or("todos").to_string();
    let mut pontos: Vec<[f32; 3]> = l.get("pontos").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(tres).collect()).unwrap_or_default();
    let antes = (ligada, forca, alcance, bolinha, cor, direcao.clone(), pontos.clone());
    ui.horizontal(|ui| {
        ui.checkbox(&mut ligada, "ligada");
        ui.color_edit_button_rgb(&mut cor);
        ui.add(egui::DragValue::new(&mut forca).range(0.0..=100000.0).clamp_existing_to_range(false).speed(10.0).suffix(" W")).on_hover_text("força da luz");
        ui.add(egui::DragValue::new(&mut alcance).range(0.1..=500.0).clamp_existing_to_range(false).speed(0.2).prefix("até ").suffix(" m")).on_hover_text("até onde a luz chega");
    });
    ui.horizontal(|ui| {
        ui.label("Vai para");
        for (valor, nome) in [("todos", "todo lado"), ("baixo", "o chão"), ("frente", "a frente")] {
            if ui.selectable_label(direcao == valor, nome).clicked() {
                direcao = valor.to_string();
            }
        }
    });
    ui.label("Lugar da lâmpada").on_hover_text("arraste os números para levar a bolinha acesa: X para os lados, Y para a frente e o fundo, altura a partir do pé da peça");
    let mut apagar_ponto = None;
    let varios = pontos.len() > 1;
    for (n, pt) in pontos.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            for (k, v) in ["X", "Y", "altura"].iter().zip(pt.iter_mut()) {
                ui.add(egui::DragValue::new(v).speed(0.01).max_decimals(3).prefix(format!("{k} ")).suffix(" m"));
            }
            if varios && ui.small_button("✖").on_hover_text("tira este ponto").clicked() {
                apagar_ponto = Some(n);
            }
        });
    }
    if let Some(n) = apagar_ponto {
        pontos.remove(n);
    }
    ui.horizontal(|ui| {
        ui.label("Bolinha acesa");
        ui.add(egui::DragValue::new(&mut bolinha).range(0.0..=5.0).clamp_existing_to_range(false).speed(0.005).max_decimals(3).suffix(" m")).on_hover_text("tamanho da bolinha que brilha na lâmpada (0 = sem bolinha)");
    });
    if antes != (ligada, forca, alcance, bolinha, cor, direcao.clone(), pontos.clone()) {
        l.insert("ligada".into(), json!(ligada));
        l.insert("forca".into(), json!(r3(forca)));
        l.insert("alcance".into(), json!(r3(alcance)));
        l.insert("bolinha".into(), json!(r3(bolinha)));
        if antes.4 != cor {
            l.insert("cor".into(), json!(format!("#{:02x}{:02x}{:02x}", (cor[0] * 255.0).round() as u8, (cor[1] * 255.0).round() as u8, (cor[2] * 255.0).round() as u8)));
        }
        if antes.5 != direcao {
            l.insert("tipo".into(), json!(if direcao == "todos" { "ponto" } else { "foco" }));
            if direcao != "todos" && l.get("angulo").is_none() {
                l.insert("angulo".into(), json!(120.0));
            }
            l.insert("direcao".into(), json!(direcao));
        }
        l.insert("pontos".into(), json!(pontos.iter().map(|p| [r3(p[0]), r3(p[1]), r3(p[2])]).collect::<Vec<_>>()));
    }
    recado
}

/// Um ponto do mundo (eixos do Bevy) no espaço da peça (eixos do Blender, antes da escala): o formato de `pontos`.
pub fn ponto_na_peca(cena: &Cena, p: &Peca, mundo: Vec3) -> [f32; 3] {
    let escala = cena.escala_vec(p).max(Vec3::splat(1e-4));
    para_blender((giro_para_bevy(p.giro).inverse() * (mundo - blender_para_bevy(p.pos))) / escala)
}

/// Prende a luz num ponto escolhido (do mundo, eixos do Bevy). Peça já acesa: troca o lugar (ou soma mais um ponto,
/// com `somar`) e mantém cor e força. Peça sem luz: ganha o jeito que combina com o modelo, no ponto dado.
pub fn acender_no_ponto(cena: &mut Cena, id: &str, mundo: Vec3, somar: bool, como: Option<&str>, tipo_do_catalogo: &str, ajustes: &Value) -> Result<Value, String> {
    let p = cena.peca(id).ok_or_else(|| format!("não existe peça '{id}'"))?;
    let novo = ponto_na_peca(cena, p, mundo);
    let antiga = luz_da_peca(p).cloned();
    let mut pontos: Vec<[f32; 3]> = match (&antiga, somar) {
        (Some(l), true) => l.get("pontos").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(tres).collect()).unwrap_or_default(),
        _ => vec![],
    };
    pontos.push(novo);
    let mut aj = ajustes.clone();
    if !aj.is_object() {
        aj = json!({});
    }
    aj["pontos"] = json!(pontos);
    let v = match (antiga, como) {
        (Some(mut l), None) => {
            for k in ["cor", "forca", "alcance", "angulo", "sombra", "pisca", "direcao", "tipo", "bolinha", "pontos"] {
                if let Some(v) = aj.get(k) {
                    l.insert(k.into(), v.clone());
                }
            }
            l.insert("ligada".into(), aj.get("ligada").cloned().unwrap_or(json!(true)));
            Value::Object(l)
        }
        (_, como) => {
            let como = match como {
                Some(c) => c.to_string(),
                // gente não tem lâmpada: o ponto escolhido numa pessoa vira uma luz pequena (celular, lanterna na mão)
                None if tipo_do_catalogo == "character" => "tela".to_string(),
                None => {
                    let altura = vertices_do_modelo(&p.arquivo)
                        .map(|vs| {
                            let (mn, mx) = vs.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v.y), b.max(v.y)));
                            mx - mn
                        })
                        .unwrap_or(1.0);
                    jeito_pelo_modelo(&format!("{} {}", p.modelo, p.nome), tipo_do_catalogo, altura).to_string()
                }
            };
            montar_luz(&como, &pontos, &aj)?
        }
    };
    cena.peca_mut(id).unwrap().extra.insert("luz".into(), v.clone());
    Ok(v)
}

pub fn apagar(cena: &mut Cena, id: &str) -> bool {
    cena.peca_mut(id).is_some_and(|p| p.extra.remove("luz").is_some())
}

/// Liga ou desliga sem tirar a luz da peça.
pub fn ligar(cena: &mut Cena, id: &str, ligada: bool) -> bool {
    let Some(p) = cena.peca_mut(id) else { return false };
    let Some(l) = p.extra.get_mut("luz").and_then(|v| v.as_object_mut()) else { return false };
    l.insert("ligada".into(), json!(ligada));
    true
}

// ================================================================ na janela

#[derive(Component)]
pub struct LuzDePeca;

/// Luz que treme como fogo: (força de base, fase).
#[derive(Component)]
pub struct Fogo(pub f32, pub f32);

fn tres(v: &Value) -> Option<[f32; 3]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32])
}

/// Mantém as luzes das peças (e as bolinhas acesas) iguais ao que está na cena.
pub fn sincronizar(
    mut commands: Commands,
    doc: Res<Doc>,
    mut ultima: Local<String>,
    antigas: Query<Entity, With<LuzDePeca>>,
    mut malhas: ResMut<Assets<Mesh>>,
    mut materiais: ResMut<Assets<StandardMaterial>>,
    mut bola: Local<Option<Handle<Mesh>>>,
    raizes: Query<(Entity, &crate::mundo::PecaId)>,
) {
    // a luz fica presa na peça (filha dela): anda, gira e inclina junto quando o plano mexe a peça
    let raiz_de: std::collections::HashMap<&str, Entity> = raizes.iter().map(|(e, id)| (id.0.as_str(), e)).collect();
    let mut chave = String::new();
    for p in &doc.cena.mundo.pecas {
        if let Some(l) = luz_da_peca(p) {
            let raiz = raiz_de.get(p.id.as_str()).map(|e| e.to_bits()).unwrap_or(0);
            chave.push_str(&format!("{}:{raiz}:{:?}{:?}{}{:?}{}|", p.id, p.pos, p.giro, p.escala, p.esticar, Value::Object(l.clone())));
        }
    }
    if chave == *ultima {
        return;
    }
    *ultima = chave;
    for e in &antigas {
        commands.entity(e).despawn();
    }
    let malha = bola.get_or_insert_with(|| malhas.add(Sphere::new(1.0).mesh().ico(2).unwrap())).clone();
    let mut com_sombra = 0;
    for p in &doc.cena.mundo.pecas {
        let Some(l) = luz_da_peca(p) else { continue };
        if l.get("ligada").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        let num = |k: &str, padrao: f32| l.get(k).and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(padrao);
        let giro = giro_para_bevy(p.giro);
        let escala = doc.cena.escala_vec(p);
        let base = blender_para_bevy(p.pos);
        let cor = cor_hex(l.get("cor").and_then(|v| v.as_str()).unwrap_or("#ffffff"));
        let forca = num("forca", 800.0).max(0.0) * WATT_EM_LUMEN;
        let alcance = num("alcance", 15.0).max(0.1);
        let fogo = l.get("pisca").and_then(|v| v.as_str()) == Some("fogo");
        let direcao = l.get("direcao").and_then(|v| v.as_str()).unwrap_or("todos");
        let raio = num("bolinha", 0.09).max(0.0) * escala.max_element().max(0.05);
        // de onde a peça está parada (no mundo) para o espaço dela: assim a luz vira filha e segue a peça
        let pai = raiz_de.get(p.id.as_str()).copied();
        let para_dentro = Transform { translation: base, rotation: giro, scale: escala }.to_matrix().inverse();
        let no_pai = |t: Transform| if pai.is_some() { Transform::from_matrix(para_dentro * t.to_matrix()) } else { t };
        let pontos: Vec<[f32; 3]> = l.get("pontos").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(tres).collect()).unwrap_or_default();
        for (n, ponto) in pontos.iter().enumerate() {
            let lugar = base + giro * (escala * blender_para_bevy(*ponto));
            let sombra = l.get("sombra").and_then(|v| v.as_bool()).unwrap_or(true) && com_sombra < MAX_COM_SOMBRA;
            if sombra {
                com_sombra += 1;
            }
            let fase = crate::cena::sorte(&format!("{}:{n}:fogo", p.id)) * 50.0;
            let mut luz = if direcao == "todos" {
                commands.spawn((PointLight { color: cor, intensity: forca, range: alcance, radius: 0.05, shadow_maps_enabled: sombra, ..default() }, no_pai(Transform::from_translation(lugar))))
            } else {
                // para baixo: o chão embaixo; para a frente: para onde a peça olha (a frente do modelo é +Z), um pouco para baixo
                let alvo = if direcao == "baixo" { lugar - Vec3::Y } else { lugar + giro * Vec3::new(0.0, -0.12, 1.0) };
                let para_cima = if direcao == "baixo" { giro * Vec3::Z } else { Vec3::Y };
                let meio = (num("angulo", 60.0) * 0.5).clamp(1.0, 88.0).to_radians();
                commands.spawn((
                    SpotLight { color: cor, intensity: forca, range: alcance, radius: 0.05, shadow_maps_enabled: sombra, outer_angle: meio, inner_angle: meio * 0.7, ..default() },
                    no_pai(Transform::from_translation(lugar).looking_at(alvo, para_cima)),
                ))
            };
            luz.insert((LuzDePeca, Name::new(format!("Luz de {}", p.nome))));
            if let Some(pai) = pai {
                luz.insert(ChildOf(pai));
            }
            if fogo {
                luz.insert(Fogo(forca, fase));
            }
            // a bolinha acesa e o halo: sem sombra, sem entrar no "assentar" (sem caixa de limites)
            if raio > 0.0 {
                let claro = cor.to_linear();
                let miolo = Color::LinearRgba(LinearRgba::new(claro.red * 0.5 + 0.5, claro.green * 0.5 + 0.5, claro.blue * 0.5 + 0.5, 1.0));
                for (r, material) in [
                    (raio, StandardMaterial { base_color: miolo, unlit: true, ..default() }),
                    (raio * 2.6, StandardMaterial { base_color: cor.with_alpha(0.16), unlit: true, alpha_mode: AlphaMode::Blend, ..default() }),
                ] {
                    let mut b = commands.spawn((
                        Mesh3d(malha.clone()),
                        MeshMaterial3d(materiais.add(material)),
                        no_pai(Transform::from_translation(lugar).with_scale(Vec3::splat(r))),
                        NoFrustumCulling,
                        NotShadowCaster,
                        LuzDePeca,
                        Name::new("Brilho da lâmpada"),
                    ));
                    if let Some(pai) = pai {
                        b.insert(ChildOf(pai));
                    }
                }
            }
        }
    }
}

/// O tremor do fogo no segundo `t` (0,75 a 1,1): o mesmo cálculo da ponte do Blender não é preciso, é só para a prévia.
pub fn tremor(t: f32, fase: f32) -> f32 {
    let x = t + fase;
    0.93 + 0.09 * (x * 9.1).sin() + 0.06 * (x * 23.7).sin() + 0.03 * (x * 61.3).sin()
}

pub fn tremer(tempo: Res<Time>, mut pontos: Query<(&Fogo, &mut PointLight)>, mut focos: Query<(&Fogo, &mut SpotLight), Without<PointLight>>) {
    let t = tempo.elapsed_secs();
    for (f, mut l) in &mut pontos {
        l.intensity = f.0 * tremor(t, f.1);
    }
    for (f, mut l) in &mut focos {
        l.intensity = f.0 * tremor(t, f.1);
    }
}

// ================================================================ MCP

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    let jeitos: Vec<&str> = JEITOS.iter().map(|j| j.0).collect();
    json!([
        {"name":"acender","description":"Acende peças da cena: poste, lanterna, abajur, fogueira, tocha, letreiro, tela, carro (faróis). O Criador acha onde fica a lâmpada no modelo e prende a luz NA PEÇA: mover, copiar ou espalhar leva a luz junto, e a lâmpada ganha uma bolinha acesa com halo. Para escolher você mesmo de onde a luz sai, dê 'id' e 'ponto' = [x,y,z] da CENA (o lugar exato, como em 'por'): a luz fica presa nesse ponto da peça; somar=true põe mais um ponto sem tirar os outros (um varal de lâmpadas, dois faróis). Sem argumentos, lista as peças com luz e os jeitos. Dê 'id', 'ids', ou 'modelo' (acende todas as peças daquele modelo). 'como' escolhe o jeito (sem ele, o Criador escolhe pelo nome e pela altura do modelo). apagar=true tira a luz; ligada=false só desliga. Combine com o clima 'noite' para a luz aparecer. Vai para o Blender.",
         "inputSchema":{"type":"object","properties":{
            "id":{"type":"string"},"ids":{"type":"array","items":{"type":"string"}},
            "modelo":{"type":"string","description":"id do catálogo: vale para todas as peças desse modelo na cena"},
            "como":{"type":"string","enum":jeitos},
            "cor":{"type":"string","description":"hex"},
            "forca":num("watts do Blender (poste 1800, abajur 260, fogueira 700, farol 2600)"),
            "alcance":num("metros"),
            "angulo":num("abertura do foco em graus"),
            "sombra":{"type":"boolean"},
            "pisca":{"type":"string","description":"'fogo' treme; '' fica firme"},
            "ligada":{"type":"boolean","description":"false desliga sem tirar a luz da peça"},
            "pontos":{"type":"array","description":"onde fica a lâmpada, no espaço da peça: [[x,y,z],...] (z para cima, y para o fundo). Só se o lugar achado ficou errado."},
            "ponto":{"type":"array","items":{"type":"number"},"description":"[x,y,z] na cena (metros, z para cima): de onde a luz sai. Precisa de 'id' (uma peça só). Para achar o lugar, veja o tamanho da peça em ver_peca ou tire uma foto."},
            "somar":{"type":"boolean","description":"com 'ponto': acrescenta esse ponto aos que a peça já tem"},
            "direcao":{"type":"string","enum":["todos","baixo","frente"],"description":"para onde a luz vai: todos os lados, foco para o chão ou foco para a frente da peça"},
            "apagar":{"type":"boolean"}}}}
    ])
}

/// Peças com luz, para listar.
pub fn resumo(cena: &Cena) -> Vec<Value> {
    cena.mundo
        .pecas
        .iter()
        .filter_map(|p| luz_da_peca(p).map(|l| json!({"id": p.id, "nome": p.nome, "modelo": p.modelo, "como": l.get("como"), "ligada": l.get("ligada"), "forca": l.get("forca"), "pontos": l.get("pontos")})))
        .collect()
}

pub fn executar(a: &Value, ctx: &mut crate::mcp::Contexto) -> Result<Value, String> {
    let mut ids: Vec<String> = a.get("ids").and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    if let Some(id) = a.get("id").and_then(|v| v.as_str()) {
        ids.push(id.to_string());
    }
    if let Some(m) = a.get("modelo").and_then(|v| v.as_str()) {
        ids.extend(ctx.doc.cena.mundo.pecas.iter().filter(|p| p.modelo == m).map(|p| p.id.clone()));
    }
    if ids.is_empty() {
        if a.get("modelo").is_some() {
            return Err("nenhuma peça desse modelo na cena".into());
        }
        return Ok(json!({
            "acesas": resumo(&ctx.doc.cena),
            "jeitos": JEITOS.iter().map(|j| json!({"como": j.0, "o_que_e": j.1})).collect::<Vec<_>>(),
        }));
    }
    ids.sort();
    ids.dedup();
    if a.get("apagar").and_then(|v| v.as_bool()) == Some(true) {
        let mut n = 0;
        ctx.doc.editar(|c| n = ids.iter().filter(|id| apagar(c, id)).count());
        ctx.registro.add(format!("IA apagou a luz de {n} peça(s)"));
        return Ok(json!({"apagadas": n}));
    }
    let como = a.get("como").and_then(|v| v.as_str()).map(String::from);
    if let Some(pt) = a.get("ponto") {
        let pt = tres(pt).ok_or("'ponto' é [x, y, z] na cena")?;
        if ids.len() != 1 {
            return Err("'ponto' vale para uma peça só: dê 'id'".into());
        }
        let id = ids[0].clone();
        let tipo = ctx.doc.cena.peca(&id).and_then(|p| ctx.catalogo.por_id(&p.modelo)).map(|i| i.tipo.clone()).unwrap_or_default();
        let somar = a.get("somar").and_then(|v| v.as_bool()) == Some(true);
        let mut r = Err(String::new());
        ctx.doc.editar(|c| r = acender_no_ponto(c, &id, blender_para_bevy(pt), somar, como.as_deref(), &tipo, a));
        let l = r?;
        ctx.registro.add(format!("IA prendeu a luz em {id} no ponto escolhido"));
        return Ok(json!({"id": id, "como": l["como"], "pontos_na_peca": l["pontos"], "direcao": l["direcao"], "ligada": l["ligada"]}));
    }
    let tipos: Vec<String> = ids.iter().map(|id| ctx.doc.cena.peca(id).and_then(|p| ctx.catalogo.por_id(&p.modelo)).map(|i| i.tipo.clone()).unwrap_or_default()).collect();
    let mut feitas = vec![];
    let mut erros = vec![];
    ctx.doc.editar(|c| {
        for (id, tipo) in ids.iter().zip(&tipos) {
            match acender(c, id, como.as_deref(), tipo, a) {
                Ok(l) => feitas.push(json!({"id": id, "como": l["como"], "pontos": l["pontos"], "ligada": l["ligada"]})),
                Err(e) => erros.push(format!("{id}: {e}")),
            }
        }
    });
    ctx.registro.add(format!("IA acendeu {} peça(s)", feitas.len()));
    let mut r = json!({"acesas": feitas.len(), "pecas": feitas.iter().take(12).collect::<Vec<_>>()});
    if !erros.is_empty() {
        r["erros"] = json!(erros);
    }
    let clima = crate::clima::da_cena(&ctx.doc.cena, &ctx.config);
    if clima.sol_forca > 3000.0 {
        r["dica"] = json!("o clima está claro: a luz aparece pouco de dia; use clima 'noite', 'anoitecer' ou 'noite_chuva' para ver");
    }
    Ok(r)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ajuste_de_luz_vale_para_as_outras_escolhidas() {
        let mut c = Cena::default();
        for id in ["a", "b", "c"] {
            let mut p: Peca = serde_json::from_value(json!({"id": id, "nome": id, "modelo": "m", "arquivo": "", "pos": [0.0, 0.0, 0.0]})).unwrap();
            if id != "c" {
                p.extra.insert("luz".into(), json!({"cor": "#ffffff", "forca": 800.0, "pontos": [[0.0, 0.0, 3.0]], "ligada": true}));
            }
            c.mundo.pecas.push(p);
        }
        let antes = json!({"cor": "#ffffff", "forca": 800.0, "pontos": [[0.0, 0.0, 5.0]], "ligada": true});
        let depois = json!({"cor": "#ff0000", "forca": 800.0, "pontos": [[0.0, 0.0, 5.0]], "ligada": true});
        let outras = vec![("b".to_string(), String::new()), ("c".to_string(), String::new())];
        // só a cor mudou: "b" pega a cor e mantém a lâmpada no lugar dela; "c" (sem luz) fica como está
        assert_eq!(repetir_nas_outras(&mut c, &outras, Some(&antes), Some(&depois)), 1);
        let b = luz_da_peca(c.peca("b").unwrap()).unwrap();
        assert_eq!(b["cor"], json!("#ff0000"));
        assert_eq!(b["pontos"], json!([[0.0, 0.0, 3.0]]));
        // tirar a luz da principal tira das outras
        assert_eq!(repetir_nas_outras(&mut c, &outras, Some(&depois), None), 1);
        assert!(luz_da_peca(c.peca("b").unwrap()).is_none());
    }

    fn poste_com_braco() -> Vec<Vec3> {
        // haste de 6 m no meio e um braço que sai 1,5 m para +X no alto, com a cabeça na ponta
        let mut v = vec![];
        for i in 0..=60 {
            let y = i as f32 * 0.1;
            v.push(Vec3::new(0.05, y, 0.05));
            v.push(Vec3::new(-0.05, y, -0.05));
        }
        for i in 0..=15 {
            v.push(Vec3::new(i as f32 * 0.1, 6.0, 0.0));
        }
        for (dx, dz) in [(-0.2, -0.1), (0.2, -0.1), (0.2, 0.1), (-0.2, 0.1)] {
            v.push(Vec3::new(1.5 + dx, 5.85, dz));
            v.push(Vec3::new(1.5 + dx, 6.0, dz));
        }
        v
    }

    #[test]
    fn poste_com_braco_tem_a_luz_na_ponta_do_braco() {
        let a = achar_lampada(&poste_com_braco(), "poste");
        assert_eq!(a.pontos.len(), 1);
        let p = a.pontos[0];
        assert!(p[0] > 1.1, "a luz fica na ponta do braço, não na haste: {p:?}");
        assert!(p[2] > 5.5 && p[2] < 5.9, "logo abaixo da cabeça: {p:?}");
    }

    #[test]
    fn poste_de_fiacao_tem_a_luz_no_alto_do_poste_e_nao_na_ponta_do_fio() {
        // poste de 9 m com uma travessa e um fio que vai 8 m para o lado
        let mut vs = vec![];
        for y in [0.0, 3.0, 6.0, 9.0] {
            vs.extend([Vec3::new(-0.15, y, -0.15), Vec3::new(0.15, y, 0.15)]);
        }
        vs.extend([Vec3::new(-1.0, 8.6, 0.0), Vec3::new(1.0, 8.6, 0.0)]);
        vs.extend([Vec3::new(-0.8, 8.5, 2.0), Vec3::new(-0.8, 8.4, 5.0), Vec3::new(-0.8, 8.6, 8.0)]);
        let a = achar_lampada(&vs, "poste");
        let p = a.pontos[0];
        assert!((p[0]).abs() < 1.0 && (p[1]).abs() < 1.0, "{p:?}");
        assert!(p[2] > 7.5 && p[2] < 9.0, "{p:?}");
    }

    #[test]
    fn poste_reto_e_abajur() {
        let reto: Vec<Vec3> = (0..=50).flat_map(|i| [Vec3::new(0.1, i as f32 * 0.1, 0.1), Vec3::new(-0.1, i as f32 * 0.1, -0.1)]).collect();
        let p = achar_lampada(&reto, "poste").pontos[0];
        assert!(p[0].abs() < 0.11 && p[2] > 4.5, "{p:?}");
        let abajur: Vec<Vec3> = (0..=5).flat_map(|i| [Vec3::new(0.15, i as f32 * 0.1, 0.15), Vec3::new(-0.15, i as f32 * 0.1, -0.15)]).collect();
        let q = achar_lampada(&abajur, "abajur").pontos[0];
        assert!(q[2] > 0.3 && q[2] < 0.5, "{q:?}");
    }

    #[test]
    fn ponto_escolhido_vai_para_o_espaco_da_peca_e_volta() {
        let mut cena = Cena::default();
        let p: Peca = serde_json::from_value(json!({"id":"p1","nome":"x","modelo":"m","arquivo":"","pos":[3.0,-2.0,0.5],"giro":[0.0,0.0,90.0],"escala":2.0})).unwrap();
        cena.mundo.pecas.push(p.clone());
        // um ponto 1 m acima do pé da peça, no mundo
        let mundo = blender_para_bevy([3.0, -2.0, 1.5]);
        let local = ponto_na_peca(&cena, &p, mundo);
        assert!(local[0].abs() < 1e-3 && local[1].abs() < 1e-3 && (local[2] - 0.5).abs() < 1e-3, "{local:?}");
        // e a conta de volta (a mesma de `sincronizar`) cai no mesmo lugar
        let volta = blender_para_bevy(p.pos) + giro_para_bevy(p.giro) * (cena.escala_vec(&p) * blender_para_bevy(local));
        assert!(volta.distance(mundo) < 1e-3);
        let l = acender_no_ponto(&mut cena, "p1", mundo, false, Some("abajur"), "prop", &json!({})).unwrap();
        assert_eq!(l["pontos"].as_array().unwrap().len(), 1);
        let l = acender_no_ponto(&mut cena, "p1", mundo + Vec3::X, true, None, "prop", &json!({})).unwrap();
        assert_eq!(l["pontos"].as_array().unwrap().len(), 2);
        assert_eq!(l["como"], "abajur");
        let l = acender_no_ponto(&mut cena, "p1", mundo, false, None, "prop", &json!({})).unwrap();
        assert_eq!(l["pontos"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn carro_ganha_dois_farois_na_frente() {
        // caixa de 1,8 de largura, 1,4 de altura e 4 de comprimento (frente em +Z do glTF = -Y do Blender)
        let mut v = vec![];
        for x in [-0.9, 0.9] {
            for y in [0.0, 1.4] {
                for z in [-2.0, 2.0] {
                    v.push(Vec3::new(x, y, z));
                }
            }
        }
        let a = achar_lampada(&v, "farol");
        assert_eq!(a.pontos.len(), 2);
        assert!(a.pontos[0][0] < 0.0 && a.pontos[1][0] > 0.0);
        assert!(a.pontos.iter().all(|p| p[1] < -1.9 && p[2] > 0.4 && p[2] < 0.6), "{:?}", a.pontos);
    }

    #[test]
    fn jeito_pelo_nome_e_campo_da_luz() {
        assert_eq!(jeito_pelo_modelo("stone-ring-campfire-aa11bb", "prop", 0.5), "fogueira");
        assert_eq!(jeito_pelo_modelo("cobra-head-street-light-3e25b8", "prop", 8.0), "poste_branco");
        assert_eq!(jeito_pelo_modelo("timber-utility-pole", "prop", 9.0), "poste");
        assert_eq!(jeito_pelo_modelo("camping-lantern-21d14b", "prop", 0.3), "abajur");
        assert_eq!(jeito_pelo_modelo("family-minivan-924de0", "vehicle", 1.8), "farol");
        assert_eq!(jeito_pelo_modelo("wooden-hand-cart-3ae5b5", "prop", 1.0), "abajur");
        let l = montar_luz("poste", &[[0.0, 0.0, 5.0]], &json!({"forca": 900})).unwrap();
        assert_eq!(l["direcao"], "baixo");
        assert_eq!(l["forca"], 900);
        assert_eq!(montar_luz("fogueira", &[[0.0; 3]], &json!({})).unwrap()["pisca"], "fogo");
        assert_eq!(montar_luz("farol", &[[0.0; 3]], &json!({})).unwrap()["direcao"], "frente");
        assert!(montar_luz("laser", &[], &json!({})).is_err());
        let t = tremor(1.0, 3.0);
        assert!(t > 0.7 && t < 1.15);
    }
}
