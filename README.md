# Transparent Folder (Cam Klasör)

![Downloads](https://img.shields.io/github/downloads/kaganpmk/transparent-folder/total?style=flat-square&color=a9f1fe&labelColor=0d0f14)
![Release](https://img.shields.io/github/v/release/kaganpmk/transparent-folder?style=flat-square&color=a9f1fe&labelColor=0d0f14)
![Rust](https://img.shields.io/badge/Rust-Native_Win32-a9f1fe?style=flat-square&labelColor=0d0f14)
![Windows 11](https://img.shields.io/badge/Windows-11_x64-a9f1fe?style=flat-square&labelColor=0d0f14)
![License](https://img.shields.io/github/license/kaganpmk/transparent-folder?style=flat-square&color=a9f1fe&labelColor=0d0f14)

[English](#english) · [Türkçe](#türkçe) · [Performance](#performance) · [Privacy & Build Policy](#privacy--build-policy)

<p align="center">
  <img src="docs/media/hero.png" alt="Transparent Folder — Native Rust Windows 11 glass desktop folders" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/kaganpmk/transparent-folder/releases/download/v2.0.5/TransparentFolder-v2.0.5-win-x64.zip">
    <img src="https://img.shields.io/badge/Download_TransparentFolder_v2.0.5-0.96_MB_ZIP-a9f1fe?style=for-the-badge&logo=windows11&logoColor=0d0f14&labelColor=0d0f14" alt="Download Transparent Folder v2.0.5" />
  </a>
</p>

Ultra-lightweight, native Rust iOS/Android-style translucent dark-glass desktop folders for Windows 11. Zero runtime dependencies — a single native binary (`0.96 MB` ZIP) running at **`~8 MB` private RAM**, **`0.00%` idle CPU**, and **`127 ms`** startup. Automatically adapts to your Windows display language (**English / Turkish**).

---

## Performance

Measured on Windows 11 x64 across active folder counts (`1` process total):

| Active Folders | Working Set | Private RAM | Handles | Threads | First Paint | Idle CPU |
|---:|---:|---:|---:|---:|---:|---:|
| 0 folders (base process) | 12.95 MB | **4.01 MB** | 135 | 4 | 43 ms | **0.00%** |
| 1 folder | 17.51 MB | **5.37 MB** | 196 | 8 | 65 ms | **0.00%** |
| 4 folders | 19.32 MB | **6.57 MB** | 211 | 11 | 84 ms | **0.26%** |
| 7 folders (45 apps) | **20.29 MB** | **8.00 MB** | 226 | 14 | **127 ms** | **0.00%** |

- **Marginal cost per folder:** `~0.44 MB` private RAM (`~0.46 MB` Working Set).
- **Portable package size:** `0.96 MB` ZIP (`TransparentFolder.exe` + `Uninstall.bat`, zero external runtimes).

---

## English

### Quick Installation (Zero Dependencies)

1. **[Download TransparentFolder-v2.0.5-win-x64.zip (`0.96 MB`)](https://github.com/kaganpmk/transparent-folder/releases/download/v2.0.5/TransparentFolder-v2.0.5-win-x64.zip)** *(or browse [Releases](../../releases/latest))*.
2. Extract the ZIP into a permanent folder you want to keep (for example, `Documents\TransparentFolder`).
   - The ZIP contains **only 2 files**: `TransparentFolder.exe` and `Uninstall.bat`.
3. Double-click **`TransparentFolder.exe`** — a confirmation dialog pops up and a starter glass folder appears on your desktop!
   - Registers instant logon startup (Windows Task Scheduler `LogonTrigger` via native COM), the Desktop **Right-Click → New → Transparent Folder** menu entry, and the **Transparent Folders** File Explorer sidebar shortcut. If an older version is already installed or running, it automatically stops and cleans the previous version before installing over it (keeping all your folders and files intact).
4. Right-click any empty spot on your Desktop → **New → Transparent Folder** to create your first folder right where you clicked, type a name, and drag shortcuts or files straight into it.

> **SmartScreen Note:** Because this open-source binary is not yet signed with a paid code-signing certificate, Windows SmartScreen may show a warning on first launch. Click **More info → Run anyway**. Every official release is built openly from this repository.

### How It Works Under the Hood

- **Single lightweight background process:** One native Win32/Rust process hosts all folder tiles as per-pixel-alpha layered windows (`UpdateLayeredWindow` + `tiny-skia`). When idle, the event loop sleeps and uses **0.00% CPU**; redraws only happen on real hover, drag, animation, or file change.
- **Desktop Z-order:** Collapsed tiles stay directly above the Windows desktop (`Progman`/`WorkerW`) and strictly below all normal application windows—visible wherever your desktop shows through, even while other apps are focused.
- **Isolated local vault:** Files dragged into a glass folder are moved cleanly into `%LocalAppData%\TransparentFolder\vault\<FolderName>\` and exposed through the **Transparent Folders** sidebar node in File Explorer, keeping your actual Desktop spotless.

### Features

- **Automatic Language Detection (EN / TR):** Matches your Windows display language (`GetUserDefaultUILanguage`) for the UI, right-click menu, and Explorer sidebar.
- **2×2 / 3×3 Live Mini Preview:** Collapsed tiles render real Windows shell icons in a crisp 2×2 or 3×3 grid over frosted dark glass (`#a9f1fe` accent).
- **Hover & 2-Stage Pin Mode:**
  - **Hover** over a tile to peek inside smoothly.
  - **1st click (Pinned):** Stays open interactively until you click outside or switch apps.
  - **2nd click (Locked to Desktop):** Pins the expanded panel onto the desktop layer (`Win+D` protected)—stays open behind normal apps without covering your work.
  - **3rd click:** Collapses back into a compact tile.
- **Seamless Drag & Drop (In, Out & Reorder):**
  - Drag files/shortcuts from Desktop or File Explorer directly onto a collapsed tile or open panel.
  - Drag items inside a panel to reorder them, or drag them out onto the Desktop right where you drop them.
  - Drag any folder tile freely across monitors; on release it snaps to the nearest non-overlapping spot inside the monitor's work area.
- **Drag to Recycle Bin:** Drag a folder tile or an item inside it onto the Windows Recycle Bin to delete safely (`FOF_ALLOWUNDO`).
- **Native Windows Context Menu:** Right-clicking any item inside a folder opens the real Windows Explorer `IContextMenu`. Right-clicking a collapsed tile opens its settings drawer directly.
- **Nameless Compact Tiles:** Clear the folder title to hide the label and shrink the tile cleanly.

### Uninstall

1. Double-click **`Uninstall.bat`**.
   - Cleanly stops the running process, removes the Windows startup entry, right-click `ShellNew` entries, and the File Explorer sidebar node, and automatically deletes `TransparentFolder.exe`, `Uninstall.bat`, and the empty folder.
   - Your files inside `%LocalAppData%\TransparentFolder\vault\` are **never deleted**.

### Build from Source

Requires [Rust](https://rustup.rs/) (`x86_64-pc-windows-gnu` with `windres` for the embedded icon):

```powershell
.\scripts\build-release.ps1 -Version v2.0.5
```

---

## Türkçe

Windows 11 masaüstü için saf Rust ile yazılmış, iOS/Android tarzı yarı saydam koyu cam masaüstü klasörleri. Ek kurulum gerektirmez — tek native `.exe` (`0.96 MB` ZIP), 7 klasörle toplam **`~8 MB` private RAM**, **`%0.00` boşta CPU** ve **`127 ms`** açılış. Windows sistem diline göre otomatik **Türkçe veya İngilizce** açılır.

### Kolay Kurulum (Hiçbir Ek Kurulum Gerekmez)

1. **[TransparentFolder-v2.0.5-win-x64.zip (`0.96 MB`) dosyasını doğrudan indir](https://github.com/kaganpmk/transparent-folder/releases/download/v2.0.5/TransparentFolder-v2.0.5-win-x64.zip)** *(veya [Releases](../../releases/latest) sayfasına göz at)*.
2. ZIP dosyasını silmeyeceğin kalıcı bir klasöre çıkar (örneğin `Belgeler\TransparentFolder`).
   - Pakette **sadece 2 dosya** var: `TransparentFolder.exe` ve `Uninstall.bat`.
3. **`TransparentFolder.exe`** dosyasına çift tıkla — kurulum onay penceresi açılır ve masaüstünde ilk cam klasörün hemen oluşur!
   - Windows açılışında gecikmesiz başlama kaydını (Windows Task Scheduler `LogonTrigger` COM API), masaüstü **Sağ Tık → Yeni → Cam Klasör** girişini ve Dosya Gezgini sol menüsündeki **Cam Klasörler** kısayolunu kendisi ekler. PC'de eski bir sürüm çalışıyor veya kuruluysa önce eski sürümü otomatik kapatıp kayıtlarını temizler, klasörlerine ve dosyalarına dokunmadan üzerine temiz kurulur.
4. Masaüstünde boş bir yere **Sağ Tık → Yeni → Cam Klasör** diyerek tıkladığın noktada hemen yeni klasör aç, adını yaz ve kısayollarını/dosyalarını içine sürükle.

> **SmartScreen Notu:** Açık kaynak uygulama henüz ücretli dijital sertifika ile imzalanmadığı için ilk açılışta Windows SmartScreen uyarısı çıkabilir; **Ek bilgi → Yine de çalıştır** seçmen yeterlidir.

### Arka Planda Nasıl Çalışır?

- **Tek hafif süreç:** Tüm cam klasörler tek bir native Rust/Win32 sürecinde şeffaf katmanlı pencere (`UpdateLayeredWindow` + `tiny-skia`) olarak yaşar. Boşta beklerken yeniden çizim yapmaz (**%0.00 CPU**); yalnız fare teması, animasyon, sürükleme veya dosya değişikliğinde uyanır.
- **Masaüstü katmanı:** Kapalı klasörler masaüstü duvar kağıdının hemen üstünde, tüm normal uygulama pencerelerinin altında durur. Önde pencereli uygulamalar açıkken bile masaüstünün görünen kısımlarında klasörler görünür ve çalışır.
- **Temiz depolama (`Cam Klasörler`):** Klasöre attığın dosyalar masaüstünden alınıp `%LocalAppData%\TransparentFolder\vault\<KlasörAdı>\` içine taşınır. Dosya Gezgini sol menüsündeki **Cam Klasörler** sekmesinden tüm klasörlere gerçek adlarıyla erişebilirsin; masaüstü klasörüyle karışmaz.

### Kaldırma (Uninstall)

1. **`Uninstall.bat`** dosyasına çift tıkla.
   - Çalışan süreci kapatır, başlangıç kaydını, sağ tık menü girişini ve Dosya Gezgini sol menü düğümünü temizler; ardından `TransparentFolder.exe`, `Uninstall.bat` ve boş kaldıysa klasörün kendisini otomatik siler.
   - `%LocalAppData%\TransparentFolder\vault\` içindeki dosyalarına **dokunulmaz**.

---

## Privacy & Build Policy

- **Privacy Policy:** Transparent Folder does not collect, store, or transmit any user data, telemetry, or analytics. Everything stays strictly local under `%LocalAppData%\TransparentFolder`.
- **Build Policy:** Official releases are built openly from this public repository.
- **Maintainer:** Alper Kağan Pamuk (`@kaganpmk`)

## License

[MIT License](LICENSE) — Copyright © 2026 Alper Kağan Pamuk
