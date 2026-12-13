The notes for every coding agent live in AGENTS.md:

@AGENTS.md

# Fork pribadi (Dapirz/oyen-aja)

Repo ini fork pribadi dari `lucacadalora/oyenza-studio` (remote `upstream`). Tujuannya app notch Windows yang ringan, hanya berisi fitur di bawah. Aturan di bagian ini menang atas AGENTS.md kalau bertentangan.

## Sebutan

- **Oyenza** = Oyenza Studio, app asli repo ini (dulu Oyen Poni; di kode masih `poni` untuk nama crate). Exe fork ini `hihu.exe` (sejak 23 Nov 2026).
- **Poni** = Poni buatan Bos Digital (poni.web.id). App lain, closed source, WebView2.
- **Oyen** = karakter kucing dan tema Oyen di Oyenza, bukan nama app.
- `poni` dalam huruf kode (crate, folder) = kode Oyenza.

## Alur branch

- `main` = versi fork ini. `upstream/main` = acuan Oyenza, hanya dibaca.
- Satu fitur per branch dari `main`, merge kembali ke `main` setelah dites.
- Ambil update Oyenza: `git fetch upstream`, lalu `git cherry-pick` commit yang dibutuhkan (merge penuh akan sering konflik karena banyak fitur dihapus).
- Branch jangka panjang `whisper` (rencana, dibuat 27 Nov 2026 dari `main`): Meeting notes dengan transkripsi Whisper lokal, model sekitar 3 GB. Hanya untuk user sendiri dan yang mau mencoba; teman yang ingin memakai Hihu diarahkan ke `main`. Aturannya:
  - `whisper` **tidak pernah di-merge ke `main`**. `main` tetap ringan: tanpa model, tanpa dependency Whisper (whisper.cpp, ONNX Runtime, dsb.), tanpa perubahan ukuran exe dari fitur ini.
  - `main` di-merge ke `whisper` secara berkala (`git merge main` dari `whisper`, bukan rebase, karena branch ini di-push) supaya perbaikan dan fitur lain ikut.
  - Perbaikan yang tidak khusus Whisper (bug Meeting notes, UI umum) dibuat di branch dari `main`, merge ke `main`, lalu ikut ke `whisper` lewat merge di atas; jangan dibuat langsung di `whisper`.
  - Model tidak masuk repo dan tidak masuk `hihu.exe`: diunduh saat pertama dipakai (pola add-on, AGENTS.md "Big data is an add-on"), disimpan di `%LOCALAPPDATA%\Hihu\`. RAM/CPU besar hanya boleh selama transkripsi jalan; saat diam tetap 15–30 MB.
  - Copy harian user dari `whisper` dipasang dengan `tools\install.ps1` seperti biasa (exe yang terakhir di-build yang terpasang).

## Yang tidak berlaku dari AGENTS.md

- Rilis, tag, website (`site/`), `latest.json`, Mac signing, creator links: tidak dipakai di fork ini.
- "Names that stay": tidak berlaku. Nama folder data, mutex, registry dan uninstall key harus diganti ke nama fork supaya tidak bentrok dengan Poni (Bos Digital) atau Oyenza Studio resmi. Keduanya memakai `%APPDATA%\Poni` dan `%LOCALAPPDATA%\Poni`, dan uninstaller Oyenza menghapus `%LOCALAPPDATA%\Poni` seluruhnya.
- Aturan "Keep it light" tetap berlaku.

## Fitur

Per area. Semua add-on punya switch di halaman Add-ons; yang mati tidak jalan sama sekali (tab, section Settings, thread, timer).

### Island dan tema
- Inti: hover atau klik membuka (Settings → Island → Opens on: Hover/Click, `open_on_click`), click-through di sekitarnya, tampilan saat diam (Clock/Eyes/Minimal/Hidden), Position dan Lock position, Size when closed (90/100/115 %), Make way for the pointer (menyusut jadi garis tipis di tepi atas; terbuka saat mouse didorong ke tepi atas; juga saat countdown sholat, kecuali pointer mendarat di tombol OK-nya), layar penuh Hide atau Stay on top, Show in screenshots, tray, Start with Windows.
- Tema: Classic, Smoke (hitam semi transparan, Transparency 40/55/75 %), Glass, Pill, Diorama. Tema Oyen sudah dihapus.
- Tab: Settings → Tabs mengurutkan semua tab (drag pegangan atau panah) dan menyalakannya; `tab_order` di settings.json, Add-ons selalu terakhir. Notifications tidak punya tab. Opens on (dropdown `Command::PickStartPage`): Last open tab (`remember_page`) atau satu tab (`start_page`).
- Menu tray ringkas: Settings…, Keep island open, Lock island, Start with Windows, Quit.
- Kunci island: Ctrl+Alt+I (`RegisterHotKey`, Settings → Island → Lock with Ctrl+Alt+I, `lock_shortcut`, bawaan nyala) atau tray Lock island. Terkunci: island menutup, tidak membuka saat hover, hit mask kosong jadi semua klik tembus (untuk game layar penuh); pop-up "Island lock On/Off". Tidak disimpan: start selalu tidak terkunci (`App::island_locked`, `toggle_lock`).
- Kunci otomatis (Settings → Island, bawaan mati): Lock in full-screen apps (`auto_lock_fullscreen`, selama `fullscreen_on`) dan Lock in these apps (`auto_lock_apps`: nama file exe lowercase + nama app; menu `Command::PickLockApps` berisi app yang jendelanya terbuka sekarang, `screentime::running_apps`, dan yang sudah dipilih dicentang; klik menambah/menghapus). App di depan dari hook `EVENT_SYSTEM_FOREGROUND` (`AppEvent::FrontWindow`, dilaporkan hanya selama Screen time nyala atau daftar ini tidak kosong, `App::sync_front_reports`; `screentime::app_of`, jendela Hihu sendiri diabaikan). Terkunci sendiri tanpa pop-up (`App::lock_changed`, log `island: locked by itself`); Ctrl+Alt+I di situ membuka kunci sampai app itu pergi dari depan (`auto_unlocked`). `App::locked()` = manual atau otomatis.

### Pop-up (Settings → Pop-ups)
- Volume, baterai/charger, Bluetooth, Caps/Num/Scroll Lock, bahasa keyboard (Win+Space, Alt+Shift, Ctrl+Shift; dicek 3x tiap 300 ms lewat `TIMER_LANGUAGE` di jendela island), brightness (`GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS` lewat `RegisterPowerSettingNotification`, tanpa WMI), mikrofon on/off (mute endpoint rekam lewat callback `IAudioEndpointVolume` di thread audio), kamera on/off (thread `poni-camera` dengan `MFCreateSensorActivityMonitor` Media Foundation: proses yang streaming kamera, lewat callback; nama app dari FileDescription exe. ConsentStore registry tidak lagi ditulis Windows 11 25H2 sejak Okt 2026, jadi tidak dipakai). Penutup kamera geser (kill switch) tidak bisa dideteksi tanpa menyalakan kamera, Poni juga tidak.
- Camera and microphone dot (Settings → Pop-ups → While it's closed, `privacy_dot`, bawaan mati): titik hijau (kamera) dan oranye (mic) di ujung kanan island tertutup selama ada app yang memakainya; island melebar untuk ruangnya (`activities::dot_room`). Watcher `services/camera.rs` untuk dua device (`Device::Camera`: sensor activity monitor Media Foundation; `Device::Microphone`: sesi rekam Core Audio yang Active di semua device rekam, lewat `IAudioSessionNotification` + `IAudioSessionEvents`; thread `poni-camera`/`poni-mic`, tanpa polling), event `AppEvent::InUse`, log `privacy: the Camera is in use/free`; watcher kamera jalan kalau pop-up kamera atau titik ini nyala, watcher mic hanya kalau titik ini nyala.
- Volume dan brightness tampil seperti Poni: ikon + nama, bar pendek, angka.
- Semua pop-up (volume, brightness, Caps/Num/Scroll Lock, bahasa, mic, kamera, charger, Bluetooth, Island lock) dan notice app sendiri (azan, iqomah, Focus, pengingat) tidak menggantikan aktivitas yang jalan (musik, timer, rekaman Meeting notes): aktivitasnya tetap di atas, pop-up jadi baris abu-abu di bawahnya seperti kartu notifikasi (`activities::popup_top`, `draw_popup_stacked`), di semua tema (Pill/Diorama memakai pill pop-up mereka sendiri sebagai baris). Countdown sholat memberi barisnya ke pop-up selama tampil. Tanpa aktivitas, pop-up tetap jadi island sendiri. Selftest `prayer-countdown-music`, `prayer-notice-music`, `volume-over-music`, `caps-over-timer`.
- Take over the volume keys: hook `WH_KEYBOARD_LL` (`services/keys.rs`, ada hanya selama opsi keyboard nyala) menahan tombol volume lalu `audio::volume_key` 2 %.
- Hide Windows' volume and brightness pop-ups (eksperimental, `services/osd.rs`): jendela explorer `XamlExplorerHostIslandWindow` tanpa judul berukuran kecil di tengah bawah di-minimize, seperti HideVolumeOSD dan mod Windhawk; hanya saat start dan saat volume/brightness berubah (8x tiap 120 ms), bukan polling; dikembalikan saat opsi mati, Quit, dan shutdown/logout Windows.
- Show over full-screen apps: pop-up tetap muncul saat island sembunyi di layar penuh (`sync_fullscreen_hud`), tombol volume tetap diambil alih.

### Music
- SMTC, lirik sinkron (LRCLIB), bacaan latin, lirik Apple Music (token ditempel di Settings → Music and lyrics).
- Two rows (bawaan nyala) di Classic, Smoke, Glass (`smoke::two_rows`): cover, jam (bisa dimatikan: Clock), equalizer, lalu lirik; progress bar di tepi bawah dengan warna equalizer. Ukuran 300–680 × 60.
- Cover's colour (Settings → Music and lyrics, `cover_tint`, bawaan nyala): selama lagu tampil di island tertutup (sendiri atau di atas pop-up, kartu notifikasi, countdown sholat; `activities::song_shows`), hitamnya island diberi 24 % warna cover (`art_color`, dihitung sekali per cover), masuk/keluar dan pindah lagu berbaur 0,45 dtk (`App::step_tint`, `tinted`). Classic, Smoke (alpha tetap), Pill; tidak di Glass dan Diorama. Selftest `cover-tint`.
- Lebar ikut baris lirik sekarang: membesar 0,45 dtk sebelum baris yang lebih panjang (`lyric::upcoming`), mengecil bersama baris pendek; maks 680 (`pill::media::MAX_W`), jendela island ikut selebar itu.
- Lirik salah: hover kolom lirik, klik **Wrong lyrics?** (hanya lirik LRCLIB) untuk salinan LRCLIB lain, terbaik dulu lalu berputar (`lrclib::next_copy`); pilihan dan id yang ditolak disimpan di file cache lagu (`tried`).
- Halaman Music: scroll di atas lirik sinkron menggeser ke bait lain (1 baris per notch, `lyric_browse`), klik baris untuk loncat ke sana; 3 dtk tanpa scroll kembali ke baris yang dinyanyikan.
- Lirik sinkron LRCLIB yang baris terakhirnya sebelum 40 % lagu dianggap rusak (`lrclib::spans_song`): dicari salinan lain, atau tampil tanpa sinkron.
- Setting: Frame rate, ukuran dan bold lirik, After pausing (0/5/10/30 dtk/Keep), Title without lyrics, running text untuk judul panjang.
- Suara notifikasi situs (misalnya WhatsApp Web di browser, judulnya "web.whatsapp.com") tidak dianggap musik: `MediaSession::is_blip` (< 20 dtk, atau judul nama situs tanpa artis). App lain yang mulai main saat lagu jalan baru diikuti setelah 5 dtk (`TIMER_MEDIA_WAIT`, sekali jalan; `media_wait`). Saat lagu main, suara itu tidak menggantikan lagunya (`MediaSession::holds_over`): Windows sempat pindah ke sesi "WhatsApp Web" 2–3 dtk tiap pesan, dan dulu kartu notifikasi jadi muncul tanpa musik di atasnya. Selftest `message-over-music` menggambar kartu di bawah lagu.
- Notice dan pop-up yang muncul saat lagu main jadi baris di bawah seluruh pulau musik (lihat Pop-up); countdown sholat juga (lihat Waktu sholat).

### Today (kalender)
- Settings → Calendar: bawaannya hanya tanggal merah + countdown dan event. Switch (bawaan mati): Hijri dates (`cal_hijri`), Ramadan mode (`ramadan_mode`), Tasks on the calendar (`cal_tasks`, hanya kalau add-on Tasks nyala; `st.calendar_tasks()`). Bulan lain yang sedang dilihat kembali ke bulan ini saat island menutup (`collapse`).
- Tanggal Hijriah (opsi B, kalau Hijri dates nyala): nama bulan Hijriah kecil di tanggal 1 bulan itu, dan tanggal Hijriah lengkap di judul hari dipilih; kalender sama dengan Waktu sholat (Kemenag/KHGT, `hijri::date`).
- Kalender sebulan (Senin pertama, panah ‹ ›): hari ini diisi, hari dipilih dicincin, tanggal merah libur nasional + Minggu, cuti bersama merah muda, titik untuk hari dengan event (dan task kalau Tasks on the calendar). Hanya bangun saat tengah malam.
- Libur: `poni_core::agenda::HOLIDAYS` dari SKB 3 Menteri di setneg.go.id, lengkap 2026–2027; setelah itu hanya tanggal tetap (lihat Nanti). Countdown sampai 3 tanggal merah dalam 60 hari.
- Event sendiri (sekali atau tiap N hari/minggu/bulan/tahun) di `data.json` (`store.agenda`); task bertanggal (`Task.due`: hari, jam, pengingat) dibuat dari Today lewat tombol jenis Event/Task (hanya kalau Tasks on the calendar), atau dari halaman Tasks (pill tanggal membuka kalender kecil di tempat daftar: tanggal sampai setahun ke depan, Today/Tomorrow/Next Mon, jam, pengingat, ulang, No date, Done; `task_pick_month`, ditutup saat island menutup). Task bisa berulang (`Due.every`, dari Today juga): dicentang, pindah ke tanggal berikutnya (`Due::next`, bulan tanpa tanggal itu memakai hari terakhirnya lalu kembali ke tanggal aslinya, `Due.anchor`; event bulanan sama); kalender menandai semua tanggal berikutnya (`Due::falls_on`), tapi hanya tanggal tenggat sekarang yang bisa dicentang; tampil juga di Tasks ("Today 09:30", merah kalau lewat).
- Jam dari pemilih (klik → kelipatan 5 menit berikutnya, −/+ atau scroll) atau diketik di depan judul ("09:30 Rapat"). Pengingat Off/On time/10m/30m/1h (event seharian jam 07:00) jadi notice + chime, dengan tombol **10 min** (tunda, hanya di memori: `snoozed`) dan **Done** untuk task (`InlineAction::TaskDone`, `Notice.also` = pill kedua), lewat satu timer sekali-jalan `TIMER_AGENDA` (maks 6 jam lalu dijadwal ulang; `agenda::reminders` untuk event dan task).
- Daftar hari dipilih: satu daftar event + task yang bisa di-scroll, dengan edit (pensil) dan hapus saat kursor di atasnya; klik task mencentangnya.

### Notifications (add-on bawaan, nyala)
- Jalan di build non-Store lewat paket identitas sparse: `tools\identity.ps1 register` (butuh Developer Mode, tanpa sertifikat/admin), manifest di `installer\identity`, elemen `<msix>` di `res/poni.manifest`. `autostart::packaged()` = punya identitas; `store_packaged()` = copy Store. Oyenza asli hanya bisa di copy Store.
- Kartu notifikasi di bawah aktivitas, dengan foto pengirim dari gambar `appLogoOverride` toast, dibaca dari `wpndatabase.db` per id lewat `winsqlite3.dll` bawaan Windows (`services/wpndb.rs`); hanya file lokal.
- Every app (bawaan nyala) dan Hide Windows' pop-ups (bawaan nyala, seperti `notifHideBanners` Poni): `ShowBanner=0` di `HKCU\...\Notifications\Settings\<AUMID>` untuk app yang tampil, termasuk semua app yang dikenal Windows (kecuali id bersarang `{…}`); alarm, panggilan, dan Phone Link dibiarkan (`banners::keeps_its_popup`). Nilai asli di `%APPDATA%\Hihu\banners.json`, dikembalikan saat opsi/add-on mati, Quit, dan shutdown/logout. Suara notifikasi tetap dari Windows.
- Open (tombol, klik kartu, atau baris di halaman Notifications; `shell::open_notification`): kalau toast-nya membuka alamat sendiri (`activationType="protocol"`, mis. Windows Security `windowsdefender://fullhistory`), alamat itu yang dibuka, dibaca dari `wpndatabase.db` per id saat diklik (`wpndb::launch_uri`; hanya skema di daftar izin yang dibuka: http, https, mailto, ms-settings, windowsdefender, ms-windows-store; skema lain, mis. file:, search-ms:, ms-msdt:, ditolak dan app-nya yang dibuka, `wpndb::uri_ok`); kalau tidak, app-nya lewat `shell:AppsFolder`; id yang bukan app di folder Apps (pengirim sistem `Windows.SystemToast.*`, `Windows.Defender.SecurityCenter`) tidak membuka apa-apa, dulu jadi Explorer kosong.
- Notifikasi terakhir: 5 terbaru di memori saja (`st.recent`), lonceng di header island dengan angka baru (hanya saat island dibuka), halaman Notifications tanpa tab dengan Clear dan klik buka app.
- Semua setelan di Settings → Notifications (akses Windows, Who/Message, Every app, New apps start on, Hide Windows' pop-ups, daftar app).

### Add-on lain
- Ping (mati sejak awal, `services/ping.rs`): ICMP echo ke 8.8.8.8 tiap detik (`IcmpSendEcho`, timeout 1 dtk) di thread `poni-ping` yang hanya ada selama add-on nyala dan tidak terkunci/layar mati (`App::sync_ping`); waktunya ("23 ms", hijau < 60, kuning < 150, merah atau "– ms" kalau hilang; `st.ping_label`) di samping jam island tertutup (Clock) dan di baris jam musik dua baris; di tema Pill setelah jam (`pill::idle`), di Diorama di samping gambarnya, di atas warna island supaya gambar tidak dilukis ulang tiap detik (`pill::diorama::ping_room`). Pulau musik tema Pill tidak menampilkannya. Angkanya median 5 echo terakhir (`AppState::ping_steady`, satu echo lambat di Wi-Fi tidak membuatnya merah) dan paling sering diganti tiap 5 dtk (`PING_EVERY_S`), hanya kalau warnanya berubah atau selisihnya ≥ 5 ms dan ≥ 10 % (`AppState::ping_moves`); hilang/kembali langsung tampil. Pointer di atas angkanya (`activities::PING_ID`) tidak membuka island: grafik 60 detik terakhir muncul di bawahnya (bar per echo, merah kalau hilang; rata-rata, maks, loss %; `st.ping_history` hanya di memori, `draw_ping_graph`), tetap tampil selama pointer di island, klik tetap membuka; selama grafik tampil satu frame per echo.
- Net speed (mati sejak awal, `services/netspeed.rs`): kecepatan unduh/unggah tiap detik dari counter adapter (`GetIfTable2`, hanya adapter hardware yang up, tanpa loopback dan filter/virtual) di thread `poni-netspeed`, aturan hidupnya sama dengan Ping (`App::sync_net_speed`). "↓1.2M ↑40K" (byte/detik, desimal; `netspeed::short`) di depan ping, sebagai satu grup (`activities::net_parts`, `draw_net`, `net_slot_w`) di semua tempat ping tampil. Satu frame hanya kalau teksnya berubah.
- Ramadan mode (butuh Waktu sholat): di bulan Ramadan countdown "Imsak in …" sebelum imsak (`st.imsak_due`) dan Maghrib jadi "Berbuka"; angka hari puasa di kalender berwarna aksen.
- Tasks: urutan tenggat terdekat dulu (lewat, hari ini, nanti, tanpa tanggal; `TaskList::display_order`), label tenggat merah kalau lewat, aksen untuk hari ini.
- Tasks, Focus (bawaan nyala), Script reader, Bacaan Jepang, Waktu sholat (lokasi otomatis atau pilih manual; countdown "Dzuhur in 1:59" digambar ulang tiap detik hanya selama tampil; momen sholat dan awal countdown bercahaya oranye 4 dtk, `draw_glow`; notice azan dan iqomah 10 dtk (`PRAYER_NOTICE_S`), kecuali selama rekaman azan diputar (sampai selesai + 4 dtk, dengan Stop); setelah azan countdown "Iqomah in 9:58" di tempat yang sama, per sholat bawaan 10 menit, 0–60 di Settings → Prayer times, `iqomah_min`, `st.iqomah_due`, OK menyimpannya; saat waktunya tiba notice "Iqomah Dzuhur" + chime, juga kalau sound-nya Adzan, diam kalau Silent, `prayer::iqomahs_between`, `App::iqomah_moment`). Countdown sebelum azan, Imsak, dan iqomah ditumpuk seperti kartu notifikasi: aktivitas lain (musik, timer, rekaman) tetap di atas, countdown jadi baris di bawahnya (`activities::prayer_top`, `draw_prayer_stacked`); kartu notifikasi mengambil tempat baris itu selama tampil (`card_top` memakai `other_activity`), lalu countdown kembali. Tanpa aktivitas lain, countdown pill sendiri. Sama di semua tema; Pill dan Diorama memakai pill musik dan pill sholat mereka sendiri di tumpukan itu (`activities::prayer_stacked`). Hari Jumat Dzuhur tanpa countdown iqomah (Jumatan), kecuali switch "Dzuhur on Fridays" dinyalakan (`iqomah_friday`, `prayer::IqomahWait`).
- Clipboard history (mati sejak awal): pengawas `WM_CLIPBOARDUPDATE` di thread sendiri, menghormati format "jangan rekam" password manager; 10/25/50/100 item, 1 jam/1 hari/7 hari/Forever; DPAPI di `%LOCALAPPDATA%\Hihu\clipboard.bin`, dihapus saat dimatikan. Kode dasar dari Oyenza sebelum `a30fcc4`.
- Screen time (mati sejak awal): menumpang hook `EVENT_SYSTEM_FOREGROUND` milik `services/fullscreen.rs`; nama app dari FileDescription exe, app Store lewat anak jendela ApplicationFrameHost; berhenti saat terkunci/layar mati/idle 5 menit; cek tiap 60 dtk hanya saat nyala; 7 hari di `%APPDATA%\Hihu\screentime.json`, dihapus saat dimatikan.
- Meeting notes (mati sejak awal; kode `services/notes.rs` untuk rekam dan Gemini, `pages/notes.rs`, `poni_core::notes`, sisi app `notes_*` di `app.rs`; di `main` transkripsi dan catatan dibuat Gemini, versi Whisper lokal hanya di branch `whisper`): rekam mic (Windows' default atau dipilih lewat menu di Settings → Meeting notes) + suara PC (WASAPI loopback, kode lama Oyenza dari `e031e17^` dan mic IELTS dari `382c41a^`), bagian WAV 5 menit di `%LOCALAPPDATA%\Hihu\notes`. Setelah Stop ditanya dulu (Write notes / Throw away). Gemini dengan kunci user sendiri (Files API resumable upload + `generateContent` dengan JSON schema; Flash/Flash-Lite/Pro, Flash-Lite saat model sibuk; catatan Indonesia/Inggris), kunci DPAPI di `%LOCALAPPDATA%\Hihu\gemini.key`; upload dihapus setelah selesai; catatan Markdown di `Documents\Hihu Island\Notes`, daftar catatan terakhir di halaman Notes (buka, atau ke Recycle Bin). Maks 2 jam.

### Settings, data, backup
- Jendela Settings: sidebar ISLAND / FEATURES, ketik apa saja untuk mencari (`settings_window::search`: baris yang cocok saja, seluruh section kalau hanya namanya yang cocok; Esc menghapus pencarian dulu; jendela mengambil keyboard saat dibuka lewat `AttachThreadInput`, karena island tidak pernah aktif), dropdown (`Ctl::Menu`, menu Win32 `tray::pick`) untuk pilihan panjang seperti mic.
- Backup (Settings → About): Export ke `Documents\Hihu Island\Backups\Hihu backup YYYY-MM-DD.json` (settings + data.json, `poni_core::backup`); Import memakai backup terbaru di folder itu, ditekan dua kali. Kunci DPAPI (Gemini, Apple Music) tidak ikut.

Sudah dihapus (selesai 22 Nov 2026, satu commit per fitur di `main`, `git log 1790ee2..ba747ac`):
- Stocks, Caffeine, Health, IELTS, AI usage (termasuk crate `studio-usage`), Screen recorder (Record), System.
- Meeting notes versi Oyenza (dikirim ke server Oyenza) juga dihapus 22 Nov, lalu dibuat ulang 23–24 Nov dengan Gemini dan kunci user sendiri (`cea8782`..`01b42ec`); itu yang ada sekarang (lihat Add-on lain).
- Show over games, beserta pembaca CPU/GPU (`sysmon`, `psu`) dan penghitung frame.
- Tab Oyenza, login dan sign-in, notifikasi uang dan tagihan, Studio Pro (`Addon::pro`), dan bagian Today yang butuh login.
- Updater ke studio.oyenza.com. Update Hihu cukup dengan build ulang.
- Downloader (yt-dlp) beserta halaman Downloads dan pill download (dihapus 23 Nov 2026; user sudah punya app downloader sendiri). Tool lama di `%LOCALAPPDATA%\Hihu\addons\downloader` dihapus sekali saat start.
- Phone drop (kirim/terima file dengan HP: QR di Wi-Fi dan HP berpasangan lewat drop.oyenza.com) beserta folder `server/` (dihapus 14 Des 2026; rak Shelf tetap). File `paired-phones.bin` sisa copy lama dihapus sekali saat start.
- Ukuran poni.exe: 9,55 MB (sebelum Stocks) → 6,61 MB.
- Kalau butuh kode yang sudah dihapus, ambil dari commit sebelum penghapusannya, contoh `git show 0800e50^:crates/poni/src/pages/health.rs` (Health dihapus di `0800e50`).

Sisa brand Oyenza/Oyen di app sudah dibersihkan (`2e062b5`): tema Oyen, `oyen::app_icon` diganti ikon Hihu (`logo.rs`), `docs/brand`, `res/poni.ico`, User-Agent, README dan PRIVACY. Tools rilis, website, CI, installer dan aset brand Oyenza juga sudah dihapus (23 Nov 2026); yang tersisa: `site/places` (data kota dunia, dipakai tes sholat dan dibaca app dari GitHub, lihat di bawah), komentar kode yang menyebut asal kode, dan ARCHITECTURE.md.

Fork ini masih memakai server Oyenza: `quran.oyenza.com` (link). Sejak 11 Des 2026 file add-on diambil dulu dari release fork ini sendiri (`addon-sholat-3`, `addon-ja-1` di `Dapirz/oyen-aja`, salinan byte-sama), dan kota sholat di luar Indonesia dari `raw.githubusercontent.com/Dapirz/oyen-aja/main/site/places/1/`; Oyenza (`lucacadalora/oyenza-studio`, `studio.oyenza.com/places`) hanya cadangan (`poni_core::addons::RELEASES`, `world::BASE_URLS`). Jadi repo harus tetap publik, `site/places/1` jangan dipindah, dan add-on dengan `tag` baru perlu release baru di fork ini dengan file yang sama.

Identitas sendiri sudah selesai (`1790ee2`): nama app Hihu Island, ikon, folder data, mutex, kelas window, Run value dan uninstall key baru.

Nanti (belum dikerjakan):
- Libur nasional 2028: setelah SKB 3 Menteri 2028 terbit (biasanya September 2027, di setneg.go.id), tambahkan tanggal libur dan cuti bersama 2028 ke `poni_core::agenda::HOLIDAYS` dan naikkan `LISTED_UNTIL`. Ulangi tiap tahun. Sebelum itu, 2028 hanya punya tanggal tetap (1 Jan, 1 Mei, 1 Jun, 17 Agu, 25 Des).
- Glass saat musik jalan sudah dihemat (`git log -1 --grep Glass`): salinan layar paling banyak 30x/detik, 10x saat tidak berubah. Ukuran 22 Nov 2026 (144 Hz, 60 fps, Mcycles/s): Glass 1137 -> 390, Classic sekitar 330. Sisa biaya per frame (~1,8 juta siklus) adalah Direct2D draw + present, sama di semua tema; yang bisa menekannya hanya setting Frame rate. Ukur dengan `tools\measure_cpu.ps1`.
- RAM: ukur private working set (kolom Memory di Task Manager), bukan working set yang ikut menghitung DLL bersama. 23 Nov 2026, Classic, baru dibuka: private working set 23,8 MB (working set 87 MB, private bytes 74 MB). Sudah masuk target 15–30 MB; jaga supaya tetap di situ. 24 Nov 2026 (Smoke, add-on Screen time + Sholat nyala, semua fitur Pop-ups dan Notifications nyala): private working set 24,2–24,3 MB; CPU saat diam 2 Mcycles/s (0,07 % satu core), saat musik 60 fps 391 Mcycles/s (thread `main` ~203 + driver grafis ~190; fitur lain masing-masing < 0,5). 24 Nov 2026 sore, musik dari Brave main: private working set 25,6 MB, CPU 421 Mcycles/s. 24 Nov 2026 malam (kalender, Ramadan mode, pemilih tanggal Tasks, task berulang; hihu.exe 7,83 MB), baru dibuka tanpa musik: private working set 20,7 MB, CPU diam ~2 Mcycles/s (thread `main` 0,12); 25 dtk pertama setelah start masih ~50. 25 Nov 2026 (hihu.exe 7,89 MB, Smoke, musik di-pause): baru dibuka 20,7 MB, setelah 40 menit diam 16,1 MB, CPU diam ~2,7 Mcycles/s; biaya start sekali ~1.300 Mcycles, semuanya dalam 0,5 dtk pertama (thread `main` ~780: jendela, GPU, font, frame pertama), lonjakan 25 dtk yang dulu sudah tidak ada. Musik 60 fps ~350–400 Mcycles/s; sejak `42bc5d3` GPU DWM saat musik 0,86 -> 0,50 %. Ukur per thread dengan `QueryThreadCycleTime` + `GetThreadDescription`.

Tidak dibuat: radio.

## Aturan kerja

- Target RAM sedekat mungkin dengan 15–30 MB (Oyenza resmi sekitar 30–60 MB). Jangan tambah WebView atau dependency berat.
- Satu perubahan per branch. Setelah edit selalu `cargo build -p poni --release` (toolchain MSVC).
- Jangan hapus LICENSE, THIRD-PARTY-NOTICES.txt atau credit pembuat asli (MIT).
- Jangan pakai nama, ikon atau aset Poni, ReyLand, Nusa, maupun brand Oyenza/Oyen (lihat README bagian License).
- Tes setiap perubahan: click-through di sekitar notch, animasi hover mulus, kontrol media SMTC.
- Kode Mac dihapus pada 11 Des 2026: Hihu hanya untuk Windows.

## Cara kerja yang sudah dipakai

- Nama branch `remove-<fitur>` atau `<topik>`. Setelah dites, merge ke `main` dengan `--ff-only` lalu hapus branch-nya. Push ke `origin` hanya setelah ditanyakan ke user.
- Pesan commit dalam bahasa Inggris, gaya repo: apa yang hilang atau berubah, apa yang tetap jalan untuk file settings atau data lama, lalu baris `Cost:` (ukuran hihu.exe sebelum → sesudah, dan apa yang berubah saat diam).
- Sebelum commit: `cargo build -p poni --release` tanpa warning (sejak 25 Nov 2026 build bersih, 0 warning), lalu `cargo test --workspace --release`.
- Copy harian ada di `%LOCALAPPDATA%\Programs\Hihu\hihu.exe` (sejak 25 Nov 2026), terpisah dari build: Start with Windows dan paket identitas (Notifications) menunjuk ke sana. Pasang/perbarui setelah merge dengan `tools\install.ps1` (`-Identity` hanya pertama kali atau kalau foldernya pindah); tanya user dulu sebelum memperbarui copy harian. `autostart::refresh_path` hanya mengarahkan ulang Run value yang exe-nya sudah tidak ada, jadi build tes dari `target\release` tidak mengambil alihnya. Build tes tidak punya identitas, jadi Notifications tidak jalan di sana; hanya satu Hihu bisa jalan sekaligus (mutex), jadi tutup copy harian dulu untuk tes, lalu jalankan lagi.
- Tutup Hihu dengan `WM_CLOSE` ke jendela kelas `Hihu.Island` (sama dengan Quit), jangan `Stop-Process`: kalau dimatikan paksa, banner notifikasi Windows dan bar volume/brightness tidak dikembalikan, jadi selama Hihu mati notifikasi hanya berbunyi tanpa pop-up.
- File di repo memakai CRLF. Skrip edit harus mempertahankan CRLF, atau keluarkan file dari working copy lalu `git checkout` lagi setelah commit.

