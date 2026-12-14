//! Movimentos dos objetos (os feitos por receita, ou qualquer GLB com as mesmas animações):
//! - `idle`: o que não para (hélice, farol, pêndulo) toca em laço o tempo todo, no relógio do plano quando há um
//!   plano tocando (assim a gravação sai igual toda vez);
//! - `open` / `open:<id>`: portas, tampas e gavetas. Fora dos planos ficam na abertura da peça (`aberto`, de 0 a 1);
//!   num plano, uma ação com animação "abrir", "fechar", "abrir:<id>" ou "fechar:<id>" abre ou fecha a partir do `de`
//!   (no tempo da própria animação, ou esticada até o `ate`).
//!
//! Os personagens (com esqueleto) ficam de fora: as animações deles são as da direção.

use bevy::prelude::*;
use serde_json::json;

use crate::cena::{Peca, Plano};
use crate::direcao::{AnimacoesAtor, Tempo};
use crate::estado::Doc;
use crate::mundo::PecaId;
use crate::personagem::Esqueleto;

/// A abertura guardada na peça (0 = fechado, 1 = aberto).
pub fn aberto(p: &Peca) -> f32 {
    p.extra.get("aberto").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 1.0) as f32
}

pub fn por_aberto(p: &mut Peca, v: f32) {
    let v = (v.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    if v <= 0.0 {
        p.extra.remove("aberto");
    } else {
        p.extra.insert("aberto".into(), json!(v));
    }
}

/// Se o nome de uma ação é de abrir ou fechar: (abrindo?, articulação ou None para todas).
pub fn acao_de_abrir(nome: &str) -> Option<(bool, Option<&str>)> {
    let (verbo, qual) = match nome.split_once(':') {
        Some((v, q)) => (v, Some(q.trim()).filter(|q| !q.is_empty())),
        None => (nome, None),
    };
    match verbo.trim().to_lowercase().as_str() {
        "abrir" | "open" | "abre" => Some((true, qual)),
        "fechar" | "close" | "fecha" => Some((false, qual)),
        _ => None,
    }
}

/// Onde fica a animação de abrir.
#[derive(Debug, PartialEq)]
enum Abertura {
    /// Fração de 0 (fechado) a 1 (aberto).
    Fracao(f32),
    /// Segundos desde o começo da ação, no tempo do próprio clipe; `abrindo` = false toca de trás para frente.
    Segundos { seg: f32, abrindo: bool },
}

/// O que o plano pede da animação `open` desta peça: (nome do clipe, onde).
fn abertura_no_plano(plano: &Plano, peca: &Peca, t: f32) -> Option<(String, Abertura)> {
    let acoes: Vec<(&crate::cena::Acao, bool, Option<&str>)> = plano
        .acoes
        .iter()
        .filter(|a| a.peca == peca.id)
        .filter_map(|a| a.animacao.as_deref().and_then(acao_de_abrir).map(|(abre, qual)| (a, abre, qual)))
        .collect();
    let clipe = |qual: Option<&str>| qual.map(|q| format!("open:{q}")).unwrap_or_else(|| "open".into());
    let Some(i) = acoes.iter().rposition(|(a, _, _)| a.de <= t) else {
        // antes da primeira: ainda do jeito de antes dela (fechado para abrir, aberto para fechar)
        let &(_, abre, qual) = acoes.first()?;
        return Some((clipe(qual), Abertura::Fracao(if abre { 0.0 } else { 1.0 })));
    };
    let (a, abre, qual) = acoes[i];
    let local = (t - a.de).max(0.0);
    let onde = match a.ate {
        Some(ate) if ate > a.de + 1e-3 => {
            let u = (local / (ate - a.de)).clamp(0.0, 1.0);
            Abertura::Fracao(if abre { u } else { 1.0 - u })
        }
        _ => Abertura::Segundos { seg: local, abrindo: abre },
    };
    Some((clipe(qual), onde))
}

/// Toca `idle` e `open` nos objetos que têm essas animações.
pub fn animar_objetos(
    doc: Res<Doc>,
    tempo: Res<Tempo>,
    relogio: Res<Time>,
    objetos: Query<(&PecaId, &AnimacoesAtor), Without<Esqueleto>>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let plano = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id));
    let agora = plano.map(|_| tempo.t).unwrap_or(relogio.elapsed_secs());
    for (id, anims) in &objetos {
        let Some(a) = anims.pronto.as_ref() else { continue };
        let tem_idle = a.nos.contains_key("idle");
        let tem_open = a.nos.contains_key("open");
        if !tem_idle && !tem_open {
            continue;
        }
        let Some(peca) = doc.cena.peca(&id.0) else { continue };
        let Ok(mut pl) = players.get_mut(a.player) else { continue };
        let mut tocar: Vec<(AnimationNodeIndex, f32)> = vec![];
        if let Some(&(no, dur)) = a.nos.get("idle") {
            tocar.push((no, agora.rem_euclid(dur)));
        }
        if tem_open {
            let (nome, onde) = plano.and_then(|p| abertura_no_plano(p, peca, tempo.t)).unwrap_or(("open".into(), Abertura::Fracao(aberto(peca))));
            if let Some(&(no, dur)) = a.nos.get(&nome).or_else(|| a.nos.get("open")) {
                let seg = match onde {
                    Abertura::Fracao(u) => u * dur,
                    Abertura::Segundos { seg, abrindo: true } => seg.min(dur),
                    Abertura::Segundos { seg, abrindo: false } => dur - seg.min(dur),
                };
                tocar.push((no, seg.clamp(0.0, (dur - 1e-4).max(0.0))));
            }
        }
        let sobrando: Vec<AnimationNodeIndex> = pl.playing_animations().map(|(n, _)| *n).filter(|n| !tocar.iter().any(|x| x.0 == *n)).collect();
        for n in sobrando {
            pl.stop(n);
        }
        for (n, t) in tocar {
            if !pl.is_playing_animation(n) {
                pl.play(n).repeat();
            }
            if let Some(at) = pl.animation_mut(n) {
                at.pause();
                at.set_seek_time(t);
                at.set_weight(1.0);
            }
        }
    }
}

/// Se o modelo tem a animação de abrir (para mostrar o controle "Aberto").
pub fn abre(anims: &AnimacoesAtor) -> bool {
    anims.pronto.as_ref().is_some_and(|a| a.nos.contains_key("open"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_de_abrir_e_fechar() {
        assert_eq!(acao_de_abrir("abrir"), Some((true, None)));
        assert_eq!(acao_de_abrir("Fechar:porta-l"), Some((false, Some("porta-l"))));
        assert_eq!(acao_de_abrir("open:lid"), Some((true, Some("lid"))));
        assert_eq!(acao_de_abrir("Walk"), None);
    }
}
