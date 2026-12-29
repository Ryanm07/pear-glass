//! Os icones que sao da propria dock: a logo do Windows, sempre a primeira, e a lupa da busca, que da para tirar.
use super::tipos::App;
use crate::linguas::fala;
use windows::{
    Win32::{Foundation::*, System::{Com::*, Variant::VARIANT}, UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}},
    core::*,
};

/// Nenhum app de verdade comeca assim.
pub const INICIAR: &str = "pear:iniciar";
pub const LUPA: &str = "pear:lupa";
pub const SISTEMA: &str = "pear:sistema";
pub const RELOGIO: &str = "pear:relogio";
pub const IDIOMA: &str = "pear:idioma";

pub fn nosso(id: &str) -> bool {
    id.starts_with("pear:")
}

pub fn app(id: &str, nome: &str, fixado: bool) -> App {
    App { id: id.into(), nome: nome.into(), fixado, janelas: Vec::new(), ativo: false, chama: false }
}
/// As plaquinhas da outra ponta: idioma, internet e som, relogio. Sao de vidro como a dock, e crescidas furavam a borda dela.
pub fn plaquinha(id: &str) -> bool {
    [IDIOMA, SISTEMA, RELOGIO].contains(&id)
}
/// Os da ponta esquerda.
pub fn lista(lupa: bool) -> Vec<App> {
    let mut v = vec![app(INICIAR, fala("Iniciar", "Start"), true)];
    if lupa {
        v.push(app(LUPA, fala("Buscar", "Search"), true));
    }
    v
}

/// O clique no icone. `outra` = a barra do Windows que esta dock substitui, se nao for a do monitor principal.
pub fn clicar(id: &str, outra: Option<HWND>) {
    match id {
        INICIAR => botao(outra, w!("StartButton"), iniciar),
        LUPA => buscar(outra),
        // So a barra principal tem esse botao: o Windows sempre abre os ajustes rapidos nela.
        SISTEMA => atalho(VK_A),
        RELOGIO => botao(outra, w!("SystemTrayIcon"), || atalho(VK_N)),
        _ => {}
    }
}
/// Pelos atalhos o Windows abre tudo no monitor principal. Nos outros, quem abre no lugar certo e o botao da barra dali,
/// que atende mesmo com ela escondida.
fn botao(outra: Option<HWND>, qual: PCWSTR, senao: fn()) {
    let Some(b) = outra.map(|h| h.0 as isize) else { return senao() };
    let qual = qual.0 as usize;
    // A resposta vem do Explorer e pode demorar.
    std::thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return senao();
        }
        if let Err(e) = acionar(HWND(b as _), PCWSTR(qual as _)) {
            // Com o Iniciar aberto o botao some da lista, e ai o recado de sempre fecha ele.
            if !iniciar_na_frente() {
                crate::registrar(&format!("dock: botao da outra barra: {e}"));
            }
            senao();
        }
        CoUninitialize();
    });
}
unsafe fn acionar(barra: HWND, qual: PCWSTR) -> Result<()> {
    unsafe {
        // A barra escondida nao aparece na acessibilidade, mas o conteudo dela, perguntado direto, responde.
        let dentro = FindWindowExW(Some(barra), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), None)?;
        let mut pid = 0;
        GetWindowThreadProcessId(barra, Some(&mut pid));
        // O clique foi nosso: sem isto o Explorer nao poderia trazer o painel para a frente.
        let _ = AllowSetForegroundWindow(pid);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        let cond = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from_wide(qual.as_wide())))?;
        let el = uia.ElementFromHandle(dentro)?.FindFirst(TreeScope_Descendants, &cond)?;
        match el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            Ok(p) => p.Invoke(),
            Err(_) => {
                let p = el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?;
                p.Toggle()?;
                // Na primeira vez o Windows poe o Iniciar na frente mas deixa a janela dele escondida, e em uns 10 ms o botao
                // volta a ficar solto. Perguntado antes disso, ele jura que abriu.
                for _ in 0..8 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    if p.CurrentToggleState()? == ToggleState_Off {
                        return p.Toggle();
                    }
                }
                Ok(())
            }
        }
    }
}
fn iniciar() {
    unsafe {
        // O mesmo recado que a tecla Windows manda para a barra.
        if let Ok(b) = FindWindowW(w!("Shell_TrayWnd"), None) {
            let _ = PostMessageW(Some(b), WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0));
        }
    }
}
/// O menu Iniciar ou a busca esta na frente?
fn iniciar_na_frente() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    let exe = super::apps::processo(pid).1.unwrap_or_default().to_lowercase();
    ["\\startmenuexperiencehost.exe", "\\searchhost.exe"].iter().any(|n| exe.ends_with(n))
}
/// Alguma tecla de texto desceu desde a ultima pergunta?
fn digitou() -> bool {
    // Letras, numeros, teclado numerico e pontuacao. Sem parar na primeira: perguntar tambem zera.
    (0x30..=0x5A).chain(0x60..=0x6F).chain(0xBA..=0xE2).filter(|&k| unsafe { GetAsyncKeyState(k) } != 0).count() > 0
}
/// Win+S poe o campo de digitar na barra, que esta escondida. Pelo Iniciar a busca vem inteira, com o campo em cima:
/// basta digitar alguma coisa, e apagar.
fn buscar(outra: Option<HWND>) {
    let aberto = iniciar_na_frente();
    botao(outra, w!("StartButton"), iniciar);
    if aberto {
        return;
    }
    std::thread::spawn(|| {
        let espera = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
        for _ in 0..60 {
            espera(25);
            if iniciar_na_frente() {
                espera(150);
                digitou();
                if !iniciar_na_frente() {
                    return;
                }
                // Juntos numa vez so, o Iniciar nao chega a trocar para a busca.
                apertar(&[VK_SPACE]);
                espera(120);
                // A pessoa ja comecou a escrever: apagar agora comeria a letra dela.
                if !digitou() && iniciar_na_frente() {
                    apertar(&[VK_BACK]);
                }
                return;
            }
        }
    });
}
/// Os icones que ficavam escondidos na seta da barra: Win+B poe o foco nela. (Pela acessibilidade nao da: ela nao
/// enxerga a barra escondida.)
pub fn escondidos() {
    std::thread::spawn(|| unsafe {
        let espera = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
        let Ok(barra) = FindWindowW(w!("Shell_TrayWnd"), None) else { return };
        // Com o Iniciar ou a busca abertos o Windows nao deixa a barra vir para a frente. Com texto, o primeiro Esc so limpa.
        for _ in 0..3 {
            if !iniciar_na_frente() {
                break;
            }
            apertar(&[VK_ESCAPE]);
            espera(250);
        }
        // Com outro monitor, o Win+B iria para a barra que teve o foco por ultimo.
        let _ = SetForegroundWindow(barra);
        if !(0..20).any(|_| {
            espera(25);
            GetForegroundWindow() == barra
        }) {
            return;
        }
        atalho(VK_B);
        espera(200);
        for _ in 0..30 {
            if GetForegroundWindow() == barra {
                return apertar(&[VK_RETURN]);
            }
            espera(25);
        }
    });
}
/// O menu de administracao do Windows (Win+X).
pub fn menu_do_windows() {
    atalho(VK_X);
}

/// Aperta Windows + tecla.
fn atalho(k: VIRTUAL_KEY) {
    apertar(&[VK_LWIN, k]);
}
/// Aperta as teclas na ordem e solta na ordem contraria.
fn apertar(teclas: &[VIRTUAL_KEY]) {
    let tecla = |k: VIRTUAL_KEY, solta: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if solta { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    let v: Vec<_> = teclas.iter().map(|k| tecla(*k, false)).chain(teclas.iter().rev().map(|k| tecla(*k, true))).collect();
    unsafe {
        SendInput(&v, size_of::<INPUT>() as i32);
    }
}

/// Imagem do icone em BGRA pre-multiplicado, desenhada na hora no tamanho pedido.
pub fn icone(id: &str, n: u32) -> Vec<u8> {
    let pintar: fn(f32, f32, f32) -> ([f32; 3], f32) = if id == INICIAR { logo } else { lupa };
    let t = n as f32;
    let mut px = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            // De -1 a 1, com o tamanho de um pixel junto para suavizar as beiradas.
            let (u, v) = ((x as f32 + 0.5) / t * 2.0 - 1.0, (y as f32 + 0.5) / t * 2.0 - 1.0);
            let um = 2.0 / t;
            let (c, a) = pintar(u, v, um);
            px.extend([c[2], c[1], c[0], 1.0].map(|k| (k * a * 255.0).round() as u8));
        }
    }
    px
}

/// Distancia ate um retangulo de cantos redondos centrado na origem: negativa dentro.
pub fn caixa(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (dx, dy) = (x.abs() - w + r, y.abs() - h + r);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
}
pub fn cobre(d: f32, um: f32) -> f32 {
    (0.5 - d / um).clamp(0.0, 1.0)
}
fn mistura(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// Quatro quadrados azuis, sem nada em volta, como na barra do Windows 11: claros em cima a esquerda, fortes embaixo a direita.
fn logo(x: f32, y: f32, um: f32) -> ([f32; 3], f32) {
    const FORA: f32 = 0.88;
    const VAO: f32 = 0.04;
    let (meio, lado) = ((FORA + VAO) / 2.0, (FORA - VAO) / 2.0);
    let t = ((x + y) / (4.0 * FORA) + 0.5).clamp(0.0, 1.0);
    let (claro, azul, forte) = ([0.50, 0.87, 1.0], [0.24, 0.77, 1.0], [0.04, 0.61, 1.0]);
    let cor = if t < 0.5 { mistura(claro, azul, t * 2.0) } else { mistura(azul, forte, t * 2.0 - 1.0) };
    (cor, cobre(caixa(x.abs() - meio, y.abs() - meio, lado, lado, 0.04), um))
}
/// Lupa escura num fundo claro.
fn lupa(x: f32, y: f32, um: f32) -> ([f32; 3], f32) {
    let chao = mistura([0.98, 0.98, 0.99], [0.80, 0.82, 0.86], (y + 1.0) / 2.0);
    let (cx, cy, r, g) = (-0.10, -0.10, 0.34, 0.075);
    let aro = ((x - cx).hypot(y - cy) - r).abs() - g;
    // O cabo: um segmento de 45 graus com as pontas redondas.
    let (ini, fim) = (cx + r * 0.7071 + 0.03, 0.47);
    let t = ((x + y) / 2.0).clamp(ini, fim);
    let cabo = (x - t).hypot(y - t) - g * 1.15;
    (mistura(chao, [0.20, 0.22, 0.27], cobre(aro.min(cabo), um)), cobre(caixa(x, y, 1.0, 1.0, 0.45), um))
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn icones_no_formato_certo() {
        // A lupa enche a plaquinha; a logo sao so os quatro quadrados, com o vao entre eles e a volta vazios.
        for (id, pontos) in [(INICIAR, [0, 0, 0, 255, 255]), (LUPA, [0, 255, 255, 255, 255])] {
            let px = icone(id, 80);
            assert_eq!(px.len(), 80 * 80 * 4);
            let a = |x: usize, y: usize| px[(y * 80 + x) * 4 + 3];
            assert_eq!([a(0, 0), a(40, 0), a(40, 40), a(20, 20), a(60, 60)], pontos);
            // Pre-multiplicado: nenhuma cor passa do alfa.
            assert!(px.chunks_exact(4).all(|p| p[..3].iter().all(|c| *c <= p[3])));
        }
    }
    #[test]
    fn a_logo_vem_primeiro_e_a_lupa_sai() {
        assert_eq!(lista(true).iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [INICIAR, LUPA]);
        assert_eq!(lista(false).len(), 1);
    }
}
