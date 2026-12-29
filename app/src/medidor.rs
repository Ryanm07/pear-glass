//! Descobre onde estao os icones, o clima e o relogio da barra, pela acessibilidade do Windows.
//! Roda em outra thread: a resposta vem do Explorer e pode demorar.
use crate::barra;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::{Com::*, Variant::VARIANT},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::*,
};

/// Esquerda e direita, em coordenadas da tela, de cada grupo: clima, icones, relogio.
pub type Grupos = [Option<(i32, i32)>; 3];

#[derive(Default)]
struct Comum {
    grupos: Mutex<HashMap<isize, Grupos>>,
    ligado: AtomicBool,
    fim: AtomicBool,
    ja: AtomicBool,
}

pub struct Medidor(Arc<Comum>);

impl Medidor {
    pub fn novo() -> Self {
        let c = Arc::new(Comum::default());
        let x = c.clone();
        thread::spawn(move || {
            let _ = trabalhar(&x);
        });
        Self(c)
    }

    /// Sem ilhas na tela nao ha por que perguntar nada ao Explorer.
    pub fn ligar(&self, sim: bool) {
        self.0.ligado.store(sim, Relaxed);
    }

    /// A barra voltou a aparecer: mede logo, sem esperar a vez.
    pub fn agora(&self) {
        self.0.ja.store(true, Relaxed);
    }

    pub fn grupos(&self, barra: HWND) -> Option<Grupos> {
        self.0.grupos.lock().ok()?.get(&(barra.0 as isize)).copied()
    }
}

impl Drop for Medidor {
    fn drop(&mut self) {
        self.0.fim.store(true, Relaxed);
    }
}

/// Muda quando um programa abre ou fecha janela. Custa quase nada e nao envolve o Explorer.
fn janelas_abertas() -> u64 {
    unsafe extern "system" fn soma(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let dona = GetWindow(h, GW_OWNER).is_ok_and(|d| !d.is_invalid());
            let ferramenta = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            if IsWindowVisible(h).as_bool() && !dona && !ferramenta && GetWindowTextLengthW(h) > 0 {
                let t = &mut *(l.0 as *mut u64);
                // Soma embaralhada: a ordem das janelas nao importa.
                *t = t.wrapping_add((h.0 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            }
        }
        true.into()
    }
    let mut t = 0u64;
    unsafe {
        let _ = EnumWindows(Some(soma), LPARAM(&mut t as *mut u64 as isize));
    }
    t
}

fn trabalhar(c: &Comum) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        if let Ok(u) = uia.cast::<IUIAutomation2>() {
            let _ = u.SetConnectionTimeout(1500);
            let _ = u.SetTransactionTimeout(1500);
        }
        let botoes = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
        // Tudo numa viagem so ao Explorer.
        let pedido = uia.CreateCacheRequest()?;
        pedido.AddProperty(UIA_BoundingRectanglePropertyId)?;
        pedido.AddProperty(UIA_ClassNamePropertyId)?;
        pedido.AddProperty(UIA_AutomationIdPropertyId)?;
        pedido.SetAutomationElementMode(AutomationElementMode_None)?;
        let mut abertas = 0;
        // Depois de uma mudanca mede algumas vezes, porque a barra ainda esta se ajeitando.
        let mut faltam = 0;
        let mut ultima: Option<Instant> = None;
        let mut boas: HashMap<isize, Instant> = HashMap::new();
        while !c.fim.load(Relaxed) {
            thread::sleep(Duration::from_millis(200));
            if !c.ligado.load(Relaxed) {
                ultima = None;
                continue;
            }
            let agora = janelas_abertas();
            if c.ja.swap(false, Relaxed) || agora != abertas || ultima.is_none() {
                abertas = agora;
                faltam = 5;
            }
            // Relogio, clima e icones fixados mudam sem abrir janela.
            if faltam > 0 || ultima.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                faltam = (faltam - 1).max(0);
                ultima = Some(Instant::now());
                let mut novo = HashMap::new();
                for b in barra::nativas() {
                    let chave = b.0 as isize;
                    let lida = medir(&uia, &botoes, &pedido, b).ok();
                    if lida.is_some_and(|g| g[1].is_some()) {
                        boas.insert(chave, Instant::now());
                    }
                    let antes = c.grupos.lock().ok().and_then(|m| m.get(&chave).copied());
                    if let Some(g) = escolher(lida, antes, boas.get(&chave).map(|t| t.elapsed())) {
                        novo.insert(chave, g);
                    }
                }
                if let Ok(mut m) = c.grupos.lock() {
                    *m = novo;
                }
            }
        }
        Ok(())
    }
}

/// Com um menu aberto o Windows esconde a barra da acessibilidade e ela responde vazia, sem nem o botao Iniciar.
/// Isso, ou uma falha passageira, nao desfaz as ilhas; se durar demais, a barra volta a ser inteira.
fn escolher(lida: Option<Grupos>, antes: Option<Grupos>, boa_ha: Option<Duration>) -> Option<Grupos> {
    match lida {
        Some(g) if g[1].is_some() => Some(g),
        _ if boa_ha.is_some_and(|t| t < Duration::from_secs(120)) => antes.or(lida),
        _ => lida,
    }
}

unsafe fn medir(uia: &IUIAutomation, botoes: &IUIAutomationCondition, pedido: &IUIAutomationCacheRequest, b: HWND) -> Result<Grupos> {
    unsafe {
        let achados = uia.ElementFromHandle(b)?.FindAllBuildCache(TreeScope_Descendants, botoes, pedido)?;
        let mut itens = Vec::new();
        for i in 0..achados.Length()? {
            let e = achados.GetElement(i)?;
            let r = e.CachedBoundingRectangle()?;
            itens.push((e.CachedClassName()?.to_string(), e.CachedAutomationId()?.to_string(), r.left, r.right));
        }
        Ok(agrupar(&itens))
    }
}

fn agrupar(itens: &[(String, String, i32, i32)]) -> Grupos {
    let mut g: Grupos = [None; 3];
    for (classe, id, e, d) in itens {
        if d <= e {
            continue; // escondido
        }
        let i = if id == "WidgetsButton" {
            0
        } else if classe.starts_with("SystemTray.") {
            2
        } else if classe.starts_with("Taskbar.") || classe == "ToggleButton" {
            1
        } else {
            continue;
        };
        g[i] = Some(g[i].map_or((*e, *d), |(a, b)| (a.min(*e), b.max(*d))));
    }
    g
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn menu_aberto_nao_desfaz_as_ilhas() {
        let boa: Grupos = [None, Some((900, 1600)), Some((2300, 2544))];
        let vazia: Grupos = [None; 3];
        let s = |n| Some(Duration::from_secs(n));
        assert_eq!(escolher(Some(vazia), Some(boa), s(3)), Some(boa));
        assert_eq!(escolher(None, Some(boa), s(3)), Some(boa));
        assert_eq!(escolher(Some(vazia), Some(boa), s(300)), Some(vazia));
        assert_eq!(escolher(Some(vazia), None, None), Some(vazia));
        let outra: Grupos = [None, Some((800, 1700)), None];
        assert_eq!(escolher(Some(outra), Some(boa), s(1)), Some(outra));
    }
    #[test]
    fn separa_clima_icones_e_relogio() {
        let i = |c: &str, id: &str, e, d| (c.to_string(), id.to_string(), e, d);
        let g = agrupar(&[
            i("ToggleButton", "WidgetsButton", 6, 158),
            i("ToggleButton", "StartButton", 904, 949),
            i("Taskbar.TaskListButtonAutomationPeer", "Appid: x", 1613, 1657),
            i("Taskbar.TaskListButtonAutomationPeer", "Appid: y", 0, 0),
            i("SystemTray.OmniButton", "SystemTrayIcon", 2474, 2544),
            i("SystemTray.NormalButton", "SystemTrayIcon", 2302, 2334),
            i("Outro", "", 1, 2000),
        ]);
        assert_eq!(g, [Some((6, 158)), Some((904, 1657)), Some((2302, 2544))]);
    }
}
