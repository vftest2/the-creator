//! Direção: o tempo do plano, a câmera no tempo, personagens andando nas trilhas (Walk/Run/Idle),
//! o resumo do plano em português e a conferência antes do render.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::animation::graph::{AnimationGraph, AnimationGraphHandle, AnimationNodeIndex};
use bevy::gltf::Gltf;
use bevy::picking::mesh_picking::ray_cast::MeshRayCast;
use bevy::prelude::*;
use serde::Serialize;

use crate::cena::{blender_para_bevy, bevy_para_blender, giro_para_bevy, Acao, Cena, Peca, Plano, Pose};
use crate::estado::Doc;
use crate::mundo::{descendentes, superficie_abaixo, Limites, PecaId, RevisaoVista};
use crate::personagem::{BibliotecaPoses, Esqueleto};

/// Metros por ciclo de passo (como no EP001: Walk 1,4 m, Run 2,6 m).
pub const PASSO_WALK: f32 = 1.4;
pub const PASSO_RUN: f32 = 2.6;

/// O relógio da direção.
#[derive(Resource, Default)]
pub struct Tempo {
    pub plano: Option<String>,
    pub t: f32,
    pub tocando: bool,
    /// Ver pela câmera do plano (com o quadro 9:16).
    pub vista: bool,
    /// Modo Assistir: ao fim de um plano, passa para o próximo (como um vídeo).
    pub sequencia: bool,
    /// No modo Assistir, volta ao primeiro plano depois do último.
    pub repetir: bool,
}

/// Fotos das miniaturas dos planos (faixa do Assistir): tiradas sozinhas quando o plano passa pela câmera dele.
#[derive(Resource, Default)]
pub struct FotosDosPlanos {
    /// (cena, plano) → (assinatura do plano, revisão da cena, quando)
    feitas: HashMap<(std::path::PathBuf, String), (u64, u64, std::time::Instant)>,
    ultima: Option<std::time::Instant>,
}

/// Onde fica a miniatura de um plano (junto das fotos dos projetos da tela inicial).
pub fn foto_do_plano(config: &crate::config::Config, cena: &std::path::Path, plano: &str) -> std::path::PathBuf {
    let projeto = crate::inicio::foto_do_projeto(config, cena);
    let base = projeto.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let limpo: String = plano.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    projeto.parent().map(|p| p.to_path_buf()).unwrap_or_default().join("planos").join(format!("{base}--{limpo}.png"))
}

fn assinatura(texto: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in texto.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Tira a miniatura do plano que está passando pela câmera dele (um pouco depois do começo), quando ela ainda não
/// existe, quando o plano mudou, ou quando a cena mudou e a foto tem mais de 20 s.
pub fn fotografar_planos(
    doc: Res<Doc>,
    config: Res<crate::config::Config>,
    tempo: Res<Tempo>,
    mut fotos: ResMut<crate::mcp::FotosPendentes>,
    para_arquivo: Res<crate::cenarios::FotosCenario>,
    mut feitas: ResMut<FotosDosPlanos>,
) {
    if !tempo.vista || doc.cena.mundo.pecas.is_empty() {
        return;
    }
    let Some(id) = tempo.plano.clone() else { return };
    let Some(p) = doc.cena.plano(&id) else { return };
    if tempo.t < (p.segundos * 0.3).min(0.8) || feitas.ultima.is_some_and(|u| u.elapsed().as_secs_f32() < 1.5) {
        return;
    }
    let assin = assinatura(&serde_json::to_string(p).unwrap_or_default());
    let destino = foto_do_plano(&config, &doc.caminho, &id);
    let chave = (doc.caminho.clone(), id.clone());
    let refazer = match feitas.feitas.get(&chave) {
        None => true,
        Some((a, rev, quando)) => *a != assin || (*rev != doc.revisao && quando.elapsed().as_secs() > 20),
    };
    if !refazer {
        return;
    }
    if let Some(pasta) = destino.parent() {
        let _ = std::fs::create_dir_all(pasta);
    }
    crate::cenarios::fotografar_para(destino, &mut fotos, &para_arquivo);
    let agora = std::time::Instant::now();
    feitas.feitas.insert(chave, (assin, doc.revisao, agora));
    feitas.ultima = Some(agora);
}

/// Os planos como um vídeo só: (id, onde começa, duração), na ordem da cena.
pub fn linha_do_video(cena: &Cena) -> Vec<(String, f32, f32)> {
    let mut inicio = 0.0;
    cena.planos
        .iter()
        .map(|p| {
            let x = (p.id.clone(), inicio, p.segundos.max(0.0));
            inicio += p.segundos.max(0.0);
            x
        })
        .collect()
}

/// Qual plano e qual segundo dele cai no segundo `s` do vídeo inteiro.
pub fn no_video(cena: &Cena, s: f32) -> Option<(String, f32)> {
    let linha = linha_do_video(cena);
    let ultimo = linha.last()?.clone();
    for (id, a, d) in &linha {
        if s < a + d {
            return Some((id.clone(), (s - a).max(0.0)));
        }
    }
    Some((ultimo.0, ultimo.2))
}

/// Avança o relógio: dentro do plano, ou para o próximo no modo Assistir.
pub fn avancar(cena: &Cena, tempo: &mut Tempo, dt: f32) {
    let Some(p) = tempo.plano.as_ref().and_then(|id| cena.plano(id)) else { return };
    let seg = p.segundos;
    if tempo.tocando {
        tempo.t += dt;
        if tempo.t >= seg {
            let i = cena.planos.iter().position(|x| x.id == p.id).unwrap_or(0);
            let proximo = if tempo.sequencia { cena.planos.get(i + 1).or(if tempo.repetir { cena.planos.first() } else { None }) } else { None };
            match proximo {
                Some(n) => {
                    tempo.t = (tempo.t - seg).clamp(0.0, n.segundos);
                    tempo.plano = Some(n.id.clone());
                    return;
                }
                None => {
                    tempo.t = seg;
                    tempo.tocando = false;
                }
            }
        }
    }
    tempo.t = tempo.t.clamp(0.0, seg);
}

// ============================================================ câmera no tempo

fn suave(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Posição e alvo da câmera (Bevy) no segundo `t` do plano.
pub fn camera_no_tempo(p: &Plano, t: f32) -> Option<(Vec3, Vec3)> {
    let ch = &p.camera.chaves;
    if ch.is_empty() {
        return None;
    }
    let mut ord: Vec<_> = ch.iter().collect();
    ord.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let (pos, alvo) = if t <= ord[0].t {
        (ord[0].pos, ord[0].alvo)
    } else if t >= ord[ord.len() - 1].t {
        let u = ord[ord.len() - 1];
        (u.pos, u.alvo)
    } else {
        let i = ord.windows(2).position(|w| t >= w[0].t && t <= w[1].t).unwrap_or(0);
        let (a, b) = (ord[i], ord[i + 1]);
        let k = suave((t - a.t) / (b.t - a.t).max(1e-4));
        let mix = |x: [f32; 3], y: [f32; 3]| [x[0] + (y[0] - x[0]) * k, x[1] + (y[1] - x[1]) * k, x[2] + (y[2] - x[2]) * k];
        (mix(a.pos, b.pos), mix(a.alvo, b.alvo))
    };
    let mut alvo = blender_para_bevy(alvo);
    if p.camera.tremor > 0.0 {
        // câmera na mão: soma de senos (sempre igual para o mesmo t, então o render bate)
        let s = p.camera.tremor * 0.06;
        alvo += Vec3::new(
            (t * 1.7).sin() * 0.6 + (t * 4.3 + 1.0).sin() * 0.4,
            (t * 2.1 + 2.0).sin() * 0.6 + (t * 5.2).sin() * 0.3,
            (t * 1.3 + 4.0).sin() * 0.5,
        ) * s;
    }
    Some((blender_para_bevy(pos), alvo))
}

/// Ângulo vertical da lente (sensor de 36 mm na altura do quadro 9:16).
pub fn fov_vertical(lente_mm: f32) -> f32 {
    2.0 * (18.0 / lente_mm.max(1.0)).atan()
}

/// Projeta um ponto (Bevy) na câmera do plano. Devolve (x, y) de -1 a 1 (y para cima) ou None se atrás.
pub fn projetar(p: &Plano, t: f32, ponto: Vec3) -> Option<Vec2> {
    let (pos, alvo) = camera_no_tempo(p, t)?;
    let vista = Transform::from_translation(pos).looking_at(alvo, Vec3::Y).compute_affine().inverse();
    let local = vista.transform_point3(ponto);
    if local.z > -0.05 {
        return None;
    }
    let f = 1.0 / (fov_vertical(p.camera.lente) * 0.5).tan();
    let aspecto = 9.0 / 16.0;
    Some(Vec2::new(local.x * f / aspecto / -local.z, local.y * f / -local.z))
}

// ============================================================ personagens no tempo

#[derive(Clone, Debug)]
pub struct EstadoAtor {
    pub pos: [f32; 3],
    pub giro_z: f32,
    /// Carro na ladeira (o balanço da suspensão é só da carroceria, em `vento::girar_rodas`): graus em volta do X da peça (nariz para cima = negativo, como no Blender).
    pub inclinacao: f32,
    /// Carro numa rua inclinada para o lado: graus em volta do Y da peça.
    pub rolagem: f32,
    /// (animação, tempo dentro da animação em "ciclos" ou segundos)
    pub animacao: Option<(String, AnimTempo)>,
    pub pose: Option<Pose>,
    /// false: a pose guardada na peça não vale (a animação que veio do Blender ou a multidão correndo manda no corpo todo)
    pub pose_da_peca: bool,
    /// Transição suave: o movimento da ação anterior, ainda saindo, e o peso dele (1 → 0 em `MISTURA_CORPO`).
    pub anterior: Option<((String, AnimTempo), f32)>,
}

/// Quanto dura a troca suave de um movimento para outro (10 quadros a 30 qps, como a do rosto).
/// O Blender faz igual: a faixa nova entra com "blend in" de 10 quadros sobre a anterior, que continua tocando.
pub const MISTURA_CORPO: f32 = 10.0 / 30.0;

/// Quadro da linha do tempo do Blender no segundo `t` de um plano (o 1º plano começa no quadro 1, como em montar_planos).
pub fn quadro_do_plano(cena: &Cena, plano: &str, t: f32) -> f32 {
    let mut f = 1.0;
    for pl in &cena.planos {
        if pl.id == plano {
            return f + t * cena.fps;
        }
        f += (pl.segundos * cena.fps).round().max(1.0);
    }
    f + t * cena.fps
}

/// Animação que veio do Blender (multidão, carros): onde a raiz está e que faixa toca no quadro `f`.
pub fn estado_blender(p: &Peca, f: f32) -> Option<([f32; 3], f32, Option<(String, f32)>)> {
    let anim = p.extra.get("blender")?.get("anim")?;
    let fps = anim.get("fps").and_then(|v| v.as_f64()).unwrap_or(30.0) as f32;
    let quadro = anim.get("quadro").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
    let mut pos = p.pos;
    let mut giro = p.giro[2];
    if let Some(tr) = anim.get("trajeto").filter(|t| !t.is_null()) {
        let ini = tr.get("inicio").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let lista = tr.get("pos").and_then(|v| v.as_array())?;
        let n = lista.len();
        if n > 0 {
            let ler = |q: f32| -> [f32; 3] {
                let x = (q - ini).clamp(0.0, (n - 1) as f32);
                let (i0, i1) = (x.floor() as usize, (x.ceil() as usize).min(n - 1));
                let k = x - x.floor();
                let v = |i: usize, c: usize| lista[i].get(c).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                [0, 1, 2].map(|c| v(i0, c) + (v(i1, c) - v(i0, c)) * k)
            };
            let (agora, base) = (ler(f), ler(quadro));
            pos = [p.pos[0] + agora[0] - base[0], p.pos[1] + agora[1] - base[1], p.pos[2] + agora[2] - base[2]];
            if let Some(g) = tr.get("giro").and_then(|v| v.as_array()) {
                let gl = |q: f32| -> f32 {
                    let i = ((q - ini).round().clamp(0.0, (g.len().max(1) - 1) as f32)) as usize;
                    g.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32
                };
                giro = p.giro[2] + gl(f) - gl(quadro);
            }
        }
    }
    // a faixa de cima que está tocando neste quadro (como o NLA do Blender, segurando a ponta fora dela)
    let mut faixas: Vec<(String, f32, f32, i64)> = anim
        .get("faixas")
        .and_then(|v| v.as_array())
        .map(|l| {
            l.iter()
                .filter_map(|x| {
                    Some((
                        x.get("nome")?.as_str()?.to_string(),
                        x.get("inicio")?.as_f64()? as f32,
                        x.get("fim")?.as_f64()? as f32,
                        x.get("ordem").and_then(|v| v.as_i64()).unwrap_or(0),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    faixas.sort_by(|a, b| b.3.cmp(&a.3));
    let escolhida = faixas
        .iter()
        .find(|(_, i, e, _)| f >= *i && f <= *e)
        .or_else(|| faixas.iter().filter(|(_, _, e, _)| *e < f).max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal)))
        .or_else(|| faixas.iter().min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)));
    let clip = escolhida.map(|(n, i, e, _)| (n.clone(), (f.clamp(*i, *e) - i) / fps));
    Some((pos, giro, clip))
}

#[derive(Clone, Copy, Debug)]
pub enum AnimTempo {
    /// metros andados (Walk/Run: o passo casa com a distância)
    Distancia(f32),
    /// segundos (Idle)
    Segundos(f32),
    /// segundos exatos dentro do clipe (animação que veio do Blender: sem repetir)
    Absoluto(f32),
}

pub fn comprimento(trilha: &[[f32; 2]]) -> f32 {
    trilha.windows(2).map(|w| Vec2::from(w[0]).distance(Vec2::from(w[1]))).sum()
}

fn ponto_na_trilha(trilha: &[[f32; 2]], s: f32) -> ([f32; 2], f32) {
    let mut resto = s;
    for w in trilha.windows(2) {
        let (a, b) = (Vec2::from(w[0]), Vec2::from(w[1]));
        let l = a.distance(b);
        if resto <= l || l == 0.0 {
            let k = if l > 0.0 { resto / l } else { 0.0 };
            let p = a + (b - a) * k.clamp(0.0, 1.0);
            let d = b - a;
            let giro = crate::mcp::giro_olhando([0.0, 0.0], [d.x, d.y]).unwrap_or(0.0);
            return ([p.x, p.y], giro);
        }
        resto -= l;
    }
    let n = trilha.len();
    let d = Vec2::from(trilha[n - 1]) - Vec2::from(trilha[n.saturating_sub(2)]);
    ([trilha[n - 1][0], trilha[n - 1][1]], crate::mcp::giro_olhando([0.0, 0.0], [d.x, d.y]).unwrap_or(0.0))
}

/// Altura (z) no metro `s` da trilha, quando a ação tem uma altura por ponto.
fn altura_na_trilha(trilha: &[[f32; 2]], alturas: &[f32], s: f32) -> Option<f32> {
    if alturas.len() != trilha.len() || trilha.len() < 2 {
        return None;
    }
    let mut resto = s;
    for (i, w) in trilha.windows(2).enumerate() {
        let l = Vec2::from(w[0]).distance(Vec2::from(w[1]));
        if resto <= l || l == 0.0 {
            let k = if l > 0.0 { (resto / l).clamp(0.0, 1.0) } else { 0.0 };
            return Some(alturas[i] + (alturas[i + 1] - alturas[i]) * k);
        }
        resto -= l;
    }
    alturas.last().copied()
}

/// Gente que veio andando do Blender (tem faixas de animação no esqueleto).
pub fn eh_multidao(p: &Peca) -> bool {
    p.extra
        .get("blender")
        .and_then(|b| b.get("anim"))
        .and_then(|a| a.get("faixas"))
        .and_then(|f| f.as_array())
        .is_some_and(|f| !f.is_empty())
}

/// Multidão correndo (efeito do plano): cada pessoa sai de onde está e corre para o lado pedido.
pub fn estado_multidao(plano: &Plano, peca: &Peca, t: f32) -> Option<EstadoAtor> {
    let m = plano.efeitos.multidao.as_ref()?;
    if !eh_multidao(peca) {
        return None;
    }
    let g = m.giro.to_radians();
    let dir = Vec2::new(g.sin(), -g.cos());
    let lado = Vec2::new(-dir.y, dir.x);
    let d = m.distancia[0] + (m.distancia[1] - m.distancia[0]) * crate::cena::sorte(&format!("{}:d", peca.id));
    let l = (crate::cena::sorte(&format!("{}:l", peca.id)) * 2.0 - 1.0) * m.espalhar;
    let k = (t / m.segundos.max(0.1)).clamp(0.0, 1.0);
    let p = Vec2::new(peca.pos[0], peca.pos[1]) + dir * d * k + lado * l * k;
    // cada um começa num ponto diferente da passada
    let fase = crate::cena::sorte(&format!("{}:f", peca.id)) * 20.0 / 30.0;
    Some(EstadoAtor {
        pos: [p.x, p.y, peca.pos[2]],
        giro_z: m.giro,
        inclinacao: 0.0, rolagem: 0.0,
        animacao: Some((m.animacao.clone(), AnimTempo::Segundos(t + fase))),
        pose: None,
        pose_da_peca: false,
        anterior: None,
    })
}

pub fn duracao(a: &Acao, p: &Plano) -> f32 {
    (a.ate.unwrap_or(p.segundos) - a.de).max(0.01)
}

/// Onde o personagem está e o que faz no segundo `t` do plano (None = não tem ação neste plano).
pub fn estado_ator(plano: &Plano, peca: &Peca, t: f32) -> Option<EstadoAtor> {
    let acoes: Vec<&Acao> = plano.acoes.iter().filter(|a| a.peca == peca.id).collect();
    if acoes.is_empty() {
        return None;
    }
    // a ação que vale: a última que já começou; antes de todas, a primeira
    let i = acoes.iter().rposition(|a| a.de <= t).unwrap_or(0);
    let a = acoes[i];
    let (pos, giro, animacao, inclinacao, rolagem) = movimento_da_acao(plano, peca, a, t, false);
    // troca suave: nos primeiros instantes, o movimento da ação anterior continua e vai saindo
    let mut anterior = None;
    if i > 0 && t - a.de < MISTURA_CORPO {
        let b = acoes[i - 1];
        let b_tocava = b.ate.unwrap_or(plano.segundos) >= a.de - 1e-4;
        if let (Some(novo), true) = (&animacao, b_tocava) {
            if let (_, _, Some(velho), _, _) = movimento_da_acao(plano, peca, b, t, true) {
                if velho.0 != novo.0 {
                    let peso = 1.0 - ((t - a.de) / MISTURA_CORPO).clamp(0.0, 1.0);
                    anterior = Some((velho, peso));
                }
            }
        }
    }
    Some(EstadoAtor { pos, giro_z: giro, inclinacao, rolagem, animacao, pose: a.pose.clone(), pose_da_peca: true, anterior })
}

/// Onde a ação põe o personagem e que animação toca no segundo `t`.
/// `continuar`: a ação já acabou mas o movimento segue (é a anterior saindo na troca suave).
fn movimento_da_acao(plano: &Plano, peca: &Peca, a: &Acao, t: f32, continuar: bool) -> ([f32; 3], f32, Option<(String, AnimTempo)>, f32, f32) {
    let dur = duracao(a, plano);
    let local = if continuar { (t - a.de).max(0.0) } else { (t - a.de).clamp(0.0, dur) };
    let dentro = continuar || (t >= a.de && t <= a.de + dur);
    // veículo: dirige pela trilha como no Crucible (curva suave, acelera e freia, suspensão), ver `conducao.rs`
    if a.trilha.len() >= 2 && crate::vento::eh_veiculo(&peca.modelo, &peca.nome) {
        if let Some(c) = crate::conducao::da_acao_no_plano(plano, a) {
            let l = comprimento(&a.trilha);
            let p = crate::conducao::no_rumo_da_acao(c.pose(local as f64), a);
            // alturas dadas à mão valem na trilha reta (o mesmo ponto, proporcional); o chão medido, debaixo das rodas
            let s = (p.distancia * l as f64 / c.comprimento.max(1e-9)) as f32;
            let apoio = if a.alturas.is_empty() { apoio_do_carro(&a.chao, p.distancia as f32) } else { None };
            let z = altura_na_trilha(&a.trilha, &a.alturas, s).or(apoio.map(|x| x.z));
            let animacao = if dentro && (continuar || t < a.de + dur) { Some((a.animacao.clone().unwrap_or_else(|| "Walk".into()), AnimTempo::Distancia(s))) } else { None };
            return (
                [p.pos[0] as f32, p.pos[1] as f32, z.unwrap_or(peca.pos[2])],
                p.giro as f32,
                animacao,
                // de ré o carro está virado ao contrário na mesma rua: a ladeira e o lado caído trocam de sinal
                apoio.map(|x| if a.re { -x.inclinacao } else { x.inclinacao }).unwrap_or(0.0),
                apoio.map(|x| if a.re { -x.rolagem } else { x.rolagem }).unwrap_or(0.0),
            );
        }
    }
    let mut pos = peca.pos;
    let mut giro = peca.giro[2];
    let mut animacao = None;
    if a.trilha.len() >= 2 {
        let l = comprimento(&a.trilha);
        let s = l * local / dur;
        let (xy, g) = ponto_na_trilha(&a.trilha, s);
        let z = altura_na_trilha(&a.trilha, &a.alturas, s).or_else(|| if a.alturas.is_empty() { chao_no_metro(&a.chao.z, s) } else { None });
        pos = [xy[0], xy[1], z.unwrap_or(peca.pos[2])];
        giro = g;
        let nome = a.animacao.clone().unwrap_or_else(|| "Walk".into());
        if dentro && (continuar || t < a.de + dur) {
            animacao = Some(match nome.as_str() {
                "Idle" => (nome, AnimTempo::Segundos(local)),
                _ => (nome, AnimTempo::Distancia(s)),
            });
        }
    } else if let Some(n) = &a.animacao {
        if dentro {
            animacao = Some((n.clone(), AnimTempo::Segundos(local)));
        }
    }
    (pos, giro, animacao, 0.0, 0.0)
}

/// Quanto afunda (metros) quem tem esta altura num chão com esta firmeza (0 a 100 %).
/// Curva: (1 - firmeza)² × altura — 90 % mal marca, 50 % afunda um quarto, 0 % atravessa.
pub fn afundamento(firmeza: f32, altura: f32) -> f32 {
    let mole = 1.0 - (firmeza / 100.0).clamp(0.0, 1.0);
    mole * mole * altura.max(0.0)
}

/// Distância entre as medidas do chão embaixo da trilha.
pub const PASSO_CHAO: f32 = 1.0;

/// Altura do chão no metro `s` da trilha (entre duas medidas, em linha reta).
pub fn chao_no_metro(z: &[f32], s: f32) -> Option<f32> {
    if z.len() < 2 {
        return None;
    }
    let k = (s / PASSO_CHAO).clamp(0.0, (z.len() - 1) as f32);
    let i = (k.floor() as usize).min(z.len() - 2);
    let f = k - i as f32;
    Some(z[i] + (z[i + 1] - z[i]) * f)
}

/// Distância entre as medidas do chão debaixo das rodas, e quanto antes da curva elas começam (e depois dela acabam).
pub const PASSO_RODAS: f32 = 0.5;
pub const SOBRA_RODAS: f32 = 3.0;

/// Como o carro se apoia no chão com as quatro rodas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apoio {
    pub z: f32,
    /// graus em volta do X (nariz para cima = negativo) e do Y (lado esquerdo para cima = negativo)
    pub inclinacao: f32,
    pub rolagem: f32,
    /// chão torcido: a roda da frente esquerda e a de trás direita sobem isto (as outras duas descem)
    pub torcao: f32,
}

/// Altura do chão medida debaixo das rodas de um lado (`esq` ou `dir`) no metro `s` da curva.
pub fn chao_da_roda(v: &[f32], s: f32) -> f32 {
    let k = ((s + SOBRA_RODAS) / PASSO_RODAS).clamp(0.0, (v.len() - 1) as f32);
    let i = (k.floor() as usize).min(v.len() - 2);
    v[i] + (v[i + 1] - v[i]) * (k - i as f32)
}

/// Apoio do carro com o meio dele no metro `s` da curva, pelas alturas medidas debaixo das rodas. A ponte faz a mesma conta.
pub fn apoio_do_carro(c: &crate::cena::ChaoDaTrilha, s: f32) -> Option<Apoio> {
    if c.esq.len() < 2 || c.dir.len() != c.esq.len() || c.meio_eixo <= 0.0 || c.meia_bitola <= 0.0 {
        return None;
    }
    let em = chao_da_roda;
    let (fe, fd) = (em(&c.esq, s + c.meio_eixo), em(&c.dir, s + c.meio_eixo));
    let (te, td) = (em(&c.esq, s - c.meio_eixo), em(&c.dir, s - c.meio_eixo));
    Some(Apoio {
        z: (fe + fd + te + td) / 4.0,
        inclinacao: -((fe + fd - te - td) / (4.0 * c.meio_eixo)).atan().to_degrees(),
        rolagem: -((fe + te - fd - td) / (4.0 * c.meia_bitola)).atan().to_degrees(),
        torcao: ((fe - fd - te + td) / 4.0).clamp(-0.15, 0.15),
    })
}

/// Metros onde o chão é medido numa trilha deste comprimento: 0, 1, 2... e o fim.
pub fn metros_do_chao(comprimento: f32) -> Vec<f32> {
    let n = (comprimento / PASSO_CHAO).ceil().max(1.0) as usize;
    (0..=n).map(|i| (i as f32 * PASSO_CHAO).min(comprimento)).collect()
}

fn hash_texto(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// De que trilha, peça e terreno o chão foi medido (muda qualquer um → mede de novo).
pub fn chave_do_chao(cena: &Cena, peca: &Peca, a: &Acao) -> String {
    let mut s = format!("v4|{:?}|{}|{:?}|{}|", a.trilha, peca.modelo, peca.pos, peca.escala);
    for t in cena.mundo.pecas.iter().filter(|p| crate::cenarios::eh_terreno(p)) {
        s += &format!("{}:{}:{:?}:{:?}:{}:{};", t.id, t.arquivo, t.pos, t.giro, t.escala, t.firmeza());
        // terreno esculpido: a grade de alturas também conta (o arquivo -esculpido tem sempre o mesmo nome)
        if let Some(g) = t.extra.get("terreno").and_then(|v| v.get("alturas")).and_then(|v| v.as_str()) {
            s += g;
        }
    }
    hash_texto(&s)
}

/// Mede o chão embaixo das trilhas que ainda não foram medidas (ou mudaram), para o carro e as
/// pessoas andarem colados no terreno. Guarda na cena (sem passo de desfazer); o Blender lê de lá.
pub fn medir_chao_das_trilhas(
    mut doc: ResMut<Doc>,
    mut ray_cast: MeshRayCast,
    pecas: Query<(Entity, &PecaId, &Limites)>,
    filhos: Query<&Children>,
    nomes: Query<&Name>,
    globais: Query<&GlobalTransform>,
    relogio: Res<Time>,
    mut proxima: Local<f32>,
) {
    if relogio.elapsed_secs() < *proxima {
        return;
    }
    *proxima = relogio.elapsed_secs() + 0.5;
    // o que precisa medir: (plano, índice da ação, chave)
    let mut falta = vec![];
    for p in &doc.cena.planos {
        for (i, a) in p.acoes.iter().enumerate() {
            if a.trilha.len() < 2 || !a.alturas.is_empty() {
                continue;
            }
            let Some(peca) = doc.cena.peca(&a.peca) else { continue };
            let chave = chave_do_chao(&doc.cena, peca, a);
            if a.chao.chave != chave {
                falta.push((p.id.clone(), i, chave));
            }
        }
    }
    if falta.is_empty() {
        return;
    }
    let firmezas: HashMap<String, f32> =
        doc.cena.mundo.pecas.iter().filter(|p| crate::cenarios::eh_terreno(p)).map(|p| (p.id.clone(), p.firmeza())).collect();
    let ids: HashSet<String> = firmezas.keys().cloned().collect();
    let mut so = HashSet::new();
    // malha -> firmeza do terreno a que ela pertence
    let mut firme: HashMap<Entity, f32> = HashMap::new();
    for (e, id, _) in &pecas {
        if let Some(&f) = firmezas.get(&id.0) {
            for m in descendentes(e, &filhos) {
                so.insert(m);
                firme.insert(m, f);
            }
        }
    }
    let algum_mole = firmezas.values().any(|&f| f < 100.0);
    let mut medidas = vec![];
    for (plano, i, chave) in falta {
        let Some(a) = doc.cena.plano(&plano).and_then(|p| p.acoes.get(i)) else { continue };
        let Some(peca) = doc.cena.peca(&a.peca) else { continue };
        // tamanho de quem anda (para afundar no chão mole e saber onde ficam as rodas); sem o modelo carregado, mede depois
        let veiculo = crate::vento::eh_veiculo(&peca.modelo, &peca.nome);
        let tamanho = pecas.iter().find(|(_, id, _)| id.0 == peca.id).map(|(_, _, l)| *l).filter(|l| l.prontos).map(|l| l.tamanho(peca.escala));
        if (algum_mole || veiculo && !ids.is_empty()) && tamanho.is_none() {
            continue;
        }
        let tamanho = tamanho.unwrap_or(Vec3::ZERO);
        let altura = tamanho.y;
        // veículo: o chão debaixo das quatro rodas, ao longo da curva que ele faz de verdade (não da trilha reta)
        if veiculo && !ids.is_empty() {
            let Some(c) = crate::conducao::da_acao(&a.trilha, 1.0, true, true) else { continue };
            // onde ficam as rodas no modelo; sem rodas separadas, uma estimativa pelo tamanho
            let rodas: Vec<Vec3> = pecas
                .iter()
                .find(|(_, id, _)| id.0 == peca.id)
                .and_then(|(e, _, _)| globais.get(e).ok().map(|g| (e, g.affine())))
                .map(|(e, g)| {
                    let (inversa, escala) = (g.inverse(), g.matrix3.y_axis.length());
                    filhos.iter_descendants(e).filter(|d| nomes.get(*d).is_ok_and(|n| crate::vento::eh_roda(n.as_str()))).filter_map(|d| globais.get(d).ok()).map(|w| inversa.transform_point3(w.translation()) * escala).collect()
                })
                .unwrap_or_default();
            let vao = |f: fn(&Vec3) -> f32| rodas.iter().map(f).fold(f32::MIN, f32::max) - rodas.iter().map(f).fold(f32::MAX, f32::min);
            let (meio_eixo, meia_bitola) = if rodas.len() >= 4 { (vao(|p| p.z) * 0.5, vao(|p| p.x) * 0.5) } else { (tamanho.z * 0.3, tamanho.x * 0.41) };
            let (meio_eixo, meia_bitola) = (meio_eixo.max(0.2), meia_bitola.max(0.1));
            let n = ((c.comprimento as f32 + 2.0 * SOBRA_RODAS) / PASSO_RODAS).ceil() as usize;
            let mut lado = |sinal: f64| -> Option<Vec<f32>> {
                let zs: Vec<Option<f32>> = (0..=n)
                    .map(|k| {
                        let (p, rumo) = c.no_caminho((k as f32 * PASSO_RODAS - SOBRA_RODAS) as f64);
                        // a esquerda do carro: +X do modelo girado pelo rumo
                        let d = sinal * meia_bitola as f64;
                        crate::cenarios::chao_e_malha(&mut ray_cast, (p[0] + rumo.cos() * d) as f32, (p[1] + rumo.sin() * d) as f32, &so)
                            .map(|(z, m)| z - afundamento(firme.get(&m).copied().unwrap_or(100.0), altura))
                    })
                    .collect();
                // fora do terreno: repete a medida vizinha
                let mut anterior = zs.iter().flatten().next().copied()?;
                Some(zs.iter().map(|v| { anterior = v.map(crate::cena::arredonda).unwrap_or(anterior); anterior }).collect())
            };
            let (Some(esq), Some(dir)) = (lado(1.0), lado(-1.0)) else { continue }; // o terreno ainda está carregando
            medidas.push((plano, i, crate::cena::ChaoDaTrilha { chave, esq, dir, meio_eixo: crate::cena::arredonda(meio_eixo), meia_bitola: crate::cena::arredonda(meia_bitola), ..Default::default() }));
            continue;
        }
        let z = if ids.is_empty() {
            vec![] // sem terreno: fica na altura da peça, como antes
        } else {
            let l = comprimento(&a.trilha);
            let zs: Vec<Option<f32>> = metros_do_chao(l)
                .into_iter()
                .map(|s| {
                    let (xy, _) = ponto_na_trilha(&a.trilha, s);
                    crate::cenarios::chao_e_malha(&mut ray_cast, xy[0], xy[1], &so)
                        .map(|(z, m)| z - afundamento(firme.get(&m).copied().unwrap_or(100.0), altura))
                })
                .collect();
            if zs.iter().all(|z| z.is_none()) {
                continue; // o terreno ainda está carregando: tenta de novo daqui a pouco
            }
            // pessoa em cima de outra coisa (laje, palco): não cola no terreno
            let pe = crate::cenarios::chao_em(&mut ray_cast, peca.pos[0], peca.pos[1], Some(&so)).map(|c| c.0);
            if pe.is_some_and(|h| (peca.pos[2] - h).abs() > 0.4) {
                vec![]
            } else {
                // fora do terreno: repete a medida vizinha
                let primeira = zs.iter().flatten().next().copied().unwrap_or(0.0);
                let mut z: Vec<f32> = vec![];
                for v in &zs {
                    let anterior = z.last().copied().unwrap_or(primeira);
                    z.push(v.map(crate::cena::arredonda).unwrap_or(anterior));
                }
                z
            }
        };
        medidas.push((plano, i, crate::cena::ChaoDaTrilha { chave, z, ..Default::default() }));
    }
    if medidas.is_empty() {
        return;
    }
    doc.mexer(|c| {
        for (plano, i, chao) in medidas {
            if let Some(a) = c.planos.iter_mut().find(|p| p.id == plano).and_then(|p| p.acoes.get_mut(i)) {
                a.chao = chao;
            }
        }
    });
}

// ============================================================ animações no Criador

/// Animações do arquivo do personagem (Idle, Walk, Run), prontas para tocar.
#[derive(Component)]
pub struct AnimacoesAtor {
    pub gltf: Handle<Gltf>,
    pub pronto: Option<AnimProntas>,
}

pub struct AnimProntas {
    pub nos: HashMap<String, (AnimationNodeIndex, f32)>,
    pub player: Entity,
}

/// O que o plano manda neste personagem agora: pose da ação e se uma animação está tocando
/// (tocando: a pose só mexe nos ossos citados, por cima da animação).
#[derive(Component, Clone)]
pub struct PoseDoPlano {
    pub pose: Option<Pose>,
    pub animando: bool,
    pub pose_da_peca: bool,
}

/// Marca a raiz cuja posição a direção está mexendo (para devolver ao lugar quando o plano fecha).
#[derive(Component)]
pub struct MexidoPelaDirecao;

pub fn preparar_animacoes(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    clips: Res<Assets<AnimationClip>>,
    mut grafos: ResMut<Assets<AnimationGraph>>,
    doc: Res<Doc>,
    novos: Query<(Entity, &PecaId), (With<Esqueleto>, Without<AnimacoesAtor>)>,
    mut prontos: Query<(Entity, &mut AnimacoesAtor)>,
    filhos: Query<&Children>,
    players: Query<(), With<AnimationPlayer>>,
) {
    for (e, id) in &novos {
        if let Some(p) = doc.cena.peca(&id.0) {
            let h: Handle<Gltf> = asset_server.load(crate::mundo::caminho_asset(&p.arquivo));
            commands.entity(e).insert(AnimacoesAtor { gltf: h, pronto: None });
        }
    }
    for (e, mut a) in &mut prontos {
        if a.pronto.is_some() {
            continue;
        }
        let Some(g) = gltfs.get(&a.gltf) else { continue };
        if g.named_animations.is_empty() {
            continue;
        }
        let Some(player) = filhos.iter_descendants(e).find(|d| players.contains(*d)) else { continue };
        let nomes: Vec<(String, Handle<AnimationClip>)> = g.named_animations.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        if nomes.iter().any(|(_, h)| clips.get(h).is_none()) {
            continue;
        }
        let (grafo, indices) = AnimationGraph::from_clips(nomes.iter().map(|(_, h)| h.clone()));
        let mut nos = HashMap::new();
        for ((nome, h), i) in nomes.iter().zip(indices) {
            let dur = clips.get(h).map(|c| c.duration()).unwrap_or(1.0).max(0.01);
            nos.insert(nome.clone(), (i, dur));
        }
        commands.entity(player).insert(AnimationGraphHandle(grafos.add(grafo)));
        a.pronto = Some(AnimProntas { nos, player });
    }
}

/// Mexe os personagens conforme o plano e o tempo: posição na trilha e animação no quadro certo.
#[allow(clippy::too_many_arguments)]
pub fn tocar_plano(
    mut commands: Commands,
    doc: Res<Doc>,
    mut tempo: ResMut<Tempo>,
    relogio: Res<Time>,
    mut vista: ResMut<RevisaoVista>,
    mut raizes: Query<(Entity, &PecaId, &mut Transform, Option<&AnimacoesAtor>, Has<MexidoPelaDirecao>)>,
    mut players: Query<&mut AnimationPlayer>,
    atuacao: Res<crate::atuacao::Atuacao>,
    mut previa: ResMut<crate::atuacao::Previa>,
) {
    avancar(&doc.cena, &mut tempo, relogio.delta_secs());
    let plano = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id)).cloned();
    let mut devolver = false;
    for (e, id, mut tr, anims, mexido) in &mut raizes {
        let Some(peca) = doc.cena.peca(&id.0) else { continue };
        let mut estado = plano.as_ref().and_then(|p| estado_ator(p, peca, tempo.t).or_else(|| estado_multidao(p, peca, tempo.t)));
        // a multidão e os carros da Yala andam como no Blender: trajeto da raiz + faixa do esqueleto no quadro do plano
        if estado.is_none() {
            if let Some(p) = &plano {
                let f = quadro_do_plano(&doc.cena, &p.id, tempo.t);
                if let Some((pos, giro_z, clip)) = estado_blender(peca, f) {
                    estado = Some(EstadoAtor { pos, giro_z, inclinacao: 0.0, rolagem: 0.0, animacao: clip.map(|(n, s)| (n, AnimTempo::Absoluto(s))), pose: None, pose_da_peca: false, anterior: None });
                }
            }
        }
        // movimento mostrado fora dos planos (botão "ver"): repete no lugar
        if estado.is_none() && previa.peca.as_deref() == Some(peca.id.as_str()) {
            if previa.desde < 0.0 {
                previa.desde = relogio.elapsed_secs();
            }
            estado = Some(EstadoAtor {
                pos: peca.pos,
                giro_z: peca.giro[2],
                inclinacao: 0.0, rolagem: 0.0,
                animacao: Some((previa.movimento.clone(), AnimTempo::Segundos(relogio.elapsed_secs() - previa.desde))),
                pose: None,
                pose_da_peca: false,
                anterior: None,
            });
        }
        let Some(est) = estado else {
            if mexido {
                commands.entity(e).remove::<(MexidoPelaDirecao, PoseDoPlano)>();
                if let Some(a) = anims.and_then(|a| a.pronto.as_ref()) {
                    if let Ok(mut pl) = players.get_mut(a.player) {
                        pl.stop_all();
                    }
                }
                devolver = true;
            }
            continue;
        };
        if !mexido {
            commands.entity(e).insert(MexidoPelaDirecao);
        }
        tr.translation = blender_para_bevy(est.pos);
        tr.rotation = giro_para_bevy([peca.giro[0] + est.inclinacao, peca.giro[1] + est.rolagem, est.giro_z]);
        let pronto = anims.and_then(|a| a.pronto.as_ref());
        match (&est.animacao, pronto) {
            (Some((pedido, quando)), Some(a)) => {
                let em_previa = previa.peca.as_deref() == Some(peca.id.as_str());
                let escala = doc.cena.escala_final(peca);
                // (nó, segundo dentro do clipe) de uma animação pedida
                let clipe_no_tempo = |pedido: &str, quando: &AnimTempo| -> Option<(AnimationNodeIndex, f32)> {
                    let nome = crate::atuacao::clipe(pedido, |n| a.nos.contains_key(n))?;
                    let &(no, dur) = a.nos.get(&nome)?;
                    // movimento do kit que não repete (Pular, Sentar...) para no último quadro; na prévia, recomeça
                    let repete = atuacao.movimento(&nome).map(|m| m.repete).unwrap_or(true) || em_previa;
                    let t = match quando {
                        AnimTempo::Distancia(m) => {
                            let passo = if nome == "Run" || nome == "MV_Corrida" || nome == "MV_Sprint" { PASSO_RUN } else { PASSO_WALK } * escala;
                            (m / passo) * dur
                        }
                        AnimTempo::Segundos(s) if !repete => s.min(dur - 1e-3),
                        AnimTempo::Segundos(s) => *s,
                        AnimTempo::Absoluto(s) => s.min(dur - 1e-3).max(0.0),
                    } % dur;
                    Some((no, t))
                };
                let Some((no, t_anim)) = clipe_no_tempo(pedido, quando) else { continue };
                // na troca suave, a anterior toca junto, com peso caindo de 1 para 0
                let mut tocar: Vec<(AnimationNodeIndex, f32, f32)> = vec![];
                match est.anterior.as_ref().and_then(|((p, q), peso)| clipe_no_tempo(p, q).map(|(n, t)| (n, t, *peso))) {
                    Some((n_ant, t_ant, peso)) if n_ant != no => {
                        tocar.push((no, t_anim, 1.0 - peso));
                        tocar.push((n_ant, t_ant, peso));
                    }
                    _ => tocar.push((no, t_anim, 1.0)),
                }
                if let Ok(mut pl) = players.get_mut(a.player) {
                    let sobrando: Vec<AnimationNodeIndex> = pl.playing_animations().map(|(n, _)| *n).filter(|n| !tocar.iter().any(|x| x.0 == *n)).collect();
                    for n in sobrando {
                        pl.stop(n);
                    }
                    for (n, t, w) in tocar {
                        if !pl.is_playing_animation(n) {
                            pl.play(n).repeat();
                        }
                        if let Some(at) = pl.animation_mut(n) {
                            at.pause();
                            at.set_seek_time(t);
                            at.set_weight(w);
                        }
                    }
                }
                commands.entity(e).insert(PoseDoPlano { pose: est.pose.clone(), animando: true, pose_da_peca: est.pose_da_peca });
            }
            _ => {
                if let Some(a) = pronto {
                    if let Ok(mut pl) = players.get_mut(a.player) {
                        pl.stop_all();
                    }
                }
                commands.entity(e).insert(PoseDoPlano { pose: est.pose.clone(), animando: false, pose_da_peca: est.pose_da_peca });
            }
        }
    }
    if devolver {
        vista.0 = 0; // faz a sincronização devolver todos ao lugar do documento
    }
}

/// Onde está a peça que a câmera segue no segundo `t` (eixos do Bevy) e o giro dela.
pub fn peca_no_tempo(cena: &Cena, p: &Plano, peca: &Peca, t: f32) -> (Vec3, f32) {
    let (pos, giro) = estado_ator(p, peca, t).map(|e| (e.pos, e.giro_z)).unwrap_or((peca.pos, peca.giro[2]));
    let _ = cena;
    (blender_para_bevy(pos), giro)
}

/// Posição e alvo da câmera do plano, contando a peça que ela segue (as chaves ficam em volta da peça).
pub fn camera_na_cena(cena: &Cena, p: &Plano, t: f32) -> Option<(Vec3, Vec3)> {
    let (pos, alvo) = camera_no_tempo(p, t)?;
    let Some(peca) = p.camera.seguir.as_ref().and_then(|id| cena.peca(id)) else { return Some((pos, alvo)) };
    let (base, giro) = peca_no_tempo(cena, p, peca, t);
    if p.camera.girar_junto {
        let r = giro_para_bevy([0.0, 0.0, giro]);
        Some((base + r * pos, base + r * alvo))
    } else {
        Some((base + pos, base + alvo))
    }
}

/// A vista da câmera livre gravada como chave do plano: em volta da peça seguida, se houver.
pub fn chave_na_cena(cena: &Cena, p: &Plano, orbita: &crate::estado::Orbita, t: f32) -> crate::cena::ChaveCamera {
    let mut ch = chave_da_vista(orbita, t);
    if let Some(peca) = p.camera.seguir.as_ref().and_then(|id| cena.peca(id)) {
        let (base, giro) = peca_no_tempo(cena, p, peca, t);
        let r = if p.camera.girar_junto { giro_para_bevy([0.0, 0.0, giro]).inverse() } else { Quat::IDENTITY };
        let rel = |v: [f32; 3]| bevy_para_blender(r * (blender_para_bevy(v) - base)).map(crate::cena::arredonda);
        ch.pos = rel(ch.pos);
        ch.alvo = rel(ch.alvo);
    }
    ch
}

/// Câmera da janela: pela câmera do plano (9:16) ou a de sempre.
pub fn camera_do_plano(
    doc: Res<Doc>,
    tempo: Res<Tempo>,
    mut cam: Query<(&mut Transform, &mut Projection), With<crate::construir::CameraPrincipal>>,
) {
    let Ok((mut t, mut proj)) = cam.single_mut() else { return };
    let plano = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id));
    let alvo_fov = match (tempo.vista, plano.and_then(|p| camera_na_cena(&doc.cena, p, tempo.t).map(|c| (p, c)))) {
        (true, Some((p, (pos, alvo)))) => {
            *t = Transform::from_translation(pos).looking_at(alvo, Vec3::Y);
            fov_vertical(p.camera.lente)
        }
        _ => std::f32::consts::FRAC_PI_4,
    };
    if let Projection::Perspective(pp) = proj.as_mut() {
        if (pp.fov - alvo_fov).abs() > 1e-5 {
            pp.fov = alvo_fov;
        }
    }
}

// ============================================================ resumo do plano

fn m(v: f32) -> String {
    format!("{:.1}", v).replace('.', ",")
}

/// Resumo em português, para a pessoa e para a IA entenderem como o plano se desenrola.
pub fn resumo(cena: &Cena, p: &Plano) -> String {
    let mut s = format!("PLANO {} · {} s", p.id, m(p.segundos));
    if !p.locacao.is_empty() {
        s += &format!(" · {}", p.locacao);
    }
    if !p.titulo.is_empty() {
        s += &format!("\n{}", p.titulo);
    }
    if !p.o_que_acontece.is_empty() {
        s += &format!("\nO que acontece: {}", p.o_que_acontece);
    }
    if !p.fala.is_empty() {
        s += &format!("\nFala: {}", p.fala);
    }
    let ch = &p.camera.chaves;
    if ch.is_empty() {
        s += "\nCâmera: (sem posição ainda)";
    } else {
        let (a, b) = (&ch[0], &ch[ch.len() - 1]);
        let dist = |c: &crate::cena::ChaveCamera| Vec3::from(c.pos).distance(Vec3::from(c.alvo));
        let alt = |c: &crate::cena::ChaveCamera| c.pos[2];
        let mut mov = vec![];
        if ch.len() > 1 {
            let (d0, d1) = (dist(a), dist(b));
            if d1 < d0 * 0.85 {
                mov.push(format!("aproxima de {} m para {} m", m(d0), m(d1)));
            } else if d1 > d0 * 1.15 {
                mov.push(format!("afasta de {} m para {} m", m(d0), m(d1)));
            }
            if (alt(b) - alt(a)).abs() > 0.5 {
                mov.push(format!("{} de {} m para {} m de altura", if alt(b) < alt(a) { "desce" } else { "sobe" }, m(alt(a)), m(alt(b))));
            }
            let lado = Vec2::new(b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]).length();
            if lado > 0.5 {
                mov.push(format!("anda {} m de lado", m(lado)));
            }
        }
        let olhar_cima = a.alvo[2] - a.pos[2] > 1.0;
        let olhar_baixo = a.pos[2] - a.alvo[2] > 3.0;
        s += &format!(
            "\nCâmera: lente {} mm, a {} m do alvo{}{}{}",
            p.camera.lente.round(),
            m(dist(a)),
            if olhar_cima { ", de baixo para cima (contra-plongée)" } else if olhar_baixo { ", de cima (plongée)" } else { "" },
            if mov.is_empty() { ", parada".to_string() } else { format!(", {}", mov.join(", ")) },
            if p.camera.tremor > 0.0 { ", câmera na mão" } else { "" }
        );
        if !p.camera.foco.is_empty() {
            let f: Vec<String> = p.camera.foco.iter().map(|c| format!("{} m em {} s", m(c[1]), m(c[0]))).collect();
            s += &format!("
Foco (f/{}): {}", m(p.camera.abertura.unwrap_or(2.8)), f.join(" → "));
        }
    }
    let ef = &p.efeitos;
    let chaves = |v: &[[f32; 2]]| v.iter().map(|c| format!("{} em {} s", m(c[1]), m(c[0]))).collect::<Vec<_>>().join(" → ");
    if !ef.ceu.is_empty() {
        s += &format!("
Céu (0 azul, 1 branco): {}", chaves(&ef.ceu));
    }
    if !ef.exposicao.is_empty() {
        s += &format!("
Exposição (stops): {}", chaves(&ef.exposicao));
    }
    for f in &ef.fumaca {
        s += &format!(
            "
Fumaça: {} bolinhas saindo de ({}, {}, {}) entre {} e {} s, sobem {} m",
            f.bolinhas, m(f.origem[0]), m(f.origem[1]), m(f.origem[2]), m(f.de), m(f.ate), m(f.altura)
        );
    }
    if let Some(mu) = &ef.multidao {
        let n = cena.mundo.pecas.iter().filter(|x| eh_multidao(x) && !p.acoes.iter().any(|a| a.peca == x.id)).count();
        s += &format!(
            "
Multidão: {n} pessoas largam o que faziam e correm ({}) para o giro {}°, {} a {} m em {} s",
            mu.animacao, mu.giro.round(), m(mu.distancia[0]), m(mu.distancia[1]), m(mu.segundos)
        );
    }
    for a in &p.acoes {
        let nome = cena.peca(&a.peca).map(|x| x.nome.clone()).unwrap_or_else(|| a.peca.clone());
        let dur = duracao(a, p);
        let mut linha = format!("\n{nome}: ");
        if a.trilha.len() >= 2 {
            let l = comprimento(&a.trilha);
            let anim = a.animacao.clone().unwrap_or_else(|| "Walk".into());
            let verbo = if anim == "Run" { "corre" } else { "anda" };
            linha += &format!("{verbo} {} m em {} s ({} m/s), de {} a {} s", m(l), m(dur), m(l / dur), m(a.de), m(a.de + dur));
        } else if let Some(an) = &a.animacao {
            linha += &format!("no lugar, animação {an}, de {} a {} s", m(a.de), m(a.de + dur));
        } else {
            linha += "parado";
        }
        if let Some(pose) = &a.pose {
            let mut partes = vec![];
            if let Some(n) = &pose.nome {
                partes.push(format!("pose {n}"));
            }
            if !pose.ossos.is_empty() {
                partes.push(format!("{} ossos ajustados", pose.ossos.len()));
            }
            if let Some(e) = &pose.expressao {
                partes.push(format!("rosto {e}"));
            }
            if !partes.is_empty() {
                linha += &format!(" ({})", partes.join(", "));
            }
        }
        s += &linha;
    }
    for q in &p.quem {
        if !p.acoes.iter().any(|a| &a.peca == q) {
            if let Some(x) = cena.peca(q) {
                let pose = x.pose.as_ref().and_then(|p| p.nome.clone()).unwrap_or_else(|| "de pé".into());
                s += &format!("\n{}: parado ({pose})", x.nome);
            }
        }
    }
    let falta: Vec<String> = p
        .falta_fazer
        .iter()
        .filter(|t| !t.feito)
        .map(|t| match t.t {
            Some(s) => format!("[em {} s] {}", m(s), t.texto),
            None => t.texto.clone(),
        })
        .collect();
    if !falta.is_empty() {
        s += &format!("\nFalta: {}", falta.join("; "));
    }
    if !p.pedido_ia.is_empty() {
        s += &format!("\nPedido para a IA: {}", p.pedido_ia);
    }
    s
}

// ============================================================ conferir

#[derive(Clone, Debug, Serialize)]
pub struct Problema {
    pub nivel: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plano: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peca: Option<String>,
    pub texto: String,
}

fn prob(nivel: &'static str, plano: Option<&str>, peca: Option<&str>, texto: String) -> Problema {
    Problema { nivel, plano: plano.map(String::from), peca: peca.map(String::from), texto }
}

/// Altura da cabeça e dos pés acima da raiz, no espaço do personagem (já com a escala).
fn alturas(cena: &Cena, p: &Peca, esq: &Esqueleto, bib: &BibliotecaPoses) -> (f32, f32) {
    let s = cena.escala_final(p);
    let cabeca = crate::personagem::osso_no_mundo(cena, p, esq, bib, "Head")
        .map(|h| h.y - blender_para_bevy(p.pos).y)
        .unwrap_or(1.5 * s);
    let pes = ["LeftFoot", "RightFoot", "LeftToeBase", "RightToeBase"]
        .iter()
        .filter_map(|o| crate::personagem::osso_no_mundo(cena, p, esq, bib, o))
        .map(|v| v.y - blender_para_bevy(p.pos).y)
        .fold(f32::MAX, f32::min);
    (cabeca + 0.1 * s, if pes == f32::MAX { 0.0 } else { pes })
}

/// Confere a cena (e um plano, se vier) antes do render.
#[allow(clippy::too_many_arguments)]
pub fn conferir(
    cena: &Cena,
    plano: Option<&str>,
    pecas: &[(Entity, String, Limites)],
    esqueletos: &HashMap<String, Esqueleto>,
    bib: &BibliotecaPoses,
    ray_cast: &mut MeshRayCast,
    filhos: &Query<&Children>,
) -> Vec<Problema> {
    let mut out = vec![];
    let ent: HashMap<&str, (Entity, Limites)> = pecas.iter().map(|(e, id, l)| (id.as_str(), (*e, *l))).collect();

    // ---- peças (conferindo um plano: só as que estão nele)
    let do_plano: Option<HashSet<&str>> = plano.and_then(|id| cena.plano(id)).map(|pl| {
        pl.quem.iter().map(|s| s.as_str()).chain(pl.acoes.iter().map(|a| a.peca.as_str())).collect()
    });
    for p in &cena.mundo.pecas {
        if do_plano.as_ref().is_some_and(|d| !d.contains(p.id.as_str())) {
            continue;
        }
        if !std::path::Path::new(&p.arquivo).exists() {
            out.push(prob("erro", None, Some(&p.id), format!("{}: o arquivo do modelo sumiu ({})", p.nome, p.arquivo)));
        }
        if let Some(f) = &p.ficha {
            if cena.ficha(f).is_none() {
                out.push(prob("erro", None, Some(&p.id), format!("{}: a ficha '{f}' não existe mais", p.nome)));
            }
        }
        let Some(&(e, lim)) = ent.get(p.id.as_str()) else { continue };
        if !lim.prontos {
            continue;
        }
        let base = blender_para_bevy(p.pos);
        let ignorar: HashSet<Entity> = descendentes(e, filhos);
        // personagens: os pés no chão (menos quem está sentado); peças do catálogo: a base no chão
        let pe = if let Some(esq) = esqueletos.get(&p.id) {
            if p.pose.as_ref().and_then(|x| x.nome.as_deref()).is_some_and(|n| n.contains("sentado") || n.contains("agachado") || n == "manivela" || n == "virando_galao") {
                continue;
            }
            base.y + alturas(cena, p, esq, bib).1 - 0.06 * cena.escala_final(p)
        } else if p.modelo.starts_with("blender:") {
            continue; // peças da Yala ficam como ela pôs (placas, toldos e janelas ficam no ar de propósito)
        } else {
            base.y + lim.min.y * p.escala
        };
        let chao = superficie_abaixo(ray_cast, Vec3::new(base.x, pe + 0.03, base.z), &ignorar);
        let vao = pe - chao;
        if vao > 0.06 {
            out.push(prob("aviso", None, Some(&p.id), format!("{}: flutuando {} cm acima do que está embaixo", p.nome, (vao * 100.0).round())));
        } else if pe < -0.06 {
            out.push(prob("aviso", None, Some(&p.id), format!("{}: {} cm abaixo do chão", p.nome, (-pe * 100.0).round())));
        }
    }

    // ---- planos
    for pl in cena.planos.iter().filter(|x| plano.is_none_or(|id| id == x.id)) {
        let pid = Some(pl.id.as_str());
        if pl.camera.chaves.is_empty() {
            out.push(prob("erro", pid, None, "plano sem câmera (grave uma posição)".into()));
        }
        let palavras = pl.fala.split_whitespace().count() as f32;
        if palavras > 0.0 && palavras / 2.6 > pl.segundos {
            out.push(prob("aviso", pid, None, format!("a fala tem {} palavras (~{} s) e o plano {} s: estique o plano ou corte a fala", palavras, m(palavras / 2.6), m(pl.segundos))));
        }
        for t in pl.falta_fazer.iter().filter(|t| !t.feito) {
            out.push(prob("aviso", pid, None, format!("falta fazer: {}", t.texto)));
        }
        for a in &pl.acoes {
            if cena.peca(&a.peca).is_none() {
                out.push(prob("erro", pid, Some(&a.peca), "a ação é de uma peça que não existe".into()));
                continue;
            }
            if a.trilha.len() >= 2 {
                let v = comprimento(&a.trilha) / duracao(a, pl);
                let anim = a.animacao.as_deref().unwrap_or("Walk");
                if v > 7.5 {
                    out.push(prob("erro", pid, Some(&a.peca), format!("trilha impossível: {} m/s", m(v))));
                } else if anim == "Walk" && v > 2.2 {
                    out.push(prob("aviso", pid, Some(&a.peca), format!("{} m/s é rápido para andar: use Run ou aumente o tempo", m(v))));
                } else if anim == "Run" && v < 2.0 {
                    out.push(prob("aviso", pid, Some(&a.peca), format!("{} m/s é devagar para correr: use Walk", m(v))));
                }
            }
        }
        if pl.camera.chaves.is_empty() {
            continue;
        }
        // rostos no quadro, nos momentos do começo, do meio e do fim
        let mut quem: Vec<&String> = pl.quem.iter().collect();
        for a in &pl.acoes {
            if !quem.contains(&&a.peca) {
                quem.push(&a.peca);
            }
        }
        for id in quem {
            let (Some(p), Some(esq)) = (cena.peca(id), esqueletos.get(id)) else { continue };
            let (cabeca, _) = alturas(cena, p, esq, bib);
            for t in [0.0, pl.segundos * 0.5, pl.segundos] {
                let raiz = estado_ator(pl, p, t).map(|e| blender_para_bevy(e.pos)).unwrap_or_else(|| blender_para_bevy(p.pos));
                let rosto = raiz + Vec3::Y * (cabeca - 0.12 * cena.escala_final(p));
                match projetar(pl, t, rosto) {
                    None => out.push(prob("aviso", pid, Some(id), format!("{}: atrás da câmera em {} s", p.nome, m(t)))),
                    Some(v) if v.x.abs() > 1.0 || v.y.abs() > 1.0 => {
                        out.push(prob("aviso", pid, Some(id), format!("rosto de {} fora do quadro em {} s", p.nome, m(t))))
                    }
                    Some(v) if v.y < -0.55 => out.push(prob("aviso", pid, Some(id), format!("rosto de {} na área da legenda em {} s", p.nome, m(t)))),
                    _ => {}
                }
            }
        }
        // o que anda sozinho no Blender (multidão, carros) fica parado no Criador: avisa se cai no quadro
        let mut animados = vec![];
        for p in &cena.mundo.pecas {
            let b = p.extra.get("blender");
            let animado = b.and_then(|b| b.get("animado")).and_then(|v| v.as_bool()).unwrap_or(false);
            let tem_anim = b.and_then(|b| b.get("anim")).is_some_and(|a| !a.is_null());
            if !animado || tem_anim {
                continue;
            }
            let ponto = blender_para_bevy(p.pos) + Vec3::Y * 1.0;
            if [0.0, pl.segundos * 0.5, pl.segundos].iter().any(|&t| projetar(pl, t, ponto).is_some_and(|v| v.x.abs() < 1.2 && v.y.abs() < 1.2)) {
                animados.push(p.nome.clone());
            }
        }
        if !animados.is_empty() {
            let n = animados.len();
            animados.truncate(6);
            out.push(prob("aviso", pid, None, format!(
                "{n} peça(s) animada(s) no Blender perto do quadro ({}{}) vieram sem a animação: use 'Atualizar do Blender' para elas andarem também no Criador",
                animados.join(", "),
                if n > 6 { "…" } else { "" }
            )));
        }
        // câmera dentro de alguma peça
        for t in [0.0, pl.segundos] {
            let Some((pos, _)) = camera_no_tempo(pl, t) else { continue };
            for p in &cena.mundo.pecas {
                let Some(&(_, l)) = ent.get(p.id.as_str()) else { continue };
                if !l.prontos || esqueletos.contains_key(&p.id) {
                    continue;
                }
                let inv = {
                    let mut tr = crate::mundo::transform_da_peca(p);
                    tr.scale = cena.escala_vec(p);
                    tr.compute_affine().inverse()
                };
                let local = inv.transform_point3(pos);
                let folga = 0.02;
                if local.cmpgt(l.min + folga).all() && local.cmplt(l.max - folga).all() && (l.max - l.min).min_element() > 0.3 {
                    out.push(prob("aviso", pid, Some(&p.id), format!("a câmera está dentro de {} em {} s", p.nome, m(t))));
                    break;
                }
            }
        }
    }
    out
}

/// Pontos de câmera e posições para a IA: ex. "camera atrás de Kaio olhando para ele".
pub fn chave_da_vista(orbita: &crate::estado::Orbita, t: f32) -> crate::cena::ChaveCamera {
    let tr = orbita.transform();
    crate::cena::ChaveCamera {
        t,
        pos: bevy_para_blender(tr.translation).map(crate::cena::arredonda),
        alvo: bevy_para_blender(orbita.foco).map(crate::cena::arredonda),
    }
}

#[allow(dead_code)]
fn _usa(_: BTreeMap<(), ()>) {}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::cena::{CameraPlano, ChaveCamera};

    #[test]
    fn camera_segue_o_carro() {
        let mut cena = Cena::default();
        cena.mundo.pecas.push(serde_json::from_value(serde_json::json!({"id":"carro","nome":"Carro","modelo":"m","arquivo":"","pos":[0.0,0.0,0.0]})).unwrap());
        let mut p = plano();
        p.camera.chaves = vec![ChaveCamera { t: 0.0, pos: [0.0, -7.0, 1.5], alvo: [0.0, 0.0, 1.0] }];
        p.acoes = vec![serde_json::from_value(serde_json::json!({"peca":"carro","de":0.0,"ate":4.0,"trilha":[[0.0,0.0],[40.0,0.0]]})).unwrap()];
        p.camera.seguir = Some("carro".into());
        let (pos0, _) = camera_na_cena(&cena, &p, 0.0).unwrap();
        let (pos2, alvo2) = camera_na_cena(&cena, &p, 2.0).unwrap();
        // o carro andou 20 m em +X (Blender = +X no Bevy): a câmera foi junto, ao lado dele
        assert!((pos2.x - pos0.x - 20.0).abs() < 1e-3, "{pos0} {pos2}");
        assert!((alvo2 - blender_para_bevy([20.0, 0.0, 1.0])).length() < 1e-3);
        // gravar a vista volta a ser em volta do carro
        let o = crate::estado::Orbita { foco: blender_para_bevy([20.0, 0.0, 1.0]), distancia: 7.0, angulo: 0.0, altura: 5.0 };
        let ch = chave_na_cena(&cena, &p, &o, 2.0);
        assert!((ch.alvo[0]).abs() < 1e-2 && (ch.alvo[2] - 1.0).abs() < 1e-2, "{:?}", ch.alvo);
    }

    #[test]
    fn assistir_passa_de_um_plano_para_o_outro() {
        let mut cena = Cena::default();
        let mut a = plano();
        a.id = "001".into();
        a.segundos = 2.0;
        let mut b = plano();
        b.id = "002".into();
        b.segundos = 3.0;
        cena.planos = vec![a, b];
        let linha = linha_do_video(&cena);
        assert_eq!(linha, vec![("001".to_string(), 0.0, 2.0), ("002".to_string(), 2.0, 3.0)]);
        assert_eq!(no_video(&cena, 2.5), Some(("002".to_string(), 0.5)));
        assert_eq!(no_video(&cena, 99.0), Some(("002".to_string(), 3.0)));
        let mut tempo = Tempo { plano: Some("001".into()), t: 1.5, tocando: true, sequencia: true, ..Default::default() };
        avancar(&cena, &mut tempo, 1.0);
        assert_eq!(tempo.plano.as_deref(), Some("002"));
        assert!((tempo.t - 0.5).abs() < 1e-4 && tempo.tocando);
        avancar(&cena, &mut tempo, 5.0);
        assert_eq!(tempo.plano.as_deref(), Some("002"));
        assert!(!tempo.tocando && (tempo.t - 3.0).abs() < 1e-4, "no fim do último, para");
        tempo.repetir = true;
        tempo.tocando = true;
        avancar(&cena, &mut tempo, 0.5);
        assert_eq!(tempo.plano.as_deref(), Some("001"), "com repetir, volta ao primeiro");
        // sem o modo Assistir, um plano só: para no fim dele
        let mut so = Tempo { plano: Some("001".into()), t: 1.9, tocando: true, ..Default::default() };
        avancar(&cena, &mut so, 1.0);
        assert_eq!(so.plano.as_deref(), Some("001"));
        assert!(!so.tocando);
    }

    fn plano() -> Plano {
        Plano {
            id: "001".into(),
            titulo: String::new(),
            segundos: 4.0,
            locacao: String::new(),
            o_que_acontece: String::new(),
            fala: String::new(),
            quem: vec![],
            camera: CameraPlano {
                lente: 35.0,
                chaves: vec![
                    ChaveCamera { t: 0.0, pos: [0.0, -10.0, 2.0], alvo: [0.0, 0.0, 1.0] },
                    ChaveCamera { t: 4.0, pos: [0.0, -4.0, 2.0], alvo: [0.0, 0.0, 1.0] },
                ],
                tremor: 0.0,
                foco: vec![],
                abertura: None,
                seguir: None,
                girar_junto: false,
            },
            acoes: vec![],
            efeitos: Default::default(),
            falta_fazer: vec![],
            pedido_ia: String::new(),
            notas: String::new(),
            extra: Default::default(),
        }
    }

    #[test]
    fn camera_interpola_suave() {
        let p = plano();
        let (a, _) = camera_no_tempo(&p, 0.0).unwrap();
        let (b, _) = camera_no_tempo(&p, 2.0).unwrap();
        let (c, _) = camera_no_tempo(&p, 4.0).unwrap();
        assert!((bevy_para_blender(a)[1] + 10.0).abs() < 1e-4);
        assert!((bevy_para_blender(b)[1] + 7.0).abs() < 1e-3);
        assert!((bevy_para_blender(c)[1] + 4.0).abs() < 1e-4);
    }

    #[test]
    fn alvo_no_centro_do_quadro() {
        let p = plano();
        let v = projetar(&p, 0.0, blender_para_bevy([0.0, 0.0, 1.0])).unwrap();
        assert!(v.length() < 1e-3, "{v:?}");
        // algo bem ao lado fica fora do quadro estreito 9:16
        let fora = projetar(&p, 0.0, blender_para_bevy([6.0, 0.0, 1.0])).unwrap();
        assert!(fora.x.abs() > 1.0);
    }

    #[test]
    fn chao_mole_afunda_em_escala() {
        assert_eq!(afundamento(100.0, 1.8), 0.0);
        assert!((afundamento(50.0, 1.8) - 0.45).abs() < 1e-5);
        assert!((afundamento(80.0, 1.8) - 0.072).abs() < 1e-5);
        assert!((afundamento(0.0, 1.8) - 1.8).abs() < 1e-5);
    }

    #[test]
    fn carro_cola_no_chao_e_inclina_na_subida() {
        let z = [0.0, 0.0, 1.0, 2.0, 2.0];
        assert_eq!(chao_no_metro(&z, 0.5), Some(0.0));
        assert!((chao_no_metro(&z, 2.5).unwrap() - 1.5).abs() < 1e-5);
        assert_eq!(chao_no_metro(&z, 99.0), Some(2.0));
        assert_eq!(chao_no_metro(&[], 1.0), None);
        // subindo: nariz para cima (negativo no X, como no Blender); plano: zero
        assert_eq!(metros_do_chao(2.5), vec![0.0, 1.0, 2.0, 2.5]);
        // a van segue o chão medido e inclina; uma pessoa só segue o chão
        let van: Peca = serde_json::from_value(serde_json::json!({"id": "v", "nome": "Family Minivan", "modelo": "family-minivan", "arquivo": "x", "pos": [0.0, 0.0, 5.0]})).unwrap();
        let mut p = plano();
        p.acoes = vec![serde_json::from_value(serde_json::json!({"peca": "v", "trilha": [[0.0, 0.0], [4.0, 0.0]], "chao": {"chave": "x"}})).unwrap()];
        // ladeira de 1 para 2 subindo, com o lado esquerdo 20 cm mais alto: o carro apoia as quatro rodas
        let sobe = |extra: f32| -> Vec<f32> { (0..=20).map(|k| (k as f32 * PASSO_RODAS - SOBRA_RODAS) * 0.5 + extra).collect() };
        let chao = crate::cena::ChaoDaTrilha { chave: "x".into(), esq: sobe(0.2), dir: sobe(0.0), meio_eixo: 1.4, meia_bitola: 0.8, ..Default::default() };
        p.acoes[0].chao = chao.clone();
        let e = estado_ator(&p, &van, p.segundos * 0.5).unwrap();
        assert!((e.pos[2] - 1.1).abs() < 0.02, "{:?}", e.pos);
        assert!((e.inclinacao + 26.565).abs() < 0.05, "nariz para cima: {}", e.inclinacao);
        assert!((e.rolagem + 7.125).abs() < 0.05, "lado esquerdo para cima: {}", e.rolagem);
        // cada roda encosta no chão dela: a altura no canto, pela inclinação do carro, é a do chão medido
        let canto = e.pos[2] + 1.4 * (-e.inclinacao).to_radians().tan() + 0.8 * (-e.rolagem).to_radians().tan();
        assert!((canto - (2.0 + 1.4) * 0.5 - 0.2).abs() < 0.03, "roda da frente esquerda: {canto}");
        assert!(apoio_do_carro(&chao, 2.0).unwrap().torcao.abs() < 1e-5);
    }

    #[test]
    fn troca_suave_de_movimento() {
        let peca: Peca = serde_json::from_value(serde_json::json!({"id": "p1", "nome": "Kaio", "modelo": "x", "arquivo": "x", "pos": [0.0, 0.0, 0.0]})).unwrap();
        let mut p = plano();
        let acao = |de: f32, anim: &str| -> Acao {
            serde_json::from_value(serde_json::json!({"peca": "p1", "de": de, "animacao": anim})).unwrap()
        };
        p.acoes = vec![acao(0.0, "Surpreso"), acao(1.0, "Com_Medo")];
        // antes da troca: só o primeiro
        let e = estado_ator(&p, &peca, 0.5).unwrap();
        assert_eq!(e.animacao.as_ref().unwrap().0, "Surpreso");
        assert!(e.anterior.is_none());
        // no começo da troca o anterior ainda pesa tudo; no meio, metade; depois, some
        let e = estado_ator(&p, &peca, 1.0).unwrap();
        assert_eq!(e.animacao.as_ref().unwrap().0, "Com_Medo");
        let ((nome, _), peso) = e.anterior.unwrap();
        assert_eq!(nome, "Surpreso");
        assert!((peso - 1.0).abs() < 1e-5);
        let ((_, quando), peso) = estado_ator(&p, &peca, 1.0 + MISTURA_CORPO / 2.0).unwrap().anterior.unwrap();
        assert!((peso - 0.5).abs() < 1e-4);
        // o anterior continua andando no tempo dele (não congela)
        assert!(matches!(quando, AnimTempo::Segundos(s) if (s - (1.0 + MISTURA_CORPO / 2.0)).abs() < 1e-4));
        assert!(estado_ator(&p, &peca, 1.0 + MISTURA_CORPO + 0.01).unwrap().anterior.is_none());
        // mesmo movimento nas duas ações: não mistura
        p.acoes = vec![acao(0.0, "Idle"), acao(1.0, "Idle")];
        assert!(estado_ator(&p, &peca, 1.05).unwrap().anterior.is_none());
    }

    #[test]
    fn trilha_meio_caminho() {
        let (p, g) = ponto_na_trilha(&[[0.0, 0.0], [4.0, 0.0]], 2.0);
        assert!((p[0] - 2.0).abs() < 1e-5);
        // andando para +X, a frente (que com giro 0 olha para -Y) gira 90°
        assert!((g - 90.0).abs() < 1e-3, "{g}");
    }
}

// ============================================================ conferir pela janela e desenhar trilhas

/// Pedido de conferência feito pela janela (Some(None) = tudo; Some(Some(id)) = um plano).
#[derive(Resource, Default)]
pub struct ConferirUi {
    pub pedido: Option<Option<String>>,
    pub resultado: Option<Vec<Problema>>,
}

pub fn rodar_conferir(
    mut pedido: ResMut<ConferirUi>,
    doc: Res<Doc>,
    bib: Res<BibliotecaPoses>,
    pecas: Query<(Entity, &PecaId, &Limites)>,
    esqueletos: Query<(&PecaId, &Esqueleto)>,
    filhos: Query<&Children>,
    mut ray_cast: MeshRayCast,
) {
    let Some(alvo) = pedido.pedido.take() else { return };
    let lista: Vec<_> = pecas.iter().map(|(e, id, l)| (e, id.0.clone(), *l)).collect();
    let esqs: HashMap<String, Esqueleto> = esqueletos.iter().map(|(id, e)| (id.0.clone(), e.clone())).collect();
    pedido.resultado = Some(conferir(&doc.cena, alvo.as_deref(), &lista, &esqs, &bib, &mut ray_cast, &filhos));
}

/// Trilhas e posições de câmera do plano aberto.
pub fn desenhar_plano(mut gizmos: Gizmos, doc: Res<Doc>, tempo: Res<Tempo>) {
    let Some(p) = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id)) else { return };
    let cores = [Color::srgb(1.0, 0.45, 0.2), Color::srgb(0.3, 0.9, 0.5), Color::srgb(0.7, 0.5, 1.0), Color::srgb(1.0, 0.85, 0.2)];
    for (i, a) in p.acoes.iter().enumerate() {
        let z = doc.cena.peca(&a.peca).map(|x| x.pos[2]).unwrap_or(0.0);
        let pts: Vec<Vec3> = a.trilha.iter().map(|q| blender_para_bevy([q[0], q[1], z]) + Vec3::Y * 0.04).collect();
        let cor = cores[i % cores.len()];
        if pts.len() >= 2 {
            gizmos.linestrip(pts.clone(), cor);
        }
        for q in &pts {
            gizmos.sphere(Isometry3d::from_translation(*q), 0.07, cor);
        }
    }
    if !tempo.vista {
        for c in &p.camera.chaves {
            let pos = blender_para_bevy(c.pos);
            let alvo = blender_para_bevy(c.alvo);
            gizmos.cube(Transform::from_translation(pos).looking_at(alvo, Vec3::Y).with_scale(Vec3::new(0.3, 0.2, 0.4)), Color::srgb(0.95, 0.95, 0.95));
            gizmos.line(pos, alvo, Color::srgba(1.0, 1.0, 1.0, 0.35));
        }
        if let Some((pos, alvo)) = camera_no_tempo(p, tempo.t) {
            gizmos.cube(Transform::from_translation(pos).looking_at(alvo, Vec3::Y).with_scale(Vec3::new(0.35, 0.25, 0.45)), Color::srgb(1.0, 0.3, 0.3));
        }
    }
}

