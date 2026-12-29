//! Devolver um fundo nao e so devolver o pincel: o Windows liga cada fundo a um recurso do tema pelo nome,
//! e essa ligacao se perde quando o pincel e trocado. Sem ela, mudar de escuro para claro deixaria o menu com a cor do tema antigo.
use crate::{Servicos, log, painel::*};
use std::{ffi::c_void, sync::Mutex};
use windows::Foundation::PropertyValue;
use windows_collections::IMap;
use windows_core::*;

const DICIONARIO: GUID = GUID::from_u128(0xc1ea4f24_d6de_4191_8e3a_f48601f7489c);
const APLICATIVO: GUID = GUID::from_u128(0x74b861a1_7487_46a9_9a6e_c78b512726c5);
pub const FUNDO: PCWSTR = w!("Windows.UI.Xaml.Controls.Border.Background");
pub const CONTORNO: PCWSTR = w!("Windows.UI.Xaml.Controls.Border.BorderBrush");
/// Do nome mais especifico para o mais geral: varios nomes podem apontar para o mesmo pincel.
const NOMES: [&str; 16] = [
    "StartMenuBorderBrush", "ControlCenterPanelBorderBrush", "ShellSurfaceBackgroundBrush", "OverflowFlyoutAcrylicInAppFillColorDefaultBrush",
    "AcrylicInAppFillColorBaseBrush", "AcrylicInAppFillColorDefaultBrush", "AcrylicBackgroundFillColorBaseBrush", "AcrylicBackgroundFillColorDefaultBrush",
    "SurfaceStrokeColorFlyoutBrush", "SurfaceStrokeColorDefaultBrush", "LayerOnAcrylicFillColorDefaultBrush", "LayerFillColorDefaultBrush",
    "CardStrokeColorDefaultBrush", "CardBackgroundFillColorDefaultBrush", "ToolTipBackgroundBrush", "ToolTipBorderBrush",
];

#[interface("130F5136-EC43-4F61-89C7-9801A36D2E95")]
unsafe trait IVisualTreeService2: crate::IVisualTreeService {
    unsafe fn GetPropertyIndex(&self, id: u64, nome: *const u16, i: *mut u32) -> HRESULT;
    unsafe fn GetProperty(&self, id: u64, i: u32, valor: *mut u64) -> HRESULT;
    unsafe fn ReplaceResource(&self, dicionario: u64, chave: u64, valor: u64) -> HRESULT;
    unsafe fn RenderTargetBitmap(&self, id: u64, o: *const c_void, b: *mut *mut c_void) -> HRESULT;
}
#[interface("0E79C6E0-85A0-4BE8-B41A-655CF1FD19BD")]
unsafe trait IVisualTreeService3: IVisualTreeService2 {
    unsafe fn ResolveResource(&self, id: u64, nome: *const u16, tipo: i32, i: u32) -> HRESULT;
}

static SERVICOS: Mutex<Option<Servicos>> = Mutex::new(None);
pub fn guardar(s: &Servicos) {
    if let Ok(mut g) = SERVICOS.lock() {
        *g = Some(s.clone());
    }
}

/// O aplicativo junta varios dicionarios, e cada um tem um por tema.
unsafe fn dicionarios(d: &IUnknown, fundo: u32, saida: &mut Vec<IMap<IInspectable, IInspectable>>) {
    unsafe {
        let Some(r) = (fundo < 4).then(|| como(d, &DICIONARIO)).flatten() else { return };
        if let Some(temas) = objeto(&r, 9).and_then(|t| t.cast::<IMap<IInspectable, IInspectable>>().ok()) {
            for nome in ["Default", "Dark", "Light"] {
                if let Some(x) = pegar(&temas, nome).and_then(|x| x.cast().ok()) {
                    saida.push(x);
                }
            }
        }
        let Some(lista) = objeto(&r, 8) else { return };
        let mut n = 0u32;
        let _ = metodo::<Pegar<u32>>(&lista, 7)(lista.as_raw(), &mut n);
        type Em = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT;
        for i in 0..n {
            let mut x = std::ptr::null_mut();
            if metodo::<Em>(&lista, 6)(lista.as_raw(), i, &mut x).is_ok() && !x.is_null() {
                dicionarios(&IUnknown::from_raw(x), fundo + 1, saida);
            }
        }
    }
}
fn pegar(m: &IMap<IInspectable, IInspectable>, nome: &str) -> Option<IUnknown> {
    let chave = PropertyValue::CreateString(&HSTRING::from(nome)).ok()?;
    if !m.HasKey(&chave).ok()? {
        return None;
    }
    m.Lookup(&chave).ok()?.cast().ok()
}

/// O elemento acabou de receber `original` de volta: liga a propriedade de novo ao recurso de onde ele veio.
/// Se o nome nao for conhecido, fica o pincel devolvido. Chamar na thread do elemento.
pub unsafe fn religar(o: &IUnknown, propriedade: PCWSTR, original: &IUnknown) {
    unsafe {
        let Some(s) = SERVICOS.lock().ok().and_then(|g| g.clone()) else { return };
        let r = (|| {
            let original = original.cast::<IUnknown>().ok()?;
            let arvore = s.arvore.cast::<IVisualTreeService3>().ok()?;
            let mut a = std::ptr::null_mut();
            s.diag.GetApplication(&mut a).ok().ok()?;
            let app = (!a.is_null()).then(|| IUnknown::from_raw(a))?;
            let mut todos = Vec::new();
            dicionarios(&objeto(&como(&app, &APLICATIVO)?, 6)?, 0, &mut todos);
            let nome = NOMES.iter().find(|n| todos.iter().any(|d| pegar(d, n).as_ref() == Some(&original)))?;
            let (mut id, mut i) = (0, 0);
            let objeto = o.cast::<IInspectable>().ok()?;
            s.diag.GetHandleFromIInspectable(objeto.as_raw(), &mut id).ok().ok()?;
            arvore.GetPropertyIndex(id, propriedade.0, &mut i).ok().ok()?;
            Some((*nome, arvore.ResolveResource(id, HSTRING::from(*nome).as_ptr(), 1, i)))
        })();
        log(|| format!("religar {} -> {r:?}", propriedade.to_string().unwrap_or_default()));
    }
}
