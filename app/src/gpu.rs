//! Direct3D 11 + DirectComposition: um dispositivo, um par de shaders e uma superficie por janela.
use crate::opcoes;
use std::{cell::{Cell, OnceCell}, ffi::c_void, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            DirectComposition::*,
            Dxgi::{Common::*, *},
        },
    },
    core::*,
};

/// Shaders ja compilados pelo build.rs a partir de vidro.hlsl.
macro_rules! pronto {
    ($nome:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $nome, ".cso"))
    };
}

/// Espelho do cbuffer do shader.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Constantes {
    pub tam: [f32; 2],
    pub tex_tam: [f32; 2],
    pub tex_org: [f32; 2],
    pub esc: f32,
    pub claro: f32,
    pub rato: [f32; 4],
    pub onda: [f32; 4],
    pub forma: [f32; 4],
    pub vol: [f32; 4],
    pub ajuste: [f32; 4],
    /// Cor, profundidade, apoio escuro para texto, paineis soltos.
    pub ajuste2: [f32; 4],
    /// Cor escolhida e forca dela.
    pub tinta: [f32; 4],
    /// Formas: centro x, meia largura, meia altura, centro y (so nos paineis).
    pub ilhas: [[f32; 4]; 4],
    pub ctl: [[f32; 4]; 32],
    /// Continuacao de `ctl`: no shader e uma lista so, de 34.
    pub mais: [[f32; 4]; 2],
}

pub struct Textura {
    pub tex: ID3D11Texture2D,
    pub srv: ID3D11ShaderResourceView,
    rtv: ID3D11RenderTargetView,
    pub tam: (u32, u32),
    niveis: u32,
}

pub struct Gpu {
    pub nome: String,
    /// Quem desenha e o processador: vale poupar.
    pub fraca: bool,
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub dxgi: IDXGIDevice,
    fabrica: IDXGIFactory2,
    dcomp: IDCompositionDevice,
    vs: ID3D11VertexShader,
    /// Na ordem de `Desenho`, com o de colar janelas no fim. O da janelinha so nasce se ela abrir.
    ps: [OnceCell<ID3D11PixelShader>; 7],
    mistura: ID3D11BlendState,
    cb: ID3D11Buffer,
    liso: ID3D11SamplerState,
    /// Limpezas que faltam e quando fazer a proxima.
    faxina: Cell<(u8, Option<Instant>)>,
}

pub struct Superficie {
    sc: IDXGISwapChain1,
    rtv: ID3D11RenderTargetView,
    pub tam: (u32, u32),
    _alvo: IDCompositionTarget,
    _visual: IDCompositionVisual,
}

const COLAR: usize = 4;
const PECA: usize = 5;
const AMPLIAR: usize = 6;

/// O icone guardado serve a dock no maior tamanho; na menor ele encolhe 3 vezes, e sem niveis ficaria serrilhado.
const NIVEIS_ICONE: u32 = 3;
/// Os icones da dock, um por fatia da mesma textura.
pub struct Prateleira {
    tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    pub lado: u32,
    pub fatias: u32,
}
/// Uma coisa desenhada por cima do vidro. `onde` = canto e tamanho, em pixels da janela.
#[derive(Clone, Copy)]
pub struct Peca {
    pub onde: [f32; 4],
    pub tipo: Tipo,
    pub alfa: f32,
}
#[derive(Clone, Copy)]
pub enum Tipo {
    /// Fatia da prateleira e quanto esta apertado.
    Icone(u32, f32),
    /// Placa de dois lugares: uma metade em cada fatia.
    Placa(u32, u32, f32),
    Ponto,
    /// Copia a mascara de texto, pixel a pixel.
    Texto,
    Risco,
    /// Fundo do nome do app.
    Balao,
    /// Retangulo claro atras da opcao do menu, com este raio.
    Realce(f32),
}
#[derive(Clone, Copy)]
pub enum Desenho {
    Barra,
    Volume,
    Painel,
    Soltos,
}

impl Gpu {
    pub fn novo() -> Result<Self> {
        unsafe {
            let criar = |tipo| -> Result<(ID3D11Device, ID3D11DeviceContext)> {
                let (mut dev, mut ctx) = (None, None);
                D3D11CreateDevice(None, tipo, HMODULE::default(),
                    // Sem as threads de apoio do driver: o desenho e pouco e elas so ocupam memoria.
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                    // Os shaders pedem nivel 11; placa mais antiga cai no processador.
                    Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
                Ok((dev.unwrap(), ctx.unwrap()))
            };
            // Sem placa de video que sirva (maquina virtual, driver quebrado), o processador desenha.
            let (dev, ctx) = if opcoes::tem("--warp") { criar(D3D_DRIVER_TYPE_WARP) } else { criar(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| criar(D3D_DRIVER_TYPE_WARP)) }?;
            // A captura mexe no mesmo dispositivo em outra thread.
            let _ = ctx.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let dxgi: IDXGIDevice = dev.cast()?;
            let placa = dxgi.GetAdapter()?;
            let ficha = placa.GetDesc()?;
            let nome = String::from_utf16_lossy(&ficha.Description).trim_end_matches('\0').to_owned();
            // O desenhista por processador da Microsoft se apresenta como placa em algumas maquinas virtuais.
            let fraca = (ficha.VendorId, ficha.DeviceId) == (0x1414, 0x8C);
            let fabrica: IDXGIFactory2 = placa.GetParent()?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let (mut vs, mut cb, mut liso, mut mistura) = (None, None, None, None);
            dev.CreateVertexShader(pronto!("vs"), None, Some(&mut vs))?;
            let mut m = D3D11_BLEND_DESC::default();
            m.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            dev.CreateBlendState(&m, Some(&mut mistura))?;
            dev.CreateBuffer(&D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Constantes>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            }, None, Some(&mut cb))?;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_MIRROR,
                AddressV: D3D11_TEXTURE_ADDRESS_MIRROR,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            }, Some(&mut liso))?;
            let g = Self {
                nome, fraca, dev, ctx, dxgi, fabrica, dcomp,
                vs: vs.unwrap(), ps: Default::default(), mistura: mistura.unwrap(), cb: cb.unwrap(), liso: liso.unwrap(), faxina: Cell::default(),
            };
            // Prontos antes da hora: compilar no primeiro uso atrasava o vidro em uns 5 quadros. So o da janelinha espera.
            for i in [Desenho::Barra as usize, Desenho::Volume as usize, Desenho::Soltos as usize, COLAR, AMPLIAR] {
                g.pintor(i)?;
            }
            Ok(g)
        }
    }

    fn pintor(&self, i: usize) -> Result<&ID3D11PixelShader> {
        if self.ps[i].get().is_none() {
            let cod: &[u8] = match i {
                0 => pronto!("ps_barra"),
                1 => pronto!("ps_volume"),
                2 => pronto!("ps_painel"),
                3 => pronto!("ps_soltos"),
                PECA => pronto!("ps_peca"),
                AMPLIAR => pronto!("ps_ampliar"),
                _ => pronto!("ps_colar"),
            };
            let mut p = None;
            unsafe { self.dev.CreatePixelShader(cod, None, Some(&mut p))? };
            let _ = self.ps[i].set(p.unwrap());
        }
        Ok(self.ps[i].get().unwrap())
    }

    /// Textura de fundo com niveis menores prontos, que servem de desfoque barato.
    pub fn textura(&self, w: u32, h: u32) -> Result<Textura> {
        self.criar(w, h, 4)
    }
    /// So o tamanho cheio, para o que e copiado pixel a pixel.
    pub fn textura_lisa(&self, w: u32, h: u32) -> Result<Textura> {
        self.criar(w, h, 1)
    }
    fn criar(&self, w: u32, h: u32, niveis: u32) -> Result<Textura> {
        // Textura minuscula nao tem tantos niveis.
        let niveis = niveis.min(w.max(h).max(1).ilog2() + 1);
        unsafe {
            let (mut tex, mut srv) = (None, None);
            self.dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC {
                Width: w, Height: h, MipLevels: niveis, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: if niveis > 1 { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 },
            }, None, Some(&mut tex))?;
            let tex: ID3D11Texture2D = tex.unwrap();
            self.dev.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            // Cinza escuro ate chegar a primeira imagem.
            let mut rtv = None;
            self.dev.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
            let rtv: ID3D11RenderTargetView = rtv.unwrap();
            self.ctx.ClearRenderTargetView(&rtv, &[0.19, 0.19, 0.19, 1.0]);
            let srv: ID3D11ShaderResourceView = srv.unwrap();
            if niveis > 1 {
                self.ctx.GenerateMips(&srv);
            }
            Ok(Textura { tex, srv, rtv, tam: (w, h), niveis })
        }
    }

    /// Algo grande foi descartado. A placa ainda pode estar usando: limpa agora e de novo logo depois,
    /// senao o driver segura a memoria ate a proxima vez.
    pub fn liberar(&self) {
        self.limpar();
        self.faxina.set((2, Some(Instant::now() + Duration::from_millis(500))));
    }
    /// Uma vez por volta do laco principal.
    pub fn cuidar(&self, agora: Instant) {
        if let (n, Some(t)) = self.faxina.get() && agora >= t {
            self.limpar();
            self.faxina.set((n - 1, (n > 1).then(|| agora + Duration::from_millis(1500))));
        }
    }
    fn limpar(&self) {
        unsafe {
            self.ctx.ClearState();
            self.ctx.Flush();
            if let Ok(d) = self.dev.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }

    pub fn enviar(&self, t: &Textura, bgra: &[u8]) {
        assert!(bgra.len() >= (t.tam.0 * t.tam.1 * 4) as usize);
        unsafe {
            self.ctx.UpdateSubresource(&t.tex, 0, None, bgra.as_ptr() as *const c_void, t.tam.0 * 4, 0);
            if t.niveis > 1 {
                self.ctx.GenerateMips(&t.srv);
            }
        }
    }

    pub fn superficie(&self, hwnd: HWND, w: u32, h: u32) -> Result<Superficie> {
        unsafe {
            let sc = self.fabrica.CreateSwapChainForComposition(&self.dev, &DXGI_SWAP_CHAIN_DESC1 {
                Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            }, None)?;
            let mut rtv = None;
            self.dev.CreateRenderTargetView(&sc.GetBuffer::<ID3D11Texture2D>(0)?, None, Some(&mut rtv))?;
            let alvo = self.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = self.dcomp.CreateVisual()?;
            visual.SetContent(&sc)?;
            alvo.SetRoot(&visual)?;
            self.dcomp.Commit()?;
            Ok(Superficie { sc, rtv: rtv.unwrap(), tam: (w, h), _alvo: alvo, _visual: visual })
        }
    }

    /// Monta em `destino` o que esta atras do vidro: papel de parede e, por cima, as janelas,
    /// cada uma na posicao e no tamanho reais (canto e tamanho). `camadas` vem do fundo para a frente.
    pub fn compor(&self, destino: &Textura, papel: &Textura, camadas: &[(&Textura, [f32; 4])]) {
        let Ok(colar) = self.pintor(COLAR) else { return };
        unsafe {
            let x = &self.ctx;
            x.CopySubresourceRegion(&destino.tex, 0, 0, 0, 0, &papel.tex, 0, None);
            x.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: destino.tam.0 as f32, Height: destino.tam.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            x.OMSetRenderTargets(Some(&[Some(destino.rtv.clone())]), None);
            x.OMSetBlendState(&self.mistura, None, u32::MAX);
            x.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            x.VSSetShader(&self.vs, None);
            x.PSSetShader(colar, None);
            x.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            x.PSSetSamplers(0, Some(&[Some(self.liso.clone())]));
            for (t, [x0, y0, w, h]) in camadas {
                let c = Constantes { tex_tam: [t.tam.0 as f32, t.tam.1 as f32], tex_org: [*x0, *y0], tam: [*w, *h], ..Default::default() };
                x.UpdateSubresource(&self.cb, 0, None, &c as *const _ as *const c_void, 0, 0);
                x.PSSetShaderResources(0, Some(&[Some(t.srv.clone())]));
                x.Draw(3, 0);
            }
            x.PSSetShaderResources(0, Some(&[None]));
            x.OMSetRenderTargets(None, None);
            x.OMSetBlendState(None, None, u32::MAX);
            x.GenerateMips(&destino.srv);
        }
    }

    /// Enche `destino` com um pedaco de `de`, ampliado. `canto` = onde ele comeca la, `passo` = quanto anda por pixel
    /// daqui, `limite` = ate onde a imagem vale.
    pub fn ampliar(&self, destino: &Textura, de: &ID3D11Texture2D, canto: [f32; 2], passo: f32, limite: [i32; 2]) -> Result<()> {
        let ps = self.pintor(AMPLIAR)?;
        unsafe {
            let (mut srv, mut d) = (None, D3D11_TEXTURE2D_DESC::default());
            self.dev.CreateShaderResourceView(de, None, Some(&mut srv))?;
            de.GetDesc(&mut d);
            let x = &self.ctx;
            let c = Constantes { tex_tam: [d.Width as f32, d.Height as f32], tex_org: canto, esc: passo, tam: [limite[0] as f32, limite[1] as f32], ..Default::default() };
            x.UpdateSubresource(&self.cb, 0, None, &c as *const _ as *const c_void, 0, 0);
            x.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: destino.tam.0 as f32, Height: destino.tam.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            x.OMSetRenderTargets(Some(&[Some(destino.rtv.clone())]), None);
            x.OMSetBlendState(None, None, u32::MAX);
            x.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            x.VSSetShader(&self.vs, None);
            x.PSSetShader(ps, None);
            x.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            x.PSSetSamplers(0, Some(&[Some(self.liso.clone())]));
            x.PSSetShaderResources(0, Some(&[srv]));
            x.Draw(3, 0);
            x.PSSetShaderResources(0, Some(&[None]));
            x.OMSetRenderTargets(None, None);
            x.GenerateMips(&destino.srv);
        }
        Ok(())
    }

    pub fn desenhar(&self, s: &Superficie, qual: Desenho, c: &Constantes, fundo: &Textura, mascara: Option<&Textura>) -> Result<()> {
        self.desenhar_com(s, qual, c, fundo, mascara, None)
    }

    pub fn desenhar_com(&self, s: &Superficie, qual: Desenho, c: &Constantes, fundo: &Textura, mascara: Option<&Textura>, capa: Option<&Textura>) -> Result<()> {
        self.pintar(s, qual, c, fundo, mascara, capa, None)?;
        self.mostrar(s)
    }
    pub fn mostrar(&self, s: &Superficie) -> Result<()> {
        unsafe { s.sc.Present(0, DXGI_PRESENT(0)).ok() }
    }

    pub fn prateleira(&self, lado: u32, fatias: u32) -> Result<Prateleira> {
        unsafe {
            let (mut tex, mut srv) = (None, None);
            self.dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC {
                Width: lado, Height: lado, MipLevels: NIVEIS_ICONE, ArraySize: fatias, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                ..Default::default()
            }, None, Some(&mut tex))?;
            let tex: ID3D11Texture2D = tex.unwrap();
            // Com uma fatia so, a visao automatica nao seria de lista, e o shader pede lista.
            self.dev.CreateShaderResourceView(&tex, Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2DARRAY,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DArray: D3D11_TEX2D_ARRAY_SRV { MostDetailedMip: 0, MipLevels: NIVEIS_ICONE, FirstArraySlice: 0, ArraySize: fatias } },
            }), Some(&mut srv))?;
            Ok(Prateleira { tex, srv: srv.unwrap(), lado, fatias })
        }
    }
    /// `bgra` com a cor ja multiplicada pela transparencia.
    pub fn guardar(&self, p: &Prateleira, fatia: u32, bgra: &[u8]) {
        assert!(fatia < p.fatias && bgra.len() >= (p.lado * p.lado * 4) as usize);
        unsafe {
            self.ctx.UpdateSubresource(&p.tex, fatia * NIVEIS_ICONE, None, bgra.as_ptr() as *const c_void, p.lado * 4, 0);
            self.ctx.GenerateMips(&p.srv);
        }
    }

    /// Por cima do que ja foi pintado neste quadro, na ordem da lista.
    pub fn pecas(&self, s: &Superficie, lista: &[Peca], p: &Prateleira, texto: &Textura, claro: f32, esc: f32) -> Result<()> {
        let pintor = self.pintor(PECA)?;
        unsafe {
            let x = &self.ctx;
            x.OMSetRenderTargets(Some(&[Some(s.rtv.clone())]), None);
            x.OMSetBlendState(&self.mistura, None, u32::MAX);
            x.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            x.VSSetShader(&self.vs, None);
            x.PSSetShader(pintor, None);
            x.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            x.PSSetSamplers(0, Some(&[Some(self.liso.clone())]));
            x.PSSetShaderResources(1, Some(&[Some(texto.srv.clone()), None, Some(p.srv.clone())]));
            for k in lista {
                // So os pixels da peca; a beirada quebrada quem amacia e o shader.
                let [l, t, w, h] = k.onde;
                let (l0, t0) = ((l - 1.0).floor().max(0.0), (t - 1.0).floor().max(0.0));
                let (r0, b0) = ((l + w + 1.0).ceil().min(s.tam.0 as f32), (t + h + 1.0).ceil().min(s.tam.1 as f32));
                if r0 <= l0 || b0 <= t0 || k.alfa <= 0.002 {
                    continue;
                }
                let (tipo, a, b) = match k.tipo {
                    Tipo::Icone(f, aperto) | Tipo::Placa(f, _, aperto) => (0.0, f as f32, aperto),
                    Tipo::Ponto => (1.0, 0.0, 0.0),
                    Tipo::Texto => (2.0, 0.0, 0.0),
                    Tipo::Risco => (3.0, 0.0, 0.0),
                    Tipo::Balao => (4.0, 0.0, 0.0),
                    Tipo::Realce(r) => (5.0, r, 0.0),
                };
                let tex_tam = if let Tipo::Placa(_, f, _) = k.tipo { [f as f32, 1.0] } else { [0.0; 2] };
                let c = Constantes { forma: k.onde, vol: [tipo, a, k.alfa, b], tex_tam, claro, esc, ..Default::default() };
                x.UpdateSubresource(&self.cb, 0, None, &c as *const _ as *const c_void, 0, 0);
                x.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: l0, TopLeftY: t0, Width: r0 - l0, Height: b0 - t0, MaxDepth: 1.0, ..Default::default() }]));
                x.Draw(3, 0);
            }
            x.PSSetShaderResources(1, Some(&[None, None, None]));
            x.OMSetBlendState(None, None, u32::MAX);
        }
        Ok(())
    }

    pub fn apagar(&self, s: &Superficie) {
        unsafe { self.ctx.ClearRenderTargetView(&s.rtv, &[0.0; 4]) };
    }
    /// Desenha o vidro sem mostrar ainda. `onde` = so este pedaco (canto e tamanho); sem ele, a janela toda.
    #[allow(clippy::too_many_arguments)]
    pub fn pintar(&self, s: &Superficie, qual: Desenho, c: &Constantes, fundo: &Textura, mascara: Option<&Textura>, capa: Option<&Textura>, onde: Option<[f32; 4]>) -> Result<()> {
        let pintor = self.pintor(qual as usize)?;
        unsafe {
            let x = &self.ctx;
            x.UpdateSubresource(&self.cb, 0, None, c as *const _ as *const c_void, 0, 0);
            let (l, t, r, b) = onde.map_or((0.0, 0.0, s.tam.0 as f32, s.tam.1 as f32), |[l, t, w, h]| {
                (l.floor().max(0.0), t.floor().max(0.0), (l + w).ceil().min(s.tam.0 as f32), (t + h).ceil().min(s.tam.1 as f32))
            });
            x.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: l, TopLeftY: t, Width: (r - l).max(0.0), Height: (b - t).max(0.0), MaxDepth: 1.0, ..Default::default() }]));
            x.OMSetRenderTargets(Some(&[Some(s.rtv.clone())]), None);
            x.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            x.VSSetShader(&self.vs, None);
            x.PSSetShader(pintor, None);
            x.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            x.PSSetSamplers(0, Some(&[Some(self.liso.clone())]));
            x.PSSetShaderResources(0, Some(&[Some(fundo.srv.clone()), mascara.map(|m| m.srv.clone()), capa.map(|m| m.srv.clone())]));
            x.Draw(3, 0);
            x.PSSetShaderResources(0, Some(&[None, None, None]));
        }
        Ok(())
    }
}

/// Repete cada peca muitas vezes e mostra quanto da placa ficou preso. Precisa de tela: `cargo test --release vaza -- --ignored --nocapture`.
#[cfg(test)]
mod testes {
    use super::*;
    use crate::{atras, captura, janela};
    use windows::Win32::UI::{HiDpi::*, WindowsAndMessaging::*};

    /// O mesmo contador do Gerenciador de Tarefas: enxerga tambem as imagens que vem da captura.
    fn usa(_: &Gpu) -> f64 {
        let pede = format!("((Get-Counter '\\GPU Process Memory(pid_{}_*)\\Dedicated Usage').CounterSamples | measure CookedValue -Sum).Sum", std::process::id());
        let s = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &pede]).output().unwrap();
        String::from_utf8_lossy(&s.stdout).trim().replace(',', ".").parse::<f64>().unwrap_or(f64::NAN) / 1048576.0
    }
    fn bombear(ms: u64) {
        let ate = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < ate {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn repetir(nome: &str, mut f: impl FnMut(&Gpu)) {
        let g = Gpu::novo().unwrap();
        bombear(300);
        let mut linha = format!("{nome:<22} {:6.1}", usa(&g));
        for n in 1..=40 {
            f(&g);
            g.limpar();
            if n % 20 == 0 {
                bombear(150);
                linha += &format!(" {:6.1}", usa(&g));
            }
        }
        bombear(1500);
        g.limpar();
        bombear(300);
        println!("{linha}  descanso {:6.1}", usa(&g));
    }

    #[test]
    #[ignore]
    fn medidas() {
        use windows::Win32::Graphics::Dwm::*;
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let v = janela::vidro(RECT { left: -20000, top: 0, right: -19984, bottom: 16 }).unwrap();
            for (id, r) in atras::abertas() {
                let mut w = RECT::default();
                let _ = GetWindowRect(HWND(id as _), &mut w);
                let t = DwmRegisterThumbnail(v, HWND(id as _));
                println!("MED moldura {}x{} janela {}x{} fonte {:?} max {}", r.right - r.left, r.bottom - r.top, w.right - w.left, w.bottom - w.top, t.and_then(|t| DwmQueryThumbnailSourceSize(t)), IsZoomed(HWND(id as _)).as_bool());
            }
        }
    }

    /// Espelho que cresce quando alguem usa e encolhe depois: a memoria volta?
    #[test]
    #[ignore]
    fn encolhe() {
        use windows::{Graphics::{SizeInt32, DirectX::DirectXPixelFormat}, Win32::Graphics::Dwm::*};
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
        }
        let g = Gpu::novo().unwrap();
        bombear(300);
        println!("antes {:.1}", usa(&g));
        let mesa = unsafe { FindWindowW(w!("Progman"), None).unwrap() };
        let v = janela::vidro(RECT { left: -20000, top: 0, right: -20000 + 16, bottom: 16 }).unwrap();
        let mini = unsafe {
            let _ = ShowWindow(v, SW_SHOWNOACTIVATE);
            DwmRegisterThumbnail(v, mesa).unwrap()
        };
        let por = |w: i32, h: i32| unsafe {
            SetWindowPos(v, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
            let r = RECT { left: 0, top: 0, right: w, bottom: h };
            DwmUpdateThumbnailProperties(mini, &DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE, rcDestination: r, rcSource: r, fVisible: true.into(), ..Default::default() }).unwrap();
        };
        por(16, 16);
        let item = captura::item_da_janela(v).unwrap();
        let (pool, _s) = captura::iniciar(&g, &item, SizeInt32 { Width: 16, Height: 16 }, HWND::default(), WM_NULL, captura::INTERVALO_VIVO).unwrap();
        let d = captura::dispositivo(&g).unwrap();
        for (w, h) in [(16, 16), (2560, 1392), (16, 16), (2560, 1392), (16, 16), (2560, 1392), (16, 16)] {
            let t0 = Instant::now();
            por(w, h);
            pool.Recreate(&d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, SizeInt32 { Width: w, Height: h }).unwrap();
            let (mut n, mut primeira) = (0, None);
            while t0.elapsed() < Duration::from_millis(1200) {
                bombear(1);
                while let Ok(q) = pool.TryGetNextFrame() {
                    let c = q.ContentSize().unwrap();
                    if (c.Width, c.Height) == (w, h) {
                        n += 1;
                        primeira.get_or_insert(t0.elapsed().as_millis());
                    }
                    let _ = q.Close();
                }
            }
            g.limpar();
            bombear(300);
            g.limpar();
            println!("{w}x{h}: {n} quadros, primeiro em {primeira:?} ms, placa {:.1}", usa(&g));
        }
    }

    #[test]
    #[ignore]
    fn vaza() {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
        }
        let area = RECT { left: -6000, top: -6000, right: -5280, bottom: -5380 };
        repetir("textura", |g| drop(g.textura(720, 620).unwrap()));
        let vidro = |g: &Gpu, desenha: bool, avisa: bool| {
            let v = janela::vidro(area).unwrap();
            let s = g.superficie(v, 720, 620).unwrap();
            if desenha {
                let t = g.textura(720, 620).unwrap();
                g.desenhar(&s, Desenho::Soltos, &Constantes::default(), &t, None).unwrap();
            }
            drop(s);
            if avisa {
                unsafe { g.dcomp.Commit().unwrap() };
            }
            unsafe { DestroyWindow(v).unwrap() };
        };
        repetir("vidro", |g| vidro(g, false, false));
        repetir("vidro desenhado", |g| vidro(g, true, false));
        repetir("vidro + commit", |g| vidro(g, true, true));
        let mut imagens = 0;
        let gm = Gpu::novo().unwrap();
        let mesa = captura::Captura::nova(&gm, HWND::default(), WM_NULL, true, &[]).unwrap();
        bombear(200);
        repetir("mesa dorme e acorda", |_| {
            let t = gm.textura(720, 620).unwrap();
            assert!(mesa.dormir() && mesa.acordar(true));
            bombear(20);
            let veio = mesa.receber(&gm, &[captura::Pedaco { area: RECT { left: 100, top: 100, right: 820, bottom: 720 }, destino: &t, vazio: true }]);
            imagens += veio[0] as u32;
        });
        println!("{imagens} imagens da mesa");
        assert_eq!(imagens, 40);
        // Uma janela so do teste, fora da tela.
        let g0 = Gpu::novo().unwrap();
        let grande = RECT { left: -6000, top: -6000, right: -4000, bottom: -4800 };
        let v = janela::vidro(grande).unwrap();
        let s = g0.superficie(v, 2000, 1200).unwrap();
        let t = g0.textura(2000, 1200).unwrap();
        unsafe {
            let _ = ShowWindow(v, SW_SHOWNOACTIVATE);
        }
        let mut imagens = 0;
        let gj = Gpu::novo().unwrap();
        repetir("janela vai e volta", |_| {
            let g = &gj;
            let mut a = atras::Atras::default();
            a.seguir(g, &grande, Some(&[(v.0 as isize, grande)]), false, HWND::default(), WM_NULL, 0.016);
            for _ in 0..4 {
                g0.desenhar(&s, Desenho::Soltos, &Constantes::default(), &t, None).unwrap();
                bombear(16);
            }
            atras::receber(g);
            imagens += a.conferir() as u32;
        });
        println!("{imagens} imagens da janela");
        atras::soltar();
        assert!(imagens >= 39);
    }
}
