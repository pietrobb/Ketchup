//! The printable structural calculation in Slovak or Czech (review 2026-11-08
//! §5.3): one HTML page set from a [`Report`], laid out for A4, as an annex to
//! the documents of a building permit. It opens with the overall verdict and
//! the exit code of the command line, and every error and warning of the
//! report (og:R1110-PG-402). For each member it gives its inputs,
//! each check with the clause and equation it follows, the governing
//! combination and place, and the stretches of its edges that parts hold
//! sideways; then the joints. It prints what the report computed and nothing
//! more: a member left not verified says so with why, and the page leaves the
//! lines for the engineer who signs it.
use crate::loads::{Brace, LOAD_KINDS, Loads, MAINTENANCE_LOAD, MemberLoad};
use crate::member_check::{Check, MemberCheck};
use crate::site::{Site, SnowRule, snow_rule};
use crate::{Report, Severity, Statics, WorkshopVerdict};

/// The language of the calculation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Slovak,
    Czech,
}

impl Language {
    /// `sk`, or `cz` / `cs`, in any case.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code.to_ascii_lowercase().as_str() {
            "sk" => Some(Self::Slovak),
            "cz" | "cs" => Some(Self::Czech),
            _ => None,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Slovak => "sk",
            Self::Czech => "cs",
        }
    }

    fn says(self, slovak: &'static str, czech: &'static str) -> &'static str {
        match self {
            Self::Slovak => slovak,
            Self::Czech => czech,
        }
    }
}

const MONTH_NAMES: [(&str, &str); 12] = [
    ("január", "leden"),
    ("február", "únor"),
    ("marec", "březen"),
    ("apríl", "duben"),
    ("máj", "květen"),
    ("jún", "červen"),
    ("júl", "červenec"),
    ("august", "srpen"),
    ("september", "září"),
    ("október", "říjen"),
    ("november", "listopad"),
    ("december", "prosinec"),
];

/// The name of each load kind of [`LOAD_KINDS`], in its order.
const KIND_NAMES: [[&str; 2]; 4] = [
    ["stále (G)", "stálé (G)"],
    ["úžitkové, kat. A", "užitné, kat. A"],
    ["strecha, kat. H", "střecha, kat. H"],
    ["sneh", "sníh"],
];

fn kind_name(kind: &str, language: Language) -> String {
    LOAD_KINDS
        .iter()
        .position(|known| *known == kind)
        .map_or_else(
            || kind.to_owned(),
            |i| KIND_NAMES[i][usize::from(language == Language::Czech)].to_owned(),
        )
}

/// A check's name and the clauses and equations it follows; k_h of glulam is
/// in 3.3 (review 2026-11-10 og PG-404).
fn check_name(name: &str, glulam: bool, language: Language) -> (String, &'static str) {
    let (slovak, czech, clauses) = match name {
        "bending" if glulam => (
            "Ohyb",
            "Ohyb",
            "EN 1995-1-1 6.1.6 (6.11), (6.12); k_h 3.3 (3.2)",
        ),
        "bending" => (
            "Ohyb",
            "Ohyb",
            "EN 1995-1-1 6.1.6 (6.11), (6.12); k_h 3.2 (3.1)",
        ),
        "lateral_torsional" => (
            "Klopenie",
            "Klopení",
            "EN 1995-1-1 6.3.3 (6.33); σ_m,crit (6.32), k_crit (6.34), l_ef tab. 6.1",
        ),
        "shear" => ("Šmyk", "Smyk", "EN 1995-1-1 6.1.7 (6.13); k_cr 6.1.7(2)"),
        "shear_notch" => (
            "Šmyk pri záreze",
            "Smyk u zářezu",
            "EN 1995-1-1 6.5.2 (6.60); k_v (6.62)",
        ),
        "deflection_inst" => (
            "Okamžitý priehyb",
            "Okamžitý průhyb",
            "EN 1995-1-1 2.2.3, 7.2 tab. 7.2; EN 1990 6.5.3 (6.14b)",
        ),
        "deflection_fin" => (
            "Konečný priehyb",
            "Konečný průhyb",
            "EN 1995-1-1 2.2.3 (2.3)–(2.5), 7.2 tab. 7.2; EN 1990 6.5.3 (6.14b)",
        ),
        "compression" => (
            "Tlak so vzperom",
            "Tlak se vzpěrem",
            "EN 1995-1-1 6.3.2 (6.23), (6.24) bez ohybu; k_c (6.25)–(6.29); 6.1.4 (6.2)",
        ),
        "bearing" => (
            "Tlak kolmo na vlákna",
            "Tlak kolmo k vláknům",
            "EN 1995-1-1 6.1.5 (6.3); k_c,90 = 1",
        ),
        _ => return (name.to_owned(), "—"),
    };
    (language.says(slovak, czech).to_owned(), clauses)
}

/// Words of a check's place, in the order they are replaced.
const PLACE_WORDS: [(&str, [&str; 2]); 8] = [
    ("thinnest section", ["najtenší prierez", "nejtenčí průřez"]),
    ("net section", ["oslabený prierez", "oslabený průřez"]),
    ("at a notch", ["v záreze", "v zářezu"]),
    ("top free", ["horný okraj voľný", "horní okraj volný"]),
    ("bottom free", ["dolný okraj voľný", "dolní okraj volný"]),
    ("cantilever", ["konzola", "konzola"]),
    ("span", ["pole", "pole"]),
    ("length", ["dĺžka", "délka"]),
];

/// Where a check governs. A bearing or a notch names the parts it is at,
/// which are kept as written.
fn place(check: &Check, language: Language) -> String {
    if matches!(check.name, "bearing" | "shear_notch") {
        return check.at.clone();
    }
    let index = usize::from(language == Language::Czech);
    let mut at = check.at.clone();
    for (word, said) in PLACE_WORDS {
        at = at.replace(word, said[index]);
    }
    decimal_commas(&at)
}

/// A combination label ("1.35 permanent + 1.5 snow") with the load kinds named.
fn combination(label: &str, language: Language) -> String {
    match label {
        "characteristic sum" => language.says(
            "charakteristický súčet zaťažení",
            "charakteristický součet zatížení",
        ),
        "pull, characteristic: permanent + variable where it lifts" => language.says(
            "charakteristický ťah: celé stále zaťaženie + premenné zaťaženie len tam, kde spôsobuje nadvihnutie",
            "charakteristický tah: celé stálé zatížení + proměnné zatížení jen tam, kde způsobuje nadzvednutí",
        ),
        "pull, EQU: 0.9 permanent holding, 1.1 permanent and 1.5 variable lifting" => language.says(
            "ťah EQU: 0,9 · stabilizujúce stále zaťaženie, 1,1 · nadvihujúce stále zaťaženie a 1,5 · nadvihujúce premenné zaťaženie",
            "tah EQU: 0,9 · stabilizující stálé zatížení, 1,1 · nadzvedávající stálé zatížení a 1,5 · nadzvedávající proměnné zatížení",
        ),
        _ => return load_terms(label, language),
    }
    .to_owned()
}

fn load_terms(label: &str, language: Language) -> String {
    let terms: Vec<String> = label
        .split(" + ")
        .map(|term| match term.split_once(' ') {
            Some((factor, kind)) => {
                format!("{} · {}", decimal_commas(factor), kind_name(kind, language))
            }
            None => kind_name(term, language),
        })
        .collect();
    terms.join(" + ")
}

/// `text` with the decimal point of its numbers as a comma.
fn decimal_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let between_digits = i > 0
                && chars[i - 1].is_ascii_digit()
                && chars.get(i + 1).is_some_and(char::is_ascii_digit);
            if *c == '.' && between_digits { ',' } else { *c }
        })
        .collect()
}

fn number(value: f64, decimals: usize) -> String {
    decimal_commas(&format!("{value:.decimals$}"))
}

// Only an empty stock may read as zero alongside the drying verdict.
fn moisture_mg_m2(value: f64) -> String {
    if value == 0.0 {
        number(0.0, 2)
    } else if value.abs() < 0.001 {
        decimal_commas(&format!("{value:.2e}"))
    } else if value.abs() < 0.005 {
        number(value, 3)
    } else {
        number(value, 2)
    }
}

/// To the newton (R1124og-PG-907): at two decimals a brace holding 259 N read
/// as holding the 263 N it was refused for.
fn kilonewtons(newtons: f64) -> String {
    number(newtons / 1000.0, 3)
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn status(status: &str, language: Language) -> &'static str {
    match status {
        "pass" => language.says("vyhovuje", "vyhovuje"),
        "fail" => language.says("nevyhovuje", "nevyhovuje"),
        _ => language.says("neoverené", "neověřeno"),
    }
}

fn loads_line(loads: &Loads, language: Language) -> String {
    let terms: Vec<String> = LOAD_KINDS
        .iter()
        .filter_map(|kind| loads.get(*kind).map(|value| (*kind, *value)))
        .chain(
            loads
                .iter()
                .filter(|(kind, _)| !LOAD_KINDS.contains(&kind.as_str()))
                .map(|(kind, value)| (kind.as_str(), *value)),
        )
        .map(|(kind, value)| {
            format!(
                "{} {} kN",
                escape(&kind_name(kind, language)),
                kilonewtons(value)
            )
        })
        .collect();
    if terms.is_empty() {
        "—".to_owned()
    } else {
        terms.join("; ")
    }
}

const STYLE: &str = "@page { size: A4; margin: 18mm 15mm; }
body { font-family: 'DejaVu Sans', Arial, sans-serif; font-size: 10pt; color: #000; }
h1 { font-size: 16pt; margin: 0 0 4pt; } h2 { font-size: 12pt; margin: 14pt 0 4pt; }
h3 { font-size: 11pt; margin: 10pt 0 3pt; }
table { border-collapse: collapse; width: 100%; margin: 3pt 0 6pt; }
th, td { border: 0.5pt solid #444; padding: 2pt 4pt; text-align: left; vertical-align: top; }
th { background: #eee; } td.n { text-align: right; white-space: nowrap; }
section.member { break-inside: avoid; page-break-inside: avoid; }
.fail { font-weight: bold; } .note { font-size: 9pt; }
ol.basis { font-size: 8.5pt; }";

/// The calculation of `report` for the program `title`, as one HTML page set.
#[must_use]
pub fn document(title: &str, report: &Report, language: Language) -> String {
    let l = language;
    let mut out = String::new();
    out.push_str(&format!(
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<title>{} — {}</title>\n<style>\n{STYLE}\n</style>\n</head>\n<body>\n",
        l.code(),
        l.says("Statický výpočet", "Statický výpočet"),
        escape(title)
    ));
    out.push_str(&format!(
        "<h1>{}</h1>\n<p>{}: <b>{}</b><br>{}</p>\n",
        l.says("Statický výpočet", "Statický výpočet"),
        l.says("Program", "Program"),
        escape(title),
        l.says(
            "Príloha k dokumentácii pre stavebné povolenie. Vypočítaná kontrola, nie autorizovaný statický návrh: platí až po overení a podpise autorizovaným stavebným inžinierom.",
            "Příloha k dokumentaci pro stavební povolení. Vypočtená kontrola, nikoli autorizovaný statický návrh: platí až po ověření a podpisu autorizovaným inženýrem."
        )
    ));
    verdict(&mut out, report, l);
    signatures(&mut out, l);
    scope(&mut out, report, l);
    warnings(&mut out, report, l);
    let design = &report.design;
    let summary = design.summary();
    out.push_str(&format!(
        "<h2>{}</h2>\n<table>\n<tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr>\n<tr><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>\n</table>\n",
        l.says("Prehľad prvkov", "Přehled prvků"),
        l.says("Prvkov", "Prvků"),
        l.says("Vyhovuje", "Vyhovuje"),
        l.says("Nevyhovuje", "Nevyhovuje"),
        l.says("Neoverené", "Neověřeno"),
        summary.members,
        summary.pass,
        summary.fail,
        summary.not_verified
    ));
    if design.members.is_empty() {
        out.push_str(&format!(
            "<p>{}</p>\n",
            l.says(
                "Program nemá žiadny nosný prvok s triedou pevnosti dreva (load_path a timber_strength).",
                "Program nemá žádný nosný prvek s třídou pevnosti dřeva (load_path a timber_strength)."
            )
        ));
    }
    for (index, member) in design.members.iter().enumerate() {
        let load = report.loads.members.iter().find(|m| m.part == member.part);
        member_section(&mut out, index + 1, member, load, l);
    }
    joints(&mut out, report, l);
    out.push_str(&format!(
        "<h2>{}</h2>\n<p class=\"note\">{}</p>\n<ol class=\"basis\">\n",
        l.says("Podklady výpočtu", "Podklady výpočtu"),
        l.says(
            "Znenie podkladov, ako ich uvádza kontrola (v angličtine):",
            "Znění podkladů, jak je uvádí kontrola (v angličtině):"
        )
    ));
    for line in &design.basis {
        out.push_str(&format!("<li>{}</li>\n", escape(line)));
    }
    out.push_str("</ol>\n</body>\n</html>\n");
    out
}

fn signatures(out: &mut String, l: Language) {
    out.push_str(&format!(
        "<table>\n<tr><th>{}</th><td></td><th>{}</th><td></td></tr>\n<tr><th>{}</th><td></td><th>{}</th><td></td></tr>\n</table>\n",
        l.says("Stavba", "Stavba"),
        l.says("Dátum", "Datum"),
        l.says("Vypracoval", "Vypracoval"),
        l.says("Overil a podpísal", "Ověřil a podepsal")
    ));
}

/// The overall verdict with the exit code the command line gives for the same
/// report (og:R1110-PG-402: a lost load exited 3 while the page read as passing).
fn verdict(out: &mut String, report: &Report, l: Language) {
    let code = report.exit_code();
    let by_production = code != report.exit_code_without_production();
    let by_workshop = by_production
        && match code {
            1 => report.workshop() == WorkshopVerdict::Fail,
            _ => report.workshop() == WorkshopVerdict::NotVerified,
        };
    let (word, why) = match code {
        1 if by_workshop => (
            l.says("NEVYHOVUJE", "NEVYHOVUJE"),
            l.says(
                "obrábanie niektorého dielu nedodržiava limity dielne (workshop()); nevyhovujúci prvok ani spoj kontrola nenašla; pozri Upozornenia.",
                "obrábění některého dílu nedodržuje limity dílny (workshop()); nevyhovující prvek ani spoj kontrola nenašla; viz Upozornění.",
            ),
        ),
        1 if by_production => (
            l.says("NEVYHOVUJE", "NEVYHOVUJE"),
            l.says(
                "niektorý diel sa nedá vyrezať zo skladových rozmerov, ktoré uvádza program (stock()); nevyhovujúci prvok ani spoj kontrola nenašla; pozri Upozornenia.",
                "některý díl nelze vyřezat ze skladových rozměrů, které uvádí program (stock()); nevyhovující prvek ani spoj kontrola nenašla; viz Upozornění.",
            ),
        ),
        3 if by_workshop => (
            l.says("NEOVERENÉ", "NEOVĚŘENO"),
            l.says(
                "nič nie je nevyhovujúce, ale obrábanie niektorého dielu nie je overené podľa dielne (workshop()); diely vymenuje ketchup-program check --summary.",
                "nic není nevyhovující, ale obrábění některého dílu není ověřeno podle dílny (workshop()); díly vyjmenuje ketchup-program check --summary.",
            ),
        ),
        3 if by_production && !report.bom.cutting_counted_twice.is_empty() => (
            l.says("NEOVERENÉ", "NEOVĚŘENO"),
            l.says(
                "nič nie je nevyhovujúce, ale rezný plán počíta niektoré diely viackrát, lebo sa vyrába viac podôb tej istej veci (alternatives()); pozri Upozornenia.",
                "nic není nevyhovující, ale řezný plán počítá některé díly vícekrát, protože se vyrábí více podob téže věci (alternatives()); viz Upozornění.",
            ),
        ),
        3 if by_production => (
            l.says("NEOVERENÉ", "NEOVĚŘENO"),
            l.says(
                "nič nie je nevyhovujúce, ale niektoré diely sa pre ich počet neskúšali na skladové rozmery (stock()); pozri Upozornenia.",
                "nic není nevyhovující, ale některé díly se pro jejich počet nezkoušely na skladové rozměry (stock()); viz Upozornění.",
            ),
        ),
        0 if report.statics() == Statics::None => (
            l.says("BEZ STATICKÉHO POSUDKU", "BEZ STATICKÉHO POSUDKU"),
            l.says(
                "program nemá nosný prvok ani nosný spoj, ktorý by kontrola posúdila.",
                "program nemá nosný prvek ani nosný spoj, který by kontrola posoudila.",
            ),
        ),
        0 => (
            l.says("VYHOVUJE", "VYHOVUJE"),
            l.says(
                "všetky posúdené prvky a spoje vyhovujú a každé zaťaženie dosiahlo nosný prvok.",
                "všechny posouzené prvky a spoje vyhovují a každé zatížení dosáhlo nosný prvek.",
            ),
        ),
        1 => (
            l.says("NEVYHOVUJE", "NEVYHOVUJE"),
            l.says(
                "niektorý prvok alebo spoj nevyhovuje, alebo model má chybu; pozri Upozornenia.",
                "některý prvek nebo spoj nevyhovuje, nebo model má chybu; viz Upozornění.",
            ),
        ),
        2 => (
            l.says("NEPLATNÉ", "NEPLATNÉ"),
            l.says(
                "zadaná hodnota (--set) nepatrí žiadnemu parametru programu, výpočet teda nie je pre zadané hodnoty.",
                "zadaná hodnota (--set) nepatří žádnému parametru programu, výpočet tedy není pro zadané hodnoty.",
            ),
        ),
        _ => (
            l.says("NEOVERENÉ", "NEOVĚŘENO"),
            l.says(
                "nič nie je nevyhovujúce, ale niektorý prvok, spoj alebo tepelná kontrola skladby nie je overená, alebo jazýček západky nie je vyhodnotený, alebo zaťaženie nedosiahlo žiadny prvok, alebo značku zaťaženia či load_path() nenesie žiadny diel, alebo nie je overená podmienka, ktorú uvádza program (pohyb, vzdialenosť, dotyk, voľný priestor); pozri Upozornenia.",
                "nic není nevyhovující, ale některý prvek, spoj nebo tepelná kontrola skladby není ověřena, nebo jazýček západky není vyhodnocen, nebo zatížení nedosáhlo žádný prvek, nebo značku zatížení či load_path() nenese žádný díl, nebo není ověřena podmínka, kterou uvádí program (pohyb, vzdálenost, dotyk, volný prostor); viz Upozornění.",
            ),
        ),
    };
    out.push_str(&format!(
        "<p class=\"verdict\">{}: <b>{word}</b> ({} {code}) — {why}</p>\n",
        if code == 0 && !report.thermal.is_empty() {
            "Statika"
        } else {
            l.says("Celkový výsledok", "Celkový výsledek")
        },
        l.says("návratový kód", "návratový kód"),
    ));
    if report.thermal.is_empty() {
        return;
    }
    for check in &report.thermal.buildups {
        let needs_winter_gradient = check
            .missing
            .iter()
            .any(|reason| reason == crate::thermal::WINTER_GRADIENT);
        let winter = if needs_winter_gradient && !check.condenses_in.is_empty() {
            l.says(
                "neoverené (θi ≤ θe); pri zadaných podmienkach zistená kondenzácia",
                "neověřeno (θi ≤ θe); při zadaných podmínkách zjištěna kondenzace",
            )
        } else if needs_winter_gradient {
            l.says("neoverené (θi ≤ θe)", "neověřeno (θi ≤ θe)")
        } else if !check.condenses_in.is_empty() {
            l.says("zistená kondenzácia", "zjištěna kondenzace")
        } else if check.condensation == "pass" {
            l.says(
                "bez kondenzácie v návrhovom stave",
                "bez kondenzace v návrhovém stavu",
            )
        } else {
            status("not_verified", l)
        };
        let annual = match &check.annual_balance {
            crate::thermal::AnnualBalance::Calculated {
                after_layer,
                months,
            } => {
                let residual = months[11].stored_mg_m2;
                let state = if residual == 0.0 {
                    "vyschlo"
                } else {
                    "nevyschlo"
                };
                format!(
                    "{} {after_layer} {state} ({} {}–{}, {} {} mg/m²)",
                    l.says("rozhranie za vrstvou č.", "rozhraní za vrstvou č."),
                    l.says("mesiace", "měsíce"),
                    months[0].month,
                    months[11].month,
                    l.says("zostatok", "zůstatek"),
                    moisture_mg_m2(residual),
                )
            }
            crate::thermal::AnnualBalance::NotVerified { reason } => {
                use crate::thermal::BalanceSkip;
                let scope = if *reason == BalanceSkip::NoCondensingInterface {
                    l.says(
                        ". Mesačný výpočet kontroluje iba rozhrania medzi vrstvami, nie vnútro vrstiev",
                        ". Měsíční výpočet kontroluje pouze rozhraní mezi vrstvami, nikoli vnitřek vrstev",
                    )
                } else {
                    ""
                };
                let reason = match reason {
                    BalanceSkip::MissingClimate => l.says(
                        "chýbajú mesačné klimatické údaje",
                        "chybí měsíční klimatické údaje",
                    ),
                    BalanceSkip::NoCondensingInterface => l.says(
                        "nezistilo sa kondenzačné rozhranie",
                        "nebylo zjištěno kondenzační rozhraní",
                    ),
                    BalanceSkip::MultipleInterfaces => l.says(
                        "viac možných kondenzačných rozhraní",
                        "více možných kondenzačních rozhraní",
                    ),
                    BalanceSkip::NoDryInterval => {
                        l.says("chýba mesiac bez kondenzácie", "chybí měsíc bez kondenzace")
                    }
                    BalanceSkip::Unsupported => l.says(
                        "neúplná alebo nepodporovaná skladba",
                        "neúplná nebo nepodporovaná skladba",
                    ),
                };
                format!("{} ({reason}){scope}", status("not_verified", l))
            }
        };
        let requirement = check.requirement.as_deref();
        let (symbol, value, unit) = check.heat_transfer_measurement();
        let mut measured = value.map_or_else(
            || format!("{symbol}: {}", l.says("nevypočítané", "nevypočteno")),
            |v| format!("{symbol} = {} {unit}", number(v, 3)),
        );
        if check
            .missing
            .iter()
            .any(|reason| reason.starts_with(crate::thermal::U_BOUNDS_EXCEEDED))
        {
            measured.push_str(l.says(
                " (chyba odhadu presahuje 20 % podľa EN ISO 6946 6.7.2.5; potrebný je numerický výpočet (EN ISO 10211))",
                " (chyba odhadu přesahuje 20 % podle EN ISO 6946 6.7.2.5; je nutný numerický výpočet (EN ISO 10211))",
            ));
        }
        let limit = match requirement {
            Some(text) => decimal_commas(text)
                .replace("<=", "≤")
                .replace(">=", "≥")
                .replace(" table ", " tab. "),
            None => check
                .missing
                .iter()
                .find_map(|reason| {
                    if reason == crate::thermal::CZ_U_MISSING_TEMPERATURE {
                        Some(l.says(
                            "ČSN U_N,20 (chýba θi; platí pre 18–22 °C)",
                            "ČSN U_N,20 (chybí θi; platí pro 18–22 °C)",
                        ))
                    } else if reason.starts_with(crate::thermal::CZ_U_OUTSIDE_RANGE) {
                        Some(l.says(
                            "ČSN U_N,20 (θi mimo rozsahu 18–22 °C)",
                            "ČSN U_N,20 (θi mimo rozsah 18–22 °C)",
                        ))
                    } else {
                        None
                    }
                })
                .unwrap_or(l.says("chýba", "chybí"))
                .to_owned(),
        };
        let (factor, critical) = check.surface_factors();
        let surface = match (check.theta_si_c, factor) {
            (Some(theta), Some(f)) => {
                let comparison = match (check.surface.as_str(), critical) {
                    (_, None) if needs_winter_gradient => format!(
                        "; f_Rsi,cr: — ({})",
                        l.says(
                            "zimná kontrola vyžaduje θi &gt; θe",
                            "zimní kontrola vyžaduje θi &gt; θe"
                        )
                    ),
                    ("pass", Some(cr)) => format!(" ≥ f_Rsi,cr = {}", number(cr, 3)),
                    ("fail", Some(cr)) => format!(" &lt; f_Rsi,cr = {}", number(cr, 3)),
                    _ => "; f_Rsi,cr: —".to_owned(),
                };
                format!(
                    "θsi = {} °C; f_Rsi = {}{comparison}",
                    number(theta, 2),
                    number(f, 3)
                )
            }
            _ => l.says("nevypočítané", "nevypočteno").to_owned(),
        };
        let ground_note = if check.element == "floor_on_ground" {
            l.says(
                " Program nemodeluje teplotu zeminy potrebnú na overenie povrchu a kondenzácie. Vonkajšia teplota θe ju nenahrádza.",
                " Program nemodeluje teplotu zeminy potřebnou k ověření povrchu a kondenzace. Venkovní teplota θe ji nenahrazuje.",
            )
        } else {
            ""
        };
        out.push_str(&format!(
            "<p><b>{}</b> — {}: {measured}; {}: {} — {}. {}: {surface} — {}. {}: {winter}.{ground_note} {}: {annual}.</p>\n",
            escape(&check.name),
            l.says("Prechod tepla", "Prostup tepla"),
            l.says("požiadavka", "požadavek"),
            escape(&limit),
            status(&check.transmittance, l),
            l.says("Vnútorný povrch", "Vnitřní povrch"),
            status(&check.surface, l),
            l.says("Zimný Glaser", "Zimní Glaser"),
            l.says("Ročná bilancia vlhkosti", "Roční bilance vlhkosti"),
        ));
        if let crate::thermal::AnnualBalance::Calculated { months, .. } = &check.annual_balance {
            out.push_str(&format!(
                "<table>\n<thead><tr><th>{}</th><th>{} (mg/m²)</th><th>Zásoba (mg/m²)</th></tr></thead>\n<tbody>\n",
                l.says("Mesiac", "Měsíc"),
                l.says("Zmena", "Změna"),
            ));
            for row in months.iter() {
                let (sk, cz) = MONTH_NAMES[usize::from(row.month - 1)];
                let plus = if row.change_mg_m2 > 0.0 { "+" } else { "" };
                out.push_str(&format!(
                    "<tr><td>{}</td><td class=\"n\">{plus}{}</td><td class=\"n\">{}</td></tr>\n",
                    l.says(sk, cz),
                    moisture_mg_m2(row.change_mg_m2),
                    moisture_mg_m2(row.stored_mg_m2),
                ));
            }
            out.push_str("</tbody>\n</table>\n");
        }
        if let Some(months) = check.indicative_cycle.as_deref() {
            indicative_table(out, months, l);
        }
    }
    out.push_str(&format!(
        "<p>{}</p>\n",
        l.says(
            "Úplné splnenie STN/ČSN 73 0540-2: neoverené.",
            "Úplné splnění STN/ČSN 73 0540-2: neověřeno."
        )
    ));
}

fn indicative_table(out: &mut String, months: &[crate::thermal::MonthFlow; 12], l: Language) {
    let layers: std::collections::BTreeSet<_> = months
        .iter()
        .flat_map(|m| m.deposits.iter().map(|d| d.after_layer))
        .collect();
    out.push_str(&format!(
        "<section>\n<h3>{}</h3>\n<table>\n<thead><tr><th>{}</th>",
        l.says(
            "Zásoba kondenzátu na konci mesiaca: orientačný výpočet – nie normové overenie",
            "Zásoba kondenzátu na konci měsíce: orientační výpočet – nikoli normové ověření",
        ),
        l.says("Mesiac", "Měsíc"),
    ));
    for layer in &layers {
        out.push_str(&format!("<th>Za vrstvou č. {layer} (g/m²)</th>"));
    }
    out.push_str(&format!(
        "<th>{} (g/m²)</th></tr></thead>\n<tbody>\n",
        l.says("Spolu", "Celkem"),
    ));
    let stock = |value: f64| {
        if value > 0.0 && value < 0.00001 {
            decimal_commas(&format!("{value:.2e}"))
        } else {
            number(value, 5)
        }
    };
    for row in months {
        let (sk, cz) = MONTH_NAMES[usize::from(row.month - 1)];
        out.push_str(&format!("<tr><td>{}</td>", l.says(sk, cz)));
        for &layer in &layers {
            let value = row
                .deposits
                .iter()
                .find(|d| d.after_layer == layer)
                .map_or(0.0, |d| d.g_m2);
            out.push_str(&format!("<td class=\"n\">{}</td>", stock(value)));
        }
        let total = row.deposits.iter().fold(0.0, |sum, d| sum + d.g_m2);
        out.push_str(&format!("<td class=\"n\">{}</td></tr>\n", stock(total)));
    }
    out.push_str("</tbody>\n</table>\n</section>\n");
}

// The checks use Rust's debug formatting for materials, but not for part names.
fn material_name(s: &str) -> String {
    s.replace("\\\"", "\"").replace("\\\\", "\\")
}

fn missing_load(reason: &str, l: Language) -> Option<String> {
    if reason == crate::loads::own_weight::OWN_WEIGHT_MISSING {
        return Some(
            l.says(
                "Vlastná tiaž: nie je započítaná tiaž tohto prvku alebo dielu na ňom či pri ňom (self_weight)",
                "Vlastní tíha: není započtena tíha tohoto prvku nebo dílu na něm či u něj (self_weight)",
            )
            .to_owned(),
        );
    }
    if let Some(material) = reason
        .strip_prefix("the weight of material \"")
        .and_then(|s| s.strip_suffix("\" is not known"))
    {
        let name = material_name(material);
        return Some(match l {
            Language::Slovak => format!("Vlastná tiaž: hmotnosť materiálu „{name}“ nie je známa"),
            Language::Czech => format!("Vlastní tíha: hmotnost materiálu „{name}“ není známa"),
        });
    }
    if let Some(names) = reason.strip_prefix(
        "anchor pulls estimated; anchor stiffness not verified; individual contact reactions not verified on ",
    ) {
        return Some(match l {
            Language::Slovak => format!(
                "Podpery „{names}“: rozdelenie ťahu medzi kotvy je odhad. Tuhosť kotiev nie je overená."
            ),
            Language::Czech => format!(
                "Podpory „{names}“: rozdělení tahu mezi kotvy je odhad. Tuhost kotev není ověřena."
            ),
        });
    }
    if let Some(names) = reason.strip_prefix(
        "overlapping projections: estimated 1D reactions, 3D load distribution and torsion not verified; individual contact reactions not verified on ",
    ) {
        return Some(match l {
            Language::Slovak => format!(
                "Podpery „{names}“: priemety kontaktov sa prekrývajú. Reakcie sú odhadom z 1D modelu. Priestorové rozdelenie síl ani krútenie nie sú overené."
            ),
            Language::Czech => format!(
                "Podpory „{names}“: průměty kontaktů se překrývají. Reakce jsou odhadem z 1D modelu. Prostorové rozdělení sil ani kroucení nejsou ověřeny."
            ),
        });
    }
    if let Some(names) = reason.strip_prefix(
        "reactions estimated on separate contacts with gaps; individual contact reactions not verified on ",
    ) {
        return Some(match l {
            Language::Slovak => format!(
                "Podpery „{names}“: sily sú odhadnuté iba na kontaktoch oddelených medzerami. Rozdelenie síl medzi jednotlivé kontakty nie je overené."
            ),
            Language::Czech => format!(
                "Podpory „{names}“: síly jsou odhadnuty pouze na kontaktech oddělených mezerami. Rozdělení sil mezi jednotlivé kontakty není ověřeno."
            ),
        });
    }
    if let Some(names) = reason.strip_prefix(
        "reactions estimated by width at different contact depths; individual contact reactions not verified on ",
    ) {
        return Some(match l {
            Language::Slovak => format!(
                "Podpery „{names}“: pri rôznych hĺbkach kontaktov sú sily odhadnuté podľa šírky. Rozdelenie síl medzi jednotlivé kontakty nie je overené."
            ),
            Language::Czech => format!(
                "Podpory „{names}“: při různých hloubkách kontaktů jsou síly odhadnuty podle šířky. Rozdělení sil mezi jednotlivé kontakty není ověřeno."
            ),
        });
    }
    if let Some(names) = reason
        .strip_prefix("uniform pressure assumed; individual contact reactions not verified on ")
    {
        return Some(match l {
            Language::Slovak => format!(
                "Podpery „{names}“: predpokladá sa rovnomerný tlak. Rozdelenie síl medzi jednotlivé kontakty nie je overené."
            ),
            Language::Czech => format!(
                "Podpory „{names}“: předpokládá se rovnoměrný tlak. Rozdělení sil mezi jednotlivé kontakty není ověřeno."
            ),
        });
    }
    if let Some(names) =
        reason.strip_prefix("EQU: reaction position and contact pressure not verified on ")
    {
        return Some(match l {
            Language::Slovak => format!(
                "EQU: na podpere „{names}“ nie sú overené poloha výslednice reakcie ani kontaktný tlak. Samotný súčet síl nepotvrdzuje rovnováhu momentov."
            ),
            Language::Czech => format!(
                "EQU: na podpoře „{names}“ nejsou ověřeny poloha výslednice reakce ani kontaktní tlak. Samotný součet sil nepotvrzuje rovnováhu momentů."
            ),
        });
    }
    if let Some(names) = reason.strip_prefix("it lifts off ").and_then(|s| {
        s.strip_suffix(
            " and tips over its last support (EQU 0.9 G + 1.5 Q): no joint holds it down",
        )
    }) {
        return Some(match l {
            Language::Slovak => format!(
                "EQU: pri nepriaznivom rozložení zaťaženia sa môže nosník nadvihnúť z podpery „{names}“ a prevrátiť sa cez poslednú podperu. Chýba kotvenie."
            ),
            Language::Czech => format!(
                "EQU: při nepříznivém rozložení zatížení se může nosník nadzvednout z podpory „{names}“ a převrátit se přes poslední podporu. Chybí kotvení."
            ),
        });
    }
    let (name, kind) = reason.strip_suffix(") has no value")?.rsplit_once(" (")?;
    let load = match kind {
        "permanent" => l.says("stáleho zaťaženia", "stálého zatížení"),
        "imposed" => l.says("úžitkového zaťaženia", "užitného zatížení"),
        MAINTENANCE_LOAD => l.says(
            "zaťaženia strechy pri údržbe",
            "zatížení střechy při údržbě",
        ),
        "snow" => l.says("zaťaženia snehom", "zatížení sněhem"),
        _ => return None,
    };
    Some(match l {
        Language::Slovak => format!("Zaťaženie „{name}“: chýba hodnota {load}"),
        Language::Czech => format!("Zatížení „{name}“: chybí hodnota {load}"),
    })
}

fn member_reason(reason: &str, l: Language) -> String {
    if let Some(message) = missing_load(reason, l) {
        return escape(&message);
    }
    if let Some((names, limit)) = reason
        .strip_prefix("it is notched over ")
        .and_then(|s| s.strip_suffix(" mm, where the line of its reaction is not known: the notch is not checked (EN 1995-1-1 6.5.2)"))
        .and_then(|s| s.rsplit_once(", a bearing longer than "))
    {
        return escape(&match l {
            Language::Slovak => format!(
                "Zárez nad „{names}“ nie je overený: uloženie je dlhšie ako {limit} mm a poloha výslednice reakcie nie je známa (EN 1995-1-1 6.5.2)"
            ),
            Language::Czech => format!(
                "Zářez nad „{names}“ není ověřen: uložení je delší než {limit} mm a poloha výslednice reakce není známa (EN 1995-1-1 6.5.2)"
            ),
        });
    }
    let material_reason = |material: &str, explanation: &str| {
        let name = material_name(material);
        escape(&format!("Materiál „{name}“: {explanation}"))
    };
    if let Some(material) = reason
        .strip_prefix("material \"")
        .and_then(|s| s.strip_suffix("\" has no timber strength class (timber_strength)"))
    {
        return material_reason(
            material,
            l.says(
                "chýba pevnostná trieda dreva",
                "chybí pevnostní třída dřeva",
            ),
        );
    }
    if let Some(material) = reason
        .strip_prefix("timber_strength(\"")
        .and_then(|s| s.strip_suffix("\") names no product (product=\"solid\", \"osb3\", ...), so its kmod, kdef and gamma_M are unknown"))
    {
        return material_reason(
            material,
            l.says(
                "chýba druh dreveného výrobku, preto nemožno určiť k_mod, k_def a γ_M",
                "chybí druh dřevěného výrobku, proto nelze určit k_mod, k_def a γ_M",
            ),
        );
    }
    let Some((part, material)) = reason
        .strip_suffix("\") names no product (product=\"solid\", \"osb3\", ...), so the k_mod and gamma_M it buckles at are unknown")
        .and_then(|s| s.rsplit_once(" braces it, but timber_strength(\""))
    else {
        return escape(reason);
    };
    let material = material_name(material);
    escape(&match l {
        Language::Slovak => format!(
            "Výstuha {part}: pri materiáli „{material}“ chýba druh dreveného výrobku, preto nemožno určiť k_mod a γ_M"
        ),
        Language::Czech => format!(
            "Výztuha {part}: u materiálu „{material}“ chybí druh dřevěného výrobku, proto nelze určit k_mod a γ_M"
        ),
    })
}

fn joint_reason(reason: &str, l: Language) -> String {
    use crate::joint_check::{NO_LOAD, NO_RATING, NO_SERVICE_CLASS, NO_TENSION_RATING};

    let message = match reason {
        NO_RATING => l.says(
            "Chýba zverejnená únosnosť spoja s uvedením zdroja",
            "Chybí zveřejněná únosnost spoje s uvedením zdroje",
        ),
        NO_LOAD => l.says(
            "Zaťaženie spoja nebolo vypočítané",
            "Zatížení spoje nebylo vypočteno",
        ),
        NO_SERVICE_CLASS => l.says(
            "Žiadny zo spájaných dielov nemá pevnostnú triedu dreva, preto nemožno určiť k_mod",
            "Žádný ze spojovaných dílů nemá pevnostní třídu dřeva, proto nelze určit k_mod",
        ),
        NO_TENSION_RATING => l.says(
            "Chýba ťahová únosnosť spoja (tension_n), únosnosť smerom nadol pre ťah neplatí",
            "Chybí tahová únosnost spoje (tension_n), únosnost směrem dolů pro tah neplatí",
        ),
        _ => return joint_reason_with_values(reason, l),
    };
    message.to_owned()
}

fn joint_reason_with_values(reason: &str, l: Language) -> String {
    if let Some(message) = reason
        .strip_prefix("the load is incomplete: ")
        .and_then(|load| missing_load(load, l))
    {
        return message;
    }
    if let Some((force, _)) = reason
        .strip_prefix("it holds a member down against ")
        .and_then(|s| s.split_once(" N of pull (EQU), but it has no rating with tension_n:"))
    {
        let force = decimal_commas(force);
        return match l {
            Language::Slovak => format!(
                "Spoj bráni nadvihnutiu prvku pri ťahovej sile {force} N (EQU), chýba ťahová únosnosť spoja (tension_n)"
            ),
            Language::Czech => format!(
                "Spoj brání nadzvednutí prvku při tahové síle {force} N (EQU), chybí tahová únosnost spoje (tension_n)"
            ),
        };
    }
    if let Some((classes, detail)) = reason
        .strip_prefix("the rating holds in service class ")
        .or_else(|| reason.strip_prefix("the rating holds in service classes "))
        .and_then(|s| s.split_once("; "))
        && let Some((part, class)) = detail
            .strip_suffix(" (timber_design)")
            .and_then(|s| s.rsplit_once(" is designed in service class "))
    {
        let allowed = classes.replace(" and ", " a ");
        return match l {
            Language::Slovak => format!(
                "Diel {part}: trieda použitia {class} je mimo rozsahu platnosti únosnosti (povolené: {allowed})"
            ),
            Language::Czech => format!(
                "Díl {part}: třída použití {class} je mimo rozsah platnosti únosnosti (povoleno: {allowed})"
            ),
        };
    }
    let Some((minimum, detail)) = reason
        .strip_prefix("the rating holds for a characteristic density of ")
        .and_then(|s| s.split_once(" kg/m³ or more; "))
    else {
        return reason.to_owned();
    };
    let minimum = decimal_commas(minimum);
    let label = l.says("Diel", "Díl");
    if let Some(part) = detail.strip_suffix(" has no strength class with rho_k (timber_strength)") {
        return format!(
            "{label} {part}: charakteristická hustota ρk {}, požadované minimum je {minimum} kg/m³",
            l.says("nie je známa", "není známa")
        );
    }
    if let Some((part_class, actual)) = detail
        .strip_suffix(" kg/m³")
        .and_then(|s| s.rsplit_once(", rho_k "))
        && let Some((part, class)) = part_class.rsplit_once(" is ")
    {
        return format!(
            "{label} {part} ({class}): charakteristická hustota ρk = {} kg/m³ je {} požadované minimum {minimum} kg/m³",
            decimal_commas(actual),
            l.says("nižšia ako", "nižší než")
        );
    }
    reason.to_owned()
}

fn utilization(check: &Check) -> f64 {
    check.unrounded_utilization.unwrap_or(check.utilization)
}

fn shown_utilization(check: &Check) -> String {
    let value = utilization(check);
    if value == check.utilization {
        number(value, 3)
    } else if (value - 1.0).abs() < 0.00005 {
        decimal_commas(&value.to_string())
    } else {
        number(value, 4)
    }
}

// The governing check's highest row governs, not every row of its
// name (review 2026-11-10 og PG-403).
fn governing_row(member: &MemberCheck) -> Option<usize> {
    member
        .checks
        .iter()
        .enumerate()
        .filter(|(_, check)| member.governing.as_deref() == Some(check.name))
        .filter(|(_, check)| !utilization(check).is_nan())
        .max_by(|(_, a), (_, b)| utilization(a).total_cmp(&utilization(b)))
        .map(|(row, _)| row)
}

/// Every error and warning of the report, the members and joints that do not
/// pass, and the values given for no parameter (og:R1110-PG-402).
fn warnings(out: &mut String, report: &Report, l: Language) {
    out.push_str(&format!(
        "<h2>{}</h2>\n",
        l.says("Upozornenia", "Upozornění")
    ));
    let mut rows: Vec<[String; 4]> = Vec::new();
    for issue in &report.issues {
        rows.push([
            match issue.severity {
                Severity::Error => l.says("chyba", "chyba"),
                Severity::Warning => l.says("varovanie", "varování"),
            }
            .to_owned(),
            escape(issue.kind),
            escape(&issue.parts.join(", ")),
            escape(&issue.message),
        ]);
    }
    for name in &report.unused_overrides {
        rows.push([
            l.says("chyba", "chyba").to_owned(),
            "--set".to_owned(),
            "—".to_owned(),
            escape(&format!(
                "{name}: the program has no parameter of that name"
            )),
        ]);
    }
    for member in report.design.members.iter().filter(|m| m.status != "pass") {
        let mut reasons = Vec::new();
        if member.status == "fail"
            && let Some(row) = governing_row(member)
        {
            let check = &member.checks[row];
            let (name, _) = check_name(check.name, member.glulam, l);
            reasons.push(format!(
                "{}: {}, {} {}, {}: {}",
                l.says("Rozhodujúca kontrola", "Rozhodující kontrola"),
                escape(&name),
                l.says("využitie", "využití"),
                shown_utilization(check),
                l.says("kombinácia", "kombinace"),
                escape(&combination(&check.combination, l))
            ));
        }
        reasons.extend(member.missing.iter().map(|reason| member_reason(reason, l)));
        rows.push([
            status(member.status, l).to_owned(),
            l.says("prvok", "prvek").to_owned(),
            escape(&member.part),
            reasons.join("; "),
        ]);
    }
    for joint in report.joints.iter().filter(|j| j.status != "pass") {
        let mut reasons = Vec::new();
        if joint.status == "fail"
            && let Some(u) = joint.utilization
        {
            let mut reason = format!(
                "{} {}",
                l.says("využitie", "využití"),
                shown_joint_utilization(u)
            );
            if let Some(label) = &joint.combination {
                reason.push_str(&format!(
                    ", {}: {}",
                    l.says("kombinácia", "kombinace"),
                    combination(label, l)
                ));
            }
            reasons.push(reason);
        }
        reasons.extend(joint.missing.iter().map(|reason| joint_reason(reason, l)));
        rows.push([
            status(joint.status, l).to_owned(),
            format!("{} ({})", l.says("spoj", "spoj"), escape(&joint.kind)),
            escape(&joint.parts.join(", ")),
            escape(&format!("{}: {}", joint.joint, reasons.join("; "))),
        ]);
    }
    if rows.is_empty() {
        out.push_str(&format!("<p>{}</p>\n", l.says("Žiadne.", "Žádná.")));
        return;
    }
    out.push_str(&format!(
        "<table>\n<tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr>\n",
        l.says("Závažnosť", "Závažnost"),
        l.says("Druh", "Druh"),
        l.says("Časti", "Části"),
        l.says("Znenie kontroly", "Znění kontroly"),
    ));
    for [severity, kind, parts, message] in rows {
        out.push_str(&format!(
            "<tr><td class=\"fail\">{severity}</td><td>{kind}</td><td>{parts}</td><td>{message}</td></tr>\n"
        ));
    }
    out.push_str("</table>\n");
}

fn scope(out: &mut String, report: &Report, l: Language) {
    out.push_str(&format!(
        "<h2>{}</h2>\n<ul>\n<li>{}</li>\n<li>{}</li>\n<li>{}</li>\n",
        l.says("Rozsah a predpoklady", "Rozsah a předpoklady"),
        l.says(
            "Posúdené je len zvislé (gravitačné) zaťaženie: stále, úžitkové, strecha a sneh. Vietor, priestorová stabilita (stuženie) a ohyb s osovou silou posúdené nie sú.",
            "Posouzeno je pouze svislé (gravitační) zatížení: stálé, užitné, střecha a sníh. Vítr, prostorová stabilita (ztužení) a ohyb s osovou silou posouzeny nejsou."
        ),
        l.says(
            "Medzné stavy únosnosti: EN 1990 6.4.3.2 (6.10), 1,35 G + 1,5 Q1 + 1,5 ψ0 Qi; použiteľnosť: charakteristická kombinácia EN 1990 6.5.3 (6.14b), w_fin s k_def a ψ2.",
            "Mezní stavy únosnosti: EN 1990 6.4.3.2 (6.10), 1,35 G + 1,5 Q1 + 1,5 ψ0 Qi; použitelnost: charakteristická kombinace EN 1990 6.5.3 (6.14b), w_fin s k_def a ψ2."
        ),
        l.says(
            "Drevené prvky: k_mod podľa EN 1995-1-1 tab. 3.1, k_def podľa tab. 3.2 a γ_M podľa tab. 2.3 pre príslušný výrobok. Výpočet používa odporúčané hodnoty EN, nie hodnoty národnej prílohy.",
            "Dřevěné prvky: k_mod podle EN 1995-1-1 tab. 3.1, k_def podle tab. 3.2 a γ_M podle tab. 2.3 pro příslušný výrobek. Výpočet používá doporučené hodnoty EN, nikoli hodnoty národní přílohy."
        )
    ));
    for out_of_it in &report.loads.own_weight.left_out {
        let more = match out_of_it.count - out_of_it.parts.len() {
            0 => String::new(),
            more => format!(" {}: {more}", l.says("a ďalšie", "a další")),
        };
        out.push_str(&format!(
            "<li>{}: {}{more} — {}</li>\n",
            l.says(
                "Vlastná tiaž zámerne nie je započítaná",
                "Vlastní tíha záměrně není započtena"
            ),
            escape(&out_of_it.parts.join(", ")),
            escape(&out_of_it.reason)
        ));
    }
    if let Some(site) = &report.design.site {
        out.push_str(&format!(
            "<li>{}: {}</li>\n",
            l.says("Miesto stavby", "Místo stavby"),
            site_line(site, l)
        ));
    }
    out.push_str("</ul>\n");
}

/// The site, its s_k and the psi of snow in the sheet's language (review
/// 2026-11-10 og PG-406: the line was English in the middle of the text).
fn site_line(site: &Site, l: Language) -> String {
    let above_sea = |metres: f64| format!("{} m n. m.", decimal_commas(&metres.to_string()));
    let mut place = escape(&site.country);
    if let Some(municipality) = &site.municipality {
        place.push_str(&format!(", {}", escape(municipality)));
    }
    if let Some(altitude) = site.altitude_m {
        place.push_str(&format!(", {}", above_sea(altitude)));
    }
    let zone = site.snow_zone.as_deref();
    let rule = snow_rule(&site.country, zone, site.altitude_m);
    let annex = if site.country == "SK" {
        "STN EN 1991-1-3/NA1:2012 NA 2.8 tab. NA.1"
    } else {
        "ČSN EN 1991-1-3 NA, Z1:2006"
    };
    let area = zone.map_or_else(String::new, |z| {
        format!(
            ", {} {}",
            l.says("snehová oblasť", "sněhová oblast"),
            escape(z)
        )
    });
    let sk = if let Some(sk) = site.sk_kn_m2 {
        let snow_basis = match rule {
            SnowRule::Czech(_) | SnowRule::Slovak { .. } => annex.to_owned(),
            _ => escape(&site.source),
        };
        format!(
            "s_k = {} kN/m² ({snow_basis}{area})",
            decimal_commas(&sk.to_string())
        )
    } else {
        let hint = match rule {
            SnowRule::MissingZone => {
                let inputs = if site.country == "SK" && site.altitude_m.is_none() {
                    "snow_zone=, altitude="
                } else {
                    "snow_zone="
                };
                let map = if site.country == "SK" {
                    "STN EN 1991-1-3/NA1:2012"
                } else {
                    annex
                };
                format!("{} {map}: {inputs}", l.says("podľa mapy", "podle mapy"))
            }
            SnowRule::MissingAltitude { .. } => l
                .says(
                    "doplňte nadmorskú výšku: altitude=",
                    "doplňte nadmořskou výšku: altitude=",
                )
                .to_owned(),
            SnowRule::AboveLimit(_) => "SHMÚ: sk=, source=".to_owned(),
            SnowRule::CzechVIII => "ČHMÚ: sk=, source=".to_owned(),
            SnowRule::Czech(_) | SnowRule::Slovak { .. } => escape(&site.source),
        };
        format!("{}{area} ({hint})", l.says("s_k nezadané", "s_k nezadáno"))
    };
    let (psi0, psi2) = Site::snow_psi(Some(site));
    let high = psi0 > 0.5;
    let altitude = match site.altitude_m {
        Some(_) if high => l.says("nad 1000 m n. m.", "nad 1000 m n. m."),
        Some(_) => l.says("do 1000 m n. m.", "do 1000 m n. m."),
        None => l.says(
            "nadmorská výška nezadaná, uvažuje sa do 1000 m n. m.",
            "nadmořská výška nezadána, uvažuje se do 1000 m n. m.",
        ),
    };
    format!(
        "{place}; {sk}; ψ0/ψ2 {} {}/{} (EN 1990 tab. A1.1, {altitude}); k_mod, γ_M a ψ {} {}: {}",
        l.says("snehu", "sněhu"),
        decimal_commas(&psi0.to_string()),
        decimal_commas(&psi2.to_string()),
        l.says("z národných príloh", "z národních příloh"),
        escape(&site.country),
        l.says(
            "nezadané, použité sú odporúčané hodnoty EN",
            "nezadáno, použity jsou doporučené hodnoty EN"
        )
    )
}

fn member_section(
    out: &mut String,
    number_in_list: usize,
    member: &MemberCheck,
    load: Option<&MemberLoad>,
    l: Language,
) {
    let role = if member.role == "column" {
        l.says("stĺp", "sloup")
    } else {
        l.says("nosník", "nosník")
    };
    out.push_str(&format!(
        "<section class=\"member\">\n<h3>{number_in_list}. {} ({role}) — <span class=\"{}\">{}</span></h3>\n<table>\n",
        escape(&member.part),
        member.status,
        status(member.status, l)
    ));
    let row = |out: &mut String, name: &str, value: &str| {
        out.push_str(&format!("<tr><th>{name}</th><td>{value}</td></tr>\n"));
    };
    row(
        out,
        l.says("Trieda pevnosti", "Třída pevnosti"),
        &member
            .strength_class
            .as_deref()
            .map_or_else(|| "—".to_owned(), escape),
    );
    row(
        out,
        l.says("Trieda použitia", "Třída provozu"),
        &member
            .service_class
            .map_or_else(|| "—".to_owned(), |class| class.to_string()),
    );
    row(
        out,
        l.says("Prierez b × h", "Průřez b × h"),
        &member.section_mm.map_or_else(
            || "—".to_owned(),
            |[b, h]| format!("{} × {} mm", number(b, 0), number(h, 0)),
        ),
    );
    if let Some(load) = load {
        row(
            out,
            l.says("Dĺžka", "Délka"),
            &format!("{} mm", number(load.length_mm, 0)),
        );
        row(
            out,
            l.says(
                "Charakteristické zaťaženie spolu",
                "Charakteristické zatížení celkem",
            ),
            &loads_line(&load.loads_n, l),
        );
        if !load.patches.is_empty() {
            let patches: Vec<String> = load
                .patches
                .iter()
                .map(|patch| {
                    let load_origin = match patch.source.as_str() {
                        "own weight" => l.says("vlastná tiaž", "vlastní tíha").to_owned(),
                        source => escape(source),
                    };
                    let from = crate::loads::round(patch.from_mm);
                    let at = if patch.from_mm == patch.to_mm {
                        from.to_string()
                    } else {
                        format!("{from}–{}", crate::loads::round(patch.to_mm))
                    };
                    format!(
                        "{load_origin}: {} mm: {}",
                        decimal_commas(&at),
                        loads_line(&patch.loads_n, l)
                    )
                })
                .collect();
            row(
                out,
                l.says("Rozloženie zaťaženia", "Rozložení zatížení"),
                &patches.join("<br>"),
            );
        }
        let supports: Vec<String> = load
            .reactions
            .iter()
            .map(|reaction| {
                format!(
                    "{} {} {} mm: {}{}",
                    escape(&reaction.part),
                    l.says("pri", "v"),
                    decimal_commas(&crate::loads::round(reaction.at_mm).to_string()),
                    loads_line(&reaction.loads_n, l),
                    if reaction.lifted_off {
                        l.says(" (odľahčená)", " (odlehčená)")
                    } else if reaction.equ_uplift_n.is_some() {
                        l.says(
                            " (reakcie pri plnom zaťažení; EQU: možné nadvihnutie)",
                            " (reakce při plném zatížení; EQU: možné nadzvednutí)",
                        )
                    } else {
                        ""
                    }
                )
            })
            .collect();
        row(
            out,
            l.says("Podpory a reakcie", "Podpory a reakce"),
            &if supports.is_empty() {
                "—".to_owned()
            } else {
                supports.join("<br>")
            },
        );
    }
    out.push_str("</table>\n");
    if !member.checks.is_empty() {
        out.push_str(&format!(
            "<table>\n<tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr>\n",
            l.says("Posudok", "Posudek"),
            l.says("Články a vzorce", "Články a vzorce"),
            l.says("Rozhodujúca kombinácia", "Rozhodující kombinace"),
            l.says("Miesto", "Místo"),
            l.says("Využitie", "Využití")
        ));
        let governing_row = governing_row(member);
        for (row, check) in member.checks.iter().enumerate() {
            let (name, clauses) = check_name(check.name, member.glulam, l);
            let governing = governing_row == Some(row);
            let value = utilization(check);
            let shown = shown_utilization(check);
            out.push_str(&format!(
                "<tr><td>{}{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"n{}\">{}</td></tr>\n",
                escape(&name),
                if governing {
                    l.says(" (rozhoduje)", " (rozhoduje)")
                } else {
                    ""
                },
                clauses,
                escape(&combination(&check.combination, l)),
                escape(&place(check, l)),
                if value > 1.0 { " fail" } else { "" },
                shown
            ));
        }
        out.push_str("</table>\n");
    }
    held(out, load, member, l);
    if !member.missing.is_empty() {
        out.push_str(&format!(
            "<p><b>{}</b></p>\n<ul class=\"note\">\n",
            l.says("Neoverené, chýba:", "Neověřeno, chybí:")
        ));
        for reason in &member.missing {
            out.push_str(&format!("<li>{}</li>\n", member_reason(reason, l)));
        }
        out.push_str("</ul>\n");
    }
    out.push_str("</section>\n");
}

fn brace_shortfalls(out: &mut String, member: &MemberCheck, dropped: &[&str], l: Language) {
    let mut groups = std::collections::BTreeMap::<String, Vec<&str>>::new();
    for brace in &member.brace_shortfalls {
        for (shortfall, values, unit) in [
            (
                l.says("Nedostatočná tuhosť", "Nedostatečná tuhost"),
                brace.stiffness_n_mm,
                "N/mm",
            ),
            (l.says("Vzper", "Vzpěr"), brace.buckling_n, "N"),
        ] {
            let Some([provided, required]) = values else {
                continue;
            };
            let (a, b) = [3, 6]
                .into_iter()
                .map(|digits| (number(provided, digits), number(required, digits)))
                .find(|(a, b)| a != b)
                .unwrap_or_else(|| {
                    (
                        decimal_commas(&provided.to_string()),
                        decimal_commas(&required.to_string()),
                    )
                });
            let comparison = format!("{shortfall}: {a} {unit} &lt; {b} {unit}");
            let parts = groups.entry(comparison).or_default();
            if !parts.contains(&brace.part.as_str()) {
                parts.push(&brace.part);
            }
        }
    }
    for (comparison, parts) in groups {
        let names = if parts == dropped {
            String::new()
        } else {
            format!("{} – ", escape(&parts.join(", ")))
        };
        out.push_str(&format!("<p class=\"note\">{names}{comparison}.</p>\n"));
    }
}

/// The stretches of the member's edges that the braces the check counted hold
/// sideways, the stiffness and buckling force of each one's path to the
/// ground, the parts touching an edge that it did not count, and what the
/// braces of each compressed edge must take (R1119og-PG-802).
fn held(out: &mut String, load: Option<&MemberLoad>, member: &MemberCheck, l: Language) {
    let edge = |edge: &str| {
        if edge == "top" {
            l.says("horný", "horní")
        } else {
            l.says("dolný", "dolní")
        }
    };
    let at = |brace: &Brace| {
        if brace.to_mm - brace.from_mm < 0.5 {
            format!("{} mm", number(brace.from_mm, 0))
        } else {
            format!("{}–{} mm", number(brace.from_mm, 0), number(brace.to_mm, 0))
        }
    };
    let braces = member.held_by.as_slice();
    let demands = member.bracing.as_slice();
    // A column buckles over its length and is not checked for lateral
    // torsional buckling, so nothing is said of it (review 2026-11-10 og PG-405).
    let column = member.role == "column";
    if !(column && braces.is_empty()) {
        out.push_str(&format!(
            "<p><b>{}</b> ",
            l.says(
                "Zaistené úseky (okraj držaný do strany):",
                "Zajištěné úseky (okraj držený do strany):"
            )
        ));
    }
    if braces.is_empty() {
        if !column {
            out.push_str(&format!(
                "{}</p>\n",
                l.says(
                    "žiadna časť nedrží okraj prvku do strany; klopenie sa posudzuje medzi podperami.",
                    "žádná část nedrží okraj prvku do strany; klopení se posuzuje mezi podporami."
                )
            ));
        }
    } else {
        let stretches: Vec<String> = braces
            .iter()
            .map(|brace| {
                format!(
                    "{} {} {} ({})",
                    edge(&brace.edge),
                    l.says("okraj", "okraj"),
                    at(brace),
                    escape(&brace.part)
                )
            })
            .collect();
        out.push_str(&format!("{}</p>\n", stretches.join("; ")));
    }
    let mut dropped: Vec<&str> = Vec::new();
    for brace in load.map_or(&[][..], |load| load.braced_by.as_slice()) {
        // The check's braces carry their design buckling force (R1124og-PG-902),
        // so a brace is matched by where it holds, not by its anchorage.
        let counted = braces.iter().any(|held| {
            (&held.part, &held.edge, held.from_mm, held.to_mm)
                == (&brace.part, &brace.edge, brace.from_mm, brace.to_mm)
        });
        if !counted && !dropped.contains(&brace.part.as_str()) {
            dropped.push(&brace.part);
        }
    }
    if !dropped.is_empty() {
        out.push_str(&format!(
            "<p class=\"note\">{} {}{}.</p>\n",
            escape(&dropped.join(", ")),
            l.says(
                "sa okraja dotýkajú, ale kontrola ich nezapočítala",
                "se okraje dotýkají, ale kontrola je nezapočítala"
            ),
            if member.unverified_stretch_mm.is_some() {
                l.says(" (dôvod v časti Neoverené)", " (důvod v části Neověřeno)")
            } else {
                ""
            }
        ));
        brace_shortfalls(out, member, &dropped, l);
    }
    if let Some([lo, hi]) = member.unverified_stretch_mm {
        let mm = |value| {
            let mut digits = number(value, 0);
            let len = digits.len();
            for offset in (3..len).step_by(3) {
                digits.insert(len - offset, ' ');
            }
            digits
        };
        out.push_str(&format!(
            "<p class=\"note\">{}: {}–{} mm.</p>\n",
            l.says(
                "Klopenie nie je overené. Voľný úsek",
                "Klopení není ověřeno. Volný úsek"
            ),
            mm(lo),
            mm(hi)
        ));
    }
    if !braces.is_empty() {
        out.push_str(&format!(
            "<table>\n<tr><th>{}</th><th>{}</th><th>{}</th><th>C ({})</th><th>F_cap ({})</th><th>F_d ({})</th><th>k_mod ({})</th><th>{}</th></tr>\n",
            l.says("Výstuha", "Výztuha"),
            l.says("Okraj", "Okraj"),
            l.says("Miesto", "Místo"),
            l.says("tuhosť cesty k zemi", "tuhost cesty k zemi"),
            l.says("vzper cesty pri f_c,0,d", "vzpěr cesty při f_c,0,d"),
            l.says("tej kombinácie", "té kombinace"),
            l.says("kombinácia najbližšia vzperu", "kombinace nejbližší vzpěru"),
            l.says("Cesta vedie cez", "Cesta vede přes"),
        ));
        for brace in braces {
            let (stiffness, capacity, asked, governing, through) = match &brace.anchorage {
                Some(anchorage) => (
                    format!("{} N/mm", number(anchorage.stiffness_n_mm, 1)),
                    anchorage.capacity_n.map_or_else(
                        || l.says("bez vzperu", "bez vzpěru").to_owned(),
                        |n| format!("{} kN", kilonewtons(n)),
                    ),
                    // R1126og-PG-1104: F_d of the combination the path buckles
                    // in, not the largest F_d of the table below.
                    anchorage
                        .force_n
                        .map_or_else(|| "—".to_owned(), |n| format!("{} kN", kilonewtons(n))),
                    // R1125og-PG-1001: the combination and k_mod it buckles at.
                    match (anchorage.k_mod, &anchorage.combination) {
                        (Some(kmod), Some(combination)) => {
                            format!("{} ({})", number(kmod, 2), escape(combination))
                        }
                        _ => "—".to_owned(),
                    },
                    escape(&anchorage.through),
                ),
                None => (
                    "—".to_owned(),
                    "—".to_owned(),
                    "—".to_owned(),
                    "—".to_owned(),
                    l.says(
                        "doska tuhej dosky (diafragmy), nevypočítaná",
                        "deska tuhé desky (diafragmy), nevypočtena",
                    )
                    .to_owned(),
                ),
            };
            out.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{stiffness}</td><td class=\"n\">{capacity}</td><td class=\"n\">{asked}</td><td>{governing}</td><td>{through}</td></tr>\n",
                escape(&brace.part),
                edge(&brace.edge),
                at(brace),
            ));
        }
        out.push_str("</table>\n");
    }
    if !demands.is_empty() {
        if !dropped.is_empty() && !member.brace_shortfalls.is_empty() && !braces.is_empty() {
            out.push_str(&format!(
                "<p class=\"note\">{}</p>\n",
                l.says(
                    "Porovnania vyššie platia pre krok, v ktorom bola daná výstuha vyradená. Tabuľka uvádza požiadavky na zostávajúce výstuhy po prepočte.",
                    "Porovnání výše platí pro krok, ve kterém byla daná výztuha vyřazena. Tabulka uvádí požadavky na zbývající výztuhy po přepočtu."
                )
            ));
        }
        out.push_str(&format!(
            "<table>\n<tr><th>{}</th><th>{}</th><th>N_d (9.2.5.2(4))</th><th>F_d (9.35, 9.36)</th><th>{} C (9.34)</th></tr>\n",
            l.says("Okraj", "Okraj"),
            l.says("Drží ho", "Drží ho"),
            l.says("požadovaná", "požadovaná"),
        ));
        for demand in demands {
            out.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td class=\"n\">{} kN</td><td class=\"n\">{} kN</td><td class=\"n\">{}</td></tr>\n",
                edge(&demand.edge),
                escape(&demand.by.join(", ")),
                kilonewtons(demand.axial_n),
                kilonewtons(demand.force_n),
                demand
                    .stiffness_n_mm
                    .map_or_else(|| "—".to_owned(), |c| format!("{} N/mm", number(c, 1)))
            ));
        }
        out.push_str(&format!(
            "</table>\n<p class=\"note\">{}</p>\n",
            l.says(
                "Výstuha sa započíta, len keď jej cesta k zemi drží prvok aspoň s tuhosťou C a v každej kombinácii pri jej k_mod platí pre vzper F_cap ≥ F_d (EN 1995-1-1 9.2.5.3). N_d a F_d tu sú najväčšie zo všetkých kombinácií; pri výstuhe je F_d kombinácie najbližšej vzperu. Pevnosť výstuh a ich spojovacích prostriedkov na sily F_d posúdená nie je.",
                "Výztuha se započítá, jen když její cesta k zemi drží prvek alespoň s tuhostí C a v každé kombinaci při jejím k_mod platí pro vzpěr F_cap ≥ F_d (EN 1995-1-1 9.2.5.3). N_d a F_d zde jsou největší ze všech kombinací; u výztuhy je F_d kombinace nejbližší vzpěru. Pevnost výztuh a jejich spojovacích prostředků na síly F_d posouzena není."
            )
        ));
    }
}

fn shown_joint_utilization(u: f64) -> String {
    let shown = number(u, 3);
    if shown != "1,000" || (u <= 1.0 && 1.0 - u <= f64::EPSILON) {
        return shown;
    }
    let precise = number(u, 6);
    if precise == "1,000000" {
        decimal_commas(&u.to_string())
    } else {
        precise.trim_end_matches('0').to_owned()
    }
}

fn joints(out: &mut String, report: &Report, l: Language) {
    if report.joints.is_empty() {
        return;
    }
    out.push_str(&format!(
        "<h2>{}</h2>\n<table>\n<tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr>\n",
        l.says("Spoje", "Spoje"),
        l.says("Spoj", "Spoj"),
        l.says("Prvky", "Prvky"),
        l.says("Spojovací prostriedok", "Spojovací prostředek"),
        l.says("Kombinácia", "Kombinace"),
        l.says("Využitie", "Využití"),
        l.says("Výsledok", "Výsledek")
    ));
    for joint in &report.joints {
        out.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"{}\">{}</td></tr>\n",
            escape(&joint.joint),
            escape(&joint.parts.join(", ")),
            joint
                .fastener
                .as_deref()
                .map_or_else(|| "—".to_owned(), escape),
            joint
                .combination
                .as_deref()
                .map_or_else(|| "—".to_owned(), |c| escape(&combination(c, l))),
            joint
                .utilization
                .map_or_else(|| "—".to_owned(), shown_joint_utilization),
            joint.status,
            status(joint.status, l)
        ));
    }
    out.push_str("</table>\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_escaped_and_numbers_take_decimal_commas() {
        assert_eq!(escape("a<b>&\"c'"), "a&lt;b&gt;&amp;&quot;c&#39;");
        assert_eq!(
            decimal_commas("lef 6.5 mm, v1.2x, 3."),
            "lef 6,5 mm, v1,2x, 3."
        );
        assert_eq!(
            combination("1.35 permanent + 1.5 snow + 1.05 imposed", Language::Slovak),
            "1,35 · stále (G) + 1,5 · sneh + 1,05 · úžitkové, kat. A"
        );
        assert_eq!(combination("permanent", Language::Czech), "stálé (G)");
        let check = Check {
            name: "bearing",
            utilization: 0.5,
            unrounded_utilization: None,
            combination: String::new(),
            at: "span 1.5".to_owned(),
        };
        assert_eq!(place(&check, Language::Slovak), "span 1.5");
        let check = Check {
            name: "bending",
            ..check
        };
        assert_eq!(place(&check, Language::Czech), "pole 1,5");
    }
}
