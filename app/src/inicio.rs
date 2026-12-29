//! Ligar junto com o Windows: uma tarefa de logon, que nao entra na fila atrasada dos outros programas.
use crate::janela;
use windows::{
    Win32::System::{Com::*, TaskScheduler::*, Variant::VARIANT},
    core::*,
};

const TAREFA: &str = "Pear Glass";

fn pasta() -> Result<ITaskFolder> {
    unsafe {
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let nada = VARIANT::default();
        s.Connect(&nada, &nada, &nada, &nada)?;
        s.GetFolder(&BSTR::from("\\"))
    }
}

fn escapar(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Prioridade 4 e a normal; sem dizer nada o Windows usaria 7, abaixo de todo mundo.
fn receita(usuario: &str, exe: &str) -> String {
    let (u, e) = (escapar(usuario), escapar(exe));
    format!(r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Aplica o vidro do Pear Glass ao entrar no Windows.</Description></RegistrationInfo>
<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{u}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="Author"><UserId>{u}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority><Enabled>true</Enabled></Settings>
<Actions Context="Author"><Exec><Command>{e}</Command><Arguments>{q}</Arguments></Exec></Actions>
</Task>"#, q = janela::QUIETO)
}

fn criar() -> Result<()> {
    let falta = |_| Error::from(windows::Win32::Foundation::E_FAIL);
    let usuario = format!("{}\\{}", std::env::var("USERDOMAIN").map_err(falta)?, std::env::var("USERNAME").map_err(falta)?);
    let exe = std::env::current_exe().map_err(|_| Error::from(windows::Win32::Foundation::E_FAIL))?;
    let nada = VARIANT::default();
    unsafe {
        pasta()?.RegisterTask(&BSTR::from(TAREFA), &BSTR::from(receita(&usuario, &exe.to_string_lossy())),
            TASK_CREATE_OR_UPDATE.0, &nada, &nada, TASK_LOGON_INTERACTIVE_TOKEN, &nada)?;
    }
    Ok(())
}

/// O programa que a tarefa abre, se ela existir e estiver ligada.
fn da_tarefa() -> Option<String> {
    unsafe {
        let t = pasta().ok()?.GetTask(&BSTR::from(TAREFA)).ok()?;
        t.Enabled().is_ok_and(|v| v.as_bool()).then_some(())?;
        comando(&t.Xml().ok()?.to_string())
    }
}

fn comando(xml: &str) -> Option<String> {
    let s = xml.split_once("<Command>")?.1.split_once("</Command>")?.0.trim().trim_matches('"');
    Some(s.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
}

/// Esta copia do programa, e nao outra em outra pasta?
fn eu(caminho: &str) -> bool {
    std::env::current_exe().is_ok_and(|e| e.to_string_lossy().eq_ignore_ascii_case(caminho))
}
fn sumiu(caminho: &str) -> bool {
    !std::path::Path::new(caminho).exists()
}

/// Vale so para esta copia: com outra copia cadastrada, aqui aparece desligado.
pub fn ligado() -> bool {
    da_tarefa().is_some_and(|c| eu(&c)) || janela::no_run().is_some_and(|c| eu(&c))
}

/// Nunca os dois juntos. Se a tarefa nao puder ser criada, fica o jeito antigo.
pub fn ligar(sim: bool) {
    if sim {
        match criar() {
            Ok(()) => janela::por_no_run(false),
            Err(e) => {
                crate::registrar(&format!("tarefa de início: {e}"));
                janela::por_no_run(true);
            }
        }
    } else {
        // O cadastro de outra copia nao e desta aqui para apagar.
        if da_tarefa().is_none_or(|c| eu(&c)) && let Ok(p) = pasta() {
            unsafe {
                let _ = p.DeleteTask(&BSTR::from(TAREFA), 0);
            }
        }
        if janela::no_run().is_some_and(|c| eu(&c)) {
            janela::por_no_run(false);
        }
    }
}

/// Assume o cadastro so quando ele esta no jeito antigo ou aponta para um programa que nao existe mais.
/// Abrir uma segunda copia nunca rouba o lugar da primeira.
pub fn atualizar() {
    janela::trocar_nome_antigo();
    if da_tarefa().is_some_and(|c| sumiu(&c)) || janela::no_run().is_some_and(|c| eu(&c) || sumiu(&c)) {
        ligar(true);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn receita_escapa_caminho() {
        let r = receita("PC\\Zé & Cia", "C:\\a & b\\PearGlass.exe");
        assert!(r.contains("<Command>C:\\a &amp; b\\PearGlass.exe</Command>"));
        assert!(r.contains("PC\\Zé &amp; Cia"));
        assert!(!r.contains(" & "));
        assert_eq!(comando(&r).as_deref(), Some("C:\\a & b\\PearGlass.exe"));
        assert_eq!(comando("<Task/>"), None);
    }
    #[test]
    fn reconhece_a_propria_copia() {
        let exe = std::env::current_exe().unwrap().to_string_lossy().to_uppercase();
        assert!(eu(&exe) && !sumiu(&exe));
        assert!(!eu("C:\\outra\\PearGlass.exe") && sumiu("C:\\outra pasta que nao existe\\PearGlass.exe"));
    }
}
