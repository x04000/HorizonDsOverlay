//! Textos del instalador en los mismos 10 idiomas que Horizon. La clave es el texto en inglés,
//! que es también el idioma por defecto; `{}` se rellena en orden.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Es,
    Pt,
    Fr,
    De,
    It,
    Ja,
    Zh,
    Ko,
    Ru,
}

impl Lang {
    pub const ALL: [Lang; 10] = [Lang::En, Lang::Es, Lang::Pt, Lang::Fr, Lang::De, Lang::It, Lang::Ja, Lang::Zh, Lang::Ko, Lang::Ru];

    /// Código que usa Horizon en su configuración.
    pub fn code(self) -> &'static str {
        ["en", "es", "pt", "fr", "de", "it", "ja", "zh", "ko", "ru"][self as usize]
    }

    pub fn native(self) -> &'static str {
        ["English", "Español", "Português", "Français", "Deutsch", "Italiano", "日本語", "简体中文", "한국어", "Русский"][self as usize]
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.code() == code)
    }

    /// El texto en este idioma (en inglés si falta).
    pub fn t(self, en: &'static str) -> &'static str {
        if self == Lang::En {
            return en;
        }
        TEXTS.iter().find(|(k, _)| *k == en).map(|(_, v)| v[self as usize - 1]).unwrap_or(en)
    }

    /// `t` con los huecos `{}` rellenos en orden.
    pub fn f(self, en: &'static str, args: &[&str]) -> String {
        let mut out = self.t(en).to_string();
        for a in args {
            out = out.replacen("{}", a, 1);
        }
        out
    }
}

/// Inglés → [es, pt, fr, de, it, ja, zh, ko, ru].
const TEXTS: &[(&str, [&str; 9])] = &[
    ("Setup", ["Instalador", "Instalador", "Installation", "Setup", "Installazione", "セットアップ", "安装程序", "설치", "Установка"]),
    ("Uninstall", ["Desinstalar", "Desinstalar", "Désinstaller", "Deinstallieren", "Disinstalla", "アンインストール", "卸载", "제거", "Удалить"]),
    ("Updating", ["Actualizando", "Atualizando", "Mise à jour", "Aktualisierung", "Aggiornamento", "更新中", "正在更新", "업데이트 중", "Обновление"]),
    ("Close", ["Cerrar", "Fechar", "Fermer", "Schließen", "Chiudi", "閉じる", "关闭", "닫기", "Закрыть"]),
    ("Language", ["Idioma", "Idioma", "Langue", "Sprache", "Lingua", "言語", "语言", "언어", "Язык"]),
    ("Version {} · developed by {}", ["Versión {} · desarrollado por {}", "Versão {} · desenvolvido por {}", "Version {} · développé par {}", "Version {} · entwickelt von {}", "Versione {} · sviluppato da {}", "バージョン {} · 開発: {}", "版本 {} · 开发者:{}", "버전 {} · 개발: {}", "Версия {} · разработчик: {}"]),
    ("Adds features to Discord without touching the client.", [
        "Añade funciones a Discord sin tocar el cliente.",
        "Adiciona funções ao Discord sem mexer no cliente.",
        "Ajoute des fonctions à Discord sans toucher au client.",
        "Erweitert Discord um Funktionen, ohne den Client anzufassen.",
        "Aggiunge funzioni a Discord senza toccare il client.",
        "クライアントに手を加えずに Discord に機能を追加します。",
        "在不改动客户端的情况下为 Discord 增加功能。",
        "클라이언트를 건드리지 않고 Discord에 기능을 더합니다.",
        "Добавляет функции в Discord, не трогая клиент.",
    ]),
    ("Version {} is installed. Your settings are kept.", [
        "Está instalada la versión {}. Tus ajustes se conservan.",
        "A versão {} está instalada. Suas configurações são mantidas.",
        "La version {} est installée. Vos réglages sont conservés.",
        "Version {} ist installiert. Deine Einstellungen bleiben erhalten.",
        "È installata la versione {}. Le tue impostazioni restano.",
        "バージョン {} がインストールされています。設定はそのまま残ります。",
        "已安装版本 {}。你的设置会保留。",
        "버전 {}이(가) 설치되어 있습니다. 설정은 그대로 유지됩니다.",
        "Установлена версия {}. Ваши настройки сохранятся.",
    ]),
    ("Install folder", ["Carpeta de instalación", "Pasta de instalação", "Dossier d'installation", "Installationsordner", "Cartella di installazione", "インストール先", "安装文件夹", "설치 폴더", "Папка установки"]),
    ("Browse…", ["Cambiar…", "Procurar…", "Parcourir…", "Durchsuchen…", "Sfoglia…", "参照…", "浏览…", "찾아보기…", "Обзор…"]),
    ("Create a desktop shortcut", ["Crear un acceso directo en el escritorio", "Criar um atalho na área de trabalho", "Créer un raccourci sur le bureau", "Verknüpfung auf dem Desktop erstellen", "Crea un collegamento sul desktop", "デスクトップにショートカットを作成", "创建桌面快捷方式", "바탕 화면에 바로 가기 만들기", "Создать ярлык на рабочем столе"]),
    ("The Start menu shortcut is always created.", [
        "El acceso del menú Inicio se crea siempre.",
        "O atalho do menu Iniciar é sempre criado.",
        "Le raccourci du menu Démarrer est toujours créé.",
        "Die Verknüpfung im Startmenü wird immer erstellt.",
        "Il collegamento nel menu Start viene sempre creato.",
        "スタートメニューのショートカットは常に作成されます。",
        "开始菜单快捷方式始终会创建。",
        "시작 메뉴 바로 가기는 항상 만들어집니다.",
        "Ярлык в меню «Пуск» создаётся всегда.",
    ]),
    ("Install", ["Instalar", "Instalar", "Installer", "Installieren", "Installa", "インストール", "安装", "설치", "Установить"]),
    ("Update", ["Actualizar", "Atualizar", "Mettre à jour", "Aktualisieren", "Aggiorna", "更新", "更新", "업데이트", "Обновить"]),
    ("Reinstall", ["Reinstalar", "Reinstalar", "Réinstaller", "Neu installieren", "Reinstalla", "再インストール", "重新安装", "다시 설치", "Переустановить"]),
    ("Cancel", ["Cancelar", "Cancelar", "Annuler", "Abbrechen", "Annulla", "キャンセル", "取消", "취소", "Отмена"]),
    ("Type a full path, like C:\\Programs", ["Escribe una ruta completa, como C:\\Programas", "Digite um caminho completo, como C:\\Programas", "Saisissez un chemin complet, comme C:\\Programmes", "Gib einen vollständigen Pfad ein, z. B. C:\\Programme", "Scrivi un percorso completo, come C:\\Programmi", "C:\\Programs のような完全なパスを入力してください", "请输入完整路径,例如 C:\\Programs", "C:\\Programs처럼 전체 경로를 입력하세요", "Укажите полный путь, например C:\\Programs"]),
    ("Horizon dsOverlay is installed", ["Horizon dsOverlay está instalado", "Horizon dsOverlay está instalado", "Horizon dsOverlay est installé", "Horizon dsOverlay ist installiert", "Horizon dsOverlay è installato", "Horizon dsOverlay をインストールしました", "Horizon dsOverlay 已安装", "Horizon dsOverlay가 설치되었습니다", "Horizon dsOverlay установлен"]),
    ("You will find it in the Start menu. While Horizon runs, Ctrl+Shift+P opens its panel; it also lives in the tray, next to the clock.", [
        "Lo encuentras en el menú Inicio. Con Horizon en marcha, Ctrl+Shift+P abre su panel; también vive en la bandeja, junto al reloj.",
        "Ele fica no menu Iniciar. Com o Horizon aberto, Ctrl+Shift+P abre o painel; ele também fica na bandeja, ao lado do relógio.",
        "Vous le trouverez dans le menu Démarrer. Quand Horizon tourne, Ctrl+Shift+P ouvre son panneau ; il est aussi dans la zone de notification, près de l'horloge.",
        "Du findest es im Startmenü. Während Horizon läuft, öffnet Strg+Umschalt+P das Panel; es sitzt auch im Infobereich neben der Uhr.",
        "Lo trovi nel menu Start. Con Horizon avviato, Ctrl+Maiusc+P apre il pannello; si trova anche nell'area di notifica, vicino all'orologio.",
        "スタートメニューにあります。Horizon の実行中は Ctrl+Shift+P でパネルが開きます。時計の横のトレイにもあります。",
        "可以在开始菜单中找到它。Horizon 运行时,按 Ctrl+Shift+P 打开面板;它也在时钟旁边的托盘里。",
        "시작 메뉴에서 찾을 수 있습니다. Horizon이 실행 중이면 Ctrl+Shift+P로 패널이 열리며, 시계 옆 트레이에도 있습니다.",
        "Он есть в меню «Пуск». Пока Horizon работает, Ctrl+Shift+P открывает панель; он также живёт в трее рядом с часами.",
    ]),
    ("Open Horizon when closing the installer", ["Abrir Horizon al cerrar el instalador", "Abrir o Horizon ao fechar o instalador", "Ouvrir Horizon à la fermeture de l'installation", "Horizon beim Schließen des Setups öffnen", "Apri Horizon alla chiusura dell'installazione", "セットアップを閉じたら Horizon を開く", "关闭安装程序时打开 Horizon", "설치를 닫을 때 Horizon 열기", "Открыть Horizon после закрытия установщика"]),
    ("Finish", ["Terminar", "Concluir", "Terminer", "Fertig", "Fine", "完了", "完成", "완료", "Готово"]),
    ("It could not finish", ["No se pudo terminar", "Não foi possível concluir", "Impossible de terminer", "Es konnte nicht abgeschlossen werden", "Non è stato possibile completare", "完了できませんでした", "未能完成", "완료하지 못했습니다", "Не удалось завершить"]),
    ("Try again", ["Reintentar", "Tentar de novo", "Réessayer", "Erneut versuchen", "Riprova", "再試行", "重试", "다시 시도", "Повторить"]),
    ("This removes the program, its shortcuts, its «Installed apps» entry and the start with Windows. Discord is not touched.", [
        "Se borran el programa, sus accesos directos, su entrada en «Aplicaciones instaladas» y el inicio con Windows. Discord no se toca.",
        "Remove o programa, seus atalhos, sua entrada em «Aplicativos instalados» e o início com o Windows. O Discord não é alterado.",
        "Supprime le programme, ses raccourcis, son entrée dans « Applications installées » et le démarrage avec Windows. Discord n'est pas touché.",
        "Entfernt das Programm, seine Verknüpfungen, den Eintrag unter „Installierte Apps“ und den Start mit Windows. Discord bleibt unberührt.",
        "Rimuove il programma, i collegamenti, la voce in «App installate» e l'avvio con Windows. Discord non viene toccato.",
        "プログラム、ショートカット、「インストールされているアプリ」の項目、Windows の自動起動を削除します。Discord には触れません。",
        "将删除程序、快捷方式、「已安装的应用」中的条目以及随 Windows 启动。不会改动 Discord。",
        "프로그램, 바로 가기, «설치된 앱» 항목, Windows 시작 시 실행을 제거합니다. Discord는 건드리지 않습니다.",
        "Удаляются программа, её ярлыки, запись в «Установленных приложениях» и автозапуск с Windows. Discord не затрагивается.",
    ]),
    ("Folder: {}", ["Carpeta: {}", "Pasta: {}", "Dossier : {}", "Ordner: {}", "Cartella: {}", "フォルダー: {}", "文件夹:{}", "폴더: {}", "Папка: {}"]),
    ("Also delete my settings, the message log and the history", [
        "Borrar también mis ajustes, el registro de mensajes y el historial",
        "Apagar também minhas configurações, o registro de mensagens e o histórico",
        "Supprimer aussi mes réglages, le journal des messages et l'historique",
        "Auch meine Einstellungen, das Nachrichtenprotokoll und den Verlauf löschen",
        "Elimina anche le mie impostazioni, il registro dei messaggi e la cronologia",
        "設定、メッセージ記録、履歴も削除する",
        "同时删除我的设置、消息记录和历史",
        "설정, 메시지 기록, 기록도 삭제",
        "Удалить также мои настройки, журнал сообщений и историю",
    ]),
    ("Horizon dsOverlay has been uninstalled", ["Horizon dsOverlay se ha desinstalado", "Horizon dsOverlay foi desinstalado", "Horizon dsOverlay a été désinstallé", "Horizon dsOverlay wurde deinstalliert", "Horizon dsOverlay è stato disinstallato", "Horizon dsOverlay をアンインストールしました", "Horizon dsOverlay 已卸载", "Horizon dsOverlay가 제거되었습니다", "Horizon dsOverlay удалён"]),
    ("Your settings were deleted too.", ["También se han borrado tus ajustes.", "Suas configurações também foram apagadas.", "Vos réglages ont aussi été supprimés.", "Deine Einstellungen wurden ebenfalls gelöscht.", "Anche le tue impostazioni sono state eliminate.", "設定も削除しました。", "你的设置也已删除。", "설정도 삭제되었습니다.", "Ваши настройки тоже удалены."]),
    ("Your settings stay in their folder in case you install it again.", [
        "Tus ajustes siguen en su carpeta por si vuelves a instalarlo.",
        "Suas configurações continuam na pasta caso você instale de novo.",
        "Vos réglages restent dans leur dossier si vous le réinstallez.",
        "Deine Einstellungen bleiben im Ordner, falls du es wieder installierst.",
        "Le tue impostazioni restano nella loro cartella se lo reinstalli.",
        "再インストールに備えて、設定はフォルダーに残っています。",
        "你的设置仍保留在文件夹中,以便重新安装。",
        "다시 설치할 때를 위해 설정은 폴더에 남아 있습니다.",
        "Настройки остаются в папке на случай повторной установки.",
    ]),
    ("Horizon is free. If it helps you, you can support it:", [
        "Horizon es gratis. Si te sirve, puedes apoyarlo:",
        "O Horizon é gratuito. Se for útil, você pode apoiá-lo:",
        "Horizon est gratuit. S'il vous aide, vous pouvez le soutenir :",
        "Horizon ist kostenlos. Wenn es dir hilft, kannst du es unterstützen:",
        "Horizon è gratuito. Se ti è utile, puoi sostenerlo:",
        "Horizon は無料です。役に立ったら支援できます:",
        "Horizon 是免费的。如果对你有帮助,可以支持它:",
        "Horizon은 무료입니다. 도움이 되었다면 후원할 수 있습니다:",
        "Horizon бесплатен. Если он вам полезен, можно поддержать:",
    ]),
    ("Support on Ko-fi", ["Apoyar en Ko-fi", "Apoiar no Ko-fi", "Soutenir sur Ko-fi", "Auf Ko-fi unterstützen", "Sostieni su Ko-fi", "Ko-fi で支援", "在 Ko-fi 上支持", "Ko-fi에서 후원", "Поддержать на Ko-fi"]),
    ("The folder must be a full path.", ["La carpeta tiene que ser una ruta completa.", "A pasta precisa ser um caminho completo.", "Le dossier doit être un chemin complet.", "Der Ordner muss ein vollständiger Pfad sein.", "La cartella deve essere un percorso completo.", "フォルダーは完全なパスで指定してください。", "文件夹必须是完整路径。", "폴더는 전체 경로여야 합니다.", "Папка должна быть полным путём."]),
    ("Could not write {}: {}", ["No se pudo escribir {}: {}", "Não foi possível gravar {}: {}", "Impossible d'écrire {} : {}", "{} konnte nicht geschrieben werden: {}", "Impossibile scrivere {}: {}", "{} を書き込めませんでした: {}", "无法写入 {}:{}", "{}을(를) 쓸 수 없습니다: {}", "Не удалось записать {}: {}"]),
    ("Could not delete {}: {}", ["No se pudo borrar {}: {}", "Não foi possível apagar {}: {}", "Impossible de supprimer {} : {}", "{} konnte nicht gelöscht werden: {}", "Impossibile eliminare {}: {}", "{} を削除できませんでした: {}", "无法删除 {}:{}", "{}을(를) 삭제할 수 없습니다: {}", "Не удалось удалить {}: {}"]),
    ("Could not create the shortcut: {}", ["No se pudo crear el acceso directo: {}", "Não foi possível criar o atalho: {}", "Impossible de créer le raccourci : {}", "Die Verknüpfung konnte nicht erstellt werden: {}", "Impossibile creare il collegamento: {}", "ショートカットを作成できませんでした: {}", "无法创建快捷方式:{}", "바로 가기를 만들 수 없습니다: {}", "Не удалось создать ярлык: {}"]),
    ("Could not register it in Windows: {}", ["No se pudo registrar en Windows: {}", "Não foi possível registrar no Windows: {}", "Impossible de l'enregistrer dans Windows : {}", "Registrierung in Windows fehlgeschlagen: {}", "Impossibile registrarlo in Windows: {}", "Windows に登録できませんでした: {}", "无法在 Windows 中注册:{}", "Windows에 등록할 수 없습니다: {}", "Не удалось зарегистрировать в Windows: {}"]),
    ("Preparing the folder…", ["Preparando la carpeta…", "Preparando a pasta…", "Préparation du dossier…", "Ordner wird vorbereitet…", "Preparazione della cartella…", "フォルダーを準備しています…", "正在准备文件夹…", "폴더 준비 중…", "Подготовка папки…"]),
    ("Copying Horizon…", ["Copiando Horizon…", "Copiando o Horizon…", "Copie d'Horizon…", "Horizon wird kopiert…", "Copia di Horizon…", "Horizon をコピーしています…", "正在复制 Horizon…", "Horizon 복사 중…", "Копирование Horizon…"]),
    ("Creating the shortcuts…", ["Creando los accesos directos…", "Criando os atalhos…", "Création des raccourcis…", "Verknüpfungen werden erstellt…", "Creazione dei collegamenti…", "ショートカットを作成しています…", "正在创建快捷方式…", "바로 가기 만드는 중…", "Создание ярлыков…"]),
    ("Registering with Windows…", ["Registrando en Windows…", "Registrando no Windows…", "Enregistrement dans Windows…", "Registrierung in Windows…", "Registrazione in Windows…", "Windows に登録しています…", "正在注册到 Windows…", "Windows에 등록 중…", "Регистрация в Windows…"]),
    ("Done", ["Listo", "Pronto", "Terminé", "Fertig", "Fatto", "完了", "完成", "완료", "Готово"]),
    ("Horizon is running. Close it from the tray (right-click its icon, «Quit») and press Try again.", [
        "Horizon está abierto. Ciérralo desde la bandeja (clic derecho en su icono, «Salir») y pulsa Reintentar.",
        "O Horizon está aberto. Feche-o pela bandeja (clique direito no ícone, «Sair») e clique em Tentar de novo.",
        "Horizon est ouvert. Fermez-le depuis la zone de notification (clic droit sur son icône, « Quitter ») puis cliquez sur Réessayer.",
        "Horizon läuft. Beende es im Infobereich (Rechtsklick auf das Symbol, „Beenden“) und klicke auf Erneut versuchen.",
        "Horizon è aperto. Chiudilo dall'area di notifica (clic destro sull'icona, «Esci») e premi Riprova.",
        "Horizon が起動しています。トレイから閉じて(アイコンを右クリックして「終了」)、再試行を押してください。",
        "Horizon 正在运行。请从托盘关闭它(右键单击图标,选择「退出」),然后点击重试。",
        "Horizon이 실행 중입니다. 트레이에서 닫고(아이콘을 오른쪽 클릭, «나가기») 다시 시도를 누르세요.",
        "Horizon запущен. Закройте его из трея (правый клик по значку, «Выйти») и нажмите «Повторить».",
    ]),
    ("Removing Horizon…", ["Quitando Horizon…", "Removendo o Horizon…", "Suppression d'Horizon…", "Horizon wird entfernt…", "Rimozione di Horizon…", "Horizon を削除しています…", "正在移除 Horizon…", "Horizon 제거 중…", "Удаление Horizon…"]),
    ("Removing the shortcuts…", ["Quitando los accesos directos…", "Removendo os atalhos…", "Suppression des raccourcis…", "Verknüpfungen werden entfernt…", "Rimozione dei collegamenti…", "ショートカットを削除しています…", "正在移除快捷方式…", "바로 가기 제거 중…", "Удаление ярлыков…"]),
    ("Removing the Windows entries…", ["Quitando las entradas de Windows…", "Removendo as entradas do Windows…", "Suppression des entrées Windows…", "Windows-Einträge werden entfernt…", "Rimozione delle voci di Windows…", "Windows の項目を削除しています…", "正在移除 Windows 条目…", "Windows 항목 제거 중…", "Удаление записей Windows…"]),
    ("Deleting your settings…", ["Borrando tus ajustes…", "Apagando suas configurações…", "Suppression de vos réglages…", "Deine Einstellungen werden gelöscht…", "Eliminazione delle impostazioni…", "設定を削除しています…", "正在删除你的设置…", "설정 삭제 중…", "Удаление настроек…"]),
    ("Waiting for Horizon to close…", ["Esperando a que Horizon se cierre…", "Aguardando o Horizon fechar…", "En attente de la fermeture d'Horizon…", "Warten, bis Horizon geschlossen ist…", "In attesa che Horizon si chiuda…", "Horizon が閉じるのを待っています…", "正在等待 Horizon 关闭…", "Horizon이 닫히기를 기다리는 중…", "Ожидание закрытия Horizon…"]),
    ("Horizon dsOverlay is now on version {}", ["Horizon dsOverlay ya está en la versión {}", "Horizon dsOverlay agora está na versão {}", "Horizon dsOverlay est maintenant en version {}", "Horizon dsOverlay ist jetzt auf Version {}", "Horizon dsOverlay ora è alla versione {}", "Horizon dsOverlay はバージョン {} になりました", "Horizon dsOverlay 已更新到版本 {}", "Horizon dsOverlay가 버전 {}(으)로 업데이트되었습니다", "Horizon dsOverlay обновлён до версии {}"]),
    ("Horizon opens again by itself in a moment.", ["Horizon se vuelve a abrir solo en un momento.", "O Horizon abre de novo sozinho em instantes.", "Horizon se rouvre tout seul dans un instant.", "Horizon öffnet sich gleich von selbst wieder.", "Horizon si riapre da solo tra un attimo.", "Horizon はまもなく自動で再び開きます。", "Horizon 将很快自动重新打开。", "Horizon이 잠시 후 자동으로 다시 열립니다.", "Horizon сейчас сам откроется снова."]),
    ("Features for Discord without touching the client", ["Funciones para Discord sin tocar el cliente", "Funções para o Discord sem mexer no cliente", "Fonctions pour Discord sans toucher au client", "Funktionen für Discord, ohne den Client anzufassen", "Funzioni per Discord senza toccare il client", "クライアントに触れない Discord 向け機能", "不改动客户端的 Discord 功能", "클라이언트를 건드리지 않는 Discord 기능", "Функции для Discord без изменения клиента"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada `t("…")`/`f("…"` del código tiene su fila, y cada fila los mismos huecos.
    #[test]
    fn every_text_is_translated() {
        let src = include_str!("main.rs");
        let mut missing = Vec::new();
        for pat in [".t(\"", ".f(\""] {
            for part in src.split(pat).skip(1) {
                let end = [part.find("\")"), part.find("\",")].into_iter().flatten().min().unwrap();
                let key = &part[..end];
                let key = key.replace("\\\\", "\\");
                if !TEXTS.iter().any(|(k, _)| *k == key) {
                    missing.push(key);
                }
            }
        }
        assert!(missing.is_empty(), "faltan: {missing:?}");
        for (k, v) in TEXTS {
            for t in v {
                assert_eq!(k.matches("{}").count(), t.matches("{}").count(), "{k} -> {t}");
            }
        }
    }
}
