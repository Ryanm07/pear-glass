//! Pedacos da pasta que o Windows pinta opacos: o cabecalho das colunas, as barras de rolagem e o vao entre as duas
//! areas. Logo depois de o Windows pintar, so a transparencia deles e zerada; a cor e o texto ficam como ele fez.
//! Depois, o que ele escreveu sem dizer a transparencia ganha a certa: com HDR ligado, o texto sem ela some da tela.
use crate::log;
use std::cell::RefCell;
use windows::Win32::{Foundation::*, Graphics::Gdi::*, System::{SystemInformation::GetTickCount64, Threading::GetCurrentThreadId}, UI::{Shell::*, WindowsAndMessaging::*}};
use windows_core::*;

const NOSSO: usize = 0x50454153;
/// Mais alto que isto nao e cabecalho.
const ALTO: i32 = 64;
// Altura do cabecalho de cada lista, medida quando o canto dela e pintado: ao passar o mouse, o Windows repinta so uma coluna.
// A barra de rolagem da arvore acende e apaga aos poucos, num relogio do tema que o Windows chama por fora da janela. Enquanto ela
// pode mudar, `Passos` traz cada passo para dentro, e o conserto vem logo depois dele. O `OLHAR` pega o que sobrar, so com ela parada.
const OLHAR: usize = 0x50454154;
const PASSO: u32 = 250;
const ACENDE: u64 = 900;
thread_local!(static ATE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
thread_local!(static ANTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
// As partes desta thread que ja sao nossas. Perguntar ao Windows (GetWindowSubclass) so da na biblioteca de controles nova, a do
// Explorer: com esse pedido a DLL nem abria no calendario, no Iniciar e na busca.
thread_local!(static NOSSAS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) });
thread_local!(static CABECALHOS: RefCell<Vec<(isize, i32)>> = const { RefCell::new(Vec::new()) });

#[derive(Clone, Copy, PartialEq)]
#[repr(usize)]
enum Parte { Lista = 1, Rolagem, Arvore, Casca }

/// Passa a ouvir a parte. `true` so na primeira vez.
fn pegar(h: HWND, p: Parte) -> bool {
    if NOSSAS.with_borrow(|v| v.contains(&(h.0 as isize))) || !unsafe { SetWindowSubclass(h, Some(pintou), NOSSO, p as usize) }.as_bool() {
        return false;
    }
    NOSSAS.with_borrow_mut(|v| v.push(h.0 as isize));
    true
}
fn largar(h: HWND) {
    let _ = unsafe { RemoveWindowSubclass(h, Some(pintou), NOSSO) };
    NOSSAS.with_borrow_mut(|v| v.retain(|x| *x != h.0 as isize));
}
fn classe(h: HWND) -> String {
    let mut c = [0u16; 48];
    let n = unsafe { GetClassNameW(h, &mut c) } as usize;
    String::from_utf16_lossy(&c[..n])
}
fn parte(h: HWND) -> Option<Parte> {
    let pai = || unsafe { GetParent(h) }.map(classe).unwrap_or_default();
    match classe(h).as_str() {
        "DirectUIHWND" => match pai().as_str() {
            "SHELLDLL_DefView" => Some(Parte::Lista),
            "DUIViewWndClassName" => Some(Parte::Casca),
            _ => None,
        },
        "ScrollBar" => Some(Parte::Rolagem),
        "SysTreeView32" => Some(Parte::Arvore),
        _ => None,
    }
}
unsafe extern "system" fn um(h: HWND, l: LPARAM) -> BOOL {
    unsafe {
        let v = &mut *(l.0 as *mut (bool, Vec<HWND>));
        if let Some(p) = parte(h) {
            if !v.0 {
                largar(h);
                let _ = KillTimer(Some(h), OLHAR);
                ATE.set(0);
                largar_passos(h);
            } else if pegar(h, p) {
                v.1.push(h);
            }
        }
    }
    true.into()
}
/// Na thread da janela: pega as partes que nasceram desde a ultima vez, e so elas sao pintadas de novo.
pub fn cuidar(janela: HWND, sim: bool) {
    let mut v = (sim, Vec::new());
    unsafe {
        let _ = EnumChildWindows(Some(janela), Some(um), LPARAM(&mut v as *mut (bool, Vec<HWND>) as isize));
        for h in &v.1 {
            let _ = RedrawWindow(Some(*h), None, None, RDW_INVALIDATE | RDW_FRAME);
        }
    }
    log(|| format!("pasta: {} partes novas: {}", v.1.len(), v.1.iter().map(|h| classe(*h)).collect::<Vec<_>>().join(" ")));
}
/// Uma parte que acabou de nascer. `true` se e das nossas.
pub fn nova(h: HWND) -> bool {
    if classe(h) == "Edit" {
        // A caixa de renomear escreve sem dizer a transparencia. Em camada propria, ela e sempre opaca.
        let r = unsafe {
            SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) | WS_EX_LAYERED.0 as isize);
            SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)
        };
        log(|| format!("pasta: caixa de texto em camada {r:?}"));
        return false;
    }
    let Some(p) = parte(h) else { return false };
    unsafe {
        if pegar(h, p) {
            let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_FRAME);
        }
    }
    true
}
/// Vestir ou despir muda o fundo de tudo.
pub fn repintar(janela: HWND) {
    let _ = unsafe { RedrawWindow(Some(janela), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME) };
}

/// Os fundos do tema escuro sao quase pretos (0x19 na lista, 0x17 na rolagem), e o Windows os pinta sem transparencia nenhuma.
const FUNDO: u32 = 0x20;
/// Uma cor nunca passa da propria transparencia. Onde passa, foi texto escrito por cima sem ela, e a cor diz quanto ele cobre.
/// O fundo fica como o Windows fez: mudado, ele piscaria a cada pintura, entre a hora do Windows e a nossa.
fn acertar(c: u32) -> u32 {
    let cor = (c >> 16 & 255).max(c >> 8 & 255).max(c & 255);
    if c >> 24 == 0 && cor <= FUNDO { return c }
    let a = (c >> 24).max(cor);
    c & 0xFF_FFFF | a << 24
}
/// `fundo`: o Windows pintou opaco, e o fundo tem de sair; so fica o que tem cor. Repetir nao muda nada.
unsafe fn consertar(dc: HDC, r: RECT, fundo: bool) {
    unsafe {
        /// De pouco em pouco, para nao pedir memoria do tamanho da janela.
        const FAIXA: i32 = 128;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 { return }
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -FAIXA.min(h), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut p = std::ptr::null_mut();
        let Ok(b) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut p, None, 0) else { return };
        let m = CreateCompatibleDC(Some(dc));
        let antes = SelectObject(m, b.into());
        let mut y = r.top;
        while y < r.bottom && !p.is_null() {
            let n = FAIXA.min(r.bottom - y);
            if BitBlt(m, 0, 0, w, n, Some(dc), r.left, y, SRCCOPY).is_err() { break }
            let _ = GdiFlush();
            let mut mudou = 0;
            for c in std::slice::from_raw_parts_mut(p as *mut u32, (w * n) as usize) {
                let novo = acertar(if fundo { *c & 0xFF_FFFF } else { *c });
                mudou |= novo ^ *c;
                *c = novo;
            }
            if mudou != 0 {
                let _ = BitBlt(dc, r.left, y, w, n, Some(m), 0, 0, SRCCOPY);
            }
            y += n;
        }
        SelectObject(m, antes);
        let _ = DeleteDC(m);
        let _ = DeleteObject(b.into());
    }
}
/// Um retrato de uma coluna da rolagem da arvore, ou zero se ela ja nao tem fundo.
unsafe fn retrato(h: HWND) -> u64 {
    unsafe {
        let (mut c, mut j, mut o) = (RECT::default(), RECT::default(), POINT::default());
        if GetClientRect(h, &mut c).is_err() || GetWindowRect(h, &mut j).is_err() { return 0 }
        let _ = ClientToScreen(h, &mut o);
        let (x, w, n) = (o.x - j.left + c.right, j.right - j.left, j.bottom - j.top);
        if x >= w || n <= 0 { return 0 }
        let dc = GetWindowDC(Some(h));
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: 1, biHeight: -n, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut p = std::ptr::null_mut();
        let mut r = 0;
        if let Ok(b) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut p, None, 0) {
            let m = CreateCompatibleDC(Some(dc));
            let antes = SelectObject(m, b.into());
            let foi = BitBlt(m, 0, 0, 1, n, Some(dc), (x + w) / 2, 0, SRCCOPY).is_ok();
            let _ = GdiFlush();
            if foi && !p.is_null() {
                let v = std::slice::from_raw_parts(p as *const u32, n as usize);
                if v.iter().any(|c| c >> 24 == 255 && c & 255 <= FUNDO) {
                    r = v.iter().fold(1469598103934665603, |s: u64, c| (s ^ *c as u64).wrapping_mul(1099511628211)).max(1);
                }
            }
            SelectObject(m, antes);
            let _ = DeleteDC(m);
            let _ = DeleteObject(b.into());
        }
        ReleaseDC(Some(h), dc);
        r
    }
}
/// Quantas linhas opacas ha no topo da lista: e a altura do cabecalho, ou zero nas vistas sem ele.
unsafe fn cabecalho(dc: HDC) -> i32 {
    unsafe {
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: 1, biHeight: -ALTO, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut p = std::ptr::null_mut();
        let Ok(b) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut p, None, 0) else { return 0 };
        let m = CreateCompatibleDC(Some(dc));
        let antes = SelectObject(m, b.into());
        let foi = BitBlt(m, 0, 0, 1, ALTO, Some(dc), 1, 0, SRCCOPY).is_ok();
        let _ = GdiFlush();
        let n = if foi && !p.is_null() { std::slice::from_raw_parts(p as *const u32, ALTO as usize).iter().take_while(|c| **c >> 24 == 255).count() as i32 } else { 0 };
        SelectObject(m, antes);
        let _ = DeleteDC(m);
        let _ = DeleteObject(b.into());
        if n < ALTO { n } else { 0 }
    }
}
/// Vai pintar o canto de cima da lista?
unsafe fn pega_o_canto(h: HWND) -> bool {
    unsafe {
        let r = CreateRectRgn(0, 0, 0, 0);
        let sim = GetUpdateRgn(h, r, false) != RGN_ERROR && PtInRegion(r, 1, 0).as_bool();
        let _ = DeleteObject(r.into());
        sim
    }
}
/// `pintado`: o pedaco que o Windows acabou de pintar, na area do conteudo.
unsafe fn retocar(h: HWND, p: Parte, medir: bool, pintado: RECT) {
    unsafe {
        let (mut c, mut j) = (RECT::default(), RECT::default());
        if GetClientRect(h, &mut c).is_err() || GetWindowRect(h, &mut j).is_err() { return }
        let inteira = p == Parte::Arvore;
        let dc = if inteira { GetWindowDC(Some(h)) } else { GetDC(Some(h)) };
        if dc.is_invalid() { return }
        match p {
            Parte::Rolagem => consertar(dc, c, true),
            Parte::Arvore => {
                // A rolagem dela fica fora da area do conteudo.
                let mut o = POINT::default();
                let _ = ClientToScreen(h, &mut o);
                let (x, w) = (o.x - j.left + c.right, j.right - j.left);
                consertar(dc, RECT { left: x, top: 0, right: w, bottom: j.bottom - j.top }, true);
                let (x, y) = (o.x - j.left, o.y - j.top);
                consertar(dc, RECT { left: pintado.left + x, top: pintado.top + y, right: pintado.right + x, bottom: pintado.bottom + y }, false);
            }
            Parte::Lista => {
                let eu = h.0 as isize;
                let n = if medir {
                    let n = cabecalho(dc);
                    CABECALHOS.with_borrow_mut(|v| {
                        v.retain(|x| x.0 != eu);
                        v.push((eu, n));
                    });
                    n
                } else {
                    CABECALHOS.with_borrow(|v| v.iter().find(|x| x.0 == eu).map_or(0, |x| x.1))
                };
                consertar(dc, RECT { bottom: n, ..c }, true);
                consertar(dc, RECT { top: pintado.top.max(n), ..pintado }, false);
            }
            // Ela nao pinta em cima das filhas: sobra o vao entre a arvore e a lista.
            Parte::Casca => {
                let mut v: (i32, i32) = (0, i32::MAX);
                unsafe extern "system" fn ver(f: HWND, l: LPARAM) -> BOOL {
                    unsafe {
                        let v = &mut *(l.0 as *mut (i32, i32));
                        let mut r = RECT::default();
                        if IsWindowVisible(f).as_bool() && GetWindowRect(f, &mut r).is_ok() {
                            match classe(f).as_str() {
                                "SysTreeView32" => v.0 = r.right,
                                "SHELLDLL_DefView" => v.1 = r.left,
                                _ => {}
                            }
                        }
                    }
                    true.into()
                }
                let _ = EnumChildWindows(Some(h), Some(ver), LPARAM(&mut v as *mut (i32, i32) as isize));
                if v.0 != 0 && (1..=16).contains(&v.1.saturating_sub(v.0)) {
                    consertar(dc, RECT { left: v.0 - j.left, right: v.1 - j.left, ..c }, true);
                }
                consertar(dc, pintado, false);
            }
        }
        ReleaseDC(Some(h), dc);
    }
}

/// Enquanto existe, o relogio do tema passa pela arvore. Vale so para a thread dela.
struct Passos { gancho: HHOOK, arvore: HWND, relogio: Option<(usize, TIMERPROC)> }
impl Drop for Passos {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.gancho) };
    }
}
thread_local!(static PASSOS: RefCell<Option<Passos>> = const { RefCell::new(None) });
fn trazer_passos(h: HWND) {
    PASSOS.with_borrow_mut(|p| {
        if p.as_ref().is_none_or(|p| p.arvore != h) {
            *p = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(recado), None, GetCurrentThreadId()) }.ok().map(|gancho| Passos { gancho, arvore: h, relogio: None });
        }
    });
}
fn largar_passos(h: HWND) {
    PASSOS.with_borrow_mut(|p| if p.as_ref().is_some_and(|p| p.arvore == h) { *p = None });
}
/// Um relogio com funcao propria nao passa pela janela. Sem a funcao, ele chega nela, e ela chama a funcao.
unsafe extern "system" fn recado(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if n >= 0 && w.0 == PM_REMOVE.0 as usize {
            let m = &mut *(l.0 as *mut MSG);
            if m.message == WM_TIMER && m.lParam.0 != 0 {
                PASSOS.with(|p| if let Ok(mut p) = p.try_borrow_mut() && let Some(p) = p.as_mut() && p.arvore == m.hwnd {
                    p.relogio = Some((m.wParam.0, std::mem::transmute::<isize, TIMERPROC>(m.lParam.0)));
                    m.lParam = LPARAM(0);
                });
            }
        }
        CallNextHookEx(None, n, w, l)
    }
}

unsafe extern "system" fn pintou(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, p: usize) -> LRESULT {
    unsafe {
        if m == WM_NCDESTROY {
            largar(h);
            CABECALHOS.with_borrow_mut(|v| v.retain(|x| x.0 != h.0 as isize));
            largar_passos(h);
        }
        let p = match p { 1 => Parte::Lista, 2 => Parte::Rolagem, 3 => Parte::Arvore, _ => Parte::Casca };
        let medir = m == WM_PAINT && p == Parte::Lista && pega_o_canto(h);
        let mut pintado = RECT::default();
        if m == WM_TIMER && l.0 == 0 && let Some(f) = PASSOS.with_borrow_mut(|x| x.as_mut().filter(|x| x.arvore == h && x.relogio.is_some_and(|r| r.0 == w.0)).and_then(|x| x.relogio.take())).and_then(|r| r.1) {
            f(h, WM_TIMER, w.0, GetTickCount64() as u32);
            retocar(h, Parte::Arvore, false, pintado);
            return LRESULT(0);
        }
        if m == WM_TIMER && w.0 == OLHAR {
            let agora = retrato(h);
            if agora != 0 && agora == ANTES.replace(agora) {
                retocar(h, Parte::Arvore, false, pintado);
            } else if agora == 0 && GetTickCount64() > ATE.get() {
                let _ = KillTimer(Some(h), OLHAR);
                largar_passos(h);
            }
            return LRESULT(0);
        }
        if m == WM_PAINT {
            let _ = GetUpdateRect(h, Some(&mut pintado), false);
        }
        let r = DefSubclassProc(h, m, w, l);
        let sim = match m {
            WM_PAINT => true,
            WM_NCPAINT | WM_TIMER | WM_VSCROLL | WM_NCLBUTTONDOWN | WM_SIZE | WM_KEYDOWN => p == Parte::Arvore,
            WM_MOUSEMOVE | 0x02A3 | WM_ENABLE | SBM_SETSCROLLINFO => p == Parte::Rolagem,
            _ => false,
        };
        if p == Parte::Arvore && matches!(m, WM_NCHITTEST | WM_MOUSEWHEEL | WM_MOUSEMOVE | 0x02A3 | WM_NCMOUSEMOVE | 0x02A2) {
            let agora = GetTickCount64();
            if ATE.replace(agora + ACENDE) < agora {
                ANTES.set(0);
                trazer_passos(h);
                SetTimer(Some(h), OLHAR, PASSO, None);
            }
        }
        if sim {
            retocar(h, p, medir, pintado);
        }
        r
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn texto_sem_transparencia_ganha_a_certa() {
        assert_eq!(acertar(0x00FF_FFFF), 0xFFFF_FFFF);
        assert_eq!(acertar(0x0080_8080), 0x8080_8080);
        assert_eq!(acertar(0), 0);
        for c in [0x0019_1919, 0x0017_1717] { assert_eq!(acertar(c), c) }
        // A borda da letra sobre o fundo nao e fundo.
        assert_eq!(acertar(0x0064_1919), 0x6464_1919);
        // O que ja estava certo nao muda.
        for c in [0xFF10_2030, 0x8040_4040, 0x4000_0000] { assert_eq!(acertar(c), c) }
        assert_eq!(acertar(acertar(0x1022_90F0)), 0xF022_90F0);
    }
}
