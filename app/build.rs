//! Gera o icone da pera e coloca no executavel.
#[path = "src/pera.rs"]
mod pera;

/// Compilar o shader ao abrir custava mais de um segundo.
fn shaders() {
    use windows::{Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile}, core::*};
    println!("cargo:rerun-if-changed=src/vidro.hlsl");
    let fonte = std::fs::read("src/vidro.hlsl").unwrap();
    let saida = std::env::var("OUT_DIR").unwrap();
    for nome in ["vs", "ps_barra", "ps_volume", "ps_painel", "ps_soltos", "ps_colar", "ps_peca", "ps_ampliar"] {
        let entrada = std::ffi::CString::new(nome).unwrap();
        let modelo = if nome == "vs" { s!("vs_5_0") } else { s!("ps_5_0") };
        let (mut cod, mut erro) = (None, None);
        unsafe {
            let r = D3DCompile(fonte.as_ptr() as _, fonte.len(), s!("vidro.hlsl"), None, None, PCSTR(entrada.as_ptr() as _), modelo,
                D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut cod, Some(&mut erro));
            let b = if r.is_ok() { cod.unwrap() } else { erro.unwrap_or_else(|| panic!("{nome}: {r:?}")) };
            let b = std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize());
            assert!(r.is_ok(), "{nome}: {}", String::from_utf8_lossy(b));
            std::fs::write(format!("{saida}/{nome}.cso"), b).unwrap();
        }
    }
}

fn main() {
    shaders();
    println!("cargo:rerun-if-changed=src/pera.rs");
    let tamanhos = [16usize, 24, 32, 48, 256];
    let mut ico: Vec<u8> = Vec::new();
    ico.extend([0u16, 1, tamanhos.len() as u16].iter().flat_map(|v| v.to_le_bytes()));
    let mut corpo: Vec<u8> = Vec::new();
    for n in tamanhos {
        let mascara = n.div_ceil(32) * 4 * n;
        let total = 40 + n * n * 4 + mascara;
        // 256 se escreve 0 no formato ICO.
        ico.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((total as u32).to_le_bytes());
        ico.extend(((6 + 16 * tamanhos.len() + corpo.len()) as u32).to_le_bytes());
        for v in [40u32, n as u32, 2 * n as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            corpo.extend(v.to_le_bytes());
        }
        for linha in pera::pera(n).chunks(n * 4).rev() {
            corpo.extend(linha);
        }
        corpo.extend(vec![0u8; mascara]);
    }
    ico.extend(corpo);
    let arq = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("pera.ico");
    std::fs::write(&arq, ico).unwrap();
    let mut r = winresource::WindowsResource::new();
    r.set_icon(arq.to_str().unwrap());
    r.set("ProductName", "Pear Glass");
    r.set("FileDescription", "Pear Glass");
    r.compile().unwrap();
}
