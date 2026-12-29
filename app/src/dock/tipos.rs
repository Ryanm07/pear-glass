//! O que a lista de apps e a dock combinam entre si.

/// Um lugar na dock: um app fixado, aberto, ou os dois.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// AppUserModelID quando existe; senao o caminho completo do executavel.
    pub id: String,
    pub nome: String,
    pub fixado: bool,
    /// HWND das janelas dele, a usada por ultimo primeiro. Vazio = fechado.
    pub janelas: Vec<isize>,
    /// Uma delas esta em primeiro plano.
    pub ativo: bool,
    /// Pediu atencao e ainda nao foi visto.
    pub chama: bool,
}

/// Imagem quadrada em BGRA, com a cor ja multiplicada pela transparencia, de cima para baixo.
#[derive(Clone, Debug, PartialEq)]
pub struct Icone {
    pub id: String,
    pub lado: u32,
    pub px: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Novidade {
    /// A lista inteira, na ordem da dock: fixados primeiro, depois os outros na ordem em que abriram.
    Lista(Vec<App>),
    /// Vem uma vez por app; de novo so se a imagem mudar.
    Icone(Icone),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pedido {
    /// Fechado: abre. Aberto atras: traz para a frente. Ja na frente: minimiza, ou passa para a proxima janela dele.
    Clicar(String),
    NovaJanela(String),
    Fechar(String),
    Fixar(String, bool),
}
