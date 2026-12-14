//! Estilo da imagem: pixel art (poucos tons, pontilhado, "pixels" grandes), contorno de desenho e cartoon
//! (cores vivas, luz em faixas, sombra colorida e contorno).
//! É um filtro por cima da imagem pronta da câmera: vale na janela, na foto da IA e no vídeo gravado.
//! O Blender não usa. Fica guardado na cena em `mundo.extra["estilo"]`.

use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::ecs::schedule::{IntoScheduleConfigs, ScheduleConfigs};
use bevy::ecs::system::BoxedSystem;
use bevy::prelude::*;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;
use bevy_egui::egui;
use serde_json::{json, Map, Value};

use crate::cena::Cena;
use crate::estado::{Doc, Registro};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Modo {
    #[default]
    Normal,
    Pixel,
    Desenho,
    PixelDesenho,
    Cartoon,
}

impl Modo {
    pub const TODOS: [Modo; 5] = [Modo::Normal, Modo::Pixel, Modo::Desenho, Modo::PixelDesenho, Modo::Cartoon];
    pub fn chave(self) -> &'static str {
        match self {
            Modo::Normal => "normal",
            Modo::Pixel => "pixel",
            Modo::Desenho => "desenho",
            Modo::PixelDesenho => "pixel_desenho",
            Modo::Cartoon => "cartoon",
        }
    }
    fn de(s: &str) -> Option<Modo> {
        Modo::TODOS.into_iter().find(|m| m.chave() == s)
    }
    fn tem_pixel(self) -> bool {
        matches!(self, Modo::Pixel | Modo::PixelDesenho)
    }
    fn tem_contorno(self) -> bool {
        matches!(self, Modo::Desenho | Modo::PixelDesenho | Modo::Cartoon)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Estilo {
    pub modo: Modo,
    /// "Pixels" na altura da imagem (menos = pixels maiores).
    pub linhas: f32,
    /// Tons de claro e escuro (a cor de cada coisa também fica com poucos passos).
    pub tons: u32,
    /// Força do contorno, 0 a 1.
    pub contorno: f32,
    /// Pontilhado entre os tons, 0 a 1.
    pub pontilhado: f32,
    /// Cartoon: força das cores (1 = como está, 1.35 = vivas).
    pub saturacao: f32,
    /// Cartoon: luz em faixas, como desenho animado (0 = luz lisa, 1 = faixas marcadas).
    pub faixas: f32,
    /// Cartoon: sombra puxada para o azul e luz para o dourado (0 = neutro, 1 = forte).
    pub calor: f32,
}

impl Default for Estilo {
    fn default() -> Self {
        Estilo { modo: Modo::Normal, linhas: 180.0, tons: 8, contorno: 1.0, pontilhado: 0.35, saturacao: 1.35, faixas: 0.6, calor: 0.5 }
    }
}

impl Estilo {
    fn limpo(mut self) -> Self {
        self.linhas = self.linhas.clamp(60.0, 720.0).round();
        self.tons = self.tons.clamp(3, 16);
        self.contorno = self.contorno.clamp(0.0, 1.0);
        self.pontilhado = self.pontilhado.clamp(0.0, 1.0);
        self.saturacao = self.saturacao.clamp(0.0, 2.5);
        self.faixas = self.faixas.clamp(0.0, 1.0);
        self.calor = self.calor.clamp(0.0, 1.0);
        self
    }
    pub fn json(&self) -> Value {
        let r = |v: f32| (v as f64 * 100.0).round() / 100.0;
        json!({"modo": self.modo.chave(), "linhas": self.linhas, "tons": self.tons, "contorno": r(self.contorno), "pontilhado": r(self.pontilhado),
               "saturacao": r(self.saturacao), "faixas": r(self.faixas), "calor": r(self.calor)})
    }
    /// O que vai para o filtro da câmera (None = sem filtro).
    fn filtro(&self) -> Option<FiltroEstilo> {
        if self.modo == Modo::Normal {
            return None;
        }
        let pixel = self.modo.tem_pixel();
        let cartoon = self.modo == Modo::Cartoon;
        Some(FiltroEstilo {
            linhas: if pixel { self.linhas } else { 0.0 },
            niveis: if pixel { self.tons as f32 } else { 0.0 },
            contorno: if self.modo.tem_contorno() { self.contorno } else { 0.0 },
            pontilhado: if pixel { self.pontilhado } else { 0.0 },
            saturacao: if cartoon { self.saturacao } else { 1.0 },
            faixas: if cartoon { self.faixas } else { 0.0 },
            calor: if cartoon { self.calor } else { 0.0 },
            _folga: 0.0,
        })
    }
}

pub fn da_cena(cena: &Cena) -> Estilo {
    let mut e = Estilo::default();
    if let Some(g) = cena.mundo.extra.get("estilo").and_then(|v| v.as_object()) {
        let num = |k: &str| g.get(k).and_then(|v| v.as_f64());
        if let Some(m) = g.get("modo").and_then(|v| v.as_str()).and_then(Modo::de) { e.modo = m }
        if let Some(v) = num("linhas") { e.linhas = v as f32 }
        if let Some(v) = num("tons") { e.tons = v.round().max(0.0) as u32 }
        if let Some(v) = num("contorno") { e.contorno = v as f32 }
        if let Some(v) = num("pontilhado") { e.pontilhado = v as f32 }
        if let Some(v) = num("saturacao") { e.saturacao = v as f32 }
        if let Some(v) = num("faixas") { e.faixas = v as f32 }
        if let Some(v) = num("calor") { e.calor = v as f32 }
    }
    e.limpo()
}

/// Guarda na cena só o que é diferente do padrão (padrão de volta = tira a chave).
pub fn guardar(cena: &mut Cena, e: Estilo) {
    let e = e.limpo();
    let p = Estilo::default();
    let mut m = Map::new();
    if e.modo != p.modo { m.insert("modo".into(), json!(e.modo.chave())); }
    if e.linhas != p.linhas { m.insert("linhas".into(), json!(e.linhas)); }
    if e.tons != p.tons { m.insert("tons".into(), json!(e.tons)); }
    if (e.contorno - p.contorno).abs() > 1e-3 { m.insert("contorno".into(), json!((e.contorno as f64 * 100.0).round() / 100.0)); }
    if (e.pontilhado - p.pontilhado).abs() > 1e-3 { m.insert("pontilhado".into(), json!((e.pontilhado as f64 * 100.0).round() / 100.0)); }
    let r = |v: f32| json!((v as f64 * 100.0).round() / 100.0);
    if (e.saturacao - p.saturacao).abs() > 1e-3 { m.insert("saturacao".into(), r(e.saturacao)); }
    if (e.faixas - p.faixas).abs() > 1e-3 { m.insert("faixas".into(), r(e.faixas)); }
    if (e.calor - p.calor).abs() > 1e-3 { m.insert("calor".into(), r(e.calor)); }
    if m.is_empty() {
        cena.mundo.extra.remove("estilo");
    } else {
        cena.mundo.extra.insert("estilo".into(), Value::Object(m));
    }
}

// ================================================================ filtro na câmera

#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default, PartialEq, Debug)]
#[extract_app(bevy::render::RenderApp)]
pub struct FiltroEstilo {
    linhas: f32,
    niveis: f32,
    contorno: f32,
    pontilhado: f32,
    saturacao: f32,
    faixas: f32,
    calor: f32,
    // completa 8 números (o buffer do shader anda de 16 em 16 bytes)
    _folga: f32,
}

impl FullscreenMaterial for FiltroEstilo {
    fn fragment_shader() -> ShaderRef {
        "embedded://criador_cena/estilo.wgsl".into()
    }
    // depois das cores finais e das bordas lisas: senão o liso borra os pixels
    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system
            .in_set(bevy::core_pipeline::Core3dSystems::PostProcess)
            .after(bevy::core_pipeline::tonemapping::tonemapping)
            .after(bevy::anti_alias::smaa::smaa)
    }
}

/// Há quantos quadros o filtro está certo em todas as câmeras. A gravação espera ele assentar antes do
/// primeiro quadro: a câmera nova precisa montar o filtro (na primeira vez, o Bevy ainda compila o shader).
#[derive(Resource, Default)]
pub struct FiltroAssentado(pub u32);

impl FiltroAssentado {
    pub fn pronto(&self) -> bool {
        self.0 >= 150
    }
}

pub fn registrar(app: &mut App) {
    bevy::asset::embedded_asset!(app, "estilo.wgsl");
    app.init_resource::<FiltroAssentado>();
    app.add_plugins(FullscreenMaterialPlugin::<FiltroEstilo>::default())
        .add_systems(Update, aplicar);
}

type Cameras = Or<(With<crate::construir::CameraPrincipal>, With<crate::mcp::CameraFoto>, With<crate::gravar::CameraGravacao>)>;

/// Põe, muda ou tira o filtro das câmeras da janela, da foto e da gravação.
///
/// Cuidado (Bevy 0.20): o filtro guarda a ligação com o buffer dos ajustes de cada câmera e não a refaz
/// quando o buffer cresce. Se uma câmera NOVA (a da gravação) ganha o filtro enquanto outras já têm, o buffer
/// cresce, as ligações velhas estouram e o programa fecha. Por isso, quando falta o filtro em alguma câmera,
/// ele sai de todas por um quadro e volta em todas juntas (as ligações nascem de novo, com o buffer certo).
fn aplicar(mut commands: Commands, doc: Res<Doc>, cameras: Query<(Entity, Option<&FiltroEstilo>), Cameras>, mut assentado: ResMut<FiltroAssentado>) {
    let quero = da_cena(&doc.cena).filtro();
    // conta há quantos quadros todas as câmeras estão com o filtro certo (sem estilo = sempre pronto)
    let todas_certas = quero.is_none_or(|q| cameras.iter().all(|(_, t)| t == Some(&q)));
    assentado.0 = if quero.is_none() { u32::MAX } else if todas_certas { assentado.0.saturating_add(1) } else { 0 };
    let Some(q) = quero else {
        for (e, tem) in &cameras {
            if tem.is_some() {
                commands.entity(e).remove::<FiltroEstilo>();
            }
        }
        return;
    };
    let falta = cameras.iter().any(|(_, t)| t.is_none());
    let alguma = cameras.iter().any(|(_, t)| t.is_some());
    if falta && alguma {
        for (e, tem) in &cameras {
            if tem.is_some() {
                commands.entity(e).remove::<FiltroEstilo>();
            }
        }
        return;
    }
    for (e, tem) in &cameras {
        if tem != Some(&q) {
            commands.entity(e).insert(q);
        }
    }
}

// ================================================================ faixa de cima

/// Grupo "Estilo" da faixa: os quatro jeitos e o tamanho do pixel.
pub fn faixa(ui: &mut egui::Ui, doc: &mut Doc) {
    use crate::inicio::{botao, grupo, icone};
    let atual = da_cena(&doc.cena);
    let mut e = atual;
    grupo(ui, "Estilo", |ui| {
        let opcoes = [
            (Modo::Normal, icone::IMAGE, "Normal", "a imagem como ela é"),
            (Modo::Pixel, icone::GRID_FOUR, "Pixel", "pixel art: pixels grandes, poucos tons e pontilhado (vale na janela, na foto e no vídeo)"),
            (Modo::Desenho, icone::PEN_NIB, "Desenho", "contorno de tinta em volta das coisas, como desenho animado"),
            (Modo::PixelDesenho, icone::PAINT_BRUSH, "Pixel + linha", "pixel art com contorno de tinta"),
            (Modo::Cartoon, icone::PALETTE, "Cartoon", "desenho animado: cores vivas, luz em faixas, sombra azulada e contorno de tinta"),
        ];
        for (m, ic, nome, dica) in opcoes {
            if botao(ui, ic, nome, dica, atual.modo == m).clicked() {
                e.modo = m;
            }
        }
        if atual.modo.tem_pixel() {
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("pixels na altura").size(10.5).weak());
                let r = ui.add(egui::DragValue::new(&mut e.linhas).range(60.0..=720.0).speed(2.0))
                    .on_hover_text("menos = pixels maiores (180 é um jogo antigo; 360 é mais fino)");
                if r.drag_started() {
                    doc.marcar_desfazer();
                }
                egui::ComboBox::from_id_salt("estilo_tons").selected_text(format!("{} tons", e.tons)).width(90.0).show_ui(ui, |ui| {
                    for n in [4u32, 6, 8, 12, 16] {
                        ui.selectable_value(&mut e.tons, n, format!("{n} tons"));
                    }
                }).response.on_hover_text("quantos passos de claro para escuro: menos = mais cara de jogo antigo");
            });
        }
        if atual.modo == Modo::Cartoon {
            ui.vertical(|ui| {
                ui.add_space(4.0);
                let mut arrasto = |ui: &mut egui::Ui, nome: &str, v: &mut f32, faixa: std::ops::RangeInclusive<f32>, dica: &str| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(nome).size(10.5).weak());
                        let r = ui.add(egui::DragValue::new(v).range(faixa).speed(0.01).fixed_decimals(2)).on_hover_text(dica);
                        if r.drag_started() {
                            doc.marcar_desfazer();
                        }
                    });
                };
                arrasto(ui, "cores", &mut e.saturacao, 0.0..=2.5, "força das cores: 1 = como está, 1.35 = vivas");
                arrasto(ui, "faixas", &mut e.faixas, 0.0..=1.0, "luz em faixas de desenho: 0 = lisa, 1 = marcada");
                arrasto(ui, "calor", &mut e.calor, 0.0..=1.0, "sombra azulada e luz dourada: 0 = neutro, 1 = forte");
                arrasto(ui, "linha", &mut e.contorno, 0.0..=1.0, "força do contorno de tinta");
            });
        }
    });
    if e != atual {
        if e.modo != atual.modo || e.tons != atual.tons {
            doc.editar(|c| guardar(c, e));
        } else {
            doc.mexer(|c| guardar(c, e));
        }
    }
}

// ================================================================ IA

pub fn ferramentas() -> Value {
    json!([
        {"name":"estilo","description":"Estilo da imagem desta cena (vale na janela, na foto e no vídeo gravado pelo Criador; o Blender não usa). Sem argumentos mostra o atual. Só muda o que vier. modo: 'normal', 'pixel' (pixel art: pixels grandes, poucos tons, pontilhado), 'desenho' (contorno de tinta), 'pixel_desenho' (os dois) ou 'cartoon' (desenho animado: cores vivas, luz em faixas, sombra azulada e contorno; combine com a paleta 'cartoon' do terreno e um clima quente). Confira com foto depois de mudar.",
         "inputSchema":{"type":"object","properties":{
            "modo":{"type":"string","enum":["normal","pixel","desenho","pixel_desenho","cartoon"]},
            "linhas":{"type":"number","description":"pixels na altura da imagem, 60 a 720 (padrão 180; menos = pixels maiores)"},
            "tons":{"type":"number","description":"passos de claro para escuro, 3 a 16 (padrão 8; menos = mais cara de jogo antigo)"},
            "contorno":{"type":"number","description":"força do contorno, 0 a 1 (padrão 1)"},
            "pontilhado":{"type":"number","description":"pontilhado entre os tons, 0 a 1 (padrão 0.35; 0 = chapado)"},
            "saturacao":{"type":"number","description":"cartoon: força das cores, 0 a 2.5 (padrão 1.35; 1 = como está)"},
            "faixas":{"type":"number","description":"cartoon: luz em faixas de desenho, 0 a 1 (padrão 0.6; 0 = lisa)"},
            "calor":{"type":"number","description":"cartoon: sombra azulada e luz dourada, 0 a 1 (padrão 0.5)"},
            "padrao":{"type":"boolean","description":"volta ao normal"}}}},
    ])
}

pub fn executar(a: &Value, doc: &mut Doc, registro: &mut Registro) -> Result<Value, String> {
    let antes = da_cena(&doc.cena);
    let mut e = if a.get("padrao").and_then(|v| v.as_bool()) == Some(true) { Estilo::default() } else { antes };
    if let Some(m) = a.get("modo").and_then(|v| v.as_str()) {
        e.modo = Modo::de(m).ok_or_else(|| format!("modo '{m}' não existe; use normal, pixel, desenho, pixel_desenho ou cartoon"))?;
    }
    let num = |k: &str| a.get(k).and_then(|v| v.as_f64());
    if let Some(v) = num("linhas") { e.linhas = v as f32 }
    if let Some(v) = num("tons") { e.tons = v.round().max(0.0) as u32 }
    if let Some(v) = num("contorno") { e.contorno = v as f32 }
    if let Some(v) = num("pontilhado") { e.pontilhado = v as f32 }
    if let Some(v) = num("saturacao") { e.saturacao = v as f32 }
    if let Some(v) = num("faixas") { e.faixas = v as f32 }
    if let Some(v) = num("calor") { e.calor = v as f32 }
    let e = e.limpo();
    if e != antes {
        doc.editar(|c| guardar(c, e));
        registro.add(format!("IA mudou o estilo da imagem: {}", e.modo.chave()));
    }
    Ok(json!({"estilo": e.json(), "mudou": e != antes}))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn estilo_guarda_so_o_diferente_e_volta() {
        let mut c = Cena::default();
        let mut e = Estilo::default();
        e.modo = Modo::Pixel;
        e.tons = 6;
        guardar(&mut c, e);
        assert_eq!(c.mundo.extra.get("estilo"), Some(&json!({"modo": "pixel", "tons": 6})));
        assert_eq!(da_cena(&c), e);
        guardar(&mut c, Estilo::default());
        assert!(c.mundo.extra.get("estilo").is_none());
        assert!(Estilo::default().filtro().is_none());
    }
}
