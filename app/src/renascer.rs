//! O Explorer reiniciou: esta copia abre outra e sai. A captura da area de trabalho antiga prende uns 39 MB da
//! placa ate o processo acabar (veja `Captura`), e so um processo novo volta limpo.
use crate::{janela::QUIETO, opcoes};
use std::{process::Command, time::{Duration, Instant}};
use windows::Win32::{Foundation::CloseHandle, System::Threading::*};

const PAI: &str = "--renascer";
const QUEDAS: &str = "--quedas";
const REABRIR: &str = "--reabrir";

/// Os mesmos argumentos desta copia, mais o que a nova precisa saber. Sempre quieta: ninguem pediu a janela.
fn argumentos(atuais: &[String], pid: u32, quedas: &[Duration], reabrir: Option<(i32, i32)>) -> Vec<String> {
    let meus = [PAI, QUEDAS, REABRIR].map(|n| format!("{n}="));
    let mut v: Vec<_> = atuais.iter().filter(|a| *a != QUIETO && !meus.iter().any(|m| a.starts_with(m))).cloned().collect();
    v.push(QUIETO.into());
    v.push(format!("{PAI}={pid}"));
    v.push(format!("{QUEDAS}={}", quedas.iter().map(|d| d.as_millis().to_string()).collect::<Vec<_>>().join(",")));
    v.extend(reabrir.map(|(x, y)| format!("{REABRIR}={x},{y}")));
    v
}
fn numeros<T: std::str::FromStr>(s: &str) -> Vec<T> {
    s.split(',').filter_map(|x| x.parse().ok()).collect()
}

/// Abre a copia nova, que espera esta sair.
pub fn abrir(quedas: &[Duration], reabrir: Option<(i32, i32)>) -> std::io::Result<()> {
    let atuais: Vec<_> = std::env::args().skip(1).collect();
    Command::new(std::env::current_exe()?).args(argumentos(&atuais, std::process::id(), quedas, reabrir)).spawn().map(drop)
}

/// `true` = esta copia veio de outra, que ja saiu (ou demorou demais).
pub fn esperar_pai() -> bool {
    let Some(pid) = opcoes::valor(PAI).and_then(|v| v.parse().ok()) else { return false };
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, 15_000);
            let _ = CloseHandle(h);
        }
    }
    true
}
/// Quedas do Explorer que a copia anterior viu. Sem isto o freio esqueceria tudo a cada troca.
pub fn quedas(nasceu: Instant) -> Vec<Instant> {
    numeros(opcoes::valor(QUEDAS).unwrap_or_default()).into_iter().filter_map(|ms| nasceu.checked_sub(Duration::from_millis(ms))).collect()
}
/// Onde estava a janelinha de ajustes, se estava aberta.
pub fn reabrir() -> Option<(i32, i32)> {
    match numeros(opcoes::valor(REABRIR)?)[..] {
        [x, y] => Some((x, y)),
        _ => None,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_copia_nova_recebe_tudo_uma_vez_so() {
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let s = Duration::from_secs;
        let a = argumentos(&t(&["--registro=C:\\a b"]), 7, &[s(3), s(0)], Some((-20, 40)));
        assert_eq!(a, t(&["--registro=C:\\a b", "--quieto", "--renascer=7", "--quedas=3000,0", "--reabrir=-20,40"]));
        // Na troca seguinte nada se repete nem sobra da anterior.
        assert_eq!(argumentos(&a, 8, &[s(1)], None), t(&["--registro=C:\\a b", "--quieto", "--renascer=8", "--quedas=1000"]));
        assert_eq!(numeros::<u64>("3000,0"), [3000, 0]);
        assert!(numeros::<u64>("").is_empty());
    }
}
