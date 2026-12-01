//! Hub vaulta w oknie aplikacji (etap 3). Okno wczytuje `view.js` i `view.css` z folderu
//! Hubu w vaulcie i działa na tych samych notatkach, co Hub w Obsidianie, ale bez Obsidiana.
//! Ten moduł obsługuje pliki vaulta dla okna: odnajduje vault, przegląda go, czyta notatki
//! i zapisuje je tak jak plik zadań (świeży odczyt, zapis atomowy tylko wtedy, gdy plik jest
//! wciąż taki, z jakiego powstała zmiana, zachowanie BOM i CRLF). Okno, obserwacja vaulta
//! i komendy są w modułach `aplikacja` i `komendy`.

use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::plik_zadan;
use crate::pliki;

/// Folder Hubu w vaulcie: `view.js` i `view.css`, te same, które notatka HQ w Obsidianie
/// wczytuje przez `dv.view("_System/Hub", …)`.
pub const FOLDER_HUBU: &str = "_System/Hub";

/// Najwięcej plików w przeglądzie vaulta: zabezpieczenie przed wskazaniem ogromnego folderu.
const MAKS_PLIKOW: usize = 50_000;
/// Największy plik tekstowy, który czyta Hub.
const MAKS_TEKST: u64 = 10 * 1024 * 1024;
/// Największy obrazek.
const MAKS_OBRAZEK: u64 = 25 * 1024 * 1024;

/// Folder vaulta: najbliższy folder nad plikiem zadań, w którym jest `.obsidian`.
pub fn korzen_vaulta(plik_zadan: &Path) -> Option<PathBuf> {
    plik_zadan.ancestors().skip(1).find(|f| f.join(".obsidian").is_dir()).map(Path::to_path_buf)
}

fn niedozwolona(sciezka: &str) -> String {
    format!("niedozwolona ścieżka w vaulcie: {sciezka}")
}

/// Ścieżka względna z Hubu („1 Projekty/Film/Film.md”, z ukośnikami) w folderze vaulta.
/// Odrzuca ścieżki bezwzględne, dyski, `..`, `.` i ukryte pliki oraz foldery (`.obsidian`,
/// `.trash`): Hub nie ma czego tam szukać.
pub fn w_vaulcie(korzen: &Path, sciezka: &str) -> Result<PathBuf, String> {
    let mut wynik = korzen.to_path_buf();
    let mut czesci = 0;
    for czesc in sciezka.split(['/', '\\']).filter(|c| !c.is_empty()) {
        let zle_znaki = czesc.chars().any(|z| matches!(z, ':' | '*' | '?' | '"' | '<' | '>' | '|') || z.is_control());
        let mut komponenty = Path::new(czesc).components();
        let jedna_nazwa = matches!((komponenty.next(), komponenty.next()), (Some(Component::Normal(_)), None));
        if czesc.starts_with('.') || zle_znaki || !jedna_nazwa {
            return Err(niedozwolona(sciezka));
        }
        wynik.push(czesc);
        czesci += 1;
    }
    if czesci == 0 {
        return Err(niedozwolona(sciezka));
    }
    Ok(wynik)
}

/// Czy zdarzenie z obserwatora dotyczy pliku, którego Hub nie widzi: poza vaultem albo
/// w ukrytym folderze (ustawienia Obsidiana, kosz, pliki tymczasowe zapisu atomowego).
pub fn poza_hubem(sciezka: &Path, korzen: &Path) -> bool {
    match sciezka.strip_prefix(korzen) {
        Ok(wzgledna) => wzgledna.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')),
        Err(_) => true,
    }
}

/// Plik vaulta w przeglądzie: ścieżka względna z ukośnikami, czas zmiany w ms i rozmiar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Wpis {
    pub s: String,
    pub m: u64,
    pub r: u64,
}

#[derive(Debug, Default, Serialize)]
pub struct Skan {
    pub pliki: Vec<Wpis>,
    pub foldery: Vec<String>,
}

/// Przegląd vaulta bez ukrytych folderów i bez dowiązań. Treści nie czyta: okno pobiera
/// tylko nowe i zmienione notatki.
pub fn skanuj(korzen: &Path) -> io::Result<Skan> {
    let mut skan = Skan::default();
    let mut kolejka = vec![(korzen.to_path_buf(), String::new())];
    while let Some((folder, wzgledny)) = kolejka.pop() {
        let wpisy = match fs::read_dir(&folder) {
            Ok(w) => w,
            Err(e) if wzgledny.is_empty() => return Err(e),
            Err(e) => {
                log::warn!("Hub pomija folder {}: {e}", folder.display());
                continue;
            }
        };
        for wpis in wpisy.flatten() {
            let Ok(nazwa) = wpis.file_name().into_string() else { continue };
            if nazwa.starts_with('.') {
                continue;
            }
            let Ok(typ) = wpis.file_type() else { continue };
            let sciezka = if wzgledny.is_empty() { nazwa } else { format!("{wzgledny}/{nazwa}") };
            if typ.is_dir() {
                skan.foldery.push(sciezka.clone());
                kolejka.push((wpis.path(), sciezka));
            } else if typ.is_file() {
                let Ok(meta) = wpis.metadata() else { continue };
                let m = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
                skan.pliki.push(Wpis { s: sciezka, m, r: meta.len() });
                if skan.pliki.len() > MAKS_PLIKOW {
                    return Err(io::Error::other(format!("vault ma ponad {MAKS_PLIKOW} plików")));
                }
            }
        }
    }
    skan.pliki.sort_by(|a, b| a.s.cmp(&b.s));
    skan.foldery.sort();
    Ok(skan)
}

/// Treść pliku tekstowego bez BOM-u. `None`, gdy pliku nie ma albo nie jest w UTF-8.
pub fn czytaj(korzen: &Path, sciezka: &str) -> Result<Option<String>, String> {
    let plik = w_vaulcie(korzen, sciezka)?;
    match fs::metadata(&plik) {
        Ok(m) if m.is_file() && m.len() > MAKS_TEKST => {
            return Err(format!("{sciezka} ma ponad {} MB", MAKS_TEKST / 1024 / 1024));
        }
        Ok(m) if m.is_file() => {}
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{sciezka}: {e}")),
    }
    match plik_zadan::wczytaj(&plik) {
        Ok(odczyt) => Ok(Some(odczyt.tekst)),
        Err(e) if matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::NotFound) => Ok(None),
        Err(e) => Err(format!("{sciezka}: {e}")),
    }
}

/// Wynik zapisu z Hubu. `Konflikt`: plik zmienił się od odczytu, nic nie zapisano.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Zapis {
    Zapisano,
    BezZmian,
    Konflikt,
}

fn tylko_notatka(sciezka: &str) -> Result<(), String> {
    if sciezka.to_lowercase().ends_with(".md") {
        Ok(())
    } else {
        Err(format!("Hub zapisuje tylko notatki .md, a nie {sciezka}"))
    }
}

/// Końce linii nowej treści jak w pliku: gdy plik ma same CRLF, linie dopisane przez Hub
/// z samym LF też dostają CRLF. W pliku z LF albo z mieszanymi końcami nic się nie zmienia.
pub fn konce_linii(nowy: &str, stary: &str) -> String {
    let crlf = stary.matches("\r\n").count();
    if crlf == 0 || crlf != stary.matches('\n').count() {
        return nowy.to_string();
    }
    let mut wynik = String::with_capacity(nowy.len() + nowy.len() / 20);
    let mut poprzedni = '\0';
    for znak in nowy.chars() {
        if znak == '\n' && poprzedni != '\r' {
            wynik.push('\r');
        }
        wynik.push(znak);
        poprzedni = znak;
    }
    wynik
}

/// Zapis notatki z Hubu: tylko wtedy, gdy plik ma wciąż treść `oczekiwany`, czyli tę, z której
/// Hub zrobił `nowy`. Sprawdzenie jest też tuż przed zamianą nazwy (`zapisz_atomowo_bez_zmian`).
/// Z `kopie` (folder, znacznik czasu) dotychczasowa treść trafia najpierw do kopii, jak przy
/// zapisach pliku zadań przez widget.
pub fn zapisz_jesli(
    korzen: &Path,
    sciezka: &str,
    oczekiwany: &str,
    nowy: &str,
    kopie: Option<(&Path, &str)>,
) -> Result<Zapis, String> {
    tylko_notatka(sciezka)?;
    let plik = w_vaulcie(korzen, sciezka)?;
    let odczyt = plik_zadan::wczytaj(&plik).map_err(|e| format!("{sciezka}: {e}"))?;
    if odczyt.tekst != oczekiwany {
        return Ok(Zapis::Konflikt);
    }
    let nowy = konce_linii(nowy, &odczyt.tekst);
    if nowy == odczyt.tekst {
        return Ok(Zapis::BezZmian);
    }
    let stare = odczyt.bajty(&odczyt.tekst);
    if let Some((folder, znacznik)) = kopie {
        if let Err(e) = pliki::odloz_kopie(folder, &plik, &stare, znacznik, pliki::KOPII_MAX) {
            log::warn!("nie mogę odłożyć kopii {} w {}: {e}", plik.display(), folder.display());
        }
    }
    match pliki::zapisz_atomowo_bez_zmian(&plik, &odczyt.bajty(&nowy), &stare) {
        Ok(true) => Ok(Zapis::Zapisano),
        Ok(false) => Ok(Zapis::Konflikt),
        Err(e) => Err(format!("nie mogę zapisać {sciezka}: {e}")),
    }
}

/// Nowa notatka. Istniejącego pliku nie nadpisuje, a folder musi już być (jak w Obsidianie).
pub fn utworz(korzen: &Path, sciezka: &str, tresc: &str) -> Result<(), String> {
    tylko_notatka(sciezka)?;
    let plik = w_vaulcie(korzen, sciezka)?;
    if !plik.parent().is_some_and(Path::is_dir) {
        return Err(format!("nie ma folderu dla {sciezka}"));
    }
    let mut nowy = fs::OpenOptions::new().write(true).create_new(true).open(&plik).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            format!("{sciezka} już istnieje")
        } else {
            format!("nie mogę utworzyć {sciezka}: {e}")
        }
    })?;
    if let Err(e) = nowy.write_all(tresc.as_bytes()).and_then(|()| nowy.sync_all()) {
        drop(nowy);
        let _ = fs::remove_file(&plik);
        return Err(format!("nie mogę zapisać {sciezka}: {e}"));
    }
    Ok(())
}

/// Nowy folder (z brakującymi folderami nad nim). Istniejący to błąd, jak w Obsidianie.
pub fn utworz_folder(korzen: &Path, sciezka: &str) -> Result<(), String> {
    let folder = w_vaulcie(korzen, sciezka)?;
    if folder.exists() {
        return Err(format!("{sciezka} już istnieje"));
    }
    fs::create_dir_all(&folder).map_err(|e| format!("nie mogę utworzyć folderu {sciezka}: {e}"))
}

/// Przeniesienie notatki (np. zlecenia do archiwum). Cel nie może istnieć, a jego folder musi.
/// Linków w innych notatkach nie poprawia: Hub przenosi notatki bez zmiany nazwy, więc linki
/// po nazwie dalej działają.
pub fn przenies(korzen: &Path, z: &str, cel: &str) -> Result<(), String> {
    tylko_notatka(z)?;
    tylko_notatka(cel)?;
    let zrodlo = w_vaulcie(korzen, z)?;
    let docelowy = w_vaulcie(korzen, cel)?;
    if !zrodlo.is_file() {
        return Err(format!("nie ma pliku {z}"));
    }
    if docelowy.exists() {
        return Err(format!("{cel} już istnieje"));
    }
    if !docelowy.parent().is_some_and(Path::is_dir) {
        return Err(format!("nie ma folderu dla {cel}"));
    }
    fs::rename(&zrodlo, &docelowy).map_err(|e| format!("nie mogę przenieść {z}: {e}"))
}

/// Bajty obrazka z vaulta (grafiki Hubu, np. pozy postaci).
pub fn obrazek(korzen: &Path, sciezka: &str) -> Result<Vec<u8>, String> {
    let rozszerzenie =
        Path::new(sciezka).extension().and_then(|r| r.to_str()).map(str::to_lowercase).unwrap_or_default();
    if !matches!(rozszerzenie.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif") {
        return Err(format!("{sciezka} nie jest obrazkiem"));
    }
    let plik = w_vaulcie(korzen, sciezka)?;
    let meta = fs::metadata(&plik).map_err(|e| format!("{sciezka}: {e}"))?;
    if meta.len() > MAKS_OBRAZEK {
        return Err(format!("{sciezka} ma ponad {} MB", MAKS_OBRAZEK / 1024 / 1024));
    }
    fs::read(&plik).map_err(|e| format!("{sciezka}: {e}"))
}

/// Adres, który Hub może otworzyć w przeglądarce: tylko http(s) i poczta.
pub fn adres_zewnetrzny(adres: &str) -> bool {
    let a = adres.trim().to_ascii_lowercase();
    (a.starts_with("https://") || a.starts_with("http://") || a.starts_with("mailto:"))
        && !adres.chars().any(char::is_control)
}

// ---- położenie okna ----------------------------------------------------------------------

/// Lewy górny róg okna i rozmiar wnętrza w pikselach ekranu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Polozenie {
    pub x: i32,
    pub y: i32,
    pub szer: u32,
    pub wys: u32,
}

/// Okno Hubu w `okno_hubu.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StanOkna {
    /// Okno było otwarte, gdy aplikacja się zamykała: przy starcie otwiera się samo.
    pub otwarte: bool,
    /// Ostatnie położenie bez maksymalizacji.
    pub polozenie: Option<Polozenie>,
    pub zmaksymalizowane: bool,
}

/// Czy okno w tym położeniu da się chwycić: pas pod jego górną krawędzią leży na którymś
/// monitorze na co najmniej 100 px. Po odłączeniu monitora okno wraca na środek ekranu.
pub fn na_ekranie(okno: &Polozenie, monitory: &[Polozenie]) -> bool {
    let lewo = i64::from(okno.x);
    let prawo = lewo + i64::from(okno.szer);
    let pas = i64::from(okno.y) + 16;
    monitory.iter().any(|m| {
        let (m_lewo, m_gora) = (i64::from(m.x), i64::from(m.y));
        let (m_prawo, m_dol) = (m_lewo + i64::from(m.szer), m_gora + i64::from(m.wys));
        pas >= m_gora && pas < m_dol && prawo.min(m_prawo) - lewo.max(m_lewo) >= 100
    })
}

#[cfg(test)]
mod testy {
    use super::*;

    fn vault() -> (tempfile::TempDir, PathBuf) {
        let katalog = tempfile::tempdir().unwrap();
        let korzen = katalog.path().join("Vault");
        fs::create_dir_all(korzen.join(".obsidian")).unwrap();
        fs::create_dir_all(korzen.join("1 Projekty/Film 01")).unwrap();
        fs::create_dir_all(korzen.join("_System/Hub")).unwrap();
        fs::write(korzen.join("Zadania.md"), "## A\n- [ ] x\n").unwrap();
        fs::write(korzen.join("1 Projekty/Film 01/Film 01.md"), "---\nstatus: pomysł\n---\n").unwrap();
        fs::write(korzen.join("_System/Hub/view.js"), "// Hub").unwrap();
        fs::write(korzen.join(".obsidian/workspace.json"), "{}").unwrap();
        (katalog, korzen)
    }

    #[test]
    fn vault_to_najblizszy_folder_z_obsidianem_nad_plikiem_zadan() {
        let (_k, korzen) = vault();
        fs::create_dir_all(korzen.join("2 Obszary/Praca")).unwrap();
        let zadania = korzen.join("2 Obszary/Praca/Zadania.md");
        assert_eq!(korzen_vaulta(&zadania), Some(korzen.clone()));
        assert_eq!(korzen_vaulta(&korzen.join("Zadania.md")), Some(korzen.clone()));
        let obok = tempfile::tempdir().unwrap();
        assert_eq!(korzen_vaulta(&obok.path().join("Zadania.md")), None);
    }

    #[test]
    fn sciezki_tylko_wewnatrz_vaulta_i_bez_ukrytych_folderow() {
        let korzen = Path::new("vault");
        assert_eq!(
            w_vaulcie(korzen, "1 Projekty/Film 01/Film 01.md").unwrap(),
            korzen.join("1 Projekty/Film 01/Film 01.md")
        );
        assert_eq!(w_vaulcie(korzen, "/Zadania.md").unwrap(), korzen.join("Zadania.md"));
        assert_eq!(w_vaulcie(korzen, "1 Projekty\\Strona.md").unwrap(), korzen.join("1 Projekty").join("Strona.md"));
        for zla in [
            "",
            "/",
            "../poza.md",
            "a/../../b.md",
            "./a.md",
            ".obsidian/app.json",
            "a/.trash/b.md",
            "C:/Windows/x.md",
            "a:b.md",
            "a/b?.md",
        ] {
            assert!(w_vaulcie(korzen, zla).is_err(), "{zla}");
        }
    }

    #[test]
    fn przeglad_pomija_ukryte_foldery_i_podaje_czas_oraz_rozmiar() {
        let (_k, korzen) = vault();
        fs::write(korzen.join(".Zadania.md.123.0.tmp"), "tymczasowy").unwrap();
        let skan = skanuj(&korzen).unwrap();
        let sciezki: Vec<&str> = skan.pliki.iter().map(|w| w.s.as_str()).collect();
        assert_eq!(sciezki, ["1 Projekty/Film 01/Film 01.md", "Zadania.md", "_System/Hub/view.js"]);
        assert_eq!(skan.foldery, ["1 Projekty", "1 Projekty/Film 01", "_System", "_System/Hub"]);
        let zadania = &skan.pliki[1];
        assert_eq!(zadania.r, 13);
        assert!(zadania.m > 0);
        assert!(skanuj(&korzen.join("brak")).is_err());
    }

    #[test]
    fn odczyt_bez_bomu_a_brak_pliku_albo_nie_utf8_to_nic() {
        let (_k, korzen) = vault();
        fs::write(korzen.join("Bom.md"), b"\xEF\xBB\xBF# Tytu\xC5\x82").unwrap();
        fs::write(korzen.join("Zle.md"), b"\xFF\xFE").unwrap();
        assert_eq!(czytaj(&korzen, "Bom.md").unwrap().as_deref(), Some("# Tytuł"));
        assert_eq!(czytaj(&korzen, "Brak.md").unwrap(), None);
        assert_eq!(czytaj(&korzen, "Zle.md").unwrap(), None);
        assert_eq!(czytaj(&korzen, "1 Projekty").unwrap(), None);
        assert!(czytaj(&korzen, "../poza.md").is_err());
    }

    #[test]
    fn zapis_tylko_na_niezmienionym_pliku_z_bomem_crlf_i_kopia() {
        let (_k, korzen) = vault();
        let plik = korzen.join("Crlf.md");
        fs::write(&plik, b"\xEF\xBB\xBF## A\r\n- [ ] x\r\n").unwrap();
        let kopie = korzen.parent().unwrap().join("kopie");
        let stary = "## A\r\n- [ ] x\r\n";
        // ktoś zmienił plik po odczycie Hubu: nic się nie zapisuje
        assert_eq!(zapisz_jesli(&korzen, "Crlf.md", "## A\n", "x", None), Ok(Zapis::Konflikt));
        assert_eq!(zapisz_jesli(&korzen, "Crlf.md", stary, stary, None), Ok(Zapis::BezZmian));
        let nowy = "## A\r\n- [ ] x\r\n- [ ] nowe\n";
        assert_eq!(
            zapisz_jesli(&korzen, "Crlf.md", stary, nowy, Some((&kopie, "20261201-120000"))),
            Ok(Zapis::Zapisano)
        );
        assert_eq!(fs::read(&plik).unwrap(), b"\xEF\xBB\xBF## A\r\n- [ ] x\r\n- [ ] nowe\r\n");
        let odlozone: Vec<_> = fs::read_dir(&kopie).unwrap().flatten().map(|w| fs::read(w.path()).unwrap()).collect();
        assert_eq!(odlozone, [b"\xEF\xBB\xBF## A\r\n- [ ] x\r\n".to_vec()]);
        assert!(zapisz_jesli(&korzen, "_System/Hub/view.js", "// Hub", "zmiana", None).is_err(), "tylko notatki");
        assert!(zapisz_jesli(&korzen, "Brak.md", "", "x", None).is_err());
    }

    #[test]
    fn konce_linii_jak_w_pliku() {
        assert_eq!(konce_linii("a\nb\r\nc\n", "x\r\ny\r\n"), "a\r\nb\r\nc\r\n");
        assert_eq!(konce_linii("a\nb\n", "x\ny\n"), "a\nb\n");
        assert_eq!(konce_linii("a\nb\n", "x\r\ny\n"), "a\nb\n", "mieszane końce zostają, jak są");
        assert_eq!(konce_linii("a\nb", "jedna linia"), "a\nb");
    }

    #[test]
    fn nowa_notatka_folder_i_przeniesienie_nie_nadpisuja_niczego() {
        let (_k, korzen) = vault();
        utworz(&korzen, "1 Projekty/Nowa.md", "# Nowa").unwrap();
        assert_eq!(fs::read_to_string(korzen.join("1 Projekty/Nowa.md")).unwrap(), "# Nowa");
        assert!(utworz(&korzen, "1 Projekty/Nowa.md", "inna").unwrap_err().contains("już istnieje"));
        assert_eq!(fs::read_to_string(korzen.join("1 Projekty/Nowa.md")).unwrap(), "# Nowa");
        assert!(utworz(&korzen, "Brak/Nowa.md", "x").is_err(), "folder musi istnieć");
        assert!(utworz(&korzen, "skrypt.js", "x").is_err());

        utworz_folder(&korzen, "4 Archiwum/Zlecenia").unwrap();
        assert!(korzen.join("4 Archiwum/Zlecenia").is_dir());
        assert!(utworz_folder(&korzen, "4 Archiwum").is_err());

        przenies(&korzen, "1 Projekty/Nowa.md", "4 Archiwum/Zlecenia/Nowa.md").unwrap();
        assert!(!korzen.join("1 Projekty/Nowa.md").exists());
        assert!(korzen.join("4 Archiwum/Zlecenia/Nowa.md").is_file());
        assert!(przenies(&korzen, "Zadania.md", "4 Archiwum/Zlecenia/Nowa.md").unwrap_err().contains("już istnieje"));
        assert!(przenies(&korzen, "Zadania.md", "Brak/Zadania.md").is_err());
        assert!(korzen.join("Zadania.md").is_file());
    }

    #[test]
    fn obrazki_i_adresy() {
        let (_k, korzen) = vault();
        fs::write(korzen.join("_System/Hub/poza.png"), [137u8, 80, 78, 71]).unwrap();
        assert_eq!(obrazek(&korzen, "_System/Hub/poza.png").unwrap(), [137, 80, 78, 71]);
        assert!(obrazek(&korzen, "Zadania.md").is_err());
        assert!(obrazek(&korzen, "brak.png").is_err());
        assert!(adres_zewnetrzny("https://docs.google.com/spreadsheets/d/x"));
        assert!(adres_zewnetrzny("mailto:a@b.pl"));
        for zly in ["file:///C:/x", "javascript:alert(1)", "obsidian://open", "https://a\n.pl", "C:\\x.exe"] {
            assert!(!adres_zewnetrzny(zly), "{zly}");
        }
    }

    #[test]
    fn zdarzenia_z_ukrytych_folderow_i_spoza_vaulta_nie_odswiezaja_hubu() {
        let korzen = Path::new("vault");
        assert!(!poza_hubem(&korzen.join("Zadania.md"), korzen));
        assert!(!poza_hubem(&korzen.join("_System/Hub/view.js"), korzen));
        assert!(poza_hubem(&korzen.join(".obsidian/workspace.json"), korzen));
        assert!(poza_hubem(&korzen.join("1 Projekty/.Film.md.1.0.tmp"), korzen));
        assert!(poza_hubem(Path::new("inny/Zadania.md"), korzen));
    }

    #[test]
    fn okno_wraca_na_srodek_gdy_jego_monitora_juz_nie_ma() {
        let glowny = Polozenie { x: 0, y: 0, szer: 1920, wys: 1080 };
        let drugi = Polozenie { x: 1920, y: -200, szer: 2560, wys: 1440 };
        let na_drugim = Polozenie { x: 2000, y: 0, szer: 1400, wys: 900 };
        assert!(na_ekranie(&na_drugim, &[glowny, drugi]));
        assert!(!na_ekranie(&na_drugim, &[glowny]), "drugi monitor odłączony");
        let wystaje = Polozenie { x: 1850, y: 100, szer: 1200, wys: 800 };
        assert!(!na_ekranie(&wystaje, &[glowny]), "tylko 70 px paska tytułu na ekranie");
        assert!(!na_ekranie(&Polozenie { x: 100, y: -500, szer: 800, wys: 600 }, &[glowny]));
        let stan: StanOkna = serde_json::from_str(r#"{"otwarte":true}"#).unwrap();
        assert_eq!(stan, StanOkna { otwarte: true, polozenie: None, zmaksymalizowane: false });
    }
}
