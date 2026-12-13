//! Act-Name → U.S. Code crosswalk engine for non-positive-law federal bills.
//!
//! Roughly half of the U.S. Code is non-positive law: Congress frequently amends the underlying
//! Statute at Large (e.g., `"Section 223(c)(2) of the Social Security Act"` or
//! `"Section 32(i) of the Internal Revenue Code of 1986"`) without always including a
//! parenthetical `(42 U.S.C. 423)` citation. [`ActCrosswalk`] resolves those references via:
//! 1. A curated built-in table of the most frequently amended federal Acts.
//! 2. Dynamic `<sourceCredit>` mappings extracted from loaded OLRC U.S. Code XML files.
//! 3. Optional user-supplied JSON crosswalk overrides (`--crosswalk`).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Mapping strategy from an Act's section number to a canonical U.S. Code section identifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActSectionRule {
    /// Section number maps 1-to-1 to `/us/usc/t{title}/s{sec}` (e.g., Internal Revenue Code → Title 26).
    Identity {
        /// Canonical U.S. Code title key (e.g., `"26"`, `"47"`).
        title: String,
    },
    /// Explicit section-to-USC lookup map (`act_section_lower` → `(usc_title, usc_section)`),
    /// with optional linear numeric offset ranges `(start, end, usc_title, delta)`.
    Table {
        /// Primary U.S. Code title key associated with this Act (used for lazy title loading).
        default_title: String,
        /// Exact `(act_section_lowercase -> (usc_title, usc_section))` entries.
        #[serde(default)]
        exact: BTreeMap<String, (String, String)>,
        /// Linear numeric ranges `(min_act_sec, max_act_sec, usc_title, offset)` where
        /// `usc_sec = act_sec + offset`.
        #[serde(default)]
        ranges: Vec<(i32, i32, String, i32)>,
    },
}

/// Resolvable table mapping federal Act names and section numbers to canonical `/us/usc/tX/sY` URIs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActCrosswalk {
    /// Normalized lowercase Act name → section mapping rule.
    pub acts: BTreeMap<String, ActSectionRule>,
}

impl ActCrosswalk {
    /// Construct the built-in crosswalk covering the most frequently amended U.S. federal Acts.
    pub fn builtin_federal() -> Self {
        let mut cw = Self::default();

        // 1. Identity-mapped Acts (section N of Act == section N of U.S. Code title)
        cw.insert_identity("internal revenue code of 1986", "26");
        cw.insert_identity("internal revenue code of 1954", "26");
        cw.insert_identity("internal revenue code", "26");
        cw.insert_identity("communications act of 1934", "47");

        // 2. Social Security Act (Title 42)
        cw.insert_table(
            "social security act",
            "42",
            &[
                // Title II key exceptions + exact anchors
                ("201", "42", "401"),
                ("202", "42", "402"),
                ("205", "42", "405"),
                ("216", "42", "416"),
                ("223", "42", "423"),
                ("226", "42", "426"),
                ("226a", "42", "426-1"),
                // Title XI
                ("1101", "42", "1301"),
                ("1102", "42", "1302"),
                ("1115", "42", "1315"),
                ("1128", "42", "1320a-7"),
                ("1128a", "42", "1320a-7a"),
                ("1128b", "42", "1320a-7b"),
                ("1135", "42", "1320b-5"),
                // Title XVI (SSI)
                ("1611", "42", "1382"),
                ("1612", "42", "1382a"),
                ("1613", "42", "1382b"),
                ("1614", "42", "1382c"),
                ("1631", "42", "1383"),
                // Title XVIII (Medicare)
                ("1811", "42", "1395c"),
                ("1812", "42", "1395d"),
                ("1814", "42", "1395f"),
                ("1818", "42", "1395i-2"),
                ("1832", "42", "1395k"),
                ("1833", "42", "1395l"),
                ("1834", "42", "1395m"),
                ("1837", "42", "1395p"),
                ("1838", "42", "1395q"),
                ("1839", "42", "1395r"),
                ("1842", "42", "1395u"),
                ("1848", "42", "1395w-4"),
                ("1851", "42", "1395w-21"),
                ("1852", "42", "1395w-22"),
                ("1853", "42", "1395w-23"),
                ("1860d-1", "42", "1395w-101"),
                ("1860d-2", "42", "1395w-102"),
                ("1860d-4", "42", "1395w-104"),
                ("1861", "42", "1395x"),
                ("1862", "42", "1395y"),
                ("1866", "42", "1395cc"),
                ("1867", "42", "1395dd"),
                ("1877", "42", "1395nn"),
                ("1886", "42", "1395ww"),
                // Title XIX (Medicaid)
                ("1901", "42", "1396"),
                ("1902", "42", "1396a"),
                ("1903", "42", "1396b"),
                ("1905", "42", "1396d"),
                ("1915", "42", "1396n"),
                ("1927", "42", "1396r-8"),
                // Title XXI (CHIP)
                ("2101", "42", "1397aa"),
                ("2102", "42", "1397bb"),
                ("2105", "42", "1397ee"),
                ("2110", "42", "1397jj"),
            ],
            &[(201, 234, "42", 200), (401, 419, "42", 200)],
        );

        // 3. Immigration and Nationality Act (Title 8)
        cw.insert_table(
            "immigration and nationality act",
            "8",
            &[
                ("101", "8", "1101"),
                ("103", "8", "1103"),
                ("201", "8", "1151"),
                ("202", "8", "1152"),
                ("203", "8", "1153"),
                ("204", "8", "1154"),
                ("207", "8", "1157"),
                ("208", "8", "1158"),
                ("212", "8", "1182"),
                ("214", "8", "1184"),
                ("217", "8", "1187"),
                ("235", "8", "1225"),
                ("236", "8", "1226"),
                ("237", "8", "1227"),
                ("240", "8", "1229a"),
                ("241", "8", "1231"),
                ("244", "8", "1254a"),
                ("245", "8", "1255"),
                ("274", "8", "1324"),
                ("274a", "8", "1324a"),
                ("274b", "8", "1324b"),
                ("287", "8", "1357"),
                ("301", "8", "1401"),
                ("316", "8", "1427"),
            ],
            &[],
        );

        // 4. Endangered Species Act of 1973 (Title 16)
        cw.insert_table(
            "endangered species act of 1973",
            "16",
            &[
                ("2", "16", "1531"),
                ("3", "16", "1532"),
                ("4", "16", "1533"),
                ("5", "16", "1534"),
                ("6", "16", "1535"),
                ("7", "16", "1536"),
                ("8", "16", "1537"),
                ("9", "16", "1538"),
                ("10", "16", "1539"),
                ("11", "16", "1540"),
                ("15", "16", "1542"),
            ],
            &[],
        );
        cw.alias("endangered species act", "endangered species act of 1973");

        // 5. Foreign Service Act of 1980 (Title 22)
        cw.insert_table(
            "foreign service act of 1980",
            "22",
            &[
                ("101", "22", "3901"),
                ("102", "22", "3902"),
                ("301", "22", "3941"),
                ("501", "22", "3981"),
                ("701", "22", "4021"),
                ("704", "22", "4024"),
                ("806", "22", "4046"),
                ("901", "22", "4081"),
            ],
            &[],
        );

        // 6. Richard B. Russell National School Lunch Act (Title 42)
        cw.insert_table(
            "richard b. russell national school lunch act",
            "42",
            &[
                ("9", "42", "1758"),
                ("11", "42", "1759a"),
                ("12", "42", "1760"),
                ("13", "42", "1761"),
                ("17", "42", "1766"),
                ("18", "42", "1769"),
            ],
            &[],
        );
        cw.alias(
            "national school lunch act",
            "richard b. russell national school lunch act",
        );

        // 7. Clean Air Act (Title 42)
        cw.insert_table(
            "clean air act",
            "42",
            &[
                ("108", "42", "7408"),
                ("109", "42", "7409"),
                ("110", "42", "7410"),
                ("111", "42", "7411"),
                ("112", "42", "7412"),
                ("113", "42", "7413"),
                ("202", "42", "7521"),
                ("209", "42", "7543"),
                ("211", "42", "7545"),
                ("302", "42", "7602"),
                ("304", "42", "7604"),
                ("307", "42", "7607"),
            ],
            &[],
        );

        // 8. Federal Water Pollution Control Act / Clean Water Act (Title 33)
        cw.insert_table(
            "federal water pollution control act",
            "33",
            &[
                ("101", "33", "1251"),
                ("301", "33", "1311"),
                ("303", "33", "1313"),
                ("309", "33", "1319"),
                ("311", "33", "1321"),
                ("401", "33", "1341"),
                ("402", "33", "1342"),
                ("404", "33", "1344"),
                ("502", "33", "1362"),
                ("505", "33", "1365"),
            ],
            &[],
        );
        cw.alias("clean water act", "federal water pollution control act");

        // 9. Employee Retirement Income Security Act of 1974 (ERISA, Title 29)
        cw.insert_table(
            "employee retirement income security act of 1974",
            "29",
            &[
                ("3", "29", "1002"),
                ("104", "29", "1024"),
                ("105", "29", "1025"),
                ("202", "29", "1052"),
                ("203", "29", "1053"),
                ("204", "29", "1054"),
                ("206", "29", "1056"),
                ("404", "29", "1104"),
                ("406", "29", "1106"),
                ("408", "29", "1108"),
                ("502", "29", "1132"),
                ("514", "29", "1144"),
                ("716", "29", "1185e"),
            ],
            &[],
        );

        // 10. Fair Labor Standards Act of 1938 (Title 29)
        cw.insert_table(
            "fair labor standards act of 1938",
            "29",
            &[
                ("3", "29", "203"),
                ("6", "29", "206"),
                ("7", "29", "207"),
                ("12", "29", "212"),
                ("13", "29", "213"),
                ("15", "29", "215"),
                ("16", "29", "216"),
            ],
            &[],
        );

        // 11. Federal Food, Drug, and Cosmetic Act (FDCA, Title 21)
        cw.insert_table(
            "federal food, drug, and cosmetic act",
            "21",
            &[
                ("201", "21", "321"),
                ("301", "21", "331"),
                ("303", "21", "333"),
                ("402", "21", "342"),
                ("403", "21", "343"),
                ("501", "21", "351"),
                ("502", "21", "352"),
                ("505", "21", "355"),
                ("510", "21", "360"),
                ("515", "21", "360e"),
                ("564", "21", "360bbb-3"),
                ("701", "21", "371"),
            ],
            &[],
        );

        // 12. Controlled Substances Act (Title 21)
        cw.insert_table(
            "controlled substances act",
            "21",
            &[
                ("102", "21", "802"),
                ("201", "21", "811"),
                ("202", "21", "812"),
                ("303", "21", "823"),
                ("401", "21", "841"),
                ("404", "21", "844"),
            ],
            &[],
        );

        // 13. Public Health Service Act (Title 42)
        cw.insert_table(
            "public health service act",
            "42",
            &[
                ("201", "42", "202"),
                ("301", "42", "241"),
                ("317", "42", "247b"),
                ("319", "42", "247d"),
                ("330", "42", "254b"),
                ("340b", "42", "256b"),
                ("351", "42", "262"),
                ("361", "42", "264"),
                ("2701", "42", "300gg"),
                ("2799a-1", "42", "300gg-111"),
            ],
            &[],
        );

        // 14. Higher Education Act of 1965 (Title 20)
        cw.insert_table(
            "higher education act of 1965",
            "20",
            &[
                ("101", "20", "1001"),
                ("102", "20", "1002"),
                ("103", "20", "1003"),
                ("401", "20", "1070a"),
                ("428", "20", "1078"),
                ("455", "20", "1087e"),
                ("484", "20", "1091"),
                ("485", "20", "1092"),
                ("487", "20", "1094"),
            ],
            &[],
        );

        // 15. Elementary and Secondary Education Act of 1965 (Title 20)
        cw.insert_table(
            "elementary and secondary education act of 1965",
            "20",
            &[
                ("1111", "20", "6311"),
                ("1112", "20", "6312"),
                ("8101", "20", "7801"),
            ],
            &[],
        );

        // 16. Securities Act of 1933 & Securities Exchange Act of 1934 (Title 15)
        cw.insert_table(
            "securities act of 1933",
            "15",
            &[
                ("2", "15", "77b"),
                ("3", "15", "77c"),
                ("4", "15", "77d"),
                ("5", "15", "77e"),
                ("11", "15", "77k"),
                ("12", "15", "77l"),
                ("17", "15", "77q"),
            ],
            &[],
        );
        cw.insert_table(
            "securities exchange act of 1934",
            "15",
            &[
                ("3", "15", "78c"),
                ("6", "15", "78f"),
                ("10", "15", "78j"),
                ("12", "15", "78l"),
                ("13", "15", "78m"),
                ("14", "15", "78n"),
                ("15", "15", "78o"),
                ("16", "15", "78p"),
                ("21", "15", "78u"),
            ],
            &[],
        );

        // 17. Small Business Act & FTC Act (Title 15)
        cw.insert_table(
            "small business act",
            "15",
            &[
                ("3", "15", "632"),
                ("7", "15", "636"),
                ("8", "15", "637"),
                ("9", "15", "638"),
                ("15", "15", "644"),
                ("31", "15", "657a"),
                ("32", "15", "657b"),
            ],
            &[],
        );
        cw.insert_table(
            "federal trade commission act",
            "15",
            &[("5", "15", "45"), ("18", "15", "57a")],
            &[],
        );

        // 18. Homeland Security Act of 2002 (Title 6)
        cw.insert_table(
            "homeland security act of 2002",
            "6",
            &[
                ("101", "6", "111"),
                ("201", "6", "121"),
                ("2202", "6", "652"),
                ("2209", "6", "659"),
                ("2220", "6", "665g"),
            ],
            &[],
        );

        // 19. Food and Nutrition Act of 2008 (SNAP, Title 7)
        cw.insert_table(
            "food and nutrition act of 2008",
            "7",
            &[
                ("3", "7", "2012"),
                ("5", "7", "2014"),
                ("6", "7", "2015"),
                ("11", "7", "2020"),
                ("16", "7", "2025"),
            ],
            &[],
        );

        // 20. Railroad Retirement Act of 1974 (Title 45)
        cw.insert_table(
            "railroad retirement act of 1974",
            "45",
            &[("2", "45", "231a"), ("3", "45", "231b")],
            &[],
        );

        // 21. National Security Act of 1947 (Title 50)
        cw.insert_table(
            "national security act of 1947",
            "50",
            &[
                ("3", "50", "3003"),
                ("102a", "50", "3024"),
                ("501", "50", "3091"),
                ("502", "50", "3092"),
                ("503", "50", "3093"),
            ],
            &[],
        );

        // 22. Civil Rights Act of 1964 & ADA (Title 42)
        cw.insert_table(
            "civil rights act of 1964",
            "42",
            &[
                ("601", "42", "2000d"),
                ("701", "42", "2000e"),
                ("703", "42", "2000e-2"),
                ("706", "42", "2000e-5"),
            ],
            &[],
        );
        cw.insert_table(
            "americans with disabilities act of 1990",
            "42",
            &[
                ("3", "42", "12102"),
                ("101", "42", "12111"),
                ("102", "42", "12112"),
                ("202", "42", "12132"),
                ("302", "42", "12182"),
            ],
            &[],
        );

        cw
    }

    /// Merge another [`ActCrosswalk`] into `self` (incoming entries override duplicates).
    pub fn merge(&mut self, other: Self) {
        for (act, rule) in other.acts {
            let key = normalize_act_name(&act);
            match (self.acts.get_mut(&key), rule) {
                (
                    Some(ActSectionRule::Table { exact, ranges, .. }),
                    ActSectionRule::Table {
                        exact: new_exact,
                        ranges: new_ranges,
                        ..
                    },
                ) => {
                    exact.extend(new_exact);
                    ranges.extend(new_ranges);
                }
                (_, new_rule) => {
                    self.acts.insert(key, new_rule);
                }
            }
        }
    }

    /// Load a custom JSON crosswalk file and merge it on top of the built-in federal crosswalk.
    pub fn load_with_builtin(path: &std::path::Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read crosswalk `{}`: {e}", path.display()))?;
        let custom: Self = serde_json::from_str(&raw)
            .map_err(|e| format!("invalid crosswalk JSON in `{}`: {e}", path.display()))?;
        let mut cw = Self::builtin_federal();
        cw.merge(custom);
        Ok(cw)
    }

    /// Resolve a specific `(act_name, act_section)` pair to `(usc_title, usc_section)`.
    pub fn resolve_section(&self, act_name: &str, act_section: &str) -> Option<(String, String)> {
        let norm_act = normalize_act_name(act_name);
        let rule = self.acts.get(&norm_act)?;
        let clean_sec = act_section.trim();
        let lower_sec = clean_sec.to_ascii_lowercase();
        match rule {
            ActSectionRule::Identity { title } => Some((title.clone(), clean_sec.to_string())),
            ActSectionRule::Table { exact, ranges, .. } => {
                if let Some((t, s)) = exact.get(&lower_sec) {
                    return Some((t.clone(), s.clone()));
                }
                if let Ok(num) = clean_sec.parse::<i32>() {
                    for (lo, hi, title, delta) in ranges {
                        if num >= *lo && num <= *hi {
                            return Some((title.clone(), (num + *delta).to_string()));
                        }
                    }
                }
                None
            }
        }
    }

    /// Scan statutory/bill prose for direct U.S.C. or Act-name amendment targets such as:
    /// - `"Section 223(c)(2) of the Social Security Act is amended..."` → `"/us/usc/t42/s423/c/2"`
    /// - `"Section 32(i) of the Internal Revenue Code of 1986 is amended..."` → `"/us/usc/t26/s32/i"`
    /// - `"Section 102(a) of title 5, United States Code, is amended..."` → `"/us/usc/t5/s102/a"`
    pub fn resolve_in_text(&self, text: &str) -> Option<String> {
        // 1. Direct `"section <sec><subpath> of title <N>, United States Code"` (no XML xref needed)
        if let Some(uri) = extract_direct_usc_title_cite(text) {
            return Some(uri);
        }

        // 2. `"section <sec><subpath> of [the] <Act Name>"`
        let lower = text.to_ascii_lowercase();
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find("section ") {
            let start = search_from + rel + "section ".len();
            let rest = text[start..].trim_start();
            let (sec_num, sub_segs, after_sec) = parse_section_and_subpath(rest);
            if !sec_num.is_empty() {
                let after_lower = after_sec.trim_start().to_ascii_lowercase();
                if let Some(after_of) = after_lower.strip_prefix("of ") {
                    let act_candidate = after_of.strip_prefix("the ").unwrap_or(after_of);
                    // Match longest registered Act name prefix!
                    let mut best: Option<(&str, (String, String))> = None;
                    for act_key in self.acts.keys() {
                        if let Some(tail) = act_candidate.strip_prefix(act_key.as_str()) {
                            let boundary_ok = tail.is_empty()
                                || tail.starts_with(|c: char| !c.is_ascii_alphanumeric());
                            if boundary_ok
                                && best.as_ref().is_none_or(|(k, _)| act_key.len() > k.len())
                                && let Some(mapped) = self.resolve_section(act_key, &sec_num)
                            {
                                best = Some((act_key.as_str(), mapped));
                            }
                        }
                    }
                    if let Some((_, (usc_title, usc_sec))) = best {
                        let mut uri = format!("/us/usc/t{usc_title}/s{usc_sec}");
                        for seg in sub_segs {
                            uri.push('/');
                            uri.push_str(&seg);
                        }
                        return Some(uri);
                    }
                }
            }
            search_from = start;
        }

        None
    }

    /// Return all canonical U.S. Code titles implied by Act-name citations inside `text`.
    pub fn referenced_titles_in_text(&self, text: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        if let Some(uri) = self.resolve_in_text(text)
            && let Some(rest) = uri.strip_prefix("/us/usc/t")
            && let Some(key) = super::canonical_usc_title_key(rest.split('/').next().unwrap_or(""))
        {
            out.insert(key);
        }
        out
    }

    fn insert_identity(&mut self, name: &str, title: &str) {
        self.acts.insert(
            normalize_act_name(name),
            ActSectionRule::Identity {
                title: title.to_string(),
            },
        );
    }

    fn insert_table(
        &mut self,
        name: &str,
        default_title: &str,
        exact_entries: &[(&str, &str, &str)],
        ranges: &[(i32, i32, &str, i32)],
    ) {
        let mut exact = BTreeMap::new();
        for &(act_sec, t, s) in exact_entries {
            exact.insert(act_sec.to_ascii_lowercase(), (t.to_string(), s.to_string()));
        }
        let ranges = ranges
            .iter()
            .map(|&(lo, hi, t, delta)| (lo, hi, t.to_string(), delta))
            .collect();
        self.acts.insert(
            normalize_act_name(name),
            ActSectionRule::Table {
                default_title: default_title.to_string(),
                exact,
                ranges,
            },
        );
    }

    fn alias(&mut self, alias_name: &str, canonical: &str) {
        let norm_can = normalize_act_name(canonical);
        if let Some(rule) = self.acts.get(&norm_can).cloned() {
            self.acts.insert(normalize_act_name(alias_name), rule);
        }
    }
}

fn normalize_act_name(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    trimmed
        .strip_prefix("the ")
        .unwrap_or(&trimmed)
        .trim_end_matches(&['.', ',', ';', ':'][..])
        .to_string()
}

fn parse_section_and_subpath(rest: &str) -> (String, Vec<String>, &str) {
    let sec_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'.')
        .count();
    let sec = rest[..sec_len].trim_end_matches('.').to_string();
    let mut cursor = &rest[sec_len..];
    let mut segs = Vec::new();
    while let Some(after_open) = cursor.strip_prefix('(') {
        let Some(close) = after_open.find(')') else {
            break;
        };
        let inside = after_open[..close].trim();
        if inside.is_empty()
            || inside.len() > 8
            || !inside.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            break;
        }
        segs.push(inside.to_string());
        cursor = &after_open[close + 1..];
    }
    (sec, segs, cursor)
}

fn extract_direct_usc_title_cite(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("section ")?;
    let rest = text[idx + "section ".len()..].trim_start();
    let (sec, segs, after) = parse_section_and_subpath(rest);
    if sec.is_empty() {
        return None;
    }
    let after_lower = after.trim_start().to_ascii_lowercase();
    let after_title = after_lower.strip_prefix("of title ")?;
    let tlen = after_title
        .bytes()
        .take_while(u8::is_ascii_alphanumeric)
        .count();
    let title_key = super::canonical_usc_title_key(&after_title[..tlen])?;
    let tail = after_title[tlen..].trim_start();
    if !tail.starts_with(", united states code") && !tail.starts_with(" united states code") {
        return None;
    }
    let mut uri = format!("/us/usc/t{title_key}/s{sec}");
    for seg in segs {
        uri.push('/');
        uri.push_str(&seg);
    }
    Some(uri)
}
