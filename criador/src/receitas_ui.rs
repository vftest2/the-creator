//! Janela "Receitas" e as ferramentas da IA para construir objetos por receita (formato construct-scene).
//! A pessoa (ou a IA) escreve a receita, o Criador confere, monta o GLB e põe na cena; mudar a receita e montar de
//! novo troca o modelo em todas as peças da cena que usam aquela receita.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use serde_json::{json, Value};

use crate::catalogo::Catalogo;
use crate::cena::{arredonda, Peca};
use crate::config::Config;
use crate::estado::{Doc, EstadoModo, Modo, Registro};
use crate::mcp::{Contexto, Pendente, Resposta};
use crate::receita::{self, Construido, Problema};

pub const GUIA: &str = r##"RECEITAS DE OBJETOS (formato construct-scene, versão 2, do Construct)

Um objeto é uma lista de peças; cada peça é uma forma simples com medidas em METROS, posta no lugar.
Eixos da receita: Y para cima, a FRENTE do objeto para +Z, X para a direita. O chão é y = 0.
(O Criador cuida de virar para os eixos da cena: a frente da receita vira a frente normal dos modelos.)

{
  "format": "construct-scene", "version": 2,
  "id": "banca-de-jornal", "title": "Banca de jornal",
  "parts": [
    {"id": "corpo", "shape": {"type": "box", "size": [2.2, 2.1, 1.4], "anchor": "base"}, "at": [0, 0.15, 0],
     "look": {"color": "#2f6b4f", "finish": "paint"}},
    ...
  ],
  "materials": [{"parts": ["roda-*"], "color": "#222222", "finish": "rubber"}]
}

PEÇA: id (minúsculas-com-hífen, único), shape (obrigatórios); opcionais: label, role, at [x,y,z], rotate [graus em X,Y,Z,
nessa ordem, em volta da origem da peça], scale (número ou [x,y,z]), look, repeat, mirror ("x"|"y"|"z": acrescenta a cópia
espelhada), motion (movimento que não para, veja MOVIMENTOS).
role: mass (volume principal), structure, detail, identity (o que faz reconhecer), data (luz, tela), ornament, ground, artwork.

FORMAS (cada uma no espaço dela; "at" leva a origem dela para o lugar):
- box: size [l, a, p], anchor "center" (padrão, centrada) | "base" (em pé sobre "at")
- cylinder: radius, height (base em "at", sobe em +Y), segments 6–96, caps
- cone: radius_bottom, radius_top, height (abajur, torre pontuda, funil)
- sphere: radius ou radii [x,y,z] (ovo, cabeça, corpo), anchor center|base
- torus: major, minor (aro, pneu, argola; deitado em volta de Y)
- lathe: profile [[raio, y], ...] de baixo para cima, girado em volta de Y (garrafa, vaso, luminária, cúpula, poste)
- extrude: profile [[u, v], ...] polígono simples + height; axis "y" = planta (u=x, v=z) que sobe; "z" = fachada (u=x, v=y)
  que vai para trás; "x" = perfil em ZY (casa com empena, letreiro, suporte, prateleira)
- loft: sections [[z, meia_largura, y_baixo, y_cima, (meia_largura_cima)], ...] de trás (z menor) para a frente; round 0–1.
  É o corpo de carro, barco, avião, ônibus: planta e perfil juntos.
- tube: path [[x,y,z], ...] suavizado, radius (um ou um por ponto), sides, caps (braço, cano, cabo, galho, alça)
- plane: size [l, a] virado para +Z (placa, porta, quadro)
- curve: points, smooth, closed — linha fina (vira um fio)
- paths: paths [[[x,y,z],...], ...] muitas linhas finas; grid: size [l, p], divisions
- terrain: size [l, p], heights [[...], ...] (linhas de trás para a frente, alturas ≥ 0)
- globe: radius, paths [[[lon, lat], ...]]
KIT DE ARQUITETURA (em pé sobre y = 0):
- tower: radius, height, sides (0 redonda, 3+ de faces), roof cone|pyramid|spire|onion|flat|none, roof_height, taper,
  eave, windows [fileiras, por_fileira], profile straight|parabolic
- roof: size [l, p], height, style gable|hip, ridge "x"|"z", overhang (assenta em cima das paredes)
- facade: size [l, a], rows, cols, opening [l, a], arch round|pointed|flat|none, kind windows|arcade — parede virada para +Z
  com janelas de vidro (ponha na frente de uma box, 1 cm para fora)
- dormer: width, height, depth, roof_height (água-furtada, frente para +Z)
- battlements: radius ou path [[x, z], ...], height, merlon, gap, thickness (ameias)
- buttress: width, depth, height, steps (contraforte contra parede em z = 0)
- shell: span, height, reach, bulge, ribs, rows (casca/vela)

REPETIR: "repeat": {"count": 2–64, "step": {"at": [dx,dy,dz], "rotate": [rx,ry,rz]}} — cópias em fila
         "repeat": {"count": n, "radial": {"axis": "y", "center": [x,y,z], "span": 360}} — em volta de um eixo
CORES E ACABAMENTOS: "look": {"color": "#rrggbb", "finish": paint|brushed|chrome|wood|rubber|plastic|glass|light|stone|fabric|metal,
  "metallic": 0–1, "roughness": 0–1, "glow": 0–1 (≥ 0,5 brilha: lâmpada, tela, letreiro)}.
  Peça com nome de vidro (glass, window, windshield, vidro, janela, para-brisa) vira vidro; pneu/tyre vira borracha; chrome vira cromado.
  "materials" pinta várias peças de uma vez pelo id (aceita * e ?); a primeira regra que casa vale.

MOVIMENTOS (viram animações do modelo; o Criador toca sozinho):
- Na peça, o que não para: "motion": {"type": "spin", "axis": [0,0,1], "pivot": [x,y,z], "rpm": -120–120} (hélice, roda, farol);
  "swing": degrees 0–90 + period s (pêndulo, balanço); "bob": distance m + period s (boia, flutuar); "pulse": amount + period
  (piscar: o brilho ainda fica parado). "phase" 0–1 atrasa; no repeat, "phase_step" atrasa cada cópia. Pivot padrão: o "at".
  Até 32 cópias se mexendo.
- Na receita, o que abre uma vez: "articulations": [{"id": "porta", "type": "hinge", "parts": ["porta", "macaneta"],
  "axis": [0,1,0], "pivot": [x,y,z] (um ponto da dobradiça, com tudo fechado), "amount": -100 (graus)}].
  type: hinge (dobradiça, −180–180°), turn (girar uma vez, até 1080°), slide (gaveta: anda "amount" metros no axis),
  lift (sobe; axis padrão para cima). "order" 0–15: grupos que abrem um depois do outro (1,5 s cada). Uma peça em
  várias articulações anda em cima da primeira (gaveta dentro de uma porta que já abriu). Até 16.
- Na cena: a peça tem "aberto" 0–1 (ferramenta mover, ou o controle Aberto no painel). Num plano, uma ação na peça com
  animacao "abrir" ou "fechar" (ou "abrir:<id da articulação>") abre a partir do "de"; com "ate", estica até lá.

DICAS: comece pelo volume principal e confira com foto; poucas peças bem medidas valem mais que muitas.
Medidas reais (uma porta tem 2,1 m; um banco 0,45 m de altura; um carro 4,3 × 1,8 × 1,4 m).
Use mirror "x" para o que é simétrico (rodas, pernas, braços) e repeat para o que se repete (degraus, janelas, grades).
Ao errar, construir devolve cada problema com onde está e como consertar."##;

// ---------------------------------------------------------------- ferramentas da IA

pub fn ferramentas() -> Value {
    json!([
        {"name": "receita_formato", "description": "Como escrever uma receita de objeto (formato construct-scene): formas, medidas, cores, acabamentos, repetir e espelhar. Leia antes do primeiro construir.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "construir", "description": "Constrói um objeto 3D a partir de uma receita (formato construct-scene do Construct): confere, monta um modelo GLB na aba 'Meus' do catálogo e, com x e y, põe na cena (sem z assenta na superfície). A receita fica guardada na pasta 'receitas'; construir de novo com o mesmo id troca o modelo em todas as peças da cena que usam essa receita. Problemas voltam com onde estão e como consertar.",
         "inputSchema": {"type": "object", "properties": {
            "receita": {"type": "object", "description": "a receita inteira (veja receita_formato)"},
            "nome": {"type": "string", "description": "ou: o id de uma receita já guardada na pasta (veja receitas)"},
            "arquivo": {"type": "string", "description": "ou: o caminho de um arquivo .json de receita (do Construct também)"},
            "x": {"type": "number"}, "y": {"type": "number"}, "z": {"type": "number", "description": "sem z assenta na superfície"},
            "giro": {"type": "number", "description": "graus em volta do Z da cena"},
            "escala": {"type": "number"},
            "substituir": {"type": "boolean", "description": "troca o modelo nas peças da cena que usam a mesma receita (padrão true)"}}}},
        {"name": "receitas", "description": "Lista as receitas guardadas (id, título, peças); com 'nome' devolve a receita inteira para mudar e construir de novo.",
         "inputSchema": {"type": "object", "properties": {"nome": {"type": "string"}}}}
    ])
}

pub const NOMES: [&str; 3] = ["receita_formato", "construir", "receitas"];

fn achar_na_pasta(config: &Config, nome: &str) -> Option<PathBuf> {
    let s = receita::slug(nome);
    receita::listar(config).into_iter().find(|i| i.id == nome || receita::slug(&i.id) == s || i.arquivo.file_stem().is_some_and(|f| f.to_string_lossy() == s)).map(|i| i.arquivo)
}

fn problemas_json(ps: &[Problema]) -> String {
    let v = json!({"problemas": ps.iter().map(|p| p.json()).collect::<Vec<_>>(), "dica": "conserte e chame construir de novo"});
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// As peças da cena que usam a receita (pelo modelo "meus/<id>--..." ou pela marca guardada).
fn pecas_da_receita(doc: &Doc, id: &str) -> Vec<String> {
    let prefixo = format!("meus/{}--", receita::slug(id));
    doc.cena.mundo.pecas.iter().filter(|p| p.modelo.starts_with(&prefixo) || p.extra.get("receita").and_then(|v| v.as_str()) == Some(id)).map(|p| p.id.clone()).collect()
}

/// Troca o modelo nas peças da cena que usam a receita. Devolve quantas.
pub fn trocar_na_cena(doc: &mut Doc, c: &Construido) -> usize {
    let ids = pecas_da_receita(doc, &c.id);
    let muda: Vec<String> = ids.into_iter().filter(|i| doc.cena.peca(i).is_some_and(|p| p.modelo != c.modelo)).collect();
    if muda.is_empty() {
        return 0;
    }
    let (modelo, arquivo) = (c.modelo.clone(), c.arquivo.display().to_string());
    doc.editar(|cena| {
        for p in cena.mundo.pecas.iter_mut().filter(|p| muda.contains(&p.id)) {
            p.modelo = modelo.clone();
            p.arquivo = arquivo.clone();
        }
    });
    muda.len()
}

pub fn executar(f: &str, a: &Value, ctx: &mut Contexto, responder: &Sender<Resposta>) -> Option<Resposta> {
    match f {
        "receita_formato" => Some(Resposta::texto(GUIA)),
        "receitas" => {
            if let Some(nome) = a.get("nome").and_then(|v| v.as_str()) {
                return Some(match achar_na_pasta(&ctx.config, nome) {
                    Some(arq) => match receita::ler(&arq) {
                        Ok(r) => Resposta::json(json!({"arquivo": arq.display().to_string(), "receita": r})),
                        Err(e) => Resposta::erro(e),
                    },
                    None => Resposta::erro(format!("não há receita '{nome}'; use receitas sem nome para ver a lista")),
                });
            }
            let lista: Vec<Value> = receita::listar(&ctx.config)
                .iter()
                .map(|i| {
                    let na_cena = pecas_da_receita(&ctx.doc, &i.id).len();
                    json!({"id": i.id, "titulo": i.titulo, "pecas": i.pecas, "na_cena": na_cena})
                })
                .collect();
            Some(Resposta::json(json!({"pasta": receita::pasta_receitas(&ctx.config).map(|p| p.display().to_string()).unwrap_or_default(), "receitas": lista})))
        }
        "construir" => {
            // de onde vem a receita
            let (r, origem): (Value, PathBuf) = if let Some(r) = a.get("receita").filter(|v| v.is_object()) {
                let mut r = r.clone();
                if r.get("id").is_none() {
                    let id = receita::slug(r.get("title").and_then(|v| v.as_str()).unwrap_or("objeto"));
                    r["id"] = json!(id);
                }
                // confere antes de guardar: receita com problema não vai para a pasta
                let ps = receita::conferir(&r);
                if !ps.is_empty() {
                    return Some(Resposta::erro(problemas_json(&ps)));
                }
                match receita::guardar(&ctx.config, &r) {
                    Ok(arq) => (r, arq),
                    Err(e) => return Some(Resposta::erro(e)),
                }
            } else if let Some(arq) = a.get("arquivo").and_then(|v| v.as_str()) {
                match receita::ler(Path::new(arq)) {
                    Ok(r) => (r, PathBuf::from(arq)),
                    Err(e) => return Some(Resposta::erro(e)),
                }
            } else if let Some(nome) = a.get("nome").and_then(|v| v.as_str()) {
                let Some(arq) = achar_na_pasta(&ctx.config, nome) else { return Some(Resposta::erro(format!("não há receita '{nome}'"))) };
                match receita::ler(&arq) {
                    Ok(r) => (r, arq),
                    Err(e) => return Some(Resposta::erro(e)),
                }
            } else {
                return Some(Resposta::erro("dê a 'receita' (objeto), o 'nome' de uma guardada ou o 'arquivo' .json; veja receita_formato"));
            };
            let c = match receita::construir(&ctx.config, &r, Some(&origem)) {
                Ok(c) => c,
                Err(ps) => return Some(Resposta::erro(problemas_json(&ps))),
            };
            *ctx.catalogo = Catalogo::carregar_com(&ctx.config);
            let trocadas = if a.get("substituir").and_then(|v| v.as_bool()).unwrap_or(true) { trocar_na_cena(&mut ctx.doc, &c) } else { 0 };
            ctx.registro.add(format!("IA construiu {} ({} peças, {} triângulos){}", c.titulo, c.pecas, c.triangulos, if trocadas > 0 { format!("; trocou em {trocadas} peça(s) da cena") } else { String::new() }));
            let mut info = c.json();
            info["receita"] = json!(origem.display().to_string());
            info["trocadas_na_cena"] = json!(trocadas);
            let (Some(x), Some(y)) = (a.get("x").and_then(|v| v.as_f64()), a.get("y").and_then(|v| v.as_f64())) else {
                info["dica"] = json!("para pôr na cena, chame construir com x e y (ou por com o 'modelo')");
                return Some(Resposta::json(info));
            };
            let z = a.get("z").and_then(|v| v.as_f64());
            let nome = c.titulo.clone();
            let (modelo, arquivo, rid) = (c.modelo.clone(), c.arquivo.display().to_string(), c.id.clone());
            let mut id = String::new();
            ctx.doc.editar(|cena| {
                id = cena.novo_id();
                let mut extra = serde_json::Map::new();
                extra.insert("receita".into(), json!(rid));
                cena.mundo.pecas.push(Peca {
                    id: id.clone(),
                    nome: nome.clone(),
                    modelo,
                    arquivo,
                    pos: [arredonda(x as f32), arredonda(y as f32), arredonda(z.unwrap_or(0.0) as f32)],
                    giro: [0.0, 0.0, a.get("giro").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32],
                    escala: a.get("escala").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                    esticar: crate::cena::um3(),
                    grupo: None,
                    colecao: None,
                    notas: String::new(),
                    ficha: None,
                    pose: None,
                    extra,
                });
            });
            ctx.selecao.so(Some(id.clone()));
            ctx.pendentes.0.push(Pendente { id, assentar: z.is_none(), responder: responder.clone(), desde: Instant::now(), acao: "construída e posta".into(), junto: Some(info) });
            None
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- janela

#[derive(Resource, Default)]
pub struct JanelaReceitas {
    pub aberta: bool,
    arquivo: Option<PathBuf>,
    texto: String,
    problemas: Vec<Problema>,
    feito: Option<Construido>,
    erro: Option<String>,
    mudou: bool,
}

impl JanelaReceitas {
    pub fn nova(aberta: bool) -> Self {
        Self { aberta, ..Default::default() }
    }
}

/// Ao abrir o Criador: receita nova na pasta vira modelo no catálogo.
pub fn montar_pasta_ao_iniciar(config: Res<Config>, mut catalogo: ResMut<Catalogo>, mut registro: ResMut<Registro>) {
    let (feitos, erros) = receita::montar_pasta(&config);
    if feitos > 0 {
        *catalogo = Catalogo::carregar_com(&config);
        registro.add(format!("Receitas: {feitos} modelo(s) montado(s) na aba Meus"));
    }
    for e in erros.iter().take(3) {
        registro.add(format!("Receita com problema: {e}"));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn janela(
    mut contexts: EguiContexts,
    mut est: ResMut<JanelaReceitas>,
    config: Res<Config>,
    mut catalogo: ResMut<Catalogo>,
    mut modo: ResMut<EstadoModo>,
    mut registro: ResMut<Registro>,
    mut doc: ResMut<Doc>,
) -> Result {
    if !est.aberta {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let est = &mut *est;
    if est.texto.is_empty() && est.arquivo.is_none() {
        est.texto = receita::EXEMPLO.to_string();
    }
    let lista = receita::listar(&config);
    let mut aberta = true;
    let mut montar = false;
    let mut por = false;
    egui::Window::new("Receitas").open(&mut aberta).default_width(900.0).default_height(620.0).show(&ctx, |ui| {
        ui.horizontal(|ui| {
            let nome = est.arquivo.as_ref().and_then(|a| a.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "nova (não guardada)".into());
            ui.label(egui::RichText::new(nome).strong());
            ui.separator();
            if ui.button(format!("{}  Nova", crate::inicio::icone::FILE_PLUS)).on_hover_text("começa do exemplo da banca de jornal").clicked() {
                est.texto = receita::EXEMPLO.to_string();
                est.arquivo = None;
                est.mudou = true;
                est.problemas.clear();
                est.feito = None;
            }
            if ui.button(format!("{}  Pasta", crate::inicio::icone::FOLDER_OPEN)).on_hover_text("abre a pasta das receitas: um .json posto lá vira modelo").clicked() {
                if let Ok(p) = receita::pasta_receitas(&config) {
                    let _ = std::fs::create_dir_all(&p);
                    let _ = std::process::Command::new("explorer").arg(&p).spawn();
                }
            }
            ui.separator();
            let b = ui.button(format!("{}  Conferir e montar", crate::inicio::icone::HAMMER)).on_hover_text("confere a receita, guarda na pasta e monta o modelo (Ctrl+Enter)");
            montar |= b.clicked();
            if let Some(f) = &est.feito {
                if ui.button(format!("{}  Pôr na cena", crate::inicio::icone::HAND_POINTING)).on_hover_text("o modelo segue o mouse; clique no chão para colocar").clicked() {
                    por = true;
                }
                let n = pecas_da_receita(&doc, &f.id).len();
                if n > 0 {
                    ui.weak(format!("{n} na cena"));
                }
            }
            if est.mudou && est.feito.is_some() {
                ui.weak("a receita mudou: monte de novo");
            }
        });
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) {
            montar = true;
        }
        ui.separator();
        egui::Panel::left("receitas_lista").resizable(true).default_size(190.0).show(ui, |ui| {
            ui.weak("Guardadas");
            egui::ScrollArea::vertical().id_salt("receitas_lista_rolar").show(ui, |ui| {
                if lista.is_empty() {
                    ui.weak("nenhuma ainda: monte a do exemplo");
                }
                for i in &lista {
                    let escolhida = est.arquivo.as_ref() == Some(&i.arquivo);
                    if ui.selectable_label(escolhida, format!("{}  ({} peças)", i.titulo, i.pecas)).on_hover_text(i.arquivo.display().to_string()).clicked() {
                        match std::fs::read_to_string(&i.arquivo) {
                            Ok(t) => {
                                est.texto = t;
                                est.arquivo = Some(i.arquivo.clone());
                                est.problemas.clear();
                                est.feito = None;
                                est.erro = None;
                                est.mudou = false;
                                montar = true;
                            }
                            Err(e) => est.erro = Some(e.to_string()),
                        }
                    }
                }
            });
        });
        egui::Panel::right("receitas_resultado").resizable(true).default_size(280.0).show(ui, |ui| {
            if let Some(e) = &est.erro {
                ui.colored_label(egui::Color32::from_rgb(230, 90, 80), e);
            }
            if !est.problemas.is_empty() {
                ui.colored_label(egui::Color32::from_rgb(230, 90, 80), format!("{} problema(s):", est.problemas.len()));
                egui::ScrollArea::vertical().id_salt("receitas_problemas").show(ui, |ui| {
                    for p in &est.problemas {
                        ui.label(egui::RichText::new(&p.onde).monospace().size(11.0));
                        ui.label(&p.msg);
                        if let Some(d) = &p.dica {
                            ui.weak(d);
                        }
                        ui.add_space(4.0);
                    }
                });
            } else if let Some(f) = &est.feito {
                ui.label(egui::RichText::new(&f.titulo).strong());
                ui.label(format!("Tamanho: {:.2} × {:.2} × {:.2} m", f.tamanho[0], f.tamanho[2], f.tamanho[1]));
                ui.weak("(largura × fundo × altura)");
                ui.label(format!("Peças: {}   Triângulos: {}", f.pecas, f.triangulos));
                for a in &f.avisos {
                    ui.weak(format!("• {a}"));
                }
                ui.add_space(6.0);
                ui.weak(format!("No catálogo: {}", f.modelo));
            } else {
                ui.weak("Monte para ver aqui o tamanho e os problemas.");
                ui.add_space(6.0);
                ui.weak("Formas: box, cylinder, cone, sphere, torus, lathe, extrude, loft, tube, plane, tower, roof, facade, dormer, battlements, buttress, shell, terrain.");
                ui.weak("Acabamentos (look.finish): paint, brushed, chrome, wood, rubber, plastic, glass, light, stone, fabric, metal.");
                ui.weak("Medidas em metros; Y para cima; a frente para +Z.");
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::both().id_salt("receitas_texto").auto_shrink([false, false]).show(ui, |ui| {
                let r = ui.add(egui::TextEdit::multiline(&mut est.texto).code_editor().desired_rows(30).desired_width(f32::INFINITY));
                if r.changed() {
                    est.mudou = true;
                }
            });
        });
    });

    if montar {
        est.erro = None;
        est.problemas.clear();
        match serde_json::from_str::<Value>(&est.texto) {
            Err(e) => est.erro = Some(format!("o texto não é um JSON válido: {e}")),
            Ok(r) => {
                let ps = receita::conferir(&r);
                if !ps.is_empty() {
                    est.problemas = ps;
                    est.feito = None;
                } else {
                    // guarda: no mesmo arquivo se veio de um; senão pelo id
                    let guardado = match &est.arquivo {
                        Some(a) => std::fs::write(a, &est.texto).map(|_| a.clone()).map_err(|e| e.to_string()),
                        None => receita::guardar(&config, &r),
                    };
                    match guardado {
                        Err(e) => est.erro = Some(e),
                        Ok(arq) => {
                            est.arquivo = Some(arq.clone());
                            match receita::construir(&config, &r, Some(&arq)) {
                                Ok(c) => {
                                    *catalogo = Catalogo::carregar_com(&config);
                                    let n = trocar_na_cena(&mut doc, &c);
                                    registro.add(format!("Receita {}: {} peças, {} triângulos{}", c.titulo, c.pecas, c.triangulos, if n > 0 { format!("; trocou em {n} peça(s) da cena") } else { String::new() }));
                                    est.feito = Some(c);
                                    est.mudou = false;
                                }
                                Err(ps) => {
                                    est.problemas = ps;
                                    est.feito = None;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if por {
        if let Some(f) = &est.feito {
            match catalogo.por_id(&f.modelo) {
                Some(item) => modo.0 = Modo::Colocar { item_id: f.modelo.clone(), arquivo: item.arquivo.clone(), giro: 0.0 },
                None => registro.add(format!("Não achei {} no catálogo", f.modelo)),
            }
        }
    }
    est.aberta = aberta;
    Ok(())
}
