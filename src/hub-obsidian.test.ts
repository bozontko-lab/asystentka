import { describe, expect, it } from "vitest";

import type { PlikVaulta } from "./hub-dane";
import {
  type KanalHubu,
  type StanVaulta,
  type WynikZapisu,
  ZNACZNIK_ZASOBU,
  Zasoby,
  liniePola,
  skalarYaml,
  utworzApp,
  utworzRequire,
  zmienFrontmatter,
  zrodloWidoku,
} from "./hub-obsidian";

describe("frontmatter zmieniany linia po linii (processFrontMatter)", () => {
  const notatka = [
    "---",
    'typ: "film"',
    "status: pomysł   # z komentarzem",
    "tags:",
    "  - kanał",
    "termin:",
    "---",
    "# Film",
    "",
  ].join("\n");

  it("bez zmian zostaje ten sam tekst", () => {
    expect(zmienFrontmatter(notatka, () => {})).toBe(notatka);
  });

  it("zmienia tylko ruszone pole; pozostałe linie (cudzysłowy, komentarze) zostają", () => {
    const wynik = zmienFrontmatter(notatka, (fm) => {
      fm.termin = "2026-12-05";
    });
    expect(wynik).toBe(notatka.replace("termin:\n", "termin: 2026-12-05\n"));
  });

  it("nowe pole na końcu, usunięte znika, lista w kolejnych liniach", () => {
    const wynik = zmienFrontmatter(notatka, (fm) => {
      delete fm.status;
      fm.tags = ["kanał", "yt"];
      fm.start = "2026-12-01";
    });
    expect(wynik).toBe(
      ["---", 'typ: "film"', "tags:", "  - kanał", "  - yt", "termin:", "start: 2026-12-01", "---", "# Film", ""].join("\n"),
    );
  });

  it("zachowuje CRLF i BOM", () => {
    const crlf = "\uFEFF" + notatka.replace(/\n/g, "\r\n");
    const wynik = zmienFrontmatter(crlf, (fm) => {
      fm.status = "w trakcie";
      fm.ocena = 8;
    });
    expect(wynik).toBe(
      "\uFEFF" +
        ["---", 'typ: "film"', "status: w trakcie", "tags:", "  - kanał", "termin:", "ocena: 8", "---", "# Film", ""].join("\r\n"),
    );
  });

  it("notatka bez frontmattera dostaje go na początku", () => {
    expect(
      zmienFrontmatter("# Notatka\n", (fm) => {
        fm.status = "w trakcie";
      }),
    ).toBe("---\nstatus: w trakcie\n---\n# Notatka\n");
    expect(zmienFrontmatter("# Notatka\n", () => {})).toBe("# Notatka\n");
  });

  it("wartości jak w YAML: cudzysłów tam, gdzie tekst czytałby się inaczej", () => {
    expect(skalarYaml("w trakcie")).toBe("w trakcie");
    expect(skalarYaml("2026-12-01")).toBe("2026-12-01");
    expect(skalarYaml("12")).toBe('"12"');
    expect(skalarYaml("true")).toBe('"true"');
    expect(skalarYaml("[[Film 01]]")).toBe('"[[Film 01]]"');
    expect(skalarYaml("a: b")).toBe('"a: b"');
    expect(skalarYaml("10:30")).toBe('"10:30"');
    expect(skalarYaml("")).toBe('""');
    expect(skalarYaml(null)).toBe("");
    expect(skalarYaml(7)).toBe("7");
    expect(skalarYaml(new Date(2026, 11, 1))).toBe("2026-12-01");
    expect(skalarYaml({ toISODate: () => "2026-12-02" })).toBe("2026-12-02");
    expect(liniePola("tags", [])).toEqual(["tags: []"]);
    expect(liniePola("Data startu", null)).toEqual(["Data startu:"]);
    expect(liniePola("a: b", 1)).toEqual(['"a: b": 1']);
  });
});

/** Kanał z plikami w pamięci; `konflikty` razy udaje, że ktoś zapisał plik w międzyczasie. */
function atrapa(pliki: Record<string, string>, konflikty = 0) {
  const log: string[] = [];
  let doKonfliktu = konflikty;
  const kanal: KanalHubu = {
    czytaj: async (s) => pliki[s] ?? null,
    zapisz: async (s, oczekiwany, nowy): Promise<WynikZapisu> => {
      if (doKonfliktu > 0) {
        doKonfliktu--;
        pliki[s] = `${pliki[s] ?? ""}cudzy zapis\n`;
        log.push(`konflikt ${s}`);
        return "konflikt";
      }
      if (pliki[s] !== oczekiwany) return "konflikt";
      pliki[s] = nowy;
      log.push(`zapis ${s}`);
      return "zapisano";
    },
    utworz: async (s, tresc) => {
      if (s in pliki) throw new Error("plik już istnieje");
      pliki[s] = tresc;
      log.push(`nowy ${s}`);
    },
    utworzFolder: async (s) => void log.push(`folder ${s}`),
    przenies: async (z, cel) => {
      pliki[cel] = pliki[z] ?? "";
      delete pliki[z];
      log.push(`przeniesiony ${z} → ${cel}`);
    },
    otworz: async (s) => void log.push(`otwórz ${s}`),
    otworzAdres: async (a) => void log.push(`adres ${a}`),
    zasob: async () => new ArrayBuffer(1),
  };
  const wpis = (s: string): PlikVaulta => ({ sciezka: s, mtime: 1, rozmiar: 1, tekst: pliki[s] ?? null });
  const stan: StanVaulta = {
    pliki: new Map(Object.keys(pliki).map((s) => [s, wpis(s)])),
    foldery: new Set(["1 Projekty", "1 Projekty/Film 01"]),
  };
  const zdarzenia = { zapisy: 0, odswiezenia: 0, komunikaty: [] as string[] };
  const app = utworzApp(
    kanal,
    () => stan,
    {
      zapisano: () => void zdarzenia.zapisy++,
      odswiez: () => void zdarzenia.odswiezenia++,
      powiadom: (t) => void zdarzenia.komunikaty.push(t),
    },
    new Zasoby(kanal.zasob, () => {}, () => {}, () => "blob:x"),
  );
  return { app, log, stan, zdarzenia, pliki };
}

describe("app.vault i app.fileManager w oknie aplikacji", () => {
  it("process: zmiana na świeżej treści, po cudzym zapisie od nowa", async () => {
    const { app, log, pliki, zdarzenia } = atrapa({ "Zadania.md": "## A\n- [ ] x\n" }, 1);
    const plik = app.vault.getAbstractFileByPath("Zadania.md");
    const widziane: string[] = [];
    const wynik = await app.vault.process(plik, (t) => {
      widziane.push(t);
      return `${t}- [ ] nowe\n`;
    });
    expect(widziane).toEqual(["## A\n- [ ] x\n", "## A\n- [ ] x\ncudzy zapis\n"]);
    expect(wynik).toBe("## A\n- [ ] x\ncudzy zapis\n- [ ] nowe\n");
    expect(pliki["Zadania.md"]).toBe(wynik);
    expect(log).toEqual(["konflikt Zadania.md", "zapis Zadania.md"]);
    expect(zdarzenia.zapisy).toBe(1);
  });

  it("process bez zmiany niczego nie zapisuje; trzy konflikty z rzędu to błąd", async () => {
    const bez = atrapa({ "a.md": "x" });
    await bez.app.vault.process(bez.app.vault.getAbstractFileByPath("a.md"), (t) => t);
    expect(bez.log).toEqual([]);
    const zajety = atrapa({ "a.md": "x" }, 3);
    await expect(zajety.app.vault.process({ path: "a.md" }, (t) => `${t}!`)).rejects.toThrow(/zmieniał się/);
    expect(zajety.zdarzenia.zapisy).toBe(0);
  });

  it("processFrontMatter zapisuje zmianę jednej linii", async () => {
    const { app, pliki } = atrapa({ "1 Projekty/Film 01/Film 01.md": "---\nstatus: pomysł\ntermin: 2026-12-01\n---\n" });
    await app.fileManager.processFrontMatter({ path: "1 Projekty/Film 01/Film 01.md" }, (fm) => {
      fm.status = "w trakcie";
    });
    expect(pliki["1 Projekty/Film 01/Film 01.md"]).toBe("---\nstatus: w trakcie\ntermin: 2026-12-01\n---\n");
  });

  it("getAbstractFileByPath: plik, folder, korzeń albo nic", () => {
    const { app } = atrapa({ "1 Projekty/Film 01/Film 01.md": "" });
    const plik = app.vault.getAbstractFileByPath("/1 Projekty/Film 01/Film 01.md");
    expect(plik).toMatchObject({ path: "1 Projekty/Film 01/Film 01.md", name: "Film 01.md", basename: "Film 01", extension: "md" });
    expect(app.vault.getAbstractFileByPath("1 Projekty")).toMatchObject({ path: "1 Projekty", name: "1 Projekty" });
    expect(app.vault.getAbstractFileByPath("Brak")).toBeNull();
    expect(app.vault.getMarkdownFiles().map((f) => f.path)).toEqual(["1 Projekty/Film 01/Film 01.md"]);
  });

  it("create, createFolder i renameFile od razu widać w stanie vaulta", async () => {
    const { app, stan, log } = atrapa({ "1 Projekty/Strona.md": "a" });
    await app.vault.createFolder("4 Archiwum/Zlecenia");
    expect(app.vault.getAbstractFileByPath("4 Archiwum")).not.toBeNull();
    const nowy = await app.vault.create("4 Archiwum/Zlecenia/Nowe.md", "# Nowe");
    expect(nowy.basename).toBe("Nowe");
    expect(stan.pliki.get("4 Archiwum/Zlecenia/Nowe.md")?.tekst).toBe("# Nowe");
    await expect(app.vault.create("4 Archiwum/Zlecenia/Nowe.md", "x")).rejects.toThrow(/istnieje/);
    await app.fileManager.renameFile({ path: "1 Projekty/Strona.md" }, "4 Archiwum/Strona.md");
    expect(app.vault.getAbstractFileByPath("1 Projekty/Strona.md")).toBeNull();
    expect(app.vault.getAbstractFileByPath("4 Archiwum/Strona.md")).not.toBeNull();
    expect(log).toEqual([
      "folder 4 Archiwum/Zlecenia",
      "nowy 4 Archiwum/Zlecenia/Nowe.md",
      "przeniesiony 1 Projekty/Strona.md → 4 Archiwum/Strona.md",
    ]);
  });

  it("openLinkText otwiera notatkę po ścieżce albo nazwie; odświeżenie Dataview rysuje Hub", async () => {
    const { app, log, zdarzenia } = atrapa({ "Zadania.md": "", "1 Projekty/Film 01/Film 01.md": "" });
    app.workspace.openLinkText("Zadania.md#Film 01");
    app.workspace.openLinkText("Film 01");
    app.workspace.openLinkText("1 Projekty/Film 01/Film 01");
    await Promise.resolve();
    expect(log).toEqual(["otwórz Zadania.md", "otwórz 1 Projekty/Film 01/Film 01.md", "otwórz 1 Projekty/Film 01/Film 01.md"]);
    expect(app.commands.executeCommandById("dataview:dataview-force-refresh-views")).toBe(true);
    expect(app.commands.executeCommandById("inne:polecenie")).toBe(false);
    expect(zdarzenia.odswiezenia).toBe(1);
  });
});

describe("Node w Hubie: tylko dzien.json", () => {
  it("path.join i readFileSync dla dzien.json; reszta to ENOENT", () => {
    let dzien: string | null = '{"data":"2026-12-01"}';
    const wymagaj = utworzRequire(() => dzien);
    const path = wymagaj("path") as { join(...c: string[]): string };
    const fs = wymagaj("fs") as { readFileSync(s: string, k?: string): string; existsSync(s: string): boolean };
    const sciezka = path.join("%APPDATA%", "Asystentka", "dzien.json");
    expect(sciezka).toBe("%APPDATA%/Asystentka/dzien.json");
    expect(fs.readFileSync(sciezka, "utf8")).toBe('{"data":"2026-12-01"}');
    expect(fs.readFileSync("C:\\Users\\Ja\\AppData\\Roaming\\Asystentka\\dzien.json")).toBe('{"data":"2026-12-01"}');
    expect(() => fs.readFileSync("C:/inne.json")).toThrow(/ENOENT/);
    dzien = null;
    expect(() => fs.readFileSync(sciezka)).toThrow(/ENOENT/);
    expect(fs.existsSync(sciezka)).toBe(false);
    expect(() => wymagaj("child_process")).toThrow(/Cannot find module/);
  });
});

describe("kod Hubu i obrazki", () => {
  it("view.js działa jak w dv.view: dv i input, await i return na najwyższym poziomie", async () => {
    const okno: { __hubWidok?: (dv: unknown, input: unknown) => Promise<unknown> } = {};
    new Function("window", zrodloWidoku("const x = await Promise.resolve(dv.n + 1);\nreturn `${input.imie} ${x}` // bez nowej linii"))(okno);
    await expect(okno.__hubWidok?.({ n: 1 }, { imie: "Ala" })).resolves.toBe("Ala 2");
  });

  it("obrazek: najpierw pusty ze znacznikiem, potem adres z pamięci", async () => {
    const gotowe: [string, string][] = [];
    const zasoby = new Zasoby(
      async () => new ArrayBuffer(4),
      (znacznik, adres) => void gotowe.push([znacznik, adres]),
      () => {},
      (_dane, typ) => `blob:${typ}`,
    );
    const pierwszy = zasoby.adres("_System/Hub/saichan praca.png");
    expect(pierwszy).toContain(`${ZNACZNIK_ZASOBU}_System%2FHub%2Fsaichan%20praca.png`);
    expect(zasoby.adres("_System/Hub/saichan praca.png")).toBe(pierwszy);
    await new Promise((r) => setTimeout(r, 0));
    expect(gotowe).toEqual([[pierwszy, "blob:image/png"]]);
    expect(zasoby.adres("_System/Hub/saichan praca.png")).toBe("blob:image/png");
  });

  it("brakujący obrazek: jeden komunikat i bez pytania o plik przy każdym rysowaniu", async () => {
    let pytania = 0;
    const bledy: string[] = [];
    const zasoby = new Zasoby(
      async () => {
        pytania++;
        throw new Error("nie ma pliku");
      },
      () => {},
      (tekst) => void bledy.push(tekst),
      () => "blob:x",
    );
    zasoby.adres("_System/Hub/brak.png");
    await new Promise((r) => setTimeout(r, 0));
    zasoby.adres("_System/Hub/brak.png");
    zasoby.adres("_System/Hub/brak.png");
    await new Promise((r) => setTimeout(r, 0));
    expect(pytania).toBe(1);
    expect(bledy).toEqual(["obrazek _System/Hub/brak.png: Error: nie ma pliku"]);
  });
});
