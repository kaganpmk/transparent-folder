# Transparent Folder (Cam Klasör)

![Downloads](https://img.shields.io/github/downloads/kaganpmk/transparent-folder/total?style=flat-square&color=a9f1fe&labelColor=0d0f14)
![Release](https://img.shields.io/github/v/release/kaganpmk/transparent-folder?style=flat-square&color=a9f1fe&labelColor=0d0f14)
![Rust](https://img.shields.io/badge/Rust-Native_Win32-a9f1fe?style=flat-square&labelColor=0d0f14)
![Windows 11](https://img.shields.io/badge/Windows-11_x64-a9f1fe?style=flat-square&labelColor=0d0f14)
![License](https://img.shields.io/github/license/kaganpmk/transparent-folder?style=flat-square&color=a9f1fe&labelColor=0d0f14)

[English](#english) · [Türkçe](#türkçe) · [Performance Benchmark](#performance-benchmark) · [Privacy & Build Policy](#privacy--build-policy)

<p align="center">
  <img src="docs/media/hero.png" alt="Transparent Folder v2.0 — Native Rust Windows 11 glass desktop folders" width="100%" />
</p>

Ultra-lightweight, native Rust iOS/Android-style translucent dark-glass desktop folders for Windows 11. Zero `.NET`, zero `WebView2`, zero runtime dependencies — a single `2.15 MB` native binary (`0.96 MB` ZIP) running at **`~8 MB` private RAM** and **`0.00%` idle CPU**.

---

## Performance Benchmark

Measured on Windows 11 x64 (`7` active desktop folders containing `45` shortcuts/apps):

| Metric | v1.0 (C# + WebView2) | **v2.0 (Native Rust)** | Improvement |
|---|---:|---:|---:|
| Processes | 13 processes | **1 process** | **-92%** |
| Working Set RAM (7 folders) | 624 – 799 MB | **20.3 MB** | **~35× lower** |
| Private RAM (7 folders) | ~400 MB | **8.0 MB** | **~50× lower** |
| Marginal cost per folder | ~68 MB WS / ~30 MB priv | **~0.46 MB WS / ~0.44 MB priv** | **~70× lower** |
| Idle CPU (6 s window) | ~1.0% | **0.00%** | **Idle silent** |
| Cold startup (first paint) | 8.1 – 14.2 s | **127 ms (0.13 s)** | **~80× faster** |
| Portable download size | 63.37 MB (standalone) | **0.96 MB ZIP (2.15 MB exe)** | **~66× smaller** |

<details>
<summary>Per-folder scaling measurements (v2.0.0)</summary>

| Active Folders | Working Set | Private RAM | Handles | Threads | First Paint | Idle CPU |
|---:|---:|---:|---:|---:|---:|---:|
| 0 folders (base process) | 12.95 MB | 4.01 MB | 135 | 4 | 43 ms | 0.00% |
| 1 folder | 17.51 MB | 5.37 MB | 196 | 8 | 65 ms | 0.00% |
| 4 folders | 19.32 MB | 6.57 MB | 211 | 11 | 84 ms | 0.26% |
| 7 folders (45 items) | 20.29 MB | 8.00 MB | 226 | 14 | 127 ms | 0.00% |

</details>

---

## English

### Quick Installation (Zero Dependencies)

1. Download **`TransparentFolder-v2.0.0-win-x64.zip`** (`0.96 MB`) from the [Releases](../../releases/latest) page.
2. Extract the ZIP into a permanent folder you want to keep (for example, `Documents\TransparentFolder`).
   - The ZIP contains **only 2 files**: `TransparentFolder.exe` and `Uninstall.bat`.
3. Double-click **`TransparentFolder.exe`** — that's it!
   - No `.NET`, no `WebView2`, no installer wizard required.
   - Registers automatic per-user Windows startup (`HKCU\...\Run`), the Desktop **Right-Click → New → Cam Klasör / Transparent Folder** menu entry, and the **Cam Klasörler** File Explorer sidebar shortcut.
4. Right-click any empty spot on your Desktop → **New → Cam Klasör** to create your first folder right where you clicked, type a name, and drag shortcuts or files straight into it.

> **SmartScreen Note:** Because this open-source binary is not yet signed with a paid code-signing certificate, Windows SmartScreen may show a warning on first launch. Click **More info → Run anyway**. Every official release is built openly via GitHub Actions from this repository.

### How It Works Under the Hood

- **Single lightweight background process:** One native Win32/Rust process hosts all folder tiles as per-pixel-alpha layered windows (`UpdateLayeredWindow` + `tiny-skia`). When idle, the event loop sleeps and uses **0.00% CPU**; redraws only happen on real hover, drag, animation, or file change.
- **Desktop Z-order:** Collapsed tiles stay directly above the Windows desktop (`Progman`/`WorkerW`) and strictly below all normal application windows—visible wherever your desktop shows through, even while other apps are focused.
- **Isolated local vault:** Files dragged into a glass folder are moved cleanly into `%LocalAppData%\TransparentFolder\vault\<FolderName>\` and exposed through the **Cam Klasörler** sidebar node in File Explorer, keeping your actual Desktop spotless.

### Features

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

1. Double-click **`Uninstall.bat`** (or run `TransparentFolder.exe --uninstall`).
   - Cleanly stops the running process and removes the Windows startup entry, right-click `ShellNew` entries, and the File Explorer sidebar node.
   - Your files inside `%LocalAppData%\TransparentFolder\vault\` are **never deleted**.
2. Delete the `TransparentFolder` folder.

### Build from Source

Requires [Rust](https://rustup.rs/) (`x86_64-pc-windows-gnu` with `windres` for the embedded icon):

```powershell
.\scripts\build-release.ps1 -Version v2.0.0
```

---

## Türkçe

Windows 11 masaüstü için saf Rust ile yazılmış, iOS/Android tarzı yarı saydam koyu cam masaüstü klasörleri. `.NET` yok, `WebView2` yok, ek kurulum yok — tek **`2.15 MB`** native `.exe` (`0.96 MB` ZIP), 7 klasörle toplam **`~8 MB` private RAM** ve **`%0.00` boşta CPU**.

### Kolay Kurulum (Hiçbir Ek Kurulum Gerekmez)

1. [Releases](../../releases/latest) sayfasından **`TransparentFolder-v2.0.0-win-x64.zip`** (`0.96 MB`) dosyasını indir.
2. ZIP dosyasını silmeyeceğin kalıcı bir klasöre çıkar (örneğin `Belgeler\TransparentFolder`).
   - Pakette **sadece 2 dosya** var: `TransparentFolder.exe` ve `Uninstall.bat`.
3. **`TransparentFolder.exe`** dosyasına çift tıkla — kurulum bitti!
   - Windows açılışında otomatik başlama kaydını (`HKCU\...\Run`), masaüstü **Sağ Tık → Yeni → Cam Klasör** girişini ve Dosya Gezgini sol menüsündeki **Cam Klasörler** kısayolunu kendisi ekler.
4. Masaüstünde boş bir yere **Sağ Tık → Yeni → Cam Klasör** diyerek tıkladığın noktada hemen yeni klasör aç, adını yaz ve kısayollarını/dosyalarını içine sürükle.

> **SmartScreen Notu:** Açık kaynak uygulama henüz ücretli dijital sertifika ile imzalanmadığı için ilk açılışta Windows SmartScreen uyarısı çıkabilir; **Ek bilgi → Yine de çalıştır** seçmen yeterlidir.

### Arka Planda Nasıl Çalışır?

- **Tek hafif süreç:** Tüm cam klasörler tek bir native Rust/Win32 sürecinde şeffaf katmanlı pencere (`UpdateLayeredWindow` + `tiny-skia`) olarak yaşar. Boşta beklerken yeniden çizim yapmaz (**%0.00 CPU**); yalnız fare teması, animasyon, sürükleme veya dosya değişikliğinde uyanır.
- **Masaüstü katmanı:** Kapalı klasörler masaüstü duvar kağıdının hemen üstünde, tüm normal uygulama pencerelerinin altında durur. Önde pencereli uygulamalar açıkken bile masaüstünün görünen kısımlarında klasörler görünür ve çalışır.
- **Temiz depolama (`Cam Klasörler`):** Klasöre attığın dosyalar masaüstünden alınıp `%LocalAppData%\TransparentFolder\vault\<KlasörAdı>\` içine taşınır. Dosya Gezgini sol menüsündeki **Cam Klasörler** sekmesinden tüm klasörlere gerçek adlarıyla erişebilirsin; masaüstü klasörüyle karışmaz.

### Kaldırma (Uninstall)

1. **`Uninstall.bat`** dosyasına çift tıkla *(veya `TransparentFolder.exe --uninstall` çalıştır)*.
   - Çalışan süreci kapatır, başlangıç görevini, sağ tık menü girişini ve Dosya Gezgini sol menü düğümünü temizler.
   - `%LocalAppData%\TransparentFolder\vault\` içindeki dosyalarına **dokunulmaz**.
2. `TransparentFolder` klasörünü sil.

---

## Privacy & Build Policy

- **Privacy Policy:** Transparent Folder does not collect, store, or transmit any user data, telemetry, or analytics. Everything stays strictly local under `%LocalAppData%\TransparentFolder`.
- **Build Policy:** Official releases are compiled directly from this public repository via GitHub Actions.
- **Maintainer:** Alper Kağan Pamuk (`@kaganpmk`)

## License

[MIT License](LICENSE) — Copyright © 2026 Alper Kağan Pamuk
