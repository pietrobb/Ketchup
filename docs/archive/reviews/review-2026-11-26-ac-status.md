# Review 2026-11-26 (ac): stav opráv

Review (`docs/archive/reviews/review-2026-11-26-ac.md`) bol robený na `342f7642` (0.3.4-dev). Na
`main` sa dostal až spolu s review 2026-12-02 (ac) v tomto PR (review 12-02 §6 bod 1). Review
12-02 na `c1f49324` znovu overil, že jeho šesť P2 a šesť bodov P3 ostalo otvorených. Opravy išli
v poradí review 12-02 §7, každá v samostatnom PR s testom, ktorý bez opravy padne.

Stavy: **opravené** (zlúčené na `main`), **PR otvorený** (oprava s testom, čaká na CI a
zlúčenie), **otvorené** (nespracované, s dôvodom), **odložené** (s dôvodom).

## P2

| ID | Stav | PR | Oprava |
|---|---|---|---|
| R1126ac-SEC-1200 | opravené | #301 | Server MCP odmietne `source_folder` ako argument od klienta (priečinok odvodí len zo `source_path`) a okno odmietne priečinok mimo lokálnych diskov podľa textu cesty, skôr ako sa ho dotkne. Sonda z review (`\\attacker.example\s`) už nevyvolá spojenie SMB. |
| R1126ac-PS-1200 | opravené | #300, #316 | Dočasná kópia pri ukladaní vzniká len pre vlastníka a práva a skupinu dokumentu dostane až po zápise; skupinu, ktorú používateľ nemôže prevziať, nahradia práva bez bitov skupiny. Platí pre dokument aj `.recovery` (len Unix, Windows bez zmeny). #316: rovnako prvý `.work-recovery` súkromného dokumentu. |
| R1126ac-PS-1201 | opravené | #305 | Výskyty a skupiny sa overia pred kontrolami položiek (vrátane auditu receptu), takže súbor formátu 98 s výskytom chýbajúcej definície sa odmietne s dôvodom, nie panikou. |
| R1126ac-PG-1200 | opravené | #305 | Keď presná kontrola nedá vzdialenosť dvojice spoja, medzera obalov je dolná hranica vzdialenosti a nad `max_gap` sa hlási `joint_without_contact` ako v CLI. |
| R1126ac-PDM-1200 | opravené | #305 | `create_child_release` overí hĺbku reťaze pred zápisom; 257. vydanie sa odmietne a katalóg ostane čitateľný. |
| R1126ac-PDM-1201 | opravené | #305 | Dočasný súbor manifestu vzniká v `tmp/` vedľa `releases/`; položka, ktorá nie je vydaním, sa odmietne ako neplatná položka vydania s jej menom. |

## P3 (§4)

Body, ktoré review 12-02 §3 znovu overil ako otvorené, a ďalšie z §4 spracované v tejto vetve:

| Bod | Stav | PR | Oprava |
|---|---|---|---|
| `apply` s nedokončenými kontrolami vráti `report.ok=true` | opravené | #314 | Kým kontroly nedobehnú, `report.ok` je `null` a `validation.joints_and_holes.state` je `"pending"`; odpoveď netvrdí ani v poriadku, ani skontrolované spoje. |
| Požiadavky len na čítanie ukončia kontrolu na pozadí | PR otvorený | #328 | Požiadavka, ktorá dokument nemení (snímka, pohľad, výber, rez, uloženie, čítanie), nechá presnú kontrolu po `apply` dobehnúť (`edits_nothing`); `exact_check_superseded` dá len požiadavka, ktorá dokument mení. |
| Uloženie cez odkaz na niečo, čo nie je obyčajný súbor (FIFO, socket, zariadenie) | PR otvorený | #309 | Cieľ odkazu, ktorý nie je obyčajný súbor, sa odmietne s dôvodom; uloženie sa nezasekne na FIFO ani nenahradí socket. |
| `purchased(qty=)` nad počet | opravené | #311 | `qty` má rovnaké hranice ako počet `hardware=` spoja (1 až 2 147 483 647); `10**31` zastaví program namiesto 1 kusa v zozname kovania a dve najväčšie položky sa sčítajú bez pretečenia. |
| PDM na vlákne okna, FIFO ako zdroj závislosti | PR otvorený | #318 | Závislosť vydania sa otvorí bez čakania (`O_NONBLOCK` na Unixe) a číta sa len obyčajný súbor; FIFO, socket či zariadenie sa odmietne ako „not a regular file“ a okno nezamrzne. Presun PDM z vlákna okna je v §6 bode 4. |
| Fuzzer `load.rs` bez seedu bez kontrolného súčtu | opravené | #313 | Fuzz job seeduje cieľ `load` holým snímkom `KETCHUPDOC` bez súčtu (`format113-hole-callouts.bin`), takže mutácie siahnu na validáciu triedy PS-1100. |

Ostatné body P3 z §4 review 12-02 znovu neoveroval a do poradia §7 ich nezaradil. V tejto vetve
(opravy review 12-02 a nezlúčených nálezov 11-26) ostali **otvorené**, na rozhodnutie vlastníka,
či ich zaradiť:

| Bod | Stav | Dôvod |
|---|---|---|
| Kúpené diely: dva názvy `part=` pre ten istý diel; diel na nenačítanom importe (`floating_part`, `member_not_carried`); `canonicalize` cez junction, `CON.step`, `fs::read` bez limitu po kontrole dĺžky | otvorené | Mimo zoznamu review 12-02 §3 a §7. Množstvo čítaných dát obmedzuje #271 a #322. |
| Kontrola na pozadí po zatvorení dokumentu žije ~300 s; spoj dvoch kociek len cez hranu; nezrušiteľné `plan_rule_model_batch` (S) | otvorené | Mimo zoznamu review 12-02 §3 a §7. |
| Ukladanie: bity setuid/setgid, `like` na Windows (atribút len na čítanie, ACL) | otvorené | Odkaz na nie-súbor je opravený v #309; maska práv a ACL na Windows sú samostatná zmena. |
| MCP: kvadratická dávka so zrušeniami, zrušené volanie v dávke beží ďalej, limit vnorenia v `docs/program-language.md` | otvorené | Mimo zoznamu review 12-02 §3 a §7. |
| Načítanie: duplicitný kľúč CBOR, zle zaradený `overrides`, správa pri posunutom `joints` | otvorené | Mimo zoznamu review 12-02 §3 a §7; seed fuzzera z #313 túto triedu teraz pokrýva v noci. |
| PDM: `pdm_release_create` v `ketchup-headless` kopíruje ľubovoľný čitateľný súbor (S); okno medzi kontrolou ciest a zápisom (S) | otvorené | Mimo zoznamu review 12-02 §3 a §7. |
| DWG: deklarovaná veľkosť sekcie v `acadrust` | odložené | Zdokumentovaná trieda; worker s limitom pamäte okno chráni (review §4). |
| CI: `test_ci_root_tests.py` ďalšie vzory, rezerva `check_no_named_products.py`, dĺžka CHANGELOG Unreleased | otvorené | Dnešný `ci.yml` je v poriadku (review §4); CHANGELOG 0.4.0 bol medzitým vydaný. |

## Štrukturálne návrhy (§6)

| Bod | Stav | PR | Čo |
|---|---|---|---|
| 1. Argumenty MCP podľa schémy | čiastočne | #301 | `source_folder` od klienta sa odmieta a priečinok prechádza kontrolou lokálnej cesty. Všeobecné odmietanie argumentov mimo schémy každého nástroja postavené nie je. |
| 2. Práva od začiatku | opravené | #300, #316 | Súbor s obsahom dokumentu vzniká len pre vlastníka a rozširuje sa po zápise. |
| 3. Neznáma vzdialenosť nie je dôkaz | opravené | #305, #314 | Spoj bez vzdialenosti sa meria medzerou obalov; nedokončená kontrola je `pending`, nie `ok`. |
| 4. PDM ako služba vo workeri | čiastočne | #305, #318 | Katalóg je tolerantný k cudzím súborom a FIFO okno nezamrazí; presun PDM z vlákna okna do workera postavený nie je. |
