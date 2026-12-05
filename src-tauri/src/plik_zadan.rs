//! Plik zadań `Zadania.md` (SPEC.md, B3). Ty dopisujesz w nim zadania i
//! szacunki, a widget dopisuje czas, ptaszka i datę ukończenia.
//!
//! Plik jest też notatką w Obsidianie, więc widget zmienia w nim jedną linię
//! naraz, czyta plik od nowa tuż przed zapisem i nie rusza reszty: końców
//! linii, BOM-u ani niczego, czego nie rozumie.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use chrono::NaiveDate;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::czas;
use crate::pliki;

pub const BEZ_PROJEKTU: &str = "Bez projektu";
pub const INBOX: &str = "Inbox";

/// Zadanie rozpoznaje para: projekt i tekst linii bez pól (SPEC.md, B3).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Klucz {
    pub projekt: String,
    pub zadanie: String,
}

impl Klucz {
    pub fn new(projekt: &str, zadanie: &str) -> Klucz {
        Klucz { projekt: projekt.to_string(), zadanie: zadanie.to_string() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Zadanie {
    pub klucz: Klucz,
    pub zrobione: bool,
    pub szac_min: Option<u32>,
    /// Łączny czas ze wszystkich dni, dopisywany przez widget.
    pub czas_min: u32,
    pub termin: Option<NaiveDate>,
    /// Numer linii w pliku (od 0).
    pub linia: usize,
    /// Zadanie cykliczne (`[cykl:: …]`, np. planowanie): co dzień w porannym wyborze, a „Zrobione”
    /// zamyka tylko sesję, bez ptaszka w pliku.
    pub cykliczne: bool,
}

impl Zadanie {
    /// „W toku” to otwarte zadanie z czasem większym od zera, bez osobnego statusu.
    pub fn w_toku(&self) -> bool {
        !self.zrobione && self.czas_min > 0
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlikZadan {
    pub zadania: Vec<Zadanie>,
    /// Nagłówki `##` w kolejności z pliku: (numer linii, nazwa projektu).
    pub naglowki: Vec<(usize, String)>,
    /// Liczba linii pliku.
    pub linii: usize,
}

impl PlikZadan {
    pub fn zadanie(&self, klucz: &Klucz) -> Option<&Zadanie> {
        self.zadania
            .iter()
            .find(|z| &z.klucz == klucz && !z.zrobione)
            .or_else(|| self.zadania.iter().find(|z| &z.klucz == klucz))
    }

    pub fn otwarte(&self) -> impl Iterator<Item = &Zadanie> {
        self.zadania.iter().filter(|z| !z.zrobione)
    }

    /// Projekty do wyboru przy dopisywaniu zadania: nagłówki z pliku, a gdy
    /// nie ma Inboxu, także on (powstanie przy pierwszym zadaniu).
    pub fn projekty_do_dopisania(&self) -> Vec<String> {
        let mut wynik: Vec<String> = Vec::new();
        for (_, nazwa) in &self.naglowki {
            if !wynik.contains(nazwa) {
                wynik.push(nazwa.clone());
            }
        }
        if !wynik.iter().any(|p| p == INBOX) {
            wynik.push(INBOX.to_string());
        }
        wynik
    }
}

fn re_zadanie() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(\s*[-*+]\s+\[)([ xX])(\]\s+)(.*?)\s*$").expect("poprawny wzorzec"))
}

fn re_naglowek() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^\s{0,3}##[ \t]+(.+?)[ \t]*$").expect("poprawny wzorzec"))
}

fn re_pole() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\[(\w+)::\s*([^\]]*?)\s*\]").expect("poprawny wzorzec"))
}

fn re_data() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new("[✅📅⏳🛫➕❌]\u{fe0f}?\\s*\\d{4}-\\d{2}-\\d{2}").expect("poprawny wzorzec"))
}

fn re_zrobiono() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new("✅\u{fe0f}?\\s*(\\d{4}-\\d{2}-\\d{2})").expect("poprawny wzorzec"))
}

fn data_zrobienia(linia: &str) -> Option<NaiveDate> {
    let c = re_zrobiono().captures(linia)?;
    NaiveDate::parse_from_str(&c[1], "%Y-%m-%d").ok()
}

/// `✅ RRRR-MM-DD` razem ze spacjami przed nim.
fn re_ptaszek_z_data() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new("\\s*✅\u{fe0f}?\\s*\\d{4}-\\d{2}-\\d{2}").expect("poprawny wzorzec"))
}

fn re_czas() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\[czas::[^\]]*\]").expect("poprawny wzorzec"))
}

fn re_szac() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\[szac::[^\]]*\]").expect("poprawny wzorzec"))
}

/// Pusty checkbox bez nazwy, np. `- [ ] `: miejsce zostawione na pierwsze zadanie sekcji.
fn re_puste_zadanie() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^\s*[-*+]\s+\[ \]\s*$").expect("poprawny wzorzec"))
}

/// Tekst zadania bez pól `[x:: y]` i dat z wtyczki Tasks, z pojedynczymi spacjami.
pub fn tekst_zadania(linia_po_checkboxie: &str) -> String {
    let bez_pol = re_pole().replace_all(linia_po_checkboxie, " ");
    let bez_dat = re_data().replace_all(&bez_pol, " ");
    bez_dat.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn bez_konca_linii(linia: &str) -> &str {
    linia.trim_end_matches(['\n', '\r'])
}

pub fn parsuj(tekst: &str) -> PlikZadan {
    let mut wynik = PlikZadan::default();
    let mut projekt = BEZ_PROJEKTU.to_string();
    let mut w_komentarzu = false;
    let mut w_bloku_kodu = false;
    for (nr, surowa) in tekst.split_inclusive('\n').enumerate() {
        wynik.linii = nr + 1;
        let linia = bez_konca_linii(surowa);
        if w_komentarzu {
            w_komentarzu = !linia.contains("-->");
            continue;
        }
        let poczatek = linia.trim_start();
        if poczatek.starts_with("```") || poczatek.starts_with("~~~") {
            w_bloku_kodu = !w_bloku_kodu;
            continue;
        }
        if w_bloku_kodu {
            continue;
        }
        if poczatek.starts_with("<!--") {
            w_komentarzu = !poczatek.contains("-->");
            continue;
        }
        if let Some(c) = re_naglowek().captures(linia) {
            let nazwa = c[1].trim_end_matches('#').trim().to_string();
            if !nazwa.is_empty() {
                wynik.naglowki.push((nr, nazwa.clone()));
                projekt = nazwa;
            }
            continue;
        }
        let Some(c) = re_zadanie().captures(linia) else { continue };
        let tresc = &c[4];
        let nazwa = tekst_zadania(tresc);
        if nazwa.is_empty() {
            continue;
        }
        let (mut szac_min, mut czas_min, mut termin, mut cykliczne) = (None, 0, None, false);
        for pole in re_pole().captures_iter(tresc) {
            let wartosc = pole[2].trim();
            match pole[1].to_lowercase().as_str() {
                "szac" => szac_min = wartosc.parse::<u32>().ok(),
                "czas" => czas_min = wartosc.parse::<u32>().unwrap_or(0),
                "termin" => termin = NaiveDate::parse_from_str(wartosc, "%Y-%m-%d").ok(),
                "cykl" => cykliczne = true,
                _ => {}
            }
        }
        wynik.zadania.push(Zadanie {
            klucz: Klucz { projekt: projekt.clone(), zadanie: nazwa },
            zrobione: !c[2].eq_ignore_ascii_case(" "),
            szac_min,
            czas_min,
            termin,
            linia: nr,
            cykliczne,
        });
    }
    wynik
}

// ---- edycja ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum BladEdycji {
    /// Zadanie zniknęło z pliku albo zmieniłeś jego tekst.
    NieZnaleziono,
    PustaNazwa,
}

impl std::fmt::Display for BladEdycji {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BladEdycji::NieZnaleziono => write!(f, "nie ma takiego zadania w pliku"),
            BladEdycji::PustaNazwa => write!(f, "nazwa zadania jest pusta"),
        }
    }
}

fn koniec_linii(tekst: &str) -> &'static str {
    if tekst.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// Zmienia pojedynczą linię zadania: dodaje minuty do `[czas:: …]` (albo
/// zakłada pole) i, gdy zadanie jest zrobione, zmienia `[ ]` na `[x]` oraz
/// dopisuje `✅ RRRR-MM-DD`.
fn zmien_linie(linia: &str, dodaj_min: u32, zrobione: Option<NaiveDate>) -> String {
    let mut s = linia.to_string();
    if dodaj_min > 0 {
        if let Some(m) = re_czas().find(&s) {
            let obecny = m.as_str().split("::").nth(1).map_or("", |c| c.trim_end_matches(']').trim());
            let nowy = obecny.parse::<u32>().unwrap_or(0) + dodaj_min;
            s.replace_range(m.range(), &format!("[czas:: {nowy}]"));
        } else {
            let pole = format!(" [czas:: {dodaj_min}]");
            if let Some(m) = re_szac().find(&s) {
                s.insert_str(m.end(), &pole);
            } else {
                let pierwsze = [re_pole().find(&s).map(|m| m.start()), re_data().find(&s).map(|m| m.start())]
                    .into_iter()
                    .flatten()
                    .min();
                match pierwsze {
                    Some(start) => {
                        let przed = s[..start].trim_end().len();
                        s.insert_str(przed, &pole);
                    }
                    None => {
                        let koniec = s.trim_end().len();
                        s.truncate(koniec);
                        s.push_str(&pole);
                    }
                }
            }
        }
    }
    if let Some(data) = zrobione {
        if let Some(c) = re_zadanie().captures(&s) {
            let (poczatek, koniec) = (c.get(2).map_or(0, |m| m.start()), c.get(2).map_or(0, |m| m.end()));
            s.replace_range(poczatek..koniec, "x");
        }
        if !re_zrobiono().is_match(&s) {
            let koniec = s.trim_end().len();
            s.truncate(koniec);
            s.push_str(&format!(" ✅ {}", czas::data_iso(data)));
        }
    }
    s
}

/// Dopisuje do zadania czas sesji i, przy `zrobione`, ptaszka z datą.
/// Zmienia tylko jedną linię; reszta tekstu zostaje bajt w bajt taka sama.
pub fn dopisz_czas(
    tekst: &str,
    klucz: &Klucz,
    dodaj_min: u32,
    zrobione: Option<NaiveDate>,
) -> Result<String, BladEdycji> {
    let plik = parsuj(tekst);
    let cel = plik.zadanie(klucz).ok_or(BladEdycji::NieZnaleziono)?.linia;
    let mut linie: Vec<String> = tekst.split_inclusive('\n').map(str::to_string).collect();
    let stara = linie[cel].clone();
    let tresc = bez_konca_linii(&stara);
    let koniec = &stara[tresc.len()..];
    linie[cel] = format!("{}{koniec}", zmien_linie(tresc, dodaj_min, zrobione));
    Ok(linie.concat())
}

/// Cofa „Zrobione”: zmienia `[x]` z powrotem na `[ ]` i usuwa `✅ RRRR-MM-DD`.
/// Czas zostaje. Zadanie, które jest już otwarte (np. odznaczone w Obsidianie),
/// zostaje takie, jakie jest.
///
/// Gdy podano `data`, szuka zamkniętego zadania z tą datą `✅`. Jeśli kilka
/// zamkniętych zadań o tym samym kluczu ma tę samą datę, wybiera ostatnie z nich
/// (znane ograniczenie: duplikaty zamknięte tego samego dnia nie mają osobnego id).
/// Gdy daty brak albo żadne zadanie jej nie pasuje, odznacza pierwsze zamknięte od góry.
pub fn odznacz_zrobione(tekst: &str, klucz: &Klucz, data: Option<NaiveDate>) -> Result<String, BladEdycji> {
    let plik = parsuj(tekst);
    let mut linie: Vec<String> = tekst.split_inclusive('\n').map(str::to_string).collect();
    let cel = data
        .and_then(|d| {
            plik.zadania.iter().rfind(|z| &z.klucz == klucz && z.zrobione && data_zrobienia(&linie[z.linia]) == Some(d))
        })
        .or_else(|| plik.zadania.iter().find(|z| &z.klucz == klucz && z.zrobione))
        .or_else(|| plik.zadania.iter().find(|z| &z.klucz == klucz))
        .ok_or(BladEdycji::NieZnaleziono)?
        .linia;
    let stara = linie[cel].clone();
    let tresc = bez_konca_linii(&stara);
    let koniec = &stara[tresc.len()..];
    let mut s = tresc.to_string();
    if let Some(c) = re_zadanie().captures(&s) {
        let (poczatek, koniec_znaku) = (c.get(2).map_or(0, |m| m.start()), c.get(2).map_or(0, |m| m.end()));
        s.replace_range(poczatek..koniec_znaku, " ");
    }
    let bez_daty = re_ptaszek_z_data().replace_all(&s, "").into_owned();
    linie[cel] = format!("{bez_daty}{koniec}");
    Ok(linie.concat())
}

/// Dopisuje linię `- [ ] nazwa [szac:: N] [termin:: RRRR-MM-DD]` pod nagłówkiem
/// projektu (po jego ostatnim zadaniu); pola bez wartości odpadają. Brakujący
/// projekt, np. Inbox, powstaje na końcu pliku.
/// W sekcji bez zadań pusty checkbox `- [ ] ` w ostatniej niepustej linii
/// jest zastępowany nowym zadaniem; tak samo robi Hub w Obsidianie.
pub fn dopisz_zadanie(
    tekst: &str,
    projekt: &str,
    nazwa: &str,
    szac_min: Option<u32>,
    termin: Option<NaiveDate>,
) -> Result<(String, Klucz), BladEdycji> {
    let nazwa = nazwa.split_whitespace().collect::<Vec<_>>().join(" ");
    if nazwa.is_empty() {
        return Err(BladEdycji::PustaNazwa);
    }
    let eol = koniec_linii(tekst);
    // Ta sama postać linii co w Hubie: nazwa, szacunek, termin.
    let szac = szac_min.filter(|m| *m > 0).map(|m| format!(" [szac:: {m}]")).unwrap_or_default();
    let termin = termin.map(|dzien| format!(" [termin:: {}]", czas::data_iso(dzien))).unwrap_or_default();
    let nowa = format!("- [ ] {nazwa}{szac}{termin}");
    let klucz = Klucz { projekt: projekt.to_string(), zadanie: tekst_zadania(&nazwa) };
    let plik = parsuj(tekst);
    let mut linie: Vec<String> = tekst.split_inclusive('\n').map(str::to_string).collect();

    let naglowek = plik.naglowki.iter().position(|(_, n)| n == projekt);
    let (poczatek, koniec) = match (projekt == BEZ_PROJEKTU, naglowek) {
        (true, _) => (0, plik.naglowki.first().map_or(linie.len(), |(nr, _)| *nr)),
        (false, Some(i)) => (plik.naglowki[i].0 + 1, plik.naglowki.get(i + 1).map_or(linie.len(), |(nr, _)| *nr)),
        (false, None) => {
            // Nowy projekt na końcu pliku, po pustej linii.
            if let Some(ostatnia) = linie.last_mut() {
                if !ostatnia.ends_with('\n') {
                    ostatnia.push_str(eol);
                }
            }
            if linie.last().is_some_and(|l| !bez_konca_linii(l).trim().is_empty()) {
                linie.push(eol.to_string());
            }
            linie.push(format!("## {projekt}{eol}"));
            linie.push(format!("{nowa}{eol}"));
            return Ok((linie.concat(), klucz));
        }
    };
    let ostatnie_zadanie =
        plik.zadania.iter().filter(|z| z.linia >= poczatek && z.linia < koniec).map(|z| z.linia).max();
    let po = match ostatnie_zadanie {
        Some(nr) => nr + 1,
        None => {
            // Brak zadań: po ostatniej niepustej linii sekcji, a w pustej sekcji pod nagłówkiem.
            let ostatnia_niepusta = (poczatek..koniec).rev().find(|nr| !bez_konca_linii(&linie[*nr]).trim().is_empty());
            if let Some(nr) = ostatnia_niepusta.filter(|nr| re_puste_zadanie().is_match(bez_konca_linii(&linie[*nr]))) {
                linie[nr] = format!("{nowa}{eol}");
                return Ok((linie.concat(), klucz));
            }
            match (ostatnia_niepusta, projekt == BEZ_PROJEKTU) {
                (Some(nr), _) => nr + 1,
                (None, true) => poczatek,
                (None, false) => poczatek,
            }
        }
    };
    if po > 0 && po <= linie.len() && !linie[po - 1].ends_with('\n') {
        linie[po - 1].push_str(eol);
    }
    linie.insert(po, format!("{nowa}{eol}"));
    Ok((linie.concat(), klucz))
}

// ---- odczyt i zapis pliku ------------------------------------------------------------

#[derive(Debug)]
pub struct Odczyt {
    pub tekst: String,
    pub bom: bool,
}

/// Czyta plik jako UTF-8 i zapamiętuje BOM. Plik w innym kodowaniu to błąd,
/// a nie powód, żeby go „naprawiać”.
pub fn wczytaj(sciezka: &Path) -> io::Result<Odczyt> {
    let bajty = fs::read(sciezka)?;
    let (bom, tresc) = match bajty.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(reszta) => (true, reszta.to_vec()),
        None => (false, bajty),
    };
    let tekst =
        String::from_utf8(tresc).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "plik nie jest w UTF-8"))?;
    Ok(Odczyt { tekst, bom })
}

impl Odczyt {
    /// Bajty pliku dla podanej treści: z BOM-em, jeśli miał go plik przy odczycie.
    pub fn bajty(&self, tekst: &str) -> Vec<u8> {
        let mut bajty = Vec::with_capacity(tekst.len() + 3);
        if self.bom {
            bajty.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        bajty.extend_from_slice(tekst.as_bytes());
        bajty
    }
}

pub fn wczytaj_i_parsuj(sciezka: &Path) -> io::Result<PlikZadan> {
    Ok(parsuj(&wczytaj(sciezka)?.tekst))
}

#[derive(Debug)]
pub enum BladZmiany {
    Io(io::Error),
    Edycja(BladEdycji),
}

impl std::fmt::Display for BladZmiany {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BladZmiany::Io(e) => write!(f, "{e}"),
            BladZmiany::Edycja(e) => write!(f, "{e}"),
        }
    }
}

/// Ile razy `zmien` powtarza cały cykl odczyt, zmiana, zapis, zanim odda błąd
/// (dłuższe ponawianie robi kolejka zapisów w rdzeniu).
const PROBY_ZMIANY: u64 = 3;

/// Zmienia plik: czyta go od nowa, wywołuje `zmiana` i zapisuje wynik przez
/// plik tymczasowy z zamianą nazwy, ale tylko wtedy, gdy treść się zmieniła.
///
/// Plik zadań zapisuje też Hub w Obsidianie, więc tuż przed zamianą nazwy
/// widget sprawdza, czy plik jest wciąż taki, jak go przeczytał. Gdy ktoś go
/// w międzyczasie zmienił albo zamiana nazwy się nie udała (plik zajęty), cały
/// cykl zaczyna się od świeżego odczytu, zamiast nadpisać cudzy zapis starą
/// treścią. `zmiana` może więc być wywołana kilka razy.
pub fn zmien<T>(sciezka: &Path, zmiana: impl FnMut(&str) -> Result<(String, T), BladEdycji>) -> Result<T, BladZmiany> {
    zmien_z_kopia(sciezka, None, zmiana)
}

/// Jak [`zmien`], a gdy podano folder `kopie`, przed zapisem odkłada w nim
/// dotychczasową treść pliku (`pliki::odloz_kopie`). Kopia jest dodatkiem:
/// gdy się nie uda, zmiana pliku idzie dalej, a w logu zostaje ostrzeżenie.
pub fn zmien_z_kopia<T>(
    sciezka: &Path,
    kopie: Option<&Path>,
    mut zmiana: impl FnMut(&str) -> Result<(String, T), BladEdycji>,
) -> Result<T, BladZmiany> {
    let mut blad = io::Error::other("plik zadań zmieniał się w trakcie zapisu");
    for proba in 0..PROBY_ZMIANY {
        let odczyt = wczytaj(sciezka).map_err(BladZmiany::Io)?;
        let (nowy, wynik) = zmiana(&odczyt.tekst).map_err(BladZmiany::Edycja)?;
        if nowy == odczyt.tekst {
            return Ok(wynik);
        }
        let stare = odczyt.bajty(&odczyt.tekst);
        if let Some(folder) = kopie {
            let znacznik = czas::teraz().format("%Y%m%d-%H%M%S").to_string();
            if let Err(e) = pliki::odloz_kopie(folder, sciezka, &stare, &znacznik, pliki::KOPII_MAX) {
                log::warn!("nie mogę odłożyć kopii {} w {}: {e}", sciezka.display(), folder.display());
            }
        }
        match pliki::zapisz_atomowo_bez_zmian(sciezka, &odczyt.bajty(&nowy), &stare) {
            Ok(true) => return Ok(wynik),
            // Ktoś zapisał plik po naszym odczycie: od razu jeszcze raz, na świeżej treści.
            Ok(false) => {}
            // Dysk albo Obsidian mogą na chwilę trzymać plik: krótka przerwa i od nowa.
            Err(e) => {
                blad = e;
                thread::sleep(Duration::from_millis(50 * (proba + 1)));
            }
        }
    }
    Err(BladZmiany::Io(blad))
}

#[cfg(test)]
mod testy {
    use super::*;

    const PRZYKLAD: &str = include_str!("../../przyklady/Zadania.md");

    fn data(t: &str) -> NaiveDate {
        NaiveDate::parse_from_str(t, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn parsuje_przyklad_z_b3() {
        let p = parsuj(PRZYKLAD);
        assert_eq!(p.zadania.len(), 4);
        let montaz = &p.zadania[0];
        assert_eq!(montaz.klucz, Klucz::new("Film #1 · FIFA", "Montaż: plansze 1–5"));
        assert_eq!((montaz.szac_min, montaz.czas_min, montaz.zrobione), (Some(120), 45, false));
        assert_eq!(montaz.termin, Some(data("2026-11-05")));
        assert!(montaz.w_toku());
        let miniatura = &p.zadania[1];
        assert_eq!((miniatura.szac_min, miniatura.czas_min, miniatura.termin), (Some(30), 0, None));
        assert!(!miniatura.w_toku());
        let scenariusz = &p.zadania[2];
        assert!(scenariusz.zrobione && !scenariusz.w_toku());
        assert_eq!(scenariusz.klucz.zadanie, "Scenariusz: intro");
        assert_eq!(p.zadania[3].klucz, Klucz::new("Inbox", "Odpisać na maila od montażysty"));
        assert_eq!(p.naglowki.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["Film #1 · FIFA", "Inbox"]);
        assert_eq!(p.otwarte().count(), 3);
    }

    #[test]
    fn zadania_przed_pierwszym_naglowkiem_i_podzadania() {
        let p = parsuj("# Zadania\n- [ ] Luźne [szac:: 10]\n\n## A\n- [ ] Główne\n  - [ ] Wcięte podzadanie [szac:: 5]\n    * [x] Jeszcze głębiej\n### Pod-nagłówek\n+ [ ] Plus\n");
        let nazwy: Vec<_> =
            p.zadania.iter().map(|z| (z.klucz.projekt.as_str(), z.klucz.zadanie.as_str(), z.zrobione)).collect();
        assert_eq!(
            nazwy,
            [
                (BEZ_PROJEKTU, "Luźne", false),
                ("A", "Główne", false),
                ("A", "Wcięte podzadanie", false),
                ("A", "Jeszcze głębiej", true),
                ("A", "Plus", false),
            ]
        );
    }

    #[test]
    fn pole_cykl_oznacza_zadanie_cykliczne() {
        let p = parsuj(
            "## Organizacja\n- [ ] Planowanie [cykl:: codziennie] [opis:: tydzień i dzień]\n- [ ] Raz [szac:: 10]\n",
        );
        assert_eq!(p.zadania[0].klucz, Klucz::new("Organizacja", "Planowanie"), "pola nie wchodzą do klucza");
        assert!(p.zadania[0].cykliczne);
        assert!(!p.zadania[1].cykliczne);
    }

    #[test]
    fn pomija_komentarze_i_bloki_kodu() {
        let tekst = "# Zadania\n<!-- jak pisać:\n- [ ] To nie zadanie [szac:: 1]\n-->\n```\n- [ ] Ani to\n```\n- [ ] Prawdziwe\n<!-- - [ ] jednolinijkowy -->\n";
        let p = parsuj(tekst);
        assert_eq!(p.zadania.len(), 1);
        assert_eq!(p.zadania[0].klucz.zadanie, "Prawdziwe");
    }

    #[test]
    fn klucz_nie_zalezy_od_pol_ani_dat() {
        let a = parsuj("## P\n- [ ] Montaż [szac:: 60] [czas:: 5] [termin:: 2026-11-01]\n");
        let b = parsuj("## P\n- [x] Montaż   [szac:: 90]  ✅ 2026-10-30 📅 2026-11-02\n");
        assert_eq!(a.zadania[0].klucz, b.zadania[0].klucz);
        assert_eq!(tekst_zadania("Tekst #tag [a:: b] ⏳ 2026-01-01"), "Tekst #tag");
    }

    #[test]
    fn dopisuje_czas_w_istniejacym_polu_bez_ruszania_reszty() {
        let k = Klucz::new("Film #1 · FIFA", "Montaż: plansze 1–5");
        let nowy = dopisz_czas(PRZYKLAD, &k, 30, None).unwrap();
        assert_eq!(nowy, PRZYKLAD.replace("[czas:: 45]", "[czas:: 75]"), "zmienia się tylko liczba w polu czas");
        assert_eq!(parsuj(&nowy).zadania[0].czas_min, 75);
    }

    #[test]
    fn zrobione_zaklada_pole_czas_i_dopisuje_ptaszka_z_data() {
        let k = Klucz::new("Film #1 · FIFA", "Miniatura");
        let nowy = dopisz_czas(PRZYKLAD, &k, 40, Some(data("2026-10-30"))).unwrap();
        assert_eq!(
            nowy,
            PRZYKLAD.replace("- [ ] Miniatura [szac:: 30]", "- [x] Miniatura [szac:: 30] [czas:: 40] ✅ 2026-10-30")
        );
        let p = parsuj(&nowy);
        assert!(p.zadania[1].zrobione);
        assert_eq!(p.zadania[1].czas_min, 40);
        // Przerwij: sam czas, bez ptaszka.
        let przerwane = dopisz_czas(PRZYKLAD, &k, 12, None).unwrap();
        assert!(przerwane.contains("- [ ] Miniatura [szac:: 30] [czas:: 12]\n"));
    }

    #[test]
    fn pole_czas_dla_zadania_bez_szacunku_i_z_terminem() {
        let t = "## P\n- [ ] Bez szacunku [termin:: 2026-11-01]\n- [ ] Całkiem goła\n";
        let a = dopisz_czas(t, &Klucz::new("P", "Bez szacunku"), 7, None).unwrap();
        assert!(a.contains("- [ ] Bez szacunku [czas:: 7] [termin:: 2026-11-01]\n"));
        let b = dopisz_czas(t, &Klucz::new("P", "Całkiem goła"), 3, Some(data("2026-10-30"))).unwrap();
        assert!(b.ends_with("- [x] Całkiem goła [czas:: 3] ✅ 2026-10-30\n"));
        // Zero minut i Zrobione: bez pola czas.
        let c = dopisz_czas(t, &Klucz::new("P", "Całkiem goła"), 0, Some(data("2026-10-30"))).unwrap();
        assert!(c.ends_with("- [x] Całkiem goła ✅ 2026-10-30\n"));
    }

    #[test]
    fn zachowuje_crlf_i_brak_konca_pliku() {
        let t = "# Zadania\r\n## P\r\n- [ ] A [szac:: 10]\r\n- [ ] B [szac:: 20]";
        let nowy = dopisz_czas(t, &Klucz::new("P", "B"), 5, None).unwrap();
        assert_eq!(nowy, "# Zadania\r\n## P\r\n- [ ] A [szac:: 10]\r\n- [ ] B [szac:: 20] [czas:: 5]");
        let (z_nowym, k) = dopisz_zadanie(t, "P", "C", Some(15), None).unwrap();
        assert_eq!(
            z_nowym,
            "# Zadania\r\n## P\r\n- [ ] A [szac:: 10]\r\n- [ ] B [szac:: 20]\r\n- [ ] C [szac:: 15]\r\n"
        );
        assert_eq!(k, Klucz::new("P", "C"));
    }

    #[test]
    fn nie_znaleziono_gdy_zmieniono_tekst() {
        let k = Klucz::new("Film #1 · FIFA", "Montaż");
        assert!(matches!(dopisz_czas(PRZYKLAD, &k, 5, None), Err(BladEdycji::NieZnaleziono)));
        // Zadanie o tym samym tekście w innym projekcie to inne zadanie.
        assert!(matches!(
            dopisz_czas(PRZYKLAD, &Klucz::new("Inbox", "Miniatura"), 5, None),
            Err(BladEdycji::NieZnaleziono)
        ));
    }

    #[test]
    fn duplikaty_najpierw_otwarte() {
        let t = "## P\n- [x] Powtarzalne [czas:: 10] ✅ 2026-10-01\n- [ ] Powtarzalne [szac:: 20]\n";
        let nowy = dopisz_czas(t, &Klucz::new("P", "Powtarzalne"), 4, None).unwrap();
        assert!(nowy.contains("- [ ] Powtarzalne [szac:: 20] [czas:: 4]\n"));
        assert!(nowy.contains("- [x] Powtarzalne [czas:: 10] ✅"));
    }

    #[test]
    fn dopisuje_zadanie_pod_naglowkiem_po_ostatnim_zadaniu() {
        let (nowy, k) = dopisz_zadanie(PRZYKLAD, "Film #1 · FIFA", "Napisać opis", Some(20), None).unwrap();
        assert_eq!(k, Klucz::new("Film #1 · FIFA", "Napisać opis"));
        let oczekiwany = PRZYKLAD.replace("✅ 2026-10-29\n", "✅ 2026-10-29\n- [ ] Napisać opis [szac:: 20]\n");
        assert_eq!(nowy, oczekiwany);
        let p = parsuj(&nowy);
        assert_eq!(p.zadania.iter().filter(|z| z.klucz.projekt == "Film #1 · FIFA").count(), 4);
    }

    #[test]
    fn dopisuje_do_pustego_inboxu_i_zaklada_brakujacy_projekt() {
        let szablon = "# Zadania\n\n## Przykładowy projekt\n- [ ] Pierwsze [szac:: 30]\n\n## Inbox\n";
        let (a, _) = dopisz_zadanie(szablon, INBOX, "Zadzwonić", None, None).unwrap();
        assert!(a.ends_with("## Inbox\n- [ ] Zadzwonić\n"));
        let (b, k) = dopisz_zadanie("# Zadania\n- [ ] A\n", INBOX, "Nowe", Some(5), None).unwrap();
        assert_eq!(b, "# Zadania\n- [ ] A\n\n## Inbox\n- [ ] Nowe [szac:: 5]\n");
        assert_eq!(k.projekt, INBOX);
        let (c, _) = dopisz_zadanie("# Zadania", "Nowy", "X", None, None).unwrap();
        assert_eq!(c, "# Zadania\n\n## Nowy\n- [ ] X\n");
        assert!(matches!(dopisz_zadanie(szablon, INBOX, "   ", None, None), Err(BladEdycji::PustaNazwa)));
    }

    #[test]
    fn dopisuje_do_projektu_bez_projektu_przed_pierwszym_naglowkiem() {
        let t = "# Zadania\n- [ ] Luźne\n\n## A\n- [ ] W A\n";
        let (nowy, k) = dopisz_zadanie(t, BEZ_PROJEKTU, "Drugie luźne", None, None).unwrap();
        assert_eq!(nowy, "# Zadania\n- [ ] Luźne\n- [ ] Drugie luźne\n\n## A\n- [ ] W A\n");
        assert_eq!(k.projekt, BEZ_PROJEKTU);
    }

    #[test]
    fn dopisane_zadanie_dostaje_termin_w_postaci_z_hubu() {
        // Kolejność pól jak w `liniaZadania` w view.js Hubu: szacunek, potem termin.
        let dzien = Some(data("2026-11-12"));
        let (z_szacunkiem, k) = dopisz_zadanie("## P\r\n- [ ] A\r\n", "P", "Nowe", Some(25), dzien).unwrap();
        assert_eq!(z_szacunkiem, "## P\r\n- [ ] A\r\n- [ ] Nowe [szac:: 25] [termin:: 2026-11-12]\r\n");
        // Pola nie wchodzą do klucza, a parser czyta z powrotem to, co zostało wpisane.
        assert_eq!(k, Klucz::new("P", "Nowe"));
        let nowe = parsuj(&z_szacunkiem).zadania.into_iter().find(|z| z.klucz == k).unwrap();
        assert_eq!((nowe.szac_min, nowe.czas_min, nowe.termin), (Some(25), 0, dzien));
        // Bez szacunku, w nowym projekcie i w miejscu pustego checkboxa.
        let (bez_szacunku, _) = dopisz_zadanie("# Zadania\n", INBOX, "Zadzwonić", None, dzien).unwrap();
        assert_eq!(bez_szacunku, "# Zadania\n\n## Inbox\n- [ ] Zadzwonić [termin:: 2026-11-12]\n");
        let (w_miejscu, _) = dopisz_zadanie("## A\n- [ ] \n", "A", "Nowe", Some(10), dzien).unwrap();
        assert_eq!(w_miejscu, "## A\n- [ ] Nowe [szac:: 10] [termin:: 2026-11-12]\n");
        // Późniejszy zapis czasu wstawia `[czas:: …]` między szacunek a termin.
        let z_czasem = dopisz_czas(&z_szacunkiem, &k, 7, None).unwrap();
        assert!(z_czasem.contains("- [ ] Nowe [szac:: 25] [czas:: 7] [termin:: 2026-11-12]\r\n"), "{z_czasem}");
    }

    #[test]
    fn pusty_checkbox_w_sekcji_bez_zadan_jest_zastepowany_jak_w_hubie() {
        // Oczekiwane wyniki są takie same jak z `dopiszDoTekstu` w view.js Hubu.
        let dopisz = |tekst: &str, projekt: &str, nazwa: &str, szac: Option<u32>| {
            dopisz_zadanie(tekst, projekt, nazwa, szac, None).unwrap().0
        };
        assert_eq!(
            dopisz("# Zadania\n\n## A\n- [ ] \n\n## B\n- [ ] x\n", "A", "Nowe", Some(10)),
            "# Zadania\n\n## A\n- [ ] Nowe [szac:: 10]\n\n## B\n- [ ] x\n"
        );
        // Bez spacji po nawiasie, pod zwykłym tekstem.
        assert_eq!(dopisz("## A\nopis\n- [ ]\n", "A", "Nowe", None), "## A\nopis\n- [ ] Nowe\n");
        // Wcięty, z gwiazdką, CRLF i bez końca pliku: nowa linia ma zwykłą postać i koniec linii pliku.
        assert_eq!(dopisz("## A\r\n  * [ ] ", "A", "Nowe", Some(5)), "## A\r\n- [ ] Nowe [szac:: 5]\r\n");
        // Zadania przed pierwszym nagłówkiem.
        assert_eq!(dopisz("- [ ] \n\n## A\n", BEZ_PROJEKTU, "Luźne", None), "- [ ] Luźne\n\n## A\n");
        // Sekcja, która ma już zadania: jak dotąd, pod ostatnim zadaniem; pusty checkbox zostaje.
        assert_eq!(dopisz("## A\n- [ ] x\n- [ ] \n", "A", "Nowe", None), "## A\n- [ ] x\n- [ ] Nowe\n- [ ] \n");
        // Pusty checkbox, pod którym jest jeszcze tekst, oraz odhaczony pusty checkbox: bez zastępowania.
        assert_eq!(dopisz("## A\n- [ ] \nopis\n", "A", "Nowe", None), "## A\n- [ ] \nopis\n- [ ] Nowe\n");
        assert_eq!(dopisz("## A\n- [x] \n", "A", "Nowe", None), "## A\n- [x] \n- [ ] Nowe\n");
    }

    #[test]
    fn projekty_do_dopisania_zawsze_maja_inbox() {
        let p = parsuj("## A\n- [ ] x\n## B\n");
        assert_eq!(p.projekty_do_dopisania(), ["A", "B", "Inbox"]);
        let p = parsuj("## Inbox\n## A\n");
        assert_eq!(p.projekty_do_dopisania(), ["Inbox", "A"]);
    }

    #[test]
    fn zmiana_pliku_zachowuje_bom_i_nie_zapisuje_bez_zmian() {
        let k = tempfile::tempdir().unwrap();
        let plik = k.path().join("Zadania.md");
        fs::write(&plik, format!("\u{feff}{PRZYKLAD}")).unwrap();
        let klucz = Klucz::new("Inbox", "Odpisać na maila od montażysty");
        zmien(&plik, |t| Ok((dopisz_czas(t, &klucz, 10, None)?, ()))).unwrap();
        let bajty = fs::read(&plik).unwrap();
        assert_eq!(&bajty[..3], [0xEF, 0xBB, 0xBF]);
        let tekst = String::from_utf8(bajty[3..].to_vec()).unwrap();
        assert_eq!(tekst, PRZYKLAD.replace("[szac:: 15]", "[szac:: 15] [czas:: 10]"));
        // Brak zmiany: plik nie jest dotykany.
        let przed = fs::metadata(&plik).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        zmien(&plik, |t| Ok((t.to_string(), ()))).unwrap();
        assert_eq!(fs::metadata(&plik).unwrap().modified().unwrap(), przed);
        assert_eq!(fs::read_dir(k.path()).unwrap().count(), 1, "plik tymczasowy znika");
    }

    #[test]
    fn plik_nie_w_utf8_zostaje_nietkniety() {
        let k = tempfile::tempdir().unwrap();
        let plik = k.path().join("Zadania.md");
        fs::write(&plik, [0x2D, 0x20, 0x5B, 0x20, 0x5D, 0x20, 0xB1, 0xE6]).unwrap();
        let wynik = zmien(&plik, |t| Ok((t.to_string(), ())));
        assert!(matches!(wynik, Err(BladZmiany::Io(e)) if e.kind() == io::ErrorKind::InvalidData));
        assert_eq!(fs::read(&plik).unwrap().len(), 8);
    }

    #[test]
    fn czyta_od_nowa_tuz_przed_zapisem() {
        // Ty dopisałeś zadanie w Obsidianie po tym, jak widget wczytał plik:
        // zmiana opiera się na świeżej treści, więc dopisane zadanie przeżywa.
        let k = tempfile::tempdir().unwrap();
        let plik = k.path().join("Zadania.md");
        fs::write(&plik, PRZYKLAD).unwrap();
        let wczytany = wczytaj_i_parsuj(&plik).unwrap();
        fs::write(&plik, format!("{PRZYKLAD}- [ ] Dopisane w Obsidianie\n")).unwrap();
        let klucz = wczytany.zadania[0].klucz.clone();
        zmien(&plik, |t| Ok((dopisz_czas(t, &klucz, 5, None)?, ()))).unwrap();
        let po = fs::read_to_string(&plik).unwrap();
        assert!(po.contains("Dopisane w Obsidianie"));
        assert!(po.contains("[czas:: 50]"));
    }

    #[test]
    fn zapis_z_zewnatrz_w_trakcie_zmiany_nie_ginie() {
        // Hub w Obsidianie zapisał termin innego zadania po tym, jak widget przeczytał
        // plik, a przed zamianą nazwy: w pliku muszą zostać obie zmiany.
        let k = tempfile::tempdir().unwrap();
        let plik = k.path().join("Zadania.md");
        fs::write(&plik, PRZYKLAD).unwrap();
        let klucz = Klucz::new("Film #1 · FIFA", "Miniatura");
        let mut wywolania = 0;
        zmien(&plik, |t| {
            wywolania += 1;
            if wywolania == 1 {
                fs::write(&plik, t.replace("[szac:: 15]", "[szac:: 15] [termin:: 2026-11-20]")).unwrap();
            }
            Ok((dopisz_czas(t, &klucz, 7, None)?, ()))
        })
        .unwrap();
        assert_eq!(wywolania, 2, "zmiana policzona od nowa na świeżej treści");
        let po = fs::read_to_string(&plik).unwrap();
        assert!(po.contains("[szac:: 15] [termin:: 2026-11-20]"), "zapis z zewnątrz przeżył");
        assert!(po.contains("- [ ] Miniatura [szac:: 30] [czas:: 7]\n"), "czas sesji jest w pliku");
        assert_eq!(fs::read_dir(k.path()).unwrap().count(), 1, "plik tymczasowy znika");
    }

    #[test]
    fn zmiana_z_kopia_odklada_tresc_sprzed_kazdego_zapisu() {
        let k = tempfile::tempdir().unwrap();
        let plik = k.path().join("vault").join("Zadania.md");
        let kopie = k.path().join("AppData").join("kopie");
        fs::create_dir_all(plik.parent().unwrap()).unwrap();
        fs::write(&plik, format!("\u{feff}{PRZYKLAD}")).unwrap();
        let klucz = Klucz::new("Film #1 · FIFA", "Miniatura");
        let odlozone = || {
            let mut n: Vec<_> =
                fs::read_dir(&kopie).map(|d| d.map(|w| w.unwrap().path()).collect()).unwrap_or_default();
            n.sort();
            n
        };
        // Brak zmiany treści: ani zapisu, ani kopii.
        zmien_z_kopia(&plik, Some(&kopie), |t| Ok((t.to_string(), ()))).unwrap();
        assert!(odlozone().is_empty());
        // Pierwsza zmiana: kopia to plik sprzed zmiany, bajt w bajt (z BOM-em).
        let przed = fs::read(&plik).unwrap();
        zmien_z_kopia(&plik, Some(&kopie), |t| Ok((dopisz_czas(t, &klucz, 7, None)?, ()))).unwrap();
        assert_eq!(odlozone().len(), 1);
        assert_eq!(fs::read(&odlozone()[0]).unwrap(), przed);
        // Druga zmiana: druga kopia, już z czasem z pierwszej.
        zmien_z_kopia(&plik, Some(&kopie), |t| Ok((dopisz_czas(t, &klucz, 3, None)?, ()))).unwrap();
        assert_eq!(odlozone().len(), 2);
        assert!(String::from_utf8(fs::read(&odlozone()[1]).unwrap()).unwrap().contains("[czas:: 7]"));
        assert!(fs::read_to_string(&plik).unwrap().contains("[czas:: 10]"));
        // Folder kopii, którego nie da się założyć (jego miejsce zajmuje plik), nie blokuje zapisu.
        let zajete = k.path().join("zajete");
        fs::write(&zajete, "plik zamiast folderu").unwrap();
        zmien_z_kopia(&plik, Some(&zajete), |t| Ok((dopisz_czas(t, &klucz, 5, None)?, ()))).unwrap();
        assert!(fs::read_to_string(&plik).unwrap().contains("[czas:: 15]"));
    }

    #[test]
    fn plik_zmieniany_przy_kazdej_probie_oddaje_blad_i_zostaje_caly() {
        let k = tempfile::tempdir().unwrap();
        let plik = k.path().join("Zadania.md");
        fs::write(&plik, PRZYKLAD).unwrap();
        let klucz = Klucz::new("Film #1 · FIFA", "Miniatura");
        let mut wywolania = 0;
        let wynik = zmien(&plik, |t| {
            wywolania += 1;
            fs::write(&plik, format!("{t}- [ ] Dopisane {wywolania}\n")).unwrap();
            Ok((dopisz_czas(t, &klucz, 7, None)?, ()))
        });
        // Błąd wejścia-wyjścia trafia do kolejki ponowień w rdzeniu, więc czas sesji nie przepada.
        assert!(matches!(wynik, Err(BladZmiany::Io(_))));
        let po = fs::read_to_string(&plik).unwrap();
        assert!(po.contains("- [ ] Dopisane 3\n"), "ostatni zapis z zewnątrz jest cały");
        assert!(!po.contains("[czas:: 7]"), "widget niczego nie nadpisał");
        assert_eq!(fs::read_dir(k.path()).unwrap().count(), 1, "plik tymczasowy znika");
    }

    #[test]
    fn odznacz_zrobione_przywraca_linie_sprzed_zrobione_bajt_w_bajt() {
        let przed = "# Z\n\n## P\n- [ ] Miniatura [szac:: 30] [czas:: 40]\n- [ ] Inne [szac:: 5]\n";
        let po_zrobione = dopisz_czas(przed, &Klucz::new("P", "Miniatura"), 0, Some(data("2026-10-30"))).unwrap();
        assert!(po_zrobione.contains("- [x] Miniatura [szac:: 30] [czas:: 40] ✅ 2026-10-30\n"));
        assert_eq!(
            odznacz_zrobione(&po_zrobione, &Klucz::new("P", "Miniatura"), Some(data("2026-10-30"))).unwrap(),
            przed
        );
    }

    #[test]
    fn odznacz_zrobione_zachowuje_crlf_i_zadanie_juz_otwarte() {
        let tekst = "## P\r\n- [x] A [szac:: 3] [czas:: 3] ✅ 2026-10-30\r\n- [ ] B\r\n";
        let nowy = odznacz_zrobione(tekst, &Klucz::new("P", "A"), None).unwrap();
        assert_eq!(nowy, "## P\r\n- [ ] A [szac:: 3] [czas:: 3]\r\n- [ ] B\r\n");
        // odznaczone wcześniej w Obsidianie: nic się nie zmienia
        assert_eq!(odznacz_zrobione(&nowy, &Klucz::new("P", "A"), None).unwrap(), nowy);
        assert!(matches!(odznacz_zrobione(&nowy, &Klucz::new("P", "Nie ma"), None), Err(BladEdycji::NieZnaleziono)));
    }

    #[test]
    fn odznacz_zrobione_nie_rusza_innych_linii_ani_tekstu_po_dacie() {
        let tekst = "## P\n- [x] A ✅ 2026-10-29 [szac:: 3]\n- [x] B [czas:: 4] ✅ 2026-10-30\n";
        let nowy = odznacz_zrobione(tekst, &Klucz::new("P", "B"), None).unwrap();
        assert_eq!(nowy, "## P\n- [x] A ✅ 2026-10-29 [szac:: 3]\n- [ ] B [czas:: 4]\n");
    }

    #[test]
    fn odznacz_zrobione_przy_duplikatach_odznacza_nowe_zadanie() {
        let przed = "## P\n- [x] Powtarzalne [czas:: 10] ✅ 2026-10-01\n- [ ] Powtarzalne [szac:: 20] [czas:: 4]\n";
        let klucz = Klucz::new("P", "Powtarzalne");
        let po_zrobione = dopisz_czas(przed, &klucz, 0, Some(data("2026-10-30"))).unwrap();
        let po_cofnij = odznacz_zrobione(&po_zrobione, &klucz, Some(data("2026-10-30"))).unwrap();
        assert_eq!(po_cofnij, przed);
    }

    #[test]
    fn odznacz_zrobione_przy_duplikacie_nad_starym_zadaniem_i_bez_daty() {
        let przed = "## P\n- [ ] Przegląd maili [czas:: 5]\n- [x] Przegląd maili [czas:: 10] ✅ 2026-10-01\n";
        let klucz = Klucz::new("P", "Przegląd maili");
        let po_zrobione = dopisz_czas(przed, &klucz, 0, Some(data("2026-10-30"))).unwrap();
        assert!(po_zrobione.starts_with("## P\n- [x] Przegląd maili [czas:: 5] ✅ 2026-10-30\n"));
        let po_cofnij = odznacz_zrobione(&po_zrobione, &klucz, Some(data("2026-10-30"))).unwrap();
        assert_eq!(po_cofnij, przed);

        // Odznaczanie bez daty (albo z niepasującą datą) działa jak dotąd: pierwsze zamknięte od góry.
        assert_eq!(odznacz_zrobione(&po_zrobione, &klucz, None).unwrap(), przed);
        assert_eq!(
            odznacz_zrobione(przed, &klucz, None).unwrap(),
            "## P\n- [ ] Przegląd maili [czas:: 5]\n- [ ] Przegląd maili [czas:: 10]\n"
        );
        assert_eq!(
            odznacz_zrobione(przed, &klucz, Some(data("2026-10-15"))).unwrap(),
            "## P\n- [ ] Przegląd maili [czas:: 5]\n- [ ] Przegląd maili [czas:: 10]\n"
        );
    }
}
