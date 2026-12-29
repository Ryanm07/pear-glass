# Pear Glass: vidro líquido (liquid glass) no Windows 11

[English](README.md)

**O Pear Glass é um programa gratuito e de código aberto que deixa o Windows 11 com visual de vidro líquido, com uma dock opcional no estilo do Mac.** A barra de tarefas original, o volume, o menu Iniciar, a busca, os ajustes rápidos, o calendário, os menus do botão direito, o Explorador de Arquivos e as Configurações passam a ser de vidro de verdade, que deixa ver e entorta o que está atrás.

![Pear Glass no Windows 11: dock de vidro com aumento dos ícones, efeito gênio ao minimizar uma janela e menu do botão direito em vidro](imagens/demo.gif)

Não tem instalador e não troca nenhum arquivo do sistema. Abriu, aplicou. Fechou, o Windows volta ao que era. É feito em Rust e desenha pela placa de vídeo.

**Esta é uma versão beta.** Foi testada em um único computador: Windows 11 Pro de 64 bits, compilação 26300, com placa NVIDIA. Pode falhar em outras versões. Se algo quebrar, abra uma issue com o registro (ícone perto do relógio > **Abrir a pasta do registro**).

## O que ele tem de diferente

- **Mantém a barra de tarefas original do Windows 11.** Muitas barras de vidro trocam a do Windows por outra. Aqui o vidro fica atrás da original, e os botões, menus e notificações continuam funcionando.
- **Vai além da barra.** Menu Iniciar, busca, volume, ajustes rápidos, calendário, miniaturas, menus do botão direito, Explorador de Arquivos e Configurações usam o mesmo vidro.
- **A dock é opcional.** Use só o vidro, só a dock com o efeito gênio, ou os dois.
- **É um programa só.** Não precisa do Windhawk nem de outra ferramenta.

## Resumo

| | |
|---|---|
| **Preço e licença** | Grátis, código aberto, GPL-3.0 |
| **Precisa de** | Windows 11 de 64 bits, versão 22H2 ou mais nova |
| **Memória parado** | Cerca de 70 MB de RAM, menos de 1% de um PC com 8 GB |
| **Memória de vídeo parado** | Cerca de 60 a 85 MB, que saem da RAM em PCs sem placa dedicada |
| **Instalador** | Nenhum: um arquivo só, `PearGlass.exe` |
| **Idiomas** | English, Português, Español, Français, Deutsch, Русский, 日本語, 简体中文 |
| **Acesso à internet** | Nenhum |
| **Feito com** | Rust, Direct3D 11 e DirectComposition |

Memória medida no Windows 11 compilação 26300 com uma RTX 3060 Ti, um monitor de 2560x1440 e um de 1440x2560, com a dock nos dois.

## O que ele faz

São duas partes, cada uma com a sua chave nos ajustes. Use só uma ou as duas.

### Vidro líquido no Windows 11 (ligado de fábrica)

- **Barra de tarefas** de vidro, inteira ou em ilhas. É a barra do próprio Windows, não uma imitação por cima.
- **Volume** que nasce da barra como uma gota e volta para ela.
- **Painéis** do Windows: internet e som, calendário e notificações, ícones ocultos, miniaturas das janelas e dicas.
- **Menu Iniciar e busca**, com transparência própria.
- **Menus do botão direito**, na área de trabalho, nas pastas e na barra.
- **Explorador de Arquivos e Configurações do Windows** em vidro fosco, fácil de ler, com controle de quanto é fosco. Os dois vêm desligados e precisam do tema escuro do Windows.
- **Música na barra**: capa, nome e botões do que estiver tocando em qualquer player que converse com o Windows.
- **Papel de parede ao vivo**: o vidro acompanha o movimento do Wallpaper Engine.
- **Luz que segue o mouse** pelo vidro. Quem prefere o vidro parado desliga nos ajustes.
- **Ajustes** de transparência, curva, profundidade, cor e brilho, com efeito na hora.

### Dock para Windows 11 (desligada de fábrica)

- **Dock no estilo do Mac** no lugar da barra de tarefas: embaixo, em cima ou nas laterais, no monitor principal, no outro ou nos dois.
- **Tamanho**, aumento dos ícones com o ponteiro, busca e idioma do teclado à escolha.
- **Efeito gênio**, como no Mac: a janela escorre para o ícone dela ao minimizar e volta dele. Tem chave própria e também vem desligado.

O Pear Glass fala 8 idiomas: português, inglês, espanhol, francês, alemão, russo, japonês e chinês simplificado. Ele segue o idioma do Windows, e dá para escolher outro nos ajustes.

## Usar

1. Abra o `PearGlass.exe`. Não tem instalador.
2. Clique no ícone perto do relógio para abrir os ajustes.
3. Para desfazer, clique com o botão direito no ícone e escolha **Desfazer e sair**.

Para tirar tudo do computador, rode o comando abaixo e depois apague o `PearGlass.exe`:

```powershell
.\PearGlass.exe --remover
```

Ele fecha o programa, desliga o início com o Windows e apaga os arquivos que criou em `%USERPROFILE%\.liquid-windows`.

Precisa do Windows 11 de 64 bits, versão 22H2 ou mais nova. Uma placa com DirectX 11 é recomendada: sem ela o programa funciona pelo processador e gasta bem mais.

## Perguntas

### Como colocar vidro líquido (liquid glass) no Windows 11?

Baixe o Pear Glass e abra o `PearGlass.exe`. O vidro já entra na barra de tarefas, no menu Iniciar, nos painéis e nos menus. Não precisa de outro programa.

### Ele deixa a barra de tarefas do Windows 11 transparente?

Sim, e vai além. Uma barra transparente só mostra o papel de parede. O Pear Glass entorta a imagem nas bordas, embaça, dá cor e reflete a luz, e também mostra as janelas que estão atrás. O controle de transparência vai do fosco ao cristal.

### Dá para ter a dock do Mac no Windows 11 sem o vidro?

Dá. Ligue a **Dock** e desligue o **Pear Glass** nos ajustes. O efeito gênio tem chave própria.

### Ele troca a barra ou arquivos do Windows?

Nenhum arquivo é trocado. O vidro fica atrás da barra do próprio Windows. Com a dock ligada, a barra só fica escondida, e volta quando você desliga a dock ou fecha o programa.

### Quanta memória ele usa?

Cerca de 70 MB de RAM parado, no computador de teste: menos de 1% de um PC com 8 GB. Com a janela de ajustes aberta, chega a uns 80 MB. Ele também usa de 60 a 85 MB de memória de vídeo, que saem da RAM em PCs sem placa dedicada.

### Funciona no Windows 10?

Não. Precisa do Windows 11, versão 22H2 ou mais nova.

### Em quais idiomas ele funciona?

Português, inglês, espanhol, francês, alemão, russo, japonês e chinês simplificado. O programa segue o idioma do Windows. Para trocar, abra os ajustes e clique no nome do idioma, no alto. Se alguma tradução estiver estranha, abra uma issue.

### É de graça?

É. É software livre, sob a GPL, sem anúncio, conta ou versão paga.

## O aviso do Windows e do antivírus

O programa **não é assinado**, então o SmartScreen pode avisar na primeira vez. O antivírus também pode desconfiar, e o motivo é real: para trocar o fundo da barra e dos painéis, o Pear Glass carrega uma DLL dentro do Explorer e dos processos do menu Iniciar, da busca e dos painéis, e das Configurações se você ligar o vidro nelas. Alguns programas maliciosos usam a mesma técnica.

Não desligue a sua proteção por causa dele. Na dúvida, leia o código e compile você mesmo.

## Se algo der errado

- Se o Explorer cair três vezes seguidas, o Pear Glass para sozinho, devolve a barra original e não abre mais com o Windows. Abrir à mão libera de novo.
- Se o programa for encerrado à força, a barra volta ao normal sozinha.

## Limites conhecidos

- Os menus do botão direito são de vidro na barra, no botão Iniciar, nos ícones dos programas, na área de trabalho e nas pastas. O menu de uma pasta que outro programa abriu em um Explorer separado ainda fica com o visual do Windows, assim como o menu clássico de "Mostrar mais opções".
- O efeito gênio vale para o botão de minimizar, o clique na dock e, com vídeo em tela cheia no navegador, o atalho Windows+↓. Windows+D, Windows+M e Windows+↓ em janelas comuns mantêm a animação do Windows, e jogos ficam de fora.
- Com a dock em cima ou nas laterais, o Iniciar e os painéis do Windows continuam abrindo embaixo.
- O vidro nas Configurações é novo. Os outros aplicativos do Windows mantêm o visual deles.
- Ainda sem teste: alto contraste, barra que se esconde sozinha, toque, placas AMD e Intel e outras versões do Windows 11.
- Uma atualização do Windows pode mudar os painéis por dentro e deixar algum deles sem vidro.
- Pode brigar com outros programas que mexem na barra ou no menu Iniciar.

## Privacidade

O Pear Glass não acessa a internet e não coleta nada. A imagem de trás do vidro é lida da tela, usada na placa de vídeo e descartada. Ajustes e registro ficam só em `%USERPROFILE%\.liquid-windows`.

## Compilar

Precisa do [Rust](https://rustup.rs) e das ferramentas de C++ da Microsoft, que o instalador do Rust oferece.

```powershell
powershell -ExecutionPolicy Bypass -File construir.ps1
```

O programa sai em `target\release\PearGlass.exe`. Testes:

```powershell
cargo test --release
```

São duas partes: `app` desenha o vidro, e `tap` é a DLL que esconde os fundos do Windows e os devolve na saída.

## Licença

Copyright (C) 2026 Ryanm07

Software livre, sob a [GNU GPL, versão 3](LICENSE). Você pode usar, estudar e mudar. Quem distribuir uma cópia ou uma versão baseada neste código precisa manter o aviso de autoria, publicar o código inteiro sob a mesma licença e dizer o que mudou.

O nome "Pear Glass" e o ícone não entram nessa licença. Versões modificadas precisam usar outro nome e outro ícone.

Vem sem nenhuma garantia. As bibliotecas usadas estão em [TERCEIROS.txt](TERCEIROS.txt).

O Pear Glass não tem ligação com a Microsoft nem com a Apple.
