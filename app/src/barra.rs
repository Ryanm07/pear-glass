//! Uma janela de vidro logo abaixo de cada barra de tarefas. A barra continua sendo a do Windows.
use crate::{
    ajustes::Ajustes,
    gpu::{Constantes, Desenho, Gpu, Superficie, Textura},
    janela::{self, Texto},
    musica::{self, Acao, Musica, Tocando},
    medidor::Grupos,
    atras::Atras,
    toque::Toque,
    volume::Mola,
};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{DT_END_ELLIPSIS, DT_CENTER, DT_LEFT, MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
        UI::WindowsAndMessaging::*,
    },
    core::*,
};

/// Quanto de papel de parede em volta da barra entra na conta, para a borda ter o que entortar.
const MARGEM: i32 = 64;
/// Ilha de musica, a 100% de escala: largura cheia, a menor que ainda cabe os botoes, e a folga dos vizinhos.
const MUSICA: f32 = 300.0;
const MUSICA_MIN: f32 = 152.0;
const FOLGA: f32 = 24.0;
/// Onde o texto comeca, e quanto sobra a direita dele para os botoes.
const TEXTO: f32 = 50.0;
const BOTOES: f32 = 104.0;
/// Centro de cada botao, contado da ponta direita.
const BOTAO: [f32; 3] = [85.0, 55.0, 25.0];

pub struct Barra {
    pub nativa: HWND,
    pub area: RECT,
    /// Onde ela fica quando esta inteira na tela.
    parada: RECT,
    deslizou: Option<Instant>,
    /// Faixa do papel de parede usada por esta barra, em coordenadas da tela.
    pub faixa: RECT,
    pub fundo: Textura,
    /// O fundo acabou de voltar e ainda nao tem imagem: fica na tela o desenho de antes.
    refeito: bool,
    pub vazio: bool,
    pub oculta: bool,
    pub suja: bool,
    vidro: HWND,
    sup: Superficie,
    pub esc: f32,
    toque: Toque,
    /// Clima, icones, relogio e musica.
    ilhas: [Ilha; 4],
    atras: Atras,
    som: Option<Som>,
}

/// A ilha de musica. So existe na barra principal.
struct Som {
    /// Recebe os cliques, por cima da barra.
    toque: HWND,
    area: RECT,
    vista: u64,
    agora: Option<Tocando>,
    capa: Textura,
    texto: Textura,
    /// Largura que o texto escrito tem.
    larga: f32,
    escrito: bool,
    toca: Mola,
    troca: Mola,
    destaque: [Mola; 3],
    preso: Option<usize>,
    conferida: Option<Instant>,
}

impl Som {
    fn novo(gpu: &Gpu, h: i32, esc: f32) -> Result<Self> {
        let capa = gpu.textura(musica::LADO, musica::LADO)?;
        let texto = gpu.textura_lisa(((MUSICA - TEXTO - BOTOES) * esc).ceil() as u32, h as u32)?;
        Ok(Self {
            toque: janela::toque()?, area: RECT::default(), vista: 0, agora: None, capa, texto, larga: 0.0, escrito: false,
            toca: Mola::default(), troca: Mola::default(), destaque: Default::default(), preso: None, conferida: None,
        })
    }

    /// Botao que esta a `d` pixels (100%) da ponta direita.
    fn botao(d: f32) -> Option<usize> {
        BOTAO.iter().position(|b| (b - d).abs() < 15.0)
    }

    fn receber(&mut self, gpu: &Gpu, m: &Musica) {
        let Some((v, nova)) = m.novidade(self.vista) else { return };
        self.vista = v;
        // Sem musica a ilha some com o que tinha escrito.
        if let Some(n) = &nova {
            let a = self.agora.as_ref();
            if a.is_none_or(|a| a.titulo != n.titulo || a.artista != n.artista) {
                self.escrito = false;
                self.troca = Mola::default();
            }
            if a.is_none_or(|a| a.capa != n.capa) {
                self.pintar_capa(gpu, n);
            }
        }
        self.agora = nova;
    }

    fn pintar_capa(&self, gpu: &Gpu, n: &Tocando) {
        if let Some(px) = &n.capa {
            gpu.enviar(&self.capa, px);
            return;
        }
        // Sem capa, uma nota musical.
        let l = musica::LADO as i32;
        let nota = Texto { texto: '\u{E8D6}'.to_string(), fonte: w!("Segoe Fluent Icons"), altura: l / 2, peso: 400, lado: DT_CENTER, tom: 255,
            caixa: RECT { left: 0, top: 0, right: l, bottom: l } };
        if let Some(mut px) = janela::escrever(l, l, &[nota]) {
            for p in px.chunks_exact_mut(4) {
                for (c, base) in p.iter_mut().zip([96u32, 74, 66, 255]) {
                    *c = (base + (255 - base) * *c as u32 / 255) as u8;
                }
            }
            gpu.enviar(&self.capa, &px);
        }
    }

    fn escrever(&mut self, gpu: &Gpu, largura: f32, e: f32) {
        let Some(t) = &self.agora else { return };
        if self.escrito && (self.larga - largura).abs() < 0.5 {
            return;
        }
        (self.escrito, self.larga) = (true, largura);
        let (w, h) = (self.texto.tam.0 as i32, self.texto.tam.1 as i32);
        let meio = h as f32 / 2.0;
        let linha = |texto: &str, y: f32, altura: f32, peso, tom| Texto {
            texto: texto.into(), fonte: w!("Segoe UI Variable Text"), altura: (altura * e).round() as i32, peso, lado: DT_LEFT | DT_END_ELLIPSIS, tom,
            caixa: RECT { left: 0, right: (largura as i32).min(w), top: (y - 10.0 * e) as i32, bottom: (y + 10.0 * e) as i32 },
        };
        let v = if t.artista.is_empty() {
            vec![linha(&t.titulo, meio, 13.0, 600, 255)]
        } else {
            vec![linha(&t.titulo, meio - 8.0 * e, 13.0, 600, 255), linha(&t.artista, meio + 8.0 * e, 12.0, 400, 200)]
        };
        if let Some(px) = janela::escrever(w, h, &v) {
            gpu.enviar(&self.texto, &px);
        }
    }

    /// Poe a janela de cliques exatamente em cima da ilha, ou tira. Sobrando, ela comeria cliques da barra.
    fn cobrir(&mut self, onde: Option<RECT>, barra: HWND) {
        unsafe {
            let visivel = IsWindowVisible(self.toque).as_bool();
            match onde {
                Some(r) => {
                    // A barra passa para a frente quando e usada; percorrer as janelas a cada quadro custaria caro.
                    let conferir = self.conferida.is_none_or(|t| t.elapsed() > Duration::from_millis(250));
                    if conferir {
                        self.conferida = Some(Instant::now());
                    }
                    if !visivel || r != self.area || (conferir && !janela::acima(self.toque, barra)) {
                        self.area = r;
                        let _ = SetWindowPos(self.toque, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    }
                }
                None if visivel => {
                    self.preso = None;
                    let _ = ShowWindow(self.toque, SW_HIDE);
                }
                None => {}
            }
        }
    }
}

impl Drop for Som {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.toque);
        }
    }
}

/// Esquerda e direita da ilha de musica: encostada no relogio, encolhe antes de bater nos icones. Medidas em pixels.
fn lugar(icones: f32, relogio: f32, e: f32) -> Option<(f32, f32)> {
    let dir = relogio - (10.0 + FOLGA) * e;
    let esq = (dir - MUSICA * e).max(icones + (10.0 + FOLGA) * e);
    (dir - esq >= MUSICA_MIN * e).then_some((esq, dir))
}

/// Mesma barra, mesmo tamanho, so um pouco para fora da tela?
fn so_deslizou(r: &RECT, parada: &RECT) -> bool {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let (dx, dy) = ((r.left - parada.left).abs(), (r.top - parada.top).abs());
    (w, h) == (parada.right - parada.left, parada.bottom - parada.top) && dx.min(dy) == 0 && dx.max(dy) <= w.min(h)
}

/// Cada ponta tem a propria mola: a ilha estica como gota quando muda de tamanho.
struct Ilha {
    esq: Mola,
    dir: Mola,
    /// 0 = sumida, 1 = altura cheia.
    alt: Mola,
}

pub fn nativas() -> Vec<HWND> {
    let mut v = Vec::new();
    unsafe {
        for classe in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut h = None;
            while let Ok(x) = FindWindowExW(None, h, classe, None) {
                v.push(x);
                h = Some(x);
            }
        }
    }
    v
}

impl Barra {
    pub fn nova(gpu: &Gpu, nativa: HWND) -> Result<Self> {
        unsafe {
            let mut area = RECT::default();
            GetWindowRect(nativa, &mut area)?;
            let (w, h) = (area.right - area.left, area.bottom - area.top);
            if w < 16 || h < 16 {
                return Err(E_FAIL.into());
            }
            let mon = janela::monitor(MonitorFromWindow(nativa, MONITOR_DEFAULTTONEAREST));
            let esc = janela::escala(nativa);
            let parada = janela::encostar(area, &mon);
            let faixa = RECT {
                left: parada.left.max(mon.left),
                right: parada.right.min(mon.right),
                top: (parada.top - (MARGEM as f32 * esc) as i32).max(mon.top),
                bottom: parada.bottom.min(mon.bottom),
            };
            let fundo = gpu.textura((faixa.right - faixa.left).max(1) as u32, (faixa.bottom - faixa.top).max(1) as u32)?;
            let vidro = janela::vidro(area)?;
            let sup = match gpu.superficie(vidro, w as u32, h as u32) {
                Ok(s) => s,
                Err(e) => {
                    let _ = DestroyWindow(vidro);
                    return Err(e);
                }
            };
            let m = |x: f32| Mola { x, v: 0.0 };
            let meio = w as f32 / 2.0;
            // Comeca como barra inteira; as ilhas se separam quando as medidas chegam.
            let ilhas = [(meio, meio, 0.0), (6.0 * esc, w as f32 - 6.0 * esc, 1.0), (meio, meio, 0.0), (meio, meio, 0.0)]
                .map(|(e, d, a)| Ilha { esq: m(e), dir: m(d), alt: m(a) });
            let som = if FindWindowW(w!("Shell_TrayWnd"), None).ok() == Some(nativa) { Som::novo(gpu, h, esc).ok() } else { None };
            Ok(Self {
                nativa, area, parada, deslizou: None, faixa, som, fundo, refeito: false, vazio: true, oculta: true, suja: true, vidro, sup,
                esc, ilhas, atras: Atras::default(),
                toque: Toque::default(),
            })
        }
    }

    /// A barra que se esconde sozinha desliza para fora da tela: o vidro vai junto. Devolve se ainda esta andando.
    pub fn deslizar(&mut self, agora: Instant) -> bool {
        let mut r = RECT::default();
        if unsafe { GetWindowRect(self.nativa, &mut r) }.is_ok() && r != self.area && so_deslizou(&r, &self.parada) {
            self.area = r;
            self.suja = true;
            self.deslizou = Some(agora);
            unsafe {
                let _ = SetWindowPos(self.vidro, None, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        self.deslizou.is_some_and(|t| agora - t < Duration::from_millis(150))
    }

    /// Confere posicao, camada e tela cheia. `false` pede para refazer as barras.
    pub fn conferir(&mut self) -> bool {
        unsafe {
            let mut r = RECT::default();
            // Com a dock no lugar dela, a posicao nao importa: refazer por isso prenderia memoria da placa.
            let trocada = janela::camuflada(self.nativa);
            // Vidro que sumiu por qualquer motivo tambem e refeito.
            if GetWindowRect(self.nativa, &mut r).is_err() || r != self.area && !trocada || !IsWindow(Some(self.vidro)).as_bool() {
                return false;
            }
            let esconder = trocada || !IsWindowVisible(self.nativa).as_bool() || janela::tela_cheia_em(self.nativa);
            if esconder != self.oculta {
                self.oculta = esconder;
                // Escondida ela nao recebe o papel de parede: na volta pega a imagem de agora.
                (self.suja, self.vazio) = (true, true);
                let _ = ShowWindow(self.vidro, if esconder { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            if !esconder && GetWindow(self.nativa, GW_HWNDNEXT).ok() != Some(self.vidro) {
                let _ = SetWindowPos(self.vidro, Some(self.nativa), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            true
        }
    }

    /// Acompanha as janelas que passam atras da barra. `None` = desligado.
    pub fn acompanhar(&mut self, gpu: &Gpu, abertas: Option<&[(isize, RECT)]>, movendo: bool, avisar: HWND, msg: u32, dt: f32) {
        // Com a dock no lugar dela a barra fica escondida o tempo todo: o fundo seria memoria parada.
        let largado = self.fundo.tam == (1, 1);
        if self.oculta != largado && (largado || janela::camuflada(self.nativa)) {
            let (w, h) = if largado { (self.faixa.right - self.faixa.left, self.faixa.bottom - self.faixa.top) } else { (1, 1) };
            if let Ok(t) = gpu.textura(w.max(1) as u32, h.max(1) as u32) {
                (self.fundo, self.refeito, self.vazio) = (t, largado, true);
                gpu.liberar();
            }
        }
        let abertas = abertas.filter(|_| !self.oculta);
        self.suja |= self.atras.seguir(gpu, &self.area, abertas, movendo, avisar, msg, dt);
    }

    pub fn papel_novo(&mut self) {
        (self.suja, self.vazio, self.refeito) = (true, false, false);
        self.atras.papel_novo();
    }

    pub fn receber_janelas(&mut self) {
        self.suja |= self.atras.conferir();
    }

    /// Leva as ilhas para onde estao os icones. Sem medida ou com ilhas desligadas, vira a barra inteira.
    pub fn moldar(&mut self, dt: f32, medidas: Option<Grupos>, separar: bool) -> bool {
        if self.oculta {
            self.som.iter_mut().for_each(|s| s.cobrir(None, self.nativa));
            return false;
        }
        let grupos = medidas.filter(|_| separar);
        let (w, e) = ((self.area.right - self.area.left) as f32, self.esc);
        let (ini, fim) = (6.0 * e, w - 6.0 * e);
        // Barra sem icones medidos nao tem ilha do meio, entao nao separa nada.
        let g = grupos.filter(|g| g[1].is_some());
        let musica = medidas.filter(|_| self.som.as_ref().is_some_and(|s| s.agora.is_some())).and_then(|g| {
            let x = |v: i32| (v - self.area.left) as f32;
            lugar(x(g[1]?.1), g[2].map_or(fim + 10.0 * e, |r| x(r.0)), e)
        });
        let mut vivo = false;
        for (i, ilha) in self.ilhas.iter_mut().enumerate() {
            let alvo = match g {
                _ if i == 3 => musica,
                Some(g) => g[i].map(|(a, b)| {
                    let x = |v: i32| (v - self.area.left) as f32;
                    ((x(a) - 10.0 * e).clamp(ini, fim), (x(b) + 10.0 * e).clamp(ini, fim))
                }),
                None => (i == 1).then_some((ini, fim)),
            };
            // Ilha nascendo ja aparece no lugar certo.
            if let Some((a, b)) = alvo
                && ilha.alt.x < 0.02
            {
                (ilha.esq, ilha.dir) = (Mola { x: (a + b) / 2.0, v: 0.0 }, Mola { x: (a + b) / 2.0, v: 0.0 });
            }
            let (a, b) = alvo.unwrap_or((ilha.esq.x, ilha.dir.x));
            // Em pixels a mola nunca zera de vez: abaixo de um terco de pixel, encosta.
            for (m, z) in [(&mut ilha.esq, a), (&mut ilha.dir, b)] {
                if (m.x - z).abs() < 0.3 && m.v.abs() < 4.0 {
                    vivo |= m.x != z;
                    *m = Mola { x: z, v: 0.0 };
                } else {
                    m.passo(z, 190.0, 21.0, dt);
                    vivo = true;
                }
            }
            vivo |= ilha.alt.passo(alvo.is_some() as u8 as f32, 260.0, 30.0, dt);
        }
        if let Some(s) = &mut self.som {
            let a = self.area;
            s.cobrir(musica.map(|(x0, x1)| RECT { left: a.left + x0 as i32, right: a.left + x1 as i32, ..a }), self.nativa);
        }
        self.suja |= vivo;
        vivo
    }

    /// A gota do volume caiu aqui: a agua ondula a partir deste x da tela.
    pub fn pingar(&mut self, x: i32) {
        if !self.oculta {
            self.toque.pingar((x - self.area.left) as f32, 2.0 * self.esc);
        }
    }

    /// A musica mudou?
    pub fn ouvir(&mut self, gpu: &Gpu, m: &Musica) {
        if let Some(s) = &mut self.som {
            let antes = s.vista;
            s.receber(gpu, m);
            self.suja |= s.vista != antes;
        }
    }

    pub fn tem_musica(&self) -> bool {
        self.som.as_ref().is_some_and(|s| s.agora.is_some())
    }

    /// Botao clicado na ilha de musica: vale se apertou e soltou no mesmo.
    pub fn pedido(&mut self, p: POINT, clicou: bool) -> Option<Acao> {
        let nativa = self.nativa;
        let s = self.som.as_mut()?;
        let largura = (s.area.right - s.area.left) as f32;
        let mut r = None;
        // Com o Iniciar o Windows leva a barra para uma camada onde nada fica por cima, e as vezes a esquece la:
        // nesse caso o clique cai na barra, que ali esta vazia.
        let a = s.area;
        if clicou && p.x >= a.left && p.x < a.right && p.y >= a.top && p.y < a.bottom
            && unsafe { IsWindowVisible(s.toque).as_bool() && GetAncestor(WindowFromPoint(p), GA_ROOT) == nativa }
        {
            r = Som::botao((a.right - p.x) as f32 / self.esc).filter(|&b| s.agora.as_ref().is_some_and(|t| t.pode[b]))
                .map(|b| [Acao::Anterior, Acao::Alternar, Acao::Proxima][b]);
        }
        for (x, apertou) in janela::cliques() {
            let b = Som::botao((largura - x) / self.esc).filter(|&b| s.agora.as_ref().is_some_and(|t| t.pode[b]));
            if apertou {
                s.preso = b;
            } else if s.preso.take() == b && b.is_some() {
                r = b.map(|b| [Acao::Anterior, Acao::Alternar, Acao::Proxima][b]);
            }
        }
        r
    }

    /// Avanca a lente e a onda. Devolve se ainda ha movimento.
    pub fn mover(&mut self, dt: f32, ponteiro: POINT, clicou: bool) -> bool {
        if self.oculta {
            return false;
        }
        let a = &self.area;
        let dentro = ponteiro.x >= a.left && ponteiro.x < a.right && ponteiro.y >= a.top && ponteiro.y < a.bottom;
        let ponto = ((ponteiro.x - a.left) as f32, (ponteiro.y - a.top) as f32);
        let mut vivo = self.toque.passo(dt, dentro, ponto, clicou);
        if let Some(s) = &mut self.som {
            let sobre = Some(ponto.0).filter(|_| dentro).and_then(|x| Som::botao((self.ilhas[3].dir.x - x) / self.esc)).filter(|&b| s.agora.as_ref().is_some_and(|t| t.pode[b]));
            for (i, m) in s.destaque.iter_mut().enumerate() {
                let alvo = if s.preso == Some(i) { 1.8 } else if sobre == Some(i) { 1.0 } else { 0.0 };
                vivo |= m.passo(alvo, 420.0, 38.0, dt);
            }
            if let Some(t) = &s.agora {
                vivo |= s.toca.passo(t.toca as u8 as f32, 420.0, 38.0, dt);
                vivo |= s.troca.passo(1.0, 160.0, 25.0, dt);
            }
        }
        self.suja |= vivo;
        vivo
    }

    pub fn desenhar(&mut self, gpu: &Gpu, claro: bool, aj: &Ajustes) -> Result<()> {
        if !self.suja || self.oculta || self.refeito {
            return Ok(());
        }
        self.suja = false;
        let (w, h) = (self.sup.tam.0 as f32, self.sup.tam.1 as f32);
        let (rato, onda) = self.toque.vetores(34.0 * self.esc);
        let alto = h / 2.0 - 2.0 * self.esc;
        let inteira = self.ilhas[0].alt.x < 0.02 && self.ilhas[2].alt.x < 0.02;
        let ilhas = [0, 1, 2, 3].map(|i| {
            let v = &self.ilhas[i];
            // Com a barra inteira o vidro ja esta la: outra forma por cima so entortaria a lente.
            if i == 3 && inteira {
                return [0.0; 4];
            }
            let m = alto * v.alt.x.clamp(0.0, 1.0);
            [(v.esq.x + v.dir.x) / 2.0, ((v.dir.x - v.esq.x) / 2.0 * v.alt.x.clamp(0.0, 1.0)).max(m), m, 0.0]
        });
        let fundo = self.atras.compor(gpu, &self.fundo, &self.faixa).unwrap_or(&self.fundo);
        let mut ctl = [[0.0; 4]; 32];
        let v = &self.ilhas[3];
        if let Some(s) = &mut self.som
            && v.alt.x > 0.02
        {
            let (e, x0, x1) = (self.esc, v.esq.x, v.dir.x);
            // O conteudo entra quando a ilha ja abriu o bastante para caber.
            let aparece = (((x1 - x0) / e - 110.0) / 40.0).clamp(0.0, 1.0) * v.alt.x.clamp(0.0, 1.0);
            let largura = (x1 - x0) - (TEXTO + BOTOES) * e;
            s.escrever(gpu, largura.max(0.0), e);
            ctl[0] = [x0 + 26.0 * e, h / 2.0, 15.0 * e, aparece];
            for i in 0..3 {
                let pode = s.agora.as_ref().is_none_or(|t| t.pode[i]);
                ctl[1 + i] = [x1 - BOTAO[i] * e, h / 2.0, s.destaque[i].x, pode as u8 as f32];
            }
            ctl[4] = [s.toca.x.clamp(0.0, 1.0), s.troca.x.clamp(0.0, 1.0), 0.0, 0.0];
            // Texto em pixel inteiro, senao borra.
            ctl[5] = [(x0 + TEXTO * e).round(), 0.0, largura.clamp(0.0, s.texto.tam.0 as f32), s.texto.tam.1 as f32];
        }
        let c = Constantes {
            ctl,
            tam: [w, h],
            tex_tam: [self.fundo.tam.0 as f32, self.fundo.tam.1 as f32],
            tex_org: [(self.area.left - self.faixa.left) as f32, (self.area.top - self.faixa.top) as f32],
            esc: self.esc,
            claro: claro as u8 as f32,
            rato,
            onda,
            forma: [w / 2.0, h / 2.0, w / 2.0 - 6.0 * self.esc, h / 2.0 - 2.0 * self.esc],
            ajuste: aj.vetor(0.0),
            ajuste2: aj.vetor2(),
            tinta: aj.tinta(),
            ilhas: ilhas,
            ..Default::default()
        };
        let s = self.som.as_ref();
        gpu.desenhar_com(&self.sup, Desenho::Barra, &c, fundo, s.map(|s| &s.texto), s.map(|s| &s.capa))
    }
}

impl Drop for Barra {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.vidro);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn musica_encosta_no_relogio_e_encolhe_ate_sumir() {
        assert_eq!(lugar(1578.0, 2302.0, 1.0), Some((1968.0, 2268.0)));
        assert_eq!(lugar(2000.0, 2302.0, 1.0), Some((2034.0, 2268.0)));
        assert_eq!(lugar(2100.0, 2302.0, 1.0), None);
        assert_eq!(lugar(3156.0, 4604.0, 2.0), Some((3936.0, 4536.0)));
    }
    #[test]
    fn barra_que_se_esconde_nao_e_barra_nova() {
        let r = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        let mon = r(0, 0, 2560, 1440);
        let parada = r(0, 1392, 2560, 1440);
        let fora = r(0, 1438, 2560, 1486);
        assert_eq!(janela::encostar(fora, &mon), parada);
        assert_eq!(janela::encostar(parada, &mon), parada);
        assert!(so_deslizou(&fora, &parada) && so_deslizou(&parada, &parada));
        assert!(!so_deslizou(&r(-2560, 1392, 0, 1440), &parada)); // foi para outro monitor
        assert!(!so_deslizou(&r(0, 1380, 2560, 1440), &parada)); // mudou de tamanho
    }
    #[test]
    fn botoes_nao_se_misturam() {
        assert_eq!([85.0, 55.0, 25.0, 100.5, 5.0].map(Som::botao), [Some(0), Some(1), Some(2), None, None]);
    }
}
