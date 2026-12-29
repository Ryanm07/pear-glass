//! Pecas pequenas do Windows que ganham a cara do vidro sem vidro proprio por baixo:
//! o realce de quando o mouse passa, os botoes de dentro dos paineis e as dicas deles.
use crate::{Servicos, log, painel::*, tema};
use std::{ffi::c_void, panic::{AssertUnwindSafe, catch_unwind}, sync::atomic::Ordering::Relaxed};
use windows::UI::Core::{CoreDispatcher, CoreDispatcherPriority, DispatchedHandler};
use windows_core::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Molde {
    /// Realce do mouse na barra e na miniatura: raio dos cantos, sem contorno.
    Realce(f64),
    /// Botao de painel: cantos redondos e cor do vidro quando ligado.
    Botao(f64),
    /// Trilho e bolinha do controle deslizante.
    Traco,
    /// Balao de dica.
    Dica,
    /// O circulo do dia de hoje.
    Calendario,
    /// Marca do teclado (setas e Tab) em volta do controle: raio dos cantos.
    Foco(f64),
    /// Fundo extra por cima do vidro (Iniciar, ajustes rapidos, calendario): some.
    Nu,
    /// Fundo e contorno da busca, so enquanto a grade tiver vidro.
    Busca,
    /// Cartao de categoria do menu Iniciar: so arredonda.
    Cartao(f64),
    /// Pasta aberta por cima do menu Iniciar.
    Pasta,
    /// Linha de um menu do botao direito: acende forte sob o mouse.
    Item,
}
const CALENDARIO: GUID = GUID::from_u128(0xf55ab64a_5504_5d9e_9d20_2ffdb88fc56b);
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dono { Dica, Botao(f64) }

type Quatro = [f64; 4];
#[repr(C)]
#[derive(Clone, Copy)]
struct Lados(Quatro);

/// Objetos do XAML: so tocar na thread do elemento.
pub struct Peca {
    pub id: u64,
    pub pai: u64,
    molde: Molde,
    pub fila: CoreDispatcher,
    cantos: Option<Quatro>,
    linha: Option<Quatro>,
    opaco: Option<f64>,
    botao: Botao,
    /// Fundo da dica e o nosso, com a cor que ele tem.
    fundo: Option<IUnknown>,
    nosso: Option<(IUnknown, u32)>,
    foco: Option<Foco>,
    dono: Option<IUnknown>,
    /// Realce do Iniciar: o pincel que o Windows usava na ultima olhada e o tom do vidro na hora.
    visto: (usize, [f32; 5]),
    /// Saiu da tela, mas pode voltar com o que trocamos nela.
    pub fora: bool,
}
unsafe impl Send for Peca {}
impl Peca {
    pub fn nova(id: u64, pai: u64, molde: Molde, fila: CoreDispatcher) -> Self {
        Self { id, pai, molde, fila, cantos: None, linha: None, opaco: None, botao: Botao::default(), fundo: None, nosso: None, foco: None, dono: None, visto: (0, [0.0; 5]), fora: false }
    }
    /// Ja esta como queremos e nada de fora mexe nela: nao precisa conferir a cada quadro.
    pub fn pronta(&self, tinta: [f32; 5]) -> bool {
        match self.molde {
            Molde::Foco(_) => self.foco.as_ref().is_some_and(|f| f.cor == cor_foco(tinta)),
            Molde::Cartao(_) => self.cantos.is_some(),
            _ => false,
        }
    }
}

/// Realce que e so do menu Iniciar. O da barra fica ate o programa sair; este some junto com o vidro.
fn do_menu(m: Molde) -> bool {
    matches!(m, Molde::Realce(_)) && INICIAR.load(Relaxed)
}
impl Peca {
    /// Para olhar sem a trava se o mouse entrou ou saiu.
    pub fn olheiro(&self) -> Option<(IUnknown, usize, [f32; 5])> {
        (do_menu(self.molde) || self.molde == Molde::Item).then(|| self.dono.clone().map(|d| (d, self.visto.0, self.visto.1))).flatten()
    }
}
/// O fundo que o elemento usa agora, seja ele moldura ou grade.
unsafe fn placa(o: &IUnknown) -> Option<IUnknown> {
    unsafe {
        como(o, &BORDER).map(|x| (x, 10)).or_else(|| como(o, &PANEL).map(|x| (x, 7))).and_then(|(x, i)| objeto(&x, i))
    }
}
/// Fundo e contorno de uma moldura ou de uma grade: (interface, onde ler, nome da propriedade).
unsafe fn camadas(o: &IUnknown) -> Option<[(IUnknown, usize, PCWSTR); 2]> {
    unsafe {
        if let Some(x) = como(o, &BORDER) {
            return Some([(x.clone(), 10, tema::FUNDO), (x, 6, tema::CONTORNO)]);
        }
        Some([(como(o, &PANEL)?, 7, NOMES_PINCEIS[0]), (como(o, &GRID2)?, 6, NOMES_PINCEIS[1])])
    }
}
/// O Windows ainda usa o mesmo pincel, e o vidro o mesmo tom: nada a fazer.
pub unsafe fn igual(o: &IUnknown, pincel: usize, tom: [f32; 5], agora: [f32; 5]) -> bool {
    unsafe { tom == agora && placa(o).map_or(0, |p| p.as_raw() as usize) == pincel }
}

/// O que o Windows tinha na marca do teclado. O canto segue o do controle.
#[derive(Clone)]
struct Foco { cor: u32, margem: Quatro, dentro: Quatro, fora: Quatro, pincel: Option<IUnknown>, canto: Option<Quatro> }
const ELEMENTO4: GUID = GUID::from_u128(0x6b765bb3_fba3_4404_bdee_1a45d1ca5f21);
const CONTROLE7: GUID = GUID::from_u128(0x3550dbe1_e561_5934_a3ef_7db8bf6e3b45);
/// Um aro fino e claro no tom do vidro, no lugar do quadro branco grosso.
fn cor_foco(t: [f32; 5]) -> u32 {
    let base = if t[4] > 0.5 { 0.10 } else { 1.0 };
    let k = (t[3] * 2.0).min(1.0) * 0.35;
    let [r, g, b] = [t[0], t[1], t[2]].map(|v| ((base + (v - base) * k) * 255.0).round() as u8);
    u32::from_le_bytes([if INICIAR.load(Relaxed) { 235 } else { 190 }, r, g, b])
}
unsafe fn focar(o: &IUnknown, raio: f64, tinta: [f32; 5], antes: Option<Foco>) -> Option<Foco> {
    unsafe {
        let x = como(o, &ELEMENTO4)?;
        let cor = cor_foco(tinta);
        let c7 = como(o, &CONTROLE7);
        let mut f = antes.unwrap_or_else(|| Foco {
            cor: 0,
            margem: ler_lados(&x, 8),
            dentro: ler_lados(&x, 10),
            fora: ler_lados(&x, 12),
            pincel: objeto(&x, 16),
            canto: c7.as_ref().map(|c| ler_lados(c, 8)),
        });
        if f.cor == cor {
            return Some(f);
        }
        if f.cor == 0 {
            log(|| format!("foco margem={:?} dentro={:?} fora={:?} canto={:?}", f.margem, f.dentro, f.fora, f.canto));
        }
        // Sem pincel novo, o que ja foi guardado continua valendo.
        let Some(p) = solido(cor) else { return Some(f) };
        f.cor = cor;
        let _ = metodo::<Por>(&x, 17)(x.as_raw(), p.as_raw());
        por_lados(&x, 11, [0.0; 4]);
        por_lados(&x, 13, [if INICIAR.load(Relaxed) { 2.0 } else { 1.5 }; 4]);
        // Colado no botao, sem invadir o que a lista corta.
        por_lados(&x, 9, f.margem.map(|v| v.max(-1.0)));
        if let (Some(c), Some(q)) = (&c7, f.canto) && q.iter().any(|v| *v > 0.0) {
            por_lados(c, 9, q.map(|v| if v > 0.0 { raio } else { 0.0 }));
        }
        Some(f)
    }
}
unsafe fn desfocar(o: &IUnknown, f: &Foco) {
    unsafe {
        let Some(x) = como(o, &ELEMENTO4) else { return };
        let _ = metodo::<Por>(&x, 17)(x.as_raw(), f.pincel.as_ref().map_or(std::ptr::null_mut(), Interface::as_raw));
        por_lados(&x, 11, f.dentro);
        por_lados(&x, 13, f.fora);
        por_lados(&x, 9, f.margem);
        if let (Some(c), Some(q)) = (como(o, &CONTROLE7), f.canto) {
            por_lados(&c, 9, q);
        }
    }
}
/// Quem recebe a marca do teclado, e o raio dela.
pub fn focavel(tipo: &str) -> Option<Molde> {
    let fim = tipo.rsplit('.').next().unwrap_or(tipo);
    if fim.ends_with("ToggleButton") {
        Some(Molde::Foco(14.0))
    } else if fim.ends_with("Button") || matches!(fim, "GridViewItem" | "ListViewItem" | "AccessibleItemContainer") || fim.ends_with("Slider") {
        Some(Molde::Foco(10.0))
    } else {
        None
    }
}
/// Um pincel do Windows com a cor trocada no lugar: os estados (mouse em cima, apertado) usam outros pinceis.
pub struct Tinta { pincel: IUnknown, original: u32, nossa: u32, fila: CoreDispatcher }
unsafe impl Send for Tinta {}

const LIMITE: usize = 400;
/// Quanto sobra da placa esbranquicada do Windows; quem marca o ponteiro e o brilho do vidro.
const REALCE: f64 = 0.35;
/// Fio de luz em volta dos botoes: branco, bem transparente.
const FIO: u32 = u32::from_le_bytes([70, 255, 255, 255]);
const BUTTON_BASE: GUID = GUID::from_u128(0xfa002c1a_494e_46cf_91d4_e14a8d798674);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Toque { Normal, Sobre, Apertado }

// ControlCenter.PaginatedToggleButton nao oferece IButtonBase. Seu
// ContentPresenter tem os estados de cada metade no grupo CommonStates.
unsafe fn grupo_comum(o: &IUnknown) -> Option<IUnknown> {
    unsafe {
        use windows::Win32::System::WinRT::RoGetActivationFactory;
        let f: IUnknown = RoGetActivationFactory(&HSTRING::from("Windows.UI.Xaml.VisualStateManager")).ok()?;
        let v = como(&f, &GUID::from_u128(0x01d0e9e0_d713_414e_a74e_e63ec7ac8c3d))?;
        let el = como(o, &FRAMEWORK)?;
        let mut lista = std::ptr::null_mut();
        type Grupos = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
        metodo::<Grupos>(&v, 6)(v.as_raw(), el.as_raw(), &mut lista).ok().ok()?;
        if lista.is_null() { return None }
        let lista = IUnknown::from_raw(lista);
        let mut n = 0u32;
        metodo::<Pegar<u32>>(&lista, 7)(lista.as_raw(), &mut n).ok().ok()?;
        for i in 0..n {
            type Item = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
            let mut g = std::ptr::null_mut();
            if metodo::<Item>(&lista, 6)(lista.as_raw(), i, &mut g).is_ok() && !g.is_null() {
                let g = IUnknown::from_raw(g);
                if nome(&g) == "CommonStates" {
                    return Some(g);
                }
            }
        }
        None
    }
}

// IVisualStateGroup e IVisualState comecam por get_Name.
unsafe fn nome(o: &IUnknown) -> HSTRING {
    unsafe {
        let mut v = HSTRING::new();
        let _ = metodo::<Pegar<HSTRING>>(o, 6)(o.as_raw(), &mut v);
        v
    }
}

enum Leitor {
    Base(IUnknown),
    Grupo { grupo: IUnknown, cancelado: bool },
}

fn estado_visual(estado: &HSTRING, cancelado: &mut bool, pressionado: impl FnOnce() -> bool) -> Toque {
    if estado == "Pressed" || estado == "CheckedPressed" || estado == "IndeterminatePressed" {
        // Soltar fora pode deixar o XAML em Pressed. O proximo clique em
        // outro botao nao deve reacender este enquanto o estado nao mudar.
        *cancelado = *cancelado || !pressionado();
        return if *cancelado { Toque::Normal } else { Toque::Apertado };
    }
    *cancelado = false;
    if estado == "PointerOver" || estado == "CheckedPointerOver" || estado == "IndeterminatePointerOver" {
        Toque::Sobre
    } else {
        Toque::Normal
    }
}

impl Leitor {
    unsafe fn novo(s: &Servicos, pai: u64, o: &IUnknown) -> Option<Self> {
        unsafe {
            if let Ok(b) = s.objeto::<IUnknown>(pai)
                && let Some(base) = como(&b, &BUTTON_BASE)
            {
                return Some(Self::Base(base));
            }
            Some(Self::Grupo { grupo: grupo_comum(o)?, cancelado: false })
        }
    }

    unsafe fn toque(&mut self) -> Toque {
        unsafe {
            match self {
                Self::Base(b) => {
                    let ler = |i| {
                        let mut v = 0u8;
                        metodo::<Pegar<u8>>(b, i)(b.as_raw(), &mut v).is_ok() && v != 0
                    };
                    // IButtonBase.IsPressed tem prioridade sobre IsPointerOver.
                    if ler(9) { Toque::Apertado } else if ler(8) { Toque::Sobre } else { Toque::Normal }
                }
                Self::Grupo { grupo, cancelado } => {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LBUTTON, VK_SPACE, VK_RETURN};
                    let Some(atual) = objeto(grupo, 9) else { return Toque::Normal };
                    estado_visual(&nome(&atual), cancelado, || {
                        [VK_LBUTTON, VK_SPACE, VK_RETURN].iter().any(|k| GetKeyState(k.0 as i32) < 0)
                    })
                }
            }
        }
    }
}

/// Luz do mouse: branca (ou escura no tema claro) com um toque da cor do vidro.
fn luz(t: [f32; 4], claro: bool, alfa: u8, peso: f32) -> u32 {
    let base = if claro { 0.08 } else { 1.0 };
    let k = (t[3] * 2.0).min(1.0) * peso;
    let [r, g, b] = [t[0], t[1], t[2]].map(|v| ((base + (v - base) * k) * 255.0).round() as u8);
    u32::from_le_bytes([alfa, r, g, b])
}
/// Placa e contorno do item do Iniciar sob o mouse. O Windows usa um branco quase invisivel; parado, nada.
pub fn cores_menu(original: u32, t: [f32; 4], claro: bool) -> Option<(u32, u32)> {
    match original.to_le_bytes()[0] {
        0 => None,
        // Apertado: o Windows apaga um pouco.
        1..=12 => Some((luz(t, claro, 30, 0.35), luz(t, claro, 120, 0.24))),
        _ => Some((luz(t, claro, 52, 0.35), luz(t, claro, 190, 0.24))),
    }
}

/// O desligado deixa o vidro aparecer. No ligado mantemos o contraste do icone
/// (preto no tema escuro, branco no claro), mesmo com a roda no extremo.
fn cores_botao(original: u32, t: [f32; 4], claro: bool, grande: bool, toque: Toque) -> (Option<u32>, Option<u32>) {
    let ligado = cor_nossa(original, t, claro);
    if toque == Toque::Normal {
        return (ligado, grande.then_some(FIO));
    }
    let sobre = toque == Toque::Sobre;
    let fundo = if let Some(c) = ligado {
        let [a, r, g, b] = c.to_le_bytes();
        let ponta = if sobre != claro { 255.0 } else { 0.0 };
        let k = if sobre { 0.34 } else { 0.14 };
        let [r, g, b] = [r, g, b].map(|v| (v as f32 + (ponta - v as f32) * k).round() as u8);
        u32::from_le_bytes([a, r, g, b])
    } else {
        luz(t, claro, if sobre { 48 } else { 22 }, 0.50)
    };
    (Some(fundo), Some(luz(t, claro, if sobre { 222 } else { 132 }, 0.24)))
}

#[derive(Default)]
struct Botao {
    leitor: Option<(u64, Leitor)>,
    fundo: Camada,
    borda: Camada,
    sombra: Option<IUnknown>,
}

/// Um unico pincel particular por propriedade. Nunca tingir o recurso
/// compartilhado do Windows, que pode estar nas duas metades de um botao.
#[derive(Default)]
struct Camada {
    original: Option<IUnknown>,
    nosso: Option<(IUnknown, u32)>,
}

impl Camada {
    fn nosso(&self, atual: &Option<IUnknown>) -> bool {
        self.nosso.as_ref().zip(atual.as_ref()).is_some_and(|((p, _), a)| p == a)
    }

    unsafe fn aplicar(&mut self, x: &IUnknown, i: usize, atual: Option<IUnknown>, cor: Option<u32>) {
        unsafe {
            let aplicado = self.nosso(&atual);
            let Some(cor) = cor else {
                if aplicado {
                    self.repor(x, i);
                }
                return;
            };
            if let Some((p, anterior)) = &mut self.nosso {
                if *anterior != cor {
                    type Pintar = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
                    let Some(c) = como(p, &SOLIDO) else { return };
                    if metodo::<Pintar>(&c, 7)(c.as_raw(), cor).is_err() { return }
                    *anterior = cor;
                }
            } else {
                let Some(p) = solido(cor) else { return };
                self.nosso = Some((p, cor));
            }
            if !aplicado && let Some((p, _)) = &self.nosso
                && metodo::<Por>(x, i + 1)(x.as_raw(), p.as_raw()).is_ok()
            {
                self.original = atual;
            }
        }
    }

    unsafe fn repor(&self, x: &IUnknown, i: usize) {
        unsafe {
            let p = self.original.as_ref().map_or(std::ptr::null_mut(), Interface::as_raw);
            let _ = metodo::<Por>(x, i + 1)(x.as_raw(), p);
        }
    }

    unsafe fn restaurar(&self, x: &IUnknown, i: usize) {
        unsafe {
            if self.nosso(&objeto(x, i)) {
                self.repor(x, i);
            }
        }
    }
}

unsafe fn cor_solida(p: &Option<IUnknown>) -> Option<u32> {
    unsafe {
        let c = como(p.as_ref()?, &SOLIDO)?;
        let mut v = 0;
        metodo::<Pegar<u32>>(&c, 6)(c.as_raw(), &mut v).is_ok().then_some(v)
    }
}

/// Pecas que so existem no menu Iniciar. Os cartoes e a pasta nao tem nome: valem pelo lugar na arvore.
pub fn do_iniciar(e: &mut Estado, pai: u64, id: u64, tipo: &str, nome: &str) -> Option<Molde> {
    if tipo.ends_with(".CategoryControl") || tipo.ends_with(".FolderModal") {
        e.ramos.push((id, tipo.ends_with(".FolderModal"), false));
        return None;
    }
    let borda = tipo.ends_with(".Border");
    if borda && matches!(nome, "AcrylicOverlay" | "StartDropShadow" | "RightCompanionDropShadow") {
        return Some(Molde::Nu);
    }
    let (_, pasta, dentro) = *e.ramos.iter().find(|r| r.0 == pai)?;
    if !dentro && tipo.ends_with(".Grid") {
        e.ramos.push((id, pasta, true));
        return None;
    }
    (dentro && borda && nome.is_empty()).then_some(if pasta { Molde::Pasta } else { Molde::Cartao(16.0) })
}

/// Os pedacos em que o Windows divide os ajustes rapidos e o calendario: cada um tem fundo e fio proprios, que
/// mostravam onde ficava o painel antigo. Os sem nome valem pelo lugar na arvore. Os avisos continuam em cartoes.
pub fn do_painel(e: &mut Estado, pai: u64, id: u64, tipo: &str, nome: &str) -> Option<Molde> {
    let (borda, grade) = (tipo.ends_with(".Border"), tipo.ends_with(".Grid"));
    if (nome == "L1Grid" && grade) || nome == "CalendarControlScrollViewer" {
        e.ramos.push((id, false, false));
        return None;
    }
    if (grade && matches!(nome, "FooterGrid" | "FocusGrid")) || (borda && nome == "CalendarHeaderMinimizedOverlay") {
        return Some(Molde::Nu);
    }
    e.ramos.iter().find(|r| r.0 == pai)?;
    if borda && nome == "Root" {
        e.ramos.push((id, false, true));
        return Some(Molde::Nu);
    }
    let na_borda = e.ramos.iter().any(|r| r.0 == pai && r.2);
    (nome.is_empty() && if na_borda { grade } else { borda }).then_some(Molde::Nu)
}

/// Diz se o elemento, ou um filho que esperava por ele, e uma peca nossa: (elemento, pai, molde).
pub fn reconhecer(e: &mut Estado, pai: u64, id: u64, tipo: &str, nome: &str) -> Option<(u64, u64, Molde)> {
    match nome {
        "BackgroundElement" if tipo.ends_with(".Border") => return Some((id, pai, Molde::Realce(12.0))),
        "BackgroundBorder" if tipo.ends_with(".Border") => return Some((id, pai, Molde::Realce(if INICIAR.load(Relaxed) { 12.0 } else { 20.0 }))),
        "HorizontalDecreaseRect" | "SliderInnerThumb" => return Some((id, pai, Molde::Traco)),
        _ => {}
    }
    if tipo.ends_with(".CalendarView") {
        return Some((id, pai, Molde::Calendario));
    }
    let dono = if tipo.ends_with(".ToolTip") {
        Some(Dono::Dica)
    } else if tipo.ends_with("ToggleButton") {
        Some(Dono::Botao(14.0))
    } else if tipo.ends_with(".Button") {
        Some(Dono::Botao(10.0))
    } else {
        None
    };
    let molde = |d| match d {
        Dono::Dica => Molde::Dica,
        Dono::Botao(r) => Molde::Botao(r),
    };
    if let Some(d) = dono {
        let i = e.espera.iter().position(|x| x.1 == id);
        if e.donos.len() < LIMITE {
            e.donos.push((id, d));
        }
        return i.map(|i| (e.espera.remove(i).0, id, molde(d)));
    }
    if tipo.ends_with(".ContentPresenter") && matches!(nome, "LayoutRoot" | "ContentPresenter") {
        if let Some((_, d)) = e.donos.iter().find(|x| x.0 == pai) {
            return Some((id, pai, molde(*d)));
        }
        if e.espera.len() >= LIMITE {
            e.espera.remove(0);
        }
        e.espera.push((id, pai));
    }
    None
}

unsafe fn ler_lados(x: &IUnknown, i: usize) -> Quatro {
    unsafe {
        let mut v = Lados([0.0; 4]);
        let _ = metodo::<Pegar<Lados>>(x, i)(x.as_raw(), &mut v);
        v.0
    }
}
unsafe fn por_lados(x: &IUnknown, i: usize, v: Quatro) {
    type F = unsafe extern "system" fn(*mut c_void, Lados) -> HRESULT;
    unsafe {
        let _ = metodo::<F>(x, i)(x.as_raw(), Lados(v));
    }
}
/// (interface, canto, linha): onde ler cada um; escrever e o seguinte.
unsafe fn molduras(o: &IUnknown) -> Option<(IUnknown, usize, usize)> {
    unsafe {
        como(o, &BORDER).map(|x| (x, 12, 8)).or_else(|| como(o, &APRESENTA).map(|x| (x, 18, 16)))
    }
}

/// Cor do Windows (A, R, G, B do byte baixo para o alto) vira a cor do vidro. `None` = cinza ou branco, fica como esta.
pub fn cor_nossa(original: u32, tinta: [f32; 4], claro: bool) -> Option<u32> {
    let [a, r, g, b] = original.to_le_bytes();
    let (maior, menor) = (r.max(g).max(b), r.min(g).min(b));
    if a < 90 || maior - menor < 28 {
        return None;
    }
    let mut c = [r, g, b].map(|v| v as f32 / 255.0);
    for (v, t) in c.iter_mut().zip(tinta) {
        *v += (t - *v) * (tinta[3] * 2.0).min(1.0);
    }
    // Aceso de verdade: claro no tema escuro (o desenho por cima e preto) e fechado no tema claro.
    let lum = |c: &[f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (alvo, ponta) = if claro { (0.30, 0.0) } else { (0.62, 1.0) };
    if !claro {
        // Primeiro acende a propria cor; branco so entra se ainda faltar luz.
        let m = c[0].max(c[1]).max(c[2]).max(0.01);
        let k = (1.0 / m).min((alvo / lum(&c).max(0.01)).max(1.0));
        c = c.map(|v| v * k);
    }
    let l = lum(&c);
    if (l < alvo) != claro && l != alvo {
        let k = (alvo - l) / (ponta - l);
        c = c.map(|v| v + (ponta - v) * k);
    }
    let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    Some(u32::from_le_bytes([(a as f32 * 0.86) as u8, r, g, b]))
}
/// Fundo das dicas que abrem em cima dos paineis: escuro e quase fechado, para o texto nao brigar com o painel.
fn cor_dica(t: [f32; 4], claro: bool) -> u32 {
    let base: [f32; 3] = if claro { [0.94, 0.95, 0.97] } else { [0.09, 0.11, 0.17] };
    let k = t[3] * if claro { 0.25 } else { 0.35 };
    let c: Vec<u8> = base.iter().zip(t).map(|(b, t)| ((b + (t - b) * k) * 255.0) as u8).collect();
    u32::from_le_bytes([244, c[0], c[1], c[2]])
}

unsafe fn pintar(fila: &CoreDispatcher, pincel: IUnknown, nossa: impl Fn(u32) -> Option<u32>) -> Option<u32> {
    type F = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
    unsafe {
        let x = como(&pincel, &SOLIDO)?;
        let mut atual = 0u32;
        if metodo::<Pegar<u32>>(&x, 6)(x.as_raw(), &mut atual).is_err() {
            return None;
        }
        let (original, nova) = {
            let mut e = ESTADO.lock().ok()?;
            if e.mapa == 0 {
                return None;
            }
            let i = e.tintas.iter().position(|t| t.pincel.as_raw() == x.as_raw());
            // Se a cor nao e a que deixamos, foi o Windows que trocou: ela passa a ser a original.
            let original = i.map(|i| &e.tintas[i]).filter(|t| t.nossa == atual).map_or(atual, |t| t.original);
            let Some(nova) = nossa(original) else { return Some(original) };
            if nova == atual {
                return Some(original);
            }
            match i {
                Some(i) => (e.tintas[i].original, e.tintas[i].nossa) = (original, nova),
                None if e.tintas.len() < LIMITE => e.tintas.push(Tinta { pincel: x.clone(), original, nossa: nova, fila: fila.clone() }),
                None => return Some(original),
            }
            (original, nova)
        };
        let _ = metodo::<F>(&x, 7)(x.as_raw(), nova);
        Some(original)
    }
}

/// Na thread da peca. Repetir nao custa: so mexe no que o Windows pos de volta.
pub unsafe fn conferir(s: &Servicos, id: u64) {
    unsafe {
        let Ok(o) = s.objeto::<IUnknown>(id) else { return };
        let Some((pai, molde, fila, c, mut cantos, mut linha, mut opaco, mut botao, mut fundo, mut nosso, mut foco)) = ESTADO.lock().ok().and_then(|mut e| {
            // A vista pode ser desmapeada assim que soltarmos a trava.
            let c = (e.mapa != 0).then(|| std::ptr::read_volatile((e.mapa + COR) as *const [f32; 5]));
            let p = e.pecas.iter_mut().find(|p| p.id == id && !p.fora)?;
            if c.is_none() && (!matches!(p.molde, Molde::Realce(_)) || do_menu(p.molde)) { return None }
            Some((p.pai, p.molde, p.fila.clone(), c.unwrap_or_default(), p.cantos, p.linha, p.opaco, std::mem::take(&mut p.botao), p.fundo.clone(), p.nosso.clone(), p.foco.clone()))
        }) else { return };
        let mut visto = (0, c);
        let (tinta, claro) = ([c[0], c[1], c[2], c[3]], c[4] > 0.5);
        let raio = match molde {
            Molde::Realce(r) | Molde::Botao(r) | Molde::Cartao(r) => Some(r),
            Molde::Dica => Some(8.0),
            Molde::Pasta => Some(20.0),
            Molde::Traco | Molde::Calendario | Molde::Foco(_) | Molde::Nu | Molde::Busca | Molde::Item => None,
        };
        if let (Some(raio), Some((x, canto, risca))) = (raio, molduras(&o)) {
            if cantos.is_none() {
                let c = ler_lados(&x, canto);
                // Botao partido em dois: so arredonda por fora.
                if c.iter().any(|v| *v > 0.0) {
                    por_lados(&x, canto + 1, c.map(|v| if v > 0.0 { raio } else { 0.0 }));
                    cantos = Some(c);
                }
            }
            if matches!(molde, Molde::Realce(_)) && linha.is_none() {
                let l = ler_lados(&x, risca);
                // No Iniciar o fio existe sempre e so ganha cor sob o mouse: nada muda de lugar.
                if do_menu(molde) {
                    por_lados(&x, risca + 1, [1.0; 4]);
                    linha = Some(l);
                } else if l.iter().any(|v| *v > 0.0) {
                    por_lados(&x, risca + 1, [0.0; 4]);
                    linha = Some(l);
                }
            }
        }
        match molde {
            Molde::Cartao(_) => {}
            Molde::Busca => {
                let vidro = crate::painel::busca_nua();
                if vidro {
                    tirar_sombra(&o, &mut botao.sombra);
                } else {
                    por_sombra(&o, &botao.sombra.take());
                }
                if let Some(x) = como(&o, &BORDER) {
                    for (camada, i) in [(&mut botao.fundo, 10), (&mut botao.borda, 6)] {
                        let atual = objeto(&x, i);
                        if atual.is_some() {
                            camada.aplicar(&x, i, atual, vidro.then_some(0));
                        }
                    }
                }
            }
            // O fundo e os fios que desenhavam o painel antigo por dentro do vidro.
            Molde::Nu => {
                tirar_sombra(&o, &mut botao.sombra);
                if let Some(c) = camadas(&o) {
                    for ((x, i, _), camada) in c.iter().zip([&mut botao.fundo, &mut botao.borda]) {
                        let atual = objeto(x, *i);
                        if atual.is_some() {
                            camada.aplicar(x, *i, atual, Some(0));
                        }
                    }
                }
            }
            Molde::Pasta => {
                if let Some(x) = como(&o, &BORDER) {
                    botao.fundo.aplicar(&x, 10, objeto(&x, 10), Some(cor_dica(tinta, claro)));
                }
            }
            Molde::Foco(raio) => foco = focar(&o, raio, c, foco),
            Molde::Botao(raio) => {
                if let Some(x) = como(&o, &APRESENTA) {
                    if botao.leitor.as_ref().is_none_or(|(id, _)| *id != pai) {
                        botao.leitor = Leitor::novo(s, pai, &o).map(|l| (pai, l));
                    }
                    let estado = botao.leitor.as_mut().map_or(Toque::Normal, |(_, l)| l.toque());
                    let atual = objeto(&x, 22);
                    let base = if botao.fundo.nosso(&atual) { &botao.fundo.original } else { &atual };
                    let (cor, fio) = cores_botao(cor_solida(base).unwrap_or(0), tinta, claro, raio > 12.0, estado);
                    botao.fundo.aplicar(&x, 22, atual, cor);
                    botao.borda.aplicar(&x, 14, objeto(&x, 14), fio);
                }
            }
            Molde::Traco => {
                if let Some(p) = como(&o, &FORMA).and_then(|x| objeto(&x, 6)) {
                    pintar(&fila, p, |o| cor_nossa(o, tinta, claro));
                }
            }
            Molde::Calendario => {
                if let Some(x) = como(&o, &CALENDARIO) {
                    // Hoje: parado, com o mouse em cima e apertado.
                    for p in [20, 24, 26].into_iter().filter_map(|i| objeto(&x, i)) {
                        pintar(&fila, p, |o| cor_nossa(o, tinta, claro));
                    }
                }
            }
            Molde::Dica => {
                let cor = cor_dica(tinta, claro);
                if nosso.as_ref().is_none_or(|n| n.1 != cor)
                    && let (Some(x), Some(p)) = (como(&o, &APRESENTA), solido(cor))
                {
                    if nosso.is_none() {
                        fundo = objeto(&x, 22);
                    }
                    let _ = metodo::<Por>(&x, 23)(x.as_raw(), p.as_raw());
                    nosso = Some((p, cor));
                }
            }
            Molde::Item => {
                let p = placa(&o);
                visto.0 = p.as_ref().map_or(0, |p| p.as_raw() as usize);
                if let Some(p) = p {
                    let original = pintar(&fila, p, |o| cores_menu(o, tinta, claro).map(|c| c.0));
                    log(|| format!("linha {id:x} pincel={:x} original={original:x?}", visto.0));
                }
            }
            Molde::Realce(_) if do_menu(molde) => {
                if let Some(x) = como(&o, &BORDER) {
                    let placa = objeto(&x, 10);
                    visto.0 = placa.as_ref().map_or(0, |p| p.as_raw() as usize);
                    // A cor muda dentro do pincel do Windows: da segunda vez em diante ja nasce forte.
                    let original = placa.and_then(|p| pintar(&fila, p, |o| cores_menu(o, tinta, claro).map(|c| c.0)));
                    let fio = original.and_then(|o| cores_menu(o, tinta, claro)).map_or(0, |c| c.1);
                    botao.borda.aplicar(&x, 6, objeto(&x, 6), Some(fio));
                }
            }
            Molde::Realce(_) => {
                if opaco.is_none()
                    && let Some(u) = como(&o, &UIELEMENT)
                {
                    opaco = Some(numero(&u, 9));
                    opacidade(&u, REALCE);
                }
            }
        }
        let Ok(mut e) = ESTADO.lock() else { return };
        let ligado = e.mapa != 0 || (matches!(molde, Molde::Realce(_)) && !do_menu(molde));
        if let Some(p) = e.pecas.iter_mut().find(|p| p.id == id).filter(|_| ligado) {
            let anterior = p.dono.replace(o);
            (p.cantos, p.linha, p.opaco, p.botao, p.fundo, p.nosso, p.foco, p.visto) = (cantos, linha, opaco, botao, fundo, nosso, foco, visto);
            drop(e);
            drop(anterior);
        } else {
            // Desligaram no meio da troca: desfaz agora mesmo.
            drop(e);
            restaurar(&Peca { cantos, linha, opaco, botao, fundo, nosso, foco, dono: Some(o), ..Peca::nova(id, pai, molde, fila) });
        }
    }
}

/// Devolve tudo ao Windows. O realce da barra so volta quando o programa sai (`esquecer`).
pub fn desligar(esquecer: bool) {
    let (voltar, tintas): (Vec<Peca>, Vec<Tinta>) = ESTADO.lock().map(|mut e| {
        let todas = std::mem::take(&mut e.pecas);
        let (sai, fica): (Vec<_>, Vec<_>) = todas.into_iter().partition(|p| esquecer || do_menu(p.molde) || !matches!(p.molde, Molde::Realce(_)));
        e.pecas = fica;
        if !esquecer {
            // Continuam conhecidas, sem nada trocado, para quando ligar de novo.
            e.pecas.extend(sai.iter().filter(|p| !p.fora).map(|p| Peca::nova(p.id, p.pai, p.molde, p.fila.clone())));
        }
        (sai, std::mem::take(&mut e.tintas))
    }).unwrap_or_default();
    log(|| format!("devolvendo {} pecas e {} cores", voltar.len(), tintas.len()));
    for t in tintas {
        let fila = t.fila.clone();
        rodar(&fila, t, |t| unsafe {
            type F = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
            let mut atual = 0u32;
            // Se o Windows ja pintou por cima (trocou o tema), vale a cor dele.
            if metodo::<Pegar<u32>>(&t.pincel, 6)(t.pincel.as_raw(), &mut atual).is_ok() && atual == t.nossa {
                let _ = metodo::<F>(&t.pincel, 7)(t.pincel.as_raw(), t.original);
            }
        });
    }
    voltar.into_iter().for_each(devolver);
}
/// Muita peca guardada: a mais velha volta ao que era e e solta.
pub fn enxugar(e: &mut Estado) -> Option<Peca> {
    if e.pecas.iter().filter(|p| p.fora).count() > 200
        && let Some(i) = e.pecas.iter().position(|p| p.fora)
    {
        return Some(e.pecas.remove(i));
    }
    None
}
pub fn devolver(p: Peca) {
    let fila = p.fila.clone();
    rodar(&fila, p, |p| unsafe { restaurar(p) });
}
unsafe fn restaurar(p: &Peca) {
    unsafe {
        let Some(o) = &p.dono else { return };
        if let Some(f) = &p.foco {
            desfocar(o, f);
        }
        if let Some((x, canto, risca)) = molduras(o) {
            if let Some(c) = p.cantos {
                por_lados(&x, canto + 1, c);
            }
            if let Some(l) = p.linha {
                por_lados(&x, risca + 1, l);
            }
        }
        if let (Some(v), Some(u)) = (p.opaco, como(o, &UIELEMENT)) {
            opacidade(&u, v);
        }
        por_sombra(o, &p.botao.sombra);
        if p.molde == Molde::Nu && let Some(c) = camadas(o) {
            for ((x, i, nome), camada) in c.iter().zip([&p.botao.fundo, &p.botao.borda]) {
                camada.restaurar(x, *i);
                if let Some(g) = &camada.original {
                    tema::religar(o, *nome, g);
                }
            }
        }
        if matches!(p.molde, Molde::Pasta | Molde::Busca) && let Some(x) = como(o, &BORDER) {
            p.botao.fundo.restaurar(&x, 10);
            if let Some(g) = &p.botao.fundo.original {
                tema::religar(o, tema::FUNDO, g);
            }
        }
        if (do_menu(p.molde) || p.molde == Molde::Busca) && let Some(x) = como(o, &BORDER) {
            p.botao.borda.restaurar(&x, 6);
            if p.molde == Molde::Busca && let Some(g) = &p.botao.borda.original {
                tema::religar(o, tema::CONTORNO, g);
            }
        }
        if matches!(p.molde, Molde::Botao(_)) && let Some(x) = como(o, &APRESENTA) {
            p.botao.borda.restaurar(&x, 14);
            p.botao.fundo.restaurar(&x, 22);
        }
        // O original pode ser nenhum fundo.
        if p.nosso.is_some() && let Some(x) = como(o, &APRESENTA) {
            let _ = metodo::<Por>(&x, 23)(x.as_raw(), p.fundo.as_ref().map_or(std::ptr::null_mut(), Interface::as_raw));
        }
    }
}
/// Roda na thread do elemento e solta os objetos la mesmo.
pub fn rodar<T: Send + 'static>(fila: &CoreDispatcher, v: T, f: impl Fn(&T) + Send + 'static) {
    // Se a janela morrer antes, o Windows pode aceitar o pedido e joga-lo fora sem rodar: soltar um objeto dela em outra thread
    // derrubaria o processo, entao ele so e solto aqui dentro. Senao, fica para tras.
    let caixa = std::sync::Mutex::new(Some(std::mem::ManuallyDrop::new(v)));
    let _ = fila.RunAsync(CoreDispatcherPriority::High, &DispatchedHandler::new(move || {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if let Some(v) = caixa.lock().ok().and_then(|mut c| c.take()).map(std::mem::ManuallyDrop::into_inner) {
                f(&v);
            }
        }));
        Ok(())
    }));
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn pedacos_do_painel_somem_e_os_cartoes_ficam() {
        let mut e = Estado::default();
        let mut ver = |pai, id, tipo: &str, nome| do_painel(&mut e, pai, id, &format!("Windows.UI.Xaml.Controls.{tipo}"), nome);
        // Ajustes rapidos.
        assert_eq!(ver(0, 1, "Grid", "L1Grid"), None);
        assert_eq!(ver(1, 2, "Border", ""), Some(Molde::Nu));
        assert_eq!(ver(1, 3, "Grid", "FooterGrid"), Some(Molde::Nu));
        assert_eq!(ver(1, 4, "ContentControl", "TogglesGroup"), None);
        // Calendario: a moldura e a grade logo dentro dela, e mais nada para baixo.
        assert_eq!(ver(0, 10, "ScrollViewer", "CalendarControlScrollViewer"), None);
        assert_eq!(ver(10, 11, "Border", "Root"), Some(Molde::Nu));
        assert_eq!(ver(11, 12, "Grid", ""), Some(Molde::Nu));
        assert_eq!(ver(12, 13, "Grid", ""), None);
        // Fora dali, o mesmo nome nao conta.
        assert_eq!(ver(99, 20, "Border", "Root"), None);
        assert_eq!(ver(99, 21, "Border", "ItemOpaquePlating"), None);
    }
    fn cor(a: u8, r: u8, g: u8, b: u8) -> u32 { u32::from_le_bytes([a, r, g, b]) }

    #[test]
    fn estados_do_painel_e_clique_cancelado() {
        for prefixo in ["", "Checked", "Indeterminate"] {
            let mut cancelado = false;
            let mut ler = |nome: &str, tecla| estado_visual(&HSTRING::from(nome), &mut cancelado, || tecla);
            let sobre = format!("{prefixo}PointerOver");
            let apertado = format!("{prefixo}Pressed");
            assert_eq!(ler(&sobre, false), Toque::Sobre);
            assert_eq!(ler(&apertado, true), Toque::Apertado);
            assert_eq!(ler(&apertado, false), Toque::Normal);
            assert_eq!(ler(&apertado, true), Toque::Normal);
            assert_eq!(ler(&sobre, false), Toque::Sobre);
            assert_eq!(ler(&apertado, true), Toque::Apertado);
            assert_eq!(ler("Normal", false), Toque::Normal);
            assert_eq!(ler("Disabled", true), Toque::Normal);
        }
    }

    #[test]
    fn realce_do_menu_so_acende_sob_o_mouse() {
        let t = [0.2, 0.4, 1.0, 0.3];
        assert_eq!(cores_menu(cor(0, 255, 255, 255), t, false), None);
        let (placa, fio) = cores_menu(cor(15, 255, 255, 255), t, false).unwrap();
        let (aperta, _) = cores_menu(cor(10, 255, 255, 255), t, false).unwrap();
        assert!(placa.to_le_bytes()[0] > aperta.to_le_bytes()[0] && fio.to_le_bytes()[0] > 150);
    }

    #[test]
    fn luz_nao_confunde_desligado_com_ligado() {
        for claro in [false, true] {
            for t in [[0.0; 4], [0.2, 1.0, 0.3, 0.6]] {
                let ligado = cor(255, 45, 83, 170);
                let desligado = cor(15, 255, 255, 255);
                for original in [ligado, desligado] {
                    let cores = |estado| cores_botao(original, t, claro, true, estado);
                    let (normal, fio) = cores(Toque::Normal);
                    let (sobre, luz) = cores(Toque::Sobre);
                    let (apertado, clique) = cores(Toque::Apertado);
                    assert_eq!((normal, fio), (cor_nossa(original, t, claro), Some(FIO)));
                    assert_ne!(normal, sobre);
                    assert_ne!(apertado, sobre);
                    assert_ne!(apertado, normal);
                    assert_ne!(fio, luz);
                    assert_ne!(clique, luz);
                    for fundo in [sobre, apertado] {
                        let [a, ..] = fundo.unwrap().to_le_bytes();
                        assert_eq!(a < 60, original == desligado);
                    }
                }
            }
        }
    }

    #[test]
    fn botao_pequeno_segue_a_roda_e_recupera_o_fundo_e_a_borda() {
        let cores = |estado| cores_botao(0, [0.0, 0.9, 0.2, 0.5], false, false, estado);
        let (fundo, borda) = cores(Toque::Sobre);
        for c in [fundo, borda] {
            let [_, r, g, b] = c.unwrap().to_le_bytes();
            assert!(g > r && g > b);
        }
        assert_eq!(cores(Toque::Normal), (None, None));
    }

    #[test]
    fn cinza_e_branco_ficam() {
        assert_eq!(cor_nossa(cor(15, 255, 255, 255), [1.0, 0.0, 0.0, 1.0], false), None);
        assert_eq!(cor_nossa(cor(255, 90, 92, 95), [1.0, 0.0, 0.0, 1.0], false), None);
    }
    #[test]
    fn ligado_ganha_a_cor_escolhida() {
        let [_, r, g, b] = cor_nossa(cor(255, 58, 78, 140), [0.0, 1.0, 0.0, 1.0], false).unwrap().to_le_bytes();
        assert!(g > r && g > b, "{r} {g} {b}");
        // Sem cor na roda, continua no tom do Windows, so que aceso.
        let [_, r, _, b] = cor_nossa(cor(255, 58, 78, 140), [0.0; 4], false).unwrap().to_le_bytes();
        assert!(b > r && b > 200, "{r} {b}");
    }
}
