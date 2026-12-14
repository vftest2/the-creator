//! Imagem caprichada: luz e sombra melhores na janela, na foto e no vídeo gravado.
//!
//! - Sombras do sol mais nítidas (mapa 4096, cascatas mais curtas perto da câmera) e com borda suave.
//! - Sombra de contato: pés, rodas e objetos encostados ficam presos no chão.
//! - Oclusão de ambiente (SSAO): cantos, frestas e o encontro das coisas escurecem como na vida real.
//! - Luz do céu: em vez de uma luz chapada vinda de todo lado, a luz do ambiente vem do céu (de cima, na cor
//!   dele) e fica mais escura de baixo (o chão devolve pouco). Os volumes ganham forma e os brilhos refletem o céu.
//! - Bordas lisas (SMAA).
//!
//! Cada cena guarda o seu ajuste (`mundo.imagem`): claridade das partes na sombra, força dos cantos escuros,
//! quanto da luz vem do céu e a sombra de contato. Muda na janela Clima e luzes ou pela IA (ferramenta `imagem`).
//! Tudo pode ser desligado em `config.json` com `imagem_caprichada: false` (volta à imagem de antes).

use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::asset::RenderAssetUsages;
use bevy::camera::Hdr;
use bevy::post_process::bloom::Bloom;
use bevy::light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, GeneratedEnvironmentMapLight, ShadowFilteringMethod};
use bevy::core_pipeline::prepass::DeferredPrepass;
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel, ScreenSpaceReflections};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension};

use serde_json::{json, Map, Value};

use crate::cena::Cena;
use crate::config::{cor_hex, Config};
use crate::estado::Doc;

/// O ajuste da imagem de uma cena.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AjusteImagem {
    /// Multiplica a luz do ambiente (o que clareia as partes na sombra): 1 = a do clima.
    pub claridade: f32,
    /// Cantos e frestas escurecidos: 0 = sem, 1 = fortes.
    pub cantos: f32,
    /// Quanto da luz do ambiente vem do céu (de cima): 0 = igual de todo lado (chapado), 1 = toda do céu.
    pub luz_do_ceu: f32,
    /// Sombra de contato (pés e objetos presos no chão).
    pub contato: bool,
    /// Brilho em volta das luzes (postes, faróis, neon): 0 = sem, 1 = forte. None = sozinho: liga de noite.
    pub brilho: Option<f32>,
    /// Reflexo no chão molhado (só aparece quando o clima tem "molhado"). Experimental: desligado de padrão,
    /// porque muda as cores da cena, suja a imagem em alguns lugares e reflete pouco.
    pub reflexo: bool,
}

impl Default for AjusteImagem {
    fn default() -> Self {
        AjusteImagem { claridade: 1.3, cantos: 0.45, luz_do_ceu: 0.8, contato: true, brilho: None, reflexo: false }
    }
}

/// O reflexo só liga com o chão molhado de verdade e a imagem caprichada.
pub fn reflexo_ligado(cena: &Cena, config: &Config) -> bool {
    config.imagem_caprichada && da_cena(cena).reflexo && crate::clima::da_cena(cena, config).molhado > 0.05
}

/// O brilho que vale de fato: o escolhido ou, no automático, só quando o clima é escuro (sol fraco).
pub fn brilho_de_fato(a: &AjusteImagem, sol_forca: f32) -> f32 {
    a.brilho.unwrap_or(if sol_forca < 3000.0 { 0.45 } else { 0.0 }).clamp(0.0, 1.0)
}

/// O ritmo da janela (quadros por segundo, média suave), para saber se a imagem está pesando.
#[derive(Resource, Default)]
pub struct Ritmo {
    pub qps: f32,
}

pub fn medir_ritmo(tempo: Res<Time<Real>>, mut ritmo: ResMut<Ritmo>) {
    let dt = tempo.delta_secs();
    if dt > 0.0 {
        let agora = 1.0 / dt;
        ritmo.qps = if ritmo.qps <= 0.0 { agora } else { ritmo.qps * 0.95 + agora * 0.05 };
    }
}

impl AjusteImagem {
    fn limpo(mut self) -> Self {
        self.claridade = self.claridade.clamp(0.3, 3.0);
        self.cantos = self.cantos.clamp(0.0, 1.0);
        self.luz_do_ceu = self.luz_do_ceu.clamp(0.0, 1.0);
        self.brilho = self.brilho.map(|b| b.clamp(0.0, 1.0));
        self
    }

    /// Alcance dos cantos escuros, em metros (0 = desligados).
    fn raio_dos_cantos(&self) -> f32 {
        if self.cantos <= 0.01 { 0.0 } else { 0.2 + self.cantos * 1.1 }
    }

    pub fn json(&self) -> Value {
        let r = |v: f32| (v as f64 * 100.0).round() / 100.0;
        json!({"claridade": r(self.claridade), "cantos": r(self.cantos), "luz_do_ceu": r(self.luz_do_ceu), "contato": self.contato,
               "brilho": self.brilho.map(|b| json!(r(b))).unwrap_or(json!("auto")), "reflexo": self.reflexo})
    }
}

/// O ajuste guardado na cena (o padrão onde não houver).
pub fn da_cena(cena: &Cena) -> AjusteImagem {
    let mut a = AjusteImagem::default();
    if let Some(g) = cena.mundo.extra.get("imagem").and_then(|v| v.as_object()) {
        let num = |k: &str| g.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
        if let Some(v) = num("claridade") { a.claridade = v }
        if let Some(v) = num("cantos") { a.cantos = v }
        if let Some(v) = num("luz_do_ceu") { a.luz_do_ceu = v }
        if let Some(v) = g.get("contato").and_then(|v| v.as_bool()) { a.contato = v }
        a.brilho = num("brilho");
        if let Some(v) = g.get("reflexo").and_then(|v| v.as_bool()) { a.reflexo = v }
    }
    a.limpo()
}

/// Guarda na cena só o que é diferente do padrão (padrão de volta = tira a chave).
pub fn guardar(cena: &mut Cena, a: AjusteImagem) {
    let a = a.limpo();
    let p = AjusteImagem::default();
    let mut m = Map::new();
    let r = |v: f32| json!((v as f64 * 100.0).round() / 100.0);
    if (a.claridade - p.claridade).abs() > 1e-3 { m.insert("claridade".into(), r(a.claridade)); }
    if (a.cantos - p.cantos).abs() > 1e-3 { m.insert("cantos".into(), r(a.cantos)); }
    if (a.luz_do_ceu - p.luz_do_ceu).abs() > 1e-3 { m.insert("luz_do_ceu".into(), r(a.luz_do_ceu)); }
    if a.contato != p.contato { m.insert("contato".into(), json!(a.contato)); }
    if let Some(b) = a.brilho { m.insert("brilho".into(), r(b)); }
    if a.reflexo != p.reflexo { m.insert("reflexo".into(), json!(a.reflexo)); }
    if m.is_empty() {
        cena.mundo.extra.remove("imagem");
    } else {
        cena.mundo.extra.insert("imagem".into(), Value::Object(m));
    }
}
/// Lado de cada face do céu (potência de 2, pedido do Bevy).
const LADO: u32 = 32;

/// Câmera que já recebeu os ajustes.
#[derive(Component)]
pub struct Caprichada;

/// O céu que ilumina a cena (um cubo pequeno pintado com as cores do clima).
#[derive(Resource)]
pub struct CeuQueIlumina {
    pub imagem: Handle<Image>,
    cores: Option<[[f32; 3]; 3]>,
}

pub fn iniciar(mut commands: Commands, mut imagens: ResMut<Assets<Image>>, config: Res<Config>) {
    if !config.imagem_caprichada {
        return;
    }
    commands.insert_resource(DirectionalLightShadowMap { size: 4096 });
    let imagem = imagens.add(cubo_do_ceu([0.5, 0.6, 0.8], [0.8, 0.8, 0.8], [0.3, 0.3, 0.3]));
    commands.insert_resource(CeuQueIlumina { imagem, cores: None });
}

/// As três cores do céu (alto, horizonte, chão) viram um cubo: cada direção pega a cor pela altura dela.
fn cubo_do_ceu(alto: [f32; 3], horizonte: [f32; 3], chao: [f32; 3]) -> Image {
    let n = LADO as usize;
    let mut dados: Vec<u8> = Vec::with_capacity(n * n * 6 * 8);
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let u = (x as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let v = (y as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                // ordem das faces do cubo: +X, -X, +Y, -Y, +Z, -Z (só a altura importa)
                let d = match face {
                    0 => Vec3::new(1.0, -v, -u),
                    1 => Vec3::new(-1.0, -v, u),
                    2 => Vec3::new(u, 1.0, v),
                    3 => Vec3::new(u, -1.0, -v),
                    4 => Vec3::new(u, -v, 1.0),
                    _ => Vec3::new(-u, -v, -1.0),
                }
                .normalize();
                let c = cor_na_altura(d.y, alto, horizonte, chao);
                for k in [c[0], c[1], c[2], 1.0] {
                    dados.extend_from_slice(&half::f16::from_f32(k).to_le_bytes());
                }
            }
        }
    }
    let mut img = Image::new(
        Extent3d { width: LADO, height: LADO, depth_or_array_layers: 6 },
        TextureDimension::D2,
        dados,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    img
}

fn mistura(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Cor do céu numa altura (-1 = olhando para baixo, 1 = para cima).
pub fn cor_na_altura(y: f32, alto: [f32; 3], horizonte: [f32; 3], chao: [f32; 3]) -> [f32; 3] {
    if y >= 0.0 {
        mistura(horizonte, alto, y.sqrt())
    } else {
        // logo abaixo do horizonte ainda é claro; para baixo, o chão
        mistura(horizonte, chao, (-y * 4.0).min(1.0))
    }
}

fn brilho(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// As cores do céu que ilumina, a partir do céu, do ambiente e do chão, ajustadas para a média dar 1:
/// a força total continua a do clima, só muda de onde a luz vem.
pub fn cores_do_ceu(ceu: LinearRgba, ambiente: LinearRgba, chao: LinearRgba) -> [[f32; 3]; 3] {
    let amb = [ambiente.red, ambiente.green, ambiente.blue];
    let ceu = [ceu.red, ceu.green, ceu.blue];
    let b = brilho(ceu).max(1e-4);
    // o céu dá só um toque de cor (a cor principal continua a do ambiente do clima) e não dá força
    let tom = ceu.map(|x| x / b);
    let alto = mistura([1.0, 1.0, 1.0], tom, 0.35).map(|x| x * 1.25);
    let horizonte = mistura([1.0, 1.0, 1.0], tom, 0.15);
    let chao = mistura([1.0, 1.0, 1.0], [chao.red, chao.green, chao.blue].map(|x| x / brilho([chao.red, chao.green, chao.blue]).max(1e-4)), 0.5).map(|x| x * 0.35);
    // a forma (de onde vem) tem média 1; a força e a cor vêm do ambiente do clima, como antes
    let media = (brilho(alto) * 0.4 + brilho(horizonte) * 0.35 + brilho(chao) * 0.25).max(1e-4);
    let f = |c: [f32; 3]| [c[0] / media * amb[0], c[1] / media * amb[1], c[2] / media * amb[2]];
    [f(alto), f(horizonte), f(chao)]
}

/// Põe os ajustes em toda câmera 3D nova (janela, foto, gravação) e mantém a luz do céu com o clima.
#[allow(clippy::too_many_arguments)]
pub fn caprichar(
    mut commands: Commands,
    config: Res<Config>,
    doc: Res<Doc>,
    ceu_cor: Res<ClearColor>,
    ambiente: Res<GlobalAmbientLight>,
    ceu: Option<ResMut<CeuQueIlumina>>,
    mut imagens: ResMut<Assets<Image>>,
    novas: Query<Entity, (With<Camera3d>, Without<Caprichada>)>,
    mut prontas: Query<(Entity, &mut GeneratedEnvironmentMapLight, &mut AmbientLight), With<Caprichada>>,
    da_janela: Query<(), With<crate::construir::CameraPrincipal>>,
    mut aplicado: Local<Option<(AjusteImagem, f32, bool, bool)>>,
    sois: Query<Entity, (With<crate::clima::Sol>, Without<CascadeShadowConfig2>)>,
) {
    let Some(mut ceu) = ceu else { return };
    if !config.imagem_caprichada {
        return;
    }
    for e in &sois {
        commands.entity(e).insert((
            CascadeShadowConfigBuilder { num_cascades: 4, first_cascade_far_bound: 6.0, maximum_distance: 180.0, ..default() }.build(),
            CascadeShadowConfig2,
        ));
    }
    let aj = da_cena(&doc.cena);
    let forca = ambiente.brightness * aj.claridade;
    let (do_ceu, de_todo_lado) = (forca * aj.luz_do_ceu, forca * (1.0 - aj.luz_do_ceu));
    let clima = crate::clima::da_cena(&doc.cena, &config);
    let brilho = brilho_de_fato(&aj, clima.sol_forca);
    let leve = config.janela_leve;
    let reflexo = reflexo_ligado(&doc.cena, &config);
    // cantos, contato, bordas e brilho: liga, desliga ou muda numa câmera.
    // Com "janela leve", a câmera da janela fica sem eles (a foto e o vídeo continuam caprichados).
    let por_efeitos = |commands: &mut Commands, e: Entity| {
        let simples = leve && da_janela.contains(e);
        // com reflexo, os materiais passam a ser desenhados em duas etapas: toda câmera precisa dessa etapa,
        // mesmo a da janela leve (senão nada aparece); o reflexo em si só nas caprichadas
        if reflexo {
            commands.entity(e).insert(DeferredPrepass);
        } else {
            commands.entity(e).remove::<DeferredPrepass>();
        }
        if reflexo && !simples {
            commands.entity(e).insert(ScreenSpaceReflections {
                min_perceptual_roughness: 0.0..0.0,
                max_perceptual_roughness: 0.14..0.22,
                linear_steps: 32,
                thickness: 0.4,
                edge_fadeout: 0.0..0.08,
                ..default()
            });
        } else {
            commands.entity(e).remove::<ScreenSpaceReflections>();
        }
        if simples {
            commands.entity(e).remove::<(ScreenSpaceAmbientOcclusion, ContactShadows, Smaa, Bloom, Hdr)>();
            return;
        }
        commands.entity(e).insert(Smaa { preset: SmaaPreset::High });
        if brilho > 0.01 {
            commands.entity(e).insert((Hdr, Bloom { intensity: 0.04 + brilho * 0.22, ..Bloom::NATURAL }));
        } else {
            commands.entity(e).remove::<(Bloom, Hdr)>();
        }
        let raio = aj.raio_dos_cantos();
        if raio > 0.0 {
            commands.entity(e).insert(ScreenSpaceAmbientOcclusion { quality_level: ScreenSpaceAmbientOcclusionQualityLevel::High, radius: raio, constant_object_thickness: 0.25 });
        } else {
            commands.entity(e).remove::<ScreenSpaceAmbientOcclusion>();
        }
        if aj.contato {
            commands.entity(e).insert(ContactShadows { linear_steps: 16, thickness: 0.15, length: 0.5 });
        } else {
            commands.entity(e).remove::<ContactShadows>();
        }
    };
    for e in &novas {
        commands.entity(e).insert((
            Caprichada,
            Msaa::Off,
            ShadowFilteringMethod::Gaussian,
            GeneratedEnvironmentMapLight { environment_map: ceu.imagem.clone(), intensity: do_ceu, ..default() },
            AmbientLight { color: ambiente.color, brightness: de_todo_lado, ..default() },
        ));
        por_efeitos(&mut commands, e);
    }
    if *aplicado != Some((aj, brilho, leve, reflexo)) {
        for (e, _, _) in &prontas {
            por_efeitos(&mut commands, e);
        }
        *aplicado = Some((aj, brilho, leve, reflexo));
    }
    // o céu que ilumina acompanha o clima e o céu branco do plano
    let chao = cor_hex(&config.cor_chao);
    let cores = cores_do_ceu(ceu_cor.0.to_linear(), cor_hex(&clima.ambiente_cor).to_linear(), chao.to_linear());
    let mudou = ceu.cores.is_none_or(|c| c.iter().flatten().zip(cores.iter().flatten()).any(|(a, b)| (a - b).abs() > 1e-3));
    if mudou {
        if let Some(mut img) = imagens.get_mut(&ceu.imagem) {
            *img = cubo_do_ceu(cores[0], cores[1], cores[2]);
        }
        ceu.cores = Some(cores);
    }
    for (_, mut env, mut amb) in &mut prontas {
        let (a, b) = (do_ceu, de_todo_lado);
        if (env.intensity - a).abs() > 1e-3 {
            env.intensity = a;
        }
        if (amb.brightness - b).abs() > 1e-3 || amb.color != ambiente.color {
            amb.brightness = b;
            amb.color = ambiente.color;
        }
    }
}

// ---------------------------------------------------------------- janela e IA

/// Os controles da imagem (na janela Clima e luzes).
pub fn controles(ui: &mut bevy_egui::egui::Ui, doc: &mut Doc, config: &Config, pedir_janela_leve: &mut Option<bool>) {
    use bevy_egui::egui;
    ui.horizontal(|ui| {
        ui.strong("Imagem (luz e sombra)");
        if !config.imagem_caprichada {
            ui.weak("desligada em config.json (imagem_caprichada)");
        }
    });
    let atual = da_cena(&doc.cena);
    let mut a = atual;
    let mut soltou = false;
    egui::Grid::new("imagem-ajustes").num_columns(2).show(ui, |ui| {
        let mut ver = |r: egui::Response| {
            if r.drag_started() || (r.changed() && !r.dragged()) {
                soltou = true;
            }
        };
        ui.label("Claridade nas sombras");
        let r = ui.add(egui::Slider::new(&mut a.claridade, 0.3..=3.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
            .on_hover_text("o quanto clareia o que não pega sol (rostos de lado, interiores, debaixo de toldos). 100% = a luz do ambiente do clima");
        ver(r);
        ui.end_row();
        ui.label("Cantos escuros");
        let r = ui.add(egui::Slider::new(&mut a.cantos, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.01 { "sem".into() } else if v < 0.35 { "leves".into() } else if v < 0.7 { "médios".into() } else { "fortes".into() }))
            .on_hover_text("frestas, encontro de paredes, debaixo das coisas: escurecem como na vida real");
        ver(r);
        ui.end_row();
        ui.label("Luz vem do céu");
        let r = ui.add(egui::Slider::new(&mut a.luz_do_ceu, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
            .on_hover_text("0% = a luz do ambiente igual de todo lado (chapado, como antes); 100% = toda de cima, na cor do céu (mais volume)");
        ver(r);
        ui.end_row();
        ui.label("Sombra de contato");
        let r = ui.checkbox(&mut a.contato, "pés e objetos presos no chão");
        ver(r);
        ui.end_row();
        ui.label("Brilho das luzes");
        ui.horizontal(|ui| {
            let mut auto = a.brilho.is_none();
            let de_fato = brilho_de_fato(&a, crate::clima::da_cena(&doc.cena, config).sol_forca);
            let r = ui.checkbox(&mut auto, "sozinho").on_hover_text("liga de noite (postes, faróis e neon ganham um halo) e desliga de dia");
            if r.changed() {
                a.brilho = if auto { None } else { Some(de_fato) };
            }
            ver(r);
            let mut v = de_fato;
            let r = ui.add_enabled(!auto, egui::Slider::new(&mut v, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.01 { "sem".into() } else { format!("{:.0}%", v * 100.0) }));
            if r.changed() {
                a.brilho = Some(v);
            }
            ver(r);
        });
        ui.end_row();
        ui.label("Reflexo no molhado");
        let r = ui.checkbox(&mut a.reflexo, "experimental").on_hover_text("o chão molhado espelha luzes e objetos (só com chuva ou chão molhado no clima). Ainda não está bom: muda as cores da cena e pode sujar a imagem. Confira com uma foto antes de gravar");
        ver(r);
        ui.end_row();
        ui.label("Janela leve");
        let mut leve = config.janela_leve;
        if ui.checkbox(&mut leve, "capricha só na foto e no vídeo").on_hover_text("se a janela ficar lenta numa cena grande: a janela fica sem cantos escuros, contato, bordas lisas e brilho; a foto e o vídeo continuam com tudo. Vale para todas as cenas").changed() {
            *pedir_janela_leve = Some(leve);
        }
        ui.end_row();
    });
    if ui.add_enabled(atual != AjusteImagem::default(), egui::Button::new("Voltar ao padrão")).clicked() {
        a = AjusteImagem::default();
        soltou = true;
    }
    if a != atual {
        if soltou {
            doc.marcar_desfazer();
        }
        doc.mexer(|c| guardar(c, a));
    }
}

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    json!([
        {"name":"imagem","description":"Luz e sombra da imagem desta cena (vale na janela, na foto e no vídeo gravado; o Blender não usa). Sem argumentos mostra o ajuste atual. Só muda o que vier. Quando usar: rostos ou interiores escuros demais → suba claridade (1.5 a 2); imagem chapada, sem volume → suba luz_do_ceu (0.9) e cantos (0.6); cena clara e alegre, desenho → cantos baixos (0.2) e claridade 1.4; suspense ou noite pesada → claridade 0.9 e cantos 0.7. Para a cena inteira mais clara ou escura use clima {exposicao}. Confira com foto antes e depois.",
         "inputSchema":{"type":"object","properties":{
            "claridade":num("luz nas partes sem sol, 0.3 a 3 (padrão 1.3; 1 = a luz do ambiente do clima)"),
            "cantos":num("cantos e frestas escurecidos, 0 (sem) a 1 (fortes); padrão 0.45"),
            "luz_do_ceu":num("quanto da luz do ambiente vem de cima, na cor do céu, 0 a 1; padrão 0.8 (0 = chapado, como antes)"),
            "contato":{"type":"boolean","description":"sombra de contato (pés e objetos presos no chão); padrão true"},
            "brilho":{"description":"halo em volta das luzes fortes (postes, faróis, neon, fogo): número 0 (sem) a 1 (forte), ou \"auto\" (padrão: liga só em clima escuro, 0.45). De dia com céu branco deixe 0: o brilho acinzenta o branco"},
            "reflexo":{"type":"boolean","description":"o chão molhado espelha luzes e objetos (só com clima molhado > 0). EXPERIMENTAL, padrão false: muda as cores da cena e pode sujar a imagem; só ligue se a pessoa pedir e confira com foto"},
            "padrao":{"type":"boolean","description":"volta tudo ao padrão"}}}},
    ])
}

pub fn executar(a: &Value, doc: &mut Doc, registro: &mut crate::estado::Registro, ritmo: &Ritmo, config: &Config) -> Result<Value, String> {
    let mut aj = da_cena(&doc.cena);
    let antes = aj;
    if a.get("padrao").and_then(|v| v.as_bool()) == Some(true) {
        aj = AjusteImagem::default();
    }
    let num = |k: &str| a.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    if let Some(v) = num("claridade") { aj.claridade = v }
    if let Some(v) = num("cantos") { aj.cantos = v }
    if let Some(v) = num("luz_do_ceu") { aj.luz_do_ceu = v }
    if let Some(v) = a.get("contato").and_then(|v| v.as_bool()) { aj.contato = v }
    if let Some(v) = a.get("reflexo").and_then(|v| v.as_bool()) { aj.reflexo = v }
    match a.get("brilho") {
        Some(Value::String(s)) if s == "auto" => aj.brilho = None,
        Some(v) if v.is_number() => aj.brilho = v.as_f64().map(|x| x as f32),
        _ => {}
    }
    let aj = aj.limpo();
    if aj != antes {
        doc.editar(|c| guardar(c, aj));
        registro.add(format!("IA ajustou a imagem: claridade {:.0}%, cantos {:.2}, luz do céu {:.0}%", aj.claridade * 100.0, aj.cantos, aj.luz_do_ceu * 100.0));
    }
    Ok(json!({"imagem": aj.json(), "padrao": AjusteImagem::default().json(), "mudou": aj != antes,
              "janela": {"quadros_por_segundo": ritmo.qps.round(), "janela_leve": config.janela_leve,
                         "dica": "abaixo de ~25 a janela está pesada: a pessoa pode marcar 'Janela leve' em Clima e luzes (a foto e o vídeo continuam caprichados)"}}))
}

/// Marca o sol que já ganhou as cascatas de sombra caprichadas.
#[derive(Component)]
pub struct CascadeShadowConfig2;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ajuste_guardado_so_quando_diferente_do_padrao() {
        let mut c = Cena::default();
        assert_eq!(da_cena(&c), AjusteImagem::default());
        guardar(&mut c, AjusteImagem { claridade: 1.8, ..Default::default() });
        assert_eq!(c.mundo.extra.get("imagem"), Some(&json!({"claridade": 1.8})));
        assert!((da_cena(&c).claridade - 1.8).abs() < 1e-4);
        guardar(&mut c, AjusteImagem { claridade: 99.0, ..Default::default() });
        assert!((da_cena(&c).claridade - 3.0).abs() < 1e-4, "fica dentro do limite");
        guardar(&mut c, AjusteImagem::default());
        assert!(c.mundo.extra.get("imagem").is_none());
        assert_eq!(AjusteImagem { cantos: 0.0, ..Default::default() }.raio_dos_cantos(), 0.0);
        // brilho sozinho: só de noite; escolhido: vale sempre e fica guardado
        assert_eq!(brilho_de_fato(&AjusteImagem::default(), 9000.0), 0.0);
        assert!(brilho_de_fato(&AjusteImagem::default(), 650.0) > 0.3);
        guardar(&mut c, AjusteImagem { brilho: Some(0.0), ..Default::default() });
        assert_eq!(brilho_de_fato(&da_cena(&c), 650.0), 0.0);
    }

    #[test]
    fn ceu_claro_em_cima_e_escuro_embaixo() {
        let [alto, horizonte, chao] = cores_do_ceu(LinearRgba::rgb(0.3, 0.5, 0.9), LinearRgba::WHITE, LinearRgba::rgb(0.3, 0.3, 0.25));
        assert!(brilho(alto) > brilho(chao) * 2.0, "a luz vem mais de cima");
        assert!(alto[2] > alto[0], "o alto puxa para a cor do céu (azul)");
        // a média continua 1 com ambiente branco: a força do ambiente do clima não muda
        let media = brilho(alto) * 0.4 + brilho(horizonte) * 0.35 + brilho(chao) * 0.25;
        assert!((media - 1.0).abs() < 1e-3);
        // noite: ambiente fraco e azul continua fraco (não vira dia azul)
        let [n, _, _] = cores_do_ceu(LinearRgba::rgb(0.01, 0.02, 0.05), LinearRgba::rgb(0.1, 0.12, 0.25), LinearRgba::rgb(0.3, 0.3, 0.25));
        assert!(brilho(n) < 0.3);
        let perto = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert!(perto(cor_na_altura(-1.0, alto, horizonte, chao), chao));
        assert!(perto(cor_na_altura(1.0, alto, horizonte, chao), alto));
    }
}
