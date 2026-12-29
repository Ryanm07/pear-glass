//! Volume do dispositivo padrao: le o nivel e avisa a janela quando ele muda.
use windows::{
    Win32::{
        Foundation::*,
        Media::Audio::{Endpoints::*, *},
        System::Com::*,
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::*,
};

/// Guarda a janela como numero: HWND nao pode atravessar threads.
#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient)]
struct Aviso {
    janela: isize,
    msg_volume: u32,
    msg_troca: u32,
}
impl Aviso {
    fn mandar(&self, msg: u32) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.janela as _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}
impl IAudioEndpointVolumeCallback_Impl for Aviso_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.mandar(self.msg_volume);
        Ok(())
    }
}
impl IMMNotificationClient_Impl for Aviso_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, fluxo: EDataFlow, papel: ERole, _: &PCWSTR) -> Result<()> {
        if fluxo == eRender && papel == eConsole {
            self.mandar(self.msg_troca);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub struct Som {
    lista: IMMDeviceEnumerator,
    volume: Option<IAudioEndpointVolume>,
    no_volume: IAudioEndpointVolumeCallback,
    na_lista: IMMNotificationClient,
}

impl Som {
    pub fn novo(janela: HWND, msg_volume: u32, msg_troca: u32) -> Result<Self> {
        unsafe {
            let lista: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let na_lista: IMMNotificationClient = Aviso { janela: janela.0 as isize, msg_volume, msg_troca }.into();
            let no_volume = na_lista.cast()?;
            lista.RegisterEndpointNotificationCallback(&na_lista)?;
            let mut s = Self { lista, volume: None, no_volume, na_lista };
            s.religar();
            Ok(s)
        }
    }

    /// Chamado quando o usuario troca de fone para caixa, por exemplo.
    pub fn religar(&mut self) {
        unsafe {
            self.soltar();
            self.volume = (|| {
                let v: IAudioEndpointVolume =
                    self.lista.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
                v.RegisterControlChangeNotify(&self.no_volume)?;
                Result::Ok(v)
            })()
            .ok();
        }
    }

    fn soltar(&mut self) {
        if let Some(v) = self.volume.take() {
            unsafe {
                let _ = v.UnregisterControlChangeNotify(&self.no_volume);
            }
        }
    }

    /// (nivel de 0 a 1, mudo)
    pub fn ler(&self) -> Option<(f32, bool)> {
        unsafe {
            let v = self.volume.as_ref()?;
            Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool()))
        }
    }
}

impl Drop for Som {
    fn drop(&mut self) {
        self.soltar();
        unsafe {
            let _ = self.lista.UnregisterEndpointNotificationCallback(&self.na_lista);
        }
    }
}
