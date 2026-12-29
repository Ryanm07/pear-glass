//! O que veio na linha de comando e a versao do Windows.
use std::sync::OnceLock;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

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

/// A versao de verdade: as funcoes comuns mentem para programa sem manifesto.
pub fn windows_build() -> u32 {
    windows::core::link!("ntdll.dll" "system" fn RtlGetVersion(v: *mut OSVERSIONINFOW) -> i32);
    let mut v = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    unsafe { RtlGetVersion(&mut v) };
    v.dwBuildNumber
}
