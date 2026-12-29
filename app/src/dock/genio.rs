//! Efeito genio: a janela minimizada escorre para dentro do icone dela na dock, e volta de la. Opcional, desligado de fabrica.
//!
//! O Windows mostra a imagem viva da janela em fatias, e cada fatia vira um trapezio. Nada e capturado nem copiado: a placa
//! ja tem a imagem. A animacao normal do Windows so e desligada na janela que vai usar o efeito, e so enquanto precisa.
//! Qualquer duvida (jogo, janela de administrador, icone que nao se acha) = fica a animacao de sempre.
use super::lado::Lado;
use crate::{gpu::Gpu, janela};
use std::{
    cell::Cell,
    collections::HashMap,
    ffi::c_void,
    sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::Common::D2D_RECT_F, Direct3D11::*, DirectComposition::*, Dwm::*, Dxgi::Common::*, Gdi::*},
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Matrix4x4};

/// Cada fatia atrasa um pouco a primeira imagem: com 120 a janela sumia por 80 ms antes de o efeito comecar.
const FATIAS: usize = 24;
const IDA: f32 = 0.38;
const VOLTA: f32 = 0.34;
/// Tempo para a janela se redesenhar embaixo antes de o efeito sair da frente.
const DEMORA: f32 = 0.13;
/// E quanto o efeito leva para sair: o vidro de verdade nao e da cor exata do fundo das fatias.
const SAI: f32 = 0.10;
/// Quanto esperar pela janela depois do pedido, ou do clique no botao dela.
const PACIENCIA: Duration = Duration::from_millis(900);
/// Quanto a imagem parada cobre a janela depois do clique: se ela nao sumiu ate ai, volta a aparecer a de verdade.
const COBRE: Duration = Duration::from_millis(400);
/// Canto da janela onde os programas poem os botoes, em pontos.
const BOTOES: (f32, f32) = (280.0, 48.0);
/// Largura de cada botao.
const BOTAO: f32 = 46.0;

type M = [[f32; 4]; 4];
/// Funcao da DWM que da a miniatura como uma peca de composicao. Sem nome publico: se um dia sumir, o efeito nao liga.
type Criar = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
const ORDINAL: usize = 147;

static LIGADO: AtomicBool = AtomicBool::new(false);
/// Cliques na dock: a janela, e se e para mostrar.
static PEDIDOS: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());

/// A dock quer minimizar ou mostrar esta janela. `false` = o efeito esta desligado, e quem chamou faz sozinho.
pub fn pedir(h: isize, mostrar: bool) -> bool {
    let Ok(mut p) = PEDIDOS.lock() else { return false };
    // Com a lista presa: assim o fim do efeito nunca deixa um pedido para tras.
    if LIGADO.load(Relaxed) {
        p.push((h, mostrar));
    }
    LIGADO.load(Relaxed)
}
/// Sem efeito nenhum.
pub fn direto(h: isize, mostrar: bool) {
    unsafe {
        let h = HWND(h as _);
        if !mostrar {
            let _ = ShowWindowAsync(h, SW_MINIMIZE);
            return;
        }
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

fn suave(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
fn entre(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn vezes(a: &M, b: &M) -> M {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}
/// x e y novos a partir dos antigos: [xx, yx, dx, xy, yy, dy].
fn plana([xx, yx, dx, xy, yy, dy]: [f32; 6]) -> M {
    [[xx, xy, 0.0, 0.0], [yx, yy, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [dx, dy, 0.0, 1.0]]
}
/// A conta e feita como se a dock estivesse embaixo. Ponto da tela visto assim:
fn deitar(l: Lado, (x, y): (f32, f32)) -> (f32, f32) {
    match l {
        Lado::Baixo => (x, y),
        Lado::Cima => (x, -y),
        Lado::Esquerda => (y, -x),
        Lado::Direita => (y, x),
    }
}
/// Ponto de dentro da janela visto assim. `w` e `h` sao os dela.
fn virar(l: Lado, w: f32, h: f32) -> M {
    plana(match l {
        Lado::Baixo => [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        Lado::Cima => [1.0, 0.0, 0.0, 0.0, -1.0, h],
        Lado::Esquerda => [0.0, 1.0, 0.0, -1.0, 0.0, w],
        Lado::Direita => [0.0, 1.0, 0.0, 1.0, 0.0, 0.0],
    })
}
/// O contrario de `deitar`.
fn levantar(l: Lado) -> M {
    plana(match l {
        Lado::Baixo => [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        Lado::Cima => [1.0, 0.0, 0.0, 0.0, -1.0, 0.0],
        Lado::Esquerda => [0.0, -1.0, 0.0, 1.0, 0.0, 0.0],
        Lado::Direita => [0.0, 1.0, 0.0, 1.0, 0.0, 0.0],
    })
}

/// Tudo deitado: a janela (esquerda, topo, direita, base) e o icone (meio, altura, largura).
#[derive(Clone, Copy)]
struct Forma {
    j: [f32; 4],
    alvo: (f32, f32, f32),
}
impl Forma {
    /// Primeiro a janela afunila ate o icone, depois escorre por dentro do funil.
    fn alturas(&self, t: f32) -> (f32, f32) {
        let ([_, y0, _, y1], (_, cy, _)) = (self.j, self.alvo);
        let desce = ((t - 0.18) / 0.82).clamp(0.0, 1.0);
        (entre(y0, cy, desce.powf(1.9)), entre(y1, cy, suave(t / 0.5)))
    }
    fn lados(&self, t: f32, y: f32) -> (f32, f32) {
        let ([l, y0, r, _], (cx, cy, largo)) = (self.j, self.alvo);
        let k = suave((y - y0) / (cy - y0).max(1.0)) * suave(t / 0.45);
        (entre(l, cx - largo / 2.0, k), entre(r, cx + largo / 2.0, k))
    }
    /// Onde a fatia de `v0` a `v1` (partes da janela) vai parar no momento `t`: um trapezio, em perspectiva para as linhas
    /// de dentro dele nao quebrarem no encontro com a fatia vizinha.
    fn fatia(&self, t: f32, v0: f32, v1: f32) -> M {
        let (fw, fh) = (self.j[2] - self.j[0], self.j[3] - self.j[1]);
        let (topo, base) = self.alturas(t);
        let (ya, yb) = (entre(topo, base, v0), entre(topo, base, v1));
        let ((a0, b0), (a1, b1)) = (self.lados(t, ya), self.lados(t, yb));
        let (w0, k) = (b0 - a0, (b0 - a0) / (b1 - a1).max(0.01));
        let (s0, h) = (v0 * fh, (v1 - v0) * fh);
        let (x, y, z) = ((a1 * k - a0) / h, (yb * k - ya) / h, (k - 1.0) / h);
        [[w0 / fw, 0.0, 0.0, 0.0], [x, y, 0.0, z], [0.0, 0.0, 1.0, 0.0], [a0 - x * s0, ya - y * s0, 0.0, 1.0 - z * s0]]
    }
}

/// O icone de uma janela na dock do monitor dela.
#[derive(Clone, Copy)]
pub struct Destino {
    pub lado: Lado,
    /// O vidro da dock: o efeito passa por baixo dele.
    pub vidro: HWND,
    pub monitor: RECT,
    pub centro: (f32, f32),
    pub largura: f32,
}

/// Uma janela pronta para o efeito.
struct Cena {
    h: isize,
    vidro: HWND,
    forma: Forma,
    antes: M,
    depois: M,
    tiras: Vec<IDCompositionVisual3>,
    minis: Vec<isize>,
}
impl Drop for Cena {
    fn drop(&mut self) {
        for m in &self.minis {
            let _ = unsafe { DwmUnregisterThumbnail(*m) };
        }
    }
}
struct Voo {
    h: isize,
    volta: bool,
    comeco: Instant,
    /// Na ida: a janela de verdade ja saiu da tela. Na volta: ja foi chamada, e quando.
    foi: Option<Instant>,
}
/// O ponteiro esta nos botoes desta janela.
struct Armada {
    h: isize,
    j: RECT,
    /// Em cima do minimizar mesmo, e nao so perto dele.
    certo: bool,
    /// Apertou o botao: a cena esta montada e, se for certo, cobre a janela, igual a ela.
    coberta: Option<Instant>,
    /// Programa em tela cheia, com a tecla do Windows apertada.
    cheia: bool,
}

pub struct Genio {
    voo: Option<Voo>,
    cena: Option<Cena>,
    armada: Option<Armada>,
    /// Janelas sem a animacao do Windows agora.
    caladas: Vec<isize>,
    /// Onde cada janela estava na ultima vez que foi vista. Depois de minimizada o Windows nao conta mais.
    lugares: HashMap<isize, RECT>,
    olhou: Option<(POINT, Instant)>,
    criar: Criar,
    ruim: Cell<bool>,
    cor: (u32, IDCompositionSurface),
    raiz: IDCompositionVisual2,
    _alvo: IDCompositionTarget,
    dev: IDCompositionDesktopDevice,
    d3: ID3D11Device,
    ctx: ID3D11DeviceContext,
    over: HWND,
}

fn moldura(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as _, size_of::<RECT>() as u32) }.ok()?;
    (r.right - r.left > 40 && r.bottom - r.top > 40).then_some(r)
}
/// Para onde uma janela minimizada volta, quando ela nunca foi vista na tela.
fn guardado(h: HWND) -> Option<RECT> {
    unsafe {
        let mut l = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(h, &mut l).ok()?;
        // Estas medidas contam a partir da area livre do monitor principal, e nao da tela.
        let principal = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let (tela, livre) = (janela::monitor(principal), janela::util(principal));
        let (dx, dy) = (livre.left - tela.left, livre.top - tela.top);
        let n = l.rcNormalPosition;
        let r = RECT { left: n.left + dx, top: n.top + dy, right: n.right + dx, bottom: n.bottom + dy };
        if l.flags.contains(WPF_RESTORETOMAXIMIZED) {
            return Some(janela::util(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST)));
        }
        // Em volta da janela ha uma moldura invisivel, menos em cima.
        let b = if GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 { (7.0 * janela::escala(h)).round() as i32 } else { 0 };
        let r = RECT { left: r.left + b, right: r.right - b, bottom: r.bottom - b, ..r };
        (r.right - r.left > 40 && r.bottom - r.top > 40).then_some(r)
    }
}
fn cobre(r: &RECT, m: &RECT) -> bool {
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}
/// Em tela cheia so navegador, programa da loja e tocador de video. O resto pode ser jogo, e em jogo ninguem mexe.
fn de_video(classe: &str) -> bool {
    ["Chrome_WidgetWin_1", "MozillaWindowClass", "ApplicationFrameWindow", "mpv", "MediaPlayerClassicW", "PotPlayer64", "WMPlayerApp"].contains(&classe)
        || classe.starts_with("Qt") && classe.ends_with("QWindowIcon")
}
fn classe(h: HWND) -> String {
    let mut c = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut c) } as usize;
    String::from_utf16_lossy(&c[..n])
}
/// Titulo desenhado pelo proprio Windows: o ponto esta no minimizar? Perguntar a janela nao serve, ela responde com o
/// tamanho dos botoes antigos. `None` = o programa desenha os botoes dele.
fn no_titulo_do_windows(h: HWND, p: POINT) -> Option<bool> {
    unsafe {
        let (mut q, mut c, mut j, mut b) = (p, RECT::default(), RECT::default(), RECT::default());
        if !ScreenToClient(h, &mut q).as_bool() || GetClientRect(h, &mut c).is_err() || GetWindowRect(h, &mut j).is_err() {
            return None;
        }
        // Dentro da parte do programa: o titulo e dele.
        if q.x >= 0 && q.y >= 0 && q.x < c.right && q.y < c.bottom {
            return None;
        }
        DwmGetWindowAttribute(h, DWMWA_CAPTION_BUTTON_BOUNDS, &mut b as *mut RECT as _, size_of::<RECT>() as u32).ok()?;
        let largo = b.right - b.left;
        if largo <= 0 {
            return None;
        }
        // Os tres tem a mesma largura, e o minimizar e o primeiro.
        let (x, y) = (p.x - j.left - b.left, p.y - j.top);
        Some(GetWindowLongW(h, GWL_STYLE) as u32 & WS_MINIMIZEBOX.0 != 0 && x >= 0 && x < largo / 3 && y >= b.top && y < b.bottom)
    }
}
fn animar(h: isize, sim: bool) -> bool {
    let nao = BOOL::from(!sim);
    unsafe { DwmSetWindowAttribute(HWND(h as _), DWMWA_TRANSITIONS_FORCEDISABLED, &nao as *const BOOL as _, 4) }.is_ok()
}

impl Genio {
    pub fn novo(gpu: &Gpu) -> Result<Self> {
        unsafe {
            let criar = GetProcAddress(LoadLibraryW(w!("dwmapi.dll"))?, PCSTR(ORDINAL as *const u8)).ok_or_else(Error::from_thread)?;
            let criar = std::mem::transmute::<unsafe extern "system" fn() -> isize, Criar>(criar);
            // Um so para o efeito: ele confirma cada quadro sem mexer no do resto do vidro.
            let dev: IDCompositionDesktopDevice = DCompositionCreateDevice3(&gpu.dxgi)?;
            let raiz = dev.CreateVisual()?;
            let cor = dev.CreateSurface(8, 8, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
            let over = janela::vidro(RECT { left: 0, top: 0, right: 8, bottom: 8 })?;
            let alvo = dev.CreateTargetForHwnd(over, true).and_then(|a| a.SetRoot(&raiz).map(|_| a)).inspect_err(|_| {
                let _ = DestroyWindow(over);
            })?;
            LIGADO.store(true, Relaxed);
            Ok(Self {
                voo: None, cena: None, armada: None, caladas: Vec::new(), lugares: HashMap::new(), olhou: None,
                ruim: Cell::new(false), criar, cor: (0, cor), raiz, _alvo: alvo, dev, d3: gpu.dev.clone(), ctx: gpu.ctx.clone(), over,
            })
        }
    }

    /// Janelas na tela agora.
    pub fn ver(&mut self, abertas: &[(isize, RECT)]) {
        for (h, r) in abertas {
            if self.voo.as_ref().is_none_or(|v| v.h != *h) {
                self.lugares.insert(*h, *r);
            }
        }
        if self.lugares.len() > abertas.len() + 64 {
            self.lugares.retain(|h, _| unsafe { IsWindow(Some(HWND(*h as _))) }.as_bool());
        }
    }
    /// O ponteiro esta perto de um clique que nos interessa: vale olhar mais vezes.
    pub fn atenta(&self) -> bool {
        self.armada.is_some()
    }
    /// Deixou de aparecer: quem o criou faz outro, com ele parado.
    pub fn estragado(&self) -> bool {
        self.ruim.get() && self.voo.is_none()
    }

    /// Uma vez por volta do laco. `onde` acha o icone da janela na dock do monitor em que o retangulo esta. Devolve se ha movimento.
    pub fn cuidar(&mut self, onde: impl Fn(isize, &RECT) -> Option<Destino>, p: POINT, apertado: bool, escuras: bool, agora: Instant) -> bool {
        let pedidos = PEDIDOS.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
        for (h, mostrar) in pedidos {
            self.atender(h, mostrar, &onde, escuras);
        }
        // So quem estava com a animacao do Windows desligada antes: nas outras ela ja comecou.
        // Olhar direto e mais rapido que o aviso do Windows, que chega depois de a janela da frente ja ter mudado.
        if let Some(a) = self.armada.take_if(|a| unsafe { IsIconic(HWND(a.h as _)) }.as_bool()) {
            let h = a.h;
            let pronta = self.cena.as_ref().is_some_and(|c| c.h == h);
            if pronta || onde(h, &a.j).is_some_and(|d| self.montar(h, a.j, &d, escuras).is_ok()) {
                self.lugares.insert(h, a.j);
                self.partir(h, false, a.coberta.is_none() || !(a.certo || a.cheia));
            } else {
                self.soltar(h);
            }
        }
        if self.voo.is_some() {
            self.andar();
        } else {
            self.armar(&onde, p, apertado, escuras, agora);
        }
        self.voo.is_some()
    }

    fn atender(&mut self, h: isize, mostrar: bool, onde: &impl Fn(isize, &RECT) -> Option<Destino>, escuras: bool) {
        if let Some(v) = self.voo.as_mut().filter(|v| v.h == h) {
            // Mudou de ideia no meio do caminho: volta de onde esta.
            if mostrar && !v.volta && v.foi.is_some() {
                let t = (v.comeco.elapsed().as_secs_f32() / IDA).min(1.0);
                *v = Voo { h, volta: true, comeco: Instant::now() - Duration::from_secs_f32(VOLTA * (1.0 - t)), foi: None };
                return;
            }
            if !mostrar && v.volta && v.foi.is_none() {
                let t = 1.0 - (v.comeco.elapsed().as_secs_f32() / VOLTA).min(1.0);
                let agora = Instant::now();
                *v = Voo { h, volta: false, comeco: agora - Duration::from_secs_f32(IDA * t), foi: Some(agora) };
                return;
            }
            // Ja chegou na tela, so falta o efeito sair da frente: segue para o pedido novo.
            if mostrar || !v.volta {
                return;
            }
        }
        self.terminar();
        self.desarmar();
        let j = if mostrar { self.lugares.get(&h).copied().or_else(|| guardado(HWND(h as _))) } else { moldura(HWND(h as _)) };
        let j = j.filter(|_| !mostrar || unsafe { IsIconic(HWND(h as _)) }.as_bool());
        let destino = j.and_then(|j| Some((j, onde(h, &j).filter(|d| !cobre(&j, &d.monitor) || de_video(&classe(HWND(h as _))))?)));
        let pronta = destino.is_some_and(|(j, d)| self.calar(h) && self.montar(h, j, &d, escuras).is_ok());
        let Some((j, _)) = destino.filter(|_| pronta) else {
            self.soltar(h);
            direto(h, mostrar);
            return;
        };
        self.lugares.insert(h, j);
        self.partir(h, mostrar, true);
        if !mostrar {
            direto(h, false);
        }
    }

    /// A cena ja existe: aparece parada, e so depois de estar na tela o tempo comeca a contar.
    fn partir(&mut self, h: isize, volta: bool, esperar: bool) {
        self.desenhar(if volta { 1.0 } else { 0.0 }, 1.0);
        if esperar {
            for _ in 0..2 {
                let _ = unsafe { DwmFlush() };
            }
        }
        self.conferir();
        self.voo = Some(Voo { h, volta, comeco: Instant::now(), foi: None });
    }

    fn andar(&mut self) {
        self.erguer();
        let Some(v) = &mut self.voo else { return };
        let (h, volta) = (v.h, v.volta);
        let janela = HWND(h as _);
        if !unsafe { IsWindow(Some(janela)) }.as_bool() {
            self.voo = None;
            self.limpar();
            self.soltar(h);
            return;
        }
        if !volta {
            if v.foi.is_none() {
                if unsafe { IsIconic(janela) }.as_bool() {
                    (v.foi, v.comeco) = (Some(Instant::now()), Instant::now());
                } else if v.comeco.elapsed() > PACIENCIA {
                    // Ela se recusou a minimizar.
                    self.voo = None;
                    self.limpar();
                    self.soltar(h);
                }
                return;
            }
            let t = v.comeco.elapsed().as_secs_f32() / IDA;
            if t < 1.0 {
                self.desenhar(t, 1.0);
            } else {
                self.voo = None;
                self.limpar();
                self.soltar(h);
            }
            return;
        }
        let t = v.comeco.elapsed().as_secs_f32() / VOLTA;
        if t < 1.0 {
            self.desenhar(1.0 - t, 1.0);
        } else if let Some(q) = v.foi {
            let t = (q.elapsed().as_secs_f32() - DEMORA) / SAI;
            if t < 1.0 {
                if t > 0.0 {
                    self.desenhar(0.0, 1.0 - t);
                }
            } else {
                self.voo = None;
                self.limpar();
                self.soltar(h);
            }
        } else {
            v.foi = Some(Instant::now());
            self.desenhar(0.0, 1.0);
            self.congelar();
            direto(h, true);
        }
    }

    /// Ao minimizar, o Windows chama a janela seguinte. Se ela for "sempre por cima", entra na frente do efeito no meio do voo.
    fn erguer(&self) {
        let Some(c) = &self.cena else { return };
        let fica = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe {
            let _ = SetWindowPos(c.vidro, Some(HWND_TOPMOST), 0, 0, 0, 0, fica);
            let _ = SetWindowPos(self.over, Some(c.vidro), 0, 0, 0, 0, fica);
        }
    }

    /// A janela que volta aparece minuscula, e depois vazia, ate se redesenhar: o efeito fica com a ultima imagem boa dela.
    fn congelar(&self) {
        let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: 0x100000, ..Default::default() };
        for m in self.cena.iter().flat_map(|c| &c.minis) {
            let _ = unsafe { DwmUpdateThumbnailProperties(*m, &p) };
        }
        self.confirmar();
    }
    /// Para o que estiver no ar. Uma janela que estava voltando volta de qualquer jeito.
    fn terminar(&mut self) {
        if let Some(v) = self.voo.take() {
            if v.volta && v.foi.is_none() {
                direto(v.h, true);
            }
            self.limpar();
            self.soltar(v.h);
        }
    }
    fn desarmar(&mut self) {
        if let Some(a) = self.armada.take() {
            self.limpar();
            self.soltar(a.h);
        }
    }

    /// Descobre antes do clique que a janela vai ser minimizada: na hora ja e tarde para desligar a animacao do Windows.
    fn armar(&mut self, onde: &impl Fn(isize, &RECT) -> Option<Destino>, p: POINT, apertado: bool, escuras: bool, agora: Instant) {
        if let Some(a) = &mut self.armada {
            // Em tela cheia o pedido vem do teclado: Windows com seta para baixo, D ou M.
            let pediu = if a.cheia { [VK_DOWN, VK_D, VK_M].iter().any(|t| unsafe { GetAsyncKeyState(t.0 as i32) } < 0) } else { apertado };
            if pediu && a.coberta.is_none() {
                a.coberta = Some(agora);
                let (h, j, certo) = (a.h, a.j, a.certo || a.cheia);
                // Montar so aqui, e nao quando o ponteiro passa: a caminho do maximizar isso fazia a animacao dele engasgar.
                let pronta = self.cena.as_ref().is_some_and(|c| c.h == h) || onde(h, &j).is_some_and(|d| self.montar(h, j, &d, escuras).is_ok());
                if pronta {
                    self.desenhar(0.0, if certo { 1.0 } else { 0.0 });
                }
                return;
            }
            match a.coberta {
                Some(_) if pediu => {
                    a.coberta = Some(agora);
                    return;
                }
                // Soltou agora: a janela tem um instante para sumir.
                Some(t) if agora - t < PACIENCIA => {
                    if agora - t > COBRE && self.cena.is_some() {
                        self.desenhar(0.0, 0.0);
                    }
                    return;
                }
                Some(_) => return self.desarmar(),
                None => {}
            }
        }
        if self.olhou.is_some_and(|(q, t)| q == p && agora - t < Duration::from_millis(if self.armada.is_some() { 250 } else { 40 }) || agora - t < Duration::from_millis(6)) {
            return;
        }
        self.olhou = Some((p, agora));
        let achada = self.procurar(onde, p);
        let Some((h, j, d, certo, cheia)) = achada else { return self.desarmar() };
        if self.armada.as_ref().is_some_and(|a| a.h == h && a.j == j && a.certo == certo && a.cheia == cheia) {
            return;
        }
        self.desarmar();
        if self.calar(h) {
            self.armada = Some(Armada { h, j, certo, coberta: None, cheia });
            if cheia && self.montar(h, j, &d, escuras).is_ok() {
                self.desenhar(0.0, 0.0);
            }
        }
    }
    fn procurar(&self, onde: &impl Fn(isize, &RECT) -> Option<Destino>, p: POINT) -> Option<(isize, RECT, Destino, bool, bool)> {
        unsafe {
            if [VK_LWIN, VK_RWIN].iter().any(|t| GetAsyncKeyState(t.0 as i32) < 0) {
                let h = GetForegroundWindow();
                let j = moldura(h)?;
                let d = onde(h.0 as isize, &j)?;
                return (cobre(&j, &d.monitor) && de_video(&classe(h))).then_some((h.0 as isize, j, d, false, true));
            }
            let embaixo = WindowFromPoint(p);
            let h = GetAncestor(embaixo, GA_ROOT);
            // So janelas de programa, que ja foram vistas na tela.
            if !self.lugares.contains_key(&(h.0 as isize)) {
                return None;
            }
            let (j, e) = (moldura(h)?, janela::escala(h));
            if (p.x as f32) < j.right as f32 - BOTOES.0 * e || p.x >= j.right || p.y < j.top || p.y as f32 >= j.top as f32 + BOTOES.1 * e {
                return None;
            }
            // Onde o minimizar fica em quase todo programa. A direita dele estao o maximizar e o fechar.
            let botoes = if GetWindowLongW(h, GWL_STYLE) as u32 & WS_MAXIMIZEBOX.0 != 0 { 2.0 } else { 1.0 };
            let fim = (j.right - p.x) as f32 / e;
            let (depois, perto) = (fim < botoes * BOTAO - 4.0, fim < (botoes + 1.0) * BOTAO + 12.0);
            let ponto = LPARAM((p.y as i16 as u16 as isize) << 16 | p.x as i16 as u16 as isize);
            let perguntar = |h: HWND| {
                let mut r = 0usize;
                (SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), ponto, SMTO_ABORTIFHUNG | SMTO_BLOCK, 10, Some(&mut r)).0 != 0).then_some(r as i32)
            };
            let certo = if let Some(m) = no_titulo_do_windows(h, p) {
                m.then_some(true)?
            } else {
                let mut r = perguntar(embaixo);
                if r == Some(HTTRANSPARENT) && embaixo != h {
                    r = perguntar(h);
                }
                // Quem desenha os proprios botoes nem sempre diz qual e qual, e alguns demoram a responder quando o ponteiro acaba de chegar.
                match r {
                    Some(r) if r == HTMINBUTTON as i32 => true,
                    Some(r) if r == HTMAXBUTTON as i32 || r == HTCLOSE as i32 => return None,
                    // Em cima do maximizar a animacao do Windows tem de continuar ligada.
                    _ if depois => return None,
                    Some(r) if r == HTCLIENT as i32 => false,
                    _ if perto => false,
                    _ => return None,
                }
            };
            let d = onde(h.0 as isize, &j)?;
            (!cobre(&j, &d.monitor) || de_video(&classe(h))).then_some((h.0 as isize, j, d, certo, false))
        }
    }

    fn calar(&mut self, h: isize) -> bool {
        if self.caladas.contains(&h) {
            return true;
        }
        let deu = animar(h, false);
        if deu {
            self.caladas.push(h);
        }
        deu
    }
    fn soltar(&mut self, h: isize) {
        if let Some(i) = self.caladas.iter().position(|x| *x == h) {
            self.caladas.remove(i);
            animar(h, true);
        }
    }

    /// Um defeito aqui nao aparece em lugar nenhum: a janela some sem animacao nenhuma. Guarda para trocar tudo depois do voo.
    fn confirmar(&self) {
        if let Err(e) = unsafe { self.dev.Commit() }
            && !self.ruim.replace(true)
        {
            crate::registrar(&format!("genio: {e}"));
        }
    }
    /// O Windows esta mesmo mostrando a janela do efeito?
    fn conferir(&self) {
        let coberta = janela::camuflada(self.over);
        let visivel = unsafe { IsWindowVisible(self.over) }.as_bool();
        let viva = self.dev.cast::<IDCompositionDevice>().and_then(|d| unsafe { d.CheckDeviceState() }).is_ok_and(|v| v.as_bool());
        if (coberta || !visivel || !viva) && !self.ruim.replace(true) {
            crate::registrar(&format!("genio: invisivel (coberta {coberta}, visivel {visivel}, viva {viva})"));
        }
    }
    fn limpar(&mut self) {
        unsafe {
            let _ = self.raiz.RemoveAllVisuals();
            self.confirmar();
            let _ = ShowWindow(self.over, SW_HIDE);
        }
        self.cena = None;
    }

    /// Atras de cada fatia vai uma cor cheia: a imagem de uma janela de vidro vem sem o fundo dela.
    fn pintar(&mut self, cor: u32) -> Result<()> {
        if self.cor.0 == cor {
            return Ok(());
        }
        unsafe {
            let mut o = POINT::default();
            let t: ID3D11Texture2D = self.cor.1.BeginDraw(None, &mut o)?;
            let (x, y) = (o.x as u32, o.y as u32);
            let px = [cor; 64];
            self.ctx.UpdateSubresource(&t, 0, Some(&D3D11_BOX { left: x, top: y, front: 0, right: x + 8, bottom: y + 8, back: 1 }), px.as_ptr() as _, 32, 0);
            self.cor.1.EndDraw()?;
            self.d3.GetDeviceRemovedReason()?;
        }
        self.cor.0 = cor;
        Ok(())
    }

    fn montar(&mut self, h: isize, j: RECT, d: &Destino, escuras: bool) -> Result<()> {
        self.limpar();
        self.pintar(if !escuras { 0xFFF0F1F3 } else if classe(HWND(h as _)) == "CabinetWClass" { 0xFF2C2E31 } else { 0xFF1E1F22 })?;
        let r = self.fatiar(h, j, d);
        if let Err(e) = &r {
            crate::registrar(&format!("genio: {e}"));
            self.limpar();
        }
        r
    }
    fn fatiar(&mut self, h: isize, j: RECT, d: &Destino) -> Result<()> {
        unsafe {
            let (w, a) = ((j.right - j.left) as f32, (j.bottom - j.top) as f32);
            // Daqui em diante tudo conta a partir do canto do monitor.
            let (ox, oy) = (d.monitor.left as f32, d.monitor.top as f32);
            let ((x0, y0), (x1, y1)) = (deitar(d.lado, (j.left as f32 - ox, j.top as f32 - oy)), deitar(d.lado, (j.right as f32 - ox, j.bottom as f32 - oy)));
            let (cx, cy) = deitar(d.lado, (d.centro.0 - ox, d.centro.1 - oy));
            let forma = Forma { j: [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)], alvo: (cx, cy, d.largura) };
            self.cena = Some(Cena { h, vidro: d.vidro, forma, antes: virar(d.lado, w, a), depois: levantar(d.lado), tiras: Vec::with_capacity(FATIAS), minis: Vec::with_capacity(FATIAS) });
            let c = self.cena.as_mut().unwrap();
            let jan = HWND(h as _);
            let props = DWM_THUMBNAIL_PROPERTIES {
                // O ultimo e o que a propria barra do Windows usa: sem ele a miniatura vem com a moldura invisivel.
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | 0x4000000,
                rcDestination: RECT { left: 0, top: 0, right: w as i32, bottom: a as i32 },
                opacity: 255, fVisible: true.into(), ..Default::default()
            };
            let mi = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let mut lugar = mi;
            let maximizada = GetWindowPlacement(jan, &mut lugar).is_ok()
                && (lugar.showCmd == SW_SHOWMAXIMIZED.0 as u32 || lugar.showCmd == SW_SHOWMINIMIZED.0 as u32 && lugar.flags.contains(WPF_RESTORETOMAXIMIZED));
            let canto = if maximizada || cobre(&j, &d.monitor) { 0.0 } else { 8.0 * janela::escala(jan) };
            for i in 0..FATIAS {
                let (mut v, mut id) = (std::ptr::null_mut(), 0);
                (self.criar)(self.over, jan, 2, &props, self.dev.as_raw(), &mut v, &mut id).ok()?;
                c.minis.push(id);
                if v.is_null() {
                    return Err(E_FAIL.into());
                }
                let mini = IDCompositionVisual2::from_raw(v);
                let (tira, fundo) = (self.dev.CreateVisual()?, self.dev.CreateVisual()?);
                fundo.SetContent(&self.cor.1)?;
                fundo.SetTransform2(&Matrix3x2 { M11: w / 8.0, M12: 0.0, M21: 0.0, M22: a / 8.0, M31: 0.0, M32: 0.0 })?;
                tira.AddVisual(&fundo, false, None)?;
                tira.AddVisual(&mini, true, Some(&fundo.cast::<IDCompositionVisual>()?))?;
                // O pedaco da janela que esta fatia mostra. Meio ponto a mais de cada lado esconde a emenda.
                let (v0, v1) = (i as f32 / FATIAS as f32, (i + 1) as f32 / FATIAS as f32);
                let r = match d.lado {
                    Lado::Baixo => D2D_RECT_F { left: 0.0, top: v0 * a - 0.5, right: w, bottom: v1 * a + 0.5 },
                    Lado::Cima => D2D_RECT_F { left: 0.0, top: a - v1 * a - 0.5, right: w, bottom: a - v0 * a + 0.5 },
                    Lado::Direita => D2D_RECT_F { left: v0 * w - 0.5, top: 0.0, right: v1 * w + 0.5, bottom: a },
                    Lado::Esquerda => D2D_RECT_F { left: w - v1 * w - 0.5, top: 0.0, right: w - v0 * w + 0.5, bottom: a },
                };
                if canto > 0.0 && (i == 0 || i + 1 == FATIAS) {
                    let r = D2D_RECT_F { left: r.left.max(0.0), top: r.top.max(0.0), right: r.right.min(w), bottom: r.bottom.min(a) };
                    let k = self.dev.CreateRectangleClip()?;
                    k.SetLeft2(r.left)?;
                    k.SetTop2(r.top)?;
                    k.SetRight2(r.right)?;
                    k.SetBottom2(r.bottom)?;
                    let q = |sim: bool| if sim { canto } else { 0.0 };
                    let (e, t, di, b) = (r.left == 0.0, r.top == 0.0, r.right == w, r.bottom == a);
                    k.SetTopLeftRadiusX2(q(e && t))?;
                    k.SetTopLeftRadiusY2(q(e && t))?;
                    k.SetTopRightRadiusX2(q(di && t))?;
                    k.SetTopRightRadiusY2(q(di && t))?;
                    k.SetBottomLeftRadiusX2(q(e && b))?;
                    k.SetBottomLeftRadiusY2(q(e && b))?;
                    k.SetBottomRightRadiusX2(q(di && b))?;
                    k.SetBottomRightRadiusY2(q(di && b))?;
                    tira.SetClip(&k)?;
                } else {
                    tira.SetClip2(&r)?;
                }
                self.raiz.AddVisual(&tira, false, None)?;
                c.tiras.push(tira.cast()?);
            }
            let m = &d.monitor;
            // O efeito fica logo atras da dock: com uma janela "sempre por cima" na frente dela, ele voaria escondido.
            let _ = SetWindowPos(d.vidro, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SetWindowPos(self.over, Some(d.vidro), m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_NOACTIVATE | SWP_SHOWWINDOW)
        }
    }

    fn desenhar(&self, t: f32, alfa: f32) {
        let Some(c) = &self.cena else { return };
        // No fim ela ja e do tamanho do icone: some dentro dele.
        let alfa = alfa * ((1.0 - t) / 0.12).clamp(0.0, 1.0);
        for (i, v) in c.tiras.iter().enumerate() {
            let (v0, v1) = (i as f32 / FATIAS as f32, (i + 1) as f32 / FATIAS as f32);
            let m = vezes(&vezes(&c.antes, &c.forma.fatia(t, v0, v1)), &c.depois);
            // As duas sao dezesseis numeros seguidos.
            let m = unsafe { std::mem::transmute::<M, Matrix4x4>(m) };
            unsafe {
                let _ = v.SetTransform2(&m);
                let _ = v.SetOpacity2(alfa);
            }
        }
        self.confirmar();
    }
}

impl Drop for Genio {
    fn drop(&mut self) {
        self.terminar();
        self.desarmar();
        let sobraram = PEDIDOS.lock().map(|mut p| {
            LIGADO.store(false, Relaxed);
            std::mem::take(&mut *p)
        }).unwrap_or_default();
        for (h, mostrar) in sobraram {
            direto(h, mostrar);
        }
        for h in std::mem::take(&mut self.caladas) {
            animar(h, true);
        }
        unsafe {
            let _ = DestroyWindow(self.over);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn por(m: &M, (x, y): (f32, f32)) -> (f32, f32) {
        let q = |j: usize| x * m[0][j] + y * m[1][j] + m[3][j];
        (q(0) / q(3), q(1) / q(3))
    }
    fn perto(a: (f32, f32), b: (f32, f32)) {
        assert!((a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1, "{a:?} {b:?}");
    }
    /// Janela em (300, 200) de 1000 x 600, com o icone de cada lado de uma tela de 2560 x 1440.
    fn caso(l: Lado) -> (Forma, M, M, (f32, f32)) {
        let (j, c) = ([300.0, 200.0, 1300.0, 800.0], match l {
            Lado::Baixo => (1200.0, 1400.0),
            Lado::Cima => (1200.0, 40.0),
            Lado::Esquerda => (40.0, 700.0),
            Lado::Direita => (2520.0, 700.0),
        });
        let (a, b) = (deitar(l, (j[0], j[1])), deitar(l, (j[2], j[3])));
        let k = deitar(l, c);
        (Forma { j: [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)], alvo: (k.0, k.1, 50.0) }, virar(l, 1000.0, 600.0), levantar(l), c)
    }
    #[test]
    fn comeca_na_janela_e_acaba_no_icone_dos_quatro_lados() {
        for l in super::super::lado::LADOS {
            let (f, antes, depois, c) = caso(l);
            for i in 0..FATIAS {
                let (v0, v1) = (i as f32 / FATIAS as f32, (i + 1) as f32 / FATIAS as f32);
                let m = |t: f32| vezes(&vezes(&antes, &f.fatia(t, v0, v1)), &depois);
                // Um ponto que esta dentro desta fatia.
                let v = (v0 + v1) / 2.0;
                let p = match l {
                    Lado::Baixo => (250.0, v * 600.0),
                    Lado::Cima => (250.0, 600.0 - v * 600.0),
                    Lado::Direita => (v * 1000.0, 250.0),
                    Lado::Esquerda => (1000.0 - v * 1000.0, 250.0),
                };
                perto(por(&m(0.0), p), (300.0 + p.0, 200.0 + p.1));
                let q = por(&m(1.0), p);
                assert!((q.0 - c.0).abs() < 26.0 && (q.1 - c.1).abs() < 26.0, "{l:?} {q:?}");
            }
        }
    }
    #[test]
    fn as_fatias_se_encontram_no_caminho_todo() {
        let (f, ..) = caso(Lado::Baixo);
        for t in [0.1, 0.3, 0.5, 0.7, 0.9] {
            for i in 1..FATIAS {
                let v = i as f32 / FATIAS as f32;
                let d = 1.0 / FATIAS as f32;
                for x in [0.0, 400.0, 1000.0] {
                    perto(por(&f.fatia(t, v - d, v), (x, v * 600.0)), por(&f.fatia(t, v, v + d), (x, v * 600.0)));
                }
            }
        }
    }
    #[test]
    fn janela_colada_na_dock_nao_quebra_a_conta() {
        // Tela cheia passa do icone, e uma pode comecar abaixo dele.
        for j in [[0.0, 0.0, 2560.0, 1440.0], [100.0, 1420.0, 900.0, 1500.0]] {
            let f = Forma { j, alvo: (1200.0, 1400.0, 50.0) };
            for t in 0..=20 {
                for i in 0..FATIAS {
                    let m = f.fatia(t as f32 / 20.0, i as f32 / FATIAS as f32, (i + 1) as f32 / FATIAS as f32);
                    assert!(m.iter().flatten().all(|v| v.is_finite()), "{j:?} {t} {i}");
                }
            }
        }
    }
    #[test]
    fn tela_cheia_so_de_video() {
        assert!(de_video("Chrome_WidgetWin_1") && de_video("Qt5152QWindowIcon"));
        assert!(!de_video("UnrealWindow") && !de_video("UnityWndClass") && !de_video("SDL_app"));
    }
}
