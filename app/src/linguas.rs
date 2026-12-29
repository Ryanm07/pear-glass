//! Os textos nas outras linguas. O portugues e o ingles moram onde o texto e usado (`fala`), e o ingles e a chave daqui.
use std::sync::atomic::{AtomicU8, Ordering};
use windows::{Win32::Globalization::GetUserDefaultUILanguage, core::{PCWSTR, w}};

/// Na ordem em que ficam guardadas no `config.txt`: 0 e automatico, e a primeira daqui e a 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lingua { En, Pt, Es, Fr, De, Ru, Ja, Zh }
use Lingua::*;
/// Cada uma escrita nela mesma, para quem procura a sua.
pub const LINGUAS: [(Lingua, &str, &str); 8] = [
    (En, "en", "English"), (Pt, "pt", "Português"), (Es, "es", "Español"), (Fr, "fr", "Français"),
    (De, "de", "Deutsch"), (Ru, "ru", "Русский"), (Ja, "ja", "日本語"), (Zh, "zh", "简体中文"),
];

/// 0 = segue o Windows. 255 = ainda nao leu o ajuste.
static ESCOLHIDA: AtomicU8 = AtomicU8::new(255);

pub fn usar(n: u8) {
    ESCOLHIDA.store(n, Ordering::Relaxed);
}
/// A lingua do Windows. Os 10 bits de baixo dizem a lingua, e o resto o pais.
fn do_windows(id: u16) -> Lingua {
    match id & 0x3FF {
        0x16 => Pt,
        0x0A => Es,
        0x0C => Fr,
        0x07 => De,
        0x19 => Ru,
        0x11 => Ja,
        // So o simplificado: China e Singapura.
        0x04 if matches!(id, 0x0804 | 0x1004) => Zh,
        _ => En,
    }
}
pub fn atual() -> Lingua {
    if let Some(l) = crate::opcoes::valor("--idioma").and_then(|v| LINGUAS.iter().find(|l| v.starts_with(l.1))) {
        return l.0;
    }
    let mut n = ESCOLHIDA.load(Ordering::Relaxed);
    if n == 255 {
        n = crate::ajustes::Ajustes::ler().lingua;
        usar(n);
    }
    (n as usize).checked_sub(1).and_then(|i| LINGUAS.get(i)).map_or_else(|| do_windows(unsafe { GetUserDefaultUILanguage() }), |l| l.0)
}
/// A letra para este texto. Sozinho, o Windows mistura letras de paises diferentes na mesma frase em chines e japones.
pub fn fonte(texto: &str, normal: PCWSTR) -> PCWSTR {
    let asiatico = |c: char| matches!(c, '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{FF00}'..='\u{FFEF}');
    if !texto.contains(asiatico) {
        return normal;
    }
    match atual() {
        Zh => w!("Microsoft YaHei UI"),
        Ja => w!("Yu Gothic UI"),
        _ => normal,
    }
}
/// O texto na lingua escolhida. Sem traducao fica o ingles.
pub fn fala(pt: &'static str, en: &'static str) -> &'static str {
    em(atual(), pt, en)
}
fn em(l: Lingua, pt: &'static str, en: &'static str) -> &'static str {
    match l {
        En => en,
        Pt => pt,
        l => FRASES.iter().find(|f| f.0 == en).map_or(en, |f| f.1[l as usize - Es as usize]),
    }
}

/// Ingles, e entao espanhol, frances, alemao, russo, japones e chines simplificado.
#[rustfmt::skip]
const FRASES: &[(&str, [&str; 6])] = &[
    // Dock.
    ("Wired internet", ["Internet por cable", "Internet par câble", "Kabelverbindung", "Проводной интернет", "有線インターネット", "有线网络"]),
    ("No internet", ["Sin internet", "Pas d’Internet", "Kein Internet", "Нет интернета", "インターネットなし", "无网络"]),
    ("muted", ["sin sonido", "son coupé", "stumm", "без звука", "ミュート", "已静音"]),
    ("volume", ["volumen", "volume", "Lautstärke", "громкость", "音量", "音量"]),
    ("Start", ["Inicio", "Démarrer", "Start", "Пуск", "スタート", "开始"]),
    ("Search", ["Buscar", "Rechercher", "Suchen", "Поиск", "検索", "搜索"]),
    ("Remove search", ["Quitar la búsqueda", "Masquer la recherche", "Suche ausblenden", "Скрыть поиск", "検索を非表示", "隐藏搜索"]),
    ("Show search", ["Mostrar la búsqueda", "Afficher la recherche", "Suche anzeigen", "Показать поиск", "検索を表示", "显示搜索"]),
    ("Pear Glass settings", ["Ajustes de Pear Glass", "Paramètres de Pear Glass", "Pear Glass-Einstellungen", "Настройки Pear Glass", "Pear Glass の設定", "Pear Glass 设置"]),
    ("Remove keyboard language", ["Quitar el idioma del teclado", "Masquer la langue du clavier", "Tastatursprache ausblenden", "Скрыть язык клавиатуры", "キーボードの言語を非表示", "隐藏键盘语言"]),
    ("Show keyboard language", ["Mostrar el idioma del teclado", "Afficher la langue du clavier", "Tastatursprache anzeigen", "Показать язык клавиатуры", "キーボードの言語を表示", "显示键盘语言"]),
    ("Go back to the Windows taskbar", ["Volver a la barra de Windows", "Revenir à la barre de Windows", "Zurück zur Windows-Taskleiste", "Вернуть панель задач Windows", "Windows のタスクバーに戻す", "恢复 Windows 任务栏"]),
    ("Windows menu", ["Menú de Windows", "Menu Windows", "Windows-Menü", "Меню Windows", "Windows メニュー", "Windows 菜单"]),
    ("Hidden icons", ["Iconos ocultos", "Icônes masquées", "Ausgeblendete Symbole", "Скрытые значки", "隠れているアイコン", "隐藏的图标"]),
    ("Undo and quit", ["Deshacer y salir", "Annuler et quitter", "Rückgängig & beenden", "Отменить и выйти", "元に戻して終了", "还原并退出"]),
    ("Remove from dock", ["Quitar del dock", "Retirer du dock", "Aus dem Dock entfernen", "Убрать из дока", "Dock から削除", "从程序坞移除"]),
    ("Keep in dock", ["Mantener en el dock", "Garder dans le dock", "Im Dock behalten", "Оставить в доке", "Dock に追加", "在程序坞中保留"]),
    ("Open", ["Abrir", "Ouvrir", "Öffnen", "Открыть", "開く", "打开"]),
    ("New window", ["Nueva ventana", "Nouvelle fenêtre", "Neues Fenster", "Новое окно", "新しいウィンドウ", "新建窗口"]),
    ("Close all windows", ["Cerrar todas las ventanas", "Fermer toutes les fenêtres", "Alle Fenster schließen", "Закрыть все окна", "すべてのウィンドウを閉じる", "关闭所有窗口"]),
    ("Close", ["Cerrar", "Fermer", "Schließen", "Закрыть", "閉じる", "关闭"]),
    // Menu perto do relogio e avisos.
    ("Settings", ["Ajustes", "Paramètres", "Einstellungen", "Настройки", "設定", "设置"]),
    ("Open log folder", ["Abrir la carpeta del registro", "Ouvrir le dossier du journal", "Protokollordner öffnen", "Открыть папку журнала", "ログフォルダーを開く", "打开日志文件夹"]),
    ("taskbar not found", ["no se encontró la barra de tareas", "barre des tâches introuvable", "Taskleiste nicht gefunden", "панель задач не найдена", "タスクバーが見つかりません", "找不到任务栏"]),
    ("The glass could not be applied.", ["No se pudo aplicar el cristal.", "Impossible d’appliquer l’effet verre.", "Der Glaseffekt konnte nicht angewendet werden.", "Не удалось применить эффект стекла.", "ガラス効果を適用できませんでした。", "无法应用玻璃效果。"]),
    ("Pear Glass needs Windows 11 version 22H2 or newer.", ["Pear Glass necesita Windows 11 versión 22H2 o posterior.", "Pear Glass nécessite Windows 11 version 22H2 ou ultérieure.", "Pear Glass benötigt Windows 11 Version 22H2 oder neuer.", "Для Pear Glass нужна Windows 11 версии 22H2 или новее.", "Pear Glass には Windows 11 バージョン 22H2 以降が必要です。", "Pear Glass 需要 Windows 11 22H2 或更高版本。"]),
    ("Windows Explorer restarted several times in a row, so Pear Glass stopped and restored the original taskbar.\n\nOpen the program again to retry.", [
        "El Explorador de Windows se reinició varias veces seguidas, así que Pear Glass se detuvo y restauró la barra original.\n\nAbre el programa de nuevo para reintentarlo.",
        "L’Explorateur Windows a redémarré plusieurs fois de suite. Pear Glass s’est donc arrêté et a rétabli la barre des tâches d’origine.\n\nRouvrez le programme pour réessayer.",
        "Der Windows-Explorer wurde mehrmals hintereinander neu gestartet. Pear Glass wurde daher beendet und die ursprüngliche Taskleiste wiederhergestellt.\n\nÖffnen Sie das Programm erneut, um es noch einmal zu versuchen.",
        "Проводник Windows несколько раз подряд перезапустился, поэтому Pear Glass остановился и вернул исходную панель задач.\n\nЧтобы повторить попытку, откройте программу снова.",
        "Windows エクスプローラーが続けて何度も再起動したため、Pear Glass を停止し、元のタスクバーに戻しました。\n\nもう一度試すには、プログラムを開き直してください。",
        "Windows 资源管理器连续多次重启，因此 Pear Glass 已停止并恢复原来的任务栏。\n\n如需重试，请重新打开程序。"]),
    ("Pear Glass did not close.", ["Pear Glass no se cerró.", "Pear Glass ne s’est pas fermé.", "Pear Glass wurde nicht beendet.", "Pear Glass не закрылся.", "Pear Glass が終了しませんでした。", "Pear Glass 未能关闭。"]),
    ("Done: Windows is back to normal and Pear Glass no longer starts by itself.\n\nYou can now delete PearGlass.exe.", [
        "Listo: Windows volvió a la normalidad y Pear Glass ya no se abre solo.\n\nAhora puedes borrar PearGlass.exe.",
        "Terminé : Windows est revenu à la normale et Pear Glass ne se lance plus tout seul.\n\nVous pouvez maintenant supprimer PearGlass.exe.",
        "Fertig: Windows ist wieder im Originalzustand und Pear Glass startet nicht mehr von selbst.\n\nSie können PearGlass.exe jetzt löschen.",
        "Готово: Windows вернулась в обычное состояние, и Pear Glass больше не запускается сам.\n\nТеперь можно удалить PearGlass.exe.",
        "完了しました。Windows は元の状態に戻り、Pear Glass が自動で起動することはありません。\n\nPearGlass.exe を削除できます。",
        "完成：Windows 已恢复原状，Pear Glass 不会再自动启动。\n\n现在可以删除 PearGlass.exe。"]),
    ("\n\nWindows still holds one file until you sign out. After that, delete the folder:", [
        "\n\nWindows aún retiene un archivo hasta que cierres sesión. Después, borra la carpeta:",
        "\n\nWindows garde encore un fichier jusqu’à la fermeture de la session. Ensuite, supprimez le dossier :",
        "\n\nWindows hält noch eine Datei fest, bis Sie sich abmelden. Löschen Sie danach den Ordner:",
        "\n\nWindows удерживает один файл до выхода из учётной записи. После этого удалите папку:",
        "\n\nサインアウトするまで、Windows がファイルを 1 つ使用しています。その後、次のフォルダーを削除してください:",
        "\n\n在您注销之前，Windows 仍会占用一个文件。之后请删除此文件夹："]),
    // Janela de ajustes.
    ("Language", ["Idioma", "Langue", "Sprache", "Язык", "言語", "语言"]),
    ("Automatic", ["Automático", "Automatique", "Automatisch", "Автоматически", "自動", "自动"]),
    ("No color", ["Sin color", "Sans couleur", "Keine Farbe", "Без цвета", "色なし", "无颜色"]),
    ("Glass color", ["Color del cristal", "Couleur du verre", "Glasfarbe", "Цвет стекла", "ガラスの色", "玻璃颜色"]),
    ("Glass taskbar, volume, Start, panels and folders", ["Barra, volumen, Inicio, paneles y carpetas", "Barre, volume, Démarrer, panneaux et dossiers", "Leiste, Lautstärke, Start, Panels und Ordner", "Панель задач, громкость, Пуск и папки", "タスクバー、音量、スタート、フォルダーなど", "任务栏、音量、开始菜单、面板和文件夹"]),
    ("Frosted", ["Esmerilado", "Dépoli", "Matt", "Матовое", "すりガラス", "磨砂"]),
    ("Clear", ["Cristalino", "Cristal", "Klar", "Прозрачное", "クリア", "通透"]),
    ("Islands on the other monitor", ["Islas en el otro monitor", "Îlots sur l’autre écran", "Inseln auf dem anderen Monitor", "Островки на другом мониторе", "別モニターをアイランド表示", "另一显示器分段显示"]),
    ("Taskbar islands", ["Barra en islas", "Barre en îlots", "Leiste als Inseln", "Панель островками", "タスクバーをアイランド表示", "任务栏分段显示"]),
    ("Windows behind the glass", ["Ventanas tras el cristal", "Fenêtres derrière le verre", "Fenster hinter dem Glas", "Окна за стеклом", "ガラス越しにウィンドウを表示", "玻璃后显示窗口"]),
    ("Glass on system panels", ["Cristal en los paneles", "Verre sur les panneaux", "Glas für Systempanels", "Стекло на панелях", "パネルをガラスに", "系统面板玻璃效果"]),
    ("Live wallpaper", ["Fondo de pantalla animado", "Fond d’écran animé", "Live-Hintergrund", "Живые обои", "ライブ壁紙", "动态壁纸"]),
    ("Music on the taskbar", ["Música en la barra", "Musique dans la barre", "Musik in der Taskleiste", "Музыка на панели задач", "タスクバーに音楽を表示", "任务栏显示音乐"]),
    ("Start with Windows", ["Iniciar con Windows", "Lancer avec Windows", "Mit Windows starten", "Запускать с Windows", "Windows と同時に起動", "开机自动启动"]),
    ("Glass on folders", ["Cristal en las carpetas", "Verre sur les dossiers", "Glas für Ordner", "Стекло в папках", "フォルダーをガラスに", "文件夹玻璃效果"]),
    ("Glass on folders (dark theme only)", ["Cristal en carpetas (solo tema oscuro)", "Verre sur les dossiers (thème sombre)", "Glas für Ordner (nur dunkles Design)", "Стекло в папках (тёмная тема)", "フォルダーをガラスに (ダークのみ)", "文件夹玻璃效果（仅深色主题）"]),
    ("Glass on Settings", ["Cristal en Configuración", "Verre sur Paramètres", "Glas für Einstellungen", "Стекло в Параметрах", "設定アプリをガラスに", "“设置”玻璃效果"]),
    ("Light follows the mouse", ["Luz que sigue el ratón", "La lumière suit la souris", "Licht folgt der Maus", "Свет за курсором", "マウスを追う光", "光效跟随鼠标"]),
    ("Frost", ["Mate", "Dépoli", "Matt", "Матовость", "すり", "磨砂"]),
    ("Genie effect", ["Efecto genio", "Effet génie", "Trichtereffekt", "Эффект джинна", "ジニーエフェクト", "神奇效果"]),
    ("Search on the dock", ["Búsqueda en el dock", "Recherche dans le dock", "Suche im Dock", "Поиск в доке", "Dock に検索を表示", "程序坞显示搜索"]),
    ("Keyboard language", ["Idioma del teclado", "Langue du clavier", "Tastatursprache", "Язык клавиатуры", "キーボードの言語", "键盘语言"]),
    ("Shrink for full windows", ["Encoger al maximizar", "Réduire si maximisé", "Bei Maximierung verkleinern", "Сжимать под окном", "最大化時に縮小", "窗口最大化时缩小"]),
    ("Size", ["Tamaño", "Taille", "Größe", "Размер", "サイズ", "大小"]),
    ("Position", ["Posición", "Position", "Position", "Положение", "位置", "位置"]),
    ("Reset to default", ["Restablecer", "Réinitialiser", "Zurücksetzen", "Сбросить", "既定に戻す", "恢复默认"]),
    ("Monitor", ["Monitor", "Écran", "Monitor", "Экран", "画面", "显示器"]),
    ("Main", ["Principal", "Principal", "Haupt", "Главный", "メイン", "主屏"]),
    ("Other", ["Otro", "Autre", "Anderer", "Другой", "サブ", "副屏"]),
    ("Both", ["Ambos", "Les deux", "Beide", "Оба", "両方", "两者"]),
    ("Transparency", ["Transparencia", "Transparence", "Transparenz", "Прозрачность", "透明度", "透明度"]),
    ("Edge curve", ["Curva del borde", "Courbure du bord", "Kantenwölbung", "Изгиб края", "縁の曲がり", "边缘弯曲"]),
    ("Depth", ["Profundidad", "Profondeur", "Tiefe", "Глубина", "奥行き", "深度"]),
    ("Vivid colors", ["Colores vivos", "Couleurs vives", "Kräftige Farben", "Яркость цветов", "色の鮮やかさ", "色彩鲜艳度"]),
    ("Shine", ["Brillo", "Éclat", "Glanz", "Блеск", "光沢", "光泽"]),
    ("Intensity", ["Intensidad", "Intensité", "Intensität", "Насыщенность", "強さ", "强度"]),
    ("Start menu transparency", ["Transparencia del menú Inicio", "Transparence du menu Démarrer", "Transparenz des Startmenüs", "Прозрачность меню «Пуск»", "スタートメニューの透明度", "开始菜单透明度"]),
];

#[cfg(test)]
mod testes {
    use super::*;

    /// Toda frase do programa esta na tabela, e a tabela nao guarda frase que ninguem usa.
    #[test]
    fn nenhuma_frase_ficou_sem_traducao() {
        let fontes = [include_str!("main.rs"), include_str!("painel.rs"), include_str!("remover.rs"), include_str!("dock/mod.rs"), include_str!("dock/estado.rs"), include_str!("dock/fixos.rs")];
        // O proximo texto entre aspas, e o resto depois dele.
        fn aspas(s: &str) -> Option<(String, &str)> {
            let s = s.trim_start().strip_prefix('"')?;
            let fim = s.char_indices().find(|&(i, c)| c == '"' && !s[..i].ends_with('\\'))?.0;
            Some((s[..fim].replace("\\n", "\n"), &s[fim + 1..]))
        }
        let mut usadas = Vec::new();
        for f in fontes {
            for p in f.split("fala(").skip(1) {
                let Some((_, resto)) = aspas(p) else { continue };
                usadas.push(aspas(resto.trim_start().strip_prefix(',').unwrap()).unwrap().0);
            }
        }
        assert!(usadas.len() > 60);
        for u in &usadas {
            assert!(FRASES.iter().any(|f| f.0 == u), "sem traducao: {u}");
        }
        for (n, f) in FRASES.iter().enumerate() {
            assert!(usadas.iter().any(|u| u == f.0), "ninguem usa: {}", f.0);
            assert!(!FRASES[..n].iter().any(|x| x.0 == f.0), "repetida: {}", f.0);
            assert!(f.1.iter().all(|t| !t.is_empty() && t.starts_with("\n\n") == f.0.starts_with("\n\n")), "{}", f.0);
        }
    }
    #[test]
    fn cada_windows_na_sua_lingua() {
        for (id, l) in [(0x0416, Pt), (0x0816, Pt), (0x0409, En), (0x0C0A, Es), (0x080A, Es), (0x040C, Fr), (0x0407, De), (0x0419, Ru), (0x0411, Ja), (0x0804, Zh), (0x0404, En), (0x0410, En)] {
            assert_eq!(do_windows(id), l, "{id:x}");
        }
        for (n, l) in LINGUAS.iter().enumerate() {
            assert_eq!(l.0 as usize, n);
        }
        assert_eq!((em(De, "Fechar", "Close"), em(Zh, "Fechar", "Close"), em(Pt, "Fechar", "Close"), em(Ru, "x", "sem")), ("Schließen", "关闭", "Fechar", "sem"));
    }
}
