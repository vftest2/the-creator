//! Ferramentas MCP de direção: planos ("o que fazer nesta cena"), câmera, ações e trilhas, ver, resumo, conferir.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::cena::{Acao, ChaveCamera, Plano, Pose, Tarefa};
use crate::direcao::{conferir, resumo};
use crate::mcp::{num, texto, Contexto, Resposta};
use crate::personagem::Esqueleto;

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    let campos = json!({
        "id":{"type":"string","description":"ex.: '001'"},
        "titulo":{"type":"string"},
        "segundos":num("duração do plano"),
        "locacao":{"type":"string"},
        "o_que_acontece":{"type":"string"},
        "fala":{"type":"string","description":"fala ou narração que cai no plano"},
        "quem":{"type":"array","items":{"type":"string"},"description":"ids das peças/personagens que aparecem"},
        "lente":num("mm (sensor de 36 mm na altura do 9:16); 24 aberta, 35 normal, 50+ fechada"),
        "tremor":num("0 parada, 1 câmera na mão forte"),
        "falta_fazer":{"type":"array","description":"lista que substitui a atual: textos ou {texto, feito}"},
        "pedido_ia":{"type":"string"},
        "notas":{"type":"string"},
    });
    json!([
        {"name":"planos","description":"Lista os planos da cena com o resumo de cada um.","inputSchema":{"type":"object","properties":{}}},
        {"name":"criar_plano","description":"Cria um plano (a ficha 'o que fazer nesta cena').","inputSchema":{"type":"object","required":["id","segundos"],"properties":campos.clone()}},
        {"name":"editar_plano","description":"Muda os campos de um plano (só os que vierem).","inputSchema":{"type":"object","required":["id"],"properties":campos}},
        {"name":"camera_plano","description":"Câmera do plano: 'chaves' substitui as posições ([{t, pos:[x,y,z], alvo:[x,y,z]}], t em segundos); 'gravar_vista': t grava a vista atual da janela nesse segundo. Entre chaves o movimento é suave.",
         "inputSchema":{"type":"object","required":["plano"],"properties":{
            "plano":{"type":"string"},"chaves":{"type":"array","items":{"type":"object"}},"gravar_vista":num("segundo"),
            "lente":num("mm"),"tremor":num("0 a 1"),"limpar":{"type":"boolean"},
            "foco":{"type":"array","description":"[[t, metros]]: distância do que fica nítido (fundo borrado). [] tira o foco"},
            "abertura":num("f/ da lente com foco (1.4 borra muito, 8 quase nada)"),
            "seguir":{"type":"string","description":"id da peça que a câmera segue (o carro): as chaves passam a ser em volta da peça (pos e alvo relativos a ela, em metros) e a câmera vai junto quando ela anda pela trilha da ação; o mundo passa em volta. '' para soltar. Ex.: carro andando para +X, câmera ao lado: chaves [{t:0, pos:[0,-7,1.6], alvo:[0,0,0.8]}]"},
            "girar_junto":{"type":"boolean","description":"seguindo: a câmera também vira nas curvas (presa no carro)"}}}},
        {"name":"efeitos_plano","description":"Efeitos do plano (iguais no Criador e no render do Blender). Só muda o que vier; null ou [] tira. Tempos em segundos do plano.",
         "inputSchema":{"type":"object","required":["plano"],"properties":{
            "plano":{"type":"string"},
            "ceu":{"type":"array","description":"[[t, 0 a 1]]: céu azul (0) ficando branco ofuscante (1)"},
            "exposicao":{"type":"array","description":"[[t, stops]] como no Blender: 0 normal, 7 o branco engole a tela"},
            "fumaca":{"type":"array","description":"[{origem:[x,y,z], de, ate, bolinhas?:14, altura?:3, cor?:'#8a8a8a'}]: bolinhas cinza subindo e crescendo"},
            "multidao":{"description":"{giro?:90, distancia?:[10,16], espalhar?:1, segundos?:6, animacao?:'Run'}: a multidão que veio do Blender corre para esse lado. null tira"},
            "borrao":num("0 a 1: borrão de movimento (o que passa rápido borra). Com camera_plano seguir no carro, o fundo borra e dá velocidade. 0 tira"),
            "limpar":{"type":"boolean","description":"tira todos os efeitos antes"}}}},
        {"name":"acao","description":"O que um personagem faz no plano: andar por uma trilha ([[x,y],...] no chão), tocar Idle/Walk/Run, pose por cima (ex.: mão dada andando). Substitui a ação anterior desse personagem no plano (adicionar=true acrescenta outra).",
         "inputSchema":{"type":"object","required":["plano","peca"],"properties":{
            "plano":{"type":"string"},"peca":{"type":"string"},"de":num("segundo de início"),"ate":num("segundo do fim (padrão: fim do plano)"),
            "trilha":{"type":"array","items":{"type":"array"},"description":"[[x,y],...] ou [[x,y,z],...] para subir/descer (ex.: escada do metrô)"},"animacao":{"type":"string","description":"Walk, Run, Idle ou um movimento do kit (listar_movimentos: 'Pular', 'Sentada_Celular'...). Em objetos com portas e tampas (receitas com articulations): 'abrir', 'fechar', 'abrir:<id>' ou 'fechar:<id>'"},
            "expressao":{"type":["string","null"],"description":"expressão do rosto a partir de 'de' (listar_expressoes: 'M4', 'Pavor'); sem ela continua a anterior. Com um movimento de atuação e sem expressão, usa a que combina"},
            "intensidade":num("da expressão: 0,25 a 1"),
            "pose":{"description":"nome da biblioteca, ou {nome?, ossos?, loc?}; 'atual' copia a pose que a peça tem agora"},
            "re":{"type":"boolean","description":"veículo: faz a trilha de ré (a traseira vai na frente, a luz branca acende). A luz de freio acende sozinha quando ele freia ou está parado. Manobra: uma ação para a frente com 'ate', depois outra com re=true e adicionar=true"},
            "adicionar":{"type":"boolean"},"remover":{"type":"boolean"}}}},
        {"name":"ver_plano","description":"Mostra o plano na janela: põe o tempo em t, liga a vista pela câmera do plano (9:16) e opcionalmente toca. Depois use foto (sai em 9:16, igual ao render).",
         "inputSchema":{"type":"object","properties":{"plano":{"type":"string"},"t":num("segundo"),"camera":{"type":"boolean","description":"padrão true"},
            "tocar":{"type":"boolean"},"fechar":{"type":"boolean","description":"volta à câmera livre e tira o plano"}}}},
        {"name":"resumo_plano","description":"Resumo em português de como o plano se desenrola (câmera, quem faz o quê, o que falta).",
         "inputSchema":{"type":"object","required":["plano"],"properties":{"plano":{"type":"string"}}}},
        {"name":"conferir","description":"Confere antes do render: rosto fora do quadro ou na área da legenda, personagem flutuando, trilha rápida demais, fala maior que o plano, câmera dentro de objeto, arquivo sumido, o que falta fazer.",
         "inputSchema":{"type":"object","properties":{"plano":{"type":"string","description":"sem plano: a cena inteira e todos os planos"}}}},
        {"name":"notas_planos","description":"As notas que a pessoa deixou nos planos. Ela assiste a cena como vídeo (Direção > Assistir: todos os planos em sequência, sempre com a versão atual) e, onde vê algo errado, pausa e escreve uma nota: cada nota guarda o plano e o segundo exato. Sem argumentos: lista as notas abertas de todos os planos ({plano, n, t, texto, resposta}); todas=true inclui as resolvidas. Para trabalhar uma nota: ver_plano {plano, t} + foto mostram aquele momento; corrija; depois notas_planos {plano, n, feito:true, resposta:'o que você mudou'} (a pessoa lê a resposta embaixo da nota). Com plano + texto (e t) você deixa uma nota nova.",
         "inputSchema":{"type":"object","properties":{
            "plano":{"type":"string"},"n":{"type":"integer","description":"número da nota no plano (o 'n' da lista)"},
            "feito":{"type":"boolean"},"resposta":{"type":"string","description":"o que você fez sobre a nota"},
            "texto":{"type":"string","description":"nota nova"},"t":num("segundo do plano da nota nova"),
            "todas":{"type":"boolean"}}}},
        {"name":"gravar_video","description":"Grava o vídeo dos planos direto no Criador, sem o Blender: quadro a quadro pela câmera de cada plano, em 9:16 (1080×1920), 16:9 (1920×1080) ou os dois de uma vez (formato), com clima, luzes, efeitos, animações e rostos iguais ao que a janela mostra, e com o som: falas (fala), música e efeitos (som). Sai um MP4 por plano e, com vários planos, um MP4 com todos juntos (pasta saida-render/<cena>). Volta na hora; a gravação continua sozinha (a janela mostra o progresso). Depois chame com situacao=true para saber se terminou e onde ficaram os arquivos. Sem planos = todos, na ordem da cena.",
         "inputSchema":{"type":"object","properties":{
            "planos":{"type":"array","items":{"type":"string"},"description":"ids dos planos; vazio = todos"},
            "escala":num("1 = 1080×1920 (padrão); 0.5 = 540×960, rápido para conferir"),
            "juntar":{"type":"boolean","description":"junta os planos num vídeo só (padrão true)"},
            "formato":{"type":"string","enum":["9:16","16:9","os_dois"],"description":"9:16 em pé (celular, padrão), 16:9 deitado (YouTube) ou os_dois de uma vez na mesma gravação (o 16:9 sai com -16x9 no nome; mesma lente na altura, então o 16:9 mostra mais dos lados)"},
            "legenda":{"type":"boolean","description":"escreve a fala de cada plano (campo 'fala' da ficha) embaixo, na imagem, enquanto a voz toca (padrão false)"},
            "situacao":{"type":"boolean","description":"só diz como está a gravação (ou como terminou a última)"},
            "parar":{"type":"boolean","description":"para a gravação em andamento"}}}},
    ])
}

fn aplicar_campos(p: &mut Plano, a: &Value) {
    if let Some(v) = texto(a, "titulo") { p.titulo = v.into(); }
    if let Some(v) = num(a, "segundos") { p.segundos = v.max(0.1); }
    if let Some(v) = texto(a, "locacao") { p.locacao = v.into(); }
    if let Some(v) = texto(a, "o_que_acontece") { p.o_que_acontece = v.into(); }
    if let Some(v) = texto(a, "fala") { p.fala = v.into(); }
    if let Some(v) = texto(a, "pedido_ia") { p.pedido_ia = v.into(); }
    if let Some(v) = texto(a, "notas") { p.notas = v.into(); }
    if let Some(v) = num(a, "lente") { p.camera.lente = v.clamp(8.0, 300.0); }
    if let Some(v) = num(a, "tremor") { p.camera.tremor = v.clamp(0.0, 2.0); }
    if let Some(l) = a.get("quem").and_then(|v| v.as_array()) {
        p.quem = l.iter().filter_map(|x| x.as_str().map(String::from)).collect();
    }
    if let Some(l) = a.get("falta_fazer").and_then(|v| v.as_array()) {
        p.falta_fazer = l
            .iter()
            .filter_map(|x| match x {
                Value::String(s) => Some(Tarefa { texto: s.clone(), feito: false, t: None, resposta: String::new() }),
                Value::Object(o) => Some(Tarefa {
                    texto: o.get("texto")?.as_str()?.to_string(),
                    feito: o.get("feito").and_then(|f| f.as_bool()).unwrap_or(false),
                    t: o.get("t").and_then(|f| f.as_f64()).map(|f| f as f32),
                    resposta: o.get("resposta").and_then(|f| f.as_str()).unwrap_or("").to_string(),
                }),
                _ => None,
            })
            .collect();
    }
}

fn tres(v: &Value) -> Option<[f32; 3]> {
    let l = v.as_array()?;
    Some([0, 1, 2].map(|i| l.get(i).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32))
}

pub fn executar(f: &str, a: &Value, ctx: &mut Contexto) -> Resposta {
    let r: Result<Resposta, String> = (|| match f {
        "planos" => Ok(Resposta::json(json!(ctx
            .doc
            .cena
            .planos
            .iter()
            .map(|p| json!({"id": p.id, "titulo": p.titulo, "segundos": p.segundos, "resumo": resumo(&ctx.doc.cena, p)}))
            .collect::<Vec<_>>()))),
        "criar_plano" => {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            if ctx.doc.cena.plano(&id).is_some() {
                return Err(format!("já existe o plano '{id}'; use editar_plano"));
            }
            let mut p = Plano {
                id: id.clone(),
                titulo: String::new(),
                segundos: num(a, "segundos").unwrap_or(4.0),
                locacao: String::new(),
                o_que_acontece: String::new(),
                fala: String::new(),
                quem: vec![],
                camera: Default::default(),
                acoes: vec![],
                efeitos: Default::default(),
                falta_fazer: vec![],
                pedido_ia: String::new(),
                notas: String::new(),
                extra: Default::default(),
            };
            aplicar_campos(&mut p, a);
            ctx.doc.editar(|c| {
                c.planos.push(p);
                c.planos.sort_by(|x, y| x.id.cmp(&y.id));
            });
            ctx.registro.add(format!("IA criou o plano {id}"));
            Ok(Resposta::texto(format!("plano {id} criado")))
        }
        "editar_plano" => {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let mut p = ctx.doc.cena.plano(&id).cloned().ok_or(format!("não existe o plano '{id}'"))?;
            aplicar_campos(&mut p, a);
            let res = resumo(&ctx.doc.cena, &p);
            ctx.doc.editar(|c| {
                if let Some(x) = c.planos.iter_mut().find(|x| x.id == id) {
                    *x = p;
                }
            });
            ctx.registro.add(format!("IA mudou o plano {id}"));
            Ok(Resposta::texto(res))
        }
        "camera_plano" => {
            let id = texto(a, "plano").ok_or("falta 'plano'")?.to_string();
            let mut p = ctx.doc.cena.plano(&id).cloned().ok_or(format!("não existe o plano '{id}'"))?;
            if a.get("limpar").and_then(|v| v.as_bool()).unwrap_or(false) {
                p.camera.chaves.clear();
            }
            if let Some(l) = a.get("chaves").and_then(|v| v.as_array()) {
                p.camera.chaves = l
                    .iter()
                    .filter_map(|c| {
                        Some(ChaveCamera {
                            t: c.get("t")?.as_f64()? as f32,
                            pos: tres(c.get("pos")?)?,
                            alvo: tres(c.get("alvo")?)?,
                        })
                    })
                    .collect();
            }
            if let Some(t) = num(a, "gravar_vista") {
                let ch = crate::direcao::chave_na_cena(&ctx.doc.cena, &p, &ctx.orbita, t);
                p.camera.chaves.retain(|c| (c.t - t).abs() > 1e-3);
                p.camera.chaves.push(ch);
            }
            if let Some(s) = texto(a, "seguir") {
                if s.is_empty() {
                    p.camera.seguir = None;
                } else if ctx.doc.cena.peca(s).is_none() {
                    return Err(format!("não existe peça '{s}' para seguir"));
                } else {
                    p.camera.seguir = Some(s.to_string());
                }
            }
            if let Some(v) = a.get("girar_junto").and_then(|v| v.as_bool()) {
                p.camera.girar_junto = v;
            }
            if let Some(v) = num(a, "lente") {
                p.camera.lente = v.clamp(8.0, 300.0);
            }
            if let Some(v) = num(a, "tremor") {
                p.camera.tremor = v.clamp(0.0, 2.0);
            }
            if let Some(v) = a.get("foco") {
                p.camera.foco = serde_json::from_value(v.clone()).map_err(|e| format!("foco inválido (use [[t, metros]]): {e}"))?;
            }
            if let Some(v) = num(a, "abertura") {
                p.camera.abertura = Some(v.clamp(0.5, 32.0));
            }
            p.camera.chaves.sort_by(|x, y| x.t.partial_cmp(&y.t).unwrap_or(std::cmp::Ordering::Equal));
            let cam = json!(p.camera);
            ctx.doc.editar(|c| {
                if let Some(x) = c.planos.iter_mut().find(|x| x.id == id) {
                    *x = p;
                }
            });
            ctx.registro.add(format!("IA ajustou a câmera do plano {id}"));
            Ok(Resposta::json(cam))
        }
        "acao" => {
            let id = texto(a, "plano").ok_or("falta 'plano'")?.to_string();
            let peca = texto(a, "peca").ok_or("falta 'peca'")?.to_string();
            let p_atual = ctx.doc.cena.peca(&peca).cloned().ok_or(format!("não existe peça '{peca}'"))?;
            let mut p = ctx.doc.cena.plano(&id).cloned().ok_or(format!("não existe o plano '{id}'"))?;
            if a.get("remover").and_then(|v| v.as_bool()).unwrap_or(false) {
                p.acoes.retain(|x| x.peca != peca);
            } else {
                let pose = match a.get("pose") {
                    Some(Value::String(s)) if s == "atual" => p_atual.pose.clone(),
                    Some(Value::String(s)) => {
                        if !ctx.bib.poses.contains_key(s) {
                            return Err(format!("não existe a pose '{s}' (listar_poses)"));
                        }
                        Some(Pose { nome: Some(s.clone()), ..Default::default() })
                    }
                    Some(v @ Value::Object(_)) => Some(serde_json::from_value(v.clone()).map_err(|e| format!("pose inválida: {e}"))?),
                    _ => None,
                };
                let pontos: Vec<(f32, f32, Option<f32>)> = a
                    .get("trilha")
                    .and_then(|v| v.as_array())
                    .map(|l| {
                        l.iter()
                            .filter_map(|x| {
                                let q = x.as_array()?;
                                Some((q.first()?.as_f64()? as f32, q.get(1)?.as_f64()? as f32, q.get(2).and_then(|z| z.as_f64()).map(|z| z as f32)))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let trilha: Vec<[f32; 2]> = pontos.iter().map(|p| [p.0, p.1]).collect();
                // altura por ponto só quando alguém deu z (os outros ficam na altura da peça)
                let alturas: Vec<f32> = if pontos.iter().any(|p| p.2.is_some()) {
                    pontos.iter().map(|p| p.2.unwrap_or(p_atual.pos[2])).collect()
                } else {
                    vec![]
                };
                // expressão: a pedida, ou a que combina com o movimento do kit
                let mut pose = pose;
                let pedida = match a.get("expressao") {
                    Some(Value::String(s)) => Some(ctx.atuacao.expressao(s).map(|e| e.codigo.clone()).ok_or(format!("não existe a expressão '{s}' (listar_expressoes)"))?),
                    _ => None,
                };
                let anim = texto(a, "animacao").map(String::from);
                if let Some(n) = &anim {
                    if !["Walk", "Run", "Idle"].contains(&n.as_str()) && ctx.atuacao.movimento(n).is_none() && crate::movimentos::acao_de_abrir(n).is_none() {
                        return Err(format!("não existe o movimento '{n}' (listar_movimentos)"));
                    }
                }
                let sugerida = anim.as_deref().and_then(|n| ctx.atuacao.movimento(n)).map(|m| m.expressao.clone()).filter(|e| !e.is_empty());
                if let Some(e) = pedida.or(if a.get("expressao").is_some() { None } else { sugerida }) {
                    let mut ps = pose.unwrap_or_default();
                    ps.expressao = Some(e);
                    ps.intensidade = num(a, "intensidade");
                    pose = Some(ps);
                }
                let acao = Acao {
                    peca: peca.clone(),
                    de: num(a, "de").unwrap_or(0.0),
                    ate: num(a, "ate"),
                    trilha,
                    alturas,
                    re: a.get("re").and_then(|v| v.as_bool()).unwrap_or(false),
                    chao: Default::default(),
                    animacao: anim,
                    pose,
                };
                if !a.get("adicionar").and_then(|v| v.as_bool()).unwrap_or(false) {
                    p.acoes.retain(|x| x.peca != peca);
                }
                p.acoes.push(acao);
                if !p.quem.contains(&peca) {
                    p.quem.push(peca.clone());
                }
            }
            let res = resumo(&ctx.doc.cena, &p);
            ctx.doc.editar(|c| {
                if let Some(x) = c.planos.iter_mut().find(|x| x.id == id) {
                    *x = p;
                }
            });
            ctx.registro.add(format!("IA mudou o que {} faz no plano {id}", p_atual.nome));
            Ok(Resposta::texto(res))
        }
        "efeitos_plano" => {
            let id = texto(a, "plano").ok_or("falta 'plano'")?.to_string();
            let mut p = ctx.doc.cena.plano(&id).cloned().ok_or(format!("não existe o plano '{id}'"))?;
            if a.get("limpar").and_then(|v| v.as_bool()).unwrap_or(false) {
                p.efeitos = Default::default();
            }
            let ler = |nome: &str| a.get(nome).map(|v| if v.is_null() { Value::Array(vec![]) } else { v.clone() });
            if let Some(v) = ler("ceu") {
                p.efeitos.ceu = serde_json::from_value(v).map_err(|e| format!("ceu inválido (use [[t, 0 a 1]]): {e}"))?;
            }
            if let Some(v) = ler("exposicao") {
                p.efeitos.exposicao = serde_json::from_value(v).map_err(|e| format!("exposicao inválida (use [[t, stops]]): {e}"))?;
            }
            if let Some(v) = ler("fumaca") {
                p.efeitos.fumaca = serde_json::from_value(v).map_err(|e| format!("fumaca inválida: {e}"))?;
            }
            if let Some(v) = a.get("borrao") {
                p.efeitos.borrao = v.as_f64().map(|b| b as f32).filter(|b| *b > 0.0).map(|b| b.min(1.0));
            }
            if let Some(v) = a.get("multidao") {
                p.efeitos.multidao = if v.is_null() || v == &Value::Bool(false) {
                    None
                } else {
                    Some(serde_json::from_value(v.clone()).map_err(|e| format!("multidao inválida: {e}"))?)
                };
            }
            let res = resumo(&ctx.doc.cena, &p);
            ctx.doc.editar(|c| {
                if let Some(x) = c.planos.iter_mut().find(|x| x.id == id) {
                    *x = p;
                }
            });
            ctx.registro.add(format!("IA mudou os efeitos do plano {id}"));
            Ok(Resposta::texto(res))
        }
        "gravar_video" => {
            if a.get("situacao").and_then(|v| v.as_bool()).unwrap_or(false) {
                return Ok(Resposta::json(ctx.gravacao.situacao()));
            }
            if a.get("parar").and_then(|v| v.as_bool()).unwrap_or(false) {
                if !ctx.gravacao.gravando() {
                    return Err("não há gravação em andamento".into());
                }
                ctx.gravacao.parar = true;
                return Ok(Resposta::texto("parando a gravação (os quadros já feitos ficam nos MP4 dos planos terminados)"));
            }
            if ctx.gravacao.gravando() || ctx.gravacao.pedido.is_some() {
                return Err("já está gravando: use situacao=true para acompanhar ou parar=true".into());
            }
            let planos: Vec<String> = a.get("planos").and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let pedido = crate::gravar::PedidoGravacao {
                planos,
                escala: num(a, "escala").unwrap_or(1.0),
                juntar: a.get("juntar").and_then(|v| v.as_bool()).unwrap_or(true),
                legenda: a.get("legenda").and_then(|v| v.as_bool()).unwrap_or(false),
                formatos: match a.get("formato").and_then(|v| v.as_str()) {
                    Some(t) => crate::gravar::Formatos::de(t).ok_or("formato: \"9:16\", \"16:9\" ou \"os_dois\"")?,
                    None => crate::gravar::Formatos::Vertical,
                },
            };
            let (ids, total) = crate::gravar::conferir_pedido(&ctx.doc, &pedido)?;
            ctx.gravacao.pedido = Some(pedido);
            ctx.registro.add(format!("IA pediu o vídeo de {} plano(s)", ids.len()));
            Ok(Resposta::json(json!({
                "comecou": true, "planos": ids, "quadros": total, "fps": ctx.doc.cena.fps,
                "pasta": crate::gravar::pasta_da_cena(&ctx.config, &ctx.doc).display().to_string(),
                "dica": "chame gravar_video {situacao:true} para acompanhar",
            })))
        }
        "ver_plano" => {
            if a.get("fechar").and_then(|v| v.as_bool()).unwrap_or(false) {
                ctx.tempo.plano = None;
                ctx.tempo.vista = false;
                ctx.tempo.tocando = false;
                return Ok(Resposta::texto("plano fechado; câmera livre"));
            }
            if let Some(id) = texto(a, "plano") {
                if ctx.doc.cena.plano(id).is_none() {
                    return Err(format!("não existe o plano '{id}'"));
                }
                ctx.tempo.plano = Some(id.to_string());
            }
            let Some(id) = ctx.tempo.plano.clone() else { return Err("diga 'plano'".into()) };
            if let Some(t) = num(a, "t") {
                ctx.tempo.t = t.max(0.0);
            }
            ctx.tempo.vista = a.get("camera").and_then(|v| v.as_bool()).unwrap_or(true);
            ctx.tempo.tocando = a.get("tocar").and_then(|v| v.as_bool()).unwrap_or(false);
            Ok(Resposta::texto(format!("plano {id} em {:.2} s, {}", ctx.tempo.t, if ctx.tempo.vista { "pela câmera do plano (9:16)" } else { "câmera livre" })))
        }
        "notas_planos" => {
            let plano = texto(a, "plano").map(String::from);
            // nota nova
            if let (Some(id), Some(txt)) = (&plano, texto(a, "texto")) {
                if ctx.doc.cena.plano(id).is_none() {
                    return Err(format!("não existe o plano '{id}'"));
                }
                let t = num(a, "t").map(|t| (t * 100.0).round() / 100.0);
                let nova = Tarefa { texto: txt.to_string(), feito: false, t, resposta: String::new() };
                ctx.doc.editar(|c| {
                    if let Some(p) = c.plano_mut(id) {
                        p.falta_fazer.push(nova);
                    }
                });
                ctx.registro.add(format!("IA deixou uma nota no plano {id}"));
                return Ok(Resposta::texto(format!("nota guardada no plano {id}")));
            }
            // marcar ou responder
            if let (Some(id), Some(n)) = (&plano, a.get("n").and_then(|v| v.as_u64())) {
                let n = n as usize;
                let total = ctx.doc.cena.plano(id).ok_or(format!("não existe o plano '{id}'"))?.falta_fazer.len();
                if n >= total {
                    return Err(format!("o plano {id} tem {total} nota(s); 'n' vai de 0 a {}", total.saturating_sub(1)));
                }
                let feito = a.get("feito").and_then(|v| v.as_bool());
                let resposta = texto(a, "resposta").map(String::from);
                ctx.doc.editar(|c| {
                    if let Some(x) = c.plano_mut(id).and_then(|p| p.falta_fazer.get_mut(n)) {
                        if let Some(f) = feito {
                            x.feito = f;
                        }
                        if let Some(r) = &resposta {
                            x.resposta = r.clone();
                        }
                    }
                });
                ctx.registro.add(format!("IA respondeu a nota {n} do plano {id}"));
                return Ok(Resposta::texto("ok"));
            }
            let todas = a.get("todas").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut lista = vec![];
            for p in &ctx.doc.cena.planos {
                if plano.as_deref().is_some_and(|x| x != p.id) {
                    continue;
                }
                for (n, x) in p.falta_fazer.iter().enumerate() {
                    if x.feito && !todas {
                        continue;
                    }
                    let mut v = json!({"plano": p.id, "n": n, "texto": x.texto});
                    if let Some(t) = x.t {
                        v["t"] = json!(t);
                    }
                    if x.feito {
                        v["feito"] = json!(true);
                    }
                    if !x.resposta.is_empty() {
                        v["resposta"] = json!(x.resposta);
                    }
                    lista.push(v);
                }
            }
            if lista.is_empty() {
                return Ok(Resposta::texto("nenhuma nota aberta"));
            }
            Ok(Resposta::json(json!(lista)))
        }
        "resumo_plano" => {
            let id = texto(a, "plano").ok_or("falta 'plano'")?;
            let p = ctx.doc.cena.plano(id).ok_or(format!("não existe o plano '{id}'"))?;
            Ok(Resposta::texto(resumo(&ctx.doc.cena, p)))
        }
        "conferir" => {
            let pecas: Vec<_> = ctx.pecas.iter().map(|(e, id, l)| (e, id.0.clone(), *l)).collect();
            let esqs: HashMap<String, Esqueleto> = ctx.esqueletos.iter().map(|(_, id, e)| (id.0.clone(), e.clone())).collect();
            let plano = texto(a, "plano").map(String::from);
            let probs = conferir(&ctx.doc.cena, plano.as_deref(), &pecas, &esqs, &ctx.bib, &mut ctx.ray_cast, &ctx.filhos);
            let erros = probs.iter().filter(|p| p.nivel == "erro").count();
            Ok(Resposta::json(json!({"erros": erros, "avisos": probs.len() - erros, "problemas": probs,
                "tudo_certo": probs.is_empty()})))
        }
        _ => Err(format!("ferramenta desconhecida: {f}")),
    })();
    r.unwrap_or_else(Resposta::erro)
}
