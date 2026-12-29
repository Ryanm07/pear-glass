//! Janela invisivel que recebe o mouse no lugar do vidro. Cobre so a dock: em volta, o clique e de quem esta atras.
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::ClientToScreen,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::{ReleaseCapture, SetCapture}, WindowsAndMessaging::*},
    },
    core::*,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Gesto {
    Apertou,
    Soltou,
    Direito,
    /// Outra janela tomou o mouse com o botao apertado.
    Cancelou,
}
// Cada gesto leva o ponto da tela onde aconteceu: ate o proximo quadro o ponteiro ja pode estar em outro icone.
thread_local!(static GESTOS: RefCell<Vec<(isize, Gesto, POINT)>> = const { RefCell::new(Vec::new()) });

pub struct Entrada {
    pub h: HWND,
    area: RECT,
    visivel: bool,
}

unsafe extern "system" fn ouvir(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let gesto = match m {
        WM_LBUTTONDOWN => Gesto::Apertou,
        WM_LBUTTONUP => Gesto::Soltou,
        WM_RBUTTONUP => Gesto::Direito,
        WM_CAPTURECHANGED if l.0 != h.0 as isize => Gesto::Cancelou,
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => return LRESULT(0),
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    };
    let mut p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
    unsafe {
        let _ = ClientToScreen(h, &mut p);
    }
    GESTOS.with(|g| g.borrow_mut().push((h.0 as isize, gesto, p)));
    // Apertou aqui e soltou fora: precisa saber mesmo assim.
    unsafe {
        match gesto {
            Gesto::Apertou => {
                SetCapture(h);
            }
            Gesto::Soltou => {
                let _ = ReleaseCapture();
            }
            Gesto::Direito | Gesto::Cancelou => {}
        }
    }
    LRESULT(0)
}

impl Entrada {
    pub fn nova() -> Result<Self> {
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let classe = w!("PearGlassDock");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(ouvir), hInstance: inst, lpszClassName: classe, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
            let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, classe, w!("Pear Glass Dock"), WS_POPUP,
                0, 0, 1, 1, None, None, Some(inst), None)?;
            Ok(Self { h, area: RECT::default(), visivel: false })
        }
    }
    /// Os gestos desta janela desde a ultima vez.
    pub fn gestos(&self) -> Vec<(Gesto, POINT)> {
        GESTOS.with(|g| {
            let (meus, outros) = std::mem::take(&mut *g.borrow_mut()).into_iter().partition(|x| x.0 == self.h.0 as isize);
            *g.borrow_mut() = outros;
            let meus: Vec<(isize, Gesto, POINT)> = meus;
            meus.into_iter().map(|x| (x.1, x.2)).collect()
        })
    }
    pub fn contem(&self, p: POINT) -> bool {
        let a = &self.area;
        self.visivel && p.x >= a.left && p.x < a.right && p.y >= a.top && p.y < a.bottom
    }
    pub fn cobrir(&mut self, onde: Option<RECT>) {
        unsafe {
            match onde {
                Some(r) if !self.visivel || r != self.area => {
                    let _ = SetWindowPos(self.h, if self.visivel { None } else { Some(HWND_TOPMOST) }, r.left, r.top, r.right - r.left, r.bottom - r.top,
                        SWP_NOACTIVATE | if self.visivel { SWP_NOZORDER } else { SWP_SHOWWINDOW });
                    (self.area, self.visivel) = (r, true);
                }
                None if self.visivel => {
                    let _ = ShowWindow(self.h, SW_HIDE);
                    self.visivel = false;
                }
                _ => {}
            }
        }
    }
}
impl Drop for Entrada {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.h);
        }
        self.gestos();
    }
}
