//! Criador de Cena 3D — fase 1: janela 3D, catálogo, modo construção e servidor MCP para a IA.

mod ambiente;
mod portatil;
mod areas;
mod arvore;
mod modelar_ui;
mod estilo;
mod pintura;
mod esculpir;
mod mapa_ui;
mod unreal;
mod catalogo;
mod cenarios;
mod clima;
mod terreno;
mod tempestade;
mod formas;
mod receita;
mod receitas_ui;
mod cena;
mod config;
mod construir;
mod conversao;
mod atuacao;
mod direcao;
mod conducao;
mod efeitos;
mod encaixe;
mod estado;
mod fala;
mod gravar;
mod qualidade;
mod sons;
mod inicio;
mod luzes;
mod miudezas;
mod lanternas;
mod vento;
mod mcp;
mod miniaturas;
mod mcp_direcao;
mod mcp_personagem;
mod personagem;
mod ponte;
mod poses;
mod mundo;
mod movimentos;
mod ui;

use std::path::PathBuf;
use std::time::Duration;

use bevy::asset::{AssetMetaCheck, UnapprovedPathMode};
use bevy::prelude::*;
use bevy::window::WindowResolution;
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

use catalogo::Catalogo;
use cena::Cena;
use config::Config;
use construir::MouseNaInterface;
use estado::{Doc, EstadoModo, Orbita, Registro, Selecao};
use mundo::RevisaoVista;

fn main() {
    let mut config = Config::carregar();
    portatil::definir(&config);
    let catalogo = Catalogo::carregar_com(&config);
    let mut registro = Registro::default();
    registro.add(format!("Catálogo: {} modelos, {} kits", catalogo.itens.len(), catalogo.kits.len()));

    let doc = abrir_inicial(&mut config, &mut registro);
    let canal = mcp::iniciar(config.porta_mcp);
    match &canal.erro() {
        None => registro.add(format!("IA pode conectar em {}", canal.endereco)),
        Some(e) => registro.add(format!("MCP desligado: {e}")),
    }

    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Criador de Cena 3D".into(),
                        resolution: WindowResolution::new(1600, 920),
                        // CRIADOR_SEM_VSYNC=1: sem limite de 60 quadros, para medir o peso da imagem
                        present_mode: if std::env::var("CRIADOR_SEM_VSYNC").is_ok() { bevy::window::PresentMode::AutoNoVsync } else { bevy::window::PresentMode::AutoVsync },
                        ..default()
                    }),
                    ..default()
                })
                .set(AssetPlugin {
                    // Os modelos ficam em pastas suas, fora do projeto: caminhos completos são permitidos.
                    file_path: ".".into(),
                    unapproved_path_mode: UnapprovedPathMode::Allow,
                    meta_check: AssetMetaCheck::Never,
                    ..default()
                }),
        )
        .add_plugins(EguiPlugin::default())
        .init_gizmo_group::<construir::GizmoAlcas>()
        .insert_resource(personagem::BibliotecaPoses::carregar(&config.arquivo_poses))
        .insert_resource(atuacao::Atuacao::carregar(&config))
        .init_resource::<atuacao::Previa>()
        .init_resource::<personagem::CacheCorpos>()
        .init_resource::<poses::CriadorPoses>()
        // CRIADOR_ABRIR=cenarios,clima abre essas janelas ao iniciar (para conferir a interface por foto)
        .insert_resource(cenarios::Cenarios { aberto: abrir_ao_iniciar("cenarios"), ..default() })
        .init_resource::<cenarios::FotosCenario>()
        .init_resource::<inicio::EstadoInicio>()
        .init_resource::<direcao::FotosDosPlanos>()
        .init_resource::<ambiente::Tempo>()
        .insert_resource(areas::JanelaAreas { aberta: abrir_ao_iniciar("areas"), ..default() })
        .insert_resource(ambiente::JanelaAmbiente { aberta: abrir_ao_iniciar("clima"), ..default() })
        .insert_resource(miniaturas::Miniaturas::iniciar(
            &config.pasta_miniaturas,
            &config.blender_exe,
            std::path::Path::new(&config.script_ponte).with_file_name("miniaturas.py"),
        ))
        .insert_resource(config)
        .insert_resource(catalogo)
        .insert_resource(doc)
        .insert_resource(registro)
        .insert_resource(canal)
        .init_resource::<Selecao>()
        .init_resource::<estado::CaixaSelecao>()
        .init_resource::<estado::AreaTransferencia>()
        .init_resource::<estado::Formato>()
        .init_resource::<EstadoModo>()
        .init_resource::<Orbita>()
        .init_resource::<MouseNaInterface>()
        .init_resource::<RevisaoVista>()
        .init_resource::<direcao::Tempo>()
        .init_resource::<conversao::CacheBotoes>()
        .init_resource::<direcao::ConferirUi>()
        .init_resource::<mcp::Pendentes>()
        .init_resource::<mcp::Vivo>()
        .init_resource::<mcp::FotosPendentes>()
        .init_resource::<gravar::Gravacao>()
        .init_resource::<qualidade::Ritmo>()
        .init_resource::<ponte::Tarefas>()
        .insert_resource(modelar_ui::JanelaModelar::nova(abrir_ao_iniciar("modelar")))
        .insert_resource(receitas_ui::JanelaReceitas::nova(abrir_ao_iniciar("receitas")))
        .init_resource::<ponte::UiBlender>()
        .init_resource::<efeitos::Fumacas>()
        .init_resource::<encaixe::PontoEncaixe>()
        .add_systems(Startup, (qualidade::iniciar, construir::iniciar_cena, construir::iniciar_grade, mcp::criar_camera_foto, construir::configurar_alcas, receitas_ui::montar_pasta_ao_iniciar).chain())
        .add_systems(EguiPrimaryContextPass, (modelar_ui::janela, receitas_ui::janela, mapa_ui::janela, ui::desenhar_ui).chain())
        .add_systems(
            Update,
            (
                construir::controlar_camera,
                miniaturas::receber_miniaturas,
                construir::manter_fantasma,
                (construir::alcas, encaixe::alcas_esticar, construir::interagir, esculpir::esculpir, esculpir::sincronizar).chain(),
                construir::atalhos,
                mcp::processar,
                ponte::acompanhar,
                mundo::sincronizar,
                personagem::vestir,
                direcao::preparar_animacoes,
                (direcao::medir_chao_das_trilhas, direcao::tocar_plano, movimentos::animar_objetos).chain(),
                direcao::camera_do_plano,
                efeitos::aplicar_efeitos,
                direcao::rodar_conferir,
                (direcao::desenhar_plano, areas::contornos),
                // por último: a foto e a gravação copiam a câmera já no lugar do plano
                mcp::tirar_fotos,
                (gravar::gravar, qualidade::caprichar, qualidade::medir_ritmo),
                (construir::desenhar, construir::guias_no_assistir, arvore::aplicar_ocultas).chain(),
                construir::titulo_janela,
                salvar_sozinho,
            )
                .chain(),
        )
        .add_systems(
            Update,
            // depois da câmera do plano (a chuva anda com a câmera) e antes da foto
            (clima::aplicar_clima, ambiente::sincronizar, luzes::sincronizar, luzes::tremer, lanternas::acender, miudezas::espalhar, (ambiente::chover, tempestade::tempestade).chain(), ambiente::molhar, cenarios::chao_da_cena, inicio::fotografar_projeto, direcao::fotografar_planos, cenarios::guardar_fotos, vento::girar_rodas, vento::desfoque, pintura::pintar_malhas, ambiente::nevar_malhas)
                .chain()
                .after(direcao::camera_do_plano)
                .before(mcp::tirar_fotos),
        )
        .add_systems(PostUpdate, atuacao::aplicar_rosto.after(bevy::app::AnimationSystems))
        .add_systems(
            PostUpdate,
            // a pose vem depois da animação (para valer por cima) e antes de propagar as posições
            personagem::aplicar_poses
                .after(bevy::app::AnimationSystems)
                .before(bevy::transform::TransformSystems::Propagate),
        )
        .add_systems(
            PostUpdate,
            (mundo::medir_limites, personagem::revalidar_esqueletos, personagem::achar_esqueletos, mcp::resolver_pendentes)
                .chain()
                .after(bevy::transform::TransformSystems::Propagate)
                .after(bevy::camera::visibility::VisibilitySystems::CalculateBounds),
        )
        .init_resource::<esculpir::Escultura>()
        .init_resource::<pintura::Pintadas>()
        .add_systems(Update, (esculpir::desenhar, esculpir::mostrar_agua))
        .add_plugins(estilo::registrar)
        .add_plugins(gravar::registrar)
        .add_plugins(vento::plugin_vento)
        .run();
}

/// A cena de exemplo que abre na primeira vez (em demo/cenas).
const EXEMPLO_INICIAL: &str = "vale-do-lago";

fn abrir_inicial(config: &mut Config, registro: &mut Registro) -> Doc {
    let _ = std::fs::create_dir_all(&config.pasta_cenas);
    if !config.cena_inicial.is_empty() {
        let caminho = PathBuf::from(&config.cena_inicial);
        match Cena::ler(&caminho) {
            Ok(c) => {
                registro.add(format!("Aberta: {}", caminho.display()));
                return Doc::novo(c, caminho);
            }
            Err(e) => registro.add(e),
        }
    }
    // primeira vez: abre uma cópia da cena de exemplo (quem chega vê algo pronto, não uma tela vazia)
    let exemplo = config::raiz().join("demo").join("cenas").join(format!("{EXEMPLO_INICIAL}.cena"));
    if let Ok(mut c) = Cena::ler(&exemplo) {
        // o terreno da cópia vai para meus-modelos/terrenos (esculpir não mexe nos arquivos de demo/)
        if let Some(destino) = config.pastas_meus_modelos.first().map(|p| PathBuf::from(p).join("terrenos")) {
            let _ = std::fs::create_dir_all(&destino);
            for p in c.mundo.pecas.iter_mut().filter(|p| p.extra.contains_key("terreno")) {
                let origem = PathBuf::from(&p.arquivo);
                let Some(pasta) = origem.parent().map(PathBuf::from) else { continue };
                let alturas = p.extra["terreno"].get("alturas").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let mut ok = origem.file_name().is_some_and(|n| std::fs::copy(&origem, destino.join(n)).is_ok());
                if !alturas.is_empty() {
                    ok &= std::fs::copy(pasta.join(&alturas), destino.join(&alturas)).is_ok();
                }
                if ok {
                    p.arquivo = destino.join(origem.file_name().unwrap()).display().to_string();
                }
            }
        }
        let mut caminho = PathBuf::from(&config.pasta_cenas).join(format!("{EXEMPLO_INICIAL}.cena"));
        if caminho.exists() {
            caminho = ui::proximo_caminho_livre(&config.pasta_cenas);
        }
        let mut doc = Doc::novo(c, caminho.clone());
        if doc.salvar().is_ok() {
            config.cena_inicial = caminho.display().to_string();
            let _ = config.salvar();
            registro.add(format!("Cena de exemplo aberta (uma cópia): {}", caminho.display()));
            return doc;
        }
    }
    let caminho = ui::proximo_caminho_livre(&config.pasta_cenas);
    let mut doc = Doc::novo(Cena::default(), caminho.clone());
    let _ = doc.salvar();
    // Lembra esta cena para abrir nela da próxima vez.
    config.cena_inicial = caminho.display().to_string();
    let _ = config.salvar();
    registro.add(format!("Nova cena: {}", caminho.display()));
    doc
}

fn abrir_ao_iniciar(janela: &str) -> bool {
    std::env::var("CRIADOR_ABRIR").is_ok_and(|v| v.split(',').any(|j| j.trim() == janela))
}

/// Você e a IA mexem no mesmo arquivo: salva sozinho alguns segundos depois de cada mudança.
fn salvar_sozinho(mut doc: ResMut<Doc>, config: Res<Config>, mut espera: Local<Option<Timer>>, tempo: Res<Time>, mut registro: ResMut<Registro>) {
    if !config.salvar_sozinho {
        return;
    }
    if !doc.modificado() {
        *espera = None;
        return;
    }
    let t = espera.get_or_insert_with(|| Timer::new(Duration::from_secs(4), TimerMode::Once));
    t.tick(tempo.delta());
    if t.is_finished() {
        if let Err(e) = doc.salvar() {
            registro.add(format!("Não consegui salvar sozinho: {e}"));
        }
        *espera = None;
    }
}
