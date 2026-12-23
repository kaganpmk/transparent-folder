use std::sync::OnceLock;

use windows::Win32::Globalization::GetUserDefaultUILanguage;

const LANG_TURKISH: u16 = 0x1F;

static IS_TR: OnceLock<bool> = OnceLock::new();

/// Detects the Windows display language once on startup.
/// Returns `true` for Turkish (`tr-*`), `false` (English) for all other languages.
pub fn is_tr() -> bool {
    *IS_TR.get_or_init(|| {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        (lang_id & 0x03FF) == LANG_TURKISH
    })
}

pub fn shell_new_name() -> &'static str {
    if is_tr() { "Cam Klasör" } else { "Transparent Folder" }
}

pub fn context_menu_new() -> &'static str {
    if is_tr() { "Yeni cam klasör" } else { "New Transparent Folder" }
}

pub fn explorer_sidebar_name() -> &'static str {
    if is_tr() { "Cam Klasörler" } else { "Transparent Folders" }
}

pub fn default_folder_prefix() -> &'static str {
    if is_tr() { "Yeni Klasör" } else { "New Folder" }
}

pub fn unnamed() -> &'static str {
    if is_tr() { "İsimsiz" } else { "Unnamed" }
}

pub fn title_placeholder() -> &'static str {
    if is_tr() { "Klasör adı..." } else { "Folder name..." }
}

pub fn empty_hint() -> &'static str {
    if is_tr() { "Dosyaları buraya sürükle" } else { "Drop files here" }
}

pub fn preview_label() -> &'static str {
    if is_tr() { "ÖNİZLEME" } else { "PREVIEW" }
}

pub fn open_in_explorer() -> &'static str {
    if is_tr() { "Explorer'da Aç" } else { "Open in Explorer" }
}

pub fn delete_folder() -> &'static str {
    if is_tr() { "Klasörü Sil" } else { "Delete Folder" }
}

pub fn drag_to_desktop() -> &'static str {
    if is_tr() { "Masaüstüne çıkar" } else { "Move to Desktop" }
}

pub fn drag_to_trash() -> &'static str {
    if is_tr() { "Çöp Kutusuna at" } else { "Move to Recycle Bin" }
}

pub fn installed_title() -> &'static str {
    if is_tr() {
        "Transparent Folder — Kuruldu"
    } else {
        "Transparent Folder — Installed"
    }
}

pub fn installed_body() -> &'static str {
    if is_tr() {
        "Transparent Folder başarıyla kuruldu ve arka planda çalışıyor.\n\n\
• Masaüstünde ilk Cam Klasörün oluşturuldu.\n\
• Yeni klasör eklemek için masaüstüne sağ tık → Yeni → Cam Klasör.\n\
• Windows açılışında otomatik başlar.\n\
• Kaldırmak için bu klasördeki Uninstall.bat dosyasını çalıştırabilirsin."
    } else {
        "Transparent Folder has been installed and is running in the background.\n\n\
• A starter glass folder has been created on your desktop.\n\
• To add more: Right-click desktop → New → Transparent Folder.\n\
• Starts automatically with Windows.\n\
• Run Uninstall.bat in this folder to completely remove it."
    }
}

pub fn already_running_title() -> &'static str {
    "Transparent Folder"
}

pub fn already_running_body() -> &'static str {
    if is_tr() {
        "Transparent Folder zaten arka planda çalışıyor.\n\n\
Yeni klasör eklemek için masaüstüne sağ tık → Yeni → Cam Klasör."
    } else {
        "Transparent Folder is already running in the background.\n\n\
To add a folder: Right-click desktop → New → Transparent Folder."
    }
}

pub fn updated_title() -> &'static str {
    if is_tr() {
        "Transparent Folder — Güncellendi"
    } else {
        "Transparent Folder — Updated"
    }
}

pub fn updated_body(version: &str) -> String {
    if is_tr() {
        format!(
            "Eski Transparent Folder sürümü temizlendi ve v{version} üzerine kuruldu.\n\n\
• Mevcut klasörlerin ve dosyaların korundu.\n\
• Yeni klasör eklemek için masaüstüne sağ tık → Yeni → Cam Klasör.\n\
• Kaldırmak için bu klasördeki Uninstall.bat dosyasını çalıştırabilirsin."
        )
    } else {
        format!(
            "The previous Transparent Folder installation was cleaned up and upgraded to v{version}.\n\n\
• Your existing folders and files were preserved.\n\
• To add a folder: Right-click desktop → New → Transparent Folder.\n\
• Run Uninstall.bat in this folder to completely remove it."
        )
    }
}
