//! Ponte com o Blender: roda o Blender sem janela com o `criador_ponte.py`, em segundo plano.
//!
//! - listar:  quais cenas tem um .blend
//! - trazer:  uma cena do Blender vira um .cena (modelos em GLB no cache) e abre no Criador
//! - enviar:  o .cena aberto é montado no Blender e salvo num .blend NOVO (o original nunca é sobrescrito),
//!            com uma foto de prévia tirada do mesmo ângulo da janela do Criador

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::catalogo::Catalogo;
use crate::cena::{bevy_para_blender, Cena};
use crate::config::Config;
use crate::estado::{Doc, EstadoModo, Modo, Orbita, Registro, Selecao};
use crate::mcp::{Conteudo, Resposta};

#[derive(Clone, Debug, PartialEq)]
pub enum Estado {
    Rodando,
    Pronta,
    Falhou,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tipo {
    Listar,
    Trazer,
    Enviar,
    /// FBX, OBJ, STL, USD, .blend, .bbmodel... → GLB
    Converter,
    /// lê os botões de um modelo JS do Polyfork
    BotoesInfo,
    /// gera o GLB de um modelo JS com os botões escolhidos
    BotoesGerar,
    /// roda um programa sand3d no Blender e faz o GLB
    Modelar,
    /// instala rosto e movimentos num personagem
    Preparar,
}

pub struct Tarefa {
    pub id: u32,
    pub tipo: Tipo,
    pub descricao: String,
    pub estado: Estado,
    pub progresso: String,
    pub resultado: Option<Value>,
    pub erro: Option<String>,
    pub inicio: Instant,
    pub segundos: f32,
    /// Já tratada pela janela (abrir a cena, avisar no registro).
    pub tratada: bool,
    /// Abrir o .cena trazido assim que terminar.
    pub abrir: bool,
    /// A IA esperando a resposta.
    pub responder: Option<Sender<Resposta>>,
    /// O que fazer quando terminar (ex.: qual peça recebe o modelo gerado).
    pub contexto: Value,
}

/// Um passo de uma tarefa: um programa com argumentos.
pub struct Passo {
    pub exe: String,
    pub args: Vec<String>,
    /// Nome para mensagens ("Blender", "Node", "download").
    pub nome: String,
    /// Se o passo precisa avisar "fim" (CRIADOR>{"fim":...}); senão basta terminar sem erro.
    pub exige_fim: bool,
}

#[derive(Resource, Default, Clone)]
pub struct Tarefas(pub Arc<Mutex<Vec<Tarefa>>>);

impl Tarefas {
    pub fn rodando(&self) -> Vec<(u32, String, String)> {
        self.0
            .lock()
            .map(|l| l.iter().filter(|t| t.estado == Estado::Rodando).map(|t| (t.id, t.descricao.clone(), t.progresso.clone())).collect())
            .unwrap_or_default()
    }

    pub fn resumo(&self) -> Value {
        let l = self.0.lock().unwrap();
        json!(l
            .iter()
            .rev()
            .take(10)
            .map(|t| json!({
                "id": t.id, "tipo": format!("{:?}", t.tipo), "descricao": t.descricao,
                "estado": format!("{:?}", t.estado), "progresso": t.progresso,
                "segundos": (t.segundos * 10.0).round() / 10.0, "resultado": t.resultado, "erro": t.erro,
            }))
            .collect::<Vec<_>>())
    }
}

/// O que a janela precisa mostrar depois que uma tarefa termina.
#[derive(Resource, Default)]
pub struct UiBlender {
    pub escolher_cena: Option<(String, Vec<Value>)>,
    pub enviar_aberto: bool,
    pub base: String,
    pub cena_destino: String,
    pub previa: bool,
    pub planos: bool,
    pub ultimo_envio: Option<Value>,
}

fn proximo_livre(base: &Path, ext: &str) -> PathBuf {
    let p = base.with_extension(ext);
    if !p.exists() {
        return p;
    }
    let nome = base.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    for n in 2.. {
        let q = base.with_file_name(format!("{nome}-v{n}")).with_extension(ext);
        if !q.exists() {
            return q;
        }
    }
    unreachable!()
}

fn limpo(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

fn lancar(tarefas: &Tarefas, tipo: Tipo, descricao: String, args: Vec<String>, config: &Config, abrir: bool, responder: Option<Sender<Resposta>>) -> u32 {
    let passo = Passo { exe: config.blender_exe.clone(), args, nome: "Blender".into(), exige_fim: true };
    lancar_passos(tarefas, tipo, descricao, vec![passo], abrir, Value::Null, responder)
}

pub fn lancar_passos(
    tarefas: &Tarefas,
    tipo: Tipo,
    descricao: String,
    passos: Vec<Passo>,
    abrir: bool,
    contexto: Value,
    responder: Option<Sender<Resposta>>,
) -> u32 {
    let id = {
        let mut l = tarefas.0.lock().unwrap();
        let id = l.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        l.push(Tarefa {
            id,
            tipo,
            descricao,
            estado: Estado::Rodando,
            progresso: "começando…".into(),
            resultado: None,
            erro: None,
            inicio: Instant::now(),
            segundos: 0.0,
            tratada: false,
            abrir,
            responder,
            contexto,
        });
        id
    };
    let lista = tarefas.0.clone();
    std::thread::spawn(move || {
        let atualizar = |f: &mut dyn FnMut(&mut Tarefa)| {
            if let Ok(mut l) = lista.lock() {
                if let Some(t) = l.iter_mut().find(|t| t.id == id) {
                    f(t);
                    t.segundos = t.inicio.elapsed().as_secs_f32();
                }
            }
        };
        let mut fim: Option<Value> = None;
        let mut erro: Option<String> = None;
        let mut status = None;
        for passo in passos {
            if erro.is_some() {
                break;
            }
            let nome = passo.nome.clone();
            atualizar(&mut |t| t.progresso = format!("{nome}…"));
            fim = None;
            let filho = Command::new(&passo.exe).args(&passo.args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
            let mut filho = match filho {
                Ok(f) => f,
                Err(e) => {
                    erro = Some(format!("não consegui abrir {} ({}): {e} (confira o config.json)", passo.nome, passo.exe));
                    break;
                }
            };
            ler_saida(&mut filho, &mut fim, &mut erro, &atualizar);
            let st = filho.wait();
            if erro.is_none() && !passo.exige_fim && st.as_ref().map(|s| s.success()).unwrap_or(false) {
                fim = Some(json!({"fim": passo.nome}));
            }
            if erro.is_none() && fim.is_none() {
                erro = Some(format!("{} terminou sem resultado ({st:?})", passo.nome));
            }
            status = Some(st);
        }
        let _ = status;
        atualizar(&mut |t| match (&fim, &erro) {
            (Some(v), None) => {
                t.estado = Estado::Pronta;
                t.progresso = "pronto".into();
                t.resultado = Some(v.clone());
            }
            _ => {
                t.estado = Estado::Falhou;
                t.erro = Some(erro.clone().unwrap_or_else(|| "terminou sem resultado".into()));
            }
        });
    });
    id
}

fn ler_saida(filho: &mut std::process::Child, fim: &mut Option<Value>, erro: &mut Option<String>, atualizar: &dyn Fn(&mut dyn FnMut(&mut Tarefa))) {
    {
        if let Some(saida) = filho.stdout.take() {
            for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                let Some(js) = linha.strip_prefix("CRIADOR>") else { continue };
                let Ok(v) = serde_json::from_str::<Value>(js) else { continue };
                if v.get("erro").is_some() {
                    *erro = v["erro"].as_str().map(String::from);
                } else if v.get("fim").is_some() {
                    *fim = Some(v);
                } else {
                    let txt = match (v.get("feitos"), v.get("total")) {
                        (Some(f), Some(t)) => format!("{} {}/{}", v["etapa"].as_str().unwrap_or(""), f, t),
                        (None, Some(t)) => format!("{}: {} peças", v["etapa"].as_str().unwrap_or(""), t),
                        _ => v.get("aviso").and_then(|a| a.as_str()).unwrap_or("").to_string(),
                    };
                    atualizar(&mut |t| t.progresso = txt.clone());
                }
            }
        }
    }
}

pub fn listar(tarefas: &Tarefas, config: &Config, blend: &str, responder: Option<Sender<Resposta>>) -> u32 {
    let args = vec!["-b".into(), blend.into(), "--python".into(), config.script_ponte.clone(), "--".into(), "listar".into()];
    lancar(tarefas, Tipo::Listar, format!("listar cenas de {}", nome_de(blend)), args, config, false, responder)
}

pub fn trazer(tarefas: &Tarefas, config: &Config, blend: &str, cena: &str, abrir: bool, responder: Option<Sender<Resposta>>) -> u32 {
    trazer_com(tarefas, config, blend, cena, abrir, false, responder)
}

/// `mesclar`: em vez de abrir uma cena nova, atualiza a cena aberta (modelos e animações do Blender),
/// sem perder o que foi feito no Criador.
pub fn trazer_com(tarefas: &Tarefas, config: &Config, blend: &str, cena: &str, abrir: bool, mesclar: bool, responder: Option<Sender<Resposta>>) -> u32 {
    let stem = Path::new(blend).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "blender".into());
    let saida = proximo_livre(&Path::new(&config.pasta_cenas).join(format!("{}-{}", limpo(&stem), limpo(cena))), "cena");
    let cache = Path::new(&config.pasta_cache_blender).join(limpo(&stem)).join(limpo(cena));
    let args = vec![
        "-b".into(),
        blend.into(),
        "--scene".into(),
        cena.into(),
        "--python".into(),
        config.script_ponte.clone(),
        "--".into(),
        "exportar".into(),
        "--saida".into(),
        saida.display().to_string(),
        "--cache".into(),
        cache.display().to_string(),
    ];
    let passo = Passo { exe: config.blender_exe.clone(), args, nome: "Blender".into(), exige_fim: true };
    let desc = format!("{} '{cena}' de {}", if mesclar { "atualizar" } else { "trazer" }, nome_de(blend));
    lancar_passos(tarefas, Tipo::Trazer, desc, vec![passo], abrir, json!({"mesclar": mesclar}), responder)
}

/// Junta uma cena que acabou de vir do Blender na cena aberta: atualiza modelo e animação das peças da Yala,
/// acrescenta o que é novo no Blender, mantém o que foi feito no Criador (posições, fichas, planos, peças novas)
/// e não traz de volta o que foi apagado no Criador.
pub fn mesclar(doc: &mut Doc, nova: Cena) -> (usize, usize) {
    let objeto = |p: &crate::cena::Peca| p.extra.get("blender").and_then(|b| b.get("objeto")).and_then(|v| v.as_str()).map(String::from);
    let (mut atualizadas, mut novas) = (0, 0);
    doc.editar(|c| {
        let ja_vistos: std::collections::HashSet<String> = c
            .blender
            .get("objetos_exportados")
            .and_then(|v| v.as_array())
            .map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let mut indice: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (i, p) in c.mundo.pecas.iter().enumerate() {
            if let Some(o) = objeto(p) {
                indice.insert(o, i);
            }
        }
        for np in nova.mundo.pecas {
            let Some(o) = objeto(&np) else { continue };
            match indice.get(&o) {
                Some(&i) => {
                    let p = &mut c.mundo.pecas[i];
                    p.arquivo = np.arquivo.clone();
                    p.modelo = np.modelo.clone();
                    if let Some(b) = np.extra.get("blender") {
                        p.extra.insert("blender".into(), b.clone());
                    }
                    atualizadas += 1;
                }
                None if !ja_vistos.contains(&o) => {
                    let mut q = np;
                    q.id = c.novo_id();
                    c.mundo.pecas.push(q);
                    novas += 1;
                }
                None => {} // foi apagada no Criador: continua apagada
            }
        }
        let mut lista: Vec<Value> = c.blender.get("objetos_exportados").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        for x in nova.blender.get("objetos_exportados").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            if !lista.contains(&x) {
                lista.push(x);
            }
        }
        c.blender = nova.blender;
        c.blender.insert("objetos_exportados".into(), Value::Array(lista));
    });
    (atualizadas, novas)
}

pub struct PedidoEnvio {
    pub base: Option<String>,
    pub cena_destino: Option<String>,
    pub saida: Option<String>,
    pub previa: bool,
    /// Renderizar começo, meio e fim de cada plano (pela câmera do plano, 9:16).
    pub renderizar_planos: bool,
}

pub fn enviar(tarefas: &Tarefas, config: &Config, doc: &mut Doc, orbita: &Orbita, pedido: PedidoEnvio, responder: Option<Sender<Resposta>>) -> Result<u32, String> {
    doc.salvar()?;
    // Se a cena veio do Blender, volta para o mesmo arquivo e a mesma cena (num arquivo NOVO).
    let base = pedido
        .base
        .filter(|s| !s.is_empty())
        .or_else(|| doc.cena.blender.get("arquivo").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from));
    if let Some(b) = &base {
        if !Path::new(b).exists() {
            return Err(format!("o arquivo do Blender não existe: {b}"));
        }
    }
    let cena_destino = pedido
        .cena_destino
        .filter(|s| !s.is_empty())
        .or_else(|| doc.cena.blender.get("cena").and_then(|v| v.as_str()).map(String::from));
    let stem = base
        .as_ref()
        .and_then(|b| Path::new(b).file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| doc.caminho.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "cena".into()));
    let saida = match pedido.saida.filter(|s| !s.is_empty()) {
        Some(s) => PathBuf::from(s),
        None => proximo_livre(&Path::new(&config.pasta_blender_saida).join(format!("{}-criador", limpo(&stem))), "blend"),
    };
    if base.as_deref().map(|b| Path::new(b) == saida).unwrap_or(false) {
        return Err("a saída não pode ser o próprio arquivo de entrada".into());
    }
    let mut args: Vec<String> = vec!["-b".into()];
    if let Some(b) = &base {
        args.push(b.clone());
        // a cena de destino precisa ser a ativa: só a cena ativa troca de quadro e anima no render
        if let Some(c) = &cena_destino {
            args.extend(["--scene".into(), c.clone()]);
        }
    }
    args.extend(["--python".into(), config.script_ponte.clone(), "--".into(), "importar".into()]);
    args.extend(["--cena".into(), doc.caminho.display().to_string(), "--saida".into(), saida.display().to_string()]);
    // a mesma biblioteca de poses do Criador, para os personagens chegarem na mesma pose
    args.extend(["--poses".into(), config.arquivo_poses.clone()]);
    args.extend(["--kits".into(), config.pasta_kits.clone()]);
    if let Some(c) = &cena_destino {
        args.extend(["--cena-destino".into(), c.clone()]);
    }
    if pedido.renderizar_planos {
        args.extend(["--renderizar".into(), "planos".into()]);
    }
    if pedido.previa {
        let t = orbita.transform();
        let p = bevy_para_blender(t.translation);
        let a = bevy_para_blender(orbita.foco);
        let previa = saida.with_extension("previa.png");
        args.extend([
            "--previa".into(),
            previa.display().to_string(),
            "--camera".into(),
            format!("{},{},{},{},{},{}", p[0], p[1], p[2], a[0], a[1], a[2]),
            // a câmera da janela tem 45° na vertical; em 16:9 isso dá ~24,4 mm no sensor de 36 mm
            "--lente".into(),
            "24.4".into(),
        ]);
    }
    let desc = format!(
        "enviar {} para {}{}",
        doc.caminho.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        saida.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        cena_destino.map(|c| format!(" (cena {c})")).unwrap_or_default()
    );
    Ok(lancar(tarefas, Tipo::Enviar, desc, args, config, false, responder))
}

pub fn abrir_no_blender(config: &Config, blend: &str) -> Result<(), String> {
    Command::new(&config.blender_exe).arg(blend).spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn abrir_no_sistema(caminho: &str) {
    let _ = Command::new("cmd").args(["/C", "start", "", caminho]).spawn();
}

fn nome_de(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string())
}

fn imagem_base64(caminho: &str, largura_max: u32) -> Option<String> {
    use base64::Engine;
    let img = image::open(caminho).ok()?;
    let img = if img.width() > largura_max { img.resize(largura_max, largura_max, image::imageops::FilterType::Triangle) } else { img };
    let mut bytes = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Trata as tarefas que terminaram: abre a cena trazida, avisa no registro, responde a IA.
#[allow(clippy::too_many_arguments)]
pub fn acompanhar(
    tarefas: Res<Tarefas>,
    mut doc: ResMut<Doc>,
    mut registro: ResMut<Registro>,
    mut selecao: ResMut<Selecao>,
    mut modo: ResMut<EstadoModo>,
    mut catalogo: ResMut<Catalogo>,
    mut config: ResMut<Config>,
    mut ui: ResMut<UiBlender>,
    mut extra: crate::conversao::AcompanharExtra,
) {
    let mut terminadas = vec![];
    if let Ok(mut l) = tarefas.0.lock() {
        for t in l.iter_mut() {
            if t.estado != Estado::Rodando && !t.tratada {
                t.tratada = true;
                terminadas.push((t.id, t.tipo, t.estado.clone(), t.resultado.clone(), t.erro.clone(), t.abrir, t.responder.take(), t.segundos, t.contexto.clone()));
            }
        }
    }
    for (id, tipo, estado, resultado, erro, abrir, responder, segundos, contexto) in terminadas {
        if estado == Estado::Falhou {
            let e = erro.unwrap_or_default();
            registro.add(format!("Tarefa {id} falhou: {e}"));
            if let Some(tx) = responder {
                let _ = tx.send(Resposta::erro(format!("falhou: {e}")));
            }
            continue;
        }
        let r = resultado.unwrap_or(Value::Null);
        match tipo {
            Tipo::Converter | Tipo::BotoesInfo | Tipo::BotoesGerar | Tipo::Modelar | Tipo::Preparar => {
                crate::conversao::terminou(tipo, &r, &contexto, responder, &mut doc, &mut registro, &mut catalogo, &config, &mut modo, &mut extra);
            }
            Tipo::Listar => {
                if let Some(tx) = responder {
                    let _ = tx.send(Resposta::json(r));
                } else {
                    let arq = r["arquivo"].as_str().unwrap_or("").to_string();
                    let cenas = r["cenas"].as_array().cloned().unwrap_or_default();
                    ui.escolher_cena = Some((arq, cenas));
                }
            }
            Tipo::Trazer if contexto["mesclar"].as_bool().unwrap_or(false) => {
                let cena = r["cena"].as_str().unwrap_or("").to_string();
                *catalogo = Catalogo::carregar_com(&config);
                match Cena::ler(Path::new(&cena)) {
                    Ok(nova) => {
                        let (a, n) = mesclar(&mut doc, nova);
                        // o .cena temporário da atualização não fica na pasta das cenas
                        let _ = std::fs::remove_file(&cena);
                        registro.add(format!("Atualizado do Blender: {a} peças atualizadas, {n} novas ({segundos:.0} s)"));
                        if let Some(tx) = responder {
                            let _ = tx.send(Resposta::json(json!({"atualizadas": a, "novas": n, "segundos": (segundos * 10.0).round() / 10.0})));
                        }
                    }
                    Err(e) => {
                        registro.add(e.clone());
                        if let Some(tx) = responder {
                            let _ = tx.send(Resposta::erro(e));
                        }
                    }
                }
            }
            Tipo::Trazer => {
                let cena = r["cena"].as_str().unwrap_or("").to_string();
                registro.add(format!("Do Blender: {} peças, {} modelos em {:.0} s", r["pecas"], r["modelos"], segundos));
                // o cache do Blender aparece no catálogo, aba "Do Blender"
                *catalogo = Catalogo::carregar_com(&config);
                if abrir {
                    match Cena::ler(Path::new(&cena)) {
                        Ok(c) => {
                            if doc.modificado() {
                                let _ = doc.salvar();
                            }
                            doc.trocar(c, PathBuf::from(&cena));
                            selecao.so(None);
                            modo.0 = Modo::Normal;
                            config.cena_inicial = cena.clone();
                            let _ = config.salvar();
                            registro.add(format!("Aberta: {cena}"));
                        }
                        Err(e) => registro.add(e),
                    }
                }
                if let Some(tx) = responder {
                    let mut v = r.clone();
                    v["aberta"] = json!(abrir);
                    v["segundos"] = json!((segundos * 10.0).round() / 10.0);
                    let _ = tx.send(Resposta::json(v));
                }
            }
            Tipo::Enviar => {
                registro.add(format!(
                    "No Blender: {} ({} atualizadas, {} criadas, {} do catálogo, {} personagens, {} escondidas)",
                    r["saida"].as_str().unwrap_or(""),
                    r["atualizadas"],
                    r["criadas"],
                    r["instancias"],
                    r["personagens"],
                    r["escondidas"]
                ));
                let folha = r["quadros"].as_array().filter(|q| !q.is_empty()).and_then(|q| folha_de_planos(q, &r["saida"]));
                if let Some(f) = &folha {
                    registro.add(format!("Quadros dos planos: {f}"));
                }
                ui.ultimo_envio = Some({
                    let mut v = r.clone();
                    if let Some(f) = &folha {
                        v["folha"] = json!(f);
                    }
                    v
                });
                if let Some(tx) = responder {
                    let mut conteudo = vec![Conteudo::Texto(serde_json::to_string_pretty(&r).unwrap_or_default())];
                    if let Some(b64) = folha.as_deref().and_then(|p| imagem_base64(p, 1600)) {
                        conteudo.push(Conteudo::Imagem { png_base64: b64 });
                    }
                    if let Some(b64) = r["previa"].as_str().and_then(|p| imagem_base64(p, config.foto_largura_max)) {
                        conteudo.push(Conteudo::Imagem { png_base64: b64 });
                    }
                    let _ = tx.send(Resposta { conteudo, erro: false });
                }
            }
        }
    }
}

/// Junta os quadros renderizados numa folha: uma linha por plano (começo, meio, fim).
fn folha_de_planos(quadros: &[Value], saida: &Value) -> Option<String> {
    let mut linhas: Vec<(String, Vec<String>)> = vec![];
    for q in quadros {
        let plano = q["plano"].as_str()?.to_string();
        let arq = q["arquivo"].as_str()?.to_string();
        match linhas.iter_mut().find(|(p, _)| *p == plano) {
            Some((_, l)) => l.push(arq),
            None => linhas.push((plano, vec![arq])),
        }
    }
    let primeira = image::open(&linhas.first()?.1[0]).ok()?;
    let (w, h) = (primeira.width() / 2, primeira.height() / 2);
    let margem = 8;
    let cols = linhas.iter().map(|(_, l)| l.len()).max()? as u32;
    let mut folha = image::RgbImage::from_pixel(cols * (w + margem) + margem, linhas.len() as u32 * (h + margem) + margem, image::Rgb([24, 24, 24]));
    for (i, (_, l)) in linhas.iter().enumerate() {
        for (j, arq) in l.iter().enumerate() {
            if let Ok(img) = image::open(arq) {
                let p = img.resize_exact(w, h, image::imageops::FilterType::Triangle).to_rgb8();
                image::imageops::replace(&mut folha, &p, (margem + j as u32 * (w + margem)) as i64, (margem + i as u32 * (h + margem)) as i64);
            }
        }
    }
    let destino = Path::new(saida.as_str()?).with_extension("planos.png");
    folha.save(&destino).ok()?;
    Some(destino.display().to_string())
}
