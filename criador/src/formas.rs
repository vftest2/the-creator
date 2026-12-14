//! As formas das receitas (formato `construct-scene` do Construct, reescrito em Rust): caixa, cilindro, cone,
//! esfera, rosca, torno, extrusão, corpo de carro (loft), tubo, plano, terreno, globo e o kit de arquitetura
//! (torre, telhado, água-furtada, fachada, ameias, contraforte, casca).
//!
//! Cada forma é feita no próprio espaço dela (metros, Y para cima, frente para +Z) e devolve triângulos.
//! As linhas de desenho do Construct (contornos do holograma) não entram: aqui só a superfície, que é o que se vê
//! numa cena. As janelas e os vãos viram vidro escuro de verdade em vez de riscos.
//! O que é só linha (curva, caminhos, grade) volta como `fios`: quem monta a peça faz deles tubos finos.
//!
//! Baseado no Construct (github.com/rtmandreyev/construct), licença Apache 2.0.

use std::collections::HashMap;
use std::f64::consts::PI;

pub type P = [f64; 3];

/// De que é feito o triângulo: a cor da peça, o vidro de uma janela ou o escuro de um vão.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tom {
    Base,
    Vidro,
    Vao,
}

#[derive(Clone, Copy, Debug)]
pub struct Tri {
    pub p: [P; 3],
    pub tom: Tom,
}

#[derive(Default, Clone, Debug)]
pub struct Malha {
    pub tris: Vec<Tri>,
    /// Linhas soltas (curvas, caminhos, grades): viram tubos finos.
    pub fios: Vec<Vec<P>>,
    /// Pontinhos (poeira, faíscas): não entram no modelo sólido.
    pub pontos: Vec<P>,
}

impl Malha {
    pub fn tri(&mut self, a: P, b: P, c: P) {
        self.tris.push(Tri { p: [a, b, c], tom: Tom::Base });
    }
    pub fn quad(&mut self, a: P, b: P, c: P, d: P) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }
    fn tri_tom(&mut self, a: P, b: P, c: P, tom: Tom) {
        self.tris.push(Tri { p: [a, b, c], tom });
    }
    pub fn juntar(&mut self, outra: Malha) {
        self.tris.extend(outra.tris);
        self.fios.extend(outra.fios);
        self.pontos.extend(outra.pontos);
    }
    pub fn deslocar(&mut self, d: P) {
        let mv = |p: &mut P| {
            p[0] += d[0];
            p[1] += d[1];
            p[2] += d[2];
        };
        for t in &mut self.tris {
            t.p.iter_mut().for_each(mv);
        }
        for f in &mut self.fios {
            f.iter_mut().for_each(mv);
        }
        self.pontos.iter_mut().for_each(mv);
    }
}

// ---------------------------------------------------------------- contas

pub fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn norm(a: P) -> P {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0; 3] }
}
fn add(a: P, b: P, k: f64) -> P {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn lerp(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn anel(rx: f64, rz: f64, y: f64, n: usize, inicio: f64) -> Vec<P> {
    (0..n)
        .map(|i| {
            let a = inicio + 2.0 * PI * i as f64 / n as f64;
            [rx * a.cos(), y, rz * a.sin()]
        })
        .collect()
}

/// Curva suave passando pelos pontos (Catmull-Rom uniforme).
pub fn catmull_rom(pontos: &[P], amostras: usize) -> Vec<P> {
    if pontos.len() < 3 {
        return pontos.to_vec();
    }
    let mut pts = vec![pontos[0]];
    pts.extend_from_slice(pontos);
    pts.push(*pontos.last().unwrap());
    let mut out = vec![];
    for i in 1..pts.len() - 2 {
        let (p0, p1, p2, p3) = (pts[i - 1], pts[i], pts[i + 1], pts[i + 2]);
        for s in 0..amostras {
            let t = s as f64 / amostras as f64;
            let (t2, t3) = (t * t, t * t * t);
            let mut q = [0.0; 3];
            for k in 0..3 {
                q[k] = 0.5
                    * ((2.0 * p1[k])
                        + (-p0[k] + p2[k]) * t
                        + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                        + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3);
            }
            out.push(q);
        }
    }
    out.push(*pontos.last().unwrap());
    out
}

fn chave(p: P) -> [i64; 3] {
    [(p[0] * 1e9).round() as i64, (p[1] * 1e9).round() as i64, (p[2] * 1e9).round() as i64]
}

/// Vira a superfície de um sólido para fora: tira os triângulos com dois cantos no mesmo ponto (polos) e, se o
/// volume fechado (as bordas abertas tampadas pelo meio) der negativo, inverte todos.
fn para_fora(mut m: Malha) -> Malha {
    m.tris.retain(|t| t.p[0] != t.p[1] && t.p[1] != t.p[2] && t.p[0] != t.p[2]);
    let mut arestas: HashMap<([i64; 3], [i64; 3]), (P, P)> = HashMap::new();
    for t in &m.tris {
        for (a, b) in [(t.p[0], t.p[1]), (t.p[1], t.p[2]), (t.p[2], t.p[0])] {
            arestas.insert((chave(a), chave(b)), (a, b));
        }
    }
    let bordas: Vec<(P, P)> = arestas.iter().filter(|(k, _)| !arestas.contains_key(&(k.1, k.0))).map(|(_, e)| *e).collect();
    let mut pai: HashMap<[i64; 3], [i64; 3]> = HashMap::new();
    fn achar(pai: &mut HashMap<[i64; 3], [i64; 3]>, x: [i64; 3]) -> [i64; 3] {
        let mut x = x;
        loop {
            let p = *pai.entry(x).or_insert(x);
            if p == x {
                return x;
            }
            let avo = *pai.entry(p).or_insert(p);
            pai.insert(x, avo);
            x = avo;
        }
    }
    for (a, b) in &bordas {
        let ra = achar(&mut pai, chave(*a));
        let rb = achar(&mut pai, chave(*b));
        pai.insert(ra, rb);
    }
    let mut meio_acc: HashMap<[i64; 3], HashMap<[i64; 3], P>> = HashMap::new();
    for (a, b) in &bordas {
        for q in [a, b] {
            let r = achar(&mut pai, chave(*q));
            meio_acc.entry(r).or_default().insert(chave(*q), *q);
        }
    }
    let meio: HashMap<[i64; 3], P> = meio_acc
        .into_iter()
        .map(|(r, pts)| {
            let n = pts.len() as f64;
            let mut c = [0.0; 3];
            for q in pts.values() {
                c = add(c, *q, 1.0 / n);
            }
            (r, c)
        })
        .collect();
    let vol = |a: P, b: P, c: P| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    let mut v: f64 = m.tris.iter().map(|t| vol(t.p[0], t.p[1], t.p[2])).sum();
    for (a, b) in &bordas {
        let r = achar(&mut pai, chave(*a));
        if let Some(c) = meio.get(&r) {
            v += vol(*c, *b, *a);
        }
    }
    if v < 0.0 {
        for t in &mut m.tris {
            t.p.swap(1, 2);
        }
    }
    m
}

pub fn area2(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| poly[i][0] * poly[(i + 1) % n][1] - poly[(i + 1) % n][0] * poly[i][1]).sum()
}

/// Corte de orelhas de um polígono simples [(u, v)]: trios de índices, no sentido anti-horário.
pub fn triangular(poly: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return vec![];
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if area2(poly) < 0.0 {
        idx.reverse();
    }
    let dentro = |p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        let d1 = (p[0] - b[0]) * (a[1] - b[1]) - (a[0] - b[0]) * (p[1] - b[1]);
        let d2 = (p[0] - c[0]) * (b[1] - c[1]) - (b[0] - c[0]) * (p[1] - c[1]);
        let d3 = (p[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (p[1] - a[1]);
        let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(neg && pos)
    };
    let mut out = vec![];
    let mut guarda = 0;
    while idx.len() > 3 && guarda < 4 * n * n {
        guarda += 1;
        let mut cortou = false;
        let m = idx.len();
        for k in 0..m {
            let (i0, i1, i2) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (poly[i0], poly[i1], poly[i2]);
            if (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) <= 0.0 {
                continue;
            }
            if idx.iter().any(|&j| j != i0 && j != i1 && j != i2 && dentro(poly[j], a, b, c)) {
                continue;
            }
            out.push([i0, i1, i2]);
            idx.remove(k);
            cortou = true;
            break;
        }
        if !cortou {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

// ---------------------------------------------------------------- formas básicas

pub fn caixa(tam: P) -> Malha {
    let (hx, hy, hz) = (tam[0] / 2.0, tam[1] / 2.0, tam[2] / 2.0);
    let c = [
        [-hx, -hy, -hz],
        [hx, -hy, -hz],
        [hx, -hy, hz],
        [-hx, -hy, hz],
        [-hx, hy, -hz],
        [hx, hy, -hz],
        [hx, hy, hz],
        [-hx, hy, hz],
    ];
    let mut m = Malha::default();
    for f in [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]] {
        m.quad(c[f[0]], c[f[1]], c[f[2]], c[f[3]]);
    }
    para_fora(m)
}

/// Cilindro (r0 == r1) ou tronco de cone ao longo de +Y, de y = 0 a y = altura.
pub fn tronco(r0: f64, r1: f64, altura: f64, segmentos: usize, tampas: bool) -> Malha {
    let mut m = Malha::default();
    let (baixo, cima) = (anel(r0, r0, 0.0, segmentos, 0.0), anel(r1, r1, altura, segmentos, 0.0));
    for i in 0..segmentos {
        let j = (i + 1) % segmentos;
        m.quad(baixo[i], baixo[j], cima[j], cima[i]);
        if tampas {
            if r0 > 0.0 {
                m.tri([0.0, 0.0, 0.0], baixo[j], baixo[i]);
            }
            if r1 > 0.0 {
                m.tri([0.0, altura, 0.0], cima[i], cima[j]);
            }
        }
    }
    para_fora(m)
}

pub fn elipsoide(raios: P, lat: usize, segmentos: usize) -> Malha {
    let [rx, ry, rz] = raios;
    let linhas = lat.max(6) * 2;
    let colunas = (segmentos / 2).max(12) * 2;
    let mut grade: Vec<Vec<P>> = (0..=linhas)
        .map(|i| {
            let phi = PI * i as f64 / linhas as f64 - PI / 2.0;
            (0..colunas)
                .map(|j| {
                    let th = 2.0 * PI * j as f64 / colunas as f64;
                    [rx * phi.cos() * th.cos(), ry * phi.sin(), rz * phi.cos() * th.sin()]
                })
                .collect()
        })
        .collect();
    grade[0] = vec![[0.0, -ry, 0.0]; colunas];
    grade[linhas] = vec![[0.0, ry, 0.0]; colunas];
    let mut m = Malha::default();
    for i in 0..linhas {
        for j in 0..colunas {
            let k = (j + 1) % colunas;
            m.quad(grade[i][j], grade[i][k], grade[i + 1][k], grade[i + 1][j]);
        }
    }
    para_fora(m)
}

pub fn rosca(maior: f64, menor: f64, segmentos: usize, lados: usize) -> Malha {
    let at = |u: f64, v: f64| [(maior + menor * v.cos()) * u.cos(), menor * v.sin(), (maior + menor * v.cos()) * u.sin()];
    let mut m = Malha::default();
    for i in 0..segmentos {
        for k in 0..lados {
            let (u0, u1) = (2.0 * PI * i as f64 / segmentos as f64, 2.0 * PI * (i + 1) as f64 / segmentos as f64);
            let (v0, v1) = (2.0 * PI * k as f64 / lados as f64, 2.0 * PI * (k + 1) as f64 / lados as f64);
            m.quad(at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1));
        }
    }
    para_fora(m)
}

/// Gira um perfil [(raio, y), ...] em volta do eixo Y: garrafas, torres, cúpulas, luminárias.
pub fn torno(perfil: &[[f64; 2]], segmentos: usize) -> Malha {
    let aneis: Vec<Vec<P>> = perfil.iter().map(|q| anel(q[0], q[0], q[1], segmentos, 0.0)).collect();
    let mut m = Malha::default();
    for k in 0..perfil.len().saturating_sub(1) {
        for i in 0..segmentos {
            let j = (i + 1) % segmentos;
            m.quad(aneis[k][i], aneis[k][j], aneis[k + 1][j], aneis[k + 1][i]);
        }
    }
    para_fora(m)
}

/// Estica um polígono fechado [(u, v), ...] por `altura`. Eixo "y": o perfil é a planta (u = x, v = z) e sobe;
/// "z": o perfil é a fachada (u = x, v = y) e vai para trás; "x": o perfil fica em ZY e corre ao longo de +X.
pub fn extrusao(perfil: &[[f64; 2]], altura: f64, eixo: &str, tampas: bool) -> Malha {
    let por = |u: f64, v: f64, w: f64| -> P {
        match eixo {
            "y" => [u, w, v],
            "z" => [u, v, w],
            _ => [w, v, u],
        }
    };
    let mut perfil: Vec<[f64; 2]> = perfil.iter().enumerate().filter(|(i, q)| **q != perfil[(i + perfil.len() - 1) % perfil.len()]).map(|(_, q)| *q).collect();
    if perfil.is_empty() {
        return Malha::default();
    }
    perfil.dedup();
    let baixo: Vec<P> = perfil.iter().map(|q| por(q[0], q[1], 0.0)).collect();
    let alto: Vec<P> = perfil.iter().map(|q| por(q[0], q[1], altura)).collect();
    let n = perfil.len();
    let antihorario = area2(&perfil) > 0.0;
    let mut m = Malha::default();
    for i in 0..n {
        let j = (i + 1) % n;
        if antihorario {
            m.quad(baixo[i], baixo[j], alto[j], alto[i]);
        } else {
            m.quad(baixo[i], alto[i], alto[j], baixo[j]);
        }
    }
    if tampas {
        for [a, b, c] in triangular(&perfil) {
            m.tri(baixo[a], baixo[c], baixo[b]);
            m.tri(alto[a], alto[b], alto[c]);
        }
    }
    para_fora(m)
}

/// Uma seção do loft no plano XY: trapézio (meia-largura `w` embaixo em `y0`, `wt` em cima em `y1`) de cantos
/// arredondados, no sentido anti-horário a partir do meio de baixo.
fn anel_loft(w: f64, y0: f64, y1: f64, wt: f64, arredonda: f64, arco: usize) -> Vec<[f64; 2]> {
    let cantos = [[w, y0], [wt, y1], [-wt, y1], [-w, y0]];
    let r = arredonda.clamp(0.02, 1.0) * w.min(wt).min((y1 - y0) / 2.0);
    let mut pts = vec![[0.0, y0]];
    for i in 0..4 {
        let c = cantos[i];
        let ant = if i > 0 { cantos[i - 1] } else { [0.0, y0] };
        let prox = if i < 3 { cantos[i + 1] } else { [0.0, y0] };
        let rumo = |q: [f64; 2]| {
            let (dx, dy) = (q[0] - c[0], q[1] - c[1]);
            let n = dx.hypot(dy);
            let n = if n == 0.0 { 1.0 } else { n };
            [c[0] + dx / n * r, c[1] + dy / n * r]
        };
        let (a, b) = (rumo(ant), rumo(prox));
        for k in 0..arco {
            let t = k as f64 / (arco - 1) as f64;
            pts.push([
                (1.0 - t).powi(2) * a[0] + 2.0 * (1.0 - t) * t * c[0] + t * t * b[0],
                (1.0 - t).powi(2) * a[1] + 2.0 * (1.0 - t) * t * c[1] + t * t * b[1],
            ]);
        }
    }
    pts.push([0.0, y1]);
    // ordem: meio de baixo, baixo-direita, cima-direita, meio de cima, cima-esquerda, baixo-esquerda
    let mut anel: Vec<[f64; 2]> = pts[..1 + arco * 2].to_vec();
    anel.push(*pts.last().unwrap());
    anel.extend_from_slice(&pts[1 + arco * 2..pts.len() - 1]);
    // todo arredondado, dois cantos se encontram: um ponto só, para a superfície fechar
    let tol = 1e-9 * w.abs().max(wt.abs()).max((y1 - y0).abs()).max(1e-9);
    let n = anel.len();
    for i in 1..=n {
        let (a, b) = (anel[i - 1], anel[i % n]);
        if (a[0] - b[0]).abs() <= tol && (a[1] - b[1]).abs() <= tol {
            anel[i % n] = a;
        }
    }
    anel
}

fn inclinacoes_monotonas(xs: &[f64], ys: &[f64]) -> Vec<f64> {
    let d: Vec<f64> = (0..xs.len() - 1).map(|i| (ys[i + 1] - ys[i]) / (xs[i + 1] - xs[i])).collect();
    let mut m = vec![0.0; xs.len()];
    m[0] = d[0];
    m[xs.len() - 1] = d[d.len() - 1];
    for i in 1..xs.len() - 1 {
        if d[i - 1] * d[i] > 0.0 {
            let (h0, h1) = (xs[i] - xs[i - 1], xs[i + 1] - xs[i]);
            let (w1, w2) = (2.0 * h1 + h0, h1 + 2.0 * h0);
            m[i] = (w1 + w2) / (w1 / d[i - 1] + w2 / d[i]);
        }
    }
    m
}

/// Seções do loft com `sub` passos entre cada par, cada valor uma cúbica monótona ao longo de z.
fn suavizar_secoes(secoes: &[[f64; 5]], sub: usize) -> Vec<[f64; 5]> {
    let zs: Vec<f64> = secoes.iter().map(|s| s[0]).collect();
    let curvas: Vec<(Vec<f64>, Vec<f64>)> = (1..5)
        .map(|k| {
            let vals: Vec<f64> = secoes.iter().map(|s| s[k]).collect();
            let inc = inclinacoes_monotonas(&zs, &vals);
            (vals, inc)
        })
        .collect();
    let mut out = vec![];
    for i in 0..secoes.len() - 1 {
        let h = zs[i + 1] - zs[i];
        let passos = if i < secoes.len() - 2 { sub } else { sub + 1 };
        for j in 0..passos {
            let t = j as f64 / sub as f64;
            let (h00, h10, h01, h11) = (2.0 * t.powi(3) - 3.0 * t * t + 1.0, t.powi(3) - 2.0 * t * t + t, -2.0 * t.powi(3) + 3.0 * t * t, t.powi(3) - t * t);
            let mut s = [zs[i] + t * h, 0.0, 0.0, 0.0, 0.0];
            for (k, (v, inc)) in curvas.iter().enumerate() {
                s[k + 1] = h00 * v[i] + h10 * h * inc[i] + h01 * v[i + 1] + h11 * h * inc[i + 1];
            }
            out.push(s);
        }
    }
    out
}

/// Corpo esticado ao longo de +Z por seções [z, meia_largura, y_baixo, y_cima(, meia_largura_cima)]: carros,
/// cascos, fuselagens, estufas. Passa suave entre as seções.
pub fn loft(secoes: &[Vec<f64>], arredonda: f64) -> Malha {
    let cheias: Vec<[f64; 5]> = secoes.iter().map(|s| [s[0], s[1], s[2], s[3], s.get(4).copied().unwrap_or(s[1])]).collect();
    let sub = if cheias.len() > 2 { 4 } else { 1 };
    let secs = if sub > 1 { suavizar_secoes(&cheias, sub) } else { cheias };
    let aneis: Vec<Vec<P>> = secs
        .iter()
        .map(|s| anel_loft(s[1], s[2], s[3], s[4], arredonda, 6).into_iter().map(|q| [q[0], q[1], s[0]]).collect())
        .collect();
    let n = aneis[0].len();
    let mut m = Malha::default();
    for (ra, rb) in aneis.iter().zip(aneis.iter().skip(1)) {
        for k in 0..n {
            let j = (k + 1) % n;
            m.quad(ra[k], ra[j], rb[j], rb[k]);
        }
    }
    for (anel, vira) in [(&aneis[0], true), (aneis.last().unwrap(), false)] {
        let mut c = [0.0, 0.0, anel[0][2]];
        for p in anel {
            c[0] += p[0] / n as f64;
            c[1] += p[1] / n as f64;
        }
        for k in 0..n {
            let (a, b) = (anel[k], anel[(k + 1) % n]);
            if vira { m.tri(c, b, a) } else { m.tri(c, a, b) }
        }
    }
    para_fora(m)
}

/// Quadros que acompanham uma linha (tangente, normal, binormal), sem torcer.
fn quadros(caminho: &[P]) -> Vec<(P, P, P)> {
    let n = caminho.len();
    let tangentes: Vec<P> = (0..n).map(|i| norm(sub(caminho[(i + 1).min(n - 1)], caminho[i.saturating_sub(1)]))).collect();
    let t0 = tangentes[0];
    let ajuda = if t0[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let mut normal = norm(cross(t0, ajuda));
    let mut out = vec![];
    for t in tangentes {
        let d = dot(normal, t);
        normal = norm([normal[0] - t[0] * d, normal[1] - t[1] * d, normal[2] - t[2] * d]);
        if normal == [0.0; 3] {
            let ajuda = if t[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
            normal = norm(cross(t, ajuda));
        }
        out.push((t, normal, cross(t, normal)));
    }
    out
}

/// Um círculo varrido ao longo de um caminho 3D: membros, tentáculos, canos, galhos. `raios`: um só ou um por ponto.
pub fn tubo(caminho: &[P], raios: &[f64], lados: usize, suave: bool, amostras: usize, tampas: bool) -> Malha {
    let pts = if suave && caminho.len() >= 3 { catmull_rom(caminho, amostras) } else { caminho.to_vec() };
    let n = pts.len();
    if n < 2 {
        return Malha::default();
    }
    let rad: Vec<f64> = if raios.len() <= 1 {
        vec![raios.first().copied().unwrap_or(0.01); n]
    } else {
        (0..n)
            .map(|i| {
                let f = i as f64 / (n - 1).max(1) as f64 * (raios.len() - 1) as f64;
                let k = (f as usize).min(raios.len() - 2);
                raios[k] + (raios[k + 1] - raios[k]) * (f - k as f64)
            })
            .collect()
    };
    let qs = quadros(&pts);
    let circulos: Vec<Vec<P>> = pts
        .iter()
        .zip(qs.iter())
        .zip(rad.iter())
        .map(|((p, (_, nr, bi)), r)| {
            (0..lados)
                .map(|s| {
                    let a = 2.0 * PI * s as f64 / lados as f64;
                    add(add(*p, *nr, r * a.cos()), *bi, r * a.sin())
                })
                .collect()
        })
        .collect();
    let mut m = Malha::default();
    for i in 0..n - 1 {
        for s in 0..lados {
            let q = (s + 1) % lados;
            m.quad(circulos[i][s], circulos[i][q], circulos[i + 1][q], circulos[i + 1][s]);
        }
    }
    if tampas {
        for s in 0..lados {
            let q = (s + 1) % lados;
            m.tri(pts[0], circulos[0][q], circulos[0][s]);
            m.tri(pts[n - 1], circulos[n - 1][s], circulos[n - 1][q]);
        }
    }
    para_fora(m)
}

pub fn curva(pontos: &[P], suave: bool, fechada: bool) -> Malha {
    let amostras = 8;
    let pts = if suave && pontos.len() >= 3 {
        let mut src = pontos.to_vec();
        if fechada {
            src.push(pontos[0]);
            src.push(pontos[1]);
        }
        let mut c = catmull_rom(&src, amostras);
        if fechada && c.len() > 2 * amostras {
            c = c[amostras..c.len() - amostras].to_vec();
        }
        c
    } else {
        pontos.to_vec()
    };
    let mut pts = pts;
    if fechada && !pts.is_empty() {
        pts.push(pts[0]);
    }
    Malha { fios: vec![pts], ..Default::default() }
}

pub fn plano(largura: f64, altura: f64) -> Malha {
    let (hw, hh) = (largura / 2.0, altura / 2.0);
    let mut m = Malha::default();
    m.quad([-hw, -hh, 0.0], [hw, -hh, 0.0], [hw, hh, 0.0], [-hw, hh, 0.0]);
    m
}

pub fn grade(largura: f64, fundo: f64, divisoes: usize) -> Malha {
    let (hw, hd) = (largura / 2.0, fundo / 2.0);
    let mut m = Malha::default();
    for k in 0..=divisoes {
        let f = k as f64 / divisoes as f64;
        m.fios.push(vec![[-hw + largura * f, 0.0, -hd], [-hw + largura * f, 0.0, hd]]);
        m.fios.push(vec![[-hw, 0.0, -hd + fundo * f], [hw, 0.0, -hd + fundo * f]]);
    }
    m
}

/// Mapa de alturas: linhas de trás (-Z) para a frente (+Z), colunas do oeste (-X) para o leste (+X); com saia até a base.
pub fn terreno(largura: f64, fundo: f64, alturas: &[Vec<f64>], saia: bool) -> Malha {
    let (linhas, colunas) = (alturas.len(), alturas[0].len());
    let (dx, dz) = (largura / (colunas - 1) as f64, fundo / (linhas - 1) as f64);
    let (x0, z0) = (-largura / 2.0, -fundo / 2.0);
    let at = |r: usize, c: usize| [x0 + c as f64 * dx, alturas[r][c], z0 + r as f64 * dz];
    let mut m = Malha::default();
    for r in 0..linhas - 1 {
        for c in 0..colunas - 1 {
            let (a, b, d, e) = (at(r, c), at(r, c + 1), at(r + 1, c + 1), at(r + 1, c));
            m.tri(a, d, b);
            m.tri(a, e, d);
        }
    }
    if saia {
        let mut borda: Vec<P> = (0..colunas).map(|c| at(0, c)).collect();
        borda.extend((1..linhas).map(|r| at(r, colunas - 1)));
        borda.extend((0..colunas - 1).rev().map(|c| at(linhas - 1, c)));
        borda.extend((1..linhas - 1).rev().map(|r| at(r, 0)));
        let n = borda.len();
        for i in 0..n {
            let (a, b) = (borda[i], borda[(i + 1) % n]);
            m.quad([a[0], 0.0, a[2]], [b[0], 0.0, b[2]], b, a);
        }
        // fundo
        m.quad([x0, 0.0, z0], [x0 + largura, 0.0, z0], [x0 + largura, 0.0, z0 + fundo], [x0, 0.0, z0 + fundo]);
        return para_fora(m);
    }
    m
}

/// Globo: caminhos em [longitude, latitude] (graus) sobre uma esfera; norte para cima, longitude 0 de frente.
pub fn globo(raio: f64, caminhos: &[Vec<[f64; 2]>], faces: bool) -> Malha {
    let at = |lon: f64, lat: f64, lift: f64| {
        let (lo, la) = (lon.to_radians(), lat.to_radians());
        let r = raio * lift;
        [r * la.cos() * lo.sin(), r * la.sin(), r * la.cos() * lo.cos()]
    };
    let mut m = Malha::default();
    for c in caminhos {
        let mut fio = vec![];
        for w in c.windows(2) {
            let ([lo1, la1], [lo2, la2]) = (w[0], w[1]);
            if (lo2 - lo1).abs() > 180.0 {
                if fio.len() > 1 {
                    m.fios.push(std::mem::take(&mut fio));
                }
                fio.clear();
                continue;
            }
            let k = (((lo2 - lo1).abs().max((la2 - la1).abs())) / 2.0) as usize;
            let k = k.max(1);
            if fio.is_empty() {
                fio.push(at(lo1, la1, 1.004));
            }
            for i in 1..=k {
                let f = i as f64 / k as f64;
                fio.push(at(lo1 + (lo2 - lo1) * f, la1 + (la2 - la1) * f, 1.004));
            }
        }
        if fio.len() > 1 {
            m.fios.push(fio);
        }
    }
    if faces {
        let (linhas, colunas) = (18, 36);
        let g: Vec<Vec<P>> = (0..=linhas)
            .map(|i| (0..colunas).map(|j| at(-180.0 + 360.0 * j as f64 / colunas as f64, -90.0 + 180.0 * i as f64 / linhas as f64, 0.995)).collect())
            .collect();
        for i in 0..linhas {
            for j in 0..colunas {
                let k = (j + 1) % colunas;
                m.quad(g[i][j], g[i][k], g[i + 1][k], g[i + 1][j]);
            }
        }
    }
    m
}

// ---------------------------------------------------------------- kit de arquitetura

pub const TELHADOS_TORRE: [&str; 6] = ["cone", "pyramid", "spire", "onion", "flat", "none"];
pub const ARCOS: [&str; 4] = ["round", "pointed", "flat", "none"];

/// A cabeça de uma abertura a partir dos dois pontos de nascença (x, y).
fn pontos_do_arco(esq: [f64; 2], dir: [f64; 2], topo_y: f64, tipo: &str, n: usize) -> Vec<[f64; 2]> {
    let ([x0, y0], [x1, _]) = (esq, dir);
    let w = x1 - x0;
    match tipo {
        "round" => (0..=n).map(|k| {
            let a = PI * k as f64 / n as f64;
            [x0 + w / 2.0 - w / 2.0 * a.cos(), y0 + w / 2.0 * a.sin()]
        }).collect(),
        "pointed" => {
            let metade = n / 2;
            let mut v: Vec<[f64; 2]> = (0..=metade)
                .map(|k| {
                    let x = x0 + w / 2.0 * k as f64 / metade as f64;
                    [x, y0 + (w * w - (x - x1).powi(2)).max(0.0).sqrt()]
                })
                .collect();
            v.extend((1..=metade).map(|k| {
                let x = x0 + w / 2.0 + w / 2.0 * k as f64 / metade as f64;
                [x, y0 + (w * w - (x - x0).powi(2)).max(0.0).sqrt()]
            }));
            v
        }
        _ => vec![[x0, topo_y], [x1, topo_y]],
    }
}

/// O contorno de uma abertura (jambas e cabeça) em (u, v), centrado, de largura w e altura h, no sentido anti-horário.
fn contorno_abertura(w: f64, h: f64, arco: &str) -> Vec<[f64; 2]> {
    let arco = if arco == "round" || arco == "pointed" { arco } else { "flat" };
    let nasce = h / 2.0 - if arco == "round" { w / 2.0 } else if arco == "pointed" { w * 0.866 } else { 0.0 };
    let mut pts = vec![[-w / 2.0, -h / 2.0], [w / 2.0, -h / 2.0]];
    let mut cabeca = pontos_do_arco([-w / 2.0, nasce], [w / 2.0, nasce], h / 2.0, arco, 10);
    cabeca.reverse();
    pts.extend(cabeca);
    pts.dedup();
    pts
}

/// Uma janela de vidro sobre uma superfície: `centro` (3D), `t` ao longo da superfície, `cima` vertical.
fn janela(m: &mut Malha, centro: P, t: P, cima: P, w: f64, h: f64, arco: &str, tom: Tom) {
    let poly = contorno_abertura(w, h, arco);
    let at = |q: [f64; 2]| add(add(centro, t, q[0]), cima, q[1]);
    for [a, b, c] in triangular(&poly) {
        m.tri_tom(at(poly[a]), at(poly[b]), at(poly[c]), tom);
    }
}

fn telhado_de_ponta(m: &mut Malha, anel: &[P], apice: P) {
    let n = anel.len();
    for i in 0..n {
        m.tri(anel[i], anel[(i + 1) % n], apice);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn torre(raio: f64, altura: f64, lados: usize, telhado: &str, altura_telhado: Option<f64>, afina: f64, beiral: f64, janelas: Option<[usize; 2]>, segmentos: usize, parabolica: bool) -> Malha {
    let mut m = Malha::default();
    let n = if lados >= 3 { lados } else { segmentos };
    let inicio = if lados >= 3 { PI / 2.0 - PI / n as f64 } else { 0.0 };
    let rt = raio * afina;
    let r_em = |y: f64| {
        if parabolica {
            let k = 1.0 - afina.min(1.0).powi(2);
            raio * (1.0 - k * y / altura).max(0.0).sqrt()
        } else {
            raio + (rt - raio) * y / altura
        }
    };
    let niveis: Vec<f64> = if parabolica { (0..9).map(|k| altura * (1.0 - (1.0 - k as f64 / 8.0).powf(1.5))).collect() } else { vec![0.0, altura] };
    let aneis: Vec<Vec<P>> = niveis.iter().map(|&y| anel(r_em(y), r_em(y), y, n, inicio)).collect();
    for (lo, hi) in aneis.iter().zip(aneis.iter().skip(1)) {
        for i in 0..n {
            let j = (i + 1) % n;
            m.quad(lo[i], lo[j], hi[j], hi[i]);
        }
    }
    // a base fechada
    for i in 1..n - 1 {
        m.tri(aneis[0][0], aneis[0][i], aneis[0][i + 1]);
    }
    if let Some([linhas, por]) = janelas {
        let (linhas, por) = (linhas.max(1), por.max(1));
        for r in 0..linhas {
            let y = altura * (0.3 + 0.55 * (r as f64 + 0.5) / linhas as f64);
            let ry = r_em(y);
            let ww = (0.5 * ry).min(2.0 * PI * ry / por as f64 * 0.35);
            let wh = (altura / linhas as f64 * 0.45).min(ww * 2.2);
            for c in 0..por {
                let a = if lados >= 3 { inicio + PI / n as f64 + 2.0 * PI * c as f64 / por as f64 } else { 2.0 * PI * c as f64 / por as f64 + PI / 2.0 };
                // num polígono a janela fica no meio da face: a face está a r·cos(π/n) do centro
                let dist = if lados >= 3 { ry * (PI / n as f64).cos() } else { ry };
                let centro = [dist * 1.01 * a.cos(), y, dist * 1.01 * a.sin()];
                let t = [-a.sin(), 0.0, a.cos()];
                janela(&mut m, centro, t, [0.0, 1.0, 0.0], ww, wh, "round", Tom::Vidro);
            }
        }
    }
    let topo = altura;
    let re = rt + beiral;
    let anel_beiral = anel(re, re, topo, n, inicio);
    let ultimo = aneis.last().unwrap().clone();
    if beiral > 0.0 {
        for i in 0..n {
            m.quad(ultimo[i], ultimo[(i + 1) % n], anel_beiral[(i + 1) % n], anel_beiral[i]);
        }
    }
    match telhado {
        "cone" | "pyramid" | "spire" => {
            let rh = altura_telhado.unwrap_or(re * match telhado { "cone" => 1.4, "pyramid" => 1.1, _ => 3.2 });
            let base = if telhado == "pyramid" && lados < 3 { anel(re * 1.41, re * 1.41, topo, 4, PI / 4.0) } else { anel_beiral.clone() };
            let apice = [0.0, topo + rh, 0.0];
            telhado_de_ponta(&mut m, &base, apice);
            if base.len() != anel_beiral.len() {
                // pirâmide quadrada sobre torre redonda: fecha por baixo
                m.quad(base[0], base[1], base[2], base[3]);
            }
            if telhado == "spire" {
                // o remate na ponta
                let mut f = tronco(re * 0.04, 0.0, rh * 0.08, 6, true);
                f.deslocar(apice);
                m.juntar(f);
            }
        }
        "onion" => {
            let rh = altura_telhado.unwrap_or(re * 1.8);
            let perfil = [(re, 0.0), (re * 1.22, 0.22), (re * 1.12, 0.46), (re * 0.62, 0.72), (re * 0.18, 0.9), (0.0, 1.0)];
            let aneis_o: Vec<Vec<P>> = perfil.iter().map(|&(r, f)| anel(r, r, topo + f * rh, segmentos, 0.0)).collect();
            for k in 0..perfil.len() - 1 {
                for i in 0..segmentos {
                    let j = (i + 1) % segmentos;
                    m.quad(aneis_o[k][i], aneis_o[k][j], aneis_o[k + 1][j], aneis_o[k + 1][i]);
                }
            }
            for i in 1..segmentos - 1 {
                m.tri(aneis_o[0][0], aneis_o[0][i + 1], aneis_o[0][i]);
            }
        }
        "flat" => {
            for i in 1..n - 1 {
                m.tri(anel_beiral[0], anel_beiral[i + 1], anel_beiral[i]);
            }
        }
        _ => {
            for i in 1..n - 1 {
                m.tri(ultimo[0], ultimo[i + 1], ultimo[i]);
            }
        }
    }
    m
}

/// Telhado de duas águas ("gable") ou de quatro ("hip") em pé sobre y = 0 (os beirais), centrado; a cumeeira corre em `cumeeira`.
pub fn telhado(largura: f64, fundo: f64, altura: f64, estilo: &str, cumeeira: &str, beiral: f64) -> Malha {
    let (mut w, mut d) = (largura + 2.0 * beiral, fundo + 2.0 * beiral);
    if cumeeira == "z" {
        std::mem::swap(&mut w, &mut d);
    }
    let p = |x: f64, y: f64, z: f64| -> P { if cumeeira == "z" { [z, y, x] } else { [x, y, z] } };
    let (a, b, c, dd) = (p(-w / 2.0, 0.0, -d / 2.0), p(w / 2.0, 0.0, -d / 2.0), p(w / 2.0, 0.0, d / 2.0), p(-w / 2.0, 0.0, d / 2.0));
    let mut m = Malha::default();
    if estilo == "hip" {
        let meio = ((w - d) / 2.0).max(0.0);
        let (r1, r2) = (p(-meio, altura, 0.0), p(meio, altura, 0.0));
        m.quad(a, b, r2, r1);
        m.quad(dd, r1, r2, c);
        m.tri(a, r1, dd);
        m.tri(b, c, r2);
    } else {
        let (r1, r2) = (p(-w / 2.0, altura, 0.0), p(w / 2.0, altura, 0.0));
        m.quad(a, b, r2, r1);
        m.quad(dd, r1, r2, c);
        m.tri(a, dd, r1);
        m.tri(b, r2, c);
    }
    // por baixo, fechado (visto de dentro de um sótão aberto não importa; fecha o sólido)
    m.quad(a, dd, c, b);
    para_fora(m)
}

/// Uma parede no plano XY virada para +Z (base em y = 0, centrada em x) com uma grade de aberturas de vidro, ou
/// uma arcada (aberturas até o chão).
#[allow(clippy::too_many_arguments)]
pub fn fachada(largura: f64, altura: f64, linhas: usize, colunas: usize, abertura: Option<[f64; 2]>, arco: &str, arcada: bool) -> Malha {
    let mut m = Malha::default();
    m.quad([-largura / 2.0, 0.0, 0.0], [largura / 2.0, 0.0, 0.0], [largura / 2.0, altura, 0.0], [-largura / 2.0, altura, 0.0]);
    let (colunas, linhas) = (colunas.max(1), linhas.max(1));
    let (vao, andar) = (largura / colunas as f64, altura / linhas as f64);
    let [ow, oh] = abertura.unwrap_or([vao * if arcada { 0.62 } else { 0.42 }, andar * if arcada { 0.78 } else { 0.55 }]);
    let (ow, oh) = (ow.min(vao * 0.9), oh.min(andar * 0.95));
    for r in 0..linhas {
        let y_base = r as f64 * andar + if arcada && r == 0 { 0.0 } else { (andar - oh) * 0.45 };
        let tom = if arcada && r == 0 { Tom::Vao } else { Tom::Vidro };
        let tipo_arco = if arco == "none" { "flat" } else { arco };
        for k in 0..colunas {
            let x = -largura / 2.0 + vao * (k as f64 + 0.5);
            janela(&mut m, [x, y_base + oh / 2.0, 0.01], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], ow, oh, tipo_arco, tom);
        }
    }
    m
}

/// Merlões ao longo de um topo de muro fechado (um círculo de `raio` ou um polígono `caminho` de [x, z]).
pub fn ameias(altura: f64, merlao: f64, vao: f64, espessura: f64, raio: Option<f64>, caminho: Option<&[[f64; 2]]>) -> Malha {
    let pts: Vec<[f64; 2]> = match (raio, caminho) {
        (Some(r), _) => {
            let n = (((2.0 * PI * r / (merlao + vao)) as usize) * 2).max(8);
            (0..n).map(|i| {
                let a = 2.0 * PI * i as f64 / n as f64;
                [r * a.cos(), r * a.sin()]
            }).collect()
        }
        (_, Some(c)) => c.to_vec(),
        _ => return Malha::default(),
    };
    let segs: Vec<([f64; 2], [f64; 2])> = (0..pts.len()).map(|i| (pts[i], pts[(i + 1) % pts.len()])).collect();
    let dist = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let total: f64 = segs.iter().map(|(a, b)| dist(*a, *b)).sum();
    let conta = ((total / (merlao + vao)).round() as usize).max(1);
    let passo = total / conta as f64;
    let mut m = Malha::default();
    for k in 0..conta {
        let s = k as f64 * passo + vao / 2.0;
        let mut acc = 0.0;
        let (mut cx, mut cz, mut tx, mut tz) = (pts[0][0], pts[0][1], 1.0, 0.0);
        for (a, b) in &segs {
            let l = dist(*a, *b);
            if acc + l >= s {
                let f = if l > 0.0 { (s - acc) / l } else { 0.0 };
                cx = a[0] + (b[0] - a[0]) * f;
                cz = a[1] + (b[1] - a[1]) * f;
                if l > 0.0 {
                    tx = (b[0] - a[0]) / l;
                    tz = (b[1] - a[1]) / l;
                }
                break;
            }
            acc += l;
        }
        let (nx, nz) = (tz, -tx);
        let w = merlao.min(passo * 0.9);
        let cantos: Vec<[f64; 2]> = [(0.0, -espessura / 2.0), (w, -espessura / 2.0), (w, espessura / 2.0), (0.0, espessura / 2.0)]
            .iter()
            .map(|&(du, dn)| [cx + tx * du + nx * dn, cz + tz * du + nz * dn])
            .collect();
        let baixo: Vec<P> = cantos.iter().map(|c| [c[0], 0.0, c[1]]).collect();
        let alto: Vec<P> = cantos.iter().map(|c| [c[0], altura, c[1]]).collect();
        let mut bloco = Malha::default();
        for i in 0..4 {
            let j = (i + 1) % 4;
            bloco.quad(baixo[i], baixo[j], alto[j], alto[i]);
        }
        bloco.quad(alto[0], alto[1], alto[2], alto[3]);
        bloco.quad(baixo[3], baixo[2], baixo[1], baixo[0]);
        m.juntar(para_fora(bloco));
    }
    m
}

/// Contraforte em degraus encostado numa parede em z = 0, saindo para +Z, centrado em x.
pub fn contraforte(largura: f64, fundo: f64, altura: f64, degraus: usize) -> Malha {
    let degraus = degraus.clamp(1, 4);
    let mut perfil = vec![[0.0, 0.0], [fundo, 0.0]];
    let mut d = fundo;
    for k in 0..degraus {
        let y_alto = altura * (0.45 + 0.4 * k as f64 / degraus as f64);
        let d2 = fundo * (1.0 - 0.35 * (k + 1) as f64 / degraus as f64);
        perfil.push([d, y_alto]);
        perfil.push([d2, y_alto + altura * 0.06]);
        d = d2;
    }
    perfil.push([d, altura * 0.9]);
    perfil.push([0.0, altura]);
    let mut m = extrusao(&perfil, largura, "x", true);
    m.deslocar([-largura / 2.0, 0.0, 0.0]);
    m
}

/// Água-furtada: laterais e frente para +Z (base em y = 0, fundo em z = 0) sob um telhadinho de duas águas.
pub fn agua_furtada(largura: f64, altura: f64, fundo: f64, altura_telhado: Option<f64>) -> Malha {
    let rh = altura_telhado.unwrap_or(largura * 0.45);
    let (w, h, dz) = (largura / 2.0, altura, fundo);
    let (fl, fr, ftl, ftr) = ([-w, 0.0, dz], [w, 0.0, dz], [-w, h, dz], [w, h, dz]);
    let (bl, br, btl, btr) = ([-w, h, 0.0], [w, h, 0.0], [-w, 0.0, 0.0], [w, 0.0, 0.0]);
    let mut m = Malha::default();
    m.quad(fl, fr, ftr, ftl);
    m.quad(fl, btl, bl, ftl);
    m.quad(btr, fr, ftr, br);
    janela(&mut m, [0.0, h * 0.5, dz + 0.01], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], largura * 0.6, h * 0.7, "flat", Tom::Vidro);
    let (apice_f, apice_t) = ([0.0, h + rh, dz + largura * 0.05], [0.0, h + rh, 0.0]);
    let (beiral_fe, beiral_fd) = ([-w * 1.1, h, dz + largura * 0.05], [w * 1.1, h, dz + largura * 0.05]);
    let (beiral_te, beiral_td) = ([-w * 1.1, h, 0.0], [w * 1.1, h, 0.0]);
    m.quad(beiral_fe, apice_f, apice_t, beiral_te);
    m.quad(apice_f, beiral_fd, beiral_td, apice_t);
    m.tri(beiral_fe, beiral_fd, apice_f);
    m
}

/// Casca em forma de vela (os tetos da Ópera de Sydney): de uma borda na base até um ápice `altura` acima e `alcance` atrás.
pub fn casca(vao: f64, altura: f64, alcance: f64, bojo: f64, nervuras: usize, fileiras: usize) -> Malha {
    let (ax, ay, az) = (0.0, altura, -alcance);
    let nl = alcance.hypot(altura);
    let nl = if nl == 0.0 { 1.0 } else { nl };
    let nrm = [0.0, alcance / nl, altura / nl];
    let at = |t: f64, s: f64| -> P {
        let bx = -vao / 2.0 + vao * t;
        let f = (PI * s).sin() * bojo * altura * (1.0 - 0.6 * (2.0 * t - 1.0).powi(2));
        [bx + (ax - bx) * s, ay * s + nrm[1] * f, az * s + nrm[2] * f]
    };
    let (nervuras, fileiras) = (nervuras.max(3), fileiras.max(2));
    let g: Vec<Vec<P>> = (0..nervuras).map(|k| (0..=fileiras).map(|r| at(k as f64 / (nervuras - 1) as f64, r as f64 / fileiras as f64)).collect()).collect();
    let mut m = Malha::default();
    for k in 0..nervuras - 1 {
        for r in 0..fileiras {
            m.quad(g[k][r], g[k + 1][r], g[k + 1][r + 1], g[k][r + 1]);
        }
    }
    m
}

/// Pontinhos espalhados (poeira, faíscas, estrelas), sempre no mesmo lugar para a mesma semente.
pub fn espalhar(conta: usize, regiao: &serde_json::Value, semente: f64) -> Malha {
    let h = |i: usize, k: usize| {
        let x = (semente * 12.9898 + i as f64 * 78.233 + k as f64 * 37.719).sin() * 43758.5453;
        x - x.floor()
    };
    let mut m = Malha::default();
    for i in 0..conta {
        let (u, v, w) = (h(i, 1), h(i, 2), h(i, 3));
        let p = if let Some(b) = regiao.get("box").and_then(|b| b.as_array()) {
            let f = |k: usize| b.get(k).and_then(|x| x.as_f64()).unwrap_or(1.0);
            [(u - 0.5) * f(0), (v - 0.5) * f(1), (w - 0.5) * f(2)]
        } else {
            let (r0, casca) = match (regiao.get("sphere").and_then(|x| x.as_f64()), regiao.get("shell").and_then(|x| x.as_f64())) {
                (Some(r), _) => (r, 0.0),
                (_, Some(r)) => (r, 0.15),
                _ => (1.0, 0.0),
            };
            let r = r0 * if casca > 0.0 { 1.0 - casca * w } else { w.powf(1.0 / 3.0) };
            let (th, ph) = (2.0 * PI * u, (2.0 * v - 1.0).acos());
            [r * ph.sin() * th.cos(), r * ph.cos(), r * ph.sin() * th.sin()]
        };
        m.pontos.push(p);
    }
    m
}

/// Tubo fino de seção quadrada ao longo de um fio (para curvas, caminhos e grades aparecerem no modelo).
pub fn fio_em_tubo(fio: &[P], raio: f64) -> Malha {
    let mut m = Malha::default();
    for w in fio.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = norm(sub(b, a));
        if d == [0.0; 3] {
            continue;
        }
        let refe = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let u = norm(cross(d, refe));
        let v = cross(d, u);
        let anel: Vec<P> = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].iter().map(|&(c, s)| [u[0] * c + v[0] * s, u[1] * c + v[1] * s, u[2] * c + v[2] * s]).collect();
        for k in 0..4 {
            let (n0, n1) = (anel[k], anel[(k + 1) % 4]);
            m.quad(add(a, n0, raio), add(a, n1, raio), add(b, n1, raio), add(b, n0, raio));
        }
    }
    m
}

#[allow(dead_code)]
pub fn meio(a: P, b: P) -> P {
    lerp(a, b, 0.5)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn volume(m: &Malha) -> f64 {
        m.tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.p;
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    #[test]
    fn caixa_fechada_e_para_fora() {
        let m = caixa([2.0, 1.0, 3.0]);
        assert_eq!(m.tris.len(), 12);
        assert!((volume(&m) - 6.0).abs() < 1e-9);
    }

    #[test]
    fn solidos_para_fora() {
        assert!(volume(&tronco(1.0, 0.5, 2.0, 32, true)) > 0.0);
        assert!(volume(&elipsoide([1.0, 2.0, 1.0], 8, 32)) > 0.0);
        assert!(volume(&rosca(2.0, 0.5, 32, 10)) > 0.0);
        assert!(volume(&torno(&[[0.0, 0.0], [1.0, 0.0], [1.0, 2.0], [0.0, 2.0]], 24)) > 0.0);
        assert!(volume(&extrusao(&[[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]], 2.0, "y", true)) > 0.0);
        assert!(volume(&loft(&[vec![-2.0, 0.8, 0.1, 0.6], vec![0.0, 0.9, 0.1, 1.2, 0.7], vec![2.0, 0.7, 0.2, 0.5]], 0.35)) > 0.0);
        assert!(volume(&tubo(&[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 2.0, 0.0]], &[0.1], 8, true, 8, true)) > 0.0);
        assert!(volume(&telhado(4.0, 3.0, 1.5, "hip", "x", 0.2)) > 0.0);
    }

    #[test]
    fn triangula_poligono_concavo() {
        let l = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
        let t = triangular(&l);
        assert_eq!(t.len(), 4);
        let area: f64 = t.iter().map(|[a, b, c]| area2(&[l[*a], l[*b], l[*c]]) / 2.0).sum();
        assert!((area - 3.0).abs() < 1e-9);
    }

    #[test]
    fn fachada_tem_janelas_de_vidro() {
        let m = fachada(10.0, 6.0, 2, 4, None, "round", false);
        assert!(m.tris.iter().filter(|t| t.tom == Tom::Vidro).count() >= 8);
    }
}
