//! Carro dirigindo pela trilha do plano: curva suave pelos pontos, acelera, freia e desacelera nas curvas, rodas da frente
//! virando e a carroceria balançando na suspensão (afunda a traseira ao acelerar, o nariz ao frear, inclina para fora
//! nas curvas).
//!
//! As contas vêm do addon de veículos do Crucible (codepawl/crucible, `src/vehicle.js`, licença MIT, © codepawl):
//! trilha em spline Catmull-Rom centrípeta, reamostrada a cada 10 cm; perfil de velocidade com aceleração, frenagem e
//! limite de aceleração lateral; arfagem e rolagem por mola e amortecedor integrados a 240 Hz; esterço pela curvatura.
//! Adaptado ao Criador: a ação continua com começo e fim marcados (o perfil é ajustado para caber na duração), o carro
//! entra andando se a ação começa no início do plano e não para no fim se ela vai até o fim do plano.
//! A ponte do Blender (`criador_ponte.py`, `Conducao`) faz exatamente a mesma conta.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Distância entre as amostras da trilha (m).
const ESPACO: f64 = 0.1;
const MAX_AMOSTRAS: f64 = 20000.0;
const VEL_MINIMA: f64 = 0.5;
/// m/s² ao arrancar e ao frear, e o máximo de aceleração de lado nas curvas (o carro desacelera para caber).
const ACELERACAO: f64 = 2.5;
const FRENAGEM: f64 = 3.0;
const LATERAL_MAX: f64 = 4.5;
/// Na curva o carro nunca fica mais lento que esta parte da velocidade de cruzeiro: com a ação curta demais para a
/// trilha, ele passava o plano freando e acelerando forte.
const MINIMO_NA_CURVA: f64 = 0.75;
/// Suspensão: passo da conta, ângulo máximo (2°), ganhos, frequência da mola e amortecimento. Só a CARROCERIA inclina
/// (`vento::girar_rodas`); as rodas ficam no chão.
const PASSO: f64 = 1.0 / 240.0;
const ANGULO_MAX: f64 = 0.035;
const GANHO_ROLAGEM: f64 = 0.007;
const GANHO_ARFAGEM: f64 = 0.006;
const MOLA_HZ: f64 = 1.6;
const AMORTECIMENTO: f64 = 0.6;
/// Esterço máximo das rodas da frente.
const ESTERCO_MAX: f64 = 35.0 * std::f64::consts::PI / 180.0;

/// A condução de uma ação (trilha + duração), pronta para amostrar em qualquer segundo.
#[derive(Debug)]
pub struct Conducao {
    pub comprimento: f64,
    pub duracao: f64,
    pontos: Vec<[f64; 2]>,
    rumos: Vec<f64>,
    curvas: Vec<f64>,
    tempos: Vec<f64>,
    vels: Vec<f64>,
    arfagens: Vec<f64>,
    rolagens: Vec<f64>,
}

/// Onde o carro está e como está, num segundo da ação.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseCarro {
    pub pos: [f64; 2],
    /// giro em graus (0 = olhando para -Y, como o giro das peças)
    pub giro: f64,
    pub distancia: f64,
    pub vel: f64,
    /// 1/m: positivo = virando à esquerda
    pub curva: f64,
    /// quanto o carro já virou desde o começo da ação (rad), para as rodas de dentro rodarem menos
    pub virou: f64,
    /// rad, positivo = nariz para cima
    pub arfagem: f64,
    /// rad, positivo = lado esquerdo sobe (inclina para a direita, como numa curva à esquerda)
    pub rolagem: f64,
}

impl PoseCarro {
    /// Esterço das rodas da frente (rad, positivo = para a esquerda) para um carro com esta distância entre eixos.
    pub fn esterco(&self, entre_eixos: f64) -> f64 {
        (entre_eixos * self.curva).atan().clamp(-ESTERCO_MAX, ESTERCO_MAX)
    }
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

/// Ponto da Catmull-Rom centrípeta entre os pontos 1 e 2 (algoritmo de Barry-Goldman, como no Crucible).
fn ponto_centripeto(p: &[[f64; 2]; 4], t: &[f64; 4], tempo: f64) -> [f64; 2] {
    let mistura = |a: [f64; 2], b: [f64; 2], ta: f64, tb: f64| {
        let v = tb - ta;
        [(tb - tempo) / v * a[0] + (tempo - ta) / v * b[0], (tb - tempo) / v * a[1] + (tempo - ta) / v * b[1]]
    };
    let a1 = mistura(p[0], p[1], t[0], t[1]);
    let a2 = mistura(p[1], p[2], t[1], t[2]);
    let a3 = mistura(p[2], p[3], t[2], t[3]);
    mistura(mistura(a1, a2, t[0], t[2]), mistura(a2, a3, t[1], t[3]), t[1], t[2])
}

/// A trilha como curva suave passando por todos os pontos.
fn spline(pontos: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if pontos.len() == 2 {
        return pontos.to_vec();
    }
    let refletido = |dentro: [f64; 2], fora: [f64; 2]| [2.0 * dentro[0] - fora[0], 2.0 * dentro[1] - fora[1]];
    let n = pontos.len();
    let mut p = vec![refletido(pontos[0], pontos[1])];
    p.extend_from_slice(pontos);
    p.push(refletido(pontos[n - 1], pontos[n - 2]));
    let mut linha = vec![pontos[0]];
    for seg in 1..p.len() - 2 {
        let c = [p[seg - 1], p[seg], p[seg + 1], p[seg + 2]];
        let mut t = [0.0; 4];
        for i in 1..4 {
            t[i] = t[i - 1] + dist(c[i - 1], c[i]).sqrt();
        }
        let quantos = (dist(c[1], c[2]) / 0.05).ceil().clamp(8.0, 2000.0) as usize;
        for passo in 1..=quantos {
            linha.push(ponto_centripeto(&c, &t, t[1] + (t[2] - t[1]) * passo as f64 / quantos as f64));
        }
    }
    linha
}

fn reamostrar(linha: &[[f64; 2]]) -> (Vec<[f64; 2]>, f64, f64) {
    let mut acum = vec![0.0];
    for i in 1..linha.len() {
        acum.push(acum[i - 1] + dist(linha[i - 1], linha[i]));
    }
    let total = *acum.last().unwrap();
    let intervalos = ((total / ESPACO.max(total / MAX_AMOSTRAS)).ceil() as usize).max(2);
    let espaco = total / intervalos as f64;
    let mut pos = Vec::with_capacity(intervalos + 1);
    let mut seg = 0;
    for i in 0..=intervalos {
        let d = i as f64 * espaco;
        while seg < linha.len() - 2 && acum[seg + 1] < d {
            seg += 1;
        }
        let vao = acum[seg + 1] - acum[seg];
        let f = if vao > 0.0 { ((d - acum[seg]) / vao).clamp(0.0, 1.0) } else { 0.0 };
        pos.push([linha[seg][0] + (linha[seg + 1][0] - linha[seg][0]) * f, linha[seg][1] + (linha[seg + 1][1] - linha[seg][1]) * f]);
    }
    (pos, espaco, total)
}

fn suavizar(v: &[f64], raio: usize) -> Vec<f64> {
    (0..v.len())
        .map(|i| {
            let a = i.saturating_sub(raio);
            let b = (i + raio).min(v.len() - 1);
            v[a..=b].iter().sum::<f64>() / (b - a + 1) as f64
        })
        .collect()
}

fn interpolar(v: &[f64], espaco: f64, d: f64) -> f64 {
    let p = (d / espaco).clamp(0.0, (v.len() - 1) as f64);
    let i = (p.floor() as usize).min(v.len() - 2);
    let f = p - i as f64;
    v[i] + (v[i + 1] - v[i]) * f
}

/// Perfil de velocidade (acelera, freia, desacelera nas curvas) com velocidade de cruzeiro `cruzeiro`:
/// (velocidades, tempos) em cada amostra.
fn perfil(curvas: &[f64], espaco: f64, cruzeiro: f64, entra_andando: bool, sai_andando: bool) -> (Vec<f64>, Vec<f64>) {
    let n = curvas.len();
    let limite: Vec<f64> = curvas.iter().map(|k| (cruzeiro * cruzeiro).min((LATERAL_MAX / k.abs().max(1e-9)).max(VEL_MINIMA * VEL_MINIMA).max((MINIMO_NA_CURVA * cruzeiro).powi(2)))).collect();
    let mut q = limite.clone();
    if !entra_andando {
        q[0] = 0.0;
    }
    for i in 1..n {
        q[i] = q[i].min(q[i - 1] + 2.0 * ACELERACAO * espaco);
    }
    if !sai_andando {
        q[n - 1] = 0.0;
    }
    for i in (0..n - 1).rev() {
        q[i] = q[i].min(q[i + 1] + 2.0 * FRENAGEM * espaco);
    }
    let v: Vec<f64> = q.iter().map(|x| x.sqrt()).collect();
    let mut t = vec![0.0; n];
    for i in 1..n {
        t[i] = t[i - 1] + espaco / ((v[i - 1] + v[i]) / 2.0).max(1e-6);
    }
    (v, t)
}

impl Conducao {
    /// `trilha` em metros (x, y do chão), `duracao` em segundos.
    pub fn nova(trilha: &[[f32; 2]], duracao: f32, entra_andando: bool, sai_andando: bool) -> Option<Conducao> {
        let mut pts: Vec<[f64; 2]> = vec![];
        for p in trilha {
            let q = [p[0] as f64, p[1] as f64];
            if pts.last().is_none_or(|u| dist(*u, q) > 1e-6) {
                pts.push(q);
            }
        }
        if pts.len() < 2 {
            return None;
        }
        let duracao = (duracao as f64).max(0.05);
        let (pontos, espaco, comprimento) = reamostrar(&spline(&pts));
        if comprimento < 1e-6 {
            return None;
        }
        // rumo (o giro da peça, em rad) e inclinação de cada amostra, sem pular de 360°
        let mut rumos: Vec<f64> = Vec::with_capacity(pontos.len());
        for i in 0..pontos.len() {
            let a = pontos[i.saturating_sub(1)];
            let b = pontos[(i + 1).min(pontos.len() - 1)];
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let mut h = if dx.hypot(dy) > 1e-9 { dx.atan2(-dy) } else { rumos.last().copied().unwrap_or(0.0) };
            if let Some(&antes) = rumos.last() {
                h += ((antes - h) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
            }
            rumos.push(h);
        }
        let brutas: Vec<f64> = (0..rumos.len())
            .map(|i| {
                let a = i.saturating_sub(1);
                let b = (i + 1).min(rumos.len() - 1);
                (rumos[b] - rumos[a]) / ((b - a).max(1) as f64 * espaco)
            })
            .collect();
        let curvas = suavizar(&brutas, 5);
        // cruzeiro que faz o perfil caber na duração (a conta converge em poucas voltas); o fim é ajustado na escala
        let mut cruzeiro = comprimento / duracao;
        let (mut vels, mut tempos) = perfil(&curvas, espaco, cruzeiro, entra_andando, sai_andando);
        for _ in 0..12 {
            let total = *tempos.last().unwrap();
            cruzeiro = (cruzeiro * total / duracao).clamp(0.05, 300.0);
            let r = perfil(&curvas, espaco, cruzeiro, entra_andando, sai_andando);
            vels = r.0;
            tempos = r.1;
        }
        let escala = duracao / tempos.last().unwrap().max(1e-9);
        for t in tempos.iter_mut() {
            *t *= escala;
        }
        for v in vels.iter_mut() {
            *v /= escala;
        }
        let mut c = Conducao { comprimento, duracao, pontos, rumos, curvas, tempos, vels, arfagens: vec![], rolagens: vec![] };
        c.suspensao(espaco);
        Some(c)
    }

    fn espaco(&self) -> f64 {
        self.comprimento / (self.pontos.len() - 1) as f64
    }

    fn intervalo(&self, t: f64) -> usize {
        let (mut a, mut b) = (0, self.tempos.len() - 1);
        while b - a > 1 {
            let m = (a + b) / 2;
            if self.tempos[m] <= t {
                a = m;
            } else {
                b = m;
            }
        }
        a
    }

    /// Metros andados no segundo `t` da ação.
    pub fn distancia(&self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= self.duracao {
            return self.comprimento;
        }
        let esp = self.espaco();
        let i = self.intervalo(t);
        let e = t - self.tempos[i];
        let acel = (self.vels[i + 1].powi(2) - self.vels[i].powi(2)) / (2.0 * esp);
        (i as f64 * esp + self.vels[i] * e + 0.5 * acel * e * e).min(self.comprimento)
    }

    /// Velocidade (m/s); fora da ação, a da ponta (quem entra andando já vinha andando).
    pub fn vel(&self, t: f64) -> f64 {
        if t <= 0.0 {
            return self.vels[0];
        }
        if t >= self.duracao {
            return *self.vels.last().unwrap();
        }
        let esp = self.espaco();
        let i = self.intervalo(t);
        let e = t - self.tempos[i];
        let acel = (self.vels[i + 1].powi(2) - self.vels[i].powi(2)) / (2.0 * esp);
        (self.vels[i] + acel * e).max(0.0)
    }

    fn curva_no(&self, t: f64) -> f64 {
        interpolar(&self.curvas, self.espaco(), self.distancia(t))
    }

    /// Arfagem e rolagem da carroceria: mola e amortecedor puxando para o que a aceleração e a curva pedem.
    fn suspensao(&mut self, _espaco: f64) {
        let passos = (self.duracao / PASSO).ceil() as usize + 2;
        let omega = std::f64::consts::TAU * MOLA_HZ;
        let amort = 2.0 * AMORTECIMENTO * omega;
        let (mut p, mut r, mut vp, mut vr) = (0.0, 0.0, 0.0, 0.0);
        let mut arf = Vec::with_capacity(passos);
        let mut rol = Vec::with_capacity(passos);
        for k in 0..passos {
            let t = k as f64 * PASSO;
            let v = self.vel(t);
            let longitudinal = (self.vel(t + PASSO) - self.vel(t - PASSO)) / (2.0 * PASSO);
            let alvo_p = (GANHO_ARFAGEM * longitudinal).clamp(-ANGULO_MAX, ANGULO_MAX);
            let alvo_r = (GANHO_ROLAGEM * v * v * self.curva_no(t)).clamp(-ANGULO_MAX, ANGULO_MAX);
            vp += (omega * omega * (alvo_p - p) - amort * vp) * PASSO;
            vr += (omega * omega * (alvo_r - r) - amort * vr) * PASSO;
            p += vp * PASSO;
            r += vr * PASSO;
            arf.push(p);
            rol.push(r);
        }
        self.arfagens = arf;
        self.rolagens = rol;
    }

    /// Ponto e rumo (rad) da curva no metro `s`; antes do começo e depois do fim, segue reto.
    pub fn no_caminho(&self, s: f64) -> ([f64; 2], f64) {
        let esp = self.espaco();
        let d = s.clamp(0.0, self.comprimento);
        let k = (d / esp).min((self.pontos.len() - 1) as f64);
        let i = (k.floor() as usize).min(self.pontos.len() - 2);
        let f = k - i as f64;
        let (a, b) = (self.pontos[i], self.pontos[i + 1]);
        let rumo = interpolar(&self.rumos, esp, d);
        let sobra = s - d;
        ([a[0] + (b[0] - a[0]) * f + rumo.sin() * sobra, a[1] + (b[1] - a[1]) * f - rumo.cos() * sobra], rumo)
    }

    /// A pose do carro no segundo `t` da ação.
    pub fn pose(&self, t: f64) -> PoseCarro {
        let esp = self.espaco();
        let d = self.distancia(t);
        let x = interpolar(&self.pontos.iter().map(|p| p[0]).collect::<Vec<_>>(), esp, d);
        let y = interpolar(&self.pontos.iter().map(|p| p[1]).collect::<Vec<_>>(), esp, d);
        let rumo = interpolar(&self.rumos, esp, d);
        let k = (t.clamp(0.0, (self.arfagens.len() - 1) as f64 * PASSO)) / PASSO;
        let i = (k.floor() as usize).min(self.arfagens.len() - 2);
        let f = k - i as f64;
        PoseCarro {
            pos: [x, y],
            giro: rumo.to_degrees(),
            distancia: d,
            vel: self.vel(t),
            curva: interpolar(&self.curvas, esp, d),
            virou: rumo - self.rumos[0],
            arfagem: self.arfagens[i] + (self.arfagens[i + 1] - self.arfagens[i]) * f,
            rolagem: self.rolagens[i] + (self.rolagens[i + 1] - self.rolagens[i]) * f,
        }
    }
}

/// A ação que vale para a peça no segundo `t` (a última que já começou; antes de todas, a primeira).
fn acao_valendo<'a>(plano: &'a crate::cena::Plano, peca: &str, t: f32) -> Option<(usize, &'a crate::cena::Acao)> {
    let acoes: Vec<(usize, &crate::cena::Acao)> = plano.acoes.iter().enumerate().filter(|(_, a)| a.peca == peca).collect();
    let i = acoes.iter().rposition(|(_, a)| a.de <= t).unwrap_or(0);
    acoes.get(i).copied()
}

/// A condução de uma ação de veículo (com a duração e as pontas que o plano dá).
pub fn da_acao_no_plano(plano: &crate::cena::Plano, a: &crate::cena::Acao) -> Option<Arc<Conducao>> {
    if a.trilha.len() < 2 {
        return None;
    }
    let dur = crate::direcao::duracao(a, plano);
    let entra = a.de <= 1e-3;
    let sai = a.ate.is_none_or(|x| x >= plano.segundos - 1e-3);
    da_acao(&a.trilha, dur, entra, sai)
}

/// O chão medido debaixo do veículo na ação que vale no segundo `t`.
pub fn chao_da_peca<'a>(plano: &'a crate::cena::Plano, peca: &str, t: f32) -> Option<&'a crate::cena::ChaoDaTrilha> {
    acao_valendo(plano, peca, t).filter(|(_, a)| a.alturas.is_empty()).map(|(_, a)| &a.chao)
}

/// Pose do veículo no segundo `t` do plano e os metros andados desde o começo do plano (as rodas giram por isto).
pub fn pose_no_plano(plano: &crate::cena::Plano, peca: &crate::cena::Peca, t: f32) -> Option<(PoseCarro, f64)> {
    if !crate::vento::eh_veiculo(&peca.modelo, &peca.nome) {
        return None;
    }
    let (i, a) = acao_valendo(plano, &peca.id, t)?;
    let c = da_acao_no_plano(plano, a)?;
    let pose = no_rumo_da_acao(c.pose((t - a.de) as f64), a);
    // o que as ações de antes já andaram (de ré, as rodas giram para trás)
    let sinal = |x: &crate::cena::Acao| if x.re { -1.0 } else { 1.0 };
    let antes: f64 = plano.acoes[..i].iter().filter(|x| x.peca == peca.id).filter_map(|x| da_acao_no_plano(plano, x).map(|c| sinal(x) * c.comprimento)).sum();
    Some((pose, antes + sinal(a) * pose.distancia))
}

/// De ré o carro faz a mesma curva virado ao contrário: para ele, o volante, a arfagem e a rolagem trocam de lado.
/// `distancia` continua sendo o metro da curva (o chão foi medido nela).
pub fn no_rumo_da_acao(p: PoseCarro, a: &crate::cena::Acao) -> PoseCarro {
    if !a.re {
        return p;
    }
    PoseCarro { giro: p.giro + 180.0, curva: -p.curva, arfagem: -p.arfagem, rolagem: -p.rolagem, ..p }
}

/// O que as luzes de trás mostram (0 a 1).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sinais {
    pub freio: f32,
    pub re: f32,
}

/// Freio: aceso quando o carro perde velocidade e enquanto espera parado. Ré: do meio segundo antes até o fim da ação de ré.
/// A ponte faz a mesma conta (`sinais_do_carro`).
pub fn sinais(plano: &crate::cena::Plano, peca: &crate::cena::Peca, t: f32) -> Option<Sinais> {
    if !crate::vento::eh_veiculo(&peca.modelo, &peca.nome) {
        return None;
    }
    let (_, a) = acao_valendo(plano, &peca.id, t)?;
    let c = da_acao_no_plano(plano, a)?;
    let l = (t - a.de) as f64;
    let acel = (c.vel(l + 0.05) - c.vel(l - 0.05)) / 0.1;
    let freio = if c.vel(l) < 0.05 { 1.0 } else { (-acel - 0.5).clamp(0.0, 1.0) as f32 };
    let re = plano.acoes.iter().any(|x| x.peca == peca.id && x.re && x.trilha.len() >= 2 && t >= x.de - 0.5 && t <= x.de + crate::direcao::duracao(x, plano));
    Some(Sinais { freio, re: re as u8 as f32 })
}

/// A condução de uma ação, guardada: a mesma trilha e duração não é refeita a cada quadro.
pub fn da_acao(trilha: &[[f32; 2]], duracao: f32, entra_andando: bool, sai_andando: bool) -> Option<Arc<Conducao>> {
    static GUARDADAS: OnceLock<Mutex<HashMap<String, Option<Arc<Conducao>>>>> = OnceLock::new();
    let chave = format!("{trilha:?}|{duracao}|{entra_andando}|{sai_andando}");
    let mapa = GUARDADAS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(c) = mapa.lock().ok().and_then(|m| m.get(&chave).cloned()) {
        return c;
    }
    let c = Conducao::nova(trilha, duracao, entra_andando, sai_andando).map(Arc::new);
    if let Ok(mut m) = mapa.lock() {
        if m.len() > 200 {
            m.clear();
        }
        m.insert(chave, c.clone());
    }
    c
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn reta_entrando_e_saindo_andando_vai_reto_e_constante() {
        let c = Conducao::nova(&[[0.0, 0.0], [0.0, -40.0]], 4.0, true, true).unwrap();
        assert!((c.comprimento - 40.0).abs() < 1e-6);
        assert!((c.distancia(2.0) - 20.0).abs() < 0.05, "{}", c.distancia(2.0));
        assert!((c.vel(2.0) - 10.0).abs() < 0.05);
        let p = c.pose(2.0);
        assert!(p.giro.abs() < 1e-6, "olhando para -Y: {}", p.giro);
        assert!(p.arfagem.abs() < 1e-6 && p.rolagem.abs() < 1e-6);
        assert!((c.distancia(4.0) - 40.0).abs() < 1e-9);
    }

    #[test]
    fn saindo_do_parado_acelera_e_freia_no_fim() {
        let c = Conducao::nova(&[[0.0, 0.0], [30.0, 0.0]], 6.0, false, false).unwrap();
        assert!(c.vel(0.0) < 1e-6 && c.vel(6.0) < 1e-6);
        assert!(c.distancia(1.0) < 30.0 / 6.0, "no começo anda menos que a média: {}", c.distancia(1.0));
        assert!((c.distancia(6.0) - 30.0).abs() < 1e-9);
        let p = c.pose(1.0);
        // acelerando, o nariz sobe (a traseira afunda); freando no fim, o nariz desce
        assert!(p.arfagem > 0.0, "{}", p.arfagem);
        assert!(c.pose(5.6).arfagem < 0.0, "{}", c.pose(5.6).arfagem);
        assert!((p.giro - 90.0).abs() < 1e-6, "olhando para +X: {}", p.giro);
    }

    #[test]
    fn curva_a_esquerda_vira_as_rodas_e_inclina_para_fora() {
        // vindo para -Y e virando para +X: no giro do Criador isso é virar para a esquerda do carro
        let c = Conducao::nova(&[[0.0, 20.0], [0.0, 0.0], [20.0, -20.0]], 5.0, true, true).unwrap();
        let p = c.pose(2.5);
        assert!(p.curva > 0.0, "curva à esquerda: {}", p.curva);
        assert!(p.esterco(2.7) > 0.0);
        assert!(p.rolagem > 0.0, "o lado esquerdo sobe na curva à esquerda: {}", p.rolagem);
        assert!(p.virou > 0.5);
        // a curva passa pelo ponto do meio (a spline passa pelos pontos)
        let perto = (0..=500).map(|i| c.pose(i as f64 * 0.01)).map(|q| (q.pos[0].powi(2) + q.pos[1].powi(2)).sqrt()).fold(f64::MAX, f64::min);
        assert!(perto < 0.1, "passa pelo ponto do meio: {perto}");
    }

    #[test]
    fn bate_com_a_ponte_do_blender() {
        // números calculados pela `Conducao` do criador_ponte.py com a mesma trilha (o Blender faz a mesma conta)
        let c = Conducao::nova(&[[0.0, 20.0], [0.0, 0.0], [20.0, -20.0]], 5.0, true, true).unwrap();
        let p = c.pose(2.5);
        let perto = |a: f64, b: f64| (a - b).abs() < 2e-3;
        assert!(perto(p.pos[0], 1.579639) && perto(p.pos[1], -2.873904), "{:?}", p.pos);
        assert!(perto(p.giro, 34.261138) && perto(p.distancia, 23.485007) && perto(p.vel, 8.745129), "{p:?}");
        assert!(perto(p.curva, 0.049946) && perto(p.virou, 0.599878) && perto(p.arfagem, 0.017080) && perto(p.rolagem, 0.028811), "{p:?}");
        let c2 = Conducao::nova(&[[0.0, 0.0], [30.0, 0.0]], 6.0, false, false).unwrap();
        let q = c2.pose(5.6);
        assert!(perto(q.distancia, 29.706666) && perto(q.arfagem, -0.022000) && perto(q.vel, 1.466670), "{q:?}");
    }

    #[test]
    fn de_re_vira_ao_contrario_e_acende_as_luzes() {
        let plano: crate::cena::Plano = serde_json::from_value(serde_json::json!({
            "id": "001", "segundos": 8.0,
            "acoes": [{"peca": "c", "de": 0.0, "ate": 4.0, "trilha": [[0.0, 0.0], [0.0, -20.0]]},
                      {"peca": "c", "de": 5.0, "ate": 7.5, "re": true, "trilha": [[0.0, -20.0], [0.0, -15.0]]}]
        }))
        .unwrap();
        let peca: crate::cena::Peca = serde_json::from_value(serde_json::json!({"id": "c", "nome": "Taxi", "modelo": "city-taxi", "arquivo": "", "pos": [0.0, 0.0, 0.0]})).unwrap();
        let s = |t: f32| sinais(&plano, &peca, t).unwrap();
        assert_eq!(s(1.0), Sinais { freio: 0.0, re: 0.0 });
        assert!(s(3.6).freio > 0.9, "freando: {:?}", s(3.6));
        assert_eq!(s(4.3), Sinais { freio: 1.0, re: 0.0 });
        assert_eq!(s(4.7), Sinais { freio: 1.0, re: 1.0 });
        assert_eq!(s(5.5), Sinais { freio: 0.0, re: 1.0 });
        let (antes, m0) = pose_no_plano(&plano, &peca, 4.5).unwrap();
        let (depois, m1) = pose_no_plano(&plano, &peca, 7.0).unwrap();
        // a trilha volta, mas o carro continua olhando para o mesmo lado e as rodas giram para trás
        assert!(((depois.giro - antes.giro).rem_euclid(360.0)).min(360.0 - (depois.giro - antes.giro).rem_euclid(360.0)) < 1e-6);
        assert!(m1 < m0 && depois.pos[1] > antes.pos[1]);
        // saindo de ré, o nariz desce (o contrário de arrancar para a frente)
        assert!(pose_no_plano(&plano, &peca, 5.4).unwrap().0.arfagem < 0.0);
    }

    #[test]
    fn curva_fechada_desacelera() {
        let c = Conducao::nova(&[[0.0, 40.0], [0.0, 0.0], [-3.0, -3.0], [-40.0, -3.0]], 6.0, true, true).unwrap();
        let vmax = (0..60).map(|i| c.vel(i as f64 * 0.1)).fold(0.0, f64::max);
        let na_curva = (0..60).map(|i| i as f64 * 0.1).filter(|t| c.pose(*t).curva.abs() > 0.15).map(|t| c.vel(t)).fold(f64::MAX, f64::min);
        assert!(na_curva < vmax * 0.82 && na_curva > vmax * 0.6, "desacelera na curva: {na_curva} de {vmax}");
    }
}
