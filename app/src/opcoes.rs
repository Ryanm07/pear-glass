//! O que veio na linha de comando, a lingua do Windows e a versao dele.
use std::sync::OnceLock;
use windows::Win32::{Globalization::GetUserDefaultUILanguage, System::SystemInformation::OSVERSIONINFOW};

/// Primeira versao do Windows 11 com a barra que a gente sabe mexer (22H2).
pub const MINIMO: u32 = 22621;

fn todas() -> &'static [String] {
    static A: OnceLock<Vec<String>> = OnceLock::new();
    A.get_or_init(|| std::env::args().skip(1).collect())
}
pub fn tem(nome: &str) -> bool {
    todas().iter().any(|a| a == nome)
}
/// `--nome=valor`
pub fn valor(nome: &str) -> Option<&'static str> {
    todas().iter().find_map(|a| a.strip_prefix(nome)?.strip_prefix('='))
}

fn portugues() -> bool {
    static P: OnceLock<bool> = OnceLock::new();
    *P.get_or_init(|| match valor("--idioma") {
        Some(l) => l.starts_with("pt"),
        // Os 10 bits de baixo dizem a lingua; o resto e o pais.
        None => (unsafe { GetUserDefaultUILanguage() }) & 0x3FF == 0x16,
    })
}
/// Portugues para quem usa o Windows em portugues, ingles para o resto.
pub fn fala(pt: &'static str, en: &'static str) -> &'static str {
    if portugues() { pt } else { en }
}

/// A versao de verdade: as funcoes comuns mentem para programa sem manifesto.
pub fn windows_build() -> u32 {
    windows::core::link!("ntdll.dll" "system" fn RtlGetVersion(v: *mut OSVERSIONINFOW) -> i32);
    let mut v = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    unsafe { RtlGetVersion(&mut v) };
    v.dwBuildNumber
}
