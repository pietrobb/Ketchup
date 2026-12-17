# Review 2026-11-26 (ac): stav opráv

Review (`docs/archive/reviews/review-2026-11-26-ac.md`) bol robený na `342f7642` (0.3.4-dev). Na
`main` sa dostal až spolu s review 2026-12-02 (ac) v tomto PR (review 12-02 §6 bod 1). Review
12-02 na `c1f49324` znovu overil, že jeho šesť P2 a šesť bodov P3 ostalo otvorených. Opravy išli
v poradí review 12-02 §7, každá v samostatnom PR s testom, ktorý bez opravy padne.

Stavy: **opravené** (zlúčené na `main`), **PR otvorený** (oprava s testom, čaká na CI a
zlúčenie), **v práci** (oprava sa robí v tejto vetve, ešte bez PR), **ponechané** (s technickým
dôvodom).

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
| Požiadavky len na čítanie ukončia kontrolu na pozadí | opravené | #328 | Požiadavka, ktorá dokument nemení (snímka, pohľad, výber, rez, uloženie, čítanie), nechá presnú kontrolu po `apply` dobehnúť (`edits_nothing`); `exact_check_superseded` dá len požiadavka, ktorá dokument mení. |
| Uloženie cez odkaz na niečo, čo nie je obyčajný súbor (FIFO, socket, zariadenie) | opravené | #309 | Cieľ odkazu, ktorý nie je obyčajný súbor, sa odmietne s dôvodom; uloženie sa nezasekne na FIFO ani nenahradí socket. |
| `purchased(qty=)` nad počet | opravené | #311 | `qty` má rovnaké hranice ako počet `hardware=` spoja (1 až 2 147 483 647); `10**31` zastaví program namiesto 1 kusa v zozname kovania a dve najväčšie položky sa sčítajú bez pretečenia. |
| PDM na vlákne okna, FIFO ako zdroj závislosti | opravené | #318 | Závislosť vydania sa otvorí bez čakania (`O_NONBLOCK` na Unixe) a číta sa len obyčajný súbor; FIFO, socket či zariadenie sa odmietne ako „not a regular file“ a okno nezamrzne. Presun PDM z vlákna okna je v §6 bode 4. |
| Fuzzer `load.rs` bez seedu bez kontrolného súčtu | opravené | #313 | Fuzz job seeduje cieľ `load` holým snímkom `KETCHUPDOC` bez súčtu (`format113-hole-callouts.bin`), takže mutácie siahnu na validáciu triedy PS-1100. |

Ostatné body P3 z §4 review 12-02 znovu neoveroval a do poradia §7 ich nezaradil. Patria do
„oprav všetko“ rovnako ako ostatné, preto sa opravujú v tejto vetve v poradí podľa rizika (prvý
riadok prvý), každý s testom, ktorý bez opravy padne:

| Poradie | Bod | Stav | Poznámka |
|---|---|---|---|
| 1 | PDM: `pdm_release_create` v `ketchup-headless` kopíruje ľubovoľný čitateľný súbor (S); okno medzi kontrolou ciest a zápisom (S) | kopírovanie: opravené (#336); okno: ponechané | Headless berie súbor vydania len z priečinka uloženého dokumentu (relatívne alebo absolútne pod ním, bez `..`, odkazu, junction a zdieľania; text sa overí pred prístupom na disk), inak `pdm_dependency_outside_folder`; neuložený dokument závislosti nemá. Test `a_release_copies_files_only_from_the_documents_folder`. Okno medzi kontrolou ciest a zápisom ponechané: využije ho len ten, kto už smie zapisovať do repozitára; zápis je no-clobber, takže podvrhnutý odkaz vytvorí nanajvýš nový súbor s menom SHA-256 a nič neprepíše; úplné uzavretie potrebuje zápis cez handle priečinka (`openat`/`renameat`, `NtCreateFile` s koreňovým handle), ktorý std nemá. |
| 2 | Ukladanie: bity setuid/setgid, `like` na Windows (atribút len na čítanie, ACL) | opravené (#309, #337) | Odkaz na nie-súbor je opravený v #309. #337: uloženie ponechá len práva rwx (4775 sa zmení na 0775, setuid, setgid ani sticky sa neskopírujú); na Windows komentár už netvrdí, že sa zachová ACL a atribút len na čítanie, a testy pripínajú, čo sa stane. |
| 3 | Načítanie: duplicitný kľúč CBOR, zle zaradený `overrides`, správa pri posunutom `joints` | opravené (#343) | Mapa s tým istým kľúčom dvakrát sa odmietne s cestou ku kľúču (nie „vyhrá posledný“); položka `overrides`, `joints`, `spaces` či `clearances` zaradená pod iné id, než nesie, sa odmietne podľa kľúča, nie ako prázdny objem. |
| 4 | MCP: kvadratická dávka so zrušeniami, zrušené volanie v dávke beží ďalej, limit vnorenia v `docs/program-language.md` | opravené (#344) | Zrušenie pozrie len volania pod svojím id (40 000 volaní + 40 000 zrušení už neblokuje vlákno pingov); každé volanie dávky sa ráta do limitu fronty a úplne zrušená dávka z fronty odíde. Referencia uvádza skutočné limity vnorenia (zoznam ≤ 196, `if` ≤ 98). |
| 5 | Kúpené diely: dva názvy `part=` pre ten istý diel; diel na nenačítanom importe (`floating_part`, `member_not_carried`); `canonicalize` cez junction, `CON.step`, `fs::read` bez limitu po kontrole dĺžky | opravené (#345) | Dva `part=` pre ten istý diel zostavy na jeho mieste sú chyba a kusovník ho ráta raz; diel na nenačítanom importe je „neoverené“, nie falošný výsledok; meno, ktoré Windows číta ako zariadenie (`CON.step`, `com1.step`), sa odmietne; kontrola súboru STEP hlási súbor dosiahnutý bez nasledovania odkazu. Množstvo čítaných dát obmedzujú #271 a #322. |
| 6 | Kontrola na pozadí po zatvorení dokumentu žije ~300 s; spoj dvoch kociek len cez hranu; nezrušiteľné `plan_rule_model_batch` (S) | opravené (#346) | Zatvorenie dokumentu zruší jeho kontrolu a `program_check_job` sa uvoľní v ďalšom snímku; dve kocky, ktoré sa dotýkajú len hranou alebo rohom, sa hlásia ako problém spoja; `plan_rule_model_batch` a kroky po príkazoch sa po zrušení zastavia, plánovanie pred každým dielom. |
| 7 | CI: `test_ci_root_tests.py` ďalšie vzory, rezerva `check_no_named_products.py`, dĺžka CHANGELOG Unreleased; DWG: deklarovaná veľkosť sekcie v `acadrust` | opravené (#347) | Behy pod rootom maskované shellom (`set +o errexit`, `if ! sudo`, `false && sudo`, `exit 0` pred behom, `sudo \| tee` bez `pipefail`) sa nerátajú; `check_no_named_products.py` zlyhá, keď výskyty ubudli a základ sa neznížil; test obmedzuje dĺžku Unreleased. DWG s deklarovanou sekciou nad 1024-násobok dĺžky súboru sa odmietne pred alokáciou a worker beží ďalej. |

## Štrukturálne návrhy (§6)

| Bod | Stav | PR | Čo |
|---|---|---|---|
| 1. Argumenty MCP podľa schémy | čiastočne | #301 | `source_folder` od klienta sa odmieta a priečinok prechádza kontrolou lokálnej cesty. Všeobecné odmietanie argumentov mimo schémy každého nástroja ostáva otvorené; oprava P3 riadku 4 (#344) ho neriešila a v 0.5.0 nie je. Všeobecná oprava je v #468, ktorý čaká na schválenie operátorom. |
| 2. Práva od začiatku | opravené | #300, #316 | Súbor s obsahom dokumentu vzniká len pre vlastníka a rozširuje sa po zápise. |
| 3. Neznáma vzdialenosť nie je dôkaz | opravené | #305, #314 | Spoj bez vzdialenosti sa meria medzerou obalov; nedokončená kontrola je `pending`, nie `ok`. |
| 4. PDM ako služba vo workeri | opravené | #305, #318, #491 | Katalóg je tolerantný k cudzím súborom a FIFO okno nezamrazí. Vytvorenie, otvorenie a porovnanie vydania aj zoznam repozitára bežia vo workeri; okno ostáva použiteľné a ponúka Zrušiť. Zrušenie sa kontroluje medzi súbormi a po 1 MiB; vydanie sa zapíše pod dočasnými menami a premenuje až po poslednej kontrole (index naposledy), takže po zrušení nezostane polovičné vydanie. Testy: headless UI test zrušenia a test, ktorý zruší vydanie pri každej kontrole. |
