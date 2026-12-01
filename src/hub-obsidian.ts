// Obsidian dla Hubu w oknie aplikacji (etap 3): `app.vault`, `app.fileManager`,
// `app.workspace`, `app.commands`, `Notice` i `require("fs")` w takim zakresie, w jakim
// używa ich view.js z vaulta.
//
// Zapisy idą przez Rust (`KanalHubu`): świeży odczyt, zmiana, zapis tylko wtedy, gdy plik
// jest wciąż taki, z jakiego powstała zmiana (inaczej całość od nowa, do trzech razy),
// zapis atomowy i kopia `Zadania.md`. Frontmatter zmienia się linia po linii: pola,
// których Hub nie ruszył, zostają w pliku bajt w bajt.

import { type PlikVaulta, type Wartosc, celLinku, czytajFrontmatter, jestNotatka } from "./hub-dane";

export type WynikZapisu = "zapisano" | "bez_zmian" | "konflikt";

/** Pliki vaulta po stronie Rusta. Ścieżki są względne, z ukośnikami `/`. */
export interface KanalHubu {
  /** Świeża treść pliku (bez BOM-u) albo `null`, gdy pliku nie ma. */
  czytaj(sciezka: string): Promise<string | null>;
  /** Zapisuje `nowy` tylko wtedy, gdy plik ma wciąż treść `oczekiwany`. */
  zapisz(sciezka: string, oczekiwany: string, nowy: string): Promise<WynikZapisu>;
  /** Nowa notatka; istniejącego pliku nie nadpisuje. */
  utworz(sciezka: string, tresc: string): Promise<void>;
  utworzFolder(sciezka: string): Promise<void>;
  przenies(z: string, cel: string): Promise<void>;
  /** Otwiera notatkę w Obsidianie. */
  otworz(sciezka: string): Promise<void>;
  /** Otwiera adres http(s) w przeglądarce. */
  otworzAdres(adres: string): Promise<void>;
  /** Bajty obrazka z vaulta. */
  zasob(sciezka: string): Promise<ArrayBuffer>;
}

/** To, co aplikacja wie o vaulcie od ostatniego przeglądu: pliki (treść tylko notatek) i foldery. */
export interface StanVaulta {
  pliki: Map<string, PlikVaulta>;
  foldery: Set<string>;
}

export interface Zdarzenia {
  /** Zapis się udał: Hub ma się narysować od nowa (w Obsidianie robi to Dataview). */
  zapisano(): void;
  /** Polecenie `dataview:dataview-force-refresh-views`. */
  odswiez(): void;
  /** Komunikat dla użytkownika, jak `Notice` w Obsidianie. */
  powiadom(tekst: string): void;
}

/** Ile razy zmiana pliku zaczyna się od świeżego odczytu, gdy ktoś inny zapisał go w międzyczasie. */
const PROBY = 3;

export const normalizuj = (sciezka: string): string =>
  String(sciezka)
    .replace(/\\/g, "/")
    .replace(/\/{2,}/g, "/")
    .replace(/^\/+|\/+$/g, "");

const nazwa = (sciezka: string): string => sciezka.split("/").pop() ?? sciezka;

export interface TFolder {
  path: string;
  name: string;
  children: unknown[];
  parent: TFolder | null;
  isRoot(): boolean;
}

export interface TFile {
  path: string;
  name: string;
  basename: string;
  extension: string;
  parent: TFolder | null;
  stat: { mtime: number; ctime: number; size: number };
}

// ---- frontmatter -----------------------------------------------------------------------

const kopia = (v: Wartosc): Wartosc => (Array.isArray(v) ? v.map(kopia) : v);

const pad = (n: number): string => String(n).padStart(2, "0");

/** Tekst trzeba ująć w cudzysłów, żeby YAML przeczytał go z powrotem jako ten sam tekst. */
function wymagaCudzyslowu(s: string): boolean {
  return (
    /^[\s[\]{}>|*&!%@`#'",?:-]/.test(s) ||
    /\s$/.test(s) ||
    /: | #|[\n\r\t]/.test(s) ||
    /^[-+]?(?:\d[\d_]*(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?$/.test(s) ||
    /^(?:true|false|yes|no|on|off|null|~)$/i.test(s) ||
    /^\d+:\d+/.test(s) ||
    s.includes("[[")
  );
}

/** Wartość pola w jednej linii YAML (`""` znaczy: puste pole). */
export function skalarYaml(v: unknown): string {
  if (v === null || v === undefined) return "";
  if (typeof v === "number") return Number.isFinite(v) ? String(v) : "";
  if (typeof v === "boolean") return String(v);
  if (v instanceof Date) {
    const dzien = `${v.getFullYear()}-${pad(v.getMonth() + 1)}-${pad(v.getDate())}`;
    return v.getHours() || v.getMinutes() ? `${dzien}T${pad(v.getHours())}:${pad(v.getMinutes())}` : dzien;
  }
  if (typeof v === "object") {
    const iso = (v as { toISODate?: unknown }).toISODate;
    if (typeof iso === "function") return String(iso.call(v));
    return JSON.stringify(v);
  }
  const s = String(v);
  if (s === "") return '""';
  return wymagaCudzyslowu(s) ? JSON.stringify(s) : s;
}

/** Linie pola we frontmatterze: `klucz: wartość` albo lista w kolejnych liniach. */
export function liniePola(klucz: string, v: unknown): string[] {
  const k = /^[^\s#"'\-:[\]{}][^:#]*$/.test(klucz) && !/\s$/.test(klucz) ? klucz : JSON.stringify(klucz);
  if (Array.isArray(v)) return v.length ? [`${k}:`, ...v.map((x) => `  - ${skalarYaml(x)}`)] : [`${k}: []`];
  const s = skalarYaml(v);
  return [s === "" ? `${k}:` : `${k}: ${s}`];
}

/**
 * `processFrontMatter` z Obsidiana: `zmiana` dostaje pola jako obiekt i zmienia je w miejscu.
 * Zmienione pole dostaje nowe linie, usunięte znika, nowe trafia na koniec frontmattera,
 * a reszta pliku (także końce linii i pola bez zmian) zostaje taka, jaka była.
 */
export function zmienFrontmatter(tekst: string, zmiana: (pola: Record<string, unknown>) => void): string {
  const bom = tekst.startsWith("﻿") ? "﻿" : "";
  const tresc = tekst.slice(bom.length);
  const eol = tresc.includes("\r\n") ? "\r\n" : "\n";
  const fm = czytajFrontmatter(tresc);
  const pola: Record<string, unknown> = {};
  for (const p of fm.pola) pola[p.klucz] = kopia(p.wartosc);
  zmiana(pola);

  // Linie razem z ich własnymi końcami, żeby niczego poza zmienionymi polami nie przepisać.
  const czesci = tresc.split(/(\r?\n)/);
  const linie: { t: string; k: string }[] = [];
  for (let i = 0; i < czesci.length; i += 2) linie.push({ t: czesci[i] ?? "", k: czesci[i + 1] ?? "" });
  const nowe = (teksty: string[], ostatniKoniec: string) =>
    teksty.map((t, i) => ({ t, k: i === teksty.length - 1 ? ostatniKoniec : eol }));

  const znane = new Set(fm.pola.map((p) => p.klucz));
  const dodane = Object.keys(pola).filter((k) => !znane.has(k) && pola[k] !== undefined);
  if (!fm.jest) {
    if (!dodane.length) return tekst;
    const blok = ["---", ...dodane.flatMap((k) => liniePola(k, pola[k])), "---"];
    return bom + blok.join(eol) + eol + tresc;
  }
  if (dodane.length) {
    linie.splice(fm.zamkniecie, 0, ...nowe(dodane.flatMap((k) => liniePola(k, pola[k])), eol));
  }
  for (const p of [...fm.pola].sort((a, b) => b.od - a.od)) {
    const koniec = linie[p.do]?.k ?? eol;
    if (!(p.klucz in pola) || pola[p.klucz] === undefined) {
      linie.splice(p.od, p.do - p.od + 1);
    } else if (JSON.stringify(pola[p.klucz]) !== JSON.stringify(p.wartosc)) {
      linie.splice(p.od, p.do - p.od + 1, ...nowe(liniePola(p.klucz, pola[p.klucz]), koniec));
    }
  }
  return bom + linie.map((l) => l.t + l.k).join("");
}

// ---- obrazki z vaulta ------------------------------------------------------------------

/** Znacznik w adresie zastępczym obrazka, który jeszcze się wczytuje. */
export const ZNACZNIK_ZASOBU = "#hub-zasob=";
const PUSTY_GIF = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

export function typObrazka(sciezka: string): string {
  const roz = (sciezka.split(".").pop() ?? "").toLowerCase();
  const typy: Record<string, string> = {
    png: "image/png",
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    gif: "image/gif",
    webp: "image/webp",
    svg: "image/svg+xml",
    avif: "image/avif",
  };
  return typy[roz] ?? "application/octet-stream";
}

/** Brakującego obrazka okno nie pyta o niego przy każdym rysowaniu, tylko co tyle ms. */
const PONOW_OBRAZEK_MS = 5 * 60_000;

/**
 * `getResourcePath` jest synchroniczne, a obrazek trzeba pobrać z Rusta. Pierwsze wywołanie
 * oddaje pusty obrazek ze znacznikiem ścieżki i pobiera plik; gotowy obrazek trafia do
 * elementów `<img>` ze znacznikiem (`gotowe`) i do pamięci na następne rysowania. Błąd
 * (np. brak pliku) jest zgłaszany raz, a o plik okno pyta znowu dopiero po kilku minutach.
 */
export class Zasoby {
  private readonly adresy = new Map<string, string>();
  private readonly wToku = new Set<string>();
  private readonly nieudane = new Map<string, number>();

  constructor(
    private readonly pobierz: (sciezka: string) => Promise<ArrayBuffer>,
    private readonly gotowe: (znacznik: string, adres: string) => void,
    private readonly blad: (tekst: string) => void,
    private readonly naAdres: (dane: ArrayBuffer, typ: string) => string = (dane, typ) =>
      URL.createObjectURL(new Blob([dane], { type: typ })),
  ) {}

  adres(sciezka: string): string {
    const znany = this.adresy.get(sciezka);
    if (znany) return znany;
    const znacznik = PUSTY_GIF + ZNACZNIK_ZASOBU + encodeURIComponent(sciezka);
    const nieudany = this.nieudane.get(sciezka);
    if (nieudany !== undefined && Date.now() - nieudany < PONOW_OBRAZEK_MS) return znacznik;
    if (!this.wToku.has(sciezka)) {
      this.wToku.add(sciezka);
      this.pobierz(sciezka)
        .then((dane) => {
          this.nieudane.delete(sciezka);
          const adres = this.naAdres(dane, typObrazka(sciezka));
          this.adresy.set(sciezka, adres);
          this.gotowe(znacznik, adres);
        })
        .catch((e: unknown) => {
          if (!this.nieudane.has(sciezka)) this.blad(`obrazek ${sciezka}: ${String(e)}`);
          this.nieudane.set(sciezka, Date.now());
        })
        .finally(() => this.wToku.delete(sciezka));
    }
    return znacznik;
  }
}

// ---- app -------------------------------------------------------------------------------

export interface AppHubu {
  vault: {
    adapter: { getResourcePath(sciezka: string): string };
    getAbstractFileByPath(sciezka: string): TFile | TFolder | null;
    getMarkdownFiles(): TFile[];
    read(plik: unknown): Promise<string>;
    cachedRead(plik: unknown): Promise<string>;
    modify(plik: unknown, tekst: string): Promise<void>;
    process(plik: unknown, zmiana: (tekst: string) => string): Promise<string>;
    create(sciezka: string, tresc: string): Promise<TFile>;
    createFolder(sciezka: string): Promise<void>;
  };
  fileManager: {
    processFrontMatter(plik: unknown, zmiana: (pola: Record<string, unknown>) => void): Promise<void>;
    renameFile(plik: unknown, cel: string): Promise<void>;
  };
  workspace: { openLinkText(link: string, zrodlo?: string, nowaKarta?: boolean): void };
  commands: { executeCommandById(id: string): boolean };
}

export function utworzApp(kanal: KanalHubu, stan: () => StanVaulta, zdarzenia: Zdarzenia, zasoby: Zasoby): AppHubu {
  const folder = (sciezka: string): TFolder => ({
    path: sciezka,
    name: nazwa(sciezka),
    children: [],
    parent: sciezka.includes("/") ? folder(sciezka.split("/").slice(0, -1).join("/")) : null,
    isRoot: () => sciezka === "",
  });
  const plik = (sciezka: string): TFile => {
    const p = stan().pliki.get(sciezka);
    const n = nazwa(sciezka);
    const kropka = n.lastIndexOf(".");
    return {
      path: sciezka,
      name: n,
      basename: kropka > 0 ? n.slice(0, kropka) : n,
      extension: kropka > 0 ? n.slice(kropka + 1) : "",
      parent: folder(sciezka.split("/").slice(0, -1).join("/")),
      stat: { mtime: p?.mtime ?? 0, ctime: p?.mtime ?? 0, size: p?.rozmiar ?? 0 },
    };
  };
  const sciezkaPliku = (p: unknown): string => {
    if (typeof p === "string") return normalizuj(p);
    if (p && typeof p === "object" && "path" in p) return normalizuj(String((p as { path: unknown }).path));
    throw new Error("Hub podał coś, co nie jest plikiem vaulta");
  };
  // Zapisany plik trzeba przeczytać przy następnym rysowaniu, nawet gdy czas zmiany wygląda tak samo.
  const odnotuj = (sciezka: string, tekst: string | null) => {
    stan().pliki.set(sciezka, { sciezka, mtime: -1, rozmiar: -1, tekst });
    zdarzenia.zapisano();
  };
  const czytaj = async (sciezka: string): Promise<string> => {
    const tekst = await kanal.czytaj(sciezka);
    if (tekst === null) throw new Error(`Nie ma pliku ${sciezka}`);
    return tekst;
  };
  const zmien = async (sciezka: string, zmiana: (tekst: string) => string): Promise<string> => {
    for (let proba = 0; proba < PROBY; proba++) {
      const stary = await czytaj(sciezka);
      const nowy = zmiana(stary);
      if (typeof nowy !== "string") throw new Error(`Zmiana ${sciezka} nie dała tekstu`);
      if (nowy === stary) return nowy;
      if ((await kanal.zapisz(sciezka, stary, nowy)) !== "konflikt") {
        odnotuj(sciezka, nowy);
        return nowy;
      }
    }
    throw new Error(`${sciezka} zmieniał się w trakcie zapisu; spróbuj jeszcze raz`);
  };
  /** Link z Hubu („Folder/Notatka”, „Notatka#Nagłówek”, „Zadania.md”) → ścieżka pliku w vaulcie. */
  const plikLinku = (link: string): string => {
    const cel = normalizuj(celLinku(link));
    const pliki = stan().pliki;
    if (pliki.has(cel)) return cel;
    if (pliki.has(`${cel}.md`)) return `${cel}.md`;
    const szukana = cel.toLowerCase();
    for (const s of pliki.keys()) {
      if (jestNotatka(s) && nazwa(s).replace(/\.md$/i, "").toLowerCase() === szukana) return s;
    }
    return jestNotatka(cel) ? cel : `${cel}.md`;
  };

  return {
    vault: {
      adapter: { getResourcePath: (sciezka) => zasoby.adres(normalizuj(sciezka)) },
      getAbstractFileByPath(sciezka) {
        const s = normalizuj(sciezka);
        if (stan().pliki.has(s)) return plik(s);
        if (s === "" || stan().foldery.has(s)) return folder(s);
        return null;
      },
      getMarkdownFiles: () => [...stan().pliki.keys()].filter(jestNotatka).map(plik),
      read: (p) => czytaj(sciezkaPliku(p)),
      cachedRead: (p) => czytaj(sciezkaPliku(p)),
      modify: async (p, tekst) => {
        await zmien(sciezkaPliku(p), () => tekst);
      },
      process: (p, zmiana) => zmien(sciezkaPliku(p), zmiana),
      async create(sciezka, tresc) {
        const s = normalizuj(sciezka);
        await kanal.utworz(s, tresc);
        odnotuj(s, tresc);
        return plik(s);
      },
      async createFolder(sciezka) {
        const s = normalizuj(sciezka);
        await kanal.utworzFolder(s);
        const czesci = s.split("/");
        for (let i = 1; i <= czesci.length; i++) stan().foldery.add(czesci.slice(0, i).join("/"));
        zdarzenia.zapisano();
      },
    },
    fileManager: {
      processFrontMatter: async (p, zmiana) => {
        await zmien(sciezkaPliku(p), (tekst) => zmienFrontmatter(tekst, zmiana));
      },
      async renameFile(p, cel) {
        const z = sciezkaPliku(p);
        const c = normalizuj(cel);
        await kanal.przenies(z, c);
        const stary = stan().pliki.get(z);
        stan().pliki.delete(z);
        odnotuj(c, stary?.tekst ?? null);
      },
    },
    workspace: {
      openLinkText(link) {
        kanal.otworz(plikLinku(String(link))).catch((e: unknown) => zdarzenia.powiadom(`Nie mogę otworzyć notatki: ${String(e)}`));
      },
    },
    commands: {
      executeCommandById(id) {
        if (id !== "dataview:dataview-force-refresh-views") return false;
        zdarzenia.odswiez();
        return true;
      },
    },
  };
}

// ---- Node w Obsidianie: tylko odczyt dzien.json ----------------------------------------

const DZIEN_JSON = /(?:^|[\\/])dzien\.json$/i;

/**
 * `require` dla Hubu: `path.join` i `fs.readFileSync` dla `dzien.json` Saichan. Treść pliku
 * podaje aplikacja (`dzien`), bo w oknie nie ma Node, a Hub czyta go synchronicznie.
 */
export function utworzRequire(dzien: () => string | null): (modul: string) => unknown {
  const path = {
    sep: "/",
    join: (...czesci: string[]) =>
      czesci
        .filter((c) => c !== "")
        .join("/")
        .replace(/[\\/]+/g, "/"),
  };
  const brak = (sciezka: string) =>
    Object.assign(new Error(`ENOENT: no such file or directory, open '${sciezka}'`), { code: "ENOENT" });
  const fs = {
    readFileSync(sciezka: string): string {
      const tekst = DZIEN_JSON.test(String(sciezka)) ? dzien() : null;
      if (tekst === null) throw brak(String(sciezka));
      return tekst;
    },
    existsSync: (sciezka: string): boolean => DZIEN_JSON.test(String(sciezka)) && dzien() !== null,
  };
  return (modul) => {
    if (modul === "fs") return fs;
    if (modul === "path") return path;
    throw new Error(`Cannot find module '${modul}'`);
  };
}

/** Kod `view.js` jako funkcja, tak jak uruchamia go `dv.view` w Dataview: `(dv, input)`. */
export function zrodloWidoku(kod: string): string {
  return `window.__hubWidok = async function (dv, input) {\n${kod}\n};\n//# sourceURL=hub/view.js\n`;
}
