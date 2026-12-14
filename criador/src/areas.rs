//! Áreas do chão: pedaços do terreno, desenhados com cliques, com as suas próprias quantidades de capim, pedrinhas e
//! folhas (ou sem nada) e, se quiser, uma plantação em fileiras (milho, trigo, girassol, flores).
//! Ficam em `mundo.areas_do_chao`; quem põe as coisas no chão é `miudezas.rs`. Onde duas áreas se cruzam, vale a última.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::cena::{arredonda, blender_para_bevy, Cena};
use crate::estado::{Doc, Modo, Registro};
use crate::miudezas::Quanto;

/// Capim, pedrinhas e folhas numa área vão até 200 %.
pub const MAXIMO: f32 = 2.0;

fn um() -> f32 {
    1.0
}

fn noventa() -> f32 {
    0.95
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Area {
    pub id: String,
    pub nome: String,
    /// contorno [x, y] no chão (eixos do Blender)
    pub pontos: Vec<[f32; 2]>,
    #[serde(default)]
    pub capim: f32,
    #[serde(default)]
    pub pedras: f32,
    #[serde(default)]
    pub folhas: f32,
    /// altura do capim (1 = normal)
    #[serde(default = "um")]
    pub altura: f32,
    /// "milho", "milho_seco", "trigo", "girassol", "flores" ou nada
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planta: Option<String>,
    /// quanto da plantação nasceu (1 = sem falhas)
    #[serde(default = "noventa")]
    pub cheio: f32,
    #[serde(default = "um")]
    pub altura_planta: f32,
    /// para onde vão as fileiras, em graus (0 = da esquerda para a direita)
    #[serde(default)]
    pub fileiras: f32,
}

impl Area {
    pub fn dentro(&self, x: f32, y: f32) -> bool {
        let n = self.pontos.len();
        (0..n)
            .filter(|&k| {
                let (a, b) = (self.pontos[k], self.pontos[(k + 1) % n]);
                (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0]
            })
            .count()
            % 2
            == 1
    }

    /// (menor, maior) ponto do contorno.
    pub fn caixa(&self) -> (Vec2, Vec2) {
        self.pontos.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), p| (a.min(Vec2::from(*p)), b.max(Vec2::from(*p))))
    }

    /// Metros quadrados.
    pub fn tamanho(&self) -> f32 {
        let n = self.pontos.len();
        (0..n).map(|k| self.pontos[k][0] * self.pontos[(k + 1) % n][1] - self.pontos[(k + 1) % n][0] * self.pontos[k][1]).sum::<f32>().abs() / 2.0
    }

    fn arrumar(&mut self) {
        for v in [&mut self.capim, &mut self.pedras, &mut self.folhas] {
            *v = arredonda(v.clamp(0.0, MAXIMO));
        }
        self.altura = arredonda(self.altura.clamp(0.3, 4.0));
        self.altura_planta = arredonda(self.altura_planta.clamp(0.2, 2.5));
        self.cheio = arredonda(self.cheio.clamp(0.0, 1.0));
        self.fileiras = arredonda(self.fileiras);
        if self.planta.as_deref().is_some_and(|p| !plantas().contains_key(p)) {
            self.planta = None;
        }
    }
}

pub fn da_cena(cena: &Cena) -> Vec<Area> {
    cena.mundo.extra.get("areas_do_chao").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

pub fn por(cena: &mut Cena, areas: &[Area]) {
    if areas.is_empty() {
        cena.mundo.extra.remove("areas_do_chao");
    } else {
        cena.mundo.extra.insert("areas_do_chao".into(), json!(areas));
    }
}

// ================================================================ jeitos prontos

pub struct Jeito {
    pub chave: &'static str,
    pub nome: &'static str,
    /// capim, pedras, folhas, altura do capim, plantação
    q: [f32; 4],
    planta: Option<&'static str>,
    pub dica: &'static str,
}

pub const JEITOS: &[Jeito] = &[
    Jeito { chave: "nada", nome: "Sem nada", q: [0.0, 0.0, 0.0, 1.0], planta: None, dica: "chão limpo: não nasce nada aqui dentro" },
    Jeito { chave: "grama", nome: "Grama cheia", q: [1.6, 0.0, 0.1, 0.7], planta: None, dica: "gramado fechado e baixo" },
    Jeito { chave: "mato", nome: "Mato alto", q: [1.6, 0.1, 0.2, 2.4], planta: None, dica: "capim alto, de terreno abandonado" },
    Jeito { chave: "folhas", nome: "Chão de folhas", q: [0.1, 0.1, 1.8, 1.0], planta: None, dica: "folhas caídas por todo lado" },
    Jeito { chave: "cascalho", nome: "Cascalho", q: [0.0, 2.0, 0.0, 1.0], planta: None, dica: "pedrinhas por todo lado" },
    Jeito { chave: "milho", nome: "Milho", q: [0.1, 0.1, 0.0, 1.0], planta: Some("milho"), dica: "campo de milho verde em fileiras, com uns 2 m" },
    Jeito { chave: "milho_seco", nome: "Milho seco", q: [0.0, 0.1, 0.3, 1.0], planta: Some("milho_seco"), dica: "milho depois da colheita, seco e amarelado" },
    Jeito { chave: "trigo", nome: "Trigo", q: [0.0, 0.0, 0.0, 1.0], planta: Some("trigo"), dica: "campo de trigo dourado, até a cintura" },
    Jeito { chave: "girassol", nome: "Girassóis", q: [0.2, 0.0, 0.0, 1.0], planta: Some("girassol"), dica: "girassóis em fileiras, todos olhando para o mesmo lado" },
    Jeito { chave: "flores", nome: "Flores", q: [1.0, 0.0, 0.0, 0.8], planta: Some("flores"), dica: "campo de flores coloridas no meio do capim" },
];

impl Jeito {
    pub fn area(&self, id: String, pontos: Vec<[f32; 2]>) -> Area {
        Area {
            id,
            nome: self.nome.into(),
            pontos: pontos.into_iter().map(|p| p.map(arredonda)).collect(),
            capim: self.q[0],
            pedras: self.q[1],
            folhas: self.q[2],
            altura: self.q[3],
            planta: self.planta.map(String::from),
            cheio: noventa(),
            altura_planta: 1.0,
            fileiras: 0.0,
        }
    }
}

/// Um id que ainda não existe.
fn id_novo(areas: &[Area]) -> String {
    (1..).map(|n| format!("area{n}")).find(|id| !areas.iter().any(|a| &a.id == id)).unwrap()
}

// ================================================================ plantas (o arquivo que a ponte também usa)

#[derive(Debug, Deserialize)]
pub struct Planta {
    /// metros entre fileiras, entre pés, quanto sai do lugar certo (1 = espalhado) e quanto o vento dobra
    pub fileira: f32,
    pub pe: f32,
    pub solto: f32,
    pub mole: f32,
    /// até quantos metros da câmera aparece com todos os detalhes
    pub perto: f32,
    /// 1 = cada pé virado para um lado; perto de 0 = todos para o mesmo
    pub vira: f32,
    pub altura: f32,
    pub cores: Vec<[f32; 3]>,
    /// triângulos: nove números em milímetros e a cor
    pub de_perto: Vec<Vec<[i32; 10]>>,
    pub de_longe: Vec<Vec<[i32; 10]>>,
}

pub fn plantas() -> &'static std::collections::HashMap<String, Planta> {
    static P: OnceLock<std::collections::HashMap<String, Planta>> = OnceLock::new();
    P.get_or_init(|| serde_json::from_str(include_str!("../../blender/plantas_do_chao.json")).expect("plantas_do_chao.json"))
}

const NOMES_DAS_PLANTAS: [(&str, &str); 5] = [("milho", "Milho"), ("milho_seco", "Milho seco"), ("trigo", "Trigo"), ("girassol", "Girassol"), ("flores", "Flores")];

// ================================================================ janela

/// A janela das áreas (ou o desenho de uma) está na tela: o chão precisa estar medido para o contorno acompanhar o terreno.
pub static NA_TELA: AtomicBool = AtomicBool::new(false);

#[derive(Resource, Default)]
pub struct JanelaAreas {
    pub aberta: bool,
    pub escolhida: Option<String>,
}

/// Termina o desenho: com dois pontos, faz um retângulo entre eles.
pub fn terminar(doc: &mut Doc, registro: &mut Registro, jeito: usize, refazer: Option<String>, mut pontos: Vec<[f32; 2]>) -> Option<String> {
    if let [a, b] = pontos[..] {
        pontos = vec![a, [b[0], a[1]], b, [a[0], b[1]]];
    }
    let mut areas = da_cena(&doc.cena);
    let id = refazer.clone().unwrap_or_else(|| id_novo(&areas));
    let nova = JEITOS[jeito.min(JEITOS.len() - 1)].area(id.clone(), pontos);
    if nova.pontos.len() < 3 || nova.tamanho() < 0.2 {
        registro.add("Área cancelada: faltou marcar o contorno (dois cantos já fazem um retângulo)");
        return None;
    }
    let texto = match areas.iter_mut().find(|a| a.id == id) {
        Some(a) => {
            a.pontos = nova.pontos;
            format!("Área {} desenhada de novo", a.nome)
        }
        None => {
            let t = format!("Área {} pronta: {:.0} m²", nova.nome, nova.tamanho());
            areas.push(nova);
            t
        }
    };
    doc.editar(|c| por(c, &areas));
    registro.add(texto);
    Some(id)
}

pub fn janela(ctx: &bevy_egui::egui::Context, est: &mut JanelaAreas, doc: &mut Doc, modo: &mut Modo) {
    use bevy_egui::egui;
    let mut aberta = est.aberta;
    let antes = da_cena(&doc.cena);
    let mut areas = antes.clone();
    let mut comecou = false;
    egui::Window::new("Áreas do chão").open(&mut aberta).default_width(330.0).default_pos([330.0, 170.0]).show(ctx, |ui| {
        ui.weak("Escolha um jeito e clique no chão marcando o contorno. Dois cantos fazem um retângulo. Botão direito ou Enter termina.");
        let desenhando = match modo {
            Modo::AreaDoChao { jeito, refazer: None, .. } => Some(*jeito),
            _ => None,
        };
        ui.horizontal_wrapped(|ui| {
            for (i, j) in JEITOS.iter().enumerate() {
                if ui.add(egui::Button::new(j.nome).selected(desenhando == Some(i))).on_hover_text(j.dica).clicked() {
                    *modo = if desenhando == Some(i) { Modo::Normal } else { Modo::AreaDoChao { jeito: i, refazer: None, pontos: vec![] } };
                }
            }
        });
        ui.separator();
        if areas.is_empty() {
            ui.weak("Nenhuma área ainda. Fora delas valem os controles da faixa.");
        }
        let mut tirar = None;
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            for (i, a) in areas.iter_mut().enumerate() {
                let marcada = est.escolhida.as_deref() == Some(a.id.as_str());
                ui.horizontal(|ui| {
                    if ui.selectable_label(marcada, format!("{}  ·  {:.0} m²", a.nome, a.tamanho())).clicked() {
                        est.escolhida = if marcada { None } else { Some(a.id.clone()) };
                    }
                    if ui.small_button(egui_phosphor::regular::TRASH).on_hover_text("apagar a área").clicked() {
                        tirar = Some(i);
                    }
                });
                if !marcada {
                    continue;
                }
                egui::Grid::new(("area", i)).num_columns(2).show(ui, |ui| {
                    let mut regua = |ui: &mut egui::Ui, nome: &str, v: &mut f32, de: f32, ate: f32, graus: bool| {
                        ui.label(nome);
                        let s = egui::Slider::new(v, de..=ate);
                        let r = ui.add(if graus {
                            s.suffix("°").step_by(5.0)
                        } else {
                            s.custom_formatter(|v, _| if v <= 0.0 { "sem".into() } else { format!("{:.0} %", v * 100.0) }).custom_parser(|t| t.trim().trim_end_matches('%').trim().replace(',', ".").parse::<f64>().ok().map(|v| v / 100.0))
                        });
                        comecou |= r.drag_started() || r.changed() && !r.dragged();
                        ui.end_row();
                    };
                    ui.label("Nome");
                    ui.add(egui::TextEdit::singleline(&mut a.nome).desired_width(150.0));
                    ui.end_row();
                    regua(ui, "Capim", &mut a.capim, 0.0, MAXIMO, false);
                    if a.capim > 0.0 {
                        regua(ui, "Altura do capim", &mut a.altura, 0.3, 4.0, false);
                    }
                    regua(ui, "Pedrinhas", &mut a.pedras, 0.0, MAXIMO, false);
                    regua(ui, "Folhas", &mut a.folhas, 0.0, MAXIMO, false);
                    ui.label("Plantação");
                    let atual = NOMES_DAS_PLANTAS.iter().find(|p| Some(p.0) == a.planta.as_deref()).map(|p| p.1).unwrap_or("nenhuma");
                    egui::ComboBox::from_id_salt(("planta", i)).selected_text(atual).show_ui(ui, |ui| {
                        ui.selectable_value(&mut a.planta, None, "nenhuma");
                        for (k, n) in NOMES_DAS_PLANTAS {
                            ui.selectable_value(&mut a.planta, Some(k.into()), n);
                        }
                    });
                    ui.end_row();
                    if a.planta.is_some() {
                        regua(ui, "Cheia", &mut a.cheio, 0.0, 1.0, false);
                        regua(ui, "Altura das plantas", &mut a.altura_planta, 0.2, 2.5, false);
                        regua(ui, "Rumo das fileiras", &mut a.fileiras, -90.0, 90.0, true);
                    }
                });
                if ui.button("Desenhar de novo").on_hover_text("marca outro contorno para esta área; os ajustes ficam").clicked() {
                    *modo = Modo::AreaDoChao { jeito: 0, refazer: Some(a.id.clone()), pontos: vec![] };
                }
                ui.separator();
            }
        });
        if let Some(i) = tirar {
            areas.remove(i);
            comecou = true;
        }
    });
    for a in &mut areas {
        a.arrumar();
    }
    if areas != antes {
        // arrastar um controle é um passo só no desfazer
        if comecou {
            doc.editar(|c| por(c, &areas));
        } else {
            doc.mexer(|c| por(c, &areas));
        }
    }
    est.aberta = aberta;
    if !aberta && matches!(modo, Modo::AreaDoChao { .. }) {
        *modo = Modo::Normal;
    }
}

/// Contorno das áreas no terreno, com a janela aberta, e o que está sendo desenhado.
pub fn contornos(mut gizmos: Gizmos, doc: Res<Doc>, est: Res<JanelaAreas>, modo: Res<crate::estado::EstadoModo>, tempo: Res<crate::direcao::Tempo>, gravacao: Res<crate::gravar::Gravacao>) {
    let desenho = match &modo.0 {
        Modo::AreaDoChao { pontos, .. } => Some(pontos),
        _ => None,
    };
    let mostra = (est.aberta || desenho.is_some()) && !tempo.vista && !gravacao.gravando();
    NA_TELA.store(mostra, Ordering::Relaxed);
    if !mostra {
        return;
    }
    let chao = crate::miudezas::chao_medido();
    let em = |p: [f32; 2]| blender_para_bevy([p[0], p[1], chao.as_ref().and_then(|c| c.altura(p[0], p[1])).unwrap_or(0.0) + 0.12]);
    let mut linha = |a: [f32; 2], b: [f32; 2], cor: Color| {
        let n = (Vec2::from(a).distance(Vec2::from(b)) / 0.75).ceil().clamp(1.0, 400.0) as usize;
        gizmos.linestrip((0..=n).map(|k| k as f32 / n as f32).map(|t| em([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])), cor);
    };
    for a in da_cena(&doc.cena) {
        let cor = if est.escolhida.as_deref() == Some(a.id.as_str()) { Color::srgb(1.0, 0.85, 0.2) } else { Color::srgb(0.95, 0.95, 0.95) };
        for k in 0..a.pontos.len() {
            linha(a.pontos[k], a.pontos[(k + 1) % a.pontos.len()], cor);
        }
    }
    if let Some(p) = desenho {
        let cor = Color::srgb(0.2, 0.85, 1.0);
        for k in 1..p.len() {
            linha(p[k - 1], p[k], cor);
        }
        if p.len() > 2 {
            linha(p[p.len() - 1], p[0], cor.with_alpha(0.35));
        }
        for q in p {
            linha([q[0] - 0.25, q[1]], [q[0] + 0.25, q[1]], cor);
            linha([q[0], q[1] - 0.25], [q[0], q[1] + 0.25], cor);
        }
    }
}

// ================================================================ IA

pub fn ferramenta() -> Value {
    let n = |d: &str| json!({"type": "number", "description": d});
    let jeitos: Vec<&str> = JEITOS.iter().map(|j| j.chave).collect();
    let descricao: Vec<String> = JEITOS.iter().map(|j| format!("{} ({})", j.chave, j.dica)).collect();
    json!({"name": "area_do_chao", "description": format!("Áreas do terreno com quantidades próprias de capim, pedrinhas e folhas (ou sem nada) e plantações em fileiras (campo de milho, trigo, girassol, flores). Fora das áreas vale coisas_no_chao; onde duas se cruzam, vale a última (um caminho no meio do milho = uma área 'nada' por cima). Não nasce no asfalto nem na água nem embaixo de peças. Cria: 'jeito' + contorno ('pontos', ou 'centro' com 'tamanho' ou 'raio'). Muda: 'id' + só os campos dados. Tira: 'id' + remover=true. Sem argumentos, lista. Precisa de terreno. Jeitos: {}.", descricao.join("; ")),
        "inputSchema": {"type": "object", "properties": {
            "id": {"type": "string"}, "remover": {"type": "boolean"}, "nome": {"type": "string"},
            "jeito": {"type": "string", "enum": jeitos},
            "pontos": {"type": "array", "items": {"type": "array"}, "description": "contorno [[x,y],...] no chão, em metros (3 ou mais)"},
            "centro": {"type": "array", "description": "[x,y]"}, "tamanho": {"type": "array", "description": "[largura, fundo] do retângulo em volta do centro"}, "raio": n("círculo em volta do centro"), "giro": n("graus, do retângulo"),
            "capim": n("0 a 2"), "pedras": n("0 a 2"), "folhas": n("0 a 2"), "altura": n("do capim: 0.3 a 4 (1 = normal)"),
            "planta": {"type": ["string", "null"], "enum": ["milho", "milho_seco", "trigo", "girassol", "flores", null]},
            "cheio": n("0 a 1: quanto da plantação nasceu"), "altura_planta": n("0.2 a 2.5 (1 = normal; o milho tem 2,2 m)"), "fileiras": n("graus: 0 = fileiras da esquerda para a direita, 90 = para o fundo")}}})
}

pub fn executar(a: &Value, doc: &mut Doc, registro: &mut Registro) -> Result<Value, String> {
    let mut areas = da_cena(&doc.cena);
    let num = |k: &str| a.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let par = |v: &Value| -> Option<[f32; 2]> { Some([v.get(0)?.as_f64()? as f32, v.get(1)?.as_f64()? as f32]) };
    let id = a.get("id").and_then(|v| v.as_str()).map(String::from);
    let resumo = |x: &Area| {
        let mut v = json!(x);
        v["metros_quadrados"] = json!(x.tamanho().round());
        v
    };
    if a.as_object().is_none_or(|o| o.is_empty()) {
        return Ok(json!({"areas": areas.iter().map(resumo).collect::<Vec<_>>(), "fora_delas": Quanto::da_cena(&doc.cena).json()}));
    }
    if a.get("remover").and_then(|v| v.as_bool()) == Some(true) {
        let id = id.ok_or("falta 'id' (area_do_chao sem argumentos lista)")?;
        let antes = areas.len();
        areas.retain(|x| x.id != id);
        if areas.len() == antes {
            return Err(format!("não existe a área '{id}'"));
        }
        doc.editar(|c| por(c, &areas));
        registro.add(format!("IA apagou a área do chão {id}"));
        return Ok(json!({"apagada": id, "sobraram": areas.len()}));
    }
    let mut contorno: Option<Vec<[f32; 2]>> = match a.get("pontos") {
        Some(v) => Some(v.as_array().map(|l| l.iter().filter_map(par).collect()).unwrap_or_default()),
        None => None,
    };
    if let (None, Some(c)) = (&contorno, a.get("centro").and_then(par)) {
        contorno = Some(if let Some(t) = a.get("tamanho").and_then(par) {
            let g = num("giro").unwrap_or(0.0).to_radians();
            [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].iter().map(|(x, y)| (x * t[0], y * t[1])).map(|(x, y)| [c[0] + x * g.cos() - y * g.sin(), c[1] + x * g.sin() + y * g.cos()]).collect()
        } else {
            let r = num("raio").ok_or("com 'centro', dê 'tamanho' [largura, fundo] ou 'raio'")?;
            (0..24).map(|k| k as f32 / 24.0 * std::f32::consts::TAU).map(|t| [c[0] + r * t.cos(), c[1] + r * t.sin()]).collect()
        });
    }
    if contorno.as_ref().is_some_and(|c| c.len() < 3) {
        return Err("o contorno precisa de 3 pontos [x,y] ou mais".into());
    }
    let jeito = match a.get("jeito").and_then(|v| v.as_str()) {
        Some(j) => Some(JEITOS.iter().find(|x| x.chave == j).ok_or_else(|| format!("não existe o jeito '{j}'"))?),
        None => None,
    };
    let i = match &id {
        Some(id) => areas.iter().position(|x| &x.id == id).ok_or_else(|| format!("não existe a área '{id}'"))?,
        None => {
            let c = contorno.clone().ok_or("para criar, dê o contorno: 'pontos', ou 'centro' com 'tamanho' ou 'raio'")?;
            let novo = id_novo(&areas);
            areas.push(jeito.unwrap_or(&JEITOS[0]).area(novo, c));
            areas.len() - 1
        }
    };
    let x = &mut areas[i];
    if let (Some(j), true) = (jeito, id.is_some()) {
        *x = Area { fileiras: x.fileiras, ..j.area(x.id.clone(), x.pontos.clone()) };
    }
    if let (Some(c), true) = (contorno, id.is_some()) {
        x.pontos = c.into_iter().map(|p| p.map(arredonda)).collect();
    }
    if let Some(n) = a.get("nome").and_then(|v| v.as_str()) {
        x.nome = n.into();
    }
    for (k, v) in [("capim", &mut x.capim), ("pedras", &mut x.pedras), ("folhas", &mut x.folhas), ("altura", &mut x.altura), ("cheio", &mut x.cheio), ("altura_planta", &mut x.altura_planta), ("fileiras", &mut x.fileiras)] {
        if let Some(n) = num(k) {
            *v = n;
        }
    }
    if let Some(p) = a.get("planta") {
        x.planta = p.as_str().map(String::from);
    }
    x.arrumar();
    let mut r = resumo(x);
    registro.add(format!("IA fez a área do chão {} ({:.0} m²)", x.nome, x.tamanho()));
    doc.editar(|c| por(c, &areas));
    if !doc.cena.mundo.pecas.iter().any(crate::cenarios::eh_terreno) {
        r["aviso"] = json!("a cena não tem terreno: nada aparece até criar_terreno");
    }
    Ok(r)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn area_sabe_o_que_esta_dentro() {
        let a = JEITOS[5].area("area1".into(), vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]]);
        assert_eq!(a.planta.as_deref(), Some("milho"));
        assert!(a.dentro(5.0, 2.0) && !a.dentro(5.0, 6.0) && !a.dentro(-1.0, 2.0));
        assert!((a.tamanho() - 50.0).abs() < 1e-3);
        // o que vai para o arquivo volta igual
        let mut c = Cena::default();
        por(&mut c, &[a.clone()]);
        assert_eq!(da_cena(&c), vec![a]);
        por(&mut c, &[]);
        assert!(!c.mundo.extra.contains_key("areas_do_chao"));
    }

    #[test]
    fn todas_as_plantas_existem() {
        for j in JEITOS {
            assert!(j.planta.is_none_or(|p| plantas().contains_key(p)), "{}", j.chave);
        }
        for (n, p) in plantas() {
            assert!(p.de_perto.len() == 6 && p.de_longe.len() == 6 && p.altura > 0.2, "{n}");
            assert!(p.de_perto.iter().chain(&p.de_longe).flatten().all(|t| (t[9] as usize) < p.cores.len()));
            assert!(NOMES_DAS_PLANTAS.iter().any(|x| x.0 == n));
        }
    }

    #[test]
    fn dois_cantos_fazem_um_retangulo_e_refazer_guarda_os_ajustes() {
        let (mut doc, mut reg) = (Doc::novo(Cena::default(), "teste.cena".into()), Registro::default());
        let milho = JEITOS.iter().position(|j| j.chave == "milho").unwrap();
        assert!(terminar(&mut doc, &mut reg, milho, None, vec![[1.0, 1.0]]).is_none());
        let id = terminar(&mut doc, &mut reg, milho, None, vec![[0.0, 0.0], [10.0, 4.0]]).unwrap();
        let mut a = da_cena(&doc.cena);
        assert!((a[0].tamanho() - 40.0).abs() < 1e-3 && a[0].planta.as_deref() == Some("milho"));
        a[0].altura_planta = 1.5;
        doc.editar(|c| por(c, &a));
        terminar(&mut doc, &mut reg, 0, Some(id), vec![[0.0, 0.0], [5.0, 0.0], [0.0, 5.0]]).unwrap();
        let a = da_cena(&doc.cena);
        assert!(a.len() == 1 && (a[0].tamanho() - 12.5).abs() < 1e-3 && a[0].altura_planta == 1.5 && a[0].planta.is_some());
    }
}
