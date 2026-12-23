# Review 2026-12-23 (og): stav opráv

Review (`docs/archive/reviews/review-2026-12-23-og.md`) bol robený na `7cdbf6d6` (0.6.7).
Opravené sú kroky 1 až 3 z jeho §8. Opravy sú na vetve spolu s review a na `main` ešte nie sú.
Každá má test; čo sa bez opravy pred ňou nevidelo zlyhať, je v riadku napísané.

Stavy: **opravené**, **čiastočne** (v riadku je, čo ostáva), **otvorené** (nezačaté).

## Krok 1

| ID | Stav | Oprava |
|---|---|---|
| R1223og-CI-1 | opravené | Nočný krok Vieweru spúšťa len export balíkov z repozitára a export kuchyne vynechá menom. `check_ignored_tests.py` dovolí test, ktorý potrebuje dokument mimo repozitára, vynechať z CI len vtedy, keď ho niektorý krok takto menuje. Opravený krok na GitHube ešte nebežal; staré issues „Nightly CI red“ treba zavrieť ručne. |
| R1223og-MV-1 | opravené | Diel, ktorý iný dokument nevie prevziať (vŕtaný, oblý, importovaný, z programu), dá do schránky značku bez geometrie a Ctrl+V v tom istom dokumente ho vloží. V inom dokumente okno povie prečo nie a poradí STEP. Kópia, ktorá nič nevzala, nahradí staršiu, nikdy nie vetou okna. Kto skopíruje vŕtaný diel a potom ho zmaže, dostane pri Ctrl+V pravdivý dôvod, ale diel nevloží. |
| R1223og-SN-3 | opravené | Kóta alebo iná poznámka vybraná v modeli sa zmaže klávesom, z ponuky Edit aj pravým klikom, jedným krokom Späť. Poznámku z programu okno odmietne. Výber poznámky sa zruší klávesom Esc a výberom iného, takže neskorší Delete ju nezmaže nepozorovane. |
| R1223og-MV-13 | opravené | Distribute posúva v osiach modelu aj v otočenej, zrkadlenej a vnorenej skupine. Tú istú chybu mali Duplicate, Edit > Paste a Push/Pull bočnej steny bez presného výpočtu; opravené tiež. |
| R1223og-DR-10 | opravené | Nápoveda obdĺžnika ukazuje `3000;2000` vo všetkých piatich jazykoch. |
| R1223og-MV-5 | opravené | Shift drží posun na jednej osi aj na prichytenom bode; os pripnutá šípkou má prednosť. Výkres ostáva vo svojej rovine. |

## Krok 2

| ID | Stav | Oprava |
|---|---|---|
| R1223og-PP-1 | opravené | Zaoblenie, zrazenie a škrupinu postaví presný výpočet pred potvrdením. Ak ich odmietne alebo do 60 s nedokončí, nič sa nezapíše, hodnota ostane a okno povie dôvod. Rovnako sa overí vrecko, prvé vytiahnutie, Offset, Revolve a diel z programu. Bez spusteného výpočtu sa úprava zapíše neoverená ako predtým. |
| R1223og-PP-2 | opravené | Uzavretý spline sa ukladá ako hladké kubické krivky cez všetky body, takže sa dá zatlačiť do dielu aj vytiahnuť. Spline zo staršieho súboru Push/Pull menuje a treba ho nakresliť znova. |

## Krok 3

| ID | Stav | Oprava |
|---|---|---|
| R1223og-PP-5 | opravené | Obrys, ktorý ešte nie je teleso, sa ťahá od svojej roviny po vlastnej normále presne o zadanú dĺžku, na obe strany. |
| R1223og-DR-2 | čiastočne | Zvislý obdĺžnik je bežný uzavretý profil, patrí otvorenej skupine a dá sa zatlačiť do dielu. V otvorenom komponente ostáva náčrtom na pracovnej rovine, lebo profil tam nemá umiestnenie; to vyžaduje zmenu modelu. |
| R1223og-DR-14 | opravené | Zvislý obdĺžnik je po nakreslení vybraný. |
| R1223og-PP-13 | opravené | Offset berie kruh, elipsu, uzavretý spline a zvislé obrysy, Revolve zvislé obrysy. Pri nevhodnom obryse povedia dôvod. Texty dôvodov v ponuke a na lište test nemajú, okrem otvoreného obrysu a náčrtu zo staršieho súboru. |
| R1223og-DR-8 (krok 9) | opravené | Zvislý obdĺžnik ani uzavretá slučka čiar neodpoja program. Pri slučke sa zlyhanie bez opravy nevidelo. |
| R1223og-PP-12 (P3) | čiastočne | Plochý kruh sa dá zatlačiť aj nadol. Nepravdivé dôvody Push/Pull ostávajú. |

## Nové, nájdené pri opravách

| ID | Stav | Nález |
|---|---|---|
| R1223og-MV-15 (P2) | otvorené | Edit > Paste vie vložiť iný diel: skopírovať najnovší kváder, zmazať ho a nakresliť iný, ktorý dostane to isté vnútorné číslo. Paste potom vloží ten nový. Chyba je staršia než tieto opravy. |
| R1223og-PP-17 (P3) | otvorené | Kým presný výpočet pri potvrdení beží, okno stojí, najviac 60 s. Face Push/Pull to tak mal už predtým, teraz to platí aj pre ostatné nástroje. Na veľkom dome sa to nemeralo. |
| R1223og-SE-16 (P3) | otvorené | Vlastné slová kernelu v odmietnutí sú po anglicky v každom jazyku; veta, čo zmeniť, je preložená. |
| R1223og-TST-1 (P3) | otvorené | `exact_assemblies::internal_motion_override_…` a `live_component_exact_reports_…` padajú, keď na štyroch jadrách bežia súbežne s ostatnými: odpoveď príde ako `exact_check_running` a test na výsledok nečaká. Rovnako padajú na `4eb9aaf9` pred opravami; po jednom prejdú. |

Ostatné nálezy z review (kroky 4 až 10) sú **otvorené**.
