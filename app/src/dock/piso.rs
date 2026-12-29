//! Janela maximizada, ou encaixada numa metade da tela, para logo acima da dock, como no macOS. So a janela e encurtada:
//! ela continua maximizada para o Windows, e a area livre da tela nao muda (mudar ela tira os icones do lugar).
use std::{collections::{HashMap, HashSet}, time::{Duration, Instant}};
use windows::Win32::{Foundation::*, Graphics::Dwm::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

/// A janela que volta para o tamanho dela mais vezes que isto, dentro de `JANELA`, fica como quer.
const TENTATIVAS: u8 = 3;
const JANELA: Duration = Duration::from_secs(5);
/// O pedido vai sem esperar resposta: so depois disto ele conta como ignorado.
const RESPOSTA: Duration = Duration::from_millis(250);
/// O Windows devolve ao tamanho cheio a maximizada que encolhe menos que isto (duas molduras de 8 pontos).
const MINIMO: f32 = 17.0;

/// Maximizada, a moldura de baixo passa do fim visivel. O Windows so a corta no fim da area livre: aqui em cima ela aparece.
pub const MOLDURA: f32 = 8.0;

/// Onde a janela para com a dock comecando em `dock`.
fn fim(maximizada: bool, dock: i32, livre: &RECT, escala: f32) -> i32 {
    let px = |v: f32| (v * escala).ceil() as i32;
    if dock >= livre.bottom {
        livre.bottom
    } else if maximizada {
        (dock - px(MOLDURA)).min(livre.bottom - px(MINIMO))
    } else {
        dock
    }
}

struct Pedido {
    vezes: u8,
    primeiro: Instant,
    ultimo: Instant,
    recusou: bool,
}

#[derive(Default)]
pub struct Piso {
    pedidos: HashMap<isize, Pedido>,
    /// Quem esta encurtada por causa da dock.
    curtas: HashSet<isize>,
    /// Area livre e fim das janelas na ultima vez, para devolver.
    ultimo: Option<(RECT, i32)>,
}

/// O fim da janela e assunto da dock? Vale para a que o Windows pos ate o fim da area livre e para a que ja foi encurtada,
/// em qualquer tamanho de dock. A que cobre o monitor inteiro (video, jogo) nunca entra.
fn presa(maximizada: bool, r: &RECT, livre: &RECT, fundo: i32) -> bool {
    let perto = |a: i32, b: i32| (a - b).abs() <= 2;
    let lados = if maximizada {
        perto(r.left, livre.left) && perto(r.right, livre.right) && perto(r.top, livre.top)
    } else {
        r.left >= livre.left - 2 && r.right <= livre.right + 2 && r.top >= livre.top - 2
    };
    lados && r.bottom <= livre.bottom + 2 && r.bottom >= fundo - 2
}

fn do_windows(h: HWND) -> Option<bool> {
    unsafe {
        if IsZoomed(h).as_bool() { Some(true) } else { IsWindowArranged(h).as_bool().then_some(false) }
    }
}

/// Leva o fim visivel da janela ate `fim`. `false` = ela nao aceita (aberta como administrador, por exemplo).
fn levar(h: HWND, fim: i32) -> bool {
    unsafe {
        let (mut r, mut v) = (RECT::default(), RECT::default());
        // Lidos juntos agora: a moldura invisivel muda de um programa para outro.
        if GetWindowRect(h, &mut r).is_err() || DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut v as *mut RECT as _, size_of::<RECT>() as u32).is_err() {
            return false;
        }
        // Sem o aviso previo: com ele o Chrome, e tudo que e feito com a base dele, volta na hora ao tamanho cheio.
        SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top + fim - v.bottom, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | SWP_NOSENDCHANGING).is_ok()
    }
}

impl Piso {
    /// Encurta quem precisa e devolve quem esta resolvido, ou quase: a dock nao encolhe por causa dessas.
    /// `dock` e onde ela comeca, e `fundo` o fim que a maior pediria. Com o botao do mouse apertado so observa.
    pub fn cuidar(&mut self, abertas: &[(isize, RECT)], nativa: HWND, livre: &RECT, dock: i32, fundo: i32, escala: f32, apertado: bool, agora: Instant) -> Vec<isize> {
        self.ultimo = Some((*livre, fundo));
        let monitor = unsafe { MonitorFromWindow(nativa, MONITOR_DEFAULTTONEAREST) };
        let mut certas = Vec::new();
        let mut vistas = Vec::new();
        for (id, r) in abertas {
            let h = HWND(*id as _);
            let Some(maximizada) = do_windows(h) else { continue };
            if !presa(maximizada, r, livre, fundo) || unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) } != monitor {
                continue;
            }
            vistas.push(*id);
            let fim = fim(maximizada, dock, livre, escala);
            if fim < livre.bottom - 2 {
                self.curtas.insert(*id);
            }
            if (r.bottom - fim).abs() <= 2 {
                certas.push(*id);
                continue;
            }
            let p = self.pedidos.entry(*id).or_insert(Pedido { vezes: 0, primeiro: agora, ultimo: agora, recusou: false });
            if !p.recusou && !apertado && (p.vezes == 0 || agora - p.ultimo >= RESPOSTA) {
                if agora - p.primeiro > JANELA {
                    (p.vezes, p.primeiro) = (0, agora);
                }
                p.recusou = p.vezes >= TENTATIVAS || !levar(h, fim);
                (p.vezes, p.ultimo) = (p.vezes + 1, agora);
            }
            if !p.recusou {
                certas.push(*id);
            }
        }
        // Minimizou, soltou ou fechou: da proxima vez comeca do zero.
        self.pedidos.retain(|id, _| vistas.contains(id));
        // As que nao aparecem agora (minimizada, outra area de trabalho) continuam na lista.
        self.curtas.retain(|id| vistas.contains(id) || !abertas.iter().any(|a| a.0 == *id) && unsafe { IsWindow(Some(HWND(*id as _))) }.as_bool());
        certas
    }
}
impl Drop for Piso {
    /// Sem dock, as janelas voltam a ir ate onde o Windows deixa.
    fn drop(&mut self) {
        let Some((livre, fundo)) = self.ultimo else { return };
        for id in &self.curtas {
            let h = HWND(*id as _);
            let mut r = RECT::default();
            // A minimizada o proprio Windows recalcula na volta.
            if unsafe { IsIconic(h).as_bool() || DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as _, size_of::<RECT>() as u32).is_err() } {
                continue;
            }
            if r.bottom < livre.bottom - 2 && do_windows(h).is_some_and(|m| presa(m, &r, &livre, fundo)) {
                levar(h, livre.bottom);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    const LIVRE: RECT = RECT { left: 0, top: 0, right: 2560, bottom: 1392 };
    const FUNDO: i32 = 1440 - 113;

    #[test]
    fn so_mexe_em_quem_vai_ate_a_dock() {
        assert!(presa(true, &LIVRE, &LIVRE, FUNDO));
        // Ja encurtada, em qualquer tamanho de dock.
        for fim in [1375, 1351, 1327] {
            assert!(presa(true, &RECT { bottom: fim, ..LIVRE }, &LIVRE, FUNDO), "{fim}");
        }
        // Tela cheia de verdade, outro monitor, e maximizada com altura propria.
        assert!(!presa(true, &RECT { bottom: 1440, ..LIVRE }, &LIVRE, FUNDO));
        assert!(!presa(true, &RECT { left: -1440, right: 0, ..LIVRE }, &LIVRE, FUNDO));
        assert!(!presa(true, &RECT { bottom: 900, ..LIVRE }, &LIVRE, FUNDO));
    }
    #[test]
    fn para_na_dock_ou_no_minimo_que_o_windows_aceita() {
        assert_eq!((fim(true, 1359, &LIVRE, 1.0), fim(false, 1359, &LIVRE, 1.0)), (1351, 1359));
        assert_eq!(fim(true, 1383, &LIVRE, 1.0), 1375);
        assert_eq!(fim(true, 1400, &LIVRE, 1.0), 1392);
    }
    #[test]
    fn encaixada_embaixo_sim_em_cima_nao() {
        assert!(presa(false, &RECT { right: 1280, ..LIVRE }, &LIVRE, FUNDO));
        assert!(presa(false, &RECT { left: 1280, top: 696, ..LIVRE }, &LIVRE, FUNDO));
        assert!(!presa(false, &RECT { right: 1280, bottom: 696, ..LIVRE }, &LIVRE, FUNDO));
    }
}
