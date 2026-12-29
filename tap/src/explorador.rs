//! Janelas de pasta em vidro fosco. O desfoque e do proprio Windows, com a nossa cor, e fica por baixo do texto:
//! nao ha outra janela para acompanhar nem memoria de video nossa. Por cima, so um brilho leve no topo.
//! O Explorer refaz a moldura dele a cada troca de foco, entao a janela passa por aqui antes.
//!
//! Combinado com o programa: ele deixa em `Local\LiquidWindows.Pasta` se quer (1 ou 0) , o quanto fosco (0 a 100), a cor e se a luz segue o mouse, e
//! sinaliza `Local\LiquidWindows.Pasta.<processo>`. Se ele fechar ou cair, as janelas voltam ao normal sozinhas.
use crate::{Servicos, retoque, log, painel::{como, metodo, objeto}, pastas::{self, Fila}};
use std::{cell::RefCell, ffi::c_void, mem::ManuallyDrop, panic::{AssertUnwindSafe, catch_unwind}, sync::{atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}}};
use windows::{
    Foundation::TimeSpan,
    System::{DispatcherQueue, DispatcherQueueController},
    UI::{Color, Composition::{Compositor, Desktop::DesktopWindowTarget, SpriteVisual}},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::{ClientToScreen, CreateRectRgn, DeleteObject, ScreenToClient}},
        System::{Memory::*, Threading::*, WinRT::{Composition::ICompositorDesktopInterop, *}},
        UI::{Accessibility::*, Controls::MARGINS, HiDpi::GetDpiForWindow, Shell::*, WindowsAndMessaging::*},
    },
};
use windows_core::*;
use windows_numerics::{Vector2, Vector3};

/// De 0 a 100, ou `DESLIGADO`.
static FOSCO: AtomicU32 = AtomicU32::new(DESLIGADO);
const DESLIGADO: u32 = u32::MAX;
/// Panel do WinUI 3: o fundo e lido no 7 e trocado no 8.
const GRADE: GUID = GUID::from_values(664908824, 22259, 21086, [184, 131, 206, 254, 217, 5, 238, 211]);
const NOSSO: usize = 0x50454152;
/// A cor do vidro, em 0xRRGGBB.
static COR: AtomicU32 = AtomicU32::new(0x181A20);

struct Vestida {
    janela: isize,
    /// O fundo que a janela tinha.
    fundo: i32,
    brilho: Option<Brilho>,
    _partes: Partes,
}
/// As luzes por tras do texto: a do topo e a que segue o ponteiro.
struct Brilho {
    ponteiro: SpriteVisual,
    acesa: bool,
    onde: POINT,
    /// Ha quantas batidas do relogio o ponteiro nao anda. No maximo, o relogio esta desligado.
    parado: u8,
    alvo: DesktopWindowTarget,
    fila: Option<DispatcherQueueController>,
}
/// O programa quer a luz que segue o ponteiro.
static SEGUE: AtomicBool = AtomicBool::new(true);
/// Largura da luz do ponteiro, em pixels de tela comum.
const LUZ: f32 = 420.0;
/// O relogio da luz. So corre com o ponteiro em cima da janela.
const PONTEIRO: usize = NOSSO + 1;
/// Avisa que o mouse andou nesta thread.
struct Rato(HHOOK);
impl Rato {
    fn novo() -> Option<Self> {
        unsafe { SetWindowsHookExW(WH_MOUSE, Some(rato), None, GetCurrentThreadId()).ok().map(Self) }
    }
}
impl Drop for Rato {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}
unsafe extern "system" fn rato(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if n == HC_ACTION as i32 && matches!(w.0 as u32, WM_MOUSEMOVE | WM_NCMOUSEMOVE) {
            let _ = catch_unwind(AssertUnwindSafe(|| acompanhar(GetAncestor((*(l.0 as *const MOUSEHOOKSTRUCT)).hwnd, GA_ROOT), true)));
        }
        CallNextHookEx(None, n, w, l)
    }
}
/// Leva a luz ate o ponteiro, ou apaga se ele saiu. O mouse pode mandar mil recados por segundo, e a faixa dos botoes nao
/// manda nenhum: o recado so acorda o relogio, e e ele que segue o ponteiro, devagar quando ele para.
fn acompanhar(h: HWND, acordou: bool) {
    let r = VESTIDAS.with(|v| -> Result<()> {
        let Ok(mut v) = v.try_borrow_mut() else { return Ok(()) };
        let Some(b) = v.iter_mut().find(|x| x.janela == h.0 as isize).and_then(|x| x.brilho.as_mut()) else { return Ok(()) };
        if !SEGUE.load(Relaxed) {
            if !acordou {
                let _ = unsafe { KillTimer(Some(h), PONTEIRO) };
                b.parado = u8::MAX;
                if std::mem::take(&mut b.acesa) { clarear(&b.ponteiro, false)?; }
            }
            return Ok(());
        }
        if acordou {
            if b.parado > 0 {
                b.parado = 0;
                unsafe { SetTimer(Some(h), PONTEIRO, 15, None) };
            }
            return Ok(());
        }
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p)? };
        if unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) } != h {
            unsafe { KillTimer(Some(h), PONTEIRO)? };
            b.parado = u8::MAX;
            if std::mem::take(&mut b.acesa) { clarear(&b.ponteiro, false)?; }
            return Ok(());
        }
        if p == b.onde {
            b.parado = b.parado.saturating_add(1).min(100);
            if b.parado == 30 { unsafe { SetTimer(Some(h), PONTEIRO, 250, None) }; }
        } else {
            if b.parado >= 30 { unsafe { SetTimer(Some(h), PONTEIRO, 15, None) }; }
            (b.onde, b.parado) = (p, 0);
            let meia = unsafe {
                let _ = ScreenToClient(h, &mut p);
                LUZ * GetDpiForWindow(h) as f32 / 192.0
            };
            b.ponteiro.SetSize(Vector2 { X: meia * 2.0, Y: meia * 2.0 })?;
            b.ponteiro.SetOffset(Vector3 { X: p.x as f32 - meia, Y: p.y as f32 - meia, Z: 0.0 })?;
        }
        if !std::mem::replace(&mut b.acesa, true) { clarear(&b.ponteiro, true)?; }
        Ok(())
    });
    if let Err(e) = r { log(|| format!("pasta: luz {e}")); }
}
fn clarear(v: &SpriteVisual, sim: bool) -> Result<()> {
    let a = v.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(1.0, if sim { 1.0 } else { 0.0 })?;
    a.SetDuration(TimeSpan { Duration: if sim { 1_500_000 } else { 3_000_000 } })?;
    v.StartAnimation(h!("Opacity"), &a)
}
/// Mudar de pasta ou abrir uma aba cria partes novas, e a janela de fora nao fica sabendo: o Windows avisa por aqui.
struct Partes(HWINEVENTHOOK);
impl Partes {
    fn novo() -> Self {
        unsafe { Self(SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, None, Some(parte_nova), GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_OUTOFCONTEXT)) }
    }
}
impl Drop for Partes {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}
/// Olha de novo daqui a pouco, tres vezes: o Explorer monta a pasta aos poucos.
fn rever(h: HWND, vez: usize) {
    if let Some(ms) = [100, 400, 1200].get(vez) {
        VEZ.set(vez);
        unsafe { SetTimer(Some(h), NOSSO, *ms, None) };
    }
}
/// Na thread da janela.
unsafe extern "system" fn parte_nova(_: HWINEVENTHOOK, e: u32, h: HWND, objeto: i32, _: i32, _: u32, _: u32) {
    if objeto != OBJID_WINDOW.0 || e == EVENT_OBJECT_DESTROY { return }
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        let de = GetAncestor(h, GA_ROOT);
        if VESTIDAS.with_borrow(|v| v.iter().any(|x| x.janela == de.0 as isize)) && retoque::nova(h) {
            // Quem sabe se a janela ainda e de pastas e ela mesma, quando o Explorer terminar.
            pastas::calma();
            rever(de, 0);
        }
    }));
}
/// O fundo solido da faixa dos botoes (Novo, Recortar, Classificar).
struct Faixa { grade: Weak<IUnknown>, original: Option<IUnknown> }
// Sem destrutor: no fim da thread o XAML ja se foi, e soltar um objeto dele ali derrubaria o Explorer.
thread_local! {
    static RATO: RefCell<Option<Rato>> = const { RefCell::new(None) };
    static VEZ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static VESTIDAS: RefCell<ManuallyDrop<Vec<Vestida>>> = const { RefCell::new(ManuallyDrop::new(Vec::new())) };
    static FAIXAS: RefCell<ManuallyDrop<Vec<Faixa>>> = const { RefCell::new(ManuallyDrop::new(Vec::new())) };
}

/// Na thread da janela: tira ou devolve o fundo das faixas de botoes.
fn faixas(limpas: bool) {
    // Sem segurar a lista ao mexer no XAML, que pode chamar de volta o vigia.
    let mut v = FAIXAS.with_borrow_mut(|v| std::mem::take(&mut **v));
    v.retain_mut(|x| unsafe {
        let Some(g) = x.grade.upgrade().and_then(|o| como(&o, &GRADE)) else { return false };
        type Por = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
        let por = |p: Option<&IUnknown>| metodo::<Por>(&g, 8)(g.as_raw(), p.map_or(std::ptr::null_mut(), |p| p.as_raw()));
        match (limpas, objeto(&g, 7)) {
            (true, Some(atual)) => {
                let r = por(None);
                log(|| format!("pasta: faixa limpa {r:?}"));
                x.original = Some(atual);
            }
            (false, None) => if let Some(o) = x.original.take() { let _ = por(Some(&o)); },
            _ => {}
        }
        true
    });
    FAIXAS.with_borrow_mut(|x| { v.append(x); **x = v; });
}
/// Partes do Explorer com fundo proprio: a faixa dos botoes, o miolo de Inicio e de Galeria, e o painel de detalhes.
pub fn raiz(tipo: &str) -> bool {
    tipo.strip_prefix("FileExplorerExtensions.").is_some_and(|t| ["CommandBarControl", "HomeViewControl", "GalleryViewControl", "DetailsPaneControl"].iter().any(|n| t.starts_with(n)))
}
pub fn faixa_pelo_nome(nome: &str) -> bool {
    matches!(nome, "HomeViewRootGrid" | "GalleryRootGrid" | "PART_Root" | "DetailsViewControlRootGrid")
}
/// Uma dessas partes esta em alguma janela: tira o fundo dela.
pub unsafe fn achou(s: &Servicos, id: u64) {
    unsafe {
        let Ok(o) = s.objeto::<IUnknown>(id) else { return };
        let (Some(fila), Ok(grade)) = (Fila::de(&o), o.downgrade()) else { return };
        struct Vai(Weak<IUnknown>);
        unsafe impl Send for Vai {}
        let g = Vai(grade);
        fila.logo(move || {
            let g = g;
            // Cada espiada conta de novo as que ja estavam aqui.
            FAIXAS.with_borrow_mut(|v| {
                let nova = g.0.upgrade();
                v.retain(|x| x.grade.upgrade().is_some());
                if !v.iter().any(|x| x.grade.upgrade() == nova) {
                    v.push(Faixa { grade: g.0, original: None });
                }
            });
            if VESTIDAS.with_borrow(|v| !v.is_empty()) {
                faixas(true);
            }
        });
    }
}
/// Uma janela de pasta esta nascendo: veste antes de ela aparecer.
pub fn nasceu(h: HWND) {
    if ligado() && abertas().contains(&h) && com_abas(h) {
        mandar(h, true);
    }
}

/// A janela inteira passa a ser vidro.
fn moldura(h: HWND) -> Result<()> {
    unsafe { DwmExtendFrameIntoClientArea(h, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 }) }
}
/// Como o Explorer deixa: so o topo, onde ficam as abas e os botoes de fechar. Na proxima troca de foco ele mesmo refaz.
fn moldura_original(h: HWND) -> Result<()> {
    unsafe {
        let (mut o, mut r) = (POINT::default(), RECT::default());
        let _ = ClientToScreen(h, &mut o);
        let topo = FindWindowExW(Some(h), None, w!("Microsoft.UI.Content.DesktopChildSiteBridge"), None).and_then(|f| GetWindowRect(f, &mut r));
        let alto = if topo.is_ok() { (r.bottom - o.y).max(0) } else { 0 };
        DwmExtendFrameIntoClientArea(h, &MARGINS { cyTopHeight: alto, ..Default::default() })
    }
}
/// O Painel de Controle usa a mesma janela, mas com paginas brancas e texto escuro, que sumiria no vidro. Ele nao tem as abas.
fn com_abas(h: HWND) -> bool {
    unsafe { FindWindowExW(Some(h), None, w!("Microsoft.UI.Content.DesktopChildSiteBridge"), None) }.is_ok()
}
fn fundo(h: HWND, v: i32) -> Result<()> {
    unsafe { DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &v as *const i32 as *const c_void, 4) }
}
/// O que a janela pinta passa a valer com transparencia. A regiao vazia e so para isso: ela nao desfoca nada.
fn transparencia(h: HWND, sim: bool) -> Result<()> {
    unsafe {
        if !sim {
            return DwmEnableBlurBehindWindow(h, &DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE, ..Default::default() });
        }
        let r = CreateRectRgn(0, 0, -1, -1);
        let x = DwmEnableBlurBehindWindow(h, &DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: true.into(), hRgnBlur: r, ..Default::default() });
        let _ = DeleteObject(r.into());
        x
    }
}
/// `None` tira.
fn desfoque(h: HWND, fosco: Option<u32>) -> bool {
    #[repr(C)]
    struct Acento { estado: u32, modo: u32, cor: u32, animacao: u32 }
    #[repr(C)]
    struct Pedido { qual: u32, dados: *mut c_void, tamanho: usize }
    link!("user32.dll" "system" fn SetWindowCompositionAttribute(h: HWND, p: *mut Pedido) -> BOOL);
    let [b, g, r, _] = COR.load(Relaxed).to_le_bytes();
    let cor = fosco.map_or(0, |f| u32::from_le_bytes([r, g, b, (96 + f.min(100) * 150 / 100) as u8]));
    let mut a = Acento { estado: if fosco.is_some() { 4 } else { 0 }, modo: 2, cor, animacao: 0 };
    unsafe { SetWindowCompositionAttribute(h, &mut Pedido { qual: 19, dados: &mut a as *mut Acento as *mut c_void, tamanho: size_of::<Acento>() }).as_bool() }
}
/// Luz de cima, por tras das abas e dos botoes, e a do ponteiro, apagada.
fn brilho(h: HWND) -> Result<Brilho> {
    unsafe {
        // O compositor precisa de uma fila de recados na thread; a do Explorer pode ja ter uma.
        let fila = match DispatcherQueue::GetForCurrentThread() {
            Ok(_) => None,
            Err(_) => Some(CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE,
            })?),
        };
        let c = Compositor::new()?;
        let alvo = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
        let v = c.CreateSpriteVisual()?;
        v.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 0.0 })?;
        v.SetSize(Vector2 { X: 0.0, Y: 120.0 })?;
        v.SetOffset(Vector3 { X: 0.0, Y: 0.0, Z: 0.0 })?;
        let p = c.CreateLinearGradientBrush()?;
        p.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        p.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        for (onde, a) in [(0.0, 34), (0.02, 20), (1.0, 0)] {
            p.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(onde, Color { A: a, R: 255, G: 255, B: 255 })?)?;
        }
        v.SetBrush(&p)?;
        let ponteiro = c.CreateSpriteVisual()?;
        ponteiro.SetOpacity(0.0)?;
        let p = c.CreateRadialGradientBrush()?;
        for (onde, a) in [(0.0, 30), (0.35, 17), (0.7, 5), (1.0, 0)] {
            p.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(onde, Color { A: a, R: 255, G: 255, B: 255 })?)?;
        }
        ponteiro.SetBrush(&p)?;
        let todas = c.CreateContainerVisual()?;
        todas.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        todas.Children()?.InsertAtTop(&v)?;
        todas.Children()?.InsertAtTop(&ponteiro)?;
        alvo.SetRoot(&todas)?;
        Ok(Brilho { ponteiro, acesa: false, onde: POINT { x: i32::MIN, y: 0 }, parado: u8::MAX, alvo, fila })
    }
}

/// Na thread da janela. Repetir so troca a forca.
fn vestir(h: HWND) {
    if !com_abas(h) {
        return despir(h);
    }
    let novo = !VESTIDAS.with_borrow(|v| v.iter().any(|x| x.janela == h.0 as isize));
    if novo {
        let mut antes = 0i32;
        unsafe {
            let _ = DwmGetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &mut antes as *mut i32 as *mut c_void, 4);
        }
        // Sem o porteiro ninguem limparia nada quando ela fechar.
        if !unsafe { SetWindowSubclass(h, Some(janela), NOSSO, 0) }.as_bool() {
            return log(|| "pasta: sem porteiro".to_owned());
        }
        let b = brilho(h);
        let r = (fundo(h, DWMSBT_NONE.0), transparencia(h, true), moldura(h));
        log(|| format!("pasta {:x}: antes={antes} brilho={:?} {r:?}", h.0 as usize, b.as_ref().map(|_| ()).map_err(|e| e.clone())));
        VESTIDAS.with_borrow_mut(|x| x.push(Vestida { janela: h.0 as isize, fundo: antes, brilho: b.ok(), _partes: Partes::novo() }));
    }
    // Sem a luz ninguem precisa saber do mouse. A que estiver acesa apaga na hora.
    if SEGUE.load(Relaxed) {
        RATO.with_borrow_mut(|r| if r.is_none() { *r = Rato::novo() });
    } else {
        RATO.with_borrow_mut(|r| *r = None);
        acompanhar(h, false);
    }
    faixas(true);
    retoque::cuidar(h, true);
    let foi = desfoque(h, Some(FOSCO.load(Relaxed)));
    if novo {
        retoque::repintar(h);
        pastas::marcar_pasta();
        rever(h, 0);
    }
    log(|| format!("pasta: fosco {} cor {:06x} -> {foi}", FOSCO.load(Relaxed), COR.load(Relaxed)));
}
/// Sem pasta vestida nesta thread, ninguem precisa do mouse.
fn sem_rato() {
    if VESTIDAS.with_borrow(|v| v.is_empty()) {
        RATO.with_borrow_mut(|r| *r = None);
    }
}
fn despir(h: HWND) {
    let Some(x) = VESTIDAS.with_borrow_mut(|v| v.iter().position(|x| x.janela == h.0 as isize).map(|i| v.remove(i))) else { return };
    unsafe {
        let _ = RemoveWindowSubclass(h, Some(janela), NOSSO);
        let _ = KillTimer(Some(h), NOSSO);
        let _ = KillTimer(Some(h), PONTEIRO);
    }
    sem_rato();
    faixas(false);
    retoque::cuidar(h, false);
    let r = (desfoque(h, None), transparencia(h, false), fundo(h, x.fundo), moldura_original(h));
    retoque::repintar(h);
    // O Explorer refaz a moldura dele quando a janela troca de foco: basta contar de novo quem esta na frente.
    unsafe {
        let ativa = GetForegroundWindow() == h;
        SendMessageW(h, WM_NCACTIVATE, Some(WPARAM(ativa as usize)), None);
    }
    log(|| format!("pasta: devolvida {r:?}"));
}

unsafe extern "system" fn janela(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_NCDESTROY {
            // Ainda na thread e com o XAML vivo: e a hora certa de soltar tudo.
            let _ = catch_unwind(AssertUnwindSafe(|| {
                let v = VESTIDAS.with_borrow_mut(|v| v.iter().position(|x| x.janela == h.0 as isize).map(|i| v.remove(i)));
                let f = FAIXAS.with_borrow_mut(|v| std::mem::take(&mut **v));
                drop(f);
                sem_rato();
                if let Some(Vestida { brilho: Some(Brilho { ponteiro, alvo, fila, .. }), .. }) = v {
                    log(|| format!("pasta: fila nossa {}", fila.is_some()));
                    drop((ponteiro, alvo));
                    // A fila que a gente criou precisa ser encerrada antes do fim da thread.
                    if let Some(f) = fila.filter(|_| VESTIDAS.with_borrow(|v| v.is_empty())) { let _ = f.ShutdownQueueAsync(); }
                }
            }));
            let _ = RemoveWindowSubclass(h, Some(janela), NOSSO);
        }
        // O Explorer desliga relogio que nao conhece: este nao passa adiante.
        if m == WM_TIMER && w.0 == PONTEIRO {
            let _ = catch_unwind(AssertUnwindSafe(|| acompanhar(h, false)));
            return LRESULT(0);
        }
        let r = DefSubclassProc(h, m, w, l);
        match m {
            WM_TIMER if w.0 == NOSSO => {
                let _ = KillTimer(Some(h), NOSSO);
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    if !com_abas(h) {
                        return despir(h);
                    }
                    retoque::cuidar(h, true);
                    faixas(true);
                    pastas::marcar_pasta();
                    rever(h, VEZ.get() + 1);
                }));
            }
            WM_ACTIVATE | WM_NCACTIVATE | WM_SIZE => {
                let _ = moldura(h);
            }
            // Trocou alguma cor do Windows: o Explorer refaz tudo, inclusive o fundo dele.
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOMPOSITIONCHANGED => {
                let _ = fundo(h, DWMSBT_NONE.0);
                let _ = transparencia(h, true);
                let _ = moldura(h);
            }
            _ => {}
        }
        r
    }
}

fn recado() -> u32 {
    static R: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *R.get_or_init(|| unsafe { RegisterWindowMessageW(w!("PearGlass.Pasta")) })
}
/// Roda na thread da janela, so enquanto o recado passa.
unsafe extern "system" fn gancho(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if n >= 0 {
            let c = &*(l.0 as *const CWPSTRUCT);
            if c.message == recado() {
                let (h, sim) = (c.hwnd, c.wParam.0 == 1);
                let _ = catch_unwind(AssertUnwindSafe(|| if sim { vestir(h) } else { despir(h) }));
            }
        }
        CallNextHookEx(None, n, w, l)
    }
}
fn mandar(h: HWND, sim: bool) -> bool {
    unsafe {
        let Ok(g) = SetWindowsHookExW(WH_CALLWNDPROC, Some(gancho), None, GetWindowThreadProcessId(h, None)) else { log(|| "pasta: sem gancho".to_owned()); return false };
        let mut r = 0;
        let foi = SendMessageTimeoutW(h, recado(), WPARAM(sim as usize), LPARAM(0), SMTO_ABORTIFHUNG, 2000, Some(&mut r));
        let _ = UnhookWindowsHookEx(g);
        log(|| format!("pasta: recado {sim} -> {}", foi.0));
        foi.0 != 0
    }
}
pub fn abertas() -> Vec<HWND> {
    unsafe extern "system" fn ver(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let (mut pid, mut c) = (0, [0u16; 32]);
            GetWindowThreadProcessId(h, Some(&mut pid));
            let n = GetClassNameW(h, &mut c) as usize;
            if pid == GetCurrentProcessId() && String::from_utf16_lossy(&c[..n]) == "CabinetWClass" {
                (*(l.0 as *mut Vec<HWND>)).push(h);
            }
        }
        true.into()
    }
    let mut v = Vec::new();
    let _ = unsafe { EnumWindows(Some(ver), LPARAM(&mut v as *mut Vec<HWND> as isize)) };
    v
}

/// Le o que o programa pediu e aplica em todas as pastas deste processo.
fn combinar(quer: Option<u32>) {
    FOSCO.store(quer.unwrap_or(DESLIGADO), Relaxed);
    let mut faltam = abertas();
    // Uma pasta ocupada nao responde: devolver o normal nao pode ficar para tras.
    for vez in 0..if quer.is_some() { 1 } else { 10 } {
        if vez > 0 { std::thread::sleep(std::time::Duration::from_millis(500)) }
        // O programa ja voltou, e quer elas vestidas.
        if quer.is_none() && ligado() { break }
        faltam.retain(|h| unsafe { IsWindow(Some(*h)) }.as_bool() && !mandar(*h, quer.is_some()));
        if faltam.is_empty() { break }
    }
}
pub fn ligado() -> bool { FOSCO.load(Relaxed) != DESLIGADO }
fn pedido() -> Option<u32> {
    unsafe {
        let m = OpenFileMappingW(FILE_MAP_READ.0, false, w!("Local\\LiquidWindows.Pasta")).ok()?;
        let v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 16);
        let r = (!v.Value.is_null()).then(|| std::ptr::read_volatile(v.Value as *const [u32; 4]));
        if r.is_some() {
            let _ = UnmapViewOfFile(v);
        }
        let _ = CloseHandle(m);
        r.filter(|x| x[0] == 1).map(|x| {
            COR.store(x[2], Relaxed);
            SEGUE.store(x[3] == 1, Relaxed);
            x[1].min(100)
        })
    }
}
/// Uma thread por ligada do programa; termina junto com ele.
pub fn vigiar() {
    let _ = std::thread::Builder::new().name("PearGlassPasta".into()).spawn(|| {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            let Ok(vivo) = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\LiquidWindows.Vivo")) else { return };
            let nome = HSTRING::from(format!("Local\\LiquidWindows.Pasta.{}", GetCurrentProcessId()));
            if let Ok(chamada) = CreateEventW(None, false, true, &nome) {
                while WaitForMultipleObjects(&[vivo, chamada], false, INFINITE).0 == 1 {
                    combinar(pedido());
                }
                let _ = CloseHandle(chamada);
            }
            let _ = ReleaseMutex(vivo);
            let _ = CloseHandle(vivo);
            combinar(None);
        }));
    });
}
