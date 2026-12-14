// Vento nas plantas no pré-passe (sombras, profundidade e modo adiado): a mesma conta do vento.wesl, para a sombra
// balançar junto com a planta. As duas funções `dobrar` têm de ser iguais.

import bevy_pbr::{
    prepass::io::{Vertex, VertexOutput, decompress_vertex},
    render::{mesh_functions, view_transformations::position_world_to_clip},
};

struct Vento {
    // segundos (o tempo do plano, para a foto do segundo 3 ser sempre igual)
    tempo: f32,
    // 0 = parado, 1 = ventania
    forca: f32,
    // para onde o vento sopra, no chão (x, z do Bevy)
    rumo_x: f32,
    rumo_z: f32,
    // 1 = árvore, mais = mato e capim (mexe mais)
    flex: f32,
    // altura do modelo, do pé ao topo
    altura: f32,
    // onde fica o pé da planta, visto desta parte do modelo (a copa é uma parte separada, com o zero dela no alto)
    pe_x: f32,
    pe_y: f32,
    pe_z: f32,
    // 1 = capim das miudezas (miudezas.rs): muitos pés na mesma malha
    capim: f32,
    _b: f32,
    _c: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> vento: Vento;

struct Dobrado {
    ponto: vec3<f32>,
    normal: vec3<f32>,
}

// Capim e plantações: cada ponto deita para o lado do vento conforme a altura dele acima do pé e o quanto é mole.
fn deitar(mundo: vec3<f32>, normal: vec3<f32>, mole: f32, alto: f32) -> Dobrado {
    let rumo = vec2<f32>(vento.rumo_x, vento.rumo_z);
    let t = vento.tempo;
    let frente = t * 0.95 - dot(mundo.xz, rumo) * 0.11;
    let g = 0.5 + 0.5 * sin(frente + 0.9 * sin(frente * 0.47 + 1.3));
    let a = mole * vento.forca * (0.2 + 0.5 * g + (0.12 + 0.2 * g) * sin(6.5 * t + mundo.x * 1.93 - mundo.z * 2.71));
    let d = alto * sin(a);
    return Dobrado(mundo + vec3<f32>(rumo.x * d, alto * (cos(a) - 1.0), rumo.y * d), normal);
}

// Onde o ponto vai parar. Três movimentos, do maior para o menor: o tronco enverga num arco só a partir do pé, os galhos
// sobem e descem conforme a distância do tronco, e as pontas tremem. O tempo do tronco é o da ÁRVORE (o lugar do pé dela),
// nunca o de cada ponto: com a fase mudando pela altura, o tronco ondulava como uma cobra.
fn dobrar(mundo: vec3<f32>, normal: vec3<f32>, world_from_local: mat4x4<f32>) -> Dobrado {
    if (vento.forca <= 0.0) {
        return Dobrado(mundo, normal);
    }
    let pe = (world_from_local * vec4<f32>(vento.pe_x, vento.pe_y, vento.pe_z, 1.0)).xyz;
    let h = max(vento.altura * length(world_from_local[1].xyz), 0.1);
    let rumo = vec2<f32>(vento.rumo_x, vento.rumo_z);
    let d = mundo - pe;
    let y = max(d.y, 0.0);
    let k = min(y / h, 1.0);
    let r = length(d.xz);
    let t = vento.tempo;
    let f = vento.forca * vento.flex;
    let fase = pe.x * 1.93 - pe.z * 2.71;
    // rajada: uma frente que atravessa a mata na direção do vento (0 a 1)
    let frente = t * 0.95 - dot(pe.xz, rumo) * 0.11;
    let g = 0.5 + 0.5 * sin(frente + 0.9 * sin(frente * 0.47 + 1.3));
    // planta alta balança devagar, planta baixa balança depressa
    let w = 6.2832 * min(1.15 / sqrt(h), 1.5);
    // tronco: ângulo do topo (rad), curvado pela rajada e balançando em volta disso
    let angulo = min(f * (0.08 + 0.22 * g + (0.08 + 0.13 * g) * sin(w * t + fase) + 0.03 * sin(1.9 * w * t + 1.7 * fase)), 1.1);
    let a = angulo * k;
    let u = dot(d.xz, rumo);
    let s = sin(a);
    let c = cos(a);
    // o meio do tronco anda num arco de comprimento igual (não estica); o resto gira junto com ele
    let novo_u = y * a * 0.5 * (1.0 - a * a / 12.0) + u * c;
    let novo_y = y * (1.0 - a * a / 6.0 * (1.0 - a * a / 20.0)) - u * s;
    let de_lado = f * 0.045 * sin(0.83 * w * t + 2.3 * fase) * y * k * 0.5;
    var p = mundo;
    p.x += rumo.x * (novo_u - u) - rumo.y * de_lado;
    p.z += rumo.y * (novo_u - u) + rumo.x * de_lado;
    p.y += novo_y - y;
    // galhos: cada lado da copa no seu tempo; no tronco (r = 0) não mexe nada
    let lado = (2.0 * d.x - 1.4 * d.z) / (0.35 * h) + 1.5 * k;
    let galho = f * (0.35 + 0.65 * g) * 0.1 * min(r, 0.5 * h) * k;
    p.y += galho * sin(2.4 * w * t + fase + lado);
    let varre = galho * (0.5 + 0.5 * sin(2.7 * w * t + fase + lado + 1.0));
    // pontas: tremor curto e rápido
    let ponta = f * (0.3 + 0.7 * g) * 0.012 * min(r, 1.5) * k;
    let treme = ponta * sin(t * 19.0 + d.x * 5.1 - d.z * 4.3 + d.y * 3.7);
    p.x += rumo.x * varre - rumo.y * treme;
    p.z += rumo.y * varre + rumo.x * treme;
    p.y += treme * 0.6;
    // a luz acompanha a inclinação
    let nu = dot(normal.xz, rumo);
    let gira_u = nu * c + normal.y * s;
    var n = normal;
    n.x += rumo.x * (gira_u - nu);
    n.z += rumo.y * (gira_u - nu);
    n.y = normal.y * c - nu * s;
    return Dobrado(p, n);
}

@vertex
fn vertex(vertex_no_morph: Vertex) -> VertexOutput {
    var out: VertexOutput;
    var vertex = decompress_vertex(vertex_no_morph, vertex_no_morph.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_no_morph.instance_index);

    var mundo = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    var normal = vec3<f32>(0.0, 1.0, 0.0);
@if(VERTEX_NORMALS && NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_no_morph.instance_index);
    var novo = dobrar(mundo.xyz, normal, world_from_local);
@if(VERTEX_UVS_A)
    if (vento.capim > 0.5) { novo = deitar(mundo.xyz, normal, vertex.uv.x, vertex.uv.y); }
    mundo = vec4<f32>(novo.ponto, mundo.w);
    out.world_position = mundo;
    out.position = position_world_to_clip(mundo.xyz);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
@if(VERTEX_NORMALS)
    out.world_normal = novo.normal;
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_no_morph.instance_index);
}

@if(VERTEX_COLORS)
    out.color = vertex.color;

@if(MOTION_VECTOR_PREPASS) {
    // o balanço entre um quadro e outro é pequeno: o borrão usa só o movimento da peça
    let prev_model = mesh_functions::get_previous_world_from_local(vertex_no_morph.instance_index);
    var antes = mesh_functions::mesh_position_local_to_world(prev_model, vec4<f32>(vertex.position, 1.0));
    var de_antes = dobrar(antes.xyz, normal, prev_model);
@if(VERTEX_UVS_A)
    if (vento.capim > 0.5) { de_antes = deitar(antes.xyz, normal, vertex.uv.x, vertex.uv.y); }
    out.previous_world_position = vec4<f32>(de_antes.ponto, antes.w);
}

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_no_morph.instance_index;

@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_no_morph.instance_index, world_from_local[3]);

    return out;
}
