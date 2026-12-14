//! Atuação: expressões do rosto e movimentos do corpo, com os kits do THEIR RETURN
//! (`blender/rosto` e `blender/movimentos`, mais os da Júlia). As listas são lidas de lá, então o que a Yala
//! acrescentar nos kits aparece aqui.
//!
//! - "Preparar personagem" (Blender, comando `preparar` da ponte) instala o rosto de 51 controles e os
//!   movimentos `MV_...` no corpo e grava um GLB com tudo (`pasta_personagens_prontos`).
//! - A expressão faz parte da pose (`Pose.expressao`): na peça (fica parada) ou na ação do plano (muda no tempo,
//!   com transição de 10 quadros, como o `aplicar` do kit).
//! - Movimento é uma animação como Walk/Run: `Acao.animacao = "Pular"` toca a `MV_Pular`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use bevy::mesh::morph::MorphWeights;
use bevy::prelude::*;
use serde::Serialize;
use serde_json::{json, Value};

use crate::cena::{Cena, Peca, Plano};
use crate::config::Config;
use crate::estado::Doc;
use crate::mcp::Resposta;
use crate::mundo::PecaId;
use crate::ponte::{lancar_passos, Passo, Tarefas, Tipo};

/// Transição entre expressões: 10 quadros a 30 qps (o padrão do kit de rosto).
pub const TRANSICAO: f32 = 10.0 / 30.0;

#[derive(Clone, Debug, Serialize)]
pub struct Expressao {
    pub codigo: String,
    pub nome: String,
    pub grupo: String,
    pub nota: String,
    /// controle → valor (0 a 1); sem _E/_D vale para os dois lados
    pub valores: BTreeMap<String, f32>,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct Movimento {
    pub nome: String,
    /// nome da animação no GLB (MV_...)
    pub acao: String,
    pub grupo: String,
    pub segundos: f32,
    #[serde(rename = "loop")]
    pub repete: bool,
    /// expressão que combina (ex.: Comemorar → A5)
    #[serde(default)]
    pub expressao: String,
    #[serde(default)]
    pub nota: String,
}

#[derive(Resource, Default)]
pub struct Atuacao {
    pub expressoes: Vec<Expressao>,
    /// (nome, cor hex) na ordem do arquivo
    pub grupos: Vec<(String, String)>,
    pub movimentos: Vec<Movimento>,
    pub avisos: Vec<String>,
}

pub fn arquivo_expressoes(config: &Config) -> PathBuf {
    Path::new(&config.pasta_kits).join("rosto").join("expressoes.json")
}
pub fn arquivo_movimentos(config: &Config) -> PathBuf {
    Path::new(&config.pasta_personagens_prontos).join("movimentos.json")
}

impl Atuacao {
    pub fn carregar(config: &Config) -> Atuacao {
        let mut a = Atuacao::default();
        let caminho = arquivo_expressoes(config);
        match std::fs::read_to_string(&caminho).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) {
            Ok(v) => {
                a.grupos = v["grupos"]
                    .as_array()
                    .map(|l| l.iter().map(|g| (g["nome"].as_str().unwrap_or("").to_string(), g["cor"].as_str().unwrap_or("#888888").to_string())).collect())
                    .unwrap_or_default();
                if let Some(m) = v["expressoes"].as_object() {
                    for (codigo, e) in m {
                        let valores = e["valores"]
                            .as_object()
                            .map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), x.as_f64()? as f32))).collect())
                            .unwrap_or_default();
                        a.expressoes.push(Expressao {
                            codigo: codigo.clone(),
                            nome: e["nome"].as_str().unwrap_or(codigo).to_string(),
                            grupo: e["grupo"].as_str().unwrap_or("").to_string(),
                            nota: e["nota"].as_str().unwrap_or("").to_string(),
                            valores,
                        });
                    }
                }
                // na ordem dos grupos do arquivo; dentro do grupo, pelo código (A1, A2...)
                let ordem: HashMap<String, usize> = a.grupos.iter().enumerate().map(|(i, g)| (g.0.clone(), i)).collect();
                a.expressoes.sort_by_key(|e| (ordem.get(&e.grupo).copied().unwrap_or(99), codigo_ordenavel(&e.codigo)));
            }
            Err(e) => a.avisos.push(format!("não li as expressões em {} ({e})", caminho.display())),
        }
        let mv = arquivo_movimentos(config);
        match std::fs::read_to_string(&mv) {
            Ok(t) => match serde_json::from_str::<Value>(&t) {
                Ok(v) => a.movimentos = serde_json::from_value(v["movimentos"].clone()).unwrap_or_default(),
                Err(e) => a.avisos.push(format!("movimentos.json com erro: {e}")),
            },
            Err(_) => a.avisos.push("a lista de movimentos aparece depois de preparar o primeiro personagem".into()),
        }
        a
    }

    pub fn expressao(&self, codigo_ou_nome: &str) -> Option<&Expressao> {
        let c = codigo_ou_nome.trim();
        self.expressoes
            .iter()
            .find(|e| e.codigo.eq_ignore_ascii_case(c))
            .or_else(|| self.expressoes.iter().find(|e| e.nome.eq_ignore_ascii_case(c)))
    }

    pub fn movimento(&self, nome: &str) -> Option<&Movimento> {
        let n = nome.trim();
        self.movimentos.iter().find(|m| m.nome.eq_ignore_ascii_case(n) || m.acao.eq_ignore_ascii_case(n))
    }

    /// Pesos dos controles de rosto `nomes` (morph targets) para uma mistura de expressões [(código, peso)].
    pub fn pesos(&self, mistura: &[(String, f32)], nomes: &[String]) -> Vec<f32> {
        let mut soma = vec![0.0f32; nomes.len()];
        let idx: HashMap<&str, usize> = nomes.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
        for (codigo, peso) in mistura {
            if *peso <= 0.0 {
                continue;
            }
            let Some(e) = self.expressao(codigo) else { continue };
            // como o _expandir do kit: o controle sem lado vale para _E e _D; o escrito com lado ganha
            let mut v: HashMap<usize, f32> = HashMap::new();
            for (k, x) in &e.valores {
                if !idx.contains_key(k.as_str()) {
                    for lado in ["_E", "_D"] {
                        if let Some(&i) = idx.get(format!("{k}{lado}").as_str()) {
                            v.entry(i).or_insert(*x);
                        }
                    }
                }
            }
            for (k, x) in &e.valores {
                if let Some(&i) = idx.get(k.as_str()) {
                    v.insert(i, *x);
                }
            }
            for (i, x) in v {
                soma[i] += x * peso;
            }
        }
        soma.iter().map(|x| x.clamp(0.0, 1.0)).collect()
    }
}

fn codigo_ordenavel(c: &str) -> (String, u32) {
    let letras: String = c.chars().take_while(|x| !x.is_ascii_digit()).collect();
    let num = c[letras.len()..].parse().unwrap_or(0);
    (letras, num)
}

fn suave(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// O rosto no segundo `t` do plano: mistura [(código, peso)] — a expressão da ação que vale agora, entrando
/// sobre a anterior em `TRANSICAO` segundos. Uma ação sem expressão continua com a de antes. Sem plano: a da pose da peça.
pub fn rosto_no_tempo(plano: Option<&Plano>, peca: &Peca, t: f32) -> Vec<(String, f32)> {
    let base = peca.pose.as_ref().and_then(|p| p.expressao.clone().map(|e| (e, p.intensidade.unwrap_or(1.0))));
    let acoes: Vec<_> = plano.map(|p| p.acoes.iter().filter(|a| a.peca == peca.id).collect()).unwrap_or_default();
    if acoes.is_empty() {
        return base.into_iter().collect();
    }
    // a expressão de cada ação (herdando a anterior)
    let mut exprs = vec![];
    let mut atual = base.clone();
    for a in &acoes {
        if let Some(e) = a.pose.as_ref().and_then(|p| p.expressao.clone()) {
            atual = Some((e, a.pose.as_ref().and_then(|p| p.intensidade).unwrap_or(1.0)));
        }
        exprs.push(atual.clone());
    }
    // a primeira ação vale desde o começo do plano (como no estado_ator)
    let i = acoes.iter().rposition(|a| a.de <= t).unwrap_or(0);
    let cur = exprs[i].clone();
    if i == 0 {
        return cur.into_iter().collect();
    }
    let ant = exprs[i - 1].clone();
    if ant == cur {
        return cur.into_iter().collect();
    }
    let k = suave((t - acoes[i].de) / TRANSICAO);
    let mut v = vec![];
    if let Some((e, w)) = ant {
        v.push((e, w * (1.0 - k)));
    }
    if let Some((e, w)) = cur {
        v.push((e, w * k));
    }
    v
}

/// Nome do clipe que toca para `pedido`, entre os que o personagem tem:
/// o próprio nome, "MV_" + nome, ou o par do kit (Walk ↔ Caminhada, Run ↔ Corrida, Idle ↔ Idle).
pub fn clipe(pedido: &str, tem: impl Fn(&str) -> bool) -> Option<String> {
    let mut nomes = vec![pedido.to_string(), format!("MV_{pedido}")];
    match pedido {
        "Walk" => nomes.push("MV_Caminhada".into()),
        "Run" => nomes.push("MV_Corrida".into()),
        "Idle" => nomes.push("MV_Idle".into()),
        "Caminhada" | "MV_Caminhada" => nomes.push("Walk".into()),
        "Corrida" | "MV_Corrida" => nomes.push("Run".into()),
        _ => {}
    }
    nomes.into_iter().find(|n| tem(n))
}

/// Movimento sendo mostrado numa peça fora dos planos (botão "ver" ou ferramenta ver_movimento).
#[derive(Resource, Default)]
pub struct Previa {
    pub peca: Option<String>,
    pub movimento: String,
    pub desde: f32,
}

/// Nomes dos controles do rosto (morph targets) desta entidade, lidos uma vez.
#[derive(Component)]
pub struct ControlesRosto(pub Vec<String>);

/// Põe a expressão em cada personagem: a do plano no tempo, ou a da pose da peça.
#[allow(clippy::too_many_arguments)]
pub fn aplicar_rosto(
    mut commands: Commands,
    doc: Res<Doc>,
    tempo: Res<crate::direcao::Tempo>,
    atuacao: Res<Atuacao>,
    malhas: Res<Assets<Mesh>>,
    raizes: Query<(Entity, &PecaId), With<crate::personagem::Esqueleto>>,
    filhos: Query<&Children>,
    mut rostos: Query<(&mut MorphWeights, Option<&ControlesRosto>)>,
) {
    let plano = tempo.plano.as_ref().and_then(|id| doc.cena.plano(id));
    for (raiz, id) in &raizes {
        let Some(peca) = doc.cena.peca(&id.0) else { continue };
        let mut mistura = rosto_no_tempo(plano, peca, tempo.t);
        // a boca da fala entra por cima da expressão
        if let Some(pl) = plano {
            mistura.extend(crate::fala::mistura_da_boca(pl, &peca.id, tempo.t));
        }
        for d in filhos.iter_descendants(raiz) {
            let Ok((mut w, nomes)) = rostos.get_mut(d) else { continue };
            let nomes = match nomes {
                Some(n) => n.0.clone(),
                None => {
                    let Some(n) = w.first_mesh().and_then(|h| malhas.get(h)).and_then(|m| m.morph_target_names()).map(|n| n.to_vec()) else { continue };
                    commands.entity(d).insert(ControlesRosto(n.clone()));
                    n
                }
            };
            let alvo = atuacao.pesos(&mistura, &nomes);
            if w.weights().len() == alvo.len() && w.weights().iter().zip(&alvo).any(|(a, b)| (a - b).abs() > 1e-4) {
                w.weights_mut().copy_from_slice(&alvo);
            }
        }
    }
}

// ============================================================ preparar personagem (Blender)

fn assinatura(partes: &[String]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in partes {
        p.hash(&mut h);
    }
    format!("{:010x}", h.finish() & 0xff_ffff_ffff)
}

fn quando(p: &Path) -> String {
    std::fs::metadata(p).and_then(|m| m.modified()).map(|t| format!("{t:?}")).unwrap_or_default()
}

/// Onde fica o personagem preparado (muda se o corpo ou os kits mudarem).
pub fn destino_preparado(config: &Config, original: &str) -> PathBuf {
    let kits = Path::new(&config.pasta_kits);
    // v3: sem sparse no rosto (o v1 não abria) e sem export_apply (o v2 não posava no Criador)
    let mut partes = vec!["v3".to_string(), original.to_string(), quando(Path::new(original))];
    for k in ["rosto/rosto_kit.py", "rosto/expressoes.json", "movimentos/movimentos_kit.py", "movimentos/movimentos.py",
              "movimentos/movimentos_avancados.py", "julia/movimentos_julia.py"] {
        partes.push(quando(&kits.join(k)));
    }
    let stem = Path::new(original).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "personagem".into());
    Path::new(&config.pasta_personagens_prontos).join(format!("{stem}-ator-{}.glb", assinatura(&partes)))
}

/// O arquivo original do corpo (antes de preparar), guardado na ficha.
pub fn corpo_original(f: &crate::cena::Ficha) -> String {
    f.extra.get("corpo_original").and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| f.arquivo.clone())
}

pub fn esta_preparado(f: &crate::cena::Ficha) -> bool {
    f.extra.contains_key("corpo_original")
}

/// Instala rosto e movimentos no corpo da ficha (no Blender, em segundo plano). Se já foi feito, usa o pronto.
/// `.blend` como corpo (ex.: julia.blend): `objeto` diz qual esqueleto.
pub fn preparar(tarefas: &Tarefas, config: &Config, ficha: &str, original: &str, objeto: Option<&str>, responder: Option<Sender<Resposta>>) -> Result<Option<u32>, String> {
    if !Path::new(original).exists() {
        return Err(format!("o corpo não existe: {original}"));
    }
    if !Path::new(&config.pasta_kits).join("rosto").join("rosto_kit.py").exists() {
        return Err(format!("não achei os kits em {} (pasta_kits no config.json)", config.pasta_kits));
    }
    let destino = destino_preparado(config, original);
    let lista = arquivo_movimentos(config);
    let ctx = json!({"ficha": ficha, "original": original, "saida": destino.display().to_string()});
    if destino.exists() && lista.exists() {
        return Ok(None); // já está pronto
    }
    let _ = std::fs::create_dir_all(&config.pasta_personagens_prontos);
    let mut args: Vec<String> = vec!["-b".into()];
    let eh_blend = original.to_lowercase().ends_with(".blend");
    if eh_blend {
        args.push(original.into());
    } else {
        args.push("--factory-startup".into());
    }
    args.extend(["--python".into(), config.script_ponte.clone(), "--".into(), "preparar".into()]);
    if !eh_blend {
        args.extend(["--entrada".into(), original.into()]);
    }
    args.extend([
        "--saida".into(),
        destino.display().to_string(),
        "--kits".into(),
        config.pasta_kits.clone(),
        "--lista".into(),
        lista.display().to_string(),
    ]);
    if let Some(o) = objeto {
        args.extend(["--objeto".into(), o.into()]);
    }
    let passo = Passo { exe: config.blender_exe.clone(), args, nome: "Blender (rosto e movimentos)".into(), exige_fim: true };
    Ok(Some(lancar_passos(tarefas, Tipo::Preparar, format!("preparar {ficha}"), vec![passo], false, ctx, responder)))
}

/// Troca o corpo da ficha (e das peças dela) pelo preparado.
pub fn usar_preparado(cena: &mut Cena, ficha: &str, original: &str, pronto: &str) -> Vec<String> {
    let mut pecas = vec![];
    if let Some(f) = cena.elenco.iter_mut().find(|f| f.id == ficha) {
        f.extra.entry("corpo_original").or_insert_with(|| json!(original));
        f.arquivo = pronto.to_string();
    }
    for p in cena.mundo.pecas.iter_mut().filter(|p| p.ficha.as_deref() == Some(ficha)) {
        p.arquivo = pronto.to_string();
        pecas.push(p.id.clone());
    }
    pecas
}

#[cfg(test)]
mod testes {
    use super::*;

    fn bib() -> Atuacao {
        let mut a = Atuacao::default();
        a.expressoes.push(Expressao {
            codigo: "M4".into(),
            nome: "Pavor".into(),
            grupo: "Medo".into(),
            nota: String::new(),
            valores: [("Olho_Abrir".to_string(), 1.0), ("Olho_Abrir_E".to_string(), 0.5), ("Boca_Abrir".to_string(), 0.6)].into_iter().collect(),
        });
        a
    }

    #[test]
    fn controle_sem_lado_vale_para_os_dois() {
        let nomes: Vec<String> = ["Olho_Abrir_E", "Olho_Abrir_D", "Boca_Abrir", "Rubor"].iter().map(|s| s.to_string()).collect();
        let w = bib().pesos(&[("Pavor".into(), 1.0)], &nomes);
        assert_eq!(w, vec![0.5, 1.0, 0.6, 0.0]); // o _E escrito ganha do geral
        let meio = bib().pesos(&[("M4".into(), 0.5)], &nomes);
        assert!((meio[2] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn clipe_do_kit() {
        let tem = |n: &str| ["MV_Pular", "MV_Caminhada", "Walk"].contains(&n);
        assert_eq!(clipe("Pular", tem).as_deref(), Some("MV_Pular"));
        assert_eq!(clipe("Walk", tem).as_deref(), Some("Walk"));
        assert_eq!(clipe("Run", |n: &str| n == "MV_Corrida").as_deref(), Some("MV_Corrida"));
        assert_eq!(clipe("Voar", tem), None);
    }
}
