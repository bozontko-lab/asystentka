import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { DataArray, type PlikVaulta, StronyVaulta, czytajFrontmatter, wartoscYaml, zadaniaZTekstu } from "./hub-dane";

const przyklad = readFileSync(new URL("../przyklady/Zadania.md", import.meta.url), "utf8");

const plik = (sciezka: string, tekst: string, mtime = 1000): PlikVaulta => ({
  sciezka,
  mtime,
  rozmiar: tekst.length,
  tekst,
});

describe("wartości YAML we frontmatterze", () => {
  it("liczby, logiczne, puste, cudzysłowy, listy w linii i linki", () => {
    expect(wartoscYaml("12")).toBe(12);
    expect(wartoscYaml("-1.5")).toBe(-1.5);
    expect(wartoscYaml("true")).toBe(true);
    expect(wartoscYaml("False")).toBe(false);
    expect(wartoscYaml("")).toBeNull();
    expect(wartoscYaml("~")).toBeNull();
    expect(wartoscYaml("2026-12-01")).toBe("2026-12-01");
    expect(wartoscYaml('"w trakcie"')).toBe("w trakcie");
    expect(wartoscYaml('"a \\"b\\""')).toBe('a "b"');
    expect(wartoscYaml("'it''s'")).toBe("it's");
    expect(wartoscYaml("[a, 2, \"c, d\"]")).toEqual(["a", 2, "c, d"]);
    expect(wartoscYaml("[]")).toEqual([]);
    expect(wartoscYaml("[[Film 01]]")).toBe("[[Film 01]]");
    expect(wartoscYaml('"[[Film 01]]"')).toBe("[[Film 01]]");
    expect(wartoscYaml("w trakcie # komentarz")).toBe("w trakcie");
    expect(wartoscYaml('"a # b"')).toBe("a # b");
    expect(wartoscYaml("https://example.com/#x")).toBe("https://example.com/#x");
  });

  it("pola z liniami, które zajmują: listy w kolejnych liniach, tekst blokowy, CRLF", () => {
    const tekst = [
      "---",
      "typ: film",
      "tags:",
      "  - kanał",
      "  - yt",
      "opis: |",
      "  dwie",
      "  linie",
      "termin:",
      "---",
      "# Treść",
    ].join("\r\n");
    const fm = czytajFrontmatter(tekst);
    expect(fm.jest).toBe(true);
    expect(fm.zamkniecie).toBe(9);
    expect(fm.pola).toEqual([
      { klucz: "typ", wartosc: "film", od: 1, do: 1 },
      { klucz: "tags", wartosc: ["kanał", "yt"], od: 2, do: 4 },
      { klucz: "opis", wartosc: "dwie\nlinie", od: 5, do: 7 },
      { klucz: "termin", wartosc: null, od: 8, do: 8 },
    ]);
  });

  it("bez frontmattera albo bez linii zamykającej nie ma pól", () => {
    expect(czytajFrontmatter("# Notatka\ntyp: film").jest).toBe(false);
    expect(czytajFrontmatter("---\ntyp: film\n").jest).toBe(false);
    expect(czytajFrontmatter("﻿---\ntyp: film\n---\n").pola[0]?.wartosc).toBe("film");
  });
});

describe("zadania jak file.tasks w Dataview", () => {
  it("przykładowy plik zadań: sekcje, pola, ukończenie i numery linii od zera", () => {
    const zadania = zadaniaZTekstu(przyklad);
    expect(zadania.map((z) => [z.section.subpath, z.line, z.completed])).toEqual([
      ["Film #1 · FIFA", 3, false],
      ["Film #1 · FIFA", 4, false],
      ["Film #1 · FIFA", 5, true],
      ["Inbox", 8, false],
    ]);
    const montaz = zadania[0];
    expect(montaz?.text).toBe("Montaż: plansze 1–5 [szac:: 120] [czas:: 45] [termin:: 2026-11-05]");
    expect([montaz?.szac, montaz?.czas, montaz?.termin]).toEqual([120, 45, "2026-11-05"]);
    expect(zadania[2]?.completion).toBe("2026-10-29");
  });

  it("pomija frontmatter, bloki kodu i komentarze HTML; CRLF nie zostaje w tekście", () => {
    const tekst = [
      "---",
      "# to nie nagłówek",
      "---",
      "## A",
      "```",
      "- [ ] w kodzie",
      "```",
      "<!--",
      "- [ ] w komentarzu",
      "-->",
      "- [ ] prawdziwe",
      "  - [X] podzadanie",
    ].join("\r\n");
    const zadania = zadaniaZTekstu(tekst);
    expect(zadania.map((z) => [z.text, z.section.subpath, z.line, z.completed])).toEqual([
      ["prawdziwe", "A", 10, false],
      ["podzadanie", "A", 11, true],
    ]);
  });
});

describe("strony vaulta jak w Dataview", () => {
  const vault = new StronyVaulta([
    plik("Zadania.md", przyklad),
    plik("1 Projekty/Film 01/Film 01.md", "---\ntyp: film\nStatus: w trakcie\ntags: [kanał]\n---\n# Film", 5000),
    plik("1 Projekty/Strona.md", "---\ntyp: projekt\ntags:\n  - firma/strona\n---\n"),
    plik("1 Projekty X/Inny.md", "# bez frontmattera"),
    plik("_System/Hub/view.js", "kod"),
  ]);

  it("page po pełnej ścieżce (z .md albo bez), po nazwie jak link, albo nic", () => {
    expect(vault.page("Zadania.md")?.file.path).toBe("Zadania.md");
    expect(vault.page("1 Projekty/Film 01/Film 01")?.file.name).toBe("Film 01");
    expect(vault.page("[[Film 01|film]]")?.file.folder).toBe("1 Projekty/Film 01");
    expect(vault.page("Film 01#Plan")?.file.path).toBe("1 Projekty/Film 01/Film 01.md");
    expect(vault.page({ path: "1 Projekty/Strona.md" })?.typ).toBe("projekt");
    expect(vault.page("Brak")).toBeUndefined();
    expect(vault.page("Inny/Folder/Film 01")).toBeUndefined();
    expect(vault.page("_System/Hub/view.js")).toBeUndefined();
  });

  it("pola z frontmattera, nazwy jak w Dataview, file.* i leniwe zadania", () => {
    const film = vault.page("Film 01");
    expect(film?.typ).toBe("film");
    expect(film?.Status).toBe("w trakcie");
    expect(film?.status).toBe("w trakcie");
    expect(film?.tags).toEqual(["kanał"]);
    expect(film?.file.mtime).toBe(5000);
    expect(film?.file.tasks.array()).toEqual([]);
    const zadania = vault.page("Zadania")?.file.tasks;
    expect(zadania).toBeInstanceOf(DataArray);
    expect(zadania?.length).toBe(4);
  });

  it("pages: cały vault, folder z podfolderami (bez podobnych nazw), notatka, tag", () => {
    expect(vault.pages().length).toBe(4);
    expect(vault.pages('"1 Projekty"').array().map((p) => p.file.path)).toEqual([
      "1 Projekty/Film 01/Film 01.md",
      "1 Projekty/Strona.md",
    ]);
    expect(vault.pages('"1 Projekty/Strona"').array().map((p) => p.file.name)).toEqual(["Strona"]);
    expect(vault.pages('"Brak"').length).toBe(0);
    expect(vault.pages("#firma").array().map((p) => p.file.name)).toEqual(["Strona"]);
    expect(vault.pages("#kanał").array().map((p) => p.file.name)).toEqual(["Film 01"]);
    expect(() => vault.pages("[[Film 01]]")).toThrow(/nie zna/);
  });

  it("DataArray: where, sort, map, first, iteracja", () => {
    const strony = vault.pages().where((p) => p.typ);
    expect(strony.length).toBe(2);
    expect(strony.sort((p) => p.file.name, "desc").map((p) => p.file.name).array()).toEqual(["Strona", "Film 01"]);
    expect(strony.first()?.file.name).toBe("Film 01");
    expect([...strony].length).toBe(2);
  });
});
