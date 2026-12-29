//! Idioma do teclado: qual esta valendo na janela da frente, quais existem, e a troca.
use std::{cell::RefCell, collections::HashMap};
use windows::{
    Win32::{
        Foundation::*,
        Globalization::*,
        System::Registry::*,
        UI::{Input::KeyboardAndMouse::*, Shell::SHLoadIndirectString, WindowsAndMessaging::*},
    },
    core::*,
};

#[derive(Clone, PartialEq, Debug)]
pub struct Teclado {
    hkl: isize,
    /// "POR", "ENG".
    pub lingua: String,
    /// O que separa dois da mesma lingua: "ABNT2", "INTL", "US".
    pub tipo: String,
    pub nome: String,
}

// Ler do registro uma vez por teclado: isto e perguntado a cada segundo.
thread_local!(static LIDOS: RefCell<HashMap<isize, Teclado>> = RefCell::new(HashMap::new()));

/// Os teclados instalados, sempre na mesma ordem (o Windows poe o ultimo usado na frente).
pub fn lista() -> Vec<Teclado> {
    let mut v = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut v)) }.clamp(0, 32) as usize;
    let mut l: Vec<Teclado> = v[..n].iter().map(|h| ler(h.0 as isize)).collect();
    l.sort_by(|a, b| (&a.nome, a.hkl).cmp(&(&b.nome, b.hkl)));
    l
}
pub fn varios() -> bool {
    unsafe { GetKeyboardLayoutList(None) > 1 }
}
/// O da janela da frente. Com um so instalado nao ha o que mostrar.
pub fn atual() -> Option<Teclado> {
    if !varios() {
        return None;
    }
    unsafe {
        let t = GetWindowThreadProcessId(GetForegroundWindow(), None);
        // Sem janela na frente (0) vale o da nossa propria thread.
        let h = match GetKeyboardLayout(t) {
            h if h.is_invalid() => GetKeyboardLayout(0),
            h => h,
        };
        Some(ler(h.0 as isize))
    }
}
impl Teclado {
    pub fn mesmo(&self, outro: &Teclado) -> bool {
        self.hkl == outro.hkl
    }
    /// Pede para a janela da frente trocar. (O caminho do TSF, ActivateProfile para a sessao, responde ok e nao troca nada.)
    pub fn usar(&self) {
        if let Err(e) = unsafe { PostMessageW(Some(GetForegroundWindow()), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(self.hkl)) } {
            crate::registrar(&format!("teclado: {e}"));
        }
    }
}

fn ler(h: isize) -> Teclado {
    LIDOS.with(|l| l.borrow_mut().entry(h).or_insert_with(|| {
        let lingua = h as u16;
        let codigo = codigo(h, por_id);
        let nome = nome(codigo).or_else(|| local(lingua, LOCALE_SLOCALIZEDDISPLAYNAME)).unwrap_or_default();
        Teclado {
            hkl: h,
            lingua: local(lingua, LOCALE_SISO639LANGNAME2).unwrap_or_default().to_uppercase(),
            tipo: tipo(codigo).map(str::to_owned).or_else(|| local(lingua, LOCALE_SISO3166CTRYNAME)).unwrap_or_default(),
            nome,
        }
    }).clone())
}
/// O codigo do teclado no registro. A metade de cima e ele mesmo, ou, comecando com F, um numero para procurar.
fn codigo(h: isize, procura: impl Fn(u16) -> Option<u32>) -> u32 {
    let cima = (h as u32 >> 16) as u16;
    if cima & 0xF000 == 0xF000 { procura(cima & 0xFFF).unwrap_or(h as u32 & 0xFFFF) } else { cima as u32 }
}
fn tipo(codigo: u32) -> Option<&'static str> {
    Some(match codigo {
        0x0002_0409 => "INTL",
        0x0001_0409 => "DVOR",
        0x0001_0416 => "ABNT2",
        0x0000_0416 => "ABNT",
        _ => return None,
    })
}
const CHAVE: &str = "SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts";

fn texto(chave: &str, valor: PCWSTR) -> Option<String> {
    let mut v = [0u16; 260];
    let mut n = size_of_val(&v) as u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(chave), valor, RRF_RT_REG_SZ, None, Some(v.as_mut_ptr().cast()), Some(&mut n)) };
    r.is_ok().then(|| String::from_utf16_lossy(&v[..(n as usize / 2).saturating_sub(1)]))
}
fn por_id(id: u16) -> Option<u32> {
    let mut k = HKEY::default();
    unsafe {
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(CHAVE), None, KEY_READ, &mut k).ok().ok()?;
        let mut achou = None;
        for i in 0.. {
            let mut v = [0u16; 64];
            let mut n = v.len() as u32;
            if RegEnumKeyExW(k, i, Some(PWSTR(v.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let nome = String::from_utf16_lossy(&v[..n as usize]);
            if texto(&format!("{CHAVE}\\{nome}"), w!("Layout Id")).and_then(|t| u16::from_str_radix(&t, 16).ok()) == Some(id) {
                achou = u32::from_str_radix(&nome, 16).ok();
                break;
            }
        }
        let _ = RegCloseKey(k);
        achou
    }
}
/// O nome que o Windows mostra, na lingua dele.
fn nome(codigo: u32) -> Option<String> {
    let chave = format!("{CHAVE}\\{codigo:08x}");
    let indireto = texto(&chave, w!("Layout Display Name")).and_then(|t| {
        let mut v = [0u16; 260];
        unsafe { SHLoadIndirectString(&HSTRING::from(t), &mut v, None) }.ok()?;
        Some(String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0)?]))
    });
    indireto.filter(|t| !t.is_empty()).or_else(|| texto(&chave, w!("Layout Text")))
}
fn local(lingua: u16, o_que: u32) -> Option<String> {
    let (mut l, mut v) = ([0u16; 85], [0u16; 128]);
    unsafe {
        if LCIDToLocaleName(lingua as u32, Some(&mut l), 0) == 0 {
            return None;
        }
        let n = GetLocaleInfoEx(PCWSTR(l.as_ptr()), o_que, Some(&mut v));
        (n > 1).then(|| String::from_utf16_lossy(&v[..n as usize - 1]))
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn acha_o_codigo_nos_dois_formatos() {
        let nunca = |_| -> Option<u32> { panic!("nao era para procurar") };
        assert_eq!(codigo(0x0409_0409, nunca), 0x409);
        // Portugues com teclado americano.
        assert_eq!(codigo(0x0409_0416, nunca), 0x409);
        assert_eq!(codigo(0xFFFF_FFFF_F001_0409u64 as isize, |id| (id == 1).then_some(0x0002_0409)), 0x0002_0409);
        assert_eq!(codigo(0xF0AA_0416u32 as isize, |_| None), 0x416);
    }
    #[test]
    fn le_os_nomes_do_windows() {
        assert_eq!((por_id(1), por_id(0x10)), (Some(0x0002_0409), Some(0x0001_0416)));
        let t = ler(0xF010_0416u32 as isize);
        assert_eq!((t.lingua.as_str(), t.tipo.as_str()), ("POR", "ABNT2"));
        assert!(!t.nome.is_empty());
        assert_eq!((ler(0x0409_0409).lingua, ler(0x0409_0409).tipo), ("ENG".into(), "US".into()));
    }
}
