//! Servidor MCP embutido: deixa a IA (Claude) operar o Criador enquanto você vê tudo mexer na tela.
//!
//! Protocolo: MCP "Streamable HTTP" só com respostas JSON (sem SSE), em http://127.0.0.1:<porta>/mcp.
//! Só aceita conexões do próprio computador. Cada chamada de ferramenta vira um pedido para a janela 3D,
//! que responde no quadro seguinte (ou quando o modelo terminar de carregar).

use std::collections::HashSet;
use std::io::Cursor;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use bevy::picking::mesh_picking::ray_cast::MeshRayCast;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use serde_json::{json, Value};

use crate::cena::{arredonda, bevy_para_blender, blender_para_bevy, Cena, Peca};
use crate::catalogo::{nome_aba, Catalogo};
use crate::config::Config;
use crate::estado::{Doc, EstadoModo, Modo, Orbita, Registro, Selecao};
use crate::mundo::{descendentes, superficie_abaixo, Limites, PecaId};

const VERSAO_PROTOCOLO: &str = "2025-06-18";
/// Trazer uma cena grande do Blender pode levar alguns minutos.
const ESPERA: Duration = Duration::from_secs(600);

pub enum Conteudo {
    Texto(String),
    Imagem { png_base64: String },
}

pub struct Resposta {
    pub conteudo: Vec<Conteudo>,
    pub erro: bool,
}

impl Resposta {
    pub fn texto(t: impl Into<String>) -> Resposta {
        Resposta { conteudo: vec![Conteudo::Texto(t.into())], erro: false }
    }
    pub fn json(v: Value) -> Resposta {
        Resposta::texto(serde_json::to_string_pretty(&v).unwrap_or_default())
    }
    pub fn erro(t: impl Into<String>) -> Resposta {
        Resposta { conteudo: vec![Conteudo::Texto(t.into())], erro: true }
    }
}

pub struct Pedido {
    pub ferramenta: String,
    pub args: Value,
    pub responder: Sender<Resposta>,
}

#[derive(Resource)]
pub struct CanalMcp {
    pub receptor: Mutex<Receiver<Pedido>>,
    pub endereco: String,
    /// Por que a IA não consegue ligar (None = ligável). Muda sozinho quando a porta abre depois.
    erro: std::sync::Arc<Mutex<Option<String>>>,
}

impl CanalMcp {
    pub fn erro(&self) -> Option<String> {
        self.erro.lock().ok().and_then(|e| e.clone())
    }
}

/// Pedidos que esperam o modelo carregar para responder (ex.: `por` sem altura assenta depois de medir).
#[derive(Resource, Default)]
pub struct Pendentes(pub Vec<Pendente>);

pub struct Pendente {
    pub id: String,
    /// Assentar na superfície mais alta embaixo (true) ou só esperar carregar para informar o tamanho.
    pub assentar: bool,
    pub responder: Sender<Resposta>,
    pub desde: Instant,
    pub acao: String,
    /// Mais coisas para pôr na resposta (o que a construção da receita disse).
    pub junto: Option<Value>,
}

// ---------------------------------------------------------------- servidor HTTP

pub fn iniciar(porta: u16) -> CanalMcp {
    let (tx, rx) = channel::<Pedido>();
    let endereco = format!("http://127.0.0.1:{porta}/mcp");
    let erro = std::sync::Arc::new(Mutex::new(None::<String>));
    let abrir = move || tiny_http::Server::http(("127.0.0.1", porta));
    let servir = move |servidor: tiny_http::Server, tx: Sender<Pedido>| {
        for req in servidor.incoming_requests() {
            let tx = tx.clone();
            std::thread::spawn(move || atender(req, tx));
        }
    };
    match abrir() {
        Ok(servidor) => {
            std::thread::Builder::new().name("mcp".into()).spawn(move || servir(servidor, tx)).ok();
        }
        Err(e) => {
            // A porta pode ficar presa alguns segundos depois de fechar o Criador anterior:
            // em vez de desistir, tenta de novo a cada 2 segundos até conseguir.
            *erro.lock().unwrap() = Some(format!("não consegui abrir a porta {porta}: {e} (tentando de novo sozinho)"));
            let erro2 = erro.clone();
            std::thread::Builder::new()
                .name("mcp".into())
                .spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    if let Ok(servidor) = abrir() {
                        *erro2.lock().unwrap() = None;
                        info!("IA pode conectar na porta {porta} (abriu depois de esperar)");
                        servir(servidor, tx);
                        return;
                    }
                })
                .ok();
        }
    }
    CanalMcp { receptor: Mutex::new(rx), endereco, erro }
}

fn cabecalho(nome: &str, valor: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(nome.as_bytes(), valor.as_bytes()).expect("cabeçalho válido")
}

fn atender(mut req: tiny_http::Request, tx: Sender<Pedido>) {
    // Proteção contra sites tentando falar com o servidor local pelo navegador.
    if let Some(origem) = req.headers().iter().find(|h| h.field.equiv("Origin")).map(|h| h.value.as_str().to_string()) {
        let local = origem.starts_with("http://127.0.0.1") || origem.starts_with("http://localhost") || origem == "null";
        if !local {
            let _ = req.respond(tiny_http::Response::from_string("origem não permitida").with_status_code(403));
            return;
        }
    }
    let url = req.url().to_string();
    let caminho = url.split('?').next().unwrap_or("").to_string();
    // ao vivo com o Blender: o add-on pergunta o que mudou e conta o que ele mudou
    if caminho == "/vivo/cena" || caminho == "/vivo/mudou" {
        atender_vivo(req, &caminho, &url, tx);
        return;
    }
    if caminho != "/mcp" && caminho != "/" {
        let _ = req.respond(tiny_http::Response::from_string("use /mcp").with_status_code(404));
        return;
    }
    match req.method() {
        tiny_http::Method::Post => {}
        tiny_http::Method::Delete => {
            let _ = req.respond(tiny_http::Response::empty(200));
            return;
        }
        _ => {
            let _ = req.respond(
                tiny_http::Response::from_string("Criador de Cena 3D: servidor MCP. Use POST.")
                    .with_status_code(405)
                    .with_header(cabecalho("Allow", "POST")),
            );
            return;
        }
    }
    let mut corpo = String::new();
    if std::io::Read::read_to_string(req.as_reader(), &mut corpo).is_err() {
        let _ = req.respond(tiny_http::Response::from_string("corpo inválido").with_status_code(400));
        return;
    }
    let entrada: Value = match serde_json::from_str(&corpo) {
        Ok(v) => v,
        Err(e) => {
            let r = json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":format!("JSON inválido: {e}")}});
            responder_json(req, Some(r));
            return;
        }
    };
    let saida = match entrada {
        Value::Array(lote) => {
            let respostas: Vec<Value> = lote.into_iter().filter_map(|m| tratar_mensagem(m, &tx)).collect();
            if respostas.is_empty() { None } else { Some(Value::Array(respostas)) }
        }
        m => tratar_mensagem(m, &tx),
    };
    responder_json(req, saida);
}

fn atender_vivo(mut req: tiny_http::Request, caminho: &str, url: &str, tx: Sender<Pedido>) {
    let args = if caminho == "/vivo/cena" {
        let rev = url.split("rev=").nth(1).and_then(|r| r.split('&').next()).and_then(|r| r.parse::<u64>().ok()).unwrap_or(0);
        json!({"rev": rev})
    } else {
        let mut corpo = String::new();
        let _ = std::io::Read::read_to_string(req.as_reader(), &mut corpo);
        serde_json::from_str(&corpo).unwrap_or(json!({}))
    };
    let (rtx, rrx) = channel();
    let ferramenta = if caminho == "/vivo/cena" { "_vivo_cena" } else { "_vivo_mudou" };
    let _ = tx.send(Pedido { ferramenta: ferramenta.into(), args, responder: rtx });
    let corpo = match rrx.recv_timeout(Duration::from_secs(5)) {
        Ok(r) => r.conteudo.into_iter().find_map(|c| match c {
            Conteudo::Texto(t) => Some(t),
            _ => None,
        }),
        Err(_) => None,
    };
    let r = match corpo {
        Some(t) => tiny_http::Response::from_string(t).with_status_code(200).with_header(cabecalho("Content-Type", "application/json")),
        None => tiny_http::Response::from_string("{}").with_status_code(503),
    };
    let _ = req.respond(r);
}

fn responder_json(req: tiny_http::Request, v: Option<Value>) {
    let r = match v {
        Some(v) => tiny_http::Response::from_string(v.to_string())
            .with_status_code(200)
            .with_header(cabecalho("Content-Type", "application/json")),
        None => tiny_http::Response::from_string("").with_status_code(202),
    };
    let _ = req.respond(r);
}

fn tratar_mensagem(m: Value, tx: &Sender<Pedido>) -> Option<Value> {
    let id = m.get("id").cloned();
    let metodo = m.get("method").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let id = id?; // notificação: sem resposta
    let ok = |resultado: Value| json!({"jsonrpc":"2.0","id":id,"result":resultado});
    let falha = |codigo: i64, msg: String| json!({"jsonrpc":"2.0","id":id,"error":{"code":codigo,"message":msg}});
    Some(match metodo.as_str() {
        "initialize" => {
            let pedida = m.pointer("/params/protocolVersion").and_then(|v| v.as_str()).unwrap_or(VERSAO_PROTOCOLO);
            ok(json!({
                "protocolVersion": pedida,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "criador-de-cena-3d", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCOES,
            }))
        }
        "ping" => ok(json!({})),
        "tools/list" => ok(json!({"tools": ferramentas()})),
        "tools/call" => {
            let nome = m.pointer("/params/name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let args = m.pointer("/params/arguments").cloned().unwrap_or(json!({}));
            let (rtx, rrx) = channel();
            if tx.send(Pedido { ferramenta: nome.clone(), args, responder: rtx }).is_err() {
                return Some(falha(-32603, "a janela 3D fechou".into()));
            }
            let r = rrx.recv_timeout(ESPERA).unwrap_or_else(|_| Resposta::erro(format!("{nome}: a janela 3D não respondeu a tempo")));
            let conteudo: Vec<Value> = r
                .conteudo
                .into_iter()
                .map(|c| match c {
                    Conteudo::Texto(t) => json!({"type":"text","text":t}),
                    Conteudo::Imagem { png_base64 } => json!({"type":"image","data":png_base64,"mimeType":"image/png"}),
                })
                .collect();
            ok(json!({"content": conteudo, "isError": r.erro}))
        }
        "resources/list" => ok(json!({"resources": []})),
        "prompts/list" => ok(json!({"prompts": []})),
        outro => falha(-32601, format!("método desconhecido: {outro}")),
    })
}

const INSTRUCOES: &str = "Criador de Cena 3D: monta cenas como no modo construção do The Sims, junto com a pessoa que está vendo a janela. \
Unidades em metros. Eixos do Blender: X para a direita, Y para o fundo, Z para cima; giro em graus em volta do Z. \
Com giro 0 a frente dos modelos olha para -Y (para quem vê de frente); para virar algo para um ponto use olhar_para em vez de calcular o giro. \
Comece por ler_projeto. Para achar modelos, buscar_catalogo (os nomes estão em inglês: bench, lamp, car, building...). \
`por` sem z assenta a peça na superfície mais alta naquele ponto (chão, mesa, telhado). \
Depois de mudanças visuais, use `camera` e `foto` para conferir o resultado com os próprios olhos antes de dizer que ficou pronto. \
Personagens: o elenco tem fichas (criar_ficha: corpo do catálogo tipo 'character', cores trocadas vistas em ver_corpo, roupa escondida, altura, acessórios presos a ossos). Ponha com por_ator; pose com posar (biblioteca em listar_poses) ou mao_em (mão/pé até um ponto); sentar num banco; maos_dadas entre dois. Para montar um LUGAR (floresta, cidade, vila, planície...), leia guia_cenarios: há cenários prontos (listar_cenarios, usar_cenario), terreno por conta (criar_terreno), espalhar e fileira. \
O ar da cena: clima (noite, madrugada, verão, frio, chuva forte...), acender (prende a luz num poste, lanterna, fogueira ou carro da cena), luz (luz solta: loja, cobertura, celular) e nevoa. \
Objeto que não existe no catálogo (uma banca, um quiosque, um móvel, um carro, um prédio, uma torre): escreva uma receita e use construir (leia receita_formato). Tudo o que você faz entra no desfazer da pessoa (Ctrl+Z) e aparece no registro da janela.";

fn ferramentas() -> Value {
    let mut todas = ferramentas_base().as_array().cloned().unwrap_or_default();
    todas.extend(crate::mcp_personagem::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::mcp_direcao::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::cenarios::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::clima::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::ambiente::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::fala::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::luzes::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::qualidade::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::estilo::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::pintura::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::esculpir::ferramentas().as_array().cloned().unwrap_or_default());
    todas.push(json!({"name":"exportar_unreal","description":"Faz o pacote desta cena para a Unreal Engine (pasta exportar-unreal/<cena>): cena.json em cm e eixos da Unreal, os GLB das peças, o mapa de altura 16 bits de cada terreno (com a escala do Landscape) e as câmeras dos planos. Personagens ainda não vão. Na Unreal, o script unreal/importar_criador.py monta o nível.","inputSchema":{"type":"object","properties":{}}}));
    todas.extend(crate::sons::ferramentas().as_array().cloned().unwrap_or_default());
    todas.extend(crate::receitas_ui::ferramentas().as_array().cloned().unwrap_or_default());
    Value::Array(todas)
}

fn ferramentas_base() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    json!([
        {"name":"ler_projeto","description":"Lê a cena aberta: arquivo, notas e todas as peças (id, nome, modelo, posição, giro, escala e tamanho em metros).",
         "inputSchema":{"type":"object","properties":{}}},
        {"name":"buscar_catalogo","description":"Procura modelos no catálogo (Polyfork + modelos próprios + o que veio do Blender). Nomes em inglês. tipo character = todos os bonecos (Polyfork e as pessoas da Yala, ex.: texto 'Pessoa'). Devolve id, título, tipo, kit e triângulos.",
         "inputSchema":{"type":"object","properties":{
            "texto":{"type":"string","description":"palavras do nome, ex.: 'park bench'"},
            "tipo":{"type":"string","enum":["building","prop","vehicle","terrain","character","animal","attachment","hand","ultra","meus"]},
            "kit":{"type":"string","description":"id do kit, ex.: 'campground-lake-ad32b0'"},
            "limite":{"type":"integer","description":"padrão 25"}}}},
        {"name":"listar_kits","description":"Lista os kits temáticos do catálogo (conjuntos de peças que combinam).",
         "inputSchema":{"type":"object","properties":{}}},
        {"name":"por","description":"Põe um modelo do catálogo na cena. Sem z, assenta na superfície mais alta naquele ponto. Devolve o id da peça e o tamanho.",
         "inputSchema":{"type":"object","required":["modelo","x","y"],"properties":{
            "modelo":{"type":"string","description":"id do catálogo"},
            "x":num("metros"),"y":num("metros"),"z":num("metros (opcional)"),
            "giro":num("graus em volta do Z"),"escala":num("1 = tamanho original"),
            "olhar_para":{"description":"[x,y] ou id de peça: vira a frente do modelo para esse ponto (no lugar de 'giro')"},
            "nome":{"type":"string","description":"nome na cena, ex.: 'Banco da praça'"},
            "colecao":{"type":"string","description":"coleção do Blender"},
            "notas":{"type":"string"}}}},
        {"name":"mover","description":"Muda posição, giro, escala, nome ou notas de uma peça. assentar=true põe a peça em cima da superfície embaixo dela.",
         "inputSchema":{"type":"object","required":["id"],"properties":{
            "id":{"type":"string"},"x":num("metros"),"y":num("metros"),"z":num("metros"),
            "giro":num("graus em volta do Z (absoluto)"),"escala":num(""),
            "esticar":{"type":"array","items":{"type":"number"},"description":"[x,y,z] nos eixos da peça (1 = normal): estica sem repetir"},
            "grupo":{"type":"string","description":"nome do grupo ('' tira do grupo)"},
            "encaixar":{"type":"boolean","description":"depois de mover, a ponta da peça (e do grupo dela) encaixa na ponta mais perto, como no The Sims (até 0,45 m)"},
            "olhar_para":{"description":"[x,y] ou id de peça: vira a frente do modelo para esse ponto"},
            "nome":{"type":"string"},"notas":{"type":"string"},"colecao":{"type":"string"},
            "aberto":num("0 = fechado, 1 = aberto: portas, tampas e gavetas dos objetos que têm a animação open (os feitos por receita com articulations)"),
            "assentar":{"type":"boolean"}}}},
        {"name":"esticar","description":"Estica uma peça pela ponta, como puxar a alça: 'repartir' repete a peça lado a lado (as cópias ficam num grupo); 'inteiro' estica o modelo sem repetir.",
         "inputSchema":{"type":"object","required":["id","comprimento"],"properties":{
            "id":{"type":"string"},"comprimento":num("metros do total depois de esticar"),
            "modo":{"type":"string","enum":["repartir","inteiro"],"description":"padrão repartir"},
            "lado":{"type":"string","enum":["fim","comeco"],"description":"qual ponta puxa (padrão fim)"}}}},
        {"name":"apagar","description":"Apaga uma ou mais peças.",
         "inputSchema":{"type":"object","properties":{"id":{"type":"string"},"ids":{"type":"array","items":{"type":"string"}}}}},
        {"name":"selecionar","description":"Seleciona peças na janela (a principal em amarelo, as outras em laranja) para a pessoa ver quais são.",
         "inputSchema":{"type":"object","properties":{"id":{"type":"string"},"ids":{"type":"array","items":{"type":"string"}}}}},
        {"name":"copiar_formato","description":"Pincel de formato: copia a altura (z), o giro e o tamanho de uma peça para outras, que ficam no mesmo X e Y.",
         "inputSchema":{"type":"object","required":["de","para"],"properties":{"de":{"type":"string"},"para":{"type":"array","items":{"type":"string"}},
            "altura":{"type":"boolean"},"giro":{"type":"boolean"},"escala":{"type":"boolean"}}}},
        {"name":"desfazer","description":"Desfaz o último passo (o mesmo Ctrl+Z da pessoa).","inputSchema":{"type":"object","properties":{"vezes":{"type":"integer"}}}},
        {"name":"camera","description":"Aponta a câmera da janela. alvo = [x,y,z] ou id de peça. angulo 0 = de frente (do -Y), 90 = da direita; altura em graus acima do horizonte.",
         "inputSchema":{"type":"object","properties":{
            "alvo":{"description":"[x,y,z] em metros ou id de peça"},
            "distancia":num("metros"),"angulo":num("graus"),"altura":num("graus, 90 = de cima")}}},
        {"name":"foto","description":"Tira uma foto da cena 3D pelo ângulo da câmera atual (funciona mesmo com a janela minimizada). com_interface=true fotografa a janela inteira, com os painéis.",
         "inputSchema":{"type":"object","properties":{"com_interface":{"type":"boolean"}}}},
        {"name":"notas_da_cena","description":"Lê ou troca as notas da cena (o que é para fazer, pedidos, pendências).",
         "inputSchema":{"type":"object","properties":{"texto":{"type":"string","description":"se vier, substitui as notas"}}}},
        {"name":"salvar","description":"Salva a cena no arquivo atual (ou em 'arquivo', um caminho .cena).",
         "inputSchema":{"type":"object","properties":{"arquivo":{"type":"string"}}}},
        {"name":"abrir","description":"Abre outra cena (.cena). Mudanças não salvas da cena atual são salvas antes.",
         "inputSchema":{"type":"object","required":["arquivo"],"properties":{"arquivo":{"type":"string"}}}},
        {"name":"blender_listar","description":"Lista as cenas (e câmeras) de um arquivo .blend, sem abrir o Blender na tela.",
         "inputSchema":{"type":"object","required":["arquivo"],"properties":{"arquivo":{"type":"string","description":"caminho do .blend"}}}},
        {"name":"blender_trazer","description":"Traz uma cena do Blender para o Criador: cada objeto vira uma peça (modelos repetidos são exportados uma vez), com câmeras, luzes, coleções, ações e esqueletos guardados em 'blender'. Abre a cena ao terminar. Pode levar minutos em cenas grandes.",
         "inputSchema":{"type":"object","properties":{
            "arquivo":{"type":"string","description":"padrão: o .blend de onde a cena aberta veio"},"cena":{"type":"string"},"abrir":{"type":"boolean","description":"padrão true"},
            "mesclar":{"type":"boolean","description":"true: atualiza a cena ABERTA (modelos e animações da Yala, peças novas do Blender) sem perder o que foi feito no Criador"}}}},
        {"name":"blender_enviar","description":"Monta a cena aberta no Blender e salva num .blend NOVO (o original nunca é sobrescrito). Se a cena veio do Blender, usa o mesmo arquivo e a mesma cena como base: objetos da Yala só mudam de lugar, apagados viram escondidos. Com previa=true devolve uma foto renderizada no Blender do mesmo ângulo da câmera do Criador.",
         "inputSchema":{"type":"object","properties":{
            "base":{"type":"string","description":".blend de base (padrão: o de origem da cena; vazio = arquivo novo)"},
            "cena_destino":{"type":"string","description":"cena do Blender onde montar"},
            "saida":{"type":"string","description":"caminho do .blend a gerar (padrão: saida-blender/<nome>-criador.blend)"},
            "previa":{"type":"boolean","description":"padrão true"},
            "renderizar_planos":{"type":"boolean","description":"renderiza começo, meio e fim de cada plano pela câmera do plano (9:16) e devolve uma folha com tudo"}}}},
        {"name":"tarefas","description":"Mostra as tarefas do Blender (rodando, prontas, com erro).","inputSchema":{"type":"object","properties":{}}},
        {"name":"formatos","description":"Que formatos 3D o Criador abre.","inputSchema":{"type":"object","properties":{}}},
        {"name":"guia_modelar","description":"Leia antes de modelar_3d: como escrever um objeto 3D em sand3d (o vocabulário inteiro em ~3600 tokens) e as regras do Criador (frente para -Y, low poly, unidades). parte: 'api' (padrão), 'montagem' (objetos de várias peças e juntas), 'exemplos' (lista) ou o nome de um exemplo (ex.: 'lamp').",
         "inputSchema":{"type":"object","properties":{"parte":{"type":"string"}}}},
        {"name":"modelar_3d","description":"Cria um modelo 3D novo escrevendo um programa sand3d (Python curto, `import sand3d as s3d`; leia guia_modelar antes). O Blender roda o programa, faz o GLB em metros, tira uma foto e põe no catálogo (aba Meus). Devolve a foto, o tamanho em metros, os triângulos e o id para 'por'. Se der erro, diz a linha. Refazer com o mesmo nome troca o modelo nas peças da cena.",
         "inputSchema":{"type":"object","required":["nome","programa"],"properties":{
            "nome":{"type":"string","description":"nome do modelo, ex.: 'Banca de jornal'"},
            "programa":{"type":"string","description":"o código Python; a última função sem parâmetros obrigatórios é chamada (ou defina resultado = ...)"},
            "chamar":{"type":"string","description":"opcional: o que chamar, ex.: \"banca(w=2.4, cor='#2e7d4f')\""},
            "atualizar_pecas":{"type":"boolean","description":"padrão true: peças da cena com a versão antiga passam para a nova"}}}},
        {"name":"programa_do_modelo","description":"Mostra o programa sand3d de um modelo feito com modelar_3d (id do catálogo 'meus/...' ou id de peça), para ajustar e mandar de novo.",
         "inputSchema":{"type":"object","properties":{"modelo":{"type":"string"},"id":{"type":"string","description":"id de peça"}}}},
        {"name":"importar_arquivo","description":"Traz um arquivo 3D seu para o catálogo (aba Meus): GLB/glTF direto; FBX, OBJ, PLY, STL, USD, Alembic, .blend e .bbmodel (Blockbench) são convertidos pelo Blender. Devolve o id no catálogo (use em 'por') e o tamanho, com aviso se parecer estar em milímetros.",
         "inputSchema":{"type":"object","required":["arquivo"],"properties":{"arquivo":{"type":"string","description":"caminho completo"}}}},
        {"name":"botoes_modelo","description":"Os botões de um modelo do Polyfork (ele é um programa: cores, estação, portas abertas, desgaste...): tipo, padrão, opções, limites e descrição, mais os presets.",
         "inputSchema":{"type":"object","properties":{"modelo":{"type":"string","description":"id do catálogo"},"id":{"type":"string","description":"ou a peça"}}}},
        {"name":"aplicar_botoes","description":"Gera de novo o modelo de uma peça com os botões escolhidos (somam aos que ela já tem). restaurar=true volta ao modelo original.",
         "inputSchema":{"type":"object","required":["id"],"properties":{"id":{"type":"string"},"botoes":{"type":"object"},"restaurar":{"type":"boolean"}}}},
    ])
}

// ---------------------------------------------------------------- lado da janela 3D

pub fn num(args: &Value, k: &str) -> Option<f32> {
    args.get(k).and_then(|v| v.as_f64()).map(|v| v as f32)
}
pub fn texto<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(|v| v.as_str())
}

/// Número limpo para a IA ler (3 casas), sem o "2.427000045" do f32.
pub fn r3(v: f32) -> f64 {
    ((v as f64) * 1000.0).round() / 1000.0
}

/// Giro (graus em Z) que deixa a frente do modelo virada para o ponto (x, y).
/// Com giro 0 a frente dos modelos glTF olha para -Y no Blender; girando θ ela olha para (sen θ, -cos θ).
pub fn giro_olhando(de: [f32; 2], para: [f32; 2]) -> Option<f32> {
    let (dx, dy) = (para[0] - de[0], para[1] - de[1]);
    if dx.abs() < 1e-6 && dy.abs() < 1e-6 {
        return None;
    }
    Some(dx.atan2(-dy).to_degrees().rem_euclid(360.0))
}

pub fn ponto_2d(v: Option<&Value>, ctx: &Contexto) -> Option<[f32; 2]> {
    match v? {
        Value::Array(a) if a.len() >= 2 => Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32]),
        Value::String(id) => ctx.doc.cena.peca(id).map(|p| [p.pos[0], p.pos[1]]),
        _ => None,
    }
}

pub fn info_peca(p: &Peca, lim: Option<&Limites>) -> Value {
    let mut v = json!({
        "id": p.id, "nome": p.nome, "modelo": p.modelo,
        "pos": p.pos.map(r3), "giro_z": r3(p.giro[2]), "escala": r3(p.escala),
    });
    if p.esticar != [1.0; 3] {
        v["esticar"] = json!(p.esticar.map(r3));
    }
    if let Some(g) = &p.grupo {
        v["grupo"] = json!(g);
    }
    if p.giro[0] != 0.0 || p.giro[1] != 0.0 {
        v["giro"] = json!(p.giro.map(r3));
    }
    if let Some(l) = lim.filter(|l| l.prontos) {
        let t = l.tamanho(p.escala);
        // Blender: largura X, profundidade Y, altura Z
        v["tamanho_m"] = json!({"x": r3(t.x), "y": r3(t.z), "z": r3(t.y)});
        v["base_z"] = json!(r3(p.pos[2] - l.pe(p.escala)));
    } else {
        v["tamanho_m"] = json!("carregando");
    }
    if let Some(c) = &p.colecao {
        v["colecao"] = json!(c);
    }
    if !p.notas.is_empty() {
        v["notas"] = json!(p.notas);
    }
    v
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct Contexto<'w, 's> {
    pub doc: ResMut<'w, Doc>,
    pub catalogo: ResMut<'w, Catalogo>,
    pub selecao: ResMut<'w, Selecao>,
    pub registro: ResMut<'w, Registro>,
    pub orbita: ResMut<'w, Orbita>,
    pub config: ResMut<'w, Config>,
    pub modo: ResMut<'w, EstadoModo>,
    pub pendentes: ResMut<'w, Pendentes>,
    pub fotos: ResMut<'w, FotosPendentes>,
    pub tarefas: Res<'w, crate::ponte::Tarefas>,
    pub bib: ResMut<'w, crate::personagem::BibliotecaPoses>,
    pub corpos: ResMut<'w, crate::personagem::CacheCorpos>,
    pub esqueletos: Query<'w, 's, (Entity, &'static PecaId, &'static crate::personagem::Esqueleto)>,
    pub filhos: Query<'w, 's, &'static Children>,
    pub ray_cast: MeshRayCast<'w, 's>,
    pub tempo: ResMut<'w, crate::direcao::Tempo>,
    pub vivo: ResMut<'w, Vivo>,
    pub botoes: Res<'w, crate::conversao::CacheBotoes>,
    pub pecas: Query<'w, 's, (Entity, &'static PecaId, &'static Limites)>,
    pub atuacao: ResMut<'w, crate::atuacao::Atuacao>,
    pub previa: ResMut<'w, crate::atuacao::Previa>,
    pub fotos_cenario: Res<'w, crate::cenarios::FotosCenario>,
    pub gravacao: ResMut<'w, crate::gravar::Gravacao>,
    pub ritmo: Res<'w, crate::qualidade::Ritmo>,
    pub escultura: ResMut<'w, crate::esculpir::Escultura>,
}

impl Contexto<'_, '_> {
    pub fn limites(&self, id: &str) -> Option<Limites> {
        self.pecas.iter().find(|(_, p, _)| p.0 == id).map(|(_, _, l)| *l)
    }
}

pub fn processar(canal: Res<CanalMcp>, mut ctx: Contexto, mut commands: Commands) {
    let pedidos: Vec<Pedido> = match canal.receptor.lock() {
        Ok(rx) => rx.try_iter().collect(),
        Err(_) => return,
    };
    for pedido in pedidos {
        let Pedido { ferramenta, args, responder } = pedido;
        let resultado = executar(&ferramenta, &args, &mut ctx, &mut commands, &responder);
        if let Some(r) = resultado {
            let _ = responder.send(r);
        }
    }
}

/// Devolve `None` quando a resposta vai sair depois (foto, ou peça carregando).
fn executar(f: &str, a: &Value, ctx: &mut Contexto, commands: &mut Commands, responder: &Sender<Resposta>) -> Option<Resposta> {
    match f {
        "_vivo_cena" => {
            ctx.vivo.contato(a.get("rev").and_then(|v| v.as_u64()).unwrap_or(0) != ctx.doc.revisao);
            let rev = a.get("rev").and_then(|v| v.as_u64()).unwrap_or(0);
            if rev == ctx.doc.revisao {
                return Some(Resposta::texto(json!({"rev": rev, "igual": true}).to_string()));
            }
            Some(Resposta::texto(
                json!({"rev": ctx.doc.revisao, "cena": ctx.doc.cena, "arquivo_poses": ctx.config.arquivo_poses, "pasta_kits": ctx.config.pasta_kits}).to_string(),
            ))
        }
        "_vivo_mudou" => {
            let lista = a.get("mudancas").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let tres = |v: Option<&Value>| -> Option<[f32; 3]> {
                let l = v?.as_array()?;
                Some([0, 1, 2].map(|i| l.get(i).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32))
            };
            let mut feitas = 0;
            if !lista.is_empty() {
                // um passo de desfazer por lote: o Ctrl+Z do Criador desfaz o que veio do Blender
                ctx.doc.editar(|c| {
                    for m in &lista {
                        let Some(id) = m.get("id").and_then(|v| v.as_str()) else { continue };
                        if let Some(p) = c.peca_mut(id) {
                            if let Some(v) = tres(m.get("pos")) {
                                p.pos = v.map(arredonda);
                            }
                            if let Some(v) = tres(m.get("giro")) {
                                p.giro = v.map(|g| (g * 100.0).round() / 100.0);
                            }
                            if let Some(v) = m.get("escala").and_then(|v| v.as_f64()) {
                                p.escala = (v as f32).max(0.0001);
                            }
                            feitas += 1;
                        }
                    }
                });
                ctx.vivo.recebidas += feitas;
                if feitas > 0 {
                    ctx.registro.add(format!("Blender ao vivo: {feitas} peça(s) mexida(s) lá"));
                }
            }
            ctx.vivo.contato(false);
            Some(Resposta::texto(json!({"rev": ctx.doc.revisao, "aplicadas": feitas}).to_string()))
        }
        "ler_projeto" => {
            let pecas: Vec<Value> = ctx.doc.cena.mundo.pecas.iter().map(|p| info_peca(p, ctx.limites(&p.id).as_ref())).collect();
            Some(Resposta::json(json!({
                "arquivo": ctx.doc.caminho.display().to_string(),
                "nome": ctx.doc.cena.nome,
                "salvo": !ctx.doc.modificado(),
                "notas": ctx.doc.cena.notas,
                "eixos": ctx.doc.cena.eixos,
                "selecionada": ctx.selecao.id,
                "pecas": pecas,
                "elenco": ctx.doc.cena.elenco.len(),
                "planos": ctx.doc.cena.planos.iter().map(|p| format!("{} · {} · {} s", p.id, p.titulo, p.segundos)).collect::<Vec<_>>(),
                "blender": ctx.doc.cena.blender,
                "blender_ao_vivo": ctx.vivo.conectado(),
            })))
        }
        "buscar_catalogo" => {
            let limite = a.get("limite").and_then(|v| v.as_u64()).unwrap_or(25).min(200) as usize;
            let achados = ctx.catalogo.filtrar(texto(a, "texto").unwrap_or(""), texto(a, "tipo").unwrap_or(""), texto(a, "kit").unwrap_or(""));
            let total = achados.len();
            let itens: Vec<Value> = achados
                .into_iter()
                .take(limite)
                .map(|i| {
                    json!({"id": i.id, "titulo": i.titulo, "tipo": i.tipo, "aba": nome_aba(&i.tipo),
                           "kit": i.kit.as_deref().and_then(|k| ctx.catalogo.titulo_kit(k)), "triangulos": i.triangulos})
                })
                .collect();
            Some(Resposta::json(json!({"total": total, "mostrando": itens.len(), "itens": itens})))
        }
        "listar_kits" => Some(Resposta::json(json!(ctx.catalogo.kits))),
        "por" => {
            let Some(modelo) = texto(a, "modelo") else { return Some(Resposta::erro("falta 'modelo'")) };
            let Some(item) = ctx.catalogo.por_id(modelo).cloned() else {
                return Some(Resposta::erro(format!("modelo '{modelo}' não está no catálogo; use buscar_catalogo")));
            };
            if item.converter {
                return Some(Resposta::erro(format!("'{modelo}' ainda não foi convertido: use importar_arquivo com {}", item.original.clone().unwrap_or_default())));
            }
            let (Some(x), Some(y)) = (num(a, "x"), num(a, "y")) else { return Some(Resposta::erro("faltam x e y")) };
            let z = num(a, "z");
            let giro = match ponto_2d(a.get("olhar_para"), ctx) {
                Some(alvo) => giro_olhando([x, y], alvo).unwrap_or(0.0),
                None => num(a, "giro").unwrap_or(0.0),
            };
            let nome = texto(a, "nome").map(String::from).unwrap_or_else(|| item.titulo.clone());
            let mut id = String::new();
            ctx.doc.editar(|c| {
                id = c.novo_id();
                c.mundo.pecas.push(Peca {
                    id: id.clone(),
                    nome: nome.clone(),
                    modelo: item.id.clone(),
                    arquivo: item.arquivo.clone(),
                    pos: [arredonda(x), arredonda(y), arredonda(z.unwrap_or(0.0))],
                    giro: [0.0, 0.0, giro],
                    escala: num(a, "escala").unwrap_or(1.0),
                    esticar: crate::cena::um3(),
                    grupo: None,
                    colecao: texto(a, "colecao").map(String::from),
                    notas: texto(a, "notas").unwrap_or("").to_string(),
                    ficha: None,
                    pose: None,
                    extra: Default::default(),
                });
            });
            ctx.registro.add(format!("IA pôs {nome} ({id})"));
            ctx.selecao.so(Some(id.clone()));
            ctx.pendentes.0.push(Pendente {
                id,
                assentar: z.is_none(),
                responder: responder.clone(),
                desde: Instant::now(),
                acao: "posta".into(),
                junto: None,
            });
            None
        }
        "mover" => {
            let Some(id) = texto(a, "id").map(String::from) else { return Some(Resposta::erro("falta 'id'")) };
            if ctx.doc.cena.peca(&id).is_none() {
                return Some(Resposta::erro(format!("não existe peça '{id}'")));
            }
            let olhar = ponto_2d(a.get("olhar_para"), ctx);
            ctx.doc.editar(|c| {
                if let Some(p) = c.peca_mut(&id) {
                    if let Some(v) = num(a, "x") { p.pos[0] = arredonda(v); }
                    if let Some(v) = num(a, "y") { p.pos[1] = arredonda(v); }
                    if let Some(v) = num(a, "z") { p.pos[2] = arredonda(v); }
                    if let Some(v) = num(a, "giro") { p.giro[2] = v.rem_euclid(360.0); }
                    if let Some(v) = num(a, "escala") { p.escala = v.max(0.001); }
                    if let Some(l) = a.get("esticar").and_then(|v| v.as_array()) {
                        for (i, x) in l.iter().take(3).enumerate() {
                            if let Some(x) = x.as_f64() { p.esticar[i] = (x as f32).max(0.01); }
                        }
                    }
                    if let Some(v) = texto(a, "grupo") { p.grupo = if v.is_empty() { None } else { Some(v.into()) }; }
                    if let Some(v) = texto(a, "nome") { p.nome = v.into(); }
                    if let Some(v) = texto(a, "notas") { p.notas = v.into(); }
                    if let Some(v) = texto(a, "colecao") { p.colecao = if v.is_empty() { None } else { Some(v.into()) }; }
                    if let Some(v) = num(a, "aberto") { crate::movimentos::por_aberto(p, v); }
                    if let Some(g) = olhar.and_then(|alvo| giro_olhando([p.pos[0], p.pos[1]], alvo)) { p.giro[2] = g; }
                }
            });
            if a.get("encaixar").and_then(|v| v.as_bool()).unwrap_or(false) {
                let limites: std::collections::HashMap<String, Limites> = ctx.pecas.iter().map(|(_, pid, l)| (pid.0.clone(), *l)).collect();
                if let Some((d, _)) = crate::encaixe::encaixe_da_peca(&ctx.doc.cena, &id, &limites, crate::encaixe::LIMIAR) {
                    let membros = ctx.doc.cena.membros(&id);
                    ctx.doc.mexer(|c| {
                        for m in &membros {
                            if let Some(p) = c.peca_mut(m) {
                                p.pos[0] = arredonda(p.pos[0] + d[0]);
                                p.pos[1] = arredonda(p.pos[1] + d[1]);
                            }
                        }
                    });
                }
            }
            let nome = ctx.doc.cena.peca(&id).map(|p| p.nome.clone()).unwrap_or_default();
            ctx.registro.add(format!("IA mudou {nome} ({id})"));
            ctx.pendentes.0.push(Pendente {
                id,
                assentar: a.get("assentar").and_then(|v| v.as_bool()).unwrap_or(false),
                responder: responder.clone(),
                desde: Instant::now(),
                acao: "movida".into(),
                junto: None,
            });
            None
        }
        "esticar" => {
            let Some(id) = texto(a, "id").map(String::from) else { return Some(Resposta::erro("falta 'id'")) };
            let Some(inicio) = ctx.doc.cena.peca(&id).cloned() else { return Some(Resposta::erro(format!("não existe peça '{id}'"))) };
            let Some(lim) = ctx.pecas.iter().find(|(_, pid, _)| pid.0 == id).map(|(_, _, l)| *l).filter(|l| l.prontos) else {
                return Some(Resposta::erro("o modelo ainda está carregando; tente de novo"));
            };
            let l = num(a, "comprimento").unwrap_or(1.0);
            let repartir = texto(a, "modo") != Some("inteiro");
            let lado = if texto(a, "lado") == Some("comeco") { -1.0 } else { 1.0 };
            let mut copias = vec![];
            let mut grupo = inicio.grupo.clone();
            ctx.doc.editar(|c| crate::encaixe::esticar_ate(c, &id, &inicio, &lim, lado, l, repartir, &mut copias, &mut grupo));
            ctx.registro.add(format!("IA esticou {} ({id})", inicio.nome));
            let mut ids = vec![id.clone()];
            ids.extend(copias.iter().cloned());
            let pecas: Vec<Value> = ids.iter().filter_map(|i| ctx.doc.cena.peca(i)).map(|p| info_peca(p, None)).collect();
            Some(Resposta::json(json!({"modo": if repartir { "repartir" } else { "inteiro" }, "grupo": grupo, "pecas": pecas})))
        }
        "apagar" => {
            let mut ids: Vec<String> = a.get("ids").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if let Some(i) = texto(a, "id") {
                ids.push(i.into());
            }
            if ids.is_empty() {
                return Some(Resposta::erro("diga 'id' ou 'ids'"));
            }
            let existentes: HashSet<String> = ctx.doc.cena.mundo.pecas.iter().map(|p| p.id.clone()).collect();
            let (ok, faltam): (Vec<_>, Vec<_>) = ids.into_iter().partition(|i| existentes.contains(i));
            if !ok.is_empty() {
                let alvo: HashSet<String> = ok.iter().cloned().collect();
                ctx.doc.editar(|c| c.mundo.pecas.retain(|p| !alvo.contains(&p.id)));
                ctx.registro.add(format!("IA apagou {}", ok.join(", ")));
                if ctx.selecao.id.as_ref().is_some_and(|s| alvo.contains(s)) {
                    ctx.selecao.so(None);
                }
            }
            Some(Resposta::json(json!({"apagadas": ok, "nao_existiam": faltam})))
        }
        "selecionar" => {
            let mut ids: Vec<String> = a.get("ids").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if let Some(i) = texto(a, "id") {
                ids.insert(0, i.into());
            }
            ids.retain(|i| ctx.doc.cena.peca(i).is_some());
            ctx.selecao.definir(ids);
            Some(Resposta::json(json!({"selecionadas": ctx.selecao.todos()})))
        }
        "copiar_formato" => {
            let Some(de) = texto(a, "de") else { return Some(Resposta::erro("falta 'de' (a peça modelo)")) };
            let Some(fonte) = ctx.doc.cena.peca(de).cloned() else { return Some(Resposta::erro(format!("não existe peça '{de}'"))) };
            let para: Vec<String> = a.get("para").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let f = crate::estado::Formato {
                copiado: Some(crate::estado::FormatoCopiado { de: fonte.nome.clone(), z: fonte.pos[2], giro: fonte.giro, escala: fonte.escala, esticar: fonte.esticar }),
                altura: a.get("altura").and_then(|v| v.as_bool()).unwrap_or(true),
                giro: a.get("giro").and_then(|v| v.as_bool()).unwrap_or(true),
                escala: a.get("escala").and_then(|v| v.as_bool()).unwrap_or(true),
            };
            let mut feitas = vec![];
            ctx.doc.editar(|c| {
                for i in &para {
                    if let Some(p) = c.peca_mut(i) {
                        f.aplicar(p);
                        feitas.push(i.clone());
                    }
                }
            });
            ctx.registro.add(format!("IA copiou o formato de {} para {} peça(s)", fonte.nome, feitas.len()));
            Some(Resposta::json(json!({"aplicado_em": feitas, "altura": fonte.pos[2], "giro": fonte.giro, "escala": fonte.escala})))
        }
        "desfazer" => {
            let n = a.get("vezes").and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 50);
            let mut feitos = 0;
            for _ in 0..n {
                if ctx.doc.desfazer() {
                    feitos += 1;
                }
            }
            ctx.registro.add(format!("IA desfez {feitos} passo(s)"));
            Some(Resposta::texto(format!("desfeitos {feitos} passo(s)")))
        }
        "camera" => {
            match a.get("alvo") {
                Some(Value::String(id)) => match ctx.doc.cena.peca(id).cloned() {
                    Some(p) => {
                        let l = ctx.limites(id).filter(|l| l.prontos);
                        let base = blender_para_bevy(p.pos);
                        ctx.orbita.foco = match l {
                            Some(l) => base + Vec3::Y * (l.max.y + l.min.y) * 0.5 * p.escala,
                            None => base,
                        };
                        if num(a, "distancia").is_none() {
                            ctx.orbita.distancia = l.map(|l| (l.tamanho(p.escala).length() * 1.6).max(2.0)).unwrap_or(6.0);
                        }
                    }
                    None => return Some(Resposta::erro(format!("não existe peça '{id}'"))),
                },
                Some(Value::Array(v)) if v.len() == 3 => {
                    let p: Vec<f32> = v.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
                    ctx.orbita.foco = blender_para_bevy([p[0], p[1], p[2]]);
                }
                Some(_) => return Some(Resposta::erro("alvo deve ser [x,y,z] ou id de peça")),
                None => {}
            }
            if let Some(d) = num(a, "distancia") { ctx.orbita.distancia = d.clamp(0.5, 400.0); }
            if let Some(g) = num(a, "angulo") { ctx.orbita.angulo = g; }
            if let Some(h) = num(a, "altura") { ctx.orbita.altura = h.clamp(-5.0, 89.0); }
            let o = &ctx.orbita;
            Some(Resposta::json(json!({"alvo": bevy_para_blender(o.foco).map(arredonda), "distancia": o.distancia, "angulo": o.angulo, "altura": o.altura})))
        }
        "foto" => {
            let largura_max = ctx.config.foto_largura_max;
            if a.get("com_interface").and_then(|v| v.as_bool()).unwrap_or(false) {
                // a janela inteira, com os painéis (não funciona com a janela minimizada)
                let mut tx = Some(responder.clone());
                commands.spawn(Screenshot::primary_window()).observe(move |ev: On<ScreenshotCaptured>| {
                    let Some(tx) = tx.take() else { return };
                    let _ = tx.send(resposta_da_imagem(&ev.image, largura_max, true));
                });
            } else {
                ctx.fotos.0.push((responder.clone(), 0));
            }
            None
        }
        "notas_da_cena" => {
            if let Some(t) = texto(a, "texto") {
                let t = t.to_string();
                ctx.doc.editar(|c| c.notas = t);
                ctx.registro.add("IA atualizou as notas da cena");
            }
            Some(Resposta::texto(ctx.doc.cena.notas.clone()))
        }
        "salvar" => {
            if let Some(arq) = texto(a, "arquivo") {
                ctx.doc.caminho = std::path::PathBuf::from(arq);
            }
            match ctx.doc.salvar() {
                Ok(()) => {
                    ctx.config.cena_inicial = ctx.doc.caminho.display().to_string();
                    let _ = ctx.config.salvar();
                    ctx.registro.add(format!("IA salvou {}", ctx.doc.caminho.display()));
                    Some(Resposta::texto(format!("salvo em {}", ctx.doc.caminho.display())))
                }
                Err(e) => Some(Resposta::erro(e)),
            }
        }
        "abrir" => {
            let Some(arq) = texto(a, "arquivo") else { return Some(Resposta::erro("falta 'arquivo'")) };
            let caminho = std::path::PathBuf::from(arq);
            match Cena::ler(&caminho) {
                Ok(c) => {
                    if ctx.doc.modificado() {
                        let _ = ctx.doc.salvar();
                    }
                    ctx.doc.trocar(c, caminho.clone());
                    ctx.selecao.so(None);
                    ctx.modo.0 = Modo::Normal;
                    ctx.config.cena_inicial = caminho.display().to_string();
                    let _ = ctx.config.salvar();
                    ctx.registro.add(format!("IA abriu {}", caminho.display()));
                    Some(Resposta::texto(format!("aberta: {} peças", ctx.doc.cena.mundo.pecas.len())))
                }
                Err(e) => Some(Resposta::erro(e)),
            }
        }
        "blender_listar" => {
            let Some(arq) = texto(a, "arquivo") else { return Some(Resposta::erro("falta 'arquivo' (.blend)")) };
            crate::ponte::listar(&ctx.tarefas, &ctx.config, arq, Some(responder.clone()));
            None
        }
        "blender_trazer" => {
            let de_cena = |k: &str| ctx.doc.cena.blender.get(k).and_then(|v| v.as_str()).map(String::from);
            let (arq_padrao, cena_padrao) = (de_cena("arquivo"), de_cena("cena"));
            let (Some(arq), Some(cena)) = (texto(a, "arquivo").or(arq_padrao.as_deref()), texto(a, "cena").or(cena_padrao.as_deref())) else {
                return Some(Resposta::erro("faltam 'arquivo' (.blend) e 'cena' (use blender_listar)"));
            };
            let abrir = a.get("abrir").and_then(|v| v.as_bool()).unwrap_or(true);
            let mesclar = a.get("mesclar").and_then(|v| v.as_bool()).unwrap_or(false);
            ctx.registro.add(format!("IA está {} '{cena}' do Blender…", if mesclar { "atualizando" } else { "trazendo" }));
            crate::ponte::trazer_com(&ctx.tarefas, &ctx.config, arq, cena, abrir && !mesclar, mesclar, Some(responder.clone()));
            None
        }
        "blender_enviar" => {
            let pedido = crate::ponte::PedidoEnvio {
                base: texto(a, "base").map(String::from),
                cena_destino: texto(a, "cena_destino").map(String::from),
                saida: texto(a, "saida").map(String::from),
                previa: a.get("previa").and_then(|v| v.as_bool()).unwrap_or(true),
                renderizar_planos: a.get("renderizar_planos").and_then(|v| v.as_bool()).unwrap_or(false),
            };
            let orbita = Orbita { foco: ctx.orbita.foco, angulo: ctx.orbita.angulo, altura: ctx.orbita.altura, distancia: ctx.orbita.distancia };
            match crate::ponte::enviar(&ctx.tarefas, &ctx.config, &mut ctx.doc, &orbita, pedido, Some(responder.clone())) {
                Ok(_) => {
                    ctx.registro.add("IA está mandando a cena para o Blender…");
                    None
                }
                Err(e) => Some(Resposta::erro(e)),
            }
        }
        "tarefas" => Some(Resposta::json(ctx.tarefas.resumo())),
        "formatos" => Some(Resposta::json(json!({
            "direto": ["glb", "gltf"],
            "pelo_blender": crate::conversao::FORMATOS,
            "modelos_js": "todo modelo do Polyfork tem botões (botoes_modelo / aplicar_botoes)",
        }))),
        "guia_modelar" => {
            let docs = std::path::Path::new(&ctx.config.script_ponte).parent().map(|p| p.join("vendor").join("sand3d-docs")).unwrap_or_default();
            let ler = |n: &str| std::fs::read_to_string(docs.join(n)).map_err(|e| format!("não achei {} ({e})", docs.join(n).display()));
            let exemplos = || -> Vec<String> {
                let mut v: Vec<String> = std::fs::read_dir(docs.join("exemplos"))
                    .map(|it| it.flatten().filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().to_string())).collect())
                    .unwrap_or_default();
                v.sort();
                v
            };
            let parte = texto(a, "parte").unwrap_or("api").trim().to_lowercase();
            let r = match parte.as_str() {
                "api" | "" => ler("criador.md").and_then(|c| ler("api.md").map(|api| format!("{c}\n\n---\n\n{api}"))),
                "montagem" | "guidelines" => ler("guidelines.md"),
                "exemplos" => Ok(format!("Exemplos (peça um pelo nome em 'parte'): {}", exemplos().join(", "))),
                nome => {
                    let limpo: String = nome.trim_end_matches(".py").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    if exemplos().contains(&limpo) {
                        ler(&format!("exemplos/{limpo}.py"))
                    } else {
                        Err(format!("não conheço '{nome}'; use 'api', 'montagem', 'exemplos' ou um destes: {}", exemplos().join(", ")))
                    }
                }
            };
            Some(match r {
                Ok(t) => Resposta::texto(t),
                Err(e) => Resposta::erro(e),
            })
        }
        "modelar_3d" => {
            let (Some(nome), Some(programa)) = (texto(a, "nome"), texto(a, "programa")) else {
                return Some(Resposta::erro("faltam 'nome' e 'programa' (leia guia_modelar)"));
            };
            let atualizar = a.get("atualizar_pecas").and_then(|v| v.as_bool()).unwrap_or(true);
            ctx.registro.add(format!("IA está modelando {nome} com a sand3d…"));
            match crate::conversao::modelar(&ctx.tarefas, &ctx.config, nome, programa, texto(a, "chamar"), atualizar, Some(responder.clone())) {
                Ok(_) => None,
                Err(e) => Some(Resposta::erro(e)),
            }
        }
        "programa_do_modelo" => {
            let modelo = match (texto(a, "modelo"), texto(a, "id")) {
                (Some(m), _) => m.to_string(),
                (None, Some(id)) => match ctx.doc.cena.peca(id) {
                    Some(p) => p.modelo.clone(),
                    None => return Some(Resposta::erro(format!("não existe peça '{id}'"))),
                },
                _ => return Some(Resposta::erro("diga 'modelo' (id do catálogo) ou 'id' (peça)")),
            };
            let arquivo = ctx.catalogo.por_id(&modelo).map(|i| i.arquivo.clone()).or_else(|| ctx.doc.cena.mundo.pecas.iter().find(|p| p.modelo == modelo).map(|p| p.arquivo.clone()));
            let py = arquivo.map(|a| std::path::PathBuf::from(a).with_extension("py"));
            Some(match py.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
                Some(t) => Resposta::texto(t),
                None => Resposta::erro(format!("'{modelo}' não foi feito com modelar_3d (não tem programa)")),
            })
        }
        "importar_arquivo" => {
            let Some(arq) = texto(a, "arquivo") else { return Some(Resposta::erro("falta 'arquivo'")) };
            let caminho = std::path::Path::new(arq);
            if !caminho.exists() {
                return Some(Resposta::erro(format!("o arquivo não existe: {arq}")));
            }
            if !ctx.config.arquivos_importados.iter().any(|x| x == arq) {
                ctx.config.arquivos_importados.push(arq.to_string());
                let _ = ctx.config.salvar();
            }
            let id = format!("arquivo:{arq}");
            if crate::conversao::precisa_converter(caminho) {
                ctx.registro.add(format!("IA está convertendo {arq}…"));
                match crate::conversao::converter(&ctx.tarefas, &ctx.config, arq, json!({}), Some(responder.clone())) {
                    Ok(_) => None,
                    Err(e) => Some(Resposta::erro(e)),
                }
            } else {
                *ctx.catalogo = Catalogo::carregar_com(&ctx.config);
                Some(Resposta::json(json!({"id_no_catalogo": id, "arquivo": arq})))
            }
        }
        "botoes_modelo" => {
            let modelo = match (texto(a, "modelo"), texto(a, "id")) {
                (Some(m), _) => m.to_string(),
                (None, Some(id)) => match ctx.doc.cena.peca(id) {
                    Some(p) => p.modelo.clone(),
                    None => return Some(Resposta::erro(format!("não existe peça '{id}'"))),
                },
                _ => return Some(Resposta::erro("diga 'modelo' (id do catálogo) ou 'id' (peça)")),
            };
            if let Some(info) = ctx.botoes.0.get(&modelo) {
                return Some(Resposta::json(info.clone()));
            }
            match crate::conversao::botoes_info(&ctx.tarefas, &ctx.config, &modelo, Some(responder.clone())) {
                Ok(_) => None,
                Err(e) => Some(Resposta::erro(e)),
            }
        }
        "aplicar_botoes" => {
            let Some(id) = texto(a, "id").map(String::from) else { return Some(Resposta::erro("falta 'id' (peça)")) };
            let Some(p) = ctx.doc.cena.peca(&id).cloned() else { return Some(Resposta::erro(format!("não existe peça '{id}'"))) };
            if a.get("restaurar").and_then(|v| v.as_bool()).unwrap_or(false) {
                let Some(item) = ctx.catalogo.por_id(&p.modelo).cloned() else { return Some(Resposta::erro("o modelo original não está no catálogo")) };
                ctx.doc.editar(|c| {
                    if let Some(x) = c.peca_mut(&id) {
                        x.arquivo = item.arquivo.clone();
                        x.extra.remove("botoes");
                    }
                });
                return Some(Resposta::texto("voltou ao modelo original"));
            }
            let mut botoes = p.extra.get("botoes").cloned().unwrap_or(json!({}));
            if let (Some(atual), Some(novos)) = (botoes.as_object_mut(), a.get("botoes").and_then(|v| v.as_object())) {
                for (k, v) in novos {
                    atual.insert(k.clone(), v.clone());
                }
            }
            ctx.registro.add(format!("IA está gerando {} com os botões escolhidos…", p.nome));
            match crate::conversao::botoes_gerar(&ctx.tarefas, &ctx.config, &p.modelo, &botoes, Some(&id), Some(responder.clone())) {
                Ok(_) => None,
                Err(e) => Some(Resposta::erro(e)),
            }
        }
        "listar_poses" | "salvar_pose" | "pose_atual" | "girar_osso" | "espelhar_pose" | "misturar_poses" | "apagar_pose" | "renomear_pose" | "elenco" | "ver_corpo" | "criar_ficha" | "editar_ficha" | "por_ator" | "posar"
        | "mao_em" | "sentar" | "maos_dadas" | "preparar_personagem" | "listar_expressoes" | "listar_movimentos" | "expressao"
        | "ver_movimento" => crate::mcp_personagem::executar(f, a, ctx, responder),
        "planos" | "criar_plano" | "editar_plano" | "camera_plano" | "efeitos_plano" | "acao" | "ver_plano" | "resumo_plano" | "conferir" | "notas_planos" | "gravar_video" => {
            Some(crate::mcp_direcao::executar(f, a, ctx))
        }
        nome if crate::cenarios::NOMES.contains(&nome) => {
            let fotos = ctx.fotos_cenario.clone();
            Some(crate::cenarios::executar(f, a, ctx, &fotos))
        }
        "clima" => Some(match crate::clima::executar(a, &mut ctx.doc, &ctx.config, &mut ctx.registro) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        nome if crate::receitas_ui::NOMES.contains(&nome) => crate::receitas_ui::executar(f, a, ctx, responder),
        "som" => Some(match crate::sons::executar(a, &mut ctx.doc, &ctx.config, &mut ctx.registro) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        "imagem" => Some(match crate::qualidade::executar(a, &mut ctx.doc, &mut ctx.registro, &ctx.ritmo, &ctx.config) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        "exportar_unreal" => Some({
            let pasta = crate::unreal::pasta_do_pacote(&ctx.config, &ctx.doc);
            match crate::unreal::exportar(&ctx.doc.cena, &pasta) {
                Ok(v) => {
                    ctx.registro.add(format!("IA fez o pacote para a Unreal em {}", pasta.display()));
                    Resposta::json(v)
                }
                Err(e) => Resposta::erro(e),
            }
        }),
        "esculpir" => Some(match crate::esculpir::executar(a, &mut ctx.escultura, &mut ctx.doc, &mut ctx.registro) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        "estilo" => Some(match crate::estilo::executar(a, &mut ctx.doc, &mut ctx.registro) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        "pintura" => Some(match crate::pintura::executar(a, &mut ctx.doc, &mut ctx.registro) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        "acender" => Some(match crate::luzes::executar(a, ctx) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        "fala" => Some(match crate::fala::executar(a, ctx) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        "luz" | "nevoa" => Some(match crate::ambiente::executar(f, a, &mut ctx.doc, &mut ctx.registro) {
            Ok(v) => Resposta::json(v),
            Err(e) => Resposta::erro(e),
        }),
        outro => Some(Resposta::erro(format!("ferramenta desconhecida: {outro}"))),
    }
}

fn resposta_da_imagem(img: &Image, largura_max: u32, janela: bool) -> Resposta {
    if img.width() < 16 || img.height() < 16 {
        return Resposta::erro(if janela {
            "a janela do Criador está minimizada; peça a foto sem 'com_interface' (só a cena) ou restaure a janela"
        } else {
            "a foto saiu vazia"
        });
    }
    match codificar_png(img, largura_max) {
        Ok(b64) => Resposta { conteudo: vec![Conteudo::Imagem { png_base64: b64 }], erro: false },
        Err(e) => Resposta::erro(format!("não consegui fazer a foto: {e}")),
    }
}

// ---------------------------------------------------------------- foto fora da tela

/// Câmera extra que desenha numa imagem (não na janela): a foto funciona com a janela minimizada.
#[derive(Component)]
pub struct CameraFoto;

#[derive(Resource)]
pub struct ImagemFoto {
    pub paisagem: Handle<Image>,
    /// 9:16, para a vista pela câmera do plano (igual ao render)
    pub retrato: Handle<Image>,
}

/// Fotos pedidas: (quem espera, quadros desde que a câmera ligou).
#[derive(Resource, Default)]
pub struct FotosPendentes(pub Vec<(Sender<Resposta>, u32)>);

pub fn criar_camera_foto(mut commands: Commands, mut imagens: ResMut<Assets<Image>>) {
    let formato = bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb;
    let h = imagens.add(Image::new_target_texture(1280, 720, formato, None));
    let retrato = imagens.add(Image::new_target_texture(720, 1280, formato, None));
    commands.spawn((
        Camera3d::default(),
        Camera { is_active: false, order: -1, ..default() },
        bevy::camera::RenderTarget::Image(h.clone().into()),
        Transform::default(),
        CameraFoto,
        Name::new("Câmera da foto"),
    ));
    commands.insert_resource(ImagemFoto { paisagem: h, retrato });
}

pub fn tirar_fotos(
    mut commands: Commands,
    mut pendentes: ResMut<FotosPendentes>,
    imagem: Res<ImagemFoto>,
    config: Res<Config>,
    tempo: Res<crate::direcao::Tempo>,
    mut em_retrato: Local<Option<bool>>,
    principal: Query<(&Transform, &Projection), (With<crate::construir::CameraPrincipal>, Without<CameraFoto>)>,
    mut foto: Query<(&mut Camera, &mut Transform, &mut Projection, &mut bevy::camera::RenderTarget), With<CameraFoto>>,
) {
    let Ok((mut cam, mut t, mut proj, mut alvo)) = foto.single_mut() else { return };
    if pendentes.0.is_empty() {
        if cam.is_active {
            cam.is_active = false;
        }
        return;
    }
    if let Some((p, pr)) = principal.iter().next() {
        *t = *p;
        *proj = pr.clone();
    }
    // pela câmera do plano: a foto sai em 9:16, igual ao render
    let retrato = tempo.vista && tempo.plano.is_some();
    let img = if retrato { imagem.retrato.clone() } else { imagem.paisagem.clone() };
    if *em_retrato != Some(retrato) {
        *alvo = bevy::camera::RenderTarget::Image(img.clone().into());
        *em_retrato = Some(retrato);
    }
    cam.is_active = true;
    let largura_max = config.foto_largura_max;
    let mut ficam = vec![];
    for (tx, quadros) in std::mem::take(&mut pendentes.0) {
        // espera 2 quadros com a câmera ligada para a imagem estar desenhada
        if quadros < 2 {
            ficam.push((tx, quadros + 1));
            continue;
        }
        let mut tx = Some(tx);
        commands.spawn(Screenshot::image(img.clone())).observe(move |ev: On<ScreenshotCaptured>| {
            if let Some(tx) = tx.take() {
                let _ = tx.send(resposta_da_imagem(&ev.image, largura_max, false));
            }
        });
    }
    pendentes.0 = ficam;
}

fn codificar_png(img: &Image, largura_max: u32) -> Result<String, String> {
    let dinamica = img.clone().try_into_dynamic().map_err(|e| format!("{e:?}"))?;
    let mut rgb = dinamica.to_rgb8();
    if largura_max > 0 && rgb.width() > largura_max {
        let alt = (rgb.height() as f32 * largura_max as f32 / rgb.width() as f32).round() as u32;
        rgb = image::imageops::resize(&rgb, largura_max, alt.max(1), image::imageops::FilterType::Triangle);
    }
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(rgb)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[cfg(test)]
mod testes {
    use super::giro_olhando;

    #[test]
    fn olhar_para_o_centro() {
        // banco ao sul do centro precisa olhar para +Y: 180°
        assert!((giro_olhando([0.0, -4.0], [0.0, 0.0]).unwrap() - 180.0).abs() < 1e-3);
        // banco a leste olha para -X: 270°
        assert!((giro_olhando([4.0, 0.0], [0.0, 0.0]).unwrap() - 270.0).abs() < 1e-3);
        // banco ao norte olha para -Y: 0°
        assert!(giro_olhando([0.0, 4.0], [0.0, 0.0]).unwrap().abs() < 1e-3);
        assert!(giro_olhando([1.0, 1.0], [1.0, 1.0]).is_none());
    }
}

/// Responde os pedidos que esperavam o modelo carregar; assenta quando pedido.
pub fn resolver_pendentes(
    mut pendentes: ResMut<Pendentes>,
    mut doc: ResMut<Doc>,
    pecas: Query<(Entity, &PecaId, &Limites)>,
    filhos: Query<&Children>,
    mut ray_cast: MeshRayCast,
) {
    if pendentes.0.is_empty() {
        return;
    }
    let mut ficam = vec![];
    for p in std::mem::take(&mut pendentes.0) {
        let Some(peca) = doc.cena.peca(&p.id).cloned() else {
            let _ = p.responder.send(Resposta::erro(format!("a peça {} sumiu antes de carregar", p.id)));
            continue;
        };
        let achada = pecas.iter().find(|(_, id, _)| id.0 == p.id).map(|(e, _, l)| (e, *l));
        match achada {
            Some((e, lim)) if lim.prontos => {
                let mut aviso = None;
                if p.assentar {
                    let ignorar = descendentes(e, &filhos);
                    let base = blender_para_bevy(peca.pos);
                    let sup = superficie_abaixo(&mut ray_cast, Vec3::new(base.x, 200.0, base.z), &ignorar);
                    let z = arredonda(bevy_para_blender(Vec3::new(0.0, sup + lim.pe(peca.escala), 0.0))[2]);
                    let id = p.id.clone();
                    doc.mexer(|c| {
                        if let Some(pp) = c.peca_mut(&id) {
                            pp.pos[2] = z;
                        }
                    });
                    if sup > 0.01 {
                        aviso = Some(format!("assentada em cima de algo a {:.2} m de altura", sup));
                    }
                }
                let atual = doc.cena.peca(&p.id).cloned().unwrap_or(peca);
                let mut v = info_peca(&atual, Some(&lim));
                v["resultado"] = json!(p.acao);
                if let Some(Value::Object(j)) = &p.junto {
                    for (k, x) in j {
                        v[k.as_str()] = x.clone();
                    }
                }
                if let Some(a) = aviso {
                    v["aviso"] = json!(a);
                }
                let _ = p.responder.send(Resposta::json(v));
            }
            _ if p.desde.elapsed() > Duration::from_secs(15) => {
                let mut v = info_peca(&peca, None);
                v["aviso"] = json!("o modelo ainda não carregou (arquivo grande ou com erro); a peça está na cena mas não foi medida");
                let _ = p.responder.send(Resposta::json(v));
            }
            _ => ficam.push(p),
        }
    }
    pendentes.0 = ficam;
}

// ================================================================ ao vivo com o Blender

/// Situação da ligação ao vivo com o Blender (o add-on pergunta a cada ~0,25 s).
#[derive(Resource, Default)]
pub struct Vivo {
    pub ultimo: Option<Instant>,
    pub enviadas: u32,
    pub recebidas: u32,
}

impl Vivo {
    pub fn contato(&mut self, mandou_cena: bool) {
        self.ultimo = Some(Instant::now());
        if mandou_cena {
            self.enviadas += 1;
        }
    }
    pub fn conectado(&self) -> bool {
        self.ultimo.is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    }
}
