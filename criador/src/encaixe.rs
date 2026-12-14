//! Construir como no The Sims: as pontas das peças se encaixam ao arrastar, e as peças esticam pelas alças
//! (repartindo em cópias lado a lado, ou inteiras, esticando o modelo).

use bevy::prelude::*;

use crate::cena::{arredonda, bevy_para_blender, blender_para_bevy, giro_para_bevy, Cena, Peca};
use crate::construir::{raio_do_cursor, Entrada, Grade};
use crate::estado::{Doc, EstadoModo, Modo, Registro, Selecao};
use crate::mundo::{Limites, PecaId};

/// Distância (m) em que uma ponta puxa a outra.
pub const LIMIAR: f32 = 0.45;
/// Arrastando com o mouse o ímã é mais forte (a grade faz a peça pular de meio em meio metro).
pub const LIMIAR_MOUSE: f32 = 0.8;

/// As duas pontas de uma peça, no chão (x, z do Bevy), ao longo do lado mais comprido.
#[derive(Clone, Copy, Debug)]
pub struct Pontas {
    pub a: Vec2,
    pub b: Vec2,
    /// de `a` para `b`, unitário
    pub dir: Vec2,
    /// metade da espessura (o lado curto)
    pub meia: f32,
    pub comp: f32,
    pub centro: Vec3,
    /// eixo local do Bevy ao longo do comprimento: 0 = X, 2 = Z
    pub eixo: usize,
    /// altura da origem da peça (y do Bevy = z do Blender)
    pub chao: f32,
}

fn xz(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// Pontas de uma peça posta em `pos` (Bevy) com giro e escala (eixos locais do Bevy).
pub fn pontas(pos: Vec3, rot: Quat, escala: Vec3, lim: &Limites) -> Option<Pontas> {
    if !lim.prontos {
        return None;
    }
    let c = (lim.min + lim.max) * 0.5;
    let s = (lim.max - lim.min) * escala;
    let (eixo, local, comp, esp) = if s.x >= s.z { (0, Vec3::X, s.x, s.z) } else { (2, Vec3::Z, s.z, s.x) };
    let dir = xz(rot * local).try_normalize()?;
    let centro = pos + rot * (c * escala);
    let m = xz(centro);
    Some(Pontas { a: m - dir * comp * 0.5, b: m + dir * comp * 0.5, dir, meia: esp * 0.5, comp, centro, eixo, chao: pos.y })
}

pub fn pontas_da_peca(cena: &Cena, p: &Peca, lim: &Limites) -> Option<Pontas> {
    pontas(blender_para_bevy(p.pos), giro_para_bevy(p.giro), cena.escala_vec(p), lim)
}

/// O melhor encaixe entre as peças que se mexem e as paradas: quanto mover (x, z do Bevy), onde fica a junta
/// e a altura do chão da peça parada (a que se mexe desce/sobe para a mesma altura).
/// Em linha: ponta com ponta. Em ângulo: canto fechado (cada ponta recua meia espessura, as duas se cobrem no canto).
pub fn melhor_encaixe(moveis: &[Pontas], fixas: &[Pontas], limiar: f32) -> Option<(Vec2, Vec3, f32)> {
    let mut melhor: Option<(f32, Vec2, Vec3, f32)> = None;
    for m in moveis {
        for f in fixas {
            if xz(m.centro).distance(xz(f.centro)) > (m.comp + f.comp) * 0.5 + limiar {
                continue;
            }
            let paralelo = m.dir.dot(f.dir).abs() > 0.7;
            for (pm, om) in [(m.a, -m.dir), (m.b, m.dir)] {
                for (pf, of) in [(f.a, -f.dir), (f.b, f.dir)] {
                    let (qm, qf) = if paralelo {
                        // em linha: só quando as pontas se olham (senão uma ficaria em cima da outra)
                        if om.dot(of) > -0.7 {
                            continue;
                        }
                        (pm, pf)
                    } else {
                        (pm - om * m.meia, pf - of * f.meia)
                    };
                    let d = qf - qm;
                    let dist = d.length();
                    if dist <= limiar && melhor.is_none_or(|x| dist < x.0) {
                        melhor = Some((dist, d, Vec3::new(qf.x, f.centro.y, qf.y), f.chao - m.chao));
                    }
                }
            }
        }
    }
    melhor.map(|(_, d, p, dy)| (d, p, dy))
}

/// Peças que entram no encaixe (personagens e a multidão que veio do Blender ficam de fora).
pub fn encaixavel(p: &Peca) -> bool {
    p.ficha.is_none() && !crate::direcao::eh_multidao(p)
}

/// Caixa da peça no mundo (Bevy), alinhada aos eixos.
pub fn caixa_mundo(cena: &Cena, p: &Peca, lim: &Limites) -> Option<(Vec3, Vec3)> {
    if !lim.prontos {
        return None;
    }
    let t = Transform { translation: blender_para_bevy(p.pos), rotation: giro_para_bevy(p.giro), scale: cena.escala_vec(p) };
    let mut mn = Vec3::splat(f32::MAX);
    let mut mx = Vec3::splat(f32::MIN);
    for i in 0..8 {
        let c = Vec3::new(
            if i & 1 == 0 { lim.min.x } else { lim.max.x },
            if i & 2 == 0 { lim.min.y } else { lim.max.y },
            if i & 4 == 0 { lim.min.z } else { lim.max.z },
        );
        let w = t.transform_point(c);
        mn = mn.min(w);
        mx = mx.max(w);
    }
    Some((mn, mx))
}

/// Estica a peça `id` (como ela era em `inicio`) até `l` metros, puxando pelo `lado` (+1 fim, -1 começo).
/// Repartir: cópias inteiras lado a lado, todas num grupo (`copias` guarda as que já foram postas).
/// Inteiro: estica o modelo; a outra ponta fica parada.
#[allow(clippy::too_many_arguments)]
pub fn esticar_ate(c: &mut Cena, id: &str, inicio: &Peca, lim: &Limites, lado: f32, l: f32, repartir: bool, copias: &mut Vec<String>, grupo: &mut Option<String>) {
    let Some(pt) = pontas_da_peca(c, inicio, lim) else { return };
    let fixa = if lado > 0.0 { pt.a } else { pt.b };
    let fora = pt.dir * lado;
    if repartir {
        let n = ((l / pt.comp).round().max(1.0) as usize).min(200);
        let passo = bevy_para_blender(Vec3::new(fora.x, 0.0, fora.y) * pt.comp);
        while copias.len() + 1 > n {
            let x = copias.pop().expect("cópia");
            c.mundo.pecas.retain(|q| q.id != x);
        }
        if copias.len() + 1 < n && grupo.is_none() {
            let g = c.novo_grupo();
            if let Some(o) = c.peca_mut(id) {
                o.grupo = Some(g.clone());
            }
            *grupo = Some(g);
        }
        while copias.len() + 1 < n {
            let k = (copias.len() + 1) as f32;
            let mut q = inicio.clone();
            q.id = c.novo_id();
            q.grupo = grupo.clone();
            q.pos = [arredonda(inicio.pos[0] + passo[0] * k), arredonda(inicio.pos[1] + passo[1] * k), inicio.pos[2]];
            copias.push(q.id.clone());
            c.mundo.pecas.push(q);
        }
    } else {
        let l = l.max(0.05);
        let k = l / pt.comp;
        let i = if pt.eixo == 0 { 0 } else { 1 };
        let mut esticar = inicio.esticar;
        esticar[i] = (inicio.esticar[i] * k * 1000.0).round() / 1000.0;
        let mut nova = inicio.clone();
        nova.esticar = esticar;
        let esc = c.escala_vec(&nova);
        let rot = giro_para_bevy(inicio.giro);
        let centro = fixa + fora * l * 0.5;
        let desloc = rot * ((lim.min + lim.max) * 0.5 * esc);
        let pos = bevy_para_blender(Vec3::new(centro.x - desloc.x, 0.0, centro.y - desloc.z));
        if let Some(p) = c.peca_mut(id) {
            p.esticar = esticar;
            p.pos = [arredonda(pos[0]), arredonda(pos[1]), inicio.pos[2]];
        }
    }
}

/// Quanto mover (x, y do Blender) para a peça encaixar na ponta mais perto; e onde fica a junta (Bevy).
pub fn encaixe_da_peca(c: &Cena, id: &str, limites: &std::collections::HashMap<String, Limites>, limiar: f32) -> Option<([f32; 2], Vec3)> {
    let p = c.peca(id)?;
    let m = pontas_da_peca(c, p, limites.get(id)?)?;
    let grupo: Vec<String> = c.membros(id);
    let fixas: Vec<Pontas> = c
        .mundo
        .pecas
        .iter()
        .filter(|q| !grupo.contains(&q.id) && encaixavel(q))
        .filter_map(|q| limites.get(&q.id).and_then(|l| pontas_da_peca(c, q, l)))
        .collect();
    let (d, junta, _) = melhor_encaixe(&[m], &fixas, limiar)?;
    Some(([d.x, -d.y], junta))
}

/// Onde a última junta encaixou (para desenhar a bolinha verde).
#[derive(Resource, Default)]
pub struct PontoEncaixe(pub Option<Vec3>);

/// Alças nas pontas da peça selecionada: puxar estica (Repartir = cópias lado a lado num grupo; Inteiro = estica o modelo).
/// Roda antes de `interagir` para o clique na alça não virar seleção.
#[allow(clippy::too_many_arguments)]
pub fn alcas_esticar(
    mut doc: ResMut<Doc>,
    mut modo: ResMut<EstadoModo>,
    mut selecao: ResMut<Selecao>,
    mut registro: ResMut<Registro>,
    grade: Res<Grade>,
    entrada: Entrada,
    pecas: Query<(&PecaId, &Limites)>,
    mut gizmos: Gizmos,
) {
    let Ok(janela) = entrada.janela.single() else { return };
    let Ok((cam, cam_gt)) = entrada.camera.single() else { return };
    let alt = entrada.teclas.pressed(KeyCode::AltLeft) || entrada.teclas.pressed(KeyCode::AltRight);
    let lim_de = |id: &str| pecas.iter().find(|(p, _)| p.0 == id).map(|(_, l)| *l);

    match modo.0.clone() {
        Modo::Normal => {
            // só com uma peça (ou um grupo) selecionada
            let Some(id) = selecao.id.clone() else { return };
            let todos = selecao.todos();
            let Some(p) = doc.cena.peca(&id).cloned() else { return };
            let mesmo_grupo = todos.len() == 1 || (p.grupo.is_some() && todos.iter().all(|x| doc.cena.peca(x).is_some_and(|q| q.grupo == p.grupo)));
            if !mesmo_grupo || p.ficha.is_some() {
                return;
            }
            let Some(lim) = lim_de(&id) else { return };
            let Some(pt) = pontas_da_peca(&doc.cena, &p, &lim) else { return };
            let cursor = janela.cursor_position();
            let mut clicou = None;
            for (lado, ponta) in [(-1.0, pt.a), (1.0, pt.b)] {
                let w = Vec3::new(ponta.x, pt.centro.y, ponta.y);
                let fora = Vec3::new(pt.dir.x, 0.0, pt.dir.y) * lado;
                let perto = cursor
                    .zip(cam.world_to_viewport(cam_gt, w).ok())
                    .is_some_and(|(c, s)| c.distance(s) < 16.0);
                let cor = if perto { Color::srgb(0.3, 1.0, 0.5) } else { Color::srgb(0.2, 0.8, 1.0) };
                gizmos.sphere(Isometry3d::from_translation(w), 0.09, cor);
                gizmos.arrow(w, w + fora * 0.45, cor);
                if perto && !entrada.ui.ponteiro && entrada.botoes.just_pressed(MouseButton::Left) {
                    clicou = Some(lado);
                }
            }
            if let Some(lado) = clicou {
                doc.marcar_desfazer();
                modo.0 = Modo::Esticar { id, lado, inicio: Box::new(p.clone()), copias: vec![], grupo: p.grupo.clone(), ultimo: -1.0 };
            }
        }
        Modo::Esticar { id, lado, inicio, mut copias, mut grupo, mut ultimo } => {
            let Some(lim) = lim_de(&id) else { return };
            let Some(pt) = pontas_da_peca(&doc.cena, &inicio, &lim) else { return };
            let fixa = if lado > 0.0 { pt.a } else { pt.b };
            let fora = pt.dir * lado;
            if !entrada.botoes.pressed(MouseButton::Left) {
                modo.0 = Modo::Normal;
                if grade.repartir {
                    let n = copias.len() + 1;
                    registro.add(format!("Repartido: {n} peça(s) lado a lado{}", grupo.as_ref().map(|g| format!(" (grupo {g})")).unwrap_or_default()));
                    let mut v = vec![id.clone()];
                    v.extend(doc.cena.membros(&id).into_iter().filter(|x| *x != id));
                    selecao.definir(v);
                } else if let Some(p) = doc.cena.peca(&id) {
                    registro.add(format!("Esticado: {} × {} × {} (eixos da peça)", p.esticar[0], p.esticar[1], p.esticar[2]));
                }
                return;
            }
            // onde o mouse cai na altura do meio da peça
            let Some(raio) = raio_do_cursor(janela, cam, cam_gt) else { return };
            if raio.direction.y.abs() < 1e-4 {
                return;
            }
            let t = (pt.centro.y - raio.origin.y) / raio.direction.y;
            if t <= 0.0 {
                return;
            }
            let p_mouse = xz(raio.origin + *raio.direction * t);
            let mut l = (p_mouse - fixa).dot(fora);
            let w = Vec3::new(fixa.x, pt.centro.y, fixa.y) + Vec3::new(fora.x, 0.0, fora.y) * l.max(0.0);
            gizmos.line(Vec3::new(fixa.x, pt.centro.y, fixa.y), w, Color::srgb(0.3, 1.0, 0.5));
            if !grade.repartir && grade.ligada && !alt && grade.tamanho > 0.0 {
                l = (l / grade.tamanho).round() * grade.tamanho;
            }
            // só mexe no documento quando muda (quantas cópias, ou o comprimento em mm)
            let chave = if grade.repartir { (l / pt.comp).round().max(1.0) } else { (l.max(0.05) * 1000.0).round() };
            if chave != ultimo {
                ultimo = chave;
                doc.mexer(|c| esticar_ate(c, &id, &inicio, &lim, lado, l, grade.repartir, &mut copias, &mut grupo));
            }
            modo.0 = Modo::Esticar { id, lado, inicio, copias, grupo, ultimo };
        }
        _ => {}
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn tabua(pos: Vec3, giro: f32) -> Pontas {
        // 2 m de comprimento (X local), 0,2 de espessura
        let lim = Limites { min: Vec3::new(-1.0, 0.0, -0.1), max: Vec3::new(1.0, 1.0, 0.1), prontos: true };
        pontas(pos, giro_para_bevy([0.0, 0.0, giro]), Vec3::ONE, &lim).unwrap()
    }

    #[test]
    fn em_linha_ponta_com_ponta() {
        let fixa = tabua(Vec3::ZERO, 0.0);
        let movel = tabua(Vec3::new(2.3, 0.0, 0.0), 0.0);
        let (d, _, _) = melhor_encaixe(&[movel], &[fixa], LIMIAR).unwrap();
        assert!((d - Vec2::new(-0.3, 0.0)).length() < 1e-4, "{d:?}");
    }

    #[test]
    fn em_l_canto_fechado() {
        // a fixa vai de x=-1 a 1; a móvel (girada 90°) chega perto da ponta direita
        let fixa = tabua(Vec3::ZERO, 0.0);
        let movel = tabua(Vec3::new(0.85, 0.0, -1.2), 90.0);
        let (d, _, _) = melhor_encaixe(&[movel], &[fixa], LIMIAR).unwrap();
        let ok = tabua(Vec3::new(0.85 + d.x, 0.0, -1.2 + d.y), 90.0);
        // canto fechado: a face de fora da móvel alinha com a ponta da fixa (x = 1)
        assert!((ok.centro.x + ok.meia - 1.0).abs() < 1e-3, "{:?}", ok.centro);
        // e a ponta da móvel alinha com a face de fora da fixa (z = ±0,1)
        let ponta_z = ok.a.y.max(ok.b.y);
        assert!((ponta_z - 0.1).abs() < 1e-3 || (ok.a.y.min(ok.b.y) + 0.1).abs() < 1e-3, "{:?} {:?}", ok.a, ok.b);
    }

    #[test]
    fn longe_nao_encaixa() {
        let fixa = tabua(Vec3::ZERO, 0.0);
        let movel = tabua(Vec3::new(3.5, 0.0, 0.0), 0.0);
        assert!(melhor_encaixe(&[movel], &[fixa], LIMIAR).is_none());
    }
}
