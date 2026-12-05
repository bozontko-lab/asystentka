// Okno Hubu (etap 3): Hub z vaulta (`_System/Hub/view.js` i `view.css`) w oknie aplikacji,
// bez Obsidiana. Kod Hubu jest jeden: ten sam plik działa w Obsidianie przez Dataview, a tutaj
// przez odpowiedniki z hub-dane.ts i hub-obsidian.ts. Pliki czyta i zapisuje Rust (komendy
// `hub_*`), a zmiany w vaulcie przychodzą zdarzeniem `hub-zmiana` od obserwatora folderu.

import "./kolory.css";
import "./hub.css";

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { error as logBlad } from "@tauri-apps/plugin-log";

import { el } from "./dom";
import { type PlikVaulta, StronyVaulta, jestNotatka } from "./hub-dane";
import {
  type KanalHubu,
  type StanVaulta,
  type WynikZapisu,
  Zasoby,
  normalizuj,
  utworzApp,
  utworzRequire,
  zrodloWidoku,
} from "./hub-obsidian";
import { wTauri } from "./most";

/** Odpowiedź `hub_start`: folder Hubu w vaulcie, imię dla `input` i powód, gdy Hub nie może ruszyć. */
interface StartHubu {
  folder: string;
  imie: string;
  blad: string | null;
}

/** Odpowiedź `hub_skan`: pliki (ścieżka, czas zmiany w ms, rozmiar) i foldery vaulta. */
interface Skan {
  pliki: { s: string; m: number; r: number }[];
  foldery: string[];
}

/**
 * Licznik Saichan dla Hubu (`window.hqSaichan`): ▶ przy zadaniu. `projekt` to nagłówek sekcji
 * w `Zadania.md`, `zadanie` tekst bez pól, jak klucz zadania w Saichan. Z `przelacz` trwająca
 * sesja innego zadania kończy się jak po Przerwij; bez niego start się nie udaje. Obietnica
 * odrzucona niesie komunikat dla użytkownika. W Obsidianie tego obiektu nie ma.
 */
export interface SaichanHubu {
  rozpocznij(projekt: string, zadanie: string, opcje?: { przelacz?: boolean }): Promise<void>;
  /** Trwająca sesja, jak przyciski widgetu: pauza, wznowienie, Zrobione (ptaszek w pliku) i Przerwij. */
  pauza(): Promise<void>;
  wznow(): Promise<void>;
  zrobione(): Promise<void>;
  przerwij(): Promise<void>;
  /** Komentarz do trwającej sesji (pusty usuwa); trafia do jej wpisu w dzienniku. */
  komentarz(tekst: string): Promise<void>;
  /** Czas zrobiony bez licznika: minuty do zadania i wpis „ręcznie” w dzienniku dnia `dzien` (RRRR-MM-DD). */
  dopiszCzas(c: CzasReczny): Promise<void>;
}

export interface CzasReczny {
  projekt: string;
  zadanie: string;
  minuty: number;
  dzien: string;
  zrobione?: boolean;
  komentarz?: string;
}

declare global {
  interface Window {
    __hubWidok?: (dv: unknown, input: unknown) => Promise<unknown>;
    hqSaichan?: SaichanHubu;
  }
}

const kontener = document.getElementById("kontener") as HTMLElement;
const okno = document.getElementById("okno") as HTMLElement;
const powiadomienia = document.getElementById("powiadomienia") as HTMLElement;

const opis = (e: unknown): string => (e instanceof Error ? e.stack || e.message : String(e));

function zglos(tekst: string): void {
  console.error(tekst);
  void logBlad(`hub: ${tekst}`).catch(() => undefined);
}
window.addEventListener("error", (e) => zglos(`${e.message} (${e.filename}:${e.lineno})`));
window.addEventListener("unhandledrejection", (e) => zglos(opis(e.reason)));

function powiadom(tekst: string): HTMLElement {
  const p = el("div", { class: "hub-powiadomienie", role: "status" }, tekst);
  powiadomienia.append(p);
  setTimeout(() => p.remove(), 6000);
  return p;
}

/** `new Notice(tekst)` z Obsidiana: dymek w rogu okna. */
class Powiadomienie {
  private readonly element: HTMLElement;

  constructor(tekst: unknown) {
    this.element = powiadom(String(tekst));
  }

  setMessage(tekst: unknown): this {
    this.element.textContent = String(tekst);
    return this;
  }

  hide(): void {
    this.element.remove();
  }
}

function komunikat(tytul: string, tresc: string, szczegoly?: string): void {
  kontener.replaceChildren(
    el("div", { class: "hub-komunikat" }, el("h1", {}, tytul), el("p", {}, tresc), szczegoly ? el("pre", {}, szczegoly) : null),
  );
}

const kanal: KanalHubu = {
  czytaj: async (sciezka) => (await invoke<(string | null)[]>("hub_czytaj", { sciezki: [sciezka] }))[0] ?? null,
  zapisz: (sciezka, oczekiwany, nowy) => invoke<WynikZapisu>("hub_zapisz", { sciezka, oczekiwany, nowy }),
  utworz: (sciezka, tresc) => invoke("hub_utworz", { sciezka, tresc }),
  utworzFolder: (sciezka) => invoke("hub_utworz_folder", { sciezka }),
  przenies: (z, cel) => invoke("hub_przenies", { z, cel }),
  otworz: (sciezka) => invoke("hub_otworz", { sciezka }),
  otworzAdres: (adres) => invoke("hub_otworz_adres", { adres }),
  zasob: (sciezka) => invoke<ArrayBuffer>("hub_zasob", { sciezka }),
};

// ---- stan okna -------------------------------------------------------------------------

const stan: StanVaulta = { pliki: new Map(), foldery: new Set() };
let start: StartHubu | null = null;
let widok: Window["__hubWidok"];
/** Czas zmiany i rozmiar `view.js` i `view.css` z ostatniego wczytania: zmiana pliku wczytuje go od nowa. */
let wersjaKodu = "";
let wersjaCss = "";
const arkusz = new CSSStyleSheet();
document.adoptedStyleSheets = [...document.adoptedStyleSheets, arkusz];
/** Treść `dzien.json` Saichan dla `require("fs")` w Hubie i jej skrót: plan, sesja, zamknięcie. */
let dzien: string | null = null;
let podpisDnia = "";

const zasoby = new Zasoby(
  (sciezka) => kanal.zasob(sciezka),
  (znacznik, adres) => {
    for (const img of document.querySelectorAll("img")) if (img.getAttribute("src") === znacznik) img.src = adres;
  },
  zglos,
);

const app = utworzApp(
  kanal,
  () => stan,
  {
    zapisano: () => zaplanuj(150, true),
    odswiez: () => zaplanuj(0, true),
    powiadom: (tekst) => void powiadom(tekst),
  },
  zasoby,
);

/** Komenda widgetu dla trwającej sesji; po niej Hub rysuje się od nowa ze świeżym dzien.json. */
async function sesja(komenda: "pauza" | "wznow" | "zrobione" | "przerwij"): Promise<void> {
  await invoke(komenda);
  zaplanuj(0, true);
}

const saichan: SaichanHubu = {
  async rozpocznij(projekt, zadanie, opcje = {}) {
    await invoke("hub_rozpocznij", { projekt, zadanie, przelacz: Boolean(opcje.przelacz) });
    // Nowa sesja jest już w dzien.json: Hub rysuje się od nowa z licznikiem na tym zadaniu.
    zaplanuj(0, true);
  },
  pauza: () => sesja("pauza"),
  wznow: () => sesja("wznow"),
  zrobione: () => sesja("zrobione"),
  przerwij: () => sesja("przerwij"),
  async komentarz(tekst) {
    await invoke("hub_komentarz", { tekst });
    zaplanuj(0, true);
  },
  async dopiszCzas(c) {
    await invoke("hub_dopisz_czas", {
      projekt: c.projekt,
      zadanie: c.zadanie,
      minuty: c.minuty,
      dzien: c.dzien,
      zrobione: !!c.zrobione,
      komentarz: c.komentarz ?? "",
    });
    zaplanuj(0, true);
  },
};

// ---- dane z dysku ----------------------------------------------------------------------

/** Przegląd vaulta: nowe i zmienione notatki czyta od nowa. `true`, gdy coś się zmieniło. */
async function wczytajVault(): Promise<boolean> {
  const skan = await invoke<Skan>("hub_skan");
  const pliki = new Map<string, PlikVaulta>();
  const doCzytania: string[] = [];
  let zmiana = skan.pliki.length !== stan.pliki.size;
  for (const w of skan.pliki) {
    const stary = stan.pliki.get(w.s);
    if (stary && stary.mtime === w.m && stary.rozmiar === w.r) {
      pliki.set(w.s, stary);
      continue;
    }
    zmiana = true;
    pliki.set(w.s, { sciezka: w.s, mtime: w.m, rozmiar: w.r, tekst: null });
    if (jestNotatka(w.s)) doCzytania.push(w.s);
  }
  if (doCzytania.length) {
    const teksty = await invoke<(string | null)[]>("hub_czytaj", { sciezki: doCzytania });
    doCzytania.forEach((s, i) => {
      const p = pliki.get(s);
      if (p) p.tekst = teksty[i] ?? null;
    });
  }
  const foldery = new Set(skan.foldery);
  if (foldery.size !== stan.foldery.size || [...foldery].some((f) => !stan.foldery.has(f))) zmiana = true;
  stan.pliki = pliki;
  stan.foldery = foldery;
  return zmiana;
}

function podpisZDnia(tekst: string | null): string {
  if (tekst === null) return "";
  try {
    const d = JSON.parse(tekst) as Record<string, unknown>;
    const s = d.sesja as Record<string, unknown> | null | undefined;
    const sesja = s
      ? [s.projekt, s.zadanie, s.start, Boolean(s.pauza), Array.isArray(s.odcinki) ? s.odcinki.length : 0, s.komentarz ?? null]
      : null;
    return JSON.stringify([d.data, d.zamkniety, d.plan, sesja, Array.isArray(d.sesje) ? d.sesje.length : 0]);
  } catch {
    return tekst;
  }
}

/** Świeży `dzien.json`. `true`, gdy zmienił się plan, sesja albo zamknięcie dnia. */
async function wczytajDzien(): Promise<boolean> {
  dzien = await invoke<string | null>("hub_dzien");
  const podpis = podpisZDnia(dzien);
  const zmiana = podpis !== podpisDnia;
  podpisDnia = podpis;
  return zmiana;
}

async function zaladujKod(sciezka: string): Promise<void> {
  widok = undefined;
  const kod = await kanal.czytaj(sciezka);
  if (kod === null) throw new Error(`Nie ma pliku ${sciezka}`);
  const adres = URL.createObjectURL(new Blob([zrodloWidoku(kod)], { type: "text/javascript" }));
  window.__hubWidok = undefined;
  let bladSkladni = "";
  const lapacz = (e: ErrorEvent) => {
    bladSkladni = `${e.message} (view.js, linia ${Math.max(1, e.lineno - 1)})`;
  };
  window.addEventListener("error", lapacz);
  try {
    await new Promise<void>((ok, zle) => {
      const skrypt = el("script", { src: adres });
      skrypt.addEventListener("load", () => {
        skrypt.remove();
        ok();
      });
      skrypt.addEventListener("error", () => {
        skrypt.remove();
        zle(new Error(`Nie mogę wczytać ${sciezka}`));
      });
      document.head.append(skrypt);
    });
  } finally {
    window.removeEventListener("error", lapacz);
    URL.revokeObjectURL(adres);
  }
  if (typeof window.__hubWidok !== "function") throw new Error(bladSkladni || `${sciezka} się nie wczytał`);
  widok = window.__hubWidok;
}

/** Wczytuje od nowa `view.js` i `view.css`, gdy zmieniły się na dysku. `true`, gdy coś wczytał. */
async function sprawdzKod(folder: string): Promise<boolean> {
  const wersja = (s: string) => {
    const p = stan.pliki.get(s);
    return p ? `${p.mtime}:${p.rozmiar}` : "";
  };
  const js = `${folder}/view.js`;
  const css = `${folder}/view.css`;
  let zmiana = false;
  if (wersja(css) !== wersjaCss) {
    wersjaCss = wersja(css);
    arkusz.replaceSync(wersjaCss ? ((await kanal.czytaj(css)) ?? "") : "");
    zmiana = true;
  }
  if (wersja(js) !== wersjaKodu) {
    wersjaKodu = wersja(js);
    if (!wersjaKodu) {
      widok = undefined;
      throw new Error(`W vaulcie nie ma ${js}. Hub w aplikacji wczytuje ten sam plik, co notatka HQ w Obsidianie.`);
    }
    await zaladujKod(js);
    zmiana = true;
  }
  return zmiana;
}

// ---- rysowanie -------------------------------------------------------------------------

/** Tło okna jak tło Hubu (zmienna `--tlo` z view.css), żeby brzegi okna nie odstawały. */
function dopasujTlo(): void {
  const korzen = kontener.querySelector(".hq-root");
  const tlo = korzen ? getComputedStyle(korzen).getPropertyValue("--tlo").trim() : "";
  okno.style.backgroundColor = tlo;
  document.body.style.backgroundColor = tlo;
}

async function rysuj(input: { imie: string }): Promise<void> {
  if (!widok) return;
  const y = okno.scrollTop;
  kontener.replaceChildren();
  const strony = new StronyVaulta(stan.pliki.values());
  const dv = {
    container: kontener,
    page: (sciezka: unknown) => strony.page(sciezka),
    pages: (zrodlo?: string) => strony.pages(zrodlo),
    io: {
      load: async (sciezka: string) => {
        const s = normalizuj(sciezka);
        const p = stan.pliki.get(s);
        if (p && p.tekst !== null) return p.tekst;
        return (await kanal.czytaj(s)) ?? undefined;
      },
    },
    view: () => Promise.reject(new Error("dv.view wewnątrz Hubu nie działa w oknie aplikacji")),
  };
  try {
    await widok(dv, input);
  } catch (e) {
    zglos(`view.js: ${opis(e)}`);
    kontener.prepend(el("div", { class: "hub-komunikat hub-blad" }, el("h1", {}, "Hub zgłosił błąd"), el("pre", {}, opis(e))));
  }
  okno.scrollTop = y;
  dopasujTlo();
}

let trwa = false;
let jeszczeRaz = false;
let wymusRysowanie = true;
let zegar: ReturnType<typeof setTimeout> | undefined;

/** Odświeżenie za `ms` (kolejne wezwania przesuwają termin); `wymus` rysuje Hub nawet bez zmian w plikach. */
function zaplanuj(ms: number, wymus = false): void {
  wymusRysowanie ||= wymus;
  clearTimeout(zegar);
  zegar = setTimeout(() => void odswiez().catch((e: unknown) => zglos(opis(e))), ms);
}

async function odswiez(): Promise<void> {
  if (!start) return;
  if (trwa) {
    jeszczeRaz = true;
    return;
  }
  trwa = true;
  try {
    const wymus = wymusRysowanie;
    wymusRysowanie = false;
    const pliki = await wczytajVault();
    const kod = await sprawdzKod(start.folder);
    const dzienZmieniony = await wczytajDzien();
    if (wymus || pliki || kod || dzienZmieniony) await rysuj({ imie: start.imie });
  } catch (e) {
    zglos(opis(e));
    komunikat("Hub się nie wczytał", e instanceof Error ? e.message : String(e));
  } finally {
    trwa = false;
    if (jeszczeRaz) {
      jeszczeRaz = false;
      zaplanuj(50);
    }
  }
}

let zegarDnia: ReturnType<typeof setTimeout> | undefined;
/** Sam `dzien.json` (licznik, plan): Hub rysuje się od nowa tylko wtedy, gdy zmienił się plan albo sesja. */
function zaplanujDzien(): void {
  clearTimeout(zegarDnia);
  zegarDnia = setTimeout(() => {
    void wczytajDzien()
      .then((zmiana) => {
        if (zmiana) zaplanuj(0, true);
      })
      .catch((e: unknown) => zglos(opis(e)));
  }, 500);
}

// ---- zachowanie okna -------------------------------------------------------------------

// Link bez własnej obsługi w Hubie nie może przełączyć strony okna: notatkę otwiera Obsidian, adres przeglądarka.
document.addEventListener("click", (e) => {
  const a = e.target instanceof Element ? e.target.closest("a[href]") : null;
  if (!a || e.defaultPrevented) return;
  e.preventDefault();
  const href = a.getAttribute("href") ?? "";
  if (/^(?:https?:|mailto:)/i.test(href)) kanal.otworzAdres(href).catch((b: unknown) => zglos(opis(b)));
  else if (href && !href.startsWith("#")) app.workspace.openLinkText(href);
});
document.addEventListener("auxclick", (e) => {
  if (e.target instanceof Element && e.target.closest("a[href]")) e.preventDefault();
});
// Menu przeglądarki (Wstecz, Odśwież, Drukuj) nie pasuje do okna aplikacji; pola tekstowe je zachowują.
document.addEventListener("contextmenu", (e) => {
  if (!(e.target instanceof Element && e.target.closest("input, textarea, [contenteditable='true']"))) e.preventDefault();
});
window.open = (adres?: string | URL) => {
  if (adres) kanal.otworzAdres(String(adres)).catch((b: unknown) => zglos(opis(b)));
  return null;
};

async function uruchom(): Promise<void> {
  if (!wTauri()) {
    komunikat("Hub", "To okno działa tylko w aplikacji: otwórz Hub skrótem na pulpicie albo z menu ikony w zasobniku.");
    return;
  }
  // To, co Hub w Obsidianie ma jako zmienne globalne.
  Object.assign(window, {
    app,
    hqSaichan: saichan,
    Notice: Powiadomienie,
    require: utworzRequire(() => dzien),
    process: { env: { APPDATA: "%APPDATA%" }, platform: "win32" },
  });
  start = await invoke<StartHubu>("hub_start");
  if (start.blad) {
    komunikat("Hub nie może wystartować", start.blad);
    return;
  }
  await listen("hub-zmiana", () => zaplanuj(300));
  await listen("migawka", () => zaplanujDzien());
  // Saichan zapisuje dzien.json co 30 s, gdy licznik chodzi; Hub uznaje ciszę ponad 2 min za wyłączony widget.
  setInterval(zaplanujDzien, 10_000);
  // Zapas na wypadek, gdy system nie zgłasza zmian w folderze (np. dysk sieciowy): przegląd co minutę.
  setInterval(() => zaplanuj(0), 60_000);
  zaplanuj(0, true);
}

uruchom().catch((e: unknown) => {
  zglos(opis(e));
  komunikat("Hub się nie wczytał", e instanceof Error ? e.message : String(e));
});
