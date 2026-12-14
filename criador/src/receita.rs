//! Receitas de objetos: um objeto descrito em JSON (peças, formas, medidas, cores e acabamentos) que o Criador
//! confere e transforma num modelo 3D (GLB) na pasta dos seus modelos. É o formato `construct-scene` (versão 2)
//! do Construct (github.com/rtmandreyev/construct, Apache 2.0), reescrito em Rust: as receitas do Construct
//! abrem aqui e as daqui abrem lá.
//!
//! Aberto para o que vier: um objeto novo é só uma receita nova (um arquivo .json na pasta `receitas`), sem mexer
//! no programa; uma forma nova é uma função em `formas.rs` mais uma linha em `FORMAS`.
//!
//! O que o Criador acrescenta ao formato (o Construct ignora ou recusa, e não faz falta lá):
//! - `look.finish` (acabamento: paint, brushed, chrome, wood, rubber, plastic, glass, light, stone, fabric, metal)
//!   e `look.metallic` / `look.roughness`;
//! - `materials` na própria receita, no mesmo formato do mapa de acabamentos do Construct
//!   (`{"parts": ["roda-*"], "color": "#222222", "finish": "rubber"}`);
//! - `role`, `certainty` e `stage` são opcionais (padrão: mass, inferred, 0).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::config::Config;
use crate::formas::{self, Malha, Tom, P};

pub const FORMATO: &str = "construct-scene";
const FORMATO_ANTIGO: &str = "tessera-hologram";
/// Muda quando o jeito de montar muda: os modelos já feitos são refeitos.
const VERSAO_MONTAGEM: u32 = 2;

pub const MAX_PECAS: usize = 1024;
pub const MAX_COPIAS: usize = 1024;
pub const MAX_REPETIR: i64 = 64;
pub const MAX_TRIANGULOS: usize = 300_000;
pub const MAX_EXTENSAO: f64 = 500.0;
pub const MIN_TAMANHO: f64 = 1e-4;
const MAX_PERFIL: usize = 128;
const MAX_CAMINHO: usize = 64;
const MAX_CURVA: usize = 256;
const MAX_TERRENO: usize = 128;
const MAX_MOVENDO: usize = 32;
const MAX_ARTICULACOES: usize = 16;
const MAX_JUNTAS: usize = 16;
/// Segundos de cada grupo (`order`) da animação `open`, como o Construct toca.
const SEGUNDOS_GRUPO: f64 = 1.5;
pub const MOVIMENTOS: [&str; 4] = ["spin", "swing", "bob", "pulse"];
pub const ARTICULACOES: [&str; 4] = ["hinge", "slide", "lift", "turn"];

pub const FORMAS: [&str; 24] = [
    "box", "cylinder", "cone", "sphere", "torus", "lathe", "extrude", "tube", "curve", "paths", "plane", "grid", "points", "marker", "terrain", "globe", "loft",
    "tower", "roof", "dormer", "facade", "battlements", "buttress", "shell",
];
pub const PAPEIS: [&str; 8] = ["mass", "structure", "detail", "identity", "data", "ornament", "ground", "artwork"];
const CERTEZAS: [&str; 5] = ["verified", "user_supplied", "traced", "inferred", "decorative"];
const TONS: [&str; 8] = ["accent", "bright", "hairline", "structure", "dust", "identity", "data", "faint"];
pub const ACABAMENTOS: [&str; 11] = ["paint", "brushed", "chrome", "wood", "rubber", "plastic", "glass", "light", "stone", "fabric", "metal"];

const CHAVES_CENA: [&str; 20] = [
    "format", "version", "id", "title", "subject", "units", "seed", "sources", "facts", "parts", "assets", "annotations", "articulations", "labels", "anchors",
    "presentation", "animation", "authoring", "reading", "materials",
];
const CHAVES_PECA: [&str; 18] = ["id", "label", "role", "shape", "at", "rotate", "scale", "certainty", "basis", "source", "look", "stage", "repeat", "mirror", "motion", "floating", "artwork", "note"];
const CHAVES_LOOK: [&str; 10] = ["tone", "line", "fill", "glow", "weight", "alpha", "color", "finish", "metallic", "roughness"];
const CHAVES_MATERIAL: [&str; 7] = ["parts", "name", "color", "metallic", "roughness", "emissive", "finish"];

fn chaves_da_forma(t: &str) -> &'static [&'static str] {
    match t {
        "box" => &["type", "size", "ribs", "anchor"],
        "cylinder" => &["type", "radius", "height", "segments", "ribs", "rings", "caps"],
        "cone" => &["type", "radius_bottom", "radius_top", "height", "segments", "ribs", "rings", "caps"],
        "sphere" => &["type", "radius", "radii", "lat", "lon", "segments", "anchor"],
        "torus" => &["type", "major", "minor", "segments", "sides", "rings"],
        "lathe" => &["type", "profile", "segments", "meridians"],
        "extrude" => &["type", "profile", "height", "axis", "ribs"],
        "tube" => &["type", "path", "radius", "sides", "smooth", "samples", "longitudinal", "ring_every", "caps"],
        "curve" => &["type", "points", "smooth", "closed"],
        "paths" => &["type", "paths", "detail"],
        "plane" => &["type", "size", "divisions"],
        "grid" => &["type", "size", "divisions"],
        "terrain" => &["type", "size", "heights", "contour", "index", "grid_every", "skirt"],
        "globe" => &["type", "radius", "paths", "graticule", "faces"],
        "loft" => &["type", "sections", "round"],
        "tower" => &["type", "radius", "height", "sides", "roof", "roof_height", "taper", "eave", "windows", "segments", "profile"],
        "roof" => &["type", "size", "height", "style", "ridge", "overhang", "courses"],
        "dormer" => &["type", "width", "height", "depth", "roof_height"],
        "facade" => &["type", "size", "rows", "cols", "opening", "arch", "kind", "outline"],
        "battlements" => &["type", "height", "merlon", "gap", "thickness", "radius", "path"],
        "buttress" => &["type", "width", "depth", "height", "steps"],
        "shell" => &["type", "span", "height", "reach", "bulge", "ribs", "rows"],
        "points" => &["type", "count", "region", "sprite", "size_px"],
        "marker" => &["type", "sprite", "size_px"],
        _ => &["type"],
    }
}

// ---------------------------------------------------------------- problemas

/// Um problema da receita: onde está, o que é e como consertar.
#[derive(Clone, Debug)]
pub struct Problema {
    pub onde: String,
    pub msg: String,
    pub dica: Option<String>,
}

impl Problema {
    pub fn texto(&self) -> String {
        match &self.dica {
            Some(d) => format!("{}: {} ({d})", self.onde, self.msg),
            None => format!("{}: {}", self.onde, self.msg),
        }
    }
    pub fn json(&self) -> Value {
        json!({"onde": self.onde, "problema": self.msg, "dica": self.dica})
    }
}

/// A palavra mais parecida da lista (para "você quis dizer...?").
fn parecida<'a>(palavra: &str, opcoes: &[&'a str]) -> Option<&'a str> {
    fn dist(a: &str, b: &str) -> usize {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut ant: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=a.len() {
            let mut cur = vec![i; b.len() + 1];
            for j in 1..=b.len() {
                cur[j] = (ant[j] + 1).min(cur[j - 1] + 1).min(ant[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            }
            ant = cur;
        }
        ant[b.len()]
    }
    let p = palavra.to_lowercase();
    opcoes
        .iter()
        .map(|o| (dist(&p, o), *o))
        .filter(|(d, o)| (*d as f64) <= (o.len().max(p.len()) as f64) * 0.5)
        .min_by_key(|(d, _)| *d)
        .map(|(_, o)| o)
}

#[derive(Default)]
struct Conferir {
    itens: Vec<Problema>,
}

impl Conferir {
    fn erro(&mut self, onde: &str, msg: impl Into<String>, dica: Option<String>) {
        self.itens.push(Problema { onde: onde.to_string(), msg: msg.into(), dica });
    }

    fn chaves(&mut self, obj: &Value, permitidas: &[&str], exigidas: &[&str], onde: &str) -> bool {
        let Some(o) = obj.as_object() else {
            self.erro(onde, "esperava um objeto {...}", Some("escreva um objeto JSON aqui".into()));
            return false;
        };
        let mut sobra: Vec<&String> = o.keys().filter(|k| !permitidas.contains(&k.as_str())).collect();
        sobra.sort();
        for k in sobra {
            let b = k.to_lowercase();
            if !permitidas.contains(&"color") && ["colo", "cor", "material", "finish", "acabamento", "rgb"].iter().any(|w| b.contains(w)) {
                self.erro(onde, format!("chave desconhecida '{k}'"), Some("a cor e o acabamento ficam no \"look\" da peça: \"look\": {\"color\": \"#rrggbb\", \"finish\": \"wood\"}".into()));
                continue;
            }
            let perto = parecida(k, permitidas);
            self.erro(
                onde,
                format!("chave desconhecida '{k}'"),
                Some(format!("tire '{k}'{}; aqui valem: {}", perto.map(|p| format!(" (quis dizer '{p}'?)")).unwrap_or_default(), permitidas.join(", "))),
            );
        }
        let mut falta = false;
        for k in exigidas {
            if !o.contains_key(*k) {
                self.erro(onde, format!("falta '{k}'"), dica_chave(k).map(String::from));
                falta = true;
            }
        }
        !falta
    }

    fn num(&mut self, v: Option<&Value>, onde: &str, lo: f64, hi: f64, inteiro: bool) -> bool {
        let ok = match v {
            Some(Value::Number(n)) => !inteiro || n.is_i64() || n.is_u64() || n.as_f64().is_some_and(|f| f.fract() == 0.0),
            _ => false,
        };
        if !ok {
            let mut dica = format!("escreva um número {}sem aspas nem unidade", if inteiro { "inteiro " } else { "" });
            if let Some(Value::String(s)) = v {
                if let Ok(f) = s.trim().trim_end_matches('m').trim().parse::<f64>() {
                    dica.push_str(&format!("; aqui: {f}"));
                }
            }
            self.erro(onde, if v.is_none() { "falta um número".to_string() } else { format!("esperava {}", if inteiro { "um inteiro" } else { "um número" }) }, Some(dica));
            return false;
        }
        let f = v.and_then(|x| x.as_f64()).unwrap_or(0.0);
        if !f.is_finite() || f < lo || f > hi {
            let mut dica = format!("use um valor entre {lo} e {hi}");
            if f > hi && f / 1000.0 >= lo && f / 1000.0 <= hi {
                dica.push_str(&format!("; as medidas são em metros: {f} mm é {}", f / 1000.0));
            }
            self.erro(onde, format!("precisa estar entre {lo} e {hi}"), Some(dica));
            return false;
        }
        true
    }

    fn vet(&mut self, v: Option<&Value>, onde: &str, n: usize, lo: f64, hi: f64) -> bool {
        match v.and_then(|x| x.as_array()) {
            Some(a) if a.len() == n => {
                let mut ok = true;
                for (i, x) in a.iter().enumerate() {
                    ok &= self.num(Some(x), &format!("{onde}[{i}]"), lo, hi, false);
                }
                ok
            }
            _ => {
                self.erro(onde, format!("esperava uma lista de {n} números"), Some(if n == 3 { "escreva [x, y, z] em metros".into() } else { format!("escreva {n} números entre colchetes") }));
                false
            }
        }
    }

    fn escolha(&mut self, v: Option<&Value>, opcoes: &[&str], onde: &str) -> bool {
        match v.and_then(|x| x.as_str()) {
            Some(s) if opcoes.contains(&s) => true,
            outro => {
                let perto = outro.and_then(|s| parecida(s, opcoes));
                self.erro(
                    onde,
                    format!("{} não vale aqui", outro.map(|s| format!("'{s}'")).unwrap_or_else(|| "o valor".into())),
                    Some(format!("use um de: {}{}", opcoes.join(", "), perto.map(|p| format!(" (quis dizer '{p}'?)")).unwrap_or_default())),
                );
                false
            }
        }
    }

    fn logico(&mut self, v: Option<&Value>, onde: &str) {
        if let Some(x) = v {
            if !x.is_boolean() {
                self.erro(onde, "esperava true ou false", None);
            }
        }
    }
}

fn dica_chave(k: &str) -> Option<&'static str> {
    Some(match k {
        "id" => "um id em minúsculas, como \"tampa\"",
        "shape" => "{\"type\": \"box\", \"size\": [l, a, p]} ou outra forma (veja receita_formato)",
        "parts" => "pelo menos uma peça",
        "type" => "o tipo da forma: box, cylinder, cone, sphere, lathe, extrude, loft, tube, tower, roof...",
        "count" => "quantas cópias (2 a 64)",
        _ => return None,
    })
}

fn eh_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' || c == '.')
}

fn eh_cor(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit()))
}

fn conferir_forma(c: &mut Conferir, f: &Value, onde: &str) {
    if !f.is_object() {
        c.erro(onde, "esperava um objeto {\"type\": ...}", dica_chave("shape").map(String::from));
        return;
    }
    // tipo errado: só ele (as outras chaves dependem do tipo)
    if !c.escolha(f.get("type"), &FORMAS, &format!("{onde}.type")) {
        return;
    }
    let tipo = f.get("type").and_then(|t| t.as_str()).unwrap_or("");
    if !c.chaves(f, chaves_da_forma(tipo), &["type"], onde) {
        return;
    }
    let g = |k: &str| f.get(k);
    let w = |k: &str| format!("{onde}.{k}");
    let (lo, hi) = (MIN_TAMANHO, MAX_EXTENSAO);
    let opc_int = |c: &mut Conferir, k: &str, a: f64, b: f64| {
        if f.get(k).is_some() {
            c.num(f.get(k), &format!("{onde}.{k}"), a, b, true);
        }
    };
    match tipo {
        "box" => {
            c.vet(g("size"), &w("size"), 3, lo, hi);
            opc_int(c, "ribs", 0.0, 32.0);
            if g("anchor").is_some() {
                c.escolha(g("anchor"), &["center", "base"], &w("anchor"));
            }
        }
        "cylinder" | "cone" => {
            if tipo == "cylinder" {
                c.num(g("radius"), &w("radius"), lo, hi, false);
            } else {
                let a = c.num(g("radius_bottom"), &w("radius_bottom"), 0.0, hi, false);
                let b = c.num(g("radius_top"), &w("radius_top"), 0.0, hi, false);
                if a && b && g("radius_bottom").and_then(|v| v.as_f64()).unwrap_or(0.0) <= 0.0 && g("radius_top").and_then(|v| v.as_f64()).unwrap_or(0.0) <= 0.0 {
                    c.erro(onde, "um cone precisa de um raio maior que zero numa das pontas", None);
                }
            }
            c.num(g("height"), &w("height"), lo, hi, false);
            opc_int(c, "segments", 6.0, 96.0);
            opc_int(c, "ribs", 0.0, 48.0);
            opc_int(c, "rings", 0.0, 32.0);
            c.logico(g("caps"), &w("caps"));
        }
        "sphere" => {
            match (g("radius"), g("radii")) {
                (Some(_), None) => {
                    c.num(g("radius"), &w("radius"), lo, hi, false);
                }
                (None, Some(_)) => {
                    c.vet(g("radii"), &w("radii"), 3, lo, hi);
                }
                _ => c.erro(onde, "dê só um: radius ou radii", Some("radius: um número; radii: [x, y, z] para um ovo ou um corpo".into())),
            }
            opc_int(c, "lat", 2.0, 24.0);
            opc_int(c, "lon", 3.0, 48.0);
            opc_int(c, "segments", 8.0, 96.0);
            if g("anchor").is_some() {
                c.escolha(g("anchor"), &["center", "base"], &w("anchor"));
            }
        }
        "torus" => {
            let a = c.num(g("major"), &w("major"), lo, hi, false);
            let b = c.num(g("minor"), &w("minor"), lo, hi, false);
            if a && b && g("minor").and_then(|v| v.as_f64()) >= g("major").and_then(|v| v.as_f64()) {
                c.erro(onde, "o raio menor (minor) precisa ser menor que o maior (major)", None);
            }
            opc_int(c, "segments", 8.0, 96.0);
            opc_int(c, "sides", 3.0, 32.0);
            opc_int(c, "rings", 0.0, 48.0);
        }
        "lathe" => {
            match g("profile").and_then(|v| v.as_array()) {
                Some(p) if (2..=MAX_PERFIL).contains(&p.len()) => {
                    for (i, q) in p.iter().enumerate() {
                        if c.vet(Some(q), &format!("{onde}.profile[{i}]"), 2, -hi, hi) && q[0].as_f64().unwrap_or(0.0) < 0.0 {
                            c.erro(&format!("{onde}.profile[{i}]"), "o raio não pode ser negativo", None);
                        }
                    }
                }
                _ => c.erro(&w("profile"), format!("esperava de 2 a {MAX_PERFIL} pontos [raio, y]"), Some("de baixo para cima: [[0.3, 0], [0.32, 0.5], [0.1, 0.9]]".into())),
            }
            opc_int(c, "segments", 6.0, 96.0);
            opc_int(c, "meridians", 0.0, 48.0);
        }
        "extrude" => {
            match g("profile").and_then(|v| v.as_array()) {
                Some(p) if (3..=MAX_PERFIL).contains(&p.len()) => {
                    let mut ok = true;
                    for (i, q) in p.iter().enumerate() {
                        ok &= c.vet(Some(q), &format!("{onde}.profile[{i}]"), 2, -hi, hi);
                    }
                    if ok {
                        let poly: Vec<[f64; 2]> = p.iter().map(|q| [q[0].as_f64().unwrap_or(0.0), q[1].as_f64().unwrap_or(0.0)]).collect();
                        if formas::area2(&poly).abs() < 1e-9 {
                            c.erro(&w("profile"), "o polígono não tem área", None);
                        }
                    }
                }
                _ => c.erro(&w("profile"), format!("esperava de 3 a {MAX_PERFIL} pontos [u, v] de um polígono simples"), None),
            }
            c.num(g("height"), &w("height"), lo, hi, false);
            if g("axis").is_some() {
                c.escolha(g("axis"), &["y", "z", "x"], &w("axis"));
            }
            opc_int(c, "ribs", 0.0, 16.0);
        }
        "tube" => {
            let n = match g("path").and_then(|v| v.as_array()) {
                Some(p) if (2..=MAX_CAMINHO).contains(&p.len()) => {
                    for (i, q) in p.iter().enumerate() {
                        c.vet(Some(q), &format!("{onde}.path[{i}]"), 3, -hi, hi);
                    }
                    Some(p.len())
                }
                _ => {
                    c.erro(&w("path"), format!("esperava de 2 a {MAX_CAMINHO} pontos"), None);
                    None
                }
            };
            match g("radius") {
                Some(Value::Array(r)) => {
                    if n.is_some_and(|n| n != r.len()) {
                        c.erro(&w("radius"), "uma lista de raios precisa de um raio por ponto do caminho", None);
                    }
                    for (i, x) in r.iter().enumerate() {
                        c.num(Some(x), &format!("{onde}.radius[{i}]"), lo, hi, false);
                    }
                }
                r => {
                    c.num(r, &w("radius"), lo, hi, false);
                }
            }
            opc_int(c, "sides", 3.0, 24.0);
            opc_int(c, "samples", 1.0, 16.0);
            opc_int(c, "longitudinal", 0.0, 12.0);
            opc_int(c, "ring_every", 0.0, 16.0);
            c.logico(g("smooth"), &w("smooth"));
            c.logico(g("caps"), &w("caps"));
        }
        "curve" => {
            match g("points").and_then(|v| v.as_array()) {
                Some(p) if (2..=MAX_CURVA).contains(&p.len()) => {
                    for (i, q) in p.iter().enumerate() {
                        c.vet(Some(q), &format!("{onde}.points[{i}]"), 3, -hi, hi);
                    }
                }
                _ => c.erro(&w("points"), format!("esperava de 2 a {MAX_CURVA} pontos"), None),
            }
            c.logico(g("smooth"), &w("smooth"));
            c.logico(g("closed"), &w("closed"));
        }
        "paths" => {
            match g("paths").and_then(|v| v.as_array()) {
                Some(ls) if (1..=4000).contains(&ls.len()) => {
                    let mut total = 0;
                    for (i, l) in ls.iter().enumerate() {
                        match l.as_array() {
                            Some(pts) if (2..=MAX_CURVA).contains(&pts.len()) => total += pts.len(),
                            _ => {
                                c.erro(&format!("{onde}.paths[{i}]"), format!("esperava de 2 a {MAX_CURVA} pontos"), None);
                                break;
                            }
                        }
                    }
                    if total > 30000 {
                        c.erro(&w("paths"), format!("{total} pontos no total; no máximo 30000"), None);
                    }
                }
                _ => c.erro(&w("paths"), "esperava de 1 a 4000 linhas, cada uma uma lista de pontos [x, y, z]", None),
            }
            c.logico(g("detail"), &w("detail"));
        }
        "plane" => {
            c.vet(g("size"), &w("size"), 2, lo, hi);
            opc_int(c, "divisions", 0.0, 16.0);
        }
        "grid" => {
            c.vet(g("size"), &w("size"), 2, lo, hi);
            c.num(g("divisions"), &w("divisions"), 1.0, 64.0, true);
        }
        "tower" => {
            c.num(g("radius"), &w("radius"), lo, hi, false);
            c.num(g("height"), &w("height"), lo, hi, false);
            if g("sides").is_some() && c.num(g("sides"), &w("sides"), 0.0, 64.0, true) && matches!(g("sides").and_then(|v| v.as_i64()), Some(1 | 2)) {
                c.erro(&w("sides"), "0 para torre redonda, ou 3 ou mais para uma de faces", None);
            }
            if g("roof").is_some() {
                c.escolha(g("roof"), &formas::TELHADOS_TORRE, &w("roof"));
            }
            if g("roof_height").is_some() {
                c.num(g("roof_height"), &w("roof_height"), lo, hi, false);
            }
            if g("taper").is_some() {
                c.num(g("taper"), &w("taper"), 0.2, 2.0, false);
            }
            if g("eave").is_some() {
                c.num(g("eave"), &w("eave"), 0.0, hi, false);
            }
            if g("windows").is_some() {
                c.vet(g("windows"), &w("windows"), 2, 1.0, 32.0);
            }
            opc_int(c, "segments", 8.0, 64.0);
            if g("profile").is_some() {
                c.escolha(g("profile"), &["straight", "parabolic"], &w("profile"));
            }
        }
        "roof" => {
            c.vet(g("size"), &w("size"), 2, lo, hi);
            c.num(g("height"), &w("height"), lo, hi, false);
            if g("style").is_some() {
                c.escolha(g("style"), &["gable", "hip"], &w("style"));
            }
            if g("ridge").is_some() {
                c.escolha(g("ridge"), &["x", "z"], &w("ridge"));
            }
            if g("overhang").is_some() {
                c.num(g("overhang"), &w("overhang"), 0.0, hi, false);
            }
            opc_int(c, "courses", 0.0, 40.0);
        }
        "dormer" => {
            for k in ["width", "height", "depth"] {
                c.num(g(k), &w(k), lo, hi, false);
            }
            if g("roof_height").is_some() {
                c.num(g("roof_height"), &w("roof_height"), lo, hi, false);
            }
        }
        "facade" => {
            c.vet(g("size"), &w("size"), 2, lo, hi);
            opc_int(c, "rows", 1.0, 20.0);
            opc_int(c, "cols", 1.0, 60.0);
            if g("opening").is_some() {
                c.vet(g("opening"), &w("opening"), 2, lo, hi);
            }
            if g("arch").is_some() {
                c.escolha(g("arch"), &formas::ARCOS, &w("arch"));
            }
            if g("kind").is_some() {
                c.escolha(g("kind"), &["windows", "arcade"], &w("kind"));
            }
            c.logico(g("outline"), &w("outline"));
        }
        "battlements" => {
            for k in ["height", "merlon", "gap", "thickness"] {
                c.num(g(k), &w(k), lo, hi, false);
            }
            match (g("radius"), g("path")) {
                (Some(_), None) => {
                    c.num(g("radius"), &w("radius"), lo, hi, false);
                }
                (None, Some(p)) => match p.as_array() {
                    Some(a) if (3..=MAX_CAMINHO).contains(&a.len()) => {
                        for (i, q) in a.iter().enumerate() {
                            c.vet(Some(q), &format!("{onde}.path[{i}]"), 2, -hi, hi);
                        }
                    }
                    _ => c.erro(&w("path"), format!("esperava de 3 a {MAX_CAMINHO} pontos [x, z] em volta do topo do muro"), None),
                },
                _ => c.erro(onde, "dê só um: radius (topo redondo) ou path (polígono [[x, z], ...] fechado)", None),
            }
        }
        "shell" => {
            for k in ["span", "height", "reach"] {
                c.num(g(k), &w(k), lo, hi, false);
            }
            if g("bulge").is_some() {
                c.num(g("bulge"), &w("bulge"), 0.0, 1.0, false);
            }
            opc_int(c, "ribs", 3.0, 48.0);
            opc_int(c, "rows", 2.0, 24.0);
        }
        "buttress" => {
            for k in ["width", "depth", "height"] {
                c.num(g(k), &w(k), lo, hi, false);
            }
            opc_int(c, "steps", 1.0, 4.0);
        }
        "loft" => match g("sections").and_then(|v| v.as_array()) {
            Some(secs) if (2..=MAX_CAMINHO).contains(&secs.len()) => {
                let mut ultimo: Option<f64> = None;
                for (i, s) in secs.iter().enumerate() {
                    let ws = format!("{onde}.sections[{i}]");
                    let vals: Option<Vec<f64>> = s.as_array().filter(|a| a.len() == 4 || a.len() == 5).and_then(|a| a.iter().map(|x| x.as_f64().filter(|f| f.is_finite() && f.abs() <= hi)).collect());
                    let Some(v) = vals else {
                        c.erro(&ws, "esperava [z, meia_largura, y_baixo, y_cima] ou [z, meia_largura, y_baixo, y_cima, meia_largura_cima]", None);
                        continue;
                    };
                    if v[1] <= 0.0 || v.get(4).is_some_and(|x| *x <= 0.0) || v[3] <= v[2] {
                        c.erro(&ws, "as meias-larguras precisam ser positivas e y_cima maior que y_baixo", None);
                    }
                    if ultimo.is_some_and(|u| v[0] <= u) {
                        c.erro(&ws, "as seções correm ao longo de +Z: cada z maior que o anterior", Some("ponha as seções de trás (menor z) para a frente".into()));
                    }
                    ultimo = Some(v[0]);
                }
            }
            _ => c.erro(&w("sections"), format!("esperava de 2 a {MAX_CAMINHO} seções [z, meia_largura, y_baixo, y_cima]"), Some("de trás para a frente ao longo de Z: [[-2.0, 0.85, 0.15, 0.6], [2.0, 0.7, 0.2, 0.45]]".into())),
        },
        "globe" => {
            c.num(g("radius"), &w("radius"), lo, hi, false);
            let ok = g("paths").and_then(|v| v.as_array()).is_some_and(|ps| {
                ps.iter().all(|q| q.as_array().is_some_and(|q| q.len() >= 2 && q.iter().all(|pt| pt.as_array().is_some_and(|pt| pt.len() == 2 && pt[0].as_f64().is_some_and(|x| x.abs() <= 180.0) && pt[1].as_f64().is_some_and(|y| y.abs() <= 90.0)))))
            });
            if !ok {
                c.erro(&w("paths"), "esperava linhas de 2 ou mais pontos [longitude -180..180, latitude -90..90]", None);
            }
            c.logico(g("faces"), &w("faces"));
        }
        "terrain" => {
            c.vet(g("size"), &w("size"), 2, lo, hi);
            let ok = g("heights").and_then(|v| v.as_array()).is_some_and(|hs| {
                (2..=MAX_TERRENO).contains(&hs.len())
                    && hs[0].as_array().is_some_and(|r0| (2..=MAX_TERRENO).contains(&r0.len()))
                    && hs.iter().all(|r| r.as_array().is_some_and(|r| r.len() == hs[0].as_array().map(|a| a.len()).unwrap_or(0) && r.iter().all(|x| x.as_f64().is_some_and(|f| (0.0..=hi).contains(&f)))))
            });
            if !ok {
                c.erro(&w("heights"), format!("esperava de 2 a {MAX_TERRENO} linhas de 2 a {MAX_TERRENO} alturas (0 a {hi} m), todas do mesmo tamanho"), None);
            }
            c.logico(g("skirt"), &w("skirt"));
        }
        "points" => {
            c.num(g("count"), &w("count"), 1.0, 2000.0, true);
        }
        _ => {}
    }
}

fn conferir_material(c: &mut Conferir, r: &Value, onde: &str) {
    if !c.chaves(r, &CHAVES_MATERIAL, &["parts"], onde) {
        return;
    }
    let partes_ok = match r.get("parts") {
        Some(Value::String(_)) => true,
        Some(Value::Array(a)) => !a.is_empty() && a.iter().all(|x| x.is_string()),
        _ => false,
    };
    if !partes_ok {
        c.erro(&format!("{onde}.parts"), "um id de peça, um padrão como \"roda-*\" ou uma lista deles", None);
    }
    for k in ["color", "emissive"] {
        if let Some(v) = r.get(k) {
            if !eh_cor(v) {
                c.erro(&format!("{onde}.{k}"), "esperava uma cor \"#rrggbb\"", None);
            }
        }
    }
    for k in ["metallic", "roughness"] {
        if r.get(k).is_some() {
            c.num(r.get(k), &format!("{onde}.{k}"), 0.0, 1.0, false);
        }
    }
    if r.get("finish").is_some() {
        c.escolha(r.get("finish"), &ACABAMENTOS, &format!("{onde}.finish"));
    }
}

/// Todos os problemas da receita; vazio quando dá para montar.
fn eixo_nao_zero(c: &mut Conferir, v: Option<&Value>, onde: &str) {
    if c.vet(v, onde, 3, -1.0, 1.0) {
        let e = vet3(v, [0.0; 3]);
        if formas::dot(e, e) < 1e-6 {
            c.erro(onde, "o eixo precisa de uma direção", Some("como [0, 1, 0] (para cima) ou [1, 0, 0] (para o lado)".into()));
        }
    }
}

/// Movimento que não para (girar, balançar, subir e descer, piscar).
fn conferir_movimento(c: &mut Conferir, mo: &Value, w: &str) {
    if !c.chaves(mo, &["type", "axis", "pivot", "rpm", "degrees", "distance", "period", "phase", "amount"], &["type"], w) {
        return;
    }
    let t = mo.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if !c.escolha(mo.get("type"), &MOVIMENTOS, &format!("{w}.type")) {
        return;
    }
    if matches!(t, "spin" | "swing" | "bob") {
        eixo_nao_zero(c, mo.get("axis"), &format!("{w}.axis"));
    }
    if mo.get("pivot").is_some() {
        c.vet(mo.get("pivot"), &format!("{w}.pivot"), 3, -MAX_EXTENSAO, MAX_EXTENSAO);
    }
    match t {
        "spin" => {
            c.num(mo.get("rpm"), &format!("{w}.rpm"), -120.0, 120.0, false);
        }
        "swing" => {
            c.num(mo.get("degrees"), &format!("{w}.degrees"), 0.0, 90.0, false);
        }
        "bob" => {
            c.num(mo.get("distance"), &format!("{w}.distance"), 0.0, 50.0, false);
        }
        _ => {}
    }
    if matches!(t, "swing" | "bob" | "pulse") {
        c.num(mo.get("period"), &format!("{w}.period"), 0.2, 120.0, false);
    }
    if t == "pulse" {
        c.num(mo.get("amount"), &format!("{w}.amount"), 0.0, 1.0, false);
    }
    if mo.get("phase").is_some() {
        c.num(mo.get("phase"), &format!("{w}.phase"), 0.0, 1.0, false);
    }
}

/// Movimentos de uma vez só (porta abrindo, gaveta saindo, tampa levantando).
fn conferir_articulacoes(c: &mut Conferir, arts: &Value, ids: &[String]) {
    let w = "receita.articulations";
    let Some(lista) = arts.as_array().filter(|a| a.len() <= MAX_ARTICULACOES) else {
        c.erro(w, format!("esperava uma lista de até {MAX_ARTICULACOES} movimentos"), None);
        return;
    };
    let mut vistos: Vec<&str> = vec![];
    let mut cadeias: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, a) in lista.iter().enumerate() {
        let aw = a.get("id").and_then(|v| v.as_str()).filter(|s| eh_id(s)).map(|s| format!("articulação '{s}'")).unwrap_or_else(|| format!("articulations[{i}]"));
        if !c.chaves(a, &["id", "parts", "type", "axis", "pivot", "amount", "order", "note"], &["id", "parts", "type", "amount"], &aw) {
            continue;
        }
        match a.get("id").and_then(|v| v.as_str()) {
            Some(s) if eh_id(s) => {
                if vistos.contains(&s) {
                    c.erro(&format!("{aw}.id"), format!("id repetido '{s}'"), None);
                }
                vistos.push(s);
            }
            _ => c.erro(&format!("{aw}.id"), "o id é em minúsculas, números e hífens", Some("como \"porta\"".into())),
        }
        let t = a.get("type").and_then(|v| v.as_str()).unwrap_or("");
        c.escolha(a.get("type"), &ARTICULACOES, &format!("{aw}.type"));
        match a.get("parts").and_then(|v| v.as_array()) {
            Some(ps) if !ps.is_empty() && ps.len() <= 64 => {
                for pid in ps {
                    match pid.as_str() {
                        Some(s) if ids.iter().any(|x| x == s) => cadeias.entry(s).or_default().push(i),
                        outro => {
                            let nomes: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
                            let perto = outro.and_then(|s| parecida(s, &nomes));
                            c.erro(&format!("{aw}.parts"), format!("não existe a peça {}", outro.map(|s| format!("'{s}'")).unwrap_or_else(|| pid.to_string())), perto.map(|p| format!("quis dizer '{p}'?")));
                        }
                    }
                }
            }
            _ => c.erro(&format!("{aw}.parts"), "esperava uma lista de 1 a 64 ids de peças", Some("as peças que se mexem juntas, como [\"porta\", \"macaneta\"]".into())),
        }
        if a.get("axis").is_some() {
            eixo_nao_zero(c, a.get("axis"), &format!("{aw}.axis"));
        } else if t != "lift" {
            c.erro(&format!("{aw}.axis"), "falta 'axis'", Some("a direção do eixo, como [0, 1, 0] (dobradiça em pé); só o lift sobe sozinho".into()));
        }
        match t {
            "hinge" | "turn" => {
                if a.get("pivot").is_none() {
                    c.erro(&format!("{aw}.pivot"), "falta 'pivot'", Some("um ponto [x, y, z] na linha da dobradiça (com o objeto fechado)".into()));
                } else {
                    c.vet(a.get("pivot"), &format!("{aw}.pivot"), 3, -MAX_EXTENSAO, MAX_EXTENSAO);
                }
                let lim = if t == "hinge" { 180.0 } else { 1080.0 };
                c.num(a.get("amount"), &format!("{aw}.amount"), -lim, lim, false);
            }
            "slide" | "lift" => {
                if a.get("pivot").is_some() {
                    c.erro(&format!("{aw}.pivot"), format!("o {t} anda no eixo e não tem pivot"), Some("tire o pivot".into()));
                }
                c.num(a.get("amount"), &format!("{aw}.amount"), -MAX_EXTENSAO, MAX_EXTENSAO, false);
            }
            _ => {}
        }
        if a.get("order").is_some() {
            c.num(a.get("order"), &format!("{aw}.order"), 0.0, 15.0, true);
        }
    }
    let mut diferentes: Vec<&Vec<usize>> = cadeias.values().collect();
    diferentes.sort();
    diferentes.dedup();
    if diferentes.len() > MAX_JUNTAS {
        c.erro(w, format!("mais de {MAX_JUNTAS} combinações diferentes de movimentos"), None);
    }
}

pub fn conferir(r: &Value) -> Vec<Problema> {
    let mut c = Conferir::default();
    if !c.chaves(r, &CHAVES_CENA, &["parts"], "receita") {
        return c.itens;
    }
    if let Some(f) = r.get("format") {
        if f.as_str() != Some(FORMATO) && f.as_str() != Some(FORMATO_ANTIGO) {
            c.erro("receita.format", format!("o formato é \"{FORMATO}\""), None);
        }
    }
    if let Some(v) = r.get("version") {
        if v.as_i64() != Some(2) {
            c.erro("receita.version", "a versão do formato é 2", None);
        }
    }
    if let Some(id) = r.get("id") {
        if !id.as_str().is_some_and(eh_id) {
            c.erro("receita.id", "o id é em minúsculas, números e hífens (até 64)", Some("como \"banca-de-jornal\"".into()));
        }
    }
    let pecas = match r.get("parts").and_then(|p| p.as_array()) {
        Some(p) if !p.is_empty() && p.len() <= MAX_PECAS => p,
        _ => {
            c.erro("receita.parts", format!("esperava de 1 a {MAX_PECAS} peças"), dica_chave("parts").map(String::from));
            return c.itens;
        }
    };
    let mut ids: Vec<String> = vec![];
    let mut copias = 0usize;
    let mut movendo = 0usize;
    for (i, p) in pecas.iter().enumerate() {
        let nome = p.get("id").and_then(|v| v.as_str()).filter(|s| eh_id(s)).map(|s| format!("peça '{s}'")).unwrap_or_else(|| format!("parts[{i}]"));
        if !c.chaves(p, &CHAVES_PECA, &["id", "shape"], &nome) {
            continue;
        }
        match p.get("id").and_then(|v| v.as_str()) {
            Some(s) if eh_id(s) => {
                if ids.iter().any(|x| x == s) {
                    c.erro(&format!("{nome}.id"), format!("id repetido '{s}'"), Some("cada peça tem um id só dela".into()));
                }
                ids.push(s.to_string());
            }
            _ => c.erro(&format!("{nome}.id"), "o id é em minúsculas, números e hífens (até 64)", Some("como \"perna-esquerda\"".into())),
        }
        if p.get("role").is_some() {
            c.escolha(p.get("role"), &PAPEIS, &format!("{nome}.role"));
        }
        match p.get("certainty") {
            None => {}
            Some(Value::Object(o)) => {
                for k in ["size", "shape"] {
                    c.escolha(o.get(k), &CERTEZAS, &format!("{nome}.certainty.{k}"));
                }
            }
            v => {
                c.escolha(v, &CERTEZAS, &format!("{nome}.certainty"));
            }
        }
        if p.get("stage").is_some() {
            c.num(p.get("stage"), &format!("{nome}.stage"), 0.0, 7.0, true);
        }
        conferir_forma(&mut c, p.get("shape").unwrap_or(&Value::Null), &format!("{nome}.shape"));
        for (k, lim) in [("at", MAX_EXTENSAO), ("rotate", 720.0)] {
            if p.get(k).is_some() {
                c.vet(p.get(k), &format!("{nome}.{k}"), 3, -lim, lim);
            }
        }
        match p.get("scale") {
            None => {}
            Some(Value::Array(_)) => {
                c.vet(p.get("scale"), &format!("{nome}.scale"), 3, 0.001, 1000.0);
            }
            s => {
                c.num(s, &format!("{nome}.scale"), 0.001, 1000.0, false);
            }
        }
        if let Some(look) = p.get("look") {
            let w = format!("{nome}.look");
            if c.chaves(look, &CHAVES_LOOK, &[], &w) {
                if look.get("tone").is_some() {
                    c.escolha(look.get("tone"), &TONS, &format!("{w}.tone"));
                }
                if look.get("color").is_some_and(|v| !eh_cor(v)) {
                    c.erro(&format!("{w}.color"), "esperava uma cor \"#rrggbb\"", None);
                }
                if look.get("finish").is_some() {
                    c.escolha(look.get("finish"), &ACABAMENTOS, &format!("{w}.finish"));
                }
                for (k, a, b) in [("glow", 0.0, 1.0), ("weight", 0.25, 3.0), ("alpha", 0.05, 1.0), ("metallic", 0.0, 1.0), ("roughness", 0.0, 1.0)] {
                    if look.get(k).is_some() {
                        c.num(look.get(k), &format!("{w}.{k}"), a, b, false);
                    }
                }
            }
        }
        let mut conta = 1usize;
        if let Some(rep) = p.get("repeat") {
            let w = format!("{nome}.repeat");
            if c.chaves(rep, &["count", "step", "radial", "phase_step"], &["count"], &w) {
                if c.num(rep.get("count"), &format!("{w}.count"), 2.0, MAX_REPETIR as f64, true) {
                    conta = rep["count"].as_u64().unwrap_or(1) as usize;
                }
                match (rep.get("step"), rep.get("radial")) {
                    (Some(st), None) => {
                        if c.chaves(st, &["at", "rotate"], &[], &format!("{w}.step")) {
                            if st.get("at").is_some() {
                                c.vet(st.get("at"), &format!("{w}.step.at"), 3, -MAX_EXTENSAO, MAX_EXTENSAO);
                            }
                            if st.get("rotate").is_some() {
                                c.vet(st.get("rotate"), &format!("{w}.step.rotate"), 3, -360.0, 360.0);
                            }
                        }
                    }
                    (None, Some(ra)) => {
                        if c.chaves(ra, &["axis", "center", "span"], &[], &format!("{w}.radial")) {
                            if ra.get("axis").is_some() {
                                c.escolha(ra.get("axis"), &["x", "y", "z"], &format!("{w}.radial.axis"));
                            }
                            if ra.get("center").is_some() {
                                c.vet(ra.get("center"), &format!("{w}.radial.center"), 3, -MAX_EXTENSAO, MAX_EXTENSAO);
                            }
                            if ra.get("span").is_some() {
                                c.num(ra.get("span"), &format!("{w}.radial.span"), 1.0, 360.0, false);
                            }
                        }
                    }
                    _ => c.erro(&w, "dê só um: step (cópias em fila) ou radial (cópias em volta de um eixo)", None),
                }
            }
        }
        if p.get("mirror").is_some() && c.escolha(p.get("mirror"), &["x", "y", "z"], &format!("{nome}.mirror")) {
            conta *= 2;
        }
        if let Some(mo) = p.get("motion") {
            conferir_movimento(&mut c, mo, &format!("{nome}.motion"));
            movendo += conta;
        }
        copias += conta;
    }
    if movendo > MAX_MOVENDO {
        c.erro("receita.parts", format!("{movendo} cópias se mexendo; no máximo {MAX_MOVENDO}"), Some("ponha o motion numa peça só, ou tire das peças repetidas".into()));
    }
    if let Some(arts) = r.get("articulations") {
        conferir_articulacoes(&mut c, arts, &ids);
    }
    if copias > MAX_COPIAS {
        c.erro("receita.parts", format!("{copias} cópias depois de repetir e espelhar; no máximo {MAX_COPIAS}"), Some("diminua os count do repeat ou tire o mirror de peças pequenas".into()));
    }
    if let Some(m) = r.get("materials") {
        let regras = m.get("materials").unwrap_or(m);
        match regras.as_array() {
            Some(a) => {
                for (i, x) in a.iter().enumerate() {
                    conferir_material(&mut c, x, &format!("materials[{i}]"));
                }
            }
            None => c.erro("receita.materials", "esperava uma lista [{\"parts\": [...], \"color\": \"#rrggbb\", \"finish\": ...}]", None),
        }
    }
    c.itens
}

// ---------------------------------------------------------------- materiais

/// Como a superfície de uma peça é: cor (sRGB), metal, aspereza, brilho próprio e se é vidro.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub nome: String,
    pub cor: [f32; 3],
    pub metal: f32,
    pub aspereza: f32,
    pub brilho: f32,
    pub vidro: bool,
}

impl Material {
    fn chave(&self) -> String {
        format!("{:?}{:.3}{:.3}{:.3}{}", self.cor.map(|c| (c * 255.0).round() as u8), self.metal, self.aspereza, self.brilho, self.vidro)
    }
}

fn hex(s: &str) -> [f32; 3] {
    let s = s.trim_start_matches('#');
    let c = |i: usize| u8::from_str_radix(s.get(i..i + 2).unwrap_or("cc"), 16).unwrap_or(204) as f32 / 255.0;
    [c(0), c(2), c(4)]
}

/// Acabamento: (metal, aspereza, brilho próprio).
fn acabamento(nome: &str) -> (f32, f32, f32) {
    match nome {
        "paint" => (0.0, 0.38, 0.0),
        "brushed" => (1.0, 0.32, 0.0),
        "chrome" => (1.0, 0.05, 0.0),
        "wood" => (0.0, 0.55, 0.0),
        "rubber" => (0.0, 0.92, 0.0),
        "plastic" => (0.0, 0.45, 0.0),
        "glass" => (0.0, 0.03, 0.0),
        "light" => (0.0, 0.4, 4.0),
        "stone" => (0.0, 0.85, 0.0),
        "fabric" => (0.0, 0.95, 0.0),
        "metal" => (0.85, 0.4, 0.0),
        _ => (0.0, 0.55, 0.0),
    }
}

/// Cor neutra de cada papel, quando a receita não dá cor nenhuma: (cor, metal, aspereza).
fn cor_do_papel(papel: &str) -> (&'static str, f32, f32) {
    match papel {
        "identity" => ("#dcd8d0", 0.0, 0.45),
        "structure" => ("#8f9197", 0.35, 0.5),
        "detail" => ("#6f7177", 0.3, 0.5),
        "data" => ("#8fd3ff", 0.0, 0.4),
        "ornament" => ("#a597b3", 0.0, 0.6),
        "ground" => ("#3b3640", 0.0, 0.9),
        "artwork" => ("#ebe7df", 0.0, 0.6),
        _ => ("#c9c6c1", 0.0, 0.55),
    }
}

const PALAVRAS_VIDRO: [&str; 13] = ["glass", "glazing", "window", "windscreen", "windshield", "visor", "canopy", "vidro", "janela", "para-brisa", "parabrisa", "vitrine", "vidraca"];
const NAO_VIDRO: [&str; 22] = [
    "frame", "surround", "seal", "rim", "trim", "bezel", "pillar", "post", "wiper", "rubber", "gasket", "rail", "sill", "handle", "hinge", "bracket", "moldura",
    "batente", "caixilho", "puxador", "dobradica", "peitoril",
];

/// A peça se chama como vidro (para-brisa, janela), e não como o que segura o vidro (moldura da janela).
pub fn nome_de_vidro(id: &str) -> bool {
    let b = id.to_lowercase();
    PALAVRAS_VIDRO.iter().any(|w| b.contains(w)) && !NAO_VIDRO.iter().any(|w| b.contains(w))
}

fn acabamento_pelo_nome(id: &str) -> Option<&'static str> {
    let b = id.to_lowercase();
    if ["tyre", "tire", "tread", "rubber", "gasket", "pneu", "borracha"].iter().any(|w| b.contains(w)) {
        Some("rubber")
    } else if ["chrome", "cromad"].iter().any(|w| b.contains(w)) {
        Some("chrome")
    } else {
        None
    }
}

/// Uma regra do mapa de acabamentos: a primeira cujo padrão casa com o id da peça vale.
#[derive(Clone, Debug)]
pub struct Regra {
    padroes: Vec<String>,
    nome: Option<String>,
    cor: Option<String>,
    acabamento: Option<String>,
    metal: Option<f32>,
    aspereza: Option<f32>,
    emissiva: Option<String>,
}

fn casa(padrao: &str, id: &str) -> bool {
    // '*' qualquer coisa, '?' um caractere
    fn rec(p: &[char], s: &[char]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some('*'), _) => rec(&p[1..], s) || (!s.is_empty() && rec(p, &s[1..])),
            (Some('?'), Some(_)) => rec(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a == b => rec(&p[1..], &s[1..]),
            _ => false,
        }
    }
    let (p, s): (Vec<char>, Vec<char>) = (padrao.chars().collect(), id.chars().collect());
    rec(&p, &s)
}

pub fn ler_regras(v: &Value) -> Vec<Regra> {
    let lista = v.get("materials").unwrap_or(v);
    lista
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let padroes = match r.get("parts")? {
                        Value::String(s) => vec![s.clone()],
                        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                        _ => return None,
                    };
                    Some(Regra {
                        padroes,
                        nome: r.get("name").and_then(|x| x.as_str()).map(String::from),
                        cor: r.get("color").and_then(|x| x.as_str()).map(String::from),
                        acabamento: r.get("finish").and_then(|x| x.as_str()).map(String::from),
                        metal: r.get("metallic").and_then(|x| x.as_f64()).map(|f| f as f32),
                        aspereza: r.get("roughness").and_then(|x| x.as_f64()).map(|f| f as f32),
                        emissiva: r.get("emissive").and_then(|x| x.as_str()).map(String::from),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// O material de uma peça: o `look` dela, o mapa de acabamentos, o nome (pneu, cromado, vidro) e, sem nada disso,
/// a cor neutra do papel.
fn material_da_peca(p: &Value, regras: &[Regra]) -> Material {
    let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let papel = p.get("role").and_then(|v| v.as_str()).unwrap_or("mass");
    let look = p.get("look").cloned().unwrap_or(json!({}));
    let regra = regras.iter().find(|r| r.padroes.iter().any(|pd| casa(pd, id)));
    let (cor_papel, metal_papel, asp_papel) = cor_do_papel(papel);
    let acab: Option<String> = look
        .get("finish")
        .and_then(|v| v.as_str())
        .map(String::from)
        .or_else(|| regra.and_then(|r| r.acabamento.clone()))
        .or_else(|| (nome_de_vidro(id)).then(|| "glass".to_string()))
        .or_else(|| acabamento_pelo_nome(id).map(String::from))
        .or_else(|| (look.get("glow").and_then(|v| v.as_f64()).unwrap_or(0.0) >= 0.5).then(|| "light".to_string()));
    let cor_texto: String = look
        .get("color")
        .and_then(|v| v.as_str())
        .map(String::from)
        .or_else(|| regra.and_then(|r| r.cor.clone()))
        .unwrap_or_else(|| match acab.as_deref() {
            Some("rubber") => "#1c1c1e".into(),
            Some("chrome") => "#d6d9de".into(),
            Some("glass") => "#cfe3ee".into(),
            _ => cor_papel.into(),
        });
    let (mut metal, mut asp, mut brilho) = match &acab {
        Some(a) => acabamento(a),
        None => (metal_papel, asp_papel, 0.0),
    };
    if let Some(r) = regra {
        metal = r.metal.unwrap_or(metal);
        asp = r.aspereza.unwrap_or(asp);
        if r.emissiva.is_some() && brilho == 0.0 {
            brilho = 2.0;
        }
    }
    if let Some(m) = look.get("metallic").and_then(|v| v.as_f64()) {
        metal = m as f32;
    }
    if let Some(a) = look.get("roughness").and_then(|v| v.as_f64()) {
        asp = a as f32;
    }
    if let Some(g) = look.get("glow").and_then(|v| v.as_f64()) {
        if g >= 0.5 {
            brilho = brilho.max(1.0 + 4.0 * g as f32);
        }
    }
    Material {
        nome: regra.and_then(|r| r.nome.clone()).or_else(|| acab.clone()).unwrap_or_else(|| papel.to_string()),
        cor: hex(&cor_texto),
        metal,
        aspereza: asp,
        brilho,
        vidro: acab.as_deref() == Some("glass"),
    }
}

fn material_do_tom(tom: Tom) -> Material {
    match tom {
        Tom::Vidro => Material { nome: "vidro de janela".into(), cor: hex("#2b3742"), metal: 0.0, aspereza: 0.08, brilho: 0.0, vidro: false },
        _ => Material { nome: "vão".into(), cor: hex("#141414"), metal: 0.0, aspereza: 0.95, brilho: 0.0, vidro: false },
    }
}

// ---------------------------------------------------------------- montar

type Mat3 = [[f64; 3]; 3];

#[derive(Clone, Copy)]
struct Afim {
    m: Mat3,
    t: P,
}

impl Afim {
    fn ident() -> Self {
        Afim { m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] }
    }
    fn aplicar(&self, p: P) -> P {
        let m = &self.m;
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + self.t[0],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + self.t[1],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + self.t[2],
        ]
    }
    /// self depois de b: x -> self(b(x)).
    fn depois_de(&self, b: &Afim) -> Afim {
        let mut m = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] = (0..3).map(|k| self.m[i][k] * b.m[k][j]).sum();
            }
        }
        Afim { m, t: self.aplicar(b.t) }
    }
    fn determinante(&self) -> f64 {
        let m = &self.m;
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }
}

/// Giro em graus: X, depois Y, depois Z, em volta da origem da peça.
fn giro(g: P) -> Mat3 {
    let (rx, ry, rz) = (g[0].to_radians(), g[1].to_radians(), g[2].to_radians());
    let (cx, sx, cy, sy, cz, sz) = (rx.cos(), rx.sin(), ry.cos(), ry.sin(), rz.cos(), rz.sin());
    [[cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx], [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx], [-sy, cy * sx, cy * cx]]
}

fn giro_no_eixo(eixo: P, graus: f64) -> Mat3 {
    let a = graus.to_radians();
    let [x, y, z] = formas::norm(eixo);
    let (c, s, t) = (a.cos(), a.sin(), 1.0 - a.cos());
    [[t * x * x + c, t * x * y - s * z, t * x * z + s * y], [t * x * y + s * z, t * y * y + c, t * y * z - s * x], [t * x * z - s * y, t * y * z + s * x, t * z * z + c]]
}

fn vet3(v: Option<&Value>, padrao: P) -> P {
    v.and_then(|x| x.as_array()).filter(|a| a.len() == 3).map(|a| [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0)]).unwrap_or(padrao)
}

fn pontos2(v: Option<&Value>) -> Vec<[f64; 2]> {
    v.and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|q| Some([q.get(0)?.as_f64()?, q.get(1)?.as_f64()?])).collect()).unwrap_or_default()
}

fn pontos3(v: Option<&Value>) -> Vec<P> {
    v.and_then(|x| x.as_array()).map(|a| a.iter().map(|q| vet3(Some(q), [0.0; 3])).collect()).unwrap_or_default()
}

/// Uma cópia de uma peça (repetir, espelhar): do espaço da forma para o do objeto (`total`), só o repetir e o
/// espelhar (`levar`: leva o pivô e o eixo do movimento da primeira cópia para esta) e o atraso do movimento (`fase`).
struct Copia {
    total: Afim,
    levar: Afim,
    fase: f64,
}

/// Cada cópia de uma peça (repetir, espelhar), como transformação do espaço da forma para o do objeto.
fn copias(p: &Value) -> Vec<Copia> {
    let esc = match p.get("scale") {
        Some(Value::Array(_)) => vet3(p.get("scale"), [1.0; 3]),
        Some(v) => [v.as_f64().unwrap_or(1.0); 3],
        None => [1.0; 3],
    };
    let r = giro(vet3(p.get("rotate"), [0.0; 3]));
    let at = vet3(p.get("at"), [0.0; 3]);
    let mut m = r;
    for row in &mut m {
        for (k, v) in row.iter_mut().enumerate() {
            *v *= esc[k];
        }
    }
    let base = Afim { m, t: at };
    let mut passos: Vec<(Afim, f64)> = vec![(Afim::ident(), 0.0)];
    if let Some(rep) = p.get("repeat") {
        let n = rep.get("count").and_then(|v| v.as_u64()).unwrap_or(1).max(1) as usize;
        let dfase = rep.get("phase_step").and_then(|v| v.as_f64()).unwrap_or(0.0);
        passos.clear();
        if let Some(st) = rep.get("step") {
            let (dr, da) = (vet3(st.get("rotate"), [0.0; 3]), vet3(st.get("at"), [0.0; 3]));
            for i in 0..n {
                let k = i as f64;
                let ri = giro([dr[0] * k, dr[1] * k, dr[2] * k]);
                // gira em volta do `at` da própria cópia e anda
                let ida = Afim { m: Afim::ident().m, t: [-at[0], -at[1], -at[2]] };
                let volta = Afim { m: ri, t: [at[0] + da[0] * k, at[1] + da[1] * k, at[2] + da[2] * k] };
                passos.push((volta.depois_de(&ida), dfase * k));
            }
        } else if let Some(ra) = rep.get("radial") {
            let eixo = match ra.get("axis").and_then(|v| v.as_str()).unwrap_or("y") {
                "x" => [1.0, 0.0, 0.0],
                "z" => [0.0, 0.0, 1.0],
                _ => [0.0, 1.0, 0.0],
            };
            let centro = vet3(ra.get("center"), [0.0; 3]);
            let span = ra.get("span").and_then(|v| v.as_f64()).unwrap_or(360.0);
            let div = if span >= 360.0 { n } else { (n - 1).max(1) } as f64;
            for i in 0..n {
                let ri = giro_no_eixo(eixo, span * i as f64 / div);
                let ida = Afim { m: Afim::ident().m, t: [-centro[0], -centro[1], -centro[2]] };
                let volta = Afim { m: ri, t: centro };
                passos.push((volta.depois_de(&ida), dfase * i as f64));
            }
        }
    }
    let mut out: Vec<Copia> = passos.iter().map(|(s, f)| Copia { total: s.depois_de(&base), levar: s.clone(), fase: *f }).collect();
    if let Some(eixo) = p.get("mirror").and_then(|v| v.as_str()) {
        let k = "xyz".find(eixo).unwrap_or(0);
        let mut f = Afim::ident();
        f.m[k][k] = -1.0;
        let espelhadas: Vec<Copia> = out.iter().map(|c| Copia { total: f.depois_de(&c.total), levar: f.depois_de(&c.levar), fase: c.fase + 0.5 }).collect();
        out.extend(espelhadas);
    }
    out
}

fn num(f: &Value, k: &str, padrao: f64) -> f64 {
    f.get(k).and_then(|v| v.as_f64()).unwrap_or(padrao)
}
fn inteiro(f: &Value, k: &str, padrao: usize) -> usize {
    f.get(k).and_then(|v| v.as_f64()).map(|x| x.max(0.0) as usize).unwrap_or(padrao)
}
fn texto<'a>(f: &'a Value, k: &str, padrao: &'a str) -> &'a str {
    f.get(k).and_then(|v| v.as_str()).unwrap_or(padrao)
}

/// A malha de uma forma no espaço dela (a receita já conferida).
pub fn malha_da_forma(f: &Value, semente: f64) -> Malha {
    let tam2 = |k: &str| {
        let v = pontos2(Some(&json!([f.get(k).cloned().unwrap_or(json!([1, 1]))])));
        v.first().copied().unwrap_or([1.0, 1.0])
    };
    match texto(f, "type", "") {
        "box" => {
            let tam = vet3(f.get("size"), [1.0; 3]);
            let mut m = formas::caixa(tam);
            if texto(f, "anchor", "center") == "base" {
                m.deslocar([0.0, tam[1] / 2.0, 0.0]);
            }
            m
        }
        "cylinder" => {
            let r = num(f, "radius", 0.5);
            formas::tronco(r, r, num(f, "height", 1.0), inteiro(f, "segments", 32), f.get("caps").and_then(|v| v.as_bool()).unwrap_or(true))
        }
        "cone" => formas::tronco(num(f, "radius_bottom", 0.5), num(f, "radius_top", 0.0), num(f, "height", 1.0), inteiro(f, "segments", 32), f.get("caps").and_then(|v| v.as_bool()).unwrap_or(true)),
        "sphere" => {
            let raios = if f.get("radii").is_some() { vet3(f.get("radii"), [0.5; 3]) } else { [num(f, "radius", 0.5); 3] };
            let mut m = formas::elipsoide(raios, inteiro(f, "lat", 8), inteiro(f, "segments", 32));
            if texto(f, "anchor", "center") == "base" {
                m.deslocar([0.0, raios[1], 0.0]);
            }
            m
        }
        "torus" => formas::rosca(num(f, "major", 1.0), num(f, "minor", 0.2), inteiro(f, "segments", 32), inteiro(f, "sides", 10)),
        "lathe" => formas::torno(&pontos2(f.get("profile")), inteiro(f, "segments", 32)),
        "extrude" => formas::extrusao(&pontos2(f.get("profile")), num(f, "height", 1.0), texto(f, "axis", "y"), true),
        "tube" => {
            let raios: Vec<f64> = match f.get("radius") {
                Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_f64()).collect(),
                v => vec![v.and_then(|x| x.as_f64()).unwrap_or(0.05)],
            };
            let lados = inteiro(f, "sides", 8);
            let lados = if lados >= 8 { lados * 2 } else { lados };
            formas::tubo(&pontos3(f.get("path")), &raios, lados, f.get("smooth").and_then(|v| v.as_bool()).unwrap_or(true), inteiro(f, "samples", 8), f.get("caps").and_then(|v| v.as_bool()).unwrap_or(false))
        }
        "curve" => formas::curva(&pontos3(f.get("points")), f.get("smooth").and_then(|v| v.as_bool()).unwrap_or(false), f.get("closed").and_then(|v| v.as_bool()).unwrap_or(false)),
        "paths" => Malha { fios: f.get("paths").and_then(|v| v.as_array()).map(|a| a.iter().map(|l| pontos3(Some(l))).collect()).unwrap_or_default(), ..Default::default() },
        "plane" => {
            let [w, h] = tam2("size");
            formas::plano(w, h)
        }
        "grid" => {
            let [w, d] = tam2("size");
            formas::grade(w, d, inteiro(f, "divisions", 4).max(1))
        }
        "terrain" => {
            let [w, d] = tam2("size");
            let hs: Vec<Vec<f64>> = f.get("heights").and_then(|v| v.as_array()).map(|a| a.iter().map(|r| r.as_array().map(|r| r.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default()).collect()).unwrap_or_default();
            formas::terreno(w, d, &hs, f.get("skirt").and_then(|v| v.as_bool()).unwrap_or(true))
        }
        "globe" => {
            let cs: Vec<Vec<[f64; 2]>> = f.get("paths").and_then(|v| v.as_array()).map(|a| a.iter().map(|l| pontos2(Some(l))).collect()).unwrap_or_default();
            formas::globo(num(f, "radius", 1.0), &cs, f.get("faces").and_then(|v| v.as_bool()).unwrap_or(true))
        }
        "loft" => {
            let secs: Vec<Vec<f64>> = f.get("sections").and_then(|v| v.as_array()).map(|a| a.iter().map(|s| s.as_array().map(|s| s.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default()).collect()).unwrap_or_default();
            formas::loft(&secs, num(f, "round", 0.35))
        }
        "tower" => {
            let jan = f.get("windows").and_then(|v| v.as_array()).filter(|a| a.len() == 2).map(|a| [a[0].as_f64().unwrap_or(1.0) as usize, a[1].as_f64().unwrap_or(1.0) as usize]);
            formas::torre(
                num(f, "radius", 1.0),
                num(f, "height", 5.0),
                inteiro(f, "sides", 0),
                texto(f, "roof", "cone"),
                f.get("roof_height").and_then(|v| v.as_f64()),
                num(f, "taper", 1.0),
                num(f, "eave", 0.0),
                jan,
                inteiro(f, "segments", 32),
                texto(f, "profile", "straight") == "parabolic",
            )
        }
        "roof" => {
            let [w, d] = tam2("size");
            formas::telhado(w, d, num(f, "height", 1.0), texto(f, "style", "gable"), texto(f, "ridge", "x"), num(f, "overhang", 0.0))
        }
        "dormer" => formas::agua_furtada(num(f, "width", 1.0), num(f, "height", 1.0), num(f, "depth", 1.0), f.get("roof_height").and_then(|v| v.as_f64())),
        "facade" => {
            let [w, h] = tam2("size");
            let ab = f.get("opening").map(|_| tam2("opening"));
            formas::fachada(w, h, inteiro(f, "rows", 1), inteiro(f, "cols", 4), ab, texto(f, "arch", "round"), texto(f, "kind", "windows") == "arcade")
        }
        "battlements" => {
            let cam = f.get("path").map(|_| pontos2(f.get("path")));
            formas::ameias(num(f, "height", 0.8), num(f, "merlon", 0.6), num(f, "gap", 0.4), num(f, "thickness", 0.4), f.get("radius").and_then(|v| v.as_f64()), cam.as_deref())
        }
        "buttress" => formas::contraforte(num(f, "width", 0.6), num(f, "depth", 1.0), num(f, "height", 4.0), inteiro(f, "steps", 2)),
        "shell" => formas::casca(num(f, "span", 4.0), num(f, "height", 4.0), num(f, "reach", 3.0), num(f, "bulge", 0.25), inteiro(f, "ribs", 12), inteiro(f, "rows", 8)),
        "points" => formas::espalhar(inteiro(f, "count", 10), f.get("region").unwrap_or(&Value::Null), semente),
        "marker" => Malha { pontos: vec![[0.0; 3]], ..Default::default() },
        _ => Malha::default(),
    }
}

/// Uma peça montada: os triângulos de todas as cópias, já no espaço do objeto, separados por material.
pub struct Corpo {
    pub id: String,
    pub rotulo: String,
    pub papel: String,
    pub partes: Vec<(Material, Vec<[[f32; 3]; 3]>)>,
    /// As articulações que mexem nesta peça (índices em `Montado::articulacoes`, na ordem): a primeira é a de fora,
    /// as seguintes andam em cima dela (uma gaveta dentro de uma tampa que já abriu).
    pub junta: Vec<usize>,
    /// O movimento que não para desta cópia (cada cópia que se mexe é um corpo só dela).
    pub movimento: Option<Movimento>,
}

/// Movimento de uma vez só: `hinge` e `turn` giram `quanto` graus em volta de `eixo` passando por `pivo`;
/// `slide` e `lift` andam `quanto` metros no `eixo`.
#[derive(Clone, Debug)]
pub struct Articulacao {
    pub id: String,
    pub tipo: String,
    pub eixo: P,
    pub pivo: Option<P>,
    pub quanto: f64,
    pub ordem: i64,
}

/// Movimento que não para, já no espaço do objeto: `spin` gira `rpm` voltas por minuto, `swing` balança `graus`,
/// `bob` sobe e desce `distancia`; `periodo` em segundos e `fase` de 0 a 1 (o atraso desta cópia).
#[derive(Clone, Debug)]
pub struct Movimento {
    pub tipo: String,
    pub eixo: P,
    pub pivo: P,
    pub rpm: f64,
    pub graus: f64,
    pub distancia: f64,
    pub periodo: f64,
    pub fase: f64,
}

pub struct Montado {
    pub id: String,
    pub titulo: String,
    pub corpos: Vec<Corpo>,
    pub pecas: usize,
    pub articulacoes: Vec<Articulacao>,
    pub triangulos: usize,
    pub menor: [f32; 3],
    pub maior: [f32; 3],
    pub avisos: Vec<String>,
}

fn semente_da_peca(semente: i64, id: &str) -> f64 {
    let mut h: u32 = 0x811c_9dc5 ^ semente as u32;
    for b in id.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    (h % 100_000) as f64 / 7.0
}

/// Monta a receita (já conferida). `regras`: o mapa de acabamentos de fora (o arquivo `.materials.json` ao lado).
pub fn montar(r: &Value, regras_de_fora: &[Regra]) -> Result<Montado, Vec<Problema>> {
    let problemas = conferir(r);
    if !problemas.is_empty() {
        return Err(problemas);
    }
    let mut regras = r.get("materials").map(ler_regras).unwrap_or_default();
    regras.extend_from_slice(regras_de_fora);
    let semente = r.get("seed").and_then(|v| v.as_i64()).unwrap_or(7);
    let mut avisos = vec![];
    let mut corpos = vec![];
    let mut total = 0usize;
    let (mut menor, mut maior) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut sem_pontos = 0;
    let mut piscando = 0;
    let mut pecas = 0usize;
    // articulações em ordem (order, depois a posição na lista); a cadeia de cada peça segue essa ordem
    let mut brutas: Vec<(usize, &Value)> = r.get("articulations").and_then(|v| v.as_array()).map(|a| a.iter().enumerate().collect()).unwrap_or_default();
    brutas.sort_by_key(|(i, a)| (a.get("order").and_then(|v| v.as_i64()).unwrap_or(0), *i));
    let articulacoes: Vec<Articulacao> = brutas
        .iter()
        .map(|(_, a)| {
            let tipo = texto(a, "type", "hinge").to_string();
            Articulacao {
                id: texto(a, "id", "junta").to_string(),
                eixo: formas::norm(vet3(a.get("axis"), [0.0, 1.0, 0.0])),
                pivo: if matches!(tipo.as_str(), "hinge" | "turn") { Some(vet3(a.get("pivot"), [0.0; 3])) } else { None },
                quanto: num(a, "amount", 0.0),
                ordem: a.get("order").and_then(|v| v.as_i64()).unwrap_or(0),
                tipo,
            }
        })
        .collect();
    let mut articulacoes_da_peca: HashMap<&str, Vec<usize>> = HashMap::new();
    for (ai, (_, a)) in brutas.iter().enumerate() {
        for pid in a.get("parts").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str()) {
            articulacoes_da_peca.entry(pid).or_default().push(ai);
        }
    }
    for p in r["parts"].as_array().into_iter().flatten() {
        let id = p["id"].as_str().unwrap_or("peca").to_string();
        let mut malha = malha_da_forma(&p["shape"], semente_da_peca(semente, &id));
        if !malha.pontos.is_empty() {
            sem_pontos += 1;
        }
        // linhas soltas viram tubos finos (da grossura do traço)
        if !malha.fios.is_empty() {
            let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
            for q in malha.fios.iter().flatten() {
                for k in 0..3 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
            let diag = formas::dot(formas::sub(hi, lo), formas::sub(hi, lo)).sqrt();
            let peso = p.get("look").and_then(|l| l.get("weight")).and_then(|v| v.as_f64()).unwrap_or(1.0);
            let raio = (diag * 0.004).clamp(0.004, 0.05) * peso;
            for fio in std::mem::take(&mut malha.fios) {
                malha.juntar(formas::fio_em_tubo(&fio, raio));
            }
        }
        if malha.tris.is_empty() {
            continue;
        }
        let mat = material_da_peca(p, &regras);
        let junta: Vec<usize> = articulacoes_da_peca.get(id.as_str()).cloned().unwrap_or_default();
        let mo = p.get("motion");
        let tipo_mo = mo.and_then(|m| m.get("type")).and_then(|v| v.as_str()).unwrap_or("");
        let parado = tipo_mo == "spin" && mo.and_then(|m| m.get("rpm")).and_then(|v| v.as_f64()).unwrap_or(0.0) == 0.0;
        if tipo_mo == "pulse" {
            piscando += 1;
        }
        let mexe = mo.is_some() && tipo_mo != "pulse" && !parado;
        let lista = copias(p);
        let n_copias = lista.len();
        // sem movimento, todas as cópias são um corpo só; com movimento, cada cópia é um corpo (tem o próprio pivô)
        let mut grupos: Vec<(usize, Option<Movimento>, Vec<&Copia>)> = vec![];
        if mexe {
            let mo = mo.unwrap_or(&Value::Null);
            let at = vet3(p.get("at"), [0.0; 3]);
            let p0 = vet3(mo.get("pivot"), at);
            let d = vet3(mo.get("axis"), [0.0, 1.0, 0.0]);
            for (i, c) in lista.iter().enumerate() {
                let pivo = c.levar.aplicar(p0);
                let ponta = c.levar.aplicar([p0[0] + d[0], p0[1] + d[1], p0[2] + d[2]]);
                let mut eixo = formas::norm(formas::sub(ponta, pivo));
                // um eixo de giro é um pseudovetor: o espelho vira ele do avesso
                if c.levar.determinante() < 0.0 && matches!(tipo_mo, "spin" | "swing") {
                    eixo = [-eixo[0], -eixo[1], -eixo[2]];
                }
                let m = Movimento {
                    tipo: tipo_mo.to_string(),
                    eixo,
                    pivo,
                    rpm: num(mo, "rpm", 0.0),
                    graus: num(mo, "degrees", 0.0),
                    distancia: num(mo, "distance", 0.0),
                    periodo: num(mo, "period", 1.0),
                    fase: (num(mo, "phase", 0.0) + c.fase).rem_euclid(1.0),
                };
                grupos.push((i, Some(m), vec![c]));
            }
        } else {
            grupos.push((0, None, lista.iter().collect()));
        }
        for (gi, movimento, cs) in grupos {
            let mut por_tom: Vec<(Tom, Vec<[[f32; 3]; 3]>)> = vec![];
            for c in cs {
                let c = &c.total;
                let vira = c.determinante() < 0.0;
                for t in &malha.tris {
                    let mut q = t.p.map(|x| c.aplicar(x));
                    if vira {
                        q.swap(1, 2);
                    }
                    let q = q.map(|x| [x[0] as f32, x[1] as f32, x[2] as f32]);
                    for v in &q {
                        for k in 0..3 {
                            menor[k] = menor[k].min(v[k]);
                            maior[k] = maior[k].max(v[k]);
                        }
                    }
                    match por_tom.iter_mut().find(|(tm, _)| *tm == t.tom) {
                        Some((_, v)) => v.push(q),
                        None => por_tom.push((t.tom, vec![q])),
                    }
                    total += 1;
                }
            }
            if total > MAX_TRIANGULOS {
                return Err(vec![Problema {
                    onde: format!("peça '{id}'"),
                    msg: format!("passou de {MAX_TRIANGULOS} triângulos"),
                    dica: Some("diminua segments, sides, repeat ou as seções finas".into()),
                }]);
            }
            let partes = por_tom.into_iter().map(|(tom, tris)| (if tom == Tom::Base { mat.clone() } else { material_do_tom(tom) }, tris)).collect();
            let nome = if movimento.is_some() && n_copias > 1 { format!("{id}.{}", gi + 1) } else { id.clone() };
            corpos.push(Corpo {
                id: nome,
                rotulo: p.get("label").and_then(|v| v.as_str()).unwrap_or(&id).to_string(),
                papel: p.get("role").and_then(|v| v.as_str()).unwrap_or("mass").to_string(),
                partes,
                junta: junta.clone(),
                movimento,
            });
        }
        pecas += 1;
    }
    if sem_pontos > 0 {
        avisos.push(format!("{sem_pontos} peça(s) de pontinhos (poeira, faíscas) não entram no modelo sólido"));
    }
    if piscando > 0 {
        avisos.push(format!("{piscando} peça(s) com pulse (piscar): o brilho fica parado por enquanto"));
    }
    if corpos.is_empty() {
        return Err(vec![Problema { onde: "receita.parts".into(), msg: "nenhuma peça tem superfície".into(), dica: Some("use formas com volume: box, cylinder, lathe, extrude, loft...".into()) }]);
    }
    Ok(Montado {
        id: r.get("id").and_then(|v| v.as_str()).unwrap_or("objeto").to_string(),
        titulo: r.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        corpos,
        pecas,
        articulacoes,
        triangulos: total,
        menor,
        maior,
        avisos,
    })
}

// ---------------------------------------------------------------- GLB

fn normais_suaves(tris: &[[[f32; 3]; 3]], dobra_graus: f32) -> Vec<[f32; 3]> {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let unit = |a: [f32; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        if l > 1e-12 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0; 3] }
    };
    let faces: Vec<[f32; 3]> = tris.iter().map(|[a, b, c]| unit(cross(sub(*b, *a), sub(*c, *a)))).collect();
    let chave = |p: [f32; 3]| [(p[0] * 1e5).round() as i64, (p[1] * 1e5).round() as i64, (p[2] * 1e5).round() as i64];
    let mut em_volta: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (fi, t) in tris.iter().enumerate() {
        for p in t {
            let e = em_volta.entry(chave(*p)).or_default();
            if e.last() != Some(&fi) {
                e.push(fi);
            }
        }
    }
    let lim = dobra_graus.to_radians().cos();
    let mut out = Vec::with_capacity(tris.len() * 3);
    for (fi, t) in tris.iter().enumerate() {
        let f = faces[fi];
        if f == [0.0; 3] {
            out.extend([[0.0, 1.0, 0.0]; 3]);
            continue;
        }
        for p in t {
            let mut acc = [0.0f32; 3];
            for &gi in &em_volta[&chave(*p)] {
                let g = faces[gi];
                if f[0] * g[0] + f[1] * g[1] + f[2] * g[2] >= lim {
                    acc = [acc[0] + g[0], acc[1] + g[1], acc[2] + g[2]];
                }
            }
            let n = unit(acc);
            out.push(if n == [0.0; 3] { f } else { n });
        }
    }
    out
}

/// Coordenadas de textura por projeção de caixa, em metros: cada triângulo projetado no eixo para onde mais aponta.
fn uvs_de_caixa(tris: &[[[f32; 3]; 3]]) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(tris.len() * 3);
    for [a, b, c] in tris {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let eixo = (0..3).max_by(|&i, &j| n[i].abs().partial_cmp(&n[j].abs()).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(1);
        let (i, j) = match eixo {
            0 => (2, 1),
            1 => (0, 2),
            _ => (0, 1),
        };
        for p in [a, b, c] {
            out.push([p[i], p[j]]);
        }
    }
    out
}

fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn quaternio(eixo: P, graus: f64) -> [f32; 4] {
    let [x, y, z] = formas::norm(eixo);
    let h = graus.to_radians() / 2.0;
    let s = h.sin();
    [(x * s) as f32, (y * s) as f32, (z * s) as f32, h.cos() as f32]
}

fn suave(u: f64) -> f64 {
    u * u * (3.0 - 2.0 * u)
}

/// Os nomes das animações que o modelo vai ter: `open` (todas as articulações, um grupo de `order` por vez),
/// `open:<id>` (uma só, quando há mais de uma) e `idle` (os movimentos que não param, em laço).
pub fn nomes_das_animacoes(m: &Montado) -> Vec<String> {
    let mut v = vec![];
    if !m.articulacoes.is_empty() {
        v.push("open".to_string());
        if m.articulacoes.len() > 1 {
            v.extend(m.articulacoes.iter().map(|a| format!("open:{}", a.id)));
        }
    }
    if m.corpos.iter().any(|c| c.movimento.is_some()) {
        v.push("idle".to_string());
    }
    v
}

/// As animações do GLB, do mesmo jeito que o Construct exporta: as articulações abrem com aceleração suave em
/// 1,5 s por grupo; os movimentos que não param fazem um laço que fecha certinho quando os períodos permitem.
fn animacoes_glb(m: &Montado, nos_art: &[Vec<(usize, P)>], nos_mov: &[(usize, P, Movimento)], bin: &mut Vec<u8>, vistas: &mut Vec<Value>, acessores: &mut Vec<Value>) -> Vec<Value> {
    let mut canal = |amostras: &mut Vec<Value>, canais: &mut Vec<Value>, no: usize, caminho: &str, tempos: &[f32], valores: Vec<f32>, largura: usize| {
        let junta_dados = |dados: Vec<f32>, bin: &mut Vec<u8>, vistas: &mut Vec<Value>| -> usize {
            while bin.len() % 4 != 0 {
                bin.push(0);
            }
            let bytes: Vec<u8> = dados.iter().flat_map(|f| f.to_le_bytes()).collect();
            vistas.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
            bin.extend_from_slice(&bytes);
            vistas.len() - 1
        };
        let vt = junta_dados(tempos.to_vec(), bin, vistas);
        let lo = tempos.iter().cloned().fold(f32::MAX, f32::min);
        let hi = tempos.iter().cloned().fold(f32::MIN, f32::max);
        acessores.push(json!({"bufferView": vt, "componentType": 5126, "count": tempos.len(), "type": "SCALAR", "min": [lo], "max": [hi]}));
        let entrada = acessores.len() - 1;
        let n = valores.len() / largura;
        let vv = junta_dados(valores, bin, vistas);
        acessores.push(json!({"bufferView": vv, "componentType": 5126, "count": n, "type": if largura == 4 { "VEC4" } else { "VEC3" }}));
        amostras.push(json!({"input": entrada, "output": acessores.len() - 1, "interpolation": "LINEAR"}));
        canais.push(json!({"sampler": amostras.len() - 1, "target": {"node": no, "path": caminho}}));
    };
    let valor = |a: &Articulacao, base: P, u: f64| -> (&'static str, Vec<f32>, usize) {
        if matches!(a.tipo.as_str(), "hinge" | "turn") {
            ("rotation", quaternio(a.eixo, a.quanto * u).to_vec(), 4)
        } else {
            ("translation", (0..3).map(|k| (base[k] + a.eixo[k] * a.quanto * u) as f32).collect(), 3)
        }
    };
    let mut out = vec![];
    let mut clipe_de_abrir = |nome: String, plano: &[(usize, f64)], total: f64, out: &mut Vec<Value>| {
        let (mut amostras, mut canais) = (vec![], vec![]);
        for &(ai, t0) in plano {
            let a = &m.articulacoes[ai];
            let n = if matches!(a.tipo.as_str(), "hinge" | "turn") { 5.max((a.quanto.abs() / 15.0) as usize + 2) } else { 5 };
            let mut chaves: Vec<(f64, f64)> = (0..n).map(|i| (t0 + SEGUNDOS_GRUPO * i as f64 / (n - 1) as f64, suave(i as f64 / (n - 1) as f64))).collect();
            if t0 > 0.0 {
                chaves.insert(0, (0.0, 0.0));
            }
            if chaves.last().map(|c| c.0).unwrap_or(0.0) < total - 1e-9 {
                chaves.push((total, 1.0));
            }
            let tempos: Vec<f32> = chaves.iter().map(|c| c.0 as f32).collect();
            for &(no, base) in &nos_art[ai] {
                let caminho = valor(a, base, 0.0).0;
                let largura = valor(a, base, 0.0).2;
                let vals: Vec<f32> = chaves.iter().flat_map(|&(_, u)| valor(a, base, u).1).collect();
                canal(&mut amostras, &mut canais, no, caminho, &tempos, vals, largura);
            }
        }
        if !canais.is_empty() {
            out.push(json!({"name": nome, "samplers": amostras, "channels": canais}));
        }
    };
    if !m.articulacoes.is_empty() {
        let mut ordens: Vec<i64> = m.articulacoes.iter().map(|a| a.ordem).collect();
        ordens.sort();
        ordens.dedup();
        let total = SEGUNDOS_GRUPO * ordens.len() as f64;
        let plano: Vec<(usize, f64)> = m.articulacoes.iter().enumerate().map(|(i, a)| (i, SEGUNDOS_GRUPO * ordens.iter().position(|o| *o == a.ordem).unwrap_or(0) as f64)).collect();
        clipe_de_abrir("open".into(), &plano, total, &mut out);
        if m.articulacoes.len() > 1 {
            for (i, a) in m.articulacoes.iter().enumerate() {
                clipe_de_abrir(format!("open:{}", a.id), &[(i, 0.0)], SEGUNDOS_GRUPO, &mut out);
            }
        }
    }
    if !nos_mov.is_empty() {
        let periodo = |mv: &Movimento| if mv.tipo == "spin" { 60.0 / mv.rpm.abs() } else { mv.periodo.max(0.2) };
        let mut mmc: u64 = 1;
        let mut maior: f64 = 0.0;
        for (_, _, mv) in nos_mov {
            let p = periodo(mv);
            maior = maior.max(p);
            let d = ((p * 10.0).round() as u64).max(1);
            let (mut a, mut b) = (mmc, d);
            while b != 0 {
                (a, b) = (b, a % b);
            }
            mmc = (mmc / a).saturating_mul(d);
        }
        let total = if mmc <= 1200 { mmc as f64 / 10.0 } else { maior };
        let (mut amostras, mut canais) = (vec![], vec![]);
        for (no, base, mv) in nos_mov {
            let p = periodo(mv);
            let n = (total / p * 12.0).ceil() as usize + 1;
            let tempos: Vec<f64> = (0..n).map(|k| total * k as f64 / (n - 1) as f64).collect();
            let t32: Vec<f32> = tempos.iter().map(|t| *t as f32).collect();
            let onda = |t: f64| (2.0 * std::f64::consts::PI * (t / mv.periodo.max(0.2) + mv.fase)).sin();
            match mv.tipo.as_str() {
                "spin" => {
                    let vals = tempos.iter().flat_map(|t| quaternio(mv.eixo, (mv.rpm * 2.0 * std::f64::consts::PI / 60.0 * t + 2.0 * std::f64::consts::PI * mv.fase).to_degrees())).collect();
                    canal(&mut amostras, &mut canais, *no, "rotation", &t32, vals, 4);
                }
                "swing" => {
                    let vals = tempos.iter().flat_map(|t| quaternio(mv.eixo, mv.graus * onda(*t))).collect();
                    canal(&mut amostras, &mut canais, *no, "rotation", &t32, vals, 4);
                }
                _ => {
                    let e = formas::norm(mv.eixo);
                    let vals = tempos.iter().flat_map(|t| (0..3).map(|k| (base[k] + e[k] * mv.distancia * onda(*t)) as f32).collect::<Vec<_>>()).collect();
                    canal(&mut amostras, &mut canais, *no, "translation", &t32, vals, 3);
                }
            }
        }
        out.push(json!({"name": "idle", "samplers": amostras, "channels": canais}));
    }
    out
}

/// O modelo montado como GLB: um nó por peça (com o nome dela), triângulos com normais suaves (quinas acima de 40°
/// ficam marcadas), coordenadas de textura e um material por cor e acabamento.
pub fn para_glb(m: &Montado) -> Vec<u8> {
    let mut bin: Vec<u8> = vec![];
    let mut vistas: Vec<Value> = vec![];
    let mut acessores: Vec<Value> = vec![];
    let mut materiais: Vec<Value> = vec![];
    let mut indice_material: HashMap<String, usize> = HashMap::new();
    let mut malhas: Vec<Value> = vec![];
    let mut usa_brilho = false;
    let por_vista = |dados: Vec<u8>, bin: &mut Vec<u8>, vistas: &mut Vec<Value>| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        vistas.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": dados.len(), "target": 34962}));
        bin.extend_from_slice(&dados);
        vistas.len() - 1
    };
    // a raiz (nó 0) e, embaixo dela, para cada peça: os nós das articulações (cada um no pivô da sua), o do
    // movimento que não para e, por último, o da malha (de volta à origem do objeto)
    let mut nos: Vec<Value> = vec![json!({"name": m.id, "children": [], "extras": {"receita": m.id, "titulo": m.titulo}})];
    let mut nos_da_articulacao: Vec<Vec<(usize, P)>> = vec![vec![]; m.articulacoes.len()];
    let mut nos_do_movimento: Vec<(usize, P, Movimento)> = vec![];
    fn novo_no(nos: &mut Vec<Value>, pai: usize, no: Value) -> usize {
        nos.push(no);
        let i = nos.len() - 1;
        if let Some(f) = nos[pai].get_mut("children").and_then(|c| c.as_array_mut()) {
            f.push(json!(i));
        } else {
            nos[pai]["children"] = json!([i]);
        }
        i
    }
    for corpo in &m.corpos {
        let mut primitivas = vec![];
        for (mat, tris) in &corpo.partes {
            let k = mat.chave();
            let mi = match indice_material.get(&k) {
                Some(i) => *i,
                None => {
                    let cor = mat.cor.map(linear);
                    let alfa = if mat.vidro { 0.3 } else { 1.0 };
                    let mut j = json!({
                        "name": mat.nome,
                        "pbrMetallicRoughness": {"baseColorFactor": [cor[0], cor[1], cor[2], alfa], "metallicFactor": mat.metal, "roughnessFactor": mat.aspereza},
                        "doubleSided": true,
                    });
                    if mat.vidro {
                        j["alphaMode"] = json!("BLEND");
                    }
                    if mat.brilho > 0.0 {
                        j["emissiveFactor"] = json!(cor);
                        j["extensions"] = json!({"KHR_materials_emissive_strength": {"emissiveStrength": mat.brilho}});
                        usa_brilho = true;
                    }
                    materiais.push(j);
                    indice_material.insert(k, materiais.len() - 1);
                    materiais.len() - 1
                }
            };
            let pos: Vec<[f32; 3]> = tris.iter().flatten().copied().collect();
            let nor = normais_suaves(tris, 40.0);
            let uv = uvs_de_caixa(tris);
            let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in &pos {
                for k in 0..3 {
                    mn[k] = mn[k].min(p[k]);
                    mx[k] = mx[k].max(p[k]);
                }
            }
            let vp = por_vista(pos.iter().flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes())).collect(), &mut bin, &mut vistas);
            let vn = por_vista(nor.iter().flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes())).collect(), &mut bin, &mut vistas);
            let vu = por_vista(uv.iter().flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes())).collect(), &mut bin, &mut vistas);
            acessores.push(json!({"bufferView": vp, "componentType": 5126, "count": pos.len(), "type": "VEC3", "min": mn, "max": mx}));
            acessores.push(json!({"bufferView": vn, "componentType": 5126, "count": nor.len(), "type": "VEC3"}));
            acessores.push(json!({"bufferView": vu, "componentType": 5126, "count": uv.len(), "type": "VEC2"}));
            let a0 = acessores.len() - 3;
            primitivas.push(json!({"attributes": {"POSITION": a0, "NORMAL": a0 + 1, "TEXCOORD_0": a0 + 2}, "material": mi, "mode": 4}));
        }
        malhas.push(json!({"name": corpo.id, "primitives": primitivas}));
        let (mut pai, mut origem) = (0usize, [0.0f64; 3]);
        for &ai in &corpo.junta {
            let a = &m.articulacoes[ai];
            let piv = a.pivo.unwrap_or(origem);
            let base = formas::sub(piv, origem);
            pai = novo_no(&mut nos, pai, json!({"name": format!("{}:{}", corpo.id, a.id), "translation": base, "extras": {"articulacao": a.id}}));
            nos_da_articulacao[ai].push((pai, base));
            origem = piv;
        }
        if let Some(mv) = &corpo.movimento {
            let piv = if matches!(mv.tipo.as_str(), "spin" | "swing") { mv.pivo } else { origem };
            let base = formas::sub(piv, origem);
            pai = novo_no(&mut nos, pai, json!({"name": format!("{}:movimento", corpo.id), "translation": base, "extras": {"movimento": mv.tipo}}));
            nos_do_movimento.push((pai, base, mv.clone()));
            origem = piv;
        }
        let mut no = json!({"name": corpo.id, "mesh": malhas.len() - 1, "extras": {"rotulo": corpo.rotulo, "papel": corpo.papel}});
        if origem != [0.0; 3] {
            no["translation"] = json!([-origem[0], -origem[1], -origem[2]]);
        }
        novo_no(&mut nos, pai, no);
    }
    let animacoes = animacoes_glb(m, &nos_da_articulacao, &nos_do_movimento, &mut bin, &mut vistas, &mut acessores);
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let todos = nos;
    let mut doc = json!({
        "asset": {"version": "2.0", "generator": "Criador de Cena 3D (receita, formato construct-scene)"},
        "scene": 0, "scenes": [{"nodes": [0]}], "nodes": todos, "meshes": malhas, "materials": materiais,
        "accessors": acessores, "bufferViews": vistas, "buffers": [{"byteLength": bin.len()}],
    });
    if !animacoes.is_empty() {
        doc["animations"] = json!(animacoes);
    }
    if usa_brilho {
        doc["extensionsUsed"] = json!(["KHR_materials_emissive_strength"]);
    }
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
    glb
}

// ---------------------------------------------------------------- pastas e arquivos

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'ã' | 'â' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'õ' | 'ô' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let t = out.trim_matches('-');
    if t.is_empty() { "objeto".into() } else { t.chars().take(48).collect() }
}

fn base_meus(config: &Config) -> Result<PathBuf, String> {
    config.pastas_meus_modelos.first().map(PathBuf::from).ok_or_else(|| "falta a pasta dos seus modelos nas configurações".into())
}

/// Onde ficam as receitas (.json): uma por objeto.
pub fn pasta_receitas(config: &Config) -> Result<PathBuf, String> {
    Ok(base_meus(config)?.join("receitas"))
}

/// Onde caem os modelos montados (.glb): aparecem na aba "Meus" do catálogo.
pub fn pasta_construidos(config: &Config) -> Result<PathBuf, String> {
    Ok(base_meus(config)?.join("construidos"))
}

/// O mapa de acabamentos ao lado da receita, como o Construct guarda: `<nome>.materials.json` ou `materials.json`.
fn mapa_ao_lado(arquivo: &Path) -> Vec<Regra> {
    let nome = arquivo.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tronco = nome.trim_end_matches(".json").trim_end_matches(".params");
    for c in [format!("{tronco}.materials.json"), "scene.materials.json".into(), "materials.json".into()] {
        let p = arquivo.with_file_name(c);
        if p.is_file() && p != arquivo {
            if let Some(v) = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
                return ler_regras(&v);
            }
        }
    }
    vec![]
}

fn assinatura(r: &Value, regras_texto: &str) -> String {
    let texto = format!("{VERSAO_MONTAGEM}|{}|{regras_texto}", r);
    let mut h: u32 = 0x811c_9dc5;
    for b in texto.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

pub fn ler(arquivo: &Path) -> Result<Value, String> {
    let t = std::fs::read_to_string(arquivo).map_err(|e| format!("não consegui ler {}: {e}", arquivo.display()))?;
    serde_json::from_str(&t).map_err(|e| format!("{} não é um JSON válido: {e}", arquivo.display()))
}

/// Guarda a receita na pasta (com o id como nome) e devolve o arquivo.
pub fn guardar(config: &Config, r: &Value) -> Result<PathBuf, String> {
    let pasta = pasta_receitas(config)?;
    std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
    let id = r.get("id").and_then(|v| v.as_str()).map(slug).unwrap_or_else(|| slug(r.get("title").and_then(|v| v.as_str()).unwrap_or("objeto")));
    let arq = pasta.join(format!("{id}.json"));
    let texto = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
    std::fs::write(&arq, texto).map_err(|e| e.to_string())?;
    Ok(arq)
}

/// O resultado de construir: onde está o modelo e como ficou.
pub struct Construido {
    pub arquivo: PathBuf,
    pub modelo: String,
    pub id: String,
    pub titulo: String,
    pub triangulos: usize,
    pub tamanho: [f32; 3],
    pub pecas: usize,
    pub avisos: Vec<String>,
    pub novo: bool,
    /// As animações do modelo: `open`, `open:<id>`, `idle`.
    pub animacoes: Vec<String>,
}

impl Construido {
    pub fn json(&self) -> Value {
        let r = |x: f32| (x * 100.0).round() / 100.0;
        json!({
            "modelo": self.modelo, "arquivo": self.arquivo.display().to_string(), "titulo": self.titulo, "triangulos": self.triangulos,
            "tamanho_m": {"largura_x": r(self.tamanho[0]), "altura_y": r(self.tamanho[1]), "fundo_z": r(self.tamanho[2])},
            "pecas": self.pecas, "avisos": self.avisos, "refeito": self.novo, "animacoes": self.animacoes,
        })
    }
}

/// Confere e monta a receita e grava o GLB (se ainda não houver um igual). `origem`: o arquivo da receita, para
/// achar o mapa de acabamentos ao lado.
pub fn construir(config: &Config, r: &Value, origem: Option<&Path>) -> Result<Construido, Vec<Problema>> {
    let regras = origem.map(mapa_ao_lado).unwrap_or_default();
    let regras_texto = format!("{regras:?}");
    let montado = montar(r, &regras)?;
    let erro = |e: String| vec![Problema { onde: "arquivo".into(), msg: e, dica: None }];
    let pasta = pasta_construidos(config).map_err(erro)?;
    std::fs::create_dir_all(&pasta).map_err(|e| erro(e.to_string()))?;
    let stem = format!("{}--{}", slug(&montado.id), assinatura(r, &regras_texto));
    let arquivo = pasta.join(format!("{stem}.glb"));
    let novo = !arquivo.exists();
    if novo {
        std::fs::write(&arquivo, para_glb(&montado)).map_err(|e| erro(e.to_string()))?;
    }
    Ok(Construido {
        modelo: format!("meus/{stem}"),
        arquivo,
        id: montado.id.clone(),
        titulo: if montado.titulo.is_empty() { montado.id.clone() } else { montado.titulo.clone() },
        triangulos: montado.triangulos,
        tamanho: [montado.maior[0] - montado.menor[0], montado.maior[1] - montado.menor[1], montado.maior[2] - montado.menor[2]],
        pecas: montado.pecas,
        animacoes: nomes_das_animacoes(&montado),
        avisos: montado.avisos,
        novo,
    })
}

/// Uma receita da pasta, para listar.
pub struct InfoReceita {
    pub arquivo: PathBuf,
    pub id: String,
    pub titulo: String,
    pub pecas: usize,
}

pub fn listar(config: &Config) -> Vec<InfoReceita> {
    let Ok(pasta) = pasta_receitas(config) else { return vec![] };
    let mut v: Vec<InfoReceita> = std::fs::read_dir(&pasta)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json") && !p.to_string_lossy().ends_with(".materials.json"))
                .map(|p| {
                    let r = ler(&p).unwrap_or(Value::Null);
                    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    InfoReceita {
                        id: r.get("id").and_then(|x| x.as_str()).map(String::from).unwrap_or(stem.clone()),
                        titulo: r.get("title").and_then(|x| x.as_str()).map(String::from).unwrap_or(stem),
                        pecas: r.get("parts").and_then(|x| x.as_array()).map(|a| a.len()).unwrap_or(0),
                        arquivo: p,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.titulo.to_lowercase().cmp(&b.titulo.to_lowercase()));
    v
}

/// Ao abrir: monta as receitas da pasta que ainda não têm modelo (uma receita nova posta na pasta vira modelo).
/// Devolve quantas montou e os problemas das que não deu.
pub fn montar_pasta(config: &Config) -> (usize, Vec<String>) {
    let mut feitos = 0;
    let mut erros = vec![];
    for info in listar(config) {
        match ler(&info.arquivo) {
            Ok(r) => match construir(config, &r, Some(&info.arquivo)) {
                Ok(c) => feitos += usize::from(c.novo),
                Err(ps) => erros.push(format!("{}: {}", info.titulo, ps.first().map(|p| p.texto()).unwrap_or_default())),
            },
            Err(e) => erros.push(e),
        }
    }
    (feitos, erros)
}

/// A receita que vem com o Criador, para começar.
pub const EXEMPLO: &str = r##"{
  "format": "construct-scene", "version": 2,
  "id": "banca-de-jornal", "title": "Banca de jornal",
  "parts": [
    {"id": "base", "role": "structure", "shape": {"type": "box", "size": [2.4, 0.15, 1.6], "anchor": "base"}, "look": {"color": "#5a5f63", "finish": "stone"}},
    {"id": "corpo", "role": "mass", "shape": {"type": "box", "size": [2.2, 2.1, 1.4], "anchor": "base"}, "at": [0, 0.15, 0], "look": {"color": "#2f6b4f", "finish": "paint"}},
    {"id": "balcao", "role": "identity", "shape": {"type": "box", "size": [2.0, 0.08, 0.5], "anchor": "base"}, "at": [0, 1.0, 0.92], "look": {"color": "#c9b38a", "finish": "wood"}},
    {"id": "telhado", "role": "mass", "shape": {"type": "roof", "size": [2.6, 1.9], "height": 0.45, "style": "hip", "overhang": 0.1}, "at": [0, 2.25, 0], "look": {"color": "#8b2f2a", "finish": "paint"}},
    {"id": "revistas", "role": "detail", "shape": {"type": "box", "size": [0.3, 0.4, 0.03], "anchor": "base"}, "at": [-0.75, 1.3, 0.71],
     "repeat": {"count": 6, "step": {"at": [0.3, 0, 0]}}, "look": {"color": "#e8d35a", "finish": "plastic"}},
    {"id": "luminoso", "role": "data", "shape": {"type": "box", "size": [1.4, 0.3, 0.06], "anchor": "base"}, "at": [0, 2.75, 0.4], "look": {"color": "#fff1c4", "glow": 0.8}},
    {"id": "pes", "role": "structure", "shape": {"type": "cylinder", "radius": 0.05, "height": 0.15}, "at": [1.0, 0, 0.6], "mirror": "x", "look": {"color": "#222222", "finish": "rubber"}}
  ]
}"##;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn exemplo_monta_e_vira_glb() {
        let r: Value = serde_json::from_str(EXEMPLO).unwrap();
        assert!(conferir(&r).is_empty(), "{:?}", conferir(&r).iter().map(|p| p.texto()).collect::<Vec<_>>());
        let m = montar(&r, &[]).unwrap_or_else(|_| panic!("não montou"));
        assert_eq!(m.corpos.len(), 7);
        // 6 revistas e 2 pés: as cópias entram
        let revistas = m.corpos.iter().find(|c| c.id == "revistas").unwrap();
        assert_eq!(revistas.partes[0].1.len(), 12 * 6);
        let glb = para_glb(&m);
        assert_eq!(&glb[0..4], b"glTF");
        assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
        let doc = gltf::Gltf::from_slice(&glb).expect("GLB válido");
        assert_eq!(doc.nodes().count(), 8);
        assert!(m.maior[1] > 2.9 && m.maior[1] < 3.2);
    }

    #[test]
    fn problemas_dizem_onde_e_como_consertar() {
        let r = json!({"parts": [
            {"id": "a", "shape": {"type": "boxx", "size": [1, 1, 1]}},
            {"id": "b", "shape": {"type": "cylinder", "radius": 500000, "height": 1}},
            {"id": "c", "shape": {"type": "box", "size": [1, 1, 1], "colour": "red"}},
            {"id": "a", "shape": {"type": "sphere", "radius": "0.5m"}}
        ]});
        let ps = conferir(&r);
        let t: Vec<String> = ps.iter().map(|p| p.texto()).collect();
        assert!(t.iter().any(|x| x.contains("peça 'a'.shape") && x.contains("chave desconhecida 'size'")) || t.iter().any(|x| x.contains("'boxx'") && x.contains("box")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("radius") && x.contains("500")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("colour") && x.contains("look")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("id repetido")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("aqui: 0.5")), "{t:?}");
    }

    #[test]
    fn espelho_vira_os_triangulos() {
        let r = json!({"parts": [{"id": "p", "shape": {"type": "box", "size": [1, 1, 1]}, "at": [2, 0, 0], "mirror": "x"}]});
        let m = montar(&r, &[]).ok().unwrap();
        let tris = &m.corpos[0].partes[0].1;
        let vol: f32 = tris.iter().map(|[a, b, c]| (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0).sum();
        assert!((vol - 2.0).abs() < 1e-3, "volume {vol}");
        assert!((m.menor[0] + 2.5).abs() < 1e-4 && (m.maior[0] - 2.5).abs() < 1e-4);
    }

    #[test]
    fn acabamentos_pelo_nome_e_pelo_mapa() {
        let r = json!({"parts": [
            {"id": "para-brisa", "shape": {"type": "plane", "size": [1, 1]}},
            {"id": "moldura-da-janela", "shape": {"type": "plane", "size": [1, 1]}},
            {"id": "pneu-dianteiro", "shape": {"type": "torus", "major": 0.3, "minor": 0.1}},
            {"id": "roda-1", "shape": {"type": "cylinder", "radius": 0.2, "height": 0.1}}
        ], "materials": [{"parts": ["roda-*"], "color": "#aa0000", "finish": "chrome"}]});
        let m = montar(&r, &[]).ok().unwrap();
        let mat = |id: &str| m.corpos.iter().find(|c| c.id == id).unwrap().partes[0].0.clone();
        assert!(mat("para-brisa").vidro);
        assert!(!mat("moldura-da-janela").vidro);
        assert_eq!(mat("pneu-dianteiro").aspereza, 0.92);
        assert_eq!(mat("roda-1").metal, 1.0);
        assert!((mat("roda-1").cor[0] - 0.667).abs() < 0.01);
    }

    #[test]
    fn repeticao_radial_e_em_fila() {
        let r = json!({"parts": [{"id": "raio", "shape": {"type": "box", "size": [0.1, 0.1, 1]}, "at": [0, 0, 0.5],
            "repeat": {"count": 4, "radial": {"axis": "y", "center": [0, 0, 0]}}}]});
        let m = montar(&r, &[]).ok().unwrap();
        assert!((m.maior[0] - 1.0).abs() < 1e-4 && (m.menor[0] + 1.0).abs() < 1e-4 && (m.menor[2] + 1.0).abs() < 1e-4);
    }

    fn json_do_glb(glb: &[u8]) -> Value {
        let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        serde_json::from_slice(&glb[20..20 + n]).unwrap()
    }

    #[test]
    fn porta_abre_e_helice_gira() {
        let r = json!({"parts": [
            {"id": "caixa", "shape": {"type": "box", "size": [1, 1, 1]}, "at": [0, 0.5, 0]},
            {"id": "porta", "shape": {"type": "box", "size": [1, 1, 0.05]}, "at": [0, 0.5, 0.52]},
            {"id": "gaveta", "shape": {"type": "box", "size": [0.5, 0.2, 0.4]}, "at": [0, 0.5, 0.3]},
            {"id": "pa", "shape": {"type": "box", "size": [0.6, 0.05, 0.02]}, "at": [0, 1.2, 0],
             "repeat": {"count": 3, "radial": {"axis": "z", "center": [0, 1.2, 0]}, "phase_step": 0.1},
             "motion": {"type": "spin", "axis": [0, 0, 1], "pivot": [0, 1.2, 0], "rpm": 30}}],
            "articulations": [
                {"id": "abrir-porta", "type": "hinge", "parts": ["porta", "gaveta"], "axis": [0, 1, 0], "pivot": [-0.5, 0, 0.55], "amount": -100},
                {"id": "puxar", "type": "slide", "parts": ["gaveta"], "axis": [0, 0, 1], "amount": 0.3, "order": 1}]});
        assert!(conferir(&r).is_empty(), "{:?}", conferir(&r).iter().map(|p| p.texto()).collect::<Vec<_>>());
        let m = montar(&r, &[]).ok().unwrap();
        assert_eq!(m.pecas, 4);
        assert_eq!(m.corpos.len(), 6, "cada pá que gira é um corpo");
        assert_eq!(nomes_das_animacoes(&m), ["open", "open:abrir-porta", "open:puxar", "idle"]);
        let d = json_do_glb(&para_glb(&m));
        let nos = d["nodes"].as_array().unwrap();
        let no = |nome: &str| nos.iter().find(|n| n["name"] == nome).unwrap();
        // a porta pendura no pivô da dobradiça e a malha volta para a origem
        assert_eq!(no("porta:abrir-porta")["translation"], json!([-0.5, 0.0, 0.55]));
        assert_eq!(no("porta")["translation"], json!([0.5, -0.0, -0.55]));
        // a gaveta anda dentro da porta: o nó do slide é filho do nó da dobradiça
        let i_slide = nos.iter().position(|n| n["name"] == "gaveta:puxar").unwrap();
        assert!(no("gaveta:abrir-porta")["children"].as_array().unwrap().contains(&json!(i_slide)));
        let anims = d["animations"].as_array().unwrap();
        assert_eq!(anims.len(), 4);
        let idle = anims.iter().find(|a| a["name"] == "idle").unwrap();
        assert_eq!(idle["channels"].as_array().unwrap().len(), 3);
        // 30 rpm = uma volta a cada 2 s
        let entrada = idle["samplers"][0]["input"].as_u64().unwrap() as usize;
        assert_eq!(d["accessors"][entrada]["max"], json!([2.0]));
        // o open dura um grupo por order (0 e 1)
        let open = anims.iter().find(|a| a["name"] == "open").unwrap();
        let ent = open["samplers"][0]["input"].as_u64().unwrap() as usize;
        assert_eq!(d["accessors"][ent]["max"], json!([3.0]));
    }

    #[test]
    fn movimento_errado_explica() {
        let r = json!({"parts": [{"id": "porta", "shape": {"type": "box", "size": [1, 1, 1]}, "motion": {"type": "girar", "rpm": 10}}],
            "articulations": [{"id": "a", "type": "hinge", "parts": ["prota"], "axis": [0, 1, 0], "amount": 90}]});
        let t: Vec<String> = conferir(&r).iter().map(|p| p.texto()).collect();
        assert!(t.iter().any(|x| x.contains("motion.type")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("quis dizer 'porta'")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("falta 'pivot'")), "{t:?}");
    }
}

#[cfg(test)]
mod exemplos_do_construct {
    use super::*;

    /// Monta todas as receitas de uma pasta (CONSTRUCT_EXEMPLOS) e grava os GLB em CONSTRUCT_SAIDA.
    #[test]
    #[ignore]
    fn montar_exemplos() {
        let pasta = std::env::var("CONSTRUCT_EXEMPLOS").expect("CONSTRUCT_EXEMPLOS");
        let saida = std::env::var("CONSTRUCT_SAIDA").ok();
        let mut arquivos = vec![];
        let mut pilha = vec![PathBuf::from(pasta)];
        while let Some(d) = pilha.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    pilha.push(p);
                } else if p.extension().is_some_and(|x| x == "json") {
                    arquivos.push(p);
                }
            }
        }
        arquivos.sort();
        let (mut ok, mut ruins) = (0, 0);
        for a in arquivos {
            let Ok(r) = ler(&a) else { continue };
            if r.get("format").and_then(|f| f.as_str()) != Some(FORMATO) {
                continue;
            }
            let t0 = std::time::Instant::now();
            match montar(&r, &mapa_ao_lado(&a)) {
                Ok(m) => {
                    ok += 1;
                    println!("OK   {:60} {:>7} tri {:>5} ms {:?}", a.display(), m.triangulos, t0.elapsed().as_millis(), m.avisos);
                    if let Some(s) = &saida {
                        let nome = format!("{}.glb", slug(&m.id));
                        std::fs::write(Path::new(s).join(nome), para_glb(&m)).unwrap();
                    }
                }
                Err(ps) => {
                    ruins += 1;
                    println!("ERRO {}: {}", a.display(), ps.iter().take(4).map(|p| p.texto()).collect::<Vec<_>>().join(" | "));
                }
            }
        }
        println!("{ok} montadas, {ruins} com problema");
    }
}
