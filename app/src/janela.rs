//! Ajudantes de Win32: janela de vidro, foto da tela, texto, tela cheia, tema e icone da bandeja.
use std::ffi::c_void;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::*,
};

const CLASSE: PCWSTR = w!("LiquidWindowsVidro");

/// Janela sem foco, que deixa o clique passar e nao aparece no Alt+Tab. Nasce escondida.
pub fn vidro(r: RECT) -> Result<HWND> {
    unsafe extern "system" fn padrao(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            // Pedido de fora para fechar: o vidro so some junto com o programa.
            WM_CLOSE => LRESULT(0),
            _ => unsafe { DefWindowProcW(h, m, w, l) },
        }
    }
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        // Registrar de novo a mesma classe so devolve erro, sem efeito.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(padrao), hInstance: inst, lpszClassName: CLASSE, ..Default::default() });
        let h = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            CLASSE, w!("Pear Glass"), WS_POPUP,
            r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(inst), None,
        )?;
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        // Quando o Windows espia uma janela pela miniatura, o vidro continua onde esta.
        let sim = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &sim as *const _ as _, 4);
        Ok(h)
    }
}

thread_local!(static CLIQUES: std::cell::RefCell<Vec<(f32, bool)>> = const { std::cell::RefCell::new(Vec::new()) });
/// Cliques na janela de toque desde a ultima vez: x dentro dela, e se apertou (ou soltou).
pub fn cliques() -> Vec<(f32, bool)> {
    CLIQUES.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Janela invisivel que so recebe cliques, por cima da barra. Nasce escondida e nunca pega o foco.
pub fn toque() -> Result<HWND> {
    unsafe extern "system" fn padrao(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_CLOSE => LRESULT(0),
            WM_LBUTTONDOWN | WM_LBUTTONUP => {
                CLIQUES.with(|c| c.borrow_mut().push(((l.0 & 0xFFFF) as i16 as f32, m == WM_LBUTTONDOWN)));
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(h, m, w, l) },
        }
    }
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let classe = w!("LiquidWindowsToque");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(padrao), hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, classe, w!("Pear Glass"), WS_POPUP,
            0, 0, 1, 1, None, None, Some(inst), None)
    }
}

/// A janela `a` esta por cima da `b`?
pub fn acima(a: HWND, b: HWND) -> bool {
    let mut h = a;
    for _ in 0..400 {
        match unsafe { GetWindow(h, GW_HWNDNEXT) } {
            Ok(x) if x == b => return true,
            Ok(x) => h = x,
            Err(_) => break,
        }
    }
    false
}

/// Processo do Explorer que desenha a barra (as pastas abertas podem ser outro).
pub fn dono_da_barra() -> Option<u32> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(FindWindowW(w!("Shell_TrayWnd"), None).ok()?, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// Escala da tela da janela. Janela que acabou de fechar responde zero, e zero viraria divisao por zero no vidro.
pub fn escala(h: HWND) -> f32 {
    match unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) } { 0 => 1.0, d => d as f32 / 96.0 }
}

/// Onde a barra fica quando esta inteira na tela: a que se esconde sozinha passa parte do tempo para fora.
pub fn encostar(r: RECT, m: &RECT) -> RECT {
    let dx = (m.left - r.left).max(0) - (r.right - m.right).max(0);
    let dy = (m.top - r.top).max(0) - (r.bottom - m.bottom).max(0);
    RECT { left: r.left + dx, right: r.right + dx, top: r.top + dy, bottom: r.bottom + dy }
}

/// A janela existe mas o Windows nao a desenha nem deixa clicar.
pub fn camuflada(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut u32 as _, 4) }.is_ok() && v != 0
}

/// Parte do monitor sem a barra de tarefas.
pub fn util(m: HMONITOR) -> RECT {
    unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        i.rcWork
    }
}

/// A barra do Windows deste monitor, se a dock estiver no lugar dela.
pub fn barra_sumida(m: HMONITOR) -> Option<RECT> {
    unsafe {
        let b = crate::barra::nativas().into_iter().find(|b| MonitorFromWindow(*b, MONITOR_DEFAULTTONEAREST) == m && camuflada(*b))?;
        let mut r = RECT::default();
        GetWindowRect(b, &mut r).ok()?;
        Some(r)
    }
}
/// Onde cabem os paineis do canto: escondida ou nao, eles abrem em cima da barra, mesmo com a dock mais alta que ela.
pub fn dos_paineis(m: HMONITOR) -> RECT {
    let mut r = util(m);
    if let Some(b) = barra_sumida(m) {
        r.bottom = r.bottom.max(b.top);
    }
    r
}

pub fn monitor(m: HMONITOR) -> RECT {
    unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        i.rcMonitor
    }
}

/// O programa em primeiro plano cobre inteiro o monitor desta barra?
pub fn tela_cheia_em(barra: HWND) -> bool {
    unsafe {
        let f = GetForegroundWindow();
        if f.is_invalid() || f == GetShellWindow() || f == GetDesktopWindow() {
            return false;
        }
        let mut nome = [0u16; 64];
        let n = GetClassNameW(f, &mut nome) as usize;
        let nome = String::from_utf16_lossy(&nome[..n]);
        // Iniciar, Busca, Alt+Tab e Visao de tarefas ocupam a tela toda, mas a barra continua visivel.
        if ["WorkerW", "Progman", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow"].contains(&nome.as_str()) {
            return false;
        }
        let m = MonitorFromWindow(barra, MONITOR_DEFAULTTONEAREST);
        let (mut r, t) = (RECT::default(), monitor(m));
        MonitorFromWindow(f, MONITOR_DEFAULTTONEAREST) == m
            && GetWindowRect(f, &mut r).is_ok()
            && r.left <= t.left && r.top <= t.top && r.right >= t.right && r.bottom >= t.bottom
    }
}

struct Tela {
    dc: HDC,
    bmp: HBITMAP,
    antes: HGDIOBJ,
    px: *mut u8,
    n: usize,
}
impl Tela {
    fn nova(w: i32, h: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default()
                },
                ..Default::default()
            };
            let mut px: *mut c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut px, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let antes = SelectObject(dc, bmp.into());
            Some(Self { dc, bmp, antes, px: px as *mut u8, n: (w * h * 4) as usize })
        }
    }
    fn copia(&self) -> Vec<u8> {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.px, self.n).to_vec()
        }
    }
}
impl Drop for Tela {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.antes);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub fn fotografar(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    unsafe {
        let t = Tela::nova(w, h)?;
        let tela = GetDC(None);
        let r = BitBlt(t.dc, 0, 0, w, h, Some(tela), x, y, SRCCOPY);
        ReleaseDC(None, tela);
        r.ok()?;
        Some(t.copia())
    }
}

pub struct Texto {
    pub texto: String,
    pub fonte: PCWSTR,
    pub altura: i32,
    pub peso: i32,
    pub lado: DRAW_TEXT_FORMAT,
    /// 255 = cheio; menos que isso fica apagado.
    pub tom: u8,
    pub caixa: RECT,
}

/// Largura do texto em pixels, com a mesma fonte que `escrever` usa.
pub fn medir(texto: &str, fonte: PCWSTR, altura: i32, peso: i32) -> i32 {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let f = CreateFontW(-altura, 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, crate::linguas::fonte(texto, fonte));
        let antes = SelectObject(dc, f.into());
        let s: Vec<u16> = texto.encode_utf16().collect();
        let mut t = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &s, &mut t);
        SelectObject(dc, antes);
        let _ = DeleteObject(f.into());
        let _ = DeleteDC(dc);
        t.cx
    }
}

/// Texto branco em fundo preto, alinhado em cada caixa: vira mascara no shader.
pub fn escrever(w: i32, h: i32, textos: &[Texto]) -> Option<Vec<u8>> {
    unsafe {
        let t = Tela::nova(w, h)?;
        SetBkMode(t.dc, TRANSPARENT);
        for x in textos {
            SetTextColor(t.dc, COLORREF(x.tom as u32 * 0x010101));
            let f = CreateFontW(-x.altura, 0, 0, 0, x.peso, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, crate::linguas::fonte(&x.texto, x.fonte));
            let antes = SelectObject(t.dc, f.into());
            let mut s: Vec<u16> = x.texto.encode_utf16().collect();
            let mut c = x.caixa;
            DrawTextW(t.dc, &mut s, &mut c, x.lado | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(t.dc, antes);
            let _ = DeleteObject(f.into());
        }
        Some(t.copia())
    }
}

pub fn tema_claro() -> bool {
    claro(w!("SystemUsesLightTheme"))
}
/// O das janelas, que pode ser diferente do da barra. Com alto contraste ninguem quer vidro atras do texto.
pub fn pastas_escuras() -> bool {
    let mut c = windows::Win32::UI::Accessibility::HIGHCONTRASTW { cbSize: size_of::<windows::Win32::UI::Accessibility::HIGHCONTRASTW>() as u32, ..Default::default() };
    let forte = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, c.cbSize, Some(&mut c as *mut _ as *mut c_void), Default::default()) }.is_ok() && c.dwFlags.contains(windows::Win32::UI::Accessibility::HCF_HIGHCONTRASTON);
    // Sem a anotacao, o Windows usa o claro.
    !forte && !claro(w!("AppsUseLightTheme")) && anotado(w!("AppsUseLightTheme"))
}
fn claro(nome: PCWSTR) -> bool {
    unsafe {
        let (mut v, mut n) = (0u32, 4u32);
        RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            nome, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut c_void), Some(&mut n)).is_ok()
            && v != 0
    }
}
fn anotado(nome: PCWSTR) -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), nome, RRF_RT_REG_DWORD, None, None, None).is_ok() }
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Junto com o Windows, aplica sem abrir a janela de ajustes.
pub const QUIETO: &str = "--quieto";
const NOME: PCWSTR = w!("PearGlass");

/// O programa anotado no jeito antigo de iniciar junto com o Windows.
pub fn no_run() -> Option<String> {
    let (mut v, mut n) = ([0u16; 1024], 2048u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NOME, RRF_RT_REG_SZ, None, Some(v.as_mut_ptr() as _), Some(&mut n)).ok().ok()? };
    let s = String::from_utf16_lossy(&v[..(n as usize / 2).saturating_sub(1)]);
    Some(s.strip_prefix('"').and_then(|s| s.split_once('"')).map_or(s.clone(), |x| x.0.to_owned()))
}
/// O programa ja se chamou Liquid Windows: leva a escolha de iniciar sozinho para o nome novo.
pub fn trocar_nome_antigo() {
    const ANTIGO: PCWSTR = w!("LiquidWindows");
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN, ANTIGO, RRF_RT_REG_SZ, None, None, None).is_ok() {
            por_no_run(true);
            if no_run().is_some() {
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, ANTIGO);
            }
        }
    }
}
pub fn por_no_run(ligar: bool) {
    unsafe {
        if !ligar {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NOME);
        } else if let Ok(exe) = std::env::current_exe() {
            let s: Vec<u16> = format!("\"{}\" {QUIETO}", exe.display()).encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NOME, REG_SZ.0, Some(s.as_ptr() as *const c_void), (s.len() * 2) as u32);
        }
    }
}

pub fn icone() -> Result<HICON> {
    let px = crate::pera::pera(32);
    let nada = [0u8; 32 * 4];
    unsafe { CreateIcon(None, 32, 32, 1, 32, nada.as_ptr(), px.as_ptr()) }
}

/// O aviso de volume do Windows nasce rente ao fim da area livre, em cima da dock. Sobe para logo acima dela.
pub fn subir_volume(barra: HWND, teto: i32) {
    unsafe {
        let m = monitor(MonitorFromWindow(barra, MONITOR_DEFAULTTONEAREST));
        let esc = GetDpiForWindow(barra).max(96) as f32 / 96.0;
        let mut h = HWND::default();
        // EnumWindows nao mostra esta janela; esta busca mostra.
        while let Ok(x) = FindWindowExW(None, Some(h), w!("XamlExplorerHostIslandWindow"), None) {
            h = x;
            let mut r = RECT::default();
            if IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && e_o_volume(&r, &m, esc) && r.bottom > teto {
                let _ = SetWindowPos(h, None, r.left, teto - (r.bottom - r.top), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
        }
    }
}
/// A mesma classe serve as miniaturas e o Alt+Tab: o volume e o pequeno, no meio e no pe da tela.
fn e_o_volume(r: &RECT, m: &RECT, esc: f32) -> bool {
    let (w, h) = ((r.right - r.left) as f32 / esc, (r.bottom - r.top) as f32 / esc);
    let fora = ((r.left + r.right) - (m.left + m.right)).abs() as f32 / esc;
    (150.0..340.0).contains(&w) && (40.0..90.0).contains(&h) && fora < 8.0 && r.bottom <= m.bottom && r.bottom > m.bottom - (130.0 * esc) as i32
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn so_o_volume_sobe() {
        let m = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        assert!(e_o_volume(&r(1163, 1330, 1397, 1392), &m, 1.0));
        // Miniatura, Alt+Tab e um aviso fora do meio ficam onde estao.
        assert!(!e_o_volume(&r(1150, 1180, 1410, 1392), &m, 1.0));
        assert!(!e_o_volume(&r(300, 400, 2260, 1000), &m, 1.0));
        assert!(!e_o_volume(&r(400, 1330, 634, 1392), &m, 1.0));
    }
}
