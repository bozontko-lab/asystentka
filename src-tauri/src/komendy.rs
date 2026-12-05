//! Komendy wywoływane z frontendu. Wszystkie są `async`, więc działają poza
//! wątkiem głównym; zapis na Dysk czy do vaultu nie blokuje okna.

use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::aplikacja::Aplikacja;
use crate::hub;
use crate::plik_zadan::Klucz;
use crate::rdzen::Migawka;
use crate::ustawienia::{PodpowiedzKreatora, Ustawienia};

type Apl<'a> = State<'a, Arc<Aplikacja>>;

#[tauri::command]
pub async fn migawka(apl: Apl<'_>) -> Result<Migawka, String> {
    Ok(apl.migawka())
}

/// Pierwszy rysunek gotowy: rozmiar treści w pikselach logicznych.
#[tauri::command]
pub async fn gotowy(apl: Apl<'_>, szerokosc: f64, wysokosc: f64) -> Result<(), String> {
    apl.inner().gotowy(szerokosc, wysokosc);
    Ok(())
}

#[tauri::command]
pub async fn dopasuj_okno(apl: Apl<'_>, szerokosc: f64, wysokosc: f64) -> Result<(), String> {
    apl.inner().dopasuj(szerokosc, wysokosc);
    Ok(())
}

/// Mousedown na postaci: od tej chwili przesunięcie okna to ruch użytkownika.
/// Przesunięcia bez kliknięcia (system po zmianie monitorów, zmiana skalowania)
/// nie zmieniają zapisanej pozycji widgetu.
#[tauri::command]
pub async fn przeciagnij(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().przeciagnij()
}

#[tauri::command]
pub async fn rozpocznij(apl: Apl<'_>, projekt: String, zadanie: String) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.rozpocznij(&Klucz { projekt, zadanie }, t))
}

#[tauri::command]
pub async fn pauza(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.pauza(t));
    Ok(())
}

#[tauri::command]
pub async fn wznow(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.wznow(t));
    Ok(())
}

#[tauri::command]
pub async fn zrobione(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.zrobione(t));
    Ok(())
}

#[tauri::command]
pub async fn przerwij(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.przerwij(t));
    Ok(())
}

/// Cofnij w dymku gratulacji: zdejmuje ptaszka i wraca do pracy nad tym samym zadaniem.
#[tauri::command]
pub async fn cofnij(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.cofnij(t));
    Ok(())
}

/// Kliknięcie w dymek gratulacji: dalej, bez czekania na koniec 10 s.
#[tauri::command]
pub async fn dalej_po_gratulacjach(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, _| r.dalej_po_gratulacjach());
    Ok(())
}

/// Odpowiedź na „Jesteś?”: `przerwa = true` odejmuje czas bezczynności.
#[tauri::command]
pub async fn odpowiedz_jestes(apl: Apl<'_>, przerwa: bool) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.odpowiedz_jestes(przerwa, t));
    Ok(())
}

#[tauri::command]
pub async fn wroc_do_listy(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, _| r.wroc_do_listy());
    Ok(())
}

// ---- wybór zadań i plan dnia -----------------------------------------------------

#[tauri::command]
pub async fn przelacz_wybor(apl: Apl<'_>, projekt: String, zadanie: String) -> Result<(), String> {
    apl.inner().wykonaj(|r, _| r.przelacz_wybor(&Klucz { projekt, zadanie }));
    Ok(())
}

#[tauri::command]
pub async fn zatwierdz_wybor(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.zatwierdz_wybor(t));
    Ok(())
}

#[tauri::command]
pub async fn anuluj_wybor(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, _| r.anuluj_wybor());
    Ok(())
}

/// „Zmień plan” i „Dodaj z listy”: ten sam wybór zadań, z planem na dziś jako punktem wyjścia.
#[tauri::command]
pub async fn zmien_plan(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, _| r.otworz_wybor());
    Ok(())
}

#[tauri::command]
pub async fn dodaj_zadanie(apl: Apl<'_>, nazwa: String, szac_min: Option<u32>, projekt: String) -> Result<(), String> {
    apl.inner().wykonaj(|r, _| r.dodaj_zadanie(&nazwa, szac_min, &projekt))
}

// ---- kreator, ustawienia i okno -----------------------------------------------

#[tauri::command]
pub async fn kreator_dane(apl: Apl<'_>) -> Result<PodpowiedzKreatora, String> {
    Ok(apl.podpowiedz_kreatora())
}

/// Kreator skończony: zapisuje ustawienia, w razie potrzeby tworzy plik zadań
/// z szablonu i otwiera go w Obsidianie.
#[tauri::command]
pub async fn kreator_zakoncz(apl: Apl<'_>, ustawienia: Ustawienia, utworz_plik: bool) -> Result<(), String> {
    apl.inner().zakoncz_kreator(ustawienia, utworz_plik)
}

#[tauri::command]
pub async fn ustawienia_pobierz(apl: Apl<'_>) -> Result<Ustawienia, String> {
    Ok(apl.ustawienia_biezace())
}

#[tauri::command]
pub async fn ustawienia_zapisz(apl: Apl<'_>, ustawienia: Ustawienia) -> Result<(), String> {
    apl.inner().zapisz_ustawienia(ustawienia)
}

#[tauri::command]
pub async fn otworz_ustawienia(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().otworz_okno_ustawien();
    Ok(())
}

/// Czy pod tą ścieżką jest plik; kreator odróżnia nowy plik od istniejącego.
/// Pole skrótu w ustawieniach: czy ta kombinacja jest dozwolona i wolna.
/// Zwraca zapis kanoniczny albo komunikat dla użytkownika.
#[tauri::command]
pub async fn skrot_sprawdz(apl: Apl<'_>, skrot: String) -> Result<String, String> {
    apl.inner().sprawdz_skrot(&skrot)
}

/// Pole skrótu zaczyna (`true`) i kończy (`false`) nagrywanie kombinacji.
#[tauri::command]
pub async fn skrot_wstrzymaj(apl: Apl<'_>, wstrzymaj: bool) -> Result<(), String> {
    apl.inner().skrot_wstrzymaj(wstrzymaj);
    Ok(())
}

#[tauri::command]
pub async fn plik_istnieje(sciezka: String) -> Result<bool, String> {
    Ok(istnieje_plik(&sciezka))
}

/// Ścieżka czytana tak samo jak w ustawieniach: z rozwiniętymi zmiennymi, np. `%USERPROFILE%`.
fn istnieje_plik(sciezka: &str) -> bool {
    crate::ustawienia::sciezka(sciezka).is_some_and(|p| p.is_file())
}

#[tauri::command]
pub async fn ustaw_fokus(apl: Apl<'_>, wlacz: bool) -> Result<(), String> {
    apl.inner().ustaw_fokus(wlacz);
    Ok(())
}

fn katalog_startowy(start: Option<&str>) -> Option<std::path::PathBuf> {
    let sciezka = crate::ustawienia::sciezka(start?)?;
    if sciezka.is_dir() {
        Some(sciezka)
    } else {
        sciezka.parent().filter(|p| p.is_dir()).map(std::path::Path::to_path_buf)
    }
}

#[tauri::command]
pub async fn wybierz_plik(
    app: AppHandle,
    okno: WebviewWindow,
    start: Option<String>,
) -> Result<Option<String>, String> {
    let mut dialog =
        app.dialog().file().set_title("Wskaż plik zadań").add_filter("Markdown", &["md"]).set_parent(&okno);
    if let Some(katalog) = katalog_startowy(start.as_deref()) {
        dialog = dialog.set_directory(katalog);
    }
    Ok(dialog.blocking_pick_file().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn wybierz_folder(
    app: AppHandle,
    okno: WebviewWindow,
    start: Option<String>,
    tytul: Option<String>,
) -> Result<Option<String>, String> {
    let mut dialog = app.dialog().file().set_title(tytul.as_deref().unwrap_or("Wskaż folder")).set_parent(&okno);
    if let Some(katalog) = katalog_startowy(start.as_deref()) {
        dialog = dialog.set_directory(katalog);
    }
    Ok(dialog.blocking_pick_folder().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned()))
}

// ---- koniec dnia -------------------------------------------------------------------

/// „Koniec pracy na dziś”: podsumowanie dnia z reakcją.
#[tauri::command]
pub async fn koniec_pracy(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.koniec_pracy(t));
    Ok(())
}

#[tauri::command]
pub async fn do_jutra(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.do_jutra(t));
    Ok(())
}

#[tauri::command]
pub async fn wroc_do_pracy(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| r.wroc_do_pracy(t));
    Ok(())
}

#[tauri::command]
pub async fn dalej_po_wczoraju(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().wykonaj(|r, _| r.dalej_po_wczoraju());
    Ok(())
}

// ---- dźwięk skupienia -------------------------------------------------------------

/// Etykieta „♪ 40 Hz” w panelu Pracy: włącza i wyłącza dźwięk.
#[tauri::command]
pub async fn przelacz_dzwiek(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().przelacz_dzwiek();
    Ok(())
}

/// „Odsłuchaj” w ustawieniach: 5 s na poziomie z suwaka (0 do 100). Odrzuca komunikatem,
/// gdy nie ma urządzenia audio albo działa OBS.
#[tauri::command]
pub async fn dzwiek_odsluch(apl: Apl<'_>, poziom: u8) -> Result<(), String> {
    let apl = std::sync::Arc::clone(apl.inner());
    // Otwarcie urządzenia audio może chwilę potrwać, więc poza wątkami obsługi komend.
    tauri::async_runtime::spawn_blocking(move || apl.odsluchaj_dzwiek(poziom)).await.map_err(|e| e.to_string())?
}

/// Prawy przycisk na postaci albo panelu.
#[tauri::command]
pub async fn menu_kontekstowe(apl: Apl<'_>) -> Result<(), String> {
    apl.inner().menu_kontekstowe();
    Ok(())
}

// ---- okno Hubu (etap 3) ----------------------------------------------------------
// Pliki vaulta dla Hubu: ścieżki względne z ukośnikami, zawsze wewnątrz vaulta z pliku zadań.

/// Start okna Hubu: folder Hubu w vaulcie, imię do `input` (jak w notatce HQ) albo powód,
/// dla którego Hub nie może ruszyć.
#[derive(Serialize)]
pub struct StartHubu {
    folder: &'static str,
    imie: String,
    blad: Option<String>,
}

#[tauri::command]
pub async fn hub_start(apl: Apl<'_>) -> Result<StartHubu, String> {
    let imie = apl.ustawienia_biezace().imie;
    let blad = match apl.vault() {
        Ok(korzen) if !korzen.join(hub::FOLDER_HUBU).join("view.js").is_file() => Some(format!(
            "W vaulcie {} nie ma pliku {}/view.js. Okno Hubu wczytuje ten sam plik, co notatka HQ w Obsidianie.",
            korzen.display(),
            hub::FOLDER_HUBU
        )),
        Ok(_) => None,
        Err(e) => Some(e),
    };
    Ok(StartHubu { folder: hub::FOLDER_HUBU, imie, blad })
}

#[tauri::command]
pub async fn hub_skan(apl: Apl<'_>) -> Result<hub::Skan, String> {
    let korzen = apl.vault()?;
    tauri::async_runtime::spawn_blocking(move || {
        hub::skanuj(&korzen).map_err(|e| format!("nie mogę przejrzeć vaulta: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Treści plików w kolejności ścieżek; `null` dla pliku, którego nie ma albo nie da się przeczytać.
#[tauri::command]
pub async fn hub_czytaj(apl: Apl<'_>, sciezki: Vec<String>) -> Result<Vec<Option<String>>, String> {
    let korzen = apl.vault()?;
    tauri::async_runtime::spawn_blocking(move || {
        sciezki
            .iter()
            .map(|s| {
                hub::czytaj(&korzen, s).unwrap_or_else(|e| {
                    log::warn!("Hub nie przeczytał pliku: {e}");
                    None
                })
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Zapis notatki tylko wtedy, gdy ma wciąż treść `oczekiwany`: „zapisano”, „bez_zmian” albo „konflikt”.
#[tauri::command]
pub async fn hub_zapisz(apl: Apl<'_>, sciezka: String, oczekiwany: String, nowy: String) -> Result<hub::Zapis, String> {
    apl.inner().zapisz_w_hubie(&sciezka, &oczekiwany, &nowy)
}

#[tauri::command]
pub async fn hub_utworz(apl: Apl<'_>, sciezka: String, tresc: String) -> Result<(), String> {
    hub::utworz(&apl.vault()?, &sciezka, &tresc)
}

#[tauri::command]
pub async fn hub_utworz_folder(apl: Apl<'_>, sciezka: String) -> Result<(), String> {
    hub::utworz_folder(&apl.vault()?, &sciezka)
}

#[tauri::command]
pub async fn hub_przenies(apl: Apl<'_>, z: String, cel: String) -> Result<(), String> {
    hub::przenies(&apl.vault()?, &z, &cel)
}

/// Obrazek z vaulta jako bajty (w oknie: `ArrayBuffer`).
#[tauri::command]
pub async fn hub_zasob(apl: Apl<'_>, sciezka: String) -> Result<tauri::ipc::Response, String> {
    hub::obrazek(&apl.vault()?, &sciezka).map(tauri::ipc::Response::new)
}

/// Link z Hubu: notatkę albo inny plik vaulta (np. bank pomysłów `.base`) otwiera Obsidian.
#[tauri::command]
pub async fn hub_otworz(apl: Apl<'_>, sciezka: String) -> Result<(), String> {
    let plik = hub::w_vaulcie(&apl.vault()?, &sciezka)?;
    if !plik.is_file() {
        return Err(format!("nie ma pliku {sciezka}"));
    }
    if crate::ustawienia::to_plik_markdown(&plik) {
        apl.otworz_plik(&plik);
        Ok(())
    } else {
        apl.otworz_w_obsidianie(&plik)
    }
}

/// Adres z Hubu (np. arkusz CRM) otwiera przeglądarka; aplikacja sama niczego nie pobiera.
#[tauri::command]
pub async fn hub_otworz_adres(app: AppHandle, adres: String) -> Result<(), String> {
    if !hub::adres_zewnetrzny(&adres) {
        return Err(format!("Hub otwiera tylko adresy http(s) i mailto, a nie {adres}"));
    }
    app.opener().open_url(adres, None::<&str>).map_err(|e| e.to_string())
}

/// ▶ przy zadaniu w Hubie: licznik na tym zadaniu. `przelacz`: inne trwające zadanie
/// najpierw się kończy, jak po Przerwij (Hub pyta o to wcześniej).
#[tauri::command]
pub async fn hub_rozpocznij(apl: Apl<'_>, projekt: String, zadanie: String, przelacz: bool) -> Result<(), String> {
    apl.inner().wykonaj(|r, t| {
        // Zadanie dopisane chwilę temu w Hubie: plik czytany od razu, bez czekania na obserwatora.
        r.odswiez_zadania();
        r.rozpocznij_z_hubu(&Klucz { projekt, zadanie }, przelacz, t)
    })
}

/// Czas zrobiony bez licznika, z Hubu: `dzien` to `RRRR-MM-DD` (dziś albo wcześniej).
#[tauri::command]
pub async fn hub_dopisz_czas(
    apl: Apl<'_>,
    projekt: String,
    zadanie: String,
    minuty: u32,
    dzien: String,
    zrobione: bool,
    komentarz: String,
) -> Result<(), String> {
    let dzien = chrono::NaiveDate::parse_from_str(&dzien, "%Y-%m-%d").map_err(|_| format!("zła data: {dzien}"))?;
    apl.inner().wykonaj(|r, t| {
        r.odswiez_zadania();
        r.dopisz_czas(&Klucz { projekt, zadanie }, minuty, dzien, zrobione, &komentarz, t)
    })
}

/// Komentarz do trwającej sesji z Hubu (np. przy planowaniu); trafia do jej wpisu w dzienniku.
#[tauri::command]
pub async fn hub_komentarz(apl: Apl<'_>, tekst: String) -> Result<(), String> {
    apl.inner().wykonaj(|r, _| r.ustaw_komentarz(&tekst))
}

/// `dzien.json` Saichan dla Hubu (tylko odczyt).
#[tauri::command]
pub async fn hub_dzien(apl: Apl<'_>) -> Result<Option<String>, String> {
    Ok(apl.dzien_json())
}

#[cfg(test)]
mod testy {
    use super::*;

    #[test]
    fn plik_istnieje_rozwija_zmienne_jak_ustawienia() {
        let katalog = tempfile::tempdir().unwrap();
        std::fs::write(katalog.path().join("Zadania.md"), "").unwrap();
        std::env::set_var("ASYSTENTKA_TEST_KREATOR", katalog.path());
        assert!(istnieje_plik("%ASYSTENTKA_TEST_KREATOR%/Zadania.md"), "%ZMIENNA% jak w Ustawienia::plik_zadan");
        assert!(istnieje_plik(&format!("  {}  ", katalog.path().join("Zadania.md").display())));
        assert!(!istnieje_plik("%ASYSTENTKA_TEST_KREATOR%/Brak.md"));
        assert!(!istnieje_plik("   "));
        assert_eq!(
            katalog_startowy(Some("%ASYSTENTKA_TEST_KREATOR%/Nowy.md")).as_deref(),
            Some(katalog.path()),
            "okno wyboru pliku zaczyna w rozwiniętym folderze"
        );
    }
}
