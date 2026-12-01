// Notatki vaulta oczami Dataview, dla Hubu w oknie aplikacji (etap 3).
//
// Hub (`_System/Hub/view.js` w vaulcie) w Obsidianie dostaje strony od wtyczki Dataview.
// W oknie aplikacji tę samą postać buduje ten moduł z plików, które czyta Rust:
// pola z frontmattera, `file.*` i zadania w `file.tasks`. Tylko tyle, ile Hub używa:
// `dv.page`, `dv.pages` (cały vault, folder albo plik w cudzysłowie, tag), `dv.io.load`.
// Daty zostają tekstem (`2026-12-01`), a nie obiektami Luxona: Hub obsługuje obie postacie.

export type Wartosc = string | number | boolean | null | Wartosc[];

/** Plik vaulta: ścieżka względna z ukośnikami, czas zmiany w ms i treść (tylko notatki `.md`). */
export interface PlikVaulta {
  sciezka: string;
  mtime: number;
  rozmiar: number;
  tekst: string | null;
}

/** Pole frontmattera i linie pliku, które zajmuje (indeksy od 0, `do` włącznie). */
export interface PoleFrontmattera {
  klucz: string;
  wartosc: Wartosc;
  od: number;
  do: number;
}

export interface Frontmatter {
  jest: boolean;
  /** Indeks linii zamykającej `---` (gdy `jest`). */
  zamkniecie: number;
  pola: PoleFrontmattera[];
}

export const jestNotatka = (sciezka: string): boolean => /\.md$/i.test(sciezka);

/** Linie tekstu bez znaków końca linii (`\n` albo `\r\n`). */
export const linieTekstu = (tekst: string): string[] => tekst.split(/\r?\n/);

// ---- YAML we frontmatterze -------------------------------------------------------------

/** Komentarz YAML zaczyna się od ` #` poza cudzysłowem. */
function bezKomentarza(surowa: string): string {
  let cudzyslow: string | null = null;
  for (let i = 0; i < surowa.length; i++) {
    const z = surowa[i];
    if (cudzyslow) {
      if (z === cudzyslow) cudzyslow = null;
    } else if (z === '"' || z === "'") {
      if (i === 0 || /\s|[[,]/.test(surowa[i - 1] ?? "")) cudzyslow = z;
    } else if (z === "#" && (i === 0 || /\s/.test(surowa[i - 1] ?? ""))) {
      return surowa.slice(0, i).trimEnd();
    }
  }
  return surowa;
}

/** Elementy listy `[a, "b", c]` rozdzielone przecinkami na najwyższym poziomie. */
function elementyListy(wnetrze: string): string[] {
  const wynik: string[] = [];
  let poziom = 0;
  let cudzyslow: string | null = null;
  let biezacy = "";
  for (const z of wnetrze) {
    if (cudzyslow) {
      if (z === cudzyslow) cudzyslow = null;
    } else if (z === '"' || z === "'") cudzyslow = z;
    else if (z === "[" || z === "{") poziom++;
    else if (z === "]" || z === "}") poziom--;
    else if (z === "," && poziom === 0) {
      wynik.push(biezacy);
      biezacy = "";
      continue;
    }
    biezacy += z;
  }
  if (biezacy.trim() !== "" || wynik.length) wynik.push(biezacy);
  return wynik.map((e) => e.trim()).filter((e) => e !== "");
}

/** Wartość skalarna albo lista w jednej linii, tak jak czyta ją YAML. */
export function wartoscYaml(surowa: string): Wartosc {
  const v = bezKomentarza(surowa.trim()).trim();
  if (v === "" || v === "~" || /^null$/i.test(v)) return null;
  if (/^true$/i.test(v)) return true;
  if (/^false$/i.test(v)) return false;
  if (/^[-+]?(?:\d+(?:\.\d+)?|\.\d+)$/.test(v)) return Number(v);
  if (v.length >= 2 && v.startsWith('"') && v.endsWith('"')) {
    try {
      return JSON.parse(v) as string;
    } catch {
      return v.slice(1, -1);
    }
  }
  if (v.length >= 2 && v.startsWith("'") && v.endsWith("'")) return v.slice(1, -1).replace(/''/g, "'");
  // `[[Notatka]]` bez cudzysłowu to w Obsidianie link, a nie lista w liście.
  if (/^\[\[[^[\]]*\]\]$/.test(v)) return v;
  if (v.startsWith("[") && v.endsWith("]")) return elementyListy(v.slice(1, -1)).map(wartoscYaml);
  return v;
}

/** Frontmatter na początku pliku: pola z wartościami i liniami, które zajmują. */
export function czytajFrontmatter(tekst: string): Frontmatter {
  const linie = linieTekstu(tekst.replace(/^﻿/, ""));
  const brak: Frontmatter = { jest: false, zamkniecie: -1, pola: [] };
  if (linie[0]?.trimEnd() !== "---") return brak;
  const zamkniecie = linie.findIndex((l, i) => i > 0 && /^(?:---|\.\.\.)\s*$/.test(l));
  if (zamkniecie < 0) return brak;
  const pola: PoleFrontmattera[] = [];
  for (let i = 1; i < zamkniecie; i++) {
    const linia = linie[i] ?? "";
    const kv = linia.match(/^([^\s#\-:][^:]*?|"[^"]*"|'[^']*'):(?:\s+(.*)|\s*)$/);
    if (!kv) continue;
    const klucz = (kv[1] ?? "").trim().replace(/^(["'])(.*)\1$/, "$2");
    const reszta = (kv[2] ?? "").trim();
    // Linie wcięte albo zaczynające się od „- ” należą do tego pola.
    let j = i;
    while (j + 1 < zamkniecie && /^(?:\s+\S|\s*-(?:\s|$))/.test(linie[j + 1] ?? "")) j++;
    const ciag = linie.slice(i + 1, j + 1);
    let wartosc: Wartosc;
    if (reszta === "" && ciag.length && ciag.every((l) => /^\s*-(?:\s|$)/.test(l))) {
      wartosc = ciag.map((l) => wartoscYaml(l.replace(/^\s*-\s?/, "")));
    } else if (/^[|>][-+0-9]*$/.test(reszta)) {
      const wiersze = ciag.map((l) => l.trim());
      wartosc = reszta.startsWith("|") ? wiersze.join("\n") : wiersze.join(" ");
    } else if (ciag.length) {
      // Zagnieżdżona mapa albo tekst w kilku liniach: zostaje surowym tekstem.
      wartosc = [reszta, ...ciag.map((l) => l.trim())].filter(Boolean).join("\n");
    } else wartosc = wartoscYaml(reszta);
    pola.push({ klucz, wartosc, od: i, do: j });
    i = j;
  }
  return { jest: true, zamkniecie, pola };
}

// ---- zadania (jak `file.tasks` w Dataview) ----------------------------------------------

export interface ZadanieDv {
  text: string;
  completed: boolean;
  /** Numer linii od 0, jak `line` w Dataview. */
  line: number;
  section: { subpath: string };
  completion?: string;
  [pole: string]: unknown;
}

/** Zadania z pliku: pola `[klucz:: wartość]`, sekcja z ostatniego nagłówka, data ukończenia z ✅. */
export function zadaniaZTekstu(tekst: string): ZadanieDv[] {
  const linie = linieTekstu(tekst.replace(/^﻿/, ""));
  const fm = czytajFrontmatter(tekst);
  const zadania: ZadanieDv[] = [];
  let sekcja = "";
  let wKomentarzu = false;
  let wKodzie = false;
  linie.forEach((linia, i) => {
    if (fm.jest && i <= fm.zamkniecie) return;
    const st = linia.trim();
    if (wKomentarzu) {
      wKomentarzu = !linia.includes("-->");
      return;
    }
    if (st.startsWith("```")) {
      wKodzie = !wKodzie;
      return;
    }
    if (wKodzie) return;
    if (st.startsWith("<!--")) {
      wKomentarzu = !st.includes("-->");
      return;
    }
    const naglowek = linia.match(/^#{1,6}\s+(.*)/);
    if (naglowek) {
      sekcja = (naglowek[1] ?? "").trim();
      return;
    }
    const z = linia.match(/^\s*[-*+] \[(.)\] ?(.*)$/);
    if (!z) return;
    const text = z[2] ?? "";
    const zadanie: ZadanieDv = { text, completed: z[1] === "x" || z[1] === "X", section: { subpath: sekcja }, line: i };
    for (const [, k, v] of text.matchAll(/\[([^\][:]+)::\s*([^\]]*)\]/g)) {
      const wartosc = (v ?? "").trim();
      zadanie[(k ?? "").trim()] = /^\d+$/.test(wartosc) ? Number(wartosc) : wartosc;
    }
    const ukonczono = text.match(/✅️?\s*(\d{4}-\d{2}-\d{2})/);
    if (ukonczono?.[1]) zadanie.completion = ukonczono[1];
    zadania.push(zadanie);
  });
  return zadania;
}

// ---- tablice jak DataArray z Dataview ---------------------------------------------------

export class DataArray<T> implements Iterable<T> {
  readonly values: T[];

  constructor(wartosci: Iterable<T>) {
    this.values = [...wartosci];
  }

  get length(): number {
    return this.values.length;
  }

  [Symbol.iterator](): Iterator<T> {
    return this.values[Symbol.iterator]();
  }

  array(): T[] {
    return [...this.values];
  }

  where(warunek: (x: T, i: number) => unknown): DataArray<T> {
    return new DataArray(this.values.filter((x, i) => warunek(x, i)));
  }

  filter(warunek: (x: T, i: number) => unknown): DataArray<T> {
    return this.where(warunek);
  }

  map<U>(f: (x: T, i: number) => U): DataArray<U> {
    return new DataArray(this.values.map(f));
  }

  flatMap<U>(f: (x: T, i: number) => U | U[]): DataArray<U> {
    return new DataArray(this.values.flatMap(f));
  }

  forEach(f: (x: T, i: number) => void): void {
    this.values.forEach(f);
  }

  /** Sortowanie po kluczu, jak `sort(klucz, "asc" | "desc")` w Dataview. */
  sort(klucz: (x: T) => unknown = (x) => x, kierunek: "asc" | "desc" = "asc"): DataArray<T> {
    const znak = kierunek === "desc" ? -1 : 1;
    const porownaj = (a: unknown, b: unknown): number => {
      if (a === b) return 0;
      if (a === null || a === undefined) return 1;
      if (b === null || b === undefined) return -1;
      if (typeof a === "number" && typeof b === "number") return a - b;
      return String(a).localeCompare(String(b), "pl");
    };
    return new DataArray([...this.values].sort((a, b) => znak * porownaj(klucz(a), klucz(b))));
  }

  limit(ile: number): DataArray<T> {
    return new DataArray(this.values.slice(0, ile));
  }

  first(): T | undefined {
    return this.values[0];
  }

  last(): T | undefined {
    return this.values[this.values.length - 1];
  }

  find(warunek: (x: T) => unknown): T | undefined {
    return this.values.find(warunek);
  }

  some(warunek: (x: T) => unknown): boolean {
    return this.values.some(warunek);
  }

  every(warunek: (x: T) => unknown): boolean {
    return this.values.every(warunek);
  }

  includes(x: T): boolean {
    return this.values.includes(x);
  }
}

// ---- strony ----------------------------------------------------------------------------

export interface PlikStrony {
  name: string;
  path: string;
  folder: string;
  ext: string;
  mtime: number;
  size: number;
  frontmatter: Record<string, Wartosc>;
  readonly tasks: DataArray<ZadanieDv>;
}

export type Strona = Record<string, unknown> & { file: PlikStrony };

/** Nazwa pola tak, jak udostępnia ją też Dataview: małe litery, spacje jako `-`. */
const kanoniczna = (klucz: string): string => klucz.trim().toLowerCase().replace(/\s+/g, "-");

export function strona(plik: PlikVaulta): Strona {
  const tekst = plik.tekst ?? "";
  const fm = czytajFrontmatter(tekst);
  const pola: Record<string, Wartosc> = {};
  for (const p of fm.pola) pola[p.klucz] = p.wartosc;
  const s: Record<string, unknown> = { ...pola };
  for (const [klucz, wartosc] of Object.entries(pola)) {
    const k = kanoniczna(klucz);
    if (!(k in s)) s[k] = wartosc;
  }
  const czesci = plik.sciezka.split("/");
  const nazwaPliku = czesci[czesci.length - 1] ?? "";
  let zadania: DataArray<ZadanieDv> | null = null;
  const file: PlikStrony = {
    name: nazwaPliku.replace(/\.md$/i, ""),
    path: plik.sciezka,
    folder: czesci.slice(0, -1).join("/"),
    ext: "md",
    mtime: plik.mtime,
    size: plik.rozmiar,
    frontmatter: pola,
    get tasks() {
      zadania ??= new DataArray(zadaniaZTekstu(tekst));
      return zadania;
    },
  };
  s.file = file;
  return s as Strona;
}

const bezRozszerzenia = (s: string): string => s.replace(/\.md$/i, "");

/** Ścieżka albo tekst linku: bez `[[ ]]`, aliasu po `|`, nagłówka po `#` i początkowego `/`. */
export function celLinku(link: string): string {
  return link
    .trim()
    .replace(/^\[\[|\]\]$/g, "")
    .split("|")[0]!
    .split("#")[0]!
    .replace(/^\/+/, "")
    .trim();
}

/** Strony całego vaulta, jak indeks Dataview. */
export class StronyVaulta {
  private readonly lista: Strona[];
  private readonly poSciezce = new Map<string, Strona>();
  private readonly poNazwie = new Map<string, Strona[]>();

  constructor(pliki: Iterable<PlikVaulta>) {
    this.lista = [...pliki]
      .filter((p) => jestNotatka(p.sciezka))
      .sort((a, b) => a.sciezka.localeCompare(b.sciezka, "pl"))
      .map(strona);
    for (const s of this.lista) {
      this.poSciezce.set(bezRozszerzenia(s.file.path).toLowerCase(), s);
      const nazwa = s.file.name.toLowerCase();
      this.poNazwie.set(nazwa, [...(this.poNazwie.get(nazwa) ?? []), s]);
    }
  }

  /** Strona po pełnej ścieżce (z `.md` albo bez), a gdy jej nie ma, po nazwie pliku jak link. */
  page(sciezka: unknown): Strona | undefined {
    if (sciezka && typeof sciezka === "object" && "path" in sciezka) sciezka = (sciezka as { path: unknown }).path;
    if (typeof sciezka !== "string") return undefined;
    const cel = celLinku(sciezka);
    if (!cel) return undefined;
    const pelna = this.poSciezce.get(bezRozszerzenia(cel).toLowerCase());
    if (pelna) return pelna;
    if (cel.includes("/")) return undefined;
    const poNazwie = this.poNazwie.get(bezRozszerzenia(cel).toLowerCase()) ?? [];
    return poNazwie[0];
  }

  /**
   * Strony ze źródła Dataview: bez źródła cały vault, `"folder"` z podfolderami albo jeden plik,
   * `#tag` z tagami we frontmatterze. Innych źródeł Hub nie używa, więc kończą się błędem.
   */
  pages(zrodlo?: string): DataArray<Strona> {
    const z = (zrodlo ?? "").trim();
    if (z === "") return new DataArray(this.lista);
    const wCudzyslowie = z.match(/^"([^"]*)"$/);
    if (wCudzyslowie) {
      const sciezka = (wCudzyslowie[1] ?? "").replace(/^\/+|\/+$/g, "");
      if (sciezka === "") return new DataArray(this.lista);
      // Najpierw folder (z podfolderami), a gdy w nim nic nie ma, notatka o tej ścieżce.
      const przedrostek = sciezka.toLowerCase() + "/";
      const wFolderze = this.lista.filter((s) => s.file.path.toLowerCase().startsWith(przedrostek));
      if (wFolderze.length) return new DataArray(wFolderze);
      const plik = this.poSciezce.get(bezRozszerzenia(sciezka).toLowerCase());
      return new DataArray(plik ? [plik] : []);
    }
    const tag = z.match(/^#([^\s#]+)$/);
    if (tag) {
      const szukany = (tag[1] ?? "").toLowerCase();
      return new DataArray(
        this.lista.filter((s) => {
          const tagi = ([] as Wartosc[]).concat((s.tags ?? s.tag ?? []) as Wartosc);
          return tagi.some((t) => {
            const n = String(t).replace(/^#/, "").toLowerCase();
            return n === szukany || n.startsWith(szukany + "/");
          });
        }),
      );
    }
    throw new Error(`Hub w aplikacji nie zna takiego źródła Dataview: ${z}`);
  }
}
