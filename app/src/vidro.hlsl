// Vidro liquido: tudo em pixels da janela. A textura `fundo` e o que esta atras dela.
cbuffer C : register(b0) {
    float2 tam;      // tamanho da janela
    float2 texTam;   // tamanho da textura de fundo
    float2 texOrg;   // onde o (0,0) da janela cai na textura
    float  esc;      // 1.0 = 96 dpi
    float  claro;    // 1 = tema claro do Windows
    float4 rato;     // x, y, forca, raio
    float4 onda;     // x, y, idade (s), 1 = clique, 2 = gota que caiu na barra
    float4 forma;    // centro x,y e meio tamanho x,y
    float4 vol;      // nivel 0..1, conteudo visivel 0..1, gota 0..1, mudo
    float4 ajuste;   // transparencia, borda, brilho, raio do canto (0 = pilula)
    float4 ajuste2;  // cor, profundidade, apoio escuro para texto, paineis soltos (0 = nao, 1 = dobra inteira)
    float4 tinta;    // cor escolhida (rgb) e forca
    float4 ilhas[4]; // centro x, meia largura, meia altura (0 = nao existe), centro y (so nos soltos)
    float4 ctl[34];  // controles do painel ou da ilha de musica; ver ps_painel e ps_barra
};
Texture2D fundo : register(t0);
Texture2D mascara : register(t1);
Texture2D capa : register(t2);
SamplerState liso : register(s0);

float4 vs(uint i : SV_VertexID) : SV_Position {
    return float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, 0, 1);
}

float caixa(float2 p, float2 h, float r) {
    float2 q = abs(p) - h + r;
    return length(max(q, 0)) + min(max(q.x, q.y), 0) - r;
}
float funde(float a, float b, float k) { // uniao pegajosa, como duas gotas
    float h = max(k - abs(a - b), 0) / k;
    return min(a, b) - h * h * k * 0.25;
}
// A lente usa cantos bem mais redondos que o contorno; com os do contorno a imagem dobra na diagonal.
static bool naLente = false;
float canto(float2 h) {
    float m = min(h.x, h.y);
    return ajuste.w <= 0 ? m : naLente ? min(m, ajuste.w + 60 * esc) : ajuste.w;
}
// Membrana: a beirada de cima cede e volta, e a da esquerda faz o contrario, como gelatina. vol.x = quanto, em pixels.
float2 gelatina(float2 q, float2 h) {
    float2 u = saturate(abs(q) / h);
    float2 sobra = 1 - u * u;
    q.y -= vol.x * sobra.x * saturate(-q.y / h.y);
    q.x += 0.6 * vol.x * sobra.y * saturate(-q.x / h.x);
    return q;
}
// Aneis de uma gota na agua, de -1 a 1: a superficie afunda primeiro e a onda se afasta perdendo forca.
float marola(float r) {
    if (onda.w < 1.5) return 0;
    float atras = onda.z * 560 - r / esc; // quanto a frente da onda ja passou deste ponto
    if (atras <= 0) return 0;
    return -sin(atras * 0.075) * exp(-atras / 95) * exp(-onda.z * 2.6) * 1.6;
}
float campo(float2 p) {
    if (ajuste2.w > 0) { // calendario, internet e outros paineis do Windows
        float u = 1e4;
        [unroll] for (int j = 0; j < 4; j++)
            if (ilhas[j].z > 0.5) u = funde(u, caixa(gelatina(p - ilhas[j].xw, ilhas[j].yz), ilhas[j].yz, canto(ilhas[j].yz)), 12 * esc);
        return u;
    }
    if (ilhas[1].z > 0) { // barra: ate quatro ilhas que grudam quando chegam perto
        float u = 1e4;
        // A beirada de cima sobe e desce com a onda; quase nao ha espaco para subir.
        float m0 = marola(abs(p.x - onda.x)) * 4.5 * esc;
        p.y += min(m0, 1.7 * esc) * saturate((forma.y - p.y) / forma.w);
        [unroll] for (int i = 0; i < 4; i++) {
            float2 m = ilhas[i].yz;
            if (m.y > 0.5) u = funde(u, caixa(p - float2(ilhas[i].x, forma.y), m, min(m.x, m.y)), 18 * esc);
        }
        return u;
    }
    float2 h = forma.zw;
    float d = caixa(p - forma.xy, h, canto(h));
    if (vol.z > 0.001) { // gota que sobe da barra e se junta a pilula
        float2 g = float2(forma.x, tam.y + 6 * esc);
        d = funde(d, length(p - g) - 20 * esc * vol.z, 34 * esc);
    }
    return d;
}
float ruido(float2 p) { return frac(sin(dot(p, float2(12.9898, 78.233))) * 43758.5453); }

float3 amostra(Texture2D img, float2 medida, float2 p, float2 desvio, float lod, float raio) {
    static const float2 k[8] = {
        float2(1, 0), float2(-1, 0), float2(0, 1), float2(0, -1),
        float2(.7, .7), float2(-.7, .7), float2(.7, -.7), float2(-.7, -.7) };
    // Nos paineis soltos a dobra e grande; separar tanto as cores viraria mancha de arco-iris.
    float abre = ajuste2.w > 0 ? 0.035 * ajuste2.w : 0.10;
    float3 c = 0;
    // No miolo do vidro nada entorta: as tres cores caem no mesmo lugar e uma leitura basta.
    [branch] if (dot(desvio, desvio) * abre * abre < 1e-4) {
        [unroll] for (int j = 0; j < 8; j++) c += img.SampleLevel(liso, (p + desvio + k[j] * raio) / medida, lod).rgb;
        return c / 8;
    }
    [unroll] for (int i = 0; i < 8; i++) {
        float2 b = p + k[i] * raio;
        // As tres cores dobram um pouco diferente na borda, como em vidro de verdade.
        c.r += img.SampleLevel(liso, (b + desvio * (1 - abre)) / medida, lod).r;
        c.g += img.SampleLevel(liso, (b + desvio) / medida, lod).g;
        c.b += img.SampleLevel(liso, (b + desvio * (1 + abre)) / medida, lod).b;
    }
    return c / 8;
}

float3 corEscolhida() { return tinta.rgb; } // ps_painel usa o nome `tinta` para a cor do texto

// Vidro tingido: a luz que atravessa ganha a cor, e um pouco dela aparece ate no escuro.
float3 tingir(float3 c) {
    float l = dot(c, float3(.2126, .7152, .0722));
    return lerp(c, tinta.rgb * (0.16 + 0.95 * l) + c * 0.10, tinta.w);
}

float4 vidro(float2 p, out float d) {
    d = campo(p);
    // Fora do vidro so existe a sombra: nao ha imagem para entortar.
    [branch] if (d >= 0.5) return float4(0, 0, 0, exp(-d / (3.5 * esc)) * 0.30);
    naLente = true;
    float fundo_d = max(-campo(p), 0);
    const float2 e = float2(0.75, 0);
    float2 g = float2(campo(p + e.xy) - campo(p - e.xy), campo(p + e.yx) - campo(p - e.yx));
    naLente = false;
    float2 n = g / max(length(g), 1e-4);
    float dentro = max(-d, 0);

    // Domo de vidro: a inclinacao da superficie decide quanto a luz entorta (lei de Snell, indice 1.5).
    // Pouca profundidade = chapa com beirada curva; muita = lente do meio ate a borda.
    float fundura = ajuste2.y;
    float chanfro = min(forma.w, lerp(12, 84, fundura) * esc);
    float t = 1 - saturate(fundo_d / chanfro);
    float pot = lerp(4.5, 1.55, fundura);
    float inclina = min(pow(t, pot - 1) / pow(max(1 - pow(t, pot), 1e-3), 1 - 1 / pot), 6);
    float seno = inclina / sqrt(1 + inclina * inclina);
    float curva = tan(asin(seno) - asin(seno / 1.5));
    // A lente nunca passa do meio do vidro: o que esta em cima aparece em cima, sem virar a imagem.
    float limite = 0.6 * max(forma.w - fundo_d, 0) + 0.01;
    float forcaLente = curva * lerp(120, 210, fundura) * ajuste.y * esc;
    float2 desvio = -n * limite * (1 - exp(-forcaLente / limite));

    // Nos paineis soltos, uma beirada grossa que dobra a imagem.
    float solto = ajuste2.w;
    float beira = 1 - saturate(dentro / (max(26 * solto, 1) * esc));
    desvio -= n * beira * beira * (16 + 48 * ajuste.y) * esc * solto;

    // Lente que acompanha o ponteiro.
    float2 v = p - rato.xy;
    float lente = exp(-dot(v, v) / (2 * rato.w * rato.w)) * rato.z;
    desvio -= v * lente * 0.45;

    // Onda do clique.
    float brilhoOnda = 0;
    if (onda.w > 1.5) {
        float2 o = p - onda.xy;
        float r = length(o), s = marola(r);
        desvio += o / max(r, 1) * s * 16 * esc;
        brilhoOnda = max(s, 0) * 0.22;
    } else if (onda.w > 0.5) {
        float2 o = p - onda.xy;
        float r = length(o), x = (r - onda.z * 620 * esc) / (20 * esc);
        float faixa = exp(-x * x) * exp(-onda.z * 3.2);
        desvio += o / max(r, 1) * faixa * 26 * esc;
        brilhoOnda = faixa * 0.16;
    }

    // 0 = cristal, 1 = fosco. A borda fica sempre um pouco mais nitida que o meio.
    float fosco = 1 - ajuste.x;
    float nitido = lerp(1, 0.35, t) * (1 - 0.6 * beira * solto);
    // Em escala maior as leituras se afastam, entao cada uma precisa valer por mais pixels.
    float lod = 2.8 * sqrt(fosco) * nitido + log2(max(esc, 1)), raio = lerp(0.4, 8.5, fosco) * nitido * esc;
    // Menu Iniciar: vidro jateado de verdade, sem deixar ler o que esta atras.
    float jato = solto > 0 ? vol.z : 0;
    lod += 2.1 * jato;
    raio += 20 * jato * esc;
    desvio *= 1 - 0.65 * jato;
    float3 c = amostra(fundo, texTam, p + texOrg, desvio, lod, raio);
    float lum = dot(c, float3(.2126, .7152, .0722));
    // Cor viva: mais saturacao e, no escuro, um pouco mais de luz para a cor aparecer.
    c = max(lerp(lum.xxx, c, lerp(0.3, 2.7, ajuste2.x)), 0);
    c *= 1 + 1.3 * ajuste2.x * ajuste2.x * (1 - saturate(lum * 1.6));
    c = tingir(c);
    lum = dot(c, float3(.2126, .7152, .0722));
    // Texto em cima de fundo claro precisa de apoio; em cima de fundo escuro, nao.
    float apoio = ajuste2.z;
    if (solto > 0) {
        float m = 0;
        [unroll] for (int a = 0; a < 4; a++) {
            float2 k = float2(a & 1 ? 26 : -26, a & 2 ? 26 : -26) * esc;
            m += dot(tingir(fundo.SampleLevel(liso, (p + k + texOrg) / texTam, 3).rgb), float3(.2126, .7152, .0722)) / 4;
        }
        m = lerp(m, 1 - m, claro);
        apoio *= smoothstep(0.12, 0.60, max(m, lerp(lum, 1 - lum, claro) * 0.8));
    }
    // Os icones e textos da barra precisam continuar legiveis em qualquer papel de parede.
    float cor = 0.92 * pow(fosco, 1.7);
    float3 escuro = lerp(c / (1 + lerp(0.80, 1.6, fosco) * lum) * 0.92, float3(0.07, 0.08, 0.10), cor);
    escuro = lerp(escuro, float3(0.05, 0.06, 0.08), apoio);
    float3 luz = lerp(lerp(c, 1, 0.42 + 0.4 * apoio), float3(0.93, 0.94, 0.96), cor);
    c = lerp(escuro, luz, claro);

    // Reflexos: luz de cima pela esquerda, retorno por baixo pela direita.
    float2 L = normalize(float2(-0.55, -0.84));
    float ang = dot(n, L);
    float fio = saturate(1 - abs(dentro - 0.9 * esc) / (1.0 * esc));
    float reflexo = 0.16 + 0.75 * pow(saturate(ang), 1.6) + 0.42 * pow(saturate(-ang), 2.2);
    float forca = 2 * ajuste.z;
    // Perto do ponteiro a borda acende.
    float aceso = solto * rato.z * exp(-dot(v, v) / (2 * 110 * 110 * esc * esc));
    float3 luzTinta = lerp(1, tinta.rgb, 0.35 * tinta.w);
    c += fio * (reflexo * 0.8 * forca + aceso * 0.75) * luzTinta;
    c += aceso * exp(-dentro / (9 * esc)) * 0.22 * luzTinta;
    c += forca * exp(-dentro / (5 * esc)) * (0.05 + 0.13 * saturate(ang) + 0.06 * saturate(-ang));
    c += lente * float3(0.07, 0.08, 0.10) + brilhoOnda;
    c += (ruido(p) - 0.5) / 255;

    float cobre = saturate(0.5 - d);
    float sombra = d > 0 ? exp(-d / (3.5 * esc)) * 0.30 : 0;
    return float4(saturate(c) * cobre, max(cobre, sombra * (1 - cobre)));
}

// Triangulo com a ponta para a direita, centrado.
float seta(float2 q, float s) { return max(abs(q.y) * 0.866 + q.x * 0.5, -q.x) - s * 0.5; }

// Ilha de musica: ctl 0 = capa (x, y, meio lado, quanto aparece) | 1..3 botoes (x, y, destaque, pode)
// 4 = tocando 0..1, texto aparece 0..1 | 5 = texto (x, y, largura, altura)
float4 ps_barra(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy;
    float d;
    float4 v = vidro(p, d);
    float a = ctl[0].w;
    if (a > 0.001) {
        a *= saturate(-d);
        float3 cor = lerp(float3(1, 1, 1), float3(0.08, 0.09, 0.11), claro);
        float2 q = p - ctl[0].xy;
        float borda = caixa(q, ctl[0].zz, 7 * esc);
        [branch] if (borda < 0.5) {
            float3 foto = capa.SampleLevel(liso, q / (2 * ctl[0].z) + 0.5, 1.2).rgb;
            foto += saturate(1 - abs(borda + 0.5)) * 0.14;
            v.rgb = lerp(v.rgb, foto, saturate(0.5 - borda) * a * ctl[4].y);
        }
        int2 t = int2(p - ctl[5].xy);
        if (all(t >= 0) && all(t < int2(ctl[5].zw))) v.rgb = lerp(v.rgb, cor, mascara.Load(int3(t, 0)).r * 0.96 * a * ctl[4].y);
        [unroll] for (int i = 1; i < 4; i++) {
            float2 b = p - ctl[i].xy;
            v.rgb = lerp(v.rgb, cor, saturate(0.5 - (length(b) - 14 * esc)) * 0.16 * ctl[i].z * a);
            float forma;
            if (i == 2) {
                float toca = seta(b - float2(-0.5 * esc, 0), 11 * esc);
                float pausa = caixa(float2(abs(b.x) - 3.4 * esc, b.y), float2(1.6, 6) * esc, 1 * esc);
                forma = lerp(saturate(0.5 - toca), saturate(0.5 - pausa), ctl[4].x);
            } else {
                b.x *= i == 1 ? -1 : 1;
                float pula = min(seta(b + float2(1.8 * esc, 0), 8 * esc), caixa(b - float2(5 * esc, 0), float2(0.9, 4.6) * esc, 0.8 * esc));
                forma = saturate(0.5 - pula);
            }
            v.rgb = lerp(v.rgb, cor, forma * lerp(0.3, 0.95, ctl[i].w) * a);
        }
    }
    return v;
}

float4 ps_volume(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy;
    float d;
    float4 v = vidro(p, d);
    float3 tinta = lerp(float3(1, 1, 1), float3(0.08, 0.09, 0.11), claro);
    float a = vol.y * saturate(-d);

    // Trilho com a parte cheia terminando numa gota.
    float meio = tam.x * 0.5;
    float x0 = meio - 88 * esc, x1 = meio + 82 * esc, y = forma.y;
    float xn = lerp(x0, x1, saturate(vol.x));
    float trilho = caixa(p - float2((x0 + x1) * 0.5, y), float2((x1 - x0) * 0.5 + 3 * esc, 3 * esc), 3 * esc);
    float cheio = caixa(p - float2((x0 + xn) * 0.5, y), float2((xn - x0) * 0.5 + 3 * esc, 3 * esc), 3 * esc);
    float gota = length(p - float2(xn, y)) - 7.5 * esc;
    cheio = funde(cheio, gota, 9 * esc);
    float forca = lerp(1, 0.35, vol.w);
    v.rgb = lerp(v.rgb, tinta, saturate(0.5 - trilho) * 0.20 * a);
    v.rgb = lerp(v.rgb, tinta, saturate(0.5 - cheio) * 0.95 * forca * a);
    v.rgb = lerp(v.rgb, tinta, mascara.Load(int3(p, 0)).r * 0.96 * a);
    return v;
}

// Trilho com ponta em gota: x0, y, x1, valor. Devolve (vazio, cheio) como coberturas.
float2 deslizante(float2 p, float4 k, float grossura, float raio) {
    float xn = lerp(k.x, k.z, saturate(k.w));
    float g = grossura * esc;
    float vazio = caixa(p - float2((k.x + k.z) * 0.5, k.y), float2((k.z - k.x) * 0.5 + g, g), g);
    float cheio = caixa(p - float2((k.x + xn) * 0.5, k.y), float2((xn - k.x) * 0.5 + g, g), g);
    cheio = funde(cheio, length(p - float2(xn, k.y)) - raio * esc, raio * 1.2 * esc);
    return saturate(0.5 - float2(vazio, cheio));
}
float anel(float d) { return saturate(1.3 * esc - abs(d - 3 * esc)); }

// ctl 0..4, 14 e 16 trilhos | 13 roda de cores (x, y, raio, destaque) | 15 bolinha da roda (x, y) e pera (x, y)
// 5..9 e 17 chaves (x, y, ligada, destaque) | 10..11 botoes (x, y, meia largura, destaque)
// 18 Dock | 19 lupa | 20 = posicao da dock (x do comeco, y, largura de cada, escolhida) | 28 = monitor da dock (igual) | 22 trilho do tamanho | 30 Pear Glass | 31 genio
// 21 = (posicao sob o ponteiro, forca da dock, das ilhas, da musica) | 29 = (monitor sob o ponteiro, forca dele, do que so existe com o vidro) | 23 = (livre, forca da 24, da 25, das pastas) | 24 encolher | 25 idioma | 26 pastas | 27 trilho do fosco das pastas
// ctl 12 = fechar (x, y, destaque, indice em foco). vol.x = trilho sob o ponteiro.
float3 matiz(float h) { return saturate(abs(frac(h + float3(0, 2, 1) / 3) * 6 - 3) - 1); }

// Pera de vidro em unidades de 32: corpo e pescoco que se fundem.
float pera(float2 q) {
    return funde(length(q - float2(15.8, 21.2)) - 8.3, length(q - float2(16.8, 10.6)) - 3.7, 5.5);
}
void peraDeVidro(float2 p, inout float3 cor, float a) {
    float k = 2.5 * esc;
    float2 q = (p - ctl[15].zw) / k + 16;
    if (any(q < -1) || any(q > 33)) return;
    float d = pera(q);
    float2 g = float2(pera(q + float2(.05, 0)) - pera(q - float2(.05, 0)), pera(q + float2(0, .05)) - pera(q - float2(0, .05))) / 0.1;
    float2 n = g / max(length(g), 1e-4);
    float t = saturate(1 + d / 6.5), dentro = max(-d, 0);
    float3 c = amostra(fundo, texTam, p + texOrg, -n * t * t * (30 + 50 * ajuste.y) * esc, 1, 1.2 * esc);
    // Sem cor escolhida, a pera e verde.
    float3 verde = float3(0.62, 0.90, 0.30);
    float3 tom = lerp(verde, tinta.rgb, saturate(tinta.w * 3));
    float l = dot(c, float3(.2126, .7152, .0722));
    c = lerp(c, tom * (0.30 + 0.9 * l), 0.72);
    c += tom * 0.38 * saturate(dot(n, float2(0.5, 0.86))) * t * t;
    float ang = dot(n, normalize(float2(-0.55, -0.84)));
    c += saturate(1 - abs(dentro - 0.35) / 0.35) * (0.25 + 0.6 * saturate(ang) + 0.3 * saturate(-ang));
    float2 b = (q - float2(12.4, 16.2)) / float2(1.5, 3.4);
    c += 0.55 * exp(-dot(b, b));
    cor = lerp(cor, c, saturate(0.5 - d * k) * a);
    // Cabinho e folha.
    float2 e = q - float2(16.7, 7.4), h = float2(1.3, -4.4);
    float cabo = length(e - h * saturate(dot(e, h) / dot(h, h))) - 0.75;
    cor = lerp(cor, float3(0.42, 0.27, 0.15) + 0.2 * saturate(-e.x), saturate(0.5 - cabo * k) * a);
    float2 f = q - float2(21.6, 4.9);
    f = float2(f.x * 0.90 - f.y * 0.44, f.x * 0.44 + f.y * 0.90);
    float folha = max(length(f - float2(0, 3.2)), length(f + float2(0, 3.2))) - 5.1;
    cor = lerp(cor, lerp(verde, tom, 0.5) * (0.75 + 0.12 * f.y) + 0.25 * saturate(1 - abs(f.y) * 4), saturate(0.5 - folha * k) * 0.92 * a);
}

float4 ps_painel(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy;
    float d;
    float4 v = vidro(p, d);
    float3 tinta = lerp(float3(1, 1, 1), float3(0.08, 0.09, 0.11), claro);
    float3 azul = float3(0.16, 0.52, 1.0);
    float a = vol.y * saturate(-d);
    float foco = ctl[12].w, f = 0;

    [unroll] for (int i = 0; i < 9; i++) {
        int z = i < 5 ? i : i == 5 ? 14 : i == 6 ? 16 : i == 7 ? 22 : 27;
        float vale = a * (i == 7 ? ctl[21].y : i == 8 ? ctl[23].w : i == 6 ? ctl[29].z : 1);
        float quente = abs(vol.x - i) < 0.5 ? 1.0 : 0.0;
        float raio = (i == 0 ? 11 : 8.5) + quente;
        float2 m = deslizante(p, ctl[z], i == 0 ? 4 : 3, raio);
        v.rgb = lerp(v.rgb, tinta, m.x * 0.20 * vale);
        v.rgb = lerp(v.rgb, tinta, m.y * 0.95 * vale);
        if (abs(foco - z) < 0.5) {
            float xn = lerp(ctl[z].x, ctl[z].z, saturate(ctl[z].w));
            f = max(f, anel(length(p - float2(xn, ctl[z].y)) - raio * esc));
        }
    }
    [unroll] for (int c = 5; c < 20; c++) {
        int j = c < 10 ? c : c == 10 ? 17 : c == 11 ? 19 : c == 12 ? 24 : c == 13 ? 25 : c == 14 ? 26 : c == 15 ? 18 : c == 16 ? 30 : c == 17 ? 31 : c == 18 ? 32 : 33;
        float forte = j == 19 || j == 31 ? ctl[21].y : j == 7 ? ctl[29].z : j == 26 || j == 32 ? ctl[29].w : j == 5 ? ctl[21].z : j == 17 ? ctl[21].w : j == 24 ? ctl[23].y : j == 25 ? ctl[23].z : 1;
        float2 q = p - ctl[j].xy;
        float corpo = caixa(q, float2(22, 13) * esc, 13 * esc);
        float3 fundoChave = lerp(lerp(v.rgb, tinta, 0.22 + 0.08 * ctl[j].w), azul, saturate(ctl[j].z));
        v.rgb = lerp(v.rgb, fundoChave, saturate(0.5 - corpo) * a * forte);
        // A bolinha estica enquanto atravessa.
        float meio = saturate(ctl[j].z) * (1 - saturate(ctl[j].z)) * 4;
        float bola = caixa(q - float2(lerp(-9, 9, ctl[j].z) * esc, 0), float2(10 + 3 * meio, 10 - meio) * esc, (10 - meio) * esc);
        v.rgb = lerp(v.rgb, 1, saturate(0.5 - bola) * a * forte);
        if (abs(foco - j) < 0.5) f = max(f, anel(corpo));
    }
    // Em que monitor a dock fica: botoes lado a lado, com o destaque que desliza.
    float2 u = p - ctl[28].xy;
    float ligado = ctl[29].y * a, aponta = ctl[29].x;
    float larga = ctl[28].z, dois = caixa(u - float2(larga * 1.5, 0), float2(larga * 1.5, 17 * esc), 11 * esc);
    [branch] if (dois < 4 * esc && ligado > 0) {
        v.rgb = lerp(v.rgb, tinta, saturate(0.5 - dois) * 0.12 * ligado);
        float qual = floor(u.x / larga);
        float sobre = caixa(u - float2((qual + 0.5) * larga, 0), float2(larga * 0.5 - 2 * esc, 15 * esc), 9 * esc);
        v.rgb = lerp(v.rgb, tinta, saturate(0.5 - sobre) * (abs(aponta - qual) < 0.5 ? 0.10 : 0) * ligado);
        float modo = caixa(u - float2((ctl[28].w + 0.5) * larga, 0), float2(larga * 0.5 - 2 * esc, 15 * esc), 9 * esc);
        v.rgb = lerp(v.rgb, azul, saturate(0.5 - modo) * ligado);
        if (abs(foco - 28) < 0.5) f = max(f, anel(dois));
    }
    // Posicao da dock: quatro telinhas com o risco no lado de cada uma.
    float forteLado = a * ctl[21].y, passo = ctl[20].z;
    float2 s = p - ctl[20].xy;
    float pista = caixa(s - float2(passo * 2, 0), float2(passo * 2, 17 * esc), 11 * esc);
    [branch] if (pista < 4 * esc) {
        v.rgb = lerp(v.rgb, tinta, saturate(0.5 - pista) * 0.10 * forteLado);
        float escolhida = caixa(s - float2((ctl[20].w + 0.5) * passo, 0), float2(passo * 0.5 - 2 * esc, 15 * esc), 9 * esc);
        v.rgb = lerp(v.rgb, azul, saturate(0.5 - escolhida) * forteLado);
        float casa = clamp(floor(s.x / passo), 0, 3);
        float2 t = s - float2((casa + 0.5) * passo, 0);
        float quenteLado = abs(ctl[21].x - casa) < 0.5 ? 1 : 0;
        float tela = caixa(t, float2(12, 8) * esc, 2.5 * esc);
        float2 onde = casa < 0.5 ? float2(0, 4.6) : casa < 1.5 ? float2(0, -4.6) : casa < 2.5 ? float2(-8.4, 0) : float2(8.4, 0);
        float2 risco = casa < 1.5 ? float2(6, 1.2) : float2(1.2, 4.2);
        float traco = max(saturate(1 - abs(tela + 0.6 * esc) / esc), saturate(0.5 - caixa(t - onde * esc, risco * esc, 1.2 * esc)));
        v.rgb = lerp(v.rgb, lerp(tinta, 1, saturate(0.5 - escolhida)), traco * (0.78 + 0.22 * quenteLado) * forteLado);
        if (abs(foco - 20) < 0.5) f = max(f, anel(pista));
    }
    [unroll] for (int b = 10; b < 12; b++) {
        float2 q = p - ctl[b].xy;
        float corpo = caixa(q, float2(ctl[b].z, 17 * esc), 17 * esc);
        v.rgb = lerp(v.rgb, tinta, saturate(0.5 - corpo) * (0.12 + 0.16 * ctl[b].w) * a);
        v.rgb = lerp(v.rgb, tinta, saturate(1 - abs(corpo + 0.5)) * 0.22 * a);
        if (abs(foco - b) < 0.5) f = max(f, anel(corpo));
    }
    // Roda de cores: angulo = cor, distancia do meio = viveza.
    float2 w = p - ctl[13].xy;
    float raioRoda = ctl[13].z, dist = length(w);
    float3 roda = lerp(1, matiz(atan2(w.y, w.x) / 6.2831853), saturate(dist / raioRoda));
    v.rgb = lerp(v.rgb, roda, saturate(0.5 - (dist - raioRoda)) * a);
    v.rgb = lerp(v.rgb, 1, saturate(1.2 * esc - abs(dist - raioRoda)) * (0.35 + 0.4 * ctl[13].w) * a);
    if (abs(foco - 13) < 0.5) f = max(f, anel(dist - raioRoda));
    float bolinha = length(p - ctl[15].xy) - 9 * esc;
    v.rgb = lerp(v.rgb, 0, exp(-max(bolinha, 0) / (3 * esc)) * 0.35 * a * saturate(0.5 - (dist - raioRoda - 14 * esc)));
    v.rgb = lerp(v.rgb, 1, saturate(0.5 - bolinha) * a);
    v.rgb = lerp(v.rgb, corEscolhida(), saturate(0.5 - (bolinha + 3 * esc)) * a);
    peraDeVidro(p, v.rgb, a);

    float2 x = p - ctl[12].xy;
    float bolha = length(x) - 14 * esc;
    v.rgb = lerp(v.rgb, tinta, saturate(0.5 - bolha) * (0.10 + 0.22 * ctl[12].z) * a);
    float2 giro = abs(float2(x.x + x.y, x.x - x.y)) * 0.7071;
    float xis = min(max(giro.x - 6 * esc, giro.y), max(giro.y - 6 * esc, giro.x)) - 0.8 * esc;
    v.rgb = lerp(v.rgb, tinta, saturate(0.5 - xis) * 0.9 * a);
    if (abs(foco - 12) < 0.5) f = max(f, anel(bolha));

    v.rgb = lerp(v.rgb, tinta, mascara.Load(int3(p, 0)).r * 0.96 * a);
    v.rgb = lerp(v.rgb, azul, f * a);
    return v;
}

// Vidro atras dos paineis do Windows. vol.y = quanto ja apareceu.
float4 ps_soltos(float4 pos : SV_Position) : SV_Target {
    float d;
    return vidro(pos.xy, d) * vol.y;
}

// Cola uma janela no fundo do vidro, pixel a pixel. texOrg = canto dela no destino.
// Pedaco da area de trabalho que veio reduzida. Aqui `esc` e o passo e `tam` o fim da parte que vale.
float4 ps_ampliar(float4 pos : SV_Position) : SV_Target {
    return float4(fundo.SampleLevel(liso, clamp(pos.xy * esc + texOrg, 0.5, tam - 0.5) / texTam, 0).rgb, 1);
}
float4 ps_colar(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy - texOrg;
    if (any(p < 0) || any(p >= tam)) discard;
    return fundo.SampleLevel(liso, p / tam, 0);
}

Texture2DArray icones : register(t3);
// Peca da dock por cima do vidro. forma = canto e tamanho; vol = tipo, fatia, alfa, apertado.
float4 ps_peca(float4 pos : SV_Position) : SV_Target {
    float2 q = pos.xy - forma.xy;
    float3 cor = lerp(float3(1, 1, 1), float3(0.08, 0.09, 0.11), claro);
    if (vol.x < 0.5) {
        float2 cobre = saturate(min(q, forma.zw - q) + 0.5);
        float lado, alto, fatias;
        icones.GetDimensions(lado, alto, fatias);
        float2 u = saturate(q / forma.zw);
        float fatia = vol.y;
        if (texTam.y > 0.5) { // placa comprida: metade em cada fatia, ao comprido
            float2 eixo = forma.z > forma.w ? float2(1, 0) : float2(0, 1);
            float t = dot(u, eixo) * 2;
            if (t >= 1) fatia = texTam.x;
            u = lerp(u, clamp(t - (t >= 1), 0.5 / lado, 1 - 0.5 / lado), eixo);
        }
        float4 c = icones.SampleLevel(liso, float3(u, fatia), max(log2(lado / max(min(forma.z, forma.w), 1)) - 0.4, 0));
        c.rgb *= 1 - 0.38 * vol.w;
        return c * cobre.x * cobre.y * vol.z;
    }
    float a;
    if (vol.x < 1.5) a = saturate(0.5 - (length(q - forma.zw * 0.5) - forma.z * 0.5)) * 0.92;
    else if (vol.x < 2.5) a = all(q >= 0) && all(q < forma.zw) ? mascara.Load(int3(q, 0)).r * 0.96 : 0;
    else if (vol.x < 3.5) a = saturate(0.5 - caixa(q - forma.zw * 0.5, forma.zw * 0.5, min(forma.z, forma.w) * 0.5)) * 0.30;
    else if (vol.x > 4.5) a = saturate(0.5 - caixa(q - forma.zw * 0.5, forma.zw * 0.5, vol.y)) * 0.17;
    else { // balao do nome: ao contrario do texto, com um fio claro na beirada
        float d = caixa(q - forma.zw * 0.5, forma.zw * 0.5, forma.w * 0.5);
        float fio = saturate(1 - abs(d + 0.8 * esc) / esc) * 0.22;
        float3 f = lerp(float3(0.10, 0.11, 0.13), float3(0.97, 0.97, 0.98), claro) + fio * (1 - claro);
        a = saturate(0.5 - d) * 0.84 * vol.z;
        return float4(f * a, a);
    }
    a *= vol.z;
    return float4(cor * a, a);
}
