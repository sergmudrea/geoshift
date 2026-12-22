//! Consistent profile: time zone from coordinates, languages from the country.
//! Согласованный профиль: часовой пояс по координатам, языки по стране.

use crate::geo::{Place, Point, Resolved};
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Clone, Debug, Serialize)]
pub struct Profile {
    pub label: String,
    pub country_code: String,
    pub point: Point,
    pub timezone: String,
    pub languages: Vec<String>,
}

impl Profile {
    pub fn new(place: &Place, r: &Resolved) -> Self {
        let languages = match place.lang.as_deref() {
            Some(l) => l.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            None => languages(&r.country_code),
        };
        Profile {
            label: r.label.clone(),
            country_code: r.country_code.clone(),
            point: r.point,
            timezone: place.timezone.clone().unwrap_or_else(|| timezone(r.point)),
            languages,
        }
    }
    pub fn locale(&self) -> &str {
        self.languages.first().map_or("en-US", |s| s)
    }
}

pub fn timezone(p: Point) -> String {
    static FINDER: OnceLock<tzf_rs::DefaultFinder> = OnceLock::new();
    FINDER.get_or_init(tzf_rs::DefaultFinder::new).get_tz_name(p.lon, p.lat).to_string()
}

/// Main language of a country. Multilingual countries get the most common one; change it with --lang.
/// Основной язык страны. Для многоязычных стран взят самый распространённый; меняется через --lang.
fn languages(cc: &str) -> Vec<String> {
    let main = match cc {
        "GB" | "US" | "AU" | "CA" | "IE" | "NZ" | "ZA" | "IN" | "SG" | "PH" | "NG" => format!("en-{cc}"),
        "DE" | "AT" | "CH" | "LI" => format!("de-{cc}"),
        "FR" | "BE" | "LU" | "MC" | "SN" | "CI" => format!("fr-{cc}"),
        "ES" | "MX" | "AR" | "CO" | "CL" | "PE" | "VE" | "EC" | "UY" | "PY" | "BO" | "CR" | "PA" | "CU" | "DO"
        | "GT" | "HN" | "NI" | "SV" => format!("es-{cc}"),
        "PT" | "BR" | "AO" | "MZ" => format!("pt-{cc}"),
        "IT" | "SM" => format!("it-{cc}"),
        "RO" | "MD" => format!("ro-{cc}"),
        "RU" | "BY" => format!("ru-{cc}"),
        "SA" | "AE" | "EG" | "MA" | "DZ" | "TN" | "IQ" | "JO" | "KW" | "LB" | "QA" | "OM" | "BH" => format!("ar-{cc}"),
        "NL" => "nl-NL".into(),
        "PL" => "pl-PL".into(),
        "CZ" => "cs-CZ".into(),
        "SK" => "sk-SK".into(),
        "HU" => "hu-HU".into(),
        "BG" => "bg-BG".into(),
        "GR" | "CY" => format!("el-{cc}"),
        "UA" => "uk-UA".into(),
        "RS" => "sr-RS".into(),
        "HR" => "hr-HR".into(),
        "SI" => "sl-SI".into(),
        "BA" => "bs-BA".into(),
        "MK" => "mk-MK".into(),
        "AL" => "sq-AL".into(),
        "TR" => "tr-TR".into(),
        "SE" => "sv-SE".into(),
        "NO" => "nb-NO".into(),
        "DK" => "da-DK".into(),
        "FI" => "fi-FI".into(),
        "IS" => "is-IS".into(),
        "EE" => "et-EE".into(),
        "LV" => "lv-LV".into(),
        "LT" => "lt-LT".into(),
        "GE" => "ka-GE".into(),
        "AM" => "hy-AM".into(),
        "AZ" => "az-AZ".into(),
        "KZ" => "kk-KZ".into(),
        "KG" => "ky-KG".into(),
        "UZ" => "uz-UZ".into(),
        "MN" => "mn-MN".into(),
        "IL" => "he-IL".into(),
        "IR" => "fa-IR".into(),
        "PK" => "ur-PK".into(),
        "BD" => "bn-BD".into(),
        "JP" => "ja-JP".into(),
        "KR" => "ko-KR".into(),
        "CN" => "zh-CN".into(),
        "TW" => "zh-TW".into(),
        "HK" => "zh-HK".into(),
        "TH" => "th-TH".into(),
        "VN" => "vi-VN".into(),
        "ID" => "id-ID".into(),
        "MY" => "ms-MY".into(),
        _ => "en-US".into(),
    };
    let short = main.split('-').next().unwrap().to_string();
    let mut list = vec![main, short.clone()];
    if short != "en" {
        list.extend(["en-US".into(), "en".into()]);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timezones() {
        for (lat, lon, tz) in [
            (52.52, 13.40, "Europe/Berlin"),
            (44.43, 26.10, "Europe/Bucharest"),
            (40.71, -74.0, "America/New_York"),
            (35.68, 139.69, "Asia/Tokyo"),
        ] {
            assert_eq!(timezone(Point { lat, lon }), tz);
        }
    }

    #[test]
    fn language_lists() {
        assert_eq!(languages("DE"), ["de-DE", "de", "en-US", "en"]);
        assert_eq!(languages("GB"), ["en-GB", "en"]);
    }
}
