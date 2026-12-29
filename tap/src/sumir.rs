//! Onde a dock estiver ligada, a barra do Windows daquele monitor some.
//!
//! O programa poe uma propriedade na janela de cada barra que quer escondida, com um numero que muda enquanto a dock esta na tela, e sinaliza
//! `Local\LiquidWindows.Dock`. Quem esconde e devolve e esta DLL, porque ela continua viva se o programa cair.
//! Numero parado = dock parada: a barra volta. Nada disso e gravado no Windows: se o Explorer reiniciar, a barra
//! nasce normal. Para ele a barra continua no lugar, entao Iniciar, busca e paineis abrem igual.
use std::{ffi::c_void, time::{Duration, Instant}};
use windows::Win32::{Foundation::*, Graphics::Dwm::*, System::Threading::GetCurrentProcessId, UI::WindowsAndMessaging::*};
use windows_core::*;

const PEDIDO: PCWSTR = w!("PearGlass.Dock");
const SEM_VIDRO: PCWSTR = w!("PearGlass.SemVidro");
const RITMO: Duration = Duration::from_secs(1);
/// Olhadas seguidas com o numero parado ate devolver a barra. Conta olhadas, e nao tempo, por causa da suspensao do PC.
const CALADO: u32 = 4;
/// O mesmo, com um menu do programa aberto ou a janelinha sendo arrastada: ai o Windows segura o laco dele.
const CALADO_NO_MENU: u32 = 60;

struct Uma {
    barra: isize,
    /// Esta DLL escondeu.
    escondida: bool,
    pulso: isize,
    calado: u32,
}
#[derive(Default)]
pub struct Sumico {
    /// As barras com pedido, ou que ainda faltam voltar.
    barras: Vec<Uma>,
    olhou: Option<Instant>,
}

/// A do monitor principal e as dos outros.
fn barras() -> Vec<HWND> {
    let mut v = Vec::new();
    for classe in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut h = None;
        while let Ok(x) = unsafe { FindWindowExW(None, h, classe, None) } {
            h = Some(x);
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(x, Some(&mut pid)) };
            if pid == unsafe { GetCurrentProcessId() } {
                v.push(x);
            }
        }
    }
    v
}
fn camuflar(h: HWND, sim: bool) -> bool {
    let v = BOOL::from(sim);
    let r = unsafe { DwmSetWindowAttribute(h, DWMWA_CLOAK, &v as *const BOOL as *const c_void, size_of::<BOOL>() as u32) };
    crate::log(|| format!("barra escondida={sim} -> {r:?}"));
    r.is_ok()
}
/// O numero que o programa deixou na barra. Zero = nao quer ela escondida.
fn pulso(h: HWND) -> isize {
    unsafe { GetPropW(h, PEDIDO) }.0 as isize
}
fn no_menu() -> bool {
    unsafe {
        let Ok(h) = FindWindowW(w!("LiquidWindowsControle"), None) else { return false };
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(GetWindowThreadProcessId(h, None), &mut i).is_ok()
            && i.flags.0 & (GUI_INMENUMODE.0 | GUI_INMOVESIZE.0 | GUI_POPUPMENUMODE.0 | GUI_SYSTEMMENUMODE.0) != 0
    }
}

/// So a dock esta ligada: a barra, o volume e os paineis ficam originais.
pub fn sem_vidro() -> bool {
    barras().first().is_some_and(|h| !unsafe { GetPropW(*h, SEM_VIDRO) }.is_invalid())
}

impl Sumico {
    pub fn escondeu(&self) -> bool {
        self.barras.iter().any(|b| b.escondida)
    }
    /// De quanto em quanto tempo conferir, em ms. `None` = nada escondido nem pedido.
    pub fn espera(&self) -> Option<u32> {
        (self.escondeu() || barras().into_iter().any(|h| pulso(h) != 0)).then_some(RITMO.as_millis() as u32)
    }
    /// A cada volta do plantao: confere uma vez por segundo, mesmo com outros avisos chegando sem parar.
    pub fn vigiar(&mut self) {
        if self.olhou.is_none_or(|t| t.elapsed() >= RITMO - Duration::from_millis(50)) {
            self.olhou = Some(Instant::now());
            for b in &mut self.barras {
                if pulso(HWND(b.barra as _)) == b.pulso {
                    b.calado = b.calado.saturating_add(1);
                }
            }
            self.cuidar();
        }
    }
    /// Chamar tambem quando o programa avisa.
    pub fn cuidar(&mut self) {
        for h in barras() {
            if pulso(h) != 0 && !self.barras.iter().any(|b| b.barra == h.0 as isize) {
                self.barras.push(Uma { barra: h.0 as isize, escondida: false, pulso: 0, calado: 0 });
            }
        }
        self.barras.retain_mut(|b| {
            let h = HWND(b.barra as _);
            if !unsafe { IsWindow(Some(h)) }.as_bool() {
                return false;
            }
            let p = pulso(h);
            if p != b.pulso {
                (b.pulso, b.calado) = (p, 0);
            }
            let vivo = p != 0 && (b.calado < CALADO || b.calado < CALADO_NO_MENU && no_menu());
            if vivo != b.escondida && camuflar(h, vivo) {
                b.escondida = vivo;
            }
            // Com o numero parado continua na lista: esquecida, ela pareceria nova e sumiria de novo.
            p != 0 || b.escondida
        });
    }
    /// So esquece uma barra depois que o Windows aceitou mostrar: se falhar, tenta de novo na proxima olhada.
    pub fn mostrar(&mut self) {
        self.barras.retain(|b| {
            let h = HWND(b.barra as _);
            b.escondida && unsafe { IsWindow(Some(h)) }.as_bool() && !camuflar(h, false)
        });
    }
    /// O programa saiu ou morreu.
    pub fn voltar(&mut self) {
        for h in barras() {
            unsafe {
                let _ = RemovePropW(h, PEDIDO);
                let _ = RemovePropW(h, SEM_VIDRO);
            }
        }
        self.mostrar();
    }
}
