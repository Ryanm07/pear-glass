//! Janelas que passam atras da barra. Cada uma e vista sozinha, sem a barra nem o vidro na frente,
//! e entra no fundo na posicao real. Janela que nao chega atras da barra nao muda nada.
use crate::{
    captura::{INTERVALO_VIVO, dispositivo, dormir, iniciar, item_da_janela, ritmar, textura_de},
    gpu::{Gpu, Textura},
    janela,
};
use std::{cell::RefCell, time::{Duration, Instant}};
use windows::{
    Graphics::{Capture::*, DirectX::DirectXPixelFormat, SizeInt32},
    Win32::{
        Foundation::*,
        Graphics::{Direct3D11::*, Dwm::*, Gdi::*},
        UI::WindowsAndMessaging::*,
    },
    core::*,
};

/// Capturas ao mesmo tempo, por barra.
const MAXIMO: usize = 4;
/// Espelhos ao todo: eles nunca fecham, entao o pico ficaria para sempre. Passou disso, aparece o papel de parede.
const TETO: usize = 8;
/// Janela em movimento a esta distancia ja comeca a ser capturada, para entrar no vidro sem atraso.
const PREPARO: i32 = 120;
/// Janela do tamanho da tela costuma esconder a barra logo em seguida: so captura se ela ficar.
const CHEIA: Duration = Duration::from_millis(500);
/// Depois de trocar a janela de um espelho, as imagens que chegam antes disto ainda podem ser da outra.
const TROCA: Duration = Duration::from_millis(60);
/// Depois que a janela sai, espera isto antes de por a captura dela para dormir.
const DESCANSO: f32 = 0.6;

/// Janelas comuns na tela, da frente para o fundo.
pub fn abertas() -> Vec<(isize, RECT)> {
    unsafe extern "system" fn uma(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let v = &mut *(l.0 as *mut Vec<(isize, RECT)>);
            let estilo = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
            // Camadas invisiveis de jogo e gravador sao "transparentes" ao clique.
            if !IsWindowVisible(h).as_bool()
                || IsIconic(h).as_bool()
                || estilo.contains(WS_EX_TOOLWINDOW)
                || estilo.contains(WS_EX_TRANSPARENT)
            {
                return true.into();
            }
            let mut escondida = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut escondida as *mut u32 as _, 4);
            let mut classe = [0u16; 64];
            let n = GetClassNameW(h, &mut classe) as usize;
            let classe = String::from_utf16_lossy(&classe[..n]);
            // As dicas, os menus, a camada das miniaturas, o menu Iniciar e a busca ficam na frente do vidro, nunca atras.
            if escondida != 0 || matches!(classe.as_str(), "Progman" | "WorkerW" | "ControlCenterWindow" | "TopLevelWindowForOverflowXamlIsland" | "Shell_InputSwitchTopLevelWindow" | "Xaml_WindowedPopupClass" | "Microsoft.UI.Content.PopupWindowSiteBridge" | "XamlExplorerHostIslandWindow" | "Windows.UI.Core.CoreWindow") {
                return true.into();
            }
            // Sem a moldura invisivel que o Windows poe em volta.
            let mut r = RECT::default();
            let tam = size_of::<RECT>() as u32;
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as _, tam).is_ok() {
                v.push((h.0 as isize, r));
            }
        }
        true.into()
    }
    let mut v = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(uma), LPARAM(&mut v as *mut Vec<(isize, RECT)> as isize));
    }
    v
}

/// Janelas que valem para uma barra, da frente para o fundo.
fn candidatas(abertas: &[(isize, RECT)], barra: &RECT, folga: i32) -> Vec<(isize, RECT)> {
    let mut v: Vec<(isize, RECT)> = Vec::new();
    for (h, r) in abertas {
        // Maximizada termina exatamente onde a barra comeca: nao esta atras dela.
        if r.bottom <= barra.top - folga || r.top >= barra.bottom || r.right <= barra.left || r.left >= barra.right {
            continue;
        }
        // Escondida atras de outra que ja entrou.
        let (e, d, b) = (r.left.max(barra.left), r.right.min(barra.right), r.bottom.min(barra.bottom));
        if v.iter().any(|(_, x)| x.left <= e && x.right >= d && x.top <= r.top.max(barra.top) && x.bottom >= b) {
            continue;
        }
        v.push((*h, *r));
        if v.len() == MAXIMO {
            break;
        }
    }
    v
}

/// Um espelho por janela que esta atras de algum vidro, dividido entre todos os vidros. Mostra a janela pela metade
/// e nunca fecha: quando ela sai de tras ele dorme, e depois serve para outra. Cada captura nova, e cada mudanca
/// de tamanho, prenderia mais memoria da placa para sempre.
struct Janela {
    /// 0 = nenhuma.
    id: isize,
    /// Janela nossa, fora da tela, com a miniatura da outra dentro.
    casa: HWND,
    mini: Option<isize>,
    pool: Direct3D11CaptureFramePool,
    sessao: GraphicsCaptureSession,
    /// Tamanho do espelho. A janela pode ocupar so o canto de cima.
    tam: SizeInt32,
    /// Tamanho de verdade da janela.
    dela: (i32, i32),
    guardada: Option<ID3D11Texture2D>,
    /// Quando trocou de janela, e se ja veio imagem desta.
    desde: Instant,
    certa: bool,
    /// Copia da ultima imagem, so enquanto alguem usa.
    imagem: Option<Textura>,
    /// Sobe a cada imagem nova: cada vidro sabe se ja viu.
    versao: u32,
    visto: Instant,
    dorme: bool,
}

thread_local!(static JANELAS: RefCell<Vec<Janela>> = const { RefCell::new(Vec::new()) });

fn metade(v: i32) -> i32 {
    (v + 1) / 2
}

impl Janela {
    fn nova(gpu: &Gpu, id: isize, dela: (i32, i32), avisar: HWND, msg: u32) -> Result<Self> {
        let tam = com_folga(id, dela);
        // Longe de qualquer monitor.
        let casa = janela::vidro(RECT { left: -30_000, top: 0, right: -30_000 + tam.Width, bottom: tam.Height })?;
        let faz = || {
            let mini = mostrar(casa, id, dela)?;
            unsafe {
                let _ = ShowWindow(casa, SW_SHOWNOACTIVATE);
            }
            iniciar(gpu, &item_da_janela(casa)?, tam, avisar, msg, INTERVALO_VIVO).map(|s| (mini, s))
        };
        let (mini, (pool, sessao)) = faz().inspect_err(|_| {
            let _ = unsafe { DestroyWindow(casa) };
        })?;
        let agora = Instant::now();
        Ok(Self { id, casa, mini: Some(mini), pool, sessao, tam, dela, guardada: None, desde: agora, certa: false, imagem: None, versao: 0, visto: agora, dorme: false })
    }
    /// Passa a mostrar outra janela.
    fn assumir(&mut self, gpu: &Gpu, id: isize, dela: (i32, i32)) -> Result<()> {
        self.largar();
        self.crescer(gpu, id, dela)?;
        self.mini = Some(mostrar(self.casa, id, dela)?);
        (self.id, self.dela, self.desde, self.certa) = (id, dela, Instant::now(), false);
        if std::mem::take(&mut self.dorme) {
            ritmar(&self.sessao, INTERVALO_VIVO);
        }
        Ok(())
    }
    fn largar(&mut self) {
        if let Some(m) = self.mini.take() {
            let _ = unsafe { DwmUnregisterThumbnail(m) };
        }
        // A guardada ainda e da janela de antes, e pode ser menor que a proxima.
        (self.id, self.imagem, self.guardada) = (0, None, None);
    }
    /// So cresce, nunca encolhe.
    fn crescer(&mut self, gpu: &Gpu, id: isize, dela: (i32, i32)) -> Result<()> {
        if metade(dela.0) <= self.tam.Width && metade(dela.1) <= self.tam.Height {
            return Ok(());
        }
        let n = com_folga(id, dela);
        let tam = SizeInt32 { Width: n.Width.max(self.tam.Width), Height: n.Height.max(self.tam.Height) };
        unsafe { SetWindowPos(self.casa, None, 0, 0, tam.Width, tam.Height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)? };
        self.pool.Recreate(&dispositivo(gpu)?, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, tam)?;
        self.tam = tam;
        Ok(())
    }
    fn medir(&mut self, gpu: &Gpu, dela: (i32, i32)) {
        if dela != self.dela && self.crescer(gpu, self.id, dela).is_ok() {
            if let Some(m) = self.mini {
                let _ = ajeitar(m, dela);
            }
            self.dela = dela;
        }
    }

    fn receber(&mut self, gpu: &Gpu) {
        let mut veio = false;
        while let Ok(q) = self.pool.TryGetNextFrame() {
            if let Ok(t) = textura_de(&q) {
                self.guardada = Some(t);
                veio = true;
                if self.certa && !self.dorme {
                    let _ = self.copiar(gpu);
                }
            }
            // Sempre: preso, ele seria o unico lugar da fila.
            let _ = q.Close();
        }
        if veio {
            self.amadurecer(gpu);
        }
    }
    /// Logo depois da troca ainda chega imagem da janela de antes. Passado esse tempo, a ultima que veio e desta.
    fn amadurecer(&mut self, gpu: &Gpu) {
        if !self.certa && self.id != 0 && self.guardada.is_some() && self.desde.elapsed() > TROCA {
            self.certa = true;
            let _ = self.copiar(gpu);
        }
    }
    fn copiar(&mut self, gpu: &Gpu) -> Result<()> {
        let Some(tex) = &self.guardada else { return Ok(()) };
        // Pelo tamanho da propria imagem: logo depois de crescer ainda chega uma do tamanho antigo.
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut d) };
        let tam = (metade(self.dela.0).clamp(0, d.Width as i32) as u32, metade(self.dela.1).clamp(0, d.Height as i32) as u32);
        if tam.0 == 0 || tam.1 == 0 {
            return Ok(());
        }
        if self.imagem.as_ref().is_none_or(|t| t.tam != tam) {
            self.imagem = Some(gpu.textura_lisa(tam.0, tam.1)?);
        }
        unsafe {
            gpu.ctx.CopySubresourceRegion(&self.imagem.as_ref().unwrap().tex, 0, 0, 0, 0, tex, 0, Some(&D3D11_BOX { left: 0, top: 0, front: 0, right: tam.0, bottom: tam.1, back: 1 }));
        }
        self.versao += 1;
        Ok(())
    }

    fn acordar(&mut self, gpu: &Gpu) {
        self.visto = Instant::now();
        if std::mem::take(&mut self.dorme) {
            ritmar(&self.sessao, INTERVALO_VIVO);
            if self.certa {
                let _ = self.copiar(gpu);
            }
        }
        self.amadurecer(gpu);
    }
}

fn mostrar(casa: HWND, id: isize, dela: (i32, i32)) -> Result<isize> {
    let h = HWND(id as _);
    // Janela que pede para nao ser gravada continua fora do vidro.
    let mut protegida = 0u32;
    if unsafe { GetWindowDisplayAffinity(h, &mut protegida) }.is_ok() && protegida != 0 {
        return Err(E_ACCESSDENIED.into());
    }
    let m = unsafe { DwmRegisterThumbnail(casa, h)? };
    ajeitar(m, dela).inspect_err(|_| {
        let _ = unsafe { DwmUnregisterThumbnail(m) };
    })?;
    Ok(m)
}
fn ajeitar(mini: isize, dela: (i32, i32)) -> Result<()> {
    unsafe {
        DwmUpdateThumbnailProperties(mini, &DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: RECT { left: 0, top: 0, right: metade(dela.0), bottom: metade(dela.1) },
            opacity: 255, fVisible: true.into(), ..Default::default()
        })
    }
}

fn tela_de(id: isize) -> RECT {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(HWND(id as _), MONITOR_DEFAULTTONEAREST), &mut m);
    }
    m.rcMonitor
}
/// Metade da tela onde a janela esta, para nao precisar crescer de novo.
fn com_folga(id: isize, dela: (i32, i32)) -> SizeInt32 {
    let t = tela_de(id);
    SizeInt32 { Width: metade(dela.0.max(t.right - t.left)), Height: metade(dela.1.max(t.bottom - t.top)) }
}
fn tela_cheia(id: isize, r: &RECT) -> bool {
    let t = tela_de(id);
    r.left <= t.left && r.top <= t.top && r.right >= t.right && r.bottom >= t.bottom
}

impl Drop for Janela {
    fn drop(&mut self) {
        self.largar();
        let _ = self.sessao.Close();
        let _ = self.pool.Close();
        unsafe {
            let _ = DestroyWindow(self.casa);
        }
    }
}

/// Pega as imagens que chegaram. Uma vez por volta, para todos os vidros.
pub fn receber(gpu: &Gpu) {
    JANELAS.with_borrow_mut(|v| v.iter_mut().for_each(|j| j.receber(gpu)));
}
/// De vez em quando: poe para dormir quem ninguem usa e solta as janelas que nao existem mais.
pub fn cuidar(gpu: &Gpu) {
    JANELAS.with_borrow_mut(|v| {
        let mut soltou = false;
        for j in v {
            if !j.dorme && j.visto.elapsed() > Duration::from_secs_f32(DESCANSO) {
                soltou |= j.imagem.take().is_some();
                j.dorme = true;
                if !dormir(&j.sessao) {
                    // Este Windows nao muda o ritmo: sem nada para mostrar o espelho fica parado.
                    j.largar();
                }
            }
            let mut r = RECT::default();
            let h = HWND(j.id as _);
            // Jogo em tela cheia fica sem espelho nenhum: ele atrapalharia a apresentacao direta dele.
            if j.id != 0 && (!unsafe { IsWindow(Some(h)) }.as_bool() || j.dorme && unsafe { GetWindowRect(h, &mut r) }.is_ok() && tela_cheia(j.id, &r)) {
                soltou |= j.imagem.is_some();
                j.largar();
                j.dorme = true;
                dormir(&j.sessao);
            }
        }
        if soltou {
            gpu.liberar();
        }
    });
}
/// O dispositivo vai embora: nada pode sobrar dele.
pub fn soltar() {
    JANELAS.with_borrow_mut(Vec::clear);
}

#[derive(Default)]
pub struct Atras {
    /// Onde esta cada janela que interessa agora.
    lugares: Vec<(isize, RECT)>,
    /// Versao da imagem de cada uma que este vidro ja mostrou.
    vistas: Vec<(isize, u32)>,
    /// Janela do tamanho da tela que acabou de aparecer.
    cheia: Option<(isize, Instant)>,
    /// Ha quanto tempo nao ha janela nenhuma.
    fora: f32,
    /// As que estao mesmo atras da barra, da frente para o fundo.
    ordem: Vec<isize>,
    recusadas: Vec<isize>,
    junto: Option<Textura>,
    /// Algo mudou desde a ultima mistura. Mexer o ponteiro redesenha o vidro, mas nao o que esta atras dele.
    mudou: bool,
}

impl Atras {
    /// Devolve se o que aparece no vidro mudou.
    #[allow(clippy::too_many_arguments)]
    pub fn seguir(&mut self, gpu: &Gpu, barra: &RECT, abertas: Option<&[(isize, RECT)]>, movendo: bool, avisar: HWND, msg: u32, dt: f32) -> bool {
        let abertas = abertas.unwrap_or_default();
        let ordem: Vec<isize> = candidatas(abertas, barra, 0).iter().map(|x| x.0).collect();
        let mut manter = candidatas(abertas, barra, if movendo { PREPARO } else { 0 });
        manter.retain(|x| !self.recusadas.contains(&x.0));
        // Maximizada encosta na barra mas nunca entra atras dela: preparar prenderia memoria da placa a toa.
        manter.retain(|x| ordem.contains(&x.0) || !unsafe { IsZoomed(HWND(x.0 as _)) }.as_bool());
        if !abertas.is_empty() {
            self.recusadas.retain(|x| abertas.iter().any(|a| a.0 == *x));
        }
        let mut mudou = ordem != self.ordem;
        self.ordem = ordem;
        mudou |= manter.iter().any(|(id, r)| self.ordem.contains(id) && self.lugares.iter().any(|l| l.0 == *id && l.1 != *r));
        JANELAS.with_borrow_mut(|v| {
            for (id, r) in &manter {
                let dela = (r.right - r.left, r.bottom - r.top);
                if let Some(j) = v.iter_mut().find(|j| j.id == *id) {
                    j.medir(gpu, dela);
                    j.acordar(gpu);
                } else {
                    if tela_cheia(*id, r) {
                        let desde = self.cheia.filter(|c| c.0 == *id).map_or_else(Instant::now, |c| c.1);
                        self.cheia = Some((*id, desde));
                        if desde.elapsed() < CHEIA {
                            continue;
                        }
                    }
                    let cheio = v.len() >= TETO;
                    // Um vazio serve; senao, o que dorme ha mais tempo.
                    let livre = v.iter_mut().filter(|j| j.dorme).min_by_key(|j| (j.id != 0, j.visto));
                    let deu = match livre {
                        Some(j) => {
                            j.visto = Instant::now();
                            j.assumir(gpu, *id, dela)
                        }
                        None if cheio => continue,
                        None => Janela::nova(gpu, *id, dela, avisar, msg).map(|j| v.push(j)),
                    };
                    // Ha janelas que o Windows nao deixa mostrar: fica o papel de parede.
                    if deu.is_err() {
                        self.recusadas.push(*id);
                    }
                }
            }
        });
        self.fora = if manter.is_empty() { self.fora + dt } else { 0.0 };
        self.lugares = manter;
        mudou |= self.novidade();
        if self.fora > DESCANSO && self.junto.take().is_some() {
            gpu.liberar();
        }
        self.mudou |= mudou;
        mudou
    }

    /// O fundo mudou de tamanho: a mistura de antes nao serve mais.
    pub fn refazer(&mut self) {
        (self.junto, self.mudou) = (None, true);
    }
    /// Chegou papel de parede novo.
    pub fn papel_novo(&mut self) {
        self.mudou = true;
    }

    /// Depois de `receber`: algo novo atras deste vidro?
    pub fn conferir(&mut self) -> bool {
        let mudou = self.novidade();
        self.mudou |= mudou;
        mudou
    }
    /// Alguma janela atras deste vidro tem imagem que ele ainda nao mostrou.
    fn novidade(&mut self) -> bool {
        let agora: Vec<_> = JANELAS.with_borrow(|v| self.ordem.iter().filter_map(|id| v.iter().find(|j| j.id == *id)).map(|j| (j.id, j.versao)).collect());
        let mudou = agora != self.vistas;
        self.vistas = agora;
        mudou
    }

    /// Papel de parede com as janelas por cima. `None` quando nao ha janela atras da barra.
    pub fn compor(&mut self, gpu: &Gpu, papel: &Textura, faixa: &RECT) -> Option<&Textura> {
        JANELAS.with_borrow(|v| {
            let camadas: Vec<_> = self.ordem.iter().rev()
                .filter_map(|id| Some((v.iter().find(|j| j.id == *id)?.imagem.as_ref()?, self.lugares.iter().find(|l| l.0 == *id)?.1)))
                .map(|(t, l)| (t, [(l.left - faixa.left) as f32, (l.top - faixa.top) as f32, (l.right - l.left) as f32, (l.bottom - l.top) as f32]))
                .collect();
            if camadas.is_empty() {
                return None;
            }
            if self.junto.is_none() {
                self.junto = gpu.textura(papel.tam.0, papel.tam.1).ok();
                self.mudou = true;
            }
            let junto = self.junto.as_ref()?;
            if std::mem::take(&mut self.mudou) {
                gpu.compor(junto, papel, &camadas);
            }
            Some(())
        })?;
        self.junto.as_ref()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    const BARRA: RECT = RECT { left: 0, top: 1392, right: 2560, bottom: 1440 };
    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }
    fn ids(a: &[(isize, RECT)], folga: i32) -> Vec<isize> {
        candidatas(a, &BARRA, folga).iter().map(|x| x.0).collect()
    }

    #[test]
    fn so_conta_quem_esta_atras() {
        let a = [
            (1, r(100, 100, 500, 1391)),   // 1 px antes
            (2, r(0, 0, 2560, 1392)),      // maximizada, encosta e nao entra
            (3, r(1000, 200, 1500, 1393)), // entrou 1 px
            (4, r(-900, 0, -10, 1440)),    // outro monitor
        ];
        assert_eq!(ids(&a, 0), vec![3]);
        assert_eq!(ids(&[a[0], a[2]], 120), vec![1, 3]);
    }
    #[test]
    fn a_da_frente_esconde_a_de_tras() {
        let a = [(1, r(0, 500, 2000, 1500)), (2, r(50, 600, 900, 1450)), (3, r(1800, 600, 2300, 1420))];
        assert_eq!(ids(&a, 0), vec![1, 3]);
    }
}
