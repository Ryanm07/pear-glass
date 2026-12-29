//! `--remover`: fecha o programa e apaga o que ele deixou no computador, menos o proprio executavel.
use crate::{inicio, linguas::fala, tap};
use std::time::{Duration, Instant};
use windows::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    core::*,
};

/// So os arquivos que o programa cria; qualquer outra coisa na pasta fica.
fn nosso(nome: &str) -> bool {
    // Gravacao que ficou pela metade: o nome certo, o numero do processo e ".novo".
    let base = nome.strip_suffix(".novo").and_then(|n| n.rsplit_once('.')).filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).map(|x| x.0);
    let dll = |n: &str| n.strip_prefix("tap-").is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_hexdigit()));
    // A lista da dock grava com ".processo.vez.tmp".
    if let Some(n) = nome.strip_prefix("dock.txt.").and_then(|n| n.strip_suffix(".tmp")) {
        return n.split('.').count() == 2 && n.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    }
    match base {
        Some(b) => matches!(b, "config" | "dock" | "parado") || dll(b),
        None => matches!(nome, "config.txt" | "dock.txt" | "parado.txt" | "registro.txt" | "registro-antigo.txt") || nome.strip_suffix(".dll").is_some_and(dll),
    }
}

pub fn remover() -> Result<()> {
    unsafe {
        let comeco = Instant::now();
        while let Ok(h) = FindWindowW(w!("LiquidWindowsControle"), None) {
            if comeco.elapsed() > Duration::from_secs(10) {
                return Err(Error::new(E_FAIL, fala("O Pear Glass não fechou.", "Pear Glass did not close.")));
            }
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            std::thread::sleep(Duration::from_millis(200));
        }
        inicio::ligar(false);
        let dir = tap::pasta();
        let mut sobrou = false;
        for x in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if nosso(&x.file_name().to_string_lossy()) {
                sobrou |= std::fs::remove_file(x.path()).is_err();
            }
        }
        // So sai se ficou vazia.
        let _ = std::fs::remove_dir(&dir);
        let mut texto = fala("Pronto: o Windows voltou ao normal e o Pear Glass não abre mais sozinho.\n\nAgora é só apagar o PearGlass.exe.",
            "Done: Windows is back to normal and Pear Glass no longer starts by itself.\n\nYou can now delete PearGlass.exe.").to_owned();
        if sobrou {
            texto += &format!("{}\n{}", fala("\n\nO Windows ainda segura um arquivo até você sair da conta. Depois disso, apague a pasta:",
                "\n\nWindows still holds one file until you sign out. After that, delete the folder:"), dir.display());
        }
        MessageBoxW(None, &HSTRING::from(texto), w!("Pear Glass"), MB_ICONINFORMATION);
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::nosso;

    #[test]
    fn so_apaga_o_que_e_do_programa() {
        assert!(["config.txt", "registro.txt", "registro-antigo.txt", "tap-0123.dll", "parado.txt", "dock.txt", "config.812.novo", "dock.txt.812.3.tmp", "tap-0a3f.77.novo"].iter().all(|n| nosso(n)));
        assert!(!["foto.png", "outra.dll", "notas.txt", "tap-manual.txt", "dock.txt.backup", "registro-pessoal.txt", "anotacoes.novo", "carta.12.novo", "tap-minha.dll"].iter().any(|n| nosso(n)));
    }
}
