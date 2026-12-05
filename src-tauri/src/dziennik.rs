//! Dziennik pracy w Obsidianie (SPEC.md, B3): jedna notatka `RRRR-MM-DD.md`
//! na dzień i jedna linia na sesję. Widget zmienia tylko swoje pola we
//! frontmatterze i blok między znacznikami; reszta pliku zostaje nietknięta.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::czas::{self, Chwila};
use crate::plik_zadan::BEZ_PROJEKTU;
use crate::pliki;

pub const ZNACZNIK_START: &str = "<!-- widget:start -->";
pub const ZNACZNIK_KONIEC: &str = "<!-- widget:end -->";

/// Zakończona sesja w rejestrze dnia, z którego odtwarzany jest blok w dzienniku.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WpisSesji {
    pub projekt: String,
    pub zadanie: String,
    pub szac_min: Option<u32>,
    pub start: Chwila,
    pub koniec: Chwila,
    pub sekundy: i64,
    pub minuty: u32,
    /// `true` po „Zrobione”, `false` po „Przerwij” i po końcu dnia („w toku”).
    pub zrobione: bool,
    /// Dźwięk skupienia grał przez większość sesji: linia kończy się „· 40 Hz” (B3, B7).
    #[serde(default)]
    pub dzwiek: bool,
    /// Komentarz do sesji, na końcu linii po „ — ”.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub komentarz: Option<String>,
    /// Czas dopisany ręcznie (praca bez licznika): zamiast godzin linia ma „ręcznie”.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reczny: bool,
}

/// Sekcja „Podsumowanie dnia”, dopisywana przy końcu pracy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Podsumowanie {
    /// Nazwa reakcji, np. „lekko pochwalająca”.
    pub reakcja: String,
    /// Zadania z planu bez ptaszka.
    pub na_jutro: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DzienPracy {
    pub data: NaiveDate,
    pub sesje: Vec<WpisSesji>,
    pub cel_min: u32,
    pub zaplanowane: u32,
    pub zrobione: u32,
    pub podsumowanie: Option<Podsumowanie>,
}

impl Default for DzienPracy {
    fn default() -> Self {
        DzienPracy {
            data: NaiveDate::from_ymd_opt(1970, 1, 1).expect("poprawna data"),
            sesje: Vec::new(),
            cel_min: 240,
            zaplanowane: 0,
            zrobione: 0,
            podsumowanie: None,
        }
    }
}

impl DzienPracy {
    pub fn minuty(&self) -> u32 {
        self.sesje.iter().map(|s| s.minuty).sum()
    }

    pub fn blok(&self) -> String {
        let mut blok = format!("{ZNACZNIK_START}\n## Praca · {}\n\n", czas::data_pl(self.data));
        for sesja in &self.sesje {
            blok.push_str(&linia(sesja));
            blok.push('\n');
        }
        let zadan = if self.zaplanowane == 1 { "zadania" } else { "zadań" };
        // bez celu dnia (0) sam czas, bez „z celu”
        let cel =
            if self.cel_min > 0 { format!(" z celu {}", czas::minuty_tekst(self.cel_min)) } else { String::new() };
        blok.push_str(&format!(
            "\n**Razem:** {}{cel} · **Plan:** {} z {} {zadan}\n",
            czas::minuty_tekst(self.minuty()),
            self.zrobione,
            self.zaplanowane,
        ));
        if let Some(p) = &self.podsumowanie {
            blok.push_str(&format!("\n### Podsumowanie dnia\nReakcja: {}\n", p.reakcja));
            if !p.na_jutro.is_empty() {
                blok.push_str(&format!("Na jutro: {}\n", p.na_jutro.join(", ")));
            }
        }
        blok.push_str(ZNACZNIK_KONIEC);
        blok
    }
}

/// `- [x] 09:12–10:05 · Scenariusz: intro · 47 min (szac. 60) · Film #1 · FIFA · 40 Hz — komentarz`
pub fn linia(s: &WpisSesji) -> String {
    let godziny = if s.reczny {
        "ręcznie".to_string()
    } else {
        format!("{}–{}", czas::godzina_minuta(s.start), czas::godzina_minuta(s.koniec))
    };
    let projekt =
        if s.projekt.is_empty() || s.projekt == BEZ_PROJEKTU { String::new() } else { format!(" · {}", s.projekt) };
    let dzwiek = if s.dzwiek { " · 40 Hz" } else { "" };
    let komentarz = s.komentarz.as_deref().map(|k| format!(" — {k}")).unwrap_or_default();
    if s.zrobione {
        let szacunek = s.szac_min.map(|m| format!(" (szac. {m})")).unwrap_or_default();
        format!("- [x] {godziny} · {} · {} min{szacunek}{projekt}{dzwiek}{komentarz}", s.zadanie, s.minuty)
    } else {
        format!("- [ ] {godziny} · {} · {} min · w toku{projekt}{dzwiek}{komentarz}", s.zadanie, s.minuty)
    }
}

/// Komentarz do sesji w jednej linii dziennika: bez nowych linii i nadmiarowych spacji, do 500 znaków.
/// Pusty to brak komentarza.
pub fn komentarz_sesji(tekst: &str) -> Option<String> {
    let jedna_linia = tekst.split_whitespace().collect::<Vec<_>>().join(" ");
    let k: String = jedna_linia.chars().take(500).collect();
    (!k.is_empty()).then_some(k)
}

/// Dzieli tekst na linie frontmattera i resztę pliku.
fn rozdziel_frontmatter(tekst: &str) -> (Option<Vec<&str>>, &str) {
    let Some(po_otwarciu) = tekst.strip_prefix("---\n") else {
        return (None, tekst);
    };
    let mut pozycja = 0;
    for linia in po_otwarciu.split_inclusive('\n') {
        if linia.trim_end_matches('\n').trim_end() == "---" {
            let linie = po_otwarciu[..pozycja].lines().collect();
            return (Some(linie), &po_otwarciu[pozycja + linia.len()..]);
        }
        pozycja += linia.len();
    }
    (None, tekst)
}

fn ustaw_pola(linie: Vec<&str>, pola: &[(&str, String)]) -> Vec<String> {
    let mut wynik: Vec<String> = linie.into_iter().map(str::to_string).collect();
    for (klucz, wartosc) in pola {
        let nowa = format!("{klucz}: {wartosc}");
        let prefiks = format!("{klucz}:");
        match wynik.iter_mut().find(|l| l.starts_with(&prefiks)) {
            Some(linia) => *linia = nowa,
            None => wynik.push(nowa),
        }
    }
    wynik
}

/// Nowa treść pliku dziennika na podstawie starej (albo `None` dla nowego pliku).
pub fn aktualizuj_tresc(stara: Option<&str>, dzien: &DzienPracy) -> String {
    let stara = stara.unwrap_or_default();
    let bom = stara.starts_with('\u{feff}');
    let tekst = stara.trim_start_matches('\u{feff}');
    let crlf = tekst.contains("\r\n");
    let tekst = tekst.replace("\r\n", "\n");

    let pola = [
        ("data", czas::data_iso(dzien.data)),
        ("minuty", dzien.minuty().to_string()),
        ("cel_min", dzien.cel_min.to_string()),
        ("zaplanowane", dzien.zaplanowane.to_string()),
        ("zrobione", dzien.zrobione.to_string()),
    ];
    let (frontmatter, reszta) = rozdziel_frontmatter(&tekst);
    let frontmatter = ustaw_pola(frontmatter.unwrap_or_default(), &pola);

    let blok = dzien.blok();
    let poczatek_bloku = reszta.find(ZNACZNIK_START);
    let koniec_bloku =
        poczatek_bloku.and_then(|a| reszta[a..].find(ZNACZNIK_KONIEC).map(|b| a + b + ZNACZNIK_KONIEC.len()));
    let reszta = match (poczatek_bloku, koniec_bloku) {
        (Some(a), Some(b)) => format!("{}{blok}{}", &reszta[..a], &reszta[b..]),
        _ => {
            let notatki = reszta.trim_start_matches('\n');
            if notatki.is_empty() {
                format!("{blok}\n")
            } else {
                format!("{blok}\n\n{notatki}")
            }
        }
    };

    let mut wynik = format!("---\n{}\n---\n{reszta}", frontmatter.join("\n"));
    if !wynik.ends_with('\n') {
        wynik.push('\n');
    }
    if crlf {
        wynik = wynik.replace('\n', "\r\n");
    }
    if bom {
        wynik.insert(0, '\u{feff}');
    }
    wynik
}

/// Dopisuje wpis do bloku dnia, którego Saichan już nie trzyma w pamięci (dzień wcześniejszy niż dziś).
/// Istniejący blok dostaje linię za ostatnią sesją, a „Razem” i `minuty` we frontmatterze rosną o jej
/// minuty; reszta bloku i notatki zostają bajt w bajt. Bez bloku (albo bez pliku) powstaje blok z samym
/// tym wpisem, jak przy zwykłym zapisie dnia. BOM i CRLF zostają.
pub fn dopisz_do_tresci(stara: Option<&str>, data: NaiveDate, wpis: &WpisSesji, cel_min: u32) -> String {
    let surowa = stara.unwrap_or_default();
    let bom = surowa.starts_with('\u{feff}');
    let tekst = surowa.trim_start_matches('\u{feff}');
    let crlf = tekst.contains("\r\n");
    let tekst = tekst.replace("\r\n", "\n");
    let poczatek = tekst.find(ZNACZNIK_START);
    let razem = poczatek.and_then(|a| {
        let koniec = a + tekst[a..].find(ZNACZNIK_KONIEC)?;
        tekst[a..koniec].find("\n**Razem:** ").map(|r| a + r)
    });
    let Some(razem) = razem else {
        let dzien = DzienPracy { data, sesje: vec![wpis.clone()], cel_min, ..DzienPracy::default() };
        return aktualizuj_tresc(stara, &dzien);
    };
    // minuty dnia przed dopisaniem: z frontmattera, a bez niego suma „· N min” z linii bloku
    let (frontmatter, _) = rozdziel_frontmatter(&tekst);
    let z_frontmattera = frontmatter
        .as_ref()
        .and_then(|f| f.iter().find_map(|l| l.strip_prefix("minuty:").and_then(|m| m.trim().parse::<u32>().ok())));
    let przed = z_frontmattera.unwrap_or_else(|| {
        let a = poczatek.unwrap_or_default();
        tekst[a..razem]
            .lines()
            .filter(|l| l.starts_with("- ["))
            .filter_map(|l| l.split(" · ").find_map(|c| c.strip_suffix(" min").and_then(|m| m.parse::<u32>().ok())))
            .sum()
    });
    let nowe = przed + wpis.minuty;
    // linia „**Razem:** …”: zmienia się tylko czas przed „ z celu” albo „ · **Plan:**”
    let start_razem = razem + 1;
    let koniec_razem = tekst[start_razem..].find('\n').map_or(tekst.len(), |k| start_razem + k);
    let linia_razem = &tekst[start_razem..koniec_razem];
    let po_czasie = ["z celu ", "· **Plan:**"]
        .iter()
        .filter_map(|w| linia_razem.find(w))
        .min()
        .map_or("", |i| &linia_razem[i - 1..]);
    let nowa_razem = format!("**Razem:** {}{po_czasie}", czas::minuty_tekst(nowe));
    // `razem` wskazuje pustą linię przed „Razem”: nowa linia staje za ostatnią sesją (albo pod nagłówkiem)
    let mut wynik = format!("{}{}\n\n{nowa_razem}{}", &tekst[..razem], linia(wpis), &tekst[koniec_razem..]);
    if z_frontmattera.is_some() {
        let z_minutami = match rozdziel_frontmatter(&wynik) {
            (Some(f), reszta) => {
                Some(format!("---\n{}\n---\n{reszta}", ustaw_pola(f, &[("minuty", nowe.to_string())]).join("\n")))
            }
            _ => None,
        };
        if let Some(t) = z_minutami {
            wynik = t;
        }
    }
    if crlf {
        wynik = wynik.replace('\n', "\r\n");
    }
    if bom {
        wynik.insert(0, '\u{feff}');
    }
    wynik
}

/// Zapis wpisu do dziennika wcześniejszego dnia (`dopisz_do_tresci`).
pub fn dopisz(folder: &Path, data: NaiveDate, wpis: &WpisSesji, cel_min: u32) -> Result<(), String> {
    folder_dziennika(folder)?;
    let plik = sciezka_pliku(folder, data);
    let stara = match std::fs::read_to_string(&plik) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("nie mogę przeczytać {}: {e}", plik.display())),
    };
    let nowa = dopisz_do_tresci(stara.as_deref(), data, wpis, cel_min);
    pliki::zapisz_atomowo(&plik, nowa.as_bytes()).map_err(|e| format!("nie mogę zapisać {}: {e}", plik.display()))
}

pub fn sciezka_pliku(folder: &Path, data: NaiveDate) -> PathBuf {
    folder.join(format!("{}.md", czas::data_iso(data)))
}

/// Tworzy sam folder dziennika, jeśli istnieje folder nad nim (vault), ale nie zakłada całych ścieżek.
fn folder_dziennika(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() {
        match folder.parent() {
            Some(vault) if vault.is_dir() => {
                std::fs::create_dir(folder).map_err(|e| format!("nie mogę utworzyć {}: {e}", folder.display()))?
            }
            _ => return Err(format!("folder dziennika {} jest niedostępny", folder.display())),
        }
    }
    Ok(())
}

/// Zapisuje dzień do pliku w vaulcie (folder dziennika jak w `folder_dziennika`).
pub fn zapisz(folder: &Path, dzien: &DzienPracy) -> Result<(), String> {
    folder_dziennika(folder)?;
    let plik = sciezka_pliku(folder, dzien.data);
    // Bez zdejmowania BOM: `aktualizuj_tresc` zostawia go w notatce.
    let stara = match std::fs::read_to_string(&plik) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("nie mogę przeczytać {}: {e}", plik.display())),
    };
    let nowa = aktualizuj_tresc(stara.as_deref(), dzien);
    if stara.as_deref() == Some(nowa.as_str()) {
        return Ok(());
    }
    pliki::zapisz_atomowo(&plik, nowa.as_bytes()).map_err(|e| format!("nie mogę zapisać {}: {e}", plik.display()))
}

#[cfg(test)]
mod testy {
    use super::*;
    use crate::czas::chwila;

    /// Przykład z B3 (lekko pochwalająca, plan 2 z 4).
    const PRZYKLAD: &str = "---
data: 2026-10-30
minuty: 132
cel_min: 240
zaplanowane: 4
zrobione: 2
---
<!-- widget:start -->
## Praca · 30.10.2026

- [x] 09:12–10:05 · Scenariusz: intro · 47 min (szac. 60) · Film #1 · FIFA
- [ ] 10:20–11:05 · Montaż: plansze 1–5 · 45 min · w toku · Film #1 · FIFA
- [x] 11:30–12:10 · Miniatura · 40 min (szac. 30) · Film #1 · FIFA

**Razem:** 2 h 12 min z celu 4 h · **Plan:** 2 z 4 zadań

### Podsumowanie dnia
Reakcja: lekko pochwalająca
Na jutro: Montaż: plansze 1–5, Odpisać na maila od montażysty
<!-- widget:end -->
";

    fn wpis(zadanie: &str, szac: u32, start: &str, koniec: &str, minuty: u32, zrobione: bool) -> WpisSesji {
        WpisSesji {
            projekt: "Film #1 · FIFA".into(),
            zadanie: zadanie.into(),
            szac_min: Some(szac),
            start: chwila(start),
            koniec: chwila(koniec),
            sekundy: i64::from(minuty) * 60,
            minuty,
            zrobione,
            dzwiek: false,
            komentarz: None,
            reczny: false,
        }
    }

    fn dzien_z_przykladu() -> DzienPracy {
        DzienPracy {
            data: NaiveDate::from_ymd_opt(2026, 10, 30).unwrap(),
            sesje: vec![
                wpis("Scenariusz: intro", 60, "2026-10-30T09:12:00+01:00", "2026-10-30T10:05:00+01:00", 47, true),
                wpis("Montaż: plansze 1–5", 120, "2026-10-30T10:20:00+01:00", "2026-10-30T11:05:00+01:00", 45, false),
                wpis("Miniatura", 30, "2026-10-30T11:30:00+01:00", "2026-10-30T12:10:00+01:00", 40, true),
            ],
            cel_min: 240,
            zaplanowane: 4,
            zrobione: 2,
            podsumowanie: Some(Podsumowanie {
                reakcja: "lekko pochwalająca".into(),
                na_jutro: vec!["Montaż: plansze 1–5".into(), "Odpisać na maila od montażysty".into()],
            }),
        }
    }

    #[test]
    fn nowy_plik_jak_w_specyfikacji() {
        assert_eq!(aktualizuj_tresc(None, &dzien_z_przykladu()), PRZYKLAD);
    }

    #[test]
    fn bez_podsumowania_blok_konczy_sie_linia_razem() {
        let dzien = DzienPracy { podsumowanie: None, ..dzien_z_przykladu() };
        let tresc = aktualizuj_tresc(None, &dzien);
        assert!(tresc.contains("**Plan:** 2 z 4 zadań\n<!-- widget:end -->\n"));
        assert!(!tresc.contains("Podsumowanie dnia"));
    }

    #[test]
    fn wroc_do_pracy_usuwa_podsumowanie_i_zachowuje_notatki() {
        let stara = format!("# Moje notatki\n\n{PRZYKLAD}\n## Wieczór\n- coś\n");
        let dzien = DzienPracy { podsumowanie: None, ..dzien_z_przykladu() };
        let nowa = aktualizuj_tresc(Some(&stara), &dzien);
        assert!(!nowa.contains("Podsumowanie dnia"));
        assert!(nowa.ends_with("<!-- widget:end -->\n\n## Wieczór\n- coś\n"));
        // Frontmatter bez notatek powstaje przed nimi.
        assert!(
            nowa.starts_with("---\ndata: 2026-10-30\nminuty: 132\ncel_min: 240\nzaplanowane: 4\nzrobione: 2\n---\n")
        );
    }

    #[test]
    fn notatka_z_wersji_1_dostaje_nowe_pola_we_frontmatterze() {
        let stara = "---\ndata: 2026-10-30\nminuty: 92\nzrobione: 1\ntags: [praca]\n---\n<!-- widget:start -->\nstary blok\n<!-- widget:end -->\n";
        let nowa = aktualizuj_tresc(Some(stara), &dzien_z_przykladu());
        assert!(nowa.starts_with(
            "---\ndata: 2026-10-30\nminuty: 132\nzrobione: 2\ntags: [praca]\ncel_min: 240\nzaplanowane: 4\n---\n<!-- widget:start -->\n## Praca"
        ));
        assert!(!nowa.contains("stary blok"));
    }

    #[test]
    fn plik_bez_bloku_i_bez_frontmattera() {
        let nowa = aktualizuj_tresc(Some("Tylko notatka\n"), &dzien_z_przykladu());
        assert!(nowa.starts_with("---\ndata: 2026-10-30\n"));
        assert!(nowa.ends_with("<!-- widget:end -->\n\nTylko notatka\n"));
    }

    #[test]
    fn zachowuje_crlf_i_bom() {
        let stary = format!("\u{feff}{}", PRZYKLAD.replace('\n', "\r\n")).replace("2 h 12 min z celu", "1 min z celu");
        let nowy = aktualizuj_tresc(Some(&stary), &dzien_z_przykladu());
        assert_eq!(nowy, format!("\u{feff}{}", PRZYKLAD.replace('\n', "\r\n")));
    }

    #[test]
    fn zapis_na_dysk_zachowuje_bom_i_crlf_notatki() {
        let katalog = tempfile::tempdir().unwrap();
        let dzien = dzien_z_przykladu();
        let plik = sciezka_pliku(katalog.path(), dzien.data);
        let stary = format!("\u{feff}{PRZYKLAD}\nMoje notatki\n")
            .replace('\n', "\r\n")
            .replace("2 h 12 min z celu", "1 min z celu");
        std::fs::write(&plik, &stary).unwrap();
        zapisz(katalog.path(), &dzien).unwrap();
        let zapisany = std::fs::read_to_string(&plik).unwrap();
        assert!(zapisany.starts_with("\u{feff}---\r\n"), "BOM zostaje: {:?}", &zapisany[..12]);
        assert!(zapisany.ends_with("\r\nMoje notatki\r\n"), "notatka poza blokiem zostaje");
        assert!(zapisany.contains("2 h 12 min z celu"));
        assert!(!zapisany.replace("\r\n", "").contains('\n'), "same CRLF");
    }

    #[test]
    fn zapis_bez_zmian_nie_dotyka_pliku_z_bom() {
        let katalog = tempfile::tempdir().unwrap();
        let dzien = dzien_z_przykladu();
        let plik = sciezka_pliku(katalog.path(), dzien.data);
        let tresc = format!("\u{feff}{PRZYKLAD}");
        std::fs::write(&plik, &tresc).unwrap();
        let przed = std::fs::metadata(&plik).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        zapisz(katalog.path(), &dzien).unwrap();
        assert_eq!(std::fs::read_to_string(&plik).unwrap(), tresc);
        assert_eq!(std::fs::metadata(&plik).unwrap().modified().unwrap(), przed, "brak zmian: brak zapisu");
    }

    #[test]
    fn zadanie_bez_projektu_i_jedno_zaplanowane() {
        let mut w = wpis("Luźne", 10, "2026-10-30T09:00:00+01:00", "2026-10-30T09:10:00+01:00", 10, true);
        w.projekt = BEZ_PROJEKTU.into();
        assert_eq!(linia(&w), "- [x] 09:00–09:10 · Luźne · 10 min (szac. 10)");
        let d = DzienPracy { sesje: vec![w], zaplanowane: 1, zrobione: 1, ..DzienPracy::default() };
        assert!(d.blok().contains("**Plan:** 1 z 1 zadania"));
        w = wpis("Bez szacunku", 0, "2026-10-30T09:00:00+01:00", "2026-10-30T09:05:00+01:00", 5, true);
        w.szac_min = None;
        assert_eq!(linia(&w), "- [x] 09:00–09:05 · Bez szacunku · 5 min · Film #1 · FIFA");
    }

    #[test]
    fn zapis_tworzy_tylko_folder_dziennika() {
        let vault = tempfile::tempdir().unwrap();
        let folder = vault.path().join("Dziennik pracy");
        zapisz(&folder, &dzien_z_przykladu()).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("2026-10-30.md")).unwrap(), PRZYKLAD);
        let brak = vault.path().join("brak").join("Dziennik pracy");
        assert!(zapisz(&brak, &dzien_z_przykladu()).is_err());
        assert!(!brak.exists());
    }

    #[test]
    fn komentarz_sesji_na_koncu_linii() {
        let mut w = wpis("Planowanie", 30, "2026-10-30T08:30:00+01:00", "2026-10-30T08:50:00+01:00", 20, true);
        w.komentarz = komentarz_sesji("  ustalone:\n montaż  w piątek ");
        assert_eq!(
            linia(&w),
            "- [x] 08:30–08:50 · Planowanie · 20 min (szac. 30) · Film #1 · FIFA — ustalone: montaż w piątek"
        );
        w.zrobione = false;
        w.dzwiek = true;
        assert_eq!(
            linia(&w),
            "- [ ] 08:30–08:50 · Planowanie · 20 min · w toku · Film #1 · FIFA · 40 Hz — ustalone: montaż w piątek"
        );
        assert_eq!(komentarz_sesji(" \n "), None, "pusty to brak komentarza");
        assert_eq!(komentarz_sesji(&"a".repeat(600)).map(|k| k.chars().count()), Some(500));
    }

    fn reczny(minuty: u32, zrobione: bool) -> WpisSesji {
        let mut w = wpis(
            "Montaż: plansze 1–5",
            120,
            "2026-11-02T18:00:00+01:00",
            "2026-11-02T18:00:00+01:00",
            minuty,
            zrobione,
        );
        w.reczny = true;
        w
    }

    #[test]
    fn wpis_reczny_ma_zamiast_godzin_slowo_recznie() {
        assert_eq!(linia(&reczny(45, false)), "- [ ] ręcznie · Montaż: plansze 1–5 · 45 min · w toku · Film #1 · FIFA");
        let mut w = reczny(30, true);
        w.komentarz = Some("w pociągu".into());
        assert_eq!(linia(&w), "- [x] ręcznie · Montaż: plansze 1–5 · 30 min (szac. 120) · Film #1 · FIFA — w pociągu");
    }

    #[test]
    fn dopisanie_do_wczesniejszego_dnia_zmienia_tylko_linie_razem_i_minuty() {
        let d = dzien_z_przykladu();
        let stara = aktualizuj_tresc(Some("---\ntags: [dziennik]\n---\nNotatka rano.\n"), &d);
        let nowa = dopisz_do_tresci(Some(&stara), d.data, &reczny(45, false), 240);
        let oczekiwana = stara
            .replace("minuty: 132", "minuty: 177")
            .replace(
                "· 40 min (szac. 30) · Film #1 · FIFA\n\n**Razem:** 2 h 12 min z celu",
                "· 40 min (szac. 30) · Film #1 · FIFA\n- [ ] ręcznie · Montaż: plansze 1–5 · 45 min · w toku · Film #1 · FIFA\n\n**Razem:** 2 h 57 min z celu",
            );
        assert_ne!(stara, oczekiwana, "zamiany muszą coś trafić");
        assert_eq!(nowa, oczekiwana);
        // CRLF i BOM zostają
        let windows = format!("\u{feff}{}", stara.replace('\n', "\r\n"));
        assert_eq!(
            dopisz_do_tresci(Some(&windows), d.data, &reczny(45, false), 240),
            format!("\u{feff}{}", oczekiwana.replace('\n', "\r\n"))
        );
    }

    #[test]
    fn dopisanie_do_dnia_bez_bloku_zaklada_blok() {
        let data = NaiveDate::from_ymd_opt(2026, 11, 2).unwrap();
        let nowa = dopisz_do_tresci(None, data, &reczny(45, true), 0);
        assert!(nowa.contains("minuty: 45\n"), "{nowa}");
        assert!(nowa.contains("\n- [x] ręcznie · Montaż: plansze 1–5 · 45 min (szac. 120) · Film #1 · FIFA\n\n**Razem:** 45 min · **Plan:** 0 z 0 zadań"), "{nowa}");
        // drugi wpis do tego samego dnia: linia za pierwszą, bez „z celu”
        let druga = dopisz_do_tresci(Some(&nowa), data, &reczny(15, false), 0);
        assert!(druga.contains("minuty: 60\n"), "{druga}");
        assert!(druga.contains("· FIFA\n- [ ] ręcznie · Montaż: plansze 1–5 · 15 min · w toku · Film #1 · FIFA\n\n**Razem:** 1 h · **Plan:** 0 z 0 zadań"), "{druga}");
    }

    #[test]
    fn bez_celu_razem_bez_porownania() {
        let mut d = dzien_z_przykladu();
        d.cel_min = 0;
        let blok = d.blok();
        assert!(blok.contains("**Razem:** 2 h 12 min · **Plan:** 2 z 4 zadań"), "{blok}");
        assert!(!blok.contains("z celu"));
    }

    #[test]
    fn linia_z_dzwiekiem_konczy_sie_znacznikiem_40_hz() {
        let mut w = wpis("Scenariusz: intro", 60, "2026-10-30T09:12:00+01:00", "2026-10-30T10:05:00+01:00", 47, true);
        assert_eq!(linia(&w), "- [x] 09:12–10:05 · Scenariusz: intro · 47 min (szac. 60) · Film #1 · FIFA");
        w.dzwiek = true;
        assert_eq!(linia(&w), "- [x] 09:12–10:05 · Scenariusz: intro · 47 min (szac. 60) · Film #1 · FIFA · 40 Hz");
        let mut w =
            wpis("Montaż: plansze 1–5", 120, "2026-10-30T10:20:00+01:00", "2026-10-30T11:05:00+01:00", 45, false);
        w.dzwiek = true;
        assert_eq!(linia(&w), "- [ ] 10:20–11:05 · Montaż: plansze 1–5 · 45 min · w toku · Film #1 · FIFA · 40 Hz");
        w.projekt = String::new();
        assert_eq!(linia(&w), "- [ ] 10:20–11:05 · Montaż: plansze 1–5 · 45 min · w toku · 40 Hz");
    }

    #[test]
    fn wpis_sesji_z_dziennika_wersji_2_nie_ma_znacznika() {
        let json = r#"{"projekt":"P","zadanie":"Z","szac_min":null,"start":"2026-10-30T09:12:00+01:00","koniec":"2026-10-30T10:05:00+01:00","sekundy":60,"minuty":1,"zrobione":true}"#;
        assert!(!serde_json::from_str::<WpisSesji>(json).unwrap().dzwiek);
    }
}
