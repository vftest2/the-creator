// Estilo da imagem (pixel art, contorno de desenho e cartoon), por cima da imagem pronta da câmera.
// Vale na janela, na foto da IA e no vídeo gravado.

struct Entrada {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

struct Estilo {
    // linhas de "pixel" na altura da imagem (0 = sem pixel)
    linhas: f32,
    // tons de claro e escuro (0 = livre)
    niveis: f32,
    // força do contorno (0 = sem)
    contorno: f32,
    // força do pontilhado entre as cores (0 = sem)
    pontilhado: f32,
    // cartoon: força das cores (1 = como está)
    saturacao: f32,
    // cartoon: luz em faixas (0 = lisa)
    faixas: f32,
    // cartoon: sombra azulada e luz dourada (0 = neutro)
    calor: f32,
    _folga: f32,
};

@group(0) @binding(0) var tela: texture_2d<f32>;
@group(0) @binding(1) var amostra: sampler;
@group(0) @binding(2) var<uniform> e: Estilo;

fn ler(p: vec2<i32>, tam: vec2<i32>) -> vec3<f32> {
    return textureLoad(tela, clamp(p, vec2<i32>(0, 0), tam - vec2<i32>(1, 1)), 0).rgb;
}

fn luz(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// matriz de Bayer 4x4 (0..15)
fn bayer(p: vec2<i32>) -> f32 {
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let i = (p.x & 3) + (p.y & 3) * 4;
    return (m[i] + 0.5) / 16.0;
}

@fragment
fn fragment(in: Entrada) -> @location(0) vec4<f32> {
    let tam = vec2<i32>(textureDimensions(tela));
    let px = vec2<i32>(floor(in.position.xy));

    // tamanho do "pixel" grande, em pixels da imagem
    var c = 1;
    if (e.linhas > 0.5) {
        c = max(1, i32(round(f32(tam.y) / e.linhas)));
    }
    let bloco = px / vec2<i32>(c, c);
    let centro = bloco * c + vec2<i32>(c / 2, c / 2);
    var cor = ler(centro, tam);

    // contorno: onde a luz ou a cor muda de repente para o vizinho, o lado mais escuro vira tinta.
    // A diferença de luz é relativa (log), para funcionar também nas cenas escuras.
    if (e.contorno > 0.0) {
        let passo = max(c, max(1, i32(round(f32(tam.y) / 360.0))));
        let l = luz(cor);
        var forca = 0.0;
        let viz = array<vec2<i32>, 4>(vec2<i32>(passo, 0), vec2<i32>(-passo, 0), vec2<i32>(0, passo), vec2<i32>(0, -passo));
        for (var k = 0; k < 4; k = k + 1) {
            let n = ler(centro + viz[k], tam);
            let ln = luz(n);
            // só o lado mais escuro desenha a linha, para ela sair fina
            if (ln > l) {
                let rel = log((ln + 0.01) / (l + 0.01));
                let dcor = length(sqrt(max(n, vec3<f32>(0.0))) - sqrt(max(cor, vec3<f32>(0.0))));
                forca = max(forca, max(smoothstep(0.35, 0.8, rel), smoothstep(0.08, 0.16, dcor)));
            }
        }
        let tinta = cor * 0.1;
        cor = mix(cor, tinta, clamp(forca * e.contorno, 0.0, 1.0));
    }

    // cartoon: a luz vira faixas (como tinta de desenho animado), a sombra puxa para o azul e a luz para o
    // dourado, e as cores ficam mais vivas. Trabalha no claro e escuro, sem trocar a cor das coisas.
    if (e.faixas > 0.0 || e.calor > 0.0 || abs(e.saturacao - 1.0) > 0.001) {
        var s = pow(max(cor, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        let y = max(luz(s), 0.0005);
        if (e.faixas > 0.0) {
            // 4 faixas, arredondando para a mais perto; a passagem entre elas é curta mas não serrilha
            let n = 4.0;
            let t = y * n;
            let f = floor(t);
            let yq = (f + smoothstep(0.4, 0.6, t - f)) / n;
            let y2 = mix(y, max(yq, y * 0.35), e.faixas);
            s = s * (y2 / y);
        }
        if (e.calor > 0.0) {
            let y2 = luz(s);
            let sombra = (1.0 - smoothstep(0.15, 0.6, y2)) * e.calor;
            let sol = smoothstep(0.55, 0.95, y2) * e.calor;
            s = s * mix(vec3<f32>(1.0), vec3<f32>(0.80, 0.86, 1.16), sombra);
            s = s * mix(vec3<f32>(1.0), vec3<f32>(1.07, 1.0, 0.88), sol);
        }
        let cinza = luz(s);
        s = mix(vec3<f32>(cinza), s, e.saturacao);
        cor = pow(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
    }

    // poucos tons: reduz o claro e escuro e a cor separados (YCoCg), para não trocar a cor das coisas;
    // o pontilhado só mexe no claro e escuro (senão vira chuvisco colorido)
    if (e.niveis >= 2.0) {
        let n = e.niveis - 1.0;
        let s = pow(max(cor, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        var y = dot(s, vec3<f32>(0.25, 0.5, 0.25));
        var co = 0.5 * s.r - 0.5 * s.b;
        var cg = -0.25 * s.r + 0.5 * s.g - 0.25 * s.b;
        let d = (bayer(bloco) - 0.5) * e.pontilhado;
        y = floor(y * n + 0.5 + d) / n;
        // a cor em proporção ao claro: assim o verde escuro continua verde, não cinza
        let y0 = max(dot(s, vec3<f32>(0.25, 0.5, 0.25)), 0.02);
        let passos = max(3.0, n * 0.75);
        co = round(co / y0 * passos) / passos * y;
        cg = round(cg / y0 * passos) / passos * y;
        let t = y - cg;
        let rgb = vec3<f32>(t + co, y + cg, t - co);
        cor = pow(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
    }
    return vec4<f32>(cor, 1.0);
}
