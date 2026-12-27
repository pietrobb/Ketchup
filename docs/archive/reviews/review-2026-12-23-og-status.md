# Review 2026-12-23 (og): stav opráv

Review (`docs/archive/reviews/review-2026-12-23-og.md`) bol robený na `7cdbf6d6` (0.6.7).
Opravené sú všetky kroky 1 až 10 z jeho §8. Kroky 1 až 9 a väčšina kroku 10 sú v PR #515, zvyšok kroku 10 (PP-11, návrhy 9 a 10) v PR #521.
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

## Krok 4

| ID | Stav | Oprava |
|---|---|---|
| R1223og-PP-3 | opravené | Vrecko sa vyreže tam, kde je tvar nakreslený, v posunutej, otočenej, zrkadlenej aj vnorenej skupine a v diele vnútri komponentu. Diel sa hľadá podľa skutočného prekrytia tvaru so stenou, nie podľa obdĺžnika okolo nej; ten pri otočených dieloch a pri diele vo výreze iného trafil suseda, vrecko nevzniklo a okno hlásilo úspech. Z viacerých dielov sa reže ten, na ktorom leží väčšina tvaru. Skrytý diel sa nereže. |
| R1223og-DR-3 | opravené | Tvar nakreslený v otvorenej skupine do nej patrí a dá sa zatlačiť aj vytiahnuť, aj po jej opustení. Klik nástrojom Push/Pull naň už nevezme dosku pod ním. S otvorenou skupinou sa reže len diel v nej alebo v jej podskupine; ak tvar leží na inom, okno ho menuje. Diel, tvar mimo otvorenej skupiny a skrytý diel majú každý svoj dôvod namiesto „model sa zmenil“. V otvorenom komponente ostáva tvar mimo neho (DR-2). |
| R1223og-MV-14 | opravené | Linear, Rectangular a Circular pattern aj Mirror fungujú na diele zo skupiny a výsledok je tam, kde ho ukázal náhľad. Posun a kópia cez MCP idú v otočenej skupine po osiach modelu. Klientovi MCP sa diely zo skupín odmietajú ako predtým. |

Pri tom sa opravilo aj toto:

- Záporná hodnota napísaná hneď po vrecku zmení jeho hĺbku, ako pri iných Push/Pull. Predtým bola odmietnutá. V dokumente s programom sa hĺbka mení v programe.
- Na zrkadlenom diele nástroj Čiara kreslil na zem namiesto steny a Mirror s odstupom položil kópiu do originálu.
- Program, ktorý zruší alebo premenuje skupinu, sa dá použiť, aj keď v nej používateľ niečo nakreslil; nakreslené ostane na mieste.

## Krok 5

| ID | Stav | Oprava |
|---|---|---|
| návrh 3 (DR-G1) | opravené | Tvar sa kreslí na rovinnú plochu pod kurzorom, aj otočenú, šikmú alebo zrkadlenú, a rozmery idú rovnobežne s hranami, ktoré tvoria väčšinu jej obrysu. Zatlačenie reže kolmo na plochu. Na importovanej sieti je obdĺžnik vodorovný, nie podľa hrán. Tvar začatý na rohu alebo hrane prejde na plochu, na ktorú kurzor ukáže potom, vedľa dielu na zem. Šípky ďalej pripnú rovinu, ↓ ju vráti na automatickú a stav ju pomenuje; tým je hotová aj prvá časť DR-12. Pri kurzore je malý štvorec roviny. |
| R1223og-DR-5 | opravené | V pohľade spredu, zozadu, zľava a sprava kreslia Rectangle, Circle aj Line v zvislej rovine čelom k pohľadu, keď je zem videná z hrany (pod asi 6°). Na pripnutú rovinu videnú z hrany sa bod nedá položiť a okno to povie. |
| R1223og-DR-6 | opravené | Čiara začatá na boku dielu leží na ňom. |
| R1223og-DR-7 | opravené | Zvislý tvar začatý vedľa dielov stojí na bode zeme, na ktorý sa kliklo. |
| R1223og-MV-3 | opravené | Move v týchto pohľadoch posúva v rovine pohľadu, v perspektíve aj rovnobežne. |
| R1223og-MV-9 | opravené | Rotate bez pripnutej osi otáča v rovine pohľadu; napísaný uhol sa ráta okolo kladnej osi, takže 30° ide spredu v smere hodín a zozadu proti nemu; výkres okolo osi, pozdĺž ktorej je videný. |
| R1223og-SN-4 | opravené | Kóta v modeli má v bočnom pohľade čiaru tam, kam ide tretí klik. Smer odsadenia je nový nepovinný údaj, preto sa dokument s takou kótou ukladá vo formáte 135, ktorý Kečup 0.6.7 a staršie odmietnu ako novší. Nárys na výkrese ju nakreslí, pôdorys a plán DXF ju vynechajú. Funkcia `dim()` v programe smer nemá. |

## Krok 6

| ID | Stav | Oprava |
|---|---|---|
| R1223og-SN-6, MV-4 a návrh 2 (DR-G5) | opravené | So zamknutou osou platí aj značka vedľa osi: čiara, posun aj Measure skončia presne v úrovni označeného bodu a prerušovaná čiara ukáže, kam na os padne. Hrana platí, len keď je celá v jednej úrovni. Kým kurzor ide popri osi (do 16 px), platia len hrany a plochy, ktoré os pretne pri ňom; mimo osi sa na ne ukazuje. Bod v úrovni začiatku sa nepoužije. |
| R1223og-MV-6 | opravené | Rotate ide presne na označený bod, v ramene aj v cieli. Mimo značiek ostávajú kroky po 15°, so Shift po 0,1°. Hrany a otáčaný diel sa pri otáčaní neoznačujú. |
| R1223og-PP-10 | opravené | Hole vŕta v označenom bode, ak leží v rovine plochy, aj keď čaká na predošlú dieru. Berú sa body výkresov a plochých tvarov a stredy. Rohy a hrany telies vrátane susedného dielu nie, polovica diery by bola mimo. Koniec čiary, ktorý leží presne na hrane dielu, sa označí a diera sa odmietne s dôvodom. |
| R1223og-SN-1 | opravené | Measure berie plochu pod kurzorom pred rovinou za ňou. So zamknutou osou berie plochu kolmú na os. V bočnom pohľade meria vedľa dielov v rovine pohľadu. |
| R1223og-SN-5 | opravené | O tom, či je kóta v modeli alebo vo výkrese, rozhoduje, na čo sa klikne prvý bod. Čiara výkresu skrytá za dielom sa neráta, okrem pohľadu zhora. Po kóte dielu nástroj neostane kresliť do výkresu a stojatý výkres kótovaniu dielov nebráni. Pri viacerých výkresoch sa kótuje do toho, na ktorého čiaru sa klikne. |
| R1223og-SN-9 | opravené | Kóta v modeli ukazuje značku na bode, ktorý vezme. |

## Krok 7

| ID | Stav | Oprava |
|---|---|---|
| R1223og-AN-1 | opravené | Šrafa sa upravuje v mierke, uhle a čiarach, ktoré jej dal súbor. Vzor známeho mena s inými čiarami je vzor výkresu a na karte sa tak aj ukáže. Vzor, ktorý sa nezachoval, sa neprekresľuje, neplní sa plnou farbou. |
| R1223og-AN-2 | opravené | Smer kóty je z jej skupiny 50, nech bod 10 leží na kótovacej čiare kdekoľvek; bez nej je kóta vodorovná, ak s tým sedí nameraná hodnota. Zo smerov, ktoré body pripúšťajú, sa berie ten, ktorého dĺžka sedí s nameranou hodnotou. |
| R1223og-AN-3, AN-4 | opravené | Čiary šrafy sa neponúkajú ako body ani na výber. Klik na obrys vyberie obrys, klik do vnútra vyberie šrafu podľa jej plochy, z dvoch cez seba tú menšiu. |
| R1223og-AN-5 | opravené | Jednotka, počet desatinných miest, koncové nuly a čiarka sa berú z textov, ktoré výkres ukazuje, a z nameraných hodnôt, nie z `DIMLFAC` a `DIMDEC`: platí to aj pre programy, ktoré ich nepíšu. Kde nestačí text jednej kóty, rozhodnú ostatné kóty výkresu. Číslo ručne napísané na kótu jej mierku neurčuje, zmizne, keď sa zmení to, čo kóta meria (aj pri polomere a uhle), a štetec číslo kóty nemení. Polovice sa zaokrúhľujú nahor. Kóta, ktorej text by Kečup napísal inak (tolerancie, palce, medzery v tisícoch), sa neprekresľuje a nemá úchopy. Formát 136. |
| R1223og-UL-1 | opravené | Náhľad Trim pozerá len na čiary, ktorých obrys sa čiary dotýka, a každú číta raz. |
| R1223og-UL-2 | opravené | Kópia si drží výkres, ako bol pri kopírovaní. Prilepí sa to, čo sa skopírovalo, aj keď sa originál medzitým zmenil alebo zmazal. Aj uložené DXF dá farby, hrúbky a texty správnym kópiám. |
| R1223og-UL-3 | opravené | Objekt, ktorý nič nekreslí, sa pri kopírovaní preskočí. Kopírujú sa aj výplne šípok. |
| R1223og-UL-4 | opravené | Časti orezanej hrany sú ďalej hranami. Po Undo sa hranou nestane iná čiara, ktorá dostala to isté číslo. |
| R1223og-UL-5 | opravené | Časti ručne kreslenej čiary majú farbu a hrúbku podľa vrstvy; vlastný štýl si nechajú. |

## Krok 8

Vlastník rozhodol, že klik vyberie všade celú skupinu, najvonkajšiu; dvojklik do nej vojde a Esc z nej vyjde.

| ID | Stav | Oprava |
|---|---|---|
| R1223og-SE-1 | opravené | Komponent sa kreslí ako ostatné diely, klik ho vyberie celý, dvojklik ho otvorí. V otvorenom komponente sa diely posúvajú, otáčajú, farbia a mažú, naraz vo všetkých kópiách, a okno povie v koľkých. Ungroup (Ctrl+Shift+G) z neho spraví skupinu. |
| R1223og-SE-9, MV-7 | opravené | Ctrl+Move, Ctrl+Rotate, Duplicate, schránka, Mirror a polia kopírujú celé skupiny a komponenty: vznikne nová skupina so všetkým, čo v pôvodnej bolo, aj so skrytými dielmi. Všetky kópie robí jeden plánovač (`copies.rs`), aj pre AI klienta. |
| R1223og-MV-12 | opravené | Klik, Shift, výberové okno, Move, Rotate a Scale berú skupinu ako jeden objekt, aj keď sú hotové presné plochy. Skupiny sa vnárajú. Riadok v Outlineri ďalej vyberie jeden diel zatvorenej skupiny. |
| Návrhy 5 a 6 | hotové | Kopírovanie celých skupín; klik na skupinu, dvojklik dnu, vnáranie. |
| SE-G9, SE-G10 | hotové | Úprava zdieľaného tvaru povie, koľko kópií sa zmenilo. Skupina, komponent aj diel sa premenujú klávesom F2. |

Vedome ostáva: v programe ručná kópia iná než Mirror odpojí program (s oznámením), rovnako zmazanie skupiny, ktorú program nevie vynechať samu. Skupinu so skrytými dielmi Delete odmietne, kým sa neukážu. Kópie nedostanú spoje originálu a okno to povie.

## Krok 9

| ID | Stav | Oprava |
|---|---|---|
| R1223og-DR-1, DR-13, SN-7 | opravené | Nástroj ostáva po Esc, Späť aj po uzavretí tvaru pripravený. Ctrl+Z najprv berie späť kliknuté body tvaru alebo merania, až potom zmenu modelu. |
| R1223og-DR-4, MV-2 | opravené | Kruh ani stred otočenia už neskočí na os schovanú za plochou. Posun z rohu spoločného so susedom nechá výber. |
| R1223og-DR-9, UL-8 | opravené | Tvar, ktorý nemôže vzniknúť, povie prečo: príliš malý, na jednej čiare, kríži sa, neleží v rovine. Offset výkresu odmietne nevhodný objekt pri prvom kliku. |
| R1223og-DR-11 | opravené | Šípky v nápovedách sa kreslia a test stráži, že každý znak textov má obraz. |
| R1223og-DR-12 | opravené | Rovinu ukazuje malý štvorec pri kurzore (krok 5). |
| R1223og-PP-4 | opravené | Opravil už krok 6, pribudol test. |
| R1223og-PP-8 | opravené | Enter potvrdí ponúkanú hodnotu. Hodnotu, ktorú nástroj nevie vziať, povie hneď. |
| R1223og-PP-9, PP-15 | opravené | Offset nakreslí nový obrys, pôvodný nechá a program neodpojí. Berie aj splajny, elipsy a zmiešané obrysy a nakreslí všetky obrysy, na ktoré sa tvar rozpadne. |
| R1223og-PP-14 | opravené | Rez, ktorý nič neodobral, sa odmietne a obe telesá ostanú. |
| R1223og-PP-16 | opravené | Importované teleso berie Fillet, Chamfer a Hole hneď po otvorení. |
| R1223og-MV-10, MV-11 | opravené | Úchyt Scale drží pod kurzorom aj v perspektíve. Pole hodnoty ukazuje stupne, násobok alebo mm a uhol na tri desatinné miesta. |
| R1223og-SE-2, SE-11 | opravené | Karta výberu je pod zoznamom a má stálu výšku. Oko v riadku je tlačidlo a skrytý diel sa dá vybrať aj ukázať. |
| R1223og-SE-4 | opravené | Ponuky sa dajú posúvať a prepínače zobrazenia majú vlastnú podponuku. |
| R1223og-SE-5 | opravené | Scéna aj pohľad pri otvorení ukážu celý uložený záber v okne každej veľkosti (formát 137). |
| R1223og-SE-6, SE-7 | opravené | Výber oknom neberie odrezané diely. Diely majú prednosť pred čiarami výkresu a stav povie, čo sa vynechalo. |
| R1223og-SE-10, SE-15 | opravené | Esc najprv zavrie ponuku alebo okno a výber nechá. Písmená v okne nespustia nástroj a Enter v poli mena potvrdí. |
| R1223og-SE-12, SE-13 | opravené | Opravili ich už skoršie kroky, pri kroku 9 sa neprejavili. |
| R1223og-SE-14 | opravené | Orbit sa zastaví pri pohľade zhora a zdola. |
| R1223og-AN-6, AN-9 | opravené | Nová kóta vo výkrese s mierkou ukáže rozmer modelu v jednotke a zaokrúhlení výkresu. V starších súboroch sa také kóty pri otvorení prepočítajú a okno povie koľko (formát 136). |
| R1223og-AN-7, AN-10, AN-11 | opravené | Výšková značka presunutá sama ukáže novú výšku. Po ťahaní úchytu stav povie, čo sa stalo. Šrafa ide s obrysom celá. |
| R1223og-AN-8 | opravené | Ctrl+Z vráti polohu pohľadu na hárku, Esc zruší ťahanie a dá sa umiestniť automaticky. |
| R1223og-AN-12 | opravené | Kóta nesie do DXF svoj štýl, mierku aj textový štýl. V AutoCADe neoverené. |
| R1223og-UL-6 | opravené | S Ortho ide úchyt tam, kde ho ukazoval náhľad. |
| R1223og-UL-9, UL-12 | opravené | Trim berie aj čiary v blokoch, oblúky a kružnice. Oblúk má úchyty koncov, polomeru a stredu. |
| R1223og-UL-11, UL-13, UL-14 | opravené | Nástroje výkresu hovoria, čo kliknúť. Kreslí sa do vrstvy, ktorú vidno. O tom, či sa kreslí do výkresu, rozhodujú diely, ktoré v modeli naozaj sú. |
| DR-G7, MV-G3, UL-G4 | hotové | Uhol berie aj sklon (`3:12`, `35%`). Čiara a úchyty výkresu berú krok `300;400` a dĺžku s uhlom `1000<45`. |
| MV-G5 | hotové | Presun na napísaný bod `[1000;0;2800]`; poloha výberu sa dá prepísať v karte. |
| PP-G4 | hotové | Dvojklik nástrojom Push/Pull zopakuje poslednú vzdialenosť na inej ploche. |
| AN-G4 | hotové | Vzdialenosť kótovacej čiary sa dá napísať; pribudli kóty od jednej základne. |
| UL-G8, UL-G9 | hotové | Ctrl+A, Ctrl+X a Ctrl+D platia pre objekty výkresu; po Move s Ctrl ide aj `3x` a `/3`. |
| SE-G2 | hotové | Výber oknom sa dá začať na diele, napríklad na podlahe. |

Vedome ostáva: mierka kóty zapísaná len v štýle výkresu, nie pri kóte samej, sa nečíta. Move s krokom a Rotate s uhlom napísaným pred prvým klikom nerobia pri objektoch výkresu nič a stav to povie. Dôvody z plánovača a karta variantov sú po anglicky v každom jazyku.

## Krok 10

| ID | Stav | Oprava |
|---|---|---|
| R1223og-SN-2 a návrh 12 (AN-G1) | opravené | Kóta na modeli sleduje roh, hranu alebo kružnicu, na ktorej sa nakreslila: po posune, otočení, zmene rozmeru aj po Union (formát 138). Keď meraný diel zanikne, ukáže „?“ a povie prečo, aj v exportoch. Kóty vo výkrese idú s čiarami, ktoré merajú. |
| Návrh 1 (SN-G1, MV-G4) | hotové | Line, Move a Measure idú presne po osi, pri ktorej je kurzor, a rovnobežne alebo kolmo na hranu, na ktorú sa naposledy ukázalo. Shift smer podrží. |
| Návrh 4 (SN-G2) | hotové | Ťah od hrany alebo rohu v Measure nechá vodiacu čiaru alebo bod (formát 139). Prichytáva sa na ne každý nástroj; v exportoch ani výkazoch nie sú. |
| Návrh 7 (DR-G2) | hotové | Veľkosť napísaná hneď po nakreslení opraví kruh, mnohouholník, obdĺžnik, elipsu, oblúk aj čiaru. |
| Návrh 8 (PP-G1) | hotové | Fillet, Chamfer a Shell sa spustia bez výberu, hrany a plochy sa klikajú v nástroji a hotové teleso sa ukazuje po každom kliku. Shell program neodpojí. |
| Návrh 11 (DR-G3, DR-G4) | hotové | Čiary a oblúky sa uzavrú do plochy v ľubovoľnom poradí a rovine. Oblúk sa dá kresliť v reťazi čiar. |
| R1223og-PP-11 a návrh 9 (PP-G2) | opravené | Sweep vezme nakreslený obrys a potom dráhu: čiary a oblúky, iný obrys, hrany telesa alebo okraj plochy. Ostré rohy medzi rovnými úsekmi spojí šikmo (formát 140). Profil, ktorý by narazil sám do seba, odmietne a povie prečo. Loft z ponuky zmizol, v programoch, pre AI klientov a v starých súboroch ostáva. |
| Návrh 10 (PP-G3) | hotové | Offset vezme aj okraj rovnej plochy telesa. Push/Pull vedľa obrysu nakresleného vnútri posunie len plochu medzi nimi: drážku, lem alebo steny. Predtým posunul celú plochu. Obrys, ktorý by prešiel cez celý diel, okno odmietne; predtým nechal na tom istom mieste druhý diel. |

Vedome ostáva: stratená kóta sa nedá znova pripojiť, treba ju nakresliť znova; Subtract a Intersect ju stratia. Steny vŕtanej diery a plocha spojená z dvoch telies nemajú v jazyku programu meno, takže ich hranu v dokumente s programom Fillet ani Chamfer nevezme a povie prečo. Plochu medzi obrysmi na diele z programu posunie Push/Pull len na šiestich vonkajších stranách a hodnota napísaná až po posunutí ju neopraví. Union a Subtract nevezmú teleso so zaoblením, zrazením alebo škrupinou, ako predtým. Vo veľkom dome trvá záber pri otáčaní asi 32 ms a pri ťahaní plochy asi 50 ms, cieľ je 16,7 ms.

## Nové, nájdené pri opravách

| ID | Stav | Nález |
|---|---|---|
| R1223og-MV-15 (P2) | opravené | Edit > Paste vloží to, čo sa skopírovalo, aj keď sa originál medzitým zmazal a jeho vnútorné číslo dostal iný diel. |
| R1223og-PP-17 (P3) | opravené | Kým sa potvrdená úprava počíta, okno ide ďalej. Esc ju zastaví, iná hodnota ju nahradí; klik, uloženie aj zatvorenie okna sa vykonajú po nej. V programe so 700 dielmi trvá najdlhší záber po potvrdení asi 0,2 s. |
| R1223og-SE-16 (P3) | opravené | Čo sa nedá postaviť, povie okno vo svojom jazyku aj s najväčším polomerom, ktorý sa zmestí. Slová kernelu ostávajú v zázname. Sweep a Loft sa pred zápisom tiež overia. |
| R1223og-TST-1 (P3) | opravené | Testy čakajú na konečný výsledok presnej kontroly. |
| R1223og-PP-18 (P3) | opravené | V zväčšenej alebo zmenšenej skupine sa tvar zareže do dielu tam a taký veľký, ako je nakreslený. V skupine natiahnutej v jednom smere viac ako v inom to okno odmietne a povie prečo; samostatný diel tam už nevznikne. |
| R1223og-MV-16 (P3) | opravené | V dokumente s programom patrí zrkadlená kópia dielu zo skupiny aj diel vytiahnutý z tvaru v otvorenej skupine do tej skupiny (riadok `add_to_group`). |
| R1223og-PP-19 (P3) | opravené | Diel sa zareže jeden ako predtým, ale stav menuje diely, na ktorých tvar leží a nezarezal ich, a povie, čo s tým. |
| R1223og-AN-13 (P3) | opravené | Nová kóta je v jednotke a s počtom desatinných miest výkresu. |

Ostatné nálezy z review majú stav v tabuľkách vyššie; čo v nich nie je, je **otvorené**.
