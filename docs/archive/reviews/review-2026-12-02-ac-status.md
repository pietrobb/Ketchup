# Review 2026-12-02 (ac): stav opráv

Review (`docs/archive/reviews/review-2026-12-02-ac.md`) bol robený na `c1f49324` (0.4.1-dev) a na
`main` ide v tomto PR spolu s review 2026-11-26 (ac), ktorého stav je v
`review-2026-11-26-ac-status.md`. Opravy išli v poradí §7: najprv „hneď“, potom „tento týždeň“,
potom P3. Každá je v samostatnom PR s testom, ktorý bez opravy padne.

Stavy: **opravené** (zlúčené na `main`), **PR otvorený** (oprava s testom, čaká na CI a
zlúčenie), **čiastočne** (časť opravy čaká, v riadku je čo ostáva), **ponechané** (s dôvodom).

## P2

| ID | Stav | PR | Oprava |
|---|---|---|---|
| R1202ac-STEP-1300 | opravené | #303 | Diel, ktorý súbor vyhlasuje za uzavretý (teleso, uzavretá škrupina STEP, manifold solid IGES), sa po šití s otvorenými hranami odmietne s dôvodom; oprava musí zachovať každé teleso, ktoré dostala. Plošné modely sa importujú ako predtým. |
| R1202ac-UL-1300 | opravené | #304 | Ortofoto sa dekóduje na vlastnom vlákne a ukáže sa, keď je hotové; nikdy počas vykresľovania snímky. Obrázok, ktorý sa nedá dekódovať, si okno pamätá s dôvodom a dekódovaný ostane, kým ho dokument drží, takže Späť ho nedekóduje znova. |
| R1202ac-STL-1300 | opravené | #306 | Veľkosť súboru sa porovná s najväčším STL, ktoré parser prijme, skôr ako sa čokoľvek prečíta; čítanie, parsovanie aj kontrola sa po zrušení čoskoro zastavia. |
| R1202ac-STL-1301 | opravené | #329, #334, #335 | Po úplnom nahraní siete do GPU okno zahodí svoju kópiu vrcholov v CPU; snímka pre AI použije buffery okna na tom istom zariadení. Test: 24 000 trojuholníkov predtým držalo 6 580 800 B (~2,7 GB pri 10 M), teraz 0. Prekrytia jedného výskytu (držané pre staršie kamery aj rozpracované) majú rozpočet v bajtoch `OCCURRENCE_OVERLAY_BYTES` (1 GiB) namiesto počtu 4 + 4. #335 (druhá možnosť review: indexované buffery): trojuholník bez plochy (STL) nenesie vlastnú normálu, shader ho osvetlí podľa natočenia, ktoré nájde v pixeli, takže rohy siete zdieľajú všetky jej trojuholníky; plochy sa kreslia s indexmi po častiach najviac 1 M trojuholníkov. Test: 23 760 trojuholníkov na 11 882 rohoch predtým 3 991 680 B v GPU, teraz najviac 950 512 B; kópia v GPU pri 10 M ~0,4 GB namiesto 1,68 GB. Osvetlenie kocky overuje test pixelov. Index výberu (0,24–0,56 GB) má naďalej len limit 10 M trojuholníkov. Spolu ~2 GB na sieť namiesto 4–6 GB; limit 10 M ostáva. |
| R1202ac-STL-1302 | opravené | #306, #320 | #306: znamienkový objem pre každú súvislú škrupinu, prevrátená škrupina, ktorú nič neobsahuje, sa odmietne. #320: prevrátená škrupina v dutine iného telesa (guľa naruby v dutine kvádra) leží mimo materiálu a tiež sa odmietne. |
| R1202ac-CAM-1300 | opravené | #307 | Celý plán CAM má jeden rozpočet práce pre všetky kapsy a po zrušení sa zastaví (príznak kontrolovaný v `PocketWork` aj medzi operáciami). |
| R1202ac-MESH-1300 | opravené | #308, #342 | Jeden index výberu na sieť v jej súradniciach (lúč sa premietne do nich), normála zrkadlenej kópie ukazuje von a náhľad kópie pri Otočiť kreslí GPU, nie vlákno okna. #342: kým index veľkej siete nie je hotový, ukázanie myšou netestuje každý trojuholník na vlákne okna, vráti nič a okno ukáže, že sa sieť pripravuje. |

## P3 (§4)

| Bod | Stav | PR | Oprava |
|---|---|---|---|
| Ortofoto: JPEG celého obrázka pred orezom, skrátené JPEG, prázdny orez otočeného ortofota, `max_alloc`, svetový súbor (veľkosť písmen, BOM) | opravené | #312 | JPEG sa kóduje len pre PDF, po oreze, z pixelov, ktoré pohľad ukazuje; JPEG bez EOI alebo s príliš málo bajtmi na pixel sa odmietne; pohľad mimo otočeného ortofota obrázok vynechá; obrázok väčší, ako podklad drží (16-bit PNG 8 192²), sa odmietne pred alokáciou; svetový súbor sa nájde bez ohľadu na veľkosť písmen a BOM UTF-8 prečíta. |
| 30 podlaží 3 mm od seba: výškové kóty za pohľadom | opravené | #319 | Kóty sa rozložia len vo výške pohľadu, v prípade potreby hustejšie a nakoniec preriedené; najnižšia a najvyššia ostanú vždy. |
| Riadiace znaky v mene dielu v SVG pre Shaper | opravené | #310 | Znaky, ktoré XML nepovoľuje, `xml_escape` nahradí. |
| Shaper: hĺbka nad 43 mm, užší otvor ako fréza, orez kapsy len na obdĺžnik | opravené | #310, #324 | #310: rez hlbší, ako Origin dosiahne (43 mm), správa nahlási. #324: kapsa sa oreže na obrys dielu (úsečky a oblúky) a správa menuje najužší otvor každého dielu. |
| Odpoveď na prepis prežije AI | opravené | #309 | Odpovede na „nahradiť súbor?“ sa vyčistia pri odpojení aj prevzatí okna inou AI. |
| `Asking` a `Declined` pri dvoch súboroch | opravené | #323 | Odmietnutie jedného súboru uzavrie otázku pre celý export. |
| CAM: limit pohybov cez všeobecné `InvalidOperations` | opravené | #317 | Vlastná chyba `CamPlannerError::TooManyMotions` menuje limit a radí zväčšiť krok alebo rozdeliť operáciu. |
| JAF: `"edges": null` | opravené | #310 | Python SDK takú úlohu odmietne pri validácii ako chybu výroby, nie `AttributeError`. |
| STL: odmietnutia bez miesta a počtov | opravené | #315 | `MeshTopologyError` menuje trojuholník, `InvalidBinaryLength` očakávané a skutočné bajty, `TooManyTriangles` počet zo súboru. |
| STL: zastaraný výsledok sa pri potvrdení prerobí na vlákne okna | opravené | #326 | Import STL, ktorý dokument predbehol, sa znovu overí na vlákne. |
| Kľúč prekrytia siete obsahuje digest dokumentu | opravené | #325 | Kľúč je vlastný kľúč siete; nesúvisiaca úprava prekrytie neprerobí. |
| STEP: správa o oprave „within 0.01 mm“ a „ShapeFix applied“ | opravené | #321 | Správa menuje, čo ShapeFix prestaval, a zmeranú medzeru opravených hrán (zaokrúhlenú nahor na 4 desatinné miesta). |
| STEP: opravený diel bez značky pre výrobu a statiku | opravené | #331 | Telo importovaného dielu nesie, čo import opravil (`repairs`, formát 124); `not_made.txt` balíka pre dielňu a kontroly pre AI (`repaired_parts`) taký diel menujú. |
| STEP: pevná tolerancia opravy | ponechané | — | Tolerancia šitia ostáva 0,01 mm. Je to hranica, po ktorú Kečup diel ešte považuje za nakreslený zdrojom; správa po #321 uvádza skutočnú medzeru a po #331 diel nesie značku opravy. Tolerancia podľa veľkosti dielu by menila, ktoré súbory sa prijmú, bez testu, ktorý by bez nej padol. |
| Rozpočet ponechaných dielov počíta len bajty dôkazov (S) | opravené | #330 | Opravený diel sa účtuje aj s natívnym tvarom (`part_retained_bytes`); šitá kocka z testu predtým 5 351 B, teraz 130 279 B. Diel prečítaný ako nakreslený len dôkazy, ako predtým. |
| Limit STEP na požiadavku prekročiteľný o 256 MiB | opravené | #322 | Čítanie je obmedzené na to, čo z limitu požiadavky zostáva; súbor, ktorý medzitým narástol, sa odmietne. |
| Posuvné kovanie ako upevnenie | opravené | #309 | Posuvné kovanie (výsuv, kľzák, Auszug…) je vlastná trieda spoja: diel drží len pri vodorovnej osi `axis=` (do 0,5°) a nikdy nespevňuje prút. |
| `max_gap` upevňujúceho spoja bez hranice | opravené | #309 | `max_gap` upevňujúceho spoja má hornú hranicu; veľká medzera už neplatí ako upevnenie. |
| #273 a #269 bez bežného testu | opravené | #317 | Testy bežia pri každom builde: pred odmietnutím odhadom sa neúčtuje práca a jeden vysoký ostrov sa odmietne pri stavbe pruhov. |
| Testy výkonu v `cam_region/tests.rs` s holým `Duration` | opravené | #317 | Používajú `perf_budget`. |
| CHANGELOG 0.4.0: formát 120 len vetou | opravené | #327 | Poznámky 0.4.0 uvádzajú pri každom doplnku číslo formátu súboru (113 až 122), uhol hrotu vrtáka je formát 120. |

## Stav nálezov z review 11-26 (§3)

Všetkých šesť P2 a šesť bodov P3, ktoré §3 znovu overil ako otvorené, je opravených a zlúčených
na `main`, každý s testom. Ostatné body P3 z review 11-26 sú opravené a zlúčené (#336, #337,
#343 až #347); štrukturálne body 1 a 4 sú opravené čiastočne a zvyšok ostáva otvorený; podrobne v
`review-2026-11-26-ac-status.md`.

## Štrukturálne návrhy (§6)

| Bod | Stav | PR | Čo |
|---|---|---|---|
| 1. Review na `main` s jeho stavom | opravené | tento PR | Oba review a ich stav sú v `docs/archive/reviews/`. |
| 2. Ťažké dekódovanie a parsovanie nikdy vo vykresľovaní snímky | opravené | #304, #306, #308, #326 | Ortofoto na vlákne, STL s limitom veľkosti a zrušením, index výberu na sieť a náhľad kópie na GPU, zastaraný import STL na vlákne. |
| 3. Rozpočet pamäte okna podľa bajtov | čiastočne | #329, #330, #334, #335 | Kópia vrcholov v CPU sa po nahraní zahodí; ponechané opravené diely sa účtujú s tvarom; prekrytia jedného výskytu majú rozpočet `OCCURRENCE_OVERLAY_BYTES` v bajtoch; buffery v GPU sú indexované (#335). Všeobecné účtovanie bajtov na sieť postavené nie je; limit 10 M trojuholníkov ostáva. |
| 4. Oprava geometrie nesmie meniť druh telesa potichu | opravené | #303, #306, #320, #331 | Neuzavreté teleso a škrupina otočená dnu sa odmietnu; opravený diel nesie značku pre výrobu a statiku. |
| 5. Posuvné spoje ako vlastná trieda | opravené | #309 | Pozri P3 vyššie. |
