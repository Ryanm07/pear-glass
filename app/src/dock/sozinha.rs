//! Com a dock pronta, a barra do Windows do mesmo monitor sai de cena. Quem esconde e devolve e a DLL que ja mora
//! no Explorer (tap/src/sumir.rs): ela continua viva se este programa cair.
use crate::janela;
use std::time::{Duration, Instant};
use windows::{
    Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*},
    core::*,
};

const PEDIDO: PCWSTR = w!("PearGlass.Dock");
/// Sem dock na tela por mais que isto, a barra volta.
const SEM_DOCK: Duration = Duration::from_secs(2);
/// Quanto esperar a barra sumir antes de desistir.
const PACIENCIA: Duration = Duration::from_secs(8);

struct Pedido {
    barra: HWND,
    /// Ha quanto tempo ela continua a mostra.
    faltou: Duration,
    olhou: Instant,
    avisou: Option<Instant>,
}

#[derive(Default)]
pub struct Sozinha {
    pedido: Option<Pedido>,
    /// Ultima vez que a dock estava pronta na tela.
    vista: Option<Instant>,
    /// Muda a cada olhada. Parado por uns segundos, a DLL devolve a barra.
    pulso: u32,
}

fn avisar() -> Result<()> {
    unsafe {
        let ev = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\LiquidWindows.Dock"))?;
        let r = SetEvent(ev);
        let _ = CloseHandle(ev);
        r
    }
}

impl Sozinha {
    /// Algumas vezes por segundo. `false` = o Windows nao deixou esconder a barra.
    pub fn cuidar(&mut self, barra: Option<HWND>, pronta: bool, agora: Instant) -> bool {
        if pronta {
            self.vista = Some(agora);
        } else if self.vista.is_none_or(|t| agora - t > SEM_DOCK) {
            self.devolver();
        }
        self.pulso = self.pulso.wrapping_add(1).max(1);
        let pulso = HANDLE(self.pulso as usize as _);
        if let Some(p) = &self.pedido {
            let _ = unsafe { SetPropW(p.barra, PEDIDO, Some(pulso)) };
        }
        let Some(b) = barra.filter(|_| pronta) else { return true };
        if self.pedido.as_ref().is_none_or(|p| p.barra != b) {
            self.devolver();
            self.pedido = Some(Pedido { barra: b, faltou: Duration::ZERO, olhou: agora, avisou: None });
        }
        let Some(p) = &mut self.pedido else { return true };
        // So conta o tempo em que este programa estava acordado: depois de um engasgo a DLL ainda nao teve a vez dela.
        let passou = (agora - p.olhou).min(Duration::from_millis(500));
        p.olhou = agora;
        if janela::camuflada(b) {
            p.faltou = Duration::ZERO;
            return true;
        }
        p.faltou += passou;
        // A DLL pode ainda nao estar de pe, ou nao ter ouvido.
        if p.avisou.is_none_or(|t| agora - t > Duration::from_secs(1)) {
            p.avisou = Some(agora);
            let _ = unsafe { SetPropW(b, PEDIDO, Some(pulso)) }.and_then(|_| avisar());
        }
        p.faltou < PACIENCIA
    }
    pub fn devolver(&mut self) {
        if let Some(p) = self.pedido.take() {
            unsafe {
                let _ = RemovePropW(p.barra, PEDIDO);
            }
            let _ = avisar();
        }
    }
}
impl Drop for Sozinha {
    fn drop(&mut self) {
        self.devolver();
    }
}
