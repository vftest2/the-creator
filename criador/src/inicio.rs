//! A cara do programa: a faixa de funções em cima (abas com botões de ícone, como AutoCAD, Word e Excel)
//! e a tela inicial (Abrir, Novo e os projetos recentes com foto).
//!
//! Os ícones são da biblioteca Phosphor (https://phosphoricons.com, licença MIT), pela crate `egui-phosphor`.
//! As peças daqui são só desenho: quem faz cada ação é o `ui.rs`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use bevy::prelude::*;
use bevy_egui::egui;
pub use egui_phosphor::regular as icone;

use crate::cenarios::{fotografar_para, FotosCenario};
use crate::config::Config;
use crate::estado::Doc;
use crate::mcp::FotosPendentes;

/// Abas da faixa de funções.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Aba {
    #[default]
    Inicio,
    Construir,
    Personagens,
    Direcao,
    Cenario,
    Terreno,
    Blender,
    Unreal,
    Ajuda,
}

pub const ABAS: [(Aba, &str); 9] = [
    (Aba::Inicio, "Início"),
    (Aba::Construir, "Construir"),
    (Aba::Personagens, "Personagens"),
    (Aba::Direcao, "Direção"),
    (Aba::Cenario, "Cenário e clima"),
    (Aba::Terreno, "Terreno"),
    (Aba::Blender, "Blender"),
    (Aba::Unreal, "Unreal"),
    (Aba::Ajuda, "Ajuda"),
];

#[derive(Clone, Debug)]
pub struct Projeto {
    pub caminho: PathBuf,
    pub nome: String,
    pub quando: SystemTime,
    pub tamanho: u64,
    pub foto: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Secao {
    #[default]
    Recentes,
    Aprender,
}

#[derive(Resource)]
pub struct EstadoInicio {
    /// A tela inicial está na frente (o programa abre nela).
    pub aberta: bool,
    pub aba: Aba,
    pub secao: Secao,
    pub busca: String,
    pub por_nome: bool,
    pub em_lista: bool,
    pub projetos: Vec<Projeto>,
    lido: Option<Instant>,
    fontes_postas: bool,
}

impl Default for EstadoInicio {
    fn default() -> Self {
        EstadoInicio {
            // CRIADOR_ABRIR=sem_inicio pula a tela inicial (para testes por foto)
            aberta: !std::env::var("CRIADOR_ABRIR").is_ok_and(|v| v.split(',').any(|j| j.trim() == "sem_inicio")),
            // CRIADOR_ABRIR=aba3 abre já na quarta aba (para testes por foto)
            aba: std::env::var("CRIADOR_ABRIR")
                .ok()
                .and_then(|v| v.split(',').find_map(|j| j.trim().strip_prefix("aba").and_then(|n| n.parse::<usize>().ok())))
                .and_then(|n| ABAS.get(n).map(|a| a.0))
                .unwrap_or(Aba::Inicio),
            secao: Secao::Recentes,
            busca: String::new(),
            por_nome: false,
            em_lista: false,
            projetos: vec![],
            lido: None,
            fontes_postas: false,
        }
    }
}

/// Põe a fonte dos ícones no egui (uma vez).
pub fn por_fontes(ctx: &egui::Context, est: &mut EstadoInicio) {
    if est.fontes_postas {
        return;
    }
    let mut fontes = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fontes, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fontes);
    est.fontes_postas = true;
}

// ================================================================ fotos dos projetos

fn pasta_fotos(config: &Config) -> PathBuf {
    Path::new(&config.pasta_miniaturas).join("cenas")
}

/// Onde fica a foto de um projeto (pelo caminho do arquivo .cena).
pub fn foto_do_projeto(config: &Config, cena: &Path) -> PathBuf {
    let texto = cena.display().to_string().replace('\\', "/").to_lowercase();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in texto.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let nome = cena.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    pasta_fotos(config).join(format!("{nome}-{h:016x}.png"))
}

pub fn listar_projetos(config: &Config) -> Vec<Projeto> {
    let mut v: Vec<Projeto> = std::fs::read_dir(&config.pasta_cenas)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "cena"))
        .filter_map(|p| {
            let m = std::fs::metadata(&p).ok()?;
            let foto = foto_do_projeto(config, &p);
            Some(Projeto {
                nome: p.file_stem()?.to_string_lossy().to_string(),
                quando: m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                tamanho: m.len(),
                foto: foto.exists().then_some(foto),
                caminho: p,
            })
        })
        .collect();
    v.sort_by(|a, b| b.quando.cmp(&a.quando));
    v
}

/// Tira a foto do projeto aberto para a tela inicial: uns segundos depois de abrir e depois de cada vez que salva
/// (no máximo uma por minuto). A foto sai pelo ângulo em que a câmera está.
pub fn fotografar_projeto(
    doc: Res<Doc>,
    config: Res<Config>,
    mut fotos: ResMut<FotosPendentes>,
    para_arquivo: Res<FotosCenario>,
    mut est: ResMut<EstadoInicio>,
    mut visto: Local<Option<(PathBuf, u64)>>,
    mut marcada: Local<Option<Instant>>,
    mut ultima: Local<Option<Instant>>,
) {
    let agora = (doc.caminho.clone(), doc.revisao_salva);
    match visto.as_ref() {
        Some((caminho, _)) if *caminho != agora.0 => {
            // abriu outro projeto: espera os modelos carregarem
            *marcada = Some(Instant::now() + Duration::from_secs(8));
            *ultima = None;
        }
        Some((_, revisao)) if *revisao != agora.1 => {
            if ultima.is_none_or(|u| u.elapsed() > Duration::from_secs(60)) && marcada.is_none() {
                *marcada = Some(Instant::now() + Duration::from_secs(1));
            }
        }
        None => *marcada = Some(Instant::now() + Duration::from_secs(10)),
        _ => {}
    }
    *visto = Some(agora);
    if marcada.is_some_and(|m| Instant::now() >= m) {
        *marcada = None;
        *ultima = Some(Instant::now());
        // cena vazia não ganha foto (ficaria só o chão)
        if !doc.cena.mundo.pecas.is_empty() {
            let destino = foto_do_projeto(&config, &doc.caminho);
            if let Some(p) = destino.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            fotografar_para(destino, &mut fotos, &para_arquivo);
            est.lido = None;
        }
    }
}

// ================================================================ peças da faixa

/// Botão grande da faixa: ícone em cima, nome embaixo. `ligado` pinta o fundo (janela aberta, opção ativa).
pub fn botao(ui: &mut egui::Ui, icone: &str, texto: &str, dica: &str, ligado: bool) -> egui::Response {
    let fonte_texto = egui::FontId::proportional(11.5);
    let fonte_icone = egui::FontId::proportional(25.0);
    let ativo = ui.is_enabled();
    let cor = if ativo { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
    let letras = ui.painter().layout_no_wrap(texto.to_string(), fonte_texto.clone(), cor);
    let largura = (letras.size().x + 14.0).max(52.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(largura, 54.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let fundo = if ligado {
            ui.visuals().selection.bg_fill.gamma_multiply(0.55)
        } else if resp.is_pointer_button_down_on() {
            ui.visuals().widgets.active.bg_fill
        } else if resp.hovered() && ativo {
            ui.visuals().widgets.hovered.bg_fill
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 5.0, fundo);
        ui.painter().text(egui::pos2(rect.center().x, rect.top() + 19.0), egui::Align2::CENTER_CENTER, icone, fonte_icone, cor);
        ui.painter().galley(egui::pos2(rect.center().x - letras.size().x * 0.5, rect.bottom() - 18.0), letras, cor);
    }
    if dica.is_empty() { resp } else { resp.on_hover_text(dica) }
}

/// Um grupo da faixa: os botões em linha e o nome do grupo embaixo, com um risco separando do próximo.
pub fn grupo(ui: &mut egui::Ui, titulo: &str, conteudo: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.set_height(74.0);
        let linha = ui.horizontal(|ui| {
            ui.set_height(56.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            conteudo(ui);
        });
        // o nome do grupo fica centrado na largura dos botões (sem tomar a faixa inteira)
        let largura = linha.response.rect.width().max(40.0);
        ui.allocate_ui_with_layout(egui::vec2(largura, 14.0), egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(titulo).size(10.5).weak()).extend());
        });
    });
    ui.separator();
}

// ================================================================ tela inicial

#[derive(Default)]
pub struct Pedidos {
    pub abrir: Option<PathBuf>,
    pub abrir_dialogo: bool,
    pub novo: bool,
    pub cenarios: bool,
    pub continuar: bool,
    pub guia: Option<&'static str>,
    pub pasta: bool,
}

fn quando_em_texto(q: SystemTime) -> String {
    let Ok(d) = SystemTime::now().duration_since(q) else { return String::new() };
    let s = d.as_secs();
    match s {
        0..=89 => "agora há pouco".into(),
        90..=5399 => format!("há {} min", (s + 30) / 60),
        5400..=86_399 => format!("há {} h", (s + 1800) / 3600),
        86_400..=172_799 => "ontem".into(),
        _ => format!("há {} dias", s / 86_400),
    }
}

fn textura(foto: &Path, mini: &mut crate::miniaturas::Miniaturas, asset_server: &AssetServer, contexts: &mut bevy_egui::EguiContexts) -> Option<egui::TextureId> {
    let quando = std::fs::metadata(foto).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let chave = format!("projeto:{}:{quando}", foto.display());
    if let Some((_, t)) = mini.texturas.get(&chave) {
        return Some(*t);
    }
    let h: Handle<Image> = asset_server.load(foto.display().to_string().replace('\\', "/"));
    let t = contexts.add_image(bevy_egui::EguiTextureHandle::Strong(h.clone()));
    mini.texturas.insert(chave, (h, t));
    Some(t)
}

/// A tela inicial inteira (ocupa tudo abaixo da faixa). Devolve o que a pessoa pediu.
#[allow(clippy::too_many_arguments)]
pub fn tela(
    ui: &mut egui::Ui,
    est: &mut EstadoInicio,
    config: &Config,
    aberto: &Path,
    mini: &mut crate::miniaturas::Miniaturas,
    asset_server: &AssetServer,
    contexts: &mut bevy_egui::EguiContexts,
) -> Pedidos {
    let mut pedidos = Pedidos::default();
    if est.lido.is_none_or(|l| l.elapsed() > Duration::from_secs(4)) {
        est.projetos = listar_projetos(config);
        est.lido = Some(Instant::now());
    }
    let escuro = egui::Color32::from_rgb(30, 33, 40);
    let mais_escuro = egui::Color32::from_rgb(24, 26, 32);
    let area = ui.available_rect_before_wrap();
    ui.painter().rect_filled(area, 0.0, escuro);
    let largura_lado = 250.0;
    let lado = egui::Rect::from_min_size(area.min, egui::vec2(largura_lado, area.height()));
    let meio = egui::Rect::from_min_max(egui::pos2(area.min.x + largura_lado, area.min.y), area.max);
    ui.painter().rect_filled(lado, 0.0, mais_escuro);

    // ---------------- coluna da esquerda
    ui.scope_builder(egui::UiBuilder::new().max_rect(lado.shrink2(egui::vec2(22.0, 22.0))), |ui| {
        ui.label(egui::RichText::new("Criador de Cena 3D").size(17.0).strong());
        ui.add_space(14.0);
        let grande = |ui: &mut egui::Ui, ic: &str, texto: &str| ui.add_sized([largura_lado - 44.0, 38.0], egui::Button::new(egui::RichText::new(format!("{ic}   {texto}")).size(15.0)));
        if grande(ui, icone::FOLDER_OPEN, "Abrir…").on_hover_text("escolher um arquivo .cena no computador").clicked() {
            pedidos.abrir_dialogo = true;
        }
        ui.add_space(4.0);
        if grande(ui, icone::FILE_PLUS, "Novo").on_hover_text("começar uma cena vazia").clicked() {
            pedidos.novo = true;
        }
        ui.add_space(4.0);
        if grande(ui, icone::MOUNTAINS, "Cenário pronto…").on_hover_text("começar de um lugar pronto: floresta, vila, cidade, kits").clicked() {
            pedidos.cenarios = true;
        }
        ui.add_space(18.0);
        for (s, ic, nome) in [(Secao::Recentes, icone::CLOCK, "Recente"), (Secao::Aprender, icone::GRADUATION_CAP, "Aprendizagem")] {
            let marcado = est.secao == s;
            let r = ui.add_sized([largura_lado - 44.0, 32.0], egui::Button::selectable(marcado, egui::RichText::new(format!("{ic}   {nome}")).size(14.0)));
            if r.clicked() {
                est.secao = s;
            }
        }
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(8.0);
        for (ic, nome, qual) in [(icone::BOOK_OPEN, "Guia do programa", "LEIA-ME.md"), (icone::MAP_TRIFOLD, "Guia de cenários", "CENARIOS.md"), (icone::LIST, "O plano do projeto", "PLANO.md")] {
            if ui.link(format!("{ic}  {nome}")).clicked() {
                pedidos.guia = Some(qual);
            }
            ui.add_space(3.0);
        }
        if ui.link(format!("{}  Pasta das cenas", icone::FOLDER)).clicked() {
            pedidos.pasta = true;
        }
    });

    // ---------------- parte do meio
    ui.scope_builder(egui::UiBuilder::new().max_rect(meio.shrink2(egui::vec2(34.0, 24.0))), |ui| {
        if est.secao == Secao::Aprender {
            ui.label(egui::RichText::new("Aprendizagem").size(22.0));
            ui.add_space(10.0);
            for (ic, titulo, texto) in [
                (icone::CUBE, "Construir", "Escolha uma peça no catálogo (à esquerda) e clique na cena. R gira, as pontas encaixam, as bolinhas das pontas esticam."),
                (icone::MOUNTAINS, "Cenário e clima", "Abra um lugar pronto em Cenários, ou peça à IA um terreno com floresta e rua. Em Clima escolha a hora do dia, chuva, luzes e névoa."),
                (icone::USERS, "Personagens", "Crie a ficha (corpo, cores, roupa), ponha na cena e escolha a pose. Instalar rosto e movimentos dá expressões e a boca na fala."),
                (icone::FILM_SLATE, "Direção", "Cada plano tem a câmera no tempo, o que cada personagem faz, efeitos e falas. Conferir mostra o que falta antes do render."),
                (icone::UPLOAD_SIMPLE, "Blender", "Mandar para o Blender monta a cena lá num arquivo novo, com clima, luzes, chuva e animação. O original nunca é sobrescrito."),
                (icone::ROBOT, "IA junto", "Copie o endereço em Início › IA e ligue o Claude: ele vê a cena, põe peças, monta lugares e tira fotos para conferir."),
            ] {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(ic).size(26.0));
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(titulo).size(15.0).strong());
                        ui.label(egui::RichText::new(texto).weak());
                    });
                });
                ui.add_space(10.0);
            }
            return;
        }
        ui.label(egui::RichText::new("Recente").size(22.0));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.selectable_label(est.em_lista, egui::RichText::new(icone::LIST).size(17.0)).on_hover_text("ver em lista").clicked() {
                est.em_lista = true;
            }
            if ui.selectable_label(!est.em_lista, egui::RichText::new(icone::SQUARES_FOUR).size(17.0)).on_hover_text("ver em cartões").clicked() {
                est.em_lista = false;
            }
            ui.label("Classificar por");
            egui::ComboBox::from_id_salt("ordem-projetos").selected_text(if est.por_nome { "Nome" } else { "Aberto por último" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut est.por_nome, false, "Aberto por último");
                ui.selectable_value(&mut est.por_nome, true, "Nome");
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut est.busca).hint_text("Pesquisa").desired_width(220.0));
                ui.label(icone::MAGNIFYING_GLASS);
            });
        });
        ui.add_space(10.0);
        let busca = est.busca.to_lowercase();
        let mut visiveis: Vec<Projeto> = est.projetos.iter().filter(|p| busca.is_empty() || p.nome.to_lowercase().contains(&busca)).cloned().collect();
        if est.por_nome {
            visiveis.sort_by(|a, b| a.nome.to_lowercase().cmp(&b.nome.to_lowercase()));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if visiveis.is_empty() {
                ui.weak("Nenhum projeto aqui ainda. Clique em Novo, ou comece de um Cenário pronto.");
            }
            if est.em_lista {
                for p in &visiveis {
                    let eh_o_aberto = p.caminho == aberto;
                    ui.horizontal(|ui| {
                        let texto = format!("{}   {}", icone::CUBE, p.nome);
                        if ui.add_sized([360.0, 26.0], egui::Button::selectable(eh_o_aberto, texto)).on_hover_text(p.caminho.display().to_string()).clicked() {
                            if eh_o_aberto { pedidos.continuar = true } else { pedidos.abrir = Some(p.caminho.clone()) }
                        }
                        ui.weak(quando_em_texto(p.quando));
                        ui.weak(format!("· {} KB", p.tamanho.div_ceil(1024)));
                    });
                }
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(16.0, 16.0);
                for p in &visiveis {
                    let eh_o_aberto = p.caminho == aberto;
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(208.0, 196.0), egui::Sense::click());
                    let resp = resp.on_hover_text(p.caminho.display().to_string());
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let fundo = if resp.hovered() { egui::Color32::from_rgb(58, 64, 78) } else { egui::Color32::from_rgb(44, 48, 58) };
                    ui.painter().rect_filled(rect, 6.0, fundo);
                    if eh_o_aberto {
                        ui.painter().rect_stroke(rect, 6.0, egui::Stroke::new(2.0, ui.visuals().selection.bg_fill), egui::StrokeKind::Inside);
                    }
                    let foto = egui::Rect::from_min_size(rect.min + egui::vec2(4.0, 4.0), egui::vec2(200.0, 112.0));
                    match p.foto.as_ref().and_then(|f| textura(f, mini, asset_server, contexts)) {
                        Some(t) => {
                            ui.painter().image(t, foto, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                        }
                        None => {
                            ui.painter().rect_filled(foto, 4.0, egui::Color32::from_rgb(30, 33, 40));
                            ui.painter().text(foto.center(), egui::Align2::CENTER_CENTER, icone::CUBE, egui::FontId::proportional(40.0), egui::Color32::from_gray(90));
                        }
                    }
                    let nome = ui.painter().layout(p.nome.clone(), egui::FontId::proportional(14.5), ui.visuals().strong_text_color(), 192.0);
                    ui.painter().with_clip_rect(rect.shrink(4.0)).galley(rect.min + egui::vec2(10.0, 124.0), nome, ui.visuals().strong_text_color());
                    let quando = if eh_o_aberto { format!("{}  aberto agora", icone::BROADCAST) } else { quando_em_texto(p.quando) };
                    ui.painter().text(rect.min + egui::vec2(10.0, 174.0), egui::Align2::LEFT_CENTER, quando, egui::FontId::proportional(12.0), ui.visuals().weak_text_color());
                    if resp.clicked() {
                        if eh_o_aberto { pedidos.continuar = true } else { pedidos.abrir = Some(p.caminho.clone()) }
                    }
                }
            });
        });
    });
    pedidos
}

/// Abre um arquivo ou uma pasta com o programa de costume do Windows.
pub fn abrir_no_windows(caminho: &Path) {
    let _ = std::process::Command::new("explorer").arg(caminho).spawn();
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn foto_do_projeto_nao_depende_de_barra_nem_de_maiuscula() {
        let c = Config::default();
        let a = foto_do_projeto(&c, Path::new(r"D:\Dev\cenas\Lucas-Posto.cena"));
        let b = foto_do_projeto(&c, Path::new("d:/dev/cenas/lucas-posto.cena"));
        assert_eq!(a.file_name().unwrap().to_string_lossy().to_lowercase(), b.file_name().unwrap().to_string_lossy().to_lowercase());
        assert_ne!(a, foto_do_projeto(&c, Path::new(r"D:\Dev\outras\Lucas-Posto.cena")));
        assert!(a.display().to_string().ends_with(".png"));
    }

    #[test]
    fn tempo_em_palavras() {
        let agora = SystemTime::now();
        assert_eq!(quando_em_texto(agora), "agora há pouco");
        assert_eq!(quando_em_texto(agora - Duration::from_secs(600)), "há 10 min");
        assert_eq!(quando_em_texto(agora - Duration::from_secs(3 * 3600)), "há 3 h");
        assert_eq!(quando_em_texto(agora - Duration::from_secs(30 * 3600)), "ontem");
        assert_eq!(quando_em_texto(agora - Duration::from_secs(5 * 86_400)), "há 5 dias");
    }
}
