//! Vidro fosco nas janelas de pasta. Quem veste e a DLL, dentro do Explorer (veja tap/src/explorador.rs).
//! Aqui so se anota o pedido e se avisa cada processo que tem pasta aberta. Desligado, nao ha gancho nem memoria.
use crate::{registrar, tap};
use std::{cell::RefCell, sync::mpsc::{Receiver, Sender, channel}, time::{Duration, Instant}};
use windows::{
    Win32::{Foundation::*, System::{Memory::*, Threading::*}, UI::{Accessibility::*, WindowsAndMessaging::*}},
    core::*,
};

thread_local!(static CHEGARAM: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) });

unsafe extern "system" fn na_frente(_: HWINEVENTHOOK, _: u32, h: HWND, objeto: i32, _: i32, _: u32, _: u32) {
    if objeto == OBJID_WINDOW.0 && de_pasta(h) {
        CHEGARAM.with_borrow_mut(|v| v.push(h.0 as isize));
    }
}
fn de_pasta(h: HWND) -> bool {
    let mut c = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut c) } as usize;
    String::from_utf16_lossy(&c[..n]) == "CabinetWClass"
}
fn abertas() -> Vec<isize> {
    unsafe extern "system" fn ver(h: HWND, l: LPARAM) -> BOOL {
        if de_pasta(h) {
            unsafe { (*(l.0 as *mut Vec<isize>)).push(h.0 as isize) };
        }
        true.into()
    }
    let mut v = Vec::new();
    let _ = unsafe { EnumWindows(Some(ver), LPARAM(&mut v as *mut Vec<isize> as isize)) };
    v
}
fn processo(h: isize) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(HWND(h as _), Some(&mut p)) };
    p
}
/// `false`: nesse processo ainda nao ha ninguem ouvindo.
fn chamar(pid: u32) -> bool {
    unsafe {
        let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(format!("Local\\LiquidWindows.Pasta.{pid}"))) else { return false };
        let foi = SetEvent(e).is_ok();
        let _ = CloseHandle(e);
        foi
    }
}

/// Sem cor escolhida, o escuro de sempre. Com ela, a mesma conta de `tingir` (vidro.hlsl) sobre um fundo escuro: por mais
/// forte que seja, o texto branco do Explorer continua legivel. Em 0xRRGGBB.
pub fn tom([r, g, b, forca]: [f32; 4]) -> u32 {
    let base = [24.0, 26.0, 32.0].map(|v: f32| v / 255.0);
    [r, g, b].iter().zip(base).fold(0, |soma, (cor, c)| {
        let v = c + (cor * (0.16 + 0.95 * 0.1) + c * 0.10 - c) * forca.clamp(0.0, 1.0);
        soma << 8 | (v.clamp(0.0, 1.0) * 255.0).round() as u32
    })
}

/// Processo com pasta aberta que ainda nao respondeu.
struct Espera { pid: u32, vezes: u8, quando: Instant, entrando: bool }

pub struct Pastas {
    mapa: HANDLE,
    vista: MEMORY_MAPPED_VIEW_ADDRESS,
    gancho: Option<HWINEVENTHOOK>,
    /// O quanto fosco, a cor e se a luz segue o mouse.
    dito: Option<(u32, u32, u32)>,
    /// Janelas ja avisadas.
    vistas: Vec<isize>,
    esperas: Vec<Espera>,
    volta: (Sender<(u32, Result<()>)>, Receiver<(u32, Result<()>)>),
    registro: String,
}
impl Pastas {
    pub fn nova(registro: &str) -> Self {
        // A pasta fica num registro so dela: o outro arquivo e reescrito pela barra.
        let registro = if registro.is_empty() { String::new() } else { format!("{registro}.pasta") };
        Self { mapa: HANDLE::default(), vista: MEMORY_MAPPED_VIEW_ADDRESS::default(), gancho: None, dito: None, vistas: Vec::new(), esperas: Vec::new(), volta: channel(), registro }
    }
    /// `quer`: o quanto fosco, de 0 a 1, a cor escolhida para o vidro e se a luz segue o mouse; `None` devolve as janelas ao normal.
    pub fn cuidar(&mut self, quer: Option<(f32, [f32; 4], bool)>, agora: Instant) {
        let quer = quer.map(|(v, t, luz)| ((v.clamp(0.0, 1.0) * 100.0).round() as u32, tom(t), luz as u32));
        if quer != self.dito {
            if let Err(e) = self.anotar(quer) {
                registrar(&format!("pastas: {e}"));
                return;
            }
            let ligou = self.dito.is_none();
            self.dito = quer;
            match quer {
                Some(_) if ligou => self.gancho = Some(unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(na_frente), 0, 0, WINEVENT_OUTOFCONTEXT) }),
                None => self.soltar_gancho(),
                _ => {}
            }
            self.vistas = abertas();
            // Quem ja esta entrando continua: le o pedido novo quando chegar.
            self.esperas.retain(|x| x.entrando);
            let mut pids: Vec<_> = self.vistas.iter().map(|h| processo(*h)).filter(|p| *p != 0).collect();
            pids.sort();
            pids.dedup();
            for pid in pids {
                self.avisar(pid, quer.is_some(), agora);
            }
        }
        if self.dito.is_none() {
            return;
        }
        for h in CHEGARAM.with_borrow_mut(std::mem::take) {
            if !self.vistas.contains(&h) {
                self.vistas.retain(|h| unsafe { IsWindow(Some(HWND(*h as _))).as_bool() });
                self.vistas.push(h);
                self.avisar(processo(h), true, agora);
            }
        }
        while let Ok((pid, r)) = self.volta.1.try_recv() {
            if let Err(e) = &r {
                registrar(&format!("pastas: processo {pid}: {e}"));
            }
            // Entrou: a DLL le o pedido sozinha assim que acorda.
            self.esperas.retain(|x| x.pid != pid || r.is_err() && x.vezes < 5);
            self.esperas.iter_mut().filter(|x| x.pid == pid).for_each(|x| (x.entrando, x.quando) = (false, agora + Duration::from_secs(2)));
        }
        let mut i = 0;
        while i < self.esperas.len() {
            let x = &mut self.esperas[i];
            if x.entrando || agora < x.quando {
                i += 1;
                continue;
            }
            if chamar(x.pid) || x.vezes >= 5 {
                self.esperas.remove(i);
                continue;
            }
            (x.vezes, x.quando) = (x.vezes + 1, agora + Duration::from_secs(1));
            // No Explorer da barra a DLL ja esta la, ou esta chegando: basta tentar de novo.
            if Some(x.pid) != da_barra() {
                x.entrando = true;
                let (pid, volta, registro) = (x.pid, self.volta.0.clone(), self.registro.clone());
                let foi = std::thread::Builder::new().spawn(move || {
                    let _ = volta.send((pid, tap::entrar_em_pasta(pid, &registro)));
                });
                x.entrando = foi.is_ok();
            }
            i += 1;
        }
    }
    fn avisar(&mut self, pid: u32, entrar: bool, agora: Instant) {
        if !chamar(pid) && entrar && !self.esperas.iter().any(|x| x.pid == pid) {
            self.esperas.push(Espera { pid, vezes: 0, quando: agora, entrando: false });
        }
    }
    fn anotar(&mut self, quer: Option<(u32, u32, u32)>) -> Result<()> {
        unsafe {
            if self.vista.Value.is_null() {
                if quer.is_none() {
                    return Ok(());
                }
                if self.mapa.is_invalid() {
                    self.mapa = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 4096, w!("Local\\LiquidWindows.Pasta"))?;
                }
                self.vista = MapViewOfFile(self.mapa, FILE_MAP_WRITE, 0, 0, 0);
                if self.vista.Value.is_null() {
                    return Err(Error::from_thread());
                }
            }
            std::ptr::write_volatile(self.vista.Value as *mut [u32; 4], quer.map_or([0; 4], |(fosco, cor, luz)| [1, fosco, cor, luz]));
        }
        Ok(())
    }
    fn soltar_gancho(&mut self) {
        if let Some(g) = self.gancho.take() {
            let _ = unsafe { UnhookWinEvent(g) };
        }
        CHEGARAM.with_borrow_mut(|v| v.clear());
    }
}
impl Drop for Pastas {
    fn drop(&mut self) {
        // As janelas voltam sozinhas quando o programa solta o "estou vivo".
        self.soltar_gancho();
        unsafe {
            if !self.vista.Value.is_null() {
                let _ = UnmapViewOfFile(self.vista);
            }
            if !self.mapa.is_invalid() {
                let _ = CloseHandle(self.mapa);
            }
        }
    }
}
fn da_barra() -> Option<u32> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok().map(|h| processo(h.0 as isize))
}

#[cfg(test)]
mod testes {
    use super::tom;

    #[test]
    fn cor_da_pasta_acompanha_o_vidro_sem_perder_o_texto() {
        assert_eq!(tom([1.0, 0.0, 0.0, 0.0]), 0x181A20, "sem forca, o escuro de sempre");
        let [_, r, g, b] = tom([0.0, 0.2, 1.0, 0.8]).to_be_bytes();
        assert!(b > r + 30 && b > g + 20, "azul tem que parecer azul: {r} {g} {b}");
        let claro = tom([1.0, 1.0, 1.0, 1.0]).to_be_bytes();
        assert!(claro[1..].iter().all(|v| *v < 0x50), "branco no maximo ainda deixa ler texto branco: {claro:?}");
    }
}
