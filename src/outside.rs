// =============================================================================
// EH3D-PHOENIX-CNC - src/outside.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The files the window has read or written and somebody else changed since: an editor or a CAM program on the program that is open, an editor on the settings file. What is
//! remembered is a mark of the content, not the date of the file, so a file that was only copied or touched is not taken for a changed one.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

fn mark(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

fn key(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// What each file held the last time the window read or wrote it.
#[derive(Debug, Default)]
pub struct Seen {
    files: HashMap<PathBuf, u64>,
}

impl Seen {
    /// Remembers what the file holds now; a file that cannot be read is forgotten.
    pub fn remember(&mut self, path: &Path) {
        match std::fs::read(path) {
            Ok(bytes) => {
                self.files.insert(key(path), mark(&bytes));
            }
            Err(_) => {
                self.files.remove(&key(path));
            }
        }
    }

    /// Whether the file holds something else than what was remembered. A file that was never remembered, or that is gone, has not changed: there is nothing to write over.
    pub fn changed(&self, path: &Path) -> bool {
        match (self.files.get(&key(path)), std::fs::read(path)) {
            (Some(known), Ok(bytes)) => *known != mark(&bytes),
            _ => false,
        }
    }

    /// Whether a write must be held back: the file changed outside. It is remembered as it is now, so that the same order given again writes it.
    pub fn refuse_once(&mut self, path: &Path) -> bool {
        let changed = self.changed(path);
        if changed {
            self.remember(path);
        }
        changed
    }
}

fn column(code: &str) -> usize {
    match code {
        "es" => 1,
        "it" => 2,
        "de" => 3,
        "fr" => 4,
        "pt" => 5,
        "zh" => 6,
        "ja" => 7,
        _ => 0,
    }
}

/// What the person is told when the program was not saved because its file was changed outside.
pub fn refusal(path: &Path, lang: &str) -> String {
    let text = [
        "changed outside this window since it was read or written. Nothing was saved; save again to write over it",
        "cambiado fuera de esta ventana desde que se leyó o escribió. No se ha guardado nada; guarda otra vez para sobrescribirlo",
        "modificato fuori da questa finestra da quando è stato letto o scritto. Non è stato salvato nulla; salva di nuovo per sovrascriverlo",
        "seit dem Lesen oder Schreiben außerhalb dieses Fensters geändert. Nichts wurde gespeichert; erneut speichern, um es zu überschreiben",
        "modifié hors de cette fenêtre depuis sa lecture ou son écriture. Rien n’a été enregistré ; enregistrez à nouveau pour l’écraser",
        "alterado fora desta janela desde que foi lido ou escrito. Nada foi guardado; guarde outra vez para o substituir",
        "读取或写入后已在本窗口之外被修改。未保存任何内容；再次保存即可覆盖",
        "読み書きした後にこのウィンドウの外で変更されました。何も保存していません。上書きするにはもう一度保存してください",
    ][column(lang)];
    format!("{}: {text}", path.display())
}

/// What the log says when the settings file was changed outside: a copy of what was there is kept, since the window writes its settings over it.
pub fn settings_note(file: &Path, copy: &Path, lang: &str) -> String {
    let text = [
        "The settings file {0} was changed outside; what it held was copied to {1} before the settings were saved",
        "El archivo de ajustes {0} se cambió fuera; lo que tenía se copió en {1} antes de guardar los ajustes",
        "Il file delle impostazioni {0} è stato modificato fuori; il contenuto è stato copiato in {1} prima di salvare le impostazioni",
        "Die Einstellungsdatei {0} wurde außerhalb geändert; ihr Inhalt wurde nach {1} kopiert, bevor die Einstellungen gespeichert wurden",
        "Le fichier de réglages {0} a été modifié ailleurs ; son contenu a été copié vers {1} avant d’enregistrer les réglages",
        "O ficheiro de definições {0} foi alterado por fora; o conteúdo foi copiado para {1} antes de guardar as definições",
        "设置文件 {0} 在外部被修改；保存设置前已将其内容复制到 {1}",
        "設定ファイル {0} が外部で変更されました。設定を保存する前に内容を {1} にコピーしました",
    ][column(lang)];
    text.replace("{0}", &file.display().to_string())
        .replace("{1}", &copy.display().to_string())
}
