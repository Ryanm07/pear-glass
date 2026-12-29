//! Papel de parede ao vivo: captura so a janela da area de trabalho (Progman), que contem o Wallpaper Engine
//! e nunca contem a barra. Nada e gravado nem sai da placa de video.
use crate::{gpu::{Gpu, Textura}, janela, opcoes};
use std::{cell::{Cell, RefCell}, time::{Duration, Instant}};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        RectInt32, SizeInt32,
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::*,
        Graphics::{Direct3D11::*, Dwm::*},
        System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop},
        UI::WindowsAndMessaging::*,
    },
    core::*,
};

/// Ate 30 quadros por segundo: o vidro e desfocado, mais que isso so gastaria placa de video.
pub const INTERVALO_VIVO: i64 = 333_333;
/// Modo economico: uma imagem a cada 5 segundos.
const INTERVALO_LEVE: i64 = 50_000_000;
/// Captura que ninguem esta usando: uma por segundo, so para a imagem guardada nao ficar velha.
const INTERVALO_SONO: i64 = 10_000_000;

/// Quantas vezes menor fica a area de trabalho inteira na imagem do espelho. As barras e a dock ficam do tamanho certo.
const REDUZ: i32 = 2;
/// Depois de mudar o espelho, as imagens que chegam antes disto ainda podem ser do arranjo de antes.
const ASSENTA: Duration = Duration::from_millis(150);
/// Tempo no ritmo cheio depois de mudar o espelho, mesmo no modo economico.
const PRESSA: Duration = Duration::from_secs(1);
/// Se nem assim a imagem veio, insistir so gastaria.
const DESISTE: Duration = Duration::from_secs(20);

/// Uma janela nossa, fora da tela, que mostra so o que o vidro usa: a area de trabalho reduzida no canto de cima e,
/// em volta, as faixas das barras e da dock sem reduzir. Capturar a area de trabalho direto custa duas imagens
/// inteiras dela na placa (78 MB com dois monitores); por aqui custa duas deste tamanho.
struct Espelho {
    janela: HWND,
    mesa: HWND,
    /// Miniaturas do Windows: a primeira e a area de trabalho, depois uma por faixa.
    minis: RefCell<Vec<isize>>,
    /// Onde cada faixa esta na area de trabalho, e o canto dela no espelho.
    faixas: RefCell<Vec<(RECT, POINT)>>,
    tam: Cell<(i32, i32)>,
    mudou: Cell<Instant>,
    /// As faixas ja chegaram neste arranjo.
    prontas: Cell<bool>,
}

/// Onde vai cada faixa e o tamanho do espelho. Faixa em pe fica do lado da area de trabalho reduzida; deitada, embaixo.
fn planta(mesa: (i32, i32), faixas: &[RECT]) -> (Vec<POINT>, (i32, i32)) {
    let menor = ((mesa.0 + REDUZ - 1) / REDUZ, (mesa.1 + REDUZ - 1) / REDUZ);
    let (mut x, mut fundo) = (menor.0, menor.1);
    let mut cantos = vec![POINT::default(); faixas.len()];
    for em_pe in [true, false] {
        for (f, c) in faixas.iter().zip(&mut cantos) {
            let (w, h) = (f.right - f.left, f.bottom - f.top);
            if (h > w) != em_pe {
                continue;
            }
            if em_pe {
                *c = POINT { x, y: 0 };
                x += w;
                fundo = fundo.max(h);
            } else {
                *c = POINT { x: 0, y: fundo };
                fundo += h;
            }
        }
    }
    let larga = faixas.iter().zip(&cantos).map(|(f, c)| c.x + f.right - f.left).max().unwrap_or(0).max(menor.0);
    (cantos, (larga, fundo))
}

impl Espelho {
    fn novo(mesa: HWND, tam_mesa: (i32, i32), origem: POINT, faixas: &[RECT]) -> Result<Self> {
        unsafe {
            let (_, tam) = planta(tam_mesa, faixas);
            // Sobra para a dock maior ou noutro lado caber sem crescer.
            let tam = (tam.0, tam.1 + 64);
            // Longe de qualquer monitor.
            let (x, y) = (origem.x - 20_000, origem.y);
            let janela = janela::vidro(RECT { left: x, top: y, right: x + tam.0, bottom: y + tam.1 })?;
            let e = Self { janela, mesa, minis: RefCell::default(), faixas: RefCell::default(), tam: Cell::new(tam), mudou: Cell::new(Instant::now()), prontas: Cell::new(false) };
            let _ = ShowWindow(janela, SW_SHOWNOACTIVATE);
            e.montar(tam_mesa, origem, faixas)?;
            Ok(e)
        }
    }
    /// Uma miniatura por pedaco. As antigas saem depois, para nunca ficar sem imagem.
    fn montar(&self, mesa: (i32, i32), origem: POINT, faixas: &[RECT]) -> Result<()> {
        let (cantos, tam) = planta(mesa, faixas);
        // Cada mudanca de tamanho prende mais uma imagem na placa: so cresce, e a de um lado da dock quase sempre serve nos outros.
        let antes = self.tam.get();
        let tam = (tam.0.max(antes.0), tam.1.max(antes.1));
        let mut novas = Vec::new();
        let r = (|| unsafe {
            if tam != self.tam.replace(tam) {
                SetWindowPos(self.janela, None, 0, 0, tam.0, tam.1, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)?;
            }
            let mut mostrar = |de: RECT, para: RECT| -> Result<()> {
                let m = DwmRegisterThumbnail(self.janela, self.mesa)?;
                novas.push(m);
                DwmUpdateThumbnailProperties(m, &DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                    rcDestination: para, rcSource: de, opacity: 255, fVisible: true.into(), ..Default::default()
                })
            };
            mostrar(RECT { left: 0, top: 0, right: mesa.0, bottom: mesa.1 }, RECT { left: 0, top: 0, right: mesa.0 / REDUZ, bottom: mesa.1 / REDUZ })?;
            for (f, c) in faixas.iter().zip(&cantos) {
                let (w, h) = (f.right - f.left, f.bottom - f.top);
                let (x, y) = (f.left - origem.x, f.top - origem.y);
                mostrar(RECT { left: x, top: y, right: x + w, bottom: y + h }, RECT { left: c.x, top: c.y, right: c.x + w, bottom: c.y + h })?;
            }
            Ok(())
        })();
        let velhas = self.minis.replace(novas);
        velhas.into_iter().for_each(|m| drop(unsafe { DwmUnregisterThumbnail(m) }));
        self.faixas.replace(faixas.iter().copied().zip(cantos).collect());
        self.mudou.set(Instant::now());
        self.prontas.set(false);
        r
    }
    /// Papel de parede parado nao manda outra imagem sozinho: mexe no espelho para vir uma.
    fn cutucar(&self) {
        for opacity in [254, 255] {
            for m in &*self.minis.borrow() {
                let _ = unsafe { DwmUpdateThumbnailProperties(*m, &DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_OPACITY, opacity, ..Default::default() }) };
            }
            unsafe {
                let _ = DwmFlush();
            }
        }
    }
    /// A faixa inteira que contem este pedaco, e o canto dele no espelho.
    fn faixa(&self, p: &RECT) -> Option<POINT> {
        self.faixas.borrow().iter().find(|(f, _)| p.left >= f.left && p.top >= f.top && p.right <= f.right && p.bottom <= f.bottom)
            .map(|(f, c)| POINT { x: c.x + p.left - f.left, y: c.y + p.top - f.top })
    }
}
impl Drop for Espelho {
    fn drop(&mut self) {
        self.minis.take().into_iter().for_each(|m| drop(unsafe { DwmUnregisterThumbnail(m) }));
        unsafe {
            let _ = DestroyWindow(self.janela);
        }
    }
}

/// O Windows prende para sempre na placa a primeira imagem de cada captura iniciada (39 MB na area de trabalho,
/// medido no 26300), feche como fechar. Por isso ela nasce uma vez e, sem uso, dorme em vez de fechar.
pub struct Captura {
    pool: Direct3D11CaptureFramePool,
    sessao: GraphicsCaptureSession,
    origem: POINT,
    tam: (i32, i32),
    ao_vivo: Cell<bool>,
    dorme: Cell<bool>,
    /// Ja esta no ritmo do modo economico.
    leve: Cell<bool>,
    ultima: Cell<Option<Instant>>,
    /// Ultima imagem, que continua valendo depois de devolvida.
    guardada: RefCell<Option<ID3D11Texture2D>>,
    /// Sem ele (Windows que nao deixou) a captura e da area de trabalho inteira.
    espelho: Option<Espelho>,
}

/// Lugar nenhum: quem esta escondido nao gasta copia na placa.
pub const FORA: RECT = RECT { left: -1_000_000, top: -1_000_000, right: -999_999, bottom: -999_999 };

/// Pedaco da area de trabalho que uma barra precisa, em coordenadas da tela.
pub struct Pedaco<'a> {
    pub area: RECT,
    pub destino: &'a Textura,
    /// Ainda nao recebeu nenhuma imagem.
    pub vazio: bool,
}

pub fn item_da_janela(h: HWND) -> Result<GraphicsCaptureItem> {
    unsafe { factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(h) }
}

pub fn dispositivo(gpu: &Gpu) -> Result<IDirect3DDevice> {
    unsafe { CreateDirect3D11DeviceFromDXGIDevice(&gpu.dxgi)?.cast() }
}

/// Comeca a capturar; cada imagem nova manda `msg` para `avisar`.
pub fn iniciar(gpu: &Gpu, item: &GraphicsCaptureItem, tam: SizeInt32, avisar: HWND, msg: u32, intervalo: i64)
    -> Result<(Direct3D11CaptureFramePool, GraphicsCaptureSession)> {
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&dispositivo(gpu)?, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, tam)?;
    let sessao = pool.CreateCaptureSession(item)?;
    let _ = sessao.SetIsBorderRequired(false);
    let _ = sessao.SetIsCursorCaptureEnabled(false);
    // So existe do 24H2 em diante. Antes disso quem segura o ritmo e o laco principal.
    if !opcoes::tem("--sem-ritmo") {
        let _ = sessao.SetMinUpdateInterval(TimeSpan { Duration: intervalo });
    }
    let alvo = avisar.0 as isize;
    pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
        unsafe {
            let _ = PostMessageW(Some(HWND(alvo as _)), msg, WPARAM(0), LPARAM(0));
        }
        Ok(())
    }))?;
    sessao.StartCapture()?;
    if opcoes::valor("--registro").is_some() {
        crate::registrar(&format!("captura nova: {}x{}", tam.Width, tam.Height));
    }
    Ok((pool, sessao))
}

/// Muda o ritmo de uma captura em andamento. So existe do 24H2 em diante.
pub fn ritmar(sessao: &GraphicsCaptureSession, intervalo: i64) -> bool {
    !opcoes::tem("--sem-ritmo") && sessao.SetMinUpdateInterval(TimeSpan { Duration: intervalo }).is_ok()
}
pub fn dormir(sessao: &GraphicsCaptureSession) -> bool {
    ritmar(sessao, INTERVALO_SONO)
}
pub fn textura_de(q: &Direct3D11CaptureFrame) -> Result<ID3D11Texture2D> {
    unsafe { q.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface() }
}

/// A janela que mostra o papel de parede.
fn area_de_trabalho() -> Result<HWND> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None)?;
        // Antes do 24H2 o papel animado (Wallpaper Engine) mora numa janela irma, logo atras da dos icones.
        if opcoes::windows_build() < 26100 {
            let icones = |h| FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok();
            let mut h = None;
            while let Ok(x) = FindWindowExW(None, h, w!("WorkerW"), None) {
                h = Some(x);
                if icones(x)
                    && let Ok(papel) = FindWindowExW(None, h, w!("WorkerW"), None)
                    && IsWindowVisible(papel).as_bool()
                {
                    return Ok(papel);
                }
            }
        }
        Ok(progman)
    }
}

impl Captura {
    /// `faixas` = o que precisa vir sem reduzir.
    pub fn nova(gpu: &Gpu, avisar: HWND, msg: u32, ao_vivo: bool, faixas: &[RECT]) -> Result<Self> {
        unsafe {
            let progman = area_de_trabalho()?;
            let mut r = RECT::default();
            GetWindowRect(progman, &mut r)?;
            let origem = POINT { x: r.left, y: r.top };
            let mesa = (r.right - r.left, r.bottom - r.top);
            let espelho = if opcoes::tem("--sem-espelho") { None } else {
                Espelho::novo(progman, mesa, origem, faixas).inspect_err(|e| crate::registrar(&format!("espelho: {e}"))).ok()
            };
            let item = item_da_janela(espelho.as_ref().map_or(progman, |e| e.janela))?;
            let tam = item.Size()?;
            let direta = espelho.is_none();
            // O espelho comeca no ritmo cheio; `acordar` poe no certo quando ele assenta.
            let (pool, sessao) = iniciar(gpu, &item, tam, avisar, msg, if ao_vivo || espelho.is_some() { INTERVALO_VIVO } else { INTERVALO_LEVE })?;
            Ok(Self { espelho, pool, sessao, origem, tam: if direta { (tam.Width, tam.Height) } else { mesa }, ao_vivo: Cell::new(ao_vivo), dorme: Cell::new(false), leve: Cell::new(false), ultima: Cell::new(None), guardada: RefCell::new(None) })
        }
    }

    /// As barras ou a dock mudaram de lugar: refaz o espelho, sem recomecar a captura.
    pub fn arranjar(&self, gpu: &Gpu, faixas: &[RECT]) {
        let Some(e) = &self.espelho else { return };
        if e.faixas.borrow().iter().map(|f| &f.0).eq(faixas) {
            return;
        }
        let antes = e.tam.get();
        if let Err(x) = e.montar(self.tam, self.origem, faixas) {
            crate::registrar(&format!("espelho: {x}"));
        }
        let (w, h) = e.tam.get();
        if (w, h) != antes
            && let Ok(d) = dispositivo(gpu)
        {
            let _ = self.pool.Recreate(&d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, SizeInt32 { Width: w, Height: h });
        }
        ritmar(&self.sessao, INTERVALO_VIVO);
        self.leve.set(false);
    }
    /// Ninguem precisa de imagem agora. `false` = este Windows nao deixa mudar o ritmo, e so resta fechar.
    pub fn dormir(&self) -> bool {
        if !self.dorme.get() {
            self.dorme.set(dormir(&self.sessao));
        }
        self.dorme.get()
    }
    /// Volta ao ritmo pedido. `true` = estava dormindo.
    pub fn acordar(&self, ao_vivo: bool) -> bool {
        let dormia = self.dorme.replace(false);
        if dormia || self.ao_vivo.replace(ao_vivo) != ao_vivo {
            self.ao_vivo.set(ao_vivo);
            ritmar(&self.sessao, if ao_vivo { INTERVALO_VIVO } else { INTERVALO_LEVE });
            self.leve.set(!ao_vivo);
        }
        if let Some(e) = &self.espelho {
            let faz = e.mudou.get().elapsed();
            if !e.prontas.get() && faz > ASSENTA && faz < DESISTE {
                e.cutucar();
            } else if !ao_vivo && e.prontas.get() && faz > PRESSA && !self.leve.replace(true) {
                ritmar(&self.sessao, INTERVALO_LEVE);
            }
        }
        dormia
    }
    pub fn dormindo(&self) -> bool {
        self.dorme.get()
    }
    pub fn tem_imagem(&self) -> bool {
        self.guardada.borrow().is_some()
    }
    pub fn chegou_depois(&self, t: Instant) -> bool {
        self.ultima.get().is_some_and(|u| u > t)
    }
    /// Esvazia a fila sem desenhar nada.
    pub fn guardar(&self) {
        while let Ok(q) = self.pool.TryGetNextFrame() {
            if let Ok(t) = textura_de(&q) {
                self.guardada.replace(Some(t));
            }
            let _ = q.Close();
            self.ultima.set(Some(Instant::now()));
        }
    }

    /// No modo economico, quanto falta para aceitar outra imagem. Quem ainda nao tem nenhuma nao espera.
    pub fn falta(&self, agora: Instant, vazio: bool) -> Option<Duration> {
        let t = self.ultima.get().filter(|_| !self.ao_vivo.get() && !vazio && self.espelho.as_ref().is_none_or(|e| e.prontas.get()))?;
        Duration::from_nanos(INTERVALO_LEVE as u64 * 100 - 200_000_000).checked_sub(agora - t).filter(|d| !d.is_zero())
    }

    /// Papel de parede sem movimento, ou modo economico: uma imagem nova demora uns 100 ms para vir.
    pub fn parada(&self, agora: Instant) -> bool {
        self.ultima.get().is_some_and(|t| !self.ao_vivo.get() || agora - t > Duration::from_secs(2))
    }

    /// Copia para cada barra so a faixa dela. Devolve quais mudaram de verdade.
    pub fn receber(&self, gpu: &Gpu, pedacos: &[Pedaco]) -> Vec<bool> {
        let mut mudou = vec![false; pedacos.len()];
        while let Ok(q) = self.pool.TryGetNextFrame() {
            if let Ok(tex) = textura_de(&q) {
                // O Windows diz quais areas mudaram; se nao disser, vale tudo.
                let sujas: Option<Vec<_>> = q.DirtyRegions().ok().map(|v| v.into_iter().collect());
                let estreia = self.espelho.as_ref().is_some_and(|e| {
                    // Imagem com outro tamanho ainda e do arranjo de antes.
                    let certo = q.ContentSize().is_ok_and(|t| (t.Width, t.Height) == e.tam.get());
                    !e.prontas.get() && certo && e.mudou.get().elapsed() > ASSENTA && !e.prontas.replace(true)
                });
                self.copiar(gpu, &tex, sujas.as_deref().filter(|_| !estreia), pedacos, &mut mudou);
                self.guardada.replace(Some(tex));
            }
            let _ = q.Close();
            self.ultima.set(Some(Instant::now()));
        }
        // Quem acabou de aparecer usa a imagem guardada: com o papel de parede parado nao viria outra.
        if let Some(tex) = &*self.guardada.borrow() {
            self.copiar(gpu, tex, Some(&[]), pedacos, &mut mudou);
        }
        mudou
    }

    /// `sujas` = areas que mudaram. Pedaco vazio leva a imagem de qualquer jeito, uma vez so.
    fn copiar(&self, gpu: &Gpu, tex: &ID3D11Texture2D, sujas: Option<&[RectInt32]>, pedacos: &[Pedaco], mudou: &mut [bool]) {
        for (p, m) in pedacos.iter().zip(mudou) {
            let (l, t) = (p.area.left - self.origem.x, p.area.top - self.origem.y);
            let (r, b) = (p.area.right - self.origem.x, p.area.bottom - self.origem.y);
            if l < 0 || t < 0 || r > self.tam.0 || b > self.tam.1 || r - l > p.destino.tam.0 as i32 || b - t > p.destino.tam.1 as i32 {
                continue;
            }
            // Onde este pedaco esta na imagem, e se la ele esta reduzido.
            let faixa = self.espelho.as_ref().filter(|e| e.prontas.get()).and_then(|e| e.faixa(&p.area));
            let reduzido = self.espelho.is_some() && faixa.is_none();
            let (l, t, r, b) = match faixa {
                Some(c) => (c.x, c.y, c.x + r - l, c.y + b - t),
                None if reduzido => (l / REDUZ, t / REDUZ, (r + REDUZ - 1) / REDUZ, (b + REDUZ - 1) / REDUZ),
                None => (l, t, r, b),
            };
            let tocou = sujas.is_none_or(|v| v.iter().any(|s| s.X < r && s.X + s.Width > l && s.Y < b && s.Y + s.Height > t));
            if !tocou && (!p.vazio || *m) {
                continue;
            }
            if reduzido {
                let de = [(p.area.left - self.origem.x) as f32 / REDUZ as f32, (p.area.top - self.origem.y) as f32 / REDUZ as f32];
                *m |= gpu.ampliar(p.destino, tex, de, 1.0 / REDUZ as f32, [self.tam.0 / REDUZ, self.tam.1 / REDUZ]).is_ok();
                continue;
            }
            unsafe {
                gpu.ctx.CopySubresourceRegion(&p.destino.tex, 0, 0, 0, 0, tex, 0, Some(&D3D11_BOX {
                    left: l as u32, top: t as u32, front: 0, right: r as u32, bottom: b as u32, back: 1,
                }));
                gpu.ctx.GenerateMips(&p.destino.srv);
            }
            *m = true;
        }
    }
}

impl Drop for Captura {
    fn drop(&mut self) {
        let _ = self.sessao.Close();
        let _ = self.pool.Close();
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    fn r(left: i32, top: i32, w: i32, h: i32) -> RECT {
        RECT { left, top, right: left + w, bottom: top + h }
    }
    #[test]
    fn nada_se_encosta_no_espelho() {
        let mesa = (4000, 2560);
        for faixas in [vec![], vec![r(0, 1259, 2560, 181), r(0, 1392, 2560, 48), r(-1440, 2512, 1440, 48)], vec![r(0, 0, 443, 1440), r(0, 1392, 2560, 48)], vec![r(2117, 0, 443, 1440), r(0, 0, 60, 1440)]] {
            let (c, (w, h)) = planta(mesa, &faixas);
            let mut todos: Vec<_> = faixas.iter().zip(&c).map(|(f, c)| r(c.x, c.y, f.right - f.left, f.bottom - f.top)).collect();
            todos.push(r(0, 0, 2000, 1280));
            for (i, a) in todos.iter().enumerate() {
                assert!(a.left >= 0 && a.top >= 0 && a.right <= w && a.bottom <= h);
                assert!(todos[..i].iter().all(|b| a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top));
            }
            // Bem menor que a area de trabalho inteira.
            assert!(w * h < 4000 * 2560 / 2);
        }
    }
}
