//! Ferramentas MCP de personagem: fichas ("Criar um Sim"), pôr na cena, poses, mão/pé até um ponto, sentar, mãos dadas.

use std::collections::BTreeMap;
use std::sync::mpsc::Sender;
use std::time::Instant;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::cena::{arredonda, bevy_para_blender, blender_para_bevy, Acessorio, Ficha, Peca, Pose};
use crate::mcp::{giro_olhando, num, ponto_2d, texto, Contexto, Pendente, Resposta};
use crate::mundo::{descendentes, superficie_abaixo};
use crate::personagem::{alcancar, altura_quadril, osso_no_mundo, Esqueleto, Membro};

pub fn ferramentas() -> Value {
    let num = |d: &str| json!({"type":"number","description":d});
    let ficha_props = json!({
        "id":{"type":"string","description":"curto, sem espaço, ex.: 'kaio' (padrão: do nome)"},
        "nome":{"type":"string"},
        "corpo":{"type":"string","description":"id de um personagem do catálogo (buscar_catalogo tipo 'character')"},
        "cores":{"type":"object","description":"troca de cores {\"#hex_de_origem\": \"#hex_novo\"} (veja ver_corpo); valor null tira a troca"},
        "ocultar":{"type":"array","items":{"type":"string"},"description":"partes de roupa escondidas, ex.: ['attach-coat']"},
        "altura":num("1 = altura original do corpo"),
        "cabeca":num("1 = cabeça original"),
        "acessorios":{"type":"array","description":"lista completa (substitui): [{nome, modelo (id do catálogo), osso (ex.: Head, LeftHand), pos [x,y,z] m, giro [x,y,z] graus, escala}]",
            "items":{"type":"object"}},
        "notas":{"type":"string"},
    });
    let alvo_desc = "[x,y,z] em metros, id de peça (o topo dela) ou {\"peca\": id, \"osso\": \"LeftHand\"}";
    json!([
        {"name":"elenco","description":"Lista as fichas de personagem (o elenco) da cena.","inputSchema":{"type":"object","properties":{}}},
        {"name":"ver_corpo","description":"Mostra a paleta de cores (com quantos vértices e em que partes), as partes de roupa e as animações de um corpo do catálogo ou de uma ficha. Use antes de trocar cores.",
         "inputSchema":{"type":"object","properties":{"corpo":{"type":"string"},"ficha":{"type":"string"}}}},
        {"name":"criar_ficha","description":"Cria um personagem, como no 'Criar um Sim': corpo, cores, roupa escondida, altura, cabeça e acessórios presos aos ossos.",
         "inputSchema":{"type":"object","required":["nome","corpo"],"properties":ficha_props.clone()}},
        {"name":"editar_ficha","description":"Muda uma ficha (as cores se somam às que já existem; acessórios, se vierem, substituem a lista). Todos os personagens dessa ficha na cena mudam juntos.",
         "inputSchema":{"type":"object","required":["id"],"properties":ficha_props}},
        {"name":"por_ator","description":"Põe um personagem de uma ficha na cena. Sem z, fica de pé no que estiver embaixo.",
         "inputSchema":{"type":"object","required":["ficha","x","y"],"properties":{
            "ficha":{"type":"string"},"x":num("m"),"y":num("m"),"z":num("m"),"giro":num("graus"),
            "olhar_para":{"description":"[x,y] ou id de peça"},"pose":{"type":"string","description":"nome da biblioteca (listar_poses)"},
            "nome":{"type":"string"}}}},
        {"name":"listar_poses","description":"Lista as poses da biblioteca (poses.json) por categoria, e as articulações que o criador de poses usa (nome do osso e nome em português).","inputSchema":{"type":"object","properties":{}}},
        {"name":"pose_atual","description":"Criador de poses: a pose de um personagem agora — pose da biblioteca, ajustes, graus de cada articulação (eixos do personagem: X lado esquerdo, Y cima, Z frente) e onde cada articulação está na cena (x, y, z do Blender).",
         "inputSchema":{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}},
        {"name":"girar_osso","description":"Criador de poses: gira uma articulação. 'osso' = nome do osso (LeftArm) ou em português ('braço esq.'). x = frente/trás, y = girar, z = inclinar de lado, em graus. somar=true (padrão) soma ao giro atual; false põe o valor exato. simetrico=true faz o mesmo no outro lado, espelhado.",
         "inputSchema":{"type":"object","required":["id","osso"],"properties":{
            "id":{"type":"string"},"osso":{"type":"string"},"x":num("graus"),"y":num("graus"),"z":num("graus"),
            "somar":{"type":"boolean"},"simetrico":{"type":"boolean"},
            "eixo":{"type":"array","items":{"type":"number"},"description":"em vez de x/y/z: gira em volta deste eixo do mundo (x, y, z do Blender; [0,0,1] = vertical)"},
            "angulo":num("graus em volta do 'eixo'")}}},
        {"name":"espelhar_pose","description":"Criador de poses: espelha a pose de um personagem. 'esq_para_dir' copia o lado esquerdo do personagem para o direito, 'dir_para_esq' o contrário, 'inverter' vira a pose inteira.",
         "inputSchema":{"type":"object","required":["id","modo"],"properties":{"id":{"type":"string"},"modo":{"type":"string","enum":["esq_para_dir","dir_para_esq","inverter"]}}}},
        {"name":"misturar_poses","description":"Criador de poses: mistura a pose atual do personagem (ou a pose 'de' da biblioteca) com a pose 'com' (nome da biblioteca; '' = repouso). quanto: 0 = nada da outra, 1 = toda a outra.",
         "inputSchema":{"type":"object","required":["id","com"],"properties":{
            "id":{"type":"string"},"com":{"type":"string"},"de":{"type":"string"},"quanto":num("0 a 1 (padrão 0,5)")}}},
        {"name":"apagar_pose","description":"Apaga uma pose da biblioteca (poses.json).","inputSchema":{"type":"object","required":["nome"],"properties":{"nome":{"type":"string"}}}},
        {"name":"renomear_pose","description":"Muda o nome e/ou a categoria de uma pose da biblioteca. Peças que usavam o nome antigo passam a usar o novo.",
         "inputSchema":{"type":"object","required":["nome"],"properties":{"nome":{"type":"string"},"novo":{"type":"string"},"categoria":{"type":"string"}}}},
        {"name":"posar","description":"Muda a pose de um personagem (ou de qualquer peça com os 31 ossos). 'pose' escolhe da biblioteca; 'ossos' ajusta em graus por cima (eixos do personagem: X lado esquerdo, Y cima, Z frente); 'loc' move ossos em metros; limpar=true tira os ajustes.",
         "inputSchema":{"type":"object","required":["id"],"properties":{
            "id":{"type":"string"},"pose":{"type":["string","null"]},"ossos":{"type":"object"},"loc":{"type":"object"},"limpar":{"type":"boolean"}}}},
        {"name":"salvar_pose","description":"Guarda a pose atual de um personagem na biblioteca, com um nome (e uma categoria), para usar de novo. Se o nome já existe, grava por cima.",
         "inputSchema":{"type":"object","required":["nome","de"],"properties":{"nome":{"type":"string"},"de":{"type":"string","description":"id da peça"},
            "categoria":{"type":"string","description":"ex.: Mãos, Sentado, Ação (padrão: a que já tinha, ou Geral)"},
            "usar":{"type":"boolean","description":"depois de guardar, o personagem passa a usar a pose pelo nome (padrão true)"}}}},
        {"name":"mao_em","description":"Leva a mão ou o pé de um personagem até um ponto (cotovelo e joelho dobram sozinhos). Diz se alcançou.",
         "inputSchema":{"type":"object","required":["id","membro","alvo"],"properties":{
            "id":{"type":"string"},
            "membro":{"type":"string","enum":Membro::TODOS},
            "alvo":{"description":alvo_desc}}}},
        {"name":"sentar","description":"Senta o personagem em cima de uma peça (banco, cadeira, mureta): pose 'sentado', quadril na altura do assento, virado para onde a peça está virada.",
         "inputSchema":{"type":"object","required":["id","em"],"properties":{"id":{"type":"string"},"em":{"type":"string","description":"id da peça"},
            "pose":{"type":"string","description":"padrão 'sentado'"},"recuo":num("metros para trás no assento (padrão 0)")}}},
        {"name":"preparar_personagem","description":"Instala o rosto (51 controles, 69 expressões) e os 74 movimentos do kit do THEIR RETURN no corpo de uma ficha (Blender, ~25 s; depois fica guardado). Todas as peças da ficha passam a ter rosto e movimentos. 'objeto': nome do esqueleto quando o corpo é um .blend (ex.: 'Julia').",
         "inputSchema":{"type":"object","required":["ficha"],"properties":{"ficha":{"type":"string"},"objeto":{"type":"string"}}}},
        {"name":"listar_expressoes","description":"Expressões do kit de rosto por grupo (Alegria, Medo, Tristeza, Raiva, Surpresa, Nojo, Confusão, Desconfiança, Outras, Júlia, Visemas): código, nome e nota.",
         "inputSchema":{"type":"object","properties":{"grupo":{"type":"string"}}}},
        {"name":"listar_movimentos","description":"Movimentos do kit (Locomoção, Postura, Interação, Atuação, Outros, Chão e ação, Avançados, Júlia): nome, segundos, se repete e a expressão que combina.",
         "inputSchema":{"type":"object","properties":{"grupo":{"type":"string"}}}},
        {"name":"expressao","description":"Põe uma expressão no rosto de um personagem (fica na pose da peça). Código ou nome: 'M4', 'Pavor', 'J6'. null tira. Nos planos, use 'acao' com expressao para mudar no tempo.",
         "inputSchema":{"type":"object","required":["id"],"properties":{"id":{"type":"string"},"expressao":{"type":["string","null"]},
            "intensidade":num("0,25 sutil · 0,5 moderada · 0,75 forte · 1 exagerada (padrão 1)")}}},
        {"name":"ver_movimento","description":"Mostra um movimento repetindo no personagem, no lugar (para ver antes de usar num plano). parar=true volta à pose.",
         "inputSchema":{"type":"object","required":["id"],"properties":{"id":{"type":"string"},"movimento":{"type":"string"},"parar":{"type":"boolean"}}}},
        {"name":"maos_dadas","description":"Dois personagens lado a lado dão as mãos (cada um usa a mão do lado do outro).",
         "inputSchema":{"type":"object","required":["a","b"],"properties":{"a":{"type":"string"},"b":{"type":"string"}}}},
    ])
}

fn slug(s: &str) -> String {
    let t: String = s
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ã' | 'â' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'õ' | 'ô' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            c if c.is_ascii_alphanumeric() => c,
            _ => '_',
        })
        .collect();
    t.trim_matches('_').to_string()
}

fn esqueleto_de(ctx: &Contexto, id: &str) -> Result<(Entity, Peca, Esqueleto), String> {
    let p = ctx.doc.cena.peca(id).cloned().ok_or_else(|| format!("não existe peça '{id}'"))?;
    match ctx.esqueletos.iter().find(|(_, pid, _)| pid.0 == id) {
        Some((e, _, esq)) => Ok((e, p, esq.clone())),
        None => {
            if ctx.limites(id).is_some_and(|l| l.prontos) {
                Err(format!("'{id}' ({}) não tem o esqueleto de 31 ossos", p.nome))
            } else {
                Err(format!("'{id}' ainda está carregando; tente de novo em um instante"))
            }
        }
    }
}

/// Alvo em coordenadas do Bevy.
fn alvo_mundo(v: Option<&Value>, ctx: &Contexto) -> Result<Vec3, String> {
    match v {
        Some(Value::Array(a)) if a.len() == 3 => {
            let f: Vec<f32> = a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            Ok(blender_para_bevy([f[0], f[1], f[2]]))
        }
        Some(Value::String(id)) => {
            let p = ctx.doc.cena.peca(id).ok_or_else(|| format!("não existe peça '{id}'"))?;
            let l = ctx.limites(id).filter(|l| l.prontos).ok_or("a peça ainda está carregando")?;
            let e = p.escala;
            Ok(blender_para_bevy(p.pos) + Vec3::Y * l.max.y * e)
        }
        Some(Value::Object(o)) => {
            let id = o.get("peca").and_then(|x| x.as_str()).ok_or("falta 'peca'")?;
            let osso = o.get("osso").and_then(|x| x.as_str()).ok_or("falta 'osso'")?;
            let (_, p, esq) = esqueleto_de(ctx, id)?;
            osso_no_mundo(&ctx.doc.cena, &p, &esq, &ctx.bib, osso).ok_or_else(|| format!("'{id}' não tem o osso {osso}"))
        }
        _ => Err(format!("alvo inválido: {}", v.map(|x| x.to_string()).unwrap_or_default())),
    }
}

fn gravar_ossos(ctx: &mut Contexto, id: &str, ossos: BTreeMap<String, [f32; 3]>) {
    let id = id.to_string();
    ctx.doc.editar(|c| {
        if let Some(p) = c.peca_mut(&id) {
            let pose = p.pose.get_or_insert_with(Pose::default);
            pose.ossos.extend(ossos);
        }
    });
}

fn aplicar_campos_ficha(f: &mut Ficha, a: &Value, ctx: &Contexto) -> Result<(), String> {
    if let Some(n) = texto(a, "nome") {
        f.nome = n.into();
    }
    if let Some(c) = texto(a, "corpo") {
        let item = ctx.catalogo.por_id(c).ok_or_else(|| format!("corpo '{c}' não está no catálogo (buscar_catalogo tipo character)"))?;
        if item.id != f.corpo {
            // corpo novo: cores, roupa escondida e rosto instalado eram do corpo antigo
            f.extra.remove("corpo_original");
            f.cores.clear();
            f.ocultar.clear();
        }
        f.corpo = item.id.clone();
        f.arquivo = item.arquivo.clone();
    }
    if let Some(m) = a.get("cores").and_then(|v| v.as_object()) {
        for (de, para) in m {
            let de = de.to_lowercase();
            match para.as_str() {
                Some(p) => {
                    f.cores.insert(de, p.to_lowercase());
                }
                None => {
                    f.cores.remove(&de);
                }
            }
        }
    }
    if let Some(l) = a.get("ocultar").and_then(|v| v.as_array()) {
        f.ocultar = l.iter().filter_map(|x| x.as_str().map(String::from)).collect();
    }
    if let Some(v) = num(a, "altura") {
        f.altura = v.clamp(0.2, 5.0);
    }
    if let Some(v) = num(a, "cabeca") {
        f.cabeca = v.clamp(0.3, 3.0);
    }
    if let Some(v) = texto(a, "notas") {
        f.notas = v.into();
    }
    if let Some(l) = a.get("acessorios").and_then(|v| v.as_array()) {
        let mut novos = vec![];
        for x in l {
            let modelo = x.get("modelo").and_then(|v| v.as_str()).ok_or("cada acessório precisa de 'modelo'")?;
            let item = ctx.catalogo.por_id(modelo).ok_or_else(|| format!("acessório '{modelo}' não está no catálogo"))?;
            let tres = |k: &str| -> [f32; 3] {
                x.get(k)
                    .and_then(|v| v.as_array())
                    .map(|a| [0, 1, 2].map(|i| a.get(i).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32))
                    .unwrap_or([0.0; 3])
            };
            novos.push(Acessorio {
                nome: x.get("nome").and_then(|v| v.as_str()).unwrap_or(&item.titulo).to_string(),
                modelo: item.id.clone(),
                arquivo: item.arquivo.clone(),
                osso: x.get("osso").and_then(|v| v.as_str()).unwrap_or("Head").to_string(),
                pos: tres("pos"),
                giro: tres("giro"),
                escala: x.get("escala").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
            });
        }
        f.acessorios = novos;
    }
    Ok(())
}

fn por_ator(a: &Value, ctx: &mut Contexto, responder: &Sender<Resposta>) -> Result<(), String> {
            let fid = texto(a, "ficha").ok_or("falta 'ficha'")?;
            let ficha = ctx.doc.cena.ficha(fid).cloned().ok_or(format!("não existe ficha '{fid}' (veja elenco)"))?;
            let (x, y) = (num(a, "x").ok_or("falta x")?, num(a, "y").ok_or("falta y")?);
            let z = num(a, "z");
            let giro = match ponto_2d(a.get("olhar_para"), ctx) {
                Some(alvo) => giro_olhando([x, y], alvo).unwrap_or(0.0),
                None => num(a, "giro").unwrap_or(0.0),
            };
            let pose = texto(a, "pose").map(|n| Pose { nome: Some(n.into()), ..default() });
            if let Some(n) = pose.as_ref().and_then(|p| p.nome.as_ref()) {
                if !ctx.bib.poses.contains_key(n) {
                    return Err(format!("não existe a pose '{n}' (listar_poses)"));
                }
            }
            let nome = texto(a, "nome").map(String::from).unwrap_or_else(|| ficha.nome.clone());
            let mut id = String::new();
            ctx.doc.editar(|c| {
                id = c.novo_id();
                c.mundo.pecas.push(Peca {
                    id: id.clone(),
                    nome: nome.clone(),
                    modelo: ficha.corpo.clone(),
                    arquivo: ficha.arquivo.clone(),
                    pos: [arredonda(x), arredonda(y), arredonda(z.unwrap_or(0.0))],
                    giro: [0.0, 0.0, giro],
                    escala: 1.0,
                    esticar: crate::cena::um3(),
                    grupo: None,
                    colecao: Some(format!("Elenco_{}", ficha.nome)),
                    notas: String::new(),
                    ficha: Some(ficha.id.clone()),
                    pose,
                    extra: Default::default(),
                });
            });
            ctx.registro.add(format!("IA pôs {nome} ({id})"));
            ctx.selecao.so(Some(id.clone()));
            ctx.pendentes.0.push(Pendente { id, assentar: z.is_none(), responder: responder.clone(), desde: Instant::now(), acao: "posto".into(), junto: None });
            Ok(())
        }

/// A ficha da peça, se já tem rosto e movimentos.
fn ficha_preparada(ctx: &Contexto, id: &str) -> Result<crate::cena::Peca, String> {
    let p = ctx.doc.cena.peca(id).cloned().ok_or(format!("não existe peça '{id}'"))?;
    let f = p.ficha.as_deref().and_then(|f| ctx.doc.cena.ficha(f)).ok_or(format!("'{id}' não é personagem de uma ficha"))?;
    if !crate::atuacao::esta_preparado(f) {
        return Err(format!("a ficha '{}' ainda não tem rosto e movimentos: use preparar_personagem", f.id));
    }
    Ok(p)
}

fn executar_atuacao(f: &str, a: &Value, ctx: &mut Contexto, responder: &Sender<Resposta>) -> Result<Option<Resposta>, String> {
    match f {
        "preparar_personagem" => {
            let fid = texto(a, "ficha").ok_or("falta 'ficha'")?;
            let ficha = ctx.doc.cena.ficha(fid).cloned().ok_or(format!("não existe ficha '{fid}' (veja elenco)"))?;
            let original = crate::atuacao::corpo_original(&ficha);
            match crate::atuacao::preparar(&ctx.tarefas, &ctx.config, fid, &original, texto(a, "objeto"), Some(responder.clone()))? {
                Some(_) => {
                    ctx.registro.add(format!("Instalando rosto e movimentos em {}…", ficha.nome));
                    Ok(None)
                }
                None => {
                    let pronto = crate::atuacao::destino_preparado(&ctx.config, &original).display().to_string();
                    let mut pecas = vec![];
                    ctx.doc.editar(|c| pecas = crate::atuacao::usar_preparado(c, fid, &original, &pronto));
                    *ctx.atuacao = crate::atuacao::Atuacao::carregar(&ctx.config);
                    Ok(Some(Resposta::json(json!({"ficha": fid, "arquivo": pronto, "pecas_atualizadas": pecas, "ja_estava_pronto": true}))))
                }
            }
        }
        "listar_expressoes" => {
            let g = texto(a, "grupo").unwrap_or("").to_lowercase();
            let mut por_grupo: Vec<(String, Vec<Value>)> = vec![];
            for e in ctx.atuacao.expressoes.iter().filter(|e| g.is_empty() || e.grupo.to_lowercase() == g) {
                let item = json!(if e.nota.is_empty() { format!("{} {}", e.codigo, e.nome) } else { format!("{} {} ({})", e.codigo, e.nome, e.nota) });
                match por_grupo.iter_mut().find(|x| x.0 == e.grupo) {
                    Some(x) => x.1.push(item),
                    None => por_grupo.push((e.grupo.clone(), vec![item])),
                }
            }
            Ok(Some(Resposta::json(json!({
                "grupos": por_grupo.into_iter().map(|(g, l)| json!({"grupo": g, "expressoes": l})).collect::<Vec<_>>(),
                "intensidade": "0,25 sutil · 0,5 moderada · 0,75 forte · 1 exagerada", "avisos": ctx.atuacao.avisos,
            }))))
        }
        "listar_movimentos" => {
            let g = texto(a, "grupo").unwrap_or("").to_lowercase();
            let l: Vec<Value> = ctx
                .atuacao
                .movimentos
                .iter()
                .filter(|m| g.is_empty() || m.grupo.to_lowercase() == g)
                .map(|m| json!({"nome": m.nome, "grupo": m.grupo, "segundos": m.segundos, "repete": m.repete,
                                "expressao": if m.expressao.is_empty() { None } else { Some(&m.expressao) },
                                "nota": if m.nota.is_empty() { None } else { Some(&m.nota) }}))
                .collect();
            Ok(Some(Resposta::json(json!({"movimentos": l, "total": l.len(), "avisos": ctx.atuacao.avisos,
                "como_usar": "acao {plano, peca, animacao: 'Pular', expressao?: 'A5'} ou ver_movimento"}))))
        }
        "expressao" => {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let p = ficha_preparada(ctx, &id)?;
            let expr = match a.get("expressao") {
                Some(Value::String(s)) => Some(ctx.atuacao.expressao(s).map(|e| e.codigo.clone()).ok_or(format!("não existe a expressão '{s}' (listar_expressoes)"))?),
                _ => None,
            };
            let intens = num(a, "intensidade").map(|v| v.clamp(0.0, 1.5));
            ctx.doc.editar(|c| {
                if let Some(x) = c.peca_mut(&id) {
                    let mut pose = x.pose.clone().unwrap_or_default();
                    pose.expressao = expr.clone();
                    pose.intensidade = if expr.is_some() { intens } else { None };
                    x.pose = Some(pose);
                }
            });
            let nome = expr.as_ref().and_then(|c| ctx.atuacao.expressao(c)).map(|e| format!("{} {}", e.codigo, e.nome)).unwrap_or_else(|| "neutro".into());
            ctx.registro.add(format!("IA pôs a expressão {nome} em {}", p.nome));
            Ok(Some(Resposta::texto(format!("{}: {nome}", p.nome))))
        }
        "ver_movimento" => {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            if a.get("parar").and_then(|v| v.as_bool()).unwrap_or(false) {
                ctx.previa.peca = None;
                return Ok(Some(Resposta::texto("parado")));
            }
            let p = ficha_preparada(ctx, &id)?;
            let mov = texto(a, "movimento").ok_or("falta 'movimento' (listar_movimentos)")?;
            let m = ctx.atuacao.movimento(mov).cloned();
            if m.is_none() && !["Walk", "Run", "Idle"].contains(&mov) {
                return Err(format!("não existe o movimento '{mov}' (listar_movimentos)"));
            }
            ctx.previa.peca = Some(id.clone());
            ctx.previa.movimento = m.as_ref().map(|m| m.acao.clone()).unwrap_or_else(|| mov.to_string());
            ctx.previa.desde = -1.0;
            Ok(Some(Resposta::json(json!({"peca": p.nome, "movimento": mov, "segundos": m.as_ref().map(|m| m.segundos),
                "dica": "tire uma foto agora para ver; ver_movimento {parar:true} volta à pose"}))))
        }
        _ => Ok(None),
    }
}

pub fn executar(f: &str, a: &Value, ctx: &mut Contexto, responder: &Sender<Resposta>) -> Option<Resposta> {
    if matches!(f, "preparar_personagem" | "listar_expressoes" | "listar_movimentos" | "expressao" | "ver_movimento") {
        return match executar_atuacao(f, a, ctx, responder) {
            Ok(r) => r,
            Err(e) => Some(Resposta::erro(e)),
        };
    }
    if f == "por_ator" {
        // a resposta sai quando o personagem terminar de carregar
        return por_ator(a, ctx, responder).err().map(Resposta::erro);
    }
    let r: Result<Resposta, String> = match f {
        "elenco" => Ok(Resposta::json(json!(ctx.doc.cena.elenco))),
        "ver_corpo" => (|| {
            let arquivo = if let Some(fid) = texto(a, "ficha") {
                ctx.doc.cena.ficha(fid).map(|x| x.arquivo.clone()).ok_or(format!("não existe ficha '{fid}'"))?
            } else {
                let c = texto(a, "corpo").ok_or("diga 'corpo' ou 'ficha'")?;
                ctx.catalogo.por_id(c).map(|i| i.arquivo.clone()).ok_or(format!("corpo '{c}' não está no catálogo"))?
            };
            match ctx.corpos.info(&arquivo) {
                Ok(i) => Ok(Resposta::json(json!(i))),
                Err(e) => Err(e.clone()),
            }
        })(),
        "criar_ficha" => (|| {
            let nome = texto(a, "nome").ok_or("falta 'nome'")?;
            let id = texto(a, "id").map(String::from).unwrap_or_else(|| slug(nome));
            if ctx.doc.cena.ficha(&id).is_some() {
                return Err(format!("já existe a ficha '{id}'; use editar_ficha"));
            }
            let mut ficha = Ficha {
                id: id.clone(),
                nome: nome.into(),
                corpo: String::new(),
                arquivo: String::new(),
                cores: BTreeMap::new(),
                ocultar: vec![],
                altura: 1.0,
                cabeca: 1.0,
                acessorios: vec![],
                notas: String::new(),
                extra: Default::default(),
            };
            aplicar_campos_ficha(&mut ficha, a, ctx)?;
            if ficha.arquivo.is_empty() {
                return Err("falta 'corpo'".into());
            }
            let v = json!(ficha);
            ctx.doc.editar(|c| c.elenco.push(ficha));
            ctx.registro.add(format!("IA criou o personagem {nome} ({id})"));
            Ok(Resposta::json(v))
        })(),
        "editar_ficha" => (|| {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let mut ficha = ctx.doc.cena.ficha(&id).cloned().ok_or(format!("não existe ficha '{id}'"))?;
            aplicar_campos_ficha(&mut ficha, a, ctx)?;
            let v = json!(ficha);
            let arquivo = ficha.arquivo.clone();
            let corpo = ficha.corpo.clone();
            ctx.doc.editar(|c| {
                if let Some(x) = c.ficha_mut(&id) {
                    *x = ficha;
                }
                // se o corpo mudou, as peças dessa ficha trocam de modelo
                for p in c.mundo.pecas.iter_mut().filter(|p| p.ficha.as_deref() == Some(id.as_str())) {
                    p.arquivo = arquivo.clone();
                    p.modelo = corpo.clone();
                }
            });
            ctx.registro.add(format!("IA mudou o personagem {id}"));
            Ok(Resposta::json(v))
        })(),
        "listar_poses" => {
            let mut cats: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for (n, p) in &ctx.bib.poses {
                cats.entry(crate::poses::categoria_de(p).to_string()).or_default().push(n.clone());
            }
            let arts: Vec<Value> = crate::poses::ARTICULACOES.iter().map(|a| json!({"osso": a.osso, "nome": a.nome})).collect();
            Ok(Resposta::json(json!({
                "arquivo": ctx.bib.caminho.display().to_string(),
                "categorias": cats,
                "poses": ctx.bib.poses.keys().collect::<Vec<_>>(),
                "repouso": ctx.bib.repouso,
                "articulacoes": arts,
            })))
        }
        "pose_atual" => (|| {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let p = ctx.doc.cena.peca(&id).cloned().ok_or(format!("não existe peça '{id}'"))?;
            let (rot, loc) = ctx.bib.resolver(p.pose.as_ref());
            let graus: BTreeMap<&str, [f32; 3]> = crate::poses::ARTICULACOES.iter().map(|a| (a.osso, rot.get(a.osso).copied().unwrap_or([0.0; 3]))).collect();
            let onde: BTreeMap<&str, [f32; 3]> = match esqueleto_de(ctx, &id) {
                Ok((_, p, esq)) => crate::poses::articulacoes_no_mundo(&ctx.doc.cena, &p, &esq, &ctx.bib)
                    .into_iter()
                    .map(|(o, v)| (o, bevy_para_blender(v).map(arredonda)))
                    .collect(),
                Err(_) => BTreeMap::new(),
            };
            Ok(Resposta::json(json!({
                "peca": p.nome,
                "pose_da_biblioteca": p.pose.as_ref().and_then(|x| x.nome.clone()),
                "ajustes": p.pose.as_ref().map(|x| json!({"ossos": x.ossos, "loc": x.loc})),
                "graus": graus,
                "loc": loc,
                "posicoes": onde,
            })))
        })(),
        "girar_osso" => (|| {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let osso_txt = texto(a, "osso").ok_or("falta 'osso'")?;
            let osso = crate::poses::osso_de_texto(osso_txt).ok_or(format!("não conheço o osso '{osso_txt}' (listar_poses mostra as articulações)"))?;
            let p = ctx.doc.cena.peca(&id).cloned().ok_or(format!("não existe peça '{id}'"))?;
            let somar = a.get("somar").and_then(|v| v.as_bool()).unwrap_or(true);
            let sim = a.get("simetrico").and_then(|v| v.as_bool()).unwrap_or(false);
            let (rot, _) = ctx.bib.resolver(p.pose.as_ref());
            let mut g = rot.get(osso).copied().unwrap_or([0.0; 3]);
            for (i, k) in ["x", "y", "z"].iter().enumerate() {
                if let Some(v) = num(a, k) {
                    let v = v as f32;
                    g[i] = if somar { g[i] + v } else { v };
                }
            }
            // girar em volta de um eixo do mundo (o mesmo que arrastar a bolinha na cena)
            if let Some(eixo) = a.get("eixo").and_then(|v| v.as_array()) {
                let e = [0, 1, 2].map(|i| eixo.get(i).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32);
                let ang = num(a, "angulo").unwrap_or(0.0) as f32;
                let (_, pp, esq) = esqueleto_de(ctx, &id)?;
                g = crate::poses::girar_no_mundo(&ctx.doc.cena, &pp, &esq, &ctx.bib, osso, blender_para_bevy(e), ang.to_radians())
                    .ok_or("não deu para girar em volta desse eixo")?;
            }
            let mut pose = p.pose.clone().unwrap_or_default();
            crate::poses::definir_osso(&mut pose, osso, g, sim);
            ctx.doc.editar(|c| {
                if let Some(x) = c.peca_mut(&id) {
                    x.pose = Some(pose);
                }
            });
            ctx.registro.add(format!("IA girou {} de {}", crate::poses::nome_do_osso(osso), p.nome));
            Ok(Resposta::json(json!({"osso": osso, "nome": crate::poses::nome_do_osso(osso), "graus": g, "simetrico": sim})))
        })(),
        "espelhar_pose" => (|| {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let modo = texto(a, "modo").and_then(crate::poses::Espelho::de_texto).ok_or("modo: esq_para_dir, dir_para_esq ou inverter")?;
            let p = ctx.doc.cena.peca(&id).cloned().ok_or(format!("não existe peça '{id}'"))?;
            let mut pose = p.pose.clone().unwrap_or_default();
            let (rot, loc) = ctx.bib.resolver(Some(&pose));
            let (r, l) = crate::poses::espelhar(&rot, &loc, modo);
            crate::poses::por_completa(&mut pose, &r, &l, &ctx.bib);
            let v = json!(pose);
            ctx.doc.editar(|c| {
                if let Some(x) = c.peca_mut(&id) {
                    x.pose = Some(pose);
                }
            });
            ctx.registro.add(format!("IA espelhou a pose de {}", p.nome));
            Ok(Resposta::json(v))
        })(),
        "misturar_poses" => (|| {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let com = texto(a, "com").unwrap_or("").to_string();
            if !com.is_empty() && !ctx.bib.poses.contains_key(&com) {
                return Err(format!("não existe a pose '{com}' (listar_poses)"));
            }
            let p = ctx.doc.cena.peca(&id).cloned().ok_or(format!("não existe peça '{id}'"))?;
            let mut pose = p.pose.clone().unwrap_or_default();
            let base = match texto(a, "de") {
                Some(n) if !ctx.bib.poses.contains_key(n) => return Err(format!("não existe a pose '{n}' (listar_poses)")),
                Some(n) => Pose { nome: Some(n.to_string()), ..Default::default() },
                None => pose.clone(),
            };
            let outra = Pose { nome: (!com.is_empty()).then_some(com.clone()), ..Default::default() };
            let quanto = num(a, "quanto").unwrap_or(0.5) as f32;
            let (ra, la) = ctx.bib.resolver(Some(&base));
            let (rb, lb) = ctx.bib.resolver(Some(&outra));
            let (r, l) = crate::poses::misturar((&ra, &la), (&rb, &lb), quanto);
            crate::poses::por_completa(&mut pose, &r, &l, &ctx.bib);
            let v = json!(pose);
            ctx.doc.editar(|c| {
                if let Some(x) = c.peca_mut(&id) {
                    x.pose = Some(pose);
                }
            });
            ctx.registro.add(format!("IA misturou a pose de {} com {}", p.nome, if com.is_empty() { "o repouso" } else { &com }));
            Ok(Resposta::json(v))
        })(),
        "apagar_pose" => (|| {
            let nome = texto(a, "nome").ok_or("falta 'nome'")?.to_string();
            if ctx.bib.poses.remove(&nome).is_none() {
                return Err(format!("não existe a pose '{nome}'"));
            }
            ctx.bib.revisao += 1;
            ctx.bib.salvar()?;
            let usam: Vec<String> = ctx.doc.cena.mundo.pecas.iter().filter(|p| p.pose.as_ref().and_then(|x| x.nome.as_deref()) == Some(nome.as_str())).map(|p| p.id.clone()).collect();
            ctx.registro.add(format!("IA apagou a pose '{nome}'"));
            Ok(Resposta::json(json!({"apagada": nome, "pecas_que_usavam": usam})))
        })(),
        "renomear_pose" => (|| {
            let nome = texto(a, "nome").ok_or("falta 'nome'")?.to_string();
            let mut p = ctx.bib.poses.get(&nome).cloned().ok_or(format!("não existe a pose '{nome}'"))?;
            if let Some(c) = texto(a, "categoria") {
                p.categoria = c.trim().to_string();
            }
            let novo = texto(a, "novo").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| nome.clone());
            if novo != nome && ctx.bib.poses.contains_key(&novo) {
                return Err(format!("já existe a pose '{novo}'"));
            }
            ctx.bib.poses.remove(&nome);
            ctx.bib.poses.insert(novo.clone(), p.clone());
            ctx.bib.revisao += 1;
            ctx.bib.salvar()?;
            if novo != nome {
                let (n0, n1) = (nome.clone(), novo.clone());
                ctx.doc.editar(|c| {
                    for x in c.mundo.pecas.iter_mut() {
                        if let Some(ps) = x.pose.as_mut().filter(|ps| ps.nome.as_deref() == Some(n0.as_str())) {
                            ps.nome = Some(n1.clone());
                        }
                    }
                });
            }
            ctx.registro.add(format!("IA renomeou a pose '{nome}' → '{novo}'"));
            Ok(Resposta::json(json!({"nome": novo, "categoria": crate::poses::categoria_de(&p)})))
        })(),
        "salvar_pose" => (|| {
            let nome = texto(a, "nome").ok_or("falta 'nome'")?.to_string();
            let de = texto(a, "de").ok_or("falta 'de'")?;
            let p = ctx.doc.cena.peca(de).ok_or(format!("não existe peça '{de}'"))?;
            let de = de.to_string();
            let categoria = texto(a, "categoria").map(String::from).or_else(|| ctx.bib.poses.get(&nome).map(|x| x.categoria.clone())).unwrap_or_default();
            // guarda só o que difere do repouso
            let nova = crate::poses::pose_bib_de(&ctx.bib, p.pose.as_ref(), &categoria);
            ctx.bib.poses.insert(nome.clone(), nova);
            ctx.bib.revisao += 1;
            ctx.bib.salvar()?;
            if a.get("usar").and_then(|v| v.as_bool()).unwrap_or(true) {
                let n = nome.clone();
                ctx.doc.editar(|c| {
                    if let Some(x) = c.peca_mut(&de) {
                        let ps = x.pose.get_or_insert_with(Pose::default);
                        ps.nome = Some(n);
                        ps.ossos.clear();
                        ps.loc.clear();
                    }
                });
            }
            ctx.registro.add(format!("Pose '{nome}' guardada na biblioteca"));
            Ok(Resposta::texto(format!("pose '{nome}' salva em {}", ctx.bib.caminho.display())))
        })(),
        "posar" => (|| {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let p = ctx.doc.cena.peca(&id).ok_or(format!("não existe peça '{id}'"))?;
            let mut pose = p.pose.clone().unwrap_or_default();
            if a.get("limpar").and_then(|v| v.as_bool()).unwrap_or(false) {
                pose.ossos.clear();
                pose.loc.clear();
            }
            match a.get("pose") {
                Some(Value::String(n)) => {
                    if !ctx.bib.poses.contains_key(n) {
                        return Err(format!("não existe a pose '{n}' (listar_poses)"));
                    }
                    pose.nome = Some(n.clone());
                }
                Some(Value::Null) => pose.nome = None,
                _ => {}
            }
            let tres = |v: &Value| -> Option<[f32; 3]> {
                let l = v.as_array()?;
                Some([0, 1, 2].map(|i| l.get(i).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32))
            };
            if let Some(o) = a.get("ossos").and_then(|v| v.as_object()) {
                for (k, v) in o {
                    match tres(v) {
                        Some(g) => {
                            pose.ossos.insert(k.clone(), g);
                        }
                        None => {
                            pose.ossos.remove(k);
                        }
                    }
                }
            }
            if let Some(o) = a.get("loc").and_then(|v| v.as_object()) {
                for (k, v) in o {
                    match tres(v) {
                        Some(g) => {
                            pose.loc.insert(k.clone(), g);
                        }
                        None => {
                            pose.loc.remove(k);
                        }
                    }
                }
            }
            let v = json!(pose);
            ctx.doc.editar(|c| {
                if let Some(p) = c.peca_mut(&id) {
                    p.pose = Some(pose);
                }
            });
            ctx.registro.add(format!("IA posou {id}"));
            Ok(Resposta::json(v))
        })(),
        "mao_em" => (|| {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let membro = texto(a, "membro").and_then(Membro::de_texto).ok_or("membro deve ser mao_esquerda, mao_direita, pe_esquerdo ou pe_direito")?;
            let alvo = alvo_mundo(a.get("alvo"), ctx)?;
            let (_, p, esq) = esqueleto_de(ctx, &id)?;
            let (ossos, alcancou) = alcancar(&ctx.doc.cena, &p, &esq, &ctx.bib, &membro, alvo)?;
            gravar_ossos(ctx, &id, ossos.clone());
            ctx.registro.add(format!("IA moveu {} de {}", texto(a, "membro").unwrap_or(""), p.nome));
            Ok(Resposta::json(json!({"alcancou": alcancou, "alvo": bevy_para_blender(alvo).map(crate::mcp::r3), "ossos": ossos,
                "aviso": if alcancou { Value::Null } else { json!("longe demais: o membro esticou na direção do alvo; aproxime o personagem") }})))
        })(),
        "sentar" => (|| {
            let id = texto(a, "id").ok_or("falta 'id'")?.to_string();
            let em = texto(a, "em").ok_or("falta 'em'")?.to_string();
            let assento = ctx.doc.cena.peca(&em).cloned().ok_or(format!("não existe peça '{em}'"))?;
            let (ator_e, p, esq) = esqueleto_de(ctx, &id)?;
            let nome_pose = texto(a, "pose").unwrap_or("sentado").to_string();
            if !ctx.bib.poses.contains_key(&nome_pose) {
                return Err(format!("não existe a pose '{nome_pose}'"));
            }
            let recuo = num(a, "recuo").unwrap_or(0.0);
            let ignorar = descendentes(ator_e, &ctx.filhos);
            // Assento: mede em vários pontos da peça (um raio só pode cair entre as ripas do banco)
            // e fica com a altura mais comum entre 15 cm e 1,2 m — o assento, não o encosto nem o chão.
            let lim = ctx.limites(&em).filter(|l| l.prontos).ok_or("a peça do assento ainda está carregando")?;
            let giro_assento = crate::cena::giro_para_bevy([0.0, 0.0, assento.giro[2]]);
            let base = blender_para_bevy(assento.pos);
            let e = assento.escala;
            let mut amostras: Vec<(f32, Vec3)> = vec![];
            for i in 0..7 {
                for k in 0..5 {
                    let lx = lim.min.x + (lim.max.x - lim.min.x) * (0.2 + 0.6 * i as f32 / 6.0);
                    let lz = lim.min.z + (lim.max.z - lim.min.z) * (0.15 + 0.7 * k as f32 / 4.0);
                    let p = base + giro_assento * (Vec3::new(lx, 0.0, lz) * e);
                    let h = superficie_abaixo(&mut ctx.ray_cast, Vec3::new(p.x, base.y + lim.max.y * e + 0.5, p.z), &ignorar);
                    let rel = h - base.y;
                    if (0.15..1.2).contains(&rel) {
                        amostras.push((h, p));
                    }
                }
            }
            if amostras.is_empty() {
                return Err(format!("não achei um assento em '{}' (nenhuma superfície entre 15 cm e 1,2 m)", assento.nome));
            }
            // altura mais comum (em faixas de 3 cm)
            let mut faixas: BTreeMap<i32, Vec<(f32, Vec3)>> = BTreeMap::new();
            for (h, p) in &amostras {
                faixas.entry((h / 0.03).round() as i32).or_default().push((*h, *p));
            }
            let melhor = faixas.values().max_by_key(|v| v.len()).cloned().unwrap_or_default();
            let topo = melhor.iter().map(|(h, _)| *h).fold(f32::MIN, f32::max);
            let centro = melhor.iter().map(|(_, p)| *p).sum::<Vec3>() / melhor.len() as f32;
            let frente = giro_assento * Vec3::Z;
            let ponto = centro - frente * recuo;
            let pose = Pose { nome: Some(nome_pose.clone()), ..default() };
            let mut p2 = p.clone();
            p2.pose = Some(pose.clone());
            let quadril = altura_quadril(&ctx.doc.cena, &p2, &esq, &ctx.bib, &pose);
            let s = ctx.doc.cena.escala_final(&p);
            // o quadril fica ~11 cm acima da superfície em que o personagem senta
            let y_raiz = topo - (quadril - 0.11 * s);
            let pos = bevy_para_blender(Vec3::new(ponto.x, y_raiz, ponto.z)).map(arredonda);
            let giro = assento.giro[2];
            ctx.doc.editar(|c| {
                if let Some(x) = c.peca_mut(&id) {
                    x.pos = pos;
                    x.giro[2] = giro;
                    x.pose = Some(pose);
                }
            });
            ctx.registro.add(format!("IA sentou {} em {}", p.nome, assento.nome));
            Ok(Resposta::json(json!({"pos": pos, "giro_z": giro, "altura_do_assento": crate::mcp::r3(topo), "pose": nome_pose,
                "dica": "confira com camera + foto; ajuste com mover (z) se afundou ou flutuou"})))
        })(),
        "maos_dadas" => (|| {
            let ia = texto(a, "a").ok_or("falta 'a'")?.to_string();
            let ib = texto(a, "b").ok_or("falta 'b'")?.to_string();
            let (_, pa, ea) = esqueleto_de(ctx, &ia)?;
            let (_, pb, eb) = esqueleto_de(ctx, &ib)?;
            let cena = ctx.doc.cena.clone();
            // de que lado o outro está? (+X do personagem = lado esquerdo dele)
            let lado = |de: &Peca, outro: &Peca| crate::personagem::mundo_para_personagem(&cena, de).transform_point3(blender_para_bevy(outro.pos)).x > 0.0;
            let ma = if lado(&pa, &pb) { Membro::MaoEsq } else { Membro::MaoDir };
            let mb = if lado(&pb, &pa) { Membro::MaoEsq } else { Membro::MaoDir };
            let mao_a = osso_no_mundo(&cena, &pa, &ea, &ctx.bib, ma.cadeia()[2]).ok_or("sem mão em a")?;
            let mao_b = osso_no_mundo(&cena, &pb, &eb, &ctx.bib, mb.cadeia()[2]).ok_or("sem mão em b")?;
            let mut alvo = (mao_a + mao_b) * 0.5;
            // mãos um pouco para a frente, como quem anda junto
            let fa = crate::cena::giro_para_bevy([0.0, 0.0, pa.giro[2]]) * Vec3::Z;
            alvo += fa * 0.08;
            // A altura tem que caber nos dois braços: o adulto não alcança a mão de uma criança lá embaixo,
            // então a mão da criança sobe (como a Bia na v5 do EP001).
            let alcance = |p: &Peca, e: &Esqueleto, m: &Membro| -> Option<(Vec3, f32)> {
                let [o1, o2, o3] = m.cadeia();
                let a1 = osso_no_mundo(&cena, p, e, &ctx.bib, o1)?;
                let a2 = osso_no_mundo(&cena, p, e, &ctx.bib, o2)?;
                let a3 = osso_no_mundo(&cena, p, e, &ctx.bib, o3)?;
                Some((a1, (a2 - a1).length() + (a3 - a2).length()))
            };
            let (oa, ra) = alcance(&pa, &ea, &ma).ok_or("sem braço em a")?;
            let (ob, rb) = alcance(&pb, &eb, &mb).ok_or("sem braço em b")?;
            let minimo = (oa.y - ra * 0.92).max(ob.y - rb * 0.92);
            let maximo = (oa.y + ra * 0.3).min(ob.y + rb * 0.92);
            alvo.y = alvo.y.max(minimo).min(maximo.max(minimo));
            let (oa, ok_a) = alcancar(&cena, &pa, &ea, &ctx.bib, &ma, alvo)?;
            let (ob, ok_b) = alcancar(&cena, &pb, &eb, &ctx.bib, &mb, alvo)?;
            gravar_ossos(ctx, &ia, oa);
            gravar_ossos(ctx, &ib, ob);
            ctx.registro.add(format!("IA: {} e {} de mãos dadas", pa.nome, pb.nome));
            let aviso = if ok_a && ok_b { Value::Null } else { json!("as mãos não alcançaram: aproxime os dois personagens") };
            Ok(Resposta::json(json!({"ponto": bevy_para_blender(alvo).map(crate::mcp::r3), "alcancou": ok_a && ok_b, "aviso": aviso})))
        })(),
        _ => Err(format!("ferramenta desconhecida: {f}")),
    };
    Some(r.unwrap_or_else(Resposta::erro))
}

